//! A lamp that changes colour with the cockpit: a colour per block of a row.
//!
//! The case is an RGB button on a VIRPIL control panel, red while a caution
//! is lit, green while the gear is down, dark otherwise. The device, module
//! and profile are fixtures: nothing here reads the shipped data.

use std::time::{Duration, Instant};

use dsc_bios::Write;
use dsc_config::{Catalogue, DeviceInventory, LampColour, Module, Profile};
use dsc_engine::{Batch, Engine, ACFT_NAME_LEN};

const PANEL: &str = "Test_Panel";
/// Bit 0 the caution, bit 1 the gear.
const LAMPS: u16 = 100;
const KNOB_A: u16 = 102;
const KNOB_B: u16 = 104;

const RED: LampColour = LampColour {
    r: 0xFF,
    g: 0,
    b: 0,
};
const GREEN: LampColour = LampColour::GREEN;
const BLUE: LampColour = LampColour {
    r: 0,
    g: 0,
    b: 0xFF,
};

fn devices() -> DeviceInventory {
    let leds: Vec<String> = ["BUTTON", "MIRROR", "PLAIN", "KNOBS"]
        .iter()
        .enumerate()
        .map(|(i, n)| {
            format!(
                r#"{{ "index": {}, "name": "{n}", "kind": "dimmer", "max": 255, "colour": "00FF00" }}"#,
                i + 1
            )
        })
        .collect();
    serde_json::from_str(&format!(
        r#"{{ "devices": [ {{
            "key": "{PANEL}", "display_name": "Test panel", "protocol": "virpil", "usb_pid": 0,
            "hid": {{ "vid": 13124, "pid": 0, "serial_number": "TEST" }},
            "parts": [ {{ "part_id": 103, "leds": [ {} ] }} ]
        }} ] }}"#,
        leds.join(",")
    ))
    .expect("fixture device parses")
}

fn catalogue() -> Catalogue {
    let json = format!(
        r#"{{
            "module": "TEST_RGB",
            "aircraft": ["TEST_RGB"],
            "signals": [
                {{ "id": "CAUTION", "control_type": "led",
                   "outputs": [{{ "address": {LAMPS}, "mask": 1, "shift": 0, "max_value": 1 }}] }},
                {{ "id": "GEAR_DOWN", "control_type": "led",
                   "outputs": [{{ "address": {LAMPS}, "mask": 2, "shift": 1, "max_value": 1 }}] }},
                {{ "id": "KNOB_A", "control_type": "selector",
                   "outputs": [{{ "address": {KNOB_A}, "mask": 255, "shift": 0, "max_value": 8 }}] }},
                {{ "id": "KNOB_B", "control_type": "selector",
                   "outputs": [{{ "address": {KNOB_B}, "mask": 255, "shift": 0, "max_value": 8 }}] }}
            ]
        }}"#
    );
    Catalogue::from_modules(vec![
        serde_json::from_str::<Module>(&json).expect("fixture parses")
    ])
}

/// BUTTON: red on caution, listed first; green on gear down; dark otherwise.
/// MIRROR: follows BUTTON, in blue of its own. PLAIN: on with the caution,
/// no colour named. KNOBS: the knob turned last, A in red and B in blue.
fn profile() -> Profile {
    serde_json::from_str(&format!(
        r#"{{
            "name": "RGB",
            "aircraft": ["TEST_RGB"],
            "module": "TEST_RGB",
            "bindings": [
                {{ "device": "{PANEL}", "led": "BUTTON", "any_of": [
                    {{ "conditions": [ {{ "source": "CAUTION", "on_when": {{ "equals": 1 }} }} ], "colour": "FF0000" }},
                    {{ "conditions": [ {{ "source": "GEAR_DOWN", "on_when": {{ "equals": 1 }} }} ], "colour": "00FF00" }}
                ] }},
                {{ "device": "{PANEL}", "led": "MIRROR", "same_as": "BUTTON", "colour": "0000FF" }},
                {{ "device": "{PANEL}", "led": "PLAIN",
                   "conditions": [ {{ "source": "CAUTION", "on_when": {{ "equals": 1 }} }} ] }},
                {{ "device": "{PANEL}", "led": "KNOBS", "pick": "latest", "any_of": [
                    {{ "conditions": [ {{ "source": "KNOB_A", "on_when": {{ "scale": [0, 8] }} }} ], "colour": "FF0000" }},
                    {{ "conditions": [ {{ "source": "KNOB_B", "on_when": {{ "scale": [0, 8] }} }} ], "colour": "0000FF" }}
                ] }}
            ]
        }}"#
    ))
    .expect("fixture profile parses")
}

fn acft_name(name: &str) -> Vec<Write> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(ACFT_NAME_LEN as usize, 0);
    (0..ACFT_NAME_LEN / 2)
        .map(|i| {
            let b = i as usize * 2;
            Write {
                address: i * 2,
                value: u16::from_le_bytes([bytes[b], bytes[b + 1]]),
            }
        })
        .collect()
}

fn w(address: u16, value: u16) -> Write {
    Write { address, value }
}

/// What each lamp was last sent, by LED number, and every write in order.
struct Pit {
    engine: Engine,
    now: Instant,
    shown: [(u8, Option<LampColour>); 5],
    writes: Vec<(u8, u8, Option<LampColour>)>,
}

impl Pit {
    /// Loaded and settled with the caution out, the gear up and both knobs
    /// at 4.
    fn loaded() -> Pit {
        let mut engine = Engine::new(devices(), catalogue(), vec![profile()]);
        engine.set_connected(vec![PANEL.to_string()]);
        let mut pit = Pit {
            engine,
            now: Instant::now(),
            shown: [(0, None); 5],
            writes: Vec::new(),
        };
        pit.feed(&acft_name("TEST_RGB"));
        pit.feed(&[w(LAMPS, 0), w(KNOB_A, 4), w(KNOB_B, 4)]);
        pit.now += Duration::from_secs(1);
        let sweep = pit.engine.tick(pit.now);
        pit.take(&sweep);
        pit.writes.clear();
        pit
    }

    fn feed(&mut self, writes: &[Write]) {
        self.now += Duration::from_millis(50);
        let batch = self.engine.ingest(writes, self.now);
        self.take(&batch);
    }

    fn take(&mut self, batch: &Batch) {
        for write in batch.writes.iter().filter(|w| w.id.device == PANEL) {
            self.shown[usize::from(write.id.index)] = (write.value, write.colour);
            self.writes
                .push((write.id.index, write.value, write.colour));
        }
    }

    fn lamp(&self, led: u8) -> (u8, Option<LampColour>) {
        self.shown[usize::from(led)]
    }
}

const BUTTON: u8 = 1;
const MIRROR: u8 = 2;
const PLAIN: u8 = 3;
const KNOBS: u8 = 4;

#[test]
fn each_block_lights_in_its_own_colour_and_none_is_dark() {
    let mut pit = Pit::loaded();
    assert_eq!(
        pit.lamp(BUTTON),
        (0, None),
        "nothing holds: dark, no colour"
    );
    pit.feed(&[w(LAMPS, 0b10)]);
    assert_eq!(pit.lamp(BUTTON), (255, Some(GREEN)));
    pit.feed(&[w(LAMPS, 0b01)]);
    assert_eq!(pit.lamp(BUTTON), (255, Some(RED)));
}

#[test]
fn two_blocks_holding_at_once_show_the_first_listed() {
    let mut pit = Pit::loaded();
    pit.feed(&[w(LAMPS, 0b11)]);
    assert_eq!(pit.lamp(BUTTON), (255, Some(RED)));
}

#[test]
fn a_colour_change_at_one_brightness_is_written() {
    let mut pit = Pit::loaded();
    pit.feed(&[w(LAMPS, 0b11)]);
    pit.writes.clear();
    // The caution goes out with the gear still down: full either way, so
    // only the colour moves, and that alone has to reach the panel.
    pit.feed(&[w(LAMPS, 0b10)]);
    assert!(
        pit.writes.contains(&(BUTTON, 255, Some(GREEN))),
        "{:?}",
        pit.writes
    );
}

#[test]
fn a_lamp_that_mirrors_another_keeps_its_own_colour() {
    let mut pit = Pit::loaded();
    pit.feed(&[w(LAMPS, 0b01)]);
    assert_eq!(pit.lamp(MIRROR), (255, Some(BLUE)));
    pit.feed(&[w(LAMPS, 0b10)]);
    assert_eq!(pit.lamp(MIRROR), (255, Some(BLUE)));
    pit.feed(&[w(LAMPS, 0)]);
    assert_eq!(pit.lamp(MIRROR), (0, None));
}

#[test]
fn a_row_naming_no_colour_leaves_the_devices_own() {
    let mut pit = Pit::loaded();
    pit.feed(&[w(LAMPS, 0b01)]);
    assert_eq!(pit.lamp(PLAIN), (255, None));
}

#[test]
fn with_pick_latest_the_knob_turned_last_gives_the_colour() {
    let mut pit = Pit::loaded();
    pit.feed(&[w(KNOB_B, 6)]);
    assert_eq!(pit.lamp(KNOBS), (191, Some(BLUE)));
    // A turned down below B: still its value and its colour.
    pit.feed(&[w(KNOB_A, 2)]);
    assert_eq!(pit.lamp(KNOBS), (63, Some(RED)));
}

#[test]
fn going_dark_is_written_once_whatever_colour_it_was() {
    let mut pit = Pit::loaded();
    pit.feed(&[w(LAMPS, 0b01)]);
    pit.feed(&[w(LAMPS, 0)]);
    pit.writes.clear();
    pit.feed(&[w(LAMPS, 0)]);
    pit.feed(&[w(LAMPS, 0b100)]);
    assert!(
        !pit.writes.iter().any(|(led, ..)| *led == BUTTON),
        "{:?}",
        pit.writes
    );
}
