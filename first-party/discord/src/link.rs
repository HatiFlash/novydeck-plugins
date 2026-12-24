//! Fil de Discord : liaison, état de la voix et commandes. Les touches n'attendent jamais.
use crate::{
    account::{Account, Denied},
    rpc::{closed, Fault, Session, QUICK},
};
use novydeck_sdk::tr;
use serde_json::{json, Value};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

/// `rpc` couvre la voix et les salons ; Discord réclame `identify` de toute façon.
const SCOPES: [&str; 2] = ["identify", "rpc"];
/// Temps laissé pour accepter dans la fenêtre de Discord.
const CONSENT: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_secs(5);
/// Les nouvelles de Discord se lisent à ce rythme : un coup d'œil au tube, sans travail.
const LISTEN: Duration = Duration::from_millis(60);
/// Volume maximal des autres dans Discord ; celui du micro s'arrête à 100.
pub const LOUDEST: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    By(f32),
    To(f32),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// `None` : inverse.
    Mute(Option<bool>),
    Deafen(Option<bool>),
    Voice(String),
    Text(String),
    Leave,
    Volume {
        input: bool,
        change: Change,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    pub mute: bool,
    pub deaf: bool,
    pub input: f32,
    pub output: f32,
}
impl Voice {
    fn read(data: &Value, old: Self) -> Self {
        let volume = |side: &str| data[side]["volume"].as_f64().map(|v| v as f32);
        Self {
            mute: data["mute"].as_bool().unwrap_or(old.mute),
            deaf: data["deaf"].as_bool().unwrap_or(old.deaf),
            input: volume("input").unwrap_or(old.input),
            output: volume("output").unwrap_or(old.output),
        }
    }
    /// Rien ne part du micro : coupé, ou casque coupé.
    pub fn silent(self) -> bool {
        self.mute || self.deaf
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Link {
    /// Aucune application enregistrée : seuls les raccourcis sont possibles.
    #[default]
    None,
    /// Enregistrée, Discord pas joignable : on réessaie.
    Waiting(String),
    /// La fenêtre d'accord est ouverte dans Discord.
    Asking,
    On(String),
    /// Il faut recommencer la connexion dans les réglages.
    Refused(String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub link: Link,
    pub voice: Voice,
    /// Salon vocal en cours.
    pub channel: Option<String>,
}
impl View {
    pub fn on(&self) -> bool {
        matches!(self.link, Link::On(_))
    }
}
pub enum Ask {
    /// Une touche Discord est posée. La liaison reste ensuite ouverte : la fermer rendrait la
    /// main à Discord, qui rouvrirait un micro coupé.
    Start,
    Do(String, Order),
    Connect(Box<Account>),
    Forget,
    Guilds,
    Channels(String),
}
pub enum Tell {
    View(View),
    Done(String, Result<(), String>),
    /// Réponse destinée à la page de réglages.
    Page(Value),
}

/// Ouvre la liaison. `ask` : l'utilisateur est là pour accepter dans Discord.
fn join(
    account: &mut Account,
    ask: bool,
    asking: impl FnOnce(),
) -> Result<(Session, View), Denied> {
    let later = |fault: Fault| match fault {
        Fault::Said(4000, text) => Denied::Refused(text),
        other => Denied::Later(other.text()),
    };
    let mut session = Session::open(&account.client_id).map_err(later)?;
    let mut known = false;
    if !account.access_token.is_empty() {
        known = enter(&mut session, account)?;
    }
    if !known && account.renewable() {
        match account.renew() {
            Ok(()) => known = enter(&mut session, account)?,
            Err(Denied::Refused(_)) if ask => {}
            Err(why) => return Err(why),
        }
    }
    if !known {
        let again = || Denied::Refused(tr("À reconnecter", "Reconnect Discord").into());
        if !ask {
            return Err(again());
        }
        asking();
        let args = json!({"client_id": account.client_id, "scopes": SCOPES});
        let answer = session
            .call("AUTHORIZE", args, CONSENT)
            .map_err(|fault| match fault {
                Fault::Said(_, text) => Denied::Refused(text),
                Fault::Gone => Denied::Later(closed()),
            })?;
        account.exchange(answer["code"].as_str().ok_or_else(again)?)?;
        if !enter(&mut session, account)? {
            return Err(again());
        }
    }
    let view = look(&mut session).map_err(later)?;
    Ok((session, view))
}
/// `false` : l'accès n'est plus valable.
fn enter(session: &mut Session, account: &Account) -> Result<bool, Denied> {
    let args = json!({"access_token": account.access_token});
    match session.call("AUTHENTICATE", args, QUICK) {
        Ok(data) => {
            let user = &data["user"];
            let name = user["global_name"].as_str().or(user["username"].as_str());
            if let Some(name) = name {
                session.user = name.into();
            }
            Ok(true)
        }
        // Sans code, Discord n'a pas répondu à temps : l'accès n'est pas en cause.
        Err(Fault::Said(0, text)) => Err(Denied::Later(text)),
        Err(Fault::Said(..)) => Ok(false),
        Err(Fault::Gone) => Err(Denied::Later(closed())),
    }
}
/// Premier état, et abonnement à ses changements.
fn look(session: &mut Session) -> Result<View, Fault> {
    session.subscribe("VOICE_SETTINGS_UPDATE")?;
    session.subscribe("VOICE_CHANNEL_SELECT")?;
    let voice = session.call("GET_VOICE_SETTINGS", json!({}), QUICK)?;
    let channel = session.call("GET_SELECTED_VOICE_CHANNEL", json!({}), QUICK)?;
    Ok(View {
        link: Link::On(session.user.clone()),
        voice: Voice::read(&voice, Voice::default()),
        channel: channel["id"].as_str().map(str::to_owned),
    })
}
/// Réglages de voix à envoyer pour cet ordre, d'après l'état connu.
fn wanted(order: &Order, now: Voice) -> Option<Value> {
    Some(match *order {
        Order::Mute(to) => {
            let mute = to.unwrap_or(!now.silent());
            // Reparler casque coupé n'aurait aucun effet : il se rouvre, comme dans Discord.
            if !mute && now.deaf {
                json!({"mute": false, "deaf": false})
            } else {
                json!({"mute": mute})
            }
        }
        Order::Deafen(to) => json!({"deaf": to.unwrap_or(!now.deaf)}),
        Order::Volume { input, change } => {
            let (side, now, most) = if input {
                ("input", now.input, 100.0)
            } else {
                ("output", now.output, LOUDEST)
            };
            let goal = match change {
                Change::By(by) => now + by,
                Change::To(to) => to,
            };
            json!({side: {"volume": goal.clamp(0.0, most).round()}})
        }
        _ => return None,
    })
}
fn act(session: &mut Session, view: &mut View, order: &Order) -> Result<(), Fault> {
    if let Some(args) = wanted(order, view.voice) {
        let data = session.call("SET_VOICE_SETTINGS", args, QUICK)?;
        view.voice = Voice::read(&data, view.voice);
        return Ok(());
    }
    match order {
        Order::Text(id) => {
            session.call("SELECT_TEXT_CHANNEL", json!({"channel_id": id}), QUICK)?;
        }
        Order::Voice(id) if view.channel.as_ref() != Some(id) => {
            // `force` : on quitte le salon en cours sans autre question.
            let args = json!({"channel_id": id, "force": true});
            session.call("SELECT_VOICE_CHANNEL", args, Duration::from_secs(15))?;
            view.channel = Some(id.clone());
        }
        // Déjà dans ce salon, ou « raccrocher ».
        _ => {
            let args = json!({"channel_id": null});
            session.call("SELECT_VOICE_CHANNEL", args, QUICK)?;
            view.channel = None;
        }
    }
    Ok(())
}
fn hear(view: &mut View, name: &str, data: &Value) {
    match name {
        "VOICE_SETTINGS_UPDATE" => view.voice = Voice::read(data, view.voice),
        "VOICE_CHANNEL_SELECT" => {
            view.channel = data["channel_id"].as_str().map(str::to_owned);
        }
        _ => {}
    }
}
/// Liste réduite à ce que la page montre. Types : 0 texte, 2 vocal, 5 annonces, 13 conférence.
fn list(data: &Value, name: &str) -> Vec<Value> {
    let items = data[name].as_array().into_iter().flatten();
    items
        .filter_map(|item| {
            let kind = item["type"].as_i64();
            let useful = name == "guilds" || matches!(kind, Some(0 | 2 | 5 | 13));
            useful.then(|| {
                json!({"id": item["id"], "name": item["name"],
                    "voice": matches!(kind, Some(2 | 13))})
            })
        })
        .collect()
}

pub fn run(asks: Receiver<Ask>, tell: Sender<Tell>) {
    let mut account = None::<Account>;
    let mut session = None::<Session>;
    let mut view = View::default();
    let mut shown = View::default();
    let mut tried = None::<Instant>;
    let mut started = false;
    loop {
        let retry = matches!(view.link, Link::Waiting(_)) && account.is_some();
        let wait = if session.is_some() {
            LISTEN
        } else if retry {
            tried.map_or(Duration::ZERO, |at| RETRY.saturating_sub(at.elapsed()))
        } else {
            Duration::from_secs(3600)
        };
        // Demande explicite de connexion : la fenêtre d'accord peut s'ouvrir.
        let mut consent = false;
        let mut fault = None;
        match asks.recv_timeout(wait) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Ask::Start) => {
                if std::mem::replace(&mut started, true) {
                    continue;
                }
                match Account::load() {
                    Ok(Some(found)) => {
                        account = Some(found);
                        view.link = Link::Waiting(closed());
                    }
                    Ok(None) => {}
                    Err(why) => view.link = Link::Refused(why),
                }
            }
            Ok(Ask::Connect(new)) => {
                account = Some(*new);
                session = None;
                consent = true;
            }
            Ok(Ask::Forget) => {
                if let Err(why) = Account::forget() {
                    let _ = tell.send(Tell::Page(json!({"type": "message", "message": why})));
                    continue;
                }
                (account, session, view) = (None, None, View::default());
            }
            Ok(Ask::Do(context, order)) => {
                let done = match &mut session {
                    Some(session) => act(session, &mut view, &order),
                    None => Err(Fault::Gone),
                };
                let done = done.map_err(|why| {
                    let gone = why == Fault::Gone;
                    let text = why.text();
                    fault = gone.then(|| text.clone());
                    text
                });
                let _ = tell.send(Tell::Done(context, done));
            }
            Ok(Ask::Guilds) => {
                if let Some(session) = &mut session {
                    let found = session.call("GET_GUILDS", json!({}), QUICK);
                    let items = found.map(|data| list(&data, "guilds")).unwrap_or_default();
                    let _ = tell.send(Tell::Page(json!({"type": "guilds", "items": items})));
                }
            }
            Ok(Ask::Channels(guild)) => {
                if let Some(session) = &mut session {
                    let found = session.call("GET_CHANNELS", json!({"guild_id": guild}), QUICK);
                    let items = found
                        .map(|data| list(&data, "channels"))
                        .unwrap_or_default();
                    let _ = tell.send(Tell::Page(
                        json!({"type": "channels", "guild": guild, "items": items}),
                    ));
                }
            }
        }
        if let Some(open) = &mut session {
            match open.news() {
                Ok(news) => {
                    for (name, data) in news {
                        hear(&mut view, &name, &data);
                    }
                }
                Err(why) => fault = Some(why.text()),
            }
        }
        if let Some(why) = fault.filter(|_| session.is_some()) {
            session = None;
            tried = Some(Instant::now());
            view = View {
                link: Link::Waiting(why),
                ..View::default()
            };
        }
        let due =
            matches!(view.link, Link::Waiting(_)) && tried.is_none_or(|at| at.elapsed() >= RETRY);
        if session.is_none() && (consent || due) {
            if let Some(account) = &mut account {
                tried = Some(Instant::now());
                let before = account.access_token.clone();
                let done = join(account, consent, || {
                    let link = Link::Asking;
                    let _ = tell.send(Tell::View(View {
                        link,
                        ..View::default()
                    }));
                });
                shown.link = Link::Asking;
                if account.access_token != before {
                    if let Err(why) = account.save() {
                        let _ = tell.send(Tell::Page(json!({"type": "message", "message": why})));
                    }
                }
                match done {
                    Ok((open, now)) => {
                        session = Some(open);
                        view = now;
                    }
                    Err(Denied::Later(why)) => view.link = Link::Waiting(why),
                    Err(Denied::Refused(why)) => view.link = Link::Refused(why),
                }
            }
            // Un premier accord jamais abouti ne laisse rien derrière lui.
            let new = |account: &Account| account.access_token.is_empty();
            if consent && session.is_none() && account.as_ref().is_some_and(new) {
                account = None;
            }
        }
        if view != shown {
            shown = view.clone();
            if tell.send(Tell::View(view.clone())).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TALKING: Voice = Voice {
        mute: false,
        deaf: false,
        input: 80.0,
        output: 100.0,
    };
    #[test]
    fn a_toggle_follows_what_people_hear() {
        let toggle = Order::Mute(None);
        assert_eq!(wanted(&toggle, TALKING), Some(json!({"mute": true})));
        let muted = Voice {
            mute: true,
            ..TALKING
        };
        assert_eq!(wanted(&toggle, muted), Some(json!({"mute": false})));
        // Casque coupé : reparler rouvre les deux.
        let deaf = Voice {
            deaf: true,
            ..TALKING
        };
        let both = json!({"mute": false, "deaf": false});
        assert_eq!(wanted(&toggle, deaf), Some(both));
        let off = Order::Deafen(Some(false));
        assert_eq!(wanted(&off, deaf), Some(json!({"deaf": false})));
        assert_eq!(wanted(&Order::Leave, TALKING), None);
    }
    #[test]
    fn volumes_stay_within_discord_limits() {
        let volume = |input, change| wanted(&Order::Volume { input, change }, TALKING).unwrap();
        let louder = volume(true, Change::By(50.0));
        assert_eq!(louder["input"]["volume"], 100.0);
        let louder = volume(false, Change::By(50.0));
        assert_eq!(louder["output"]["volume"], 150.0);
        assert_eq!(volume(false, Change::To(-3.0))["output"]["volume"], 0.0);
    }
    #[test]
    fn news_change_only_what_they_tell() {
        let mut view = View {
            voice: TALKING,
            ..View::default()
        };
        hear(&mut view, "VOICE_SETTINGS_UPDATE", &json!({"mute": true}));
        assert!(view.voice.mute && view.voice.input == 80.0);
        hear(
            &mut view,
            "VOICE_CHANNEL_SELECT",
            &json!({"channel_id": "12"}),
        );
        assert_eq!(view.channel.as_deref(), Some("12"));
        hear(
            &mut view,
            "VOICE_CHANNEL_SELECT",
            &json!({"channel_id": null}),
        );
        assert_eq!(view.channel, None);
    }
    #[test]
    fn only_channels_a_key_can_open_are_listed() {
        let data = json!({"channels": [{"id": "1", "name": "général", "type": 0},
            {"id": "2", "name": "Vocal", "type": 2}, {"id": "3", "name": "Catégorie", "type": 4}]});
        let found = list(&data, "channels");
        assert_eq!(found.len(), 2);
        assert!(found[1]["voice"] == true && found[0]["voice"] == false);
    }
}
