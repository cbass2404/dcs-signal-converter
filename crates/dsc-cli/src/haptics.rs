//! Throttle grip haptics: the flight data script's lines in, the grips'
//! motors out. See docs/HAPTICS.md.
//!
//! Its own thread, because the main loop waits up to a whole frame (40 ms)
//! for DCS-BIOS and the motor's beat is 20 ms. Each line is played against
//! the profile as it arrives, and the strength goes to every grip's motor
//! through that panel's own writer, so a motor write never crosses a lamp or
//! a screen on the wire. Only a change is posted.
//!
//! The motors stop at the script's `stop` line (mission end), when the lines
//! stop coming (a pause, a menu, no aircraft) and when the converter exits.
//!
//! The thread runs only while a grip with a motor is plugged in, and writes
//! its account to its own log, [`dlog::HAPTICS`], beside the session log.

use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use dsc_config::log::{self as dlog, Level};
use dsc_engine::{LedId, LedWrite};
use dsc_haptics::{motor_byte, Line, LineError, Player, Profile};

use crate::panels::Poster;

/// Where the script sends its lines: the next port up from the sources'.
pub const PORT: u16 = 16541;

/// The shipped profile every grip plays, until the editor can choose.
pub const DEFAULT_PROFILE: &str = "default.json";

/// How long the thread waits for a line before looking at anything else. The
/// script's own beat, so a stop is noticed within one.
const BEAT: Duration = Duration::from_millis(20);

/// No line for this long and the motors stop. Lines come every 22 ms
/// (median, F-16 flight); a frame DCS takes longer over should not cut a
/// burst short, and a pause should still feel instant.
const SILENCE: Duration = Duration::from_millis(250);

/// One grip motor, on one opened panel.
#[derive(Clone)]
pub struct Grip {
    /// The panel's key, as its lamps name it.
    pub device: String,
    /// What the user calls the panel and the grip, for the log.
    pub device_name: String,
    pub name: String,
    pub part_id: u32,
    /// The motor's LED index on the grip's part.
    pub index: u8,
    pub poster: Poster,
}

impl Grip {
    fn write(&self, value: u8) -> LedWrite {
        LedWrite {
            id: LedId {
                device: self.device.clone(),
                part_id: self.part_id,
                index: self.index,
            },
            value,
            colour: None,
        }
    }

    fn same(&self, other: &Grip) -> bool {
        self.device == other.device && self.part_id == other.part_id
    }
}

/// Haptics for the run: started when the first grip with a motor turns up,
/// then told each time the grips change.
pub struct Motors {
    profile: PathBuf,
    running: Option<Running>,
    /// Starting failed once; said once, not tried again this run.
    failed: bool,
}

struct Running {
    grips: Arc<Mutex<Option<Vec<Grip>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Motors {
    /// Haptics with the profile in `dir`, not yet listening.
    pub fn new(dir: &Path) -> Motors {
        Motors {
            profile: dir.join(DEFAULT_PROFILE),
            running: None,
            failed: false,
        }
    }

    /// The grips with motors that are plugged in now. The first time there
    /// are any, this starts listening; after that it hands the thread the
    /// new set.
    pub fn set(&mut self, grips: Vec<Grip>) {
        if let Some(running) = &self.running {
            *running.grips.lock().expect("grips poisoned") = Some(grips);
            return;
        }
        if grips.is_empty() || self.failed {
            return;
        }
        match Running::start(&self.profile, grips) {
            Ok((running, log)) => {
                let log = log.map_or_else(
                    || "no log (the session log is not open)".to_string(),
                    |p| format!("log in {}", p.display()),
                );
                main_log(
                    Level::Info,
                    &format!("haptics  on, listening on 127.0.0.1:{PORT}; {log}"),
                );
                self.running = Some(running);
            }
            Err(e) => {
                self.failed = true;
                main_log(Level::Warn, &format!("haptics  off: {e:#}"));
            }
        }
    }

    /// Stop the motors and the thread. Before the panels' writers finish, so
    /// the zeroes go out with the rest of the clearing.
    pub fn finish(&mut self) {
        if let Some(running) = self.running.take() {
            running.finish();
        }
    }
}

impl Drop for Motors {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Running {
    fn start(profile_path: &Path, grips: Vec<Grip>) -> Result<(Running, Option<PathBuf>)> {
        // Read once before anything else, so a profile that cannot be read
        // stops haptics here, said in the session log.
        Profile::load(profile_path)?;
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, PORT))
            .with_context(|| format!("cannot listen on 127.0.0.1:{PORT}"))?;
        socket.set_read_timeout(Some(BEAT))?;
        // Beside the session log, by its rules, and only once there is a grip
        // to write about: a user without one never gets the file.
        let log = dlog::MAIN
            .dir()
            .and_then(|dir| dlog::HAPTICS.start(&dir).ok());
        dlog::HAPTICS.header(&format!(
            "run      DCS Signal Converter {}",
            dsc_config::build_label()
        ));
        let mut file = ProfileFile {
            path: profile_path.to_path_buf(),
            stamp: None,
        };
        let player = file.read()?.context("the profile was just read")?;
        let shared = Arc::new(Mutex::new(Some(grips)));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let shared = Arc::clone(&shared);
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("haptics".into())
                .spawn(move || Beat::new(player, Some(file)).run(&socket, &shared, &stop))?
        };
        Ok((
            Running {
                grips: shared,
                stop,
                thread: Some(thread),
            },
            log,
        ))
    }

    fn finish(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            // The thread wakes within a beat to see the flag.
            let _ = thread.join();
        }
    }
}

/// The profile's file, read again when lines start coming if it has changed
/// since, so a curve changed between flights, or during a pause, is felt on
/// the next without restarting the converter.
struct ProfileFile {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
}

impl ProfileFile {
    /// The profile, ready to play, if the file is new or has changed since
    /// it was last read.
    fn read(&mut self) -> Result<Option<Player>> {
        let stamp = std::fs::metadata(&self.path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        if stamp.is_some() && stamp == self.stamp {
            return Ok(None);
        }
        let profile = Profile::load(&self.path)?;
        self.stamp = stamp;
        let (player, notes) = Player::new(&profile);
        dlog::HAPTICS.context(&format!(
            "profile  {}: {}",
            self.path.display(),
            player.effects().collect::<Vec<_>>().join(", ")
        ));
        for note in notes {
            hlog(Level::Warn, &format!("profile  {note}"));
        }
        Ok(Some(player))
    }
}

/// The thread's state from one line to the next.
struct Beat {
    player: Player,
    /// Where the player came from, for reading it again. `None` in tests.
    file: Option<ProfileFile>,
    /// Each grip, and what its motor was last sent.
    grips: Vec<(Grip, Option<u8>)>,
    /// What the motors should be at now.
    value: u8,
    last_line: Option<Instant>,
    throttle: dlog::Throttle,
    /// Lines that could not be read, said once a kind.
    refused: Vec<String>,
}

impl Beat {
    fn new(player: Player, file: Option<ProfileFile>) -> Beat {
        Beat {
            player,
            file,
            grips: Vec::new(),
            value: 0,
            last_line: None,
            throttle: dlog::Throttle::default(),
            refused: Vec::new(),
        }
    }

    fn run(mut self, socket: &UdpSocket, shared: &Mutex<Option<Vec<Grip>>>, stop: &AtomicBool) {
        let mut buf = [0u8; 2048];
        while !stop.load(Ordering::SeqCst) {
            if let Some(grips) = shared.lock().expect("grips poisoned").take() {
                self.take_grips(grips);
            }
            match socket.recv(&mut buf) {
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]);
                    for line in text.lines().filter(|l| !l.trim().is_empty()) {
                        self.line(line);
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::TimedOut
                        || e.kind() == std::io::ErrorKind::WouldBlock => {}
                // Windows reports an earlier send's ICMP on the next receive;
                // nothing here sends, so anything else is said and waited out.
                Err(e) => self.refuse(&format!("reading: {e}")),
            }
            let now = Instant::now();
            if self
                .last_line
                .is_some_and(|t| now.duration_since(t) >= SILENCE)
            {
                hlog(Level::Info, "lines    stopped coming; motors off");
                self.quiet();
            }
            self.push();
            for line in self.throttle.due(now) {
                hlog(Level::Trace, &line);
            }
        }
        self.value = 0;
        self.push();
        for line in self.throttle.due(Instant::now() + dlog::THROTTLE) {
            hlog(Level::Trace, &line);
        }
        hlog(Level::Info, "stopped  motors off");
    }

    /// A new set of grips. One kept from before keeps what it was sent; a new
    /// one is sent the current value.
    fn take_grips(&mut self, grips: Vec<Grip>) {
        let old = std::mem::take(&mut self.grips);
        for g in &old {
            if !grips.iter().any(|n| n.same(&g.0)) {
                hlog(
                    Level::Info,
                    &format!("grip     {} on {} gone", g.0.name, g.0.device_name),
                );
            }
        }
        for g in grips {
            let sent = old.iter().find(|o| o.0.same(&g)).and_then(|o| o.1);
            if sent.is_none() {
                hlog(
                    Level::Info,
                    &format!(
                        "grip     {} on {} (part 0x{:04x}, motor index {})",
                        g.name, g.device_name, g.part_id, g.index
                    ),
                );
            }
            self.grips.push((g, sent));
        }
    }

    fn line(&mut self, text: &str) {
        match Line::parse(text) {
            Ok(Line::Frame(frame)) => {
                let now = Instant::now();
                if self.last_line.is_none() {
                    hlog(Level::Info, &format!("lines    started at sim time {:.2}", frame.t));
                    // A failed read keeps the curves already playing.
                    match self.file.as_mut().map(ProfileFile::read) {
                        Some(Ok(Some(player))) => self.player = player,
                        Some(Err(e)) => hlog(
                            Level::Warn,
                            &format!("profile  could not be read again ({e}); the last one plays"),
                        ),
                        _ => {}
                    }
                }
                self.last_line = Some(now);
                let step = self.player.step(&frame);
                for key in &step.fired {
                    if let Some(line) = self.throttle.offer(
                        &format!("fired:{key}"),
                        now,
                        format!("fired    {key} at sim time {:.2}", frame.t),
                    ) {
                        hlog(Level::Trace, &line);
                    }
                }
                let value = motor_byte(step.strength);
                if value != self.value {
                    let by = step.strongest.as_deref().unwrap_or("nothing");
                    if let Some(line) =
                        self.throttle
                            .offer("motor", now, format!("motor    {value:>3}  {by}"))
                    {
                        hlog(Level::Trace, &line);
                    }
                }
                self.value = value;
            }
            Ok(Line::Stop) => {
                hlog(Level::Info, "lines    mission ended; motors off");
                self.quiet();
            }
            Err(LineError::Version(v)) => self.refuse(&format!(
                "a line of format version {v}, and this converter reads {}; the script is newer than the converter",
                dsc_haptics::line::VERSION
            )),
            Err(e) => self.refuse(&format!("a line that could not be read ({e}): {text}")),
        }
    }

    /// Motors off and the flight forgotten, until lines come again.
    fn quiet(&mut self) {
        self.last_line = None;
        self.player.reset();
        if self.value != 0 {
            // Through the throttle, so a value it is holding back is
            // replaced by this one rather than written after it.
            let line = "motor      0  stopped".to_string();
            if let Some(line) = self.throttle.offer("motor", Instant::now(), line) {
                hlog(Level::Trace, &line);
            }
        }
        self.value = 0;
    }

    fn refuse(&mut self, what: &str) {
        let kind = what.split(':').next().unwrap_or(what).to_string();
        if !self.refused.contains(&kind) {
            hlog(Level::Warn, &format!("lines    {what} (said once)"));
            self.refused.push(kind);
        }
    }

    /// Post the value to every grip that does not have it.
    fn push(&mut self) {
        for (grip, sent) in &mut self.grips {
            if *sent != Some(self.value) {
                grip.poster.post(grip.write(self.value));
                *sent = Some(self.value);
            }
        }
    }
}

fn hlog(level: Level, text: &str) {
    dlog::HAPTICS.record(level, text);
}

/// A line for the session log and the console, as the main loop's `say!`.
fn main_log(level: Level, text: &str) {
    println!("{text}");
    dlog::record(level, text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::{Panel, Sent, Writer};
    use dsc_engine::LcdWrite;

    /// A panel that keeps every motor value it is written.
    struct Fake(Arc<Mutex<Vec<u8>>>);

    impl Panel for Fake {
        fn set_lamp(&mut self, w: &LedWrite) -> anyhow::Result<()> {
            self.0.lock().unwrap().push(w.value);
            Ok(())
        }
        fn write_display(&mut self, _: &LcdWrite) -> anyhow::Result<()> {
            Ok(())
        }
        fn flush(&mut self) -> anyhow::Result<()> {
            Ok(())
        }
        fn ready_at(&self, _: &LcdWrite) -> Option<Instant> {
            None
        }
        fn sent(&self) -> Sent {
            Sent::default()
        }
    }

    /// Made up, not WinWing's: a cannon round at full strength, flat.
    const PROFILE: &str = r#"{"Leaf_fireCannonShells": {"enable": true, "xMin": 0, "xMax": 0.2,
        "points": {"x": [0, 0.05, 0.1, 0.15, 0.2], "cv": [{"c": 0, "v": [100, 100, 100, 100, 100]}]}}}"#;

    /// Wait for the writer to have written `n` values, and return them.
    fn written(seen: &Mutex<Vec<u8>>, n: usize) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let got = seen.lock().unwrap().clone();
            if got.len() >= n || Instant::now() > deadline {
                return got;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn only_changes_are_posted_and_a_stop_zeroes_the_motor() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::start("test", Box::new(Fake(Arc::clone(&seen)))).unwrap();
        let (player, _) = Player::new(&Profile::parse(PROFILE).unwrap());
        let mut beat = Beat::new(player, None);
        beat.take_grips(vec![Grip {
            device: "Orion".into(),
            device_name: "Orion".into(),
            name: "F15EX HANDLE L".into(),
            part_id: 0xbf01,
            index: 0,
            poster: writer.poster(),
        }]);

        // A grip that turns up is told where the motor stands.
        beat.push();
        assert_eq!(written(&seen, 1), [0]);

        // Nothing moved: nothing sent.
        beat.line("dsc-haptics 1 t=1.00 shells=10");
        beat.push();
        beat.line("dsc-haptics 1 t=1.02 shells=8");
        beat.push();
        assert_eq!(written(&seen, 2), [0, 255]);

        beat.line("dsc-haptics 1 stop");
        beat.push();
        assert_eq!(written(&seen, 3), [0, 255, 0]);

        // A line of another version is refused and changes nothing.
        beat.line("dsc-haptics 2 t=1.04 shells=6");
        beat.push();
        writer.finish(Duration::from_secs(1)).unwrap();
        assert_eq!(*seen.lock().unwrap(), [0, 255, 0]);
    }
}
