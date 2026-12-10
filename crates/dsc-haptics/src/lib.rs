//! Throttle grip haptics.
//!
//! A haptic profile is a file in SimAppPro's format: one entry per effect
//! (gear in transit, touchdown, cannon and so on), each a curve giving motor
//! strength from a flight input, optionally per a second, condition input.
//! This crate reads those files, evaluates their curves, parses the flight
//! data script's lines and plays a profile against them. Driving the motors
//! is the daemon's.
//!
//! See docs/HAPTICS.md.

pub mod curve;
pub mod line;
pub mod player;
pub mod profile;

pub use curve::{Curve, CurveError};
pub use line::{Frame, Line, LineError};
pub use player::{motor_byte, Player, Step};
pub use profile::{Effect, Points, Profile, ProfileError, Row};
