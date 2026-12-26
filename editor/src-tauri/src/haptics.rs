//! The grip vibration choice: picking a custom haptic profile, saying when one
//! a profile names will not play, and trying a profile's effects on the grips.
//! See docs/HAPTICS.md, "Profiles" and "Try".

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dsc_config::paths::Paths;
use dsc_config::{daemon, GripKind, HapticChoice, HapticProfile};
use dsc_haptics::line::PORT;
use dsc_haptics::store::{self, UserProfile};
use dsc_haptics::trial::{Answer, Ask};
use dsc_haptics::{motor_byte, Document, Edit, Preview, Profile, Settings, Shape, GEAR_BUFFET};

use tauri_plugin_dialog::DialogExt;

use crate::Reply;

/// A profile file to import, checked.
#[derive(Debug, serde::Serialize)]
pub struct Import {
    pub path: String,
    /// What to call it, for the user to change.
    pub suggested: String,
    /// Why it cannot be called that, if it cannot: usually the name is taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<String>,
    /// The shipped profile it was made from, where it says: one exported here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<HapticProfile>,
    /// Why it cannot be imported, if it cannot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<Refused>,
}

/// Why a file cannot be imported.
#[derive(Debug, serde::Serialize)]
pub struct Refused {
    pub why: String,
    /// The format is not the one we know, which we want to hear about: a newer
    /// SimAppPro may have changed it.
    pub unknown_format: bool,
}

/// Check the haptic profile at `path`, or ask for one: usually one made or
/// downloaded in SimAppPro. Null if the dialog was cancelled.
#[tauri::command]
pub async fn haptics_import_pick(
    app: tauri::AppHandle,
    path: Option<String>,
) -> Reply<Option<Import>> {
    let path = match path {
        Some(path) => path.into(),
        None => {
            // No filter: SimAppPro's own have no extension.
            let mut ask = app.dialog().file().set_title("Import a haptic profile");
            if let Some(dir) = simapppro_library() {
                ask = ask.set_directory(dir);
            }
            match crate::share::chosen(ask.blocking_pick_file())? {
                Some(path) => path,
                None => return Ok(None),
            }
        }
    };
    let document = importable(&path);
    let dir = Paths::resolve().user_haptics;
    let suggested = import_name(&dir, &path);
    Ok(Some(Import {
        base: document.as_ref().ok().and_then(shipped_base),
        refused: document.err(),
        taken: store::refuses(&dir, &suggested),
        suggested,
        path: path.display().to_string(),
    }))
}

/// Where SimAppPro keeps the profiles its user saved or downloaded. Joined a
/// folder at a time: the file dialog ignores a path with a `/` in it.
fn simapppro_library() -> Option<PathBuf> {
    let effects = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("SimAppPro")
        .join("ShakeEffect");
    [effects.join("files"), effects]
        .into_iter()
        .find(|d| d.is_dir())
}

/// Why one from a newer converter is not taken in.
pub(crate) const NEWER: &str =
    "It was saved by a newer DCS Signal Converter. Update this one to import it";

/// Far more than any profile, which is some tens of kilobytes.
const IMPORT_MOST: u64 = 1 << 20;

/// The profile at `path`, once it is known to be one in SimAppPro's format.
/// Checked before the user is asked anything, and again as it is copied in.
fn importable(path: &Path) -> Result<Document, Refused> {
    let refused = |why: &str, unknown_format| Refused {
        why: format!("{why}."),
        unknown_format,
    };
    let size = std::fs::metadata(path)
        .map_err(|e| refused(&format!("It could not be read: {e}"), false))?
        .len();
    if size > IMPORT_MOST {
        return Err(refused("It is too large to be a haptic profile", true));
    }
    let document = Document::load(path)
        .map_err(|_| refused("It is not laid out as a SimAppPro haptic profile", true))?;
    // What the server said, kept by SimAppPro in place of the profile.
    if document.header("errmsg").is_some() {
        let failed = "SimAppPro's download of it failed, so there is no profile in it. Download it there again";
        return Err(refused(failed, false));
    }
    if store::newer(&document) {
        return Err(refused(NEWER, false));
    }
    document
        .check()
        .map_err(|why| refused(&format!("It is not laid out as expected: {why}"), true))?;
    Ok(document)
}

/// The name in the file, or the file's own where a person gave it one:
/// SimAppPro's are numbers, or a grip and a device's id.
pub(crate) fn import_name(dir: &Path, path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let named = Document::load(path).ok().and_then(|d| store::name(&d));
    let given = !stem.contains('{') && stem.chars().any(char::is_alphabetic);
    let name = named.or_else(|| given.then(|| stem.trim().to_string()));
    store::suggest_import(dir, name.as_deref())
}

/// Copy the profile at `path` in as one saved here called `name`, made from the
/// shipped profile `base`, which it takes the effects it lacks from. Returns its
/// id.
/// The file itself is only read.
#[tauri::command]
pub fn haptics_import(path: PathBuf, name: String, base: HapticProfile) -> Reply<String> {
    import(&Paths::resolve(), &path, &name, base)
}

fn import(paths: &Paths, path: &Path, name: &str, base: HapticProfile) -> Result<String, String> {
    let mut document = importable(path).map_err(|r| r.why)?;
    let file = base.shipped_file().ok_or("Choose what it is made for.")?;
    let shipped = Document::load(&paths.haptics.join(file)).map_err(|e| e.to_string())?;
    document.complete(&shipped);
    store::create(&paths.user_haptics, name, base_id(base), document)
}

/// Why the custom profile chosen will not play, or null if it will. The
/// converter plays fixed wing in its place.
#[tauri::command]
pub fn haptics_problem(choice: HapticChoice) -> Option<String> {
    let paths = Paths::resolve();
    match choice.path(&paths.haptics, &paths.user_haptics) {
        Some(path) => problem(&path),
        None => Some("No haptic profile is chosen, so fixed wing plays instead.".into()),
    }
}

/// The haptic profiles saved here, by name.
#[tauri::command]
pub fn haptics_saved() -> Vec<UserProfile> {
    store::list(&Paths::resolve().user_haptics)
}

fn problem(path: &Path) -> Option<String> {
    if !path.is_file() {
        return Some(format!(
            "{} is not there, so fixed wing plays instead.",
            path.display()
        ));
    }
    let profile = match dsc_haptics::Profile::load(path) {
        Ok(p) => p,
        Err(e) => return Some(format!("{e}. Fixed wing plays instead.")),
    };
    let (player, _) = dsc_haptics::Player::new(&profile);
    if player.effects().next().is_none() {
        return Some(format!(
            "{} has no effect turned on that the converter can play.",
            path.display()
        ));
    }
    None
}

/// One effect of a haptic profile, as its card shows it.
#[derive(serde::Serialize)]
pub struct EffectView {
    pub key: String,
    /// Why the converter cannot play it, if it cannot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub now: Settings,
    /// Its curves, for one the converter can play.
    pub shape: Option<Shape>,
    /// As the shipped profile has it, for one this was made from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shipped: Option<Settings>,
    /// Whether it differs from the shipped one at all, curve included.
    pub changed: bool,
}

/// A haptic profile opened for editing.
#[derive(serde::Serialize)]
pub struct Opened {
    pub effects: Vec<EffectView>,
    /// Whether it can be saved over. A shipped profile only in a development
    /// checkout, and a file from anywhere else never.
    pub can_save: bool,
    /// What a reset goes back to, by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// A free name for a new profile made from it.
    pub suggested: String,
}

/// The changes made to a profile's effects, by key.
type Edits = BTreeMap<String, Edit>;

/// Open the profile chosen. Gear buffet is left out for an aircraft with fixed
/// gear, as the converter leaves it out.
#[tauri::command]
pub fn haptics_open(choice: HapticChoice, fixed_gear: bool) -> Reply<Opened> {
    let paths = Paths::resolve();
    let source = Source::of(&choice, &paths)?;
    let profile = source.document.profile().map_err(|e| e.to_string())?;
    let effects = profile
        .effects
        .keys()
        .filter(|key| !(fixed_gear && key.as_str() == GEAR_BUFFET))
        .map(|key| view(key, &source.document, &profile, source.base.as_ref()))
        .collect();
    Ok(Opened {
        effects,
        can_save: can_save(&choice, &paths),
        base: source.base.as_ref().map(|(p, _)| shipped_label(*p).into()),
        suggested: store::suggest(&paths.user_haptics, &source.name),
    })
}

/// One effect as the changes to it leave it, for its card while it is edited.
#[tauri::command]
pub fn haptics_effect(choice: HapticChoice, edit: Edit, key: String) -> Reply<EffectView> {
    let mut source = Source::of(&choice, &Paths::resolve())?;
    source
        .document
        .apply(&key, &edit, source.base.as_ref().map(|(_, d)| d))?;
    let profile = source.document.profile().map_err(|e| e.to_string())?;
    Ok(view(&key, &source.document, &profile, source.base.as_ref()))
}

/// Effect `key` of `document`, which `profile` is read from.
fn view(
    key: &str,
    document: &Document,
    profile: &Profile,
    base: Option<&(HapticProfile, Document)>,
) -> EffectView {
    let e = &profile.effects[key];
    let shipped = base.and_then(|(_, d)| {
        let settings = Settings::of(key, d.profile().ok()?.effects.get(key)?);
        Some((settings, !document.same_effect(d, key)))
    });
    EffectView {
        key: key.to_string(),
        problem: Preview::new(key, e, None).err(),
        now: Settings::of(key, e),
        shape: Shape::of(key, e),
        changed: shipped.as_ref().is_some_and(|(_, changed)| *changed),
        shipped: shipped.map(|(settings, _)| settings),
    }
}

/// Write the changes to the profile chosen, which the converter picks up
/// while it flies. `name` is a new one for a profile saved here.
#[tauri::command]
pub fn haptics_save(choice: HapticChoice, edits: Edits, name: Option<String>) -> Reply<()> {
    let paths = Paths::resolve();
    if !can_save(&choice, &paths) {
        return Err("This profile cannot be changed. Save it as a new one.".into());
    }
    let mut document = Source::of(&choice, &paths)?.edited(&edits)?;
    match &choice.user {
        Some(id) => {
            if let Some(name) = name {
                store::rename(&paths.user_haptics, id, &mut document, &name)?;
            }
            store::save(&paths.user_haptics, id, &document)
        }
        None => {
            let path = choice
                .path(&paths.haptics, &paths.user_haptics)
                .ok_or("No haptic profile is chosen.")?;
            document.save(&path)
        }
    }
}

/// Make the other shipped Rotary the same as the one chosen, but for whether
/// gear buffet plays, which is all that tells them apart. For a development
/// checkout, the only place either is saved over.
#[tauri::command]
pub fn haptics_match(choice: HapticChoice) -> Reply<()> {
    match_rotary(&Paths::resolve(), &choice)
}

fn match_rotary(paths: &Paths, choice: &HapticChoice) -> Result<(), String> {
    let other = match choice.profile {
        HapticProfile::Rotary => HapticProfile::RotaryGearBuffet,
        HapticProfile::RotaryGearBuffet => HapticProfile::Rotary,
        _ => return Err("Only the two Rotary profiles are kept the same.".into()),
    };
    if !can_save(choice, paths) {
        return Err("The shipped profiles cannot be changed.".into());
    }
    let mut document = Source::of(choice, paths)?.document;
    let buffet = Edit {
        enable: Some(other == HapticProfile::RotaryGearBuffet),
        ..Edit::default()
    };
    document.apply(GEAR_BUFFET, &buffet, None)?;
    let file = other.shipped_file().ok_or("not a shipped profile")?;
    document.save(&paths.haptics.join(file))
}

/// Save the profile chosen, with the changes, as a new one called `name`.
/// Returns its id.
#[tauri::command]
pub fn haptics_save_as(choice: HapticChoice, edits: Edits, name: String) -> Reply<String> {
    let paths = Paths::resolve();
    let source = Source::of(&choice, &paths)?;
    let base = source.base.as_ref().and_then(|(p, _)| base_id(*p));
    let document = source.edited(&edits)?;
    store::create(&paths.user_haptics, &name, base, document)
}

/// Another aircraft a new profile can be given to.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Kin {
    pub file: String,
    pub name: String,
    /// What it plays now, where that is a profile somebody picked for it
    /// rather than a shipped one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
}

/// The aircraft of the same kind as a profile.
#[derive(Debug, serde::Serialize)]
pub struct Family {
    /// The shipped profile they share, by name.
    pub kind: String,
    pub others: Vec<Kin>,
}

/// The aircraft, other than `file`, that the profile chosen is made for: those
/// that ship with the one it was made from. The two Rotaries are apart here, so
/// one without gear buffet never takes it from an aircraft that has it. Those
/// playing it already, or turned off, are left out.
#[tauri::command]
pub fn haptics_family(choice: HapticChoice, grip: GripKind, file: String) -> Reply<Family> {
    Ok(family(&Paths::resolve(), &choice, grip, &file))
}

fn family(paths: &Paths, choice: &HapticChoice, grip: GripKind, file: &str) -> Family {
    let kind = made_from(paths, choice)
        .or_else(|| aircraft_kind(paths, grip, file))
        .unwrap_or_default();
    let mut others: Vec<Kin> = profile_files(paths)
        .into_iter()
        .filter(|other| other != file)
        .filter_map(|other| {
            // One that does not load is not flown, and is not ours to rewrite.
            let p = aircraft(paths, &other).ok()?;
            let plays = p.haptics.choice(grip);
            let its = shipped_kind(paths, grip, &other).or_else(|| made_from(paths, plays));
            if plays.profile == HapticProfile::Off || plays == choice || its != Some(kind) {
                return None;
            }
            let picked = plays.profile != kind;
            let own = picked.then(|| match plays.profile {
                HapticProfile::Custom => {
                    Source::of(plays, paths).map_or_else(|_| "a custom file".into(), |s| s.name)
                }
                shipped => shipped_label(shipped).into(),
            });
            Some(Kin {
                file: other,
                name: p.name,
                own,
            })
        })
        .collect();
    others.sort_by_key(|k| k.name.to_lowercase());
    Family {
        kind: shipped_label(kind).into(),
        others,
    }
}

/// Fixed wing or rotary: rotary with gear buffet is as rotary as without.
fn kind_of(shipped: HapticProfile) -> HapticProfile {
    match shipped {
        HapticProfile::RotaryGearBuffet => HapticProfile::Rotary,
        other => other,
    }
}

/// The shipped profile a choice is, or was made from.
fn made_from(paths: &Paths, choice: &HapticChoice) -> Option<HapticProfile> {
    match choice.profile {
        HapticProfile::Custom => Source::of(choice, paths).ok()?.base.map(|(p, _)| p),
        HapticProfile::Off => None,
        shipped => Some(shipped),
    }
}

/// Whether an aircraft is fixed wing or rotary, for offering it only profiles
/// of its kind. Null where nothing says, as for one the user made: that one is
/// offered both, since the choice is how it is told apart.
#[tauri::command]
pub fn haptics_kind(grip: GripKind, file: String) -> Option<HapticProfile> {
    shipped_kind(&Paths::resolve(), grip, &file).map(kind_of)
}

/// The kind an aircraft ships as, or failing that the one it plays.
fn aircraft_kind(paths: &Paths, grip: GripKind, file: &str) -> Option<HapticProfile> {
    shipped_kind(paths, grip, file)
        .or_else(|| made_from(paths, aircraft(paths, file).ok()?.haptics.choice(grip)))
}

/// The kind an aircraft ships as. In a development checkout the shipped file is
/// the one being edited, so there it follows what the aircraft plays.
fn shipped_kind(paths: &Paths, grip: GripKind, file: &str) -> Option<HapticProfile> {
    let shipped = dsc_config::Profile::load(&paths.profiles.defaults.join(file)).ok()?;
    made_from(paths, shipped.haptics.choice(grip))
}

fn aircraft(paths: &Paths, file: &str) -> Result<dsc_config::Profile, String> {
    dsc_config::Profile::load(&paths.profiles.active.join(file))
        .and_then(crate::current)
        .map_err(|e| e.to_string())
}

/// Have the aircraft in `files` play the profile chosen on this kind of grip,
/// changing nothing else in them. Returns those that could not be written, and
/// why; the rest are done.
#[tauri::command]
pub fn haptics_give(choice: HapticChoice, grip: GripKind, files: Vec<String>) -> Vec<String> {
    give(&Paths::resolve(), &choice, grip, &files)
}

/// The aircraft that play a saved profile on any grip, by file and name.
#[tauri::command]
pub fn haptics_users(id: String) -> Vec<Kin> {
    users(&Paths::resolve(), &id)
}

fn users(paths: &Paths, id: &str) -> Vec<Kin> {
    let mut users: Vec<Kin> = profile_files(paths)
        .into_iter()
        .filter_map(|file| {
            let p = aircraft(paths, &file).ok()?;
            let plays = |g: &GripKind| is_saved(p.haptics.choice(*g), id);
            GripKind::ALL.iter().any(plays).then_some(Kin {
                file,
                name: p.name,
                own: None,
            })
        })
        .collect();
    users.sort_by_key(|k| k.name.to_lowercase());
    users
}

fn is_saved(choice: &HapticChoice, id: &str) -> bool {
    choice.profile == HapticProfile::Custom && choice.user.as_deref() == Some(id)
}

/// Delete a saved profile, first having every aircraft that plays it play
/// `replacement` instead. If one of them cannot be written the profile is
/// kept, so no aircraft is left naming one that is gone.
#[tauri::command]
pub fn haptics_delete(id: String, replacement: HapticChoice) -> Reply<()> {
    delete(&Paths::resolve(), &id, &replacement)
}

fn delete(paths: &Paths, id: &str, replacement: &HapticChoice) -> Result<(), String> {
    if is_saved(replacement, id) {
        return Err("A profile cannot replace itself.".into());
    }
    Source::of(replacement, paths)?;
    let mut failed = Vec::new();
    for user in users(paths, id) {
        for grip in GripKind::ALL {
            // Read again for each grip: the last one may have changed it.
            let plays = aircraft(paths, &user.file).map(|p| p.haptics.choice(grip).clone());
            if plays.is_ok_and(|c| is_saved(&c, id)) {
                failed.extend(give(
                    paths,
                    replacement,
                    grip,
                    std::slice::from_ref(&user.file),
                ));
            }
        }
    }
    if !failed.is_empty() {
        return Err(format!(
            "It was not deleted, because these aircraft still play it: {}",
            failed.join("; ")
        ));
    }
    store::delete(&paths.user_haptics, id)
}

/// The aircraft profiles in use, by file.
fn profile_files(paths: &Paths) -> Vec<String> {
    std::fs::read_dir(&paths.profiles.active)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|file| file.ends_with(".json"))
        .collect()
}

fn give(paths: &Paths, choice: &HapticChoice, grip: GripKind, files: &[String]) -> Vec<String> {
    let one = |file: &String| -> Result<(), String> {
        // A file in the folder, and never a way out of it.
        if Path::new(file).file_name() != Some(file.as_ref()) {
            return Err("not a profile".into());
        }
        let mut p = aircraft(paths, file)?;
        p.haptics.set(grip, choice.clone());
        // The rows for the user's boards are in files of their own, untouched.
        p.save(&paths.profiles.active.join(file))
            .map_err(|e| e.to_string())
    };
    files
        .iter()
        .filter_map(|f| one(f).err().map(|e| format!("{f}: {e}")))
        .collect()
}

/// The profile chosen, as its file has it.
struct Source {
    name: String,
    document: Document,
    /// The shipped profile it is, or was made from.
    base: Option<(HapticProfile, Document)>,
}

impl Source {
    fn of(choice: &HapticChoice, paths: &Paths) -> Result<Source, String> {
        let path = choice
            .path(&paths.haptics, &paths.user_haptics)
            .ok_or("No haptic profile is chosen.")?;
        let load = |p: &Path| Document::load(p).map_err(|e| format!("{}: {e}", p.display()));
        let document = load(&path)?;
        let shipped = match choice.profile {
            HapticProfile::Custom => shipped_base(&document),
            shipped => Some(shipped),
        };
        let base = shipped.and_then(|p| {
            let file = paths.haptics.join(p.shipped_file()?);
            Some((p, load(&file).ok()?))
        });
        let name = match choice.profile {
            HapticProfile::Custom => store::name(&document).unwrap_or_else(|| {
                let stem = path.file_stem().unwrap_or_default();
                stem.to_string_lossy().into_owned()
            }),
            shipped => shipped_name(shipped).to_string(),
        };
        Ok(Source {
            name,
            document,
            base,
        })
    }

    fn edited(mut self, edits: &Edits) -> Result<Document, String> {
        for (key, edit) in edits {
            self.document
                .apply(key, edit, self.base.as_ref().map(|(_, d)| d))?;
        }
        Ok(self.document)
    }
}

const SHIPPED: [HapticProfile; 3] = [
    HapticProfile::FixedWing,
    HapticProfile::Rotary,
    HapticProfile::RotaryGearBuffet,
];

/// The shipped profile `document` says it was made from.
pub(crate) fn shipped_base(document: &Document) -> Option<HapticProfile> {
    let base = store::base(document)?;
    SHIPPED.into_iter().find(|p| base_id(*p) == Some(&base))
}

/// How a saved profile names the shipped one it was made from.
fn base_id(profile: HapticProfile) -> Option<&'static str> {
    profile.shipped_file()?.strip_suffix(".json")
}

fn shipped_name(profile: HapticProfile) -> &'static str {
    match profile {
        HapticProfile::Rotary | HapticProfile::RotaryGearBuffet => "Rotary",
        _ => "Fixed wing",
    }
}

/// The same, told apart where there are two of a kind.
fn shipped_label(profile: HapticProfile) -> &'static str {
    match profile {
        HapticProfile::Rotary => "Rotary (no gear buffet)",
        HapticProfile::RotaryGearBuffet => "Rotary (gear buffet)",
        other => shipped_name(other),
    }
}

fn can_save(choice: &HapticChoice, paths: &Paths) -> bool {
    match choice.profile {
        HapticProfile::Custom => choice.user.is_some(),
        HapticProfile::Off => false,
        _ => paths.is_dev(),
    }
}

/// Write the saved profile `id` wherever the user chooses, for someone else to
/// import. Returns where it went, or null if the dialog was cancelled.
#[tauri::command]
pub async fn haptics_export(app: tauri::AppHandle, id: String) -> Reply<Option<String>> {
    let from = store::path(&Paths::resolve().user_haptics, &id).ok_or("not a saved profile")?;
    let document = Document::load(&from).map_err(|e| e.to_string())?;
    let name = store::name(&document).unwrap_or(id);
    let picked = app
        .dialog()
        .file()
        .set_title(format!("Export {name}"))
        .set_file_name(store::file_name(&name))
        .add_filter("Haptic profile", &["json"])
        .blocking_save_file();
    let Some(to) = crate::share::chosen(picked)? else {
        return Ok(None);
    };
    document.save(&to)?;
    Ok(Some(to.display().to_string()))
}

/// The try playing now, if one is.
#[derive(Default)]
pub struct Trying {
    /// Set to stop it.
    stop: Mutex<Arc<AtomicBool>>,
    /// Held while one plays, so the next starts only once it has let go.
    playing: Arc<Mutex<()>>,
}

/// Play one effect, with the changes made and not saved, on the throttle's or
/// the stick's grips through the running converter, and return when it is over.
/// `line` is which of its curves, or its strongest. Anything already playing stops.
#[tauri::command]
pub async fn haptics_try(
    trying: tauri::State<'_, Trying>,
    choice: HapticChoice,
    edits: Edits,
    key: String,
    line: Option<usize>,
    grip: GripKind,
) -> Reply<()> {
    let edited = Source::of(&choice, &Paths::resolve())?.edited(&edits)?;
    let profile = edited.profile().map_err(|e| e.to_string())?;
    let effect = profile
        .effects
        .get(&key)
        .ok_or_else(|| format!("The profile has no {key}."))?;
    let preview = Preview::new(&key, effect, line)?;
    let stop = Arc::new(AtomicBool::new(false));
    std::mem::replace(
        &mut *trying.stop.lock().expect("stop poisoned"),
        Arc::clone(&stop),
    )
    .store(true, Ordering::SeqCst);
    let playing = Arc::clone(&trying.playing);
    tauri::async_runtime::spawn_blocking(move || {
        let _playing = playing.lock().unwrap_or_else(|e| e.into_inner());
        play((Ipv4Addr::LOCALHOST, PORT).into(), grip, preview, &stop)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stop whatever is being tried.
#[tauri::command]
pub fn haptics_try_stop(trying: tauri::State<'_, Trying>) {
    trying
        .stop
        .lock()
        .expect("stop poisoned")
        .store(true, Ordering::SeqCst);
}

/// How often a strength is sent: the flight data's own beat.
const BEAT: Duration = Duration::from_millis(20);

/// How long without an answer before the converter is taken to be gone. Its
/// thread wakes every 20 ms.
const NO_ANSWER: Duration = Duration::from_millis(500);

/// Send `preview` to the converter at `to` as it plays, and a stop after it
/// however it ends. The converter stops the motor by itself if that is lost.
fn play(
    to: SocketAddr,
    grip: GripKind,
    mut preview: Preview,
    stop: &AtomicBool,
) -> Result<(), String> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(BEAT))
        .map_err(|e| e.to_string())?;
    let send = |value: Option<u8>| {
        let ask = Ask {
            grip: grip.name().to_string(),
            value,
        };
        // One that fails is one not answered, which is what is looked for.
        let _ = socket.send_to(ask.to_string().as_bytes(), to);
    };
    let began = Instant::now();
    let mut answered = began;
    // The effect starts once the converter has answered, so none of a short
    // one is lost finding out.
    let mut started: Option<Instant> = None;
    let mut next = began;
    let mut buf = [0u8; 64];
    let result = loop {
        if stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        let now = Instant::now();
        if now >= next {
            next = now + BEAT;
            let t = started.map_or(0.0, |s| now.duration_since(s).as_secs_f64());
            if t > preview.length() {
                break Ok(());
            }
            send(Some(started.map_or(0, |_| motor_byte(preview.at(t)))));
        }
        let left = next.saturating_duration_since(Instant::now());
        let _ = socket.set_read_timeout(Some(left.max(Duration::from_millis(1))));
        if let Ok((n, _)) = socket.recv_from(&mut buf) {
            match Answer::parse(&String::from_utf8_lossy(&buf[..n])) {
                Some(Answer::Ok) => {
                    answered = Instant::now();
                    started.get_or_insert(answered);
                }
                Some(Answer::NoGrip) => break Err(no_grip(grip)),
                None => {}
            }
        }
        if answered.elapsed() >= NO_ANSWER {
            // The converter listens only once a grip with a motor is there.
            break Err(if daemon::is_running() {
                format!(
                    "{} If one is, restart the converter from Manage Converter.",
                    no_grip(grip)
                )
            } else {
                "The converter is not running. Start it from Manage Converter, then try again."
                    .into()
            });
        }
    };
    send(None);
    result
}

fn no_grip(grip: GripKind) -> String {
    format!(
        "The converter has no {} grip with a motor plugged in.",
        grip.name()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of steady strength.
    fn preview() -> Preview {
        let profile = Profile::parse(
            r#"{"Leaf_gearTouchGorund": {"xMin": 0, "xMax": 0.5,
                "points": {"x": [0, 0.5], "cv": [{"c": 0, "v": [40, 40]}]}}}"#,
        )
        .unwrap();
        let key = "Leaf_gearTouchGorund";
        Preview::new(key, &profile.effects[key], None).unwrap()
    }

    /// Answer every ask until a stop or half a second of nothing, and return
    /// them.
    fn converter(answer: Answer) -> (SocketAddr, std::thread::JoinHandle<Vec<Option<u8>>>) {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(NO_ANSWER)).unwrap();
        let at = socket.local_addr().unwrap();
        let heard = std::thread::spawn(move || {
            let mut heard = Vec::new();
            let mut buf = [0u8; 64];
            while let Ok((n, from)) = socket.recv_from(&mut buf) {
                let ask = Ask::parse(std::str::from_utf8(&buf[..n]).unwrap()).unwrap();
                assert_eq!(ask.grip, "stick");
                heard.push(ask.value);
                if ask.value.is_none() {
                    break;
                }
                socket.send_to(answer.to_string().as_bytes(), from).unwrap();
            }
            heard
        });
        (at, heard)
    }

    #[test]
    fn a_new_profile_goes_to_its_own_kind_of_aircraft() {
        let dir = std::env::temp_dir().join(format!("dsc-family-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::in_one(dsc_config::paths::Layout::Env, dir.clone());
        for d in [
            &paths.haptics,
            &paths.user_haptics,
            &paths.profiles.active,
            &paths.profiles.defaults,
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        let write = |path: &Path, text: &str| std::fs::write(path, text).unwrap();
        for shipped in ["fixed-wing", "rotary"] {
            write(&paths.haptics.join(format!("{shipped}.json")), "{}");
            write(&paths.haptics.join("rotary-gear-buffet.json"), "{}");
            write(
                &paths.user_haptics.join(format!("my-{shipped}.json")),
                &format!(r#"{{"dscName": "My {shipped}", "dscBase": "{shipped}"}}"#),
            );
        }
        let plane = |name: &str, haptics: &str| {
            let v = dsc_config::SCHEMA_VERSION;
            format!(
                r#"{{"schema_version": {v}, "name": "{name}", "module": "M", "aircraft": ["{name}"], "haptics": {haptics}}}"#
            )
        };
        let active = &paths.profiles.active;
        let fixed = r#"{"profile": "fixed-wing"}"#;
        write(&active.join("viper.json"), &plane("Viper", fixed));
        write(&active.join("hornet.json"), &plane("Hornet", fixed));
        let huey = r#"{"profile": "rotary", "fixed_gear": true}"#;
        write(&active.join("huey.json"), &plane("Huey", huey));
        let hind = r#"{"profile": "custom", "user": "my-rotary"}"#;
        write(&active.join("hind.json"), &plane("Hind", hind));
        // How it ships says its kind, whatever it plays.
        let file = r#"{"profile": "custom", "file": "C:/gone.json"}"#;
        write(&active.join("apache.json"), &plane("Apache", file));
        write(
            &paths.profiles.defaults.join("apache.json"),
            &plane("Apache", huey),
        );
        write(&active.join("shark.json"), &plane("Shark", fixed));
        write(
            &paths.profiles.defaults.join("shark.json"),
            &plane("Shark", huey),
        );
        let ships = |file| shipped_kind(&paths, GripKind::Throttle, file);
        assert_eq!(ships("shark.json"), Some(HapticProfile::Rotary));
        assert_eq!(ships("viper.json"), None, "made by the user: either");
        let buffet = r#"{"profile": "rotary-gear-buffet"}"#;
        write(&active.join("hokum.json"), &plane("Hokum", buffet));
        let off = r#"{"profile": "off"}"#;
        write(&active.join("tomcat.json"), &plane("Tomcat", off));
        write(&active.join("broken.json"), "{");

        let user = |id: &str| HapticChoice {
            profile: HapticProfile::Custom,
            user: Some(id.into()),
            ..HapticChoice::default()
        };
        let names =
            |f: &Family| -> Vec<String> { f.others.iter().map(|k| k.name.clone()).collect() };
        let throttle = GripKind::Throttle;

        let f = family(&paths, &user("my-fixed-wing"), throttle, "viper.json");
        assert_eq!(
            (f.kind.as_str(), names(&f)),
            ("Fixed wing", vec!["Hornet".into()])
        );
        assert_eq!(f.others[0].own, None);

        std::fs::copy(
            paths.user_haptics.join("my-rotary.json"),
            paths.user_haptics.join("new.json"),
        )
        .unwrap();
        let f = family(&paths, &user("new"), throttle, "viper.json");
        assert_eq!(f.kind, "Rotary (no gear buffet)");
        assert_eq!(names(&f), ["Apache", "Hind", "Huey", "Shark"]);
        let own: Vec<_> = f.others.iter().map(|k| k.own.as_deref()).collect();
        assert_eq!(
            own,
            [
                Some("a custom file"),
                Some("My rotary"),
                None,
                Some("Fixed wing")
            ]
        );

        // Neither Rotary reaches the other's aircraft.
        write(
            &paths.user_haptics.join("gear.json"),
            r#"{"dscName": "Gear", "dscBase": "rotary-gear-buffet"}"#,
        );
        let f = family(&paths, &user("gear"), throttle, "viper.json");
        assert_eq!(
            (f.kind.as_str(), names(&f)),
            ("Rotary (gear buffet)", vec!["Hokum".into()])
        );

        // Only the one kind of grip changes, and only the choice.
        let files = ["huey.json".into(), "broken.json".into(), "../x.json".into()];
        let failed = give(&paths, &user("new"), throttle, &files);
        assert_eq!(failed.len(), 2, "{failed:?}");
        let huey = aircraft(&paths, "huey.json").unwrap();
        assert_eq!(*huey.haptics.choice(throttle), user("new"));
        assert_eq!(
            huey.haptics.choice(GripKind::Stick).profile,
            HapticProfile::Rotary
        );
        assert!(huey.haptics.fixed_gear);
        assert_eq!(
            std::fs::read_to_string(active.join("broken.json")).unwrap(),
            "{"
        );
        assert_eq!(
            names(&family(&paths, &user("new"), throttle, "viper.json")),
            ["Apache", "Hind", "Shark"]
        );

        // Deleted: whoever plays it, on either grip, plays the replacement.
        let rotary = HapticChoice {
            profile: HapticProfile::Rotary,
            ..HapticChoice::default()
        };
        give(
            &paths,
            &user("new"),
            GripKind::Stick,
            &["hornet.json".into()],
        );
        let who =
            |id: &str| -> Vec<String> { users(&paths, id).into_iter().map(|k| k.name).collect() };
        assert_eq!(who("new"), ["Hornet", "Huey"]);
        assert!(delete(&paths, "new", &user("new")).is_err());
        assert!(delete(&paths, "new", &user("not-there")).is_err());
        assert_eq!(who("new"), ["Hornet", "Huey"], "refused, so untouched");
        delete(&paths, "new", &rotary).unwrap();
        assert!(who("new").is_empty());
        assert!(!paths.user_haptics.join("new.json").exists());
        let hornet = aircraft(&paths, "hornet.json").unwrap();
        assert_eq!(
            hornet.haptics.choice(throttle).profile,
            HapticProfile::FixedWing
        );
        assert_eq!(*hornet.haptics.choice(GripKind::Stick), rotary);
        assert!(aircraft(&paths, "huey.json").unwrap().haptics.fixed_gear);
        assert!(delete(&paths, "../fixed-wing", &rotary).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_rotaries_match_but_for_gear_buffet() {
        let dir = std::env::temp_dir().join(format!("dsc-match-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut paths = Paths::in_one(dsc_config::paths::Layout::Dev, dir.clone());
        std::fs::create_dir_all(&paths.haptics).unwrap();
        let text = |strength: u32, buffet: bool| {
            format!(
                r#"{{"Leaf_speedbrakes": {{"enable": true, "dscStrength": {strength}}},
                "Leaf_dscGearBuffet": {{"enable": {buffet}}}}}"#
            )
        };
        let (plain, geared) = ("rotary.json", "rotary-gear-buffet.json");
        std::fs::write(paths.haptics.join(plain), text(2, false)).unwrap();
        std::fs::write(paths.haptics.join(geared), text(1, true)).unwrap();
        std::fs::write(paths.haptics.join("fixed-wing.json"), text(7, true)).unwrap();
        let choice = |profile| HapticChoice {
            profile,
            ..HapticChoice::default()
        };
        let read = |file: &str| Document::load(&paths.haptics.join(file)).unwrap();
        let is = |s: u32, b: bool| Document::parse(&text(s, b)).unwrap();
        match_rotary(&paths, &choice(HapticProfile::Rotary)).unwrap();
        assert_eq!(read(geared), is(2, true));
        std::fs::write(paths.haptics.join(geared), text(3, true)).unwrap();
        match_rotary(&paths, &choice(HapticProfile::RotaryGearBuffet)).unwrap();
        assert_eq!(read(plain), is(3, false));
        assert!(match_rotary(&paths, &choice(HapticProfile::FixedWing)).is_err());
        assert_eq!(read("fixed-wing.json"), is(7, true));
        paths.layout = dsc_config::paths::Layout::Env;
        assert!(match_rotary(&paths, &choice(HapticProfile::Rotary)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_simapppro_profile_is_copied_in_with_our_effects() {
        let dir = std::env::temp_dir().join(format!("dsc-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::in_one(dsc_config::paths::Layout::Env, dir.clone());
        std::fs::create_dir_all(&paths.haptics).unwrap();
        let ours =
            r#"{"Leaf_dscTurbulence": {"enable": true}, "Leaf_rudderSurface": {"enable": true}}"#;
        std::fs::write(paths.haptics.join("rotary.json"), ours).unwrap();
        // As SimAppPro names one: a number, and no extension.
        let file = dir.join("1700230966102");
        let theirs = r#"{"Leaf_gearTouchGorund": {"enable": true, "xMin": 0, "xMax": 1,
            "points": {"x": [0, 1], "cv": [{"c": 0, "v": [40, 0]}]}}}"#;
        std::fs::write(&file, theirs).unwrap();
        let named = dir.join("Gentle.json");
        std::fs::write(&named, theirs).unwrap();
        let other = dir.join("notes.json");
        std::fs::write(&other, r#"{"a": {}}"#).unwrap();

        let store = &paths.user_haptics;
        assert_eq!(import_name(store, &file), "My SimAppPro");
        assert_eq!(import_name(store, &named), "Gentle");
        assert!(importable(&other).is_err());
        std::fs::write(&other, "MZ not a profile").unwrap();
        assert!(importable(&other).unwrap_err().unknown_format);
        std::fs::write(&other, vec![b' '; 2 << 20]).unwrap();
        assert!(importable(&other).unwrap_err().why.contains("too large"));
        assert!(importable(&dir.join("gone")).is_err());
        std::fs::write(&other, r#"{"errno": 1000, "errmsg": "no"}"#).unwrap();
        assert!(!importable(&other).unwrap_err().unknown_format);

        let id = import(&paths, &file, " Gentle ", HapticProfile::Rotary).unwrap();
        assert_eq!(import_name(store, &named), "Gentle", "taken, and said so");
        assert!(store::refuses(store, "Gentle").is_some());
        let d = Document::load(&store::path(store, &id).unwrap()).unwrap();
        assert_eq!(store::name(&d).as_deref(), Some("Gentle"));
        assert_eq!(store::base(&d).as_deref(), Some("rotary"));
        let keys: Vec<String> = d.profile().unwrap().effects.into_keys().collect();
        assert_eq!(
            keys,
            [
                "Leaf_dscTurbulence",
                "Leaf_gearTouchGorund",
                "Leaf_rudderSurface"
            ]
        );
        let on = |key: &str| d.profile().unwrap().effects[key].enable;
        assert!(on("Leaf_dscTurbulence") && !on("Leaf_rudderSurface"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        assert!(import(&paths, &file, "gentle", HapticProfile::Rotary).is_err());
        assert!(import(&paths, &file, "Other", HapticProfile::Off).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_effect_is_sent_as_it_plays_and_then_a_stop() {
        let (at, heard) = converter(Answer::Ok);
        play(at, GripKind::Stick, preview(), &AtomicBool::new(false)).unwrap();
        let heard = heard.join().unwrap();
        assert_eq!(heard.first(), Some(&Some(0)), "finds the converter first");
        assert!(heard.contains(&Some(102)), "40 of 100: {heard:?}");
        assert_eq!(heard.last(), Some(&None), "always a stop");
    }

    #[test]
    fn a_try_that_is_stopped_or_has_no_grip_still_sends_a_stop() {
        let (at, heard) = converter(Answer::Ok);
        play(at, GripKind::Stick, preview(), &AtomicBool::new(true)).unwrap();
        assert_eq!(heard.join().unwrap(), [None]);

        let (at, heard) = converter(Answer::NoGrip);
        let e = play(at, GripKind::Stick, preview(), &AtomicBool::new(false)).unwrap_err();
        assert!(e.contains("no stick grip"), "{e}");
        assert_eq!(heard.join().unwrap(), [Some(0), None]);
    }
}
