//! Throttle grip haptics.
//!
//! A haptic profile is a file in SimAppPro's format: one entry per effect
//! (gear in transit, touchdown, cannon and so on), each a curve giving motor
//! strength from a flight input, optionally per a second, condition input.
//! This crate reads those files and evaluates their curves. What each effect
//! listens to, when it fires and how the motors are driven come on top.
//!
//! See docs/HAPTICS.md.

pub mod curve;
pub mod profile;

pub use curve::{Curve, CurveError};
pub use profile::{Effect, Points, Profile, ProfileError, Row};
