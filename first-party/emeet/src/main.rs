//! Caméras EMEET : objectif, réglages d'image, voyant et image noire, depuis les touches.
mod camera;
mod engine;
mod light;
use camera::{Control, Level, BRIGHTNESS, EXPOSURE, SETTINGS, WHITE_BALANCE, ZOOM};
use engine::{Ask, Change, Light, Order, Tell, View};
use light::Rgb;
use novydeck_sdk::{
    commands::Commands,
    face::{self, ease_out, mix, part, spring, Face, Press, Smooth, SIDE},
    faces::{self, tints, Turn},
    icon::{self, Icon, Play},
    tr, Client, Event, Plugin,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    sync::mpsc::{channel, Receiver, Sender},
    time::{Duration, Instant},
};

const PREFIX: &str = "com.novydeck.emeet.";
/// Une touche + ou − maintenue avance toute seule après ce délai.
const HOLD: Duration = Duration::from_millis(450);
const HOLD_LIMIT: Duration = Duration::from_secs(15);
/// Couleur d'usine du voyant.
const CYAN: Rgb = [0, 221, 255];

fn control(settings: &Value) -> Control {
    let name = settings["control"].as_str().unwrap_or("brightness");
    SETTINGS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(BRIGHTNESS, |(_, control)| *control)
}
fn rgb(value: &Value) -> Option<Rgb> {
    let hex = value.as_str()?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}
fn percent(settings: &Value, key: &str, fallback: f64) -> f32 {
    (settings[key].as_f64().unwrap_or(fallback).clamp(0.0, 100.0) / 100.0) as f32
}
fn change(settings: &Value) -> Change {
    let step = percent(settings, "step", 5.0).max(0.01);
    match settings["change"].as_str() {
        Some("down") => Change::By(-step),
        Some("set") => Change::To(percent(settings, "value", 50.0)),
        Some("auto") => Change::Auto,
        Some("reset") => Change::Normal,
        _ => Change::By(step),
    }
}
/// Ordre d'une touche, d'après son action et ses réglages.
fn order(action: &str, settings: &Value) -> Option<Order> {
    Some(match action.strip_prefix(PREFIX)? {
        "lens" => Order::Lens(match settings["lens"].as_str() {
            Some("wide") => Some(false),
            Some("tele") => Some(true),
            _ => None,
        }),
        "adjust" => Order::Adjust(control(settings), change(settings)),
        "light" => {
            let color = rgb(&settings["color"]).unwrap_or(CYAN);
            Order::Light(match settings["mode"].as_str() {
                Some("toggle") => Light::Toggle(color),
                Some("off") => Light::Set([0; 3]),
                Some("cycle") => {
                    let list = settings["colors"].as_array();
                    Light::Cycle(list.into_iter().flatten().filter_map(rgb).collect())
                }
                _ => Light::Set(color),
            })
        }
        "cut" => Order::Cut(match settings["mode"].as_str() {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        }),
        "reset" => Order::Reset,
        _ => return None,
    })
}
fn look(control: Control) -> (&'static Icon, &'static str) {
    let name = SETTINGS.iter().find(|(_, c)| *c == control);
    match name.map_or("", |(name, _)| *name) {
        "contrast" => (&icon::CONTRAST, tr("Contraste", "Contrast")),
        "saturation" => (&icon::SATURATION, "Saturation"),
        "white" => (&icon::THERMOMETER, tr("Bal. des blancs", "White balance")),
        "exposure" => (&icon::SHUTTER, tr("Exposition", "Exposure")),
        "gain" => (&icon::LIGHTNING, "Gain"),
        "sharpness" => (&icon::DIAMOND, tr("Netteté", "Sharpness")),
        "gamma" => (&icon::CURVE, "Gamma"),
        "hue" => (&icon::PALETTE, tr("Teinte", "Hue")),
        "focus" => (&icon::FOCUS, tr("Mise au point", "Focus")),
        _ => (&icon::BRIGHTNESS, tr("Luminosité", "Brightness")),
    }
}
/// La valeur comme on la lit : kelvins, crans d'exposition, ou pour cent.
fn reading(control: Control, level: &Level, share: f32) -> String {
    if level.auto {
        return "Auto".into();
    }
    match control {
        WHITE_BALANCE => format!("{} K", level.at(share)),
        EXPOSURE => format!("{}", level.at(share)),
        _ => format!("{:.0} %", share * 100.0),
    }
}

type Shown = (bool, Vec<Option<Level>>, Option<Rgb>);
struct Key {
    action: String,
    settings: Value,
    down: Option<Instant>,
    repeated: bool,
    /// Ordres partis, pas encore exécutés.
    waiting: u32,
    /// Position montrée : objectif, réglage ou coupure.
    at: Option<Smooth>,
    /// Couleur d'avant, et avancée vers la nouvelle.
    color: Option<(Rgb, Rgb, Smooth)>,
    refused: Option<Press>,
    play: Play,
    shown: Option<Shown>,
    /// La caméra a déjà répondu pour cette touche : rien n'est dessiné avant.
    known: bool,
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
            color: None,
            refused: None,
            play: Play::start(),
            shown: None,
            known: false,
            dirty: true,
        }
    }
    fn kind(&self) -> &str {
        self.action.strip_prefix(PREFIX).unwrap_or("")
    }
    /// Réglages à relire pour cette touche.
    fn watch(&self) -> Vec<Control> {
        match self.kind() {
            "lens" => vec![ZOOM],
            "adjust" => vec![control(&self.settings)],
            "cut" => vec![EXPOSURE, BRIGHTNESS],
            // Assez pour savoir si la caméra est là.
            _ => vec![BRIGHTNESS],
        }
    }
    /// Ce que cette touche montre de la caméra : le reste peut changer sans la redessiner.
    fn shows(&self, view: &View) -> Shown {
        let levels = self.watch().into_iter().filter(|_| self.kind() != "light");
        let light = view.light.filter(|_| self.kind() == "light");
        let levels = levels.map(|c| view.levels.get(&c).copied()).collect();
        (view.name.is_some(), levels, light)
    }
    fn update(&mut self, view: &View) {
        let shown = Some(self.shows(view));
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.dirty = true;
        self.play.again();
        let goal = match self.kind() {
            "lens" => view.tele().map(|on| f32::from(u8::from(on))),
            "cut" => view.cut().map(|on| f32::from(u8::from(on))),
            "adjust" => view.levels.get(&control(&self.settings)).map(Level::share),
            _ => None,
        };
        let over = Duration::from_millis(if self.kind() == "adjust" { 220 } else { 450 });
        self.at = goal.map(|goal| {
            let mut at = self.at.unwrap_or_else(|| Smooth::new(goal)).over(over);
            if !face::motion() {
                at = Smooth::new(goal);
            }
            at.set(goal);
            at
        });
        self.color = view.light.map(|new| match self.color {
            Some((from, to, t)) if to == new => (from, to, t),
            Some((from, to, t)) if face::motion() => {
                let mut fresh = Smooth::new(0.0).over(over);
                fresh.set(1.0);
                (mix(from, to, t.now()), new, fresh)
            }
            _ => (new, new, Smooth::new(1.0)),
        });
    }
    fn moving(&self) -> bool {
        self.at.is_some_and(|at| at.moving())
            || self.color.is_some_and(|(_, _, t)| t.moving())
            || self.refused.is_some()
            || self.play.moving()
    }
    /// Ce qui marche rejoue son icône de temps en temps ; image noire et voyant éteint restent calmes.
    fn lively(&self) -> bool {
        match self.kind() {
            "light" => self.color.is_some_and(|(_, to, _)| to != [0; 3]),
            "cut" => self.at.is_some_and(|at| at.target() < 0.5),
            _ => self.at.is_some(),
        }
    }
    fn draw(&self, view: &View) -> Face {
        let mut face = self.face(view);
        if let Some(press) = self.refused {
            let t = press.progress();
            let shown = part(t, 0.0, 0.12) * (1.0 - part(t, 0.85, 1.0));
            face.dim(0.55 * shown);
            let size = 62.0 * spring(part(t, 0.0, 0.5));
            let middle = [SIDE / 2.0, SIDE / 2.0, size];
            face.verdict(false, middle, ease_out(part(t, 0.15, 0.5)), shown);
        }
        face
    }
    fn face(&self, view: &View) -> Face {
        let play = self.play.now();
        let camera = (tints::CAMERA, &icon::WEBCAM, play);
        if view.name.is_none() {
            return faces::absent(camera, tr("Caméra débranchée", "Camera unplugged"));
        }
        let missing = || faces::absent(camera, tr("Absent sur cette caméra", "Not on this camera"));
        let at = self.at.map(|at| at.now());
        match (self.kind(), at) {
            ("lens", Some(at)) => faces::lenses(
                at,
                if at > 0.5 {
                    tr("Téléobjectif", "Telephoto")
                } else {
                    tr("Grand angle", "Wide")
                },
                play,
            ),
            ("cut", Some(at)) => faces::cut(
                camera,
                at,
                if at > 0.5 {
                    tr("Image noire", "Black image")
                } else {
                    tr("À l'image", "On camera")
                },
            ),
            ("adjust", Some(at)) => {
                let control = control(&self.settings);
                let Some(level) = view.levels.get(&control) else {
                    return missing();
                };
                let turn = match change(&self.settings) {
                    Change::By(by) if by > 0.0 => Turn::Up,
                    Change::By(_) => Turn::Down,
                    _ => Turn::Fixed,
                };
                let (icon, label) = look(control);
                faces::dial(
                    (tints::CAMERA, icon, play),
                    label,
                    &reading(control, level, at),
                    at,
                    level.auto,
                    turn,
                )
            }
            ("light", _) => match self.color {
                Some((from, to, t)) => faces::camera_light(
                    mix(from, to, t.now()),
                    if to == [0; 3] {
                        tr("Éteint", "Off")
                    } else {
                        tr("Voyant", "Light")
                    },
                    play,
                ),
                None => missing(),
            },
            _ => missing(),
        }
    }
}

struct Emeet {
    keys: HashMap<String, Key>,
    /// Remise d'origine : une simple commande, dessinée comme telle.
    resets: Commands,
    view: View,
    /// Touche dont les réglages sont ouverts.
    open: Option<String>,
    watched: Option<(BTreeSet<Control>, bool)>,
    asks: Sender<Ask>,
    tells: Receiver<Tell>,
}
impl Emeet {
    fn new() -> Self {
        let (asks, orders) = channel();
        let (tell, tells) = channel();
        std::thread::spawn(move || engine::run(orders, tell));
        Self {
            keys: HashMap::new(),
            resets: Commands::new(tints::CAMERA),
            view: View::default(),
            open: None,
            watched: None,
            asks,
            tells,
        }
    }
    fn ask(&self, ask: Ask) -> Result<(), String> {
        self.asks.send(ask).map_err(|e| e.to_string())
    }
    /// `true` si la caméra va être relue pour de nouvelles touches.
    fn watch(&mut self) -> Result<bool, String> {
        let controls: BTreeSet<_> = self.keys.values().flat_map(Key::watch).collect();
        let light = self.keys.values().any(|key| key.kind() == "light");
        let wanted = Some((controls.clone(), light));
        let new = self.watched != wanted;
        if new {
            self.watched = wanted;
            self.ask(Ask::Watch(controls, light))?;
        }
        Ok(new)
    }
    fn press(&mut self, context: &str) -> Result<(), String> {
        let Some(key) = self.keys.get_mut(context) else {
            return Ok(());
        };
        let Some(order) = order(&key.action, &key.settings) else {
            return Ok(());
        };
        key.waiting += 1;
        self.ask(Ask::Do(context.to_owned(), order))
    }
    fn inspect(&self, context: &str, sdk: &mut Client) -> Result<(), String> {
        let Some(key) = self.keys.get(context) else {
            return Ok(());
        };
        let level = self.view.levels.get(&control(&key.settings));
        sdk.inspector(
            context,
            json!({"type": "camera", "name": self.view.name, "level": level.map(|l| json!({
                "min": l.min, "max": l.max, "normal": l.normal, "canAuto": l.can_auto}))}),
        )
    }
    fn hear(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Ok(tell) = self.tells.try_recv() {
            match tell {
                Tell::View(view) => {
                    self.view = view;
                    for key in self.keys.values_mut() {
                        key.known = true;
                        key.update(&self.view);
                    }
                    if let Some(context) = self.open.clone() {
                        self.inspect(&context, sdk)?;
                    }
                }
                Tell::Done(context, done) => {
                    if let Err(why) = &done {
                        sdk.log(&format!("EMEET: {why}"))?;
                    }
                    let Some(key) = self.keys.get_mut(&context) else {
                        continue;
                    };
                    key.waiting = key.waiting.saturating_sub(1);
                    if self.resets.contains(&context) {
                        self.resets.result(&context, done.is_ok(), sdk)?;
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
impl Plugin for Emeet {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let context = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                let mut key = Key::new(event.action.clone(), event.settings().clone());
                if key.kind() == "reset" {
                    self.resets.show_icon(&context, &icon::UNDO);
                }
                key.update(&self.view);
                self.keys.insert(context.clone(), key);
                let known = !self.watch()?;
                if let Some(key) = self.keys.get_mut(&context) {
                    key.known = known;
                }
            }
            "willDisappear" => {
                self.keys.remove(&context);
                self.resets.hide(&context);
                self.watch()?;
            }
            "didReceiveSettings" => {
                if let Some(key) = self.keys.get_mut(&context) {
                    if key.settings != *event.settings() {
                        key.settings = event.settings().clone();
                        key.at = None;
                        key.shown = None;
                        key.update(&self.view);
                    }
                }
                self.watch()?;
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
                    && key.kind() == "adjust"
                    && matches!(change(&key.settings), Change::By(_))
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
        let mut playing = self.resets.frame(sdk)?;
        for (context, key) in &mut self.keys {
            if self.resets.contains(context) || !key.known {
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
            if moving || std::mem::take(&mut key.dirty) {
                sdk.image(context, &key.draw(&self.view).png()?)?;
                // Une dernière image, à l'arrivée exacte.
                key.dirty = moving;
            }
            playing |= moving || key.waiting > 0;
        }
        Ok(playing)
    }
}
fn main() {
    if let Err(e) = novydeck_sdk::run(Emeet::new()) {
        eprintln!("emeet: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wants(action: &str, settings: Value) -> Order {
        order(&format!("{PREFIX}{action}"), &settings).unwrap()
    }
    #[test]
    fn a_key_just_dropped_already_does_something_useful() {
        assert_eq!(wants("lens", Value::Null), Order::Lens(None));
        assert_eq!(wants("cut", Value::Null), Order::Cut(None));
        assert_eq!(wants("light", Value::Null), Order::Light(Light::Set(CYAN)));
        let brighter = Order::Adjust(BRIGHTNESS, Change::By(0.05));
        assert_eq!(wants("adjust", Value::Null), brighter);
        assert_eq!(order("com.other.lens", &Value::Null), None);
    }
    #[test]
    fn settings_become_orders() {
        let down = json!({"control": "white", "change": "down", "step": 10});
        assert_eq!(
            wants("adjust", down),
            Order::Adjust(WHITE_BALANCE, Change::By(-0.1))
        );
        let set = json!({"control": "exposure", "change": "set", "value": 250});
        assert_eq!(
            wants("adjust", set),
            Order::Adjust(EXPOSURE, Change::To(1.0))
        );
        assert_eq!(
            wants("lens", json!({"lens": "tele"})),
            Order::Lens(Some(true))
        );
        let list = json!({"mode": "cycle", "colors": ["#ff0000", "rouge", "#00ff0é", "#0000ff"]});
        let both = Light::Cycle(vec![[255, 0, 0], [0, 0, 255]]);
        assert_eq!(wants("light", list), Order::Light(both));
    }
    #[test]
    fn values_read_like_the_software_shows_them() {
        let mut level = Level {
            value: 5000,
            min: 2300,
            max: 7500,
            step: 1,
            normal: 5000,
            auto: false,
            can_auto: true,
        };
        assert_eq!(reading(WHITE_BALANCE, &level, level.share()), "5000 K");
        assert_eq!(reading(BRIGHTNESS, &level, 0.5), "50 %");
        level.auto = true;
        assert_eq!(reading(EXPOSURE, &level, 0.5), "Auto");
    }
}
