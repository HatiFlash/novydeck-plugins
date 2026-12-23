//! NovyDeck Home Assistant 1.1 : une seule connexion WebSocket temps réel pour tout le plugin
//! (état affiché en direct, action « État automatique »), REST uniquement pour agir
//! (basculer / appeler un service).
mod live;
mod plugin_states;
mod rule;
mod store;

use live::{Entity, Monitor, Settings, Status};
use novydeck_sdk::{face, faces, tr, Client, Event, Plugin, StateSource};
use reqwest::{blocking::Client as Http, redirect::Policy, Url};
use rule::{Edge, Machine, Reading, Rule};
use serde_json::{json, Value};
use std::sync::Arc;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use store::{
    is_cleartext, load_config, load_groups, origin_of, plan_secret, store_config, store_groups,
    test_credentials, url_is_local, Config, DpapiVault, Group, Secret, SecretPlan, Vault,
    INSECURE_REFUSED, MAX_GROUPS, MAX_MEMBERS, MISMATCH,
};

const TOGGLE: &str = "com.novydeck.homeassistant.toggle";
const SERVICE: &str = "com.novydeck.homeassistant.service";
const SENSOR: &str = "com.novydeck.homeassistant.state";
const AUTO: &str = "com.novydeck.homeassistant.auto";
const BRIGHTNESS: &str = "com.novydeck.homeassistant.brightness";
const COLOR_TEMP: &str = "com.novydeck.homeassistant.color_temp";
const CYCLE: &str = "com.novydeck.homeassistant.cycle";
const SCENE: &str = "com.novydeck.homeassistant.scene";
const FOLDER: &str = "com.novydeck.homeassistant.scenes_folder";
const MAX_FOLDER: usize = 200;
const MAX_CYCLE: usize = 200;
const MAX_LIST: usize = 3000;
const DEFAULT_WHITE_KELVIN: u32 = 4000;

/// The same half-up 0–255 conversion used by the legacy "NN %" title.
fn brightness_feedback(plan: Option<&HoldEngine>, live: Option<&Entity>) -> Value {
    let brightness = plan
        .filter(|p| !p.temperature)
        .map(|p| p.target.min(100))
        .or_else(|| {
            live.and_then(|e| match e.state.as_str() {
                "off" => Some(0),
                "on" => e.attributes["brightness"]
                    .as_u64()
                    .filter(|&raw| raw <= 255)
                    .map(|raw| ((raw * 100 + 127) / 255) as u32),
                _ => None,
            })
        });
    let state = if plan.is_some_and(|p| !p.temperature) {
        if brightness == Some(0) {
            "off"
        } else {
            "on"
        }
    } else {
        match live.map(|e| e.state.as_str()) {
            Some("on") => "on",
            Some("off") => "off",
            Some(other) => other,
            None => "unknown",
        }
    };
    json!({"brightness":brightness,"state":state})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BrightnessMode {
    Keep,
    White,
}
fn positive_kelvin(v: &Value) -> Option<u32> {
    v.as_u64()
        .filter(|&n| n > 0)
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| {
            v.as_f64()
                .filter(|n| n.is_finite() && *n >= 1.0 && *n <= u32::MAX as f64)
                .map(|n| n.round() as u32)
        })
}
fn resolve_white_kelvin(settings: &Value, e: &Entity) -> Option<u32> {
    let supports_ct = e.attributes["supported_color_modes"]
        .as_array()
        .is_some_and(|modes| modes.iter().any(|m| m.as_str() == Some("color_temp")));
    if !supports_ct {
        return None;
    }
    let current = (e.attributes["color_mode"].as_str() == Some("color_temp"))
        .then(|| positive_kelvin(&e.attributes["color_temp_kelvin"]))
        .flatten();
    let configured = positive_kelvin(&settings["kelvin"]);
    let k = current.or(configured).unwrap_or(DEFAULT_WHITE_KELVIN);
    let min = positive_kelvin(&e.attributes["min_color_temp_kelvin"]);
    let max = positive_kelvin(&e.attributes["max_color_temp_kelvin"]);
    Some(match (min, max) {
        (Some(lo), Some(hi)) if lo <= hi => k.clamp(lo, hi),
        (Some(lo), _) => k.max(lo),
        (None, Some(hi)) => k.min(hi),
        (None, None) => k,
    })
}

/// Plan local monotone : l'horloge est passée par l'appelant, sans état réseau ni thread WS.
struct HoldEngine {
    entity: String,
    direction: Direction,
    target: u32,
    min: u32,
    max: u32,
    step: u32,
    temperature: bool,
    color_temp_kelvin: Option<u32>,
    sent: Option<u32>,
    in_flight: bool,
    held: bool,
    hold: bool,
    next_step: Instant,
    next_send: Instant,
    rate_limits: u8,
    steps: usize,
    baseline: Option<u8>,
    correction_attempts: u8,
}
type Brightness = HoldEngine;
impl HoldEngine {
    fn start_temperature(
        settings: &Value,
        lookup: Lookup,
        now: Instant,
    ) -> Result<Self, &'static str> {
        let id = settings["entity"].as_str().ok_or("Entité invalide")?;
        if !id.starts_with("light.") || !entity(id) {
            return Err("Entité invalide");
        }
        let direction = match settings["direction"].as_str().unwrap_or("up") {
            "up" => Direction::Up,
            "down" => Direction::Down,
            _ => return Err("Direction invalide"),
        };
        let step = match &settings["step"] {
            Value::Null => 100,
            v => v.as_u64().ok_or("Pas invalide")?,
        };
        if !(50..=1000).contains(&step) {
            return Err("Pas invalide");
        }
        let e = lookup.flatten().ok_or("État indisponible")?;
        if matches!(
            e.state.to_ascii_lowercase().as_str(),
            "unavailable" | "unknown"
        ) {
            return Err("État indisponible");
        }
        if e.attributes["supported_color_modes"]
            .as_array()
            .is_some_and(|modes| !modes.iter().any(|mode| mode == "color_temp"))
        {
            return Err("Température non prise en charge");
        }
        let min = positive_kelvin(&settings["min_k"])
            .or_else(|| positive_kelvin(&e.attributes["min_color_temp_kelvin"]))
            .unwrap_or(2000);
        let max = positive_kelvin(&settings["max_k"])
            .or_else(|| positive_kelvin(&e.attributes["max_color_temp_kelvin"]))
            .unwrap_or(6500);
        if min >= max || max > 20000 {
            return Err("Bornes invalides");
        }
        let current = (e.state == "on" && e.attributes["color_mode"] == "color_temp")
            .then(|| positive_kelvin(&e.attributes["color_temp_kelvin"]))
            .flatten()
            .unwrap_or_else(|| ((min + max) / 2 / step as u32) * step as u32)
            .clamp(min, max);
        let mut plan = Self {
            entity: id.to_owned(),
            direction,
            target: current,
            min,
            max,
            step: step as u32,
            temperature: true,
            color_temp_kelvin: None,
            sent: None,
            in_flight: false,
            held: true,
            hold: settings["hold"].as_bool() != Some(false),
            next_step: now + Duration::from_millis(250),
            next_send: now,
            rate_limits: 0,
            steps: 0,
            baseline: None,
            correction_attempts: 0,
        };
        plan.advance(1);
        Ok(plan)
    }
    fn start(settings: &Value, lookup: Lookup, now: Instant) -> Result<Self, &'static str> {
        let id = settings["entity"].as_str().ok_or("Entité invalide")?;
        if !id.starts_with("light.") || !entity(id) {
            return Err("Entité invalide");
        }
        let direction = match settings["direction"].as_str().unwrap_or("up") {
            "up" => Direction::Up,
            "down" => Direction::Down,
            _ => return Err("Direction invalide"),
        };
        let mode = match &settings["mode"] {
            Value::Null => BrightnessMode::Keep,
            Value::String(s) if s == "keep" => BrightnessMode::Keep,
            Value::String(s) if s == "white" => BrightnessMode::White,
            _ => return Err("Mode invalide"),
        };
        let e = lookup.flatten().ok_or("État indisponible")?;
        let base = match e.state.to_ascii_lowercase().as_str() {
            "off" => 0,
            "on" => {
                let raw = e.attributes["brightness"]
                    .as_u64()
                    .filter(|n| *n <= 255)
                    .ok_or("Luminosité indisponible")?;
                ((raw * 100 + 127) / 255) as u8
            }
            _ => return Err("État indisponible"),
        };
        let color_temp_kelvin = match mode {
            BrightnessMode::Keep => None,
            BrightnessMode::White => resolve_white_kelvin(settings, &e),
        };
        let mut plan = Self {
            entity: id.to_owned(),
            direction,
            target: base as u32,
            min: 0,
            max: 100,
            step: settings["step"]
                .as_u64()
                .filter(|n| (1..=25).contains(n))
                .unwrap_or(1) as u32,
            temperature: false,
            color_temp_kelvin,
            sent: None,
            in_flight: false,
            held: true,
            hold: settings["hold"].as_bool() != Some(false),
            next_step: now + Duration::from_millis(250),
            next_send: now,
            rate_limits: 0,
            steps: 0,
            baseline: Some(if e.state.eq_ignore_ascii_case("off") {
                0
            } else {
                e.attributes["brightness"].as_u64().unwrap_or(0) as u8
            }),
            correction_attempts: 0,
        };
        plan.advance(1);
        Ok(plan)
    }
    fn advance(&mut self, multiplier: u8) {
        let step = self.step.saturating_mul(multiplier as u32);
        self.target = match self.direction {
            Direction::Up => self.target.saturating_add(step).min(self.max),
            Direction::Down => self.target.saturating_sub(step).max(self.min),
        };
    }
    fn at_bound(&self) -> bool {
        self.target
            == match self.direction {
                Direction::Up => self.max,
                Direction::Down => self.min,
            }
    }
    fn tick(&mut self, now: Instant) {
        if !self.held || !self.hold || self.at_bound() || now < self.next_step {
            return;
        }
        // Une seule progression par tick : aucun rattrapage en rafale après un blocage.
        self.steps += 1;
        self.advance([1, 2, 4, 8][self.steps.saturating_sub(1).min(3)]);
        self.next_step = now + Duration::from_millis(200);
    }
    fn ready(&self) -> bool {
        !self.in_flight && self.sent != Some(self.target)
    }
    fn can_send(&self, now: Instant) -> bool {
        self.ready() && now >= self.next_send
    }
    /// Après un POST de clic réussi (avant toute rampe de maintien) : la valeur 0–255
    /// relue est la vérité, même lorsque l'intégration arrondit autrement que HA.
    fn correct_tap(&mut self, observed: Option<u8>) {
        if self.temperature || self.steps != 0 || self.sent != Some(self.target) {
            return;
        }
        let (Some(before), Some(after)) = (self.baseline, observed) else {
            return;
        };
        let changed = match self.direction {
            Direction::Up => after > before,
            Direction::Down => after < before,
        };
        if changed || self.at_bound() || self.correction_attempts >= 5 {
            return;
        }
        // 0 est réservé au geste explicite vers OFF. Ne pas l'utiliser comme
        // cible d'une correction de quantification d'un appareil encore allumé.
        let next_target = match self.direction {
            Direction::Up => (self.target + 1).min(100),
            Direction::Down => self.target.saturating_sub(1).max(1),
        };
        if next_target == self.target {
            return;
        }
        self.correction_attempts += 1;
        self.target = next_target;
    }
    fn release(&mut self, now: Instant) -> bool {
        self.held = false;
        // Après un refus, abandonner la reprise ; après un succès, vider la dernière cible.
        now >= self.next_send && (self.ready() || self.in_flight)
    }
    fn complete(
        &mut self,
        now: Instant,
        result: Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        self.in_flight = false;
        match result {
            Ok(()) => {
                self.rate_limits = 0;
                self.next_send = now;
                Ok(())
            }
            Err("Trop de requêtes" | "Erreur temporaire") if self.rate_limits < 3 => {
                self.rate_limits += 1;
                self.sent = None; // le POST refusé n'a pas appliqué le pas initial
                self.next_send = now + Duration::from_secs(1 << (self.rate_limits - 1).min(1));
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}
fn color_temp_call(entity: &str, target: u32) -> (&'static str, Value) {
    (
        "/api/services/light/turn_on",
        json!({"entity_id":entity,"color_temp_kelvin":target}),
    )
}
fn brightness_call(
    entity: &str,
    target: u32,
    color_temp_kelvin: Option<u32>,
) -> (&'static str, Value) {
    if target == 0 {
        ("/api/services/light/turn_off", json!({"entity_id":entity}))
    } else if let Some(kelvin) = color_temp_kelvin {
        (
            "/api/services/light/turn_on",
            json!({"entity_id":entity,"brightness_pct":target,"color_temp_kelvin":kelvin}),
        )
    } else {
        (
            "/api/services/light/turn_on",
            json!({"entity_id":entity,"brightness_pct":target}),
        )
    }
}

// ------------------------------------------------------------ Cycle de thèmes / options

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CycleSource {
    Select,
    LightEffects,
    ScriptsScenes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CycleMode {
    Next,
    Prev,
    Random,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct CycleItem {
    value: String,
    label: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct CycleResolved {
    source: CycleSource,
    entity: String,
    items: Vec<CycleItem>,
    live_index: Option<usize>,
}
#[derive(Clone, Debug, PartialEq)]
struct CyclePending {
    path: &'static str,
    body: Value,
    item: String,
    label: String,
    index: usize,
    total: usize,
}
struct CycleState {
    last_item: Option<String>,
    last_index: Option<usize>,
    last_total: usize,
    last_label: String,
    pending: Option<CyclePending>,
    sent_item: Option<String>,
    in_flight: bool,
    next_send: Instant,
    rate_limits: u8,
    seed_counter: u64,
}
impl Default for CycleState {
    fn default() -> Self {
        Self {
            last_item: None,
            last_index: None,
            last_total: 0,
            last_label: String::new(),
            pending: None,
            sent_item: None,
            in_flight: false,
            next_send: Instant::now(),
            rate_limits: 0,
            seed_counter: 0,
        }
    }
}
fn cycle_source(settings: &Value) -> Result<CycleSource, &'static str> {
    match settings["source"].as_str() {
        None | Some("select") => Ok(CycleSource::Select),
        Some("light_effects") => Ok(CycleSource::LightEffects),
        Some("scripts_scenes") => Ok(CycleSource::ScriptsScenes),
        _ => Err("Source invalide"),
    }
}
fn cycle_mode(settings: &Value) -> Result<CycleMode, &'static str> {
    match settings["mode"].as_str() {
        None | Some("next") => Ok(CycleMode::Next),
        Some("prev") => Ok(CycleMode::Prev),
        Some("random") => Ok(CycleMode::Random),
        _ => Err("Mode invalide"),
    }
}
fn truncate_label(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
fn resolve_cycle(
    settings: &Value,
    lookup: &dyn Fn(&str) -> Lookup,
    all_entities: &[(String, Entity)],
) -> Result<CycleResolved, &'static str> {
    let source = cycle_source(settings)?;
    let _ = cycle_mode(settings)?;
    let explicit: Option<Vec<String>> = match settings.get("items") {
        None | Some(Value::Null) => None,
        Some(Value::Array(arr)) => {
            if arr.is_empty() {
                return Err("Liste vide");
            }
            let mut out = Vec::new();
            let mut seen = HashSet::new();
            for v in arr {
                if let Some(s) = v
                    .as_str()
                    .filter(|s| !s.is_empty() && s.chars().count() <= 128)
                {
                    if seen.insert(s.to_owned()) {
                        out.push(s.to_owned());
                        if out.len() == MAX_CYCLE {
                            break;
                        }
                    }
                }
            }
            if out.is_empty() {
                return Err("Liste vide");
            }
            Some(out)
        }
        Some(_) => return Err("Liste invalide"),
    };
    match source {
        CycleSource::Select | CycleSource::LightEffects => {
            let id = settings["entity"].as_str().ok_or("Entité invalide")?;
            let (domain_ok, attr) = match source {
                CycleSource::Select => (
                    id.starts_with("select.") || id.starts_with("input_select."),
                    "options",
                ),
                CycleSource::LightEffects => (id.starts_with("light."), "effect_list"),
                CycleSource::ScriptsScenes => unreachable!(),
            };
            if !domain_ok || !entity(id) {
                return Err("Entité invalide");
            }
            let live = lookup(id).flatten().ok_or("État indisponible")?;
            if live.state.eq_ignore_ascii_case("unavailable") {
                return Err("État indisponible");
            }
            let mut available = Vec::new();
            let mut avail_set = HashSet::new();
            if let Some(values) = live.attributes[attr].as_array() {
                for s in values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty() && s.chars().count() <= 128)
                {
                    if avail_set.insert(s.to_owned()) {
                        available.push(s.to_owned());
                    }
                }
            }
            let chosen: Vec<String> = match explicit {
                Some(list) => list
                    .into_iter()
                    .filter(|s| avail_set.contains(s))
                    .take(MAX_CYCLE)
                    .collect(),
                None => available.into_iter().take(MAX_CYCLE).collect(),
            };
            if chosen.is_empty() {
                return Err("Liste vide");
            }
            let items: Vec<CycleItem> = chosen
                .into_iter()
                .map(|v| CycleItem {
                    label: v.clone(),
                    value: v,
                })
                .collect();
            let live_val = match source {
                CycleSource::Select => (!live.state.is_empty()
                    && !live.state.eq_ignore_ascii_case("unknown")
                    && !live.state.eq_ignore_ascii_case("unavailable"))
                .then_some(live.state.as_str()),
                CycleSource::LightEffects => {
                    live.attributes["effect"].as_str().filter(|s| !s.is_empty())
                }
                CycleSource::ScriptsScenes => None,
            };
            let live_index = live_val.and_then(|v| items.iter().position(|it| it.value == v));
            Ok(CycleResolved {
                source,
                entity: id.to_owned(),
                items,
                live_index,
            })
        }
        CycleSource::ScriptsScenes => {
            let mut items = Vec::new();
            match explicit {
                Some(list) => {
                    for id in list {
                        if !(id.starts_with("script.") || id.starts_with("scene.")) || !entity(&id)
                        {
                            continue;
                        }
                        if let Some(Some(e)) = lookup(&id) {
                            if e.state.eq_ignore_ascii_case("unavailable") {
                                continue;
                            }
                            let label = e
                                .friendly_name()
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&id)
                                .chars()
                                .take(128)
                                .collect::<String>();
                            items.push(CycleItem { value: id, label });
                            if items.len() == MAX_CYCLE {
                                break;
                            }
                        }
                    }
                }
                None => {
                    let mut candidates: Vec<(&str, &Entity)> = all_entities
                        .iter()
                        .filter(|(id, e)| {
                            (id.starts_with("script.") || id.starts_with("scene."))
                                && entity(id)
                                && !e.state.eq_ignore_ascii_case("unavailable")
                        })
                        .map(|(id, e)| (id.as_str(), e))
                        .collect();
                    candidates.sort_by_key(|(id, _)| *id);
                    for (id, e) in candidates.into_iter().take(MAX_CYCLE) {
                        let label = e
                            .friendly_name()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(id)
                            .chars()
                            .take(128)
                            .collect::<String>();
                        items.push(CycleItem {
                            value: id.to_owned(),
                            label,
                        });
                    }
                }
            }
            if items.is_empty() {
                return Err("Liste vide");
            }
            Ok(CycleResolved {
                source,
                entity: String::new(),
                items,
                live_index: None,
            })
        }
    }
}
fn cycle_next_index(
    current: Option<usize>,
    len: usize,
    mode: CycleMode,
    wrap: bool,
    seed: u64,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match mode {
        CycleMode::Next => match current {
            None => Some(0),
            Some(i) if i + 1 < len => Some(i + 1),
            Some(_) if wrap => Some(0),
            Some(_) => Some(len - 1),
        },
        CycleMode::Prev => match current {
            None => Some(len - 1),
            Some(i) if i > 0 => Some(i - 1),
            Some(_) if wrap => Some(len - 1),
            Some(_) => Some(0),
        },
        CycleMode::Random => {
            if len == 1 {
                return Some(0);
            }
            match current {
                None => Some((seed as usize) % len),
                Some(cur) => {
                    let cur = cur.min(len - 1);
                    let pick = (seed as usize) % (len - 1);
                    Some(if pick >= cur { pick + 1 } else { pick })
                }
            }
        }
    }
}
fn cycle_call(
    source: CycleSource,
    entity_id: &str,
    item: &str,
) -> Result<(&'static str, Value), &'static str> {
    match source {
        CycleSource::Select => {
            if entity_id.starts_with("select.") && entity(entity_id) {
                Ok((
                    "/api/services/select/select_option",
                    json!({"entity_id": entity_id, "option": item}),
                ))
            } else if entity_id.starts_with("input_select.") && entity(entity_id) {
                Ok((
                    "/api/services/input_select/select_option",
                    json!({"entity_id": entity_id, "option": item}),
                ))
            } else {
                Err("Entité invalide")
            }
        }
        CycleSource::LightEffects => {
            if entity_id.starts_with("light.") && entity(entity_id) {
                Ok((
                    "/api/services/light/turn_on",
                    json!({"entity_id": entity_id, "effect": item}),
                ))
            } else {
                Err("Entité invalide")
            }
        }
        CycleSource::ScriptsScenes => {
            if item.starts_with("script.") && entity(item) {
                Ok(("/api/services/script/turn_on", json!({"entity_id": item})))
            } else if item.starts_with("scene.") && entity(item) {
                Ok(("/api/services/scene/turn_on", json!({"entity_id": item})))
            } else {
                Err("Entité invalide")
            }
        }
    }
}
impl CycleState {
    fn from_settings(settings: &Value) -> Self {
        let mut state = Self::default();
        state.last_item = settings["last_choice"]
            .as_str()
            .filter(|s| !s.is_empty() && s.chars().count() <= 128)
            .map(str::to_owned);
        state
    }
    fn press(
        &mut self,
        settings: &Value,
        lookup: &dyn Fn(&str) -> Lookup,
        all_entities: &[(String, Entity)],
        seed: u64,
    ) -> Result<CyclePending, &'static str> {
        let resolved = resolve_cycle(settings, lookup, all_entities)?;
        let mode = cycle_mode(settings)?;
        let wrap = settings["wrap"].as_bool().unwrap_or(true);
        let len = resolved.items.len();
        let local_idx = self
            .pending
            .as_ref()
            .and_then(|p| resolved.items.iter().position(|it| it.value == p.item))
            .or_else(|| {
                self.last_item
                    .as_ref()
                    .and_then(|v| resolved.items.iter().position(|it| &it.value == v))
            })
            .or_else(|| {
                self.last_item
                    .is_none()
                    .then_some(self.last_index)
                    .flatten()
                    .filter(|&i| i < len)
            });
        let current = if self.in_flight || self.pending.is_some() {
            local_idx.or(resolved.live_index)
        } else {
            resolved.live_index.or(local_idx)
        };
        let next_idx = cycle_next_index(current, len, mode, wrap, seed).ok_or("Liste vide")?;
        let chosen = &resolved.items[next_idx];
        let (path, body) = cycle_call(resolved.source, &resolved.entity, &chosen.value)?;
        let target = CyclePending {
            path,
            body,
            item: chosen.value.clone(),
            label: chosen.label.clone(),
            index: next_idx,
            total: len,
        };
        self.last_item = Some(chosen.value.clone());
        self.last_index = Some(next_idx);
        self.last_total = len;
        self.last_label = chosen.label.clone();
        self.pending = Some(target.clone());
        Ok(target)
    }
    fn can_send(&self, now: Instant) -> bool {
        !self.in_flight && self.pending.is_some() && now >= self.next_send
    }
    fn take_send(&mut self) -> Option<(&'static str, Value)> {
        let p = self.pending.as_ref()?;
        self.in_flight = true;
        self.sent_item = Some(p.item.clone());
        Some((p.path, p.body.clone()))
    }
    fn complete(
        &mut self,
        now: Instant,
        result: Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        self.in_flight = false;
        let sent = self.sent_item.take();
        match result {
            Ok(()) => {
                self.rate_limits = 0;
                self.next_send = now;
                if self.pending.as_ref().map(|p| p.item.as_str()) == sent.as_deref() {
                    self.pending = None;
                }
                Ok(())
            }
            Err("Trop de requêtes" | "Erreur temporaire") if self.rate_limits < 3 => {
                self.rate_limits += 1;
                let delay_ms = (250u64 << (self.rate_limits - 1)).min(2000);
                self.next_send = now + Duration::from_millis(delay_ms);
                Ok(())
            }
            Err(e) => {
                self.pending = None;
                self.rate_limits = 0;
                Err(e)
            }
        }
    }
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
fn entity(s: &str) -> bool {
    rule::valid_entity_id(s)
}
fn is_segment_entity(id: &str, name: &str) -> bool {
    if id.to_ascii_lowercase().contains("_segment_") {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("segment") {
        let before_ok = pos == 0 || !rest.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after = &rest[pos + "segment".len()..];
        if before_ok {
            let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if trimmed.len() < after.len()
                && trimmed.bytes().next().is_some_and(|b| b.is_ascii_digit())
            {
                return true;
            }
        }
        rest = after;
    }
    false
}
fn endpoint(base: &str, path: &str) -> Result<Url, &'static str> {
    let mut url = Url::parse(base.trim()).map_err(|_| "URL invalide")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("URL invalide");
    }
    if url.path() != "/" {
        return Err("URL : utiliser la racine du serveur");
    }
    url.set_path(path);
    Ok(url)
}
/// Réglages d'une touche conservés tels quels (anciens `url`/`refresh` inclus : aucune perte au retour en 1.0.x).
fn safe_settings(settings: &Value) -> Value {
    let text = |k: &str| settings[k].as_str().unwrap_or("").to_owned();
    json!({"url": text("url"), "entity": text("entity"), "domain": text("domain"), "service": text("service"),
        "data": text("data"), "command": text("command"), "group": text("group"), "refresh": settings["refresh"].as_u64().unwrap_or(10).clamp(2, 300),
        "insecure": settings["insecure"].as_bool().unwrap_or(false),
        "attribute": text("attribute"), "op": text("op"), "value": text("value"),
        "hold_seconds": settings["hold_seconds"].clone(), "fire_at_start": settings["fire_at_start"].as_bool().unwrap_or(false)})
}
#[cfg(test)]
fn service_body(settings: &Value) -> Result<Value, &'static str> {
    let id = settings["entity"].as_str().unwrap_or("");
    service_body_for(settings, &[id.to_owned()])
}
/// Corps d'appel pour une ou plusieurs entités (groupe). Chaque identifiant est validé ;
/// une seule entité reste une chaîne (comportement inchangé des touches existantes), plusieurs
/// donnent un tableau que Home Assistant accepte tel quel.
fn service_body_for(settings: &Value, ids: &[String]) -> Result<Value, &'static str> {
    if ids.is_empty() || ids.len() > MAX_MEMBERS {
        return Err("Groupe invalide");
    }
    let mut unique: Vec<&str> = Vec::new();
    for id in ids {
        if !entity(id) {
            return Err("Entité invalide");
        }
        if !unique.contains(&id.as_str()) {
            unique.push(id);
        }
    }
    let text = settings["data"].as_str().unwrap_or("").trim();
    let mut body: Value = if text.is_empty() {
        json!({})
    } else {
        serde_json::from_str(text).map_err(|_| "JSON invalide")?
    };
    let obj = body.as_object_mut().ok_or("JSON objet requis")?;
    // La cible choisie dans l'inspecteur prime toujours sur les données avancées.
    obj.insert(
        "entity_id".into(),
        if unique.len() == 1 {
            json!(unique[0])
        } else {
            json!(unique)
        },
    );
    Ok(body)
}
/// Cibles d'une touche : le groupe enregistré s'il est choisi, sinon l'entité unique.
fn resolve_targets(settings: &Value, groups: &[Group]) -> Result<Vec<String>, &'static str> {
    let group = settings["group"].as_str().unwrap_or("");
    if !group.is_empty() {
        return groups
            .iter()
            .find(|g| g.id == group)
            .map(|g| g.entities.clone())
            .ok_or("Groupe introuvable");
    }
    let id = settings["entity"].as_str().unwrap_or("");
    if entity(id) {
        Ok(vec![id.to_owned()])
    } else {
        Err("Entité invalide")
    }
}
type Lookup = Option<Option<Entity>>;
#[derive(Debug, PartialEq)]
enum GroupState {
    /// Home Assistant non connecté : aucun état fiable.
    Offline,
    /// Connecté mais aucune entité du groupe n'existe.
    Missing,
    On,
    Off,
}
/// Sémantique de groupe : au moins une entité allumée (`on`) → le groupe est « on ».
fn group_state(states: &[Lookup]) -> GroupState {
    if states.is_empty() || states.iter().any(Option::is_none) {
        return GroupState::Offline;
    }
    if states.iter().flatten().all(Option::is_none) {
        return GroupState::Missing;
    }
    if states.iter().flatten().flatten().any(|e| e.state == "on") {
        GroupState::On
    } else {
        GroupState::Off
    }
}
/// Basculer un groupe : au moins une allumée → tout éteindre, sinon tout allumer.
fn group_toggle_service(states: &[Lookup]) -> Result<&'static str, &'static str> {
    match group_state(states) {
        GroupState::Offline => Err("États indisponibles"),
        GroupState::Missing => Err("Entités introuvables"),
        GroupState::On => Ok("turn_off"),
        GroupState::Off => Ok("turn_on"),
    }
}
/// Ce que la touche doit envoyer : cibles et, pour une bascule de groupe, le service décidé
/// d'après les états actuels (domaine `homeassistant` : fonctionne pour des domaines mélangés).
#[derive(Debug, PartialEq)]
struct Plan {
    ids: Vec<String>,
    domain_service: Option<(&'static str, &'static str)>,
}
/// Touche « Basculer une entité » (1.2.1) : `command` = identifiant du préréglage choisi dans
/// l'inspecteur. Absent ou `toggle` = basculement historique (les éventuels domain/service
/// résiduels des anciennes touches sont ignorés) ; toute autre valeur = appel du service
/// domain/service enregistré avec le préréglage.
fn toggle_runs_service(settings: &Value) -> bool {
    let command = settings["command"].as_str().unwrap_or("").trim();
    !command.is_empty() && command != "toggle"
}
/// Chemin d'API et corps de la requête pour une touche Basculer / Appeler un service.
fn service_call(job: Job, settings: &Value, plan: &Plan) -> Result<(String, Value), &'static str> {
    let body = service_body_for(settings, &plan.ids)?;
    if job == Job::Toggle && !toggle_runs_service(settings) {
        let path = match plan.domain_service {
            Some((d, svc)) => format!("/api/services/{d}/{svc}"),
            None => "/api/services/homeassistant/toggle".to_owned(),
        };
        return Ok((path, body));
    }
    let (mut domain, mut service) = (
        settings["domain"].as_str().unwrap_or(""),
        settings["service"].as_str().unwrap_or(""),
    );
    if !identifier(domain) || !identifier(service) {
        return Err("Service invalide");
    }
    if let Some((d, svc)) = plan.domain_service {
        (domain, service) = (d, svc);
    }
    Ok((format!("/api/services/{domain}/{service}"), body))
}
fn plan(
    job: Job,
    settings: &Value,
    groups: &[Group],
    lookup: &dyn Fn(&str) -> Lookup,
) -> Result<Plan, &'static str> {
    let ids = resolve_targets(settings, groups)?;
    let is_group = !settings["group"].as_str().unwrap_or("").is_empty();
    let toggle = match job {
        Job::Toggle => !toggle_runs_service(settings),
        Job::Service => {
            settings["domain"].as_str() == Some("homeassistant")
                && settings["service"].as_str() == Some("toggle")
        }
        Job::Test | Job::Scene => false,
    };
    let domain_service = if is_group && toggle {
        let states: Vec<Lookup> = ids.iter().map(|id| lookup(id)).collect();
        Some(("homeassistant", group_toggle_service(&states)?))
    } else {
        None
    };
    Ok(Plan {
        ids,
        domain_service,
    })
}
fn scene_call(
    settings: &Value,
    lookup: &dyn Fn(&str) -> Lookup,
) -> Result<(String, Value), &'static str> {
    let id = settings["entity"].as_str().ok_or("Entité invalide")?;
    if !entity(id) {
        return Err("Entité invalide");
    }
    let (path, attribute) = match settings["kind"].as_str() {
        Some("light_effect") if id.starts_with("light.") => (
            "/api/services/light/turn_on",
            Some(("effect", "effect_list")),
        ),
        Some("select_option") if id.starts_with("select.") => (
            "/api/services/select/select_option",
            Some(("option", "options")),
        ),
        Some("select_option") if id.starts_with("input_select.") => (
            "/api/services/input_select/select_option",
            Some(("option", "options")),
        ),
        Some("scene") if id.starts_with("scene.") => ("/api/services/scene/turn_on", None),
        _ => return Err("Source invalide"),
    };
    let live = lookup(id).flatten().ok_or("État indisponible")?;
    if live.state.eq_ignore_ascii_case("unavailable")
        || (live.state.eq_ignore_ascii_case("unknown")
            && !id.starts_with("select.")
            && !id.starts_with("input_select."))
    {
        return Err("État indisponible");
    }
    let mut body = json!({"entity_id": id});
    if let Some((field, list)) = attribute {
        let choice = settings[field]
            .as_str()
            .filter(|s| !s.is_empty() && s.chars().count() <= 128)
            .ok_or("Choix invalide")?;
        let available = live.attributes[list]
            .as_array()
            .is_some_and(|values| values.iter().any(|value| value.as_str() == Some(choice)));
        if !available {
            return Err("Choix indisponible");
        }
        body[field] = json!(choice);
    }
    Ok((path.to_owned(), body))
}

/// Session liée exclusivement à la touche encore visible ; les IDs ne portent jamais de commande.
struct FolderSession {
    id: String,
    choices: Vec<Value>,
}
impl FolderSession {
    fn choice(&self, payload: &Value) -> Result<&Value, &'static str> {
        if payload["folderId"].as_str() != Some(&self.id) {
            return Err("Dossier périmé");
        }
        let item = payload["itemId"].as_str().ok_or("Choix invalide")?;
        let index = item.parse::<usize>().map_err(|_| "Choix invalide")?;
        if item != index.to_string() || payload["index"].as_u64() != Some(index as u64) {
            return Err("Choix invalide");
        }
        self.choices.get(index).ok_or("Choix invalide")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FavoritesMode {
    All,
    First,
    Only,
}
fn parse_folder_favorites(settings: &Value) -> Result<(Vec<String>, FavoritesMode), &'static str> {
    let mut favorites = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = settings["favorites"].as_array() {
        for v in arr
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty() && s.chars().count() <= 128)
        {
            if seen.insert(v.to_owned()) {
                favorites.push(v.to_owned());
                if favorites.len() == MAX_FOLDER {
                    break;
                }
            }
        }
    }
    let mode = match settings.get("favorites_mode").and_then(Value::as_str) {
        Some("favorites_only") => FavoritesMode::Only,
        Some("favorites_first") => FavoritesMode::First,
        Some("all") => FavoritesMode::All,
        None if !favorites.is_empty() => FavoritesMode::Only,
        None => FavoritesMode::All,
        Some(_) => return Err("Mode favoris invalide"),
    };
    Ok((favorites, mode))
}
fn choice_key(choice: &Value) -> &str {
    choice["effect"]
        .as_str()
        .or_else(|| choice["option"].as_str())
        .or_else(|| choice["entity"].as_str())
        .unwrap_or("")
}
fn apply_folder_favorites(
    choices: Vec<Value>,
    favorites: &[String],
    mode: FavoritesMode,
) -> Vec<Value> {
    let mut out = match mode {
        FavoritesMode::All => choices,
        FavoritesMode::Only => {
            let mut ordered = Vec::new();
            for fav in favorites {
                if let Some(choice) = choices.iter().find(|c| choice_key(c) == fav) {
                    ordered.push(choice.clone());
                }
            }
            ordered
        }
        FavoritesMode::First => {
            let mut ordered = Vec::new();
            let mut used = HashSet::new();
            for fav in favorites {
                if let Some((idx, choice)) = choices
                    .iter()
                    .enumerate()
                    .find(|(_, c)| choice_key(c) == fav)
                {
                    if used.insert(idx) {
                        ordered.push(choice.clone());
                    }
                }
            }
            for (idx, choice) in choices.into_iter().enumerate() {
                if !used.contains(&idx) {
                    ordered.push(choice);
                }
            }
            ordered
        }
    };
    out.truncate(MAX_FOLDER);
    out
}
fn folder_choices(
    settings: &Value,
    lookup: &dyn Fn(&str) -> Lookup,
    scenes: &[(String, Entity)],
) -> Result<Vec<Value>, &'static str> {
    let (favorites, fav_mode) = parse_folder_favorites(settings)?;
    let mut choices = Vec::new();
    match settings["kind"].as_str() {
        Some("light_effect" | "select_option") => {
            let id = settings["entity"].as_str().ok_or("Source invalide")?;
            let is_light = settings["kind"] == "light_effect";
            let (domain_ok, attr) = if is_light {
                (id.starts_with("light."), "effect_list")
            } else {
                (
                    id.starts_with("select.") || id.starts_with("input_select."),
                    "options",
                )
            };
            if !domain_ok || !entity(id) {
                return Err("Source invalide");
            }
            let live = lookup(id).flatten().ok_or("Source indisponible")?;
            if live.state.eq_ignore_ascii_case("unavailable")
                || (is_light && live.state.eq_ignore_ascii_case("unknown"))
            {
                return Err("Source indisponible");
            }
            let current_active = if is_light {
                live.state
                    .eq_ignore_ascii_case("on")
                    .then(|| live.attributes["effect"].as_str())
                    .flatten()
            } else {
                Some(live.state.as_str())
            };
            let mut seen = HashSet::new();
            if let Some(values) = live.attributes[attr].as_array() {
                for value in values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty() && s.chars().count() <= 128)
                {
                    if seen.insert(value.to_owned()) {
                        let mut choice = json!({"kind":settings["kind"], "entity":id});
                        choice[if is_light { "effect" } else { "option" }] = json!(value);
                        if current_active == Some(value) {
                            choice["active"] = json!(true);
                        }
                        choices.push(choice);
                    }
                }
            }
        }
        Some("scene") => {
            let ids: Vec<String> = if let Some(explicit) =
                settings["entities"].as_array().filter(|v| !v.is_empty())
            {
                explicit
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|id| id.starts_with("scene.") && entity(id))
                    .map(str::to_owned)
                    .collect()
            } else {
                let prefix = settings["prefix"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
                    .ok_or("Préfixe invalide")?;
                let prefix = prefix.strip_prefix("scene.").unwrap_or(prefix);
                if prefix.is_empty() {
                    return Err("Préfixe invalide");
                }
                scenes
                    .iter()
                    .filter(|(id, _)| {
                        id.strip_prefix("scene.")
                            .is_some_and(|s| s.starts_with(prefix))
                    })
                    .map(|(id, _)| id.clone())
                    .collect()
            };
            let mut ids = ids;
            ids.sort();
            ids.dedup();
            for id in ids {
                if !id.starts_with("scene.") || !entity(&id) {
                    continue;
                }
                if let Some(Some(e)) = lookup(&id) {
                    if matches!(
                        e.state.to_ascii_lowercase().as_str(),
                        "unknown" | "unavailable"
                    ) {
                        continue;
                    }
                    let label = e
                        .friendly_name()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&id)
                        .chars()
                        .take(128)
                        .collect::<String>();
                    choices.push(json!({"kind":"scene", "entity":id, "label":label}));
                }
            }
        }
        _ => return Err("Type de dossier invalide"),
    }
    let choices = apply_folder_favorites(choices, &favorites, fav_mode);
    if choices.is_empty() {
        return Err("Aucun choix disponible");
    }
    Ok(choices)
}
fn folder_payload(ctx: &str, id: &str, choices: &[Value]) -> Value {
    let items: Vec<Value> = choices
        .iter()
        .enumerate()
        .map(|(i, choice)| {
            let label = choice["label"]
                .as_str()
                .or_else(|| choice["effect"].as_str())
                .or_else(|| choice["option"].as_str())
                .unwrap_or("");
            let active = choice["active"].as_bool().unwrap_or(false);
            json!({"id":i.to_string(), "label":label, "active":active})
        })
        .collect();
    let title = match choices.first().and_then(|c| c["kind"].as_str()) {
        Some("light_effect") => "Effets lumineux",
        Some("select_option") => "Options",
        _ => "Scènes",
    };
    json!({"event":"novydeckOpenFolder", "context":ctx, "payload":{
        "folderId":id, "title":title, "closeOnSelect":true, "maxItems":MAX_FOLDER, "items":items
    }})
}

/// Indices pour les actions prédéfinies de l'inspecteur (1.2.0) : options d'une liste, modes
/// de climatisation, bornes d'un nombre. Valeurs bornées et filtrées ; rien d'autre n'est relayé.
fn preset_hints(domain: &str, e: &Entity) -> Vec<(&'static str, Value)> {
    let texts = |key: &str| -> Option<Value> {
        let list: Vec<Value> = e.attributes[key]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty() && s.chars().count() <= 128)
            .take(200)
            .map(|s| json!(s))
            .collect();
        (!list.is_empty()).then_some(Value::Array(list))
    };
    let number = |key: &str| {
        e.attributes[key]
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| json!(n))
    };
    let mut out = Vec::new();
    match domain {
        "light" => {
            out.extend(texts("effect_list").map(|v| ("effect_list", v)));
            out.extend(texts("supported_color_modes").map(|v| ("supported_color_modes", v)));
            out.extend(number("min_color_temp_kelvin").map(|v| ("min_color_temp_kelvin", v)));
            out.extend(number("max_color_temp_kelvin").map(|v| ("max_color_temp_kelvin", v)));
            out.extend(number("color_temp_kelvin").map(|v| ("color_temp_kelvin", v)));
            out.extend(number("brightness").map(|v| ("brightness", v)));
        }
        "select" | "input_select" => out.extend(texts("options").map(|v| ("options", v))),
        "climate" => out.extend(texts("hvac_modes").map(|v| ("hvac_modes", v))),
        "number" | "input_number" => {
            out.extend(number("min").map(|v| ("min", v)));
            out.extend(number("max").map(|v| ("max", v)));
            out.extend(number("step").map(|v| ("step", v)));
        }
        _ => {}
    }
    out
}
fn state_label(e: &Entity) -> String {
    let unit = e.unit();
    format!(
        "{}{}{}",
        e.state.chars().take(16).collect::<String>(),
        if unit.is_empty() { "" } else { " " },
        unit.chars().take(8).collect::<String>()
    )
}

// ------------------------------------------------------------ migration 1.0.x → 1.1

/// URL et option TLS étaient par touche en 1.0.x : on collecte les origines vues, sans rien
/// appliquer. Une seule origine distincte devient une suggestion que seule `saveConnection`
/// (action de l'utilisateur) peut appliquer. Les réglages des touches restent intacts.
fn observed(key_settings: &Value) -> Option<(String, Config)> {
    let candidate = Config::from_value(key_settings);
    if !candidate.configured() || endpoint(&candidate.url, "/").is_err() {
        return None;
    }
    Some((origin_of(&candidate.url).ok()?, candidate))
}
fn suggestion(config: &Config, seen: &HashMap<String, Config>) -> Option<Config> {
    if config.configured() || seen.len() != 1 {
        return None;
    }
    seen.values().next().cloned()
}

// ------------------------------------------------------------ REST (actions)

fn http(insecure: bool) -> Result<Http, &'static str> {
    Http::builder()
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .redirect(Policy::none())
        .danger_accept_invalid_certs(insecure)
        .build()
        .map_err(|_| "Client HTTP indisponible")
}
fn request(config: &Config, secret: &Secret, path: &str, body: Value) -> Result<(), &'static str> {
    let url = endpoint(&config.url, path)?;
    // Refus avant tout accès réseau : le jeton ne part que vers son origine liée.
    let token = secret.token_for(&config.url)?;
    if config.insecure && !url_is_local(&config.url) {
        return Err(INSECURE_REFUSED);
    }
    let response = http(config.insecure)?
        .post(url)
        .bearer_auth(token)
        .json(&body)
        .send()
        .map_err(|_| "Hors ligne")?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        401 | 403 => Err("Accès refusé"),
        429 => Err("Trop de requêtes"),
        500..=503 => Err("Erreur temporaire"),
        _ => Err("Erreur serveur"),
    }
}

fn read_brightness(config: &Config, secret: &Secret, entity: &str) -> Option<u8> {
    // L'identifiant a déjà été validé par start ; encoder les caractères hors chemin
    // pour ne jamais changer d'origine ou interroger un autre endpoint.
    if !entity.starts_with("light.")
        || !entity
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_')
    {
        return None;
    }
    let url = endpoint(&config.url, &format!("/api/states/{entity}")).ok()?;
    let token = secret.token_for(&config.url).ok()?;
    if config.insecure && !url_is_local(&config.url) {
        return None;
    }
    let response = http(config.insecure)
        .ok()?
        .get(url)
        .bearer_auth(token)
        .send()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let value: Value = response.json().ok()?;
    if value["entity_id"].as_str() != Some(entity) {
        return None;
    }
    let state = value["state"].as_str()?;
    if state.eq_ignore_ascii_case("off") {
        return Some(0);
    }
    if !state.eq_ignore_ascii_case("on") {
        return None;
    }
    value["attributes"]["brightness"]
        .as_u64()
        .filter(|n| *n <= 255)
        .map(|n| n as u8)
}

// ------------------------------------------------------------ État automatique

#[derive(Debug, PartialEq, Eq)]
enum Out {
    State(Option<bool>),
    Trigger { edge: &'static str, initial: bool },
}
struct Auto {
    rule: Result<Rule, &'static str>,
    machine: Machine,
    /// Dernier état publié : `None` = rien publié ; `Some(None)` = « inconnu » publié.
    published: Option<Option<bool>>,
    /// Après une modification des réglages : pas de déclenchement « au démarrage ».
    suppress_initial: bool,
}
impl Auto {
    fn new(settings: &Value) -> Self {
        Self {
            rule: Rule::from_settings(settings),
            machine: Machine::default(),
            published: None,
            suppress_initial: false,
        }
    }
    /// `lookup` : `None` = déconnecté ; `Some(None)` = entité absente.
    fn step(&mut self, now: Instant, lookup: Option<Option<Entity>>) -> Vec<Out> {
        let mut out = Vec::new();
        let state = match &self.rule {
            Err(_) => None,
            Ok(rule) => {
                let value = lookup
                    .as_ref()
                    .and_then(|e| e.as_ref())
                    .map(|e| e.value(&rule.attribute));
                let reading = match &value {
                    None => Reading::Unknown,
                    Some(v) => Reading::Known(v.as_deref()),
                };
                let edge = self.machine.step(rule, now, reading);
                let state = self.machine.state(reading);
                if state != self.published.flatten() || self.published.is_none() {
                    out.push(Out::State(state));
                    self.published = Some(state);
                }
                match edge {
                    Some(Edge::Active { initial }) if !(initial && self.suppress_initial) => out
                        .push(Out::Trigger {
                            edge: "active",
                            initial,
                        }),
                    Some(Edge::Inactive) => out.push(Out::Trigger {
                        edge: "inactive",
                        initial: false,
                    }),
                    _ => {}
                }
                return out;
            }
        };
        if self.published != Some(state) {
            out.push(Out::State(state));
            self.published = Some(state);
        }
        out
    }
}

// ------------------------------------------------------------ plugin

#[derive(Clone, Copy, Debug, PartialEq)]
enum Job {
    Test,
    Toggle,
    Service,
    Scene,
}
struct Reply {
    context: String,
    job: Job,
    result: Result<usize, String>,
}
struct BrightReply {
    context: String,
    sequence: u64,
    result: Result<(), &'static str>,
    observed: Option<u8>,
}
struct CycleReply {
    context: String,
    sequence: u64,
    result: Result<(), &'static str>,
}
struct Key {
    action: String,
    settings: Value,
    brightness: Option<Brightness>,
    cycle: Option<CycleState>,
    folder: Option<FolderSession>,
    pending: bool,
    /// Dernier libellé reçu/affiché (erreur d'action ou état en direct).
    label: String,
    auto: Option<Auto>,
}
/// Durée du passage d'une valeur à l'autre.
const FLIP: f32 = 0.45;
struct Shown {
    now: faces::Reading,
    before: Option<faces::Reading>,
    at: Instant,
    dirty: bool,
}
struct Home {
    keys: HashMap<String, Key>,
    inspectors: HashSet<String>,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    bright_tx: Sender<BrightReply>,
    bright_rx: Receiver<BrightReply>,
    bright_active: Option<u64>,
    bright_sequence: u64,
    cycle_tx: Sender<CycleReply>,
    cycle_rx: Receiver<CycleReply>,
    cycle_active: Option<u64>,
    cycle_sequence: u64,
    folder_sequence: u64,
    config: Config,
    vault: Arc<dyn Vault>,
    /// Écriture de `config.json` (injectable : hors Windows les tests n'ont pas de dossier de données).
    persist: fn(&Config) -> Result<(), &'static str>,
    /// Groupes d'entités partagés par toutes les touches (`groups.json`).
    groups: Vec<Group>,
    persist_groups: fn(&[Group]) -> Result<(), &'static str>,
    has_token: bool,
    /// Jeton présent mais lié à une autre adresse que la connexion courante.
    mismatch: bool,
    /// Origines vues dans d'anciens réglages de touche (1.0.x), jamais appliquées seules.
    seen: HashMap<String, Config>,
    /// Dernier refus de `saveConnection`, affiché par l'inspecteur.
    save_error: String,
    monitor: Monitor,
    /// Latest observed HA brightness/state per context, even when the visible label is unchanged.
    observed_brightness: HashMap<String, Value>,
    /// Touches « Afficher un état » : ce qui est à l'écran, et la valeur qu'il remplace.
    shown: HashMap<String, Shown>,
    plugin_states: plugin_states::Publisher,
    last_status: String,
    last_tick: Instant,
}
impl Home {
    fn with(config: Config, monitor: Monitor, vault: Arc<dyn Vault>) -> Self {
        let (tx, rx) = mpsc::channel();
        let (bright_tx, bright_rx) = mpsc::channel();
        let (cycle_tx, cycle_rx) = mpsc::channel();
        Self {
            keys: HashMap::new(),
            inspectors: HashSet::new(),
            tx,
            rx,
            bright_tx,
            bright_rx,
            bright_active: None,
            bright_sequence: 0,
            cycle_tx,
            cycle_rx,
            cycle_active: None,
            cycle_sequence: 0,
            folder_sequence: 0,
            config,
            vault,
            persist: store_config,
            groups: Vec::new(),
            persist_groups: store_groups,
            has_token: false,
            mismatch: false,
            seen: HashMap::new(),
            save_error: String::new(),
            monitor,
            observed_brightness: HashMap::new(),
            shown: HashMap::new(),
            plugin_states: plugin_states::Publisher::default(),
            last_status: String::new(),
            last_tick: Instant::now(),
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        let mut home = Self::with(load_config(), Monitor::spawn(), Arc::new(DpapiVault));
        home.groups = load_groups();
        home.reconfigure();
        home
    }
}

fn status_code(
    config: &Config,
    has_token: bool,
    mismatch: bool,
    suggested: bool,
    status: &Status,
) -> &'static str {
    if !config.configured() {
        if suggested {
            "suggestion"
        } else {
            "not_configured"
        }
    } else if mismatch {
        "token_mismatch"
    } else if !has_token {
        "no_token"
    } else {
        match status {
            Status::Connected => "connected",
            Status::AuthFailed(_) => "auth_failed",
            Status::Reconnecting { .. } => "reconnecting",
            Status::Connecting | Status::Disabled => "connecting",
        }
    }
}
fn status_message(code: &str, status: &Status) -> String {
    match (code, status) {
        ("not_configured", _) => "Configure l'URL et le jeton dans les réglages du plugin".into(),
        ("suggestion", _) => {
            "Adresse détectée dans d'anciens réglages : vérifiez-la puis enregistrez la connexion"
                .into()
        }
        ("token_mismatch", _) => MISMATCH.into(),
        ("no_token", _) => {
            "Enregistre le jeton d'accès Home Assistant dans les réglages du plugin".into()
        }
        ("auth_failed", Status::AuthFailed(m)) => m.clone(),
        ("reconnecting", Status::Reconnecting { error, .. }) => error.clone(),
        ("connecting", _) => "Connexion à Home Assistant…".into(),
        _ => String::new(),
    }
}

impl Home {
    /// Lit le secret ; un secrets.bin 1.1.0 (jeton seul) est lié une fois à l'origine courante.
    fn load_secret(&self) -> Option<Secret> {
        let mut secret = self.vault.load().ok().flatten()?;
        if secret.origin.is_none() && self.config.configured() {
            if let Ok(origin) = origin_of(&self.config.url) {
                secret.origin = Some(origin);
                let _ = self.vault.save(&secret);
            }
        }
        Some(secret)
    }
    /// Applique URL/jeton courants à la connexion unique (jamais d'accès réseau ici).
    fn reconfigure(&mut self) {
        self.bright_active = None;
        for key in self.keys.values_mut() {
            key.folder = None;
            key.brightness = None;
        }
        let secret = self.load_secret();
        self.has_token = secret.is_some();
        self.mismatch = false;
        let mut settings = None;
        if let Some(secret) = secret {
            if self.config.configured() && endpoint(&self.config.url, "/").is_ok() {
                match secret.token_for(&self.config.url) {
                    Ok(token) => {
                        settings = Some(Settings {
                            url: self.config.url.clone(),
                            token: token.to_owned(),
                            insecure: self.config.insecure,
                            bound_origin: secret.origin.clone().unwrap_or_default(),
                        })
                    }
                    Err(_) => self.mismatch = true,
                }
            }
        }
        self.monitor.configure(settings);
    }
    /// Enregistre une origine vue dans un ancien réglage de touche (aucune application).
    fn observe(&mut self, key_settings: &Value) {
        if self.config.configured() {
            return;
        }
        if let Some((origin, config)) = observed(key_settings) {
            self.seen.entry(origin).or_insert(config);
        }
    }
    /// Action de l'utilisateur : enregistre l'adresse et lie/invalide le jeton en conséquence.
    fn save_connection(&mut self, payload: &Value, with_url: bool) -> Result<(), &'static str> {
        let config = if with_url {
            Config::from_value(payload)
        } else {
            self.config.clone()
        };
        if config.configured() && endpoint(&config.url, "/").is_err() {
            return Err("URL invalide");
        }
        if config.insecure && config.configured() && !url_is_local(&config.url) {
            return Err(INSECURE_REFUSED);
        }
        let value = payload["token"].as_str().unwrap_or("");
        let provided = (!value.is_empty()
            && value.len() <= 8_192
            && !value.contains('\n')
            && !value.contains('\r'))
        .then_some(value);
        let origin = if config.configured() {
            origin_of(&config.url).ok()
        } else {
            None
        };
        let current = self.vault.load().ok().flatten();
        match plan_secret(current.as_ref(), origin.as_deref(), provided) {
            SecretPlan::Keep => {}
            SecretPlan::Replace(secret) => self.vault.save(&secret)?,
            SecretPlan::Clear => self.vault.clear()?,
        }
        if config != self.config {
            (self.persist)(&config)?;
            self.config = config;
        }
        Ok(())
    }
    fn status_payload(&self) -> Value {
        let status = self.monitor.status();
        let suggested = suggestion(&self.config, &self.seen);
        let code = status_code(
            &self.config,
            self.has_token,
            self.mismatch,
            suggested.is_some(),
            &status,
        );
        let cleartext = if !is_cleartext(&self.config.url) {
            "none"
        } else if url_is_local(&self.config.url) {
            "local"
        } else {
            "public"
        };
        let mut payload = json!({"type":"status", "code":code, "message":status_message(code, &status), "connected":code == "connected",
            "configured":self.config.configured(), "hasToken":self.has_token && !self.mismatch,
            "tokenMismatch":self.mismatch, "cleartext":cleartext,
            "insecureRefused": self.config.insecure && self.config.configured() && !url_is_local(&self.config.url),
            "saveError":self.save_error,
            "url":self.config.url, "insecure":self.config.insecure});
        if let Some(s) = suggested {
            payload["suggestion"] = json!({"url":s.url, "insecure":s.insecure});
        }
        payload
    }
    fn send_status(&self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        sdk.inspector(ctx, self.status_payload())
    }
    fn list_payload(&self) -> Value {
        let status = self.monitor.status();
        let code = status_code(&self.config, self.has_token, self.mismatch, false, &status);
        if code != "connected" {
            return json!({"op":"list", "type":"list", "status":"error", "code":code, "message":status_message(code, &status), "entities":[]});
        }
        let device_ids = self.monitor.device_ids();
        let entities: Vec<Value> = self
            .monitor
            .entity_list()
            .into_iter()
            .filter(|(id, e)| entity(id) && !is_segment_entity(id, e.friendly_name().unwrap_or("")))
            .take(MAX_LIST)
            .map(|(id, e)| {
                let name = e.friendly_name().filter(|n| !n.is_empty()).unwrap_or(&id).to_owned();
                let domain = id.split('.').next().unwrap_or("").to_owned();
                let mut item = json!({"id":id, "name":name, "domain":domain, "state":e.state.chars().take(64).collect::<String>(), "unit":e.unit()});
                if let Some(di) = device_ids.get(&id) {
                    item["device_id"] = json!(di);
                }
                for (k, v) in preset_hints(&domain, &e) {
                    item[k] = v;
                }
                item
            })
            .collect();
        json!({"op":"list", "type":"list", "status":"ok", "code":"ok", "message":"", "entities":entities})
    }
    /// Ce que montre une touche « Afficher un état ».
    fn reading(&self, key: &Key) -> faces::Reading {
        let id = key.settings["entity"].as_str().unwrap_or("");
        let entity = self.monitor.lookup(id).flatten();
        // Une réponse d'erreur, un groupe ou une connexion coupée : le texte tel quel.
        let Some(e) = entity.filter(|e| key.label.is_empty() || key.label == state_label(e)) else {
            return faces::Reading {
                name: tr("État", "State").into(),
                value: if key.label.is_empty() {
                    "…".into()
                } else {
                    key.label.clone()
                },
                ..Default::default()
            };
        };
        let name = e.friendly_name().filter(|name| !name.is_empty());
        let (value, lit) = readable_state(&e.state);
        faces::Reading {
            name: name.unwrap_or(id).chars().take(60).collect(),
            value: value.chars().take(16).collect(),
            unit: e.unit().chars().take(8).collect(),
            lit,
        }
    }
    fn draw(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        if let Some(key) = self.keys.get(ctx) {
            if key.action == AUTO {
                return Ok(());
            }
            if key.action == SENSOR {
                let now = self.reading(key);
                let before = self.shown.get(ctx).map(|shown| shown.now.clone());
                if before.is_none() {
                    sdk.title(ctx, "")?;
                }
                if before.as_ref() != Some(&now) {
                    let shown = Shown {
                        now,
                        before,
                        at: Instant::now(),
                        dirty: true,
                    };
                    self.shown.insert(ctx.to_owned(), shown);
                }
                return Ok(());
            }
            if key.action == COLOR_TEMP {
                let id = key.settings["entity"].as_str().unwrap_or("");
                let live = self.monitor.lookup(id).flatten();
                let min = key
                    .brightness
                    .as_ref()
                    .map(|p| p.min)
                    .or_else(|| {
                        live.as_ref()
                            .and_then(|e| positive_kelvin(&e.attributes["min_color_temp_kelvin"]))
                    })
                    .unwrap_or(2000);
                let max = key
                    .brightness
                    .as_ref()
                    .map(|p| p.max)
                    .or_else(|| {
                        live.as_ref()
                            .and_then(|e| positive_kelvin(&e.attributes["max_color_temp_kelvin"]))
                    })
                    .unwrap_or(6500);
                let current = key.brightness.as_ref().map(|p| p.target).or_else(|| {
                    live.as_ref()
                        .and_then(|e| positive_kelvin(&e.attributes["color_temp_kelvin"]))
                });
                let label = if key.settings["direction"] == "down" {
                    "Temp −"
                } else {
                    "Temp +"
                };
                let value = current.map(|k| format!("{k} K")).unwrap_or_else(|| {
                    if live.as_ref().is_some_and(|e| e.state == "off") {
                        "Éteint".into()
                    } else {
                        "Mode RGB".into()
                    }
                });
                let progress = current.and_then(|k| {
                    (max > min).then_some(
                        (k.saturating_sub(min) as f32 / (max - min) as f32).clamp(0.0, 1.0),
                    )
                });
                let accent = current.map(|k| {
                    if k < 3500 {
                        [255, 170, 75]
                    } else if k < 5500 {
                        [245, 239, 210]
                    } else {
                        [140, 190, 255]
                    }
                });
                sdk.title(ctx, &value)?;
                sdk.image(
                    ctx,
                    &novydeck_sdk::render_tinted(&[label, &value], progress, accent)?,
                )?;
                return Ok(());
            }
            if key.action == CYCLE {
                let mode_tag = match key.settings["mode"].as_str() {
                    Some("prev") => "‹ Thème",
                    Some("random") => "Aléa",
                    _ => "Thème ›",
                };
                let all = self.monitor.entity_list();
                let resolved =
                    resolve_cycle(&key.settings, &|id| self.monitor.lookup(id), &all).ok();
                let (active_label, idx_pos, total) = if let Some(p) =
                    key.cycle.as_ref().and_then(|c| c.pending.as_ref())
                {
                    (p.label.clone(), Some(p.index), p.total)
                } else if let Some(res) = resolved {
                    let idx = res.live_index.or_else(|| {
                        key.cycle.as_ref().and_then(|c| {
                            c.last_item
                                .as_ref()
                                .and_then(|v| res.items.iter().position(|it| &it.value == v))
                                .or_else(|| c.last_index.filter(|&i| i < res.items.len()))
                        })
                    });
                    let name = idx.map(|i| res.items[i].label.clone()).unwrap_or_else(|| {
                        if !key.label.is_empty() {
                            key.label.clone()
                        } else {
                            res.items[0].label.clone()
                        }
                    });
                    (name, idx, res.items.len())
                } else if !key.label.is_empty() {
                    (key.label.clone(), None, 0)
                } else if let Some(c) = key.cycle.as_ref().filter(|c| !c.last_label.is_empty()) {
                    (c.last_label.clone(), c.last_index, c.last_total)
                } else {
                    ("Thème".to_owned(), None, 0)
                };
                let header = match (idx_pos, total) {
                    (Some(i), n) if n > 0 => format!("{mode_tag} {}/{n}", i + 1),
                    _ => mode_tag.to_owned(),
                };
                let short = truncate_label(&active_label, 16);
                let progress = match (idx_pos, total) {
                    (Some(i), n) if n > 0 => Some(((i + 1) as f32 / n as f32).clamp(0.0, 1.0)),
                    _ => None,
                };
                sdk.title(ctx, &short)?;
                sdk.image(ctx, &novydeck_sdk::render(&[&header, &short], progress)?)?;
                return Ok(());
            }
            let title = if key.label.is_empty() {
                "Home Assistant"
            } else {
                &key.label
            };
            sdk.title(ctx, title)?;
            let lines = [
                if key.action == TOGGLE {
                    "Maison"
                } else {
                    "Service"
                },
                title,
            ];
            let color = if key.label == "on" {
                Some(1.0)
            } else if key.label == "off" {
                Some(0.0)
            } else {
                None
            };
            sdk.image(ctx, &novydeck_sdk::render(&lines, color)?)?;
            if key.action == BRIGHTNESS {
                let id = key.settings["entity"].as_str().unwrap_or("");
                let live = self.monitor.lookup(id).flatten();
                sdk.feedback(
                    ctx,
                    brightness_feedback(key.brightness.as_ref(), live.as_ref()),
                )?;
            }
        }
        Ok(())
    }
    fn groups_payload(&self, saved: Option<&str>, error: Option<&str>) -> Value {
        let list: Vec<Value> = self.groups.iter().map(Group::to_value).collect();
        let mut v = json!({"type":"groups", "groups":list});
        if let Some(id) = saved {
            v["saved"] = json!(id);
        }
        if let Some(e) = error {
            v["error"] = json!(e);
        }
        v
    }
    /// Crée ou modifie un groupe (identifiant généré à la création). Retourne son identifiant.
    fn save_group(&mut self, payload: &Value) -> Result<String, &'static str> {
        let given = payload["id"].as_str().unwrap_or("");
        let id = if given.is_empty() {
            if self.groups.len() >= MAX_GROUPS {
                return Err("Maximum 50 groupes");
            }
            let n = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("g{n:x}")
        } else {
            given.to_owned()
        };
        let group = Group::from_value(&json!({
            "id": id, "name": payload["name"], "entities": payload["entities"]
        }))?;
        if self
            .groups
            .iter()
            .any(|g| g.id != group.id && g.name.to_lowercase() == group.name.to_lowercase())
        {
            return Err("Nom de groupe déjà utilisé");
        }
        let mut next = self.groups.clone();
        match next.iter_mut().find(|g| g.id == group.id) {
            Some(slot) => *slot = group.clone(),
            None if !given.is_empty() => return Err("Groupe introuvable"),
            None => next.push(group.clone()),
        }
        (self.persist_groups)(&next)?;
        self.groups = next;
        Ok(group.id)
    }
    fn delete_group(&mut self, id: &str) -> Result<(), &'static str> {
        if !self.groups.iter().any(|g| g.id == id) {
            return Err("Groupe introuvable");
        }
        let next: Vec<Group> = self.groups.iter().filter(|g| g.id != id).cloned().collect();
        (self.persist_groups)(&next)?;
        self.groups = next;
        Ok(())
    }
    fn group_label(&self, group: &str) -> String {
        let Some(g) = self.groups.iter().find(|g| g.id == group) else {
            return "Groupe introuvable".into();
        };
        let states: Vec<Lookup> = g
            .entities
            .iter()
            .map(|id| self.monitor.lookup(id))
            .collect();
        match group_state(&states) {
            GroupState::On => "on".into(),
            GroupState::Off => "off".into(),
            GroupState::Missing => "Introuvable".into(),
            GroupState::Offline => match self.monitor.status() {
                Status::AuthFailed(_) => "Accès refusé".into(),
                Status::Disabled => "Non configuré".into(),
                _ => "Hors ligne".into(),
            },
        }
    }
    fn live_label(&self, key: &Key) -> Option<String> {
        if key.action == CYCLE {
            if key
                .cycle
                .as_ref()
                .is_some_and(|c| c.in_flight || c.pending.is_some())
            {
                return None;
            }
            let all = self.monitor.entity_list();
            if let Ok(res) = resolve_cycle(&key.settings, &|id| self.monitor.lookup(id), &all) {
                if let Some(i) = res.live_index {
                    return Some(res.items[i].label.clone());
                }
            }
            return None;
        }
        let group = key.settings["group"].as_str().unwrap_or("");
        if !group.is_empty() {
            return Some(self.group_label(group));
        }
        let id = key.settings["entity"].as_str().unwrap_or("");
        if !entity(id) {
            return None;
        }
        Some(match self.monitor.lookup(id) {
            Some(Some(e)) if key.action == BRIGHTNESS => match e.state.as_str() {
                "off" => "0 %".into(),
                "on" => e.attributes["brightness"]
                    .as_u64()
                    .filter(|n| *n <= 255)
                    .map(|n| format!("{} %", (n * 100 + 127) / 255))
                    .unwrap_or_else(|| "Luminosité inconnue".into()),
                _ => state_label(&e),
            },
            Some(Some(e)) if key.action == COLOR_TEMP => match e.state.as_str() {
                "off" => "Éteint".into(),
                "on" => positive_kelvin(&e.attributes["color_temp_kelvin"])
                    .map(|k| format!("{k} K"))
                    .unwrap_or_else(|| "Mode RGB".into()),
                _ => state_label(&e),
            },
            Some(Some(e)) => state_label(&e),
            Some(None) => "Introuvable".into(),
            None => match self.monitor.status() {
                Status::AuthFailed(_) => "Accès refusé".into(),
                Status::Disabled => "Non configuré".into(),
                _ => "Hors ligne".into(),
            },
        })
    }
    fn schedule(&mut self, ctx: &str, job: Job, test: Option<(Config, Option<String>)>) {
        let Some(key) = self.keys.get_mut(ctx) else {
            return;
        };
        if key.pending {
            return;
        }
        key.pending = true;
        let settings = key.settings.clone();
        let prepared = plan(job, &settings, &self.groups, &|id| self.monitor.lookup(id));
        let scene_prepared =
            (job == Job::Scene).then(|| scene_call(&settings, &|id| self.monitor.lookup(id)));
        let (config, provided) = test.unwrap_or_else(|| (self.config.clone(), None));
        let vault = self.vault.clone();
        let sender = self.tx.clone();
        let context = ctx.to_owned();
        thread::spawn(move || {
            let result = (|| -> Result<usize, String> {
                let stored = vault.load().map_err(str::to_owned)?;
                match job {
                    Job::Test => {
                        let secret = test_credentials(
                            &config.url,
                            config.insecure,
                            stored.as_ref(),
                            provided.as_deref(),
                        )?;
                        live::test_connection(
                            &Settings {
                                url: config.url,
                                token: secret.token,
                                insecure: config.insecure,
                                bound_origin: secret.origin.unwrap_or_default(),
                            },
                            Duration::from_secs(8),
                        )
                    }
                    Job::Toggle | Job::Service => {
                        let secret = stored.ok_or("Non connecté")?;
                        let (path, body) = service_call(job, &settings, &prepared?)?;
                        request(&config, &secret, &path, body)
                            .map(|_| 0)
                            .map_err(str::to_owned)
                    }
                    Job::Scene => {
                        let (path, body) = scene_prepared.expect("plan scène")?;
                        let secret = stored.ok_or("Non connecté")?;
                        request(&config, &secret, &path, body)
                            .map(|_| 0)
                            .map_err(str::to_owned)
                    }
                }
            })();
            let _ = sender.send(Reply {
                context,
                job,
                result,
            });
        });
    }
    fn brightness_dispatch(&mut self) {
        if self.bright_active.is_some() {
            return;
        }
        for key in self.keys.values_mut() {
            if key.brightness.as_ref().is_some_and(|p| {
                !matches!(self.monitor.lookup(&p.entity), Some(Some(ref e)) if !matches!(e.state.to_ascii_lowercase().as_str(), "unavailable" | "unknown"))
            }) { key.brightness = None; }
        }
        let Some((ctx, plan)) = self.keys.iter_mut().find_map(|(ctx, key)| {
            let plan = key.brightness.as_mut()?;
            if !plan.can_send(Instant::now()) {
                return None;
            }
            plan.sent = Some(plan.target);
            plan.in_flight = true;
            Some((
                ctx.clone(),
                (
                    plan.entity.clone(),
                    plan.target,
                    plan.color_temp_kelvin,
                    plan.temperature,
                    !plan.temperature && plan.steps == 0 && plan.correction_attempts < 5,
                ),
            ))
        }) else {
            return;
        };
        self.bright_sequence = self.bright_sequence.wrapping_add(1);
        let sequence = self.bright_sequence;
        self.bright_active = Some(sequence);
        let config = self.config.clone();
        let vault = self.vault.clone();
        let sender = self.bright_tx.clone();
        thread::spawn(move || {
            let mut observed = None;
            let result = (|| {
                let secret = vault.load()?.ok_or("Non connecté")?;
                let (path, body) = if plan.3 {
                    color_temp_call(&plan.0, plan.1)
                } else {
                    brightness_call(&plan.0, plan.1, plan.2)
                };
                request(&config, &secret, path, body)?;
                if plan.4 {
                    observed = read_brightness(&config, &secret, &plan.0);
                }
                Ok(())
            })();
            let _ = sender.send(BrightReply {
                context: ctx,
                sequence,
                result,
                observed,
            });
        });
    }
    fn apply_brightness_reply(&mut self, reply: BrightReply) -> Option<String> {
        if self.bright_active != Some(reply.sequence) {
            return None;
        }
        self.bright_active = None;
        let key = self.keys.get_mut(&reply.context)?;
        let plan = key.brightness.as_mut()?;
        if !plan.in_flight {
            return None;
        }
        if let Err(message) = plan.complete(Instant::now(), reply.result) {
            // Échec fatal ou 429 répété : ne pas envoyer de rafale.
            key.brightness = None;
            key.label = message.to_owned();
            Some(reply.context)
        } else {
            plan.correct_tap(reply.observed);
            if !plan.held && (Instant::now() < plan.next_send || !plan.ready()) {
                // Un relâchement pendant le backoff abandonne la reprise.
                key.brightness = None;
            }
            None
        }
    }
    fn brightness_replies(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Ok(reply) = self.bright_rx.try_recv() {
            if let Some(ctx) = self.apply_brightness_reply(reply) {
                self.draw(&ctx, sdk)?;
                sdk.alert(&ctx)?;
            }
        }
        self.brightness_dispatch();
        Ok(())
    }
    fn brightness_down(&mut self, ctx: &str, now: Instant) -> Result<(), &'static str> {
        let lookup = {
            let key = self.keys.get(ctx).ok_or("Touche absente")?;
            if key.action != BRIGHTNESS && key.action != COLOR_TEMP {
                return Err("Action invalide");
            }
            let id = key.settings["entity"].as_str().unwrap_or("");
            self.monitor.lookup(id)
        };
        self.brightness_down_with(ctx, lookup, now)
    }
    fn brightness_down_with(
        &mut self,
        ctx: &str,
        lookup: Lookup,
        now: Instant,
    ) -> Result<(), &'static str> {
        let key = self.keys.get_mut(ctx).ok_or("Touche absente")?;
        if key.action != BRIGHTNESS && key.action != COLOR_TEMP {
            return Err("Action invalide");
        }
        if key.brightness.as_ref().is_some_and(|p| p.held) {
            return Ok(());
        }
        let fresh = if key.action == COLOR_TEMP {
            HoldEngine::start_temperature(&key.settings, lookup, now)?
        } else {
            HoldEngine::start(&key.settings, lookup, now)?
        };
        if let Some(plan) = key.brightness.as_mut().filter(|p| p.entity == fresh.entity) {
            // Re-appui rapide pendant qu'un appel précédent est encore en vol :
            // on repart de la cible locale (monotone) sans lancer de seconde requête concurrente.
            plan.direction = fresh.direction;
            plan.min = fresh.min;
            plan.max = fresh.max;
            plan.step = fresh.step;
            plan.temperature = fresh.temperature;
            plan.color_temp_kelvin = fresh.color_temp_kelvin;
            plan.hold = fresh.hold;
            plan.held = true;
            plan.baseline = fresh.baseline;
            plan.correction_attempts = 0;
            plan.steps = 0;
            plan.next_step = now + Duration::from_millis(250);
            plan.advance(1);
        } else {
            key.brightness = Some(fresh);
        }
        self.brightness_dispatch();
        Ok(())
    }
    fn brightness_disappear(&mut self, ctx: &str) {
        self.keys.remove(ctx); // abandonne aussi la cible coalescée ; l'appel déjà lancé peut terminer.
        self.observed_brightness.remove(ctx);
    }
    fn brightness_up(&mut self, ctx: &str) {
        if let Some(key) = self
            .keys
            .get_mut(ctx)
            .filter(|k| k.action == BRIGHTNESS || k.action == COLOR_TEMP)
        {
            if let Some(plan) = key.brightness.as_mut() {
                if !plan.release(Instant::now()) {
                    key.brightness = None;
                }
            }
        }
        // Flush de la dernière cible, sans reprise de rampe.
        self.brightness_dispatch();
    }
    fn cycle_dispatch(&mut self) {
        if self.cycle_active.is_some() {
            return;
        }
        let now = Instant::now();
        let Some((ctx, (path, body))) = self.keys.iter_mut().find_map(|(ctx, key)| {
            let cycle = key.cycle.as_mut()?;
            if !cycle.can_send(now) {
                return None;
            }
            let req = cycle.take_send()?;
            Some((ctx.clone(), req))
        }) else {
            return;
        };
        self.cycle_sequence = self.cycle_sequence.wrapping_add(1);
        let sequence = self.cycle_sequence;
        self.cycle_active = Some(sequence);
        let config = self.config.clone();
        let vault = self.vault.clone();
        let sender = self.cycle_tx.clone();
        thread::spawn(move || {
            let result = (|| {
                let secret = vault.load()?.ok_or("Non connecté")?;
                request(&config, &secret, path, body)
            })();
            let _ = sender.send(CycleReply {
                context: ctx,
                sequence,
                result,
            });
        });
    }
    fn cycle_replies(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Ok(reply) = self.cycle_rx.try_recv() {
            if self.cycle_active != Some(reply.sequence) {
                continue;
            }
            self.cycle_active = None;
            let Some(key) = self.keys.get_mut(&reply.context) else {
                continue;
            };
            let Some(cycle) = key.cycle.as_mut() else {
                continue;
            };
            if !cycle.in_flight {
                continue;
            }
            match cycle.complete(Instant::now(), reply.result) {
                Ok(()) => {
                    if cycle.pending.is_none() {
                        sdk.ok(&reply.context)?;
                    }
                }
                Err(message) => {
                    key.label = message.to_owned();
                    self.draw(&reply.context, sdk)?;
                    sdk.alert(&reply.context)?;
                }
            }
        }
        self.cycle_dispatch();
        Ok(())
    }
    fn cycle_press(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), &'static str> {
        if !matches!(self.monitor.status(), Status::Connected) || !self.has_token || self.mismatch {
            return Err("Home Assistant hors ligne");
        }
        let all = self.monitor.entity_list();
        let settings = self
            .keys
            .get(ctx)
            .filter(|k| k.action == CYCLE)
            .ok_or("Action invalide")?
            .settings
            .clone();
        let lookup = |id: &str| self.monitor.lookup(id);
        let key = self.keys.get_mut(ctx).ok_or("Touche absente")?;
        let cycle = key.cycle.get_or_insert_with(CycleState::default);
        cycle.seed_counter = cycle.seed_counter.wrapping_add(1);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0);
        let seed = nanos.wrapping_add(cycle.seed_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let target = cycle.press(&settings, &lookup, &all, seed)?;
        let mut persisted = settings;
        persisted["last_choice"] = json!(target.item);
        sdk.send(json!({"event":"setSettings", "context":ctx, "payload":persisted}))
            .map_err(|_| "Impossible d'enregistrer le dernier choix")?;
        key.settings = persisted;
        key.label = target.label;
        self.cycle_dispatch();
        Ok(())
    }
    fn open_folder(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), &'static str> {
        let key = self
            .keys
            .get(ctx)
            .filter(|k| k.action == FOLDER)
            .ok_or("Action invalide")?;
        if !matches!(self.monitor.status(), Status::Connected) || !self.has_token || self.mismatch {
            return Err("Home Assistant hors ligne");
        }
        let choices = folder_choices(
            &key.settings,
            &|id| self.monitor.lookup(id),
            &self.monitor.entity_list(),
        )?;
        self.folder_sequence = self
            .folder_sequence
            .checked_add(1)
            .ok_or("Dossier indisponible")?;
        let id = format!("ha-folder:{}", self.folder_sequence);
        let message = folder_payload(ctx, &id, &choices);
        // WebSocket transmet sans accusé de réception : l'hôte doit implémenter ce protocole.
        sdk.send(message)
            .map_err(|_| "Hôte incompatible avec les dossiers dynamiques")?;
        self.keys.get_mut(ctx).ok_or("Touche absente")?.folder =
            Some(FolderSession { id, choices });
        Ok(())
    }
    fn prepare_folder_select(
        &self,
        ctx: &str,
        action: &str,
        payload: &Value,
        connected: bool,
        lookup: &dyn Fn(&str) -> Lookup,
    ) -> Result<(String, Value), &'static str> {
        let key = self
            .keys
            .get(ctx)
            .filter(|k| k.action == FOLDER && action == FOLDER)
            .ok_or("Action invalide")?;
        let session = key.folder.as_ref().ok_or("Dossier fermé")?;
        let choice = session.choice(payload)?;
        if !connected || !self.has_token || self.mismatch {
            return Err("Home Assistant hors ligne");
        }
        let (path, body) = scene_call(choice, lookup)?;
        if key.pending {
            return Err("Action déjà en cours");
        }
        Ok((path, body))
    }
    fn dispatch_folder_select(
        &mut self,
        ctx: &str,
        path: String,
        body: Value,
    ) -> Result<(), &'static str> {
        // Retire la session immédiatement : pas de double clic ni de sélection après fermeture.
        let key = self.keys.get_mut(ctx).ok_or("Touche absente")?;
        key.folder = None;
        key.pending = true;
        let sender = self.tx.clone();
        let config = self.config.clone();
        let vault = self.vault.clone();
        let context = ctx.to_owned();
        thread::spawn(move || {
            let result = (|| -> Result<usize, String> {
                let secret = vault.load().map_err(str::to_owned)?.ok_or("Non connecté")?;
                request(&config, &secret, &path, body)
                    .map(|_| 0)
                    .map_err(str::to_owned)
            })();
            let _ = sender.send(Reply {
                context,
                job: Job::Scene,
                result,
            });
        });
        Ok(())
    }
    fn select_folder(
        &mut self,
        ctx: &str,
        action: &str,
        payload: &Value,
    ) -> Result<(), &'static str> {
        let connected = matches!(self.monitor.status(), Status::Connected);
        let (path, body) = self.prepare_folder_select(ctx, action, payload, connected, &|id| {
            self.monitor.lookup(id)
        })?;
        self.dispatch_folder_select(ctx, path, body)
    }
    #[cfg(test)]
    fn select_folder_with(
        &mut self,
        ctx: &str,
        action: &str,
        payload: &Value,
        connected: bool,
        lookup: &dyn Fn(&str) -> Lookup,
    ) -> Result<(), &'static str> {
        let (path, body) = self.prepare_folder_select(ctx, action, payload, connected, lookup)?;
        self.dispatch_folder_select(ctx, path, body)
    }
    fn insert_key(&mut self, ctx: &str, action: &str, raw: &Value) {
        let settings = if action == BRIGHTNESS
            || action == COLOR_TEMP
            || action == CYCLE
            || action == SCENE
            || action == FOLDER
        {
            raw.clone()
        } else {
            safe_settings(raw)
        };
        let auto = (action == AUTO).then(|| Auto::new(&settings));
        let cycle = (action == CYCLE).then(|| CycleState::from_settings(&settings));
        self.keys.insert(
            ctx.to_owned(),
            Key {
                action: action.to_owned(),
                settings,
                brightness: None,
                cycle,
                folder: None,
                pending: false,
                label: String::new(),
                auto,
            },
        );
    }
}

impl Plugin for Home {
    /// Fait glisser les valeurs qui viennent de changer.
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let motion = face::motion();
        let keys = &self.keys;
        self.shown.retain(|ctx, _| keys.contains_key(ctx));
        let mut moving = false;
        for (ctx, shown) in &mut self.shown {
            if !shown.dirty {
                continue;
            }
            let t = shown.at.elapsed().as_secs_f32() / FLIP;
            let done = !motion || shown.before.is_none() || t >= 1.0;
            let t = if done { 1.0 } else { t };
            sdk.image(
                ctx,
                &faces::reading(shown.before.as_ref(), &shown.now, t).png()?,
            )?;
            shown.dirty = !done;
            moving |= !done;
        }
        Ok(moving)
    }
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "novydeckCapabilities" => self.plugin_states.enable(&event.payload),
            "novydeckStateSubscriptions" => {
                self.plugin_states.subscribe(&event.payload);
                for state in self.plugin_states.snapshots(&self.monitor, Instant::now()) {
                    sdk.send(state)?;
                }
            }
            "novydeckStateOptions" => {
                if let Some(reply) = self.plugin_states.options(&event.payload, &self.monitor) {
                    sdk.send(reply)?;
                }
            }
            "willAppear" => {
                self.observe(event.settings());
                self.insert_key(&ctx, &event.action, event.settings());
                self.draw(&ctx, sdk)?;
            }
            "willDisappear" => {
                self.brightness_disappear(&ctx);
            }
            "didReceiveSettings" => {
                self.observe(event.settings());
                if let Some(key) = self.keys.get_mut(&ctx) {
                    if !event.action.is_empty() && event.action != key.action {
                        return Ok(());
                    }
                    let settings = if key.action == BRIGHTNESS
                        || key.action == COLOR_TEMP
                        || key.action == CYCLE
                        || key.action == SCENE
                        || key.action == FOLDER
                    {
                        event.settings().clone()
                    } else {
                        safe_settings(event.settings())
                    };
                    if key.action == FOLDER && key.settings != settings {
                        key.folder = None;
                    }
                    if (key.action == BRIGHTNESS || key.action == COLOR_TEMP)
                        && key.settings != settings
                    {
                        key.brightness = None;
                    }
                    if key.action == CYCLE && key.settings != settings {
                        let mut previous = key.settings.clone();
                        let mut incoming = settings.clone();
                        previous.as_object_mut().map(|m| m.remove("last_choice"));
                        incoming.as_object_mut().map(|m| m.remove("last_choice"));
                        if previous != incoming {
                            key.cycle = Some(CycleState::from_settings(&settings));
                            key.label.clear();
                        }
                    }
                    if key.action == AUTO && key.settings != settings {
                        let mut auto = Auto::new(&settings);
                        auto.suppress_initial = true;
                        auto.published = key.auto.as_ref().and_then(|a| a.published);
                        key.auto = Some(auto);
                    }
                    key.settings = settings;
                }
                self.draw(&ctx, sdk)?;
            }
            "propertyInspectorDidAppear" => {
                self.inspectors.insert(ctx.clone());
                self.send_status(&ctx, sdk)?;
            }
            "propertyInspectorDidDisappear" => {
                self.inspectors.remove(&ctx);
            }
            "sendToPlugin" => {
                let op = event.payload["op"].as_str().unwrap_or("");
                match op {
                    "saveToken" | "saveConnection" => {
                        self.save_error =
                            match self.save_connection(&event.payload, op == "saveConnection") {
                                Ok(()) => String::new(),
                                Err(e) => e.to_owned(),
                            };
                        self.reconfigure();
                        self.send_status(&ctx, sdk)?;
                    }
                    "status" => self.send_status(&ctx, sdk)?,
                    "groups" => sdk.inspector(&ctx, self.groups_payload(None, None))?,
                    "saveGroup" | "deleteGroup" => {
                        let result = if op == "saveGroup" {
                            self.save_group(&event.payload).map(Some)
                        } else {
                            self.delete_group(event.payload["id"].as_str().unwrap_or(""))
                                .map(|_| None)
                        };
                        match result {
                            Ok(saved) => {
                                let payload = self.groups_payload(saved.as_deref(), None);
                                for target in self.inspectors.clone() {
                                    sdk.inspector(&target, payload.clone())?;
                                }
                            }
                            Err(e) => sdk.inspector(&ctx, self.groups_payload(None, Some(e)))?,
                        }
                    }
                    "list" => sdk.inspector(&ctx, self.list_payload())?,
                    "test" => {
                        // Adresse saisie (même non enregistrée) : jeton enregistré seulement si son
                        // origine est celle liée, sinon jeton fourni dans ce message (non enregistré).
                        let candidate = Config::from_value(&event.payload);
                        let candidate = if candidate.configured() {
                            candidate
                        } else {
                            self.config.clone()
                        };
                        if endpoint(&candidate.url, "/").is_err() {
                            sdk.inspector(
                                &ctx,
                                json!({"type":"test", "ok":false, "message":"URL invalide"}),
                            )?;
                        } else {
                            let provided = event.payload["token"]
                                .as_str()
                                .map(str::trim)
                                .filter(|t| !t.is_empty() && t.len() <= 8_192)
                                .map(str::to_owned);
                            self.schedule(&ctx, Job::Test, Some((candidate, provided)));
                        }
                    }
                    _ => {}
                }
            }
            "novydeckFolderClosed" => {
                if let Some(key) = self.keys.get_mut(&ctx) {
                    if key.action == FOLDER
                        && key
                            .folder
                            .as_ref()
                            .is_some_and(|s| event.payload["folderId"].as_str() == Some(&s.id))
                    {
                        key.folder = None;
                    }
                }
            }
            "novydeckFolderSelect" => {
                if let Err(message) = self.select_folder(&ctx, &event.action, &event.payload) {
                    if let Some(key) = self.keys.get_mut(&ctx).filter(|k| k.action == FOLDER) {
                        key.label = message.to_owned();
                        self.draw(&ctx, sdk)?;
                        sdk.alert(&ctx)?;
                    }
                }
            }
            "keyDown"
                if self.keys.get(&ctx).is_some_and(|k| {
                    (k.action == BRIGHTNESS || k.action == COLOR_TEMP)
                        && (event.action.is_empty() || event.action == k.action)
                }) =>
            {
                if let Err(message) = self.brightness_down(&ctx, Instant::now()) {
                    if let Some(key) = self.keys.get_mut(&ctx) {
                        key.label = message.to_owned();
                    }
                    self.draw(&ctx, sdk)?;
                    sdk.alert(&ctx)?;
                } else if self
                    .keys
                    .get(&ctx)
                    .is_some_and(|k| k.action == COLOR_TEMP || k.action == BRIGHTNESS)
                {
                    self.draw(&ctx, sdk)?;
                }
            }
            "keyUp" => {
                if let Some(key) = self.keys.get(&ctx) {
                    if !event.action.is_empty() && event.action != key.action {
                        return Ok(());
                    }
                    match key.action.as_str() {
                        BRIGHTNESS | COLOR_TEMP => self.brightness_up(&ctx),
                        CYCLE => {
                            if let Err(message) = self.cycle_press(&ctx, sdk) {
                                if let Some(key) = self.keys.get_mut(&ctx) {
                                    key.label = message.to_owned();
                                }
                                self.draw(&ctx, sdk)?;
                                sdk.alert(&ctx)?;
                            } else {
                                self.draw(&ctx, sdk)?;
                            }
                        }
                        TOGGLE => self.schedule(&ctx, Job::Toggle, None),
                        SERVICE => self.schedule(&ctx, Job::Service, None),
                        SCENE => self.schedule(&ctx, Job::Scene, None),
                        FOLDER => {
                            if let Err(message) = self.open_folder(&ctx, sdk) {
                                if let Some(key) = self.keys.get_mut(&ctx) {
                                    key.label = message.to_owned();
                                }
                                self.draw(&ctx, sdk)?;
                                sdk.alert(&ctx)?;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        self.brightness_replies(sdk)?;
        self.cycle_replies(sdk)?;
        while let Ok(reply) = self.rx.try_recv() {
            let Some(key) = self.keys.get_mut(&reply.context) else {
                continue;
            };
            key.pending = false;
            match (reply.job, reply.result) {
                (Job::Test, Ok(count)) => sdk.inspector(
                    &reply.context,
                    json!({"type":"test", "ok":true, "count":count}),
                )?,
                (Job::Test, Err(message)) => sdk.inspector(
                    &reply.context,
                    json!({"type":"test", "ok":false, "message":message}),
                )?,
                (_, Ok(_)) => sdk.ok(&reply.context)?,
                (_, Err(message)) => {
                    key.label = message;
                    let context = reply.context.clone();
                    self.draw(&context, sdk)?;
                    sdk.alert(&context)?;
                }
            }
        }
        // Connexion en direct : au plus un passage toutes les 200 ms (cadence de l'hôte).
        let now = Instant::now();
        self.last_tick = now;
        let mut changed_feedback = Vec::new();
        for (ctx, key) in self.keys.iter_mut() {
            if let Some(plan) = key.brightness.as_mut() {
                let before = plan.target;
                plan.tick(now);
                if (key.action == COLOR_TEMP || key.action == BRIGHTNESS) && plan.target != before {
                    changed_feedback.push(ctx.clone());
                }
            }
        }
        // Publish the locally targeted value before dispatching the HTTP call to HA.
        for ctx in changed_feedback {
            self.draw(&ctx, sdk)?;
        }
        self.brightness_dispatch();
        self.cycle_dispatch();
        for state in self.plugin_states.snapshots(&self.monitor, now) {
            sdk.send(state)?;
        }
        let contexts: Vec<String> = self.keys.keys().cloned().collect();
        for ctx in contexts {
            let Some(key) = self.keys.get(&ctx) else {
                continue;
            };
            if key.action == AUTO {
                let lookup = key.settings["entity"]
                    .as_str()
                    .and_then(|id| self.monitor.lookup(id));
                let Some(auto) = self.keys.get_mut(&ctx).and_then(|k| k.auto.as_mut()) else {
                    continue;
                };
                for out in auto.step(now, lookup) {
                    match out {
                        Out::State(Some(on)) => sdk.state(&ctx, on, StateSource::Confirmed)?,
                        Out::State(None) => sdk.state_unknown(&ctx)?,
                        Out::Trigger { edge, initial } => {
                            sdk.send(json!({"event":"novydeckTrigger", "context":ctx, "payload":{"edge":edge, "initial":initial}}))?
                        }
                    }
                }
            } else if key.action != SERVICE
                || !key.settings["group"].as_str().unwrap_or("").is_empty()
            {
                let feedback_changed = if key.action == BRIGHTNESS {
                    let id = key.settings["entity"].as_str().unwrap_or("");
                    let live = self.monitor.lookup(id).flatten();
                    if key.brightness.is_some() {
                        // Maintien actif : la cible locale est affichée ; oublier la valeur
                        // observée pour réémettre la valeur réelle au relâchement.
                        self.observed_brightness.remove(&ctx);
                        false
                    } else {
                        let observed = brightness_feedback(None, live.as_ref());
                        self.observed_brightness
                            .insert(ctx.clone(), observed.clone())
                            .as_ref()
                            != Some(&observed)
                    }
                } else {
                    false
                };
                if let Some(label) = self.live_label(key) {
                    if label != key.label || feedback_changed {
                        if let Some(key) = self.keys.get_mut(&ctx) {
                            key.label = label;
                        }
                        self.draw(&ctx, sdk)?;
                    }
                }
            }
        }
        // Inspecteurs ouverts : l'état de la connexion se met à jour sans rechargement.
        let payload = self.status_payload();
        let signature = payload.to_string();
        if signature != self.last_status {
            self.last_status = signature;
            for ctx in self.inspectors.clone() {
                sdk.inspector(&ctx, payload.clone())?;
            }
        }
        Ok(())
    }
}
/// État Home Assistant dans la langue de l'interface ; vrai ou faux quand il dit « allumé ».
fn readable_state(state: &str) -> (String, Option<bool>) {
    let known = match state {
        "on" => (tr("Allumé", "On"), Some(true)),
        "off" => (tr("Éteint", "Off"), Some(false)),
        "open" => (tr("Ouvert", "Open"), Some(true)),
        "closed" => (tr("Fermé", "Closed"), Some(false)),
        "locked" => (tr("Verrouillé", "Locked"), Some(false)),
        "unlocked" => (tr("Déverrouillé", "Unlocked"), Some(true)),
        "home" => (tr("Présent", "Home"), Some(true)),
        "not_home" => (tr("Absent", "Away"), Some(false)),
        "playing" => (tr("Lecture", "Playing"), Some(true)),
        "paused" => (tr("En pause", "Paused"), Some(false)),
        "idle" => (tr("Au repos", "Idle"), Some(false)),
        "unavailable" => (tr("Indisponible", "Unavailable"), Some(false)),
        "unknown" => (tr("Inconnu", "Unknown"), Some(false)),
        _ if state.parse::<f64>().is_ok() => {
            return (state.replace('.', tr(",", ".")), None);
        }
        _ => return (state.to_owned(), None),
    };
    (known.0.to_owned(), known.1)
}
fn main() {
    if let Err(e) = novydeck_sdk::run(Home::default()) {
        eprintln!("homeassistant: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(state: &str) -> Entity {
        Entity {
            state: state.into(),
            attributes: json!({"unit_of_measurement":"°C", "friendly_name":"Salon"}),
        }
    }
    #[test]
    fn a_state_key_reads_the_name_the_value_and_the_unit() {
        assert_eq!(readable_state("on").1, Some(true));
        assert_eq!(readable_state("closed").1, Some(false));
        assert_eq!(readable_state("cooling"), ("cooling".to_owned(), None));
        let (mut home, _) = home_with(Config::default(), None);
        home.monitor.set_test_entity("sensor.salon", ent("21.5"));
        home.insert_key("ctx", SENSOR, &json!({"entity":"sensor.salon"}));
        let mut key = home.keys.remove("ctx").unwrap();
        key.label = state_label(&ent("21.5"));
        let shown = home.reading(&key);
        assert_eq!((shown.name.as_str(), shown.unit.as_str()), ("Salon", "°C"));
        assert!(matches!(shown.value.as_str(), "21.5" | "21,5"));
        // Une réponse d'erreur garde son propre texte.
        key.label = "Accès refusé".into();
        assert_eq!(home.reading(&key).value, "Accès refusé");
    }
    #[test]
    fn color_temp_dynamic_bounds_and_exact_rest_payload() {
        let e = Entity {
            state: "on".into(),
            attributes: json!({
                "color_mode":"rgb", "color_temp_kelvin":null,
                "min_color_temp_kelvin":2000,"max_color_temp_kelvin":9000,
                "supported_color_modes":["rgb","color_temp"]
            }),
        };
        let now = Instant::now();
        let plan = HoldEngine::start_temperature(
            &json!({"entity":"light.h60a1","direction":"up","step":200}),
            Some(Some(e)),
            now,
        )
        .unwrap();
        assert_eq!((plan.min, plan.max, plan.target), (2000, 9000, 5600));
        assert_eq!(
            color_temp_call("light.h60a1", plan.target),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.h60a1","color_temp_kelvin":5600})
            )
        );
    }
    #[test]
    fn color_temp_ignores_residual_kelvin_outside_color_temp_mode() {
        for (state, mode) in [("on", "rgb"), ("off", "color_temp")] {
            let light = Entity {
                state: state.into(),
                attributes: json!({
                    "color_mode": mode, "color_temp_kelvin": 8000,
                    "min_color_temp_kelvin": 2000, "max_color_temp_kelvin": 9000,
                    "supported_color_modes": ["rgb", "color_temp"]
                }),
            };
            let plan = HoldEngine::start_temperature(
                &json!({"entity":"light.ceiling","direction":"up","step":200}),
                Some(Some(light)),
                Instant::now(),
            )
            .unwrap();
            assert_eq!(plan.target, 5600, "state={state} mode={mode}");
        }
    }
    #[test]
    fn color_temp_tap_bounds_and_validation() {
        let now = Instant::now();
        let ct_light = |kelvin: Value, min: u32, max: u32| Entity {
            state: "on".into(),
            attributes: json!({
                "color_mode": "color_temp",
                "color_temp_kelvin": kelvin,
                "min_color_temp_kelvin": min,
                "max_color_temp_kelvin": max,
                "supported_color_modes": ["color_temp", "rgb"]
            }),
        };
        // Défaut step = 100 K, tap +100 et -100.
        let up = HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up"}),
            Some(Some(ct_light(json!(4000), 2200, 6500))),
            now,
        )
        .unwrap();
        assert_eq!(
            (up.step, up.target, up.min, up.max),
            (100, 4100, 2200, 6500)
        );
        let down = HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"down","step":250}),
            Some(Some(ct_light(json!(2300), 2200, 6500))),
            now,
        )
        .unwrap();
        assert_eq!(down.target, 2200);
        assert!(down.at_bound());
        // Borne haute et fallback 2000..=6500 sans attributs min/max.
        let fallback = HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up","step":500}),
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"color_mode":"color_temp", "color_temp_kelvin": 6300}),
            })),
            now,
        )
        .unwrap();
        assert_eq!(
            (fallback.min, fallback.max, fallback.target),
            (2000, 6500, 6500)
        );
        // Rejets : domaine invalide, pas invalide, lumière sans color_temp, indisponible.
        assert!(HoldEngine::start_temperature(
            &json!({"entity":"switch.a","direction":"up"}),
            Some(Some(ct_light(json!(4000), 2200, 6500))),
            now
        )
        .is_err());
        assert!(HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up","step":49}),
            Some(Some(ct_light(json!(4000), 2200, 6500))),
            now
        )
        .is_err());
        assert!(HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up","step":"abc"}),
            Some(Some(ct_light(json!(4000), 2200, 6500))),
            now
        )
        .is_err());
        assert!(HoldEngine::start_temperature(
            &json!({"entity":"light.rgb","direction":"up"}),
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"supported_color_modes":["rgb"]})
            })),
            now
        )
        .is_err());
        assert!(HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up"}),
            Some(Some(Entity {
                state: "unavailable".into(),
                attributes: json!({})
            })),
            now
        )
        .is_err());
    }
    #[test]
    fn color_temp_hold_acceleration_hold_disabled_and_release() {
        let now = Instant::now();
        let e = || {
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({
                    "color_mode": "color_temp",
                    "color_temp_kelvin": 3000,
                    "min_color_temp_kelvin": 2000,
                    "max_color_temp_kelvin": 6500,
                    "supported_color_modes": ["color_temp"]
                }),
            }))
        };
        // Maintien accéléré : +100 au keyDown, puis +100 (250ms), +200 (450ms), +400 (650ms), +800 (850ms).
        let mut plan = HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up","step":100}),
            e(),
            now,
        )
        .unwrap();
        assert_eq!(plan.target, 3100);
        plan.tick(now + Duration::from_millis(200));
        assert_eq!(plan.target, 3100);
        plan.tick(now + Duration::from_millis(250));
        assert_eq!(plan.target, 3200);
        plan.tick(now + Duration::from_millis(450));
        assert_eq!(plan.target, 3400);
        plan.tick(now + Duration::from_millis(650));
        assert_eq!(plan.target, 3800);
        plan.tick(now + Duration::from_millis(850));
        assert_eq!(plan.target, 4600);
        // Relâchement avec cible non encore envoyée : reste actif pour flush final.
        plan.sent = Some(3800);
        assert!(plan.release(now + Duration::from_millis(900)));
        assert!(!plan.held);
        assert!(plan.can_send(now + Duration::from_millis(900)));
        // Une fois envoyé et acquitté, relâchement ferme la session.
        plan.sent = Some(4600);
        assert!(!plan.release(now + Duration::from_millis(950)));
        // Maintien désactivé (hold: false) : tick() n'avance pas.
        let mut no_hold = HoldEngine::start_temperature(
            &json!({"entity":"light.ceiling","direction":"up","step":100,"hold":false}),
            e(),
            now,
        )
        .unwrap();
        assert_eq!(no_hold.target, 3100);
        no_hold.tick(now + Duration::from_millis(500));
        assert_eq!(no_hold.target, 3100);
    }
    #[test]
    fn color_temp_implicit_white_from_off_and_key_lifecycle() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key(
            "ctx",
            COLOR_TEMP,
            &json!({"entity":"light.ceiling","direction":"down","step":100}),
        );
        let now = Instant::now();
        let off_light = Entity {
            state: "off".into(),
            attributes: json!({
                "min_color_temp_kelvin": 2200,
                "max_color_temp_kelvin": 6500,
                "supported_color_modes": ["color_temp", "rgb"]
            }),
        };
        home.monitor
            .set_test_entity("light.ceiling", off_light.clone());
        home.brightness_down_with("ctx", Some(Some(off_light)), now)
            .unwrap();
        let active = home.keys["ctx"].brightness.as_ref().unwrap();
        // Milieu (2200+6500)/2 = 4350 -> arrondi au pas 100 = 4300 -> -100 = 4200 K.
        assert_eq!(active.target, 4200);
        assert!(active.temperature);
        assert_eq!(
            color_temp_call("light.ceiling", active.target),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.ceiling","color_temp_kelvin":4200})
            )
        );
        home.brightness_up("ctx");
        assert!(home.keys["ctx"].brightness.as_ref().is_none_or(|p| !p.held));
        home.brightness_disappear("ctx");
        assert!(!home.keys.contains_key("ctx"));
    }
    #[test]
    fn folder_payload_preserves_labels_ids_and_caps_items() {
        let values: Vec<String> = (0..220).map(|i| format!("Été <&> {i}")).collect();
        let e = Entity {
            state: "on".into(),
            attributes: json!({"effect_list": values}),
        };
        let choices = folder_choices(
            &json!({"kind":"light_effect", "entity":"light.salon"}),
            &|_| Some(Some(e.clone())),
            &[],
        )
        .unwrap();
        assert_eq!(choices.len(), 200);
        let message = folder_payload("key", "ha-folder:1", &choices);
        assert_eq!(message["event"], "novydeckOpenFolder");
        assert_eq!(message["context"], "key");
        assert_eq!(message["payload"]["folderId"], "ha-folder:1");
        assert_eq!(message["payload"]["title"], "Effets lumineux");
        assert_eq!(message["payload"]["closeOnSelect"], true);
        assert_eq!(message["payload"]["maxItems"], 200);
        assert_eq!(
            message["payload"]["items"][0],
            json!({"id":"0", "label":"Été <&> 0", "active":false})
        );
        assert_eq!(message["payload"]["items"][19]["id"], "19");
        assert_eq!(message["payload"]["items"][199]["id"], "199");
        assert_eq!(
            scene_call(&choices[19], &|_| Some(Some(e.clone()))).unwrap(),
            (
                "/api/services/light/turn_on".into(),
                json!({"entity_id":"light.salon", "effect":"Été <&> 19"})
            )
        );
    }
    #[test]
    fn folder_source_is_literal_and_selection_is_live() {
        let scenes = [
            "scene.salon_a",
            "scene.salon_b",
            "scene.salonx",
            "scene.salon_literal",
            "scene.other",
        ];
        let list: Vec<(String, Entity)> = scenes
            .iter()
            .map(|id| {
                (
                    id.to_string(),
                    Entity {
                        state: "on".into(),
                        attributes: json!({"friendly_name":"Soirée d'été <&>"}),
                    },
                )
            })
            .collect();
        let lookup = |id: &str| {
            Some(
                list.iter()
                    .find(|(key, _)| key == id)
                    .map(|(_, e)| e.clone()),
            )
        };
        let matches = folder_choices(
            &json!({"kind":"scene", "prefix":"scene.salon_"}),
            &lookup,
            &list,
        )
        .unwrap();
        assert_eq!(matches.len(), 3);
        assert_eq!(matches[0]["entity"], "scene.salon_a");
        assert_eq!(
            folder_payload("ctx", "ha-folder:2", &matches)["payload"]["items"][0]["label"],
            "Soirée d'été <&>"
        );
        assert_eq!(
            folder_choices(
                &json!({"kind":"scene", "prefix":"scene.salon_", "entities":["scene.other"]}),
                &lookup,
                &list
            )
            .unwrap()
            .len(),
            1
        );
        assert!(folder_choices(&json!({"kind":"scene", "prefix":".*"}), &lookup, &list).is_err());
        assert_eq!(
            folder_choices(&json!({"kind":"scene", "prefix":"scene."}), &lookup, &list),
            Err("Préfixe invalide")
        );
        assert!(scene_call(&matches[0], &|_| Some(Some(ent("unavailable")))).is_err());
        let opt = Entity {
            state: "on".into(),
            attributes: json!({"options":["Cinéma", "Été"]}),
        };
        let choices = folder_choices(
            &json!({"kind":"select_option", "entity":"input_select.mode"}),
            &|_| Some(Some(opt.clone())),
            &[],
        )
        .unwrap();
        assert_eq!(
            scene_call(&choices[0], &|_| Some(Some(opt.clone()))).unwrap(),
            (
                "/api/services/input_select/select_option".into(),
                json!({"entity_id":"input_select.mode", "option":"Cinéma"})
            )
        );
    }
    #[test]
    fn folder_selection_rejects_forged_context_stale_id_and_oob_without_post() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (mut home, _) = home_with(cfg(&origin), Some(secret(Some(&origin))));
        home.reconfigure();
        let light = Entity {
            state: "on".into(),
            attributes: json!({"effect_list":["Soirée d'été", "Lecture"]}),
        };
        let lookup = |id: &str| match id {
            "light.salon" => Some(Some(light.clone())),
            _ => Some(None),
        };
        let settings = json!({"kind":"light_effect", "entity":"light.salon"});
        let choices = folder_choices(&settings, &lookup, &[]).unwrap();
        home.insert_key("ctx_a", FOLDER, &settings);
        home.insert_key("ctx_b", FOLDER, &settings);
        home.insert_key("ctx_toggle", TOGGLE, &json!({"entity":"light.salon"}));
        home.keys.get_mut("ctx_a").unwrap().folder = Some(FolderSession {
            id: "ha-folder:2".into(),
            choices: choices.clone(),
        });
        // Forged contexts & wrong actions must never trigger any POST.
        let valid_for_a = json!({"folderId":"ha-folder:2", "itemId":"0", "index":0});
        assert_eq!(
            home.select_folder_with("ctx_forged", FOLDER, &valid_for_a, true, &lookup),
            Err("Action invalide")
        );
        assert_eq!(
            home.select_folder_with("ctx_toggle", FOLDER, &valid_for_a, true, &lookup),
            Err("Action invalide")
        );
        assert_eq!(
            home.select_folder_with("ctx_b", FOLDER, &valid_for_a, true, &lookup),
            Err("Dossier fermé")
        );
        home.keys.get_mut("ctx_b").unwrap().folder = Some(FolderSession {
            id: "ha-folder:3".into(),
            choices: choices.clone(),
        });
        assert_eq!(
            home.select_folder_with("ctx_b", FOLDER, &valid_for_a, true, &lookup),
            Err("Dossier périmé")
        );
        assert_eq!(
            home.select_folder_with("ctx_a", SCENE, &valid_for_a, true, &lookup),
            Err("Action invalide")
        );
        assert_eq!(
            home.select_folder_with("ctx_a", "", &valid_for_a, true, &lookup),
            Err("Action invalide")
        );
        // Stale folderId (replaced by ha-folder:2) -> rejected.
        assert_eq!(
            home.select_folder_with(
                "ctx_a",
                FOLDER,
                &json!({"folderId":"ha-folder:1", "itemId":"0", "index":0}),
                true,
                &lookup,
            ),
            Err("Dossier périmé")
        );
        // Out-of-bounds, mismatched, non-canonical, negative or injected payloads -> rejected.
        for bad in [
            json!({"folderId":"ha-folder:2", "itemId":"2", "index":2}),
            json!({"folderId":"ha-folder:2", "itemId":"200", "index":200}),
            json!({"folderId":"ha-folder:2", "itemId":"0", "index":1}),
            json!({"folderId":"ha-folder:2", "itemId":"00", "index":0}),
            json!({"folderId":"ha-folder:2", "itemId":"+0", "index":0}),
            json!({"folderId":"ha-folder:2", "itemId":"-1", "index":-1}),
            json!({"folderId":"ha-folder:2", "itemId":"0", "index":"0"}),
            json!({"folderId":"ha-folder:2", "itemId":"99", "index":99, "entity":"lock.evil", "url":"http://evil.test"}),
        ] {
            assert_eq!(
                home.select_folder_with("ctx_a", FOLDER, &bad, true, &lookup),
                Err("Choix invalide"),
                "{bad}"
            );
        }
        // Offline -> rejected, session still intact until disappear/reconfigure.
        assert_eq!(
            home.select_folder_with("ctx_a", FOLDER, &valid_for_a, false, &lookup),
            Err("Home Assistant hors ligne")
        );
        assert!(home.keys["ctx_a"].folder.is_some());
        // willDisappear & reconfigure invalidate active sessions.
        home.brightness_disappear("ctx_b");
        assert_eq!(
            home.select_folder_with(
                "ctx_b",
                FOLDER,
                &json!({"folderId":"ha-folder:3", "itemId":"0", "index":0}),
                true,
                &lookup,
            ),
            Err("Action invalide")
        );
        home.reconfigure();
        assert_eq!(
            home.select_folder_with("ctx_a", FOLDER, &valid_for_a, true, &lookup),
            Err("Dossier fermé")
        );
        std::thread::sleep(Duration::from_millis(80));
        assert!(
            matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "aucun POST ne doit être émis pour des sélections forgées/périmées/hors borne"
        );
    }
    #[test]
    fn folder_valid_selection_posts_light_effect_and_select_option_to_local_rest() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let expected = [
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.salon", "effect":"Soirée d'été"}),
            ),
            (
                "/api/services/select/select_option",
                json!({"entity_id":"select.ambiance", "option":"Cinéma"}),
            ),
        ];
        let server = std::thread::spawn(move || {
            for (path, expected_body) in expected {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0; 2048];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    if let Some(split) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..split]);
                        let length: usize = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap();
                        if bytes.len() < split + 4 + length {
                            continue;
                        }
                        assert_eq!(
                            headers.lines().next().unwrap(),
                            format!("POST {path} HTTP/1.1")
                        );
                        let body: Value =
                            serde_json::from_slice(&bytes[split + 4..split + 4 + length]).unwrap();
                        assert_eq!(body, expected_body);
                        stream
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]",
                            )
                            .unwrap();
                        break;
                    }
                }
            }
        });
        let (mut home, _) = home_with(cfg(&origin), Some(secret(Some(&origin))));
        home.reconfigure();
        let light = Entity {
            state: "on".into(),
            attributes: json!({"effect_list":["Lecture", "Soirée d'été"]}),
        };
        let select = Entity {
            state: "Lecture".into(),
            attributes: json!({"options":["Cinéma", "Lecture"]}),
        };
        let lookup = |id: &str| match id {
            "light.salon" => Some(Some(light.clone())),
            "select.ambiance" => Some(Some(select.clone())),
            _ => Some(None),
        };
        let light_settings = json!({"kind":"light_effect", "entity":"light.salon"});
        let select_settings = json!({"kind":"select_option", "entity":"select.ambiance"});
        let light_choices = folder_choices(&light_settings, &lookup, &[]).unwrap();
        let select_choices = folder_choices(&select_settings, &lookup, &[]).unwrap();
        home.insert_key("ctx_light", FOLDER, &light_settings);
        home.insert_key("ctx_select", FOLDER, &select_settings);
        home.keys.get_mut("ctx_light").unwrap().folder = Some(FolderSession {
            id: "ha-folder:10".into(),
            choices: light_choices,
        });
        home.keys.get_mut("ctx_select").unwrap().folder = Some(FolderSession {
            id: "ha-folder:11".into(),
            choices: select_choices,
        });
        // Extra injected fields in payload must be ignored; only the snapshotted choice is posted.
        let light_payload = json!({
            "folderId":"ha-folder:10", "itemId":"1", "index":1,
            "entity":"lock.evil", "effect":"Hacked", "url":"http://evil.test"
        });
        home.select_folder_with("ctx_light", FOLDER, &light_payload, true, &lookup)
            .unwrap();
        assert!(home.keys["ctx_light"].folder.is_none());
        // Replay of the same valid selection is rejected immediately.
        assert_eq!(
            home.select_folder_with("ctx_light", FOLDER, &light_payload, true, &lookup),
            Err("Dossier fermé")
        );
        let reply = home.rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(reply.context, "ctx_light");
        assert_eq!(reply.result, Ok(0));
        let select_payload = json!({
            "folderId":"ha-folder:11", "itemId":"0", "index":0,
            "entity":"lock.evil", "option":"Hacked", "url":"http://evil.test"
        });
        home.select_folder_with("ctx_select", FOLDER, &select_payload, true, &lookup)
            .unwrap();
        assert!(home.keys["ctx_select"].folder.is_none());
        let reply = home.rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(reply.context, "ctx_select");
        assert_eq!(reply.result, Ok(0));
        server.join().unwrap();
    }
    #[test]
    fn brightness_local_ha_govee_quantized_tap_up_and_down() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        // Faux serveur HA local reproduisant la quantification govee_light_local
        // (ha = round(pct*255/100), dev_pct = floor(ha*100/255), raw = floor(dev_pct*255/100))
        // ainsi qu'un mode plafond (down) pour exercer la correction symétrique.
        #[derive(Clone, Copy)]
        enum Quant {
            Govee,
            CeilStep2,
            Unavailable,
        }
        struct FakeHa {
            raw: u8,
            quant: Quant,
            posts: Vec<u32>,
        }
        let state = Arc::new(Mutex::new(FakeHa {
            raw: 7,
            quant: Quant::Govee,
            posts: Vec::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let srv_state = state.clone();
        let srv_stop = stop.clone();
        let server = std::thread::spawn(move || {
            while !srv_stop.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0; 2048];
                let (req_line, body_bytes) = loop {
                    let n = stream.read(&mut chunk).unwrap();
                    if n == 0 {
                        break (String::new(), Vec::new());
                    }
                    bytes.extend_from_slice(&chunk[..n]);
                    if let Some(split) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..split]).into_owned();
                        let length: usize = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if bytes.len() < split + 4 + length {
                            continue;
                        }
                        let line = headers.lines().next().unwrap_or("").to_owned();
                        break (line, bytes[split + 4..split + 4 + length].to_vec());
                    }
                };
                if req_line.starts_with("POST /api/services/light/turn_on ") {
                    let body: Value = serde_json::from_slice(&body_bytes).unwrap();
                    let pct = body["brightness_pct"].as_u64().unwrap() as u32;
                    let mut st = srv_state.lock().unwrap();
                    st.posts.push(pct);
                    match st.quant {
                        Quant::Govee => {
                            let ha = (pct * 255 + 50) / 100;
                            let dev_pct = ha * 100 / 255;
                            st.raw = (dev_pct * 255 / 100) as u8;
                        }
                        Quant::CeilStep2 => {
                            // Quantifie au multiple pair supérieur (3% -> 4%, 2% -> 2%)
                            let dev_pct = pct.div_ceil(2) * 2;
                            st.raw = ((dev_pct * 255 + 50) / 100).min(255) as u8;
                        }
                        Quant::Unavailable => {}
                    }
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]",
                    );
                } else if req_line.starts_with("GET /api/states/light.salon ") {
                    let st = srv_state.lock().unwrap();
                    let payload = match st.quant {
                        Quant::Unavailable => json!({
                            "entity_id": "light.salon",
                            "state": "unavailable",
                            "attributes": {}
                        }),
                        _ => json!({
                            "entity_id": "light.salon",
                            "state": "on",
                            "attributes": {"brightness": st.raw}
                        }),
                    }
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        payload.len(),
                        payload
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        });

        let run_tap = |direction: &str, start_raw: u8, quant: Quant| -> (u8, Vec<u32>) {
            {
                let mut st = state.lock().unwrap();
                st.raw = start_raw;
                st.quant = quant;
                st.posts.clear();
            }
            let (mut home, _) = home_with(cfg(&origin), Some(secret(Some(&origin))));
            home.reconfigure();
            let light = Entity {
                state: "on".into(),
                attributes: json!({"brightness": start_raw}),
            };
            home.monitor.set_test_entity("light.salon", light);
            home.insert_key(
                "ctx",
                BRIGHTNESS,
                &json!({"entity":"light.salon","direction":direction}),
            );
            home.brightness_down("ctx", Instant::now()).unwrap();
            home.brightness_up("ctx");
            for _ in 0..8 {
                if home.bright_active.is_none() {
                    break;
                }
                let reply = home.bright_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                assert!(home.apply_brightness_reply(reply).is_none());
                home.brightness_dispatch();
            }
            assert!(home.bright_active.is_none());
            let st = state.lock().unwrap();
            (st.raw, st.posts.clone())
        };

        // 1. Clic + depuis brightness=7 (govee) : 4% échoue à bouger (reste à 7), correction 5% -> 12.
        let (final_up, posts_up) = run_tap("up", 7, Quant::Govee);
        assert!(
            final_up > 7,
            "brightness doit monter depuis 7, obtenu {final_up}"
        );
        assert_eq!(posts_up, vec![4, 5]);

        // 2. Clic - symétrique : avec govee depuis 12 (descend à 7) et avec quantification plafond depuis 10 (3% -> 10 inchangé, correction 2% -> 5).
        let (final_down_govee, posts_down_govee) = run_tap("down", 12, Quant::Govee);
        assert!(
            final_down_govee < 12,
            "brightness doit descendre depuis 12, obtenu {final_down_govee}"
        );
        assert_eq!(posts_down_govee, vec![4]);
        let (final_down_ceil, posts_down_ceil) = run_tap("down", 10, Quant::CeilStep2);
        assert!(
            final_down_ceil < 10,
            "brightness doit descendre depuis 10, obtenu {final_down_ceil}"
        );
        assert_eq!(posts_down_ceil, vec![3, 2]);

        // 3. État unavailable lors de la relecture HA : arrêt immédiat sans nouvelle tentative.
        let (_, posts_unavail) = run_tap("up", 7, Quant::Unavailable);
        assert_eq!(posts_unavail, vec![4]);

        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }
    #[test]
    fn brightness_quantized_tap_corrects_both_directions_and_bounds() {
        // Faux HA : brightness_pct → brightness (arrondi HA) → % appareil
        // tronqué → brightness publié par l'intégration locale.
        fn govee(raw: u8, pct: u32) -> u8 {
            let ha = (pct * 255 + 50) / 100;
            let device = ha * 100 / 255;
            let device = if device == raw as u32 * 100 / 255 {
                raw as u32 * 100 / 255
            } else {
                device
            };
            (device * 255 / 100) as u8
        }
        let now = Instant::now();
        for (start, direction) in [(7_u8, "up"), (10, "down")] {
            let mut raw = start;
            let mut p = Brightness::start(
                &json!({"entity":"light.salon","direction":direction}),
                Some(Some(Entity {
                    state: "on".into(),
                    attributes: json!({"brightness":start}),
                })),
                now,
            )
            .unwrap();
            // Reproduit keyUp suivi des réponses POST/GET, un envoi à la fois.
            p.sent = Some(p.target);
            p.in_flight = true;
            p.held = false;
            for _ in 0..=5 {
                raw = govee(raw, p.target);
                p.complete(now, Ok(())).unwrap();
                let before = p.target;
                p.correct_tap(Some(raw));
                if p.target == before {
                    break;
                }
                assert!(p.ready());
                p.sent = Some(p.target);
                p.in_flight = true;
            }
            assert!(
                if direction == "up" {
                    raw > start
                } else {
                    raw < start
                },
                "{direction}: {start} -> {raw}"
            );
            assert!(p.correction_attempts <= 5);
        }
        for (start, direction, expected) in [(255, "up", 100), (1, "down", 0)] {
            let mut p = Brightness::start(
                &json!({"entity":"light.salon","direction":direction}),
                Some(Some(Entity {
                    state: "on".into(),
                    attributes: json!({"brightness":start}),
                })),
                now,
            )
            .unwrap();
            assert_eq!(p.target, expected);
            p.sent = Some(p.target);
            p.held = false;
            p.correct_tap(Some(start));
            assert_eq!(p.target, expected);
        }
    }
    #[test]
    fn brightness_step_validation_and_hold_multiplier() {
        let now = Instant::now();
        for (setting, step) in [
            (json!(null), 1),
            (json!(5), 5),
            (json!(0), 1),
            (json!(26), 1),
            (json!("5"), 1),
            (json!(2.5), 1),
        ] {
            let mut p = Brightness::start(
                &json!({"entity":"light.salon","step":setting}),
                Some(Some(Entity {
                    state: "on".into(),
                    attributes: json!({"brightness":128}),
                })),
                now,
            )
            .unwrap();
            assert_eq!(p.step, step);
            assert_eq!(p.target, 50 + step);
            p.tick(now + Duration::from_millis(250));
            assert_eq!(p.target, 50 + 2 * step);
        }
    }
    #[test]
    fn brightness_first_hold_survives_slow_or_rate_limited_tap() {
        let now = Instant::now();
        let e = Entity {
            state: "on".into(),
            attributes: json!({"brightness":128,"supported_color_modes":["color_temp"]}),
        };
        let mut p = Brightness::start(
            &json!({"entity":"light.salon","direction":"up","mode":"white","hold":true}),
            Some(Some(e)),
            now,
        )
        .unwrap();
        assert_eq!(p.target, 51); // premier appui : +1 %
        p.sent = Some(p.target);
        p.in_flight = true; // POST initial lent : la rampe ne doit pas attendre sa réponse
        p.tick(now + Duration::from_millis(300));
        assert!(
            p.target > 51,
            "premier maintien : la rampe doit démarrer avant la réponse du tap"
        );
        assert!(!p.ready()); // jamais deux POST simultanés
        p.complete(now + Duration::from_secs(1), Err("Trop de requêtes"))
            .unwrap();
        assert_eq!(p.sent, None);
        assert!(p.ready());
        assert_eq!(p.next_send, now + Duration::from_secs(2));
        assert!(!p.can_send(now + Duration::from_secs(1)));
        assert!(p.can_send(now + Duration::from_secs(2)));
        p.sent = Some(p.target);
        p.in_flight = true;
        p.complete(now + Duration::from_secs(2), Err("Erreur temporaire"))
            .unwrap(); // HA transforme le 429 cloud en 5xx
        assert_eq!(p.next_send, now + Duration::from_secs(4));
        assert!(!p.can_send(now + Duration::from_secs(3)));
        p.sent = Some(p.target);
        p.in_flight = true;
        p.tick(now + Duration::from_secs(4)); // rampe coalescée pendant le POST réussi
        p.complete(now + Duration::from_secs(4), Ok(())).unwrap();
        assert_eq!(p.next_send, now + Duration::from_secs(4));
        assert_eq!(p.rate_limits, 0);
        assert!(p.can_send(now + Duration::from_secs(4)));
        let (_, body) = brightness_call(&p.entity, p.target, p.color_temp_kelvin);
        assert_eq!(body["color_temp_kelvin"], 4000);
        // Succès rapide : le prochain pas coalescé est expédiable immédiatement.
        let mut fast = Brightness::start(
            &json!({"entity":"light.salon","direction":"up","hold":true}),
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            })),
            now,
        )
        .unwrap();
        fast.sent = Some(fast.target);
        fast.in_flight = true;
        fast.tick(now + Duration::from_millis(250));
        fast.complete(now + Duration::from_millis(260), Ok(()))
            .unwrap();
        assert!(fast.can_send(now + Duration::from_millis(260)));
        assert!(!fast.can_send(now + Duration::from_millis(259)));
        // Relâchement pendant le backoff : aucun flush ni reprise à l'expiration.
        fast.sent = Some(fast.target);
        fast.in_flight = true;
        fast.complete(now + Duration::from_millis(300), Err("Trop de requêtes"))
            .unwrap();
        assert!(!fast.release(now + Duration::from_millis(400)));
        assert!(!fast.held);
        p.held = false;
        let stopped = p.target;
        p.tick(now + Duration::from_secs(5));
        assert_eq!(p.target, stopped);
        // Un tap seul reste de 1 % et n'est jamais transformé en rampe.
        let mut tap = Brightness::start(
            &json!({"entity":"light.salon","direction":"down","hold":true}),
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            })),
            now,
        )
        .unwrap();
        assert_eq!(tap.target, 49);
        tap.held = false;
        tap.tick(now + Duration::from_secs(2));
        assert_eq!(tap.target, 49);
    }
    #[test]
    fn brightness_plan_rejects_unknown_and_handles_ramp_release_disappear() {
        let now = Instant::now();
        let settings = json!({"entity":"light.salon","direction":"up","hold":true});
        assert!(Brightness::start(&settings, None, now).is_err());
        assert!(Brightness::start(&settings, Some(None), now).is_err());
        assert!(Brightness::start(&settings, Some(Some(ent("unknown"))), now).is_err());
        assert!(Brightness::start(&settings, Some(Some(ent("on"))), now).is_err());
        let e = Entity {
            state: "on".into(),
            attributes: json!({"brightness":128}),
        };
        let mut p = Brightness::start(&settings, Some(Some(e)), now).unwrap();
        assert_eq!(p.target, 51);
        assert_eq!(p.entity, "light.salon");
        p.tick(now + Duration::from_millis(249));
        assert_eq!(p.target, 51);
        p.tick(now + Duration::from_millis(250));
        assert_eq!(p.target, 52);
        p.in_flight = true;
        p.sent = Some(51);
        assert!(!p.ready());
        p.tick(now + Duration::from_millis(600));
        assert_eq!(p.target, 54);
        p.in_flight = false;
        assert!(p.ready()); // un seul dernier envoi, pas un envoi par pas
        p.held = false;
        p.tick(now + Duration::from_secs(5));
        assert_eq!(p.target, 54);
        let down = json!({"entity":"light.salon","direction":"down","hold":false});
        let mut p = Brightness::start(
            &down,
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"brightness":1}),
            })),
            now,
        )
        .unwrap();
        assert_eq!(p.target, 0);
        p.tick(now + Duration::from_secs(5));
        assert_eq!(p.target, 0);
        assert_eq!(
            brightness_call("light.salon", 0, None),
            (
                "/api/services/light/turn_off",
                json!({"entity_id":"light.salon"})
            )
        );
        assert_eq!(
            brightness_call("light.salon", 100, None),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.salon","brightness_pct":100})
            )
        );
    }
    #[test]
    fn brightness_mode_keep_and_white_kelvin_resolution() {
        let now = Instant::now();
        let h60a1_rgb = Entity {
            state: "on".into(),
            attributes: json!({
                "brightness": 90,
                "color_mode": "rgb",
                "supported_color_modes": ["color_temp", "rgb"],
                "min_color_temp_kelvin": 2200,
                "max_color_temp_kelvin": 6500
            }),
        };
        // 1. Défaut (mode absent) et mode keep explicite : aucun color_temp_kelvin envoyé.
        for settings in [
            json!({"entity":"light.chambre_plafonnier","direction":"up"}),
            json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"keep","kelvin":3000}),
        ] {
            let p = Brightness::start(&settings, Some(Some(h60a1_rgb.clone())), now).unwrap();
            assert_eq!(p.color_temp_kelvin, None);
            assert_eq!(
                brightness_call(&p.entity, p.target, p.color_temp_kelvin),
                (
                    "/api/services/light/turn_on",
                    json!({"entity_id":"light.chambre_plafonnier","brightness_pct":36})
                )
            );
        }
        // Mode invalide refusé.
        assert!(Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"rainbow"}),
            Some(Some(h60a1_rgb.clone())),
            now,
        )
        .is_err());
        // 2. Mode white, entité déjà en color_temp : conserve color_temp_kelvin courant.
        let h60a1_ct = Entity {
            state: "on".into(),
            attributes: json!({
                "brightness": 90,
                "color_mode": "color_temp",
                "color_temp_kelvin": 3200,
                "supported_color_modes": ["color_temp", "rgb"],
                "min_color_temp_kelvin": 2200,
                "max_color_temp_kelvin": 6500
            }),
        };
        let p = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"white","kelvin":5000}),
            Some(Some(h60a1_ct)),
            now,
        ).unwrap();
        assert_eq!(p.color_temp_kelvin, Some(3200));
        assert_eq!(
            brightness_call(&p.entity, p.target, p.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.chambre_plafonnier","brightness_pct":36,"color_temp_kelvin":3200})
            )
        );
        // 3. Mode white, entité en rgb avec kelvin réglé : utilise kelvin réglé.
        let p = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"white","kelvin":3000}),
            Some(Some(h60a1_rgb.clone())),
            now,
        ).unwrap();
        assert_eq!(p.color_temp_kelvin, Some(3000));
        assert_eq!(
            brightness_call(&p.entity, p.target, p.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.chambre_plafonnier","brightness_pct":36,"color_temp_kelvin":3000})
            )
        );
        // 4. Mode white, entité en rgb sans kelvin réglé : défaut 4000 K.
        let p = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"white"}),
            Some(Some(h60a1_rgb.clone())),
            now,
        )
        .unwrap();
        assert_eq!(p.color_temp_kelvin, Some(4000));
        assert_eq!(
            brightness_call(&p.entity, p.target, p.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.chambre_plafonnier","brightness_pct":36,"color_temp_kelvin":4000})
            )
        );
        // 5. Bornage min/max_color_temp_kelvin.
        let p_low = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"white","kelvin":1500}),
            Some(Some(h60a1_rgb.clone())),
            now,
        ).unwrap();
        assert_eq!(p_low.color_temp_kelvin, Some(2200));
        assert_eq!(
            brightness_call(&p_low.entity, p_low.target, p_low.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.chambre_plafonnier","brightness_pct":36,"color_temp_kelvin":2200})
            )
        );
        let p_high = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"white","kelvin":9000}),
            Some(Some(h60a1_rgb.clone())),
            now,
        ).unwrap();
        assert_eq!(p_high.color_temp_kelvin, Some(6500));
        assert_eq!(
            brightness_call(&p_high.entity, p_high.target, p_high.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.chambre_plafonnier","brightness_pct":36,"color_temp_kelvin":6500})
            )
        );
        // 6. Entité sans color_temp : aucun color_temp_kelvin envoyé.
        let rgb_only = Entity {
            state: "on".into(),
            attributes: json!({"brightness":90,"color_mode":"rgb","supported_color_modes":["rgb"]}),
        };
        let p_no_ct = Brightness::start(
            &json!({"entity":"light.anneau","direction":"up","mode":"white","kelvin":4000}),
            Some(Some(rgb_only)),
            now,
        )
        .unwrap();
        assert_eq!(p_no_ct.color_temp_kelvin, None);
        assert_eq!(
            brightness_call(&p_no_ct.entity, p_no_ct.target, p_no_ct.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.anneau","brightness_pct":36})
            )
        );
        // 7. Depuis éteint en mode white : allumage en blanc (1 %, 4000 K).
        let h60a1_off = Entity {
            state: "off".into(),
            attributes: json!({
                "supported_color_modes": ["color_temp", "rgb"],
                "min_color_temp_kelvin": 2200,
                "max_color_temp_kelvin": 6500
            }),
        };
        let p_off = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"up","mode":"white"}),
            Some(Some(h60a1_off)),
            now,
        )
        .unwrap();
        assert_eq!(p_off.target, 1);
        assert_eq!(
            brightness_call(&p_off.entity, p_off.target, p_off.color_temp_kelvin),
            (
                "/api/services/light/turn_on",
                json!({"entity_id":"light.chambre_plafonnier","brightness_pct":1,"color_temp_kelvin":4000})
            )
        );
        // 8. Passage à 1 % -> 0 % en mode white : turn_off inchangé sans kelvin.
        let h60a1_low = Entity {
            state: "on".into(),
            attributes: json!({
                "brightness": 1,
                "supported_color_modes": ["color_temp", "rgb"],
                "min_color_temp_kelvin": 2200,
                "max_color_temp_kelvin": 6500
            }),
        };
        let p_zero = Brightness::start(
            &json!({"entity":"light.chambre_plafonnier","direction":"down","mode":"white"}),
            Some(Some(h60a1_low)),
            now,
        )
        .unwrap();
        assert_eq!(p_zero.target, 0);
        assert_eq!(
            brightness_call(&p_zero.entity, p_zero.target, p_zero.color_temp_kelvin),
            (
                "/api/services/light/turn_off",
                json!({"entity_id":"light.chambre_plafonnier"})
            )
        );
    }
    #[test]
    fn brightness_lifecycle_stops_without_network_on_disappearance() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key(
            "ctx",
            BRIGHTNESS,
            &json!({"entity":"light.salon","direction":"up"}),
        );
        let now = Instant::now();
        assert!(home.brightness_down("ctx", now).is_err()); // monitor non connecté
        home.keys.get_mut("ctx").unwrap().brightness = Some(
            Brightness::start(
                &json!({"entity":"light.salon","direction":"up"}),
                Some(Some(Entity {
                    state: "off".into(),
                    attributes: json!({}),
                })),
                now,
            )
            .unwrap(),
        );
        home.brightness_up("ctx");
        assert!(home.keys["ctx"].brightness.as_ref().is_none_or(|p| !p.held));
        home.brightness_disappear("ctx"); // willDisappear
        assert!(!home.keys.contains_key("ctx"));
    }
    #[test]
    fn brightness_cancels_on_reconfigure_validates_action_and_handles_quick_repress() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key(
            "ctx",
            BRIGHTNESS,
            &json!({"entity":"light.salon","direction":"up","hold":true}),
        );
        home.insert_key("toggle", TOGGLE, &json!({"entity":"light.salon"}));
        let now = Instant::now();
        // Action non-luminosité refusée sur brightness_down.
        assert_eq!(home.brightness_down("toggle", now), Err("Action invalide"));
        let on_50 = || {
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            }))
        };
        // Re-appui rapide après keyUp pendant qu'un appel est encore en vol :
        // repart de la cible locale (51 -> 52) sans lancer de seconde requête, et ignore un doublon keyDown.
        let mut plan = Brightness::start(
            &json!({"entity":"light.salon","direction":"up","hold":true}),
            on_50(),
            now,
        )
        .unwrap();
        plan.in_flight = true;
        plan.sent = Some(51);
        home.keys.get_mut("ctx").unwrap().brightness = Some(plan);
        home.bright_active = Some(42);
        home.brightness_up("ctx");
        assert!(!home.keys["ctx"].brightness.as_ref().unwrap().held);
        home.brightness_down_with("ctx", on_50(), now + Duration::from_millis(50))
            .unwrap();
        let active = home.keys["ctx"].brightness.as_ref().unwrap();
        assert!(active.held && active.in_flight && active.sent == Some(51) && active.target == 52);
        home.brightness_down_with("ctx", on_50(), now + Duration::from_millis(60))
            .unwrap();
        assert_eq!(home.keys["ctx"].brightness.as_ref().unwrap().target, 52);
        // Reconfiguration : annule toute rampe et libère bright_active.
        home.reconfigure();
        assert!(home.keys["ctx"].brightness.is_none());
        assert_eq!(home.bright_active, None);
    }
    #[test]
    fn scene_key_settings_survive_appearance_and_legacy_settings_stay_unchanged() {
        let (mut home, _) = home_with(Config::default(), None);
        let scene = json!({"kind":"light_effect","entity":"light.salon","effect":"Été"});
        home.insert_key("scene", SCENE, &scene);
        home.insert_key(
            "old",
            TOGGLE,
            &json!({"entity":"light.salon","url":"http://legacy.local"}),
        );
        assert_eq!(home.keys["scene"].settings, scene);
        assert_eq!(home.keys["old"].settings["entity"], "light.salon");
        assert_eq!(home.keys["old"].settings["url"], "http://legacy.local");
    }
    #[test]
    fn scene_plan_rejects_invalid_sources_without_request() {
        let light = Entity {
            state: "on".into(),
            attributes: json!({"effect_list":["Été", "Ete"]}),
        };
        let select = Entity {
            state: "off".into(),
            attributes: json!({"options":["Cinéma"]}),
        };
        let scene = Entity {
            state: "2026-01-02T03:04:05+00:00".into(),
            attributes: json!({}),
        };
        let lookup = |id: &str| match id {
            "light.salon" => Some(Some(light.clone())),
            "select.mode" | "input_select.mode" => Some(Some(select.clone())),
            "scene.salon" => Some(Some(scene.clone())),
            "scene.indisponible" => Some(Some(Entity {
                state: "UnAvAiLaBlE".into(),
                attributes: json!({}),
            })),
            _ => Some(None),
        };
        assert_eq!(
            scene_call(
                &json!({"kind":"light_effect", "entity":"light.salon", "effect":"Été"}),
                &lookup
            )
            .unwrap(),
            (
                "/api/services/light/turn_on".to_owned(),
                json!({"entity_id":"light.salon", "effect":"Été"})
            )
        );
        assert_eq!(
            scene_call(
                &json!({"kind":"select_option", "entity":"input_select.mode", "option":"Cinéma"}),
                &lookup
            )
            .unwrap()
            .0,
            "/api/services/input_select/select_option"
        );
        assert_eq!(
            scene_call(&json!({"kind":"scene", "entity":"scene.salon"}), &lookup).unwrap(),
            (
                "/api/services/scene/turn_on".to_owned(),
                json!({"entity_id":"scene.salon"})
            )
        );
        for settings in [
            json!({"kind":"light_effect","entity":"select.mode","effect":"Été"}),
            json!({"kind":"light_effect","entity":"light.salon","effect":""}),
            json!({"kind":"light_effect","entity":"light.salon","effect":"été"}),
            json!({"kind":"light_effect","entity":"light.salon","effect":"A".repeat(129)}),
            json!({"kind":"select_option","entity":"select.mode","option":"Absent"}),
            json!({"kind":"select_option","entity":"select.mode","option":""}),
            json!({"kind":"select_option","entity":"scene.salon","option":"Cinéma"}),
            json!({"kind":"scene","entity":"scene.indisponible"}),
            json!({"kind":"scene","entity":"scene.absente"}),
            json!({"kind":"scene","entity":"scene.salon/evil"}),
            json!({"kind":"unknown","entity":"scene.salon"}),
        ] {
            assert!(scene_call(&settings, &lookup).is_err(), "{settings}");
        }
        assert!(scene_call(&json!({"kind":"scene","entity":"scene.salon"}), &|_| None).is_err());
        assert!(scene_call(
            &json!({"kind":"light_effect","entity":"light.salon","effect":"Été"}),
            &|_| Some(Some(Entity {
                state: "unknown".into(),
                attributes: json!({"effect_list":["Été"]})
            }))
        )
        .is_err());
        assert!(scene_call(
            &json!({"kind":"select_option","entity":"select.mode","option":"Cinéma"}),
            &|_| Some(Some(Entity {
                state: "on".into(),
                attributes: json!({})
            }))
        )
        .is_err());
    }
    #[test]
    fn invalid_scene_plan_makes_no_http_request() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let config = cfg(&origin);
        let secret = secret(Some(&origin));
        let invalid = json!({"kind":"light_effect", "entity":"light.salon", "effect":"Absent"});
        let planned = scene_call(&invalid, &|_| {
            Some(Some(Entity {
                state: "on".into(),
                attributes: json!({"effect_list":["Été"]}),
            }))
        });
        if let Ok((path, body)) = planned {
            request(&config, &secret, &path, body).unwrap();
        }
        assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    }
    #[test]
    fn scene_rest_uses_shared_origin_and_exact_utf8_payload() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let config = cfg(&origin);
        let secret = secret(Some(&origin));
        let cases = [
            (
                json!({"kind":"light_effect","entity":"light.salon","effect":"Été"}),
                json!({"effect_list":["Été"]}),
                "/api/services/light/turn_on",
                json!({"entity_id":"light.salon","effect":"Été"}),
            ),
            (
                json!({"kind":"select_option","entity":"select.mode","option":"Cinéma"}),
                json!({"options":["Cinéma"]}),
                "/api/services/select/select_option",
                json!({"entity_id":"select.mode","option":"Cinéma"}),
            ),
            (
                json!({"kind":"select_option","entity":"input_select.mode","option":"Invités"}),
                json!({"options":["Invités"]}),
                "/api/services/input_select/select_option",
                json!({"entity_id":"input_select.mode","option":"Invités"}),
            ),
            (
                json!({"kind":"scene","entity":"scene.salon","url":"http://evil.test","domain":"evil","service":"evil"}),
                json!({}),
                "/api/services/scene/turn_on",
                json!({"entity_id":"scene.salon"}),
            ),
        ];
        let requests = cases.clone();
        let server = std::thread::spawn(move || {
            for (_, _, path, expected) in cases {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0; 2048];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    if let Some(split) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..split]);
                        let length: usize = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap();
                        if bytes.len() < split + 4 + length {
                            continue;
                        }
                        assert_eq!(
                            headers.lines().next().unwrap(),
                            format!("POST {path} HTTP/1.1")
                        );
                        let body: Value =
                            serde_json::from_slice(&bytes[split + 4..split + 4 + length]).unwrap();
                        assert_eq!(body, expected);
                        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]").unwrap();
                        break;
                    }
                }
            }
        });
        for (settings, attributes, _, _) in requests {
            let (path, body) = scene_call(&settings, &|_| {
                Some(Some(Entity {
                    state: "on".into(),
                    attributes: attributes.clone(),
                }))
            })
            .unwrap();
            request(&config, &secret, &path, body).unwrap();
        }
        server.join().unwrap();
    }
    #[test]
    fn brightness_rest_payload_reaches_only_local_server() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = cfg(&format!("http://127.0.0.1:{port}"));
        let secret = secret(Some(&format!("http://127.0.0.1:{port}")));
        let server = std::thread::spawn(move || {
            for (expected, pct) in [("turn_on", Some(51)), ("turn_off", None)] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0; 2048];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    if let Some(split) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..split]);
                        let length = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap();
                        if bytes.len() < split + 4 + length {
                            continue;
                        }
                        let path = headers.lines().next().unwrap();
                        assert!(path.contains(&format!("/api/services/light/{expected}")));
                        let body: Value =
                            serde_json::from_slice(&bytes[split + 4..split + 4 + length]).unwrap();
                        assert_eq!(body["entity_id"], "light.salon");
                        assert_eq!(body.get("brightness_pct").and_then(Value::as_u64), pct);
                        break;
                    }
                }
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]",
                    )
                    .unwrap();
            }
        });
        for target in [51, 0] {
            let (path, body) = brightness_call("light.salon", target, None);
            request(&config, &secret, path, body).unwrap();
        }
        server.join().unwrap();
    }
    #[test]
    fn url_validation() {
        assert_eq!(
            endpoint("http://homeassistant.local:8123", "/api/")
                .unwrap()
                .as_str(),
            "http://homeassistant.local:8123/api/"
        );
        for url in [
            "ftp://host",
            "https://user:pass@host/",
            "http://host/path",
            "http://host/?x=1",
        ] {
            assert!(endpoint(url, "/api/").is_err());
        }
    }
    #[test]
    fn service_validation() {
        assert_eq!(
            service_body(&json!({"entity":"light.salon", "data":"{\"brightness\":50,\"entity_id\":\"switch.other\"}"})).unwrap(),
            json!({"brightness":50,"entity_id":"light.salon"})
        );
        assert!(service_body(&json!({"entity":"../admin", "data":"{}"})).is_err());
        assert!(service_body(&json!({"entity":"light.salon", "data":"[]"})).is_err());
    }
    #[test]
    fn preset_hints_expose_only_bounded_options_and_bounds() {
        let sel = Entity {
            state: "a".into(),
            attributes: json!({"options":["a","", "b", 3], "secret":"x"}),
        };
        assert_eq!(
            preset_hints("input_select", &sel),
            vec![("options", json!(["a", "b"]))]
        );
        assert!(preset_hints("light", &sel).is_empty());
        let num = Entity {
            state: "5".into(),
            attributes: json!({"min":0, "max":40.5, "step":0.5}),
        };
        assert_eq!(preset_hints("input_number", &num).len(), 3);
        let clim = Entity {
            state: "heat".into(),
            attributes: json!({"hvac_modes":["off","heat"]}),
        };
        assert_eq!(
            preset_hints("climate", &clim),
            vec![("hvac_modes", json!(["off", "heat"]))]
        );
        let many = Entity {
            state: "a".into(),
            attributes: json!({"options": (0..300).map(|i| format!("o{i}")).collect::<Vec<_>>()}),
        };
        assert_eq!(
            preset_hints("select", &many)[0].1.as_array().unwrap().len(),
            200
        );
        let effects = Entity {
            state: "on".into(),
            attributes: json!({"effect_list": (0..250).map(|i| format!("Effet {i}")).collect::<Vec<_>>()}),
        };
        let light_hints = preset_hints("light", &effects);
        assert_eq!(light_hints[0].0, "effect_list");
        assert_eq!(light_hints[0].1.as_array().unwrap().len(), 200);
        let light_ct = Entity {
            state: "on".into(),
            attributes: json!({
                "supported_color_modes": ["color_temp", "rgb"],
                "min_color_temp_kelvin": 2200,
                "max_color_temp_kelvin": 6500,
                "color_temp_kelvin": 4000
            }),
        };
        let ct_hints = preset_hints("light", &light_ct);
        assert!(ct_hints.contains(&("supported_color_modes", json!(["color_temp", "rgb"]))));
        assert!(ct_hints.contains(&("min_color_temp_kelvin", json!(2200.0))));
        assert!(ct_hints.contains(&("max_color_temp_kelvin", json!(6500.0))));
        assert!(ct_hints.contains(&("color_temp_kelvin", json!(4000.0))));
    }
    fn st(state: &str) -> Lookup {
        Some(Some(ent(state)))
    }
    fn grp(ids: &[&str]) -> Group {
        Group::new(
            "g1",
            "Salon",
            &ids.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
        .unwrap()
    }
    #[test]
    fn single_entity_body_is_unchanged_and_group_body_is_an_array() {
        let one =
            service_body(&json!({"entity":"light.a", "data":"{\"brightness_pct\":40}"})).unwrap();
        assert_eq!(one, json!({"brightness_pct":40, "entity_id":"light.a"}));
        let ids = vec![
            "light.a".to_string(),
            "switch.b".to_string(),
            "light.a".to_string(),
        ];
        let many = service_body_for(&json!({"data":""}), &ids).unwrap();
        assert_eq!(many, json!({"entity_id":["light.a","switch.b"]}));
        // l'entity_id des données avancées ne contourne jamais la cible
        let forced = service_body_for(&json!({"data":"{\"entity_id\":\"lock.x\"}"}), &ids).unwrap();
        assert_eq!(forced["entity_id"], json!(["light.a", "switch.b"]));
        assert!(service_body_for(&json!({}), &["light.a".into(), "bad id".into()]).is_err());
        assert!(service_body_for(&json!({}), &[]).is_err());
        let big: Vec<String> = (0..51).map(|i| format!("light.l{i}")).collect();
        assert!(service_body_for(&json!({}), &big).is_err());
        assert!(service_body(&json!({"entity":"nope"})).is_err());
    }
    #[test]
    fn group_state_semantics() {
        assert_eq!(group_state(&[st("off"), st("on")]), GroupState::On);
        assert_eq!(
            group_state(&[st("off"), st("unavailable")]),
            GroupState::Off
        );
        assert_eq!(group_state(&[st("off"), Some(None)]), GroupState::Off);
        assert_eq!(group_state(&[Some(None), Some(None)]), GroupState::Missing);
        assert_eq!(group_state(&[st("on"), None]), GroupState::Offline);
        assert_eq!(group_state(&[]), GroupState::Offline);
        assert_eq!(group_toggle_service(&[st("on"), st("off")]), Ok("turn_off"));
        assert_eq!(group_toggle_service(&[st("on"), st("on")]), Ok("turn_off"));
        assert_eq!(group_toggle_service(&[st("off"), st("off")]), Ok("turn_on"));
        assert!(group_toggle_service(&[None]).is_err());
    }
    #[test]
    fn plans_for_entity_and_group_keys() {
        let groups = vec![grp(&["light.a", "switch.b"])];
        let seen = |id: &str| if id == "light.a" { st("on") } else { st("off") };
        // touche existante (entité seule) : aucune lecture d'état, bascule native
        let single = plan(Job::Toggle, &json!({"entity":"light.a"}), &groups, &seen).unwrap();
        assert_eq!(
            single,
            Plan {
                ids: vec!["light.a".into()],
                domain_service: None
            }
        );
        // une entité invalide reste refusée, groupe vide de sens inconnu aussi
        assert!(plan(Job::Toggle, &json!({"entity":"x"}), &groups, &seen).is_err());
        assert_eq!(
            plan(Job::Service, &json!({"group":"nope"}), &groups, &seen),
            Err("Groupe introuvable")
        );
        // groupe mixte : au moins une allumée → tout éteindre via homeassistant
        let g = json!({"group":"g1", "domain":"homeassistant", "service":"toggle"});
        let p = plan(Job::Service, &g, &groups, &seen).unwrap();
        assert_eq!(p.ids, vec!["light.a", "switch.b"]);
        assert_eq!(p.domain_service, Some(("homeassistant", "turn_off")));
        let all_off = |_: &str| st("off");
        assert_eq!(
            plan(Job::Toggle, &json!({"group":"g1"}), &groups, &all_off)
                .unwrap()
                .domain_service,
            Some(("homeassistant", "turn_on"))
        );
        // allumer / éteindre : pas de lecture d'état (états non requis)
        let offline = |_: &str| None;
        let on = json!({"group":"g1", "domain":"homeassistant", "service":"turn_on"});
        assert_eq!(
            plan(Job::Service, &on, &groups, &offline)
                .unwrap()
                .domain_service,
            None
        );
        // bascule sans connexion : refus, aucune écriture
        assert_eq!(
            plan(Job::Toggle, &json!({"group":"g1"}), &groups, &offline),
            Err("États indisponibles")
        );
        // un service d'entité unique nommé toggle n'est pas réinterprété
        let single_toggle =
            json!({"entity":"light.a", "domain":"homeassistant", "service":"toggle"});
        assert_eq!(
            plan(Job::Service, &single_toggle, &groups, &offline)
                .unwrap()
                .domain_service,
            None
        );
    }
    #[test]
    fn toggle_ignores_stale_service_fields_and_runs_chosen_command() {
        let groups = vec![grp(&["light.a", "switch.b"])];
        let off = |_: &str| None;
        let plan_of = |s: Value| plan(Job::Toggle, &s, &groups, &off).unwrap();
        // ancienne touche Toggle : domain/service saisis à tort sont ignorés
        let stale = json!({"entity":"light.a", "domain":"light", "service":"turn_off"});
        assert!(!toggle_runs_service(&stale));
        assert_eq!(plan_of(stale).domain_service, None);
        assert!(!toggle_runs_service(
            &json!({"entity":"light.a", "command":"toggle", "domain":"light", "service":"turn_off"})
        ));
        // commande explicite : service du préréglage, cible validée comme Job::Service
        let cmd =
            json!({"entity":"light.a", "command":"off", "domain":"light", "service":"turn_off"});
        assert!(toggle_runs_service(&cmd));
        let p = plan_of(cmd.clone());
        assert_eq!(
            (p.ids, p.domain_service),
            (vec!["light.a".to_string()], None)
        );
        assert_eq!(
            service_body_for(&cmd, &["light.a".into()]).unwrap(),
            json!({"entity_id":"light.a"})
        );
        assert!(plan(
            Job::Toggle,
            &json!({"entity":"bad", "command":"off"}),
            &groups,
            &off
        )
        .is_err());
        // groupe : Tout allumer sans lecture d'état ; Basculer garde la sémantique du groupe
        let all_on =
            json!({"group":"g1", "command":"on", "domain":"homeassistant", "service":"turn_on"});
        let p = plan_of(all_on);
        assert_eq!(p.ids, vec!["light.a", "switch.b"]);
        assert_eq!(p.domain_service, None);
        let seen = |id: &str| if id == "light.a" { st("on") } else { st("off") };
        let tg =
            json!({"group":"g1", "command":"toggle", "domain":"homeassistant", "service":"toggle"});
        assert_eq!(
            plan(Job::Toggle, &tg, &groups, &seen)
                .unwrap()
                .domain_service,
            Some(("homeassistant", "turn_off"))
        );
        assert_eq!(safe_settings(&json!({"command":"off"}))["command"], "off");
        // chemins d'API réellement appelés
        let call = |s: &Value| {
            let pl = plan(Job::Toggle, s, &groups, &seen).unwrap();
            service_call(Job::Toggle, s, &pl).unwrap().0
        };
        assert_eq!(
            call(&json!({"entity":"light.a", "domain":"light", "service":"turn_off"})),
            "/api/services/homeassistant/toggle"
        );
        assert_eq!(
            call(
                &json!({"entity":"light.a", "command":"off", "domain":"light", "service":"turn_off"})
            ),
            "/api/services/light/turn_off"
        );
        assert_eq!(
            call(
                &json!({"group":"g1", "command":"on", "domain":"homeassistant", "service":"turn_on"})
            ),
            "/api/services/homeassistant/turn_on"
        );
        assert_eq!(call(&tg), "/api/services/homeassistant/turn_off");
        let bad = json!({"entity":"light.a", "command":"off", "domain":"li ght", "service":"x"});
        let pl = plan(Job::Toggle, &bad, &groups, &seen).unwrap();
        assert_eq!(
            service_call(Job::Toggle, &bad, &pl),
            Err("Service invalide")
        );
    }
    #[test]
    fn groups_are_created_edited_and_deleted_with_persistence() {
        let (mut home, _) = home_with(cfg(""), None);
        home.persist_groups = |_| Ok(());
        let ids = json!(["light.a", "switch.b"]);
        let id = home
            .save_group(&json!({"name":"Salon", "entities":ids}))
            .unwrap();
        assert_eq!(home.groups.len(), 1);
        assert_eq!(
            home.save_group(&json!({"name":"salon", "entities":["light.c"]})),
            Err("Nom de groupe déjà utilisé")
        );
        assert_eq!(
            home.save_group(&json!({"id":"inconnu", "name":"X", "entities":["light.c"]})),
            Err("Groupe introuvable")
        );
        assert!(home
            .save_group(&json!({"name":"Vide", "entities":[]}))
            .is_err());
        home.save_group(&json!({"id":id, "name":"Salon 2", "entities":["light.c"]}))
            .unwrap();
        assert_eq!(home.groups[0].name, "Salon 2");
        assert_eq!(home.groups[0].entities, vec!["light.c"]);
        let payload = home.groups_payload(Some(&id), None);
        assert_eq!(payload["groups"][0]["name"], "Salon 2");
        assert_eq!(payload["saved"], json!(id));
        // un échec d'écriture ne modifie pas l'état en mémoire
        home.persist_groups = |_| Err("Stockage impossible");
        assert!(home
            .save_group(&json!({"name":"Autre", "entities":["light.d"]}))
            .is_err());
        assert!(home.delete_group(&id).is_err());
        assert_eq!(home.groups.len(), 1);
        home.persist_groups = |_| Ok(());
        home.delete_group(&id).unwrap();
        assert!(home.groups.is_empty());
        assert_eq!(home.delete_group(&id), Err("Groupe introuvable"));
        for i in 0..MAX_GROUPS {
            home.save_group(&json!({"name":format!("G{i}"), "entities":["light.a"]}))
                .unwrap();
        }
        assert_eq!(
            home.save_group(&json!({"name":"Trop", "entities":["light.a"]})),
            Err("Maximum 50 groupes")
        );
    }
    #[test]
    fn group_key_settings_keep_the_group_and_old_keys_have_none() {
        assert_eq!(safe_settings(&json!({"group":"g1"}))["group"], "g1");
        assert_eq!(safe_settings(&json!({"entity":"light.a"}))["group"], "");
    }
    #[test]
    fn label_and_settings_never_carry_a_token() {
        assert_eq!(state_label(&ent("19.5")), "19.5 °C");
        let safe = safe_settings(&json!({"token":"secret", "url":"http://ha:8123", "refresh":0}));
        assert!(safe.get("token").is_none());
        assert_eq!(safe["refresh"], 2);
        assert_eq!(safe["url"], "http://ha:8123");
    }
    #[derive(Default)]
    struct MemVault(std::sync::Mutex<Option<Secret>>);
    impl Vault for MemVault {
        fn load(&self) -> Result<Option<Secret>, &'static str> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, s: &Secret) -> Result<(), &'static str> {
            *self.0.lock().unwrap() = Some(s.clone());
            Ok(())
        }
        fn clear(&self) -> Result<(), &'static str> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }
    fn home_with(config: Config, secret: Option<Secret>) -> (Home, Arc<MemVault>) {
        let vault = Arc::new(MemVault(std::sync::Mutex::new(secret)));
        let mut home = Home::with(config, Monitor::inert(), vault.clone());
        home.persist = |_| Ok(());
        (home, vault)
    }
    fn secret(origin: Option<&str>) -> Secret {
        Secret {
            token: "tok".into(),
            origin: origin.map(str::to_owned),
        }
    }
    fn cfg(url: &str) -> Config {
        Config {
            url: url.into(),
            insecure: false,
        }
    }

    #[test]
    fn migration_collects_origins_and_never_adopts() {
        let (mut home, _) = home_with(Config::default(), None);
        home.observe(&json!({"url":" http://ha.local:8123 ", "insecure":true, "entity":"light.a"}));
        home.observe(&json!({"entity":"light.b"}));
        home.observe(&json!({"url":"ftp://x"}));
        home.observe(&json!({"url":"http://HA.local:8123/", "entity":"light.c"}));
        assert_eq!(home.config, Config::default(), "rien n'est appliqué");
        let p = home.status_payload();
        assert_eq!(p["code"], "suggestion");
        assert_eq!(p["suggestion"]["url"], "http://ha.local:8123");
        assert_eq!(p["configured"], false);
        // Deux origines distinctes : aucune suggestion, aucune adoption.
        home.observe(&json!({"url":"http://autre.local:8123"}));
        let p = home.status_payload();
        assert_eq!(p["code"], "not_configured");
        assert!(p.get("suggestion").is_none());
        assert_eq!(home.config, Config::default());
        // Une configuration existante n'est jamais écrasée ni suggérée.
        let (mut set, _) = home_with(cfg("http://other:8123"), None);
        set.observe(&json!({"url":"http://ha.local:8123"}));
        assert!(set.seen.is_empty());
        // Les réglages de touche gardent leur ancienne URL.
        assert_eq!(
            safe_settings(&json!({"url":"http://a:1"}))["url"],
            "http://a:1"
        );
    }
    #[test]
    fn two_keys_with_different_origins_adopt_nothing() {
        let (mut home, vault) = home_with(Config::default(), Some(secret(None)));
        home.observe(&json!({"url":"http://a.local:8123"}));
        home.observe(&json!({"url":"http://b.local:8123"}));
        assert!(suggestion(&home.config, &home.seen).is_none());
        assert_eq!(vault.load().unwrap().unwrap().origin, None);
    }
    #[test]
    fn save_to_a_new_origin_without_token_invalidates_the_token() {
        let (mut home, vault) = home_with(
            cfg("http://192.168.1.2:8123"),
            Some(secret(Some("http://192.168.1.2:8123"))),
        );
        // Même origine : jeton conservé.
        assert_eq!(
            home.save_connection(&json!({"url":"http://192.168.1.2:8123/"}), true),
            Ok(())
        );
        assert!(vault.load().unwrap().is_some());
        // Nouvelle origine sans jeton : effacé.
        assert_eq!(
            home.save_connection(&json!({"url":"http://192.168.1.9:8123"}), true),
            Ok(())
        );
        assert_eq!(vault.load().unwrap(), None, "jeton invalidé");
        assert_eq!(home.config.url, "http://192.168.1.9:8123");
        // Avec jeton : lié à la nouvelle origine.
        assert_eq!(
            home.save_connection(
                &json!({"url":"http://192.168.1.7:8123", "token":"new"}),
                true
            ),
            Ok(())
        );
        let s = vault.load().unwrap().unwrap();
        assert_eq!(
            (s.token.as_str(), s.origin.as_deref()),
            ("new", Some("http://192.168.1.7:8123"))
        );
    }
    #[test]
    fn legacy_secret_is_bound_once_to_the_current_origin() {
        let (mut home, vault) = home_with(cfg("http://192.168.1.2:8123"), Some(secret(None)));
        home.reconfigure();
        assert!(home.has_token && !home.mismatch);
        assert_eq!(
            vault.load().unwrap().unwrap().origin.as_deref(),
            Some("http://192.168.1.2:8123")
        );
    }
    #[test]
    fn mismatched_secret_is_reported_and_not_used() {
        let (mut home, _) = home_with(
            cfg("http://192.168.1.2:8123"),
            Some(secret(Some("http://10.0.0.1:8123"))),
        );
        home.reconfigure();
        assert!(home.mismatch);
        let p = home.status_payload();
        assert_eq!(p["code"], "token_mismatch");
        assert_eq!(p["message"], MISMATCH);
        assert_eq!(p["hasToken"], false);
    }
    #[test]
    fn insecure_is_refused_on_a_public_host() {
        let (mut home, vault) = home_with(Config::default(), None);
        let r = home.save_connection(
            &json!({"url":"https://ha.example.org", "insecure":true, "token":"t"}),
            true,
        );
        assert_eq!(r, Err(INSECURE_REFUSED));
        assert_eq!(home.config, Config::default());
        assert_eq!(vault.load().unwrap(), None, "rien n'est enregistré");
        home.save_error = INSECURE_REFUSED.into();
        assert_eq!(home.status_payload()["saveError"], INSECURE_REFUSED);
        // Hôte local : accepté.
        assert_eq!(
            home.save_connection(
                &json!({"url":"https://192.168.1.2:8123", "insecure":true}),
                true
            ),
            Ok(())
        );
        assert!(home.config.insecure);
    }
    #[test]
    fn request_to_another_origin_is_refused_without_network() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = cfg(&format!("http://127.0.0.1:{port}"));
        let other = secret(Some("http://autre.local:8123"));
        assert_eq!(
            request(&config, &other, "/api/services/light/toggle", json!({})),
            Err(MISMATCH)
        );
        assert_eq!(
            request(
                &config,
                &secret(None),
                "/api/services/light/toggle",
                json!({})
            ),
            Err(MISMATCH)
        );
        std::thread::sleep(Duration::from_millis(150));
        assert!(
            listener.accept().is_err(),
            "le serveur témoin ne reçoit aucune connexion"
        );
    }
    #[test]
    fn status_messages_explain_the_cause() {
        let none = Config::default();
        assert_eq!(
            status_code(&none, false, false, false, &Status::Disabled),
            "not_configured"
        );
        assert!(status_message("not_configured", &Status::Disabled)
            .contains("Configure l'URL et le jeton"));
        let cfg = Config {
            url: "http://ha:8123".into(),
            insecure: false,
        };
        assert_eq!(
            status_code(&cfg, false, false, false, &Status::Disabled),
            "no_token"
        );
        assert_eq!(
            status_code(&cfg, true, false, false, &Status::AuthFailed("x".into())),
            "auth_failed"
        );
        assert_eq!(
            status_code(
                &cfg,
                true,
                false,
                false,
                &Status::Reconnecting {
                    attempt: 1,
                    error: "e".into()
                }
            ),
            "reconnecting"
        );
        assert_eq!(
            status_code(&cfg, true, false, false, &Status::Connected),
            "connected"
        );
    }
    #[test]
    fn segments_hidden_and_registry_device_ids_exposed_in_list() {
        assert!(is_segment_entity("light.neon_segment_11", "Neon"));
        assert!(is_segment_entity("light.neon", "Neon Segment 12"));
        assert!(!is_segment_entity("light.neon", "Segmented light"));
        let monitor = Monitor::inert();
        for (id, name) in [
            ("light.neon", "Neon"),
            ("select.neon_scene", "Scene selector"),
            ("light.neon_segment_11", "Neon Segment 11"),
            ("light.other_piece", "Segment 12"),
        ] {
            monitor.set_test_entity(
                id,
                Entity {
                    state: "on".into(),
                    attributes: json!({"friendly_name":name}),
                },
            );
        }
        monitor.set_test_device_id("light.neon", "device-neon");
        monitor.set_test_device_id("select.neon_scene", "device-neon");
        let mut home = Home::with(
            cfg("http://ha:8123"),
            monitor,
            Arc::new(MemVault::default()),
        );
        home.has_token = true;
        let payload = home.list_payload();
        assert_eq!(payload["status"], "ok");
        let entities = payload["entities"].as_array().unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0]["device_id"], "device-neon");
        assert_eq!(entities[1]["device_id"], "device-neon");
    }
    #[test]
    fn disconnected_list_is_an_explained_error_and_never_has_a_token() {
        let home = Home::with(
            Config::default(),
            Monitor::inert(),
            Arc::new(MemVault::default()),
        );
        let list = home.list_payload();
        assert_eq!(list["status"], "error");
        assert_eq!(list["entities"], json!([]));
        assert!(!list["message"].as_str().unwrap().is_empty());
        assert!(
            !home.status_payload().to_string().contains("token\":\""),
            "aucun champ jeton"
        );
    }

    fn auto(settings: Value) -> (Auto, Instant) {
        (Auto::new(&safe_settings(&settings)), Instant::now())
    }
    fn at(t0: Instant, s: u64) -> Instant {
        t0 + Duration::from_secs(s)
    }
    fn on(state: &str) -> Option<Option<Entity>> {
        Some(Some(Entity {
            state: state.into(),
            attributes: json!({}),
        }))
    }
    #[test]
    fn auto_publishes_state_unknown_and_edges_only_on_real_changes() {
        let (mut a, t0) = auto(
            json!({"entity":"binary_sensor.presence","op":"eq","value":"off","hold_seconds":"30"}),
        );
        assert_eq!(
            a.step(at(t0, 0), None),
            vec![Out::State(None)],
            "déconnecté : inconnu"
        );
        assert_eq!(a.step(at(t0, 1), None), vec![], "pas de répétition");
        assert_eq!(a.step(at(t0, 2), on("on")), vec![Out::State(Some(false))]);
        assert_eq!(a.step(at(t0, 3), on("off")), vec![]);
        assert_eq!(
            a.step(at(t0, 33), on("off")),
            vec![
                Out::State(Some(true)),
                Out::Trigger {
                    edge: "active",
                    initial: false
                }
            ]
        );
        assert_eq!(a.step(at(t0, 34), on("off")), vec![]);
        // Coupure puis retour dans le même état : inconnu puis état réel, sans transition.
        assert_eq!(a.step(at(t0, 40), None), vec![Out::State(None)]);
        assert_eq!(a.step(at(t0, 41), on("off")), vec![Out::State(Some(true))]);
        assert_eq!(
            a.step(at(t0, 42), on("on")),
            vec![
                Out::State(Some(false)),
                Out::Trigger {
                    edge: "inactive",
                    initial: false
                }
            ]
        );
    }
    #[test]
    fn auto_already_true_at_start_has_state_one_without_trigger_unless_fire_at_start() {
        let (mut a, t0) = auto(json!({"entity":"light.a","value":"on"}));
        assert_eq!(a.step(at(t0, 0), on("on")), vec![Out::State(Some(true))]);
        let (mut b, t0) = auto(json!({"entity":"light.a","value":"on","fire_at_start":true}));
        assert_eq!(
            b.step(at(t0, 0), on("on")),
            vec![
                Out::State(Some(true)),
                Out::Trigger {
                    edge: "active",
                    initial: true
                }
            ]
        );
        // Modification des réglages dans l'inspecteur : jamais de déclenchement parasite.
        let (mut c, t0) = auto(json!({"entity":"light.a","value":"on","fire_at_start":true}));
        c.suppress_initial = true;
        assert_eq!(c.step(at(t0, 0), on("on")), vec![Out::State(Some(true))]);
    }
    #[test]
    fn auto_with_invalid_rule_or_missing_entity_is_unknown() {
        let (mut a, t0) = auto(json!({"entity":"../x","value":"on"}));
        assert_eq!(a.step(at(t0, 0), on("on")), vec![Out::State(None)]);
        let (mut b, t0) = auto(json!({"entity":"light.a","value":"on"}));
        assert_eq!(
            b.step(at(t0, 0), Some(None)),
            vec![Out::State(None)],
            "entité absente"
        );
        let (mut c, t0) =
            auto(json!({"entity":"light.a","attribute":"brightness","op":"gt","value":"100"}));
        let with_attr = Some(Some(Entity {
            state: "on".into(),
            attributes: json!({"brightness": 200}),
        }));
        assert_eq!(c.step(at(t0, 0), with_attr), vec![Out::State(Some(true))]);
    }

    // ------------------------------------------------------------ tests Cycle

    #[test]
    fn cycle_exact_payloads_for_all_sources() {
        assert_eq!(
            cycle_call(CycleSource::Select, "select.neon_scene", "Neon world"),
            Ok((
                "/api/services/select/select_option",
                json!({"entity_id": "select.neon_scene", "option": "Neon world"})
            ))
        );
        assert_eq!(
            cycle_call(
                CycleSource::Select,
                "input_select.mode_neon",
                "Iceland blue"
            ),
            Ok((
                "/api/services/input_select/select_option",
                json!({"entity_id": "input_select.mode_neon", "option": "Iceland blue"})
            ))
        );
        assert_eq!(
            cycle_call(CycleSource::LightEffects, "light.ecran_pc", "Aurora"),
            Ok((
                "/api/services/light/turn_on",
                json!({"entity_id": "light.ecran_pc", "effect": "Aurora"})
            ))
        );
        assert_eq!(
            cycle_call(CycleSource::ScriptsScenes, "", "script.veilleuse_anneau"),
            Ok((
                "/api/services/script/turn_on",
                json!({"entity_id": "script.veilleuse_anneau"})
            ))
        );
        assert_eq!(
            cycle_call(CycleSource::ScriptsScenes, "", "scene.salon_soiree"),
            Ok((
                "/api/services/scene/turn_on",
                json!({"entity_id": "scene.salon_soiree"})
            ))
        );
        assert!(cycle_call(CycleSource::Select, "light.neon", "A").is_err());
        assert!(cycle_call(CycleSource::LightEffects, "select.a", "A").is_err());
        assert!(cycle_call(CycleSource::ScriptsScenes, "", "light.neon").is_err());
    }

    #[test]
    fn cycle_next_prev_wrap_and_no_wrap() {
        assert_eq!(cycle_next_index(None, 3, CycleMode::Next, true, 0), Some(0));
        assert_eq!(
            cycle_next_index(Some(0), 3, CycleMode::Next, true, 0),
            Some(1)
        );
        assert_eq!(
            cycle_next_index(Some(2), 3, CycleMode::Next, true, 0),
            Some(0)
        );
        assert_eq!(
            cycle_next_index(Some(2), 3, CycleMode::Next, false, 0),
            Some(2)
        );

        assert_eq!(cycle_next_index(None, 3, CycleMode::Prev, true, 0), Some(2));
        assert_eq!(
            cycle_next_index(Some(2), 3, CycleMode::Prev, true, 0),
            Some(1)
        );
        assert_eq!(
            cycle_next_index(Some(0), 3, CycleMode::Prev, true, 0),
            Some(2)
        );
        assert_eq!(
            cycle_next_index(Some(0), 3, CycleMode::Prev, false, 0),
            Some(0)
        );
        assert_eq!(cycle_next_index(None, 0, CycleMode::Next, true, 0), None);
    }

    #[test]
    fn cycle_random_never_repeats_current() {
        for len in [2usize, 3, 5, 44] {
            for cur in 0..len {
                for seed in 0..50u64 {
                    let next = cycle_next_index(Some(cur), len, CycleMode::Random, true, seed)
                        .expect("index");
                    assert!(next < len);
                    assert_ne!(next, cur, "random ne doit jamais répéter l'élément courant");
                }
            }
        }
        assert_eq!(
            cycle_next_index(Some(0), 1, CycleMode::Random, true, 7),
            Some(0)
        );
    }

    #[test]
    fn cycle_resync_live_state_and_unknown_fallback() {
        let settings = json!({
            "source": "select",
            "entity": "input_select.mode_neon",
            "items": ["Fixe", "Iceland blue", "Neon world"],
            "mode": "next",
            "wrap": true
        });
        let mut state = CycleState::default();
        // 1) État HA réel sur "Iceland blue" (index 1) -> avance à "Neon world" (index 2)
        let live_1 = Entity {
            state: "Iceland blue".into(),
            attributes: json!({"options": ["Fixe", "Iceland blue", "Neon world"]}),
        };
        let p1 = state
            .press(&settings, &|_| Some(Some(live_1.clone())), &[], 1)
            .expect("press 1");
        assert_eq!(p1.item, "Neon world");
        assert_eq!(p1.index, 2);
        assert_eq!(p1.path, "/api/services/input_select/select_option");
        assert_eq!(
            p1.body,
            json!({"entity_id": "input_select.mode_neon", "option": "Neon world"})
        );
        // Terminer le vol
        let _ = state.take_send();
        state.complete(Instant::now(), Ok(())).expect("ok");

        // 2) État HA inconnu (cas select.neon_scene = "unknown") -> repart de l'index mémorisé (2) -> boucle à 0
        let live_unknown = Entity {
            state: "unknown".into(),
            attributes: json!({"options": ["Fixe", "Iceland blue", "Neon world"]}),
        };
        let p2 = state
            .press(&settings, &|_| Some(Some(live_unknown.clone())), &[], 2)
            .expect("press 2");
        assert_eq!(p2.item, "Fixe");
        assert_eq!(p2.index, 0);

        // 3) Resync sur light.effect
        let light_settings = json!({
            "source": "light_effects",
            "entity": "light.ecran_pc",
            "mode": "next"
        });
        let light_live = Entity {
            state: "on".into(),
            attributes: json!({"effect_list": ["Aurora", "Sunset", "Party"], "effect": "Sunset"}),
        };
        let mut lstate = CycleState::default();
        let lp = lstate
            .press(&light_settings, &|_| Some(Some(light_live.clone())), &[], 1)
            .expect("light press");
        assert_eq!(lp.item, "Party");
        assert_eq!(lp.path, "/api/services/light/turn_on");
        assert_eq!(
            lp.body,
            json!({"entity_id": "light.ecran_pc", "effect": "Party"})
        );
    }

    #[test]
    fn cycle_restores_last_value_across_restart_and_ignores_disappeared_choice() {
        let settings = json!({"source":"select", "entity":"select.neon_scene", "mode":"next",
            "last_choice":"B"});
        let live = |options: Value| {
            Some(Some(Entity {
                state: "unknown".into(),
                attributes: json!({"options":options}),
            }))
        };
        let mut restarted = CycleState::from_settings(&settings);
        assert_eq!(
            restarted
                .press(&settings, &|_| live(json!(["A", "B", "C"])), &[], 0)
                .unwrap()
                .item,
            "C"
        );
        let mut missing = CycleState::from_settings(&settings);
        assert_eq!(
            missing
                .press(&settings, &|_| live(json!(["A", "C"])), &[], 0)
                .unwrap()
                .item,
            "A"
        );
        let mut known = CycleState::from_settings(&settings);
        let actual = Entity {
            state: "A".into(),
            attributes: json!({"options":["A", "B", "C"]}),
        };
        assert_eq!(
            known
                .press(&settings, &|_| Some(Some(actual.clone())), &[], 0)
                .unwrap()
                .item,
            "B"
        );
    }
    #[test]
    fn cycle_empty_list_errors_and_disappeared_items_skipped() {
        let select_live = Entity {
            state: "A".into(),
            attributes: json!({"options": ["A", "C"]}),
        };
        // Liste explicitement vide -> erreur (alerte)
        let empty_explicit = json!({
            "source": "select",
            "entity": "select.neon_scene",
            "items": []
        });
        assert_eq!(
            resolve_cycle(&empty_explicit, &|_| Some(Some(select_live.clone())), &[]),
            Err("Liste vide")
        );

        // Tous les éléments ont disparu de HA -> erreur (alerte)
        let all_gone = json!({
            "source": "select",
            "entity": "select.neon_scene",
            "items": ["B", "D"]
        });
        assert_eq!(
            resolve_cycle(&all_gone, &|_| Some(Some(select_live.clone())), &[]),
            Err("Liste vide")
        );

        // Élément disparu ("B") ignoré proprement, ordre utilisateur préservé
        let partial = json!({
            "source": "select",
            "entity": "select.neon_scene",
            "items": ["C", "B", "A"]
        });
        let res =
            resolve_cycle(&partial, &|_| Some(Some(select_live.clone())), &[]).expect("partial");
        let vals: Vec<&str> = res.items.iter().map(|i| i.value.as_str()).collect();
        assert_eq!(vals, vec!["C", "A"]);
        assert_eq!(res.live_index, Some(1));

        // Scripts / scènes : élément disparu ignoré proprement
        let script_settings = json!({
            "source": "scripts_scenes",
            "items": ["script.one", "scene.gone", "scene.two"]
        });
        let lookup = |id: &str| match id {
            "script.one" => Some(Some(Entity {
                state: "off".into(),
                attributes: json!({"friendly_name": "Script Un"}),
            })),
            "scene.two" => Some(Some(Entity {
                state: "scening".into(),
                attributes: json!({"friendly_name": "Scène Deux"}),
            })),
            _ => Some(None),
        };
        let sres = resolve_cycle(&script_settings, &lookup, &[]).expect("scripts");
        assert_eq!(sres.items.len(), 2);
        assert_eq!(sres.items[0].value, "script.one");
        assert_eq!(sres.items[0].label, "Script Un");
        assert_eq!(sres.items[1].value, "scene.two");
        assert_eq!(sres.items[1].label, "Scène Deux");
    }

    #[test]
    fn cycle_coalescing_in_flight_and_bounded_429_backoff() {
        let settings = json!({
            "source": "select",
            "entity": "select.neon_scene",
            "items": ["T1", "T2", "T3", "T4"],
            "mode": "next",
            "wrap": true
        });
        let live = Entity {
            state: "T1".into(),
            attributes: json!({"options": ["T1", "T2", "T3", "T4"]}),
        };
        let lookup = |_: &str| Some(Some(live.clone()));
        let t0 = Instant::now();
        let mut st = CycleState::default();
        st.next_send = t0;

        // 1er appui -> T2, lancé en vol
        let p1 = st.press(&settings, &lookup, &[], 1).expect("p1");
        assert_eq!(p1.item, "T2");
        assert!(st.can_send(t0));
        let req1 = st.take_send().expect("req1");
        assert_eq!(req1.1["option"], "T2");
        assert!(!st.can_send(t0), "une seule requête en vol");

        // 2 appuis rapides pendant le vol -> coalescés vers T4 (T3 sauté)
        let p2 = st.press(&settings, &lookup, &[], 2).expect("p2");
        assert_eq!(p2.item, "T3");
        let p3 = st.press(&settings, &lookup, &[], 3).expect("p3");
        assert_eq!(p3.item, "T4");
        assert!(!st.can_send(t0), "toujours en vol");

        // Fin du 1er vol -> T4 est immédiatement prêt à partir
        st.complete(t0, Ok(())).expect("ok1");
        assert!(st.can_send(t0));
        let req2 = st.take_send().expect("req2");
        assert_eq!(req2.1["option"], "T4");

        // Backoff borné sur 429 (250ms, 500ms, 1000ms, puis erreur au 4e)
        st.complete(t0, Err("Trop de requêtes")).expect("retry 1");
        assert!(!st.can_send(t0 + Duration::from_millis(200)));
        assert!(st.can_send(t0 + Duration::from_millis(250)));
        let _ = st.take_send();
        st.complete(t0 + Duration::from_millis(250), Err("Trop de requêtes"))
            .expect("retry 2");
        assert!(!st.can_send(t0 + Duration::from_millis(700)));
        assert!(st.can_send(t0 + Duration::from_millis(750)));
        let _ = st.take_send();
        st.complete(t0 + Duration::from_millis(750), Err("Trop de requêtes"))
            .expect("retry 3");
        let _ = st.take_send();
        assert_eq!(
            st.complete(t0 + Duration::from_millis(1800), Err("Trop de requêtes")),
            Err("Trop de requêtes")
        );
        assert!(st.pending.is_none());
    }

    #[test]
    fn cycle_truncate_label_handles_unicode() {
        assert_eq!(truncate_label("Neon world", 16), "Neon world");
        assert_eq!(truncate_label("Soirée d'été lumineuse", 10), "Soirée d'…");
    }

    #[test]
    fn scene_select_option_exact_bodies_select_vs_input_select() {
        let select_ent = Entity {
            state: "Iceland blue".into(),
            attributes: json!({"options": ["Iceland blue", "Neon world", "Valentines's Day"]}),
        };
        let input_ent = Entity {
            state: "Fixe".into(),
            attributes: json!({"options": ["Fixe", "Music", "Scene", "Neon world"]}),
        };
        let lookup = |id: &str| match id {
            "select.neon_scene" => Some(Some(select_ent.clone())),
            "input_select.mode_neon" => Some(Some(input_ent.clone())),
            _ => Some(None),
        };
        assert_eq!(
            scene_call(
                &json!({"kind": "select_option", "entity": "select.neon_scene", "option": "Valentines's Day"}),
                &lookup
            )
            .unwrap(),
            (
                "/api/services/select/select_option".to_owned(),
                json!({"entity_id": "select.neon_scene", "option": "Valentines's Day"})
            )
        );
        assert_eq!(
            scene_call(
                &json!({"kind": "select_option", "entity": "input_select.mode_neon", "option": "Neon world"}),
                &lookup
            )
            .unwrap(),
            (
                "/api/services/input_select/select_option".to_owned(),
                json!({"entity_id": "input_select.mode_neon", "option": "Neon world"})
            )
        );
        // Option disparue refusée
        assert_eq!(
            scene_call(
                &json!({"kind": "select_option", "entity": "input_select.mode_neon", "option": "Supprimé"}),
                &lookup
            ),
            Err("Choix indisponible")
        );
    }

    #[test]
    fn folder_unknown_select_exposes_options_without_active_and_rejects_unavailable() {
        let settings = json!({"kind":"select_option", "entity":"select.neon_scene"});
        let source = |state: &str, options: Value| {
            Some(Some(Entity {
                state: state.into(),
                attributes: json!({"options":options}),
            }))
        };
        let choices =
            folder_choices(&settings, &|_| source("unknown", json!(["A", "B"])), &[]).unwrap();
        assert_eq!(choices.len(), 2);
        assert!(choices.iter().all(|c| c.get("active").is_none()));
        assert!(folder_choices(&settings, &|_| source("unavailable", json!(["A"])), &[]).is_err());
        assert!(folder_choices(&settings, &|_| source("unknown", json!([])), &[]).is_err());
    }
    #[test]
    fn folder_select_option_marks_active_and_handles_44_themes() {
        let themes: Vec<String> = (1..=44).map(|i| format!("Thème néon {i}")).collect();
        let neon = Entity {
            state: "Thème néon 12".into(),
            attributes: json!({"options": themes}),
        };
        let choices = folder_choices(
            &json!({"kind": "select_option", "entity": "input_select.mode_neon"}),
            &|_| Some(Some(neon.clone())),
            &[],
        )
        .unwrap();
        assert_eq!(choices.len(), 44);
        let payload = folder_payload("ctx", "ha-folder:10", &choices);
        let items = payload["payload"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 44);
        assert_eq!(
            items[0],
            json!({"id": "0", "label": "Thème néon 1", "active": false})
        );
        assert_eq!(
            items[11],
            json!({"id": "11", "label": "Thème néon 12", "active": true})
        );
        assert_eq!(
            items[43],
            json!({"id": "43", "label": "Thème néon 44", "active": false})
        );

        // Effet actif d'une lumière allumée
        let light = Entity {
            state: "on".into(),
            attributes: json!({"effect": "Aurora", "effect_list": ["Party", "Aurora"]}),
        };
        let lchoices = folder_choices(
            &json!({"kind": "light_effect", "entity": "light.ecran_pc"}),
            &|_| Some(Some(light.clone())),
            &[],
        )
        .unwrap();
        let litems = folder_payload("ctx", "ha-folder:11", &lchoices)["payload"]["items"].clone();
        assert_eq!(litems[0]["active"], false);
        assert_eq!(litems[1]["active"], true);
    }

    #[test]
    fn folder_favorites_only_and_first_preserve_order_and_skip_disappeared() {
        let ent = Entity {
            state: "Neon world".into(),
            attributes: json!({
                "options": ["Fixe", "Iceland blue", "Neon world", "Dreamland", "Party"]
            }),
        };
        let lookup = |_: &str| Some(Some(ent.clone()));

        // favorites_only : ordre utilisateur exact + option disparue ignorée + active préservé
        let only = folder_choices(
            &json!({
                "kind": "select_option",
                "entity": "input_select.mode_neon",
                "favorites": ["Party", "Disparu", "Neon world"],
                "favorites_mode": "favorites_only"
            }),
            &lookup,
            &[],
        )
        .unwrap();
        let only_opts: Vec<&str> = only.iter().map(|c| c["option"].as_str().unwrap()).collect();
        assert_eq!(only_opts, vec!["Party", "Neon world"]);
        let only_items = folder_payload("ctx", "ha-folder:20", &only)["payload"]["items"].clone();
        assert_eq!(
            only_items[0],
            json!({"id": "0", "label": "Party", "active": false})
        );
        assert_eq!(
            only_items[1],
            json!({"id": "1", "label": "Neon world", "active": true})
        );

        // favorites_first : favoris en premier dans leur ordre, puis reste dans l'ordre HA
        let first = folder_choices(
            &json!({
                "kind": "select_option",
                "entity": "input_select.mode_neon",
                "favorites": ["Party", "Disparu", "Neon world"],
                "favorites_mode": "favorites_first"
            }),
            &lookup,
            &[],
        )
        .unwrap();
        let first_opts: Vec<&str> = first
            .iter()
            .map(|c| c["option"].as_str().unwrap())
            .collect();
        assert_eq!(
            first_opts,
            vec!["Party", "Neon world", "Fixe", "Iceland blue", "Dreamland"]
        );

        // all : ordre HA intact malgré favoris mémorisés
        let all = folder_choices(
            &json!({
                "kind": "select_option",
                "entity": "input_select.mode_neon",
                "favorites": ["Party"],
                "favorites_mode": "all"
            }),
            &lookup,
            &[],
        )
        .unwrap();
        let all_opts: Vec<&str> = all.iter().map(|c| c["option"].as_str().unwrap()).collect();
        assert_eq!(
            all_opts,
            vec!["Fixe", "Iceland blue", "Neon world", "Dreamland", "Party"]
        );

        // Tous les favoris ont disparu en favorites_only -> erreur sans choix
        assert_eq!(
            folder_choices(
                &json!({
                    "kind": "select_option",
                    "entity": "input_select.mode_neon",
                    "favorites": ["Ancien 1", "Ancien 2"],
                    "favorites_mode": "favorites_only"
                }),
                &lookup,
                &[],
            ),
            Err("Aucun choix disponible")
        );

        // Mode favoris invalide refusé
        assert_eq!(
            folder_choices(
                &json!({
                    "kind": "select_option",
                    "entity": "input_select.mode_neon",
                    "favorites": ["Party"],
                    "favorites_mode": "bogus"
                }),
                &lookup,
                &[],
            ),
            Err("Mode favoris invalide")
        );
    }

    #[test]
    fn folder_select_rejects_disappeared_option_and_stale_id_without_post() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (mut home, _) = home_with(cfg(&origin), Some(secret(Some(&origin))));
        home.reconfigure();
        let initial = Entity {
            state: "Fixe".into(),
            attributes: json!({"options": ["Fixe", "Neon world"]}),
        };
        let settings = json!({
            "kind": "select_option",
            "entity": "input_select.mode_neon",
            "favorites": ["Neon world"],
            "favorites_mode": "favorites_only"
        });
        let choices = folder_choices(&settings, &|_| Some(Some(initial.clone())), &[]).unwrap();
        home.insert_key("ctx_neon", FOLDER, &settings);
        home.keys.get_mut("ctx_neon").unwrap().folder = Some(FolderSession {
            id: "ha-folder:99".into(),
            choices,
        });

        // 1) Option disparue de HA entre l'ouverture et la sélection -> refusée sans POST
        let updated = Entity {
            state: "Fixe".into(),
            attributes: json!({"options": ["Fixe"]}),
        };
        assert_eq!(
            home.select_folder_with(
                "ctx_neon",
                FOLDER,
                &json!({"folderId": "ha-folder:99", "itemId": "0", "index": 0}),
                true,
                &|_| Some(Some(updated.clone())),
            ),
            Err("Choix indisponible")
        );

        // 2) folderId périmé -> refusé sans POST
        assert_eq!(
            home.select_folder_with(
                "ctx_neon",
                FOLDER,
                &json!({"folderId": "ha-folder:98", "itemId": "0", "index": 0}),
                true,
                &|_| Some(Some(initial.clone())),
            ),
            Err("Dossier périmé")
        );
        assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    }

    fn feedback_socket() -> (Client, std::thread::JoinHandle<Vec<Value>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reader = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            let mut messages = Vec::new();
            while let Ok(message) = socket.read() {
                if let tungstenite::Message::Text(text) = message {
                    messages.push(serde_json::from_str(&text).unwrap());
                }
            }
            messages
        });
        (Client::connect_local(port).unwrap(), reader)
    }

    #[test]
    fn brightness_feedback_draw_and_conversion_are_exact() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key("ctx", BRIGHTNESS, &json!({"entity":"light.salon"}));
        let (mut sdk, reader) = feedback_socket();
        for (raw, expected) in [(0, 0), (255, 100), (128, 50)] {
            home.monitor.set_test_entity(
                "light.salon",
                Entity {
                    state: "on".into(),
                    attributes: json!({"brightness":raw}),
                },
            );
            home.draw("ctx", &mut sdk).unwrap();
            assert_eq!(
                brightness_feedback(None, home.monitor.lookup("light.salon").flatten().as_ref()),
                json!({"brightness":expected,"state":"on"})
            );
        }
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "off".into(),
                attributes: json!({"brightness":255}),
            },
        );
        home.draw("ctx", &mut sdk).unwrap();
        drop(sdk);
        let messages = reader.join().unwrap();
        assert_eq!(
            messages.iter().filter(|v| v["event"] == "setTitle").count(),
            4
        );
        assert_eq!(
            messages.iter().filter(|v| v["event"] == "setImage").count(),
            4
        );
        let feedback: Vec<_> = messages
            .iter()
            .filter(|v| v["event"] == "setFeedback")
            .collect();
        assert_eq!(feedback.len(), 4);
        for (index, (pct, state)) in [(0, "on"), (100, "on"), (50, "on"), (0, "off")]
            .iter()
            .enumerate()
        {
            assert_eq!(feedback[index]["context"], "ctx");
            assert_eq!(
                feedback[index]["payload"],
                json!({"brightness":pct,"state":state})
            );
        }
    }

    #[test]
    fn brightness_feedback_tick_publishes_target_before_http_reply() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key(
            "ctx",
            BRIGHTNESS,
            &json!({"entity":"light.salon","direction":"up"}),
        );
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            },
        );
        let mut plan = HoldEngine::start(
            &json!({"entity":"light.salon","direction":"up"}),
            home.monitor.lookup("light.salon"),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(plan.target, 51);
        plan.next_step = Instant::now() - Duration::from_secs(1);
        plan.in_flight = true; // An HTTP call is still pending; tick must not wait for it.
        home.keys.get_mut("ctx").unwrap().brightness = Some(plan);
        let (mut sdk, reader) = feedback_socket();
        home.tick(&mut sdk).unwrap();
        drop(sdk);
        let messages = reader.join().unwrap();
        assert!(messages.iter().any(|v| v["event"] == "setFeedback"
            && v["context"] == "ctx"
            && v["payload"] == json!({"brightness":52,"state":"on"})));
        assert_eq!(home.keys["ctx"].brightness.as_ref().unwrap().target, 52);
    }

    #[test]
    fn brightness_feedback_reemits_observed_value_after_hold_release() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key(
            "ctx",
            BRIGHTNESS,
            &json!({"entity":"light.salon","direction":"up"}),
        );
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            },
        );
        let (mut sdk, reader) = feedback_socket();
        home.tick(&mut sdk).unwrap(); // observed 50 %
        let mut plan = HoldEngine::start(
            &json!({"entity":"light.salon","direction":"up"}),
            home.monitor.lookup("light.salon"),
            Instant::now(),
        )
        .unwrap();
        plan.next_step = Instant::now() - Duration::from_secs(1);
        plan.in_flight = true;
        home.keys.get_mut("ctx").unwrap().brightness = Some(plan);
        home.tick(&mut sdk).unwrap(); // target 52 published
        home.keys.get_mut("ctx").unwrap().brightness = None; // release, HA state unchanged
        home.tick(&mut sdk).unwrap();
        drop(sdk);
        let messages = reader.join().unwrap();
        let values: Vec<_> = messages
            .iter()
            .filter(|v| v["event"] == "setFeedback")
            .map(|v| v["payload"].clone())
            .collect();
        assert_eq!(
            values,
            vec![
                json!({"brightness":50,"state":"on"}),
                json!({"brightness":52,"state":"on"}),
                json!({"brightness":50,"state":"on"})
            ]
        );
    }

    #[test]
    fn no_brightness_feedback_for_toggle_action() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key("ctx", TOGGLE, &json!({"entity":"light.salon"}));
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            },
        );
        let (mut sdk, reader) = feedback_socket();
        home.draw("ctx", &mut sdk).unwrap();
        home.tick(&mut sdk).unwrap();
        drop(sdk);
        let messages = reader.join().unwrap();
        assert!(!messages.iter().any(|v| v["event"] == "setFeedback"));
    }

    #[test]
    fn brightness_feedback_state_changed_updates_after_live_label() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key("ctx", BRIGHTNESS, &json!({"entity":"light.salon"}));
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            },
        );
        let (mut sdk, reader) = feedback_socket();
        home.tick(&mut sdk).unwrap();
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "on".into(),
                attributes: json!({"brightness":0}),
            },
        );
        home.tick(&mut sdk).unwrap();
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "off".into(),
                attributes: json!({"brightness":128}),
            },
        );
        home.tick(&mut sdk).unwrap();
        drop(sdk);
        let messages = reader.join().unwrap();
        let values: Vec<_> = messages
            .iter()
            .filter(|v| v["event"] == "setFeedback")
            .map(|v| v["payload"].clone())
            .collect();
        assert_eq!(
            values,
            vec![
                json!({"brightness":50,"state":"on"}),
                json!({"brightness":0,"state":"on"}),
                json!({"brightness":0,"state":"off"})
            ]
        );
    }

    #[test]
    fn brightness_hold_stops_when_entity_becomes_unavailable_or_unknown() {
        for state in ["unavailable", "unknown"] {
            let (mut home, _) = home_with(Config::default(), None);
            home.insert_key(
                "ctx",
                BRIGHTNESS,
                &json!({"entity":"light.salon","direction":"up"}),
            );
            home.monitor.set_test_entity(
                "light.salon",
                Entity {
                    state: "on".into(),
                    attributes: json!({"brightness":128}),
                },
            );
            let mut plan = HoldEngine::start(
                &json!({"entity":"light.salon","direction":"up"}),
                home.monitor.lookup("light.salon"),
                Instant::now(),
            )
            .unwrap();
            plan.next_step = Instant::now() - Duration::from_secs(1);
            home.keys.get_mut("ctx").unwrap().brightness = Some(plan);

            home.monitor.set_test_entity(
                "light.salon",
                Entity {
                    state: state.into(),
                    attributes: json!({}),
                },
            );
            let (mut sdk, reader) = feedback_socket();
            home.tick(&mut sdk).unwrap();
            drop(sdk);
            let _ = reader.join().unwrap();

            assert!(
                home.keys["ctx"].brightness.is_none(),
                "hold should stop when entity becomes {state}"
            );
            assert!(
                home.bright_active.is_none(),
                "no HTTP request should be dispatched when entity becomes {state}"
            );
        }
    }

    #[test]
    fn brightness_disappear_clears_observed_brightness() {
        let (mut home, _) = home_with(Config::default(), None);
        home.insert_key(
            "ctx",
            BRIGHTNESS,
            &json!({"entity":"light.salon","direction":"up"}),
        );
        home.monitor.set_test_entity(
            "light.salon",
            Entity {
                state: "on".into(),
                attributes: json!({"brightness":128}),
            },
        );
        let (mut sdk, reader) = feedback_socket();
        home.tick(&mut sdk).unwrap();
        assert!(home.observed_brightness.contains_key("ctx"));

        home.brightness_disappear("ctx");
        assert!(!home.keys.contains_key("ctx"));
        assert!(!home.observed_brightness.contains_key("ctx"));

        // Reappear with the same observed state must emit setFeedback again.
        home.insert_key(
            "ctx",
            BRIGHTNESS,
            &json!({"entity":"light.salon","direction":"up"}),
        );
        home.tick(&mut sdk).unwrap();
        drop(sdk);
        let messages = reader.join().unwrap();
        let values: Vec<_> = messages
            .iter()
            .filter(|v| v["event"] == "setFeedback")
            .map(|v| v["payload"].clone())
            .collect();
        assert_eq!(
            values,
            vec![
                json!({"brightness":50,"state":"on"}),
                json!({"brightness":50,"state":"on"})
            ]
        );
    }
}
