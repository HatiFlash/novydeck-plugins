use novydeck_sdk::{plugin_state_message, PluginStateValue};
use serde_json::json;

#[test]
fn known_and_unknown_follow_wire_contract() {
    assert_eq!(
        plugin_state_message(
            "input.idle_seconds",
            "",
            Some(PluginStateValue::Number(300.0)),
            "2026-12-06T21:40:00Z"
        )
        .unwrap(),
        json!({"event":"setPluginState","payload":{"key":"input.idle_seconds","instance":"","status":"known","value":300.0,"observedAt":"2026-12-06T21:40:00Z"}})
    );
    assert_eq!(
        plugin_state_message("game.fullscreen", "", None, "2026-12-06T21:40:00Z").unwrap()
            ["payload"],
        json!({"key":"game.fullscreen","instance":"","status":"unknown","value":null,"observedAt":"2026-12-06T21:40:00Z"})
    );
}

#[test]
fn rejects_invalid_keys_nonfinite_and_non_utc_timestamps() {
    assert!(plugin_state_message("BAD", "", None, "2026-12-06T21:40:00Z").is_err());
    assert!(plugin_state_message(
        "ok",
        "",
        Some(PluginStateValue::Number(f64::NAN)),
        "2026-12-06T21:40:00Z"
    )
    .is_err());
    assert!(plugin_state_message("ok", "", None, "today").is_err());
}
