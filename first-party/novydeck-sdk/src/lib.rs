use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use base64::Engine;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Cursor,
    net::TcpStream,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tungstenite::{connect, stream::MaybeTlsStream, Message};

pub mod commands;
pub mod face;
pub mod faces;
pub mod icon;
mod icon_paths;
#[cfg(windows)]
pub mod keys;
#[cfg(windows)]
pub mod secret;

pub const SIZE: u32 = 144;
/// Langue de NovyDeck, transmise au lancement du plugin.
pub fn french() -> bool {
    static FRENCH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FRENCH.get_or_init(|| info_is_french(std::env::args().skip(1)))
}
fn info_is_french(args: impl IntoIterator<Item = String>) -> bool {
    let mut args = args.into_iter();
    args.by_ref().find(|arg| arg == "-info");
    args.next()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|info| Some(info["application"]["language"].as_str()?.starts_with("fr")))
        .unwrap_or(false)
}
/// Texte dans la langue de NovyDeck.
pub fn tr(fr: &'static str, en: &'static str) -> &'static str {
    if french() {
        fr
    } else {
        en
    }
}
const FONT: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub port: u16,
    pub uuid: String,
    pub register_event: String,
}
impl Args {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut it = args.into_iter();
        let mut map = HashMap::new();
        while let Some(key) = it.next() {
            if !key.starts_with('-') {
                return Err(format!("Unexpected argument: {key}"));
            }
            map.insert(key, it.next().ok_or("Missing argument value")?);
        }
        let port = map
            .get("-port")
            .ok_or("Missing -port")?
            .parse::<u16>()
            .map_err(|_| "Invalid port")?;
        if port == 0 {
            return Err("Invalid port".into());
        }
        Ok(Self {
            port,
            uuid: map.remove("-pluginUUID").ok_or("Missing -pluginUUID")?,
            register_event: map
                .remove("-registerEvent")
                .ok_or("Missing -registerEvent")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Event {
    pub name: String,
    pub action: String,
    pub context: String,
    pub payload: Value,
}
impl Event {
    pub fn parse(raw: &str) -> Result<Self, serde_json::Error> {
        let value: Value = serde_json::from_str(raw)?;
        Ok(Self {
            name: value["event"].as_str().unwrap_or("").into(),
            action: value["action"].as_str().unwrap_or("").into(),
            context: value["context"].as_str().unwrap_or("").into(),
            payload: value["payload"].clone(),
        })
    }
    pub fn settings(&self) -> &Value {
        &self.payload["settings"]
    }
    /// A missing extension is a legacy manual press; a present but invalid one is rejected.
    pub fn action_request(&self) -> Result<Option<ActionRequest>, String> {
        let Some(value) = self.payload.get("novydeckAction") else {
            return Ok(None);
        };
        let id = value["requestId"]
            .as_str()
            .ok_or("invalid action request id")?;
        if id.is_empty() || id.len() > 128 || !id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid action request id".into());
        }
        if value["version"] != 1 {
            return Err("unsupported action version".into());
        }
        let source = match value["source"].as_str() {
            Some("manual") => ActionSource::Manual,
            Some("auto") => ActionSource::Auto,
            _ => return Err("invalid action source".into()),
        };
        Ok(Some(ActionRequest {
            request_id: id.into(),
            source,
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionSource {
    Manual,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRequest {
    pub request_id: String,
    pub source: ActionSource,
}

/// Encode only bounded, non-sensitive ACK fields; the host also correlates `action`.
pub fn action_ack_message(
    context: &str,
    action: &str,
    request_id: &str,
    ok: bool,
    owned_screens: &[String],
    error: Option<&str>,
) -> Result<Value, String> {
    if context.is_empty()
        || action.is_empty()
        || request_id.is_empty()
        || request_id.len() > 128
        || !request_id.bytes().all(|b| b.is_ascii_graphic())
        || owned_screens.len() > 32
        || owned_screens.iter().any(|s| s.is_empty() || s.len() > 128)
        || error.is_some_and(|s| {
            s.is_empty()
                || s.len() > 64
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return Err("invalid action ACK fields".into());
    }
    let mut payload =
        json!({"version":1,"requestId":request_id,"ok":ok,"ownedScreens":owned_screens});
    if let Some(code) = error {
        payload["error"] = json!(code);
    }
    Ok(json!({"event":"novydeckActionAck","context":context,"action":action,"payload":payload}))
}

pub trait Plugin {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String>;
    fn tick(&mut self, sdk: &mut Client) -> Result<(), String>;
    /// Dessine l'image suivante des animations en cours. Rappelée toutes les 50 ms tant
    /// qu'elle renvoie `true` ; une fois après chaque événement et chaque `tick` sinon.
    fn frame(&mut self, _sdk: &mut Client) -> Result<bool, String> {
        Ok(false)
    }
}
/// Cadence des animations : fluide sur l'écran d'une touche, légère pour l'ordinateur.
pub const FRAME: Duration = Duration::from_millis(50);
/// Un envoi que l'hôte n'a pas encore la place de recevoir n'est pas une panne : il reste en
/// attente et `flush` le termine. `false` dans ce cas.
fn sent(done: tungstenite::Result<()>) -> Result<bool, String> {
    match done {
        Ok(()) => Ok(true),
        Err(tungstenite::Error::Io(err)) if err.kind() == std::io::ErrorKind::WouldBlock => {
            Ok(false)
        }
        Err(err) => Err(err.to_string()),
    }
}
/// Attente avant l'image suivante, selon les messages que la dernière a demandés : 40 par seconde
/// au plus, car NovyDeck jette ce qui dépasse 50.
fn pause(sent: u32) -> Duration {
    FRAME.max(Duration::from_millis(25) * sent)
}

/// Provenance of a reported state. `Local` is only the plugin's last successful command,
/// not a measurement of external hardware or software.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSource {
    Confirmed,
    Local,
}

pub fn state_message(context: &str, on: bool, source: StateSource) -> Value {
    json!({"event":"setState", "context":context, "payload":{
        "state":if on {1} else {0},
        "novydeckStateSource":match source { StateSource::Confirmed => "confirmed", StateSource::Local => "local" }
    }})
}
/// NovyDeck extension for clearing the last known state. Requires a supporting host;
/// older NovyDeck versions may reject the event, so distribution must gate the host version.
pub fn unknown_state_message(context: &str) -> Value {
    json!({"event":"novydeckStateUnknown", "context":context})
}

/// A read-only observation, unrelated to the graphical `setState` key action.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginStateValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// The host derives plugin identity from its authenticated WebSocket registration.
/// Invalid keys, non-finite numbers and non-UTC timestamps are never sent.
pub fn plugin_state_message(
    key: &str,
    instance: &str,
    value: Option<PluginStateValue>,
    observed_at: &str,
) -> Result<Value, String> {
    if key.len() > 128
        || key.is_empty()
        || !key.as_bytes()[0].is_ascii_lowercase()
        || !key.as_bytes()[1..].iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.' | b'-')
        })
    {
        return Err("invalid plugin state key".into());
    }
    let date = chrono::DateTime::parse_from_rfc3339(observed_at).map_err(|e| e.to_string())?;
    if date.offset().local_minus_utc() != 0 || !observed_at.ends_with('Z') {
        return Err("observedAt must be UTC (Z)".into());
    }
    let (status, value) = match value {
        None => ("unknown", Value::Null),
        Some(PluginStateValue::Bool(v)) => ("known", json!(v)),
        Some(PluginStateValue::Number(v)) if v.is_finite() => ("known", json!(v)),
        Some(PluginStateValue::Number(_)) => return Err("non-finite number".into()),
        Some(PluginStateValue::Text(v)) => ("known", json!(v)),
    };
    Ok(
        json!({"event":"setPluginState","payload":{"key":key,"instance":instance,"status":status,"value":value,"observedAt":observed_at}}),
    )
}

pub struct Client {
    ws: tungstenite::WebSocket<MaybeTlsStream<TcpStream>>,
    plugin_states_capable: bool,
    action_ack_capable: bool,
    own_effects: bool,
    /// Messages partis depuis le début de l'image en cours.
    sent: u32,
}
impl Client {
    /// Connect to a local NovyDeck host (also usable by protocol integration tests).
    pub fn connect_local(port: u16) -> Result<Self, String> {
        let (ws, _) = connect(format!("ws://127.0.0.1:{port}")).map_err(|e| e.to_string())?;
        Ok(Self {
            ws,
            plugin_states_capable: false,
            action_ack_capable: false,
            own_effects: false,
            sent: 0,
        })
    }
    pub fn action_ack_capable(&self) -> bool {
        self.action_ack_capable
    }
    /// Acknowledge the host's v1 offer only when this plugin handles automatic requests.
    pub fn announce_action_ack(&mut self) -> Result<(), String> {
        if self.action_ack_capable {
            self.send(json!({"event":"novydeckCapabilities","payload":{"actionAck":1}}))?;
        }
        Ok(())
    }
    pub fn plugin_states_capable(&self) -> bool {
        self.plugin_states_capable
    }
    /// No-op on hosts without the explicit 0.21 capability announcement.
    pub fn plugin_state(
        &mut self,
        key: &str,
        instance: &str,
        value: Option<PluginStateValue>,
        observed_at: &str,
    ) -> Result<(), String> {
        let message = plugin_state_message(key, instance, value, observed_at)?;
        if self.plugin_states_capable {
            self.send(message)
        } else {
            Ok(())
        }
    }
    pub fn state(&mut self, context: &str, on: bool, source: StateSource) -> Result<(), String> {
        self.send(state_message(context, on, source))
    }
    pub fn state_unknown(&mut self, context: &str) -> Result<(), String> {
        self.send(unknown_state_message(context))
    }
    /// Envoie ce qui attend encore ; `false` si l'hôte n'a pas fini de lire.
    fn flush(&mut self) -> Result<bool, String> {
        sent(self.ws.flush())
    }
    pub fn send(&mut self, value: Value) -> Result<(), String> {
        self.sent += 1;
        let done = self.ws.send(Message::Text(value.to_string()));
        sent(done).map(|_| ())
    }
    /// Send context-local feedback to the host without changing the legacy title or image.
    pub fn feedback(&mut self, context: &str, payload: Value) -> Result<(), String> {
        self.send(json!({"event":"setFeedback", "context":context, "payload":payload}))
    }
    pub fn title(&mut self, context: &str, title: &str) -> Result<(), String> {
        self.send(
            json!({"event":"setTitle", "context":context, "payload":{"title": title, "target":0}}),
        )
    }
    pub fn image(&mut self, context: &str, png: &[u8]) -> Result<(), String> {
        let data = base64::engine::general_purpose::STANDARD.encode(png);
        self.send(json!({"event":"setImage", "context":context, "payload":{"image":format!("data:image/png;base64,{data}"),"target":0}}))
    }
    pub fn settings(&mut self, context: &str, settings: Value) -> Result<(), String> {
        self.send(json!({"event":"setSettings", "context":context, "payload":settings}))
    }
    pub fn inspector(&mut self, context: &str, payload: Value) -> Result<(), String> {
        self.send(json!({"event":"sendToPropertyInspector", "context":context, "payload":payload}))
    }
    pub fn ok(&mut self, context: &str) -> Result<(), String> {
        self.send(json!({"event":"showOk", "context":context}))
    }
    pub fn alert(&mut self, context: &str) -> Result<(), String> {
        self.send(json!({"event":"showAlert", "context":context}))
    }
    /// L'hôte laisse ce plugin dessiner sa réponse à l'appui (NovyDeck 0.24 et plus récent).
    pub fn own_effects(&self) -> bool {
        self.own_effects
    }
    /// Résultat d'un appui déjà animé par le plugin : l'hôte ne joue pas son propre effet.
    pub fn result(&mut self, context: &str, ok: bool) -> Result<(), String> {
        let event = if ok { "showOk" } else { "showAlert" };
        self.send(json!({"event":event, "context":context,
            "payload":{"novydeckAnimated":self.own_effects}}))
    }
    pub fn log(&mut self, message: &str) -> Result<(), String> {
        self.send(json!({"event":"logMessage", "payload":{"message":message}}))
    }
}

pub fn run(mut plugin: impl Plugin) -> Result<(), String> {
    let args = Args::parse(std::env::args().skip(1))?;
    let (ws, _) = connect(format!("ws://127.0.0.1:{}", args.port)).map_err(|e| e.to_string())?;
    let mut sdk = Client {
        ws,
        plugin_states_capable: false,
        action_ack_capable: false,
        own_effects: false,
        sent: 0,
    };
    sdk.send(json!({"event":args.register_event, "uuid":args.uuid}))?;
    if let MaybeTlsStream::Plain(stream) = sdk.ws.get_mut() {
        stream.set_nonblocking(true).map_err(|e| e.to_string())?;
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(200));
        if tx.send(()).is_err() {
            break;
        }
    });
    let mut playing = false;
    let mut last_frame = Instant::now();
    let mut wait = FRAME;
    let mut waiting = false;
    loop {
        let mut due = false;
        match sdk.ws.read() {
            Ok(Message::Text(raw)) => match Event::parse(&raw) {
                Ok(event) => {
                    if event.name == "novydeckCapabilities" {
                        sdk.plugin_states_capable =
                            event.payload["pluginStates"].as_u64() == Some(1);
                        sdk.action_ack_capable = event.payload["actionAck"].as_u64() == Some(1);
                        sdk.own_effects =
                            event.payload["ownEffects"].as_u64() == Some(1) && face::motion();
                    }
                    plugin.event(event, &mut sdk)?;
                    due = true;
                }
                Err(err) => {
                    let _ = sdk.log(&format!("Invalid event: {err}"));
                }
            },
            Ok(Message::Ping(data)) => {
                sent(sdk.ws.send(Message::Pong(data)))?;
            }
            Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => return Ok(()),
            Err(tungstenite::Error::Io(ref err))
                if err.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(err) => return Err(err.to_string()),
            _ => {}
        }
        while rx.try_recv().is_ok() {
            plugin.tick(&mut sdk)?;
            due = true;
        }
        // Un hôte occupé finit de lire avant l'image suivante.
        waiting |= due;
        if !sdk.flush()? {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        if waiting && !playing || playing && last_frame.elapsed() >= wait {
            last_frame = Instant::now();
            waiting = false;
            sdk.sent = 0;
            playing = plugin.frame(&mut sdk)?;
            wait = pause(sdk.sent);
        }
        thread::sleep(Duration::from_millis(if playing { 10 } else { 20 }));
    }
}

pub fn render(lines: &[&str], progress: Option<f32>) -> Result<Vec<u8>, String> {
    render_tinted(lines, progress, None)
}

/// Rend l'icône avec une barre teintée ; `render` conserve la teinte historique.
pub fn render_tinted(
    lines: &[&str],
    progress: Option<f32>,
    accent_rgb: Option<[u8; 3]>,
) -> Result<Vec<u8>, String> {
    let font = FontRef::try_from_slice(FONT).map_err(|e| e.to_string())?;
    let mut img = RgbaImage::from_pixel(SIZE, SIZE, Rgba([18, 24, 36, 255]));
    for (i, line) in lines.iter().take(4).enumerate() {
        let scale = PxScale::from(if line.chars().count() > 12 {
            15.0
        } else {
            23.0
        });
        let scaled = font.as_scaled(scale);
        let width: f32 = line
            .chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum();
        let mut x = ((SIZE as f32 - width) / 2.0).max(2.0);
        let y = 32.0 + i as f32 * 29.0;
        for ch in line.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(outline) =
                font.outline_glyph(id.with_scale_and_position(scale, point(x, y)))
            {
                let bounds = outline.px_bounds();
                outline.draw(|px, py, coverage| {
                    let xx = px as i32 + bounds.min.x as i32;
                    let yy = py as i32 + bounds.min.y as i32;
                    if xx >= 0 && yy >= 0 && xx < SIZE as i32 && yy < SIZE as i32 {
                        // Mélange avec le fond : aucun rectangle noir autour des lettres.
                        let c = coverage.clamp(0.0, 1.0);
                        let under = *img.get_pixel(xx as u32, yy as u32);
                        let mix = |v: u8| (v as f32 * (1.0 - c) + 255.0 * c).round() as u8;
                        img.put_pixel(
                            xx as u32,
                            yy as u32,
                            Rgba([mix(under[0]), mix(under[1]), mix(under[2]), 255]),
                        );
                    }
                });
            }
            x += scaled.h_advance(id);
        }
    }
    if let Some(value) = progress {
        for x in 12..132 {
            for y in 131..138 {
                img.put_pixel(
                    x,
                    y,
                    if (x - 12) as f32 / 120.0 <= value.clamp(0.0, 1.0) {
                        Rgba(
                            accent_rgb
                                .map(|[r, g, b]| [r, g, b, 255])
                                .unwrap_or([68, 196, 165, 255]),
                        )
                    } else {
                        Rgba([54, 62, 75, 255])
                    },
                );
            }
        }
    }
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animations_stay_under_the_host_limit() {
        for sent in 0..=32 {
            let each_second = sent as f32 / pause(sent).as_secs_f32();
            assert!(
                each_second <= 40.1,
                "{sent} touches : {each_second} messages par seconde"
            );
        }
        assert_eq!(pause(1), FRAME);
    }
    #[test]
    fn a_host_slow_to_read_loses_nothing_and_stops_nobody() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let host = thread::spawn(move || {
            let mut ws = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            thread::sleep(Duration::from_millis(500));
            (0..200)
                .map(|_| ws.read().unwrap().into_text().unwrap().len())
                .collect::<Vec<_>>()
        });
        let mut sdk = Client::connect_local(port).unwrap();
        if let MaybeTlsStream::Plain(stream) = sdk.ws.get_mut() {
            stream.set_nonblocking(true).unwrap();
        }
        let image = "x".repeat(100_000);
        for _ in 0..200 {
            sdk.send(json!(image)).unwrap();
        }
        while !sdk.flush().unwrap() {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(host.join().unwrap(), vec![100_002; 200]);
    }
    #[test]
    fn parse_args() {
        let args = Args::parse(
            [
                "-port",
                "1234",
                "-pluginUUID",
                "a",
                "-registerEvent",
                "registerPlugin",
                "-info",
                "{}",
            ]
            .map(str::to_owned),
        )
        .unwrap();
        assert_eq!(args.port, 1234);
    }
    #[test]
    fn parse_event() {
        let e =
            Event::parse(r#"{"event":"keyDown","context":"abc","payload":{"settings":{"x":1}}}"#)
                .unwrap();
        assert_eq!(e.name, "keyDown");
        assert_eq!(e.settings()["x"], 1);
    }
    #[test]
    fn action_request_roundtrip_and_legacy() {
        let raw = json!({"event":"keyDown","context":"ctx","action":"oled","payload":{"novydeckAction":{"version":1,"requestId":"a-1","source":"auto"}}});
        let down = Event::parse(&raw.to_string()).unwrap();
        assert_eq!(
            down.action_request().unwrap(),
            Some(ActionRequest {
                request_id: "a-1".into(),
                source: ActionSource::Auto
            })
        );
        let mut up = raw.clone();
        up["event"] = json!("keyUp");
        assert_eq!(
            Event::parse(&up.to_string())
                .unwrap()
                .action_request()
                .unwrap(),
            down.action_request().unwrap()
        );
        let ack = action_ack_message("ctx", "oled", "a-1", false, &[], Some("NOT_READY")).unwrap();
        assert_eq!(
            ack,
            json!({"event":"novydeckActionAck","context":"ctx","action":"oled","payload":{"version":1,"requestId":"a-1","ok":false,"ownedScreens":[],"error":"NOT_READY"}})
        );
        assert_eq!(
            Event::parse(r#"{"event":"keyUp","payload":{}}"#)
                .unwrap()
                .action_request()
                .unwrap(),
            None
        );
    }
    #[test]
    fn invalid_action_fields_are_rejected_without_leaking_values() {
        for id in ["", "contains space", "line\nbreak", &"x".repeat(129)] {
            let event = Event {
                name: "keyUp".into(),
                action: "oled".into(),
                context: "ctx".into(),
                payload: json!({"novydeckAction":{"version":1,"requestId":id,"source":"auto"}}),
            };
            assert!(event.action_request().is_err());
            assert!(action_ack_message("ctx", "oled", id, false, &[], None).is_err());
        }
        for source in ["unknown", "AUTO", ""] {
            let event = Event {
                name: "keyUp".into(),
                action: "oled".into(),
                context: "ctx".into(),
                payload: json!({"novydeckAction":{"version":1,"requestId":"id","source":source}}),
            };
            assert!(event.action_request().is_err());
        }
        assert!(action_ack_message("ctx", "oled", "id", false, &[], Some("token=secret")).is_err());
    }
    #[test]
    fn state_messages_have_numeric_state_source_and_context() {
        assert_eq!(
            state_message("key", false, StateSource::Confirmed),
            json!({"event":"setState","context":"key","payload":{"state":0,"novydeckStateSource":"confirmed"}})
        );
        assert_eq!(
            state_message("key", true, StateSource::Local),
            json!({"event":"setState","context":"key","payload":{"state":1,"novydeckStateSource":"local"}})
        );
        assert_eq!(
            unknown_state_message("key"),
            json!({"event":"novydeckStateUnknown","context":"key"})
        );
    }
    #[test]
    fn png_dimensions() {
        let png = render(&["Hello"], Some(0.5)).unwrap();
        assert!(png.len() > 100);
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (144, 144));
    }
    #[test]
    fn render_tinted_applies_accent_color_to_progress_bar() {
        let png = render_tinted(&["Temp +", "4000 K"], Some(0.5), Some([255, 170, 75])).unwrap();
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((decoded.width(), decoded.height()), (144, 144));
        assert_eq!(decoded.get_pixel(20, 134).0, [255, 170, 75, 255]);
        assert_eq!(decoded.get_pixel(120, 134).0, [54, 62, 75, 255]);
    }
}
