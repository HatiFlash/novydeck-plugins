//! Discord depuis les touches : micro, casque, salons et volumes.
mod account;
mod link;
mod rpc;
use account::Account;
use link::{Ask, Change, Link, Order, Tell, View, LOUDEST};
use novydeck_sdk::{
    commands::Commands,
    face::{self, ease_out, part, spring, Face, Press, Smooth, Tint, SIDE},
    faces::{self, tints, Turn},
    icon::{self, Icon, Play},
    keys::{self, CTRL, SHIFT},
    tr, Client, Event, Plugin,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::mpsc::{channel, Receiver, Sender},
    time::{Duration, Instant},
};

const PREFIX: &str = "com.novydeck.discord.";
const TINT: Tint = tints::DISCORD;
/// Raccrocher se reconnaît d'un coup d'œil.
const HANGUP: Tint = Tint::new([214, 48, 58], [112, 18, 34]);
/// Une touche + ou − maintenue avance toute seule après ce délai.
const HOLD: Duration = Duration::from_millis(450);
const HOLD_LIMIT: Duration = Duration::from_secs(15);
/// Raccourcis à enregistrer dans Discord : F13 et F14, absents des claviers, ne gênent rien.
const MUTE_KEYS: [u16; 3] = [CTRL, SHIFT, 0x7C];
const DEAFEN_KEYS: [u16; 3] = [CTRL, SHIFT, 0x7D];

/// Micro ouvert tant que la touche est tenue.
fn talk(action: &str, settings: &Value) -> bool {
    action.strip_prefix(PREFIX) == Some("mute") && settings["mode"] == "talk"
}
fn order(action: &str, settings: &Value) -> Option<Order> {
    let to = match settings["mode"].as_str() {
        Some("on") => Some(true),
        Some("off") => Some(false),
        _ => None,
    };
    let number = |key: &str, fallback: f64| settings[key].as_f64().unwrap_or(fallback) as f32;
    Some(match action.strip_prefix(PREFIX)? {
        "mute" => Order::Mute(to),
        "deafen" => Order::Deafen(to),
        "channel" => {
            let id = settings["channel"].as_str().filter(|id| !id.is_empty())?;
            if settings["text"] == true {
                Order::Text(id.into())
            } else {
                Order::Voice(id.into())
            }
        }
        "leave" => Order::Leave,
        "volume" => {
            let step = number("step", 10.0).clamp(1.0, 50.0);
            Order::Volume {
                input: settings["side"] == "input",
                change: match settings["change"].as_str() {
                    Some("down") => Change::By(-step),
                    Some("set") => Change::To(number("value", 100.0).clamp(0.0, LOUDEST)),
                    _ => Change::By(step),
                },
            }
        }
        _ => return None,
    })
}
/// Sans liaison, seules les bascules du micro et du casque existent, par raccourci clavier.
fn shortcut(action: &str, settings: &Value) -> Option<[u16; 3]> {
    if talk(action, settings) {
        return None;
    }
    match order(action, settings)? {
        Order::Mute(None) => Some(MUTE_KEYS),
        Order::Deafen(None) => Some(DEAFEN_KEYS),
        _ => None,
    }
}
fn look(action: &str, settings: &Value) -> (Tint, &'static Icon) {
    match action.strip_prefix(PREFIX) {
        Some("deafen") => (TINT, &icon::HEADSET),
        Some("channel") if settings["text"] == true => (TINT, &icon::MESSAGE),
        Some("channel") => (TINT, &icon::PEOPLE),
        Some("leave") => (HANGUP, &icon::HANGUP),
        Some("volume") if settings["side"] != "input" => (TINT, &icon::SPEAKER),
        _ => (TINT, &icon::MICROPHONE),
    }
}

struct Key {
    action: String,
    settings: Value,
    down: Option<Instant>,
    repeated: bool,
    /// Ordres partis, pas encore exécutés.
    waiting: u32,
    /// Position montrée : coupé, dans le salon, ou volume.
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
        let flag = |on: bool| f32::from(u8::from(on));
        let goal = self.order().filter(|_| view.on()).map(|order| match order {
            Order::Mute(_) => flag(view.voice.silent()),
            Order::Deafen(_) => flag(view.voice.deaf),
            Order::Voice(id) => flag(view.channel.as_ref() == Some(&id)),
            Order::Text(_) => 1.0,
            Order::Leave => flag(view.channel.is_some()),
            Order::Volume { input: true, .. } => view.voice.input / 100.0,
            Order::Volume { .. } => view.voice.output / LOUDEST,
        });
        self.dirty = true;
        self.at = goal.map(|goal| {
            let over = Duration::from_millis(280);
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
    /// Ce qui est en service rejoue son icône de temps en temps ; coupé, tout reste calme.
    fn lively(&self) -> bool {
        self.at.is_some_and(|at| match self.order() {
            Some(Order::Mute(_) | Order::Deafen(_)) => at.target() < 0.5,
            Some(Order::Volume { .. }) => true,
            _ => at.target() > 0.5,
        })
    }
    fn moving(&self) -> bool {
        self.at.is_some_and(|at| at.moving()) || self.refused.is_some() || self.play.moving()
    }
    fn draw(&self, view: &View) -> Face {
        let mut face = self.face(view);
        if let Some(press) = self.refused {
            let t = press.progress();
            let shown = part(t, 0.0, 0.12) * (1.0 - part(t, 0.85, 1.0));
            face.dim(0.55 * shown);
            let middle = [SIDE / 2.0, SIDE / 2.0, 62.0 * spring(part(t, 0.0, 0.5))];
            face.verdict(false, middle, ease_out(part(t, 0.15, 0.5)), shown);
        }
        face
    }
    fn face(&self, view: &View) -> Face {
        let (tint, icon) = look(&self.action, &self.settings);
        let look = (tint, icon, self.play.now());
        let reason = match &view.link {
            Link::None => tr("À connecter", "Not connected"),
            Link::Waiting(why) | Link::Refused(why) => why,
            Link::Asking => tr("Acceptez dans Discord", "Accept in Discord"),
            Link::On(_) => tr("Choisir un salon", "Choose a channel"),
        };
        let (Some(order), Some(at)) = (self.order(), self.at) else {
            return faces::absent(look, reason);
        };
        let (now, on) = (at.now(), at.target() > 0.5);
        let name = self.settings["name"].as_str().unwrap_or("");
        match order {
            Order::Mute(_) => {
                let label = if on {
                    tr("Micro coupé", "Muted")
                } else {
                    tr("Micro ouvert", "Mic on")
                };
                faces::cut(look, now, label)
            }
            Order::Deafen(_) => {
                let label = if on {
                    tr("Casque coupé", "Deafened")
                } else {
                    tr("Casque ouvert", "Hearing")
                };
                faces::cut(look, now, label)
            }
            Order::Voice(_) | Order::Text(_) => faces::switch(look, now, name),
            Order::Leave => faces::switch(look, now, tr("Raccrocher", "Hang up")),
            Order::Volume { input, change } => {
                let (label, most) = if input {
                    (tr("Micro", "Microphone"), 100.0)
                } else {
                    ("Discord", LOUDEST)
                };
                let turn = match change {
                    Change::By(by) if by > 0.0 => Turn::Up,
                    Change::By(_) => Turn::Down,
                    Change::To(_) => Turn::Fixed,
                };
                let off = if input {
                    view.voice.silent()
                } else {
                    view.voice.deaf
                };
                let value = format!("{:.0} %", now * most);
                faces::dial(look, label, &value, now, off, turn)
            }
        }
    }
}

struct Discord {
    keys: HashMap<String, Key>,
    /// Bascules par raccourci : de simples commandes, sans état connu.
    commands: Commands,
    view: View,
    /// Touche dont les réglages sont ouverts.
    open: Option<String>,
    asks: Sender<Ask>,
    tell: Sender<Tell>,
    tells: Receiver<Tell>,
}
impl Discord {
    fn new() -> Self {
        let (asks, orders) = channel();
        let (tell, tells) = channel();
        let out = tell.clone();
        std::thread::spawn(move || link::run(orders, out));
        Self {
            keys: HashMap::new(),
            commands: Commands::new(TINT),
            view: View::default(),
            open: None,
            asks,
            tell,
            tells,
        }
    }
    fn ask(&self, ask: Ask) -> Result<(), String> {
        self.asks.send(ask).map_err(|e| e.to_string())
    }
    fn dress(&mut self, context: &str) {
        let Some(key) = self.keys.get_mut(context) else {
            return;
        };
        key.update(&self.view);
        if self.view.link == Link::None && shortcut(&key.action, &key.settings).is_some() {
            self.commands
                .show_icon(context, look(&key.action, &key.settings).1);
        } else {
            self.commands.hide(context);
        }
    }
    fn press(&mut self, context: &str, order: Option<Order>) -> Result<(), String> {
        let Some(key) = self.keys.get_mut(context) else {
            return Ok(());
        };
        key.waiting += 1;
        let context = context.to_owned();
        if self.view.link == Link::None {
            let keys = shortcut(&key.action, &key.settings);
            let tell = self.tell.clone();
            std::thread::spawn(move || {
                let missing = tr("À connecter dans les réglages", "Connect in the settings");
                let done = keys.map_or(Err(missing.into()), |keys| keys::press(&keys));
                let _ = tell.send(Tell::Done(context, done));
            });
            return Ok(());
        }
        match order {
            Some(order) => self.ask(Ask::Do(context, order)),
            None => {
                let none = tr("Aucun salon choisi", "No channel chosen").into();
                let done = Tell::Done(context, Err(none));
                self.tell.send(done).map_err(|e| e.to_string())
            }
        }
    }
    /// État de la liaison pour la page de réglages ; jamais l'identifiant ni le secret.
    fn inspect(&self, context: &str, sdk: &mut Client) -> Result<(), String> {
        let (state, text) = match &self.view.link {
            Link::None => ("none", ""),
            Link::Waiting(why) => ("waiting", why.as_str()),
            Link::Asking => ("asking", ""),
            Link::On(user) => ("on", user.as_str()),
            Link::Refused(why) => ("refused", why.as_str()),
        };
        sdk.inspector(
            context,
            json!({"type": "link", "state": state, "text": text}),
        )
    }
    /// Demande de la page de réglages.
    fn page(&mut self, asked: &Value) -> Result<(), String> {
        let text = |key: &str| asked[key].as_str().unwrap_or("");
        match text("type") {
            "connect" => {
                let account = Account::new(text("id"), text("secret"))?;
                self.ask(Ask::Connect(Box::new(account)))
            }
            "reconnect" => match Account::load()? {
                Some(account) => self.ask(Ask::Connect(Box::new(account))),
                None => self.ask(Ask::Forget),
            },
            "disconnect" => self.ask(Ask::Forget),
            "guilds" => self.ask(Ask::Guilds),
            "channels" => self.ask(Ask::Channels(text("guild").into())),
            _ => Ok(()),
        }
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
                Tell::Page(answer) => {
                    if let Some(context) = &self.open {
                        sdk.inspector(context, answer)?;
                    }
                }
                Tell::Done(context, done) => {
                    if let Err(why) = &done {
                        sdk.log(&format!("Discord: {why}"))?;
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
impl Plugin for Discord {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let context = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                let key = Key::new(event.action.clone(), event.settings().clone());
                self.keys.insert(context.clone(), key);
                self.dress(&context);
                self.ask(Ask::Start)?;
            }
            "willDisappear" => {
                let talking = self.keys.remove(&context).is_some_and(|key| {
                    key.down.is_some() && talk(&key.action, &key.settings) && self.view.on()
                });
                // Une touche « parler » qui s'en va enfoncée ne laisse pas le micro ouvert.
                if talking {
                    self.ask(Ask::Do(context.clone(), Order::Mute(Some(true))))?;
                }
                self.commands.hide(&context);
            }
            "didReceiveSettings" => {
                if let Some(key) = self.keys.get_mut(&context) {
                    if key.settings != *event.settings() {
                        key.settings = event.settings().clone();
                        key.at = None;
                    }
                }
                self.dress(&context);
            }
            "propertyInspectorDidAppear" => {
                self.ask(Ask::Start)?;
                self.inspect(&context, sdk)?;
                self.open = Some(context);
            }
            "propertyInspectorDidDisappear" => self.open = None,
            "sendToPlugin" => {
                if let Err(why) = self.page(&event.payload) {
                    sdk.inspector(&context, json!({"type": "message", "message": why}))?;
                }
            }
            "keyDown" => {
                let mut speak = false;
                if let Some(key) = self.keys.get_mut(&context) {
                    key.down = Some(Instant::now());
                    key.repeated = false;
                    key.play.again();
                    speak = talk(&key.action, &key.settings);
                }
                if speak {
                    self.press(&context, Some(Order::Mute(Some(false))))?;
                }
            }
            "keyUp" => {
                let mut order = None;
                let mut repeated = true;
                if let Some(key) = self.keys.get_mut(&context) {
                    key.down = None;
                    repeated = std::mem::take(&mut key.repeated);
                    order = if talk(&key.action, &key.settings) {
                        // Sans liaison, le refus a déjà été montré à l'appui.
                        repeated = self.view.link == Link::None;
                        Some(Order::Mute(Some(true)))
                    } else {
                        key.order()
                    };
                }
                if !repeated {
                    self.press(&context, order)?;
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
            .filter_map(|(context, key)| {
                let order = key.order()?;
                let step = matches!(
                    order,
                    Order::Volume {
                        change: Change::By(_),
                        ..
                    }
                );
                let long = (HOLD..HOLD_LIMIT).contains(&key.down?.elapsed());
                (step && long && key.waiting == 0).then(|| {
                    key.repeated = true;
                    (context.clone(), order)
                })
            })
            .collect();
        for (context, order) in held {
            self.press(&context, Some(order))?;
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
                sdk.image(context, &key.draw(&self.view).png()?)?;
                // Une dernière image, à l'arrivée exacte.
                key.dirty = moving;
            }
            playing |= moving;
        }
        Ok(playing)
    }
}
fn main() {
    if let Err(e) = novydeck_sdk::run(Discord::new()) {
        eprintln!("discord: {e}");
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
        assert_eq!(wants("mute", Value::Null), Some(Order::Mute(None)));
        assert_eq!(wants("deafen", Value::Null), Some(Order::Deafen(None)));
        assert_eq!(wants("leave", Value::Null), Some(Order::Leave));
        let louder = Order::Volume {
            input: false,
            change: Change::By(10.0),
        };
        assert_eq!(wants("volume", Value::Null), Some(louder));
        // Un salon ne se devine pas.
        assert_eq!(wants("channel", Value::Null), None);
        assert_eq!(order("com.other.mute", &Value::Null), None);
    }
    #[test]
    fn settings_become_orders() {
        let text = json!({"channel": "12", "text": true});
        assert_eq!(wants("channel", text), Some(Order::Text("12".into())));
        let voice = json!({"channel": "12"});
        assert_eq!(wants("channel", voice), Some(Order::Voice("12".into())));
        let quiet = json!({"side": "input", "change": "set", "value": 30});
        let want = Order::Volume {
            input: true,
            change: Change::To(30.0),
        };
        assert_eq!(wants("volume", quiet), Some(want));
    }
    #[test]
    fn without_a_connection_only_toggles_have_a_shortcut() {
        let mute = format!("{PREFIX}mute");
        assert_eq!(shortcut(&mute, &Value::Null), Some(MUTE_KEYS));
        assert_eq!(shortcut(&mute, &json!({"mode": "on"})), None);
        assert_eq!(shortcut(&mute, &json!({"mode": "talk"})), None);
        let deafen = format!("{PREFIX}deafen");
        assert_eq!(shortcut(&deafen, &Value::Null), Some(DEAFEN_KEYS));
        assert_eq!(shortcut(&format!("{PREFIX}leave"), &Value::Null), None);
    }
}
