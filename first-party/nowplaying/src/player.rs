//! Le lecteur de musique, suivi sur son propre fil : ses réponses peuvent tarder sans figer les
//! touches.
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{DataReader, IInputStream},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Next,
    Previous,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub cover: Option<image::RgbaImage>,
    /// Position et durée en secondes, relevées à cet instant.
    pub timeline: Option<(f32, f32, Instant)>,
}
impl Song {
    pub fn progress(&self) -> Option<f32> {
        let (at, length, since) = self.timeline?;
        let passed = if self.playing {
            since.elapsed().as_secs_f32()
        } else {
            0.0
        };
        (length > 1.0).then(|| ((at + passed) / length).clamp(0.0, 1.0))
    }
}
enum Ask {
    Watch(bool),
    Do(String, Command),
}
enum Tell {
    Song(Option<Song>),
    Done(String, bool),
}
pub struct Player {
    ask: Sender<Ask>,
    tell: Receiver<Tell>,
    song: Option<Option<Song>>,
    done: Vec<(String, bool)>,
}
impl Player {
    pub fn start() -> Self {
        let (ask, asked) = mpsc::channel();
        let (told, tell) = mpsc::channel();
        thread::spawn(move || follow(&asked, &told));
        Self {
            ask,
            tell,
            song: None,
            done: Vec::new(),
        }
    }
    #[cfg(test)]
    pub fn idle() -> Self {
        Self {
            ask: mpsc::channel().0,
            tell: mpsc::channel().1,
            song: None,
            done: Vec::new(),
        }
    }
    /// Rien n'est lu tant qu'aucune touche n'est visible.
    pub fn watch(&self, on: bool) {
        let _ = self.ask.send(Ask::Watch(on));
    }
    pub fn send(&self, context: String, command: Command) -> bool {
        self.ask.send(Ask::Do(context, command)).is_ok()
    }
    fn sort(&mut self) {
        while let Ok(tell) = self.tell.try_recv() {
            match tell {
                Tell::Song(song) => self.song = Some(song),
                Tell::Done(context, ok) => self.done.push((context, ok)),
            }
        }
    }
    pub fn answer(&mut self) -> Option<(String, bool)> {
        self.sort();
        (!self.done.is_empty()).then(|| self.done.remove(0))
    }
    pub fn news(&mut self) -> Option<Option<Song>> {
        self.sort();
        self.song.take()
    }
}

const POLL: Duration = Duration::from_secs(1);
/// Certains lecteurs donnent la pochette un peu après le titre.
const COVER_TRIES: u32 = 5;
fn follow(asked: &Receiver<Ask>, told: &Sender<Tell>) {
    let mut watching = false;
    let mut last: Option<Song> = None;
    let mut told_once = false;
    let mut tries = 0;
    let mut wait = POLL;
    loop {
        let ask = if watching {
            match asked.recv_timeout(wait) {
                Ok(ask) => Some(ask),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match asked.recv() {
                Ok(ask) => Some(ask),
                Err(_) => return,
            }
        };
        wait = POLL;
        match ask {
            Some(Ask::Watch(on)) => {
                watching = on;
                told_once = false;
                if !on {
                    continue;
                }
            }
            Some(Ask::Do(context, command)) => {
                let ok = active().and_then(|s| order(&s, command)) == Some(true);
                if told.send(Tell::Done(context, ok)).is_err() {
                    return;
                }
                // Le lecteur met un instant à changer de morceau.
                wait = Duration::from_millis(250);
                continue;
            }
            None => {}
        }
        let mut song = active().and_then(|session| read(&session).map(|song| (session, song)));
        if let Some((session, song)) = &mut song {
            let same = last
                .as_ref()
                .is_some_and(|old| old.title == song.title && old.artist == song.artist);
            tries = if same { tries } else { 0 };
            // La pochette n'est relue qu'au changement de morceau, quelques fois au plus.
            let old = last
                .as_ref()
                .filter(|_| same)
                .and_then(|old| old.cover.clone());
            song.cover = if tries < COVER_TRIES {
                tries += 1;
                thumbnail(session).or(old)
            } else {
                old
            };
        }
        let song = song.map(|(_, song)| song);
        if !told_once || differs(&last, &song) {
            told_once = true;
            if told.send(Tell::Song(song.clone())).is_err() {
                return;
            }
        }
        last = song;
    }
}
/// Le temps qui passe n'est pas une nouvelle, sauf quand la barre doit avancer.
fn differs(old: &Option<Song>, new: &Option<Song>) -> bool {
    match (old, new) {
        (None, None) => false,
        (Some(old), Some(new)) => {
            let still = |song: &Song| Song {
                timeline: None,
                ..song.clone()
            };
            let at = |song: &Song| song.progress().map(|p| (p * 144.0) as i32);
            at(old) != at(new)
                || old.timeline.map(|t| t.0) != new.timeline.map(|t| t.0)
                || still(old) != still(new)
        }
        _ => true,
    }
}
fn active() -> Option<Session> {
    Manager::RequestAsync()
        .ok()?
        .get()
        .ok()?
        .GetCurrentSession()
        .ok()
}
fn order(session: &Session, command: Command) -> Option<bool> {
    match command {
        Command::Toggle => session.TryTogglePlayPauseAsync(),
        Command::Next => session.TrySkipNextAsync(),
        Command::Previous => session.TrySkipPreviousAsync(),
    }
    .ok()?
    .get()
    .ok()
}
/// Un lecteur ouvert sans morceau n'a rien à montrer.
fn read(session: &Session) -> Option<Song> {
    let media = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = media.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = media.Artist().map(|s| s.to_string()).unwrap_or_default();
    if title.trim().is_empty() && artist.trim().is_empty() {
        return None;
    }
    let playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .is_ok_and(|status| status == Status::Playing);
    let timeline = session.GetTimelineProperties().ok().and_then(|line| {
        let seconds = |ticks: i64| ticks as f32 / 10_000_000.0;
        let start = line.StartTime().ok()?.Duration;
        let length = seconds(line.EndTime().ok()?.Duration - start);
        let at = seconds(line.Position().ok()?.Duration - start);
        let read = line.LastUpdatedTime().ok()?.UniversalTime;
        // Temps écoulé depuis que le lecteur a donné sa position.
        let age = if playing { age(read) } else { 0.0 };
        Some((at + age, length, Instant::now()))
    });
    Some(Song {
        title,
        artist,
        playing,
        cover: None,
        timeline,
    })
}
/// Secondes depuis une date Windows (dixièmes de microseconde depuis 1601).
fn age(universal: i64) -> f32 {
    const EPOCH: i64 = 116_444_736_000_000_000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| (d.as_nanos() / 100) as i64);
    let passed = (now + EPOCH - universal) as f32 / 10_000_000.0;
    // Une date absente ou future ne doit pas envoyer la barre au bout.
    if (0.0..86_400.0).contains(&passed) {
        passed
    } else {
        0.0
    }
}
fn thumbnail(session: &Session) -> Option<image::RgbaImage> {
    let media = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let stream = media.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 5_000_000 {
        return None;
    }
    let input: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    cover(&bytes)
}
fn cover(bytes: &[u8]) -> Option<image::RgbaImage> {
    let filter = image::imageops::FilterType::Triangle;
    let image = image::load_from_memory(bytes).ok()?;
    Some(image.resize_to_fill(144, 144, filter).into_rgba8())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn covers_are_cropped_to_the_key() {
        assert!(cover(&[]).is_none());
        let png = novydeck_sdk::render(&["No player"], None).unwrap();
        assert_eq!(cover(&png).unwrap().dimensions(), (144, 144));
    }
    #[test]
    fn progress_needs_a_length_and_stays_inside() {
        let mut song = Song {
            timeline: Some((30.0, 60.0, Instant::now())),
            ..Song::default()
        };
        assert!((song.progress().unwrap() - 0.5).abs() < 0.01);
        song.timeline = Some((90.0, 60.0, Instant::now()));
        assert_eq!(song.progress(), Some(1.0));
        song.timeline = Some((5.0, 0.0, Instant::now()));
        assert_eq!(song.progress(), None);
        assert_eq!(age(0), 0.0);
    }
    #[test]
    fn an_unchanged_song_is_not_news() {
        let song = Some(Song {
            title: "Un".into(),
            ..Song::default()
        });
        assert!(!differs(&song, &song.clone()) && differs(&song, &None) && !differs(&None, &None));
        let paused = Some(Song {
            title: "Un".into(),
            playing: true,
            ..Song::default()
        });
        assert!(differs(&song, &paused));
    }
}
