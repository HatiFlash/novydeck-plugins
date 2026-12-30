//! Touche « Nouvelles vidéos » : combien depuis le dernier appui, et la chaîne à portée de doigt.
use crate::feed::{self, Feed, Reader, MOST};
use novydeck_sdk::{
    face::{self, Smooth},
    faces, tr, Client,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(5 * 60);

type Answer = (String, Result<Feed, String>);
struct Watch {
    next: Instant,
    asked: bool,
    state: Option<Result<Feed, String>>,
}
struct Key {
    settings: Value,
    path: Result<String, String>,
    /// Vidéos affichées dans la pastille, qui pousse et se retire.
    count: usize,
    badge: Smooth,
    dirty: bool,
}
impl Key {
    fn new(settings: &Value) -> Self {
        Self {
            settings: settings.clone(),
            path: feed::channel(settings["channel"].as_str().unwrap_or("")),
            count: 0,
            badge: Smooth::new(0.0),
            dirty: true,
        }
    }
    /// Reprend le compte. Rend les réglages à garder quand la chaîne vient d'être choisie.
    fn count(&mut self, feed: &Feed) -> Option<Value> {
        let seen = self.settings["seen"].as_str().map(str::to_owned);
        let first = seen.is_none().then(|| self.see(feed));
        let count = seen.map_or(0, |seen| feed.since(&seen));
        if count > 0 && count != self.count {
            self.count = count;
            self.badge = Smooth::new(0.0);
        }
        self.badge.set(if count > 0 { 1.0 } else { 0.0 });
        self.dirty = true;
        first
    }
    fn see(&mut self, feed: &Feed) -> Value {
        if !self.settings.is_object() {
            self.settings = json!({});
        }
        self.settings["seen"] = feed.newest().into();
        self.settings.clone()
    }
    fn face(&self, state: Option<&Result<Feed, String>>, motion: bool) -> face::Face {
        let off = |reason: &str| faces::videos_off(reason);
        match (&self.path, state) {
            (Err(reason), _) | (_, Some(Err(reason))) => off(reason),
            (_, None) => off("…"),
            (_, Some(Ok(feed))) => {
                let badge = if motion {
                    self.badge.now()
                } else {
                    self.badge.target()
                };
                let more = if self.count >= MOST { "+" } else { "" };
                faces::videos(&format!("{}{more}", self.count), &feed.name, badge)
            }
        }
    }
}

pub struct Videos {
    jobs: Sender<String>,
    done: Receiver<Answer>,
    keys: HashMap<String, Key>,
    watches: HashMap<String, Watch>,
}
fn work(jobs: Receiver<String>, done: Sender<Answer>) {
    let mut reader = Reader::new();
    for path in jobs {
        let state = match &mut reader {
            Ok(reader) => reader.read(&path),
            Err(e) => Err(e.clone()),
        };
        if done.send((path, state)).is_err() {
            return;
        }
    }
}
impl Videos {
    pub fn new() -> Self {
        let (jobs, todo) = mpsc::channel();
        let (tx, done) = mpsc::channel();
        thread::spawn(move || work(todo, tx));
        Self {
            jobs,
            done,
            keys: HashMap::new(),
            watches: HashMap::new(),
        }
    }
    pub fn has(&self, ctx: &str) -> bool {
        self.keys.contains_key(ctx)
    }
    pub fn set(&mut self, ctx: &str, settings: &Value, sdk: &mut Client) -> Result<(), String> {
        let path = feed::channel(settings["channel"].as_str().unwrap_or(""));
        match self.keys.get_mut(ctx) {
            Some(key) if key.path == path => key.settings = settings.clone(),
            _ => {
                self.keys.insert(ctx.to_owned(), Key::new(settings));
            }
        }
        self.follow();
        self.recount(ctx, sdk)?;
        self.tell(ctx, sdk)
    }
    pub fn remove(&mut self, ctx: &str) {
        self.keys.remove(ctx);
        self.follow();
    }
    /// Une seule lecture par chaîne, et seulement si une touche visible la montre.
    fn follow(&mut self) {
        let shown = |path: &str| self.keys.values().any(|k| k.path.as_deref() == Ok(path));
        self.watches.retain(|path, _| shown(path));
        for path in self.keys.values().filter_map(|k| k.path.as_ref().ok()) {
            self.watches.entry(path.clone()).or_insert_with(|| Watch {
                next: Instant::now(),
                asked: false,
                state: None,
            });
        }
    }
    fn state(&self, ctx: &str) -> Option<&Result<Feed, String>> {
        let path = self.keys.get(ctx)?.path.as_ref().ok()?;
        self.watches.get(path)?.state.as_ref()
    }
    fn recount(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        let feed = self.state(ctx).and_then(|state| state.clone().ok());
        let Some(key) = self.keys.get_mut(ctx) else {
            return Ok(());
        };
        key.dirty = true;
        match feed.and_then(|feed| key.count(&feed)) {
            Some(settings) => sdk.settings(ctx, settings),
            None => Ok(()),
        }
    }
    /// Dit à la fenêtre de réglages quelle chaîne a été trouvée.
    pub fn tell(&self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        let Some(key) = self.keys.get(ctx) else {
            return Ok(());
        };
        let (name, error) = match (&key.path, self.state(ctx)) {
            (Ok(_), Some(Ok(feed))) => (Some(feed.name.as_str()), None),
            (Err(e), _) | (_, Some(Err(e))) => (None, Some(e.as_str())),
            _ => (None, None),
        };
        sdk.inspector(ctx, json!({"type":"channel","name":name,"error":error}))
    }
    pub fn press(&mut self, ctx: &str, sdk: &mut Client) -> Result<(), String> {
        let feed = self.state(ctx).and_then(|state| state.clone().ok());
        let Some(key) = self.keys.get_mut(ctx) else {
            return Ok(());
        };
        let path = key.path.clone()?;
        let last = feed.as_ref().and_then(|feed| feed.videos.first());
        let url = match last.filter(|_| key.settings["open"] == "video") {
            Some(video) => format!("https://www.youtube.com/watch?v={}", video.id),
            None => format!("https://www.youtube.com/{path}/videos"),
        };
        sdk.send(json!({"event":"openUrl","payload":{"url":url}}))?;
        match &feed {
            Some(feed) => {
                let settings = key.see(feed);
                key.count(feed);
                sdk.settings(ctx, settings)
            }
            None => {
                if let Some(watch) = self.watches.get_mut(&path) {
                    watch.next = Instant::now();
                }
                Ok(())
            }
        }
    }
    pub fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Ok((path, state)) = self.done.try_recv() {
            let Some(watch) = self.watches.get_mut(&path) else {
                continue;
            };
            (watch.asked, watch.next) = (false, Instant::now() + EVERY);
            // Une panne passagère ne cache pas des vidéos déjà trouvées.
            if state.is_err() && matches!(watch.state, Some(Ok(_))) {
                continue;
            }
            if watch.state.as_ref() == Some(&state) {
                continue;
            }
            watch.state = Some(state);
            let shown: Vec<_> = self
                .keys
                .iter()
                .filter(|(_, key)| key.path.as_ref() == Ok(&path))
                .map(|(ctx, _)| ctx.clone())
                .collect();
            for ctx in shown {
                self.recount(&ctx, sdk)?;
                self.tell(&ctx, sdk)?;
            }
        }
        for (path, watch) in &mut self.watches {
            if !watch.asked && Instant::now() >= watch.next {
                watch.asked = true;
                self.jobs
                    .send(path.clone())
                    .map_err(|_| tr("Service arrêté", "Service stopped"))?;
            }
        }
        Ok(())
    }
    pub fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let motion = face::motion();
        let mut playing = false;
        for (ctx, key) in &mut self.keys {
            let moving = motion && key.badge.moving();
            playing |= moving;
            if !moving && !key.dirty {
                continue;
            }
            // Une dernière image, au repos, suit toujours l'animation.
            key.dirty = moving;
            let state = key
                .path
                .as_ref()
                .ok()
                .and_then(|path| self.watches.get(path));
            let face = key.face(state.and_then(|watch| watch.state.as_ref()), motion);
            sdk.image(ctx, &face.png()?)?;
        }
        Ok(playing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::Video;
    fn feed(days: &[&str]) -> Feed {
        let video = |day: &&str| Video {
            id: "aaaaaaaaaaa".into(),
            date: format!("2026-12-{day}T10:00:00+00:00"),
        };
        Feed {
            channel: "UC".into(),
            name: "Essai".into(),
            videos: days.iter().map(video).collect(),
        }
    }
    #[test]
    fn a_new_key_starts_at_zero_then_counts_until_the_press() {
        let mut key = Key::new(&json!({"channel":"@essai","open":"video"}));
        let kept = key
            .count(&feed(&["02", "01"]))
            .expect("le repère est gardé");
        assert_eq!(kept["open"], "video", "les autres réglages restent");
        assert_eq!(key.badge.target(), 0.0);
        assert!(key.count(&feed(&["04", "03", "02", "01"])).is_none());
        assert_eq!((key.count, key.badge.target()), (2, 1.0));
        let now = feed(&["04", "03", "02", "01"]);
        key.see(&now);
        key.count(&now);
        assert_eq!(key.badge.target(), 0.0, "la pastille se retire");
    }
    #[test]
    fn keys_on_the_same_channel_share_one_reading() {
        let mut videos = Videos::new();
        for (ctx, channel) in [("a", "@essai"), ("b", "youtube.com/@essai"), ("c", "")] {
            let settings = json!({ "channel": channel });
            videos.keys.insert(ctx.into(), Key::new(&settings));
        }
        videos.follow();
        assert_eq!(videos.watches.keys().collect::<Vec<_>>(), ["@essai"]);
        videos.remove("a");
        videos.remove("b");
        assert!(videos.watches.is_empty());
    }
}
