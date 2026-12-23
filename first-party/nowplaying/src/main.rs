mod player;
use novydeck_sdk::{
    commands::Commands,
    face::{self, Motion, Tint},
    faces::{self, glyphs, tints},
    Client, Event, Plugin,
};
use player::{Command, Player, Song};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const PLAY: &str = "com.novydeck.nowplaying.play";
const NEXT: &str = "com.novydeck.nowplaying.next";
const PREVIOUS: &str = "com.novydeck.nowplaying.previous";
const CHANGE: Duration = Duration::from_millis(600);
const PRESS: Duration = Duration::from_millis(450);
/// L'égaliseur vit sans monopoliser le deck.
const BEAT: Duration = Duration::from_millis(125);
const TINT: Tint = tints::MEDIA;

struct NowPlaying {
    contexts: HashMap<String, String>,
    commands: Commands,
    player: Player,
    song: Option<Song>,
    before: Option<image::RgbaImage>,
    changed: Option<Instant>,
    pressed: Option<Instant>,
    started: Instant,
    drawn: Option<Instant>,
    dirty: bool,
}
impl NowPlaying {
    fn new(player: Player) -> Self {
        Self {
            contexts: HashMap::new(),
            commands: Commands::new(TINT),
            player,
            song: None,
            before: None,
            changed: None,
            pressed: None,
            started: Instant::now(),
            drawn: None,
            dirty: false,
        }
    }
    /// Nouvelle lecture du lecteur ; un nouveau morceau s'installe en fondu.
    fn update(&mut self, song: Option<Song>) {
        if let (Some(old), Some(new)) = (&self.song, &song) {
            if old.cover != new.cover {
                self.before = old.cover.clone();
                self.changed = Some(Instant::now());
            }
        }
        // Seule la position avance : une image par seconde suffit déjà.
        self.song = song;
        self.dirty = true;
    }
    fn draw(&self) -> face::Face {
        let ratio = |at: Option<Instant>, over: Duration| {
            at.map_or(1.0, |at| at.elapsed().as_secs_f32() / over.as_secs_f32())
        };
        let Some(song) = &self.song else {
            let glyph = face::Glyph::png(glyphs::PLAY);
            return face::command(TINT, &glyph, Motion::Pop, None);
        };
        let track = faces::Track {
            cover: song.cover.as_ref(),
            before: self
                .before
                .as_ref()
                .map(|old| (old, ratio(self.changed, CHANGE))),
            title: &song.title,
            artist: &song.artist,
            playing: song.playing,
            progress: song.progress(),
        };
        let t = self.started.elapsed().as_secs_f32();
        faces::track(&track, t, ratio(self.pressed, PRESS))
    }
}
impl Plugin for NowPlaying {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                match event.action.as_str() {
                    NEXT => self.commands.show(&ctx, glyphs::NEXT, Motion::Right),
                    PREVIOUS => self.commands.show(&ctx, glyphs::PREVIOUS, Motion::Left),
                    _ => {}
                }
                self.contexts.insert(ctx, event.action);
                self.dirty = true;
                self.player.watch(true);
            }
            "willDisappear" => {
                self.contexts.remove(&ctx);
                self.commands.hide(&ctx);
                self.player.watch(!self.contexts.is_empty());
            }
            "keyUp" => {
                let command = match self.contexts.get(&ctx).map(String::as_str) {
                    Some(PLAY) => Command::Toggle,
                    Some(NEXT) => Command::Next,
                    Some(PREVIOUS) => Command::Previous,
                    _ => return Ok(()),
                };
                if command == Command::Toggle && face::motion() {
                    self.pressed = Some(Instant::now());
                }
                if !self.player.send(ctx.clone(), command) {
                    sdk.alert(&ctx)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        while let Some((ctx, ok)) = self.player.answer() {
            if self.commands.contains(&ctx) {
                self.commands.result(&ctx, ok, sdk)?;
            } else if !ok {
                sdk.alert(&ctx)?;
            }
        }
        if let Some(song) = self.player.news() {
            self.update(song);
        }
        Ok(())
    }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let mut playing = self.commands.frame(sdk)?;
        let keys: Vec<_> = self
            .contexts
            .iter()
            .filter(|(_, action)| *action == PLAY)
            .map(|(ctx, _)| ctx.clone())
            .collect();
        if keys.is_empty() {
            return Ok(playing);
        }
        let motion = face::motion();
        if self.changed.is_some_and(|at| at.elapsed() >= CHANGE) || !motion {
            self.changed = None;
            self.before = None;
        }
        if self.pressed.is_some_and(|at| at.elapsed() >= PRESS) {
            self.pressed = None;
            self.dirty = true;
        }
        let moving = self.changed.is_some() || self.pressed.is_some();
        let lively = motion && self.song.as_ref().is_some_and(|song| song.playing);
        let beat = lively && self.drawn.is_none_or(|at| at.elapsed() >= BEAT);
        if moving || beat || std::mem::take(&mut self.dirty) {
            self.drawn = Some(Instant::now());
            let png = self.draw().png()?;
            for ctx in &keys {
                sdk.image(ctx, &png)?;
            }
        }
        playing |= moving || lively;
        Ok(playing)
    }
}
fn main() {
    if let Err(e) = novydeck_sdk::run(NowPlaying::new(Player::start())) {
        eprintln!("nowplaying: {e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn song(title: &str, shade: u8) -> Song {
        let cover = image::RgbaImage::from_pixel(144, 144, image::Rgba([shade, 0, 0, 255]));
        Song {
            title: title.into(),
            artist: "Artiste".into(),
            playing: true,
            cover: Some(cover),
            ..Song::default()
        }
    }
    #[test]
    fn a_new_cover_fades_in_and_the_same_one_does_not() {
        let mut now = NowPlaying::new(Player::idle());
        now.update(Some(song("Un", 10)));
        assert!(now.changed.is_none(), "rien à fondre au premier morceau");
        now.update(Some(song("Un", 10)));
        assert!(now.changed.is_none());
        now.update(Some(song("Deux", 200)));
        assert!(now.changed.is_some() && now.before.is_some());
        assert!(now.draw().png().unwrap().len() > 100);
        now.update(None);
        assert!(now.draw().png().unwrap().len() > 100);
    }
}
