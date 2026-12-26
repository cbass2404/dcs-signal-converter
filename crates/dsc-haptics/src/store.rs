//! The haptic profiles a user has saved: a folder of files in the format of
//! the shipped ones, each with its name and the profile it was made from.
//!
//! An aircraft profile names one by its id, the file's name without `.json`,
//! which never changes. The name shown is inside, so renaming one touches no
//! aircraft. See docs/HAPTICS.md, "Profiles".

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::document::Document;

/// The version written in a user's profile. Bumped only when a key changes
/// meaning; one from a newer converter is played but never saved over.
pub const VERSION: u32 = 1;

const VERSION_KEY: &str = "dscVersion";
const NAME_KEY: &str = "dscName";
const BASE_KEY: &str = "dscBase";

/// Names that are already something in the list of choices.
const TAKEN: [&str; 6] = [
    "Fixed wing",
    "Rotary",
    "Rotary (gear buffet)",
    "Rotary (no gear buffet)",
    "Custom file",
    "Off",
];

/// Names Windows keeps for itself, whatever the extension.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
    /// The shipped profile it was made from, where it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

/// Where profile `id` is kept in `dir`. `None` for an id that is not one: it
/// comes from an aircraft profile, which may be someone else's, and must not
/// name a file anywhere else.
pub fn path(dir: &Path, id: &str) -> Option<PathBuf> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (!id.is_empty() && id.chars().all(plain)).then(|| dir.join(format!("{id}.json")))
}

/// Every profile saved in `dir`, by name. One that will not load is listed
/// under its id, so it can be seen to be there.
pub fn list(dir: &Path) -> Vec<UserProfile> {
    let mut found: Vec<UserProfile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let id = file.strip_suffix(".json")?.to_string();
            let document = Document::load(&path(dir, &id)?).ok();
            let name = document.as_ref().and_then(name);
            Some(UserProfile {
                name: name.unwrap_or_else(|| id.clone()),
                base: document.as_ref().and_then(base),
                id,
            })
        })
        .collect();
    found.sort_by_key(|p| p.name.to_lowercase());
    found
}

/// The name a saved profile was given.
pub fn name(d: &Document) -> Option<String> {
    d.header(NAME_KEY).filter(|n| !n.trim().is_empty())
}

/// The shipped profile a saved one was made from, by its file's name without
/// `.json`.
pub fn base(d: &Document) -> Option<String> {
    d.header(BASE_KEY)
}

/// Whether a newer converter saved it, so keeping it here could lose something.
pub fn newer(d: &Document) -> bool {
    let version = d.header(VERSION_KEY).and_then(|v| v.parse::<u32>().ok());
    version.is_some_and(|v| v > VERSION)
}

/// What to call the file a profile called `name` is exported to.
pub fn file_name(name: &str) -> String {
    format!("{}.json", stem(name))
}

/// `name` as it would be kept, or why it cannot be: every profile is told apart
/// by name alone. `own` is the profile it is for, which may keep its own.
fn free_name<'a>(dir: &Path, name: &'a str, own: Option<&str>) -> Result<&'a str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name.".into());
    }
    let known = list(dir);
    let others = known.iter().filter(|p| Some(p.id.as_str()) != own);
    let mut taken = others.map(|p| p.name.as_str()).chain(TAKEN);
    match taken.find(|t| same(t, name)) {
        Some(taken) => Err(format!("There is already a profile called {taken}.")),
        None => Ok(name),
    }
}

/// Call profile `id` something else in `d`, which is still to be saved. Its id
/// and its file stay as they are, so the aircraft that play it still do.
pub fn rename(dir: &Path, id: &str, d: &mut Document, name: &str) -> Result<(), String> {
    let name = free_name(dir, name, Some(id))?;
    d.set_headers(&[(NAME_KEY, Some(name))]);
    Ok(())
}

/// Remove a saved profile. One already gone is no error: there is nothing left
/// to remove.
pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
    let path = path(dir, id).ok_or("not a saved profile")?;
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("deleting {}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

/// A name for a copy of `of` that nothing has yet.
pub fn suggest(dir: &Path, of: &str) -> String {
    let of = of.strip_prefix("My ").unwrap_or(of);
    numbered(dir, &format!("My {of}"))
}

/// A name for a profile brought in from elsewhere. Its own if it has one, taken
/// or not: the user is told and picks another.
pub fn suggest_import(dir: &Path, name: Option<&str>) -> String {
    name.map_or_else(|| numbered(dir, "My SimAppPro"), str::to_string)
}

/// Why no new profile can be called `name`, if none can.
pub fn refuses(dir: &Path, name: &str) -> Option<String> {
    free_name(dir, name, None).err()
}

/// Every name a new profile cannot have.
pub fn taken(dir: &Path) -> Vec<String> {
    let saved = list(dir).into_iter().map(|p| p.name);
    saved.chain(TAKEN.map(String::from)).collect()
}

/// `name`, or the first of `name 2`, `name 3` and on that nothing has.
fn numbered(dir: &Path, name: &str) -> String {
    std::iter::once(name.to_string())
        .chain((2..).map(|i| format!("{name} {i}")))
        .find(|n| free_name(dir, n, None).is_ok())
        .unwrap_or_default()
}

/// Save `d` as a new profile called `name`, made from the shipped `base`, and
/// return its id. A name already in the list is refused.
pub fn create(
    dir: &Path,
    name: &str,
    base: Option<&str>,
    mut d: Document,
) -> Result<String, String> {
    let name = free_name(dir, name, None)?;
    let stem = stem(name);
    let id = std::iter::once(stem.clone())
        .chain((2..).map(|i| format!("{stem}-{i}")))
        .find(|id| !DEVICES.contains(&id.as_str()) && path(dir, id).is_some_and(|p| !p.exists()))
        .ok_or("no free file name")?;
    d.set_headers(&[
        (VERSION_KEY, Some(&VERSION.to_string())),
        (NAME_KEY, Some(name)),
        (BASE_KEY, base),
    ]);
    std::fs::create_dir_all(dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
    save(dir, &id, &d)?;
    Ok(id)
}

/// Write `d` over the saved profile `id`.
pub fn save(dir: &Path, id: &str, d: &Document) -> Result<(), String> {
    if newer(d) {
        return Err(
            "This profile was saved by a newer DCS Signal Converter, so saving it here could \
             lose something. Save it as a new one instead."
                .into(),
        );
    }
    d.save(&path(dir, id).ok_or_else(|| format!("{id:?} is not a saved profile"))?)
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// A file name for a profile called `name`.
fn stem(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.is_empty() { "profile" } else { out }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_is_saved_under_its_name_and_never_over_another() {
        let dir = std::env::temp_dir().join(format!("dsc-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let d = Document::parse(r#"{"Leaf_speedbrakes": {"enable": true}}"#).unwrap();
        assert_eq!(list(&dir), []);
        assert_eq!(suggest(&dir, "Fixed wing"), "My Fixed wing");

        let id = create(&dir, " My Fixed wing ", Some("fixed-wing"), d.clone()).unwrap();
        assert_eq!(id, "my-fixed-wing");
        let read = Document::load(&path(&dir, &id).unwrap()).unwrap();
        assert_eq!(name(&read).as_deref(), Some("My Fixed wing"));
        assert_eq!(base(&read).as_deref(), Some("fixed-wing"));
        assert_eq!(
            read.profile().unwrap().effects.len(),
            1,
            "headers are not effects"
        );
        assert_eq!(suggest(&dir, "Fixed wing"), "My Fixed wing 2");
        assert_eq!(suggest(&dir, "My Fixed wing"), "My Fixed wing 2");

        assert!(create(&dir, "MY FIXED WING", None, d.clone()).is_err());
        assert!(refuses(&dir, "my fixed wing").is_some() && refuses(&dir, "Free").is_none());
        assert!(taken(&dir).contains(&"My Fixed wing".to_string()));
        assert!(create(&dir, "rotary", None, d.clone()).is_err());
        assert!(create(&dir, "Rotary (gear buffet)", None, d.clone()).is_err());
        assert!(create(&dir, "  ", None, d.clone()).is_err());
        assert_eq!(
            create(&dir, "My: fixed wing", None, d.clone()).unwrap(),
            "my-fixed-wing-2"
        );
        assert_eq!(create(&dir, "Con", None, d.clone()).unwrap(), "con-2");
        assert_eq!(
            create(&dir, "\u{98DB}", None, d.clone()).unwrap(),
            "profile"
        );
        assert_eq!(list(&dir).len(), 4);
        let first = list(&dir).into_iter().find(|p| p.id == id).unwrap();
        assert_eq!(first.base.as_deref(), Some("fixed-wing"));

        // Renamed in place, to a name nothing else has.
        let mut renamed = read.clone();
        assert!(rename(&dir, &id, &mut renamed, " ").is_err());
        assert!(rename(&dir, &id, &mut renamed, "Off").is_err());
        rename(&dir, &id, &mut renamed, " my fixed WING ").unwrap();
        save(&dir, &id, &renamed).unwrap();
        let named = |id: &str| list(&dir).into_iter().find(|p| p.id == id).unwrap().name;
        assert_eq!(named(&id), "my fixed WING", "its own name is not taken");
        let other = list(&dir).into_iter().find(|p| p.id != id).unwrap().name;
        assert!(rename(&dir, &id, &mut renamed, &other).is_err());

        let mut newer = read;
        newer.set_headers(&[(VERSION_KEY, Some("2"))]);
        assert!(save(&dir, &id, &newer).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_names_only_a_file_in_the_folder() {
        let dir = Path::new("d");
        assert_eq!(path(dir, "my-one-2"), Some(dir.join("my-one-2.json")));
        for bad in ["", "..", "../x", "a/b", "C:\\x", "a.b", "Upper"] {
            assert_eq!(path(dir, bad), None, "{bad}");
        }
    }
}
