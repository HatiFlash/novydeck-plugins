//! États HA publiés uniquement après annonce explicite des capacités de l'hôte 0.21.
use crate::live::{Entity, Monitor, Status};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

const MAX_INSTANCES: usize = 256;
const MAX_OPTIONS: usize = 1000;
const HEARTBEAT: Duration = Duration::from_secs(30);

pub struct Publisher {
    enabled: bool,
    subscriptions: BTreeSet<String>,
    previous: BTreeMap<String, Option<String>>,
    last_heartbeat: Option<Instant>,
}

impl Default for Publisher {
    fn default() -> Self {
        Self {
            enabled: false,
            subscriptions: BTreeSet::new(),
            previous: BTreeMap::new(),
            last_heartbeat: None,
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.len() <= 128
        && id.split_once('.').is_some_and(|(domain, name)| {
            !domain.is_empty()
                && !name.is_empty()
                && id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'.')
        })
}

fn observed(entity: Option<Option<Entity>>) -> Option<String> {
    entity.flatten().and_then(|e| {
        let state = e.state.as_str();
        (!state.is_empty() && !matches!(state, "unknown" | "unavailable") && state.len() <= 1024)
            .then(|| state.to_owned())
    })
}

impl Publisher {
    pub fn enable(&mut self, payload: &Value) {
        if payload["pluginStates"] == 1 {
            self.enabled = true;
        }
    }
    pub fn subscribe(&mut self, payload: &Value) {
        if !self.enabled || payload["key"] != "ha.entity" {
            return;
        }
        let Some(instances) = payload["instances"].as_array() else {
            return;
        };
        if instances.len() > MAX_INSTANCES {
            return;
        }
        self.subscriptions = instances
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| valid_id(s))
            .map(str::to_owned)
            .collect();
        // Force a snapshot for every subscription update, including reconnects.
        self.previous.clear();
    }
    pub fn options(&self, payload: &Value, monitor: &Monitor) -> Option<Value> {
        if !self.enabled || payload["key"] != "ha.entity" {
            return None;
        }
        let request_id = payload["requestId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)?;
        let options: Vec<_> = if monitor.status().connected() {
            monitor
                .entity_list()
                .into_iter()
                .filter(|(id, _)| valid_id(id))
                .take(MAX_OPTIONS)
                .map(|(id, e)| {
                    let label = e
                        .friendly_name()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&id);
                    json!({"id": id, "label": label})
                })
                .collect()
        } else {
            Vec::new()
        };
        Some(
            json!({"event":"novydeckStateOptions","payload":{"key":"ha.entity","requestId":request_id,"options":options}}),
        )
    }
    pub fn snapshots(&mut self, monitor: &Monitor, now: Instant) -> Vec<Value> {
        if !self.enabled {
            return Vec::new();
        }
        let heartbeat = self
            .last_heartbeat
            .is_none_or(|last| now.duration_since(last) >= HEARTBEAT);
        let mut out = Vec::new();
        for id in &self.subscriptions {
            let current = if matches!(monitor.status(), Status::Connected) {
                observed(monitor.lookup(id))
            } else {
                None
            };
            if heartbeat || self.previous.get(id) != Some(&current) {
                out.push(message(id, current.as_deref()));
                self.previous.insert(id.clone(), current);
            }
        }
        if heartbeat {
            self.last_heartbeat = Some(now);
        }
        out
    }
}

fn message(id: &str, state: Option<&str>) -> Value {
    let (status, value) = match state {
        Some(s) => ("known", json!(s)),
        None => ("unknown", Value::Null),
    };
    json!({"event":"setPluginState","payload":{"key":"ha.entity","instance":id,
        "status":status,"value":value,"observedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Settings;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use tungstenite::Message;

    struct FakeHa {
        port: u16,
        events: mpsc::Sender<Value>,
        kick: Arc<AtomicBool>,
    }

    fn fake_entity(id: &str, state: &str, name: &str) -> Value {
        json!({
            "entity_id": id,
            "state": state,
            "attributes": {"friendly_name": name}
        })
    }

    fn spawn_fake_ha(initial: Vec<Value>) -> FakeHa {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let states = Arc::new(Mutex::new(initial));
        let (events, rx) = mpsc::channel::<Value>();
        let rx = Arc::new(Mutex::new(rx));
        let kick = Arc::new(AtomicBool::new(false));
        let (st, k) = (states.clone(), kick.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (st, k, rx) = (st.clone(), k.clone(), rx.clone());
                std::thread::spawn(move || {
                    let Ok(mut ws) = tungstenite::accept(stream) else {
                        return;
                    };
                    let text = |v: Value| Message::Text(v.to_string());
                    let _ = ws.send(text(json!({"type":"auth_required","ha_version":"test"})));
                    let Ok(Message::Text(auth_raw)) = ws.read() else {
                        return;
                    };
                    let auth: Value = serde_json::from_str(&auth_raw).unwrap();
                    if auth["access_token"] != "secret-test-token" {
                        let _ = ws.send(text(json!({"type":"auth_invalid","message":"bad"})));
                        return;
                    }
                    let _ = ws.send(text(json!({"type":"auth_ok"})));
                    let _ = ws
                        .get_mut()
                        .set_read_timeout(Some(Duration::from_millis(20)));
                    loop {
                        if k.swap(false, Ordering::SeqCst) {
                            return;
                        }
                        match ws.read() {
                            Ok(Message::Text(t)) => {
                                let m: Value = serde_json::from_str(&t).unwrap();
                                let reply = match m["type"].as_str().unwrap_or("") {
                                    "get_states" => json!({
                                        "id": m["id"],
                                        "type": "result",
                                        "success": true,
                                        "result": st.lock().unwrap().clone()
                                    }),
                                    "ping" => json!({"id": m["id"], "type": "pong"}),
                                    _ => json!({
                                        "id": m["id"],
                                        "type": "result",
                                        "success": true,
                                        "result": null
                                    }),
                                };
                                if ws.send(text(reply)).is_err() {
                                    return;
                                }
                            }
                            Err(tungstenite::Error::Io(ref e))
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                                ) => {}
                            Err(_) => return,
                            _ => {}
                        }
                        while let Ok(new_state) = rx.lock().unwrap().try_recv() {
                            let id = new_state["entity_id"].clone();
                            let ev = json!({
                                "id": 1,
                                "type": "event",
                                "event": {
                                    "event_type": "state_changed",
                                    "data": {"entity_id": id, "new_state": new_state}
                                }
                            });
                            if ws.send(text(ev)).is_err() {
                                return;
                            }
                        }
                    }
                });
            }
        });
        FakeHa { port, events, kick }
    }

    fn wait_for(what: &str, mut pred: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !pred() {
            assert!(Instant::now() < end, "timeout: {what}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn ha_settings(port: u16) -> Settings {
        Settings {
            url: format!("http://127.0.0.1:{port}"),
            token: "secret-test-token".into(),
            insecure: false,
            bound_origin: format!("http://127.0.0.1:{port}"),
        }
    }

    #[test]
    fn no_capability_no_publication_compat_020() {
        let ha = spawn_fake_ha(vec![fake_entity(
            "binary_sensor.presence",
            "on",
            "Présence",
        )]);
        let monitor = Monitor::spawn_fast();
        monitor.configure(Some(ha_settings(ha.port)));
        wait_for("connect", || monitor.status().connected());

        let mut p = Publisher::default();
        // Invalid or missing capability keeps publishing disabled (0.20 compat).
        p.enable(&json!({"pluginStates": 0}));
        p.subscribe(&json!({"key": "ha.entity", "instances": ["binary_sensor.presence"]}));
        assert!(p.snapshots(&monitor, Instant::now()).is_empty());
        assert!(p
            .options(&json!({"key": "ha.entity", "requestId": "r1"}), &monitor)
            .is_none());
        ha.events
            .send(fake_entity("binary_sensor.presence", "off", "Présence"))
            .unwrap();
        wait_for("state off", || {
            monitor
                .lookup("binary_sensor.presence")
                .flatten()
                .is_some_and(|e| e.state == "off")
        });
        assert!(p.snapshots(&monitor, Instant::now()).is_empty());
    }

    #[test]
    fn simulated_ha_stream_snapshot_changes_heartbeat_unavailable_and_disconnect() {
        let ha = spawn_fake_ha(vec![
            fake_entity("binary_sensor.presence", "on", "Présence bureau"),
            fake_entity("sensor.mode", "cinema", "Mode salon"),
            fake_entity("sensor.offline", "unavailable", "Capteur HS"),
            fake_entity("BAD_ID", "on", "Ignoré"),
        ]);
        let monitor = Monitor::spawn_fast();
        monitor.configure(Some(ha_settings(ha.port)));
        wait_for("connect", || monitor.status().connected());

        let mut p = Publisher::default();
        p.enable(&json!({"pluginStates": 1}));

        // Options list reflects connected entities, filters invalid IDs, never leaks token.
        let opts = p
            .options(&json!({"key": "ha.entity", "requestId": "r1"}), &monitor)
            .unwrap();
        assert_eq!(opts["event"], "novydeckStateOptions");
        assert_eq!(opts["payload"]["key"], "ha.entity");
        assert_eq!(opts["payload"]["requestId"], "r1");
        let list = opts["payload"]["options"].as_array().unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(
            list[0],
            json!({"id": "binary_sensor.presence", "label": "Présence bureau"})
        );
        assert!(!opts.to_string().contains("secret-test-token"));
        assert!(!opts.to_string().contains("BAD_ID"));

        // Initial snapshot for subscribed entities (known + unavailable + missing).
        p.subscribe(&json!({
            "key": "ha.entity",
            "instances": [
                "binary_sensor.presence",
                "sensor.mode",
                "sensor.offline",
                "binary_sensor.missing",
                "invalid"
            ]
        }));
        let t0 = Instant::now();
        let snap = p.snapshots(&monitor, t0);
        assert_eq!(snap.len(), 4);
        let by_id: BTreeMap<_, _> = snap
            .iter()
            .map(|m| (m["payload"]["instance"].as_str().unwrap(), m))
            .collect();
        assert_eq!(by_id["binary_sensor.presence"]["event"], "setPluginState");
        assert_eq!(
            by_id["binary_sensor.presence"]["payload"]["key"],
            "ha.entity"
        );
        assert_eq!(
            by_id["binary_sensor.presence"]["payload"]["status"],
            "known"
        );
        assert_eq!(by_id["binary_sensor.presence"]["payload"]["value"], "on");
        assert!(chrono::DateTime::parse_from_rfc3339(
            by_id["binary_sensor.presence"]["payload"]["observedAt"]
                .as_str()
                .unwrap()
        )
        .is_ok());
        assert_eq!(by_id["sensor.mode"]["payload"]["value"], "cinema");
        assert_eq!(by_id["sensor.offline"]["payload"]["status"], "unknown");
        assert_eq!(by_id["sensor.offline"]["payload"]["value"], Value::Null);
        assert_eq!(
            by_id["binary_sensor.missing"]["payload"]["status"],
            "unknown"
        );

        // Unchanged poll before heartbeat emits nothing.
        assert!(p
            .snapshots(&monitor, t0 + Duration::from_secs(5))
            .is_empty());

        // State change pushed by simulated HA emits only the changed entity.
        ha.events
            .send(fake_entity(
                "binary_sensor.presence",
                "off",
                "Présence bureau",
            ))
            .unwrap();
        wait_for("presence off", || {
            monitor
                .lookup("binary_sensor.presence")
                .flatten()
                .is_some_and(|e| e.state == "off")
        });
        let diff = p.snapshots(&monitor, t0 + Duration::from_secs(6));
        assert_eq!(diff.len(), 1);
        assert_eq!(diff[0]["payload"]["instance"], "binary_sensor.presence");
        assert_eq!(diff[0]["payload"]["status"], "known");
        assert_eq!(diff[0]["payload"]["value"], "off");

        // Transition to unavailable emits unknown.
        ha.events
            .send(fake_entity(
                "binary_sensor.presence",
                "unavailable",
                "Présence bureau",
            ))
            .unwrap();
        wait_for("presence unavailable", || {
            monitor
                .lookup("binary_sensor.presence")
                .flatten()
                .is_some_and(|e| e.state == "unavailable")
        });
        let unavail = p.snapshots(&monitor, t0 + Duration::from_secs(7));
        assert_eq!(unavail.len(), 1);
        assert_eq!(unavail[0]["payload"]["instance"], "binary_sensor.presence");
        assert_eq!(unavail[0]["payload"]["status"], "unknown");
        assert_eq!(unavail[0]["payload"]["value"], Value::Null);

        // Heartbeat after 30s refreshes all subscribed entities even unchanged.
        let hb = p.snapshots(&monitor, t0 + Duration::from_secs(31));
        assert_eq!(hb.len(), 4);

        // Disconnect turns previously known entities into unknown and empties options.
        ha.kick.store(true, Ordering::SeqCst);
        wait_for("disconnect", || !monitor.status().connected());
        let disc = p.snapshots(&monitor, t0 + Duration::from_secs(32));
        assert_eq!(disc.len(), 1);
        assert_eq!(disc[0]["payload"]["instance"], "sensor.mode");
        assert_eq!(disc[0]["payload"]["status"], "unknown");
        assert_eq!(disc[0]["payload"]["value"], Value::Null);
        let disc_opts = p
            .options(&json!({"key": "ha.entity", "requestId": "r2"}), &monitor)
            .unwrap();
        assert!(disc_opts["payload"]["options"]
            .as_array()
            .unwrap()
            .is_empty());

        monitor.configure(None);
    }

    #[test]
    fn unsubscribe_empty_list_stops_all_publications() {
        let monitor = Monitor::inert();
        monitor.set_test_entity(
            "binary_sensor.presence",
            Entity {
                state: "on".into(),
                attributes: Value::Null,
            },
        );
        let mut p = Publisher::default();
        p.enable(&json!({"pluginStates": 1}));
        p.subscribe(&json!({"key": "ha.entity", "instances": ["binary_sensor.presence"]}));
        let t0 = Instant::now();
        assert_eq!(p.snapshots(&monitor, t0).len(), 1);

        // Unsubscribe with empty list [].
        p.subscribe(&json!({"key": "ha.entity", "instances": []}));
        monitor.set_test_entity(
            "binary_sensor.presence",
            Entity {
                state: "off".into(),
                attributes: Value::Null,
            },
        );
        assert!(p
            .snapshots(&monitor, t0 + Duration::from_secs(1))
            .is_empty());
        assert!(p
            .snapshots(&monitor, t0 + Duration::from_secs(60))
            .is_empty());
    }

    #[test]
    fn options_and_subscriptions_are_bounded_and_filtered() {
        let monitor = Monitor::inert();
        for i in 0..1050 {
            monitor.set_test_entity(
                &format!("sensor.item_{i:04}"),
                Entity {
                    state: "1".into(),
                    attributes: if i == 0 {
                        json!({"friendly_name": "   "})
                    } else {
                        json!({"friendly_name": format!("Capteur {i}")})
                    },
                },
            );
        }
        monitor.set_test_entity(
            "INVALID_UPPERCASE",
            Entity {
                state: "1".into(),
                attributes: Value::Null,
            },
        );
        let mut p = Publisher::default();
        p.enable(&json!({"pluginStates": 1}));
        let reply = p
            .options(&json!({"key": "ha.entity", "requestId": "req-1"}), &monitor)
            .unwrap();
        let opts = reply["payload"]["options"].as_array().unwrap();
        assert_eq!(opts.len(), MAX_OPTIONS);
        // Empty friendly_name falls back to entity_id.
        assert_eq!(
            opts[0],
            json!({"id": "sensor.item_0000", "label": "sensor.item_0000"})
        );
        assert!(opts.iter().all(|o| o["id"] != "INVALID_UPPERCASE"));
        // Invalid requestId or wrong key rejected.
        assert!(p
            .options(&json!({"key": "ha.entity", "requestId": ""}), &monitor)
            .is_none());
        assert!(p
            .options(&json!({"key": "other.key", "requestId": "r1"}), &monitor)
            .is_none());
        // Overly large subscription list is ignored.
        let too_many: Vec<_> = (0..300).map(|i| format!("sensor.item_{i:04}")).collect();
        p.subscribe(&json!({"key": "ha.entity", "instances": too_many}));
        assert!(p.snapshots(&monitor, Instant::now()).is_empty());
    }

    #[test]
    fn unknown_and_known_entities_are_distinct() {
        assert_eq!(observed(None), None);
        assert_eq!(
            observed(Some(Some(Entity {
                state: "unavailable".into(),
                attributes: Value::Null
            }))),
            None
        );
        assert_eq!(
            observed(Some(Some(Entity {
                state: "unknown".into(),
                attributes: Value::Null
            }))),
            None
        );
        assert_eq!(
            observed(Some(Some(Entity {
                state: "off".into(),
                attributes: Value::Null
            }))),
            Some("off".into())
        );
        assert_eq!(
            message("binary_sensor.a", Some("on"))["payload"]["status"],
            "known"
        );
    }

    #[test]
    fn manifest_declares_ha_entity_state_contract() {
        let raw = include_str!("../../plugins/com.novydeck.homeassistant.sdPlugin/manifest.json");
        let m: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(m["Version"], env!("CARGO_PKG_VERSION"));
        let states = m["novydeckStates"].as_array().unwrap();
        assert_eq!(states.len(), 1);
        assert_eq!(
            states[0],
            json!({
                "key": "ha.entity",
                "type": "text",
                "label": {"fr": "État d'une entité", "en": "Entity state"},
                "unit": null,
                "instanceSelector": "home_assistant_entity"
            })
        );
    }
}
