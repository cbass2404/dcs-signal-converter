//! A haptic profile file, in SimAppPro's format.
//!
//! One JSON object, keyed by effect (`Leaf_gearInFlight`, `Leaf_fireCannonShells`
//! and so on). SimAppPro writes numbers both as numbers and as strings, `"0"`
//! and even `"00"` beside `0`, so every number here takes either.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Deserializer};

/// Every effect in one profile file, by its key in the file.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub effects: BTreeMap<String, Effect>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("reading {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("{0}")]
    Parse(#[from] serde_json::Error),
}

impl Profile {
    pub fn parse(text: &str) -> Result<Self, ProfileError> {
        // A key that is not an effect (none are known, but a newer SimAppPro
        // may add one) is skipped rather than failing the whole file.
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(text)?;
        let effects = raw
            .into_iter()
            .filter_map(|(k, v)| Some((k, serde_json::from_value::<Effect>(v).ok()?)))
            .collect();
        Ok(Profile { effects })
    }

    pub fn load(path: &Path) -> Result<Self, ProfileError> {
        Self::parse(&read(path)?)
    }
}

pub(crate) fn read(path: &Path) -> Result<String, ProfileError> {
    std::fs::read_to_string(path).map_err(|source| ProfileError::Read {
        path: path.display().to_string(),
        source,
    })
}

/// One effect: whether it is on, which inputs it reads, the ranges they are
/// held to, and its curve.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    #[serde(default)]
    pub enable: bool,
    /// The input along the curve, `Direct_<name>` or `Indirect_<name>`. Absent
    /// for a triggered effect, whose `x` is seconds since it fired.
    #[serde(default)]
    pub x_axis: Option<String>,
    /// The condition input that picks between rows, in the same form.
    #[serde(default)]
    pub c_condition: Option<String>,
    #[serde(default, deserialize_with = "num")]
    pub x_min: f64,
    #[serde(default, deserialize_with = "num")]
    pub x_max: f64,
    #[serde(default, deserialize_with = "num")]
    pub v_min: f64,
    #[serde(default = "hundred", deserialize_with = "num")]
    pub v_max: f64,
    #[serde(default, deserialize_with = "num")]
    pub c_min: f64,
    #[serde(default, deserialize_with = "num")]
    pub c_max: f64,
    #[serde(default)]
    pub points: Option<Points>,
    /// Ours, not SimAppPro's: how much of its strength the effect may lose
    /// at random, 0 (steady) to 1, so it reads as buffet. SimAppPro ignores
    /// it.
    #[serde(default, rename = "dscTexture", deserialize_with = "num")]
    pub texture: f64,
    /// Ours too: what the whole curve is multiplied by, 1 as drawn. Kept apart
    /// from the points so turning an effect up and down again loses nothing.
    #[serde(default = "one", rename = "dscStrength", deserialize_with = "num")]
    pub strength: f64,
}

fn one() -> f64 {
    1.0
}

fn hundred() -> f64 {
    100.0
}

/// A curve's points: `x`, and one row of strengths per condition value.
#[derive(Debug, Clone, Deserialize)]
pub struct Points {
    #[serde(deserialize_with = "nums")]
    pub x: Vec<f64>,
    pub cv: Vec<Row>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Row {
    #[serde(deserialize_with = "num")]
    pub c: f64,
    #[serde(deserialize_with = "nums")]
    pub v: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Num {
    Number(f64),
    Text(String),
}

impl Num {
    fn value<E: serde::de::Error>(self) -> Result<f64, E> {
        match self {
            Num::Number(n) => Ok(n),
            Num::Text(s) => s
                .trim()
                .parse()
                .map_err(|_| E::custom(format!("{s:?} is not a number"))),
        }
    }
}

fn num<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Num::deserialize(d)?.value()
}

fn nums<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
    Vec::<Num>::deserialize(d)?
        .into_iter()
        .map(Num::value)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_may_be_strings() {
        let p = Profile::parse(
            r#"{"Leaf_gearInFlight": {"enable": true, "xAxis": "Direct_gearValue",
                "cCondition": "Direct_trueAirSpeed", "xMin": 0, "xMax": "100",
                "cMin": 5, "cMax": 70,
                "points": {"x": [0, "50", 100], "cv": [{"c": "5", "v": ["00", 1, "2"]}]}}}"#,
        )
        .unwrap();
        let e = &p.effects["Leaf_gearInFlight"];
        assert!(e.enable);
        assert_eq!(e.x_axis.as_deref(), Some("Direct_gearValue"));
        assert_eq!(e.x_max, 100.0);
        assert_eq!(e.v_max, 100.0, "vMax defaults to 100");
        let pts = e.points.as_ref().unwrap();
        assert_eq!(pts.x, [0.0, 50.0, 100.0]);
        assert_eq!(pts.cv[0].c, 5.0);
        assert_eq!(pts.cv[0].v, [0.0, 1.0, 2.0]);
    }

    #[test]
    fn a_key_that_is_not_an_effect_is_skipped() {
        let p = Profile::parse(r#"{"version": 3, "Leaf_speedbrakes": {"enable": false}}"#).unwrap();
        assert_eq!(p.effects.len(), 1);
        assert!(p.effects["Leaf_speedbrakes"].points.is_none());
    }
}
