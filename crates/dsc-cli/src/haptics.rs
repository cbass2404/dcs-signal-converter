//! Throttle grip haptics: the flight data script's lines in, the grips'
//! motors out. See docs/HAPTICS.md.
//!
//! Its own thread, because the main loop waits up to a whole frame (40 ms)
//! for DCS-BIOS and the motor's beat is 20 ms. The throttle's grips and the
//! stick's each have a voice, playing the profile chosen for them. Each line
//! is played against both as it arrives, and a voice's strength goes to its
//! grips' motors through that panel's own writer, so a motor write never
//! crosses a lamp or a screen on the wire. Only a change is posted. A profile
//! saved while flying is played within half a second.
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
use dsc_config::{GripKind, HapticChoice, HapticProfile, Haptics};
use dsc_engine::{LedId, LedWrite};
use dsc_haptics::line::PORT;
use dsc_haptics::trial::{Answer, Ask};
use dsc_haptics::{motor_byte, Frame, Line, LineError, Player, Profile, ProfileError, GEAR_BUFFET};

use crate::panels::Poster;

/// How long the thread waits for a line before looking at anything else. The
/// script's own beat, so a stop is noticed within one.
const BEAT: Duration = Duration::from_millis(20);

/// No line for this long and the motors stop. Lines come every 22 ms
/// (median, F-16 flight); a frame DCS takes longer over should not cut a
/// burst short, and a pause should still feel instant.
const SILENCE: Duration = Duration::from_millis(250);

/// The longest the editor may try something for in one go. Its own effects end
/// well before; this is for one that forgets to stop.
const TRY_LONGEST: Duration = Duration::from_secs(10);

/// How often a profile's file is looked at for a change. A look is one question
/// to the file system, and half a second still feels like the save did it.
const LOOK_EVERY: Duration = Duration::from_millis(500);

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
    /// Which of the aircraft's choices it plays.
    pub kind: GripKind,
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

/// Where the profiles are.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// Those shipped.
    pub shipped: PathBuf,
    /// Those the user has saved.
    pub user: PathBuf,
}

/// What one kind of grip plays: a profile's file, and the file to play instead
/// if it cannot be read, or nothing at all.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// What the log calls it: the choice and the aircraft.
    label: String,
    path: Option<PathBuf>,
    fallback: Option<PathBuf>,
    /// The aircraft's gear is fixed, so gear buffet is left out.
    fixed_gear: bool,
}

impl Choice {
    /// What `haptics` asks for. A custom profile that will not load is played
    /// as fixed wing until it does.
    pub fn resolve(haptics: &HapticChoice, dirs: &Dirs, aircraft: &str) -> Choice {
        let label = match haptics.profile {
            HapticProfile::Off => "off".to_string(),
            HapticProfile::FixedWing => "fixed wing".to_string(),
            HapticProfile::Rotary => "rotary".to_string(),
            HapticProfile::RotaryGearBuffet => "rotary with gear buffet".to_string(),
            HapticProfile::Custom => match (&haptics.user, &haptics.file) {
                (Some(id), _) => format!("saved profile {id}"),
                (None, Some(file)) => format!("custom {file}"),
                (None, None) => "custom with no file, so fixed wing".to_string(),
            },
        };
        let fixed = HapticChoice::default().path(&dirs.shipped, &dirs.user);
        let own = haptics.path(&dirs.shipped, &dirs.user);
        let (path, fallback) = match haptics.profile {
            HapticProfile::Custom if own.is_some() => (own, fixed),
            HapticProfile::Custom => (fixed, None),
            _ => (own, None),
        };
        Choice {
            label: format!("{label} for {aircraft}"),
            path,
            fallback,
            fixed_gear: false,
        }
    }
}

/// What the main loop leaves for the thread.
#[derive(Default)]
struct Inbox {
    grips: Option<Vec<Grip>>,
    /// By [`GripKind`], in the order of [`GripKind::ALL`].
    choices: [Option<Choice>; 2],
}

/// Haptics for the run: started when the first grip with a motor turns up,
/// then told each time the grips or the aircraft's choice change.
pub struct Motors {
    dirs: Dirs,
    /// What the motors play now, kept for a thread not yet started. By
    /// [`GripKind`], in the order of [`GripKind::ALL`].
    chosen: [Choice; 2],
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
    /// Haptics with the profiles in `dirs`, not yet listening, fixed
    /// wing until an aircraft says otherwise.
    pub fn new(dirs: Dirs) -> Motors {
        Motors {
            chosen: resolve_all(&Haptics::default(), &dirs, "no aircraft yet"),
            dirs,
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

    /// The active aircraft profile's choices. Called every pass; only a
    /// change reaches the thread, and only for the grips it is for.
    pub fn choose(&mut self, haptics: &Haptics, aircraft: &str) {
        let choices = resolve_all(haptics, &self.dirs, aircraft);
        for (i, choice) in choices.into_iter().enumerate() {
            if choice == self.chosen[i] {
                continue;
            }
            self.chosen[i] = choice.clone();
            if let Some(running) = &self.running {
                running.inbox.lock().expect("inbox poisoned").choices[i] = Some(choice);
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

/// Every kind's choice, in the order of [`GripKind::ALL`].
fn resolve_all(haptics: &Haptics, dirs: &Dirs, aircraft: &str) -> [Choice; 2] {
    GripKind::ALL.map(|kind| Choice {
        fixed_gear: haptics.fixed_gear,
        ..Choice::resolve(haptics.choice(kind), dirs, aircraft)
    })
}

impl Drop for Motors {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Running {
    fn start(choices: [Choice; 2], grips: Vec<Grip>) -> Result<(Running, Option<PathBuf>)> {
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
            choices: choices.map(Some),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let inbox = Arc::clone(&inbox);
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("haptics".into())
                .spawn(move || Beat::new().run(&socket, &inbox, &stop))?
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

/// The profile's file, looked at every [`LOOK_EVERY`] and read again when it
/// has changed, so a curve saved in the editor is felt while flying.
struct ProfileFile {
    path: PathBuf,
    /// Leave gear buffet out: see [`Choice::fixed_gear`].
    fixed_gear: bool,
    /// The file as it was when last read through, whether or not it made
    /// sense, so a broken one is not read again until it changes.
    stamp: Option<(SystemTime, u64)>,
    /// The last failure said, so one that lasts is said once.
    said: Option<String>,
}

impl ProfileFile {
    /// The profile, ready to play, if the file is new or has changed since it
    /// was last read.
    fn read(&mut self) -> Result<Option<Player>, ProfileError> {
        let stamp = std::fs::metadata(&self.path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        if stamp.is_some() && stamp == self.stamp {
            return Ok(None);
        }
        match self.load(&self.path) {
            Ok(player) => {
                self.stamp = stamp;
                self.said = None;
                Ok(Some(player))
            }
            Err(e) => {
                // One that could not be opened, gone or held by whatever is
                // writing it, is tried again at the next look.
                if matches!(e, ProfileError::Parse(_)) {
                    self.stamp = stamp;
                }
                Err(e)
            }
        }
    }

    /// Read `path`, which is this file or the one played in its place.
    fn load(&self, path: &Path) -> Result<Player, ProfileError> {
        let mut profile = Profile::load(path)?;
        if self.fixed_gear {
            profile.effects.remove(GEAR_BUFFET);
        }
        let (player, notes) = Player::new(&profile);
        dlog::HAPTICS.context(&format!(
            "profile  {}: {}",
            path.display(),
            player.effects().collect::<Vec<_>>().join(", ")
        ));
        for note in notes {
            hlog(Level::Warn, &format!("profile  {note}"));
        }
        Ok(player)
    }

    /// Say why the file will not play and what does, unless that was the last
    /// thing said about it.
    fn complain(&mut self, kind: GripKind, e: &ProfileError, instead: &str) {
        let why = e.to_string();
        if self.said.as_ref() == Some(&why) {
            return;
        }
        hlog(
            Level::Warn,
            &format!(
                "profile  {}: {} will not load ({why}); {instead}",
                kind.name(),
                self.path.display()
            ),
        );
        self.said = Some(why);
    }
}

/// One kind of grip: what the aircraft chose for it, and the motors playing it.
struct Voice {
    kind: GripKind,
    /// `None` until the main loop has said.
    choice: Option<Choice>,
    /// `None` while there is no grip of this kind, the choice is off, or its
    /// file is unreadable.
    player: Option<Player>,
    /// Where the player came from, for reading it again.
    file: Option<ProfileFile>,
    /// Each grip, and what its motor was last sent.
    grips: Vec<(Grip, Option<u8>)>,
    /// What the flight has the motors at now.
    value: u8,
    /// What the editor is trying, played in place of the flight.
    trial: Option<Trial>,
}

/// Something the editor is trying on one kind of grip.
struct Trial {
    value: u8,
    began: Instant,
    /// The last ask. None for [`SILENCE`] ends it, so a motor never waits on
    /// an editor that has gone.
    asked: Instant,
}

impl Voice {
    fn new(kind: GripKind) -> Voice {
        Voice {
            kind,
            choice: None,
            player: None,
            file: None,
            grips: Vec::new(),
            value: 0,
            trial: None,
        }
    }

    /// A new set of grips. One kept from before keeps what it was sent; a new
    /// one is sent the current value. The profile is read when the first grip
    /// arrives and let go with the last.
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
                        "grip     {} on {} (part 0x{:04x}, motor index {}), plays the {}'s choice",
                        g.name,
                        g.device_name,
                        g.part_id,
                        g.index,
                        self.kind.name()
                    ),
                );
            }
            self.grips.push((g, sent));
        }
        match (old.is_empty(), self.grips.is_empty()) {
            (true, false) => self.load(),
            (false, true) => {
                self.player = None;
                self.file = None;
                self.value = 0;
                self.trial = None;
            }
            _ => {}
        }
    }

    /// Play what the aircraft's profile chose, from the next line.
    fn take_choice(&mut self, choice: Choice) {
        self.choice = Some(choice);
        self.quiet();
        if !self.grips.is_empty() {
            self.load();
        }
    }

    /// Read the chosen profile.
    fn load(&mut self) {
        self.player = None;
        self.file = None;
        let Some(choice) = self.choice.clone() else {
            return;
        };
        let kind = self.kind.name();
        hlog(Level::Info, &format!("profile  {kind}: {}", choice.label));
        let Some(path) = choice.path else {
            return;
        };
        let mut file = ProfileFile {
            path,
            fixed_gear: choice.fixed_gear,
            stamp: None,
            said: None,
        };
        match (file.read(), choice.fallback) {
            (Ok(player), _) => self.player = player,
            // The chosen file is still the one watched, so it plays as soon
            // as it can.
            (Err(e), Some(fallback)) => {
                file.complain(self.kind, &e, "fixed wing plays instead");
                match file.load(&fallback) {
                    Ok(player) => self.player = Some(player),
                    Err(e) => hlog(
                        Level::Warn,
                        &format!("profile  {kind}: {e}; its motors play nothing"),
                    ),
                }
            }
            (Err(e), None) => file.complain(self.kind, &e, "its motors play nothing"),
        }
        self.file = Some(file);
    }

    /// Play the file as it is now, if it has changed. One that will not load
    /// leaves the curves already playing.
    fn reload(&mut self) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        match file.read() {
            Ok(Some(player)) => {
                hlog(
                    Level::Info,
                    &format!(
                        "profile  {}: the file changed; playing it",
                        self.kind.name()
                    ),
                );
                self.player = Some(player);
            }
            Ok(None) => {}
            Err(e) => file.complain(self.kind, &e, "what was playing still does"),
        }
    }

    /// Play one line.
    fn play(&mut self, frame: &Frame, now: Instant, log: &mut dlog::Throttle) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        let kind = self.kind.name();
        let step = player.step(frame);
        for key in &step.fired {
            if let Some(line) = log.offer(
                &format!("fired:{kind}:{key}"),
                now,
                format!("fired    {kind}: {key} at sim time {:.2}", frame.t),
            ) {
                hlog(Level::Trace, &line);
            }
        }
        let value = motor_byte(step.strength);
        if value != self.value {
            let by = step.strongest.as_deref().unwrap_or("nothing");
            if let Some(line) = log.offer(
                &format!("motor:{kind}"),
                now,
                format!("motor    {kind}: {value:>3}  {by}"),
            ) {
                hlog(Level::Trace, &line);
            }
        }
        self.value = value;
    }

    /// Motors off and the flight forgotten.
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
        if let Some(player) = &mut self.player {
            player.reset();
        }
        self.value = 0;
    }

    /// What the editor asks to try, in place of whatever the flight plays.
    fn ask(&mut self, value: Option<u8>, now: Instant) -> Answer {
        if self.grips.is_empty() {
            return Answer::NoGrip;
        }
        let Some(value) = value else {
            self.end_trial();
            return Answer::Ok;
        };
        let trial = self.trial.get_or_insert_with(|| {
            hlog(
                Level::Info,
                &format!("try      {}: started", self.kind.name()),
            );
            Trial {
                value: 0,
                began: now,
                asked: now,
            }
        });
        trial.asked = now;
        trial.value = if now.duration_since(trial.began) < TRY_LONGEST {
            value
        } else {
            0
        };
        Answer::Ok
    }

    /// End a trial the editor has stopped sending for.
    fn expire_trial(&mut self, now: Instant) {
        if self
            .trial
            .as_ref()
            .is_some_and(|t| now.duration_since(t.asked) >= SILENCE)
        {
            self.end_trial();
        }
    }

    /// Back to what the flight plays, written whatever was sent before, as
    /// [`Voice::quiet`] writes its zero.
    fn end_trial(&mut self) {
        if self.trial.take().is_some() {
            hlog(
                Level::Info,
                &format!("try      {}: ended", self.kind.name()),
            );
            for (_, sent) in &mut self.grips {
                *sent = None;
            }
        }
    }

    /// Post the value to every grip that does not have it.
    fn push(&mut self) {
        let value = self.trial.as_ref().map_or(self.value, |t| t.value);
        for (grip, sent) in &mut self.grips {
            if *sent != Some(value) {
                grip.poster.post(grip.write(value));
                *sent = Some(value);
            }
        }
    }
}

/// The thread's state from one line to the next.
struct Beat {
    /// In the order of [`GripKind::ALL`].
    voices: [Voice; 2],
    last_line: Option<Instant>,
    throttle: dlog::Throttle,
    /// Lines that could not be read, said once a kind.
    refused: Vec<String>,
}

impl Beat {
    fn new() -> Beat {
        Beat {
            voices: GripKind::ALL.map(Voice::new),
            last_line: None,
            throttle: dlog::Throttle::default(),
            refused: Vec::new(),
        }
    }

    fn run(mut self, socket: &UdpSocket, inbox: &Mutex<Inbox>, stop: &AtomicBool) {
        let mut buf = [0u8; 2048];
        let mut next_look = Instant::now() + LOOK_EVERY;
        while !stop.load(Ordering::SeqCst) {
            let Inbox { grips, choices } =
                std::mem::take(&mut *inbox.lock().expect("inbox poisoned"));
            if let Some(grips) = grips {
                self.take_grips(grips);
            }
            for (voice, choice) in self.voices.iter_mut().zip(choices) {
                if let Some(choice) = choice {
                    voice.take_choice(choice);
                }
            }
            match socket.recv_from(&mut buf) {
                Ok((n, from)) => {
                    let text = String::from_utf8_lossy(&buf[..n]);
                    for line in text.lines().filter(|l| !l.trim().is_empty()) {
                        match Ask::parse(line) {
                            Some(ask) => {
                                let answer = self.ask(&ask, Instant::now());
                                let _ = socket.send_to(answer.to_string().as_bytes(), from);
                            }
                            None => self.line(line),
                        }
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::TimedOut
                        || e.kind() == std::io::ErrorKind::WouldBlock => {}
                // Windows reports an earlier send's failure on the next
                // receive: an answer to an editor that has gone.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
                // Anything else is said and waited out.
                Err(e) => self.refuse(&format!("reading: {e}")),
            }
            let now = Instant::now();
            if now >= next_look {
                next_look = now + LOOK_EVERY;
                for voice in &mut self.voices {
                    voice.reload();
                }
            }
            if self
                .last_line
                .is_some_and(|t| now.duration_since(t) >= SILENCE)
            {
                hlog(Level::Info, "lines    stopped coming; motors off");
                self.quiet();
            }
            for voice in &mut self.voices {
                voice.expire_trial(now);
            }
            self.push();
            for line in self.throttle.due(now) {
                hlog(Level::Trace, &line);
            }
        }
        for voice in &mut self.voices {
            voice.end_trial();
        }
        self.quiet();
        self.push();
        for line in self.throttle.due(Instant::now() + dlog::THROTTLE) {
            hlog(Level::Trace, &line);
        }
        hlog(Level::Info, "stopped  motors off");
    }

    /// Hand each voice the grips of its kind.
    fn take_grips(&mut self, grips: Vec<Grip>) {
        for voice in &mut self.voices {
            let own = grips.iter().filter(|g| g.kind == voice.kind);
            voice.take_grips(own.cloned().collect());
        }
    }

    fn ask(&mut self, ask: &Ask, now: Instant) -> Answer {
        self.voices
            .iter_mut()
            .find(|v| v.kind.name() == ask.grip)
            .map_or(Answer::NoGrip, |v| v.ask(ask.value, now))
    }

    fn line(&mut self, text: &str) {
        match Line::parse(text) {
            Ok(Line::Frame(frame)) => {
                let now = Instant::now();
                if self.last_line.is_none() {
                    hlog(Level::Info, &format!("lines    started at sim time {:.2}", frame.t));
                }
                self.last_line = Some(now);
                for voice in &mut self.voices {
                    voice.play(&frame, now, &mut self.throttle);
                }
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

    /// Every motor off and the flight forgotten, until lines come again.
    fn quiet(&mut self) {
        self.last_line = None;
        for voice in &mut self.voices {
            if voice.value != 0 {
                // Through the throttle, so a value it is holding back is
                // replaced by this one rather than written after it.
                let kind = voice.kind.name();
                if let Some(line) = self.throttle.offer(
                    &format!("motor:{kind}"),
                    Instant::now(),
                    format!("motor    {kind}:   0  stopped"),
                ) {
                    hlog(Level::Trace, &line);
                }
            }
            voice.quiet();
        }
    }

    fn refuse(&mut self, what: &str) {
        let kind = what.split(':').next().unwrap_or(what).to_string();
        if !self.refused.contains(&kind) {
            hlog(Level::Warn, &format!("lines    {what} (said once)"));
            self.refused.push(kind);
        }
    }

    fn push(&mut self) {
        for voice in &mut self.voices {
            voice.push();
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

    /// The user's in a folder within the shipped ones'.
    fn dirs(dir: &Path) -> Dirs {
        Dirs {
            shipped: dir.to_path_buf(),
            user: dir.join("user"),
        }
    }

    fn resolve(haptics: &HapticChoice, dir: &Path, aircraft: &str) -> Choice {
        Choice::resolve(haptics, &dirs(dir), aircraft)
    }

    fn player() -> Player {
        Player::new(&Profile::parse(PROFILE).unwrap()).0
    }

    fn grip(kind: GripKind, writer: &Writer) -> Grip {
        let (device, name, part_id) = match kind {
            GripKind::Throttle => ("Orion", "F15EX HANDLE L", 0xbf01),
            GripKind::Stick => ("ViperAce", "F16 JGRIP", 0xbe07),
        };
        Grip {
            device: device.into(),
            device_name: device.into(),
            name: name.into(),
            part_id,
            index: 0,
            kind,
            poster: writer.poster(),
        }
    }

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
        let mut beat = Beat::new();
        beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
        beat.voices[0].player = Some(player());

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
        let mut beat = Beat::new();
        beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
        beat.voices[0].player = Some(player());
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

    fn haptics(profile: HapticProfile, file: Option<&str>) -> HapticChoice {
        HapticChoice {
            profile,
            file: file.map(str::to_string),
            user: None,
        }
    }

    #[test]
    fn each_choice_resolves_to_its_file() {
        let dir = Path::new("shipped");
        let c = resolve(&haptics(HapticProfile::FixedWing, None), dir, "F-16C_50");
        assert_eq!(c.path, Some(dir.join("fixed-wing.json")));
        assert_eq!(c.label, "fixed wing for F-16C_50");
        let c = resolve(&haptics(HapticProfile::Rotary, None), dir, "UH-1H");
        assert_eq!(c.path, Some(dir.join("rotary.json")));
        let c = resolve(&haptics(HapticProfile::Off, None), dir, "UH-1H");
        assert_eq!(c.path, None, "off plays nothing");

        let saved = |id: &str| HapticChoice {
            user: Some(id.to_string()),
            ..haptics(HapticProfile::Custom, None)
        };
        let c = resolve(&saved("gentle"), dir, "UH-1H");
        assert_eq!(c.path, Some(dir.join("user").join("gentle.json")));
        assert_eq!(c.fallback, Some(dir.join("fixed-wing.json")));
        let c = resolve(&saved("../../secret"), dir, "UH-1H");
        assert_eq!(c.path, Some(dir.join("fixed-wing.json")), "not a way out");
    }

    /// A custom file that is gone plays fixed wing, and is played itself as
    /// soon as it is there.
    #[test]
    fn a_custom_file_that_is_gone_plays_fixed_wing_until_it_is_back() {
        let (dir, writer, mut beat) = flying("gone");
        let mine = dir.join("mine.json");
        let c = resolve(
            &haptics(HapticProfile::Custom, mine.to_str()),
            &dir,
            "F-16C_50",
        );
        assert_eq!(c.path, Some(mine.clone()));
        let voice = &mut beat.voices[0];
        voice.take_choice(c);
        assert_eq!(burst(voice), 255, "fixed wing");
        std::fs::write(&mine, profile_at(40)).unwrap();
        voice.reload();
        assert_eq!(burst(voice), 102, "its own, once there");
        drop(writer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A save is played without the lines stopping, and a file that breaks or
    /// goes keeps what was playing rather than turning to fixed wing.
    #[test]
    fn a_changed_file_is_played_and_a_broken_one_is_not() {
        let (dir, writer, mut beat) = flying("changed");
        let mine = dir.join("mine.json");
        std::fs::write(&mine, profile_at(80)).unwrap();
        let voice = &mut beat.voices[0];
        voice.take_choice(resolve(
            &haptics(HapticProfile::Custom, mine.to_str()),
            &dir,
            "F-16C_50",
        ));
        assert_eq!(burst(voice), 204);

        std::fs::write(&mine, profile_at(6)).unwrap();
        voice.reload();
        assert_eq!(burst(voice), 15, "the save is felt");

        std::fs::write(&mine, "{ half a prof").unwrap();
        voice.reload();
        assert_eq!(burst(voice), 15, "broken: the last good one plays");
        assert!(voice.file.as_ref().unwrap().said.is_some());

        std::fs::remove_file(&mine).unwrap();
        voice.reload();
        assert_eq!(burst(voice), 15, "gone: the last good one plays");

        std::fs::write(&mine, profile_at(100)).unwrap();
        voice.reload();
        assert_eq!(burst(voice), 255, "mended");
        assert_eq!(voice.file.as_ref().unwrap().said, None);
        drop(writer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The cannon at one strength, 0..=100, flat.
    fn profile_at(strength: u32) -> String {
        PROFILE.replace("100", &strength.to_string())
    }

    /// A folder with a fixed-wing profile in it, and a throttle grip fitted.
    fn flying(name: &str) -> (PathBuf, Writer, Beat) {
        let dir = std::env::temp_dir().join(format!("dsc-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fixed-wing.json"), PROFILE).unwrap();
        let writer = Writer::start("test", Box::new(Fake(Arc::default()))).unwrap();
        let mut beat = Beat::new();
        beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
        (dir, writer, beat)
    }

    /// Fire a cannon round and return what the motor is told.
    fn burst(voice: &mut Voice) -> u8 {
        for line in [
            "dsc-haptics 1 t=1.00 shells=10",
            "dsc-haptics 1 t=1.02 shells=8",
        ] {
            let Ok(Line::Frame(frame)) = Line::parse(line) else {
                panic!("a frame");
            };
            voice.play(&frame, Instant::now(), &mut dlog::Throttle::default());
        }
        let value = voice.value;
        voice.quiet();
        value
    }

    #[test]
    fn off_sends_the_grips_nothing_but_zero() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::start("test", Box::new(Fake(Arc::clone(&seen)))).unwrap();
        let mut beat = Beat::new();
        beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
        beat.voices[0].player = Some(player());
        beat.voices[0].take_choice(resolve(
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

    /// A try plays over the flight on its own grips only, and always ends:
    /// when told, when the asks stop, and after the longest allowed.
    #[test]
    fn a_try_plays_on_one_kind_of_grip_and_always_ends() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::start("test", Box::new(Fake(Arc::clone(&seen)))).unwrap();
        let mut beat = Beat::new();
        beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
        beat.push();
        assert_eq!(written(&seen, 1), [0]);
        let ask = |grip: &str, value| Ask {
            grip: grip.into(),
            value,
        };
        let now = Instant::now();
        assert_eq!(beat.ask(&ask("stick", Some(90)), now), Answer::NoGrip);
        assert_eq!(beat.ask(&ask("throttle", Some(90)), now), Answer::Ok);
        beat.push();
        assert_eq!(written(&seen, 2), [0, 90]);

        // The flight going quiet does not cut a try short, nor does it end
        // with what the flight had.
        beat.quiet();
        assert_eq!(beat.voices[0].trial.as_ref().unwrap().value, 90);
        beat.ask(&ask("throttle", None), now);
        beat.push();
        assert_eq!(written(&seen, 3).last(), Some(&0), "told to stop");

        beat.ask(&ask("throttle", Some(70)), now);
        beat.voices[0].expire_trial(now + SILENCE / 2);
        assert!(beat.voices[0].trial.is_some());
        beat.voices[0].expire_trial(now + SILENCE);
        assert!(beat.voices[0].trial.is_none(), "the editor went away");

        beat.ask(&ask("throttle", Some(70)), now);
        beat.ask(&ask("throttle", Some(70)), now + TRY_LONGEST);
        assert_eq!(beat.voices[0].trial.as_ref().unwrap().value, 0, "too long");
    }

    /// One grip off and the other on, and a change to one mid-burst leaves
    /// the other playing.
    #[test]
    fn the_throttle_and_the_stick_play_their_own_choice() {
        let start = |name: &str| {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let writer = Writer::start(name, Box::new(Fake(Arc::clone(&seen)))).unwrap();
            (seen, writer)
        };
        let (throttle, throttle_writer) = start("throttle");
        let (stick, stick_writer) = start("stick");
        let mut beat = Beat::new();
        beat.take_grips(vec![
            grip(GripKind::Throttle, &throttle_writer),
            grip(GripKind::Stick, &stick_writer),
        ]);
        beat.voices[0].player = Some(player());
        beat.push();
        // Waited for: the writer keeps only the newest value, so a burst
        // posted at once would replace this zero.
        assert_eq!(written(&throttle, 1), [0]);
        beat.line("dsc-haptics 1 t=1.00 shells=10");
        beat.line("dsc-haptics 1 t=1.02 shells=8");
        beat.push();
        assert_eq!(written(&throttle, 2), [0, 255]);
        assert_eq!(written(&stick, 1), [0], "the stick has no profile");

        let off = resolve(&haptics(HapticProfile::Off, None), Path::new("x"), "F-16C");
        beat.voices[1].take_choice(off.clone());
        beat.line("dsc-haptics 1 t=1.04 shells=8");
        beat.push();
        assert_eq!(beat.voices[0].value, 255, "the throttle's burst goes on");

        beat.voices[1].player = Some(player());
        beat.voices[0].take_choice(off);
        beat.line("dsc-haptics 1 t=1.06 shells=8");
        beat.line("dsc-haptics 1 t=1.08 shells=6");
        beat.push();
        assert_eq!(beat.voices[0].value, 0);
        assert_eq!(beat.voices[1].value, 255, "swapped");
        throttle_writer.finish(Duration::from_secs(1)).unwrap();
        stick_writer.finish(Duration::from_secs(1)).unwrap();
        assert_eq!(*throttle.lock().unwrap(), [0, 255, 0]);
        assert_eq!(stick.lock().unwrap().last(), Some(&255));
    }

    /// Fixed gear reads as gear down all flight, so gear buffet stays out
    /// even of a profile that turns it on.
    #[test]
    fn fixed_gear_never_plays_gear_buffet() {
        let dir = std::env::temp_dir().join(format!("dsc-fixed-gear-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let curve = PROFILE.trim_start_matches(r#"{"Leaf_fireCannonShells": "#);
        let both = format!(
            r#"{{"Leaf_dscGearBuffet": {{"enable": true, "xAxis": "Direct_trueAirSpeed", "xMax": 100,
                "points": {{"x": [0, 100], "cv": [{{"c": 0, "v": [50, 50]}}, {{"c": 1, "v": [50, 50]}}]}}}},
                "Leaf_fireCannonShells": {curve}"#
        );
        std::fs::write(dir.join("fixed-wing.json"), both).unwrap();
        let effects = |fixed_gear: bool| -> Vec<String> {
            let mut haptics = Haptics::default();
            haptics.fixed_gear = fixed_gear;
            let [choice, _] = resolve_all(&haptics, &dirs(&dir), "UH-1H");
            let writer = Writer::start("test", Box::new(Fake(Arc::default()))).unwrap();
            let mut beat = Beat::new();
            beat.voices[0].take_choice(choice);
            beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
            let player = beat.voices[0].player.as_ref().unwrap();
            player.effects().map(str::to_string).collect()
        };
        assert_eq!(
            effects(false),
            ["Leaf_dscGearBuffet", "Leaf_fireCannonShells"]
        );
        assert_eq!(effects(true), ["Leaf_fireCannonShells"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A profile is read only for a grip that is there to play it.
    #[test]
    fn a_profile_loads_when_its_grip_arrives() {
        let dir = std::env::temp_dir().join(format!("dsc-voices-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fixed-wing.json"), PROFILE).unwrap();
        let writer = Writer::start("test", Box::new(Fake(Arc::default()))).unwrap();
        let mut beat = Beat::new();
        let fixed = resolve(&haptics(HapticProfile::FixedWing, None), &dir, "F-16C");
        for voice in &mut beat.voices {
            voice.take_choice(fixed.clone());
        }
        beat.take_grips(vec![grip(GripKind::Throttle, &writer)]);
        assert!(beat.voices[0].player.is_some());
        assert!(beat.voices[1].player.is_none(), "no stick, nothing read");
        beat.take_grips(vec![
            grip(GripKind::Throttle, &writer),
            grip(GripKind::Stick, &writer),
        ]);
        assert!(beat.voices[1].player.is_some());
        beat.take_grips(Vec::new());
        assert!(beat.voices.iter().all(|v| v.player.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
