//! A profile played against the flight data: what each effect reads, when it
//! plays, and how strong the motor is from one line to the next.
//!
//! The table in docs/HAPTICS.md, "Effects", is the specification, taken from
//! SimAppPro's `VibrationEffect_V1.5.js`. In short:
//!
//! - A **continuous** effect reads an `x` input, and some a condition `c`,
//!   while its condition holds, and gives 0 when it does not.
//! - A **triggered** effect fires on an event (touchdown, a cannon round, a
//!   store released) and plays its curve from `x_min` to `x_max`, one second
//!   of sim time per unit, restarting if it fires again. SimAppPro holds the
//!   curve's first value instead (a bug, not copied).
//! - The motor gets the strongest effect, every line.
//!
//! A field the line leaves out makes the effects that read it give 0 and the
//! triggers that watch it never fire.
//!
//! Two effects are the converter's own, named `Leaf_dsc...` so they never
//! meet one of SimAppPro's: gear buffet (gear down and off the ground) and
//! turbulence (vertical G changing). Any effect may also carry `dscTexture`,
//! which varies its strength at random so it reads as buffet rather than a
//! steady hum. See docs/HAPTICS.md, "Our own effects".

use crate::curve::Curve;
use crate::line::Frame;
use crate::profile::{Effect, Profile};

/// Every enabled effect of one profile, and what it needs to remember from
/// the last line.
#[derive(Debug, Clone)]
pub struct Player {
    effects: Vec<Live>,
    last: Option<Frame>,
    /// Degrees per second, kept while AoA does not move, as SimAppPro does.
    aoa_rate: Option<f64>,
    /// Vertical G as the airframe is flying it, level and trend (g, g/s):
    /// what the pilot is pulling, as against what the air is doing.
    ay_trend: Option<(f64, f64)>,
    /// How far vertical G strays from its mean, smoothed over
    /// [`TURBULENCE_SMOOTH`], in g.
    turbulence: Option<f64>,
    /// For texture. Fixed seed: the same flight feels the same.
    rng: u64,
}

/// How quickly the level of vertical G follows it, seconds. With the trend
/// below it predicts a pull or a steady turn, so neither is felt; chop,
/// many times a second, cannot be predicted, and is.
const TURBULENCE_LEVEL: f64 = 0.15;

/// How quickly the trend of vertical G follows it, seconds.
const TURBULENCE_TREND: f64 = 0.4;

/// How long the strays are averaged over, so the rumble rises and falls
/// rather than jumping on each line.
const TURBULENCE_SMOOTH: f64 = 0.2;

/// How often a textured effect draws a new strength, in seconds of sim
/// time: about 16 a second, buffet rather than a hum, and few enough writes
/// that the throttle is not kept busy.
const TEXTURE_EVERY: f64 = 0.06;

/// What one line came to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    /// The strongest effect, 0..=100.
    pub strength: f64,
    /// The effects that fired on this line, by their key in the profile.
    pub fired: Vec<String>,
    /// The effect giving `strength`, if any gives more than 0.
    pub strongest: Option<String>,
}

#[derive(Debug, Clone)]
struct Live {
    key: String,
    kind: Kind,
    curve: Curve,
    x_min: f64,
    x_max: f64,
    c_min: f64,
    c_max: f64,
    /// Sim time a triggered effect last fired, while it is still playing.
    since: Option<f64>,
    /// How much of its strength texture may take away, 0..=1.
    texture: f64,
    /// The share of its strength it has now, and when that is drawn again.
    factor: f64,
    next_draw: f64,
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Continuous {
        when: When,
        x: Input,
        c: Option<Input>,
    },
    Triggered(Trigger),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Always,
    GearDown,
    /// Gear down and every strut DCS gives at 0: in the air.
    GearDownAirborne,
    Payload,
    NoPayload,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Trigger {
    Touchdown,
    Cannon,
    Stores,
}

/// An input an effect's `x` or `c` names, as SimAppPro scales it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Input {
    Gear,
    Speedbrakes,
    Elevator,
    Elevon,
    Rudder,
    Tas,
    Aoa,
    AoaRate,
    Vy,
    Ax,
    Ay,
    Az,
    /// Ours: how far vertical G strays from its mean, g.
    Turbulence,
}

impl Input {
    fn named(name: &str) -> Option<Input> {
        Some(match name {
            "Direct_gearValue" => Input::Gear,
            "Direct_speedbrakesValue" => Input::Speedbrakes,
            "Indirect_elevatorSurface" => Input::Elevator,
            "Indirect_elevonSurface" => Input::Elevon,
            "Indirect_rudderSurface" => Input::Rudder,
            "Direct_trueAirSpeed" => Input::Tas,
            "Direct_angleOfAttack" => Input::Aoa,
            "Indirect_rateOfAngleOfAttack" => Input::AoaRate,
            "Direct_verticalVelocity" => Input::Vy,
            "Direct_accelerationX" => Input::Ax,
            "Direct_accelerationY" => Input::Ay,
            "Direct_accelerationZ" => Input::Az,
            "Indirect_dscTurbulence" => Input::Turbulence,
            _ => return None,
        })
    }

    /// Its value on this line. SimAppPro's `scale: 100` inputs are 0..1 or
    /// -1..1 from DCS and 0..100 or -100..100 on the curve.
    fn read(self, f: &Frame, aoa_rate: Option<f64>, turbulence: Option<f64>) -> Option<f64> {
        let hundred = |v: Option<f64>| v.map(|v| v * 100.0);
        match self {
            Input::Gear => hundred(f.gear),
            Input::Speedbrakes => hundred(f.sb),
            Input::Elevator => hundred(f.elev),
            Input::Elevon => hundred(f.elevon),
            Input::Rudder => hundred(f.rudder),
            Input::Tas => f.tas,
            Input::Aoa => f.aoa,
            Input::AoaRate => aoa_rate,
            Input::Vy => f.vy,
            Input::Ax => f.ax,
            Input::Ay => f.ay,
            Input::Az => f.az,
            Input::Turbulence => turbulence,
        }
    }
}

/// What a profile key is, from SimAppPro's `treeLeaf`: when it plays, or
/// what fires it.
fn leaf(name: &str) -> Option<Result<When, Trigger>> {
    Some(match name {
        "gearInFlight" => Ok(When::GearDown),
        "dscGearBuffet" => Ok(When::GearDownAirborne),
        "dscTurbulence" => Ok(When::Always),
        "gearTouchGorund" => Err(Trigger::Touchdown),
        "fireCannonShells" => Err(Trigger::Cannon),
        "payloadStations" => Err(Trigger::Stores),
        "speedbrakes" | "elevatorSurface" | "elevonSurface" | "rudderSurface" | "trueAirSpeed"
        | "engineThrust" | "verticalVelocity" => Ok(When::Always),
        "xNormalWithPayload"
        | "yNormalWithPayload"
        | "zNormalWithPayload"
        | "angleOfAttackWithPayload"
        | "rateOfAngleOfAttackWithPayload" => Ok(When::Payload),
        "xNormalWithNoPayload"
        | "yNormalWithNoPayload"
        | "zNormalWithNoPayload"
        | "angleOfAttackWithNoPayload"
        | "rateOfAngleOfAttackWithNoPayload" => Ok(When::NoPayload),
        _ => return None,
    })
}

impl Player {
    /// Every enabled effect of `profile` that this can play, and a note for
    /// each enabled one it cannot (an effect a newer SimAppPro added, an
    /// input it does not know, a curve that does not fit).
    pub fn new(profile: &Profile) -> (Player, Vec<String>) {
        let mut effects = Vec::new();
        let mut notes = Vec::new();
        for (key, effect) in &profile.effects {
            if !effect.enable {
                continue;
            }
            match Live::new(key, effect) {
                Ok(live) => effects.push(live),
                Err(why) => notes.push(format!("{key}: {why}; left out")),
            }
        }
        let player = Player {
            effects,
            last: None,
            aoa_rate: None,
            ay_trend: None,
            turbulence: None,
            rng: 0x9E37_79B9_7F4A_7C15,
        };
        (player, notes)
    }

    /// The keys of the effects this plays.
    pub fn effects(&self) -> impl Iterator<Item = &str> {
        self.effects.iter().map(|e| e.key.as_str())
    }

    /// Forget the flight: a mission has ended, or the lines stopped.
    pub fn reset(&mut self) {
        self.last = None;
        self.aoa_rate = None;
        self.ay_trend = None;
        self.turbulence = None;
        for e in &mut self.effects {
            e.since = None;
            e.factor = 1.0;
            e.next_draw = f64::NEG_INFINITY;
        }
    }

    /// Take one line and say how strong the motor is now.
    pub fn step(&mut self, f: &Frame) -> Step {
        // Time going backwards is a new mission, or a restart of this one.
        if self.last.as_ref().is_some_and(|l| f.t < l.t) {
            self.reset();
        }
        let last = self.last.take();
        if let Some(l) = &last {
            match (l.aoa, f.aoa) {
                (Some(was), Some(now)) if now != was && f.t > l.t => {
                    self.aoa_rate = Some((now - was) / (f.t - l.t));
                }
                (_, None) => self.aoa_rate = None,
                _ => {}
            }
        }
        self.track_turbulence(last.as_ref(), f);
        let fired = |t: Trigger| -> bool {
            let Some(l) = &last else {
                // The first line has nothing to compare against: an aircraft
                // that spawns on the ramp has not just touched down.
                return false;
            };
            match t {
                Trigger::Touchdown => [(l.rodl, f.rodl), (l.rodr, f.rodr), (l.rodn, f.rodn)]
                    .into_iter()
                    .any(|(was, now)| was == Some(0.0) && now.is_some_and(|n| n != 0.0)),
                Trigger::Cannon => match (l.shells, f.shells) {
                    (Some(was), Some(now)) => now < was && now != 0.0,
                    _ => false,
                },
                Trigger::Stores => match (l.stores, f.stores) {
                    (Some(was), Some(now)) => now != was,
                    _ => false,
                },
            }
        };
        let mut step = Step::default();
        for e in &mut self.effects {
            let v = match e.kind {
                Kind::Triggered(t) => {
                    if fired(t) {
                        e.since = Some(f.t);
                        step.fired.push(e.key.clone());
                    }
                    e.triggered(f.t)
                }
                Kind::Continuous { when, x, c } => {
                    let holds = match when {
                        When::Always => true,
                        When::GearDown => f.gear.is_some_and(|g| g > 0.0),
                        When::GearDownAirborne => {
                            let rods = [f.rodl, f.rodr, f.rodn];
                            // No strut at all is not known to be airborne.
                            f.gear.is_some_and(|g| g > 0.0)
                                && rods.iter().any(Option::is_some)
                                && rods.iter().flatten().all(|r| *r == 0.0)
                        }
                        When::Payload => f.stores.is_some_and(|s| s > 0.0),
                        When::NoPayload => f.stores == Some(0.0),
                    };
                    let x = x.read(f, self.aoa_rate, self.turbulence);
                    let c = match c {
                        Some(c) => c.read(f, self.aoa_rate, self.turbulence),
                        None => Some(e.c_min),
                    };
                    match (holds, x, c) {
                        (true, Some(x), Some(c)) => e.at(x, c),
                        _ => 0.0,
                    }
                }
            };
            let v = v * e.textured(f.t, &mut self.rng);
            if v > step.strength {
                step.strength = v;
                step.strongest = Some(e.key.clone());
            }
        }
        step.strength = step.strength.clamp(0.0, 100.0);
        self.last = Some(f.clone());
        step
    }

    /// Follow vertical G: its level and trend, and how far each line strays
    /// from what they predicted.
    fn track_turbulence(&mut self, last: Option<&Frame>, f: &Frame) {
        let Some(ay) = f.ay else {
            self.ay_trend = None;
            self.turbulence = None;
            return;
        };
        let dt = last.map_or(0.0, |l| f.t - l.t);
        match (self.ay_trend, self.turbulence) {
            (Some((level, trend)), Some(turb)) if dt > 0.0 => {
                let predicted = level + trend * dt;
                let stray = (ay - predicted).abs();
                let a = 1.0 - (-dt / TURBULENCE_LEVEL).exp();
                let b = 1.0 - (-dt / TURBULENCE_TREND).exp();
                let new_level = predicted + a * (ay - predicted);
                let new_trend = trend + b * ((new_level - level) / dt - trend);
                let turb = turb + (stray - turb) * (1.0 - (-dt / TURBULENCE_SMOOTH).exp());
                self.ay_trend = Some((new_level, new_trend));
                self.turbulence = Some(turb);
            }
            (Some(_), Some(_)) => {}
            _ => {
                self.ay_trend = Some((ay, 0.0));
                self.turbulence = Some(0.0);
            }
        }
    }
}

/// The next number from a xorshift, in 0..1.
fn draw(state: &mut u64) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

impl Live {
    fn new(key: &str, e: &Effect) -> Result<Live, String> {
        let name = key.strip_prefix("Leaf_").unwrap_or(key);
        let kind = match leaf(name).ok_or("not an effect this converter knows")? {
            Err(trigger) => Kind::Triggered(trigger),
            Ok(when) => {
                let x = e.x_axis.as_deref().ok_or("no xAxis")?;
                let x = Input::named(x).ok_or_else(|| format!("xAxis {x} is not known"))?;
                let c = match e.c_condition.as_deref() {
                    None | Some("") => None,
                    Some(c) => Some(
                        Input::named(c).ok_or_else(|| format!("cCondition {c} is not known"))?,
                    ),
                };
                Kind::Continuous { when, x, c }
            }
        };
        let points = e.points.as_ref().ok_or("no points")?;
        let curve = Curve::new(points, e.v_min, e.v_max).map_err(|e| e.to_string())?;
        Ok(Live {
            key: key.to_string(),
            kind,
            curve,
            x_min: e.x_min,
            x_max: e.x_max,
            c_min: e.c_min,
            c_max: e.c_max,
            since: None,
            texture: e.texture.clamp(0.0, 1.0),
            factor: 1.0,
            next_draw: f64::NEG_INFINITY,
        })
    }

    /// The share of its strength this effect has at sim time `t`: 1 without
    /// texture, otherwise drawn from `1 - texture..1` every [`TEXTURE_EVERY`].
    fn textured(&mut self, t: f64, rng: &mut u64) -> f64 {
        if self.texture == 0.0 {
            return 1.0;
        }
        if t >= self.next_draw || t < self.next_draw - TEXTURE_EVERY {
            self.factor = 1.0 - self.texture * draw(rng);
            self.next_draw = t + TEXTURE_EVERY;
        }
        self.factor
    }

    /// The curve at `x` and `c`, each held to its range first.
    fn at(&self, x: f64, c: f64) -> f64 {
        let x = x.clamp(self.x_min.min(self.x_max), self.x_max.max(self.x_min));
        let c = c.clamp(self.c_min.min(self.c_max), self.c_max.max(self.c_min));
        self.curve.eval(x, c)
    }

    /// A triggered effect at sim time `t`: its curve from `x_min` to `x_max`
    /// over that many seconds since it fired, then 0.
    fn triggered(&mut self, t: f64) -> f64 {
        let Some(since) = self.since else {
            return 0.0;
        };
        let x = self.x_min + (t - since);
        if x > self.x_max {
            self.since = None;
            return 0.0;
        }
        self.at(x, self.c_min)
    }
}

/// A strength, 0..=100, as the byte the motor takes: `v / 100 * 255`,
/// truncated, as SimAppPro does.
pub fn motor_byte(strength: f64) -> u8 {
    (strength.clamp(0.0, 100.0) / 100.0 * 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up curves, never WinWing's: a flat line is easy to reason about,
    /// and a straight ramp shows a triggered curve being played.
    fn profile() -> Profile {
        Profile::parse(
            r#"{
            "Leaf_gearInFlight": {"enable": true, "xAxis": "Direct_gearValue",
                "cCondition": "Direct_trueAirSpeed", "xMin": 0, "xMax": 100, "cMin": 0, "cMax": 100,
                "points": {"x": [0, 100], "cv": [{"c": 0, "v": [0, 40]}, {"c": 100, "v": [0, 80]}]}},
            "Leaf_fireCannonShells": {"enable": true, "xMin": 0, "xMax": 0.2,
                "points": {"x": [0, 0.05, 0.1, 0.15, 0.2], "cv": [{"c": 0, "v": [100, 75, 50, 25, 0]}]}},
            "Leaf_gearTouchGorund": {"enable": true, "xMin": 0, "xMax": 1,
                "points": {"x": [0, 0.25, 0.5, 0.75, 1], "cv": [{"c": 0, "v": [60, 60, 60, 60, 60]}]}},
            "Leaf_payloadStations": {"enable": true, "xMin": 0, "xMax": 0.1,
                "points": {"x": [0, 0.025, 0.05, 0.075, 0.1], "cv": [{"c": 0, "v": [90, 90, 90, 90, 90]}]}},
            "Leaf_angleOfAttackWithNoPayload": {"enable": true, "xAxis": "Direct_angleOfAttack",
                "cCondition": "Direct_trueAirSpeed", "xMin": 0, "xMax": 20, "cMin": 0, "cMax": 100,
                "points": {"x": [0, 20], "cv": [{"c": 0, "v": [0, 20]}, {"c": 100, "v": [0, 20]}]}},
            "Leaf_speedbrakes": {"enable": false, "xAxis": "Direct_speedbrakesValue",
                "points": {"x": [0, 100], "cv": [{"c": 0, "v": [100, 100]}]}},
            "Leaf_somethingNew": {"enable": true, "xAxis": "Direct_trueAirSpeed",
                "points": {"x": [0, 100], "cv": [{"c": 0, "v": [100, 100]}]}}
        }"#,
        )
        .unwrap()
    }

    fn frame(t: f64) -> Frame {
        Frame {
            t,
            tas: Some(50.0),
            ..Frame::default()
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn disabled_and_unknown_effects_are_left_out() {
        let (player, notes) = Player::new(&profile());
        let keys: Vec<&str> = player.effects().collect();
        assert!(!keys.contains(&"Leaf_speedbrakes"));
        assert!(!keys.contains(&"Leaf_somethingNew"));
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("Leaf_somethingNew"));
    }

    #[test]
    fn a_continuous_effect_reads_its_scaled_input_while_its_condition_holds() {
        let (mut p, _) = Player::new(&profile());
        // Gear half down at 50 m/s: x = 50, halfway between rows 40 and 80.
        let s = p.step(&Frame {
            gear: Some(0.5),
            ..frame(1.0)
        });
        assert!(close(s.strength, 30.0), "{s:?}");
        assert_eq!(s.strongest.as_deref(), Some("Leaf_gearInFlight"));
        // Gear up: the condition is false, so 0.
        let s = p.step(&Frame {
            gear: Some(0.0),
            ..frame(1.02)
        });
        assert_eq!(s.strength, 0.0);
    }

    #[test]
    fn payload_conditions_need_the_stores_field() {
        let (mut p, _) = Player::new(&profile());
        let aoa = |stores| Frame {
            aoa: Some(10.0),
            stores,
            ..frame(1.0)
        };
        assert!(close(p.step(&aoa(Some(0.0))).strength, 10.0));
        p.reset();
        assert_eq!(p.step(&aoa(Some(2.0))).strength, 0.0, "has payload");
        p.reset();
        assert_eq!(p.step(&aoa(None)).strength, 0.0, "no stores field");
    }

    #[test]
    fn a_triggered_curve_plays_over_its_length_then_stops() {
        let (mut p, _) = Player::new(&profile());
        let shells = |t, n| Frame {
            shells: Some(n),
            ..frame(t)
        };
        assert_eq!(p.step(&shells(10.0, 510.0)).strength, 0.0);
        let s = p.step(&shells(10.02, 508.0));
        assert_eq!(s.fired, ["Leaf_fireCannonShells"]);
        assert!(close(s.strength, 100.0), "starts at the curve's start");
        // Not flat, as SimAppPro plays it: halfway along by 0.1 s.
        let s = p.step(&shells(10.12, 508.0));
        assert!(s.fired.is_empty());
        assert!(close(s.strength, 50.0), "{s:?}");
        // Past x_max: over.
        assert_eq!(p.step(&shells(10.30, 508.0)).strength, 0.0);
    }

    #[test]
    fn firing_again_restarts_the_curve() {
        let (mut p, _) = Player::new(&profile());
        let shells = |t, n| Frame {
            shells: Some(n),
            ..frame(t)
        };
        p.step(&shells(0.0, 10.0));
        p.step(&shells(0.02, 8.0));
        p.step(&shells(0.12, 8.0));
        let s = p.step(&shells(0.14, 6.0));
        assert!(close(s.strength, 100.0), "{s:?}");
    }

    #[test]
    fn the_last_round_does_not_fire_and_nor_does_the_first_line() {
        let (mut p, _) = Player::new(&profile());
        let shells = |t, n| Frame {
            shells: Some(n),
            ..frame(t)
        };
        assert!(p.step(&shells(0.0, 2.0)).fired.is_empty());
        assert!(p.step(&shells(0.02, 0.0)).fired.is_empty(), "now empty");
    }

    #[test]
    fn touchdown_fires_on_any_strut_leaving_zero() {
        let (mut p, _) = Player::new(&profile());
        let rods = |t, l, n| Frame {
            rodl: Some(l),
            rodr: Some(0.0),
            rodn: n,
            ..frame(t)
        };
        // On the ramp from the first line: nothing.
        assert!(p.step(&rods(0.0, 0.3, None)).fired.is_empty());
        p.step(&rods(1.0, 0.0, None));
        let s = p.step(&rods(1.02, 0.1, None));
        assert_eq!(s.fired, ["Leaf_gearTouchGorund"]);
        assert!(close(s.strength, 60.0));
    }

    #[test]
    fn stores_changing_fires_the_release() {
        let (mut p, _) = Player::new(&profile());
        let stores = |t, n| Frame {
            stores: Some(n),
            ..frame(t)
        };
        p.step(&stores(0.0, 3.0));
        assert_eq!(p.step(&stores(0.02, 2.0)).fired, ["Leaf_payloadStations"]);
    }

    #[test]
    fn time_going_backwards_is_a_new_mission() {
        let (mut p, _) = Player::new(&profile());
        let shells = |t, n| Frame {
            shells: Some(n),
            ..frame(t)
        };
        p.step(&shells(500.0, 510.0));
        // A new mission's first line, with fewer rounds: not a burst.
        assert!(p.step(&shells(0.0, 300.0)).fired.is_empty());
    }

    #[test]
    fn aoa_rate_is_kept_while_aoa_holds() {
        let prof = Profile::parse(
            r#"{"Leaf_rateOfAngleOfAttackWithNoPayload": {"enable": true,
                "xAxis": "Indirect_rateOfAngleOfAttack", "xMin": -20, "xMax": 20,
                "points": {"x": [-20, 20], "cv": [{"c": 0, "v": [0, 40]}, {"c": 1, "v": [0, 40]}]}}}"#,
        )
        .unwrap();
        let (mut p, notes) = Player::new(&prof);
        assert!(notes.is_empty(), "{notes:?}");
        let aoa = |t, a| Frame {
            aoa: Some(a),
            stores: Some(0.0),
            ..frame(t)
        };
        assert_eq!(p.step(&aoa(0.0, 5.0)).strength, 0.0, "no rate yet");
        // 0.2 degrees in 0.02 s is 10 degrees a second: x = 10 of -20..20.
        assert!(close(p.step(&aoa(0.02, 5.2)).strength, 30.0));
        assert!(close(p.step(&aoa(0.04, 5.2)).strength, 30.0), "kept");
    }

    /// Our own effects, on made-up flat curves: two equal rows, so the curve
    /// is straight lines and the numbers are easy to check.
    fn ours(texture: f64) -> Profile {
        Profile::parse(&format!(
            r#"{{
            "Leaf_dscGearBuffet": {{"enable": true, "xAxis": "Direct_trueAirSpeed",
                "xMin": 0, "xMax": 100, "dscTexture": {texture},
                "points": {{"x": [0, 100], "cv": [{{"c": 0, "v": [0, 20]}}, {{"c": 1, "v": [0, 20]}}]}}}},
            "Leaf_dscTurbulence": {{"enable": true, "xAxis": "Indirect_dscTurbulence",
                "xMin": 0, "xMax": 1,
                "points": {{"x": [0, 1], "cv": [{{"c": 0, "v": [0, 100]}}, {{"c": 1, "v": [0, 100]}}]}}}}
        }}"#
        ))
        .unwrap()
    }

    #[test]
    fn gear_buffet_plays_only_in_the_air() {
        let (mut p, notes) = Player::new(&ours(0.0));
        assert!(notes.is_empty(), "{notes:?}");
        let f = |t, gear, rod| Frame {
            gear: Some(gear),
            rodl: Some(rod),
            rodr: Some(0.0),
            ..frame(t)
        };
        assert!(
            close(p.step(&f(0.0, 1.0, 0.0)).strength, 10.0),
            "50 m/s, airborne"
        );
        assert_eq!(
            p.step(&f(0.02, 1.0, 0.2)).strength,
            0.0,
            "a wheel on the ground"
        );
        assert_eq!(p.step(&f(0.04, 0.0, 0.0)).strength, 0.0, "gear up");
        let no_struts = Frame {
            gear: Some(1.0),
            ..frame(0.06)
        };
        assert_eq!(p.step(&no_struts).strength, 0.0, "no strut data");
    }

    #[test]
    fn turbulence_follows_changing_g_not_steady_g() {
        let (mut p, _) = Player::new(&ours(0.0));
        let g = |t: f64, ay| Frame {
            ay: Some(ay),
            ..frame(t)
        };
        // A steady 6 g turn, from the first line: nothing.
        for n in 0..100 {
            assert_eq!(p.step(&g(n as f64 * 0.02, 6.0)).strength, 0.0);
        }
        // Rough air: G jumping half a g either way every line.
        let mut peak: f64 = 0.0;
        for n in 100..200 {
            let ay = if n % 2 == 0 { 1.5 } else { 0.5 };
            peak = peak.max(p.step(&g(n as f64 * 0.02, ay)).strength);
        }
        assert!(peak > 30.0, "rough air is felt: {peak}");
        // Smooth again: it dies away.
        let mut last = 100.0;
        for n in 200..400 {
            last = p.step(&g(n as f64 * 0.02, 1.0)).strength;
        }
        assert!(last < 1.0, "calm air is quiet: {last}");
    }

    #[test]
    fn texture_varies_strength_within_its_share_on_its_own_beat() {
        let (mut p, _) = Player::new(&ours(0.5));
        let f = |t| Frame {
            gear: Some(1.0),
            rodl: Some(0.0),
            ..frame(t)
        };
        let mut seen = Vec::new();
        for n in 0..200 {
            let v = p.step(&f(n as f64 * 0.02)).strength;
            assert!(
                (5.0 - 1e-9..=10.0 + 1e-9).contains(&v),
                "within 50..100% of 10: {v}"
            );
            seen.push(v);
        }
        let changes = seen.windows(2).filter(|w| w[0] != w[1]).count();
        // A new draw every 60 ms: a change every third line at most.
        assert!(changes > 20 && changes <= 67, "{changes} changes in 4 s");
    }

    #[test]
    fn the_motor_byte_truncates() {
        assert_eq!(motor_byte(78.0), 198);
        assert_eq!(motor_byte(100.0), 255);
        assert_eq!(motor_byte(0.0), 0);
        assert_eq!(motor_byte(150.0), 255);
    }
}
