//! Touches de commande : une icône au repos, une animation à chaque appui.
use crate::{
    face::{command, ease_in_out, Face, Glyph, Motion, Press, Tint, PRESS, SIDE, WHITE},
    Client,
};
use std::{collections::HashMap, time::Instant};

struct Art {
    glyph: Glyph,
    motion: Motion,
    press: Option<Press>,
    /// Début de l'attente d'une réponse lente (réseau, programme).
    waiting: Option<Instant>,
    dirty: bool,
}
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
        let glyph = Glyph::png(glyph);
        let old = self.arts.remove(context);
        let (press, waiting) = old.map_or((None, None), |a| (a.press, a.waiting));
        self.arts.insert(
            context.to_owned(),
            Art {
                glyph,
                motion,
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
            }
        }
        sdk.result(context, ok)
    }
    /// Images en attente ; `true` tant qu'une animation joue.
    pub fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let mut playing = false;
        for (context, art) in &mut self.arts {
            let face = if let Some(since) = art.waiting {
                // Au-delà, la commande est perdue : la touche redevient calme.
                if since.elapsed() > PRESS * 40 {
                    art.waiting = None;
                    art.dirty = true;
                }
                playing = true;
                busy(self.tint, &art.glyph, since.elapsed().as_secs_f32())
            } else if let Some(press) = art.press {
                if press.done() {
                    art.press = None;
                } else {
                    playing = true;
                }
                let step = (!press.done()).then(|| (press.progress(), press.ok));
                command(self.tint, &art.glyph, art.motion, step)
            } else if art.dirty {
                command(self.tint, &art.glyph, art.motion, None)
            } else {
                continue;
            };
            art.dirty = false;
            sdk.image(context, &face.png()?)?;
        }
        Ok(playing)
    }
}
/// Attente : trois points qui respirent sous l'icône.
pub fn busy(tint: Tint, glyph: &Glyph, seconds: f32) -> Face {
    let mut face = Face::tile(tint);
    let rise = ease_in_out(seconds / 0.25);
    face.glyph(
        glyph,
        [
            SIDE / 2.0,
            SIDE * (0.5 - 0.07 * rise),
            SIDE * (0.60 - 0.10 * rise),
        ],
        0.0,
        WHITE,
        1.0,
    );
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
    face
}
