//! Pictogrammes vivants : chaque trait a son propre mouvement, joué une fois puis immobile.
//!
//! `play` va de 0 à 1. À 0 comme à 1, l'icône est au repos : une animation peut donc partir ou
//! s'arrêter à tout moment sans à-coup, et une touche immobile ne coûte rien.
use crate::{
    face::{ease_in_out, enlarge, part, solid, spring, Face, Rgb},
    icon_paths as paths,
};
use std::{
    f32::consts::TAU,
    time::{Duration, Instant},
};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Path, PathBuilder, PathSegment, Point, Stroke, StrokeDash,
    Transform,
};

/// Côté du dessin d'origine, et épaisseur de ses traits.
const GRID: f32 = 48.0;
const STROKE: f32 = 3.8;

/// Mouvement d'un trait. Les durées sont des portions de l'animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Still,
    /// S'efface, puis se retrace d'un bout à l'autre.
    Draw(f32, f32),
    /// S'éteint, puis se rallume.
    Glow(f32, f32),
    /// Disparaît, puis repousse depuis son centre.
    Bloom(f32, f32),
    /// Pousse depuis sa base.
    Grow(f32, f32),
    /// Revient de ce décalage et se pose.
    Enter([f32; 2], f32, f32),
    /// Va et vient de moins en moins loin.
    Sway([f32; 2], f32),
    /// Se balance autour d'un point, en degrés.
    Swing(f32, [f32; 2]),
    /// Tourne autour du centre de l'icône.
    Spin(f32),
    /// Gonfle une ou plusieurs fois.
    Beat(f32, f32),
    /// Se ferme et se rouvre, comme une paupière.
    Blink,
    /// Barre de son qui danse ; chacune a sa phase.
    Dance(f32),
}
use Act::*;

pub struct Icon {
    parts: &'static [&'static str],
    acts: &'static [Act],
}
macro_rules! icons {
    ($($name:ident: $($act:expr),+;)*) => {
        $(pub static $name: Icon = Icon { parts: paths::$name, acts: &[$($act),+] };)*
        #[cfg(test)]
        const ALL: &[(&str, &Icon)] = &[$((stringify!($name), &$name)),*];
    };
}
icons! {
    MICROPHONE: Beat(0.05, 2.0), Still, Glow(0.45, 0.60), Glow(0.30, 0.45), Glow(0.30, 0.45),
        Glow(0.15, 0.30), Glow(0.15, 0.30), Still, Still;
    SOUNDWAVE: Still, Dance(0.6), Dance(1.0), Dance(0.0), Dance(0.35), Dance(0.8), Still;
    SPEAK: Sway([1.6, 0.0], 2.0), Glow(0.20, 0.40), Glow(0.42, 0.62), Still;
    HEADSET: Draw(0.10, 0.60), Sway([1.8, 0.0], 3.0), Sway([1.8, 0.0], 3.0),
        Sway([-1.8, 0.0], 3.0), Sway([-1.8, 0.0], 3.0);
    SPEAKER: Beat(0.08, 2.0), Glow(0.20, 0.40), Glow(0.42, 0.62);
    PERSON: Sway([0.0, -3.0], 2.0), Beat(0.05, 1.0);
    ERASER: Sway([7.0, 0.0], 3.0), Sway([7.0, 0.0], 3.0), Draw(0.10, 0.70);
    PICTURE: Still, Enter([0.0, 9.0], 0.12, 0.70), Enter([0.0, 8.0], 0.25, 0.85);
    FOCUS: Sway([-3.0, -3.0], 2.0), Sway([-3.0, 3.0], 2.0), Sway([3.0, 3.0], 2.0),
        Sway([3.0, -3.0], 2.0), Beat(-0.18, 2.0), Beat(0.5, 2.0);
    EYES: Blink, Blink, Sway([0.0, 2.2], 2.0), Sway([0.0, 2.2], 2.0), Sway([0.0, 2.2], 2.0);
    SUN: Beat(0.10, 1.0), Bloom(0.10, 0.45), Bloom(0.16, 0.51), Bloom(0.22, 0.57),
        Bloom(0.28, 0.63), Bloom(0.34, 0.69), Bloom(0.40, 0.75), Bloom(0.46, 0.81),
        Bloom(0.52, 0.87);
    AUTOFOCUS: Beat(-0.15, 2.0), Beat(0.5, 2.0), Spin(0.5), Spin(0.5), Spin(0.5), Spin(0.5);
    WAND: Still, Bloom(0.12, 0.50), Bloom(0.30, 0.70), Bloom(0.48, 0.90);
    FILM: Still, Still, Still, Glow(0.12, 0.30), Glow(0.12, 0.30), Glow(0.48, 0.66),
        Glow(0.30, 0.48), Glow(0.48, 0.66);
    REPLAY: Beat(0.16, 1.0), Draw(0.10, 0.70), Bloom(0.60, 0.95);
    HISTORY: Bloom(0.60, 0.95), Draw(0.10, 0.70), Spin(-1.0);
    RECORD: Still, Beat(0.18, 2.0), Still, Sway([3.0, 0.0], 3.0), Sway([3.0, 0.0], 3.0);
    SCREENSHOT: Sway([3.0, 3.0], 2.0), Sway([3.0, -3.0], 2.0), Sway([-3.0, -3.0], 2.0),
        Sway([-3.0, 3.0], 2.0), Beat(0.12, 1.0);
    LAYERS: Enter([0.0, -7.0], 0.27, 0.80), Enter([0.0, -7.0], 0.20, 0.73),
        Enter([0.0, -7.0], 0.13, 0.66), Enter([0.0, -7.0], 0.06, 0.59);
    STATS: Still, Grow(0.10, 0.60), Grow(0.18, 0.70), Grow(0.26, 0.80), Grow(0.34, 0.90);
    DASHBOARD: Still, Still, Still, Still, Still, Still, Swing(48.0, [24.0, 32.0]), Still;
    SHUTTER: Sway([0.0, -1.6], 1.0), Still, Beat(-0.35, 1.0);
    FILTER: Draw(0.08, 0.80);
    PEOPLE: Sway([0.0, -2.4], 2.0), Enter([-7.0, 0.0], 0.15, 0.70), Beat(0.04, 1.0),
        Enter([-7.0, 0.0], 0.15, 0.70);
    MESSAGE: Beat(0.05, 1.0), Draw(0.12, 0.36), Draw(0.32, 0.58), Draw(0.54, 0.80);
    HANGUP: Swing(9.0, [24.0, 24.0]), Draw(0.20, 0.65);
    WEBCAM: Still, Beat(-0.30, 2.0), Still, Still;
    UNDO: Draw(0.10, 0.70), Bloom(0.60, 0.95);
    BRIGHTNESS: Beat(0.10, 1.0), Bloom(0.18, 0.55), Bloom(0.42, 0.79), Bloom(0.36, 0.73),
        Bloom(0.24, 0.61), Bloom(0.30, 0.67), Glow(0.20, 0.70), Bloom(0.48, 0.85),
        Bloom(0.54, 0.91), Bloom(0.12, 0.49);
    CONTRAST: Still, Spin(1.0);
    SATURATION: Sway([3.0, 2.0], 2.0), Sway([-3.0, 2.0], 2.0), Sway([0.0, -3.0], 2.0);
    THERMOMETER: Still, Grow(0.12, 0.85), Beat(0.30, 2.0);
    LIGHTNING: Draw(0.08, 0.75);
    DIAMOND: Still, Draw(0.30, 0.75), Draw(0.10, 0.45), Draw(0.40, 0.85);
    CURVE: Still, Draw(0.10, 0.80);
    PALETTE: Still, Bloom(0.12, 0.50), Bloom(0.30, 0.70), Bloom(0.48, 0.90);
    HEADLIGHT: Still, Bloom(0.10, 0.45), Bloom(0.22, 0.57), Bloom(0.34, 0.69);
    HIGHBEAM: Still, Bloom(0.10, 0.45), Bloom(0.22, 0.57), Bloom(0.34, 0.69);
    HEADFLASH: Still, Draw(0.10, 0.75);
    BEACON: Beat(0.06, 2.0), Still, Bloom(0.10, 0.45), Bloom(0.25, 0.60), Bloom(0.40, 0.75);
    TURNLEFT: Sway([-3.0, 0.0], 2.0);
    TURNRIGHT: Sway([3.0, 0.0], 2.0);
    HAZARD: Beat(0.08, 2.0), Glow(0.20, 0.55);
    HORN: Beat(0.10, 3.0), Still;
    AIRHORN: Sway([1.8, 0.0], 3.0), Sway([1.8, 0.0], 3.0), Still;
    WIPER: Still, Swing(34.0, [26.0, 36.0]);
    ENGINE: Sway([0.0, 1.2], 4.0), Sway([0.0, -1.8], 4.0), Sway([0.0, -1.8], 4.0), Still, Still;
    BATTERY: Still, Still, Still, Glow(0.15, 0.45), Glow(0.35, 0.65), Glow(0.35, 0.65);
    PARKBRAKE: Still, Draw(0.10, 0.60), Sway([3.0, 0.0], 2.0), Sway([-3.0, 0.0], 2.0);
    BRAKE: Still, Glow(0.12, 0.45), Glow(0.12, 0.45), Sway([3.0, 0.0], 2.0),
        Sway([-3.0, 0.0], 2.0);
    BRAKEUP: Still, Bloom(0.12, 0.60), Sway([3.0, 0.0], 2.0), Sway([-3.0, 0.0], 2.0);
    BRAKEDOWN: Still, Bloom(0.12, 0.60), Sway([-2.0, 0.0], 2.0), Sway([2.0, 0.0], 2.0);
    CRUISE: Draw(0.08, 0.60), Swing(40.0, [24.0, 28.0]);
    CRUISEUP: Still, Bloom(0.12, 0.70);
    CRUISEDOWN: Still, Bloom(0.12, 0.70);
    CRUISEBACK: Still, Enter([-8.0, 0.0], 0.12, 0.70);
    GEARUP: Enter([0.0, 9.0], 0.25, 0.75), Enter([0.0, 9.0], 0.10, 0.60);
    GEARDOWN: Enter([0.0, -9.0], 0.25, 0.75), Enter([0.0, -9.0], 0.10, 0.60);
    TRAILER: Sway([-2.5, 0.0], 1.0), Sway([-2.5, 0.0], 1.0), Beat(0.12, 2.0), Beat(0.12, 2.0);
    AXLE: Sway([0.0, -2.5], 2.0), Enter([0.0, 7.0], 0.15, 0.70), Still;
    DIFFLOCK: Sway([0.0, 2.0], 2.0), Sway([0.0, 2.0], 2.0), Still, Beat(0.14, 1.0);
    CONFIRM: Draw(0.10, 0.60), Bloom(0.50, 0.90);
    MAP: Still, Draw(0.10, 0.45), Draw(0.30, 0.65);
    RADIO: Still, Swing(8.0, [12.0, 17.0]), Beat(0.18, 3.0), Glow(0.20, 0.45), Glow(0.40, 0.65);
    RADIONEXT: Enter([-6.0, 0.0], 0.10, 0.55), Enter([-6.0, 0.0], 0.22, 0.67), Still;
    RADIOBACK: Enter([6.0, 0.0], 0.10, 0.55), Enter([6.0, 0.0], 0.22, 0.67), Still;
    MIRROR: Still, Still, Draw(0.15, 0.45), Draw(0.30, 0.65);
    SAVE: Still, Sway([0.0, 2.0], 2.0), Enter([0.0, 6.0], 0.15, 0.65);
    PARKSPOT: Beat(0.05, 1.0), Draw(0.10, 0.65);
}

/// Où en est l'animation d'une touche.
#[derive(Clone, Copy, Debug)]
pub struct Play(Option<Instant>);
/// Durée d'une animation d'icône, et calme entre deux quand la touche en rejoue une seule.
pub const PLAY: Duration = Duration::from_millis(1300);
pub const CALM: Duration = Duration::from_secs(20);
impl Play {
    pub fn start() -> Self {
        Self(Some(Instant::now()))
    }
    /// Au repos, comme si l'animation venait de finir : elle se rejouera après le calme habituel.
    pub fn rested() -> Self {
        Self(Instant::now().checked_sub(PLAY))
    }
    /// Reprend au début, sauf si l'animation vient de partir : une touche maintenue ne bégaie pas.
    pub fn again(&mut self) {
        if !self.moving() || self.now() > 0.45 {
            *self = Self::start();
        }
    }
    /// Rejoue après un long calme. `true` si elle repart.
    pub fn idle(&mut self) -> bool {
        let due = self.0.is_some_and(|at| at.elapsed() > PLAY + CALM);
        if due {
            *self = Self::start();
        }
        due
    }
    pub fn now(self) -> f32 {
        let t = |at: Instant| at.elapsed().as_secs_f32() / PLAY.as_secs_f32();
        self.0
            .filter(|_| crate::face::motion())
            .map_or(1.0, |at| t(at).min(1.0))
    }
    pub fn moving(self) -> bool {
        self.now() < 1.0
    }
}

/// Lit un tracé SVG fait de `M L H V C Z` absolus, ce que produit `make_paths.js`.
fn parse(d: &str) -> Option<Path> {
    let mut path = PathBuilder::new();
    let (mut x, mut y) = (0.0, 0.0);
    let mut rest = d;
    while let Some(command) = rest.chars().next() {
        rest = &rest[1..];
        let end = rest
            .find(|c: char| c.is_ascii_uppercase())
            .unwrap_or(rest.len());
        let numbers: Vec<f32> = rest[..end]
            .split_ascii_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        rest = &rest[end..];
        match (command, numbers.as_slice()) {
            ('M', &[nx, ny]) => {
                path.move_to(nx, ny);
                (x, y) = (nx, ny);
            }
            ('L', &[nx, ny]) => {
                path.line_to(nx, ny);
                (x, y) = (nx, ny);
            }
            ('H', &[nx]) => {
                path.line_to(nx, y);
                x = nx;
            }
            ('V', &[ny]) => {
                path.line_to(x, ny);
                y = ny;
            }
            ('C', &[a, b, c, d, nx, ny]) => {
                path.cubic_to(a, b, c, d, nx, ny);
                (x, y) = (nx, ny);
            }
            ('Z', &[]) => path.close(),
            _ => return None,
        }
    }
    path.finish()
}
/// Longueur du plus long tracé continu.
fn length(path: &Path) -> f32 {
    let (mut longest, mut here) = (0.0f32, 0.0f32);
    let (mut from, mut first) = (Point::zero(), Point::zero());
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                here = 0.0;
                (from, first) = (p, p);
            }
            PathSegment::LineTo(p) => {
                here += from.distance(p);
                from = p;
            }
            PathSegment::CubicTo(a, b, p) => {
                let start = from;
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    let mix = |s: f32, a: f32, b: f32, e: f32| {
                        u * u * u * s + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * e
                    };
                    let next =
                        Point::from_xy(mix(start.x, a.x, b.x, p.x), mix(start.y, a.y, b.y, p.y));
                    here += from.distance(next);
                    from = next;
                }
            }
            PathSegment::QuadTo(_, p) => {
                here += from.distance(p);
                from = p;
            }
            PathSegment::Close => {
                here += from.distance(first);
                from = first;
            }
        }
        longest = longest.max(here);
    }
    longest
}

/// Place d'un trait à l'instant `t` : déplacement, opacité et portion tracée.
fn pose(act: Act, path: &Path, t: f32) -> (Transform, f32, f32) {
    let still = Transform::identity();
    if t <= 0.0 || t >= 1.0 {
        return (still, 1.0, 1.0);
    }
    let bounds = path.bounds();
    let (cx, cy) = (
        (bounds.left() + bounds.right()) / 2.0,
        (bounds.top() + bounds.bottom()) / 2.0,
    );
    let around = |x: f32, y: f32, sx: f32, sy: f32| {
        Transform::from_translate(-x, -y)
            .post_scale(sx, sy)
            .post_translate(x, y)
    };
    // Ce qui revient commence par s'effacer : le départ se fait depuis l'icône entière.
    let gone = 1.0 - part(t, 0.0, 0.09);
    let calm = (1.0 - t).powi(2);
    match act {
        Still => (still, 1.0, 1.0),
        Draw(from, _) | Glow(from, _) | Bloom(from, _) | Grow(from, _) | Enter(_, from, _)
            if t < from =>
        {
            (still, gone, 1.0)
        }
        Draw(from, to) => (still, 1.0, ease_in_out(part(t, from, to))),
        Glow(from, to) => (still, ease_in_out(part(t, from, to)), 1.0),
        Bloom(from, to) => {
            let size = spring(part(t, from, to)).max(0.01);
            (around(cx, cy, size, size), part(t, from, from + 0.08), 1.0)
        }
        Grow(from, to) => {
            let size = spring(part(t, from, to)).max(0.01);
            (around(cx, bounds.bottom(), 1.0, size), 1.0, 1.0)
        }
        Enter([dx, dy], from, to) => {
            let left = 1.0 - spring(part(t, from, to));
            let shown = part(t, from, from + 0.12);
            (Transform::from_translate(dx * left, dy * left), shown, 1.0)
        }
        Sway([dx, dy], swings) => {
            let way = (t * swings * TAU).sin() * calm * 1.4;
            (Transform::from_translate(dx * way, dy * way), 1.0, 1.0)
        }
        Swing(angle, [x, y]) => {
            let angle = angle * (t * 2.0 * TAU).sin() * calm * 1.4;
            (Transform::from_rotate_at(angle, x, y), 1.0, 1.0)
        }
        Spin(turns) => {
            let angle = 360.0 * turns * ease_in_out(part(t, 0.05, 0.85));
            let middle = GRID / 2.0;
            (Transform::from_rotate_at(angle, middle, middle), 1.0, 1.0)
        }
        Beat(amount, times) => {
            let wave = (t * times * TAU / 2.0).sin().powi(2) * (1.0 - t * t);
            let size = 1.0 + amount * wave;
            (around(cx, cy, size, size), 1.0, 1.0)
        }
        Blink => {
            let lid = part(t, 0.12, 0.28) * (1.0 - part(t, 0.32, 0.50));
            (around(cx, 27.0, 1.0, 1.0 - 0.90 * lid), 1.0, 1.0)
        }
        Dance(phase) => {
            let calm = part(t, 0.0, 0.10) * (1.0 - part(t, 0.75, 1.0));
            let size = 1.0 + 0.45 * ((t * 3.0 + phase) * TAU).sin() * calm;
            (around(cx, cy, 1.0, size), 1.0, 1.0)
        }
    }
}

impl Face {
    /// Trait entier, à peine visible, déjà placé sur la touche.
    fn trace_faint(&mut self, path: Option<Path>, filled: bool, scale: f32, ink: Rgb) {
        let Some(path) = path else { return };
        let (paint, place) = (solid(ink, 0.22), Transform::identity());
        if filled {
            self.pix
                .fill_path(&path, &paint, FillRule::Winding, place, None);
            return;
        }
        let stroke = Stroke {
            width: STROKE * scale * enlarge().sx,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pix.stroke_path(&path, &paint, &stroke, place, None);
    }
    /// Pictogramme centré, `size` pixels de côté, à l'instant `play` de son animation.
    pub fn icon(&mut self, icon: &Icon, [cx, cy, size]: [f32; 3], ink: Rgb, play: f32) {
        if size < 1.0 {
            return;
        }
        let place = Transform::from_translate(-GRID / 2.0, -GRID / 2.0)
            .post_scale(size / GRID, size / GRID)
            .post_translate(cx, cy)
            .post_concat(enlarge());
        for (i, d) in icon.parts.iter().enumerate() {
            let line = d.trim_start_matches(['*', '!']);
            let Some(path) = parse(line) else { continue };
            let act = icon.acts.get(i).copied().unwrap_or(Still);
            let (moved, alpha, drawn) = pose(act, &path, play);
            // Ce qui se retrace laisse voir son chemin : l'icône reste lisible tout du long.
            if matches!(act, Draw(..) | Glow(..)) && (alpha < 1.0 || drawn < 1.0) {
                let path = path.clone().transform(place);
                self.trace_faint(path, d.starts_with('!'), size / GRID, ink);
            }
            if alpha <= 0.01 || drawn <= 0.01 {
                continue;
            }
            let (place, paint) = (moved.post_concat(place), solid(ink, alpha));
            if line.len() != d.len() {
                self.pix
                    .fill_path(&path, &paint, FillRule::Winding, place, None);
            }
            if d.starts_with('!') {
                continue;
            }
            let stroke = Stroke {
                width: STROKE,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                dash: (drawn < 1.0)
                    .then(|| length(&path))
                    .and_then(|long| StrokeDash::new(vec![long * drawn, long * 2.0], 0.0)),
                ..Stroke::default()
            };
            self.pix.stroke_path(&path, &paint, &stroke, place, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::{SIDE, WHITE};
    fn drawn(icon: &Icon, play: f32) -> Vec<u8> {
        let mut face = Face::plain([0; 3]);
        face.icon(icon, [SIDE / 2.0, SIDE / 2.0, 80.0], WHITE, play);
        face.png().unwrap()
    }
    #[test]
    fn every_icon_is_whole_at_rest_and_really_moves() {
        for (name, icon) in ALL {
            assert_eq!(icon.parts.len(), icon.acts.len(), "{name}");
            for part in icon.parts {
                assert!(
                    parse(part.trim_start_matches(['*', '!'])).is_some(),
                    "{part}"
                );
            }
            let rest = drawn(icon, 1.0);
            assert_eq!(drawn(icon, 0.0), rest, "{name}");
            let moving: Vec<_> = [0.15, 0.35, 0.6].map(|t| drawn(icon, t)).into();
            assert!(moving.iter().all(|step| *step != rest), "{name}");
            assert!(moving[0] != moving[1] && moving[1] != moving[2], "{name}");
        }
    }
    #[test]
    fn a_held_key_does_not_stutter() {
        let mut play = Play::start();
        let first = play.0;
        // Animations coupées dans Windows : l'icône reste posée, rien à protéger.
        if !crate::face::motion() {
            assert!(!play.moving());
            return;
        }
        play.again();
        assert_eq!(play.0, first);
        assert!(!play.idle());
    }
}
