//! Devices the user adds: boards running a stock DCS-BIOS Arduino sketch,
//! and VIRPIL Controls devices. Neither can say what lights it has, so the
//! user declares them light by light. Each is kept in the user's own devices
//! folder.
//!
//! Nothing here opens a port or a device: a sketch has nothing to ask, and
//! opening a serial port can reset the board. A VIRPIL device is only
//! listed, from what Windows already holds.

use std::collections::BTreeMap;

use dsc_config::paths::Paths;
use dsc_config::user_devices;
use dsc_device::sketch::{self as sketch, UsbPort};
use dsc_device::virpil;

use crate::{fail, Reply};

/// A board the user added.
#[derive(serde::Serialize)]
pub struct SavedBoard {
    pub key: String,
    pub display_name: String,
    /// `sketch` or `virpil`: which form edits it.
    pub kind: &'static str,
    pub lamps: usize,
    /// A sketch board's serial port, now or when added; a VIRPIL device's
    /// USB serial number.
    pub port: Option<String>,
    /// It is not plugged in now.
    pub missing: bool,
}

/// A board as the window lists it, found among `usb` or `units` as the
/// converter finds it, wherever Windows put it this time. One with no place,
/// such as a board of a protocol since dropped, is never found.
fn saved(spec: &dsc_config::DeviceSpec, usb: &[UsbPort], units: &[virpil::Unit]) -> SavedBoard {
    if spec.protocol == dsc_config::VIRPIL_PROTOCOL {
        let place = spec.hid.as_ref();
        return SavedBoard {
            key: spec.key.clone(),
            display_name: spec.display_name.clone(),
            kind: "virpil",
            lamps: spec.leds().count(),
            missing: place.and_then(|p| virpil::find(p, units)).is_none(),
            port: place
                .map(|p| p.serial_number.clone())
                .filter(|s| !s.is_empty()),
        };
    }
    let found = spec.serial.as_ref().and_then(|p| sketch::find(p, usb));
    SavedBoard {
        key: spec.key.clone(),
        display_name: spec.display_name.clone(),
        kind: "sketch",
        lamps: spec.leds().count(),
        missing: found.is_none(),
        port: found
            .map(|p| p.name.clone())
            .or_else(|| spec.serial.as_ref().map(|p| p.port.clone())),
    }
}

/// The boards already added. Opens nothing.
#[tauri::command]
pub fn boards_list() -> Reply<Vec<SavedBoard>> {
    let paths = Paths::resolve();
    let usb = sketch::usb_ports();
    let units = virpil_units_now()?;
    Ok(user_devices::read(&paths.user_devices)
        .map_err(|e| fail("reading the added boards", e))?
        .iter()
        .map(|spec| saved(spec, &usb, &units))
        .collect())
}

/// A USB serial port a sketch board could be on.
#[derive(serde::Serialize)]
pub struct SketchPort {
    /// The port's name, such as `COM3`; what `sketch_add` takes.
    pub place: String,
    /// What USB says is there, when it says.
    pub what: String,
    /// The added board found on this port, by name, if one is.
    pub taken_by: Option<String>,
    /// That board's key, so the window editing it knows the port is its own.
    pub taken_key: Option<String>,
}

/// Every USB serial port there now, for a sketch board to be added on.
/// Opens nothing, so a board is not reset by being listed.
#[tauri::command]
pub fn sketch_ports() -> Reply<Vec<SketchPort>> {
    let paths = Paths::resolve();
    let usb = sketch::usb_ports();
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    Ok(usb
        .iter()
        .map(|port| {
            let on = added.iter().find(|d| {
                d.serial
                    .as_ref()
                    .and_then(|p| sketch::find(p, &usb))
                    .is_some_and(|p| p.name == port.name)
            });
            SketchPort {
                place: port.name.clone(),
                what: port.what.clone(),
                taken_by: on.map(|d| d.display_name.clone()),
                taken_key: on.map(|d| d.key.clone()),
            }
        })
        .collect())
}

/// Where a sketch reads `signal` of `module`, from the catalogue built from
/// the user's own DCS-BIOS. Addresses never move between releases, so it
/// is the address a sketch built against any release reads.
#[tauri::command]
pub fn bios_target(module: String, signal: String) -> Reply<dsc_config::BiosTarget> {
    let paths = Paths::resolve();
    let m = dsc_config::Module::load(&paths.catalogue.join(format!("{module}.json")))
        .map_err(|e| fail(&format!("reading {module}"), e))?;
    let out = m
        .signal(&signal)
        .and_then(|s| s.primary())
        .ok_or_else(|| format!("{signal} is not in {module}"))?;
    if out.r#type == "string" || out.max_length.is_some() {
        return Err(format!(
            "{signal} is text; a light on a sketch board reads a number"
        ));
    }
    Ok(dsc_config::BiosTarget {
        module,
        signal,
        address: out.address,
        mask: out.mask.unwrap_or(u16::MAX),
        shift: out.shift,
    })
}

/// One light of a sketch board, as the window declares it.
#[derive(serde::Deserialize)]
pub struct SketchOutput {
    pub label: String,
    #[serde(default)]
    pub backlight: bool,
    pub target: dsc_config::BiosTarget,
    /// Its lamp name, for a light the board already had. Rows in every
    /// profile are keyed by it, so it holds through a new label.
    #[serde(default)]
    pub name: Option<String>,
}

/// A board as it was added, for the window to edit.
#[derive(serde::Serialize)]
pub struct BoardSetup {
    pub key: String,
    pub display_name: String,
    /// The port it is on now; None when it is not plugged in.
    pub port: Option<String>,
    /// The port it was last seen on.
    pub last_port: String,
    pub lights: Vec<LightSetup>,
}

/// One light of a board as it was added.
#[derive(serde::Serialize)]
pub struct LightSetup {
    pub name: String,
    pub label: String,
    pub backlight: bool,
    pub target: dsc_config::BiosTarget,
}

/// The board `key` as it was added. Opens nothing.
#[tauri::command]
pub fn board_setup(key: String) -> Reply<BoardSetup> {
    let paths = Paths::resolve();
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    let spec = added
        .iter()
        .find(|d| d.key == key)
        .ok_or("That board is no longer added.")?;
    let usb = sketch::usb_ports();
    let place = spec.serial.as_ref();
    Ok(BoardSetup {
        key: spec.key.clone(),
        display_name: spec.display_name.clone(),
        port: place
            .and_then(|p| sketch::find(p, &usb))
            .map(|p| p.name.clone()),
        last_port: place.map(|p| p.port.clone()).unwrap_or_default(),
        lights: spec
            .leds()
            .map(|(_, led)| LightSetup {
                name: led.name.clone(),
                label: if led.label.is_empty() {
                    led.name.clone()
                } else {
                    led.label.clone()
                },
                backlight: led.backlight,
                target: led.bios.clone().unwrap_or(dsc_config::BiosTarget {
                    module: String::new(),
                    signal: String::new(),
                    address: 0,
                    mask: u16::MAX,
                    shift: 0,
                }),
            })
            .collect(),
    })
}

/// The board `sketch_add` or `sketch_edit` would keep, checked as they check
/// it, the USB ports there now, and the board as it was before, when
/// `editing` names one. An edited board given no `place` stays where it is,
/// plugged in or not.
fn sketch_board(
    paths: &Paths,
    editing: Option<&str>,
    name: &str,
    place: &str,
    outputs: Vec<SketchOutput>,
) -> Reply<(
    dsc_config::DeviceSpec,
    Vec<UsbPort>,
    Option<dsc_config::DeviceSpec>,
)> {
    let usb = sketch::usb_ports();
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    let old = match editing {
        Some(key) => Some(
            added
                .iter()
                .find(|d| d.key == key)
                .cloned()
                .ok_or("That board is no longer added.")?,
        ),
        None => None,
    };
    let others: Vec<&dsc_config::DeviceSpec> = added
        .iter()
        .filter(|d| Some(d.key.as_str()) != editing)
        .collect();
    let (at, port) = match old.as_ref().and_then(|o| o.serial.clone()) {
        Some(kept) if place.is_empty() => (kept, None),
        _ => {
            let port = usb
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(place))
                .ok_or_else(|| format!("{place} is not plugged in now."))?;
            (sketch::place_of(port), Some(port))
        }
    };
    let outputs: Vec<sketch::Output> = outputs
        .into_iter()
        .map(|o| sketch::Output {
            label: o.label,
            target: o.target,
            backlight: o.backlight,
            name: o.name,
        })
        .collect();
    let mut spec = sketch::spec(name, at, &outputs).map_err(|e| e.to_string())?;
    let (shipped, _) = paths
        .inventory()
        .map_err(|e| fail("reading the inventory", e))?;
    // The inventory holds the user's boards too, marked `user`: those are
    // checked against `others` below, and the board being edited is its own.
    if shipped.device(&spec.key).is_some_and(|d| !d.user) {
        return Err(format!(
            "{} is the name of a device this release ships. Give the board another name.",
            spec.display_name
        ));
    }
    if let Some(same) = others.iter().find(|d| d.key == spec.key) {
        return Err(format!(
            "You already have a board called {}. Give this one another name, or remove that one first.",
            same.display_name
        ));
    }
    if let Some(port) = port {
        if let Some(same) = others.iter().find(|d| {
            d.serial
                .as_ref()
                .and_then(|p| sketch::find(p, &usb))
                .is_some_and(|p| p.name == port.name)
        }) {
            return Err(format!(
                "{} is already added on {}. Remove it first to add the board again.",
                same.display_name, port.name
            ));
        }
    }
    // Every profile's rows name the board by its key, so a renamed board
    // keeps the key it was added with.
    if let Some(old) = &old {
        spec.key = old.key.clone();
    }
    Ok((spec, usb, old))
}

/// Check a board as adding or editing it would, refused the same way, so
/// the window can ask about it only once it would be kept. With `key`, the
/// board it names is being edited. Writes nothing.
#[tauri::command]
pub fn sketch_check(
    key: Option<String>,
    name: String,
    place: String,
    outputs: Vec<SketchOutput>,
) -> Reply<()> {
    let paths = Paths::resolve();
    sketch_board(&paths, key.as_deref(), &name, &place, outputs).map(|_| ())
}

/// Keep a DCS-BIOS sketch board on `place` with the lights declared. The
/// port is not opened: a sketch cannot say what it is, so there is nothing
/// to ask, and opening it could reset the board.
#[tauri::command]
pub fn sketch_add(name: String, place: String, outputs: Vec<SketchOutput>) -> Reply<SavedBoard> {
    let paths = Paths::resolve();
    let (spec, usb, _) = sketch_board(&paths, None, &name, &place, outputs)?;
    user_devices::save(&paths.user_devices, &spec).map_err(|e| fail("saving the board", e))?;
    let lamps: Vec<&dsc_config::Led> = spec.leds().map(|(_, led)| led).collect();
    bind_lights(&paths, &spec.key, &lamps, &[])?;
    Ok(saved(&spec, &usb, &[]))
}

/// Keep the board `key` as now declared. Its key and the lamp names of the
/// lights it already had hold, so every profile's rows stay bound. A light
/// taken off comes out of every profile. A light added, or newly made a
/// backlight, is bound as an added board's are. A light pointed at another
/// signal takes the row its new signal gives wherever its row is still the
/// one its old signal gave; a row the user changed stays theirs. Another
/// light given the name of one taken off starts unbound: it is not the
/// light those rows were for.
#[tauri::command]
pub fn sketch_edit(
    key: String,
    name: String,
    place: String,
    outputs: Vec<SketchOutput>,
) -> Reply<SavedBoard> {
    let paths = Paths::resolve();
    let kept: std::collections::BTreeSet<String> =
        outputs.iter().filter_map(|o| o.name.clone()).collect();
    let (spec, usb, old) = sketch_board(&paths, Some(&key), &name, &place, outputs)?;
    let old = old.ok_or("That board is no longer added.")?;
    let gone: std::collections::BTreeSet<String> = old
        .leds()
        .map(|(_, led)| led.name.clone())
        .filter(|n| !kept.contains(n))
        .collect();
    drop_lamps(&paths, &key, &gone)?;
    user_devices::save(&paths.user_devices, &spec).map_err(|e| fail("saving the board", e))?;
    let before: BTreeMap<&str, &dsc_config::Led> = old
        .leds()
        .map(|(_, led)| (led.name.as_str(), led))
        .filter(|(name, _)| kept.contains(*name))
        .collect();
    let mut fresh = Vec::new();
    let mut repointed = Vec::new();
    for (_, led) in spec.leds() {
        match before.get(led.name.as_str()) {
            None => fresh.push(led),
            Some(was) => {
                if was.bios != led.bios {
                    repointed.push((*was, led));
                } else if led.backlight && !was.backlight {
                    fresh.push(led);
                }
            }
        }
    }
    bind_lights(&paths, &spec.key, &fresh, &repointed)?;
    Ok(saved(&spec, &usb, &[]))
}

// ------------------------------------------------------------------ VIRPIL

/// Every VIRPIL device plugged in now. Lists, opens nothing.
fn virpil_units_now() -> Reply<Vec<virpil::Unit>> {
    let api = hidapi::HidApi::new().map_err(|e| format!("looking for VIRPIL devices: {e}"))?;
    Ok(virpil::units(&api))
}

/// What the window picks a VIRPIL device by: its serial number, or for one
/// that reports none, its product id.
fn virpil_ident(serial: &str, pid: u16) -> String {
    if serial.is_empty() {
        format!("pid 0x{pid:04x}")
    } else {
        serial.to_string()
    }
}

/// A VIRPIL device plugged in now, for one to be added.
#[derive(serde::Serialize)]
pub struct VirpilUnit {
    /// What `virpil_add` takes: the serial number, or the product id for a
    /// device that reports none.
    pub place: String,
    /// What it calls itself, such as `L-VPC Rotor TCS PLUS`.
    pub what: String,
    /// The added device found here, by name, if one is.
    pub taken_by: Option<String>,
    pub taken_key: Option<String>,
}

/// Every VIRPIL device plugged in now. Opens nothing.
#[tauri::command]
pub fn virpil_units() -> Reply<Vec<VirpilUnit>> {
    let paths = Paths::resolve();
    let units = virpil_units_now()?;
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    Ok(units
        .iter()
        .map(|u| {
            let on = added.iter().find(|d| {
                d.hid
                    .as_ref()
                    .and_then(|p| virpil::find(p, &units))
                    .is_some_and(|f| f.path == u.path)
            });
            VirpilUnit {
                place: virpil_ident(&u.serial_number, u.pid),
                what: u.product.clone(),
                taken_by: on.map(|d| d.display_name.clone()),
                taken_key: on.map(|d| d.key.clone()),
            }
        })
        .collect())
}

/// One light of a VIRPIL device, as the window declares it and is given it.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct VirpilLight {
    pub label: String,
    /// `on-board`, `slave` or `extra`.
    pub board: String,
    /// 1 to 20.
    pub led: u8,
    /// `RRGGBB` at full.
    pub colour: String,
    #[serde(default)]
    pub backlight: bool,
    /// Its lamp name, for a light the device already had.
    #[serde(default)]
    pub name: Option<String>,
}

/// A VIRPIL device as it was added, for the window to edit.
#[derive(serde::Serialize)]
pub struct VirpilSetup {
    pub key: String,
    pub display_name: String,
    /// What it calls itself, when it is plugged in.
    pub what: Option<String>,
    /// Its serial number, empty when it reports none.
    pub serial: String,
    pub lights: Vec<VirpilLight>,
}

/// The VIRPIL device `key` as it was added. Opens nothing.
#[tauri::command]
pub fn virpil_setup(key: String) -> Reply<VirpilSetup> {
    let paths = Paths::resolve();
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    let spec = added
        .iter()
        .find(|d| d.key == key)
        .ok_or("That device is no longer added.")?;
    let units = virpil_units_now()?;
    let place = spec.hid.as_ref();
    Ok(VirpilSetup {
        key: spec.key.clone(),
        display_name: spec.display_name.clone(),
        what: place
            .and_then(|p| virpil::find(p, &units))
            .map(|u| u.product.clone()),
        serial: place.map(|p| p.serial_number.clone()).unwrap_or_default(),
        lights: virpil::lights_of(spec)
            .into_iter()
            .map(|l| VirpilLight {
                label: l.label,
                board: l.board.name().to_string(),
                led: l.led,
                colour: l.colour.to_string(),
                backlight: l.backlight,
                name: l.name,
            })
            .collect(),
    })
}

/// The VIRPIL device `virpil_add` or `virpil_edit` would keep, checked as
/// they check it, and the device as it was, when `editing` names one. An
/// edited device given no `place` stays where it is, plugged in or not.
fn virpil_device(
    paths: &Paths,
    editing: Option<&str>,
    name: &str,
    place: &str,
    lights: Vec<VirpilLight>,
) -> Reply<(dsc_config::DeviceSpec, Option<dsc_config::DeviceSpec>)> {
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    let old = match editing {
        Some(key) => Some(
            added
                .iter()
                .find(|d| d.key == key)
                .cloned()
                .ok_or("That device is no longer added.")?,
        ),
        None => None,
    };
    let others: Vec<&dsc_config::DeviceSpec> = added
        .iter()
        .filter(|d| Some(d.key.as_str()) != editing)
        .collect();
    let units = virpil_units_now()?;
    let at = match old.as_ref().and_then(|o| o.hid.clone()) {
        Some(kept) if place.is_empty() => kept,
        _ => {
            let unit = units
                .iter()
                .find(|u| virpil_ident(&u.serial_number, u.pid) == place)
                .ok_or_else(|| format!("{place} is not plugged in now."))?;
            if let Some(same) = others.iter().find(|d| {
                d.hid
                    .as_ref()
                    .and_then(|p| virpil::find(p, &units))
                    .is_some_and(|f| f.path == unit.path)
            }) {
                return Err(format!(
                    "That device is already added as {}. Remove it first to add it again.",
                    same.display_name
                ));
            }
            virpil::place_of(unit)
        }
    };
    let mut declared = Vec::with_capacity(lights.len());
    for (i, l) in lights.into_iter().enumerate() {
        let board = virpil::Board::from_name(&l.board)
            .ok_or_else(|| format!("Light {}: {:?} is no board.", i + 1, l.board))?;
        let colour = l
            .colour
            .parse::<dsc_config::LampColour>()
            .map_err(|e| format!("Light {}: {e}", i + 1))?;
        declared.push(virpil::Light {
            label: l.label,
            board,
            led: l.led,
            colour,
            backlight: l.backlight,
            name: l.name,
        });
    }
    let mut spec = virpil::spec(name, at, &declared).map_err(|e| e.to_string())?;
    let (shipped, _) = paths
        .inventory()
        .map_err(|e| fail("reading the inventory", e))?;
    if shipped.device(&spec.key).is_some_and(|d| !d.user) {
        return Err(format!(
            "{} is the name of a device this release ships. Give the device another name.",
            spec.display_name
        ));
    }
    if let Some(same) = others.iter().find(|d| d.key == spec.key) {
        return Err(format!(
            "You already have a device called {}. Give this one another name, or remove that one first.",
            same.display_name
        ));
    }
    // Every profile's rows name the device by its key, so a renamed device
    // keeps the key it was added with.
    if let Some(old) = &old {
        spec.key = old.key.clone();
    }
    Ok((spec, old))
}

/// Check a VIRPIL device as adding or editing it would, refused the same
/// way. With `key`, the device it names is being edited. Writes nothing.
#[tauri::command]
pub fn virpil_check(
    key: Option<String>,
    name: String,
    place: String,
    lights: Vec<VirpilLight>,
) -> Reply<()> {
    let paths = Paths::resolve();
    virpil_device(&paths, key.as_deref(), &name, &place, lights).map(|_| ())
}

/// Keep the VIRPIL device at `place` with the lights declared. Its
/// backlights follow each profile's backlights, as an added board's do.
#[tauri::command]
pub fn virpil_add(name: String, place: String, lights: Vec<VirpilLight>) -> Reply<SavedBoard> {
    let paths = Paths::resolve();
    let (spec, _) = virpil_device(&paths, None, &name, &place, lights)?;
    user_devices::save(&paths.user_devices, &spec).map_err(|e| fail("saving the device", e))?;
    let lamps: Vec<&dsc_config::Led> = spec.leds().map(|(_, led)| led).collect();
    bind_lights(&paths, &spec.key, &lamps, &[])?;
    Ok(saved(&spec, &[], &virpil_units_now()?))
}

/// Keep the VIRPIL device `key` as now declared. Its key and the lamp names
/// of the lights it had hold, so every profile's rows stay bound through a
/// new label, LED or colour. A light taken off comes out of every profile;
/// one added, or newly made a backlight, is bound as an added device's are.
#[tauri::command]
pub fn virpil_edit(
    key: String,
    name: String,
    place: String,
    lights: Vec<VirpilLight>,
) -> Reply<SavedBoard> {
    let paths = Paths::resolve();
    let kept: std::collections::BTreeSet<String> =
        lights.iter().filter_map(|l| l.name.clone()).collect();
    let (spec, old) = virpil_device(&paths, Some(&key), &name, &place, lights)?;
    let old = old.ok_or("That device is no longer added.")?;
    let gone: std::collections::BTreeSet<String> = old
        .leds()
        .map(|(_, led)| led.name.clone())
        .filter(|n| !kept.contains(n))
        .collect();
    drop_lamps(&paths, &key, &gone)?;
    user_devices::save(&paths.user_devices, &spec).map_err(|e| fail("saving the device", e))?;
    let before: BTreeMap<&str, &dsc_config::Led> = old
        .leds()
        .map(|(_, led)| (led.name.as_str(), led))
        .filter(|(name, _)| kept.contains(*name))
        .collect();
    let fresh: Vec<&dsc_config::Led> = spec
        .leds()
        .map(|(_, led)| led)
        .filter(|led| match before.get(led.name.as_str()) {
            None => true,
            Some(was) => led.backlight && !was.backlight,
        })
        .collect();
    bind_lights(&paths, &spec.key, &fresh, &[])?;
    Ok(saved(&spec, &[], &virpil_units_now()?))
}

/// Every profile in the active folder, as its file and the profile, joined
/// with the user's rows, by file name. One that will not read is skipped: it
/// is reported where it is opened.
fn active_profiles(paths: &Paths) -> Vec<(std::path::PathBuf, dsc_config::Profile)> {
    let Ok(dir) = std::fs::read_dir(&paths.profiles.active) else {
        return Vec::new();
    };
    let mut files: Vec<_> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|p| {
            user_devices::load_joined(&paths.user_devices, &p)
                .ok()
                .map(|profile| (p, profile))
        })
        .collect()
}

/// Take the lamps `gone` of board `key` out of every profile: their own
/// rows, and their place as what another lamp mirrors, which leaves that
/// lamp unconfigured rather than pointing at nothing.
fn drop_lamps(paths: &Paths, key: &str, gone: &std::collections::BTreeSet<String>) -> Reply<()> {
    if gone.is_empty() {
        return Ok(());
    }
    let named = |device: &str, led: &str| device == key && gone.contains(led);
    for (file, mut profile) in active_profiles(paths) {
        let before = profile.bindings.len();
        profile.bindings.retain(|b| !named(&b.device, &b.led));
        let mut changed = profile.bindings.len() != before;
        for b in &mut profile.bindings {
            let mirrors = match (&b.same_as, &b.same_as_device) {
                (Some(led), Some(device)) => named(device, led),
                _ => false,
            };
            if mirrors {
                b.same_as = None;
                b.same_as_device = None;
                changed = true;
            }
        }
        if changed {
            user_devices::save_split(&paths.user_devices, &file, &profile)
                .map_err(|e| fail(&format!("saving {}", profile.name), e))?;
        }
    }
    Ok(())
}

/// Bind the board `key`'s `lamps` in every profile, and move the rows of
/// the lights in `repointed`, each as it was and as it is now, onto their
/// new signal. See [`bind_in`]. The rows go to the user's own folder, as
/// every row for their boards does.
fn bind_lights(
    paths: &Paths,
    key: &str,
    lamps: &[&dsc_config::Led],
    repointed: &[(&dsc_config::Led, &dsc_config::Led)],
) -> Reply<()> {
    if lamps.is_empty() && repointed.is_empty() {
        return Ok(());
    }
    let (inventory, _) = paths
        .inventory()
        .map_err(|e| fail("reading the inventory", e))?;
    for (file, mut profile) in active_profiles(paths) {
        let follow = profile.backlight_source(&inventory);
        if bind_in(&mut profile, key, lamps, repointed, follow) {
            user_devices::save_split(&paths.user_devices, &file, &profile)
                .map_err(|e| fail(&format!("binding {} in {}", key, profile.name), e))?;
        }
    }
    Ok(())
}

/// Bind the board `key`'s `lamps` in one profile, the way picking a signal
/// in the editor would, so the board works without binding it by hand:
///
/// - A light declared from this profile's own module reads that signal.
/// - Any other light marked Backlight follows `follow`, the lamp most of the
///   profile's backlights follow, so the board dims with the rest of the pit.
/// - Anything else is left unbound.
///
/// A lamp with a row already is left alone, unless the row is only a
/// placeholder. Before that, each light in `repointed`, as it was and as it
/// is now, whose row is still exactly what its old signal gave loses that
/// row and is bound afresh. Returns whether the profile changed.
fn bind_in<'a>(
    profile: &mut dsc_config::Profile,
    key: &str,
    lamps: &[&'a dsc_config::Led],
    repointed: &[(&dsc_config::Led, &'a dsc_config::Led)],
    follow: Option<(String, String)>,
) -> bool {
    let mut changed = false;
    let mut todo: Vec<&dsc_config::Led> = lamps.to_vec();
    for &(was, lamp) in repointed {
        if let Some(gave) = own_signal_row(key, was, &profile.module) {
            let before = profile.bindings.len();
            profile
                .bindings
                .retain(|b| !(b.device == key && b.led == lamp.name && same_row(b, &gave)));
            changed |= profile.bindings.len() != before;
        }
        todo.push(lamp);
    }
    for lamp in todo {
        let held = profile
            .bindings
            .iter()
            .any(|b| b.device == key && b.led == lamp.name && !b.is_placeholder());
        if held {
            continue;
        }
        let row = own_signal_row(key, lamp, &profile.module).or_else(|| {
            let (device, led) = follow.clone().filter(|_| lamp.backlight)?;
            let mut row = dsc_config::Binding::fresh(key, lamp);
            row.always = false;
            row.same_as = Some(led);
            row.same_as_device = Some(device);
            Some(row)
        });
        let Some(row) = row else {
            continue;
        };
        profile
            .bindings
            .retain(|b| !(b.device == key && b.led == lamp.name));
        profile.bindings.push(row);
        changed = true;
    }
    changed
}

/// The row a light declared from `module`'s own signal gets in a profile
/// flying `module`: that signal, read as the editor reads a signal just
/// picked (`defaultTest` in binding.ts), on or off for a one-bit field and
/// followed across its range for a wider one. None for a light typed as a
/// raw address or declared from another module.
fn own_signal_row(key: &str, lamp: &dsc_config::Led, module: &str) -> Option<dsc_config::Binding> {
    let target = lamp.bios.as_ref()?;
    if target.signal.is_empty() || target.module.is_empty() || target.module != module {
        return None;
    }
    let max = u32::from(target.field_max());
    let on_when = if max <= 1 {
        dsc_config::OnWhen::Equals(1)
    } else {
        dsc_config::OnWhen::Scale([0, max].into())
    };
    let mut row = dsc_config::Binding::fresh(key, lamp);
    row.always = false;
    row.conditions = vec![dsc_config::Condition {
        source: target.signal.clone(),
        on_when,
    }];
    Some(row)
}

/// Two rows that say the same thing, as they would be saved.
fn same_row(a: &dsc_config::Binding, b: &dsc_config::Binding) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

/// Every profile in the active folder that names `key`, as its file and the
/// profile, by name.
fn binding(paths: &Paths, key: &str) -> Vec<(std::path::PathBuf, dsc_config::Profile)> {
    let keys = std::collections::BTreeSet::from([key.to_string()]);
    let mut out: Vec<_> = active_profiles(paths)
        .into_iter()
        .filter(|(_, profile)| profile.names_any(&keys))
        .collect();
    out.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    out
}

/// The profiles removing `key` would change, by name, for the window to ask
/// about first.
#[tauri::command]
pub fn board_remove_plan(key: String) -> Reply<Vec<String>> {
    let paths = Paths::resolve();
    Ok(binding(&paths, &key)
        .into_iter()
        .map(|(_, p)| p.name)
        .collect())
}

/// Take a board out, and out of every profile that names it first, so none
/// is left binding a device that is no longer there. Returns the profiles
/// changed. A running converter picks them up as it does any saved profile.
#[tauri::command]
pub fn board_remove(key: String) -> Reply<Vec<String>> {
    let paths = Paths::resolve();
    let keys = std::collections::BTreeSet::from([key.clone()]);
    let mut changed = Vec::new();
    for (file, profile) in binding(&paths, &key) {
        user_devices::save_split(&paths.user_devices, &file, &profile.without_devices(&keys))
            .map_err(|e| fail(&format!("saving {}", profile.name), e))?;
        changed.push(profile.name);
    }
    user_devices::remove(&paths.user_devices, &key).map_err(|e| fail("removing the board", e))?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsc_config::{BiosTarget, OnWhen, Profile, SerialPlace};

    fn target(module: &str, signal: &str, mask: u16) -> BiosTarget {
        BiosTarget {
            module: module.to_string(),
            signal: signal.to_string(),
            address: 0x7408,
            mask,
            shift: mask.trailing_zeros() as u8,
        }
    }

    /// A board of one light per output, as `(label, target, backlight)`.
    fn board(outputs: &[(&str, BiosTarget, bool)]) -> dsc_config::DeviceSpec {
        let place = SerialPlace {
            vid: 0x2355,
            pid: 0x8071,
            serial_number: String::new(),
            port: "COM3".to_string(),
            baud: 250_000,
            dtr: false,
        };
        let outputs: Vec<sketch::Output> = outputs
            .iter()
            .map(|(label, target, backlight)| sketch::Output {
                label: label.to_string(),
                target: target.clone(),
                backlight: *backlight,
                name: None,
            })
            .collect();
        sketch::spec("Box", place, &outputs).unwrap()
    }

    fn profile(module: &str) -> Profile {
        serde_json::from_value(serde_json::json!({
            "name": module,
            "aircraft": [module],
            "module": module,
        }))
        .unwrap()
    }

    fn follow() -> Option<(String, String)> {
        Some(("PTO2".to_string(), "Backlight".to_string()))
    }

    fn row<'a>(p: &'a Profile, led: &str) -> Option<&'a dsc_config::Binding> {
        p.bindings.iter().find(|b| b.led.eq_ignore_ascii_case(led))
    }

    #[test]
    fn a_light_reads_its_own_signal_in_its_own_aircraft() {
        let spec = board(&[
            (
                "Caution",
                target("FA-18C_hornet", "MASTER_CAUTION_LT", 0x0200),
                false,
            ),
            (
                "Dimmer",
                target("FA-18C_hornet", "INST_PNL_DIMMER", 0xffff),
                true,
            ),
        ]);
        let lamps: Vec<_> = spec.leds().map(|(_, l)| l).collect();
        let mut hornet = profile("FA-18C_hornet");
        assert!(bind_in(&mut hornet, &spec.key, &lamps, &[], follow()));
        let caution = row(&hornet, "caution").unwrap();
        assert_eq!(caution.conditions[0].source, "MASTER_CAUTION_LT");
        assert!(matches!(caution.conditions[0].on_when, OnWhen::Equals(1)));
        // A backlight reads its own signal here rather than following the pit.
        let dimmer = row(&hornet, "dimmer").unwrap();
        assert_eq!(dimmer.conditions[0].source, "INST_PNL_DIMMER");
        assert!(matches!(dimmer.conditions[0].on_when, OnWhen::Scale(s) if s.full == 65535));
        assert!(dimmer.same_as.is_none());
    }

    #[test]
    fn elsewhere_only_a_backlight_is_bound_and_it_follows_the_pit() {
        let spec = board(&[
            (
                "Caution",
                target("FA-18C_hornet", "MASTER_CAUTION_LT", 0x0200),
                false,
            ),
            (
                "Dimmer",
                target("FA-18C_hornet", "INST_PNL_DIMMER", 0xffff),
                true,
            ),
            ("Raw", target("", "", 0x0001), false),
        ]);
        let lamps: Vec<_> = spec.leds().map(|(_, l)| l).collect();
        let mut hog = profile("A-10C_2");
        assert!(bind_in(&mut hog, &spec.key, &lamps, &[], follow()));
        assert!(row(&hog, "caution").is_none());
        assert!(row(&hog, "raw").is_none());
        let dimmer = row(&hog, "dimmer").unwrap();
        assert_eq!(dimmer.same_as.as_deref(), Some("Backlight"));
        assert_eq!(dimmer.same_as_device.as_deref(), Some("PTO2"));
        // Nothing to follow: the backlight is left unbound too.
        let mut dark = profile("A-10C_2");
        assert!(!bind_in(&mut dark, &spec.key, &lamps, &[], None));
        assert!(dark.bindings.is_empty());
    }

    #[test]
    fn a_row_already_there_is_kept_unless_it_is_a_placeholder() {
        let spec = board(&[(
            "Caution",
            target("FA-18C_hornet", "MASTER_CAUTION_LT", 0x0200),
            false,
        )]);
        let lamps: Vec<_> = spec.leds().map(|(_, l)| l).collect();
        let mut hornet = profile("FA-18C_hornet");
        let mut mine = dsc_config::Binding::fresh(&spec.key, lamps[0]);
        mine.always = true;
        hornet.bindings.push(mine);
        assert!(!bind_in(&mut hornet, &spec.key, &lamps, &[], follow()));
        assert!(row(&hornet, "caution").unwrap().always);

        let mut placeholder = profile("FA-18C_hornet");
        placeholder
            .bindings
            .push(dsc_config::Binding::fresh(&spec.key, lamps[0]));
        assert!(bind_in(&mut placeholder, &spec.key, &lamps, &[], follow()));
        assert_eq!(placeholder.bindings.len(), 1);
        assert_eq!(
            row(&placeholder, "caution").unwrap().conditions[0].source,
            "MASTER_CAUTION_LT"
        );
    }

    #[test]
    fn a_repointed_light_moves_only_a_row_it_was_given() {
        let was = board(&[(
            "Caution",
            target("FA-18C_hornet", "MASTER_CAUTION_LT", 0x0200),
            false,
        )]);
        let now = board(&[(
            "Caution",
            target("FA-18C_hornet", "FIRE_LEFT_LT", 0x0040),
            false,
        )]);
        let was_led = was.leds().next().unwrap().1;
        let now_led = now.leds().next().unwrap().1;

        let mut given = profile("FA-18C_hornet");
        bind_in(&mut given, &was.key, &[was_led], &[], None);
        assert!(bind_in(
            &mut given,
            &now.key,
            &[],
            &[(was_led, now_led)],
            None
        ));
        assert_eq!(given.bindings.len(), 1);
        assert_eq!(
            row(&given, "caution").unwrap().conditions[0].source,
            "FIRE_LEFT_LT"
        );

        let mut changed = profile("FA-18C_hornet");
        bind_in(&mut changed, &was.key, &[was_led], &[], None);
        changed.bindings[0].on = Some(0);
        bind_in(&mut changed, &now.key, &[], &[(was_led, now_led)], None);
        assert_eq!(
            row(&changed, "caution").unwrap().conditions[0].source,
            "MASTER_CAUTION_LT"
        );

        // Pointed at another aircraft: its old row in the Hornet goes.
        let elsewhere = board(&[(
            "Caution",
            target("A-10C_2", "MASTER_CAUTION", 0x0800),
            false,
        )]);
        let away = elsewhere.leds().next().unwrap().1;
        let mut left = profile("FA-18C_hornet");
        bind_in(&mut left, &was.key, &[was_led], &[], None);
        assert!(bind_in(&mut left, &was.key, &[], &[(was_led, away)], None));
        assert!(left.bindings.is_empty());
    }
}
