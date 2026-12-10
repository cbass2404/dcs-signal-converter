//! The curve evaluator against SimAppPro's own curve model.
//!
//! fixtures/curve_vectors.json holds made-up curves and what SimAppPro's
//! native `ContinuousModelOperatoion` answered for each, written by
//! tools/haptics_curve_vectors.js. Every answer it gave must be ours too,
//! except where the evaluator deliberately differs (see src/curve.rs): those
//! cases are named below with the reason, and the samples SimAppPro refused
//! (`null`) are where we hold the end value instead.

use dsc_haptics::{Curve, Points};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    vmin: f64,
    vmax: f64,
    points: Points,
    samples: Vec<(f64, f64, Option<f64>)>,
}

/// Cases where the evaluator differs from SimAppPro on purpose.
const DIFFERS: &[(&str, &str)] = &[
    (
        "one row, four points",
        "fewer than 5 points: ours passes through them",
    ),
    (
        "one row, three points",
        "fewer than 5 points: ours passes through them",
    ),
    ("two rows, unsorted x", "ours sorts the points by x"),
];

#[test]
fn matches_simapppro_on_every_sample() {
    let text = include_str!("fixtures/curve_vectors.json");
    let fixture: Fixture = serde_json::from_str(text).unwrap();
    assert!(fixture.cases.len() >= 12, "the fixture lost cases");
    let mut compared = 0;
    for case in &fixture.cases {
        if DIFFERS.iter().any(|(name, _)| *name == case.name) {
            continue;
        }
        let curve = Curve::new(&case.points, case.vmin, case.vmax)
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
        for &(x, c, want) in &case.samples {
            let got = curve.eval(x, c);
            match want {
                Some(want) => {
                    assert!(
                        (got - want).abs() < 1e-6,
                        "{}: at x={x} c={c} SimAppPro says {want}, we say {got}",
                        case.name
                    );
                    compared += 1;
                }
                // SimAppPro refuses x past the points or c past the rows;
                // ours holds the end value, which must still be in range.
                None => assert!(
                    (case.vmin..=case.vmax).contains(&got),
                    "{}: at x={x} c={c} we say {got}",
                    case.name
                ),
            }
        }
    }
    assert!(compared > 1800, "only {compared} samples compared");
}

#[test]
fn every_difference_names_a_real_case() {
    let fixture: Fixture =
        serde_json::from_str(include_str!("fixtures/curve_vectors.json")).unwrap();
    for (name, why) in DIFFERS {
        assert!(
            fixture.cases.iter().any(|c| c.name == *name),
            "{name} ({why}) is not in the fixture"
        );
    }
}
