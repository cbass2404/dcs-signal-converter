//! The grip vibration choice: picking a custom haptic profile, saying when one
//! a profile names will not play, and trying a profile's effects on the grips.
//! See docs/HAPTICS.md, "Profiles" and "Try".

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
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

/// Ask for a haptic profile file, usually one made or downloaded in
/// SimAppPro, and check it loads. Null if the dialog was cancelled.
#[tauri::command]
pub async fn haptics_pick(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Choose a haptic profile")
        .add_filter("Haptic profile", &["json"])
        .blocking_pick_file();
    let Some(path) = crate::share::chosen(picked)? else {
        return Ok(None);
    };
    if let Some(why) = problem(&path) {
        return Err(why);
    }
    Ok(Some(path.display().to_string()))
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
        base: source.base.as_ref().map(|(p, _)| shipped_name(*p).into()),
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
/// while it flies.
#[tauri::command]
pub fn haptics_save(choice: HapticChoice, edits: Edits) -> Reply<()> {
    let paths = Paths::resolve();
    if !can_save(&choice, &paths) {
        return Err("This profile cannot be changed. Save it as a new one.".into());
    }
    let document = Source::of(&choice, &paths)?.edited(&edits)?;
    match &choice.user {
        Some(id) => store::save(&paths.user_haptics, id, &document),
        None => {
            let path = choice
                .path(&paths.haptics, &paths.user_haptics)
                .ok_or("No haptic profile is chosen.")?;
            document.save(&path)
        }
    }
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
            HapticProfile::Custom => store::base(&document)
                .and_then(|b| SHIPPED.into_iter().find(|p| base_id(*p) == Some(&b))),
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

const SHIPPED: [HapticProfile; 2] = [HapticProfile::FixedWing, HapticProfile::Rotary];

/// How a saved profile names the shipped one it was made from.
fn base_id(profile: HapticProfile) -> Option<&'static str> {
    profile.shipped_file()?.strip_suffix(".json")
}

fn shipped_name(profile: HapticProfile) -> &'static str {
    match profile {
        HapticProfile::Rotary => "Rotary",
        _ => "Fixed wing",
    }
}

fn can_save(choice: &HapticChoice, paths: &Paths) -> bool {
    match choice.profile {
        HapticProfile::Custom => choice.user.is_some(),
        HapticProfile::Off => false,
        _ => paths.is_dev(),
    }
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
