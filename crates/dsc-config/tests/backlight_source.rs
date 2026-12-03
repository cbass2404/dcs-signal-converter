//! Which lamp a new board's backlight follows: the one most of a profile's
//! backlights end at.

use dsc_config::{DeviceInventory, DeviceSpec, Profile};

fn panel(key: &str, lamps: &[(&str, bool)]) -> DeviceSpec {
    let leds: Vec<String> = lamps
        .iter()
        .enumerate()
        .map(|(i, (n, backlight))| {
            format!(
                r#"{{"index": {i}, "name": "{n}", "kind": "dimmer", "max": 255, "backlight": {backlight}}}"#
            )
        })
        .collect();
    serde_json::from_str(&format!(
        r#"{{"key": "{key}", "display_name": "{key}", "usb_pid": 0,
            "parts": [{{"part_id": 0, "leds": [{}]}}]}}"#,
        leds.join(",")
    ))
    .unwrap()
}

fn inventory() -> DeviceInventory {
    DeviceInventory {
        devices: vec![
            panel("UFC", &[("BL", true), ("CAUTION", false)]),
            panel("MFD_L", &[("BL", true)]),
            panel("MFD_R", &[("BL", true)]),
            panel("PTO", &[("BL", true)]),
        ],
    }
}

fn profile(bindings: &str, extra: &str) -> Profile {
    serde_json::from_str(&format!(
        r#"{{"name": "T", "aircraft": ["T"], "module": "T", {extra} "bindings": [{bindings}]}}"#
    ))
    .unwrap()
}

const DIMMER: &str =
    r#""conditions": [{"source": "CONSOLES_DIMMER", "on_when": {"scale": [0, 65535]}}]"#;

#[test]
fn a_new_backlight_follows_where_most_backlights_end() {
    // MFD_R follows MFD_L, which follows UFC: all three end at UFC's BL.
    // PTO reads a dimmer of its own, so it is one against three.
    let p = profile(
        &format!(
            r#"{{"device": "UFC", "led": "BL", {DIMMER}}},
               {{"device": "MFD_L", "led": "BL", "conditions": [], "same_as": "BL", "same_as_device": "UFC"}},
               {{"device": "MFD_R", "led": "BL", "conditions": [], "same_as": "BL", "same_as_device": "MFD_L"}},
               {{"device": "PTO", "led": "BL", {DIMMER}}}"#
        ),
        "",
    );
    assert_eq!(
        p.backlight_source(&inventory()),
        Some(("UFC".to_string(), "BL".to_string()))
    );
}

#[test]
fn lamps_that_are_not_backlights_and_unset_rows_count_for_nothing() {
    let p = profile(
        &format!(
            r#"{{"device": "UFC", "led": "CAUTION", {DIMMER}}},
               {{"device": "UFC", "led": "BL", "conditions": []}}"#
        ),
        "",
    );
    assert_eq!(p.backlight_source(&inventory()), None);
}

#[test]
fn a_panel_the_profile_leaves_alone_is_not_followed() {
    let p = profile(
        &format!(
            r#"{{"device": "UFC", "led": "BL", {DIMMER}}},
               {{"device": "PTO", "led": "BL", {DIMMER}}},
               {{"device": "MFD_L", "led": "BL", "conditions": [], "same_as": "BL", "same_as_device": "UFC"}}"#
        ),
        r#""disabled_devices": ["UFC", "MFD_L"],"#,
    );
    assert_eq!(
        p.backlight_source(&inventory()),
        Some(("PTO".to_string(), "BL".to_string()))
    );
}
