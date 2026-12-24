//! NVIDIA Broadcast 2.3 et plus : son service local officiel, sur ce PC uniquement.
use base64::{engine::general_purpose::STANDARD, Engine};
use novydeck_sdk::tr;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::PathBuf,
    time::Duration,
};

/// Effet et nom de son réglage entre 0 et 1, s'il en a un.
/// « Super résolution » n'y est pas : l'allumer change la définition de la caméra et l'y laisse.
pub const EFFECTS: [(&str, Option<&str>); 14] = [
    ("noise_removal", Some("strength")),
    ("room_echo_removal", Some("strength")),
    ("studio_voice", None),
    ("speaker_noise_removal", Some("strength")),
    ("speaker_echo_removal", Some("strength")),
    ("background_blur", Some("strength")),
    ("background_remove", None),
    ("background_replace", None),
    ("auto_frame", Some("zoom")),
    ("eye_contact", None),
    ("virtual_key_light", Some("warmth")),
    ("vignette", Some("strength")),
    ("video_noise_removal", None),
    ("video_frame_generation", None),
];
const BIG: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    pub on: bool,
    pub level: Option<f32>,
}
pub type Effects = HashMap<&'static str, Effect>;

pub fn closed() -> String {
    tr("NVIDIA Broadcast fermé", "NVIDIA Broadcast is closed").into()
}
fn port() -> Option<u16> {
    let root = PathBuf::from(std::env::var_os("APPDATA")?);
    let raw = std::fs::read(root.join("nvidia-broadcast/gateway.json")).ok()?;
    let json: Value = serde_json::from_slice(&STANDARD.decode(raw.trim_ascii()).ok()?).ok()?;
    json["port"].as_u64()?.try_into().ok()
}
/// Une question, une réponse. HTTP/1.0 : la réponse se termine avec la connexion.
fn post(port: u16, body: &Value) -> Result<Value, String> {
    let closed = |_| closed();
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&at, Duration::from_secs(1)).map_err(closed)?;
    let patience = Some(Duration::from_secs(15));
    stream.set_read_timeout(patience).map_err(closed)?;
    stream.set_write_timeout(patience).map_err(closed)?;
    let body = body.to_string();
    let head = format!(
        "POST /gateway HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\n\
         Content-Length: {}\r\n\r\n",
        body.len()
    );
    stream
        .write_all((head + &body).as_bytes())
        .map_err(closed)?;
    let mut raw = Vec::new();
    stream.take(BIG).read_to_end(&mut raw).map_err(closed)?;
    answer(&raw).ok_or_else(|| {
        tr(
            "Réponse de Broadcast illisible",
            "Broadcast sent an unreadable answer",
        )
        .into()
    })
}
fn answer(raw: &[u8]) -> Option<Value> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    serde_json::from_slice(&raw[split + 4..]).ok()
}

/// Connexion au service, après avoir vérifié que c'est bien Broadcast qui répond sur ce port.
pub struct Broadcast(u16);
impl Broadcast {
    pub fn find() -> Result<Self, String> {
        let port = port().ok_or_else(closed)?;
        let hello = post(
            port,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "novydeck", "version": env!("CARGO_PKG_VERSION")}}}),
        )?;
        if hello["result"]["serverInfo"]["name"] != "nvidia-broadcast" {
            return Err(closed());
        }
        Ok(Self(port))
    }
}
/// Ce que Broadcast sait faire ; remplacé par un faux dans les tests.
pub trait Tools {
    /// `Err` : l'erreur de l'outil, en texte.
    fn call(&self, name: &str, arguments: Value) -> Result<Value, String>;
}
impl Tools for Broadcast {
    fn call(&self, name: &str, arguments: Value) -> Result<Value, String> {
        let answer = post(
            self.0,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": name, "arguments": arguments}}),
        )?;
        let result = &answer["result"];
        if result["isError"] == true || result.is_null() {
            let error = &result["structuredContent"]["error"];
            // Aucun effet appliqué : le détail, effet par effet, vaut mieux que le message.
            if error["data"]["skipped"].is_array() || error["data"]["failed"].is_array() {
                return Ok(error["data"].clone());
            }
            let why = [
                &error["message"],
                &result["content"][0]["text"],
                &answer["error"]["message"],
            ];
            let why = why.into_iter().find_map(Value::as_str);
            return Err(why.unwrap_or("?").to_owned());
        }
        Ok(result["structuredContent"].clone())
    }
}

fn effects(state: &Value) -> Effects {
    EFFECTS
        .iter()
        .filter_map(|(id, param)| {
            let one = ["camera", "microphone", "speaker"]
                .iter()
                .map(|section| &state[section][id])
                .find(|one| one.is_object())?;
            let level = param.and_then(|p| one[p].as_f64()).map(|v| v as f32);
            let on = one["enabled"].as_bool()?;
            Some((*id, Effect { on, level }))
        })
        .collect()
}
pub fn state(tools: &impl Tools) -> Result<Effects, String> {
    tools
        .call("get_broadcast_state", json!({}))
        .map(|s| effects(&s))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// `None` : l'inverse de l'état actuel.
    Turn(Option<bool>),
    By(f32),
    To(f32),
}
/// Change un effet et rend l'état qui en résulte. Régler un niveau allume l'effet : Broadcast
/// ignore le niveau d'un effet éteint.
pub fn change(tools: &impl Tools, id: &'static str, change: Change) -> Result<Effects, String> {
    let absent = || {
        tr(
            "Effet absent sur ce PC",
            "This effect is not available here",
        )
        .to_owned()
    };
    let now = *state(tools)?.get(id).ok_or_else(absent)?;
    let param = EFFECTS.iter().find(|(e, _)| *e == id).and_then(|(_, p)| *p);
    let wanted = match change {
        Change::Turn(on) => json!({"effectId": id, "enabled": on.unwrap_or(!now.on)}),
        Change::By(_) | Change::To(_) => {
            let (param, level) = param.zip(now.level).ok_or_else(absent)?;
            let level = match change {
                Change::By(by) => level + by,
                Change::To(to) => to,
                Change::Turn(_) => level,
            };
            // Au centième : 0,1 + 0,2 ne doit pas donner 0,30000001.
            let level = (f64::from(level.clamp(0.0, 1.0)) * 100.0).round() / 100.0;
            json!({"effectId": id, "enabled": true, "params": {param: level}})
        }
    };
    let set = |list: Vec<Value>| tools.call("set_effects", json!({"effects": list}));
    let mut done = set(vec![wanted.clone()]);
    // Deux effets incompatibles, comme le flou et le fond retiré : le dernier demandé l'emporte.
    let rivals = done.as_ref().map_or(vec![], |done| {
        let skipped = done["skipped"].as_array().into_iter().flatten();
        let rivals = skipped.flat_map(|s| s["conflictsWith"].as_array().into_iter().flatten());
        rivals
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    });
    if !rivals.is_empty() {
        let off = |rival| json!({"effectId": rival, "enabled": false});
        done = set(rivals.into_iter().map(off).chain([wanted]).collect());
    }
    let done = done?;
    if done["success"] != true {
        let reason = done["failed"][0]["reason"].as_str().unwrap_or("skipped");
        return Err(match reason {
            "device_not_selected" => tr(
                "Choisissez d'abord l'appareil dans Broadcast",
                "First choose the device in Broadcast",
            )
            .into(),
            "file_not_found" => tr("Image de fond introuvable", "Background not found").into(),
            _ => format!("Broadcast: {reason}"),
        });
    }
    Ok(effects(&done["state"]))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        state: RefCell<Value>,
        calls: RefCell<Vec<Value>>,
    }
    impl Fake {
        fn new() -> Self {
            Self {
                state: RefCell::new(json!({
                    "camera": {"background_blur": {"enabled": true, "strength": 0.9, "mode": "quality"},
                        "background_remove": {"enabled": false}},
                    "microphone": {"noise_removal": {"enabled": false, "strength": 0.3}},
                    "speaker": {}})),
                calls: RefCell::new(vec![]),
            }
        }
    }
    impl Tools for Fake {
        fn call(&self, name: &str, arguments: Value) -> Result<Value, String> {
            if name == "get_broadcast_state" {
                return Ok(self.state.borrow().clone());
            }
            self.calls.borrow_mut().push(arguments.clone());
            let mut state = self.state.borrow_mut();
            let mut skipped = vec![];
            for wanted in arguments["effects"].as_array().unwrap() {
                let id = wanted["effectId"].as_str().unwrap();
                let blur = state["camera"]["background_blur"]["enabled"] == true;
                if id == "background_remove" && wanted["enabled"] == true && blur {
                    skipped.push(json!({"effectId": id, "conflictsWith": ["background_blur"]}));
                    continue;
                }
                let section = if id == "noise_removal" {
                    "microphone"
                } else {
                    "camera"
                };
                state[section][id]["enabled"] = wanted["enabled"].clone();
                if let Some(level) = wanted["params"].get("strength") {
                    state[section][id]["strength"] = level.clone();
                }
            }
            let mut out = json!({"success": skipped.is_empty(), "state": *state});
            if !skipped.is_empty() {
                out["skipped"] = json!(skipped);
            }
            Ok(out)
        }
    }
    #[test]
    fn a_press_inverts_and_a_level_turns_the_effect_on() {
        let fake = Fake::new();
        let state = change(&fake, "background_blur", Change::Turn(None)).unwrap();
        assert!(!state["background_blur"].on);
        let state = change(&fake, "noise_removal", Change::By(-0.1)).unwrap();
        assert_eq!(
            state["noise_removal"],
            Effect {
                on: true,
                level: Some(0.2)
            }
        );
        let state = change(&fake, "noise_removal", Change::By(5.0)).unwrap();
        assert_eq!(state["noise_removal"].level, Some(1.0));
    }
    #[test]
    fn the_last_background_asked_for_wins() {
        let fake = Fake::new();
        let state = change(&fake, "background_remove", Change::Turn(Some(true))).unwrap();
        assert!(state["background_remove"].on && !state["background_blur"].on);
        assert_eq!(fake.calls.borrow().len(), 2);
    }
    #[test]
    fn what_this_pc_does_not_have_is_said() {
        let fake = Fake::new();
        assert!(change(&fake, "eye_contact", Change::Turn(None)).is_err());
        assert!(change(&fake, "background_remove", Change::By(0.1)).is_err());
    }
    #[test]
    fn only_a_complete_answer_is_read() {
        let good = b"HTTP/1.1 200 OK\r\nX: y\r\n\r\n{\"result\":1}";
        assert_eq!(answer(good), Some(json!({"result": 1})));
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\n"), None);
    }
    /// Lit l'état du vrai Broadcast, sans rien changer.
    #[test]
    #[ignore = "demande NVIDIA Broadcast ouvert"]
    fn live_state() {
        let state = state(&Broadcast::find().unwrap()).unwrap();
        println!("{state:#?}");
        assert!(!state.is_empty());
    }
    /// Change chaque effet du vrai Broadcast, vérifie, puis remet tout comme avant.
    #[test]
    #[ignore = "agit sur NVIDIA Broadcast"]
    fn live_every_effect_and_back() {
        let tools = Broadcast::find().unwrap();
        let camera = || {
            let all = tools
                .call("list_devices", json!({"kind": "camera"}))
                .unwrap();
            let all = all["cameras"].as_array().unwrap().clone();
            all.into_iter().find(|c| c["active"] == true).unwrap()["currentResolution"].clone()
        };
        let size = camera();
        let before = tools.call("get_broadcast_state", json!({})).unwrap();
        let first = state(&tools).unwrap();
        let mut report = vec![];
        for (id, _) in EFFECTS {
            let Some(was) = first.get(id) else {
                report.push(format!("{id}: absent"));
                continue;
            };
            let there = change(&tools, id, Change::Turn(None));
            let told = there.as_ref().map(|s| s[id].on != was.on);
            // Relu à part : la réponse ne suffit pas comme preuve.
            let seen = state(&tools).unwrap()[id].on != was.on;
            report.push(format!("{id}: annoncé {told:?}, relu {seen}"));
            std::thread::sleep(Duration::from_millis(700));
            let _ = change(&tools, id, Change::Turn(Some(was.on)));
            std::thread::sleep(Duration::from_millis(700));
        }
        let by = change(&tools, "background_blur", Change::To(0.5)).map(|s| s["background_blur"]);
        report.push(format!("niveau du flou à 0,5 : {by:?}"));
        // Remet chaque effet et son niveau, effets éteints d'abord.
        for want in [false, true] {
            for (id, param) in EFFECTS {
                let Some(was) = first.get(id).filter(|was| was.on == want) else {
                    continue;
                };
                let mut one = json!({"effectId": id, "enabled": was.on});
                if let (true, Some(param), Some(level)) = (was.on, param, was.level) {
                    one["params"] = json!({param: (f64::from(level) * 100.0).round() / 100.0});
                }
                let _ = tools.call("set_effects", json!({"effects": [one]}));
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let after = tools.call("get_broadcast_state", json!({})).unwrap();
        println!("{}", report.join("\n"));
        assert_eq!(size, camera(), "la caméra a changé de définition");
        assert!(report
            .iter()
            .all(|line| !line.contains("Err") && !line.contains("relu false")));
        assert_eq!(before, after, "Broadcast n'est pas revenu comme avant");
    }
}
