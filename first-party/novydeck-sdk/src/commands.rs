//! Touches de commande : une icône au repos, une animation à chaque appui.
use crate::{
    face::{
        command, command_icon, ease_in_out, Face, Glyph, Motion, Press, Tint, PRESS, SIDE, WHITE,
    },
    icon::{Icon, Play},
    Client,
};
use std::{collections::HashMap, time::Instant};

enum Sign {
    /// Image qui bouge d'un bloc.
    Glyph(Glyph, Motion),
    /// Icône dont chaque trait bouge, rejouée de temps en temps.
    Icon(&'static Icon, Play),
}
struct Art {
    sign: Sign,
    press: Option<Press>,
    /// Début de l'attente d'une réponse lente (réseau, programme).
    waiting: Option<Instant>,
    dirty: bool,
}
impl Sign {
    fn face(&self, tint: Tint, press: Option<(f32, Option<bool>)>) -> Face {
        match self {
            Self::Glyph(glyph, motion) => command(tint, glyph, *motion, press),
            Self::Icon(icon, play) => command_icon(tint, icon, play.now(), press),
        }
    }
    fn busy(&self, tint: Tint, seconds: f32) -> Face {
        match self {
            Self::Glyph(glyph, _) => busy(tint, glyph, seconds),
            Self::Icon(icon, _) => {
                let (mut face, at) = waiting(tint, seconds);
                face.icon(icon, at, WHITE, 1.0);
                face
            }
        }
    }
}
/// Icônes qui s'animent d'elles-mêmes en même temps. Toutes ensemble, elles dépasseraient les
/// messages que NovyDeck accepte d'un plugin (50 par seconde), et il en jetterait.
const LIVELY: usize = 2;
/// Dessine et anime les touches de commande d'un plugin.
pub struct Commands {
    tint: Tint,
    arts: HashMap<String, Art>,
}
impl Commands {
    pub fn new(tint: Tint) -> Self {
        Self {
            tint,
            arts: HashMap::new(),
        }
    }
    /// Montre cette icône ; une animation en cours n'est pas coupée.
    pub fn show(&mut self, context: &str, glyph: &[u8], motion: Motion) {
        self.place(context, Sign::Glyph(Glyph::png(glyph), motion));
    }
    /// Même chose pour une icône animée trait par trait ; la même icône garde son animation.
    pub fn show_icon(&mut self, context: &str, icon: &'static Icon) {
        let same = self
            .arts
            .get(context)
            .is_some_and(|art| matches!(art.sign, Sign::Icon(old, _) if std::ptr::eq(old, icon)));
        if !same {
            let play = if self.moving() < LIVELY {
                Play::start()
            } else {
                Play::rested()
            };
            self.place(context, Sign::Icon(icon, play));
        }
    }
    fn moving(&self) -> usize {
        let moving = |art: &&Art| matches!(art.sign, Sign::Icon(_, play) if play.moving());
        self.arts.values().filter(moving).count()
    }
    fn place(&mut self, context: &str, sign: Sign) {
        let old = self.arts.remove(context);
        let (press, waiting) = old.map_or((None, None), |a| (a.press, a.waiting));
        self.arts.insert(
            context.to_owned(),
            Art {
                sign,
                press,
                waiting,
                dirty: true,
            },
        );
    }
    pub fn hide(&mut self, context: &str) {
        self.arts.remove(context);
    }
    pub fn contains(&self, context: &str) -> bool {
        self.arts.contains_key(context)
    }
    /// La commande est partie, sa réponse arrivera plus tard.
    pub fn wait(&mut self, context: &str, sdk: &Client) {
        if let Some(art) = self.arts.get_mut(context).filter(|_| sdk.own_effects()) {
            art.press = None;
            art.waiting = Some(Instant::now());
        }
    }
    /// Réponse à un appui : prévient l'hôte et joue l'animation.
    pub fn result(&mut self, context: &str, ok: bool, sdk: &mut Client) -> Result<(), String> {
        if let Some(art) = self.arts.get_mut(context) {
            art.waiting = None;
            art.dirty = true;
            if sdk.own_effects() {
                art.press = Some(Press::new(Some(ok)));
                if let Sign::Icon(_, play) = &mut art.sign {
                    *play = Play::start();
                }
            }
        }
        sdk.result(context, ok)
    }
    /// Images en attente ; `true` tant qu'une animation joue.
    pub fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let mut playing = false;
        let mut moving = self.moving();
        for (context, art) in &mut self.arts {
            let mut lively = false;
            if let Sign::Icon(_, play) = &mut art.sign {
                // Les autres attendent leur tour.
                if moving < LIVELY && play.idle() {
                    moving += 1;
                }
                lively = play.moving();
                // Une dernière image, au repos exact.
                art.dirty |= lively;
                playing |= lively;
            }
            let face = if let Some(since) = art.waiting {
                // Au-delà, la commande est perdue : la touche redevient calme.
                if since.elapsed() > PRESS * 40 {
                    art.waiting = None;
                    art.dirty = true;
                }
                playing = true;
                art.sign.busy(self.tint, since.elapsed().as_secs_f32())
            } else if let Some(press) = art.press {
                if press.done() {
                    art.press = None;
                } else {
                    playing = true;
                }
                let step = (!press.done()).then(|| (press.progress(), press.ok));
                art.sign.face(self.tint, step)
            } else if art.dirty {
                art.sign.face(self.tint, None)
            } else {
                continue;
            };
            art.dirty = lively;
            sdk.image(context, &face.png()?)?;
        }
        Ok(playing)
    }
}
/// Attente : trois points qui respirent sous l'icône.
pub fn busy(tint: Tint, glyph: &Glyph, seconds: f32) -> Face {
    let (mut face, at) = waiting(tint, seconds);
    face.glyph(glyph, at, 0.0, WHITE, 1.0);
    face
}
/// Les trois points, et la place laissée à l'icône.
fn waiting(tint: Tint, seconds: f32) -> (Face, [f32; 3]) {
    let mut face = Face::tile(tint);
    let rise = ease_in_out(seconds / 0.25);
    for i in 0..3 {
        let phase = (seconds * 5.0 - i as f32 * 0.8).sin() * 0.5 + 0.5;
        face.circle(
            SIDE * (0.36 + 0.14 * i as f32),
            SIDE * (0.85 - 0.03 * phase),
            4.0 + 2.0 * phase,
            WHITE,
            rise * (0.35 + 0.65 * phase),
        );
    }
    let size = SIDE * (0.60 - 0.10 * rise);
    (face, [SIDE / 2.0, SIDE * (0.5 - 0.07 * rise), size])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_full_deck_of_icons_does_not_move_all_at_once() {
        let mut commands = Commands::new(crate::faces::tints::ROAD);
        for i in 0..15 {
            commands.show_icon(&i.to_string(), &crate::icon::HORN);
        }
        // Animations coupées dans Windows : rien ne bouge.
        let expected = if crate::face::motion() { LIVELY } else { 0 };
        assert_eq!(commands.moving(), expected);
        assert!(
            commands.arts.values().all(|art| art.dirty),
            "toutes sont dessinées"
        );
    }
}
