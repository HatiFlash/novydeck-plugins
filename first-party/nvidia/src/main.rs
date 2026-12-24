//! NVIDIA depuis les touches : effets de Broadcast, relecture instantanée, capture, overlay, stats.
mod broadcast;
mod overlay;
use broadcast::{Broadcast, Change, Effects, EFFECTS};
use novydeck_sdk::{
    commands::Commands,
    face::{self, ease_out, part, spring, Face, Press, Smooth, Tint, SIDE},
    faces::{self, tints, Turn},
    icon::{self, Icon, Play},
    keys, tr, Client, Event, Plugin,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

const PREFIX: &str = "com.novydeck.nvidia.";
const TINT: Tint = tints::NVIDIA;
/// Une touche + ou − maintenue avance toute seule après ce délai.
const HOLD: Duration = Duration::from_millis(450);
const HOLD_LIMIT: Duration = Duration::from_secs(15);
/// Rythme de relecture : un changement fait dans Broadcast arrive vite sur les touches.
const LOOK: Duration = Duration::from_secs(2);
/// Broadcast fermé, ou overlay seul : rien ne presse.
const LOOK_SLOW: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    Effect(&'static str, Change),
    Shortcut(&'static str),
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Watch {
    broadcast: bool,
    overlay: bool,
}
enum Ask {
    Watch(Watch),
    Effect(String, &'static str, Change),
}
/// `None` : pas encore demandé.
#[derive(Clone, Debug, Default, PartialEq)]
struct View {
    effects: Option<Result<Effects, String>>,
    overlay: Option<bool>,
}
enum Tell {
    View(View),
    Done(String, Result<(), String>),
}

fn effect(settings: &Value, level: bool) -> (&'static str, Option<&'static str>) {
    let wanted = settings["effect"].as_str().unwrap_or("noise_removal");
    let known = EFFECTS.iter().find(|(id, _)| *id == wanted);
    *known
        .filter(|(_, param)| !level || param.is_some())
        .unwrap_or(&EFFECTS[0])
}
fn change(settings: &Value) -> Change {
    let percent = |key: &str, fallback: f64| {
        (settings[key].as_f64().unwrap_or(fallback).clamp(0.0, 100.0) / 100.0) as f32
    };
    let step = percent("step", 10.0).max(0.01);
    match settings["change"].as_str() {
        Some("down") => Change::By(-step),
        Some("set") => Change::To(percent("value", 50.0)),
        _ => Change::By(step),
    }
}
/// Ordre d'une touche, d'après son action et ses réglages.
fn order(action: &str, settings: &Value) -> Option<Order> {
    let shortcut = |name: &str| {
        let known = overlay::COMMANDS.iter().find(|(known, ..)| *known == name);
        known.map(|(name, ..)| Order::Shortcut(name))
    };
    match action.strip_prefix(PREFIX)? {
        "effect" => {
            let on = match settings["mode"].as_str() {
                Some("on") => Some(true),
                Some("off") => Some(false),
                _ => None,
            };
            Some(Order::Effect(effect(settings, false).0, Change::Turn(on)))
        }
        "level" => Some(Order::Effect(effect(settings, true).0, change(settings))),
        "replay" => shortcut("save"),
        "tool" => shortcut(settings["tool"].as_str().unwrap_or("instant")),
        name @ ("record" | "screenshot" | "overlay" | "stats") => shortcut(name),
        _ => None,
    }
}
fn effect_look(id: &str) -> (&'static Icon, &'static str) {
    match id {
        "room_echo_removal" => (&icon::SOUNDWAVE, tr("Écho du micro", "Mic echo")),
        "studio_voice" => (&icon::SPEAK, tr("Voix studio", "Studio voice")),
        "speaker_noise_removal" => (&icon::HEADSET, tr("Bruit des autres", "Others' noise")),
        "speaker_echo_removal" => (&icon::SPEAKER, tr("Écho des autres", "Others' echo")),
        "background_blur" => (&icon::PERSON, tr("Fond flou", "Blur")),
        "background_remove" => (&icon::ERASER, tr("Fond retiré", "No backdrop")),
        "background_replace" => (&icon::PICTURE, tr("Fond remplacé", "New backdrop")),
        "auto_frame" => (&icon::FOCUS, tr("Cadrage auto", "Auto frame")),
        "eye_contact" => (&icon::EYES, tr("Regard caméra", "Eye contact")),
        "virtual_key_light" => (&icon::SUN, tr("Éclairage", "Key light")),
        "vignette" => (&icon::AUTOFOCUS, "Vignette"),
        "video_noise_removal" => (&icon::WAND, tr("Bruit vidéo", "Video noise")),
        "video_frame_generation" => (&icon::FILM, tr("Images en plus", "More frames")),
        _ => (&icon::MICROPHONE, tr("Bruit du micro", "Mic noise")),
    }
}
fn command_look(name: &str) -> &'static Icon {
    match name {
        "save" => &icon::REPLAY,
        "instant" => &icon::HISTORY,
        "record" => &icon::RECORD,
        "screenshot" => &icon::SCREENSHOT,
        "stats" => &icon::STATS,
        "layout" => &icon::DASHBOARD,
        "photo" => &icon::SHUTTER,
        "filters" => &icon::FILTER,
        "mic" => &icon::MICROPHONE,
        _ => &icon::LAYERS,
    }
}

struct Key {
    action: String,
    settings: Value,
    down: Option<Instant>,
    repeated: bool,
    /// Ordres partis, pas encore exécutés.
    waiting: u32,
    /// Position montrée : allumé, ou niveau.
    at: Option<Smooth>,
    refused: Option<Press>,
    play: Play,
    dirty: bool,
}
impl Key {
    fn new(action: String, settings: Value) -> Self {
        Self {
            action,
            settings,
            down: None,
            repeated: false,
            waiting: 0,
            at: None,
            refused: None,
            play: Play::start(),
            dirty: true,
        }
    }
    fn order(&self) -> Option<Order> {
        order(&self.action, &self.settings)
    }
    fn update(&mut self, view: &View) {
        self.dirty = true;
        let Some(Order::Effect(id, change)) = self.order() else {
            return;
        };
        let now = view.effects.as_ref().and_then(|e| e.as_ref().ok()?.get(id));
        let goal = now.and_then(|now| match change {
            Change::Turn(_) => Some(f32::from(u8::from(now.on))),
            _ => now.level,
        });
        self.at = goal.map(|goal| {
            let over = Duration::from_millis(260);
            let mut at = self.at.unwrap_or_else(|| Smooth::new(goal)).over(over);
            if !face::motion() {
                at = Smooth::new(goal);
            }
            if at.target() != goal {
                self.play.again();
            }
            at.set(goal);
            at
        });
    }
    fn moving(&self) -> bool {
        self.at.is_some_and(|at| at.moving()) || self.refused.is_some() || self.play.moving()
    }
    /// Ce qui marche rejoue son icône de temps en temps ; le reste ne bouge qu'à l'appui.
    fn lively(&self) -> bool {
        self.at.is_some_and(|at| match self.order() {
            Some(Order::Effect(_, Change::Turn(_))) => at.target() > 0.5,
            _ => true,
        })
    }
    /// `None` : rien à montrer tant que la première réponse n'est pas là.
    fn draw(&self, view: &View) -> Option<Face> {
        let play = self.play.now();
        let mut face = match self.order()? {
            Order::Shortcut(name) => {
                view.overlay?;
                let off = tr("Overlay NVIDIA éteint", "NVIDIA overlay is off");
                faces::absent((TINT, command_look(name), play), off)
            }
            Order::Effect(id, change) => {
                let (icon, label) = effect_look(id);
                let look = (TINT, icon, play);
                match view.effects.as_ref()? {
                    Err(why) => faces::absent(look, why),
                    Ok(effects) => match (effects.get(id), self.at) {
                        (Some(_), Some(at)) if matches!(change, Change::Turn(_)) => {
                            faces::switch(look, at.now(), label)
                        }
                        (Some(now), Some(at)) => {
                            let turn = match change {
                                Change::By(by) if by > 0.0 => Turn::Up,
                                Change::By(_) => Turn::Down,
                                _ => Turn::Fixed,
                            };
                            let value = format!("{:.0} %", at.now() * 100.0);
                            faces::dial(look, label, &value, at.now(), !now.on, turn)
                        }
                        _ => faces::absent(look, tr("Absent sur ce PC", "Not on this PC")),
                    },
                }
            }
        };
        if let Some(press) = self.refused {
            let t = press.progress();
            let shown = part(t, 0.0, 0.12) * (1.0 - part(t, 0.85, 1.0));
            face.dim(0.55 * shown);
            let middle = [SIDE / 2.0, SIDE / 2.0, 62.0 * spring(part(t, 0.0, 0.5))];
            face.verdict(false, middle, ease_out(part(t, 0.15, 0.5)), shown);
        }
        Some(face)
    }
}

/// Fil de Broadcast et de la surveillance : l'interface n'attend jamais.
fn work(asks: Receiver<Ask>, tell: Sender<Tell>) {
    let (mut watch, mut view) = (Watch::default(), View::default());
    let mut server = None::<Broadcast>;
    let mut seen = None::<Instant>;
    loop {
        let open = matches!(view.effects, Some(Ok(_)));
        let pace = if watch.broadcast && open {
            LOOK
        } else {
            LOOK_SLOW
        };
        let wait = if watch == Watch::default() {
            Duration::from_secs(3600)
        } else {
            seen.map_or(Duration::ZERO, |at| pace.saturating_sub(at.elapsed()))
        };
        let mut next = view.clone();
        match asks.recv_timeout(wait) {
            Ok(Ask::Watch(new)) => {
                watch = new;
                seen = None;
                continue;
            }
            Ok(Ask::Effect(context, id, change)) => {
                if server.is_none() {
                    server = Broadcast::find().ok();
                }
                let done = match &server {
                    Some(server) => broadcast::change(server, id, change),
                    None => Err(broadcast::closed()),
                };
                let ok = done.map(|effects| next.effects = Some(Ok(effects)));
                seen = ok.is_ok().then(Instant::now);
                if tell.send(Tell::Done(context, ok)).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                seen = Some(Instant::now());
                if watch.broadcast {
                    if server.is_none() {
                        server = Broadcast::find().ok();
                    }
                    let state = server.as_ref().map(broadcast::state);
                    // Fermé, ou reparti sur un autre port : il sera cherché à nouveau.
                    if !matches!(state, Some(Ok(_))) {
                        server = None;
                    }
                    next.effects = Some(state.unwrap_or_else(|| Err(broadcast::closed())));
                }
                if watch.overlay {
                    next.overlay = Some(overlay::running());
                }
            }
        }
        if next != view {
            view = next;
            if tell.send(Tell::View(view.clone())).is_err() {
                return;
            }
        }
    }
}

struct Nvidia {
    keys: HashMap<String, Key>,
    /// Raccourcis : de simples commandes, dessinées comme telles tant que l'overlay tourne.
    commands: Commands,
    view: View,
    open: Option<String>,
    watched: Watch,
    asks: Sender<Ask>,
    tell: Sender<Tell>,
    tells: Receiver<Tell>,
}
impl Nvidia {
    fn new() -> Self {
        let (asks, orders) = channel();
        let (tell, tells) = channel();
        let out = tell.clone();
        std::thread::spawn(move || work(orders, out));
        Self {
            keys: HashMap::new(),
            commands: Commands::new(TINT),
            view: View::default(),
            open: None,
            watched: Watch::default(),
            asks,
            tell,
            tells,
        }
    }
    fn watch(&mut self) -> Result<(), String> {
        let mut wanted = Watch::default();
        for key in self.keys.values() {
            match key.order() {
                Some(Order::Effect(..)) => wanted.broadcast = true,
                Some(Order::Shortcut(_)) => wanted.overlay = true,
                None => {}
            }
        }
        if self.watched != wanted {
            self.watched = wanted;
            self.asks
                .send(Ask::Watch(wanted))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// Une touche de raccourci est une commande quand l'overlay tourne, sinon une explication.
    fn dress(&mut self, context: &str) {
        let Some(key) = self.keys.get_mut(context) else {
            return;
        };
        key.update(&self.view);
        match key.order() {
            Some(Order::Shortcut(name)) if self.view.overlay == Some(true) => {
                self.commands.show_icon(context, command_look(name));
            }
            _ => self.commands.hide(context),
        }
    }
    fn press(&mut self, context: &str) -> Result<(), String> {
        let Some(key) = self.keys.get_mut(context) else {
            return Ok(());
        };
        let Some(order) = key.order() else {
            return Ok(());
        };
        key.waiting += 1;
        let context = context.to_owned();
        match order {
            Order::Effect(id, change) => self
                .asks
                .send(Ask::Effect(context, id, change))
                .map_err(|e| e.to_string()),
            Order::Shortcut(name) => {
                let tell = self.tell.clone();
                std::thread::spawn(move || {
                    let done = if overlay::running() {
                        overlay::shortcut(name).and_then(|codes| keys::press(&codes))
                    } else {
                        Err(tr("Overlay NVIDIA éteint", "NVIDIA overlay is off").into())
                    };
                    let _ = tell.send(Tell::Done(context, done));
                });
                Ok(())
            }
        }
    }
    fn inspect(&self, context: &str, sdk: &mut Client) -> Result<(), String> {
        let Some(order) = self.keys.get(context).and_then(Key::order) else {
            return Ok(());
        };
        let state = match order {
            Order::Shortcut(name) => json!({"type": "overlay", "on": self.view.overlay,
                "keys": overlay::shortcut(name).unwrap_or_default()}),
            Order::Effect(..) => {
                let on = self.view.effects.as_ref().map(Result::is_ok);
                let known = self.view.effects.as_ref().and_then(|e| e.as_ref().ok());
                json!({"type": "broadcast", "on": on,
                    "effects": known.map(|e| e.keys().collect::<Vec<_>>())})
            }
        };
        sdk.inspector(context, state)
    }
    fn hear(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Ok(tell) = self.tells.try_recv() {
            match tell {
                Tell::View(view) => {
                    self.view = view;
                    let all: Vec<_> = self.keys.keys().cloned().collect();
                    for context in all {
                        self.dress(&context);
                    }
                    if let Some(context) = self.open.clone() {
                        self.inspect(&context, sdk)?;
                    }
                }
                Tell::Done(context, done) => {
                    if let Err(why) = &done {
                        sdk.log(&format!("NVIDIA: {why}"))?;
                    }
                    let Some(key) = self.keys.get_mut(&context) else {
                        continue;
                    };
                    key.waiting = key.waiting.saturating_sub(1);
                    if self.commands.contains(&context) {
                        self.commands.result(&context, done.is_ok(), sdk)?;
                        continue;
                    }
                    if done.is_err() && sdk.own_effects() {
                        key.refused = Some(Press::new(Some(false)));
                    }
                    sdk.result(&context, done.is_ok())?;
                }
            }
        }
        Ok(())
    }
}
impl Plugin for Nvidia {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let context = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                let key = Key::new(event.action.clone(), event.settings().clone());
                self.keys.insert(context.clone(), key);
                self.watch()?;
                self.dress(&context);
            }
            "willDisappear" => {
                self.keys.remove(&context);
                self.commands.hide(&context);
                self.watch()?;
            }
            "didReceiveSettings" => {
                if let Some(key) = self.keys.get_mut(&context) {
                    if key.settings != *event.settings() {
                        key.settings = event.settings().clone();
                        key.at = None;
                    }
                }
                self.watch()?;
                self.dress(&context);
                self.inspect(&context, sdk)?;
            }
            "propertyInspectorDidAppear" => {
                self.inspect(&context, sdk)?;
                self.open = Some(context);
            }
            "propertyInspectorDidDisappear" => self.open = None,
            "keyDown" => {
                if let Some(key) = self.keys.get_mut(&context) {
                    key.down = Some(Instant::now());
                    key.play.again();
                    key.repeated = false;
                }
            }
            "keyUp" => {
                let repeated = self.keys.get_mut(&context).is_some_and(|key| {
                    key.down = None;
                    std::mem::take(&mut key.repeated)
                });
                if !repeated {
                    self.press(&context)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, _sdk: &mut Client) -> Result<(), String> {
        let held: Vec<_> = self
            .keys
            .iter_mut()
            .filter(|(_, key)| {
                key.waiting == 0
                    && matches!(key.order(), Some(Order::Effect(_, Change::By(_))))
                    && key
                        .down
                        .is_some_and(|at| (HOLD..HOLD_LIMIT).contains(&at.elapsed()))
            })
            .map(|(context, key)| {
                key.repeated = true;
                context.clone()
            })
            .collect();
        for context in held {
            self.press(&context)?;
        }
        Ok(())
    }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        self.hear(sdk)?;
        let mut playing = self.commands.frame(sdk)?;
        for (context, key) in &mut self.keys {
            playing |= key.waiting > 0;
            if self.commands.contains(context) {
                continue;
            }
            if key.refused.is_some_and(Press::done) {
                key.refused = None;
                key.dirty = true;
            }
            if key.lively() {
                key.play.idle();
            }
            let moving = key.moving();
            if moving || key.dirty {
                if let Some(face) = key.draw(&self.view) {
                    sdk.image(context, &face.png()?)?;
                }
                // Une dernière image, à l'arrivée exacte.
                key.dirty = moving;
            }
            playing |= moving;
        }
        Ok(playing)
    }
}
fn main() {
    if let Err(e) = novydeck_sdk::run(Nvidia::new()) {
        eprintln!("nvidia: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wants(action: &str, settings: Value) -> Option<Order> {
        order(&format!("{PREFIX}{action}"), &settings)
    }
    #[test]
    fn a_key_just_dropped_already_does_something_useful() {
        let toggle = Order::Effect("noise_removal", Change::Turn(None));
        assert_eq!(wants("effect", Value::Null), Some(toggle));
        let louder = Order::Effect("noise_removal", Change::By(0.1));
        assert_eq!(wants("level", Value::Null), Some(louder));
        for (action, name) in [
            ("replay", "save"),
            ("record", "record"),
            ("screenshot", "screenshot"),
            ("overlay", "overlay"),
            ("stats", "stats"),
            ("tool", "instant"),
        ] {
            assert_eq!(wants(action, Value::Null), Some(Order::Shortcut(name)));
        }
        assert_eq!(order("com.other.stats", &Value::Null), None);
    }
    #[test]
    fn settings_become_orders() {
        let off = json!({"effect": "eye_contact", "mode": "off"});
        let want = Order::Effect("eye_contact", Change::Turn(Some(false)));
        assert_eq!(wants("effect", off), Some(want));
        let zoom = json!({"effect": "auto_frame", "change": "set", "value": 25});
        let want = Order::Effect("auto_frame", Change::To(0.25));
        assert_eq!(wants("level", zoom), Some(want));
        // Un effet sans niveau ne peut pas être réglé.
        let none = json!({"effect": "studio_voice", "change": "down"});
        let want = Order::Effect("noise_removal", Change::By(-0.1));
        assert_eq!(wants("level", none), Some(want));
        assert_eq!(wants("tool", json!({"tool": "erase"})), None);
    }
}
