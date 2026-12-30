//! Touches des plugins officiels. Chaque fonction dessine un instant : le plugin choisit lequel,
//! l'outil d'aperçu et les tests en dessinent d'autres, avec exactement le même code.
use crate::face::{
    ease_in_out, ease_out, mix, part, spring, Face, Glyph, Rgb, Tint, AMBER, GREEN, MUTED, RED,
    SIDE, WHITE,
};
use crate::icon::{self, Icon};
use std::f32::consts::{PI, TAU};

const MID: f32 = SIDE / 2.0;
macro_rules! glyphs {
    ($($name:ident = $file:literal;)*) => {
        /// Pictogrammes partagés avec les icônes de la bibliothèque.
        pub mod glyphs { $(pub const $name: &[u8] =
            include_bytes!(concat!("../../tools/glyphs/", $file, ".png"));)* }
    };
}
glyphs! {
    COPY = "Copy"; FOLDER = "FolderOpen"; HOME = "Home"; MOON = "Moon"; MUSIC = "MusicMenu";
    NEXT = "GoEnd"; NOTES = "Notes"; PAUSE = "Pause"; PICTURE = "Picture"; PLAY = "Play";
    POWER = "Power"; PREVIOUS = "GoStart"; REFRESH = "Refresh"; STOP = "Square";
    STOPWATCH = "Stopwatch"; SUN = "SunOne"; USER = "User"; VOICE = "Voice";
    MUTE = "VolumeMute"; UNMUTE = "VolumeNotice"; LIGHTNING = "Lightning";
    EYE = "PreviewOpen";
}
pub mod tints {
    use crate::face::Tint;
    pub const CLOCK: Tint = Tint::new([38, 110, 212], [25, 61, 147]);
    pub const COUNTER: Tint = Tint::new([39, 166, 126], [19, 105, 105]);
    pub const MONITOR: Tint = Tint::new([234, 145, 62], [174, 77, 63]);
    pub const RAM: Tint = Tint::new([72, 140, 240], [40, 70, 170]);
    pub const GPU: Tint = Tint::new([52, 190, 130], [20, 110, 100]);
    pub const MEDIA: Tint = Tint::new([168, 91, 220], [97, 56, 173]);
    pub const OSD: Tint = Tint::new([216, 112, 57], [132, 48, 53]);
    pub const LIGHTS: Tint = Tint::new([119, 75, 181], [46, 46, 119]);
    pub const ASSISTANT: Tint = Tint::new([214, 94, 135], [138, 55, 117]);
    pub const HOUSE: Tint = Tint::new([72, 152, 139], [36, 90, 115]);
    pub const WALLPAPER: Tint = Tint::new([111, 99, 218], [49, 68, 149]);
    pub const HOME: Tint = Tint::new([50, 168, 214], [28, 92, 150]);
    pub const YOUTUBE: Tint = Tint::new([226, 62, 66], [126, 26, 54]);
    pub const CAMERA: Tint = Tint::new([0, 176, 206], [10, 74, 124]);
    pub const NVIDIA: Tint = Tint::new([92, 158, 22], [26, 72, 34]);
    pub const ROAD: Tint = Tint::new([214, 124, 28], [120, 46, 34]);
    pub const DISCORD: Tint = Tint::new([98, 110, 236], [50, 48, 138]);
    pub const ACTIVITY: Tint = Tint::new([41, 164, 172], [24, 84, 125]);
}

/// Avance d'une aiguille qui se pose sur la seconde : `ms` écoulées depuis son début.
pub fn beat(second: u32, ms: u32) -> f32 {
    (second as f32 - 1.0 + ease_out(ms as f32 / 240.0)) / 60.0
}

/// Horloge : l'heure au centre, l'anneau des secondes autour.
pub fn clock(time: &str, small: &str, ring: f32) -> Face {
    let tint = tints::CLOCK;
    let mut face = Face::dark(tint);
    face.ring(ring, tint.bright());
    let small_size = if small.is_empty() { 0.0 } else { 6.0 };
    face.text_in(
        time,
        [MID, MID + 13.0 - small_size, SIDE * 0.70],
        42.0,
        WHITE,
        1.0,
    );
    face.text_in(
        small,
        [MID, MID + 32.0, SIDE * 0.56],
        18.0,
        tint.bright(),
        1.0,
    );
    face
}
/// Minuteur ou chronomètre. `pop` : temps depuis l'appui, de 0 à 1.
pub fn duration(text: &str, ring: f32, running: bool, countdown: bool, pop: f32) -> Face {
    let tint = tints::CLOCK;
    let accent = if !countdown || ring > 0.25 {
        tint.bright()
    } else {
        mix(RED, AMBER, part(ring, 0.05, 0.25))
    };
    let mut face = Face::dark(tint);
    let accent = if running {
        accent
    } else {
        mix(accent, MUTED, 0.65)
    };
    face.ring(ring, accent);
    let grown = 1.0 + 0.14 * (1.0 - ease_out(pop));
    let ink = if running {
        WHITE
    } else {
        mix(WHITE, MUTED, 0.55)
    };
    face.text_in(
        text,
        [MID, MID + 8.0, SIDE * 0.70 * grown],
        42.0 * grown,
        ink,
        1.0,
    );
    // Lecture ou pause : la forme se transforme sous le temps.
    let (y, a) = (MID + 32.0, ease_in_out(pop));
    let (play, pause) = if running { (a, 1.0 - a) } else { (1.0 - a, a) };
    face.polygon(
        &[(MID - 6.0, y - 8.0), (MID + 9.0, y), (MID - 6.0, y + 8.0)],
        accent,
        play,
    );
    for x in [MID - 8.0, MID + 3.0] {
        face.rounded([x, y - 8.0, 5.0, 16.0], 2.0, accent, pause);
    }
    face
}
/// Fin du minuteur : la cloche se balance, des ondes partent du centre. `t` en secondes.
pub fn alarm(text: &str, t: f32) -> Face {
    let mut face = Face::plain(mix([64, 8, 14], [120, 18, 26], 0.5 + 0.5 * (t * TAU).cos()));
    for i in 0..3 {
        let wave = (t * 0.9 + i as f32 / 3.0).fract();
        let ring = [MID, MID - 8.0, 24.0 + 62.0 * wave];
        face.arc(ring, 0.0, 360.0, 3.5, [255, 150, 130], (1.0 - wave) * 0.7);
    }
    let glyph = Glyph::png(glyphs::STOPWATCH);
    let swing = 14.0 * (t * TAU * 2.5).sin();
    face.glyph(&glyph, [MID, MID - 8.0, 68.0], swing, WHITE, 1.0);
    face.text(text, SIDE - 14.0, 20.0, WHITE);
    face
}

/// Compteur : l'ancien nombre s'en va, le nouveau arrive. `t` de 0 à 1.
pub fn count(old: i64, new: i64, label: &str, t: f32) -> Face {
    let tint = tints::COUNTER;
    let mut face = Face::dark(tint);
    let way = if new < old { -1.0 } else { 1.0 };
    let flash = 1.0 - ease_out(t);
    face.glow(MID, MID, SIDE * 0.7, tint.bright(), 0.55 * flash);
    if t < 1.0 && old != new {
        let gone = ease_out(part(t, 0.0, 0.5));
        let y = MID + 14.0 - way * 44.0 * gone;
        face.text_in(
            &old.to_string(),
            [MID, y, SIDE - 22.0],
            58.0,
            WHITE,
            1.0 - gone,
        );
    }
    let come = if old == new { 1.0 } else { spring(t) };
    let y = MID + 14.0 + way * 48.0 * (1.0 - come);
    let shown = if old == new { 1.0 } else { part(t, 0.02, 0.35) };
    face.text_in(&new.to_string(), [MID, y, SIDE - 22.0], 58.0, WHITE, shown);
    face.text_in(
        label,
        [MID, SIDE - 16.0, SIDE - 28.0],
        17.0,
        tint.bright(),
        0.95,
    );
    face
}
/// Texte coupé en lignes, au mot quand c'est possible.
pub fn wrap(text: &str, px: f32, room: f32, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let fits = |s: &str| Face::text_width(s, px) <= room;
    for word in text.split_whitespace() {
        let joined = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if fits(&joined) {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            line.push(c);
            if !fits(&line) {
                let last = line.pop();
                out.push(std::mem::take(&mut line));
                line.extend(last);
            }
        }
        if out.len() > lines {
            break;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    if out.len() > lines {
        out.truncate(lines);
        if let Some(last) = out.last_mut() {
            while !last.is_empty() && !fits(&format!("{last}…")) {
                last.pop();
            }
            last.push('…');
        }
    }
    out
}
/// Note ou presse-papiers : le début du texte, puis une coche une fois copié.
pub fn note(glyph: &[u8], text: &str, empty: &str, press: Option<(f32, bool)>) -> Face {
    let tint = tints::COUNTER;
    let glyph = Glyph::png(glyph);
    let mut face = Face::dark(tint);
    let lift = press.map_or(0.0, |(t, _)| (1.0 - t).powi(2) * (t * 14.0).sin() * 7.0);
    let lines = wrap(text, 19.0, SIDE - 24.0, 3);
    if lines.is_empty() {
        face.glyph(
            &glyph,
            [MID, MID - 12.0 - lift, 66.0],
            0.0,
            tint.bright(),
            1.0,
        );
        face.text_in(empty, [MID, SIDE - 22.0, SIDE - 24.0], 18.0, MUTED, 1.0);
    } else {
        face.glyph(&glyph, [MID, 32.0 - lift, 38.0], 0.0, tint.bright(), 1.0);
        let top = 96.0 - (lines.len() as f32 - 1.0) * 11.5;
        for (i, line) in lines.iter().enumerate() {
            face.text(line, top + i as f32 * 23.0, 19.0, WHITE);
        }
    }
    if let Some((t, ok)) = press {
        let shown = part(t, 0.0, 0.12) * (1.0 - part(t, 0.85, 1.0));
        face.dim(0.55 * shown);
        let size = 62.0 * spring(part(t, 0.0, 0.5));
        face.verdict(ok, [MID, MID, size], ease_out(part(t, 0.15, 0.5)), shown);
    }
    face
}

/// Jauge d'une valeur de 0 à 1, avec sa courbe récente en fond.
pub fn gauge(tint: Tint, label: &str, value: Option<f32>, detail: &str, history: &[f32]) -> Face {
    let mut face = Face::dark(tint);
    let load = value.unwrap_or(0.0);
    let hot = mix(tint.bright(), RED, part(load, 0.80, 0.95));
    if history.len() > 1 {
        let step = SIDE / (history.len() - 1) as f32;
        let mut curve: Vec<_> = history
            .iter()
            .enumerate()
            .map(|(i, v)| (i as f32 * step, SIDE - 4.0 - v.clamp(0.0, 1.0) * 62.0))
            .collect();
        let line = curve.clone();
        curve.extend([(SIDE, SIDE), (0.0, SIDE)]);
        face.polygon(&curve, hot, 0.13);
        face.line(&line, 1.6, hot, 0.30);
    }
    face.gauge(load, hot);
    match value {
        Some(v) => {
            let text = format!("{}", (v * 100.0).round() as u32);
            let wide = Face::text_width(&text, 44.0);
            face.text_in(&text, [MID - 6.0, MID + 9.0, 72.0], 44.0, WHITE, 1.0);
            face.text_in(
                "%",
                [MID - 6.0 + wide / 2.0 + 9.0, MID + 9.0, 20.0],
                18.0,
                MUTED,
                1.0,
            );
        }
        None => face.text_in("—", [MID, MID + 8.0, 60.0], 40.0, MUTED, 1.0),
    }
    face.text_in(label, [MID, 47.0, 60.0], 15.0, hot, 1.0);
    face.text_in(
        detail,
        [MID, SIDE - 12.0, SIDE - 24.0],
        17.0,
        mix(WHITE, MUTED, 0.45),
        1.0,
    );
    face
}
/// Un état lu ailleurs : son nom, sa valeur en grand, son unité.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub name: String,
    pub value: String,
    pub unit: String,
    /// Allumé, éteint, ou sans objet.
    pub lit: Option<bool>,
}
/// La nouvelle valeur (`t` de 0 à 1) pousse l'ancienne vers le haut.
pub fn reading(old: Option<&Reading>, new: &Reading, t: f32) -> Face {
    let mut face = Face::dark(tints::HOME);
    let t = ease_out(t);
    let light = |r: &Reading| if r.lit == Some(true) { 1.0 } else { 0.0 };
    let lit = old.map_or(light(new), |old| light(old) + (light(new) - light(old)) * t);
    face.glow(MID, MID + 14.0, 78.0, AMBER, 0.42 * lit);
    let level = |r: &Reading| {
        let v = r.value.replace(',', ".").parse::<f32>().ok()?;
        (r.unit == "%").then_some((v / 100.0).clamp(0.0, 1.0))
    };
    if let Some(to) = level(new) {
        let from = old.and_then(level).unwrap_or(to);
        face.rounded([18.0, 121.0, SIDE - 36.0, 7.0], 3.5, WHITE, 0.14);
        let filled = (SIDE - 36.0) * (from + (to - from) * t);
        if filled > 3.0 {
            face.rounded([18.0, 121.0, filled, 7.0], 3.5, tints::HOME.bright(), 1.0);
        }
    }
    let name = wrap(&new.name, 17.0, SIDE - 20.0, 2);
    let mut show = |r: &Reading, shift: f32, alpha: f32| {
        let ink = match r.lit {
            Some(true) => mix(WHITE, AMBER, 0.55),
            Some(false) => MUTED,
            None => WHITE,
        };
        let y = if name.len() > 1 { 98.0 } else { 92.0 } + shift;
        let small = Face::text_width(&r.unit, 20.0) + if r.unit.is_empty() { 0.0 } else { 5.0 };
        let room = SIDE - 18.0 - small;
        let wide = Face::text_width(&r.value, 42.0).min(room);
        face.text_in(&r.value, [MID - small / 2.0, y, room], 42.0, ink, alpha);
        let x = MID + wide / 2.0 + 2.5;
        face.text_in(&r.unit, [x, y, small.max(1.0)], 20.0, MUTED, alpha);
    };
    if let Some(old) = old.filter(|_| t < 1.0) {
        show(old, -26.0 * t, (1.0 - t * 1.8).max(0.0));
        show(new, 26.0 * (1.0 - t), part(t, 0.3, 1.0));
    } else {
        show(new, 0.0, 1.0);
    }
    for (i, line) in name.iter().enumerate() {
        let y = if name.len() > 1 { 28.0 } else { 38.0 } + i as f32 * 20.0;
        face.text_in(
            line,
            [MID, y, SIDE - 16.0],
            17.0,
            mix(WHITE, MUTED, 0.6),
            1.0,
        );
    }
    face
}

/// Deux températures en °C, chacune avec sa barre.
pub fn temperatures(rows: [(&str, Option<f32>); 2]) -> Face {
    let mut face = Face::dark(tints::MONITOR);
    for (i, (name, value)) in rows.into_iter().enumerate() {
        let y = 18.0 + i as f32 * 62.0;
        let heat = value.unwrap_or(0.0);
        let warm = mix(
            mix([88, 190, 255], AMBER, part(heat, 40.0, 68.0)),
            RED,
            part(heat, 72.0, 92.0),
        );
        face.text_in(name, [31.0, y + 27.0, 44.0], 17.0, MUTED, 1.0);
        let text = value.map_or("—".into(), |v| format!("{v:.0}°"));
        let ink = if value.is_some() { WHITE } else { MUTED };
        face.text_in(&text, [95.0, y + 31.0, 76.0], 36.0, ink, 1.0);
        let long = SIDE - 32.0;
        face.rounded([16.0, y + 41.0, long, 7.0], 3.5, WHITE, 0.12);
        let filled = (heat / 100.0).clamp(0.0, 1.0) * long;
        if value.is_some() {
            face.rounded([16.0, y + 41.0, filled.max(7.0), 7.0], 3.5, warm, 1.0);
            face.glow(16.0 + filled, y + 44.5, 13.0, warm, 0.6);
        }
    }
    face
}

/// Lecture en cours.
pub struct Track<'a> {
    pub cover: Option<&'a image::RgbaImage>,
    /// Pochette précédente et avancée du passage à la nouvelle, de 0 à 1.
    pub before: Option<(&'a image::RgbaImage, f32)>,
    pub title: &'a str,
    pub artist: &'a str,
    pub playing: bool,
    /// Position dans le morceau, de 0 à 1, si le lecteur la donne.
    pub progress: Option<f32>,
}
/// Pochette, titre et égaliseur ; `t` en secondes, `press` de 0 à 1 après un appui.
pub fn track(track: &Track, t: f32, press: f32) -> Face {
    let tint = tints::MEDIA;
    let mut face = Face::dark(tint);
    let punch = 1.0 + 0.10 * (1.0 - ease_out(press));
    match track.cover {
        Some(cover) => face.picture(cover, punch),
        None => {
            face = Face::tile(tint);
            face.glyph(
                &Glyph::png(glyphs::MUSIC),
                [MID, 56.0, 62.0 * punch],
                0.0,
                WHITE,
                0.95,
            );
        }
    }
    if let Some((old, passed)) = track.before.filter(|(_, p)| *p < 1.0) {
        let mut before = Face::plain([0, 0, 0]);
        before.picture(old, 1.0 + 0.12 * passed);
        face.blend(&before, 1.0 - ease_in_out(passed));
    }
    face.shade(54.0, 0.74);
    if !track.playing {
        face.dim(0.34);
    }
    face.text(track.title, SIDE - 32.0, 20.0, WHITE);
    face.text_in(
        track.artist,
        [MID, SIDE - 13.0, SIDE - 24.0],
        15.0,
        [214, 208, 226],
        0.95,
    );
    if track.playing {
        face.rounded([SIDE - 41.0, 9.0, 32.0, 28.0], 8.0, [0, 0, 0], 0.50);
        for i in 0..4 {
            let n = i as f32;
            let wave = (t * (5.2 + n * 1.3) + n * 1.9).sin() * 0.5 + 0.5;
            let tall = 5.0 + 13.0 * wave;
            face.rounded(
                [SIDE - 35.0 + n * 5.6, 32.0 - tall, 3.6, tall],
                1.8,
                WHITE,
                0.95,
            );
        }
    } else {
        face.circle(MID, 50.0, 25.0, [0, 0, 0], 0.55);
        let (x, y) = (MID, 50.0);
        face.polygon(
            &[(x - 7.0, y - 12.0), (x + 13.0, y), (x - 7.0, y + 12.0)],
            WHITE,
            0.95,
        );
    }
    if let Some(progress) = track.progress {
        face.rounded([0.0, SIDE - 5.0, SIDE, 5.0], 0.0, WHITE, 0.20);
        let done = SIDE * progress.clamp(0.0, 1.0);
        face.rounded([0.0, SIDE - 5.0, done, 5.0], 0.0, tint.bright(), 1.0);
    }
    face
}

fn crescent(face: &mut Face, [cx, cy, r]: [f32; 3], rgb: Rgb, alpha: f32) {
    let (dx, dy, inner) = (r * 0.46, -r * 0.30, r * 0.80);
    let d = dx.hypot(dy);
    let way = dy.atan2(dx);
    let a = ((r * r + d * d - inner * inner) / (2.0 * r * d)).acos();
    let b = ((d * d + inner * inner - r * r) / (2.0 * d * inner)).acos();
    let half = TAU / 2.0;
    let steps = 48;
    let mut points = Vec::with_capacity(steps * 2 + 2);
    for i in 0..=steps {
        let angle = way + a + (TAU - 2.0 * a) * i as f32 / steps as f32;
        points.push((cx + r * angle.cos(), cy + r * angle.sin()));
    }
    for i in 0..=steps {
        let angle = way + half + b - 2.0 * b * i as f32 / steps as f32;
        points.push((cx + dx + inner * angle.cos(), cy + dy + inner * angle.sin()));
    }
    face.polygon(&points, rgb, alpha);
}
/// Étoile à quatre branches, comme un reflet.
fn sparkle(face: &mut Face, x: f32, y: f32, size: f32, alpha: f32) {
    let thin = size * 0.20;
    let points: Vec<_> = (0..8)
        .map(|i| {
            let r = if i % 2 == 0 { size } else { thin };
            let angle = i as f32 * TAU / 8.0;
            (x + r * angle.cos(), y + r * angle.sin())
        })
        .collect();
    face.glow(x, y, size * 1.8, [170, 200, 255], alpha * 0.45);
    face.polygon(&points, [236, 243, 255], alpha);
}
/// Durée d'une boucle de la nuit, en secondes ; la dernière image rejoint la première.
pub const NIGHT_LOOP: f32 = 8.0;
/// OLED Saver. `night` : 0, l'écran est allumé ; 1, il est protégé. `t` en secondes.
pub fn saver(night: f32, t: f32) -> Face {
    let day = Tint::new([66, 96, 146], [31, 42, 91]);
    let night = night.clamp(0.0, 1.0);
    let dark = ease_in_out(part(night, 0.22, 0.60));
    let mut face = Face::tile(Tint::new(
        mix(day.top, [5, 7, 20], dark),
        mix(day.bottom, [1, 1, 5], dark),
    ));
    // L'écran : son image s'écrase en une ligne, puis en un point, comme un vieux tube.
    let frame = 1.0 - part(night, 0.30, 0.55);
    let [x, y, w, h] = [23.0, 29.0, 98.0, 66.0];
    face.rounded([x - 6.0, y - 6.0, w + 12.0, h + 12.0], 13.0, WHITE, frame);
    face.rounded([x, y, w, h], 8.0, [8, 11, 24], frame);
    face.rounded([MID - 5.0, y + h + 6.0, 10.0, 12.0], 0.0, WHITE, frame);
    face.rounded([MID - 24.0, y + h + 15.0, 48.0, 7.0], 3.5, WHITE, frame);
    let flat = ease_in_out(part(night, 0.0, 0.18));
    let short = ease_in_out(part(night, 0.16, 0.34));
    let glowing = 1.0 - part(night, 0.32, 0.40);
    let (sw, sh) = (
        (w - 8.0) * (1.0 - short) + 4.0,
        (h - 8.0) * (1.0 - flat) + 3.0,
    );
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    if glowing > 0.0 {
        let hot = part(flat, 0.4, 1.0);
        face.glow(
            cx,
            cy,
            30.0 + 40.0 * hot,
            [170, 210, 255],
            0.7 * hot * glowing,
        );
        let bar = [cx - sw / 2.0, cy - sh / 2.0, sw, sh];
        face.rounded(bar, 5.0, mix([74, 142, 244], WHITE, hot), glowing);
        if flat < 1.0 {
            // Un soleil et des collines : une image de bureau, reconnaissable d'un coup d'œil.
            let s = 1.0 - flat;
            face.circle(cx + 22.0, cy - 13.0 * s, 8.0 * s, [255, 214, 102], s);
            let base = cy + sh / 2.0 - 2.0;
            let hill = |l: f32, m: f32, r: f32, up: f32| {
                [(cx + l, base), (cx + m, base - up * s), (cx + r, base)]
            };
            face.polygon(&hill(-42.0, -17.0, 12.0, 34.0), [36, 86, 190], s);
            face.polygon(&hill(-12.0, 15.0, 42.0, 24.0), [28, 64, 150], s);
        }
    }
    let sky = part(night, 0.42, 1.0);
    if sky <= 0.0 {
        return face;
    }
    let turn = t / NIGHT_LOOP * TAU;
    // Étoiles : chacune arrive à son tour, puis scintille un nombre entier de fois par boucle.
    let stars = [
        (25.0, 30.0, 7.5, 2.0),
        (112.0, 27.0, 5.5, 3.0),
        (121.0, 74.0, 7.0, 1.0),
        (20.0, 86.0, 5.0, 3.0),
        (35.0, 119.0, 6.5, 2.0),
        (102.0, 117.0, 5.5, 1.0),
        (66.0, 17.0, 4.5, 2.0),
        (124.0, 109.0, 3.5, 3.0),
    ];
    for (i, (sx, sy, size, beats)) in stars.into_iter().enumerate() {
        let from = 0.12 + i as f32 * 0.075;
        let born = spring(part(sky, from, from + 0.35));
        let shine = 0.42 + 0.58 * (turn * beats + i as f32 * 1.7).sin().powi(2);
        sparkle(
            &mut face,
            sx,
            sy,
            size * born * (0.75 + 0.35 * shine),
            shine * part(sky, from, from + 0.1),
        );
    }
    // La lune se lève et flotte.
    let rise = ease_out(sky);
    let moon_y = MID + 62.0 * (1.0 - rise) + 2.6 * turn.sin();
    face.glow(
        MID,
        moon_y,
        66.0,
        [120, 160, 255],
        (0.34 + 0.07 * turn.cos()) * rise,
    );
    crescent(
        &mut face,
        [MID - 3.0, moon_y + 2.0, 32.0],
        [255, 240, 196],
        rise,
    );
    // Une étoile filante par boucle.
    let fall = part(t.rem_euclid(NIGHT_LOOP), 5.2, 5.9);
    if night >= 1.0 && fall > 0.0 && fall < 1.0 {
        let (hx, hy) = (128.0 - 92.0 * fall, 12.0 + 44.0 * fall);
        let fade = (fall * TAU / 2.0).sin();
        for i in 0..6 {
            let back = i as f32 * 5.5;
            let (ax, ay) = (hx + back, hy - back * 0.48);
            face.line(
                &[(ax, ay), (ax + 5.5, ay - 2.6)],
                2.6 - i as f32 * 0.35,
                WHITE,
                fade * (1.0 - i as f32 / 6.0),
            );
        }
    }
    face
}

const CURVE: [(f32, f32); 7] = [
    (28.0, 80.0),
    (44.0, 60.0),
    (58.0, 71.0),
    (74.0, 42.0),
    (90.0, 62.0),
    (102.0, 48.0),
    (117.0, 34.0),
];
/// OSD de RivaTuner : la courbe se trace à l'allumage, retombe à l'arrêt. `p` de 0 à 1.
pub fn osd(on: Option<bool>, label: &str, p: f32) -> Face {
    let tint = tints::OSD;
    let lit = match on {
        Some(true) => ease_in_out(p),
        Some(false) => 1.0 - ease_in_out(p),
        None => 0.0,
    };
    let mut face = Face::dark(tint);
    let mut full = Face::tile(tint);
    full.glow(MID, 58.0, 70.0, [255, 214, 160], 0.25);
    face.blend(&full, lit);
    let axis = mix(MUTED, WHITE, lit);
    face.line(
        &[(22.0, 26.0), (22.0, 92.0), (122.0, 92.0)],
        6.0,
        axis,
        0.95,
    );
    // À l'arrêt, la courbe est plate ; à l'allumage, elle prend sa hauteur de gauche à droite.
    let curve = CURVE.map(|(x, y)| {
        let up = spring(part(lit, (x - 28.0) / 200.0, 1.0));
        (
            x,
            80.0 + (y - 80.0) * if lit >= 1.0 { 1.0 } else { up * lit },
        )
    });
    face.line(&curve, 6.0, mix([104, 112, 130], WHITE, lit), 1.0);
    if lit > 0.0 {
        let (x, y) = curve[6];
        face.glow(x, y, 20.0, WHITE, 0.75 * lit);
        face.circle(x, y, 5.5 * lit, WHITE, 1.0);
    }
    let ink = if on == Some(true) { WHITE } else { MUTED };
    face.text(label, SIDE - 15.0, 23.0, ink);
    face
}

/// Teinte pure, `hue` de 0 à 1.
pub fn hue(hue: f32) -> Rgb {
    [0.0, 2.0 / 3.0, 1.0 / 3.0].map(|shift| {
        let h = ((hue + shift).rem_euclid(1.0) * 6.0 - 3.0).abs() - 1.0;
        (h.clamp(0.0, 1.0) * 255.0) as u8
    })
}
/// Éclairage SignalRGB. `lit` : 0 éteint, 1 allumé ; `turn` : tours de l'arc-en-ciel.
pub fn lights(lit: f32, turn: f32, label: &str) -> Face {
    let mut face = Face::dark(tints::LIGHTS);
    let (cx, cy, r) = (MID, 58.0, 36.0);
    for i in 0..5 {
        let angle = (i as f32 / 5.0 + turn) * TAU;
        let color = hue(i as f32 / 5.0 + turn);
        face.glow(
            cx + 26.0 * angle.cos(),
            cy + 26.0 * angle.sin(),
            60.0,
            color,
            0.42 * lit,
        );
    }
    let parts = 60;
    for i in 0..parts {
        let at = i as f32 / parts as f32;
        let color = mix([86, 92, 112], mix(hue(at - turn), WHITE, 0.10), lit);
        face.arc(
            [cx, cy, r],
            at * 360.0,
            360.0 / parts as f32 + 1.0,
            14.0,
            color,
            1.0,
        );
    }
    face.circle(cx, cy, 13.0, mix([86, 92, 112], WHITE, lit), 1.0);
    face.glow(cx, cy, 34.0, WHITE, 0.55 * lit);
    face.text(label, SIDE - 13.0, 21.0, mix(MUTED, WHITE, lit));
    face
}

pub const GOOGLE: [Rgb; 4] = [[66, 133, 244], [234, 67, 53], [251, 188, 5], [52, 168, 83]];
/// Moments d'une commande vocale envoyée à Google.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Voice {
    Rest,
    /// Secondes depuis l'envoi.
    Sending(f32),
    /// Avancée de la réponse, de 0 à 1.
    Done(f32, bool),
}
/// Commande Google Assistant : quatre points qui écoutent, dansent, puis se rejoignent.
pub fn assistant(phrase: &str, state: Voice) -> Face {
    let tint = tints::ASSISTANT;
    let mut face = Face::dark(tint);
    let lines = wrap(phrase, 17.0, SIDE - 22.0, 2);
    let y = if lines.is_empty() { MID } else { 46.0 };
    let (gather, verdict) = match state {
        Voice::Done(t, ok) => (
            ease_in_out(part(t, 0.0, 0.18)) * (1.0 - ease_in_out(part(t, 0.86, 1.0))),
            Some((t, ok)),
        ),
        _ => (0.0, None),
    };
    for (i, color) in GOOGLE.into_iter().enumerate() {
        let n = i as f32;
        let mut dy = 0.0;
        let mut r = 11.0;
        if let Voice::Sending(t) = state {
            let start = ease_in_out(t / 0.25);
            dy = -14.0 * (t * 7.5 - n * 0.75).sin() * start;
            r += 2.0 * (t * 7.5 - n * 0.75).cos() * start;
        }
        let x = MID + (n - 1.5) * 28.0 * (1.0 - gather);
        face.glow(x, y + dy, 26.0, color, 0.35);
        face.circle(x, y + dy, r * (1.0 - 0.5 * gather), color, 1.0);
    }
    if let Some((t, ok)) = verdict {
        let shown = part(t, 0.12, 0.20) * (1.0 - part(t, 0.84, 0.94));
        let size = 42.0 * spring(part(t, 0.12, 0.6));
        face.verdict(ok, [MID, y, size], ease_out(part(t, 0.25, 0.55)), shown);
    }
    let top = if lines.len() > 1 { 101.0 } else { 112.0 };
    for (i, line) in lines.iter().enumerate() {
        face.text(line, top + i as f32 * 21.0, 17.0, WHITE);
    }
    face
}

/// Spectateurs d'un direct. `pulse` va de 0 à 1 après chaque changement, puis la touche est fixe.
pub fn viewers(count: Option<&str>, history: &[f32], pulse: f32) -> Face {
    let tint = tints::YOUTUBE;
    let mut face = Face::dark(tint);
    let flash = 1.0 - ease_out(pulse);
    face.glow(MID, MID, SIDE * 0.7, tint.top, 0.45 * flash);
    let top = history.iter().copied().fold(1.0, f32::max);
    if history.len() > 1 {
        let step = SIDE / (history.len() - 1) as f32;
        let line: Vec<_> = history
            .iter()
            .enumerate()
            .map(|(i, v)| (i as f32 * step, SIDE - 6.0 - v / top * 56.0))
            .collect();
        let mut area = line.clone();
        area.extend([(SIDE, SIDE), (0.0, SIDE)]);
        face.polygon(&area, tint.bright(), 0.14);
        face.line(&line, 1.6, tint.bright(), 0.35);
    }
    let live = crate::tr("EN DIRECT", "LIVE");
    let wide = Face::text_width(live, 14.0) + 32.0;
    let left = MID - wide / 2.0;
    face.rounded([left, 15.0, wide, 25.0], 12.5, tint.top, 1.0);
    face.circle(left + 14.0, 27.5, 4.0 + 2.5 * flash, WHITE, 1.0);
    face.text_in(live, [MID + 7.0, 32.5, wide], 14.0, WHITE, 1.0);
    face.text_in(
        count.unwrap_or("—"),
        [MID, 91.0, SIDE - 20.0],
        50.0,
        WHITE,
        1.0,
    );
    face.text_in(
        crate::tr("spectateurs", "viewers"),
        [MID, SIDE - 20.0, SIDE - 24.0],
        16.0,
        mix(WHITE, MUTED, 0.45),
        1.0,
    );
    face
}
/// Aucun direct, ou quelque chose à régler : l'œil au repos et la raison en clair.
pub fn viewers_off(reason: &str) -> Face {
    youtube_off(glyphs::EYE, reason)
}
/// Chaîne à choisir, introuvable ou pas encore lue.
pub fn videos_off(reason: &str) -> Face {
    youtube_off(glyphs::PLAY, reason)
}
/// Vidéos d'une chaîne. `badge` de 0 à 1 : la pastille du nombre pousse, puis se retire.
pub fn videos(count: &str, name: &str, badge: f32) -> Face {
    let tint = tints::YOUTUBE;
    let mut face = Face::dark(tint);
    let badge = badge.clamp(0.0, 1.0);
    // Le bouton de lecture se gonfle au passage, puis reprend sa taille.
    let size = 1.0 + 0.10 * (badge * PI).sin();
    face.glow(MID, 58.0, 62.0, tint.top, 0.25 + 0.35 * badge);
    face.circle(MID, 58.0, 36.0 * size, tint.top, 1.0);
    let (half, long) = (15.0 * size, 26.0 * size);
    let left = MID - long * 0.36;
    let play = [
        (left, 58.0 - half),
        (left + long, 58.0),
        (left, 58.0 + half),
    ];
    face.polygon(&play, WHITE, 1.0);
    if badge > 0.0 {
        let grown = badge * (1.0 + 0.25 * (badge * PI).sin());
        let (tall, px) = (32.0 * grown, 21.0 * grown);
        let wide = (Face::text_width(count, px) + 17.0 * grown).max(tall);
        let at = [103.0 - wide / 2.0, 31.0 - tall / 2.0];
        let edge = 3.0 * grown;
        let ring = [
            at[0] - edge,
            at[1] - edge,
            wide + 2.0 * edge,
            tall + 2.0 * edge,
        ];
        face.rounded(
            ring,
            tall / 2.0 + edge,
            mix(tint.bottom, [8, 9, 14], 0.6),
            1.0,
        );
        face.rounded([at[0], at[1], wide, tall], tall / 2.0, WHITE, 1.0);
        face.text_in(count, [103.0, 31.0 + px * 0.36, wide], px, tint.top, 1.0);
    }
    face.text_in(name, [MID, SIDE - 17.0, SIDE - 16.0], 18.0, WHITE, 1.0);
    face
}
fn youtube_off(glyph: &[u8], reason: &str) -> Face {
    let mut face = Face::dark(tints::YOUTUBE);
    let lines = wrap(reason, 17.0, SIDE - 22.0, 2);
    let sign = Glyph::png(glyph);
    face.glyph(&sign, [MID, 52.0, 60.0], 0.0, MUTED, 0.9);
    let top = if lines.len() > 1 { 101.0 } else { 112.0 };
    for (i, line) in lines.iter().enumerate() {
        face.text(line, top + i as f32 * 21.0, 17.0, WHITE);
    }
    face
}
/// Couleur, icône et instant de son animation (0 à 1, au repos aux deux bouts).
pub type Look<'a> = (Tint, &'a Icon, f32);
/// Ce que fait une touche de réglage : son signe se lit d'un coup d'œil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Up,
    Down,
    /// Une valeur choisie, l'automatique ou la valeur d'origine.
    Fixed,
}
/// Réglage : pictogramme, valeur et barre. `share` de 0 à 1 ; `off` la met en retrait.
pub fn dial(
    (tint, icon, play): Look,
    label: &str,
    value: &str,
    share: f32,
    off: bool,
    turn: Turn,
) -> Face {
    let mut face = Face::dark(tint);
    let at = if turn == Turn::Fixed { MID } else { 44.0 };
    face.icon(icon, [at, 37.0, 44.0], WHITE, play);
    if turn != Turn::Fixed {
        face.circle(100.0, 37.0, 19.0, tint.top, 1.0);
        face.rounded([90.0, 34.5, 20.0, 5.0], 2.5, WHITE, 1.0);
        if turn == Turn::Up {
            face.rounded([97.5, 27.0, 5.0, 20.0], 2.5, WHITE, 1.0);
        }
    }
    face.text_in(value, [MID, 90.0, SIDE - 26.0], 32.0, WHITE, 1.0);
    let long = SIDE - 32.0;
    let filled = share.clamp(0.0, 1.0) * long;
    face.rounded([16.0, 100.0, long, 8.0], 4.0, WHITE, 0.12);
    let ink = if off { MUTED } else { tint.bright() };
    face.rounded([16.0, 100.0, filled.max(8.0), 8.0], 4.0, ink, 1.0);
    if !off {
        face.glow(16.0 + filled, 104.0, 14.0, ink, 0.6);
    }
    face.text_in(
        label,
        [MID, 129.0, SIDE - 16.0],
        16.0,
        mix(WHITE, MUTED, 0.45),
        1.0,
    );
    face
}
/// Caméra à deux objectifs : l'anneau passe du grand angle (0) au téléobjectif (1).
pub fn lenses(tele: f32, label: &str, play: f32) -> Face {
    let tint = tints::CAMERA;
    let mut face = Face::dark(tint);
    face.rounded([14.0, 24.0, SIDE - 28.0, 74.0], 37.0, WHITE, 0.10);
    let (wide, long) = (50.0, 94.0);
    for (x, on) in [(wide, 1.0 - tele), (long, tele)] {
        face.glow(x, 61.0, 34.0, tint.top, 0.55 * on);
        face.circle(x, 61.0, 16.0, mix([70, 80, 100], WHITE, on), 1.0);
        face.circle(x, 61.0, 11.0, [14, 20, 32], 1.0);
        // L'objectif choisi fait le point : son iris s'ouvre et se referme.
        let iris = 5.0 + 4.0 * on * (play * TAU).sin().abs() * (1.0 - play);
        face.circle(x, 61.0, iris, mix([70, 80, 100], tint.bright(), on), 1.0);
    }
    let ring = [wide + (long - wide) * tele, 61.0, 22.5];
    face.arc(ring, 0.0, 360.0, 4.0, tint.bright(), 1.0);
    face.text(label, SIDE - 17.0, 18.0, WHITE);
    face
}
/// Voyant d'une caméra dans sa vraie couleur ; noir, il est éteint.
pub fn camera_light(rgb: Rgb, label: &str, play: f32) -> Face {
    let mut face = Face::dark(tints::CAMERA);
    let power = f32::from(rgb.into_iter().max().unwrap_or(0)) / 255.0;
    face.glow(MID, 58.0, 74.0, rgb, 0.6 * power);
    face.arc(
        [MID, 58.0, 33.0],
        0.0,
        360.0,
        13.0,
        mix([70, 80, 100], rgb, power),
        1.0,
    );
    // Un reflet fait le tour de l'anneau.
    let shine = 0.75 * power * (play * TAU / 2.0).sin().max(0.0);
    let turn = 360.0 * ease_in_out(play) - 35.0;
    face.arc([MID, 58.0, 33.0], turn, 70.0, 5.0, WHITE, shine);
    let ink = mix(MUTED, WHITE, power);
    face.icon(&icon::WEBCAM, [MID, 58.0, 34.0], ink, play);
    face.text(label, SIDE - 17.0, 18.0, ink);
    face
}
/// Caméra, micro ou casque : en marche (0) ou coupé (1). La barre se trace sur l'icône.
pub fn cut((tint, icon, play): Look, cut: f32, label: &str) -> Face {
    let mut face = Face::tile(tint);
    face.blend(&Face::tile(Tint::new([214, 48, 58], [112, 18, 34])), cut);
    let ink = mix(WHITE, [240, 190, 196], cut);
    face.icon(icon, [MID, 58.0, 74.0], ink, play);
    if cut > 0.0 {
        let end = |v: f32| v + 76.0 * cut;
        let slash = [(34.0, 20.0), (end(34.0), end(20.0))];
        face.line(&slash, 15.0, [140, 26, 40], 1.0);
        face.line(&slash, 7.0, WHITE, 1.0);
    }
    face.text(label, SIDE - 15.0, 18.0, WHITE);
    face
}
/// Fonction allumée (1) ou éteinte (0) : la touche prend sa couleur, l'icône s'éclaire.
pub fn switch((tint, icon, play): Look, lit: f32, label: &str) -> Face {
    let mut face = Face::dark(tint);
    face.blend(&Face::tile(tint), lit);
    let lines = wrap(label, 17.0, SIDE - 18.0, 2);
    let y = if lines.len() > 1 { 47.0 } else { 56.0 };
    face.glow(MID, y, 62.0, WHITE, 0.30 * lit);
    let size = 58.0 + 6.0 * lit;
    let ink = mix(MUTED, WHITE, lit);
    face.icon(icon, [MID, y, size], ink, play);
    let top = if lines.len() > 1 { 104.0 } else { 116.0 };
    for (i, line) in lines.iter().enumerate() {
        face.text(line, top + i as f32 * 21.0, 17.0, ink);
    }
    face
}
/// Rien à piloter pour l'instant : la raison en clair.
pub fn absent((tint, icon, play): Look, reason: &str) -> Face {
    let mut face = Face::dark(tint);
    let lines = wrap(reason, 17.0, SIDE - 22.0, 2);
    face.icon(icon, [MID, 52.0, 58.0], MUTED, play);
    let top = if lines.len() > 1 { 101.0 } else { 112.0 };
    for (i, line) in lines.iter().enumerate() {
        face.text(line, top + i as f32 * 21.0, 17.0, WHITE);
    }
    face
}
/// Message du chat : la bulle réfléchit pendant l'envoi, puis donne le résultat.
pub fn chat(message: &str, state: Voice) -> Face {
    let tint = tints::YOUTUBE;
    let mut face = Face::dark(tint);
    let lines = wrap(message, 17.0, SIDE - 22.0, 2);
    let y = if lines.is_empty() { MID - 4.0 } else { 44.0 };
    let hop = match state {
        Voice::Done(t, true) => 6.0 * (1.0 - t).powi(2) * (t * 14.0).sin(),
        _ => 0.0,
    };
    let y = y - hop;
    face.glow(MID, y, 62.0, tint.top, 0.40);
    face.polygon(
        &[
            (MID - 22.0, y + 16.0),
            (MID - 24.0, y + 36.0),
            (MID, y + 18.0),
        ],
        tint.top,
        1.0,
    );
    face.rounded([MID - 38.0, y - 26.0, 76.0, 50.0], 17.0, tint.top, 1.0);
    let verdict = match state {
        Voice::Done(t, ok) => Some((t, ok, part(t, 0.0, 0.12) * (1.0 - part(t, 0.84, 1.0)))),
        _ => None,
    };
    let dots = 1.0 - verdict.map_or(0.0, |(_, _, shown)| shown);
    for i in 0..3 {
        let n = i as f32;
        let lift = match state {
            Voice::Sending(t) => (t * 8.0 - n * 0.9).sin() * ease_in_out(t / 0.2),
            _ => 0.0,
        };
        let x = MID + (n - 1.0) * 18.0;
        face.circle(x, y - 1.0 - 6.0 * lift, 5.0, WHITE, dots);
    }
    if let Some((t, ok, shown)) = verdict {
        let size = 40.0 * spring(part(t, 0.0, 0.5));
        face.verdict(
            ok,
            [MID, y - 1.0, size],
            ease_out(part(t, 0.12, 0.45)),
            shown,
        );
    }
    let top = if lines.len() > 1 { 103.0 } else { 114.0 };
    for (i, line) in lines.iter().enumerate() {
        face.text(line, top + i as f32 * 21.0, 17.0, WHITE);
    }
    face
}

/// Maison de Google Home. `lit` : lumière aux fenêtres, `None` si l'état est inconnu.
pub fn house(lit: Option<f32>, press: Option<(f32, Option<bool>)>) -> Face {
    let tint = tints::HOUSE;
    let light = lit.unwrap_or(0.0);
    let mut face = Face::dark(tint);
    let mut full = Face::tile(tint);
    full.glow(MID, 80.0, 84.0, [255, 210, 120], 0.45);
    face.blend(&full, if lit.is_some() { light } else { 0.55 });
    let t = press.map_or(1.0, |(t, _)| t);
    let hop = 1.0 + 0.10 * (1.0 - t).powi(2) * (t * 13.0).cos();
    let at = |x: f32, y: f32| (MID + (x - MID) * hop, 76.0 + (y - 76.0) * hop);
    let wall = mix([214, 222, 230], WHITE, light);
    face.polygon(
        &[
            at(36.0, 66.0),
            at(108.0, 66.0),
            at(108.0, 116.0),
            at(36.0, 116.0),
        ],
        wall,
        1.0,
    );
    let roof = [at(24.0, 70.0), at(MID, 28.0), at(120.0, 70.0)];
    face.line(&roof, 11.0, wall, 1.0);
    face.polygon(&[at(28.0, 70.0), at(MID, 30.0), at(116.0, 70.0)], wall, 1.0);
    let glass = mix([46, 62, 80], [255, 198, 74], light);
    let (wx, wy) = at(MID, 88.0);
    face.glow(wx, wy, 52.0, [255, 200, 90], 0.8 * light);
    for (dx, dy) in [(-14.0, -14.0), (1.5, -14.0), (-14.0, 1.5), (1.5, 1.5)] {
        face.rounded([wx + dx, wy + dy, 12.5, 12.5], 2.5, glass, 1.0);
    }
    if let Some((t, Some(ok))) = press {
        let shown = part(t, 0.10, 0.25) * (1.0 - part(t, 0.88, 1.0));
        let size = 34.0 * spring(part(t, 0.10, 0.6));
        face.verdict(
            ok,
            [112.0, 34.0, size],
            ease_out(part(t, 0.25, 0.55)),
            shown,
        );
    }
    face
}
/// Attente de la maison : trois points sous la touche. `t` en secondes.
pub fn house_busy(lit: Option<f32>, t: f32) -> Face {
    let mut face = house(lit, None);
    face.dim(0.35 * ease_in_out(t / 0.25));
    for i in 0..3 {
        let phase = (t * 6.0 - i as f32 * 0.8).sin() * 0.5 + 0.5;
        face.circle(
            MID - 20.0 + 20.0 * i as f32,
            78.0 - 6.0 * phase,
            5.0 + 2.5 * phase,
            WHITE,
            0.5 + 0.5 * phase,
        );
    }
    face
}

/// Ciels de la météo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    ClearDay,
    ClearNight,
    PartlyDay,
    PartlyNight,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
    Offline,
}
impl Sky {
    fn tint(self) -> Tint {
        match self {
            Self::ClearDay => Tint::new([70, 160, 246], [34, 92, 196]),
            Self::PartlyDay => Tint::new([92, 158, 226], [48, 92, 168]),
            Self::ClearNight | Self::PartlyNight => Tint::new([34, 44, 100], [12, 16, 46]),
            Self::Cloudy | Self::Fog => Tint::new([110, 128, 152], [62, 76, 98]),
            Self::Rain => Tint::new([72, 100, 138], [34, 50, 78]),
            Self::Snow => Tint::new([128, 162, 200], [74, 104, 146]),
            Self::Storm => Tint::new([64, 62, 98], [24, 24, 46]),
            Self::Offline => Tint::new([62, 70, 86], [32, 37, 48]),
        }
    }
}
fn cloud(face: &mut Face, [x, y, s]: [f32; 3], rgb: Rgb) {
    face.rounded(
        [x - 28.0 * s, y - 1.0 * s, 56.0 * s, 20.0 * s],
        10.0 * s,
        rgb,
        1.0,
    );
    face.circle(x - 13.0 * s, y - 2.0 * s, 13.0 * s, rgb, 1.0);
    face.circle(x + 8.0 * s, y - 8.0 * s, 17.0 * s, rgb, 1.0);
}
fn sun(face: &mut Face, [x, y, r]: [f32; 3], t: f32) {
    let beat = 1.0 + 0.05 * (t * 2.4).sin();
    face.glow(x, y, r * 3.2, [255, 226, 130], 0.65);
    for i in 0..8 {
        let angle = (i as f32 / 8.0 + t * 0.035) * TAU;
        let (from, to) = (
            r * 1.38,
            r * (1.68 + 0.14 * (t * 2.4 + i as f32 * 0.8).sin()),
        );
        let ray = [
            (x + from * angle.cos(), y + from * angle.sin()),
            (x + to * angle.cos(), y + to * angle.sin()),
        ];
        face.line(&ray, r * 0.24, [255, 214, 92], 1.0);
    }
    face.circle(x, y, r * beat, [255, 208, 70], 1.0);
}
/// Le ciel et sa scène, sans texte. `t` en secondes.
fn scene(sky: Sky, t: f32) -> Face {
    let mut face = Face::tile(sky.tint());
    let drift = 3.0 * (t * 0.9).sin();
    let (pale, grey) = ([246, 249, 255], [196, 208, 226]);
    let stars = |face: &mut Face| {
        for (i, (x, y)) in [
            (24.0, 24.0),
            (112.0, 20.0),
            (122.0, 56.0),
            (20.0, 60.0),
            (84.0, 14.0),
        ]
        .into_iter()
        .enumerate()
        {
            sparkle(
                face,
                x,
                y,
                5.0,
                0.35 + 0.65 * (t * 1.6 + i as f32 * 1.4).sin().powi(2),
            );
        }
    };
    match sky {
        Sky::ClearDay => sun(&mut face, [MID, 45.0, 17.0], t),
        Sky::ClearNight => {
            stars(&mut face);
            face.glow(MID, 44.0, 52.0, [140, 170, 255], 0.30);
            crescent(
                &mut face,
                [MID - 2.0, 45.0 + drift * 0.5, 23.0],
                [255, 240, 196],
                1.0,
            );
        }
        Sky::PartlyDay => {
            sun(&mut face, [92.0, 33.0, 14.0], t);
            cloud(&mut face, [64.0 + drift, 52.0, 0.92], pale);
        }
        Sky::PartlyNight => {
            stars(&mut face);
            crescent(&mut face, [92.0, 33.0, 18.0], [255, 240, 196], 1.0);
            cloud(&mut face, [64.0 + drift, 52.0, 0.92], grey);
        }
        Sky::Cloudy => {
            cloud(&mut face, [90.0 - drift, 36.0, 0.72], grey);
            cloud(&mut face, [66.0 + drift, 49.0, 1.0], pale);
        }
        Sky::Fog => {
            cloud(&mut face, [MID, 32.0, 0.86], pale);
            for i in 0..3 {
                let x = MID + 7.0 * (t * 1.1 + i as f32 * 2.0).sin();
                let half = 36.0 - i as f32 * 6.0;
                let y = 60.0 + i as f32 * 10.0;
                face.line(
                    &[(x - half, y), (x + half, y)],
                    4.5,
                    pale,
                    0.80 - i as f32 * 0.18,
                );
            }
        }
        Sky::Rain => {
            for i in 0..7 {
                let fall = (t * 1.5 + i as f32 * 0.37).fract();
                let x = 42.0 + (i * 37 % 60) as f32 + 5.0 * (1.0 - fall);
                let y = 48.0 + 38.0 * fall;
                face.line(
                    &[(x, y), (x - 2.4, y + 9.0)],
                    3.4,
                    [126, 200, 255],
                    (1.0 - fall).sqrt(),
                );
            }
            cloud(&mut face, [MID + drift * 0.4, 37.0, 1.0], pale);
        }
        Sky::Snow => {
            for i in 0..8 {
                let fall = (t * 0.42 + i as f32 * 0.29).fract();
                let x = 40.0 + (i * 43 % 64) as f32 + 5.0 * (t * 1.7 + i as f32).sin();
                face.circle(x, 48.0 + 40.0 * fall, 3.1, WHITE, (1.0 - fall).sqrt());
            }
            cloud(&mut face, [MID + drift * 0.4, 37.0, 1.0], pale);
        }
        Sky::Storm => {
            // Deux éclairs rapprochés, puis le calme.
            let clock = t.rem_euclid(2.6);
            let flash = [(0.0, 0.16), (0.24, 0.5)]
                .iter()
                .map(|(from, to)| {
                    if clock >= *from {
                        1.0 - part(clock, *from, *to)
                    } else {
                        0.0
                    }
                })
                .fold(0.0, f32::max);
            face.glow(MID, 50.0, 100.0, [200, 200, 255], 0.75 * flash);
            let bolt = [
                (76.0, 48.0),
                (58.0, 72.0),
                (70.0, 72.0),
                (63.0, 92.0),
                (88.0, 65.0),
                (75.0, 65.0),
                (84.0, 48.0),
            ];
            face.polygon(
                &bolt,
                mix([255, 196, 60], WHITE, flash),
                0.75 + 0.25 * flash,
            );
            cloud(
                &mut face,
                [MID + drift * 0.3, 37.0, 1.0],
                mix([150, 156, 186], WHITE, 0.5 * flash),
            );
        }
        Sky::Offline => {
            cloud(&mut face, [MID, 46.0, 1.05], [142, 152, 172]);
            face.line(&[(46.0, 76.0), (100.0, 22.0)], 11.0, sky.tint().top, 1.0);
            face.line(&[(46.0, 76.0), (100.0, 22.0)], 4.5, [214, 222, 236], 1.0);
        }
    }
    face
}
/// Météo : une scène vivante, une grande valeur, une légende. `t` en secondes.
pub fn weather(sky: Sky, value: &str, small: &str, t: f32) -> Face {
    let mut face = scene(sky, t);
    face.shade(74.0, 0.34);
    if small.is_empty() {
        face.text(value, SIDE - 18.0, 40.0, WHITE);
    } else {
        face.text(value, SIDE - 28.0, 35.0, WHITE);
        face.text_in(
            small,
            [MID, SIDE - 10.0, SIDE - 18.0],
            16.0,
            [226, 234, 248],
            1.0,
        );
    }
    face
}

/// Activité du PC : une onde de cardiogramme qui passe, sur l'état mesuré. `t` de 0 à 1.
pub fn activity(label: &str, active: bool, t: f32) -> Face {
    let tint = tints::ACTIVITY;
    let mut face = Face::dark(tint);
    let color = if active { GREEN } else { tint.bright() };
    let beat = [
        (10.0, 58.0),
        (42.0, 58.0),
        (51.0, 44.0),
        (61.0, 58.0),
        (68.0, 58.0),
        (76.0, 22.0),
        (86.0, 88.0),
        (95.0, 58.0),
        (134.0, 58.0),
    ];
    face.line(&beat, 5.0, color, if t < 1.0 { 0.22 } else { 0.95 });
    if t < 1.0 {
        let drawn = crate::face::trace(&beat, ease_in_out(t));
        face.line(&drawn, 5.0, color, 1.0);
        let (x, y) = drawn[drawn.len() - 1];
        face.glow(x, y, 24.0, color, 0.9);
        face.circle(x, y, 4.5, WHITE, 1.0);
    }
    face.text(label, SIDE - 18.0, 22.0, WHITE);
    face
}

#[cfg(test)]
mod tests {
    use super::*;
    fn differs(a: &Face, b: &Face) -> bool {
        a.png().unwrap() != b.png().unwrap()
    }
    #[test]
    fn the_night_starts_from_the_lit_screen_and_loops_without_a_jump() {
        assert!(differs(&saver(0.0, 0.0), &saver(1.0, 0.0)));
        let first = image::load_from_memory(&saver(1.0, 0.0).png().unwrap())
            .unwrap()
            .into_rgb8();
        let last = image::load_from_memory(&saver(1.0, NIGHT_LOOP).png().unwrap())
            .unwrap()
            .into_rgb8();
        let gap = first
            .as_raw()
            .iter()
            .zip(last.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(gap.unwrap() <= 3, "saut de {gap:?} en fin de boucle");
    }
    #[test]
    fn a_camera_key_tells_its_state_apart() {
        assert!(differs(&lenses(0.0, "", 1.0), &lenses(1.0, "", 1.0)));
        let mic = (tints::DISCORD, &icon::MICROPHONE, 1.0);
        assert!(differs(&switch(mic, 0.0, ""), &switch(mic, 1.0, "")));
        assert!(differs(&cut(mic, 0.0, ""), &cut(mic, 1.0, "")));
        assert!(differs(
            &camera_light([0; 3], "", 1.0),
            &camera_light([0, 221, 255], "", 1.0)
        ));
        let turn = |turn| dial(mic, "", "50 %", 0.5, false, turn);
        assert!(differs(&turn(Turn::Up), &turn(Turn::Down)));
    }
    #[test]
    fn every_sky_moves_and_keeps_its_value_readable() {
        for sky in [
            Sky::ClearDay,
            Sky::ClearNight,
            Sky::PartlyDay,
            Sky::PartlyNight,
            Sky::Cloudy,
            Sky::Fog,
            Sky::Rain,
            Sky::Snow,
            Sky::Storm,
        ] {
            assert!(
                differs(
                    &weather(sky, "12°", "Paris", 0.1),
                    &weather(sky, "12°", "Paris", 0.6)
                ),
                "{sky:?}"
            );
        }
    }
    #[test]
    fn text_is_wrapped_and_cut_inside_the_key() {
        let lines = wrap(
            "Allume la lumière du salon et ferme les volets de la chambre",
            17.0,
            120.0,
            2,
        );
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
        assert!(lines.iter().all(|l| Face::text_width(l, 17.0) <= 120.0));
        assert!(wrap("  ", 17.0, 120.0, 2).is_empty());
        assert!(wrap("anticonstitutionnellementverslong", 17.0, 120.0, 3).len() > 1);
    }
    #[test]
    fn a_second_hand_lands_on_its_second() {
        assert!((beat(30, 999) - 0.5).abs() < 0.001);
        assert!(beat(30, 0) < beat(30, 100) && beat(30, 100) < beat(30, 999));
    }
}
