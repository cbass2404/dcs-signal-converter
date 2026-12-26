//! An effect's curve as a person reads it: knots and percent rather than the
//! units DCS gives, at the strength it plays, one line per condition. What the
//! editor's graph draws, and hands back redrawn. See docs/HAPTICS.md,
//! "Editing".

use serde::{Deserialize, Serialize};

use crate::curve::Curve;
use crate::player::{axes, STRENGTH_MAX};
use crate::profile::{Effect, Points, Row};

/// What an axis measures, and how many of its units one of DCS's is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Axis {
    pub label: &'static str,
    pub unit: &'static str,
    #[serde(skip)]
    pub scale: f64,
}

/// One line on the graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// The condition it is for, on the rows' axis.
    pub at: f64,
    /// Its strength at each of the shape's `x`, 0..=100.
    pub v: Vec<f64>,
}

/// The points of an effect's curves, redrawn or as they are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    /// Shared by every line, in order.
    pub x: Vec<f64>,
    /// What the input is held to. For an effect that fires, how long it plays.
    pub x_range: [f64; 2],
    pub lines: Vec<Line>,
    pub at_range: [f64; 2],
}

/// An effect's curves, for the graph.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shape {
    pub x_axis: Axis,
    /// What picks between the lines. `None` where there is one line whatever
    /// happens.
    pub at_axis: Option<Axis>,
    #[serde(flatten)]
    pub drawn: Drawn,
    /// What is really played between the points of a lone smoothed curve.
    /// Empty where it is straight lines between them.
    pub smooth: Vec<[f64; 2]>,
}

/// Points a curve may have: enough to draw anything, few enough to handle.
const MOST_POINTS: usize = 64;

impl Shape {
    /// `None` for an effect that will not play.
    pub fn of(key: &str, e: &Effect) -> Option<Shape> {
        let (x_axis, at_axis) = axes(key, e)?;
        let points = e.points.as_ref()?;
        let curve = Curve::new(points, e.v_min, e.v_max).ok()?;
        let played = |x: f64, c: f64| (curve.eval(x, c) * e.strength).clamp(0.0, STRENGTH_MAX);

        let mut x = points.x.clone();
        x.sort_by(f64::total_cmp);
        x.dedup();
        let mut rows: Vec<f64> = points.cv.iter().map(|r| r.c).collect();
        rows.sort_by(f64::total_cmp);
        rows.dedup();
        if at_axis.is_none() {
            // Without a condition the first row is the one that plays.
            rows.truncate(1);
        }
        let at_scale = at_axis.map_or(1.0, |a| a.scale);
        let lines = rows
            .iter()
            .map(|c| Line {
                at: c * at_scale,
                v: x.iter().map(|x| played(*x, *c)).collect(),
            })
            .collect();
        let smooth = if points.cv.len() == 1 {
            let (first, last) = (x[0], x[x.len() - 1]);
            (0..=100)
                .map(|i| first + (last - first) * f64::from(i) / 100.0)
                .map(|x| [x * x_axis.scale, played(x, 0.0)])
                .collect()
        } else {
            Vec::new()
        };
        Some(Shape {
            x_axis,
            at_axis,
            drawn: Drawn {
                x: x.iter().map(|x| x * x_axis.scale).collect(),
                x_range: [e.x_min * x_axis.scale, e.x_max * x_axis.scale],
                lines,
                at_range: [e.c_min * at_scale, e.c_max * at_scale],
            },
            smooth,
        })
    }
}

/// What a redrawn curve writes: the points and the ranges, in DCS's units.
pub(crate) struct Written {
    pub points: Points,
    pub x_range: [f64; 2],
    /// `None` leaves the condition's range alone: nothing reads it.
    pub at_range: Option<[f64; 2]>,
}

impl Drawn {
    pub(crate) fn written(&self, key: &str, e: &Effect) -> Result<Written, String> {
        let (x_axis, at_axis) = axes(key, e).ok_or("this effect cannot be drawn")?;
        if !(2..=MOST_POINTS).contains(&self.x.len()) {
            return Err(format!("a curve has 2 to {MOST_POINTS} points"));
        }
        if self.lines.is_empty() || self.lines.iter().any(|l| l.v.len() != self.x.len()) {
            return Err("a curve needs a strength at every point".into());
        }
        // Millionths: finer than any input, without the tails that turning
        // knots into metres a second and back leaves.
        let back = |v: f64, scale: f64| (v / scale * 1e6).round() / 1e6;
        let x: Vec<f64> = self.x.iter().map(|x| back(*x, x_axis.scale)).collect();
        let at_scale = at_axis.map_or(1.0, |a| a.scale);
        let at: Vec<f64> = self.lines.iter().map(|l| back(l.at, at_scale)).collect();
        let rises = |v: &[f64]| v.windows(2).all(|w| w[1] > w[0]);
        let in_order = |r: &[f64; 2]| r[1] >= r[0];
        if !rises(&x) || !rises(&at) || !in_order(&self.x_range) || !in_order(&self.at_range) {
            return Err("a curve's points go from left to right".into());
        }
        let strengths = self.lines.iter().flat_map(|l| &l.v);
        if !strengths
            .into_iter()
            .all(|v| (0.0..=STRENGTH_MAX).contains(v))
        {
            return Err(format!("a strength is 0 to {STRENGTH_MAX}"));
        }
        let mut cv: Vec<Row> = self
            .lines
            .iter()
            .zip(&at)
            .map(|(l, c)| Row {
                c: *c,
                v: l.v.iter().map(|v| (v * 1e3).round() / 1e3).collect(),
            })
            .collect();
        // One row is fitted with a smooth curve that misses its points. Two
        // alike play as they are drawn.
        if let [only] = cv.as_slice() {
            let twin = Row {
                c: only.c + 1.0,
                v: only.v.clone(),
            };
            cv.push(twin);
        }
        Ok(Written {
            points: Points { x, cv },
            x_range: self.x_range.map(|v| back(v, x_axis.scale)),
            at_range: at_axis.map(|a| self.at_range.map(|v| back(v, a.scale))),
        })
    }
}
