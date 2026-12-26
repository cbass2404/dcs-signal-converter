//! A haptic profile file as it is written, for changing and saving.
//!
//! [`Profile`] keeps what the converter plays; this keeps everything else too:
//! keys nobody here knows, the order they came in, and numbers written as
//! text. Only what was changed differs in the file saved.

use std::path::Path;

use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::player::{known, raw_peak, Preview, KNOT, STRENGTH_MAX};
use crate::profile::{Effect, Profile, ProfileError};
use crate::shape::Drawn;

/// The input that is the aircraft's speed.
const SPEED: &str = "Direct_trueAirSpeed";

/// JSON that keeps its keys in the order they were written.
#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    /// Whole numbers without a point, as SimAppPro writes them.
    fn number(n: f64) -> Json {
        if n.fract() == 0.0 && n.abs() < 1e15 {
            Json::Number((n as i64).into())
        } else {
            serde_json::Number::from_f64(n).map_or(Json::Null, Json::Number)
        }
    }

    /// A number, or text holding one.
    fn as_number(&self) -> Option<f64> {
        match self {
            Json::Number(n) => n.as_f64(),
            Json::Text(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// Whether this is an effect nobody drew a curve for, which SimAppPro
    /// writes as `"points": {}`.
    fn undrawn(&self) -> bool {
        let empty = |v: &Json| match v {
            Json::Null => true,
            Json::Map(m) => m.is_empty(),
            _ => false,
        };
        match self {
            Json::Map(m) => m
                .iter()
                .find(|(k, _)| k == "points")
                .is_none_or(|(_, v)| empty(v)),
            _ => false,
        }
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        match self {
            Json::Map(m) => m.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Set `key`, where it is or at the end.
    fn set(&mut self, key: &str, value: Json) {
        if let Some(at) = self.get_mut(key) {
            *at = value;
        } else if let Json::Map(m) = self {
            m.push((key.to_string(), value));
        }
    }

    fn remove(&mut self, key: &str) {
        if let Json::Map(m) = self {
            m.retain(|(k, _)| k != key);
        }
    }

    /// Put every number in a list, or this one, through `f`.
    fn remap(&mut self, f: &impl Fn(f64) -> f64) {
        if let Json::List(list) = self {
            list.iter_mut().for_each(|v| v.remap(f));
        } else if let Some(n) = self.as_number() {
            *self = Json::number(f(n));
        }
    }
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Json::Null => s.serialize_unit(),
            Json::Bool(b) => s.serialize_bool(*b),
            Json::Number(n) => n.serialize(s),
            Json::Text(t) => s.serialize_str(t),
            Json::List(list) => {
                let mut seq = s.serialize_seq(Some(list.len()))?;
                for v in list {
                    seq.serialize_element(v)?;
                }
                seq.end()
            }
            Json::Map(m) => {
                let mut map = s.serialize_map(Some(m.len()))?;
                for (k, v) in m {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Json;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<Json, E> {
                Ok(Json::Null)
            }
            fn visit_bool<E>(self, b: bool) -> Result<Json, E> {
                Ok(Json::Bool(b))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Json, E> {
                Ok(Json::Number(n.into()))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Json, E> {
                Ok(Json::Number(n.into()))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Json, E> {
                Ok(serde_json::Number::from_f64(n).map_or(Json::Null, Json::Number))
            }
            fn visit_str<E>(self, s: &str) -> Result<Json, E> {
                Ok(Json::Text(s.to_string()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Json, A::Error> {
                let mut list = Vec::new();
                while let Some(v) = a.next_element()? {
                    list.push(v);
                }
                Ok(Json::List(list))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Json, A::Error> {
                let mut map = Vec::new();
                while let Some(kv) = a.next_entry()? {
                    map.push(kv);
                }
                Ok(Json::Map(map))
            }
        }
        d.deserialize_any(V)
    }
}

/// The speeds an effect works between, in knots: where it starts to be felt,
/// and where it is at its strongest.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Speeds {
    pub start: f64,
    pub full: f64,
}

/// What of an effect can be adjusted, and where it stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub enable: bool,
    /// The strongest it gets, 0..=100. `None` for one whose curve is flat at
    /// nothing, or will not play: there is nothing to scale.
    pub strength: Option<f64>,
    /// `None` for an effect speed does not make stronger.
    pub speeds: Option<Speeds>,
}

impl Settings {
    pub fn of(key: &str, e: &Effect) -> Settings {
        let raw = raw_peak(key, e).filter(|p| *p > 0.0);
        Settings {
            enable: e.enable,
            strength: raw.map(|p| (p * e.strength).clamp(0.0, STRENGTH_MAX)),
            speeds: speeds(e).map(|s| Speeds {
                start: s.start / KNOT,
                full: s.full / KNOT,
            }),
        }
    }
}

/// Where speed enters an effect: along its curve, or between its rows.
fn speed_along_x(e: &Effect) -> Option<bool> {
    if e.x_axis.as_deref() == Some(SPEED) {
        Some(true)
    } else if e.c_condition.as_deref() == Some(SPEED) {
        Some(false)
    } else {
        None
    }
}

/// The speeds `e` works between, in m/s.
fn speeds(e: &Effect) -> Option<Speeds> {
    let points = e.points.as_ref()?;
    let strongest = |vs: &mut dyn Iterator<Item = f64>| vs.fold(0.0, f64::max);
    let mut levels: Vec<(f64, f64)> = if speed_along_x(e)? {
        let at = |i: usize| strongest(&mut points.cv.iter().filter_map(|r| r.v.get(i).copied()));
        points
            .x
            .iter()
            .enumerate()
            .map(|(i, x)| (*x, at(i)))
            .collect()
    } else {
        let row = |r: &crate::Row| (r.c, strongest(&mut r.v.iter().copied()));
        points.cv.iter().map(row).collect()
    };
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let most = strongest(&mut levels.iter().map(|l| l.1));
    if most <= 0.0 {
        return None;
    }
    // The last speed at which it is still nothing, or the first there is.
    let first = levels.iter().position(|l| l.1 > 0.0)?;
    let start = levels[first.saturating_sub(1)].0;
    let full = levels.iter().find(|l| l.1 >= most * 0.999)?.0;
    (full > start).then_some(Speeds { start, full })
}

/// Changes to one effect, those asked for only.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Edit {
    /// Back to the profile it was made from, before the rest.
    pub reset: bool,
    /// Its curves drawn again, at the strength and speeds they show. A
    /// strength or speeds beside it are changes made after.
    pub drawn: Option<Drawn>,
    pub enable: Option<bool>,
    /// The strongest it should get, 0..=100.
    pub strength: Option<f64>,
    pub speeds: Option<Speeds>,
}

/// A profile file, whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Document(Json);

impl Document {
    pub fn parse(text: &str) -> Result<Document, ProfileError> {
        let json: Json = serde_json::from_str(text)?;
        // Read as the converter will, so anything it would refuse is refused.
        Profile::parse(text)?;
        Ok(Document(json))
    }

    pub fn load(path: &Path) -> Result<Document, ProfileError> {
        Document::parse(&crate::profile::read(path)?)
    }

    /// As the converter plays it.
    pub fn profile(&self) -> Result<Profile, ProfileError> {
        Profile::parse(&serde_json::to_string(&self.0)?)
    }

    /// Text, a number or nothing at the top of the file.
    pub fn header(&self, key: &str) -> Option<String> {
        match &self.0 {
            Json::Map(m) => m.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
                Json::Text(s) => Some(s.clone()),
                Json::Number(n) => Some(n.to_string()),
                _ => None,
            }),
            _ => None,
        }
    }

    /// Put these at the top of the file, replacing any already in it; `None`
    /// takes one out.
    pub fn set_headers(&mut self, headers: &[(&str, Option<&str>)]) {
        for (key, _) in headers {
            self.0.remove(key);
        }
        if let Json::Map(m) = &mut self.0 {
            let new = headers
                .iter()
                .filter_map(|(k, v)| Some((k.to_string(), Json::Text(v.as_ref()?.to_string()))));
            m.splice(0..0, new);
        }
    }

    /// Why this is not a haptic profile in SimAppPro's format, for a file from
    /// elsewhere. Reading one to play it skips what it cannot use; this refuses
    /// it, since a copy would keep the fault for good.
    pub fn check(&self) -> Result<(), String> {
        let Json::Map(entries) = &self.0 else {
            return Err("it is not a list of effects".into());
        };
        let mut effects = entries
            .iter()
            .filter(|(k, _)| k.starts_with("Leaf_") && known(k))
            .peekable();
        if effects.peek().is_none() {
            return Err("it has none of SimAppPro's effects".into());
        }
        let drawn: Vec<&String> = effects
            .filter(|(_, e)| !e.undrawn())
            .map(|(k, _)| k)
            .collect();
        if drawn.is_empty() {
            return Err("none of its effects has a curve".into());
        }
        let profile = self.profile().map_err(|e| e.to_string())?;
        for key in drawn {
            let effect = profile
                .effects
                .get(key)
                .ok_or_else(|| format!("its {key} is not laid out as an effect"))?;
            Preview::new(key, effect, None).map_err(|e| format!("its {key} cannot play: {e}"))?;
        }
        Ok(())
    }

    /// Take from `base` each effect this has not, or has no curve for, so every
    /// one can be edited. Ours come as `base` has them, since SimAppPro knows
    /// none of them. The rest come turned off: they played nothing before.
    pub fn complete(&mut self, base: &Document) {
        let Json::Map(theirs) = &base.0 else { return };
        for (key, effect) in theirs.iter().filter(|(k, _)| k.starts_with("Leaf_")) {
            if self.0.get_mut(key).is_some_and(|e| !e.undrawn()) {
                continue;
            }
            let mut effect = effect.clone();
            if !key.starts_with("Leaf_dsc") {
                effect.set("enable", Json::Bool(false));
            }
            self.0.set(key, effect);
        }
    }

    /// Whether effect `key` is as `other` has it.
    pub fn same_effect(&self, other: &Document, key: &str) -> bool {
        let find = |d: &Document| d.clone().0.get_mut(key).cloned();
        find(self) == find(other)
    }

    /// Make `edit` to effect `key`. `base` is the profile this was made from,
    /// for a reset.
    pub fn apply(&mut self, key: &str, edit: &Edit, base: Option<&Document>) -> Result<(), String> {
        if edit.reset {
            let from = base
                .and_then(|b| b.clone().0.get_mut(key).cloned())
                .ok_or_else(|| format!("there is nothing to reset {key} to"))?;
            self.0.set(key, from);
        }
        if let Some(drawn) = &edit.drawn {
            let profile = self.profile().map_err(|e| e.to_string())?;
            let now = profile.effects.get(key);
            let (now, effect) = now
                .zip(self.0.get_mut(key))
                .ok_or_else(|| format!("the profile has no {key}"))?;
            redraw(effect, key, now, drawn)?;
        }
        let profile = self.profile().map_err(|e| e.to_string())?;
        let now = profile
            .effects
            .get(key)
            .ok_or_else(|| format!("the profile has no {key}"))?;
        let effect = self
            .0
            .get_mut(key)
            .ok_or_else(|| format!("the profile has no {key}"))?;
        if let Some(enable) = edit.enable {
            effect.set("enable", Json::Bool(enable));
        }
        if let Some(strength) = edit.strength {
            if !(0.0..=STRENGTH_MAX).contains(&strength) {
                return Err(format!("a strength is 0 to {STRENGTH_MAX}, not {strength}"));
            }
            let raw = raw_peak(key, now)
                .filter(|p| *p > 0.0)
                .ok_or_else(|| format!("{key} has no strength to change"))?;
            let share = (strength / raw * 1e4).round() / 1e4;
            if share == 1.0 {
                effect.remove("dscStrength");
            } else {
                effect.set("dscStrength", Json::number(share));
            }
        }
        if let Some(to) = edit.speeds {
            respeed(effect, now, to)?;
        }
        Ok(())
    }

    /// The file's text, laid out as the shipped profiles are.
    pub fn text(&self) -> Result<String, ProfileError> {
        let text = serde_json::to_string_pretty(&self.0)? + "\n";
        Ok(text.replace('\n', "\r\n"))
    }

    /// Write the file in one step, so the converter never reads half of it.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = self.text().map_err(|e| e.to_string())?;
        let temp = path.with_extension("json.saving");
        let written = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, path));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written.map_err(|e| format!("writing {}: {e}", path.display()))
    }
}

/// Put the curves drawn in place of `effect`'s own.
fn redraw(effect: &mut Json, key: &str, now: &Effect, drawn: &Drawn) -> Result<(), String> {
    let written = drawn.written(key, now)?;
    let list = |v: &[f64]| Json::List(v.iter().copied().map(Json::number).collect());
    let rows = written.points.cv.iter().map(|r| {
        Json::Map(vec![
            ("c".into(), Json::number(r.c)),
            ("v".into(), list(&r.v)),
        ])
    });
    let points = effect.get_mut("points").ok_or("the effect has no points")?;
    points.set("x", list(&written.points.x));
    points.set("cv", Json::List(rows.collect()));
    effect.set("xMin", Json::number(written.x_range[0]));
    effect.set("xMax", Json::number(written.x_range[1]));
    if let Some([min, max]) = written.at_range {
        effect.set("cMin", Json::number(min));
        effect.set("cMax", Json::number(max));
    }
    // Drawn at the strength it plays, so nothing is left to scale it by, and
    // free of a narrower range the old curve was held to.
    effect.remove("dscStrength");
    if now.v_min != 0.0 {
        effect.set("vMin", Json::number(0.0));
    }
    if now.v_max != STRENGTH_MAX {
        effect.set("vMax", Json::number(STRENGTH_MAX));
    }
    Ok(())
}

/// Stretch or shift every speed in `effect` so it starts and is at its
/// strongest at the speeds asked for, in knots. The curve between keeps its
/// shape, and the range speed is held to moves with it.
fn respeed(effect: &mut Json, now: &Effect, to: Speeds) -> Result<(), String> {
    if !(to.start >= 0.0 && to.full > to.start && to.full.is_finite()) {
        return Err("full strength has to be at a higher speed than the start".into());
    }
    let from = speeds(now).ok_or("this effect does not depend on speed")?;
    let scale = (to.full - to.start) * KNOT / (from.full - from.start);
    let map = |v: f64| {
        let v = to.start * KNOT + (v - from.start) * scale;
        (v.max(0.0) * 1e3).round() / 1e3
    };
    let along_x = speed_along_x(now) == Some(true);
    let (min, max) = if along_x {
        ("xMin", "xMax")
    } else {
        ("cMin", "cMax")
    };
    for key in [min, max] {
        if let Some(v) = effect.get_mut(key) {
            v.remap(&map);
        }
    }
    let points = effect.get_mut("points").ok_or("the effect has no points")?;
    if along_x {
        if let Some(x) = points.get_mut("x") {
            x.remap(&map);
        }
    } else if let Some(Json::List(rows)) = points.get_mut("cv") {
        for c in rows.iter_mut().filter_map(|r| r.get_mut("c")) {
            c.remap(&map);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made up. Gear buffet's shape, a row-by-speed effect, and keys nobody
    /// here knows.
    const FILE: &str = r#"{
  "zebra": {
    "b": 1,
    "a": [
      true,
      null
    ]
  },
  "Leaf_dscGearBuffet": {
    "enable": true,
    "xAxis": "Direct_trueAirSpeed",
    "xMin": 0,
    "xMax": 150,
    "dscTexture": 0.5,
    "points": {
      "x": [
        0,
        "30",
        90,
        150
      ],
      "cv": [
        {
          "c": 0,
          "v": [
            0,
            0,
            1.8638392857142858,
            20
          ]
        },
        {
          "c": 1,
          "v": [
            0,
            0,
            10,
            20
          ]
        }
      ]
    }
  },
  "Leaf_speedbrakes": {
    "enable": false,
    "xAxis": "Direct_speedbrakesValue",
    "cCondition": "Direct_trueAirSpeed",
    "xMin": 0,
    "xMax": 100,
    "cMin": "10",
    "cMax": 300,
    "points": {
      "x": [
        0,
        100
      ],
      "cv": [
        {
          "c": "10",
          "v": [
            0,
            0
          ]
        },
        {
          "c": 300,
          "v": [
            0,
            80
          ]
        }
      ]
    }
  }
}
"#;

    fn settings(d: &Document, key: &str) -> Settings {
        Settings::of(key, &d.profile().unwrap().effects[key])
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn a_file_nobody_changed_is_written_back_as_it_was() {
        let text = Document::parse(FILE).unwrap().text().unwrap();
        assert_eq!(text.replace("\r\n", "\n"), FILE);
        assert!(Document::parse("[1]").is_err());
    }

    #[test]
    fn strength_scales_the_curve_and_goes_back() {
        let key = "Leaf_dscGearBuffet";
        let mut d = Document::parse(FILE).unwrap();
        assert!(close(settings(&d, key).strength.unwrap(), 20.0));
        let set = |d: &mut Document, strength| {
            let edit = Edit {
                strength: Some(strength),
                ..Edit::default()
            };
            d.apply(key, &edit, None)
        };
        set(&mut d, 100.0).unwrap();
        assert!(close(settings(&d, key).strength.unwrap(), 100.0));
        set(&mut d, 0.0).unwrap();
        assert!(close(settings(&d, key).strength.unwrap(), 0.0));
        set(&mut d, 20.0).unwrap();
        assert_eq!(d, Document::parse(FILE).unwrap(), "nothing left behind");
        assert!(set(&mut d, 101.0).is_err());
    }

    #[test]
    fn speeds_move_the_curve_and_the_range_it_is_held_to() {
        let to = |start, full| Edit {
            speeds: Some(Speeds { start, full }),
            ..Edit::default()
        };
        // Speed along the curve.
        let key = "Leaf_dscGearBuffet";
        let mut d = Document::parse(FILE).unwrap();
        let was = settings(&d, key).speeds.unwrap();
        assert!(
            close(was.start, 58.32) && close(was.full, 291.58),
            "{was:?}"
        );
        d.apply(key, &to(40.0, 100.0), None).unwrap();
        let now = settings(&d, key).speeds.unwrap();
        assert!(close(now.start, 40.0) && close(now.full, 100.0), "{now:?}");
        let e = &d.profile().unwrap().effects[key];
        assert!(close(e.x_max, 100.0 * KNOT), "held to the new range");
        assert_eq!(e.texture, 0.5);

        // Speed between the rows.
        let key = "Leaf_speedbrakes";
        d.apply(key, &to(0.0, 120.0), None).unwrap();
        let now = settings(&d, key).speeds.unwrap();
        assert!(close(now.start, 0.0) && close(now.full, 120.0), "{now:?}");
        let e = &d.profile().unwrap().effects[key];
        assert!(close(e.c_min, 0.0) && close(e.c_max, 120.0 * KNOT));

        assert!(d.apply(key, &to(90.0, 90.0), None).is_err());
        assert!(d.apply(key, &to(-1.0, 90.0), None).is_err());
    }

    fn shape(d: &Document, key: &str) -> crate::Shape {
        crate::Shape::of(key, &d.profile().unwrap().effects[key]).unwrap()
    }

    #[test]
    fn a_curve_is_drawn_as_it_plays_and_plays_as_it_is_drawn() {
        // One line though the file has two rows alike, in knots.
        let key = "Leaf_dscGearBuffet";
        let mut d = Document::parse(FILE).unwrap();
        let stronger = Edit {
            strength: Some(40.0),
            ..Edit::default()
        };
        d.apply(key, &stronger, None).unwrap();
        let s = shape(&d, key);
        assert_eq!((s.x_axis.unit, s.at_axis), ("kt", None));
        assert!(s.smooth.is_empty());
        assert_eq!(s.drawn.lines.len(), 1);
        assert!(close(s.drawn.x[3], 291.58) && close(s.drawn.lines[0].v[3], 40.0));

        let mut drawn = s.drawn.clone();
        drawn.x.insert(3, 200.0);
        drawn.lines[0].v.insert(3, 90.0);
        let edit = Edit {
            drawn: Some(drawn),
            ..Edit::default()
        };
        d.apply(key, &edit, None).unwrap();
        assert!(close(settings(&d, key).strength.unwrap(), 90.0));
        let now = shape(&d, key).drawn;
        assert!(close(now.x[3], 200.0) && close(now.lines[0].v[4], 40.0));
        let e = &d.profile().unwrap().effects[key];
        assert_eq!(
            (e.strength, e.texture, e.points.as_ref().unwrap().cv.len()),
            (1.0, 0.5, 2)
        );

        // Each speed its own line; a strength after it scales what was drawn.
        let key = "Leaf_speedbrakes";
        let mut drawn = shape(&d, key).drawn;
        assert_eq!(drawn.lines.len(), 2);
        drawn.lines[1].v[1] = 50.0;
        let edit = Edit {
            drawn: Some(drawn),
            strength: Some(25.0),
            ..Edit::default()
        };
        d.apply(key, &edit, None).unwrap();
        assert!(close(shape(&d, key).drawn.lines[1].v[1], 25.0));
    }

    #[test]
    fn a_smoothed_curve_turns_straight_through_what_it_played() {
        let mut d = Document::parse(
            r#"{"Leaf_gearTouchGorund": {"enable": true, "xMin": 0, "xMax": 2, "vMax": 90,
                "points": {"x": [0, 0.5, 1, 1.5, 2, 1.75, 1.25],
                "cv": [{"c": 0, "v": [100, 20, 60, 10, 0, 30, 5]}]}}}"#,
        )
        .unwrap();
        let key = "Leaf_gearTouchGorund";
        let was = shape(&d, key);
        assert_eq!((was.x_axis.unit, was.smooth.len()), ("s", 101));
        let mut drawn = was.drawn.clone();
        drawn.lines[0].v[0] = 100.0;
        let edit = Edit {
            drawn: Some(drawn),
            ..Edit::default()
        };
        d.apply(key, &edit, None).unwrap();
        let now = shape(&d, key);
        assert!(now.smooth.is_empty(), "straight from here on");
        assert!(
            close(now.drawn.lines[0].v[0], 100.0),
            "goes through its points"
        );
        for i in 1..now.drawn.x.len() {
            assert!(
                close(now.drawn.lines[0].v[i], was.drawn.lines[0].v[i]),
                "{i}"
            );
        }
    }

    #[test]
    fn a_curve_that_makes_no_sense_is_refused() {
        let key = "Leaf_dscGearBuffet";
        let d = Document::parse(FILE).unwrap();
        let good = shape(&d, key).drawn;
        let refused = |change: &dyn Fn(&mut Drawn)| {
            let mut drawn = good.clone();
            change(&mut drawn);
            let edit = Edit {
                drawn: Some(drawn),
                ..Edit::default()
            };
            d.clone().apply(key, &edit, None).is_err()
        };
        assert!(!refused(&|_| {}));
        assert!(refused(&|d| d.x[1] = d.x[2]));
        assert!(refused(&|d| d.x[1] = f64::NAN));
        assert!(refused(&|d| d.lines[0].v[0] = 101.0));
        assert!(refused(&|d| d.lines[0].v.truncate(1)));
        assert!(refused(&|d| d.lines.clear()));
    }

    #[test]
    fn a_file_is_checked_against_the_format() {
        let why = |text: &str| Document::parse(text).unwrap().check().unwrap_err();
        Document::parse(FILE).unwrap().check().unwrap();
        assert!(why("{}").contains("none of SimAppPro's"));
        assert!(why(r#"{"name": "UH-1H", "bindings": []}"#).contains("none of"));
        assert!(why(r#"{"Leaf_speedbrakes": 3}"#).contains("not laid out"));
        assert!(why(r#"{"Leaf_speedbrakes": {"points": {}}}"#).contains("has a curve"));
        let row = r#"{"Leaf_speedbrakes": {"points": {"x": [], "cv": []}}}"#;
        assert!(why(row).contains("cannot play"));
        assert!(Document::parse("[1]").is_err() && Document::parse("GIF89a").is_err());

        // An effect from a newer SimAppPro is no fault.
        let mut d = Document::parse(FILE).unwrap();
        d.0.set("Leaf_new", Json::Bool(true));
        d.check().unwrap();
        // Nor is one with no curve drawn, beside others that have.
        let bare = r#"{"enable": true, "points": {}}"#;
        d.0.set("Leaf_speedbrakes", serde_json::from_str(bare).unwrap());
        d.check().unwrap();
        d.complete(&Document::parse(FILE).unwrap());
        let e = &d.profile().unwrap().effects["Leaf_speedbrakes"];
        assert!(
            !e.enable && e.points.is_some(),
            "a curve to edit, and still silent"
        );
    }

    #[test]
    fn a_profile_from_elsewhere_gains_our_effects_and_keeps_its_own() {
        let text = r#"{"Leaf_new": {"odd": 1}, "Leaf_speedbrakes": {"enable": true,
            "xAxis": "Direct_speedbrakesValue", "xMax": 1, "points": {"x": [0, 1],
            "cv": [{"c": 0, "v": [0, 9]}]}}}"#;
        let base = Document::parse(FILE).unwrap();
        let mut d = Document::parse(text).unwrap();
        d.complete(&base);
        assert!(d.same_effect(&base, "Leaf_dscGearBuffet"));
        assert!(!d.same_effect(&base, "Leaf_speedbrakes"));
        assert!(d.text().unwrap().contains("Leaf_new"));

        // One of ours already there is somebody's own tuning.
        let edit = Edit {
            strength: Some(40.0),
            ..Edit::default()
        };
        d.apply("Leaf_dscGearBuffet", &edit, None).unwrap();
        let tuned = d.clone();
        d.complete(&base);
        assert!(d.same_effect(&tuned, "Leaf_dscGearBuffet"));
    }

    #[test]
    fn a_reset_takes_the_effect_from_the_base_and_leaves_the_rest() {
        let base = Document::parse(FILE).unwrap();
        let mut d = base.clone();
        let off = Edit {
            enable: Some(false),
            strength: Some(50.0),
            ..Edit::default()
        };
        let on = Edit {
            enable: Some(true),
            ..Edit::default()
        };
        d.apply("Leaf_dscGearBuffet", &off, None).unwrap();
        d.apply("Leaf_speedbrakes", &on, None).unwrap();
        let reset = Edit {
            reset: true,
            ..Edit::default()
        };
        assert!(d.apply("Leaf_dscGearBuffet", &reset, None).is_err());
        d.apply("Leaf_dscGearBuffet", &reset, Some(&base)).unwrap();
        assert!(d.same_effect(&base, "Leaf_dscGearBuffet"));
        assert!(!d.same_effect(&base, "Leaf_speedbrakes"));
    }
}
