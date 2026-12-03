//! Boards the user adds. For now these are boards running a stock DCS-BIOS
//! Arduino sketch, which cannot say what they have, so the user declares
//! them light by light. Each is kept in the user's own devices folder.
//!
//! Nothing here opens a port: a sketch has nothing to ask, and opening a
//! serial port can reset the board.

use dsc_config::paths::Paths;
use dsc_config::user_devices;
use dsc_device::sketch::{self as sketch, UsbPort};

use crate::{fail, Reply};

/// A board the user added.
#[derive(serde::Serialize)]
pub struct SavedBoard {
    pub key: String,
    pub display_name: String,
    pub lamps: usize,
    /// The serial port it is on now, or was added on when it is not there.
    pub port: Option<String>,
    /// It is not plugged in now.
    pub missing: bool,
}

/// A board as the window lists it, found among `usb` as the converter finds
/// it, wherever Windows put it this time. One with no serial place, such as
/// a board of a protocol since dropped, is never found.
fn saved(spec: &dsc_config::DeviceSpec, usb: &[UsbPort]) -> SavedBoard {
    let found = spec.serial.as_ref().and_then(|p| sketch::find(p, usb));
    SavedBoard {
        key: spec.key.clone(),
        display_name: spec.display_name.clone(),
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
    Ok(user_devices::read(&paths.user_devices)
        .map_err(|e| fail("reading the added boards", e))?
        .iter()
        .map(|spec| saved(spec, &usb))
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
        .map(|port| SketchPort {
            place: port.name.clone(),
            what: port.what.clone(),
            taken_by: added
                .iter()
                .find(|d| {
                    d.serial
                        .as_ref()
                        .and_then(|p| sketch::find(p, &usb))
                        .is_some_and(|p| p.name == port.name)
                })
                .map(|d| d.display_name.clone()),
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
}

/// The board `sketch_add` would keep, checked as it checks it, and the USB
/// ports there now.
fn sketch_board(
    paths: &Paths,
    name: &str,
    place: &str,
    outputs: Vec<SketchOutput>,
) -> Reply<(dsc_config::DeviceSpec, Vec<UsbPort>)> {
    let usb = sketch::usb_ports();
    let port = usb
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(place))
        .ok_or_else(|| format!("{place} is not plugged in now."))?;
    let outputs: Vec<sketch::Output> = outputs
        .into_iter()
        .map(|o| sketch::Output {
            label: o.label,
            target: o.target,
            backlight: o.backlight,
        })
        .collect();
    let spec = sketch::spec(name, sketch::place_of(port), &outputs).map_err(|e| e.to_string())?;
    let (shipped, _) = paths
        .inventory()
        .map_err(|e| fail("reading the inventory", e))?;
    if shipped.device(&spec.key).is_some() {
        return Err(format!(
            "{} is the name of a device this release ships. Give the board another name.",
            spec.display_name
        ));
    }
    let added =
        user_devices::read(&paths.user_devices).map_err(|e| fail("reading the added boards", e))?;
    if let Some(same) = added.iter().find(|d| d.key == spec.key) {
        return Err(format!(
            "You already have a board called {}. Give this one another name, or remove that one first.",
            same.display_name
        ));
    }
    if let Some(same) = added.iter().find(|d| {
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
    Ok((spec, usb))
}

/// One profile a new board's backlights will follow something in.
#[derive(serde::Serialize)]
pub struct BacklightPlan {
    pub profile: String,
    /// The panel and lamp they follow, as the window names them.
    pub follows: String,
}

/// What adding the board would do, for the window to show before it does:
/// the same checks as `sketch_add`, refused the same way, and the profiles
/// whose backlights it would follow. Writes nothing.
#[tauri::command]
pub fn sketch_add_plan(
    name: String,
    place: String,
    outputs: Vec<SketchOutput>,
) -> Reply<Vec<BacklightPlan>> {
    let paths = Paths::resolve();
    let (spec, _) = sketch_board(&paths, &name, &place, outputs)?;
    follow_backlights(&paths, &spec, false)
}

/// Keep a DCS-BIOS sketch board on `place` with the lights declared. The
/// port is not opened: a sketch cannot say what it is, so there is nothing
/// to ask, and opening it could reset the board.
#[tauri::command]
pub fn sketch_add(name: String, place: String, outputs: Vec<SketchOutput>) -> Reply<SavedBoard> {
    let paths = Paths::resolve();
    let (spec, usb) = sketch_board(&paths, &name, &place, outputs)?;
    user_devices::save(&paths.user_devices, &spec).map_err(|e| fail("saving the board", e))?;
    follow_backlights(&paths, &spec, true)?;
    Ok(saved(&spec, &usb))
}

/// Start a new board's backlights following, in each profile, the lamp most
/// of that profile's backlights follow, so the board dims with the rest
/// without being bound by hand. A profile with no backlight set up, or with
/// a row for the lamp already, is left alone. The rows go to the user's own
/// folder, as every row for their boards does. With `write` false nothing is
/// saved: it only says what it would do.
fn follow_backlights(
    paths: &Paths,
    spec: &dsc_config::DeviceSpec,
    write: bool,
) -> Reply<Vec<BacklightPlan>> {
    let mut plan = Vec::new();
    let backlights: Vec<&dsc_config::Led> = spec
        .leds()
        .map(|(_, led)| led)
        .filter(|led| led.backlight)
        .collect();
    if backlights.is_empty() {
        return Ok(plan);
    }
    let (inventory, _) = paths
        .inventory()
        .map_err(|e| fail("reading the inventory", e))?;
    let Ok(dir) = std::fs::read_dir(&paths.profiles.active) else {
        return Ok(plan);
    };
    let mut files: Vec<_> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for file in files {
        // One that will not read is skipped: it is reported where it is opened.
        let Ok(mut profile) = user_devices::load_joined(&paths.user_devices, &file) else {
            continue;
        };
        let Some((device, led)) = profile.backlight_source(&inventory) else {
            continue;
        };
        let mut changed = false;
        for lamp in &backlights {
            if profile
                .bindings
                .iter()
                .any(|b| b.device == spec.key && b.led == lamp.name)
            {
                continue;
            }
            let mut row = dsc_config::Binding::fresh(&spec.key, lamp);
            row.always = false;
            row.same_as = Some(led.clone());
            row.same_as_device = Some(device.clone());
            profile.bindings.push(row);
            changed = true;
        }
        if !changed {
            continue;
        }
        let source = inventory.device(&device);
        let lamp = source
            .and_then(|d| d.led(&led))
            .map_or(led.clone(), |(_, l)| {
                if l.label.is_empty() {
                    l.name.clone()
                } else {
                    l.label.clone()
                }
            });
        plan.push(BacklightPlan {
            profile: profile.name.clone(),
            follows: format!(
                "{} {}",
                source.map_or(device.as_str(), |d| d.display_name.as_str()),
                lamp
            ),
        });
        if write {
            user_devices::save_split(&paths.user_devices, &file, &profile)
                .map_err(|e| fail(&format!("binding the backlight in {}", profile.name), e))?;
        }
    }
    Ok(plan)
}

/// Every profile in the active folder that names `key`, as its file and the
/// profile. A profile that will not read is skipped: it names nothing usable.
fn binding(paths: &Paths, key: &str) -> Vec<(std::path::PathBuf, dsc_config::Profile)> {
    let keys = std::collections::BTreeSet::from([key.to_string()]);
    let Ok(dir) = std::fs::read_dir(&paths.profiles.active) else {
        return Vec::new();
    };
    let mut out: Vec<_> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            user_devices::load_joined(&paths.user_devices, &p)
                .ok()
                .map(|profile| (p, profile))
        })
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
