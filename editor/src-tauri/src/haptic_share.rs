//! The haptic profiles an aircraft plays, shared along with it.
//!
//! An export carries the profiles saved here and never a shipped one, which the
//! other machine has. An import writes over nothing. See docs/HAPTICS.md,
//! "Sharing".

use std::collections::BTreeMap;

use dsc_config::paths::Paths;
use dsc_config::{GripKind, HapticChoice, HapticProfile, Profile};
use dsc_haptics::store;
use dsc_haptics::Document;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::haptics::{import_name, NEWER};

/// Haptic profiles in a shared file, by the id its aircraft names each with.
pub type Carried = BTreeMap<String, Value>;

/// A haptic profile an import brings: its id in the file, and what to call it.
/// The dialog is given its own name and hands back the one chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Coming {
    pub id: String,
    pub name: String,
}

/// The haptic profiles to send with `profile`, which is changed to name them.
/// One that is not there to send plays as fixed wing here, so it goes as that.
pub fn carry(paths: &Paths, profile: &mut Profile) -> Result<Carried, String> {
    let mut carried = Carried::new();
    let mut done: Vec<(HapticChoice, HapticChoice)> = Vec::new();
    for grip in GripKind::ALL {
        let choice = profile.haptics.choice(grip).clone();
        if choice.profile != HapticProfile::Custom {
            continue;
        }
        // Both grips playing one send it once.
        if let Some((_, goes)) = done.iter().find(|(from, _)| *from == choice) {
            profile.haptics.set(grip, goes.clone());
            continue;
        }
        let goes = match choice.path(&paths.haptics, &paths.user_haptics) {
            Some(path) if path.is_file() => {
                let mut document = Document::load(&path)
                    .map_err(|e| format!("the haptic profile {}: {e}", path.display()))?;
                // A file of the user's own is named by a path, which means
                // nothing elsewhere: it goes as a saved one.
                if store::name(&document).is_none() {
                    let name = import_name(&paths.user_haptics, &path);
                    document.set_headers(&[("dscName", Some(&name))]);
                }
                let id = choice.user.clone().unwrap_or_else(|| "file".into());
                let id = free_id(&carried, id);
                carried.insert(id.clone(), value(&document)?);
                saved(id)
            }
            _ => plain(HapticProfile::FixedWing),
        };
        profile.haptics.set(grip, goes.clone());
        done.push((choice, goes));
    }
    Ok(carried)
}

/// `id`, or the first of `id-2` and on that is not another profile's.
fn free_id(carried: &Carried, id: String) -> String {
    std::iter::once(id.clone())
        .chain((2..).map(|i| format!("{id}-{i}")))
        .find(|id| !carried.contains_key(id))
        .unwrap_or(id)
}

/// The haptic profiles `profile` plays that came with it.
pub fn coming(profile: &Profile, carried: &Carried) -> Result<Vec<Coming>, String> {
    let named = |(id, document): (String, Document)| Coming {
        name: store::name(&document).unwrap_or_else(|| id.clone()),
        id,
    };
    Ok(played(profile, carried)?.into_iter().map(named).collect())
}

/// Save the haptic profiles `profile` plays under the names in `called`, and
/// have it play them as they are saved here. A name already taken is refused,
/// with none of them added. One it names that did not come with it plays fixed
/// wing: that id may be somebody else's profile here. Returns the ids added.
pub fn bring_in(
    paths: &Paths,
    profile: &mut Profile,
    carried: &Carried,
    called: &[Coming],
) -> Result<Vec<String>, String> {
    let mut added = Vec::new();
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    for (id, document) in played(profile, carried)? {
        let base = store::base(&document);
        let made = called
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("The haptic profile {id} in it was given no name."))
            .and_then(|c| store::create(&paths.user_haptics, &c.name, base.as_deref(), document));
        match made {
            Ok(new) => {
                added.push(new.clone());
                ids.insert(id, new);
            }
            Err(e) => {
                take_back(paths, &added);
                return Err(e);
            }
        }
    }
    for grip in GripKind::ALL {
        let choice = profile.haptics.choice(grip).clone();
        if let (HapticProfile::Custom, Some(id)) = (choice.profile, &choice.user) {
            let plays = ids.get(id).cloned().map(saved);
            let plays = plays.unwrap_or_else(|| plain(HapticProfile::FixedWing));
            profile.haptics.set(grip, plays);
        }
    }
    Ok(added)
}

/// Remove what [`bring_in`] added, for an import that then failed.
pub fn take_back(paths: &Paths, added: &[String]) {
    for id in added {
        let _ = store::delete(&paths.user_haptics, id);
    }
}

/// Those of `carried` that `profile` plays, once each, read and checked.
fn played(profile: &Profile, carried: &Carried) -> Result<Vec<(String, Document)>, String> {
    let named = |id: &String| {
        GripKind::ALL.iter().any(|g| {
            let c = profile.haptics.choice(*g);
            c.profile == HapticProfile::Custom && c.user.as_ref() == Some(id)
        })
    };
    let mut out = Vec::new();
    for (id, value) in carried.iter().filter(|(id, _)| named(id)) {
        let document = Document::parse(&value.to_string())
            .map_err(|e| format!("The haptic profile {id} in it cannot be read: {e}"))?;
        if store::newer(&document) {
            return Err(format!("The haptic profile {id} in it: {NEWER}."));
        }
        out.push((id.clone(), document));
    }
    Ok(out)
}

fn value(document: &Document) -> Result<Value, String> {
    let text = document.text().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn plain(profile: HapticProfile) -> HapticChoice {
    HapticChoice {
        profile,
        ..HapticChoice::default()
    }
}

fn saved(id: String) -> HapticChoice {
    HapticChoice {
        profile: HapticProfile::Custom,
        user: Some(id),
        file: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &str = r#"{"Leaf_speedbrakes": {"enable": true}}"#;

    fn paths(name: &str) -> Paths {
        let dir = std::env::temp_dir().join(format!("dsc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::in_one(dsc_config::paths::Layout::Env, dir);
        std::fs::create_dir_all(&paths.haptics).unwrap();
        std::fs::write(paths.haptics.join("fixed-wing.json"), SHIPPED).unwrap();
        paths
    }

    fn save(paths: &Paths, name: &str, strength: u32) -> String {
        let text =
            format!(r#"{{"Leaf_speedbrakes": {{"enable": true, "dscStrength": {strength}}}}}"#);
        let d = Document::parse(&text).unwrap();
        store::create(&paths.user_haptics, name, Some("fixed-wing"), d).unwrap()
    }

    fn plays(haptics: &str) -> Profile {
        serde_json::from_str(&format!(
            r#"{{"name": "x", "aircraft": ["X"], "module": "X", "bindings": [], "haptics": {haptics}}}"#
        ))
        .unwrap()
    }

    fn choice(p: &Profile, grip: GripKind) -> String {
        let c = p.haptics.choice(grip);
        c.user.clone().unwrap_or_else(|| format!("{:?}", c.profile))
    }

    #[test]
    fn only_profiles_that_did_not_ship_are_sent() {
        let from = paths("carry");
        for shipped in ["fixed-wing", "rotary", "rotary-gear-buffet", "off"] {
            let mut p = plays(&format!(r#"{{"profile": "{shipped}"}}"#));
            let before = p.haptics.clone();
            assert!(carry(&from, &mut p).unwrap().is_empty(), "{shipped}");
            assert_eq!(p.haptics, before);
        }
        // Both grips' own, and a file by its path, which stays behind.
        save(&from, "Gentle", 2);
        let file = from.haptics.join("Mine.json");
        std::fs::write(&file, r#"{"Leaf_speedbrakes": {"enable": false}}"#).unwrap();
        let mut p = plays(&format!(
            r#"{{"profile": "custom", "user": "gentle", "stick": {{"profile": "custom", "file": {:?}}}}}"#,
            file.display().to_string()
        ));
        let sent = carry(&from, &mut p).unwrap();
        assert_eq!(sent.keys().collect::<Vec<_>>(), ["file", "gentle"]);
        assert_eq!(sent["file"]["dscName"], "Mine");
        assert_eq!(choice(&p, GripKind::Stick), "file");
        assert!(p.haptics.choice(GripKind::Stick).file.is_none());

        // One for both grips goes once.
        let mut p = plays(r#"{"profile": "custom", "user": "gentle"}"#);
        assert_eq!(carry(&from, &mut p).unwrap().len(), 1);
        assert_eq!(choice(&p, GripKind::Throttle), "gentle");
        assert_eq!(choice(&p, GripKind::Stick), "gentle");

        // One that is gone.
        let mut p = plays(r#"{"profile": "custom", "user": "gone"}"#);
        assert!(carry(&from, &mut p).unwrap().is_empty());
        assert_eq!(choice(&p, GripKind::Throttle), "FixedWing");
        let _ = std::fs::remove_dir_all(from.haptics.parent().unwrap());
    }

    #[test]
    fn an_import_writes_over_no_profile() {
        let (from, to) = (paths("send"), paths("receive"));
        save(&from, "Gentle", 2);
        save(&from, "Soft", 1);
        // The same name and id here, playing something else.
        save(&to, "Gentle", 5);
        let mine = std::fs::read(to.user_haptics.join("gentle.json")).unwrap();
        let mut sent = plays(
            r#"{"profile": "custom", "user": "soft", "stick": {"profile": "custom", "user": "gentle"}}"#,
        );
        let carried = carry(&from, &mut sent).unwrap();
        let mut called = coming(&sent, &carried).unwrap();
        let names: Vec<_> = called.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Gentle", "Soft"]);

        // Its name is taken: refused, with neither added.
        let mut p = sent.clone();
        assert!(bring_in(&to, &mut p, &carried, &called).is_err());
        called.reverse();
        assert!(bring_in(&to, &mut p, &carried, &called[..1]).is_err());
        assert_eq!(store::list(&to.user_haptics).len(), 1);
        assert_eq!(p.haptics, sent.haptics);

        called.iter_mut().find(|c| c.id == "gentle").unwrap().name = "Theirs".into();
        let added = bring_in(&to, &mut p, &carried, &called).unwrap();
        assert_eq!(added, ["theirs", "soft"]);
        assert_eq!(choice(&p, GripKind::Throttle), "soft");
        assert_eq!(choice(&p, GripKind::Stick), "theirs");
        assert_eq!(
            std::fs::read(to.user_haptics.join("gentle.json")).unwrap(),
            mine
        );

        // Named but not sent: never the profile here that has its id.
        let mut p = sent.clone();
        bring_in(&to, &mut p, &Carried::new(), &[]).unwrap();
        assert_eq!(choice(&p, GripKind::Throttle), "FixedWing");

        let mut newer = carried.clone();
        newer.get_mut("gentle").unwrap()["dscVersion"] = "99".into();
        assert!(coming(&sent, &newer).unwrap_err().contains("newer"));

        take_back(&to, &added);
        assert_eq!(store::list(&to.user_haptics).len(), 1);
        for p in [from, to] {
            let _ = std::fs::remove_dir_all(p.haptics.parent().unwrap());
        }
    }
}
