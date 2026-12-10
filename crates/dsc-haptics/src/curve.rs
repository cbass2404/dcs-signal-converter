//! A haptic effect's curve: motor strength from an input `x`, and, where the
//! effect has more than one row, a condition `c` that picks between them.
//!
//! This is SimAppPro's own curve model, worked out by sampling it (see
//! docs/HAPTICS.md, "Curve model") and checked against those samples in
//! tests/curve_vectors.rs:
//!
//! - **One row:** the least-squares polynomial of degree 4 through the
//!   points, clamped to `v_min..v_max`.
//! - **Several rows:** straight lines between the points along `x`, then
//!   between the two rows either side along `c`.
//!
//! Where SimAppPro's answer is an error or depends on the order the points
//! happen to be written in, this does the sane thing instead, and says so:
//!
//! - `x` past a multi-row curve's points, or `c` past its rows, holds the
//!   end value. SimAppPro errors, and its loop then sends 0.
//! - A multi-row curve's points are sorted by `x` first.
//! - A row of fewer than 5 points is fitted with the polynomial of one degree
//!   less than it has points, which passes through all of them. SimAppPro's
//!   own profiles never have fewer than 10.

use crate::profile::Points;

/// The degree SimAppPro fits a one-row curve with (`degreeOfcurve: 4`).
const DEGREE: usize = 4;

#[derive(Debug, Clone)]
pub struct Curve {
    shape: Shape,
    v_min: f64,
    v_max: f64,
}

#[derive(Debug, Clone)]
enum Shape {
    /// Coefficients, lowest power first, in `t = (x - mid) / half`: the same
    /// polynomial as in `x`, fitted where the sums stay well scaled.
    Polynomial {
        coefficients: Vec<f64>,
        mid: f64,
        half: f64,
    },
    /// Rows sorted by `c`, each its points sorted by `x`.
    Table(Vec<(f64, Vec<(f64, f64)>)>),
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CurveError {
    #[error("the curve has no points")]
    NoPoints,
    #[error("the curve has no rows")]
    NoRows,
    #[error("a row has {values} values for {points} points")]
    RowLength { values: usize, points: usize },
    #[error("the curve holds a number that is not finite")]
    NotFinite,
    #[error("the curve's points cannot be fitted")]
    Singular,
}

impl Curve {
    pub fn new(points: &Points, v_min: f64, v_max: f64) -> Result<Self, CurveError> {
        if points.x.is_empty() {
            return Err(CurveError::NoPoints);
        }
        if points.cv.is_empty() {
            return Err(CurveError::NoRows);
        }
        for row in &points.cv {
            if row.v.len() != points.x.len() {
                return Err(CurveError::RowLength {
                    values: row.v.len(),
                    points: points.x.len(),
                });
            }
        }
        let numbers = points
            .x
            .iter()
            .chain(
                points
                    .cv
                    .iter()
                    .flat_map(|r| std::iter::once(&r.c).chain(&r.v)),
            )
            .chain([&v_min, &v_max]);
        if numbers.into_iter().any(|n| !n.is_finite()) {
            return Err(CurveError::NotFinite);
        }

        let shape = if let [row] = points.cv.as_slice() {
            polynomial(&points.x, &row.v)?
        } else {
            let mut rows: Vec<(f64, Vec<(f64, f64)>)> = points
                .cv
                .iter()
                .map(|r| {
                    let mut pts: Vec<(f64, f64)> =
                        points.x.iter().copied().zip(r.v.iter().copied()).collect();
                    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                    (r.c, pts)
                })
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            Shape::Table(rows)
        };
        Ok(Curve {
            shape,
            v_min,
            v_max,
        })
    }

    /// Motor strength at `x`, under condition `c`, in `v_min..=v_max`. A
    /// one-row curve ignores `c`.
    pub fn eval(&self, x: f64, c: f64) -> f64 {
        let v = match &self.shape {
            Shape::Polynomial {
                coefficients,
                mid,
                half,
            } => {
                let t = (x - mid) / half;
                coefficients.iter().rev().fold(0.0, |acc, k| acc * t + k)
            }
            Shape::Table(rows) => across(rows, c, |pts| along(pts, x)),
        };
        v.clamp(self.v_min, self.v_max)
    }
}

/// The least-squares polynomial through the points: degree 4, or one less
/// than the number of distinct `x` where that is fewer.
fn polynomial(xs: &[f64], vs: &[f64]) -> Result<Shape, CurveError> {
    let (lo, hi) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
    let mid = (lo + hi) / 2.0;
    let half = if hi > lo { (hi - lo) / 2.0 } else { 1.0 };
    let mut distinct: Vec<f64> = xs.to_vec();
    distinct.sort_by(f64::total_cmp);
    distinct.dedup();
    let degree = DEGREE.min(distinct.len() - 1);
    let n = degree + 1;

    // Normal equations: (V^T V) a = V^T v, V[r][k] = t_r^k.
    let mut m = vec![vec![0.0; n + 1]; n];
    for (&x, &v) in xs.iter().zip(vs) {
        let t = (x - mid) / half;
        let powers: Vec<f64> = (0..n).map(|k| t.powi(k as i32)).collect();
        for i in 0..n {
            for j in 0..n {
                m[i][j] += powers[i] * powers[j];
            }
            m[i][n] += powers[i] * v;
        }
    }
    let coefficients = solve(m).ok_or(CurveError::Singular)?;
    Ok(Shape::Polynomial {
        coefficients,
        mid,
        half,
    })
}

/// Gaussian elimination with partial pivoting on an augmented matrix.
fn solve(mut m: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = m.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        let pivot_row = m[col].clone();
        for (r, row) in m.iter_mut().enumerate() {
            if r != col {
                let f = row[col] / pivot_row[col];
                for (a, p) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                    *a -= f * p;
                }
            }
        }
    }
    Some((0..n).map(|i| m[i][n] / m[i][i]).collect())
}

/// Along one row's points, sorted by `x`: straight lines between them, the
/// end value past either end.
fn along(pts: &[(f64, f64)], x: f64) -> f64 {
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    if x <= first.0 {
        return first.1;
    }
    if x >= last.0 {
        return last.1;
    }
    let i = pts.partition_point(|p| p.0 <= x);
    let ((x0, v0), (x1, v1)) = (pts[i - 1], pts[i]);
    if x1 == x0 {
        v0
    } else {
        v0 + (v1 - v0) * (x - x0) / (x1 - x0)
    }
}

/// Between the rows either side of `c`, sorted by `c`; the end row past
/// either end.
fn across<F: Fn(&[(f64, f64)]) -> f64>(rows: &[(f64, Vec<(f64, f64)>)], c: f64, at: F) -> f64 {
    let (first, last) = (&rows[0], &rows[rows.len() - 1]);
    if c <= first.0 {
        return at(&first.1);
    }
    if c >= last.0 {
        return at(&last.1);
    }
    let i = rows.partition_point(|r| r.0 <= c);
    let ((c0, p0), (c1, p1)) = (&rows[i - 1], &rows[i]);
    let (v0, v1) = (at(p0), at(p1));
    if c1 == c0 {
        v0
    } else {
        v0 + (v1 - v0) * (c - c0) / (c1 - c0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Row;

    fn points(x: &[f64], rows: &[(f64, &[f64])]) -> Points {
        Points {
            x: x.to_vec(),
            cv: rows
                .iter()
                .map(|(c, v)| Row {
                    c: *c,
                    v: v.to_vec(),
                })
                .collect(),
        }
    }

    #[test]
    fn few_points_pass_through_every_one() {
        let p = points(&[0.0, 3.0, 6.0, 10.0], &[(0.0, &[0.0, 40.0, 70.0, 100.0])]);
        let curve = Curve::new(&p, 0.0, 100.0).unwrap();
        for (x, v) in [(0.0, 0.0), (3.0, 40.0), (6.0, 70.0), (10.0, 100.0)] {
            assert!((curve.eval(x, 0.0) - v).abs() < 1e-9, "at {x}");
        }
        let line = points(&[0.0, 5.0, 10.0], &[(0.0, &[0.0, 50.0, 100.0])]);
        let curve = Curve::new(&line, 0.0, 100.0).unwrap();
        assert!(
            (curve.eval(2.5, 0.0) - 25.0).abs() < 1e-9,
            "three points on a line stay a line"
        );
    }

    #[test]
    fn a_table_sorts_its_points_and_holds_its_ends() {
        let p = points(
            &[0.0, 30.0, 10.0, 20.0],
            &[
                (10.0, &[100.0, 70.0, 90.0, 80.0]),
                (0.0, &[0.0, 30.0, 10.0, 20.0]),
            ],
        );
        let curve = Curve::new(&p, 0.0, 100.0).unwrap();
        assert_eq!(curve.eval(15.0, 0.0), 15.0, "sorted by x");
        assert_eq!(curve.eval(15.0, 5.0), 50.0, "halfway between rows");
        assert_eq!(curve.eval(-5.0, 0.0), 0.0, "before the first point");
        assert_eq!(curve.eval(99.0, 0.0), 30.0, "past the last point");
        assert_eq!(curve.eval(15.0, 50.0), 85.0, "past the last row");
    }

    #[test]
    fn a_bad_curve_is_refused() {
        let empty = points(&[], &[(0.0, &[])]);
        assert_eq!(
            Curve::new(&empty, 0.0, 100.0).unwrap_err(),
            CurveError::NoPoints
        );
        let short = points(&[0.0, 1.0], &[(0.0, &[0.0])]);
        assert!(matches!(
            Curve::new(&short, 0.0, 100.0),
            Err(CurveError::RowLength { .. })
        ));
        let nan = points(&[0.0, f64::NAN], &[(0.0, &[0.0, 1.0])]);
        assert_eq!(
            Curve::new(&nan, 0.0, 100.0).unwrap_err(),
            CurveError::NotFinite
        );
    }
}
