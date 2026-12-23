//! La fenêtre qui couvre un écran. Elle se ferme comme un vieux téléviseur : l'image s'écrase en
//! une ligne, la ligne se rétracte, puis il n'y a plus que du noir. En option, une nuit étoilée
//! ou l'heure, toujours en mouvement et peu lumineuses, pour ne marquer aucun pixel.
use super::Screen;
use novydeck_sdk::face::{ease_in_out, ease_out, motion, part};
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Globalization::{GetTimeFormatEx, TIME_NOSECONDS},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

/// Ce que montre un écran protégé.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Black,
    Night,
    Clock,
}
impl Look {
    pub fn parse(settings: &serde_json::Value) -> Self {
        match settings["look"].as_str() {
            Some("night") => Self::Night,
            Some("clock") => Self::Clock,
            _ => Self::Black,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub close_on_move: bool,
    pub keep_focus: bool,
    pub look: Look,
}

const SQUASH: f32 = 0.26;
const LINE: f32 = 0.30;
const REOPEN: f32 = 0.24;
const TIMER: usize = 1;
/// Mouvement minimal de la souris, en pixels : un tremblement ne découvre pas l'écran.
const NUDGE: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Opening,
    Resting,
    Closing,
}
struct State {
    style: Style,
    size: (i32, i32),
    phase: Phase,
    since: Instant,
    mouse: Option<(i32, i32)>,
    cursor_hidden: bool,
    closing: Arc<AtomicBool>,
    scene: Scene,
}
thread_local! {
    // Chaque écran a sa fenêtre, chaque fenêtre a son fil d'exécution.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Laisse voir une bande au centre ; `open` à 0 couvre tout, à 1 découvre tout.
unsafe fn aperture(hwnd: HWND, (w, h): (i32, i32), open: f32) {
    if open <= 0.0 {
        SetWindowRgn(hwnd, null_mut(), 1);
        return;
    }
    let half = (h as f32 * open.min(1.0) / 2.0).ceil() as i32;
    let region = CreateRectRgn(0, 0, w, h);
    let hole = CreateRectRgn(0, h / 2 - half, w, h / 2 + half);
    CombineRgn(region, region, hole, RGN_DIFF);
    DeleteObject(hole);
    // Windows devient propriétaire de `region`.
    SetWindowRgn(hwnd, region, 1);
}
unsafe fn fill(dc: HDC, [x, y, w, h]: [i32; 4], rgb: [u8; 3]) {
    let brush = CreateSolidBrush(colorref(rgb));
    let rect = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    FillRect(dc, &rect, brush);
    DeleteObject(brush);
}
fn colorref([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
}
/// La ligne lumineuse d'un tube qui s'éteint. `t` de 0 à 1.
unsafe fn line(hwnd: HWND, (w, h): (i32, i32), t: f32) {
    let dc = GetDC(hwnd);
    let thick = (h / 270).max(3);
    let y = h / 2 - thick / 2;
    fill(dc, [0, y, w, thick], [0, 0, 0]);
    let long = (w as f32 * (1.0 - ease_in_out(part(t, 0.0, 0.85)))) as i32;
    let light = 1.0 - part(t, 0.7, 1.0);
    if long > 0 && t < 1.0 {
        let rgb = [205.0, 228.0, 255.0].map(|c: f32| (c * light) as u8);
        fill(dc, [(w - long) / 2, y, long, thick], rgb);
    }
    ReleaseDC(hwnd, dc);
}
/// Image suivante ; renvoie `true` quand la fenêtre doit disparaître.
unsafe fn animate(hwnd: HWND, state: &mut State) -> bool {
    let t = state.since.elapsed().as_secs_f32();
    match state.phase {
        Phase::Opening => {
            if t < SQUASH {
                aperture(hwnd, state.size, 1.0 - (t / SQUASH).powi(2));
            } else {
                aperture(hwnd, state.size, 0.0);
                let done = (t - SQUASH) / LINE;
                line(hwnd, state.size, done);
                if done >= 1.0 {
                    state.phase = Phase::Resting;
                    state.since = Instant::now();
                    KillTimer(hwnd, TIMER);
                    if let Some(period) = state.scene.period() {
                        SetTimer(hwnd, TIMER, period, None);
                    }
                }
            }
            false
        }
        Phase::Resting => {
            let dc = GetDC(hwnd);
            state.scene.draw(dc, state.size, t);
            ReleaseDC(hwnd, dc);
            false
        }
        Phase::Closing => {
            aperture(hwnd, state.size, ease_out(t / REOPEN));
            t >= REOPEN
        }
    }
}
/// Découvre l'écran ; un second appel ne change rien.
unsafe fn leave(hwnd: HWND) {
    let destroy = with(|state| {
        if state.phase == Phase::Closing {
            return false;
        }
        state.closing.store(true, Ordering::Release);
        if std::mem::take(&mut state.cursor_hidden) {
            ShowCursor(1);
        }
        state.phase = Phase::Closing;
        state.since = Instant::now();
        !motion() || SetTimer(hwnd, TIMER, 10, None) == 0
    });
    if destroy.unwrap_or(true) {
        DestroyWindow(hwnd);
    }
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        | WM_CLOSE => {
            leave(hwnd);
            0
        }
        WM_MOUSEACTIVATE if with(|s| s.style.keep_focus).unwrap_or(false) => MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => {
            // Windows envoie aussi ce message quand la fenêtre passe sous une souris immobile.
            let at = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32);
            let moved = with(|state| {
                let first = *state.mouse.get_or_insert(at);
                state.style.close_on_move
                    && ((at.0 - first.0).abs() >= NUDGE || (at.1 - first.1).abs() >= NUDGE)
            });
            if moved == Some(true) {
                leave(hwnd);
            }
            0
        }
        WM_TIMER => {
            if with(|state| animate(hwnd, state)) == Some(true) {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_PAINT => {
            let done = DefWindowProcW(hwnd, msg, w, l);
            with(|state| state.scene.forget());
            done
        }
        WM_DESTROY => {
            with(|state| {
                state.closing.store(true, Ordering::Release);
                if std::mem::take(&mut state.cursor_hidden) {
                    ShowCursor(1);
                }
            });
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
/// Couvre un écran jusqu'à un appui, un clic ou une fermeture demandée par le plugin.
pub fn window(
    screen: Screen,
    style: Style,
    closing: Arc<AtomicBool>,
    tx: mpsc::Sender<Result<isize, &'static str>>,
) {
    // SAFETY: every handle is created, used and released on this thread, and structures passed
    // to Windows outlive the calls that read them.
    unsafe {
        let class: Vec<u16> = "NovyDeckOledSaver\0".encode_utf16().collect();
        let cls = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            lpszClassName: class.as_ptr(),
            hbrBackground: GetStockObject(BLACK_BRUSH),
            ..zeroed()
        };
        RegisterClassW(&cls);
        let r = screen.rect;
        let size = (r.right - r.left, r.bottom - r.top);
        let animated = motion();
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                style,
                size,
                phase: Phase::Opening,
                since: Instant::now(),
                mouse: None,
                cursor_hidden: false,
                closing,
                scene: Scene::new(style.look),
            })
        });
        let keep = style.keep_focus;
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if keep { WS_EX_NOACTIVATE } else { 0 };
        let hwnd = CreateWindowExW(
            ex,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            r.left,
            r.top,
            size.0,
            size.1,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            let _ = tx.send(Err("WINDOW_CREATE_FAILED"));
            return;
        }
        if animated {
            aperture(hwnd, size, 1.0);
        }
        if keep {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let flags = SWP_SHOWWINDOW | if keep { SWP_NOACTIVATE } else { 0 };
        if SetWindowPos(hwnd, HWND_TOPMOST, r.left, r.top, size.0, size.1, flags) == 0 {
            DestroyWindow(hwnd);
            let _ = tx.send(Err("WINDOW_POSITION_FAILED"));
            return;
        }
        ShowCursor(0);
        with(|state| {
            state.cursor_hidden = true;
            state.since = Instant::now();
        });
        if !keep {
            SetForegroundWindow(hwnd);
        }
        // Sans animations de Windows, ou sans minuterie, l'écran est noir tout de suite.
        if !animated || SetTimer(hwnd, TIMER, 10, None) == 0 {
            aperture(hwnd, size, 0.0);
            with(|state| {
                state.phase = Phase::Resting;
                if let Some(period) = state.scene.period() {
                    SetTimer(hwnd, TIMER, period, None);
                }
            });
        }
        let _ = tx.send(Ok(hwnd as isize));
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

struct Star {
    x: i32,
    y: i32,
    size: i32,
    born: f32,
    life: f32,
}
/// Petit générateur : seule la place des étoiles en dépend.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}
struct Scene {
    look: Look,
    dice: Dice,
    stars: Vec<Star>,
    moon: Option<(Vec<u32>, i32)>,
    moon_at: Option<(i32, i32)>,
    text: String,
    text_at: [i32; 4],
    text_since: f32,
    text_shade: u8,
}
impl Scene {
    fn new(look: Look) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        Self {
            look,
            dice: Dice(seed | 1),
            stars: Vec::new(),
            moon: None,
            moon_at: None,
            text: String::new(),
            text_at: [0; 4],
            text_since: 0.0,
            text_shade: 0,
        }
    }
    /// Millisecondes entre deux images ; aucune quand l'écran reste noir.
    fn period(&self) -> Option<u32> {
        match self.look {
            Look::Black => None,
            Look::Night => Some(50),
            Look::Clock => Some(100),
        }
    }
    /// Windows a repeint le fond : tout est à redessiner.
    fn forget(&mut self) {
        self.moon_at = None;
        self.text_shade = 0;
    }
    unsafe fn draw(&mut self, dc: HDC, size: (i32, i32), t: f32) {
        match self.look {
            Look::Black => {}
            Look::Night => self.night(dc, size, t),
            Look::Clock => self.clock(dc, size, t),
        }
    }
    unsafe fn night(&mut self, dc: HDC, (w, h): (i32, i32), t: f32) {
        // La lune dérive sans jamais repasser deux fois au même rythme.
        let radius = h.min(w) as f32 / 14.0;
        let (sprite, side) = self.moon.get_or_insert_with(|| {
            let side = (radius * 4.4) as i32;
            (moon(side, radius), side)
        });
        let side = *side;
        let turn = |period: f32| (t * std::f32::consts::TAU / period).sin();
        let at = (
            (w as f32 * (0.5 + 0.30 * turn(1260.0))) as i32 - side / 2,
            (h as f32 * (0.42 + 0.20 * turn(870.0))) as i32 - side / 2,
        );
        // La lune s'éclaire doucement, puis n'est redessinée que quand elle bouge.
        let rise = (t / 1.6).clamp(0.0, 1.0);
        if rise < 1.0 {
            self.moon_at = None;
            blit(dc, at, side, &dimmed(sprite, rise * rise));
        } else if self.moon_at != Some(at) {
            self.moon_at = Some(at);
            blit(dc, at, side, sprite);
        }
        let wanted = ((w * h) as usize / 46_000).clamp(12, 110);
        while self.stars.len() < wanted {
            let star = self.star((w, h), t, side, true);
            self.stars.push(star);
        }
        for i in 0..self.stars.len() {
            let star = &self.stars[i];
            let age = (t - star.born) / star.life;
            if age < 0.0 {
                continue;
            }
            let glow = if age >= 1.0 {
                0.0
            } else {
                let twinkle = 0.72 + 0.28 * ((t - star.born) * 2.6).sin();
                (age * std::f32::consts::PI).sin() * twinkle * 0.85
            };
            blit(
                dc,
                (star.x, star.y),
                star.size * 2 + 1,
                &sparkle(star.size, glow),
            );
            if age >= 1.0 {
                self.stars[i] = self.star((w, h), t, side, false);
            }
        }
    }
    /// Nouvelle étoile, jamais sur la lune ni sur le chemin qu'elle va suivre bientôt.
    fn star(&mut self, (w, h): (i32, i32), t: f32, moon: i32, first: bool) -> Star {
        let size = 3 + (self.dice.roll().powi(3) * 10.0 * h as f32 / 1080.0) as i32;
        let (mx, my) = self.moon_at.unwrap_or((w / 2, h / 2));
        let mut at = (0, 0);
        for _ in 0..12 {
            at = (
                (self.dice.roll() * (w - size * 2) as f32) as i32,
                (self.dice.roll() * (h - size * 2) as f32) as i32,
            );
            let near = |p: i32, m: i32| p > m - 40 && p < m + moon + 40;
            if !(near(at.0, mx) && near(at.1, my)) {
                break;
            }
        }
        let life = 5.0 + 7.0 * self.dice.roll();
        // Au début, elles apparaissent une à une.
        let wait = if first {
            6.0 * self.dice.roll()
        } else {
            0.5 * self.dice.roll()
        };
        Star {
            x: at.0,
            y: at.1,
            size,
            born: t + wait,
            life,
        }
    }
    unsafe fn clock(&mut self, dc: HDC, (w, h): (i32, i32), t: f32) {
        let now = time_text();
        if now != self.text {
            // Chaque minute, l'heure change de place.
            let [x, y, tw, th] = self.text_at;
            fill(dc, [x, y, tw, th], [0, 0, 0]);
            self.text = now;
            self.text_since = t;
            self.text_shade = 0;
            let box_h = h.min(w) / 5;
            let box_w = box_h * 4;
            self.text_at = [
                (self.dice.roll() * (w - box_w).max(0) as f32) as i32,
                (self.dice.roll() * (h - box_h).max(0) as f32) as i32,
                box_w,
                box_h,
            ];
        }
        let shade = (ease_in_out((t - self.text_since) / 1.6) * 118.0) as u8;
        if shade == self.text_shade {
            return;
        }
        self.text_shade = shade;
        let [x, y, tw, th] = self.text_at;
        let face: Vec<u16> = "Segoe UI Light\0".encode_utf16().collect();
        let font = CreateFontW(
            -(th * 3 / 4),
            0,
            0,
            0,
            FW_LIGHT as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            face.as_ptr(),
        );
        let old = SelectObject(dc, font);
        SetBkMode(dc, OPAQUE as i32);
        SetBkColor(dc, 0);
        SetTextColor(
            dc,
            colorref([shade, shade, (u32::from(shade) * 11 / 10) as u8]),
        );
        let mut text: Vec<u16> = self.text.encode_utf16().collect();
        let mut rect = RECT {
            left: x,
            top: y,
            right: x + tw,
            bottom: y + th,
        };
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
        DrawTextW(dc, text.as_mut_ptr(), text.len() as i32, &mut rect, flags);
        SelectObject(dc, old);
        DeleteObject(font);
    }
}
/// L'heure au format choisi dans Windows, sans les secondes.
fn time_text() -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: the buffer is valid and its length is given; the other pointers may be null.
    let len = unsafe {
        GetTimeFormatEx(
            null(),
            TIME_NOSECONDS,
            null(),
            null(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    String::from_utf16_lossy(&buffer[..(len.max(1) - 1) as usize])
}
unsafe fn blit(dc: HDC, (x, y): (i32, i32), side: i32, pixels: &[u32]) {
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: side,
        // Négatif : la première ligne est en haut.
        biHeight: -side,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..zeroed()
    };
    let lines = side as u32;
    SetDIBitsToDevice(
        dc,
        x,
        y,
        lines,
        lines,
        0,
        0,
        0,
        lines,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
    );
}
fn pixel(rgb: [f32; 3], light: f32) -> u32 {
    let [r, g, b] = rgb.map(|c| (c * light).clamp(0.0, 255.0) as u32);
    r << 16 | g << 8 | b
}
/// Étoile à quatre branches, noire sur ses bords : elle s'efface d'elle-même.
fn sparkle(size: i32, glow: f32) -> Vec<u32> {
    let side = size * 2 + 1;
    let reach = size as f32;
    (0..side * side)
        .map(|i| {
            let (dx, dy) = ((i % side - size) as f32, (i / side - size) as f32);
            let near = (1.0 - dx.hypot(dy) / reach).max(0.0);
            let branch = near * near / (1.0 + (dx * dy).abs() * 9.0 / reach);
            pixel([224.0, 234.0, 255.0], (branch * 1.6).min(1.0) * glow)
        })
        .collect()
}
/// La même image, moins lumineuse.
fn dimmed(pixels: &[u32], light: f32) -> Vec<u32> {
    let light = (light * 256.0) as u32;
    let part = |p: u32, shift: u32| (((p >> shift & 255) * light) >> 8) << shift;
    let shade = |&p: &u32| part(p, 0) | part(p, 8) | part(p, 16) | part(p, 24);
    pixels.iter().map(shade).collect()
}
/// Croissant de lune et son halo, qui s'éteint avant le bord.
fn moon(side: i32, r: f32) -> Vec<u32> {
    let c = side as f32 / 2.0;
    (0..side * side)
        .map(|i| {
            let (dx, dy) = ((i % side) as f32 - c, (i / side) as f32 - c);
            let edge = |d: f32| (0.5 - d).clamp(0.0, 1.0);
            let disc = edge(dx.hypot(dy) - r);
            let bite = edge((dx - r * 0.46).hypot(dy + r * 0.30) - r * 0.80);
            let body = disc * (1.0 - bite);
            let halo = (1.0 - dx.hypot(dy) / (c - 2.0)).max(0.0).powi(3) * 0.16;
            let warm = pixel([255.0, 238.0, 196.0], body * 0.62);
            let cold = pixel([120.0, 156.0, 255.0], halo * (1.0 - body));
            let add =
                |shift: u32| ((warm >> shift & 255) + (cold >> shift & 255)).min(255) << shift;
            add(16) | add(8) | add(0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sprites_end_in_black_so_nothing_stays_lit() {
        for (side, pixels) in [(21, sparkle(10, 0.85)), (300, moon(300, 68.0))] {
            for i in 0..side {
                for at in [i, i * side, i * side + side - 1, (side - 1) * side + i] {
                    assert_eq!(pixels[at as usize], 0, "bord allumé");
                }
            }
            assert!(pixels.iter().any(|p| *p != 0));
        }
        assert!(sparkle(10, 0.0).iter().all(|p| *p == 0));
    }
    #[test]
    fn black_stays_the_default_look() {
        use serde_json::json;
        assert_eq!(Look::parse(&json!({})), Look::Black);
        assert_eq!(Look::parse(&json!({"look":"autre"})), Look::Black);
        assert_eq!(Look::parse(&json!({"look":"night"})), Look::Night);
        assert_eq!(Look::parse(&json!({"look":"clock"})), Look::Clock);
        assert_eq!(Scene::new(Look::Black).period(), None);
    }
}
