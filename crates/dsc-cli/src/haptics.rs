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
use dsc_config::{HapticProfile, Haptics};
use dsc_engine::{LedId, LedWrite};
use dsc_haptics::{motor_byte, Line, LineError, Player, Profile};

use crate::panels::Poster;

/// Where the script sends its lines: the next port up from the sources'.
pub const PORT: u16 = 16541;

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

/// What the motors play: a profile's file, and the file to play instead if
/// it cannot be read, or nothing at all.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// What the log calls it: the choice and the aircraft.
    label: String,
    path: Option<PathBuf>,
    fallback: Option<PathBuf>,
}

impl Choice {
    /// What `haptics` asks for, with the shipped profiles in `dir`. A custom
    /// file that is not there is played as fixed wing, and the label says so.
    pub fn resolve(haptics: &Haptics, dir: &Path, aircraft: &str) -> Choice {
        let fixed = dir.join(HapticProfile::FixedWing.shipped_file().unwrap_or_default());
        let (label, path, fallback) = match haptics.profile {
            HapticProfile::Off => ("off".to_string(), None, None),
            HapticProfile::FixedWing | HapticProfile::Rotary => {
                let file = haptics.profile.shipped_file().unwrap_or_default();
                let name = if haptics.profile == HapticProfile::Rotary {
                    "rotary"
                } else {
                    "fixed wing"
                };
                (name.to_string(), Some(dir.join(file)), None)
            }
            HapticProfile::Custom => match haptics.file.as_deref().map(PathBuf::from) {
                Some(file) if file.is_file() => (
                    format!("custom {}", file.display()),
                    Some(file),
                    Some(fixed),
                ),
                Some(file) => (
                    format!("custom {} is missing, so fixed wing", file.display()),
                    Some(fixed),
                    None,
                ),
                None => (
                    "custom with no file, so fixed wing".to_string(),
                    Some(fixed),
                    None,
                ),
            },
        };
        Choice {
            label: format!("{label} for {aircraft}"),
            path,
            fallback,
        }
    }
}

/// What the main loop leaves for the thread.
#[derive(Default)]
struct Inbox {
    grips: Option<Vec<Grip>>,
    choice: Option<Choice>,
}

/// Haptics for the run: started when the first grip with a motor turns up,
/// then told each time the grips or the aircraft's choice change.
pub struct Motors {
    dir: PathBuf,
    /// What the motors play now, kept for a thread not yet started.
    chosen: Choice,
    running: Option<Running>,
    /// Starting failed once; said once, not tried again this run.
    failed: bool,
}

struct Running {
    inbox: Arc<Mutex<Inbox>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Motors {
    /// Haptics with the shipped profiles in `dir`, not yet listening, fixed
    /// wing until an aircraft says otherwise.
    pub fn new(dir: &Path) -> Motors {
        Motors {
            dir: dir.to_path_buf(),
            chosen: Choice::resolve(&Haptics::default(), dir, "no aircraft yet"),
            running: None,
            failed: false,
        }
    }

    /// The grips with motors that are plugged in now. The first time there
    /// are any, this starts listening; after that it hands the thread the
    /// new set.
    pub fn set(&mut self, grips: Vec<Grip>) {
        if let Some(running) = &self.running {
            running.inbox.lock().expect("inbox poisoned").grips = Some(grips);
            return;
        }
        if grips.is_empty() || self.failed {
            return;
        }
        match Running::start(self.chosen.clone(), grips) {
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

    /// The active aircraft profile's choice. Called every pass; only a
    /// change reaches the thread.
    pub fn choose(&mut self, haptics: &Haptics, aircraft: &str) {
        let choice = Choice::resolve(haptics, &self.dir, aircraft);
        if choice == self.chosen {
            return;
        }
        self.chosen = choice.clone();
        if let Some(running) = &self.running {
            running.inbox.lock().expect("inbox poisoned").choice = Some(choice);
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
    fn start(choice: Choice, grips: Vec<Grip>) -> Result<(Running, Option<PathBuf>)> {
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
        let inbox = Arc::new(Mutex::new(Inbox {
            grips: Some(grips),
            choice: Some(choice),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let inbox = Arc::clone(&inbox);
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("haptics".into())
                .spawn(move || Beat::new(None, None).run(&socket, &inbox, &stop))?
        };
        Ok((
            Running {
                inbox,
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
    /// Played instead if `path` cannot be read: fixed wing, for a custom file.
    fallback: Option<PathBuf>,
    stamp: Option<(SystemTime, u64)>,
}

impl ProfileFile {
    /// The profile, ready to play, if the file is new or has changed since
    /// it was last read. One that cannot be read is said, and its fallback
    /// is read in its place from then on.
    fn read(&mut self) -> Result<Option<Player>> {
        let stamp = std::fs::metadata(&self.path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        if stamp.is_some() && stamp == self.stamp {
            return Ok(None);
        }
        let profile = match Profile::load(&self.path) {
            Ok(p) => p,
            Err(e) => match self.fallback.take() {
                Some(fallback) => {
                    hlog(
                        Level::Warn,
                        &format!("profile  {e}; playing {} instead", fallback.display()),
                    );
                    self.path = fallback;
                    self.stamp = None;
                    return self.read();
                }
                None => return Err(e.into()),
            },
        };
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
    /// `None` while the aircraft's choice is off, or its file unreadable.
    player: Option<Player>,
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
    fn new(player: Option<Player>, file: Option<ProfileFile>) -> Beat {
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

    fn run(mut self, socket: &UdpSocket, inbox: &Mutex<Inbox>, stop: &AtomicBool) {
        let mut buf = [0u8; 2048];
        while !stop.load(Ordering::SeqCst) {
            let (grips, choice) = {
                let mut inbox = inbox.lock().expect("inbox poisoned");
                (inbox.grips.take(), inbox.choice.take())
            };
            if let Some(grips) = grips {
                self.take_grips(grips);
            }
            if let Some(choice) = choice {
                self.take_choice(choice);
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
        self.quiet();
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

    /// Play what the aircraft's profile chose, from the next line.
    fn take_choice(&mut self, choice: Choice) {
        hlog(Level::Info, &format!("profile  {}", choice.label));
        self.quiet();
        self.player = None;
        self.file = choice.path.map(|path| ProfileFile {
            path,
            fallback: choice.fallback,
            stamp: None,
        });
        if let Some(file) = &mut self.file {
            match file.read() {
                Ok(player) => self.player = player,
                Err(e) => hlog(
                    Level::Warn,
                    &format!("profile  {e:#}; the motors play nothing"),
                ),
            }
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
                        Some(Ok(Some(player))) => self.player = Some(player),
                        Some(Err(e)) => hlog(
                            Level::Warn,
                            &format!("profile  could not be read again ({e}); the last one plays"),
                        ),
                        _ => {}
                    }
                }
                self.last_line = Some(now);
                let Some(player) = self.player.as_mut() else {
                    return;
                };
                let step = player.step(&frame);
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
    ///
    /// The zero goes to every grip even if it was last sent one: a grip can
    /// reset and start its motor by itself (seen after a Windows update
    /// restarted the PC), and a motor left running buzzes until something
    /// writes it, so silence, a mission's end and the exit never trust what
    /// was sent before.
    fn quiet(&mut self) {
        for (_, sent) in &mut self.grips {
            *sent = None;
        }
        self.last_line = None;
        if let Some(player) = &mut self.player {
            player.reset();
        }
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
        let mut beat = Beat::new(Some(player), None);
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

    /// A grip that reset and started its motor by itself is still told zero:
    /// the end of a flight writes it whatever was sent before.
    #[test]
    fn an_end_writes_zero_even_when_zero_was_last_sent() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::start("test", Box::new(Fake(Arc::clone(&seen)))).unwrap();
        let (player, _) = Player::new(&Profile::parse(PROFILE).unwrap());
        let mut beat = Beat::new(Some(player), None);
        beat.take_grips(vec![Grip {
            device: "Orion".into(),
            device_name: "Orion".into(),
            name: "F15EX HANDLE L".into(),
            part_id: 0xbf01,
            index: 0,
            poster: writer.poster(),
        }]);
        beat.push();
        assert_eq!(written(&seen, 1), [0]);

        // No burst, so the motor stands at zero when the mission ends.
        beat.line("dsc-haptics 1 t=1.00");
        beat.push();
        beat.line("dsc-haptics 1 stop");
        beat.push();
        assert_eq!(written(&seen, 2), [0, 0]);

        // And again on the way out.
        beat.quiet();
        beat.push();
        writer.finish(Duration::from_secs(1)).unwrap();
        assert_eq!(*seen.lock().unwrap(), [0, 0, 0]);
    }

    fn haptics(profile: HapticProfile, file: Option<&str>) -> Haptics {
        Haptics {
            profile,
            file: file.map(str::to_string),
        }
    }

    #[test]
    fn each_choice_resolves_to_its_file() {
        let dir = Path::new("shipped");
        let c = Choice::resolve(&haptics(HapticProfile::FixedWing, None), dir, "F-16C_50");
        assert_eq!(c.path, Some(dir.join("fixed-wing.json")));
        assert_eq!(c.label, "fixed wing for F-16C_50");
        let c = Choice::resolve(&haptics(HapticProfile::Rotary, None), dir, "UH-1H");
        assert_eq!(c.path, Some(dir.join("rotary.json")));
        let c = Choice::resolve(&haptics(HapticProfile::Off, None), dir, "UH-1H");
        assert_eq!(c.path, None, "off plays nothing");
    }

    #[test]
    fn a_custom_file_that_is_gone_plays_fixed_wing() {
        let dir = Path::new("shipped");
        let gone = haptics(HapticProfile::Custom, Some("Z:/nowhere/mine.json"));
        let c = Choice::resolve(&gone, dir, "F-16C_50");
        assert_eq!(c.path, Some(dir.join("fixed-wing.json")));
        assert!(c.label.contains("is missing"), "{}", c.label);

        let here = std::env::temp_dir().join(format!("dsc-custom-{}.json", std::process::id()));
        std::fs::write(&here, PROFILE).unwrap();
        let mine = haptics(HapticProfile::Custom, here.to_str());
        let c = Choice::resolve(&mine, dir, "F-16C_50");
        assert_eq!(c.path, Some(here.clone()));
        assert_eq!(c.fallback, Some(dir.join("fixed-wing.json")));
        let _ = std::fs::remove_file(&here);
    }

    #[test]
    fn off_sends_the_grips_nothing_but_zero() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::start("test", Box::new(Fake(Arc::clone(&seen)))).unwrap();
        let (player, _) = Player::new(&Profile::parse(PROFILE).unwrap());
        let mut beat = Beat::new(Some(player), None);
        beat.take_grips(vec![Grip {
            device: "Orion".into(),
            device_name: "Orion".into(),
            name: "F15EX HANDLE L".into(),
            part_id: 0xbf01,
            index: 0,
            poster: writer.poster(),
        }]);
        beat.take_choice(Choice::resolve(
            &haptics(HapticProfile::Off, None),
            Path::new("shipped"),
            "UH-1H",
        ));
        beat.line("dsc-haptics 1 t=1.00 shells=10");
        beat.line("dsc-haptics 1 t=1.02 shells=8");
        beat.push();
        writer.finish(Duration::from_secs(1)).unwrap();
        assert_eq!(*seen.lock().unwrap(), [0], "a burst plays nothing");
    }
}
