//! VIRPIL Controls devices: finding one by its USB identity, and making an
//! inventory entry for one from the lights the user declares.
//!
//! Every VIRPIL device is one the user adds, never a shipped entry. Two
//! control panels of one model share a product id and a product string, a
//! base takes whichever grip is fitted, and nobody here owns the whole
//! range, so only the user can say which unit is which and what its LEDs
//! light. The serial number tells units apart. See docs/PROTOCOL-VIRPIL.md.
//!
//! Nothing here opens a device: listing reads only what Windows already
//! holds.

use std::collections::BTreeSet;
use std::ffi::CString;

use dsc_config::{
    DeviceSpec, HidPlace, LampColour, Led, LedKind, Part, VIRPIL_PROTOCOL, VIRPIL_USAGE_PAGE,
    VIRPIL_VENDOR_ID,
};
use thiserror::Error;

/// A VIRPIL device plugged in now: its LED interface, as the system lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub pid: u16,
    /// What it calls itself, such as `L-VPC Rotor TCS PLUS`.
    pub product: String,
    pub serial_number: String,
    /// Where the LED interface is opened.
    pub path: CString,
}

/// Every VIRPIL device plugged in, by its LED interface: the one on the
/// vendor usage page. Its joystick interface is left out, so each device is
/// listed once.
pub fn units(api: &hidapi::HidApi) -> Vec<Unit> {
    api.device_list()
        .filter(|d| d.vendor_id() == VIRPIL_VENDOR_ID && d.usage_page() == VIRPIL_USAGE_PAGE)
        .map(|d| Unit {
            pid: d.product_id(),
            product: d.product_string().unwrap_or_default().trim().to_string(),
            serial_number: d.serial_number().unwrap_or_default().trim().to_string(),
            path: d.path().to_owned(),
        })
        .collect()
}

/// The unit `place` names among `units`, if it can be told apart.
///
/// A serial number decides, whatever the product id is now, since VIRPIL's
/// tool can change that. Without one, a single unit of that id is the one,
/// and with two there is no telling.
pub fn find<'a>(place: &HidPlace, units: &'a [Unit]) -> Option<&'a Unit> {
    if place.vid != VIRPIL_VENDOR_ID {
        return None;
    }
    if !place.serial_number.is_empty() {
        return units
            .iter()
            .find(|u| u.serial_number == place.serial_number);
    }
    let mut same = units.iter().filter(|u| u.pid == place.pid);
    match (same.next(), same.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// Where `unit` will be found again.
pub fn place_of(unit: &Unit) -> HidPlace {
    HidPlace {
        vid: VIRPIL_VENDOR_ID,
        pid: unit.pid,
        serial_number: unit.serial_number.clone(),
    }
}

/// Which board of a device an LED is on, as the LED report addresses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Board {
    /// The board on the USB cable.
    OnBoard,
    /// An add-board plugged into it, such as a grip.
    Slave,
    /// The third board some devices have.
    Extra,
}

impl Board {
    pub const ALL: [Board; 3] = [Board::OnBoard, Board::Slave, Board::Extra];

    /// The board byte of the LED report, which is also the part id its lamps
    /// sit under.
    pub fn id(self) -> u8 {
        match self {
            Board::OnBoard => 0x66,
            Board::Slave => 0x67,
            Board::Extra => 0x68,
        }
    }

    pub fn from_id(id: u32) -> Option<Board> {
        Board::ALL.into_iter().find(|b| u32::from(b.id()) == id)
    }

    /// What it is called in files and the window.
    pub fn name(self) -> &'static str {
        match self {
            Board::OnBoard => "on-board",
            Board::Slave => "slave",
            Board::Extra => "extra",
        }
    }

    pub fn from_name(name: &str) -> Option<Board> {
        Board::ALL
            .into_iter()
            .find(|b| b.name().eq_ignore_ascii_case(name.trim()))
    }

    fn part_name(self) -> &'static str {
        match self {
            Board::OnBoard => "On-board",
            Board::Slave => "Slave board",
            Board::Extra => "Extra board",
        }
    }
}

/// The highest LED number a board has.
pub const LEDS_PER_BOARD: u8 = 20;

/// One light the user declared: what it is called, which LED it is and the
/// colour it shows at full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Light {
    pub label: String,
    pub board: Board,
    /// 1 to [`LEDS_PER_BOARD`], as VIRPIL's tool numbers them.
    pub led: u8,
    pub colour: LampColour,
    pub backlight: bool,
    /// The lamp name it already has, for a light on a unit being edited.
    /// Profile rows are keyed by it, so it holds through a new label.
    pub name: Option<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VirpilError {
    #[error("give the device a name")]
    NoName,
    #[error("add at least one light")]
    NoLights,
    #[error("light {0} has no name")]
    Unnamed(usize),
    #[error("two lights are called {0:?}; a profile could not say which it means")]
    NameTwice(String),
    #[error("{0}: an LED number is 1 to 20")]
    NoSuchLed(String),
    #[error("{0} is the same LED as another light")]
    LedTwice(String),
}

/// The inventory entry for the unit at `place`, holding `lights`.
///
/// Each board's lights sit under a part whose id is the board byte and each
/// light's index is its LED number, so the backend reads where to write
/// straight off a lamp. Every light is a dimmer: the brightness scales its
/// colour. Lamp names come from the labels as a key does, and a light that
/// already has a name keeps it.
pub fn spec(name: &str, place: HidPlace, lights: &[Light]) -> Result<DeviceSpec, VirpilError> {
    let name = name.trim();
    let device_key = crate::key(name);
    if device_key.is_empty() {
        return Err(VirpilError::NoName);
    }
    if lights.is_empty() {
        return Err(VirpilError::NoLights);
    }
    let mut names = BTreeSet::new();
    let mut leds_taken = BTreeSet::new();
    let mut parts: Vec<Part> = Vec::new();
    for (i, light) in lights.iter().enumerate() {
        let label = light.label.trim();
        if crate::key(label).is_empty() {
            return Err(VirpilError::Unnamed(i + 1));
        }
        let lamp = match &light.name {
            Some(kept) if !kept.is_empty() => kept.clone(),
            _ => crate::key(label),
        };
        if !names.insert(lamp.to_ascii_lowercase()) {
            return Err(VirpilError::NameTwice(label.to_string()));
        }
        if !(1..=LEDS_PER_BOARD).contains(&light.led) {
            return Err(VirpilError::NoSuchLed(label.to_string()));
        }
        if !leds_taken.insert((light.board, light.led)) {
            return Err(VirpilError::LedTwice(label.to_string()));
        }
        let part_id = u32::from(light.board.id());
        let at = match parts.iter().position(|p| p.part_id == part_id) {
            Some(at) => at,
            None => {
                parts.push(Part {
                    part_id,
                    other_part_ids: Vec::new(),
                    name: light.board.part_name().to_string(),
                    leds: Vec::new(),
                    display: None,
                    motor: None,
                    grip: Default::default(),
                });
                parts.len() - 1
            }
        };
        parts[at].leds.push(Led {
            index: light.led,
            name: lamp,
            label: label.to_string(),
            kind: LedKind::Dimmer,
            max: Some(255),
            on_value: Some(255),
            // The user said which LED; nothing can check that but flying it.
            verified: false,
            note: String::new(),
            governs: Vec::new(),
            lights_display: false,
            backlight: light.backlight,
            bios: None,
            colour: Some(light.colour),
        });
    }
    parts.sort_by_key(|p| p.part_id);
    Ok(DeviceSpec {
        key: device_key,
        display_name: name.to_string(),
        product_name: name.to_string(),
        protocol: VIRPIL_PROTOCOL.to_string(),
        usb_pid: dsc_config::UsbPids::one(place.pid),
        parts,
        buttons: Vec::new(),
        page_keys: Vec::new(),
        serial: None,
        hid: Some(place),
        user: false,
    })
}

/// The lights of a unit as `spec` was given them, for editing it again.
pub fn lights_of(spec: &DeviceSpec) -> Vec<Light> {
    spec.parts
        .iter()
        .filter_map(|p| Board::from_id(p.part_id).map(|b| (p, b)))
        .flat_map(|(p, board)| {
            p.leds.iter().map(move |l| Light {
                label: if l.label.is_empty() {
                    l.name.clone()
                } else {
                    l.label.clone()
                },
                board,
                led: l.index,
                colour: l.colour.unwrap_or(LampColour::GREEN),
                backlight: l.backlight,
                name: Some(l.name.clone()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(pid: u16, serial: &str) -> Unit {
        Unit {
            pid,
            product: "L-VPC Rotor TCS PLUS".into(),
            serial_number: serial.into(),
            path: CString::new(format!("{pid}{serial}")).unwrap(),
        }
    }

    fn place(pid: u16, serial: &str) -> HidPlace {
        HidPlace {
            vid: VIRPIL_VENDOR_ID,
            pid,
            serial_number: serial.into(),
        }
    }

    #[test]
    fn a_serial_number_finds_its_unit_whatever_its_id_is_now() {
        let units = [unit(0x832E, "080B2200"), unit(0x832E, "080B2201")];
        assert_eq!(
            find(&place(0x832E, "080B2201"), &units)
                .unwrap()
                .serial_number,
            "080B2201"
        );
        let renumbered = [unit(0x032E, "080B2200")];
        assert!(find(&place(0x832E, "080B2200"), &renumbered).is_some());
        assert!(find(&place(0x832E, "FFFF"), &units).is_none());
    }

    #[test]
    fn without_a_serial_number_only_a_lone_unit_of_its_id_is_found() {
        let one = [unit(0x825B, ""), unit(0x8194, "")];
        assert_eq!(find(&place(0x825B, ""), &one).unwrap().pid, 0x825B);
        let two = [unit(0x825B, ""), unit(0x825B, "")];
        assert!(find(&place(0x825B, ""), &two).is_none());
    }

    #[test]
    fn another_vendors_place_finds_nothing() {
        let mut other = place(0x832E, "080B2200");
        other.vid = 0x04D8;
        assert!(find(&other, &[unit(0x832E, "080B2200")]).is_none());
    }

    fn light(label: &str, board: Board, led: u8) -> Light {
        Light {
            label: label.into(),
            board,
            led,
            colour: LampColour::GREEN,
            backlight: true,
            name: None,
        }
    }

    #[test]
    fn lights_sit_under_their_board_at_their_led_number() {
        let s = spec(
            " AH-64 Collective ",
            place(0x832E, "080B2200"),
            &[
                light("TADS / PNVS", Board::Slave, 2),
                light("Base", Board::OnBoard, 20),
                light("ND / RESET", Board::Slave, 1),
            ],
        )
        .unwrap();
        assert_eq!(
            (s.key.as_str(), s.protocol.as_str()),
            ("AH_64_Collective", VIRPIL_PROTOCOL)
        );
        let parts: Vec<(u32, Vec<(u8, &str)>)> = s
            .parts
            .iter()
            .map(|p| {
                (
                    p.part_id,
                    p.leds.iter().map(|l| (l.index, l.name.as_str())).collect(),
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                (0x66, vec![(20, "Base")]),
                (0x67, vec![(2, "TADS_PNVS"), (1, "ND_RESET")]),
            ]
        );
        let led = &s.parts[1].leds[0];
        assert_eq!(
            (led.kind, led.max, led.colour),
            (LedKind::Dimmer, Some(255), Some(LampColour::GREEN))
        );
        assert_eq!(s.hid.unwrap().serial_number, "080B2200");
    }

    #[test]
    fn a_unit_is_refused_what_a_profile_or_the_report_could_not_take() {
        let refused =
            |name: &str, lights: &[Light]| spec(name, place(0x832E, ""), lights).unwrap_err();
        let ok = light("A", Board::Slave, 1);
        assert_eq!(refused(" ", std::slice::from_ref(&ok)), VirpilError::NoName);
        assert_eq!(refused("Grip", &[]), VirpilError::NoLights);
        assert_eq!(
            refused("Grip", &[light("/", Board::Slave, 1)]),
            VirpilError::Unnamed(1)
        );
        assert_eq!(
            refused("Grip", &[ok.clone(), light("a", Board::Slave, 2)]),
            VirpilError::NameTwice("a".into())
        );
        for led in [0, 21] {
            assert_eq!(
                refused("Grip", &[light("B", Board::Slave, led)]),
                VirpilError::NoSuchLed("B".into())
            );
        }
        assert_eq!(
            refused("Grip", &[ok, light("B", Board::Slave, 1)]),
            VirpilError::LedTwice("B".into())
        );
    }

    #[test]
    fn the_same_led_number_on_two_boards_is_two_lights() {
        let s = spec(
            "Grip",
            place(0x832E, ""),
            &[light("A", Board::OnBoard, 1), light("B", Board::Slave, 1)],
        );
        assert!(s.is_ok());
    }

    #[test]
    fn a_unit_edited_again_gives_back_its_lights_with_their_names() {
        let mut renamed = light("Cursor", Board::Slave, 7);
        renamed.colour = LampColour {
            r: 0xFF,
            g: 0,
            b: 0,
        };
        let s = spec("Grip", place(0x832E, ""), &[renamed]).unwrap();
        let back = lights_of(&s);
        assert_eq!(
            back,
            [Light {
                name: Some("Cursor".into()),
                ..light("Cursor", Board::Slave, 7)
            }]
            .map(|l| Light {
                colour: LampColour {
                    r: 0xFF,
                    g: 0,
                    b: 0
                },
                ..l
            })
        );
    }

    #[test]
    fn a_board_is_named_and_numbered_both_ways() {
        for b in Board::ALL {
            assert_eq!(Board::from_id(u32::from(b.id())), Some(b));
            assert_eq!(Board::from_name(b.name()), Some(b));
        }
        assert_eq!(Board::from_id(0x64), None, "the reset is no board");
    }
}
