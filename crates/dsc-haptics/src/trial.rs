//! The editor's Try, as it asks the converter for it.
//!
//! The converter owns the grips, so the editor works out the strengths and
//! sends them one at a time to the port the flight data comes in on:
//!
//! ```text
//! dsc-try 1 throttle 140
//! dsc-try 1 throttle stop
//! ```
//!
//! Each is answered with `dsc-try 1 ok`, or `no-grip` when no grip of that
//! kind is plugged in. Strengths rather than an effect's name, so a curve not
//! saved yet can be tried, and so the motor stops by itself when they stop
//! coming, whatever became of the editor. See docs/HAPTICS.md, "Try".

/// The first word of every ask and answer.
const HEADER: &str = "dsc-try 1 ";

/// What the editor asks of one kind of grip, named as the device data names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub grip: String,
    /// The motor's strength until the next ask, or `None` to stop.
    pub value: Option<u8>,
}

impl Ask {
    /// `None` for a line that is not one, or is of another version.
    pub fn parse(text: &str) -> Option<Ask> {
        let mut words = text.strip_prefix(HEADER)?.split_ascii_whitespace();
        let grip = words.next()?.to_string();
        let value = match words.next()? {
            "stop" => None,
            v => Some(v.parse().ok()?),
        };
        Some(Ask { grip, value })
    }
}

impl std::fmt::Display for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.value {
            Some(v) => write!(f, "{HEADER}{} {v}", self.grip),
            None => write!(f, "{HEADER}{} stop", self.grip),
        }
    }
}

/// What the converter says back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer {
    Ok,
    /// No grip of that kind is plugged in.
    NoGrip,
}

impl Answer {
    pub fn parse(text: &str) -> Option<Answer> {
        match text.strip_prefix(HEADER)?.trim() {
            "ok" => Some(Answer::Ok),
            "no-grip" => Some(Answer::NoGrip),
            _ => None,
        }
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(HEADER)?;
        f.write_str(match self {
            Answer::Ok => "ok",
            Answer::NoGrip => "no-grip",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_and_answers_read_back_as_written() {
        for value in [Some(0), Some(255), None] {
            let ask = Ask {
                grip: "stick".into(),
                value,
            };
            assert_eq!(Ask::parse(&ask.to_string()), Some(ask));
        }
        for answer in [Answer::Ok, Answer::NoGrip] {
            assert_eq!(Answer::parse(&answer.to_string()), Some(answer));
        }
        for bad in [
            "dsc-haptics 1 t=1",
            "dsc-try 2 stick 9",
            "dsc-try 1 stick 256",
            "dsc-try 1 stick",
        ] {
            assert_eq!(Ask::parse(bad), None, "{bad}");
        }
    }
}
