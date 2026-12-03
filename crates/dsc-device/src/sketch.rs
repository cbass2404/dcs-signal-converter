//! Boards running a stock DCS-BIOS Arduino sketch: finding one on a USB
//! serial port, and making an inventory entry for one from what the user
//! declares.
//!
//! A sketch cannot say what it is, so a board is found by the USB identity
//! saved when the user added it: vendor and product id, then the serial
//! number to tell two of the same board apart, then the port it was on. The
//! daemon and the editor both find boards this way, so they cannot disagree
//! about whether one is plugged in.
//!
//! Nothing here opens a port.

use std::collections::BTreeSet;

use dsc_config::{
    BiosTarget, DeviceSpec, Led, LedKind, Part, SerialPlace, DEFAULT_BAUD, SKETCH_PROTOCOL,
};
use serialport::{SerialPortInfo, SerialPortType};
use thiserror::Error;

/// A key from a name: each part reduced to letters, digits and underscores,
/// joined by underscores, empty parts left out. `"Hornet Sim Shop UFC"` is
/// `Hornet_Sim_Shop_UFC`, so the same name makes the same key on every PC.
fn key(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// A USB serial port as the system lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPort {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub serial_number: String,
    /// What the board calls itself: the product name its firmware puts in
    /// its USB descriptor, such as `HSS ButtonBox`. Empty when it gives none,
    /// rather than the driver's words, which name no board.
    pub what: String,
}

/// Every USB serial port there now. Other kinds of port are left out: a
/// sketch board is always on USB, and only USB says who is there.
pub fn usb_ports() -> Vec<UsbPort> {
    let named = own_names();
    let mut ports: Vec<UsbPort> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter_map(
            |SerialPortInfo {
                 port_name,
                 port_type,
             }| match port_type {
                SerialPortType::UsbPort(u) => Some(UsbPort {
                    name: port_name,
                    vid: u.vid,
                    pid: u.pid,
                    serial_number: u.serial_number.unwrap_or_default(),
                    what: String::new(),
                }),
                _ => None,
            },
        )
        .collect();
    for port in &mut ports {
        if let Some(name) = named.get(&port.name.to_ascii_uppercase()) {
            port.what = name.clone();
        }
    }
    ports
}

/// The name each COM port's board reports for itself over USB, by port name
/// in capitals.
///
/// The serial port listing gives only the driver's words for it, "USB Serial
/// Device" from "Microsoft" for every board on the inbox driver. The board's
/// own product string, which a sketch's build can set, is a device property
/// Windows keeps as the bus-reported description.
#[cfg(windows)]
fn own_names() -> std::collections::HashMap<String, String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDevicePropertyW, SetupDiGetDeviceRegistryPropertyW, DIGCF_PRESENT,
        GUID_DEVCLASS_PORTS, SPDRP_FRIENDLYNAME, SP_DEVINFO_DATA,
    };
    use windows_sys::Win32::Devices::Properties::{
        DEVPKEY_Device_BusReportedDeviceDesc, DEVPROPTYPE, DEVPROP_TYPE_STRING,
    };

    /// A UTF-16 buffer up to its first NUL.
    fn text(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    let mut out = std::collections::HashMap::new();
    // SAFETY: each call is given buffers of the size it is told, the info
    // set is checked before use and destroyed once, and nothing outlives it.
    unsafe {
        let set = SetupDiGetClassDevsW(
            &GUID_DEVCLASS_PORTS,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT,
        );
        if set == -1 {
            return out;
        }
        let mut index = 0;
        loop {
            let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(set, index, &mut info) == 0 {
                break;
            }
            index += 1;
            let mut buf = [0u16; 256];
            let bytes = std::mem::size_of_val(&buf) as u32;
            if SetupDiGetDeviceRegistryPropertyW(
                set,
                &info,
                SPDRP_FRIENDLYNAME,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                bytes,
                std::ptr::null_mut(),
            ) == 0
            {
                continue;
            }
            // "USB Serial Device (COM3)": the port is the last parenthesis.
            let friendly = text(&buf);
            let Some(port) = friendly
                .rsplit_once('(')
                .and_then(|(_, rest)| rest.strip_suffix(')'))
                .filter(|p| p.to_ascii_uppercase().starts_with("COM"))
                .map(str::to_ascii_uppercase)
            else {
                continue;
            };
            let mut kind: DEVPROPTYPE = 0;
            let mut name = [0u16; 256];
            let bytes = std::mem::size_of_val(&name) as u32;
            if SetupDiGetDevicePropertyW(
                set,
                &info,
                &DEVPKEY_Device_BusReportedDeviceDesc,
                &mut kind,
                name.as_mut_ptr().cast(),
                bytes,
                std::ptr::null_mut(),
                0,
            ) != 0
                && kind == DEVPROP_TYPE_STRING
            {
                let name = text(&name).trim().to_string();
                if !name.is_empty() {
                    out.insert(port, name);
                }
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

#[cfg(not(windows))]
fn own_names() -> std::collections::HashMap<String, String> {
    std::collections::HashMap::new()
}

/// The port `place` names among `ports`, if it can be told apart.
///
/// A serial number, when the board has one, decides. Without one, a single
/// board of that kind is the one; with several, only the port it was added
/// on can say which, and if that has gone there is no telling.
pub fn find<'a>(place: &SerialPlace, ports: &'a [UsbPort]) -> Option<&'a UsbPort> {
    let mut same: Vec<&UsbPort> = ports
        .iter()
        .filter(|p| p.vid == place.vid && p.pid == place.pid)
        .collect();
    if !place.serial_number.is_empty() {
        same.retain(|p| p.serial_number == place.serial_number);
        return same.first().copied();
    }
    if same.len() == 1 {
        return same.first().copied();
    }
    same.into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(&place.port))
}

/// Where a board on `port` will be found again.
pub fn place_of(port: &UsbPort) -> SerialPlace {
    SerialPlace {
        vid: port.vid,
        pid: port.pid,
        serial_number: port.serial_number.clone(),
        port: port.name.clone(),
        baud: DEFAULT_BAUD,
        dtr: false,
    }
}

/// One output the user declared: what it is called and where the sketch
/// reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub label: String,
    pub target: BiosTarget,
    pub backlight: bool,
    /// The lamp name it already has, for a light on a board being edited.
    /// Profile rows are keyed by it, so it holds through a new label.
    pub name: Option<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SketchError {
    #[error("give the board a name")]
    NoName,
    #[error("add at least one light")]
    NoOutputs,
    #[error("a board holds at most 256 lights")]
    TooMany,
    #[error("light {0} has no name")]
    Unnamed(usize),
    #[error("two lights are called {0:?}; a profile could not say which it means")]
    NameTwice(String),
    #[error("{0} reads no bits: its mask and shift leave nothing to write")]
    NoField(String),
}

/// The inventory entry for a sketch board on `place`, holding `outputs` in
/// the order given.
///
/// An output one bit wide is an indicator, on at 1; a wider one is a dimmer,
/// its full lamp range filling the field (see [`BiosTarget::field_value`]).
/// Lamp names come from the labels as keys do, so two labels that differ
/// only in spacing or punctuation are the same name and refused. A light
/// that already has a name keeps it, whatever its label says now.
pub fn spec(name: &str, place: SerialPlace, outputs: &[Output]) -> Result<DeviceSpec, SketchError> {
    let name = name.trim();
    let device_key = key(name);
    if device_key.is_empty() {
        return Err(SketchError::NoName);
    }
    if outputs.is_empty() {
        return Err(SketchError::NoOutputs);
    }
    if outputs.len() > 256 {
        return Err(SketchError::TooMany);
    }
    let mut names = BTreeSet::new();
    let mut leds = Vec::with_capacity(outputs.len());
    for (i, out) in outputs.iter().enumerate() {
        let label = out.label.trim();
        if key(label).is_empty() {
            return Err(SketchError::Unnamed(i + 1));
        }
        let lamp = match &out.name {
            Some(kept) if !kept.is_empty() => kept.clone(),
            _ => key(label),
        };
        if !names.insert(lamp.to_ascii_lowercase()) {
            return Err(SketchError::NameTwice(label.to_string()));
        }
        let max = out.target.lamp_max();
        if max == 0 {
            return Err(SketchError::NoField(label.to_string()));
        }
        leds.push(Led {
            index: i as u8,
            name: lamp,
            label: label.to_string(),
            kind: if max == 1 {
                LedKind::Indicator
            } else {
                LedKind::Dimmer
            },
            max: Some(max),
            on_value: Some(max),
            // The user said where it reads; nothing can check that but
            // flying it.
            verified: false,
            note: String::new(),
            governs: Vec::new(),
            lights_display: false,
            backlight: out.backlight,
            bios: Some(out.target.clone()),
        });
    }
    Ok(DeviceSpec {
        key: device_key,
        display_name: name.to_string(),
        product_name: name.to_string(),
        protocol: SKETCH_PROTOCOL.to_string(),
        usb_pid: place.pid,
        parts: vec![Part {
            part_id: 0,
            name: name.to_string(),
            leds,
            display: None,
        }],
        buttons: Vec::new(),
        page_keys: Vec::new(),
        serial: Some(place),
        user: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, serial: &str) -> UsbPort {
        UsbPort {
            name: name.into(),
            vid: 0x2355,
            pid: 0x8071,
            serial_number: serial.into(),
            what: String::new(),
        }
    }

    fn place(serial: &str, at: &str) -> SerialPlace {
        SerialPlace {
            serial_number: serial.into(),
            port: at.into(),
            ..place_of(&port("", ""))
        }
    }

    #[test]
    fn a_serial_number_finds_its_board_on_any_port() {
        let ports = [port("COM3", "A1"), port("COM7", "B2")];
        assert_eq!(find(&place("B2", "COM3"), &ports).unwrap().name, "COM7");
        assert!(find(&place("C3", "COM3"), &ports).is_none());
    }

    #[test]
    fn without_a_serial_number_one_board_is_the_one_and_two_need_the_port() {
        let one = [port("COM9", "")];
        assert_eq!(find(&place("", "COM3"), &one).unwrap().name, "COM9");
        let two = [port("COM3", ""), port("COM4", "")];
        assert_eq!(find(&place("", "com4"), &two).unwrap().name, "COM4");
        assert!(find(&place("", "COM5"), &two).is_none());
    }

    #[test]
    fn another_kind_of_board_is_never_taken() {
        let mut other = port("COM3", "A1");
        other.pid = 0x0001;
        assert!(find(&place("", "COM3"), &[other]).is_none());
    }

    fn output(label: &str, mask: u16, shift: u8) -> Output {
        Output {
            label: label.into(),
            target: BiosTarget {
                module: "FA-18C_hornet".into(),
                signal: "INST_PNL_DIMMER".into(),
                address: 0x7546,
                mask,
                shift,
            },
            backlight: false,
            name: None,
        }
    }

    #[test]
    fn a_relabelled_light_keeps_its_name_and_a_new_one_cannot_take_it() {
        let kept = Output {
            name: Some("Master_Caution".into()),
            ..output("Caution", 1, 0)
        };
        let s = spec("UFC", place("", "COM3"), std::slice::from_ref(&kept)).unwrap();
        let led = &s.parts[0].leds[0];
        assert_eq!(
            (led.name.as_str(), led.label.as_str()),
            ("Master_Caution", "Caution")
        );
        assert_eq!(
            spec(
                "UFC",
                place("", "COM3"),
                &[kept, output("Master Caution", 2, 1)]
            )
            .unwrap_err(),
            SketchError::NameTwice("Master Caution".into())
        );
    }

    #[test]
    fn a_sketch_board_takes_its_name_and_lights_as_declared() {
        let s = spec(
            " Hornet Sim Shop UFC ",
            place("HIDND", "COM3"),
            &[
                output("Backlight", 0xffff, 0),
                output("Master Caution", 0x0008, 3),
            ],
        )
        .unwrap();
        assert_eq!(s.key, "Hornet_Sim_Shop_UFC");
        assert_eq!(s.display_name, "Hornet Sim Shop UFC");
        assert_eq!(s.protocol, SKETCH_PROTOCOL);
        let leds = &s.parts[0].leds;
        assert_eq!(
            (leds[0].name.as_str(), leds[0].kind, leds[0].max),
            ("Backlight", LedKind::Dimmer, Some(255))
        );
        assert_eq!(
            (
                leds[1].name.as_str(),
                leds[1].index,
                leds[1].kind,
                leds[1].on_value
            ),
            ("Master_Caution", 1, LedKind::Indicator, Some(1))
        );
        assert_eq!(s.serial.unwrap().serial_number, "HIDND");
    }

    #[test]
    fn a_sketch_board_is_refused_what_a_profile_could_not_bind() {
        let at = || place("", "COM3");
        let refused = |name: &str, outs: &[Output]| spec(name, at(), outs).unwrap_err();
        assert_eq!(refused("  ", &[output("A", 1, 0)]), SketchError::NoName);
        assert_eq!(refused("UFC", &[]), SketchError::NoOutputs);
        assert_eq!(
            refused("UFC", &[output("-", 1, 0)]),
            SketchError::Unnamed(1)
        );
        assert_eq!(
            refused(
                "UFC",
                &[
                    output("Master Caution", 1, 0),
                    output("master-caution", 2, 1)
                ]
            ),
            SketchError::NameTwice("master-caution".into())
        );
        assert_eq!(
            refused("UFC", &[output("Odd", 0, 16)]),
            SketchError::NoField("Odd".into())
        );
    }
}
