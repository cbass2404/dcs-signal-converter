//! Boards the user added: kept in their own folder, loaded after the shipped
//! inventory, and never able to stop it loading.

use std::path::{Path, PathBuf};

use dsc_config::{user_devices, DeviceInventory, DeviceSpec};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d =
            std::env::temp_dir().join(format!("dsc-user-devices-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shipped() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/devices")
}

fn board(key: &str, lamps: &[&str]) -> DeviceSpec {
    let leds: Vec<String> = lamps
        .iter()
        .enumerate()
        .map(|(i, n)| format!(r#"{{"index": {i}, "name": "{n}", "kind": "indicator", "max": 1}}"#))
        .collect();
    serde_json::from_str(&format!(
        r#"{{"key": "{key}", "display_name": "{key}", "protocol": "dcs-bios-sketch", "usb_pid": 0,
            "parts": [{{"part_id": 0, "leds": [{}]}}]}}"#,
        leds.join(",")
    ))
    .unwrap()
}

#[test]
fn a_board_is_saved_replaced_and_removed_by_key() {
    let dir = Dir::new("save");
    user_devices::save(&dir.0, &board("Arduino_Panel", &["FIRE"])).unwrap();
    user_devices::save(&dir.0, &board("Arduino_Other", &["GEAR"])).unwrap();
    user_devices::save(&dir.0, &board("Arduino_Panel", &["FIRE", "HOOK"])).unwrap();
    let read = user_devices::read(&dir.0).unwrap();
    assert_eq!(read.len(), 2, "the second save of a key replaces it");
    assert_eq!(read[0].leds().count(), 2);

    assert!(user_devices::remove(&dir.0, "Arduino_Panel").unwrap());
    assert!(!user_devices::remove(&dir.0, "Arduino_Panel").unwrap());
    assert_eq!(user_devices::read(&dir.0).unwrap().len(), 1);

    let text = std::fs::read_to_string(dir.0.join(user_devices::FILE)).unwrap();
    assert!(text.contains("\r\n"), "written CRLF like every other file");
}

#[test]
fn the_users_boards_come_after_the_shipped_inventory() {
    let dir = Dir::new("merge");
    let alone = DeviceInventory::load_dir(&shipped()).unwrap().devices.len();
    let (inv, notes) = DeviceInventory::load_with_user(&shipped(), &dir.0).unwrap();
    assert_eq!(
        (inv.devices.len(), notes.len()),
        (alone, 0),
        "no folder, no change"
    );

    user_devices::save(&dir.0, &board("Arduino_Panel", &["FIRE"])).unwrap();
    let (inv, notes) = DeviceInventory::load_with_user(&shipped(), &dir.0).unwrap();
    assert_eq!(inv.devices.len(), alone + 1);
    assert_eq!(inv.devices.last().unwrap().key, "Arduino_Panel");
    assert!(notes.is_empty());
}

#[test]
fn a_board_with_a_shipped_key_is_left_out_saying_so() {
    let dir = Dir::new("clash");
    user_devices::save(&dir.0, &board("TAKEOFF_PLANEL_2", &["FIRE"])).unwrap();
    let (inv, notes) = DeviceInventory::load_with_user(&shipped(), &dir.0).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("left out"));
    assert_ne!(
        inv.device("TAKEOFF_PLANEL_2").unwrap().protocol,
        dsc_config::SKETCH_PROTOCOL,
        "the shipped one stands"
    );
}

#[test]
fn a_broken_user_file_never_stops_the_shipped_inventory() {
    let dir = Dir::new("broken");
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(dir.0.join(user_devices::FILE), "{ not json").unwrap();
    let (inv, notes) = DeviceInventory::load_with_user(&shipped(), &dir.0).unwrap();
    assert!(inv.device("TAKEOFF_PLANEL_2").is_some());
    assert!(notes[0].contains("could not be read"), "{notes:?}");
}

#[test]
fn a_shared_profile_carries_nothing_of_a_board_this_pc_added() {
    let mut p: dsc_config::Profile = serde_json::from_str(
        r#"{"schema_version": 2, "name": "T", "aircraft": ["TEST"], "module": "TEST",
            "bindings": [
              {"device": "Arduino_Panel", "led": "FIRE", "always": true},
              {"device": "TAKEOFF_PLANEL_2", "led": "SL", "always": true},
              {"device": "TAKEOFF_PLANEL_2", "led": "Backlight",
               "same_as": "FIRE", "same_as_device": "Arduino_Panel"}
            ],
            "disabled_devices": ["Arduino_Panel", "CarrierAce_UFC"],
            "follows": {"Arduino_Copy": "Arduino_Panel", "MCDU_CoPilot": "MCDU_Captain"}}"#,
    )
    .unwrap();
    p.screens
        .insert("Arduino_Panel".into(), dsc_config::PageSlots::empty(6));
    let boards = ["Arduino_Panel".to_string(), "Arduino_Copy".to_string()].into();
    assert!(p.names_any(&boards));
    let shared = p.without_devices(&boards);
    assert!(
        !shared.names_any(&boards),
        "names_any and without_devices agree"
    );

    let rows: Vec<(&str, &str)> = shared
        .bindings
        .iter()
        .map(|b| (b.device.as_str(), b.led.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("TAKEOFF_PLANEL_2", "SL"),
            ("TAKEOFF_PLANEL_2", "Backlight")
        ]
    );
    let mirror = &shared.bindings[1];
    assert!(
        mirror.same_as.is_none() && mirror.same_as_device.is_none(),
        "a lamp that followed the board is left for the other user to set"
    );
    assert_eq!(shared.disabled_devices, ["CarrierAce_UFC"]);
    assert_eq!(shared.follows.len(), 1, "{:?}", shared.follows);
    assert!(shared.screens.is_empty());
}

/// The leak this exists to stop: a development checkout flies the shipped
/// defaults, and adding rows for every lamp used to write a user's board
/// into every tracked profile at the next start.
#[test]
fn adding_missing_rows_never_writes_a_users_board_into_a_profile() {
    let dir = Dir::new("no-rows");
    let boards = dir.0.join("user-devices");
    let profiles = dir.0.join("defaults");
    std::fs::create_dir_all(&profiles).unwrap();
    user_devices::save(&boards, &board("Arduino_Panel", &["FIRE"])).unwrap();
    let (inv, _) = DeviceInventory::load_with_user(&shipped(), &boards).unwrap();
    assert!(inv.device("Arduino_Panel").unwrap().user);

    let stub = dsc_config::Profile::stub("T", "TEST", "TEST", &inv);
    assert!(stub.bindings.iter().all(|b| b.device != "Arduino_Panel"));
    assert!(
        !stub.bindings.is_empty(),
        "shipped lamps still get their rows"
    );
    stub.save(&profiles.join("t.json")).unwrap();

    // Defaults and active one folder, as a development checkout has them.
    dsc_config::Profiles::new(&profiles, &profiles)
        .merge_new(&inv, "dev")
        .unwrap();
    let after = std::fs::read_to_string(profiles.join("t.json")).unwrap();
    assert!(!after.contains("Arduino_Panel"), "{after}");
}

#[test]
fn a_board_cannot_say_it_is_shipped_or_not() {
    let spec: DeviceSpec = serde_json::from_str(
        r#"{"key": "X", "display_name": "X", "usb_pid": 0, "parts": [], "user": true}"#,
    )
    .unwrap();
    assert!(!spec.user, "only the loader decides");
}
