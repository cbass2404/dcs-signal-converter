//! Throttle grip haptics.
//!
//! A haptic profile is a file in SimAppPro's format: one entry per effect
//! (gear in transit, touchdown, cannon and so on), each a curve giving motor
//! strength from a flight input, optionally per a second, condition input.
//! This crate reads and changes those files, evaluates their curves, parses the flight
//! data script's lines and plays a profile against them. Driving the motors
//! is the daemon's.
//!
//! See docs/HAPTICS.md.

pub mod curve;
pub mod document;
pub mod line;
pub mod player;
pub mod profile;
pub mod shape;
pub mod store;
pub mod trial;

pub use curve::{Curve, CurveError};
pub use document::{Document, Edit, Settings, Speeds};
pub use line::{Frame, Line, LineError};
pub use player::{motor_byte, Player, Preview, Step, GEAR_BUFFET};
pub use profile::{Effect, Points, Profile, ProfileError, Row};
pub use shape::{Drawn, Shape};
