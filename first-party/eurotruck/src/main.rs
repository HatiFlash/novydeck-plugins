//! Euro Truck Simulator 2 et American Truck Simulator : les commandes du camion sur les touches,
//! avec les raccourcis que le joueur a choisis dans le jeu.
mod controls;
mod driver;
mod game;
use controls::Shortcut;
use driver::{Ask, Tell, View};
use novydeck_sdk::{
    commands::Commands,
    face::{Face, Tint},
    faces::{self, tints},
    icon::{self, Icon},
    tr, Client, Event, Plugin,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::mpsc::{channel, Receiver, Sender},
    thread::JoinHandle,
    time::{Duration, Instant},
};

const PREFIX: &str = "com.novydeck.eurotruck.";
const TINT: Tint = tints::ROAD;
/// Temps laissé pour lire pourquoi un appui n'a rien fait.
const REASON: Duration = Duration::from_millis(2500);

/// `id` : nom de la commande dans `controls.sii`. `hold` : agit tant que la touche est tenue.
struct Command {
    action: &'static str,
    id: &'static str,
    icon: &'static Icon,
    hold: bool,
}
const fn tap(action: &'static str, id: &'static str, icon: &'static Icon) -> Command {
    Command {
        action,
        id,
        icon,
        hold: false,
    }
}
const fn hold(action: &'static str, id: &'static str, icon: &'static Icon) -> Command {
    Command {
        action,
        id,
        icon,
        hold: true,
    }
}
/// La première commande de chaque action est celle d'une touche tout juste posée.
const COMMANDS: [Command; 30] = [
    tap("lights", "light", &icon::HEADLIGHT),
    tap("lights", "hblight", &icon::HIGHBEAM),
    hold("lights", "lighthorn", &icon::HEADFLASH),
    tap("lights", "beacon", &icon::BEACON),
    tap("signal", "lblinker", &icon::TURNLEFT),
    tap("signal", "rblinker", &icon::TURNRIGHT),
    tap("signal", "flasher4way", &icon::HAZARD),
    hold("horn", "horn", &icon::HORN),
    hold("horn", "airhorn", &icon::AIRHORN),
    tap("engine", "engine", &icon::ENGINE),
    tap("engine", "engineelect", &icon::BATTERY),
    tap("brake", "parkingbrake", &icon::PARKBRAKE),
    hold("brake", "motorbrake", &icon::BRAKE),
    tap("brake", "retarderup", &icon::BRAKEUP),
    tap("brake", "retarderdown", &icon::BRAKEDOWN),
    hold("brake", "trailerbrake", &icon::TRAILER),
    tap("cruise", "cruiectrl", &icon::CRUISE),
    hold("cruise", "cruiectrlinc", &icon::CRUISEUP),
    hold("cruise", "cruiectrldec", &icon::CRUISEDOWN),
    tap("cruise", "cruiectrlres", &icon::CRUISEBACK),
    tap("gear", "gearup", &icon::GEARUP),
    tap("gear", "geardown", &icon::GEARDOWN),
    tap("truck", "wipers", &icon::WIPER),
    tap("truck", "attach", &icon::TRAILER),
    tap("truck", "liftaxle", &icon::AXLE),
    tap("truck", "diflock", &icon::DIFFLOCK),
    tap("trip", "navmap", &icon::MAP),
    tap("trip", "activate", &icon::CONFIRM),
    tap("trip", "showmirrors", &icon::MIRROR),
    tap("trip", "radio", &icon::RADIO),
];

fn command(action: &str, settings: &Value) -> Option<&'static Command> {
    let action = action.strip_prefix(PREFIX)?;
    let mut all = COMMANDS.iter().filter(|c| c.action == action);
    let wanted = settings["command"].as_str().unwrap_or_default();
    all.clone().find(|c| c.id == wanted).or_else(|| all.next())
}
/// Touches choisies à la main dans les réglages ; une seule inconnue les annule toutes.
fn own(settings: &Value) -> Option<Shortcut> {
    let codes = settings["keys"].as_array()?;
    let keys: Shortcut = codes
        .iter()
        .map(|code| controls::chosen(code.as_str()?))
        .collect::<Option<_>>()?;
    (!keys.is_empty() && keys.len() <= 4).then_some(keys)
}

struct Key {
    command: &'static Command,
    own: Option<Shortcut>,
    /// Pourquoi le dernier appui n'a rien fait.
    reason: Option<(Instant, String)>,
    /// Explication affichée en ce moment.
    shown: Option<String>,
}
impl Key {
    /// Ce que la touche explique, à la place de son icône habituelle.
    fn trouble(&self, view: Option<&View>) -> Option<String> {
        if let Some((_, why)) = self.reason.as_ref().filter(|(at, _)| at.elapsed() < REASON) {
            return Some(why.clone());
        }
        let missing = self.own.is_none() && !view?.keys.contains_key(self.command.id);
        missing.then(|| tr("Touche à choisir", "Pick a key").into())
    }
    fn face(&self, why: &str) -> Face {
        faces::absent((TINT, self.command.icon, 1.0), why)
    }
}

struct Truck {
    keys: HashMap<String, Key>,
    commands: Commands,
    view: Option<View>,
    open: Option<String>,
    /// `None` seulement pendant la fermeture.
    asks: Option<Sender<Ask>>,
    tells: Receiver<Tell>,
    worker: Option<JoinHandle<()>>,
}
impl Truck {
    fn new(keyboard: impl driver::Keyboard) -> Self {
        let ((asks, orders), (tell, tells)) = (channel(), channel());
        let worker = std::thread::spawn(move || driver::work(keyboard, orders, tell));
        Self {
            keys: HashMap::new(),
            commands: Commands::new(TINT),
            view: None,
            open: None,
            asks: Some(asks),
            tells,
            worker: Some(worker),
        }
    }
    fn ask(&self, ask: Ask) -> Result<(), String> {
        let asks = self.asks.as_ref().ok_or("fermé")?;
        asks.send(ask).map_err(|e| e.to_string())
    }
    fn place(&mut self, event: &Event) {
        let Some(command) = command(&event.action, event.settings()) else {
            return;
        };
        let key = Key {
            command,
            own: own(event.settings()),
            reason: None,
            shown: None,
        };
        self.commands.show_icon(&event.context, command.icon);
        self.keys.insert(event.context.clone(), key);
    }
    fn inspect(&self, context: &str, sdk: &mut Client) -> Result<(), String> {
        let (Some(key), Some(view)) = (self.keys.get(context), &self.view) else {
            return Ok(());
        };
        let names = |keys: &Shortcut| keys.iter().map(|key| key.name()).collect::<Vec<_>>();
        sdk.inspector(
            context,
            json!({"type": "truck", "game": view.running.map(|game| game.name()), "read": view.read,
                "own": key.own.as_ref().map(names),
                "keys": view.keys.get(key.command.id).map(names).unwrap_or_default()}),
        )
    }
    fn hear(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Ok(tell) = self.tells.try_recv() {
            match tell {
                Tell::View(view) => {
                    self.view = Some(view);
                    if let Some(context) = self.open.clone() {
                        self.inspect(&context, sdk)?;
                    }
                }
                Tell::Done(context, done) => {
                    let Some(key) = self.keys.get_mut(&context) else {
                        continue;
                    };
                    let ok = done.is_ok();
                    key.reason = done.err().map(|why| (Instant::now(), why));
                    if self.commands.contains(&context) {
                        self.commands.result(&context, ok, sdk)?;
                    } else {
                        sdk.result(&context, ok)?;
                    }
                }
            }
        }
        Ok(())
    }
}
impl Drop for Truck {
    /// Attend que le fil ait relâché les touches encore enfoncées.
    fn drop(&mut self) {
        self.asks = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Plugin for Truck {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let context = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                self.place(&event);
                if self.keys.len() == 1 {
                    self.ask(Ask::Watch(true))?;
                }
            }
            "willDisappear" => {
                self.ask(Ask::Up(context.clone()))?;
                self.keys.remove(&context);
                self.commands.hide(&context);
                if self.keys.is_empty() {
                    self.ask(Ask::Watch(false))?;
                }
            }
            "didReceiveSettings" => {
                self.ask(Ask::Up(context.clone()))?;
                self.place(&event);
                self.inspect(&context, sdk)?;
            }
            "propertyInspectorDidAppear" => {
                self.inspect(&context, sdk)?;
                self.open = Some(context);
            }
            "propertyInspectorDidDisappear" => self.open = None,
            "keyDown" => {
                if let Some(key) = self.keys.get(&context) {
                    let (command, hold, own) = (key.command.id, key.command.hold, key.own.clone());
                    self.ask(Ask::Down {
                        context,
                        command,
                        own,
                        hold,
                    })?;
                }
            }
            "keyUp" => self.ask(Ask::Up(context))?,
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, _sdk: &mut Client) -> Result<(), String> {
        Ok(())
    }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        self.hear(sdk)?;
        let mut waiting = false;
        for (context, key) in &mut self.keys {
            let why = key.trouble(self.view.as_ref());
            // L'explication s'efface toute seule : il faut revenir la retirer.
            waiting |= key.reason.is_some();
            if key
                .reason
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= REASON)
            {
                key.reason = None;
            }
            if why == key.shown {
                continue;
            }
            match &why {
                Some(why) => {
                    self.commands.hide(context);
                    sdk.image(context, &key.face(why).png()?)?;
                }
                None => self.commands.show_icon(context, key.command.icon),
            }
            key.shown = why;
        }
        Ok(self.commands.frame(sdk)? || waiting)
    }
}
fn main() {
    if let Err(e) = novydeck_sdk::run(Truck::new(driver::Windows)) {
        eprintln!("eurotruck: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_key_just_dropped_already_does_something_useful() {
        for (action, id) in [
            ("lights", "light"),
            ("signal", "lblinker"),
            ("horn", "horn"),
            ("engine", "engine"),
            ("brake", "parkingbrake"),
            ("cruise", "cruiectrl"),
            ("gear", "gearup"),
            ("truck", "wipers"),
            ("trip", "navmap"),
        ] {
            let name = format!("{PREFIX}{action}");
            assert_eq!(command(&name, &Value::Null).unwrap().id, id);
            // Une commande d'une autre action n'est pas acceptée.
            let other = json!({"command": if action == "horn" { "light" } else { "horn" }});
            assert_eq!(command(&name, &other).unwrap().id, id);
        }
        assert!(command("com.other.horn", &Value::Null).is_none());
    }
    #[test]
    fn a_hand_picked_shortcut_wins_only_when_fully_understood() {
        let keys = own(&json!({"keys": ["ControlLeft", "KeyL"]})).unwrap();
        assert_eq!(keys.len(), 2);
        for bad in [
            json!([]),
            json!(["KeyL", "Nope"]),
            json!("KeyL"),
            json!([1]),
        ] {
            assert_eq!(own(&json!({ "keys": bad })), None);
        }
    }
    #[test]
    fn a_command_without_a_key_says_so() {
        let mut key = Key {
            command: command(
                &format!("{PREFIX}engine"),
                &json!({"command": "engineelect"}),
            )
            .unwrap(),
            own: None,
            reason: None,
            shown: None,
        };
        assert_eq!(
            key.trouble(None),
            None,
            "rien n'est affirmé avant d'avoir lu"
        );
        assert!(key.trouble(Some(&View::default())).is_some());
        key.own = own(&json!({"keys": ["KeyE"]}));
        assert_eq!(key.trouble(Some(&View::default())), None);
        key.reason = Some((Instant::now(), "non".into()));
        assert_eq!(key.trouble(None).as_deref(), Some("non"));
    }
}
