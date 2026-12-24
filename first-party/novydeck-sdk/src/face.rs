//! Faces de touche animées : fonds, anneaux, texte et pictogrammes, dessinés en 144 × 144.
//!
//! Une animation est une suite d'images envoyées à l'hôte, au plus vingt par seconde, puis plus
//! rien : une touche au repos ne coûte rien.
use crate::icon::Icon;
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use std::{
    f32::consts::PI,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathBuilder, Pixmap,
    PixmapPaint, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

pub const SIDE: f32 = crate::SIZE as f32;
/// Les faces se dessinent sur 144 pixels ; `large` les agrandit sans flou pour les bannières.
const ZOOM: u32 = if cfg!(feature = "large") { 4 } else { 1 };
pub(crate) fn enlarge() -> Transform {
    Transform::from_scale(ZOOM as f32, ZOOM as f32)
}
pub const WHITE: Rgb = [255, 255, 255];
pub const MUTED: Rgb = [156, 168, 190];
pub const GREEN: Rgb = [52, 211, 133];
pub const RED: Rgb = [255, 92, 92];
pub const AMBER: Rgb = [255, 190, 64];
pub type Rgb = [u8; 3];

/// Couleurs d'un plugin, celles de son icône : haut et bas du dégradé.
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    pub top: Rgb,
    pub bottom: Rgb,
}
impl Tint {
    pub const fn new(top: Rgb, bottom: Rgb) -> Self {
        Self { top, bottom }
    }
    /// Teinte vive lisible sur un fond presque noir.
    pub fn bright(self) -> Rgb {
        mix(self.top, WHITE, 0.18)
    }
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8)
}
fn color(rgb: Rgb, alpha: f32) -> Color {
    let mut color = Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255);
    color.set_alpha(alpha.clamp(0.0, 1.0));
    color
}
pub(crate) fn solid(rgb: Rgb, alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(rgb, alpha));
    paint.anti_alias = true;
    paint
}

/// Départ rapide, arrivée douce.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Dépasse un peu son but, puis s'y pose.
pub fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (-6.0 * t).exp() * (t * 11.0).cos()
}
/// Portion `from..to` d'une animation, ramenée de 0 à 1.
pub fn part(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// Pictogramme blanc à fond transparent, teint au moment du dessin.
#[derive(Clone)]
pub struct Glyph(Pixmap);
impl Glyph {
    pub fn png(bytes: &[u8]) -> Self {
        Self(Pixmap::decode_png(bytes).expect("pictogramme PNG intégré"))
    }
}

/// Police de Windows, comme le reste de NovyDeck ; police intégrée ailleurs.
fn font() -> &'static FontArc {
    static FONT: OnceLock<FontArc> = OnceLock::new();
    FONT.get_or_init(|| {
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let fonts = std::path::PathBuf::from(windows).join("Fonts");
        ["seguisb.ttf", "segoeui.ttf"]
            .iter()
            .filter_map(|name| std::fs::read(fonts.join(name)).ok())
            .find_map(|bytes| FontArc::try_from_vec(bytes).ok())
            .unwrap_or_else(|| FontArc::try_from_slice(crate::FONT).expect("police intégrée"))
    })
}

pub struct Face {
    pub(crate) pix: Pixmap,
}
impl Face {
    fn empty() -> Self {
        Self {
            pix: Pixmap::new(crate::SIZE * ZOOM, crate::SIZE * ZOOM).expect("taille de touche"),
        }
    }
    fn vertical(top: Rgb, bottom: Rgb) -> Self {
        let mut face = Self::empty();
        let paint = Paint {
            shader: LinearGradient::new(
                Point::from_xy(SIDE * 0.35, 0.0),
                Point::from_xy(SIDE * 0.65, SIDE),
                vec![
                    GradientStop::new(0.0, color(top, 1.0)),
                    GradientStop::new(1.0, color(bottom, 1.0)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .expect("dégradé"),
            ..Paint::default()
        };
        face.fill_all(&paint);
        face
    }
    /// Fond plein aux couleurs du plugin : une commande.
    pub fn tile(tint: Tint) -> Self {
        Self::vertical(mix(tint.top, WHITE, 0.08), tint.bottom)
    }
    /// Fond presque noir, à peine éclairé par la couleur du plugin : une valeur en direct.
    pub fn dark(tint: Tint) -> Self {
        let mut face = Self::vertical(
            mix(tint.top, [10, 12, 18], 0.86),
            mix(tint.bottom, [6, 7, 11], 0.9),
        );
        face.glow(SIDE / 2.0, SIDE * 0.44, SIDE * 0.62, tint.top, 0.20);
        face
    }
    pub fn plain(rgb: Rgb) -> Self {
        Self::vertical(rgb, rgb)
    }
    fn fill_all(&mut self, paint: &Paint) {
        let whole = Rect::from_xywh(0.0, 0.0, SIDE, SIDE).expect("touche");
        self.pix.fill_rect(whole, paint, enlarge(), None);
    }
    /// Halo doux centré.
    pub fn glow(&mut self, cx: f32, cy: f32, radius: f32, rgb: Rgb, alpha: f32) {
        if alpha <= 0.0 || radius <= 0.5 {
            return;
        }
        let centre = Point::from_xy(cx, cy);
        let shader = RadialGradient::new(
            centre,
            centre,
            radius,
            vec![
                GradientStop::new(0.0, color(rgb, alpha)),
                GradientStop::new(0.45, color(rgb, alpha * 0.42)),
                GradientStop::new(1.0, color(rgb, 0.0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let Some(shader) = shader {
            self.fill_all(&Paint {
                shader,
                ..Paint::default()
            });
        }
    }
    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: Rgb, alpha: f32) {
        if radius <= 0.0 || alpha <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            self.pix.fill_path(
                &path,
                &solid(rgb, alpha),
                FillRule::Winding,
                enlarge(),
                None,
            );
        }
    }
    pub fn rounded(&mut self, at: [f32; 4], radius: f32, rgb: Rgb, alpha: f32) {
        let [x, y, w, h] = at;
        if w <= 0.0 || h <= 0.0 || alpha <= 0.0 {
            return;
        }
        if let Some(path) = rounded_path(x, y, w, h, radius.min(w / 2.0).min(h / 2.0)) {
            self.pix.fill_path(
                &path,
                &solid(rgb, alpha),
                FillRule::Winding,
                enlarge(),
                None,
            );
        }
    }
    pub fn polygon(&mut self, points: &[(f32, f32)], rgb: Rgb, alpha: f32) {
        let mut path = PathBuilder::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        if let Some(path) = path.finish() {
            self.pix.fill_path(
                &path,
                &solid(rgb, alpha),
                FillRule::Winding,
                enlarge(),
                None,
            );
        }
    }
    /// Ligne brisée à bouts ronds.
    pub fn line(&mut self, points: &[(f32, f32)], width: f32, rgb: Rgb, alpha: f32) {
        if points.len() < 2 || alpha <= 0.0 {
            return;
        }
        let mut path = PathBuilder::new();
        path.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
        if let Some(path) = path.finish() {
            self.stroke(&path, width, rgb, alpha);
        }
    }
    fn stroke(&mut self, path: &tiny_skia::Path, width: f32, rgb: Rgb, alpha: f32) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pix
            .stroke_path(path, &solid(rgb, alpha), &stroke, enlarge(), None);
    }
    /// Arc de cercle ; 0° en haut, sens des aiguilles d'une montre.
    pub fn arc(
        &mut self,
        [cx, cy, radius]: [f32; 3],
        from: f32,
        sweep: f32,
        width: f32,
        rgb: Rgb,
        alpha: f32,
    ) {
        if sweep.abs() < 0.2 {
            return;
        }
        let steps = (sweep.abs() / 4.0).ceil().max(2.0) as usize;
        let points: Vec<_> = (0..=steps)
            .map(|i| {
                let angle = (from + sweep * i as f32 / steps as f32 - 90.0) * PI / 180.0;
                (cx + radius * angle.cos(), cy + radius * angle.sin())
            })
            .collect();
        self.line(&points, width, rgb, alpha);
    }
    /// Jauge circulaire ouverte en bas, avec une pointe lumineuse.
    pub fn gauge(&mut self, value: f32, rgb: Rgb) {
        let ring = [SIDE / 2.0, SIDE * 0.47, SIDE * 0.375];
        let value = value.clamp(0.0, 1.0);
        self.arc(ring, -135.0, 270.0, 10.0, WHITE, 0.10);
        if value > 0.0 {
            self.arc(ring, -135.0, (270.0 * value).max(0.5), 10.0, rgb, 1.0);
            let angle = (-135.0 + 270.0 * value - 90.0) * PI / 180.0;
            let (x, y) = (
                ring[0] + ring[2] * angle.cos(),
                ring[1] + ring[2] * angle.sin(),
            );
            self.glow(x, y, 16.0, rgb, 0.75);
            self.circle(x, y, 3.0, WHITE, 0.95);
        }
    }
    /// Anneau complet qui se remplit depuis le haut.
    pub fn ring(&mut self, value: f32, rgb: Rgb) {
        let ring = [SIDE / 2.0, SIDE / 2.0, SIDE * 0.425];
        let value = value.clamp(0.0, 1.0);
        self.arc(ring, 0.0, 360.0, 7.0, WHITE, 0.10);
        if value > 0.0 {
            self.arc(ring, 0.0, 360.0 * value, 7.0, rgb, 1.0);
            let angle = (360.0 * value - 90.0) * PI / 180.0;
            let (x, y) = (
                ring[0] + ring[2] * angle.cos(),
                ring[1] + ring[2] * angle.sin(),
            );
            self.glow(x, y, 14.0, rgb, 0.8);
            self.circle(x, y, 2.6, WHITE, 0.95);
        }
    }
    pub fn text_width(text: &str, px: f32) -> f32 {
        let font = font().as_scaled(PxScale::from(px));
        text.chars().map(|c| font.h_advance(font.glyph_id(c))).sum()
    }
    /// Texte centré en `cx`, posé sur `baseline`, réduit s'il dépasse `room`.
    pub fn text_in(
        &mut self,
        text: &str,
        [cx, baseline, room]: [f32; 3],
        px: f32,
        rgb: Rgb,
        alpha: f32,
    ) {
        if alpha <= 0.0 || text.is_empty() {
            return;
        }
        let px = px * (room / Self::text_width(text, px).max(1.0)).min(1.0) * ZOOM as f32;
        let (cx, baseline) = (cx * ZOOM as f32, baseline * ZOOM as f32);
        let font = font();
        let scaled = font.as_scaled(PxScale::from(px));
        let mut x = cx - Self::text_width(text, px) / 2.0;
        let side = (crate::SIZE * ZOOM) as i32;
        let data = self.pix.data_mut();
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            let glyph = id.with_scale_and_position(scaled.scale(), point(x, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if (0..side).contains(&px) && (0..side).contains(&py) {
                        let i = (py * side + px) as usize * 4;
                        let c = coverage.clamp(0.0, 1.0) * alpha.min(1.0);
                        for (channel, ink) in data[i..i + 3].iter_mut().zip(rgb) {
                            *channel = (f32::from(*channel) * (1.0 - c) + f32::from(ink) * c) as u8;
                        }
                    }
                });
            }
            x += scaled.h_advance(id);
        }
    }
    pub fn text(&mut self, text: &str, baseline: f32, px: f32, rgb: Rgb) {
        self.text_in(text, [SIDE / 2.0, baseline, SIDE - 14.0], px, rgb, 1.0);
    }
    /// Pictogramme centré, `size` pixels de côté, tourné de `angle` degrés.
    pub fn glyph(
        &mut self,
        glyph: &Glyph,
        [cx, cy, size]: [f32; 3],
        angle: f32,
        rgb: Rgb,
        alpha: f32,
    ) {
        if size < 1.0 || alpha <= 0.0 {
            return;
        }
        let mut image = glyph.0.clone();
        if rgb != WHITE {
            for pixel in image.pixels_mut() {
                let a = pixel.alpha();
                let tint = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
                if let Some(tinted) = tiny_skia::PremultipliedColorU8::from_rgba(
                    tint(rgb[0]),
                    tint(rgb[1]),
                    tint(rgb[2]),
                    a,
                ) {
                    *pixel = tinted;
                }
            }
        }
        let own = image.width() as f32;
        // Une forte réduction directe scintille : on la prépare par moitiés.
        let mut scale = size * ZOOM as f32 / own;
        while scale < 0.5 {
            let half = image.width() / 2;
            let Some(mut smaller) = Pixmap::new(half, half) else {
                break;
            };
            smaller.draw_pixmap(
                0,
                0,
                image.as_ref(),
                &bilinear(1.0),
                Transform::from_scale(0.5, 0.5),
                None,
            );
            image = smaller;
            scale *= 2.0;
        }
        let middle = image.width() as f32 / 2.0;
        let place = Transform::from_translate(-middle, -middle)
            .post_scale(scale, scale)
            .post_rotate(angle)
            .post_translate(cx * ZOOM as f32, cy * ZOOM as f32);
        self.pix
            .draw_pixmap(0, 0, image.as_ref(), &bilinear(alpha), place, None);
    }
    /// Image PNG ou JPEG (une pochette) qui remplit la touche.
    pub fn picture(&mut self, image: &image::RgbaImage, zoom: f32) {
        let mut source = Pixmap::new(image.width(), image.height()).expect("image non vide");
        for (target, pixel) in source.pixels_mut().iter_mut().zip(image.pixels()) {
            let [r, g, b, a] = pixel.0;
            *target = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
        }
        let scale = SIDE / image.width().min(image.height()) as f32 * zoom;
        let place = Transform::from_translate(
            -(image.width() as f32) / 2.0,
            -(image.height() as f32) / 2.0,
        )
        .post_scale(scale, scale)
        .post_translate(SIDE / 2.0, SIDE / 2.0)
        .post_concat(enlarge());
        self.pix
            .draw_pixmap(0, 0, source.as_ref(), &bilinear(1.0), place, None);
    }
    /// Assombrit tout ; `amount` à 1 donne du noir.
    pub fn dim(&mut self, amount: f32) {
        self.fill_all(&solid([0, 0, 0], amount));
    }
    /// Voile qui descend vers le bas, pour lire un texte posé sur une photo.
    pub fn shade(&mut self, from: f32, alpha: f32) {
        let shader = LinearGradient::new(
            Point::from_xy(0.0, from),
            Point::from_xy(0.0, SIDE),
            vec![
                GradientStop::new(0.0, color([0, 0, 0], 0.0)),
                GradientStop::new(0.6, color([0, 0, 0], alpha)),
                GradientStop::new(1.0, color([0, 0, 0], alpha)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let Some(shader) = shader {
            self.fill_all(&Paint {
                shader,
                ..Paint::default()
            });
        }
    }
    /// Superpose une autre face.
    pub fn blend(&mut self, other: &Face, alpha: f32) {
        self.pix.draw_pixmap(
            0,
            0,
            other.pix.as_ref(),
            &bilinear(alpha),
            Transform::identity(),
            None,
        );
    }
    /// Coche ou croix tracée au fur et à mesure.
    pub fn verdict(&mut self, ok: bool, [cx, cy, size]: [f32; 3], drawn: f32, alpha: f32) {
        let s = size / 2.0;
        self.circle(cx, cy, size * 0.78, if ok { GREEN } else { RED }, alpha);
        let width = size * 0.16;
        if ok {
            let path = [(-0.5, 0.05), (-0.12, 0.42), (0.56, -0.38)];
            let points = trace(&path.map(|(x, y)| (cx + x * s, cy + y * s)), drawn);
            self.line(&points, width, WHITE, alpha);
        } else {
            for (i, path) in [
                [(-0.42, -0.42), (0.42, 0.42)],
                [(0.42, -0.42), (-0.42, 0.42)],
            ]
            .iter()
            .enumerate()
            {
                let points = trace(
                    &path.map(|(x, y)| (cx + x * s, cy + y * s)),
                    part(drawn, i as f32 * 0.5, 0.5 + i as f32 * 0.5),
                );
                self.line(&points, width, WHITE, alpha);
            }
        }
    }
    pub fn png(&self) -> Result<Vec<u8>, String> {
        self.pix.encode_png().map_err(|e| e.to_string())
    }
}
fn bilinear(opacity: f32) -> PixmapPaint {
    PixmapPaint {
        opacity: opacity.clamp(0.0, 1.0),
        quality: tiny_skia::FilterQuality::Bilinear,
        ..PixmapPaint::default()
    }
}
fn rounded_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.quad_to(x + w, y, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.quad_to(x + w, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.quad_to(x, y + h, x, y + h - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}
/// Début d'une ligne brisée, sur la fraction `drawn` de sa longueur.
pub fn trace(points: &[(f32, f32)], drawn: f32) -> Vec<(f32, f32)> {
    let length = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let total: f32 = points.windows(2).map(|w| length(w[0], w[1])).sum();
    let mut left = total * drawn.clamp(0.0, 1.0);
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let here = length(w[0], w[1]);
        if left <= 0.0 {
            break;
        }
        let t = (left / here.max(0.001)).min(1.0);
        out.push((
            w[0].0 + (w[1].0 - w[0].0) * t,
            w[0].1 + (w[1].1 - w[0].1) * t,
        ));
        left -= here;
    }
    out
}

/// Réponse à un appui : l'icône rebondit, une onde part du centre, puis une coche ou une croix.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    at: Instant,
    /// `None` tant que la réponse n'est pas connue.
    pub ok: Option<bool>,
}
pub const PRESS: Duration = Duration::from_millis(900);
/// Mouvement propre à une icône pendant l'appui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Pop,
    /// Un tour complet.
    Spin,
    /// Sort d'un côté et revient par l'autre.
    Left,
    Right,
    /// Se balance, comme une cloche.
    Swing,
}
impl Press {
    pub fn new(ok: Option<bool>) -> Self {
        Self {
            at: Instant::now(),
            ok,
        }
    }
    pub fn progress(self) -> f32 {
        self.at.elapsed().as_secs_f32() / PRESS.as_secs_f32()
    }
    pub fn done(self) -> bool {
        self.at.elapsed() >= PRESS
    }
}
/// Icône d'une commande à l'instant `t` d'un appui (0 à 1) ; au repos pour `None`.
pub fn command(
    tint: Tint,
    glyph: &Glyph,
    motion: Motion,
    press: Option<(f32, Option<bool>)>,
) -> Face {
    let mut face = Face::tile(tint);
    let middle = SIDE / 2.0;
    let size = SIDE * 0.60;
    let Some((t, ok)) = press else {
        face.glyph(glyph, [middle, middle, size], 0.0, WHITE, 1.0);
        return face;
    };
    wave(&mut face, t);
    let bounce = 1.0 + 0.16 * (1.0 - t).powi(2) * (t * 13.0).cos();
    let (mut x, mut angle, mut alpha) = (middle, 0.0, 1.0);
    match motion {
        Motion::Pop => {}
        Motion::Spin => angle = 360.0 * ease_in_out(part(t, 0.0, 0.7)),
        Motion::Swing => angle = 20.0 * (1.0 - t).powi(2) * (t * 26.0).sin(),
        Motion::Left | Motion::Right => {
            let way = if motion == Motion::Right { 1.0 } else { -1.0 };
            let out = part(t, 0.0, 0.28);
            if out < 1.0 {
                x += way * SIDE * 0.75 * out * out;
                alpha = 1.0 - out * out;
            } else {
                let back = spring(part(t, 0.28, 0.85));
                x -= way * SIDE * 0.75 * (1.0 - back);
                alpha = part(t, 0.28, 0.45);
            }
        }
    }
    face.glyph(glyph, [x, middle, size * bounce], angle, WHITE, alpha);
    answer(&mut face, t, ok);
    face
}
/// Même commande, avec une icône dont les traits bougent ; `play` anime l'icône seule.
pub fn command_icon(
    tint: Tint,
    icon: &Icon,
    play: f32,
    press: Option<(f32, Option<bool>)>,
) -> Face {
    let mut face = Face::tile(tint);
    let middle = SIDE / 2.0;
    let mut size = SIDE * 0.60;
    if let Some((t, _)) = press {
        wave(&mut face, t);
        size *= 1.0 + 0.12 * (1.0 - t).powi(2) * (t * 13.0).cos();
    }
    face.icon(icon, [middle, middle, size], WHITE, play);
    if let Some((t, ok)) = press {
        answer(&mut face, t, ok);
    }
    face
}
/// Onde qui part du centre à l'appui.
fn wave(face: &mut Face, t: f32) {
    let middle = SIDE / 2.0;
    let wave = ease_out(part(t, 0.0, 0.55));
    face.glow(middle, middle, SIDE * 0.75, WHITE, 0.34 * (1.0 - wave));
    if wave < 1.0 {
        let ring = [middle, middle, SIDE * (0.22 + 0.42 * wave)];
        face.arc(
            ring,
            0.0,
            360.0,
            6.0 * (1.0 - wave) + 1.0,
            WHITE,
            0.55 * (1.0 - wave),
        );
    }
}
/// Coche ou croix dans le coin, quand la réponse est connue.
fn answer(face: &mut Face, t: f32, ok: Option<bool>) {
    if let Some(ok) = ok {
        let shown = part(t, 0.12, 0.30) * (1.0 - part(t, 0.88, 1.0));
        let grown = spring(part(t, 0.12, 0.60));
        let at = [SIDE * 0.77, SIDE * 0.77, SIDE * 0.24 * grown];
        face.verdict(ok, at, ease_out(part(t, 0.28, 0.60)), shown);
    }
}

/// Valeur affichée qui rejoint la vraie sans à-coup.
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    from: f32,
    to: f32,
    at: Instant,
    over: Duration,
}
impl Smooth {
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            at: Instant::now(),
            over: Duration::from_millis(700),
        }
    }
    /// Même glissement, plus court ou plus long : une mesure en direct doit arriver vite.
    pub fn over(self, over: Duration) -> Self {
        Self { over, ..self }
    }
    pub fn set(&mut self, value: f32) {
        if (value - self.to).abs() > f32::EPSILON {
            *self = Self {
                from: self.now(),
                to: value,
                at: Instant::now(),
                ..*self
            };
        }
    }
    pub fn now(&self) -> f32 {
        let t = self.at.elapsed().as_secs_f32() / self.over.as_secs_f32();
        self.from + (self.to - self.from) * ease_in_out(t)
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn moving(&self) -> bool {
        (self.to - self.from).abs() > f32::EPSILON && self.at.elapsed() < self.over
    }
}

/// Animations de Windows coupées par l'utilisateur : les touches restent fixes elles aussi.
pub fn motion() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
        };
        let mut on: i32 = 1;
        // SAFETY: Windows writes one BOOL into a valid local variable.
        let read = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0)
        };
        read == 0 || on != 0
    }
    #[cfg(not(windows))]
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    const TINT: Tint = Tint::new([40, 110, 220], [24, 52, 140]);

    #[test]
    fn faces_are_full_size_opaque_png() {
        let mut face = Face::dark(TINT);
        face.gauge(0.42, TINT.bright());
        face.text("42 %", 84.0, 34.0, WHITE);
        let image = image::load_from_memory(&face.png().unwrap())
            .unwrap()
            .into_rgba8();
        assert_eq!(image.dimensions(), (crate::SIZE, crate::SIZE));
        assert!(image.pixels().all(|p| p[3] == 255));
        assert!(image.pixels().any(|p| p[0] > 240 && p[1] > 240));
    }
    #[test]
    fn a_press_moves_then_comes_back_to_rest() {
        let glyph = {
            let mut face = Face::empty();
            face.circle(72.0, 72.0, 50.0, WHITE, 1.0);
            Glyph(face.pix)
        };
        for motion in [
            Motion::Pop,
            Motion::Spin,
            Motion::Left,
            Motion::Right,
            Motion::Swing,
        ] {
            let rest = command(TINT, &glyph, motion, None).png().unwrap();
            let middle = command(TINT, &glyph, motion, Some((0.2, Some(true))))
                .png()
                .unwrap();
            assert_ne!(rest, middle, "{motion:?}");
            let last = command(TINT, &glyph, motion, Some((1.0, Some(true))));
            let rest = command(TINT, &glyph, motion, None);
            let far = last
                .pix
                .data()
                .iter()
                .zip(rest.pix.data())
                .filter(|(a, b)| a.abs_diff(**b) > 40)
                .count();
            assert!(far < 700, "{motion:?} finit loin du repos : {far}");
        }
    }
    #[test]
    fn a_line_is_traced_by_length() {
        let points = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(trace(&points, 0.5), [(0.0, 0.0), (10.0, 0.0)]);
        assert_eq!(trace(&points, 1.0).last(), Some(&(10.0, 10.0)));
        assert_eq!(trace(&points, 0.0), [(0.0, 0.0)]);
    }
    #[test]
    fn a_smooth_value_starts_where_it_was() {
        let mut value = Smooth::new(0.2);
        assert!(!value.moving());
        value.set(0.8);
        assert!(value.now() < 0.3 && value.moving());
        assert_eq!(value.target(), 0.8);
    }
}
