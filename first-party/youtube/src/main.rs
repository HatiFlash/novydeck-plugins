//! Touches YouTube : spectateurs du direct, messages dans son chat, nouvelles vidéos d'une chaîne.
mod api;
mod feed;
mod google;
mod videos;

use api::{Api, Live};
use google::Login;
use novydeck_sdk::{
    face::{self, Smooth},
    faces::{self, Voice},
    tr, Client, Event, Plugin,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const VIEWERS: &str = "com.novydeck.youtube.viewers";
const CHAT: &str = "com.novydeck.youtube.chat";
const VIDEOS: &str = "com.novydeck.youtube.videos";
/// Une lecture toutes les 15 s : 5 760 unités pour un jour entier sur les 10 000 offertes.
const LIVE_EVERY: Duration = Duration::from_secs(15);
/// Sans direct, il suffit de regarder de temps en temps si l'un commence.
const IDLE_EVERY: Duration = Duration::from_secs(60);
const PULSE: Duration = Duration::from_millis(800);
/// La bulle donne le résultat, puis revient.
const ANSWER: Duration = Duration::from_millis(1300);
/// Mesures gardées pour la courbe : dix minutes.
const HISTORY: usize = 40;

enum Job {
    Look(String),
    Say {
        ctx: String,
        video: String,
        text: String,
    },
    Forget,
}
enum Done {
    Looked(String, Result<Option<Live>, String>),
    Said(String, Result<(), String>),
    Connected(String, u64, Result<google::Secret, String>),
}
/// Une seule demande à la fois : l'ordre des messages est celui des appuis.
fn work(jobs: Receiver<Job>, done: Sender<Done>) {
    let mut api = Api::new();
    for job in jobs {
        let answer = match (&mut api, job) {
            (Ok(api), Job::Look(video)) => Done::Looked(video.clone(), api.look(&video)),
            (Ok(api), Job::Say { ctx, video, text }) => Done::Said(ctx, api.say(&video, &text)),
            (Ok(api), Job::Forget) => {
                api.forget();
                continue;
            }
            (Err(e), Job::Look(video)) => Done::Looked(video, Err(e.clone())),
            (Err(e), Job::Say { ctx, .. }) => Done::Said(ctx, Err(e.clone())),
            (Err(_), Job::Forget) => continue,
        };
        if done.send(answer).is_err() {
            return;
        }
    }
}

/// Ce que l'on sait d'un direct, partagé par toutes les touches qui le montrent.
struct Watch {
    next: Instant,
    asked: bool,
    state: Result<Option<Live>, String>,
    known: bool,
    count: Smooth,
    history: Vec<f32>,
    pulse: Option<Instant>,
    dirty: bool,
}
impl Watch {
    fn new() -> Self {
        Self {
            next: Instant::now(),
            asked: false,
            state: Ok(None),
            known: false,
            count: Smooth::new(0.0),
            history: Vec::new(),
            pulse: None,
            dirty: true,
        }
    }
    fn update(&mut self, state: Result<Option<Live>, String>) {
        let was_live = matches!(self.state, Ok(Some(_)));
        let viewers = match &state {
            Ok(Some(live)) => live.viewers,
            _ => None,
        };
        if let Some(n) = viewers {
            let n = n as f32;
            if !was_live || self.history.is_empty() {
                self.count = Smooth::new(n);
                self.pulse = Some(Instant::now());
            } else if self.count.target() != n {
                self.count.set(n);
                self.pulse = Some(Instant::now());
            }
            self.history.push(n);
            let extra = self.history.len().saturating_sub(HISTORY);
            self.history.drain(..extra);
            self.dirty = true;
        } else if matches!(state, Ok(None)) {
            self.history.clear();
        }
        self.dirty |= state != self.state || !self.known;
        self.known = true;
        self.asked = false;
        let live = matches!(state, Ok(Some(_)));
        self.next = Instant::now() + if live { LIVE_EVERY } else { IDLE_EVERY };
        self.state = state;
    }
    fn moving(&self) -> bool {
        self.count.moving() || self.pulse.is_some_and(|at| at.elapsed() < PULSE)
    }
    fn face(&self, motion: bool) -> face::Face {
        match &self.state {
            Ok(Some(live)) => {
                let count = if motion {
                    self.count.now()
                } else {
                    self.count.target()
                };
                let count = live.viewers.map(|_| compact(count.round() as u64));
                let pulse = self
                    .pulse
                    .filter(|_| motion)
                    .map_or(1.0, |at| at.elapsed().as_secs_f32() / PULSE.as_secs_f32());
                faces::viewers(count.as_deref(), &self.history, pulse)
            }
            Ok(None) if !self.known => faces::viewers_off("…"),
            Ok(None) => faces::viewers_off(tr("Pas de direct", "Not live")),
            Err(reason) => faces::viewers_off(reason),
        }
    }
}
/// 987, 9 870, 12,3 k, 1,2 M : toujours lisible sur une touche.
fn compact(n: u64) -> String {
    let short = |n: u64, unit: u64, letter: &str| {
        // Jamais arrondi vers le haut : 999 999 ne devient pas un million.
        let (whole, tenth) = (n / unit, n % unit / (unit / 10));
        if whole >= 100 {
            format!("{whole} {letter}")
        } else {
            format!("{whole}{}{tenth} {letter}", tr(",", "."))
        }
    };
    match n {
        0..=999 => n.to_string(),
        1_000..=9_999 => format!("{}{}{:03}", n / 1000, tr(" ", ","), n % 1000),
        10_000..=999_999 => short(n, 1_000, "k"),
        _ => short(n, 1_000_000, "M"),
    }
}

/// Une touche « Envoyer dans le chat ».
struct Bubble {
    sending: Option<Instant>,
    answered: Option<(Instant, bool)>,
    note: String,
    dirty: bool,
}
impl Bubble {
    fn rest() -> Self {
        Self {
            sending: None,
            answered: None,
            note: String::new(),
            dirty: true,
        }
    }
    fn voice(&self) -> Voice {
        match (self.sending, self.answered) {
            (Some(at), _) => Voice::Sending(at.elapsed().as_secs_f32()),
            (_, Some((at, ok))) => {
                Voice::Done(at.elapsed().as_secs_f32() / ANSWER.as_secs_f32(), ok)
            }
            _ => Voice::Rest,
        }
    }
}

struct Key {
    settings: Value,
    /// Vidéo choisie, vide pour le direct du compte.
    video: Result<String, String>,
    /// `None` : une touche « Spectateurs ».
    bubble: Option<Bubble>,
    dirty: bool,
}
impl Key {
    fn new(chat: bool, settings: &Value) -> Self {
        Self {
            settings: settings.clone(),
            video: api::video_id(settings["video"].as_str().unwrap_or("")),
            bubble: chat.then(Bubble::rest),
            dirty: true,
        }
    }
    fn message(&self) -> &str {
        self.settings["message"].as_str().unwrap_or("").trim()
    }
}

struct YouTube {
    jobs: Sender<Job>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    keys: HashMap<String, Key>,
    watches: HashMap<String, Watch>,
    videos: videos::Videos,
    connected: bool,
    pending: bool,
    /// Change à chaque connexion ou déconnexion : une ancienne demande d'accès s'arrête.
    generation: Arc<AtomicU64>,
}
impl YouTube {
    fn new(connected: bool) -> (Self, Receiver<Job>) {
        let (jobs, todo) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let plugin = Self {
            jobs,
            tx,
            rx,
            keys: HashMap::new(),
            watches: HashMap::new(),
            videos: videos::Videos::new(),
            connected,
            pending: false,
            generation: Arc::default(),
        };
        (plugin, todo)
    }
    fn ask(&self, job: Job) -> Result<(), String> {
        self.jobs
            .send(job)
            .map_err(|_| tr("Service arrêté", "Service stopped").into())
    }
    /// Seuls les directs montrés par une touche visible sont suivis.
    fn follow(&mut self) {
        let shown: HashSet<String> = self
            .keys
            .values()
            .filter(|key| key.bubble.is_none())
            .filter_map(|key| key.video.clone().ok())
            .collect();
        self.watches.retain(|video, _| shown.contains(video));
        for video in shown {
            self.watches.entry(video).or_insert_with(Watch::new);
        }
    }
    fn status(&self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        sdk.inspector(
            ctx,
            json!({"type":"status","connected":self.connected,"pending":self.pending}),
        )
    }
    fn account_changed(&mut self, connected: bool) -> Result<(), String> {
        self.connected = connected;
        self.pending = false;
        self.watches.clear();
        self.follow();
        for key in self.keys.values_mut() {
            key.dirty = true;
            if let Some(bubble) = &mut key.bubble {
                bubble.note.clear();
                bubble.dirty = true;
            }
        }
        self.ask(Job::Forget)
    }
    fn press(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        let Some(key) = self.keys.get_mut(ctx) else {
            return Ok(());
        };
        let text = key.message().to_owned();
        let ready = match &key.video {
            Err(e) => Err(e.clone()),
            Ok(_) if !self.connected => Err(tr("Non connecté", "Not connected").to_owned()),
            Ok(video) => Ok(video.clone()),
        };
        let Some(bubble) = &mut key.bubble else {
            let video = ready?;
            if let Some(watch) = self.watches.get_mut(&video) {
                watch.next = Instant::now();
                if let Ok(Some(live)) = &watch.state {
                    let url = format!("https://www.youtube.com/watch?v={}", live.id);
                    sdk.send(json!({"event":"openUrl","payload":{"url":url}}))?;
                }
            }
            return Ok(());
        };
        // Un appui répété pendant l'envoi n'écrit pas deux fois le message.
        if bubble.sending.is_some() {
            return Ok(());
        }
        let ready = ready.and_then(|video| match text.chars().count() {
            0 => Err(tr("Message à écrire", "Write a message").to_owned()),
            n if n > api::LONGEST => Err(tr("Message trop long", "Message too long").to_owned()),
            _ => Ok(video),
        });
        match ready {
            Ok(video) => {
                *bubble = Bubble {
                    sending: Some(Instant::now()),
                    ..Bubble::rest()
                };
                self.ask(Job::Say {
                    ctx: ctx.to_owned(),
                    video,
                    text,
                })
            }
            Err(e) => self.answer(ctx, Err(e), sdk),
        }
    }
    /// Fin d'un envoi : la touche montre le résultat et, en cas d'échec, sa raison.
    fn answer(
        &mut self,
        ctx: &str,
        result: Result<(), String>,
        sdk: &mut Client,
    ) -> Result<(), String> {
        let ok = result.is_ok();
        if let Some(bubble) = self.keys.get_mut(ctx).and_then(|key| key.bubble.as_mut()) {
            *bubble = Bubble {
                answered: sdk.own_effects().then(|| (Instant::now(), ok)),
                note: result.err().unwrap_or_default(),
                ..Bubble::rest()
            };
            sdk.result(ctx, ok)?;
        }
        Ok(())
    }
    fn connect(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        let secret = google::load()?.ok_or(tr(
            "Choisissez d'abord le fichier JSON de Google.",
            "Choose the Google JSON file first.",
        ))?;
        let login = Login::new(secret)?;
        let mine = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let (generation, tx) = (self.generation.clone(), self.tx.clone());
        let (ctx, link) = (ctx.to_owned(), login.link.clone());
        self.pending = true;
        thread::spawn(move || {
            let result = login.wait(|| generation.load(Ordering::Relaxed) != mine);
            let _ = tx.send(Done::Connected(ctx, mine, result));
        });
        sdk.send(json!({"event":"openUrl","payload":{"url":link}}))
    }
    fn inspector(&mut self, ctx: &str, payload: &Value, sdk: &mut Client) -> Result<(), String> {
        match payload["type"].as_str().unwrap_or("") {
            "import" => {
                google::parse_client(payload["json"].as_str().unwrap_or(""))
                    .and_then(|secret| google::save(&secret))?;
                self.generation.fetch_add(1, Ordering::Relaxed);
                self.account_changed(false)?;
                let text = tr(
                    "Fichier enregistré. Cliquez sur Se connecter.",
                    "File saved. Click Sign in.",
                );
                sdk.inspector(ctx, json!({"type":"message","message":text}))?;
            }
            "connect" => self.connect(ctx, sdk)?,
            "disconnect" => {
                google::forget()?;
                self.generation.fetch_add(1, Ordering::Relaxed);
                self.account_changed(false)?;
            }
            "status" => {}
            _ => return Ok(()),
        }
        self.status(ctx, sdk)
    }
}
impl Plugin for YouTube {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let ctx = event.context.as_str();
        match event.name.as_str() {
            "willAppear" if event.action == VIEWERS || event.action == CHAT => {
                let key = Key::new(event.action == CHAT, event.settings());
                self.keys.insert(ctx.to_owned(), key);
                self.follow();
                sdk.title(ctx, "")?;
            }
            "willAppear" if event.action == VIDEOS => {
                self.videos.set(ctx, event.settings(), sdk)?;
                sdk.title(ctx, "")?;
            }
            "willDisappear" => {
                self.videos.remove(ctx);
                self.keys.remove(ctx);
                self.follow();
            }
            "didReceiveSettings" if self.videos.has(ctx) => {
                self.videos.set(ctx, event.settings(), sdk)?;
            }
            "propertyInspectorDidAppear" | "sendToPlugin" if self.videos.has(ctx) => {
                self.videos.tell(ctx, sdk)?;
            }
            "keyDown" if self.videos.has(ctx) => {
                if self.videos.press(ctx, sdk).is_err() {
                    sdk.alert(ctx)?;
                }
            }
            "didReceiveSettings" => {
                if let Some(key) = self.keys.get_mut(ctx) {
                    *key = Key::new(key.bubble.is_some(), event.settings());
                    self.follow();
                }
            }
            "propertyInspectorDidAppear" => self.status(ctx, sdk)?,
            "keyDown" => {
                if self.press(ctx, sdk).is_err() {
                    sdk.alert(ctx)?;
                }
            }
            "sendToPlugin" => {
                if let Err(message) = self.inspector(ctx, &event.payload, sdk) {
                    sdk.inspector(ctx, json!({"type":"message","message":message}))?;
                    self.status(ctx, sdk)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        self.videos.tick(sdk)?;
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Looked(video, state) => {
                    if let Some(watch) = self.watches.get_mut(&video) {
                        watch.update(state);
                    }
                }
                Done::Said(ctx, result) => self.answer(&ctx, result, sdk)?,
                Done::Connected(ctx, generation, result) => {
                    if generation != self.generation.load(Ordering::Relaxed) {
                        continue;
                    }
                    self.pending = false;
                    let text = match result.and_then(|secret| google::save(&secret)) {
                        Ok(()) => {
                            self.account_changed(true)?;
                            tr("Compte connecté.", "Account connected.").to_owned()
                        }
                        Err(e) => e,
                    };
                    sdk.inspector(&ctx, json!({"type":"message","message":text}))?;
                    self.status(&ctx, sdk)?;
                }
            }
        }
        if self.connected {
            let now = Instant::now();
            for (video, watch) in &mut self.watches {
                if !watch.asked && now >= watch.next {
                    watch.asked = true;
                    let _ = self.jobs.send(Job::Look(video.clone()));
                }
            }
        }
        Ok(())
    }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let motion = face::motion();
        let mut playing = self.videos.frame(sdk)?;
        for (ctx, key) in &mut self.keys {
            let fresh = std::mem::take(&mut key.dirty);
            if let Some(bubble) = &mut key.bubble {
                if bubble
                    .answered
                    .is_some_and(|(at, _)| at.elapsed() >= ANSWER)
                {
                    bubble.answered = None;
                    bubble.dirty = true;
                }
                let moving = motion && (bubble.sending.is_some() || bubble.answered.is_some());
                playing |= moving;
                if moving || std::mem::take(&mut bubble.dirty) {
                    let message = key.settings["message"].as_str().unwrap_or("").trim();
                    let text = if !bubble.note.is_empty() {
                        &bubble.note
                    } else if message.is_empty() {
                        tr("À régler", "Set up")
                    } else {
                        message
                    };
                    sdk.image(ctx, &faces::chat(text, bubble.voice()).png()?)?;
                }
                continue;
            }
            let watch = key.video.as_ref().map(|video| self.watches.get(video));
            let face = match watch {
                Err(e) if fresh => faces::viewers_off(e),
                Ok(_) if !self.connected => {
                    if !fresh {
                        continue;
                    }
                    faces::viewers_off(tr("Compte à connecter", "Sign in"))
                }
                Ok(Some(watch)) => {
                    let moving = motion && watch.moving();
                    playing |= moving;
                    if !(moving || fresh || watch.dirty) {
                        continue;
                    }
                    watch.face(motion)
                }
                _ => continue,
            };
            sdk.image(ctx, &face.png()?)?;
        }
        // La dernière image d'une animation doit être l'image au repos.
        for watch in self.watches.values_mut() {
            let moving = motion && watch.moving();
            watch.dirty = moving;
            if !moving {
                watch.pulse = None;
            }
        }
        Ok(playing)
    }
}

fn main() {
    let connected = google::load()
        .ok()
        .flatten()
        .is_some_and(|secret| secret.connected());
    let (plugin, todo) = YouTube::new(connected);
    let done = plugin.tx.clone();
    thread::spawn(move || work(todo, done));
    if let Err(e) = novydeck_sdk::run(plugin) {
        eprintln!("youtube: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn live(viewers: Option<u64>) -> Result<Option<Live>, String> {
        Ok(Some(Live::sample("abcdefghijk", viewers)))
    }
    #[test]
    fn counts_fit_the_key() {
        let space = tr(" ", ",");
        let comma = tr(",", ".");
        assert_eq!(compact(0), "0");
        assert_eq!(compact(999), "999");
        assert_eq!(compact(1_204), format!("1{space}204"));
        assert_eq!(compact(12_345), format!("12{comma}3 k"));
        assert_eq!(compact(999_999), "999 k");
        assert_eq!(compact(1_250_000), format!("1{comma}2 M"));
    }
    #[test]
    fn a_day_of_live_stays_within_the_free_quota() {
        let looks = 86_400 / LIVE_EVERY.as_secs();
        assert!(
            looks + 100 * 20 < 10_000,
            "{looks} lectures et 100 messages"
        );
        // Sans direct, chaque passage ne coûte qu'une recherche.
        assert!(86_400 / IDLE_EVERY.as_secs() < 2_000);
    }
    #[test]
    fn a_steady_count_does_not_move_the_key() {
        let mut watch = Watch::new();
        watch.update(live(Some(12)));
        assert!(watch.moving(), "le premier nombre arrive avec un éclat");
        watch.pulse = None;
        watch.update(live(Some(12)));
        assert!(!watch.moving());
        watch.update(live(Some(15)));
        assert!(watch.moving());
        assert_eq!(watch.history, [12.0, 12.0, 15.0]);
    }
    #[test]
    fn an_ended_live_clears_its_curve_and_slows_down() {
        let mut watch = Watch::new();
        watch.update(live(Some(12)));
        assert!(watch.next <= Instant::now() + LIVE_EVERY);
        watch.update(Ok(None));
        assert!(watch.history.is_empty());
        assert!(watch.next > Instant::now() + LIVE_EVERY);
    }
    #[test]
    fn keys_showing_the_same_live_share_one_reading() {
        let (mut plugin, _todo) = YouTube::new(true);
        let mut add = |ctx: &str, chat: bool, video: &str| {
            plugin
                .keys
                .insert(ctx.into(), Key::new(chat, &json!({"video":video})));
        };
        add("a", false, "");
        add("b", false, "");
        add("c", true, "https://youtu.be/dQw4w9WgXcQ");
        add("d", false, "pas une vidéo");
        plugin.follow();
        assert_eq!(plugin.watches.keys().collect::<Vec<_>>(), [""]);
        plugin.keys.clear();
        plugin.follow();
        assert!(
            plugin.watches.is_empty(),
            "rien n'est lu sans touche visible"
        );
    }
}
