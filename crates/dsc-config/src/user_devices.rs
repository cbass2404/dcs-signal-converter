//! Boards the user added, and what each profile does with them, kept in the
//! user devices folder and never in a profile.
//!
//! Each board is an ordinary inventory entry in one file, so it loads the way
//! the shipped ones do: what a DSC board said about itself (see the
//! `dsc-device` crate), or the outputs a user declared for a DCS-BIOS sketch.
//! Adding a board that is already there replaces its entry.
//!
//! **The rows that bind them live here too**, one file per profile under
//! [`ROWS`], named as the profile's file is. A profile file never names a
//! board of the user's: the rows are split out on save and joined back on
//! load. Three things follow, which is why. A development checkout flies the
//! shipped defaults, so a board bound while testing cannot land in a tracked
//! file. An update merges profiles without ever seeing the user's boards. And
//! a profile shared with someone else carries none of them, with nothing to
//! strip.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Binding, DeviceInventory, DeviceSpec, Error, PageSlots, Profile, Readout, Result};

/// The file, in [`Paths::user_devices`](crate::paths::Paths::user_devices).
pub const FILE: &str = "boards.json";

/// The folder, inside the user devices folder, of each profile's rows for
/// the user's boards.
pub const ROWS: &str = "bindings";

/// The keys of every board in the folder's file. None if it will not read:
/// the caller that loads the inventory says so, and a profile then keeps the
/// rows it has rather than having them split away.
pub fn keys(dir: &Path) -> BTreeSet<String> {
    read(dir)
        .map(|boards| boards.into_iter().map(|d| d.key).collect())
        .unwrap_or_default()
}

/// Every board in the folder's file, none if there is no file yet.
pub fn read(dir: &Path) -> Result<Vec<DeviceSpec>> {
    let path = dir.join(FILE);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    Ok(DeviceInventory::load(&path)?.devices)
}

/// Add a board, or replace the one with its key.
pub fn save(dir: &Path, spec: &DeviceSpec) -> Result<()> {
    let mut boards = read(dir)?;
    match boards.iter_mut().find(|d| d.key == spec.key) {
        Some(d) => *d = spec.clone(),
        None => boards.push(spec.clone()),
    }
    write(dir, boards)
}

/// Take a board out. False when there was none by that key.
pub fn remove(dir: &Path, key: &str) -> Result<bool> {
    let mut boards = read(dir)?;
    let before = boards.len();
    boards.retain(|d| d.key != key);
    if boards.len() == before {
        return Ok(false);
    }
    write(dir, boards)?;
    Ok(true)
}

fn write(dir: &Path, devices: Vec<DeviceSpec>) -> Result<()> {
    write_json(&dir.join(FILE), &DeviceInventory { devices })
}

/// In one step, CRLF, as the settings are written.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| Error::Json(e, path.display().to_string()))?
        .replace('\n', "\r\n");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("json.saving");
    let written = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written?;
    Ok(())
}

// ------------------------------------------------------------------- rows

/// Everything one profile says about the user's boards: the parts of a
/// profile that can name a device, holding only what names one of theirs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rows {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<Binding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readouts: Vec<Readout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_devices: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub follows: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub screens: BTreeMap<String, PageSlots>,
}

impl Rows {
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
            && self.readouts.is_empty()
            && self.disabled_devices.is_empty()
            && self.follows.is_empty()
            && self.screens.is_empty()
    }

    /// Every device these rows name, anywhere.
    pub fn devices(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for b in &self.bindings {
            out.insert(b.device.clone());
            if b.same_as.is_some() {
                out.extend(b.same_as_device.clone());
            }
        }
        out.extend(self.readouts.iter().map(|r| r.device.clone()));
        out.extend(self.disabled_devices.iter().cloned());
        for (f, s) in &self.follows {
            out.insert(f.clone());
            out.insert(s.clone());
        }
        out.extend(self.screens.keys().cloned());
        out
    }

    /// These rows with nothing left that names any of `gone`.
    pub fn without(self, gone: &BTreeSet<String>) -> Rows {
        if gone.is_empty() {
            return self;
        }
        let gone_ = |d: &str| gone.contains(d);
        Rows {
            bindings: self
                .bindings
                .into_iter()
                .filter(|b| {
                    !gone_(&b.device)
                        && !(b.same_as.is_some() && b.same_as_device.as_deref().is_some_and(gone_))
                })
                .collect(),
            readouts: self
                .readouts
                .into_iter()
                .filter(|r| !gone_(&r.device))
                .collect(),
            disabled_devices: self
                .disabled_devices
                .into_iter()
                .filter(|d| !gone_(d))
                .collect(),
            follows: self
                .follows
                .into_iter()
                .filter(|(f, s)| !gone_(f) && !gone_(s))
                .collect(),
            screens: self
                .screens
                .into_iter()
                .filter(|(d, _)| !gone_(d))
                .collect(),
        }
    }
}

/// Where the rows of the profile in `file` (its file name, such as
/// `a-10c-2.json`) are kept.
pub fn rows_path(dir: &Path, file: &str) -> PathBuf {
    dir.join(ROWS).join(file)
}

/// The rows of the profile in `file`, none if it has no file here.
pub fn read_rows(dir: &Path, file: &str) -> Result<Rows> {
    let path = rows_path(dir, file);
    if !path.is_file() {
        return Ok(Rows::default());
    }
    crate::read_json(&path)
}

/// Keep `rows` for the profile in `file`. Nothing left removes the file, so
/// the folder only holds profiles that use a board.
pub fn save_rows(dir: &Path, file: &str, rows: &Rows) -> Result<()> {
    if rows.is_empty() {
        return remove_rows(dir, file);
    }
    write_json(&rows_path(dir, file), rows)
}

/// The profile in `file` is gone: so are its rows.
pub fn remove_rows(dir: &Path, file: &str) -> Result<()> {
    match std::fs::remove_file(rows_path(dir, file)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The profile in `from` is now in `to`: its rows go with it.
pub fn rename_rows(dir: &Path, from: &str, to: &str) -> Result<()> {
    let old = rows_path(dir, from);
    if old.is_file() {
        std::fs::rename(old, rows_path(dir, to))?;
    }
    Ok(())
}

/// The profile in `file` as it runs and is edited: its own rows with the
/// user's rows for it joined in. The one way an active profile is read.
pub fn load_joined(dir: &Path, path: &Path) -> Result<Profile> {
    let mut profile = Profile::load(path)?;
    if let Some(file) = path.file_name().and_then(|f| f.to_str()) {
        profile.join_user(read_rows(dir, file)?);
    }
    Ok(profile)
}

/// Save `profile` to `path` with every row naming one of the user's boards
/// split out into its rows file. The one way an active profile is written.
pub fn save_split(dir: &Path, path: &Path, profile: &Profile) -> Result<()> {
    let (own, rows) = profile.split_user(&keys(dir));
    own.save(path)?;
    if let Some(file) = path.file_name().and_then(|f| f.to_str()) {
        save_rows(dir, file, &rows)?;
    }
    Ok(())
}

impl Profile {
    /// This profile in two: everything naming none of `user`, and the rows
    /// that name one of them anywhere, in a lamp's own device, a lamp it
    /// mirrors, a display field, the disabled list, `follows` or `screens`.
    ///
    /// A shipped lamp that mirrors a user's lamp goes to the rows whole,
    /// rather than leaving a placeholder behind in the profile, so the
    /// profile file is exactly what it would be with no boards at all.
    pub fn split_user(&self, user: &BTreeSet<String>) -> (Profile, Rows) {
        let theirs = |d: &str| user.contains(d);
        let names = |b: &Binding| {
            theirs(&b.device)
                || (b.same_as.is_some() && b.same_as_device.as_deref().is_some_and(theirs))
        };
        let mut own = self.clone();
        let mut rows = Rows::default();
        if user.is_empty() {
            return (own, rows);
        }
        (rows.bindings, own.bindings) = self.bindings.iter().cloned().partition(names);
        (rows.readouts, own.readouts) = self
            .readouts
            .iter()
            .cloned()
            .partition(|r| theirs(&r.device));
        (rows.disabled_devices, own.disabled_devices) = self
            .disabled_devices
            .iter()
            .cloned()
            .partition(|d| theirs(d));
        (rows.follows, own.follows) = self
            .follows
            .iter()
            .map(|(f, s)| (f.clone(), s.clone()))
            .partition(|(f, s)| theirs(f) || theirs(s));
        (rows.screens, own.screens) = self
            .screens
            .iter()
            .map(|(d, s)| (d.clone(), s.clone()))
            .partition(|(d, _)| theirs(d));
        (own, rows)
    }

    /// Put the user's rows back. A row of theirs takes the place of one the
    /// profile has for the same lamp, so a profile saved before the split,
    /// with a board's rows still inside, joins to one copy and not two.
    pub fn join_user(&mut self, rows: Rows) {
        let lamps: BTreeSet<(String, String)> = rows
            .bindings
            .iter()
            .map(|b| (b.device.clone(), b.led.clone()))
            .collect();
        self.bindings
            .retain(|b| !lamps.contains(&(b.device.clone(), b.led.clone())));
        self.bindings.extend(rows.bindings);
        let shown: BTreeSet<&str> = rows.readouts.iter().map(|r| r.device.as_str()).collect();
        self.readouts.retain(|r| !shown.contains(r.device.as_str()));
        self.readouts.extend(rows.readouts);
        for d in rows.disabled_devices {
            if !self.disabled_devices.contains(&d) {
                self.disabled_devices.push(d);
            }
        }
        self.follows.extend(rows.follows);
        self.screens.extend(rows.screens);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(json: &str) -> Profile {
        serde_json::from_str(json).unwrap()
    }

    fn json(p: &Profile) -> serde_json::Value {
        serde_json::to_value(p).unwrap()
    }

    const MIXED: &str = r#"{
        "schema_version": 2, "name": "A-10C", "aircraft": ["A-10C_2"], "module": "A-10C",
        "bindings": [
            { "device": "PTO2", "led": "SL", "conditions": [] },
            { "device": "hss-ufc", "led": "Backlight", "conditions": [] },
            { "device": "PTO2", "led": "FLAG", "conditions": [],
              "same_as": "Backlight", "same_as_device": "hss-ufc" }
        ],
        "disabled_devices": ["ICP", "hss-ufc"],
        "follows": { "hss-copy": "hss-ufc" }
    }"#;

    fn user() -> BTreeSet<String> {
        ["hss-ufc", "hss-copy"].map(String::from).into()
    }

    #[test]
    fn a_split_profile_names_none_of_the_users_boards() {
        let (own, rows) = profile(MIXED).split_user(&user());
        assert!(!own.names_any(&user()));
        assert_eq!(own.bindings.len(), 1, "only the PTO2's own SL stays");
        assert_eq!(own.disabled_devices, ["ICP"]);
        assert_eq!(
            rows.bindings.len(),
            2,
            "the board's lamp and the lamp mirroring it"
        );
        assert_eq!(rows.disabled_devices, ["hss-ufc"]);
        assert_eq!(rows.follows.len(), 1);
    }

    #[test]
    fn split_then_join_gives_the_profile_back() {
        let whole = profile(MIXED);
        let (mut own, rows) = whole.split_user(&user());
        own.join_user(rows);
        let mut want = json(&whole);
        let mut got = json(&own);
        // Joined rows come after the profile's own: compare as sets.
        for v in [&mut want, &mut got] {
            let b = v["bindings"].as_array_mut().unwrap();
            b.sort_by_key(|r| r.to_string());
        }
        assert_eq!(got, want);
    }

    #[test]
    fn with_no_boards_nothing_moves() {
        let whole = profile(MIXED);
        let (own, rows) = whole.split_user(&BTreeSet::new());
        assert!(rows.is_empty());
        assert_eq!(json(&own), json(&whole));
    }

    #[test]
    fn a_row_already_in_the_profile_joins_to_one_copy() {
        let mut p = profile(MIXED);
        let (_, rows) = p.split_user(&user());
        p.join_user(rows);
        let board_rows = p.bindings.iter().filter(|b| b.device == "hss-ufc").count();
        assert_eq!(board_rows, 1);
        assert_eq!(
            p.disabled_devices
                .iter()
                .filter(|d| *d == "hss-ufc")
                .count(),
            1
        );
    }

    #[test]
    fn rows_for_a_board_that_has_gone_are_left_out_whole() {
        let (_, rows) = profile(MIXED).split_user(&user());
        assert_eq!(
            rows.devices(),
            ["PTO2", "hss-copy", "hss-ufc"].map(String::from).into()
        );
        let gone: BTreeSet<String> = ["hss-ufc".to_string()].into();
        let left = rows.without(&gone);
        // The PTO2 lamp mirroring it goes too, and so does the board following it.
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn rows_live_beside_the_boards_and_go_when_emptied() {
        let dir = std::env::temp_dir().join(format!("dsc-rows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (_, rows) = profile(MIXED).split_user(&user());
        save_rows(&dir, "a-10c-2.json", &rows).unwrap();
        assert!(rows_path(&dir, "a-10c-2.json").is_file());
        assert_eq!(read_rows(&dir, "a-10c-2.json").unwrap().bindings.len(), 2);
        rename_rows(&dir, "a-10c-2.json", "mine.json").unwrap();
        assert!(!rows_path(&dir, "a-10c-2.json").exists());
        save_rows(&dir, "mine.json", &Rows::default()).unwrap();
        assert!(!rows_path(&dir, "mine.json").exists());
        assert!(read_rows(&dir, "never.json").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
