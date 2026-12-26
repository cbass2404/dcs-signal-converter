//! One line of the flight data script's output.
//!
//! `dsc-haptics 1 t=812.340 tas=142.30 aoa=0.0840 ...`: the header, the
//! format's version, then `key=value` fields separated by single spaces, the
//! sim time first. At mission end the script sends `dsc-haptics 1 stop`.
//! See docs/HAPTICS.md, "Flight data".

/// Where the script sends its lines on this machine, and the editor what it
/// tries: the next port up from the DCS-BIOS sources'.
pub const PORT: u16 = 16541;

/// The first word of every line.
pub const HEADER: &str = "dsc-haptics";

/// The format this reads. A line of another version is refused, never
/// guessed at: a newer script's field may mean something else.
pub const VERSION: u32 = 1;

/// What one line says.
///
/// A frame is far bigger than a stop, and one is read every 20 ms and
/// dropped at once, so it is not boxed.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Frame(Frame),
    /// The mission has ended.
    Stop,
}

/// One moment of flight, as DCS gave it. A field DCS does not give for this
/// aircraft is `None`, never 0: no cannon is not an empty cannon.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    /// Sim time, seconds.
    pub t: f64,
    /// True airspeed, m/s.
    pub tas: Option<f64>,
    /// Angle of attack, degrees.
    pub aoa: Option<f64>,
    /// Vertical velocity, m/s.
    pub vy: Option<f64>,
    /// Acceleration, g.
    pub ax: Option<f64>,
    pub ay: Option<f64>,
    pub az: Option<f64>,
    /// Gear position, 0 up to 1 down.
    pub gear: Option<f64>,
    /// Strut compression, 0 in the air.
    pub rodl: Option<f64>,
    pub rodr: Option<f64>,
    pub rodn: Option<f64>,
    /// Speedbrakes, 0 to 1.
    pub sb: Option<f64>,
    pub elev: Option<f64>,
    pub elevon: Option<f64>,
    pub rudder: Option<f64>,
    /// Cannon rounds left.
    pub shells: Option<f64>,
    /// Stores left, every station added up.
    pub stores: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LineError {
    #[error("not a dsc-haptics line")]
    NotOurs,
    #[error("format version {0}, and this converter reads {VERSION}")]
    Version(String),
    #[error("no sim time")]
    NoTime,
}

impl Line {
    pub fn parse(text: &str) -> Result<Line, LineError> {
        let mut words = text.split_ascii_whitespace();
        if words.next() != Some(HEADER) {
            return Err(LineError::NotOurs);
        }
        let version = words.next().unwrap_or("");
        if version.parse::<u32>() != Ok(VERSION) {
            return Err(LineError::Version(version.to_string()));
        }
        let mut frame = Frame::default();
        let mut t = None;
        for word in words {
            if word == "stop" {
                return Ok(Line::Stop);
            }
            let Some((key, value)) = word.split_once('=') else {
                continue;
            };
            // NaN or garbage is as good as absent.
            let Some(value) = value.parse::<f64>().ok().filter(|v| v.is_finite()) else {
                continue;
            };
            let slot = match key {
                "t" => {
                    t = Some(value);
                    continue;
                }
                "tas" => &mut frame.tas,
                "aoa" => &mut frame.aoa,
                "vy" => &mut frame.vy,
                "ax" => &mut frame.ax,
                "ay" => &mut frame.ay,
                "az" => &mut frame.az,
                "gear" => &mut frame.gear,
                "rodl" => &mut frame.rodl,
                "rodr" => &mut frame.rodr,
                "rodn" => &mut frame.rodn,
                "sb" => &mut frame.sb,
                "elev" => &mut frame.elev,
                "elevon" => &mut frame.elevon,
                "rudder" => &mut frame.rudder,
                "shells" => &mut frame.shells,
                "stores" => &mut frame.stores,
                // A field a newer script of the same version adds.
                _ => continue,
            };
            *slot = Some(value);
        }
        frame.t = t.ok_or(LineError::NoTime)?;
        Ok(Line::Frame(frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_from_the_f16_flight() {
        let Line::Frame(f) = Line::parse(
            "dsc-haptics 1 t=812.340 tas=142.30 aoa=0.0840 vy=-2.10 ax=0.010 ay=1.020 az=-0.003 \
             gear=1.000 rodl=0.200 rodr=0.250 rodn=0.100 sb=0.500 elev=0.100 elevon=-0.050 \
             rudder=0.000 shells=510 stores=3",
        )
        .unwrap() else {
            panic!("a frame");
        };
        assert_eq!(f.t, 812.34);
        assert_eq!(f.tas, Some(142.3));
        assert_eq!(f.elevon, Some(-0.05));
        assert_eq!(f.shells, Some(510.0));
        assert_eq!(f.stores, Some(3.0));
    }

    #[test]
    fn a_missing_or_nan_field_is_none() {
        let Line::Frame(f) = Line::parse("dsc-haptics 1 t=1 tas=nan aoa=x future=3").unwrap()
        else {
            panic!("a frame");
        };
        assert_eq!(f.tas, None);
        assert_eq!(f.aoa, None);
        assert_eq!(f.shells, None);
    }

    #[test]
    fn stop_and_refusals() {
        assert_eq!(Line::parse("dsc-haptics 1 stop"), Ok(Line::Stop));
        assert_eq!(Line::parse("hello 1 t=1"), Err(LineError::NotOurs));
        assert_eq!(
            Line::parse("dsc-haptics 2 t=1"),
            Err(LineError::Version("2".into()))
        );
        assert_eq!(Line::parse("dsc-haptics 1 tas=3"), Err(LineError::NoTime));
    }
}
