//! Fil qui surveille le jeu et tient les touches. Lui seul enfonce et relâche : rien ne reste coincé.
use crate::{
    controls::{self, Shortcut},
    game::{self, Game},
};
use novydeck_sdk::tr;
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        mpsc::{Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

/// Assez long pour un jeu qui lit le clavier image par image, même lent.
const TAP: Duration = Duration::from_millis(80);
/// Au-delà, le relâchement s'est perdu.
const HOLD_LIMIT: Duration = Duration::from_secs(20);
const GUARD: Duration = Duration::from_millis(250);
const LOOK: Duration = Duration::from_secs(3);

pub enum Ask {
    /// Des touches du plugin sont affichées.
    Watch(bool),
    Down {
        context: String,
        command: &'static str,
        own: Option<Shortcut>,
        hold: bool,
    },
    Up(String),
}
/// Ce que l'on sait du jeu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub running: Option<Game>,
    /// Touches lues dans le profil du joueur ; sinon celles d'origine.
    pub read: bool,
    pub keys: Arc<HashMap<String, Shortcut>>,
}
pub enum Tell {
    View(View),
    Done(String, Result<(), String>),
}

/// Le clavier, remplacé dans les tests.
pub trait Keyboard: Send + 'static {
    fn look(&mut self) -> game::Seen;
    fn send(&mut self, key: novydeck_sdk::keys::Place, down: bool) -> bool;
}
pub struct Windows;
impl Keyboard for Windows {
    fn look(&mut self) -> game::Seen {
        game::look()
    }
    fn send(&mut self, key: novydeck_sdk::keys::Place, down: bool) -> bool {
        key.send(down)
    }
}

/// Fichier déjà lu, relu seulement s'il change.
#[derive(Default)]
struct Profile {
    file: Option<(PathBuf, SystemTime)>,
    view: View,
}
impl Profile {
    fn refresh(&mut self, running: Option<Game>) {
        self.view.running = running;
        // Jeu fermé : le dernier joué, pour que les réglages montrent déjà les bonnes touches.
        let games = running.map_or(vec![Game::Europe, Game::America], |game| vec![game]);
        let file = games
            .into_iter()
            .filter_map(|game| controls::latest(&game.folder()?))
            .filter_map(|path| {
                let changed = fs::metadata(&path).ok()?.modified().ok()?;
                Some((path, changed))
            })
            .max_by_key(|(_, changed)| *changed);
        if file == self.file && !self.view.keys.is_empty() {
            return;
        }
        let read = file
            .as_ref()
            .and_then(|(path, _)| controls::parse(&fs::read_to_string(path).ok()?));
        self.view.read = read.is_some();
        self.view.keys = Arc::new(read.unwrap_or_else(controls::original));
        self.file = file;
    }
}

struct Held {
    keys: Shortcut,
    since: Instant,
}
struct Driver<K: Keyboard> {
    keyboard: K,
    profile: Profile,
    held: HashMap<String, Held>,
}
impl<K: Keyboard> Driver<K> {
    fn release(&mut self, context: &str) {
        let Some(held) = self.held.remove(context) else {
            return;
        };
        sleep(TAP.saturating_sub(held.since.elapsed()));
        for key in held.keys.into_iter().rev() {
            // Une autre touche du deck tient encore celle-ci.
            if !self.held.values().any(|other| other.keys.contains(&key)) {
                self.keyboard.send(key, false);
            }
        }
    }
    fn release_all(&mut self) {
        let all: Vec<_> = self.held.keys().cloned().collect();
        for context in all {
            self.release(&context);
        }
    }
    fn press(
        &mut self,
        context: &str,
        command: &str,
        own: Option<Shortcut>,
        hold: bool,
    ) -> Result<(), String> {
        self.release(context);
        let seen = self.keyboard.look();
        if seen.game.is_none() {
            return Err(tr("Jeu fermé", "Game is closed").into());
        }
        // Jamais dans une autre fenêtre : une touche y écrirait n'importe quoi.
        if !seen.front {
            return Err(tr("Reviens dans le jeu", "Go back to the game").into());
        }
        self.profile.refresh(seen.game);
        let keys = own
            .or_else(|| self.profile.view.keys.get(command).cloned())
            .filter(|keys| !keys.is_empty())
            .ok_or_else(|| tr("Touche à choisir", "Pick a key").to_owned())?;
        let mut down = Shortcut::new();
        let mut ok = true;
        for key in keys {
            ok = self.keyboard.send(key, true);
            if !ok {
                break;
            }
            down.push(key);
        }
        let since = Instant::now();
        self.held
            .insert(context.to_owned(), Held { keys: down, since });
        if !ok || !hold {
            self.release(context);
        }
        ok.then_some(())
            .ok_or_else(|| tr("Refusé par Windows", "Refused by Windows").into())
    }
    /// Relâche ce qui dure trop, ou tout si le jeu n'est plus devant.
    fn guard(&mut self) {
        if !self.held.is_empty() && !self.keyboard.look().front {
            return self.release_all();
        }
        let late: Vec<_> = self
            .held
            .iter()
            .filter(|(_, held)| held.since.elapsed() > HOLD_LIMIT)
            .map(|(context, _)| context.clone())
            .collect();
        for context in late {
            self.release(&context);
        }
    }
}

pub fn work(keyboard: impl Keyboard, asks: Receiver<Ask>, tell: Sender<Tell>) {
    let mut driver = Driver {
        keyboard,
        profile: Profile::default(),
        held: HashMap::new(),
    };
    let (mut watch, mut told, mut seen) = (false, None::<View>, None::<Instant>);
    loop {
        let wait = if !driver.held.is_empty() {
            GUARD
        } else if watch {
            seen.map_or(Duration::ZERO, |at| LOOK.saturating_sub(at.elapsed()))
        } else {
            Duration::from_secs(3600)
        };
        match asks.recv_timeout(wait) {
            Ok(Ask::Watch(on)) => {
                watch = on;
                seen = None;
                continue;
            }
            Ok(Ask::Down {
                context,
                command,
                own,
                hold,
            }) => {
                let done = driver.press(&context, command, own, hold);
                if tell.send(Tell::Done(context, done)).is_err() {
                    break;
                }
            }
            Ok(Ask::Up(context)) => driver.release(&context),
            Err(RecvTimeoutError::Timeout) if !driver.held.is_empty() => driver.guard(),
            Err(RecvTimeoutError::Timeout) => {
                seen = Some(Instant::now());
                let running = driver.keyboard.look().game;
                driver.profile.refresh(running);
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if watch && seen.is_some() && told.as_ref() != Some(&driver.profile.view) {
            told = Some(driver.profile.view.clone());
            if tell.send(Tell::View(driver.profile.view.clone())).is_err() {
                break;
            }
        }
    }
    driver.release_all();
}

#[cfg(test)]
mod tests {
    use super::*;
    use novydeck_sdk::keys::Place;
    use std::sync::{mpsc::channel, Mutex};

    #[derive(Clone, Default)]
    struct Fake {
        seen: Arc<Mutex<game::Seen>>,
        sent: Arc<Mutex<Vec<(u16, bool)>>>,
        refuse: Option<u16>,
    }
    impl Keyboard for Fake {
        fn look(&mut self) -> game::Seen {
            *self.seen.lock().unwrap()
        }
        fn send(&mut self, key: Place, down: bool) -> bool {
            self.sent.lock().unwrap().push((key.code, down));
            self.refuse != Some(key.code)
        }
    }
    fn playing() -> Fake {
        let fake = Fake::default();
        *fake.seen.lock().unwrap() = game::Seen {
            game: Some(Game::Europe),
            front: true,
        };
        fake
    }
    fn driver(keyboard: Fake) -> Driver<Fake> {
        Driver {
            keyboard,
            profile: Profile::default(),
            held: HashMap::new(),
        }
    }
    fn own(codes: &[u16]) -> Option<Shortcut> {
        Some(codes.iter().map(|code| Place::new(*code)).collect())
    }
    #[test]
    fn nothing_is_typed_outside_the_game() {
        let fake = Fake::default();
        let mut driver = driver(fake.clone());
        assert!(driver.press("a", "horn", own(&[35]), true).is_err());
        fake.seen.lock().unwrap().game = Some(Game::Europe);
        assert!(driver.press("a", "horn", own(&[35]), true).is_err());
        assert!(fake.sent.lock().unwrap().is_empty());
    }
    #[test]
    fn a_tap_releases_in_reverse_order() {
        let fake = playing();
        driver(fake.clone())
            .press("a", "light", own(&[29, 38]), false)
            .unwrap();
        let sent = fake.sent.lock().unwrap().clone();
        assert_eq!(sent, [(29, true), (38, true), (38, false), (29, false)]);
    }
    #[test]
    fn a_refused_key_leaves_nothing_down() {
        let fake = Fake {
            refuse: Some(38),
            ..playing()
        };
        let mut driver = driver(fake.clone());
        assert!(driver.press("a", "light", own(&[29, 38]), true).is_err());
        assert_eq!(*fake.sent.lock().unwrap().last().unwrap(), (29, false));
        assert!(driver.held.is_empty());
    }
    #[test]
    fn a_horn_stops_when_the_game_is_left_or_the_plugin_ends() {
        for quit in [false, true] {
            let fake = playing();
            let ((asks, orders), (tell, tells)) = (channel(), channel());
            let keyboard = fake.clone();
            let worker = std::thread::spawn(move || work(keyboard, orders, tell));
            asks.send(Ask::Down {
                context: "a".into(),
                command: "horn",
                own: own(&[35]),
                hold: true,
            })
            .unwrap();
            assert!(matches!(tells.recv().unwrap(), Tell::Done(_, Ok(()))));
            assert_eq!(*fake.sent.lock().unwrap(), [(35, true)]);
            if quit {
                drop(asks);
                worker.join().unwrap();
            } else {
                fake.seen.lock().unwrap().front = false;
                sleep(GUARD * 3);
            }
            assert_eq!(*fake.sent.lock().unwrap(), [(35, true), (35, false)]);
        }
    }
    #[test]
    fn two_keys_sharing_a_button_wait_for_each_other() {
        let fake = playing();
        let mut driver = driver(fake.clone());
        driver.press("a", "horn", own(&[35]), true).unwrap();
        driver.press("b", "horn", own(&[35]), true).unwrap();
        driver.release("a");
        assert!(!fake.sent.lock().unwrap().contains(&(35, false)));
        driver.release("b");
        assert_eq!(*fake.sent.lock().unwrap().last().unwrap(), (35, false));
    }
    /// Demande un jeu ouvert au premier plan : phares brefs, puis klaxon tenu une demi-seconde.
    #[test]
    #[ignore = "envoie de vraies touches au jeu"]
    fn live_the_game_hears_its_own_keys() {
        let ((asks, orders), (tell, tells)) = (channel(), channel());
        let worker = std::thread::spawn(move || work(Windows, orders, tell));
        for (command, hold) in [("light", false), ("horn", true)] {
            asks.send(Ask::Down {
                context: command.into(),
                command,
                own: None,
                hold,
            })
            .unwrap();
            let Tell::Done(_, done) = tells.recv().unwrap() else {
                panic!("réponse attendue")
            };
            done.unwrap();
        }
        sleep(Duration::from_millis(500));
        drop(asks);
        worker.join().unwrap();
    }
}
