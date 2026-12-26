//! Headless driver and diagnostics.
//!
//! Exists ahead of the UI so every layer can be exercised on real hardware and a
//! real DCS-BIOS stream before any of it is wrapped in Tauri.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use dsc_bios::{BiosState, Listener, Write as BiosWrite};
use dsc_config::catalogue_build::{self, Freshness};
use dsc_config::daemon::{self, STOP_TIMEOUT};
use dsc_config::log::{self as dlog, Level};
use dsc_config::nightly_only::{Change, NightlyOnly};
use dsc_config::paths::{Layout, Paths};
use dsc_config::{
    file_stem, profile_name_for, Catalogue, DeviceInventory, DisplayCatalogue, PageLibrary, Pages,
    Profile, Profiles, Readout, Transport,
};
use dsc_config::{Flag, Place, Unsound};
use dsc_engine::{Batch, Cause, Drawn, Engine, Watcher};
use wctrl_hid::Device;

#[cfg(windows)]
mod buttons;
#[cfg(windows)]
mod endsession;
mod haptics;
#[cfg(windows)]
mod keyboard;
mod modifier;
mod notify;
mod page_keys;
mod panels;
mod simapppro;
use panels::{Panel, Protocol};

/// Say it on the console, as this has always done, and put it in the session
/// log with a timestamp in front.
///
/// The daemon is started hidden by the DCS hook, so the console it prints to
/// does not exist and the log is the only account anyone can read afterwards.
/// `kept` is for the facts that hold for the whole session: they are written
/// again at the top of a rolled log, so a file that begins mid-flight still
/// says which build, which profiles and which panels. `note` is for detail
/// worth keeping but not worth interrupting a console for.
macro_rules! say {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{line}");
        dlog::record(Level::Info, &line);
    }};
}

macro_rules! kept {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{line}");
        dlog::header(&line);
    }};
}

macro_rules! warn {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{line}");
        dlog::record(Level::Warn, &line);
    }};
}

macro_rules! note {
    ($($arg:tt)*) => {
        dlog::record(Level::Info, &format!($($arg)*))
    };
}

#[derive(Parser)]
#[command(name = "dcs-signal", about = "DCS Signal Converter", version = dsc_config::build_label())]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// DCS-BIOS's `doc/json` folder, the catalogue's source. Only needed once
    /// for an install outside Saved Games: the catalogue remembers it.
    #[arg(long, global = true)]
    bios: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// List connected WinCtrl HID interfaces.
    Devices,
    /// Ask a running converter to clear the panels and exit.
    Stop,
    /// Broadcast a heartbeat; every sub-part answers with its own id.
    Parts {
        #[arg(long, value_parser = parse_hex16, default_value = "0xbf05")]
        pid: u16,
    },
    /// Set one LED.
    Led {
        #[arg(long, value_parser = parse_hex16, default_value = "0xbf05")]
        pid: u16,
        #[arg(long, value_parser = parse_hex32, default_value = "0xbf05")]
        part: u32,
        #[arg(long)]
        index: u8,
        #[arg(long, default_value_t = 255)]
        value: u8,
    },
    /// Blink an LED a given number of times, for identification across a room.
    Blink {
        #[arg(long, value_parser = parse_hex16, default_value = "0xbf05")]
        pid: u16,
        #[arg(long, value_parser = parse_hex32, default_value = "0xbf05")]
        part: u32,
        #[arg(long, default_value_t = 1)]
        index: u8,
        #[arg(long, default_value_t = 5)]
        count: u32,
        #[arg(long, default_value_t = 6)]
        countdown: u32,
    },
    /// Map LED indices to physical lamps by observation.
    ///
    /// `--mode all` lights every index at once to reveal how many lamps exist;
    /// `--mode each` walks them one at a time so each can be named.
    Sweep {
        #[arg(long, value_parser = parse_hex16, default_value = "0xbf05")]
        pid: u16,
        #[arg(long, value_parser = parse_hex32, default_value = "0xbf05")]
        part: u32,
        #[arg(long, default_value = "all")]
        mode: String,
        #[arg(long, default_value_t = 0)]
        from: u8,
        #[arg(long, default_value_t = 31)]
        to: u8,
        #[arg(long, default_value_t = 3)]
        hold: u64,
        #[arg(long, default_value_t = 8)]
        countdown: u32,
    },
    /// Determine whether an on/off LED takes a magnitude, or only 0/1 with its
    /// brightness governed by a master dimmer.
    ProbeBrightness {
        #[arg(long, value_parser = parse_hex16, default_value = "0xbf05")]
        pid: u16,
        #[arg(long, value_parser = parse_hex32, default_value = "0xbf05")]
        part: u32,
        /// The dimmer believed to govern the test lamp (PTO2 SL = 2).
        #[arg(long, default_value_t = 2)]
        master: u8,
        /// An on/off lamp to observe (PTO2 HOOK = 17).
        #[arg(long, default_value_t = 17)]
        lamp: u8,
        #[arg(long, default_value_t = 8)]
        countdown: u32,
        /// Seconds to hold each phase.
        #[arg(long, default_value_t = 5)]
        hold: u64,
    },
    /// Put a test page on an MCDU's screen.
    ///
    /// Declares the grid, uploads a font, and paints every colour, both font
    /// sizes and the corners of the 24x14 grid. The screen keeps the page after
    /// this exits, and a power cycle clears the font.
    McduTest {
        /// Any panel with the MCDU screen. MCDU CAPTAIN 0xbb36, CO-PILOT
        /// 0xbb3e, OBSERVER 0xbb3a; the PFPs are in data/devices/winctrl.json.
        #[arg(long, value_parser = parse_hex16, default_value = "0xbb36")]
        pid: u16,
        /// Which part at that PID carries the screen.
        #[arg(long)]
        devices: Option<PathBuf>,
        /// Where `mcdu.json` is, which says the grid and the font upload.
        #[arg(long)]
        displays: Option<PathBuf>,
        /// Which of the display's fonts to use, by aircraft.
        #[arg(long, default_value = "A-10C_2")]
        aircraft: String,
        /// Screen brightness, 0..=255. Screen_Backlight, index 1.
        #[arg(long, default_value_t = 255)]
        brightness: u8,
        /// Skip the font upload, to see what the grid does with no font.
        #[arg(long)]
        no_font: bool,
    },
    /// Show the buttons a panel reports as its keys are pressed.
    ///
    /// Opens every collection under the PID and prints each press and release
    /// by the number Windows gives the button, which is the number SimAppPro
    /// lights and DCS binds, with the raw report beside it. Each press also
    /// says which of Ctrl, Shift and Alt the keyboard held at that moment. Only
    /// reads: nothing is sent to the panel.
    Buttons {
        /// CAPTAIN 0xbb36, CO-PILOT 0xbb3e, OBSERVER 0xbb3a.
        #[arg(long, value_parser = parse_hex16, default_value = "0xbb36")]
        pid: u16,
        /// Print every report that changes, not only those that move a button.
        #[arg(long)]
        raw: bool,
        /// Stop after this many seconds. Runs until Ctrl-C when omitted.
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// List every game controller and show its buttons as they are pressed.
    ///
    /// Asks DirectInput, as DCS does, so each button has the number DCS's
    /// controls give it (JOY_BTN12 is 12). These are the controllers and
    /// numbers a controller button page modifier can name. Only reads.
    Controllers {
        /// Stop after this many seconds. Runs until Ctrl-C when omitted.
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Keep SimAppPro's HID log while you work its lights, for a device report.
    ///
    /// SimAppPro writes every frame it sends a panel to its log when
    /// "HIDLog" is on in its config, and wraps the log in under a minute.
    /// This follows it as it grows and keeps everything but joystick polls in
    /// one file to attach to an issue. Only reads.
    SimappproCapture {
        /// The file to write.
        #[arg(long, default_value = "simapppro-capture.txt")]
        out: PathBuf,
        /// Stop after this many seconds. Runs until Ctrl-C when omitted.
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Listen to the DCS-BIOS export stream and report what arrives.
    Listen {
        #[arg(long, default_value_t = 15)]
        seconds: u64,
        /// Print every write rather than a summary.
        #[arg(long)]
        verbose: bool,
        /// Watch a signal, repeatable. Either a catalogue id such as
        /// --watch FLAP_POS, or a raw address:mask:shift in hex.
        ///
        /// Several watches share one timeline, which is the only way to see how
        /// signals line up: a gauge alone cannot say which detent it was
        /// travelling towards.
        #[arg(long)]
        watch: Vec<String>,
        /// Catalogue module for resolving watch names. Detected from the stream
        /// when omitted, which costs the first few samples.
        #[arg(long)]
        module: Option<String>,
        #[arg(long)]
        catalogue: Option<PathBuf>,
    },
    /// Name a signal by moving it in the cockpit.
    ///
    /// Reads every signal the loaded module publishes and reports what moved,
    /// fewest movements first, so a switch thrown once comes out above the
    /// gauges that never stop. This is learn mode without the editor window,
    /// and it is the way to find a control whose identifier nobody knows.
    Learn {
        /// Length of each watch window. Every window ends with a table and
        /// starts a fresh sheet, so several controls can be found in one run.
        #[arg(long, default_value_t = 5)]
        seconds: u64,
        /// Rows per table. A busy cockpit moves more than anyone can read.
        #[arg(long, default_value_t = 12)]
        top: usize,
        /// Catalogue module. Detected from the stream when omitted.
        #[arg(long)]
        module: Option<String>,
        #[arg(long)]
        catalogue: Option<PathBuf>,
    },
    /// Run the converter: watch DCS-BIOS and drive the panels.
    Run {
        #[arg(long)]
        devices: Option<PathBuf>,
        #[arg(long)]
        catalogue: Option<PathBuf>,
        #[arg(long)]
        profiles: Option<PathBuf>,
        /// Shipped profiles, copied into --profiles at startup for any name
        /// that is not there yet. Never overwrites one the user already has.
        #[arg(long)]
        defaults: Option<PathBuf>,
        /// The page library the profiles' slots point into.
        #[arg(long)]
        pages: Option<PathBuf>,
        /// Shipped pages, copied into --pages as the defaults are into
        /// --profiles.
        #[arg(long)]
        default_pages: Option<PathBuf>,
        /// Segment display maps, for panels with glass. A missing directory is
        /// not an error: most panels have none.
        #[arg(long)]
        displays: Option<PathBuf>,
        /// Signals the shipped defaults need from the DCS-BIOS nightly, so a
        /// warning can say so. Missing is fine: the warning is plainer.
        #[arg(long)]
        nightly_only: Option<PathBuf>,
        /// Print what would be written without opening any device. Lets the
        /// whole pipeline be checked against live DCS with no hardware present.
        #[arg(long)]
        dry_run: bool,
        /// Log every action on one timeline: the signals the active profile
        /// reads as they move, and every LED write by lamp name. Works with or
        /// without --dry-run, so it can be used while actually flying.
        #[arg(long)]
        verbose: bool,
        /// Stop after this many seconds. Runs until Ctrl-C when omitted.
        #[arg(long)]
        seconds: Option<u64>,
        /// Exit once the export stream has been quiet this long, having seen it
        /// at least once. Meant for the DCS hook: DCS-BIOS sends a frame 30
        /// times a second while a mission is loaded, so lasting silence means
        /// the mission ended or DCS is gone, and the panels should not be left
        /// lit either way.
        #[arg(long, value_name = "SECONDS")]
        exit_when_idle: Option<u64>,
        /// Where to write the session log. An installed copy writes it beside
        /// dcs.log in Saved Games\DCS\Logs, where a user already knows to look
        /// when something goes wrong; a checkout writes beside its own data, so
        /// a development run cannot roll away the log from the flight being
        /// debugged.
        #[arg(long, value_name = "DIR")]
        log_dir: Option<PathBuf>,
        /// Do not write a session log at all.
        #[arg(long)]
        no_log: bool,
        /// Leave every device of this protocol alone, as the benchmark does
        /// with `tc`, whose panels store every level they are sent. Repeatable.
        #[arg(long, value_name = "PROTOCOL")]
        skip_protocol: Vec<String>,
    },
    /// Drive a board running a DCS-BIOS sketch on a COM port, in DCS-BIOS's
    /// place.
    ///
    /// Steps one signal through the values given, holding each and sending
    /// it again while held, then sets it to 0. Only that signal's
    /// word and the end of update are sent, never the rest of the stream.
    /// One program can hold a COM port: close DCSBIOSBridge, or take this
    /// port out of it, first.
    BiosSerial {
        /// The board's port, such as COM3.
        #[arg(long)]
        port: String,
        /// The catalogue module the sketch was built against, such as
        /// FA-18C_hornet. Not needed for a raw address.
        #[arg(long)]
        module: Option<String>,
        /// A signal in --module, such as CONSOLES_DIMMER, or a raw
        /// address:mask:shift in hex.
        #[arg(long)]
        signal: String,
        /// The values to step through, comma separated.
        #[arg(
            long,
            value_delimiter = ',',
            default_value = "0,16384,32768,49152,65535"
        )]
        values: Vec<u16>,
        /// Seconds to hold each value.
        #[arg(long, default_value_t = 3)]
        hold: u64,
        #[arg(long, default_value_t = 8)]
        countdown: u32,
        /// DCSBIOSBridge's and the Arduino library's default.
        #[arg(long, default_value_t = 250_000)]
        baud: u32,
        /// Raise DTR on open. DCSBIOSBridge leaves it low by default; some
        /// boards reset when it rises.
        #[arg(long)]
        dtr: bool,
        #[arg(long)]
        catalogue: Option<PathBuf>,
    },
    /// Catalogue summary, or one module's signals.
    Catalogue {
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Runtime aircraft name, e.g. F-4E-45MC
        #[arg(long)]
        aircraft: Option<String>,
        /// Case-insensitive filter on identifier or description.
        #[arg(long)]
        find: Option<String>,
        /// Build the catalogue again even though it matches the installed
        /// DCS-BIOS. It is rebuilt on its own whenever the version changes.
        #[arg(long)]
        rebuild: bool,
    },
    /// List the signals the shipped defaults read that the latest stable
    /// DCS-BIOS lacks or reports differently. A release step: see
    /// `tools/nightly_only.py`, which fetches the stable release and runs this.
    NightlyOnly {
        /// The stable release's `doc/json` folder.
        #[arg(long)]
        stable: PathBuf,
        #[arg(long)]
        defaults: Option<PathBuf>,
        /// The nightly catalogue, built from the DCS-BIOS installed here.
        #[arg(long)]
        catalogue: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

fn parse_hex16(s: &str) -> Result<u16, std::num::ParseIntError> {
    let s = s.trim_start_matches("0x");
    u16::from_str_radix(s, 16)
}

fn parse_hex32(s: &str) -> Result<u32, std::num::ParseIntError> {
    let s = s.trim_start_matches("0x");
    u32::from_str_radix(s, 16)
}

fn open(pid: u16) -> Result<Device> {
    let api = hidapi::HidApi::new().context("opening HID API")?;
    Device::open(&api, pid).with_context(|| format!("opening device 0x{pid:04x}"))
}

/// Print each button a panel reports as it goes down and comes up.
#[cfg(windows)]
fn buttons_capture(pid: u16, raw: bool, seconds: Option<u64>) -> Result<()> {
    use std::sync::mpsc;

    let api = hidapi::HidApi::new().context("opening HID API")?;
    let paths: Vec<String> = wctrl_hid::enumerate(&api)
        .into_iter()
        .filter(|d| d.product_id == pid)
        .map(|d| d.path)
        .collect();
    if paths.is_empty() {
        anyhow::bail!("no device 0x{pid:04x} is connected");
    }

    // One thread per collection, as each read blocks until its collection
    // sends something, and the lines meet on one channel in arrival order.
    let (tx, rx) = mpsc::channel::<String>();
    let start = Instant::now();
    let mut readers = 0;
    for (n, path) in paths.iter().enumerate() {
        let collection = match buttons::Collection::open(path) {
            Ok(c) => c,
            Err(e) => {
                println!("collection {n}: could not open: {e}");
                continue;
            }
        };
        let ranges: Vec<String> = collection
            .buttons
            .iter()
            .map(|(id, first, last)| format!("report {id} buttons {first}-{last}"))
            .collect();
        println!(
            "collection {n}: usage page 0x{:04x} usage 0x{:04x}, input report {} bytes, {}",
            collection.usage_page,
            collection.usage,
            collection.report_len,
            if ranges.is_empty() {
                "no buttons".to_string()
            } else {
                ranges.join(", ")
            }
        );
        if collection.buttons.is_empty() && !raw {
            continue;
        }
        readers += 1;
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut last_report: Vec<u8> = Vec::new();
            let mut last_down: Vec<u16> = Vec::new();
            loop {
                if let Err(e) = collection.read(&mut buf) {
                    let _ = tx.send(format!("collection {n}: read failed: {e}"));
                    return;
                }
                if buf == last_report {
                    continue;
                }
                let t = start.elapsed().as_secs_f64();
                let hex = hex_trimmed(&buf);
                let down = collection
                    .pressed(&buf)
                    .unwrap_or_else(|| last_down.clone());
                let mut lines = Vec::new();
                let new: Vec<&u16> = down.iter().filter(|b| !last_down.contains(b)).collect();
                if !new.is_empty() {
                    // Read once per report, as close to the press as this gets.
                    let held: Vec<&str> =
                        keyboard::held_now().into_iter().map(|m| m.name()).collect();
                    let held = if held.is_empty() {
                        "none".to_string()
                    } else {
                        held.join("+")
                    };
                    for b in new {
                        lines.push(format!(
                            "{t:8.3}s  collection {n}  down {b:>3}  held {held:<14}  [{hex}]"
                        ));
                    }
                }
                for b in last_down.iter().filter(|b| !down.contains(b)) {
                    lines.push(format!(
                        "{t:8.3}s  collection {n}  up   {b:>3}  {:<20}  [{hex}]",
                        ""
                    ));
                }
                if lines.is_empty() && raw {
                    lines.push(format!(
                        "{t:8.3}s  collection {n}  report    {:<20}  [{hex}]",
                        ""
                    ));
                }
                for line in lines {
                    if tx.send(line).is_err() {
                        return;
                    }
                }
                last_report = buf.clone();
                last_down = down;
            }
        });
    }
    drop(tx);
    if readers == 0 {
        anyhow::bail!("no collection of 0x{pid:04x} declares buttons; --raw reads them anyway");
    }

    let running = Arc::new(AtomicBool::new(true));
    {
        let flag = Arc::clone(&running);
        ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst))
            .context("installing the Ctrl-C handler")?;
    }
    let deadline = seconds.map(|s| start + Duration::from_secs(s));
    println!("Press the keys one at a time. Ctrl-C to stop.");
    // The readers stay blocked in their reads when this returns, and go with
    // the process.
    while running.load(Ordering::SeqCst) && deadline.map_or(true, |d| Instant::now() < d) {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => println!("{line}"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn buttons_capture(_pid: u16, _raw: bool, _seconds: Option<u64>) -> Result<()> {
    anyhow::bail!("reading buttons is only built for Windows")
}

/// The USB vendor and product ids inside a DirectInput product GUID. A USB
/// controller's GUID is `PPPPVVVV-0000-0000-0000-504944564944`, the tail
/// spelling "PIDVID"; any other shape is not a USB device and has none.
fn usb_ids(product: &str) -> Option<(u16, u16)> {
    let hex: String = product.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 || !hex.to_ascii_uppercase().ends_with("504944564944") {
        return None;
    }
    let pid = u16::from_str_radix(&hex[0..4], 16).ok()?;
    let vid = u16::from_str_radix(&hex[4..8], 16).ok()?;
    Some((vid, pid))
}

/// Every controller DirectInput lists, then each button going down or up,
/// read from a controller as it sends something, until the time is up.
fn controllers_watch(seconds: Option<u64>) -> Result<()> {
    let (mut devices, failed) = dsc_input::open_all().context("listing the controllers")?;
    if devices.is_empty() && failed.is_empty() {
        println!("No game controllers are connected.");
        return Ok(());
    }
    for (n, d) in devices.iter().enumerate() {
        let c = d.controller();
        println!(
            "{n:>2}  {}  instance {}  product {}",
            c.name, c.instance, c.product
        );
        if let Some((vid, pid)) = usb_ids(&c.product) {
            println!("    vid 0x{vid:04x}  pid 0x{pid:04x}");
        }
    }
    for (c, e) in &failed {
        println!("    {}  could not open: {e}", c.name);
    }
    if devices.is_empty() {
        return Ok(());
    }
    // A controller just opened reads as nothing held for a moment, so what
    // is held to start with is read once it has settled.
    std::thread::sleep(dsc_input::SETTLE);
    let mut last: Vec<Vec<u16>> = devices
        .iter()
        .map(|d| d.pressed().unwrap_or_default())
        .collect();
    for (n, held) in last.iter().enumerate() {
        if !held.is_empty() {
            let held: Vec<String> = held.iter().map(u16::to_string).collect();
            println!("{n:>2}  held from the start: {}", held.join(" "));
        }
    }
    println!("Press buttons. Ctrl-C to stop.");
    let start = Instant::now();
    let until = seconds.map(|s| start + Duration::from_secs(s));
    // Each controller still answering, by the number it was listed under.
    let mut numbers: Vec<usize> = (0..devices.len()).collect();
    while !devices.is_empty() {
        let left = until.map(|u| u.saturating_duration_since(Instant::now()));
        if left.is_some_and(|l| l.is_zero()) {
            break;
        }
        let i = match dsc_input::wait_any(&devices, None, left)? {
            dsc_input::Woke::Changed(i) => i,
            dsc_input::Woke::Cancelled | dsc_input::Woke::TimedOut => break,
        };
        let t = start.elapsed().as_secs_f64();
        let (n, d) = (numbers[i], &devices[i]);
        let now = match d.pressed() {
            Ok(now) => now,
            Err(e) => {
                println!("{t:8.3}s  {n:>2}  {}: {e}", d.controller().name);
                devices.remove(i);
                numbers.remove(i);
                last.remove(i);
                continue;
            }
        };
        for b in now.iter().filter(|b| !last[i].contains(b)) {
            println!("{t:8.3}s  {n:>2}  down {b:>3}  {}", d.controller().name);
        }
        for b in last[i].iter().filter(|b| !now.contains(b)) {
            println!("{t:8.3}s  {n:>2}  up   {b:>3}  {}", d.controller().name);
        }
        last[i] = now;
    }
    Ok(())
}

/// A report as hex, without the run of zeros a padded report ends in.
#[cfg(windows)]
fn hex_trimmed(report: &[u8]) -> String {
    let end = report.iter().rposition(|&b| b != 0).map_or(1, |i| i + 1);
    let mut s = report[..end]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if end < report.len() {
        s.push_str(&format!(" (+{} zero)", report.len() - end));
    }
    s
}

fn mcdu_test(
    pid: u16,
    devices: &std::path::Path,
    displays: &std::path::Path,
    aircraft: &str,
    brightness: u8,
    no_font: bool,
) -> Result<()> {
    use dsc_config::mcdu_font::{font_upload, McduFont, PacketMap, UploadStep};
    use wctrl_hid::GridCell;

    let catalogue = DisplayCatalogue::load_dir(displays)?;
    // On the aircraft's own grid, where its CDU is another width.
    let display = catalogue
        .get("MCDU")
        .context("no MCDU display in that directory")?
        .for_aircraft(Some(aircraft));
    let grid = display
        .text
        .as_ref()
        .context("the MCDU display has no text grid")?;
    // The part is the panel's, not the screen's: the MCDU and each PFP carry
    // the same screen under their own part id.
    let inventory = DeviceInventory::load_dir(devices)?;
    let part = inventory
        .devices
        .iter()
        .find(|d| d.usb_pid.contains(pid))
        .with_context(|| format!("no device with pid {pid:#06x} in {}", devices.display()))?
        .part_with_display(&display.key)
        .with_context(|| format!("pid {pid:#06x} has no {} screen", display.key))?
        .part_id;
    let origin = (grid.origin[0], grid.origin[1]);
    let (rows, columns) = (grid.rows as u16, grid.columns as u16);
    let width = grid.columns;
    anyhow::ensure!(
        grid.rows == 14 && width >= 24,
        "the test page is laid out for 14 rows of at least 24"
    );

    let device = open(pid)?;
    // Whatever was drawn before, on any grid, wherever it sat.
    device.clear_surface(part)?;
    device.declare_grid(part, origin, rows, columns)?;
    device.paint_grid(&vec![GridCell::BLANK; width * 14])?;
    println!("grid declared {width}x14, screen blanked");

    if no_font {
        device.set_led(part, 1, brightness)?;
    } else {
        let file = grid
            .font_for(aircraft)
            .with_context(|| format!("no native font for {aircraft}"))?;
        let map = PacketMap::load(&grid.path(&grid.upload))?;
        let font = McduFont::load(&grid.path(file))?;
        let at = (grid.font_origin[0], grid.font_origin[1]);
        let mut reports = 0;
        for step in font_upload(&map, &font, part, at, brightness)? {
            match step {
                UploadStep::Report(r) => {
                    device.send_screen_reports(std::slice::from_ref(&r))?;
                    reports += 1;
                }
                UploadStep::SetLed { index, value } => device.set_led(part, index, value)?,
            }
        }
        println!("font {:?} uploaded in {reports} reports", font.name);
        // The upload declares a grid of its own; put ours back before painting.
        device.declare_grid(part, origin, rows, columns)?;
    }

    let mut cells = vec![GridCell::BLANK; width * 14];
    let mut put = |row: usize, col: usize, text: &str, fg: u8, small: bool| {
        for (i, ch) in text.chars().enumerate() {
            if col + i < width {
                cells[row * width + col + i] = GridCell {
                    ch,
                    fg,
                    bg: 0,
                    small,
                };
            }
        }
    };
    put(0, 0, "A", 2, false);
    put(0, 7, "MCDU TEST", 2, false);
    put(0, width - 1, "B", 2, false);
    let colours = [
        "AMBER", "WHITE", "CYAN", "GREEN", "MAGENTA", "RED", "YELLOW", "BROWN", "GREY", "KHAKI",
    ];
    for (n, name) in colours.iter().enumerate() {
        let row = 1 + n / 2;
        let col = (n % 2) * 12;
        put(row, col, &format!("{} {name}", n + 1), (n + 1) as u8, false);
    }
    put(7, 0, "LARGE ABCDEFGHIJKLMNOPQR", 4, false);
    put(8, 0, "small abcdefghijklmnopqr", 4, true);
    put(9, 0, "0123456789 ./-+:()*#%", 3, false);
    put(
        10,
        0,
        "\u{2610}\u{2190}\u{2191}\u{2192}\u{2193}\u{0394}\u{2b21}\u{00b0}",
        7,
        false,
    );
    put(12, 0, "INVERSE", 0, false);
    put(13, 0, "C", 2, false);
    put(13, 6, "ROW 14 OF 14", 1, false);
    put(13, width - 1, "D", 2, false);
    for c in &mut cells[12 * width..12 * width + 7] {
        c.bg = 4;
    }
    device.paint_grid(&cells)?;
    println!("test page painted on {width} columns: corners A B C D, ten colours, both font sizes");
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let bios = cli.bios.as_deref();
    // Anything not given on the command line comes from where the checkout
    // or the install keeps it.
    let paths = Paths::resolve();
    match cli.command {
        // Nothing is killed here. The running daemon is asked, and clears the
        // panels itself on the way out; a terminated one would leave them lit,
        // because the lamps latch and nothing else would be left to write them.
        Command::Stop => match daemon::request_stop(STOP_TIMEOUT) {
            Ok(true) => println!("Stopped. The panels are cleared."),
            Ok(false) => println!("No converter is running."),
            Err(e) => {
                println!("The converter did not stop: {e}");
                println!(
                    "It may be wedged. Nothing was killed, so the panels are as it left them."
                );
            }
        },
        Command::Devices => {
            // Asks every protocol this build knows, so a panel of a brand the
            // user has just plugged in shows up here even before anything can
            // drive it. The diagnostics below it stay single-protocol.
            let mut protocols = panels::all()?;
            for protocol in protocols.iter_mut() {
                for line in protocol.lines() {
                    println!("{line}");
                }
            }
            let mut any = false;
            for protocol in &protocols {
                for d in protocol.present()? {
                    any = true;
                    println!("{}  {}  {}", protocol.name(), d.ident, d.product);
                    if !d.serial.is_empty() {
                        println!("    serial {}", d.serial);
                    }
                }
            }
            if !any {
                println!(
                    "No devices found. Protocols this build can drive: {}.",
                    protocols
                        .iter()
                        .map(|p| p.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }

        Command::Parts { pid } => {
            let device = open(pid)?;
            let parts = device.discover_parts(Duration::from_millis(1500))?;
            if parts.is_empty() {
                println!("No replies. Is another program holding the device busy?");
            }
            for part in parts {
                println!("part 0x{part:04x}");
            }
        }

        Command::Led {
            pid,
            part,
            index,
            value,
        } => {
            let device = open(pid)?;
            // Clear anything already queued, so what we read back is a response
            // to this write rather than a report that arrived beforehand.
            device.drain_replies(Duration::from_millis(250));
            device.set_led(part, index, value)?;
            println!("part 0x{part:04x} led {index} = {value}");
            let replies = device.drain_replies(Duration::from_millis(400));
            if replies.is_empty() {
                println!("  no ack - the device did not answer this write");
            }
            for reply in replies {
                let echoed = reply.data.len() >= 3
                    && reply.data[0] == wctrl_hid::CMD_SET_LEDX
                    && reply.data[1] == index
                    && reply.data[2] == value;
                println!(
                    "  ack part 0x{:04x} {:02x?}{}",
                    reply.part_id,
                    reply.data,
                    if echoed { "  (matches our write)" } else { "" }
                );
            }
        }

        Command::McduTest {
            pid,
            devices,
            displays,
            aircraft,
            brightness,
            no_font,
        } => {
            let devices = devices.unwrap_or(paths.devices);
            let displays = displays.unwrap_or(paths.displays);
            mcdu_test(pid, &devices, &displays, &aircraft, brightness, no_font)?
        }

        Command::Blink {
            pid,
            part,
            index,
            count,
            countdown,
        } => {
            println!("Blinking part 0x{part:04x} led {index}, {count} times.");
            for n in (1..=countdown).rev() {
                println!("  starting in {n}...");
                std::thread::sleep(Duration::from_secs(1));
            }
            let device = open(pid)?;
            for n in 1..=count {
                device.set_led(part, index, 255)?;
                std::thread::sleep(Duration::from_millis(500));
                device.set_led(part, index, 0)?;
                std::thread::sleep(Duration::from_millis(400));
                println!("  blink {n}/{count}");
            }
        }

        Command::Sweep {
            pid,
            part,
            mode,
            from,
            to,
            hold,
            countdown,
        } => sweep(pid, part, &mode, from, to, hold, countdown)?,

        Command::ProbeBrightness {
            pid,
            part,
            master,
            lamp,
            countdown,
            hold,
        } => probe_brightness(pid, part, master, lamp, countdown, hold)?,

        Command::Buttons { pid, raw, seconds } => buttons_capture(pid, raw, seconds)?,

        Command::Controllers { seconds } => controllers_watch(seconds)?,

        Command::SimappproCapture { out, seconds } => simapppro::capture(&out, seconds)?,

        Command::Listen {
            seconds,
            verbose,
            watch,
            module,
            catalogue,
        } => {
            let catalogue = catalogue.unwrap_or(paths.catalogue);
            listen(
                seconds,
                verbose,
                &watch,
                module.as_deref(),
                &catalogue,
                bios,
            )?
        }

        Command::Learn {
            seconds,
            top,
            module,
            catalogue,
        } => {
            let catalogue = catalogue.unwrap_or(paths.catalogue);
            learn(seconds, top, module.as_deref(), &catalogue, bios)?
        }

        Command::Run {
            devices,
            catalogue,
            profiles,
            defaults,
            pages,
            default_pages,
            displays,
            nightly_only,
            dry_run,
            verbose,
            seconds,
            exit_when_idle,
            log_dir,
            no_log,
            skip_protocol,
        } => {
            // The lock first, before anything is read or opened, and the log
            // straight after it. Which process ends up driving the panels is
            // what decides whose account matters, and nothing settles that
            // except holding the lock: asking whether one is running and
            // starting anyway left a daemon that took over from a departing
            // one with no log at all, which is the very case worth reading.
            //
            // A second daemon must not rotate the log the first is writing
            // either. The rename happens under the live handle, so the flight
            // would carry on into a file called .bak that the next start
            // deletes. Holding the lock means that cannot happen.
            let lock = if dry_run {
                None
            } else {
                match daemon::take_instance_lock() {
                    Ok(socket) => Some(socket),
                    Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                        // Said on the console alone: the log belongs to the
                        // daemon that has the panels, and this one has not.
                        println!(
                            "Another DCS Signal Converter daemon is already running and driving the panels.\n\
                             Leaving it alone. Stop it first if you meant to replace it."
                        );
                        return Ok(());
                    }
                    Err(e) => return Err(e).context("claiming the single-instance lock"),
                }
            };
            // A dry run holds no lock, because it writes nothing and is allowed
            // alongside a real daemon. It keeps a log where that cannot take
            // one away from a daemon that is flying: a folder named for it, or
            // nobody else holding the default one.
            let named = log_dir.is_some();
            let dir = log_dir.unwrap_or_else(|| default_log_dir(&paths));
            if no_log {
            } else if lock.is_some() || named || !daemon::is_running() {
                start_log(&dir, &paths);
            } else {
                println!(
                    "a converter is running and keeping the log in {}; this run leaves it alone",
                    dir.display()
                );
            }
            let web_page = paths.web_page();
            // Only the daemon that has the panels asks, so a second one turned
            // away above, or a dry run beside a flight, never adds a notice.
            let settings_path = paths.settings.clone();
            let release = lock
                .is_some()
                .then(|| start_release_check(&settings_path))
                .flatten();
            let result = run(
                &devices.unwrap_or(paths.devices),
                &paths.user_devices,
                &catalogue.unwrap_or(paths.catalogue),
                &profiles.unwrap_or(paths.profiles.active),
                &defaults.unwrap_or(paths.profiles.defaults),
                &pages.unwrap_or(paths.pages.active),
                &default_pages.unwrap_or(paths.pages.defaults),
                &displays.unwrap_or(paths.displays),
                &haptics::Dirs {
                    shipped: paths.haptics,
                    user: paths.user_haptics,
                },
                &nightly_only.unwrap_or(paths.nightly_only),
                &paths.settings,
                &web_page,
                bios,
                dry_run,
                verbose,
                seconds,
                exit_when_idle,
                &skip_protocol,
                lock,
            );
            // Logged before it is returned, because returning it prints it to a
            // console that, started by the hook, nobody is watching. This is the
            // line a user's report needs most: the panels stopped, and why.
            if let Err(e) = &result {
                dlog::record(Level::Error, &format!("stopped  by an error: {e:#}"));
            } else {
                dlog::record(Level::Info, "stopped  cleanly");
            }
            // Only when DCS has closed: the user is back on the desktop and out
            // of VR. A stop asked for, Ctrl-C or an error is not that moment.
            // `run` has returned, so the panels and the lock are already let
            // go, and a DCS restarted while this waits gets a fresh converter.
            if let (Ok(Ended::DcsClosed), Some(release)) = (&result, release) {
                offer_release(release, &settings_path);
            }
            result?;
        }

        Command::BiosSerial {
            port,
            module,
            signal,
            values,
            hold,
            countdown,
            baud,
            dtr,
            catalogue,
        } => bios_serial(
            &port,
            module.as_deref(),
            &signal,
            &values,
            hold,
            countdown,
            baud,
            dtr,
            &catalogue.unwrap_or(paths.catalogue),
            bios,
        )?,

        Command::Catalogue {
            dir,
            aircraft,
            find,
            rebuild,
        } => {
            let dir = dir.unwrap_or(paths.catalogue);
            catalogue(&dir, aircraft.as_deref(), find.as_deref(), bios, rebuild)?
        }

        Command::NightlyOnly {
            stable,
            defaults,
            catalogue,
            out,
        } => nightly_only(
            &stable,
            &defaults.unwrap_or(paths.profiles.defaults),
            &catalogue.unwrap_or(paths.catalogue),
            &out.unwrap_or(paths.nightly_only),
            bios,
        )?,
    }
    Ok(())
}

/// Where the session log goes when nothing says otherwise.
///
/// An installed copy writes beside `dcs.log`, because that is the folder users
/// already zip up when they report something, and having the two side by side
/// is what lets a panel going dark be lined up against what DCS was doing.
/// Anything else is a checkout or a test, and writes beside its own data: a
/// five second `--dry-run` must not roll away the log from the flight that is
/// actually being debugged.
fn default_log_dir(paths: &Paths) -> PathBuf {
    match paths.layout {
        Layout::Installed => dsc_config::paths::dcs_saved_games().join("Logs"),
        _ => paths
            .devices
            .parent()
            .unwrap_or(Path::new("."))
            .join("logs"),
    }
}

/// Open the session log and write what is true before the run starts.
///
/// A log that cannot be opened is said once on the console and then forgotten:
/// the daemon's job is to drive the panels, and it does that with or without
/// somewhere to write about it.
fn start_log(dir: &Path, paths: &Paths) {
    // DCS's Logs folder is where this belongs, but it is found through the
    // registry and a wrong answer there must not cost the log entirely. The
    // fallback is the folder this product already writes profiles to, which it
    // is known to be able to write.
    let fallback = dsc_config::paths::writable_dir().join("Logs");
    let opened = dlog::start(dir).or_else(|first| {
        println!("{} could not be opened for a log ({first})", dir.display());
        dlog::start(&fallback)
    });
    match opened {
        Ok(path) => println!("logging to {}", path.display()),
        Err(e) => {
            println!(
                "no session log: {} could not be opened either ({e})",
                fallback.display()
            );
            return;
        }
    }
    // Panics in a hidden process are otherwise invisible: the daemon simply
    // vanishes and the panels stay lit with nothing to say why.
    dlog::catch_panics();
    dlog::header(&format!(
        "run      DCS Signal Converter {}",
        dsc_config::build_label()
    ));
    dlog::header(&format!(
        "run      {}",
        std::env::args().collect::<Vec<_>>().join(" ")
    ));
    dlog::header(&format!("run      files found as {:?}", paths.layout));
}

/// Discover which LED indices drive a physical lamp.
///
/// The vendor's `DeviceConfig.js` names are not trustworthy past the few we have
/// verified: index 17 acks and lights nothing. Measuring beats inheriting a
/// table, so this drives indices directly and lets the operator name them.
fn sweep(
    pid: u16,
    part: u32,
    mode: &str,
    from: u8,
    to: u8,
    hold: u64,
    countdown: u32,
) -> Result<()> {
    anyhow::ensure!(from <= to, "--from must not exceed --to");
    let all = match mode {
        "all" => true,
        "each" => false,
        other => anyhow::bail!("--mode wants 'all' or 'each', got {other:?}"),
    };

    println!("Sweeping part {part:#06x}, indices {from}..={to}, mode '{mode}'.");
    for n in (1..=countdown).rev() {
        println!("  starting in {n}...");
        std::thread::sleep(Duration::from_secs(1));
    }
    println!();

    let device = open(pid)?;
    // Always start from a known dark panel so anything lit is ours.
    for index in from..=to {
        device.set_led(part, index, 0)?;
    }
    std::thread::sleep(Duration::from_millis(400));

    if all {
        println!("  ALL indices {from}..={to} -> 255. Count what lights up.");
        for index in from..=to {
            device.set_led(part, index, 255)?;
        }
        std::thread::sleep(Duration::from_secs(hold.max(5)));
        println!("  clearing.");
        for index in from..=to {
            device.set_led(part, index, 0)?;
        }
    } else {
        for index in from..=to {
            println!("  index {index:>2}");
            device.set_led(part, index, 255)?;
            std::thread::sleep(Duration::from_secs(hold));
            device.set_led(part, index, 0)?;
            std::thread::sleep(Duration::from_millis(350));
        }
        println!("\nName the lamp that lit at each index; indices that did nothing are unused.");
    }
    Ok(())
}

/// Walk a sequence of states that separates two hypotheses:
///
///   A. the on/off lamp takes a magnitude, like the dimmers do
///   B. it takes only on/off, and `master` scales it behind the scenes
///
/// Phases 1-3 vary only the lamp's value at full master: if they look identical,
/// the lamp ignores magnitude. Phase 4 lowers the master *without rewriting the
/// lamp*: if the lamp dims anyway, the master is applied live rather than at
/// write time, which decides whether we must re-send lamps when the master moves.
fn probe_brightness(
    pid: u16,
    part: u32,
    master: u8,
    lamp: u8,
    countdown: u32,
    hold: u64,
) -> Result<()> {
    let phases: &[(&str, u8, u8, &str)] = &[
        ("1", 255, 1, "master FULL, lamp = 1"),
        ("2", 255, 128, "master FULL, lamp = 128"),
        ("3", 255, 255, "master FULL, lamp = 255"),
        ("4", 40, 255, "master LOW (40), lamp unchanged at 255"),
        ("5", 40, 1, "master LOW (40), lamp rewritten as 1"),
        ("6", 255, 0, "lamp off, master restored"),
    ];

    println!("Probing part {part:#06x}: master dimmer index {master}, test lamp index {lamp}.");
    println!("Watch the lamp. Each phase holds {hold}s and is announced before it starts.\n");
    for n in (1..=countdown).rev() {
        println!("  starting in {n}...");
        std::thread::sleep(Duration::from_secs(1));
    }
    println!();

    let device = open(pid)?;
    for (name, master_value, lamp_value, description) in phases {
        println!("  PHASE {name}: {description}");
        device.set_led(part, master, *master_value)?;
        device.set_led(part, lamp, *lamp_value)?;
        std::thread::sleep(Duration::from_secs(hold));
    }
    device.set_led(part, lamp, 0)?;

    println!(
        "\nWhat to report, per phase:\n\
         \x20 1 vs 2 vs 3 identical      -> the lamp ignores magnitude; it is on/off only\n\
         \x20 1 < 2 < 3 in brightness    -> the lamp is dimmable after all\n\
         \x20 4 dimmer than 3            -> the master scales lamps live\n\
         \x20 4 same as 3                -> the master only applies to writes made after it changes\n\
         \x20 5 same as 4                -> confirms the lamp value is a boolean"
    );
    Ok(())
}

/// How a watched signal is read out of the stream, and what it last read.
///
/// A string is not a wide number. DCS-BIOS packs it two bytes to a word across
/// several addresses, so the whole run has to be reassembled before it can be
/// compared with what was seen last, and it is read with `text` rather than
/// `string` so the padding survives. On a display field the padding is the
/// layout: the Hornet UFC scratchpad is right aligned in its window.
enum Reading {
    Number {
        mask: u16,
        shift: u8,
        last: Option<u16>,
    },
    Text {
        len: u16,
        last: Option<String>,
    },
}

/// One signal being followed, and the last value seen for it.
struct Watch {
    label: String,
    address: u16,
    reading: Reading,
}

/// Parse `address:mask:shift` in hex. `None` for anything else, which is then
/// treated as a catalogue signal id.
fn parse_watch_triple(spec: &str) -> Option<(u16, u16, u8)> {
    let parts: Vec<&str> = spec.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        u16::from_str_radix(parts[0].trim_start_matches("0x"), 16).ok()?,
        u16::from_str_radix(parts[1].trim_start_matches("0x"), 16).ok()?,
        parts[2].parse::<u8>().ok()?,
    ))
}

fn listen(
    seconds: u64,
    verbose: bool,
    watch: &[String],
    module: Option<&str>,
    catalogue_dir: &PathBuf,
    bios: Option<&Path>,
) -> Result<()> {
    // Only load the catalogue when a watch is given by name.
    let needs_names = watch.iter().any(|w| parse_watch_triple(w).is_none());
    let cat = if needs_names {
        Some(load_catalogue(catalogue_dir, bios)?)
    } else {
        None
    };

    let mut watches: Vec<Watch> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    for spec in watch {
        match parse_watch_triple(spec) {
            // A raw triple is always a number: naming a string signal by
            // address would also have to say how long it is.
            Some((address, mask, shift)) => watches.push(Watch {
                label: spec.clone(),
                address,
                reading: Reading::Number {
                    mask,
                    shift,
                    last: None,
                },
            }),
            None => unresolved.push(spec.clone()),
        }
    }

    // Resolve names now if the module was given, otherwise once the stream says
    // what we are flying.
    let mut resolve_from = module.map(str::to_string);
    let mut resolved = false;

    let mut listener = Listener::bind(Ipv4Addr::UNSPECIFIED)
        .context("joining the DCS-BIOS multicast group on 239.255.50.10:5010")?;
    listener.set_read_timeout(Some(Duration::from_millis(500)))?;
    read_sources_or_say(&mut listener);

    println!("Listening for {seconds}s on 239.255.50.10:5010. Start a mission in DCS.");
    if !unresolved.is_empty() && resolve_from.is_none() {
        println!(
            "Resolving {} watch name(s) once the aircraft is known.",
            unresolved.len()
        );
    }

    let mut state = BiosState::new();
    let mut writes: Vec<BiosWrite> = Vec::new();
    let (mut datagrams, mut total) = (0u64, 0u64);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(seconds);

    // Without this, Ctrl-C kills the process outright: the summary never prints
    // and Windows reports 0xc000013a, which reads like a crash and is not one.
    let running = Arc::new(AtomicBool::new(true));
    {
        let flag = Arc::clone(&running);
        ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst))
            .context("installing the Ctrl-C handler")?;
    }

    while Instant::now() < deadline && running.load(Ordering::SeqCst) {
        writes.clear();
        match listener.recv(&mut writes) {
            Ok(_) => datagrams += 1,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e).context("receiving from the export stream"),
        }
        for w in &writes {
            total += 1;
            state.apply(*w);
            if verbose {
                println!("  {:#06x} = {:#06x}", w.address, w.value);
            }
        }

        if !resolved && !unresolved.is_empty() {
            if resolve_from.is_none() {
                if let Some(raw) = state.string(0, 24) {
                    let name = raw.trim().to_string();
                    if !name.is_empty() {
                        println!("  aircraft {name}");
                        resolve_from = cat
                            .as_ref()
                            .and_then(|c| c.for_aircraft(&name))
                            .map(|m| m.module.clone());
                        if resolve_from.is_none() {
                            println!("  no catalogue entry for {name}; names cannot resolve");
                            resolved = true;
                        }
                    }
                }
            }
            if let (Some(key), Some(c)) = (resolve_from.as_deref(), cat.as_ref()) {
                if let Some(m) = c.module(key) {
                    for id in &unresolved {
                        match m.signal(id).and_then(|sig| sig.primary()) {
                            Some(o) if o.r#type == "string" => {
                                // max_length is what DCS-BIOS sizes a string
                                // by; without it there is no way to know where
                                // the field ends, so say so rather than guess.
                                match o.max_length {
                                    Some(len) => {
                                        println!(
                                            "  watching {id} as {len} characters at {:#06x}",
                                            o.address
                                        );
                                        watches.push(Watch {
                                            label: id.clone(),
                                            address: o.address,
                                            reading: Reading::Text { len, last: None },
                                        });
                                    }
                                    None => println!(
                                        "  {id} is a string with no max_length; cannot read it"
                                    ),
                                }
                            }
                            Some(o) => {
                                println!(
                                    "  watching {id} at {:#06x} & {:#06x} >> {}",
                                    o.address,
                                    o.mask.unwrap_or(u16::MAX),
                                    o.shift
                                );
                                watches.push(Watch {
                                    label: id.clone(),
                                    address: o.address,
                                    reading: Reading::Number {
                                        mask: o.mask.unwrap_or(u16::MAX),
                                        shift: o.shift,
                                        last: None,
                                    },
                                });
                            }
                            None => println!("  {id} is not a signal in module {key}"),
                        }
                    }
                    resolved = true;
                }
            }
        }

        // Elapsed milliseconds, so a plateau reads as a gap in time rather than
        // having to be inferred from the shape of the numbers.
        let elapsed = started.elapsed().as_millis();
        for w in &mut watches {
            let label = &w.label;
            match &mut w.reading {
                Reading::Number { mask, shift, last } => {
                    let now = state.value(w.address, *mask, *shift);
                    if now != *last {
                        match now {
                            Some(v) => println!("{elapsed:>7} ms  {label:<32} = {v}"),
                            None => println!("{elapsed:>7} ms  {label:<32} = (unset)"),
                        }
                        *last = now;
                    }
                }
                Reading::Text { len, last } => {
                    let now = state.text(w.address, *len);
                    if now != *last {
                        match &now {
                            // Quoted, because on a display field the spaces are
                            // the layout. Printing it bare would make a right
                            // aligned scratchpad indistinguishable from a left
                            // aligned one.
                            Some(s) => println!("{elapsed:>7} ms  {label:<32} = {s:?}"),
                            None => println!("{elapsed:>7} ms  {label:<32} = (unset)"),
                        }
                        *last = now;
                    }
                }
            }
        }
    }

    println!(
        "\n{datagrams} datagrams, {total} writes, {} distinct addresses.",
        state.len()
    );
    if state.is_empty() {
        println!(
            "Nothing received. Check DCS is running with a mission loaded, that DCS-BIOS is\n\
             installed in Saved Games/DCS/Scripts, and that no firewall rule is blocking\n\
             multicast on this interface."
        );
    }
    Ok(())
}

/// Read the sources' port too, for `listen` and `learn`. When the converter
/// already holds it, these tools go without rather than take lines from it.
fn read_sources_or_say(listener: &mut Listener) {
    if let Err(e) = listener.read_sources() {
        println!(
            "Not reading DSC-Sources on 127.0.0.1:{} ({e}); is the converter running?",
            dsc_bios::SOURCES_PORT
        );
    }
}

/// Learn mode on the command line.
///
/// Windows rather than one long capture. A single table over a whole flight
/// would list every signal in the module; a table per window is one answer per
/// thing the user did, and re-arming keeps the map so the second control is
/// found as fast as the first.
fn learn(
    seconds: u64,
    top: usize,
    module: Option<&str>,
    catalogue_dir: &PathBuf,
    bios: Option<&Path>,
) -> Result<()> {
    let cat = load_catalogue(catalogue_dir, bios)?;

    let mut listener = Listener::bind(Ipv4Addr::UNSPECIFIED)
        .context("joining the DCS-BIOS multicast group on 239.255.50.10:5010")?;
    listener.set_read_timeout(Some(Duration::from_millis(250)))?;
    read_sources_or_say(&mut listener);

    let running = Arc::new(AtomicBool::new(true));
    {
        let flag = Arc::clone(&running);
        ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst))
            .context("installing the Ctrl-C handler")?;
    }

    // The module has to be known before a watcher can exist, and until the
    // stream names the aircraft there is nothing to look one up by. Reading the
    // name costs about a second, which is the same wait the editor has.
    let mut watcher: Option<Watcher> = None;
    let mut names = BiosState::new();
    let mut writes: Vec<BiosWrite> = Vec::new();
    let mut announced = false;
    let mut window_ends = Instant::now() + Duration::from_secs(seconds);

    match module {
        Some(key) => println!("Learning signals of {key}. Ctrl-C to stop."),
        None => println!("Waiting for DCS to say what you are flying. Ctrl-C to stop."),
    }

    while running.load(Ordering::SeqCst) {
        writes.clear();
        match listener.recv(&mut writes) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e).context("receiving from the export stream"),
        }
        let now = Instant::now();

        let watching = match &mut watcher {
            Some(w) => w,
            None => {
                for write in &writes {
                    names.apply(*write);
                }
                let key = match module {
                    Some(key) => key.to_string(),
                    None => {
                        let Some(aircraft) = names.string(0, 24) else {
                            continue;
                        };
                        let aircraft = aircraft.trim().to_string();
                        if aircraft.is_empty() {
                            continue;
                        }
                        match cat.for_aircraft(&aircraft) {
                            Some(m) => {
                                println!("  flying {aircraft}, which is module {}", m.module);
                                m.module.clone()
                            }
                            None => {
                                println!("  flying {aircraft}, which is not in the catalogue");
                                return Ok(());
                            }
                        }
                    }
                };
                let Some(m) = cat.module(&key) else {
                    anyhow::bail!("{key} is not in {}", catalogue_dir.display());
                };
                println!("  watching {} signals", m.signals.len());
                window_ends = now + Duration::from_secs(seconds);
                watcher.insert(Watcher::new(m, now))
            }
        };

        watching.ingest(&writes, now);
        if watching.ready() && !announced {
            println!("  ready. Flip something in the cockpit.");
            println!();
            announced = true;
        }
        if now < window_ends {
            continue;
        }
        window_ends = now + Duration::from_secs(seconds);
        if !watching.ready() {
            continue;
        }

        let changes = watching.changes();
        watching.rearm(now);
        if changes.is_empty() {
            continue;
        }

        println!("{:>5}  {:<34} {}", "moves", "signal", "value");
        for change in changes.iter().take(top) {
            // Quoted for a string and bare for a number, for the reason the
            // verbose log quotes them: on a display field the spaces are the
            // layout, and " 1" and "1 " are different readings.
            let show = |v: &str| {
                if change.text {
                    format!("{v:?}")
                } else {
                    v.to_string()
                }
            };
            let from = change.from.as_deref().map(show).unwrap_or_default();
            let description = cat
                .module(watching.module())
                .and_then(|m| m.signal(&change.id))
                .map(|s| s.description.as_str())
                .unwrap_or_default();
            println!(
                "{:>5}  {:<34} {} -> {}   {}",
                change.moves,
                change.id,
                from,
                show(&change.to),
                description
            );
        }
        if changes.len() > top {
            println!(
                "  and {} more, which moved less recently",
                changes.len() - top
            );
        }
        println!();
    }
    Ok(())
}

/// What the DCS-BIOS running inside DCS says it is, against the catalogue.
enum Running {
    /// Its version string has not arrived yet.
    NotYet,
    Matches,
    /// It said something else. Also what a version read from the wrong
    /// address looks like, which is itself a sign the catalogue is wrong.
    Differs(String),
    /// The catalogue has nowhere to read a version from.
    Unreported,
}

fn running_version(engine: &Engine) -> Running {
    let Some((address, len)) = engine.catalogue().version_signal() else {
        return Running::Unreported;
    };
    let Some(running) = engine.state().string(address, len) else {
        return Running::NotYet;
    };
    let running = running.trim().to_string();
    if running.is_empty() {
        return Running::NotYet;
    }
    if engine.catalogue().bios_version() == Some(running.as_str()) {
        Running::Matches
    } else {
        Running::Differs(running)
    }
}

/// Write `data/nightly-only.json`: what the defaults read that stable lacks.
///
/// The stable catalogue is built into a temporary folder with the same builder
/// the apps use, so both sides are read the same way.
fn nightly_only(
    stable: &Path,
    defaults: &Path,
    catalogue_dir: &Path,
    out: &Path,
    bios: Option<&Path>,
) -> Result<()> {
    let nightly = load_catalogue(catalogue_dir, bios)?;
    if nightly
        .bios_version()
        .is_some_and(|v| !v.contains("nightly"))
    {
        println!(
            "note: the installed DCS-BIOS is {}, not a nightly",
            nightly.bios_version().unwrap_or_default()
        );
    }
    let version = catalogue_build::installed_version(stable)
        .unwrap_or_else(|| catalogue_build::UNKNOWN_VERSION.to_string());
    let scratch = std::env::temp_dir().join(format!("dsc-stable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    catalogue_build::build(stable, &scratch, &version)
        .with_context(|| format!("building a catalogue from {}", stable.display()))?;
    let stable_cat = Catalogue::load_dir(&scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    let stable_cat = stable_cat.context("reading the stable catalogue back")?;

    let mut profiles = Vec::new();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(defaults)
        .with_context(|| format!("reading {}", defaults.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    paths.sort();
    for path in paths {
        profiles.push(Profile::load(&path).with_context(|| format!("reading {}", path.display()))?);
    }
    // The shipped pages read signals too, and live beside the defaults
    // rather than in them. Each module's pages go in as one more profile
    // holding every page's fields, which is all the comparison reads.
    let pages = PageLibrary::load_dir(&defaults.with_file_name("default-pages"));
    // A page file that will not load would drop its signals from the list
    // without a word, and the list would pass for current.
    if !pages.broken.is_empty() {
        let why: Vec<String> = pages
            .broken
            .iter()
            .map(|(stem, e)| format!("{stem}: {e}"))
            .collect();
        anyhow::bail!("default pages that will not load:\n  {}", why.join("\n  "));
    }
    for (module, file) in &pages.files {
        let mut p = Profile::stub(
            &format!("the {module} pages"),
            module,
            module,
            &DeviceInventory {
                devices: Vec::new(),
            },
        );
        p.readouts = file
            .pages
            .iter()
            .flat_map(|page| page.fields.iter().cloned())
            .collect();
        profiles.push(p);
    }

    let (list, unknown) = NightlyOnly::compare(&profiles, &nightly, &stable_cat);
    // A signal the nightly dropped or renamed leaves a default reading nothing,
    // and the list alone would not change for it, so this has to stop the
    // release rather than pass it.
    if !unknown.is_empty() {
        anyhow::bail!(
            "defaults read signals the nightly ({}) does not have, fix the defaults:\n  {}",
            list.nightly,
            unknown.join("\n  ")
        );
    }
    println!("stable {}, nightly {}", list.stable, list.nightly);
    for (module, signals) in &list.signals {
        for (id, change) in signals {
            let what = match change {
                Change::Missing => "not in stable".to_string(),
                Change::Range { stable, nightly } => format!(
                    "range {} in stable, {} in the nightly",
                    stable.map_or("none".into(), |v| v.to_string()),
                    nightly.map_or("none".into(), |v| v.to_string())
                ),
                Change::Kind { stable, nightly } => {
                    format!("{stable} in stable, {nightly} in the nightly")
                }
            };
            println!("  {module:<18} {id:<32} {what}");
        }
    }
    let count: usize = list.signals.values().map(|s| s.len()).sum();
    // The nightly moves on its own, so a new stamp over the same list is not
    // a change. Rewriting for it would fail every release check in between.
    let had = NightlyOnly::load(out).unwrap_or_default();
    if had.stable == list.stable && had.signals == list.signals {
        println!(
            "{count} signal(s), unchanged since {}; {} left as it was",
            had.nightly,
            out.display()
        );
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&list)?.replace('\n', "\r\n") + "\r\n";
    std::fs::write(out, text).with_context(|| format!("writing {}", out.display()))?;
    println!("{count} signal(s) written to {}", out.display());
    Ok(())
}

/// Bring the catalogue up to date with the installed DCS-BIOS, then load it.
///
/// Every command that reads the catalogue comes through here, so none of them
/// can read addresses from a DCS-BIOS release that is no longer installed.
/// Rebuilding is skipped when the versions already match, which is almost
/// always, so this costs one small file read.
/// Step one signal of a DCS-BIOS sketch through `values`, holding each.
#[allow(clippy::too_many_arguments)]
fn bios_serial(
    port: &str,
    module: Option<&str>,
    signal: &str,
    values: &[u16],
    hold: u64,
    countdown: u32,
    baud: u32,
    dtr: bool,
    catalogue_dir: &Path,
    bios: Option<&Path>,
) -> Result<()> {
    use std::io::{Read, Write as _};

    let (address, mask, shift) = match parse_watch_triple(signal) {
        Some(triple) => triple,
        None => {
            let key = module.context("--module is needed to find a signal by name")?;
            let cat = load_catalogue(catalogue_dir, bios)?;
            let m = cat
                .module(key)
                .with_context(|| format!("no catalogue module {key}"))?;
            let o = m
                .signal(signal)
                .and_then(|s| s.primary())
                .with_context(|| format!("{signal} is not a signal in module {key}"))?;
            anyhow::ensure!(o.r#type != "string", "{signal} is a string, not a number");
            (o.address, o.mask.unwrap_or(u16::MAX), o.shift)
        }
    };
    let max = mask.checked_shr(u32::from(shift)).unwrap_or(0);
    println!("{signal} is {address:#06x} & {mask:#06x} >> {shift}, 0..={max}");

    let mut serial = serialport::new(port, baud)
        .timeout(Duration::from_millis(10))
        .dtr_on_open(dtr)
        .open()
        .with_context(|| {
            format!("opening {port}; if DCSBIOSBridge has it, close the bridge or take {port} out of it")
        })?;
    println!(
        "{port} open at {baud} baud, DTR {}",
        if dtr { "high" } else { "low" }
    );

    let running = Arc::new(AtomicBool::new(true));
    {
        let flag = Arc::clone(&running);
        ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst))
            .context("installing the Ctrl-C handler")?;
    }
    for n in (1..=countdown).rev() {
        println!("  starting in {n}...");
        std::thread::sleep(Duration::from_secs(1));
    }

    // Anything the board says back, as text: a sketch's switches send
    // commands such as "UFC_1 1" up the same line.
    let mut heard = String::new();
    let mut listen = |serial: &mut Box<dyn serialport::SerialPort>| {
        let mut buf = [0u8; 256];
        if let Ok(n) = serial.read(&mut buf) {
            heard.push_str(&String::from_utf8_lossy(&buf[..n]));
            while let Some(end) = heard.find('\n') {
                println!("    board said {:?}", heard[..end].trim_end());
                heard.drain(..=end);
            }
        }
    };

    let mut image = dsc_bios::Image::new();
    let mut first = true;
    for &value in values.iter().chain(std::iter::once(&0)) {
        if !running.load(Ordering::SeqCst) {
            break;
        }
        image.set(address, mask, shift, value);
        let label = if value > max {
            format!("{value} (cut to {})", value & max)
        } else {
            value.to_string()
        };
        println!("  {signal} = {label}");
        let until = Instant::now() + Duration::from_secs(hold);
        while Instant::now() < until && running.load(Ordering::SeqCst) {
            // Every word again, so a board that reset has it all. DCS-BIOS
            // resends its map too, but only two words a frame.
            let frame = image.frame_all();
            if first {
                println!("    frame {}", hex_bytes(&frame));
                first = false;
            }
            serial.write_all(&frame).context("writing the frame")?;
            serial.flush()?;
            let next = Instant::now() + Duration::from_millis(300);
            while Instant::now() < next.min(until) {
                listen(&mut serial);
            }
        }
    }
    // Ctrl-C skips the steps left, never the final 0.
    image.set(address, mask, shift, 0);
    serial.write_all(&image.frame_all())?;
    serial.flush()?;
    println!("  {signal} = 0, done");
    Ok(())
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn load_catalogue(dir: &Path, bios: Option<&Path>) -> Result<Catalogue> {
    let bios_json = catalogue_build::locate_bios_json(dir, bios);
    let fresh = catalogue_build::ensure(&bios_json, dir)
        .with_context(|| format!("updating the catalogue in {}", dir.display()))?;
    match &fresh {
        Freshness::Current { .. } => {}
        Freshness::NoBios {
            have_catalogue: false,
            ..
        } => anyhow::bail!("{fresh}"),
        _ => println!("{fresh}"),
    }
    Catalogue::load_dir(dir)
        .with_context(|| format!("loading the catalogue from {}", dir.display()))
}

fn catalogue(
    dir: &PathBuf,
    aircraft: Option<&str>,
    find: Option<&str>,
    bios: Option<&Path>,
    rebuild: bool,
) -> Result<()> {
    if rebuild {
        let bios_json = catalogue_build::locate_bios_json(dir, bios);
        let fresh = catalogue_build::rebuild(&bios_json, dir)
            .with_context(|| format!("rebuilding the catalogue in {}", dir.display()))?;
        println!("{fresh}");
    }
    let catalogue = load_catalogue(dir, bios)?;

    let Some(aircraft) = aircraft else {
        let mut modules: Vec<_> = catalogue.modules().collect();
        modules.sort_by_key(|m| m.module.clone());
        for m in &modules {
            println!(
                "{:22} {:5} signals  {}",
                m.module,
                m.signals.len(),
                m.aircraft.join(", ")
            );
        }
        println!("\n{} modules.", modules.len());
        return Ok(());
    };

    let module = catalogue
        .for_aircraft(aircraft)
        .with_context(|| format!("no catalogue entry for aircraft {aircraft:?}"))?;
    let needle = find.map(str::to_lowercase);

    // Lamps first: they are the likeliest intent, though every signal is bindable.
    let mut signals: Vec<_> = module
        .signals
        .iter()
        .filter(|s| match &needle {
            None => true,
            Some(n) => s.id.to_lowercase().contains(n) || s.description.to_lowercase().contains(n),
        })
        .collect();
    signals.sort_by_key(|s| (!s.is_lamp(), s.category.clone(), s.id.clone()));

    for s in signals.iter().take(60) {
        let Some(out) = s.primary() else { continue };
        let range = if out.discrete {
            out.values
                .iter()
                .map(|v| format!("{}={}", v.value, v.label))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            format!(
                "{}..{}",
                out.min_value.unwrap_or(0),
                out.max_value.unwrap_or(0)
            )
        };
        println!(
            "{:38} {:16} {:#06x}/{:#06x}>>{:<2} {}",
            s.id,
            s.control_type,
            out.address,
            out.mask.unwrap_or(0xffff),
            out.shift,
            range
        );
    }
    println!("\n{} matching signals in {}.", signals.len(), module.module);
    Ok(())
}

/// Names for the verbose log, so an action reads as `PTO2.HALF = 1` rather than
/// `part 0xbf05 index 16 = 1`.
///
/// Only the signals the active profile actually reads are followed. A cockpit
/// pushes thousands of writes a second and logging all of them would bury the
/// handful that drive a lamp.
#[derive(Default)]
struct Trace {
    /// Whether the console gets the traffic as well. The log always does: it
    /// is the only account of a flight anyone can read afterwards, and what
    /// the panels were told is most of what a report needs.
    verbose: bool,
    /// One line a second per signal, lamp or screen. A gauge moves on every
    /// export frame and a screen repaints nearly as often, so without this a
    /// single flight would bury everything else and roll the log away.
    throttle: dlog::Throttle,
    /// What the run has done since the last status line.
    tally: Tally,
    lamps: HashMap<(String, u32, u8), String>,
    /// Address to the signals read from it, because several signals share one
    /// 16-bit word and a string spans several words.
    sources: HashMap<u16, Vec<Followed>>,
    /// Last value logged per signal, by name. DCS-BIOS repeats a word when
    /// anything in it moves, so without this a shared address logs its
    /// neighbours too, and a string logs once per word of it that arrives.
    last: HashMap<String, String>,
    /// Signals a display field converts into a reading, by name.
    ///
    /// The raw number is what the stream carries and the converted one is what
    /// reaches the glass, and neither alone answers "is this right". A log
    /// showing 8738 cannot be checked against a cockpit gauge, and one showing
    /// only 100 cannot be checked against the stream.
    ///
    /// These are logged from the engine's paint, as [`Drawn`], rather than
    /// converted again here: the line is what the glass was given, and the
    /// work is done once.
    converts: HashSet<String>,
}

/// One signal the active profile reads, and how to read it.
///
/// A string is not a wide number. It is packed two bytes to a word across
/// several addresses, so it is registered under every address it occupies and
/// read back whole; read as a number it would print the two characters that
/// happen to share a word.
#[derive(PartialEq)]
enum Followed {
    Number {
        name: String,
        mask: u16,
        shift: u8,
    },
    Text {
        name: String,
        address: u16,
        len: u16,
    },
}

impl Followed {
    fn name(&self) -> &str {
        match self {
            Followed::Number { name, .. } | Followed::Text { name, .. } => name,
        }
    }
}

/// What the run has done lately, written to the log once a minute.
///
/// Reported whether or not anything happened, because silence in a log is
/// ambiguous: a daemon sitting in the menu between missions and a daemon that
/// has wedged look exactly alike, and telling them apart is the whole question
/// when someone says the panels stopped.
#[derive(Default)]
struct Tally {
    frames: u64,
    words: u64,
    leds: u64,
    paints: u64,
    longest: u128,
    /// When the longest pass ended and what it did. A slow pass is only
    /// explained by what else happened then: a stutter in DCS, a menu, an
    /// aircraft loading.
    longest_at: Option<(String, Did)>,
}

impl Tally {
    /// How long one pass of the main loop took, less the wait for a datagram.
    /// A tie keeps the first, so the time named is when it started happening.
    fn pass(&mut self, took: Duration, did: Did) {
        let ms = took.as_millis();
        if ms > self.longest {
            self.longest = ms;
            self.longest_at = Some((dlog::time_of_day(), did));
        }
    }

    /// The status line, and start counting again.
    fn report(&mut self) -> String {
        let when = match &self.longest_at {
            Some((at, did)) => format!(" at {at} ({})", did.describe()),
            None => String::new(),
        };
        let line = format!(
            "status   {} frame(s), {} word(s) in, {} lamp write(s), {} paint(s), longest pass {} ms{when}",
            self.frames, self.words, self.leds, self.paints, self.longest
        );
        *self = Tally::default();
        line
    }
}

/// What one pass of the main loop did besides wait for a datagram, so the
/// slowest pass in a minute can say what held it up.
#[derive(Clone, Copy, Default)]
struct Did(u8);

impl Did {
    const FRAME: u8 = 1;
    const PROFILE_CHECK: u8 = 2;
    const PROFILE_RELOAD: u8 = 4;
    const DCS_CHECK: u8 = 8;
    const PAGE_KEY: u8 = 16;
    const AIRCRAFT: u8 = 32;
    const CATALOGUE: u8 = 64;
    const PANELS: u8 = 128;

    const NAMES: [(u8, &'static str); 8] = [
        (Did::FRAME, "frame"),
        (Did::PROFILE_CHECK, "profile check"),
        (Did::PROFILE_RELOAD, "profile reload"),
        (Did::DCS_CHECK, "DCS check"),
        (Did::PAGE_KEY, "page key"),
        (Did::AIRCRAFT, "aircraft change"),
        (Did::CATALOGUE, "catalogue rebuild"),
        (Did::PANELS, "panel plugged or lost"),
    ];

    fn add(&mut self, what: u8) {
        self.0 |= what;
    }

    fn describe(self) -> String {
        if self.0 == 0 {
            return "no frame".to_string();
        }
        Did::NAMES
            .iter()
            .filter(|(bit, _)| self.0 & bit != 0)
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

impl Trace {
    /// Put a traffic line in the log, at most one a second for this key.
    fn log(&mut self, key: &str, now: Instant, line: String) {
        if let Some(line) = self.throttle.offer(key, now, line) {
            dlog::record(Level::Trace, &line);
        }
    }

    /// Write out the lines held back by the throttle whose second has passed.
    ///
    /// Every pass of the main loop, because a value that changes twice and then
    /// stops would otherwise sit in the throttle unwritten, leaving the log
    /// showing the position before last for as long as the flight continues.
    fn flush(&mut self, now: Instant) {
        for line in self.throttle.due(now) {
            dlog::record(Level::Trace, &line);
        }
    }

    fn lamp_names(inventory: &DeviceInventory) -> HashMap<(String, u32, u8), String> {
        let mut out = HashMap::new();
        for spec in &inventory.devices {
            for (part, led) in spec.leds() {
                out.insert(
                    (spec.key.clone(), part.part_id, led.index),
                    format!("{}.{}", spec.key, led.name),
                );
            }
        }
        out
    }

    /// Index the signals the active profile reads. Called on every aircraft
    /// change, since a different profile reads different signals.
    fn follow(&mut self, profile: &Profile, cat: &Catalogue, connected: &[String]) {
        self.sources.clear();
        self.last.clear();
        self.converts.clear();
        // A different aircraft reads different signals, so what the throttle
        // was holding back is about a cockpit that is no longer loaded.
        self.throttle.clear();
        let Some(module) = cat.module(&profile.module) else {
            return;
        };
        // Only what reaches a panel. A disabled device, or one not plugged in,
        // is never written, so following its rows logged readings nobody
        // would see. The engine's rule, so the log and the panels agree.
        let runs = |device: &str| profile.drives(device) && connected.iter().any(|k| k == device);
        let sources = profile
            .bindings
            .iter()
            .filter(|b| runs(&b.device))
            // Through a mirror to its target, which may sit on a panel that is
            // not plugged in: the mirror still reads its signal.
            .flat_map(|b| profile.sources_of(b))
            // A display field reads the stream exactly as a lamp condition
            // does. Leaving it out meant a paint line appeared with nothing
            // above it saying what had moved.
            .chain(
                profile
                    .readouts
                    .iter()
                    .filter(|r| runs(&r.device))
                    .flat_map(Readout::sources),
            );

        for source in sources {
            let Some(o) = module.signal(source).and_then(|s| s.primary()) else {
                continue;
            };
            if o.r#type == "string" {
                // Without max_length there is no way to know where the field
                // ends. Skipping it costs a log line; guessing would print the
                // next field as part of this one.
                let Some(len) = o.max_length else { continue };
                // Registered under every word it occupies, so it is re-read
                // whichever part of it arrives.
                for word in 0..len.div_ceil(2) {
                    let entry = Followed::Text {
                        name: source.to_string(),
                        address: o.address,
                        len,
                    };
                    let slot = self.sources.entry(o.address + word * 2).or_default();
                    if !slot.contains(&entry) {
                        slot.push(entry);
                    }
                }
            } else {
                // A field reading this signal knows what the dial is marked
                // with. Held by name rather than folded into the entry, so a
                // signal that is both a lamp condition and a display field
                // still registers once and still logs once.
                if profile
                    .readouts
                    .iter()
                    .filter(|r| runs(&r.device))
                    .flat_map(|r| r.pieces())
                    .any(|s| {
                        s.source == source
                            && (s.reads.is_some()
                                || !s.conversions.is_empty()
                                || !s.value_aliases.is_empty())
                    })
                {
                    self.converts.insert(source.to_string());
                }
                let entry = Followed::Number {
                    name: source.to_string(),
                    mask: o.mask.unwrap_or(u16::MAX),
                    shift: o.shift,
                };
                let slot = self.sources.entry(o.address).or_default();
                if !slot.contains(&entry) {
                    slot.push(entry);
                }
            }
        }
    }

    fn lamp(&self, id: &dsc_engine::LedId) -> String {
        self.lamps
            .get(&(id.device.clone(), id.part_id, id.index))
            .cloned()
            .unwrap_or_else(|| format!("{} 0x{:04x}[{}]", id.device, id.part_id, id.index))
    }

    /// Log the bound signals that moved in this datagram.
    ///
    /// A string is read back out of `state` rather than off the datagram,
    /// because it is only whole once every word of it has been applied.
    fn signals(&mut self, writes: &[BiosWrite], state: &BiosState, elapsed: u128) {
        let now = Instant::now();
        for w in writes {
            let Some(signals) = self.sources.get(&w.address) else {
                continue;
            };
            for followed in signals {
                let shown = match followed {
                    Followed::Number { name, mask, shift } => {
                        // Logged when it is drawn, with what it was drawn as.
                        if self.converts.contains(name) {
                            continue;
                        }
                        (w.value & mask)
                            .checked_shr(u32::from(*shift))
                            .unwrap_or(0)
                            .to_string()
                    }
                    // Quoted, because on a display field the padding is the
                    // layout: a right aligned scratchpad would otherwise read
                    // the same as a left aligned one.
                    Followed::Text { address, len, .. } => match state.text(*address, *len) {
                        Some(text) => format!("{text:?}"),
                        None => continue,
                    },
                };
                let name = followed.name();
                if self.last.get(name) == Some(&shown) {
                    continue;
                }
                let line = format!("{elapsed:>8} ms  signal  {name:<28} = {shown}");
                if self.verbose {
                    println!("{line}");
                }
                // Through the fields rather than `self.log`, because `sources`
                // is borrowed for the loop this sits in.
                if let Some(line) = self.throttle.offer(&format!("sig:{name}"), now, line) {
                    dlog::record(Level::Trace, &line);
                }
                self.last.insert(name.to_string(), shown);
            }
        }
    }
}

impl Trace {
    /// Log the readings a paint converted, as the glass was given them.
    ///
    /// Both numbers, because the raw one is checkable against the stream and
    /// the converted one against the gauge in the cockpit. Under the same key
    /// and in the same shape as a stream line, so a reading reads the same in
    /// the log whichever path wrote it.
    fn drawn(&mut self, drawn: &[Drawn], elapsed: u128) {
        let now = Instant::now();
        for d in drawn {
            if !self.converts.contains(&d.source) {
                continue;
            }
            let shown = format!("{} -> {}", d.raw, d.text);
            if self.last.get(&d.source) == Some(&shown) {
                continue;
            }
            let name = &d.source;
            let line = format!("{elapsed:>8} ms  signal  {name:<28} = {shown}");
            if self.verbose {
                println!("{line}");
            }
            self.log(&format!("sig:{name}"), now, line);
            self.last.insert(name.clone(), shown);
        }
    }
}

/// How often to re-ask whether DCS is still there, once the stream has gone
/// quiet. Only reached while quiet, so it costs nothing during a flight.
const DCS_RECHECK: Duration = Duration::from_secs(5);

/// How often the log gets a line saying what has happened since the last one.
const STATUS_EVERY: Duration = Duration::from_secs(60);

/// How long after the last device notice the panels are looked at again. One
/// panel arrives as several HID interfaces, each with its own notice, and
/// looking after the last of them finds it whole.
const REPLUG_SETTLE: Duration = Duration::from_millis(250);

/// Whether DCS is running at all.
///
/// A quiet export stream is not the same as a dead DCS: sitting in the menu
/// between missions is silent too, and exiting there would mean the panels only
/// worked on the first mission of each session. This is the question that
/// actually decides whether to leave.
///
/// Asked through `tasklist` rather than a Windows API crate: it is reached only
/// while the stream is already quiet, so a process spawn every few seconds is
/// cheaper than a dependency. `CREATE_NO_WINDOW` keeps it from flashing a
/// console, which matters when the daemon was launched hidden by the DCS hook.
#[cfg(windows)]
fn dcs_is_running() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    match std::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq DCS.exe", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(out) => process_listed(&String::from_utf8_lossy(&out.stdout)),
        // If the question cannot be answered, assume DCS is alive. Staying up
        // wrongly costs an idle process; exiting wrongly leaves the user with
        // dark panels and no explanation.
        Err(_) => true,
    }
}

#[cfg(not(windows))]
fn dcs_is_running() -> bool {
    true
}

/// Did `tasklist` list a matching process?
///
/// Split out so it can be tested without closing DCS. A filter that matches
/// nothing does not produce empty output, it produces a sentence, and that
/// sentence must not be mistaken for a match.
fn process_listed(stdout: &str) -> bool {
    stdout.to_ascii_lowercase().contains("dcs.exe")
}

#[cfg(test)]
mod tests {
    use super::{dlog, process_listed, usb_ids, Did, Drawn, Followed, Tally, Trace};
    use dsc_bios::{BiosState, Write as BiosWrite};
    use dsc_config::{Catalogue, Module, Profile};
    use std::time::{Duration, Instant};

    /// A USB controller's product GUID carries its ids; anything else has none.
    #[test]
    fn usb_ids_come_from_the_product_guid() {
        assert_eq!(
            usb_ids("BF054098-0000-0000-0000-504944564944"),
            Some((0x4098, 0xbf05))
        );
        assert_eq!(
            usb_ids("{bf054098-0000-0000-0000-504944564944}"),
            Some((0x4098, 0xbf05))
        );
        assert_eq!(usb_ids("6F1D2B60-D5A0-11CF-BFC7-444553540000"), None);
        assert_eq!(usb_ids("not a guid"), None);
    }

    /// The slowest pass names when it happened and what it did; a tie keeps
    /// the first, and a minute with nothing slower than 0 ms says no more.
    #[test]
    fn the_longest_pass_says_when_and_what() {
        let mut tally = Tally::default();
        tally.pass(Duration::ZERO, Did::default());
        assert!(tally.report().ends_with("longest pass 0 ms"));

        let mut frame = Did::default();
        frame.add(Did::FRAME);
        let mut checked = frame;
        checked.add(Did::PROFILE_CHECK);
        tally.pass(Duration::from_millis(5), frame);
        tally.pass(Duration::from_millis(40), checked);
        tally.pass(Duration::from_millis(40), Did::default());
        let line = tally.report();
        assert!(line.contains("longest pass 40 ms at "), "{line}");
        assert!(line.ends_with(" (frame + profile check)"), "{line}");

        tally.pass(Duration::from_millis(1), Did::default());
        assert!(tally.report().ends_with(" (no frame)"));
    }

    /// A module with one lamp signal and one string signal, so a trace can be
    /// followed without the generated catalogue, which is machine-local.
    pub(super) fn fixture() -> (Catalogue, Profile) {
        let module: Module = serde_json::from_str(
            r#"{
              "module": "FA-18C_hornet",
              "aircraft": ["FA-18C_hornet"],
              "signals": [
                {
                  "id": "MASTER_CAUTION_LT",
                  "control_type": "led",
                  "outputs": [{"address": 100, "mask": 4, "shift": 2, "max_value": 1, "max_length": null}]
                },
                {
                  "id": "UFC_SCRATCHPAD_NUMBER_DISPLAY",
                  "outputs": [{"address": 200, "mask": null, "max_value": null, "max_length": 8, "type": "string"}]
                }
              ]
            }"#,
        )
        .expect("the fixture module parses");

        let profile: Profile = serde_json::from_str(
            r#"{
              "name": "Hornet",
              "aircraft": ["FA-18C_hornet"],
              "module": "FA-18C_hornet",
              "bindings": [
                {
                  "device": "PTO2",
                  "led": "MASTER_CAUTION",
                  "conditions": [{"source": "MASTER_CAUTION_LT", "on_when": {"equals": 1}}]
                }
              ],
              "readouts": [
                {
                  "device": "CarrierAce_UFC",
                  "display": "UFC1",
                  "cells": "2-8",
                  "source": "UFC_SCRATCHPAD_NUMBER_DISPLAY",
                  "align": "right"
                }
              ]
            }"#,
        )
        .expect("the fixture profile parses");

        (Catalogue::from_modules(vec![module]), profile)
    }

    /// Both of the fixture's devices, plugged in.
    fn both() -> Vec<String> {
        vec!["PTO2".into(), "CarrierAce_UFC".into()]
    }

    #[test]
    fn a_device_not_plugged_in_is_not_followed() {
        let (cat, profile) = fixture();
        let mut trace = Trace::default();
        trace.follow(&profile, &cat, &["PTO2".to_string()]);
        assert!(trace.sources.contains_key(&100), "the PTO2 is there");
        assert!(
            !trace.sources.contains_key(&200),
            "the UFC is not, so its field is treated as turned off"
        );
    }

    #[test]
    fn a_display_field_is_followed_the_same_as_a_lamp_condition() {
        let (cat, profile) = fixture();
        let mut trace = Trace::default();
        trace.follow(&profile, &cat, &both());

        assert!(
            trace.sources.contains_key(&100),
            "the lamp condition is still followed"
        );
        // A readout was reported by --verbose as a paint line with nothing
        // above it saying what had moved, because only bindings were followed.
        assert!(
            trace.sources.contains_key(&200),
            "the display field is followed too"
        );
        // Eight characters is four words, and any of them arriving is a reason
        // to read the field again.
        for address in [200, 202, 204, 206] {
            assert!(
                trace.sources.contains_key(&address),
                "word at {address} is part of the field"
            );
        }
        assert!(
            !trace.sources.contains_key(&208),
            "and the field ends there"
        );

        match &trace.sources[&200][0] {
            Followed::Text { name, len, .. } => {
                assert_eq!(name, "UFC_SCRATCHPAD_NUMBER_DISPLAY");
                assert_eq!(*len, 8);
            }
            Followed::Number { .. } => panic!("a string read as a number prints packed characters"),
        }
    }

    #[test]
    fn a_mirror_follows_its_target_on_a_panel_not_plugged_in() {
        // The target's panel is absent, but the lamp copying it is lit by the
        // same signal, so the log has to say what moved it.
        let (cat, mut profile) = fixture();
        profile.bindings.push(
            serde_json::from_str(
                r#"{"device": "CarrierAce_UFC", "led": "INST_PNL_Backlight", "conditions": [],
                    "same_as": "MASTER_CAUTION", "same_as_device": "PTO2"}"#,
            )
            .unwrap(),
        );
        let mut trace = Trace::default();
        trace.follow(&profile, &cat, &["CarrierAce_UFC".to_string()]);
        assert!(trace.sources.contains_key(&100));
    }

    #[test]
    fn a_disabled_device_is_not_followed() {
        let (cat, mut profile) = fixture();
        profile.disabled_devices.push("CarrierAce_UFC".into());
        let mut trace = Trace::default();
        trace.follow(&profile, &cat, &both());

        assert!(
            trace.sources.contains_key(&100),
            "a lamp on a driven device is still followed"
        );
        assert!(
            !trace.sources.contains_key(&200),
            "a field on a disabled device reaches no panel, so it is not logged"
        );

        profile.disabled_devices = vec!["PTO2".into()];
        trace.follow(&profile, &cat, &both());
        assert!(!trace.sources.contains_key(&100), "nor is a lamp on one");
        assert!(trace.sources.contains_key(&200));
    }

    #[test]
    fn a_gauge_logs_the_position_and_what_it_converts_to() {
        let module: Module = serde_json::from_str(
            r#"{
              "module": "HIND",
              "aircraft": ["Mi-24P"],
              "signals": [
                {
                  "id": "PLT_RV5_ALT",
                  "control_type": "analog_gauge",
                  "outputs": [{"address": 300, "mask": 65535, "shift": 0, "max_value": 65535, "max_length": null}]
                }
              ]
            }"#,
        )
        .unwrap();
        let profile: Profile = serde_json::from_str(
            r#"{
              "name": "Hind", "aircraft": ["Mi-24P"], "module": "HIND",
              "readouts": [{
                "device": "CarrierAce_UFC", "display": "UFC1", "cells": "30-33",
                "source": "PLT_RV5_ALT", "reads": [0, 750]
              }]
            }"#,
        )
        .unwrap();

        let mut trace = Trace::default();
        trace.follow(
            &profile,
            &Catalogue::from_modules(vec![module]),
            &["CarrierAce_UFC".to_string()],
        );

        // The stream's copy is not converted here: the engine does that once,
        // for the glass.
        let mut state = BiosState::new();
        let writes = vec![BiosWrite {
            address: 300,
            value: 8738,
        }];
        for w in &writes {
            state.apply(*w);
        }
        trace.signals(&writes, &state, 0);
        assert_eq!(trace.last.get("PLT_RV5_ALT"), None);

        // 8738 of 65535 on a face marked 0 to 750 is 100 metres. Neither number
        // alone is checkable: the position can be compared with the stream and
        // the reading with the gauge in the cockpit, and a fault shows up as
        // the two disagreeing.
        let drawn = Drawn {
            source: "PLT_RV5_ALT".into(),
            raw: 8738,
            text: "100".into(),
        };
        trace.drawn(std::slice::from_ref(&drawn), 0);
        assert_eq!(
            trace.last.get("PLT_RV5_ALT").map(String::as_str),
            Some("8738 -> 100")
        );
    }

    #[test]
    fn a_signal_nothing_converts_is_logged_as_it_arrives() {
        // Only a display field knows what a dial reads. A lamp condition does
        // not, so nothing is invented for it.
        let (cat, profile) = fixture();
        let mut trace = Trace::default();
        trace.follow(&profile, &cat, &both());

        let mut state = BiosState::new();
        let writes = vec![BiosWrite {
            address: 100,
            value: 0b100,
        }];
        for w in &writes {
            state.apply(*w);
        }
        trace.signals(&writes, &state, 0);
        assert_eq!(
            trace.last.get("MASTER_CAUTION_LT").map(String::as_str),
            Some("1")
        );
    }

    #[test]
    fn a_string_is_logged_once_it_is_whole_and_not_once_per_word() {
        let (cat, profile) = fixture();
        let mut trace = Trace::default();
        trace.follow(&profile, &cat, &both());

        // " 264.000" packed two characters to a word, low byte first.
        let mut state = BiosState::new();
        let writes: Vec<BiosWrite> = [(200u16, " 2"), (202, "64"), (204, ".0"), (206, "00")]
            .iter()
            .map(|(address, pair)| {
                let b = pair.as_bytes();
                BiosWrite {
                    address: *address,
                    value: u16::from(b[0]) | (u16::from(b[1]) << 8),
                }
            })
            .collect();
        for w in &writes {
            state.apply(*w);
        }

        // Nothing here asserts on stdout; what it proves is that the field is
        // read whole from state and deduplicated by name, so four words that
        // complete one value do not log four times.
        trace.signals(&writes, &state, 0);
        assert_eq!(
            trace
                .last
                .get("UFC_SCRATCHPAD_NUMBER_DISPLAY")
                .map(String::as_str),
            Some("\" 264.000\""),
            "the whole field, with the padding that is its layout"
        );

        let before = trace.last.clone();
        trace.signals(&writes, &state, 1);
        assert_eq!(trace.last, before, "an unchanged field is not logged again");
    }

    /// The whole point of the session log: the daemon is started hidden, so
    /// nothing reaches a console, and what it read and what it wrote has to be
    /// in the file regardless.
    ///
    /// One test for the traffic, because the log is process-wide and two tests
    /// writing at once would each be reading the other's lines.
    #[test]
    fn the_log_gets_the_traffic_with_no_console_watching() {
        let (cat, profile) = fixture();
        let dir = std::env::temp_dir().join(format!("dsc-cli-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dlog::start_capped(&dir, 1 << 20).expect("opening a log");

        let mut trace = Trace::default();
        assert!(!trace.verbose, "nothing here reaches a console");
        trace.follow(&profile, &cat, &both());

        let mut state = BiosState::new();
        let writes = vec![BiosWrite {
            address: 100,
            value: 0b100,
        }];
        for w in &writes {
            state.apply(*w);
        }
        trace.signals(&writes, &state, 17);

        // A burst of the same signal is held back and counted rather than
        // written a line at a time.
        for value in [0u16, 0b100, 0, 0b100] {
            let writes = vec![BiosWrite {
                address: 100,
                value,
            }];
            for w in &writes {
                state.apply(*w);
            }
            trace.signals(&writes, &state, 18);
        }
        trace.flush(Instant::now() + dlog::THROTTLE);
        dlog::stop();

        let log = std::fs::read_to_string(&path).expect("the log");
        assert!(
            log.contains("TRACE        17 ms  signal  MASTER_CAUTION_LT"),
            "the signal as it arrived: {log}"
        );
        assert!(
            log.contains("(x4)"),
            "the rest of the burst, counted: {log}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tasklist_output_is_read_correctly() {
        // Both captured from a real tasklist on this machine.
        assert!(process_listed(
            "DCS.exe                      19820 Console                    1    404,240 K"
        ));
        assert!(!process_listed(
            "INFO: No tasks are running which match the specified criteria."
        ));
        // Nothing at all is not a match either, which is the case if the
        // command somehow produced no output.
        assert!(!process_listed(""));
    }

    #[test]
    fn a_profile_reading_a_missing_signal_loads_with_that_row_off() {
        // One renamed signal used to cost the whole profile. Now it costs the
        // row that reads it, and the rest of the profile runs.
        use super::load_profiles;
        use dsc_config::nightly_only::NightlyOnly;
        use dsc_config::{DeviceInventory, DisplayCatalogue};

        let (cat, _) = fixture();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let inventory = DeviceInventory::load_dir(&root.join("data/devices")).unwrap();
        let displays = DisplayCatalogue::load_dir(&root.join("data/displays")).unwrap();
        let dir = std::env::temp_dir().join(format!("dsc-flagged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hornet.json"),
            r#"{"schema_version": 2, "name": "Hornet", "aircraft": ["FA-18C_hornet"], "module": "FA-18C_hornet",
                "bindings": [
                  {"device": "TAKEOFF_PLANEL_2", "led": "Master_Caution", "off": 0,
                   "conditions": [{"source": "MASTER_CAUTION_LT", "on_when": {"equals": 1}}]},
                  {"device": "TAKEOFF_PLANEL_2", "led": "HOOK", "off": 0,
                   "conditions": [{"source": "RENAMED_LT", "on_when": {"equals": 1}}]}
                ]}"#,
        )
        .unwrap();

        let loaded = load_profiles(
            &dir,
            &dir.join("no-user-devices"),
            &dir.join("no-pages"),
            &cat,
            &inventory,
            &displays,
            &NightlyOnly::default(),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.skipped, 0, "{:?}", loaded.messages);
        assert_eq!(loaded.profiles.len(), 1);
        let p = &loaded.profiles[0];
        assert_eq!(p.bindings[0].conditions.len(), 1, "the good row runs");
        assert!(p.bindings[1].is_placeholder(), "the flagged row is off");
        let warning = loaded
            .messages
            .iter()
            .find(|m| m.starts_with("warning"))
            .expect("a warning");
        assert!(warning.contains("hornet.json"), "{warning}");
        assert!(
            loaded
                .messages
                .iter()
                .any(|m| m.contains("RENAMED_LT") && m.contains("1 lamp(s) off")),
            "{:?}",
            loaded.messages
        );
    }
}

#[cfg(test)]
mod page_load_tests {
    use super::tests::fixture;

    #[test]
    fn the_start_page_is_loaded_as_the_screens_fields() {
        use super::load_profiles;
        use dsc_config::nightly_only::NightlyOnly;
        use dsc_config::{DeviceInventory, DisplayCatalogue};

        let (cat, _) = fixture();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let inventory = DeviceInventory::load_dir(&root.join("data/devices")).unwrap();
        let displays = DisplayCatalogue::load_dir(&root.join("data/displays")).unwrap();
        let dir = std::env::temp_dir().join(format!("dsc-paged-{}", std::process::id()));
        let pages = dir.join("pages");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::write(
            dir.join("hornet.json"),
            r#"{"schema_version": 2, "name": "Hornet", "aircraft": ["FA-18C_hornet"], "module": "FA-18C_hornet",
                "font": "../mcdu/f14bu-font-21x31.json",
                "screens": {"MCDU_Captain": {"start": 2, "slots": [
                  {"page": "p1aaaa", "key": null}, {"page": "p2bbbb", "key": null}, null, null, null, null]}}}"#,
        )
        .unwrap();
        std::fs::write(
            pages.join("fa-18c-hornet.json"),
            r#"{"module": "FA-18C_hornet", "pages": [
                {"id": "p1aaaa", "name": "One", "display": "MCDU", "fields": [{"cells": "0-2", "source": "MASTER_CAUTION_LT"}]},
                {"id": "p2bbbb", "name": "Two", "display": "MCDU", "fields": [{"cells": "24-26", "source": "MASTER_CAUTION_LT"}]}
            ]}"#,
        )
        .unwrap();

        let loaded = load_profiles(
            &dir,
            &dir.join("no-user-devices"),
            &pages,
            &cat,
            &inventory,
            &displays,
            &NightlyOnly::default(),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.skipped, 0, "{:?}", loaded.messages);
        let p = &loaded.profiles[0];
        assert!(p.screens.is_empty(), "the slots are resolved away");
        assert_eq!(p.readouts.len(), 1);
        assert_eq!(p.readouts[0].device, "MCDU_Captain");
        assert_eq!(p.readouts[0].cells.to_string(), "24-26", "slot 2 starts");
    }

    #[test]
    fn a_version_1_profile_is_skipped_and_says_why() {
        use super::load_profiles;
        use dsc_config::nightly_only::NightlyOnly;
        use dsc_config::{DeviceInventory, DisplayCatalogue};

        let (cat, _) = fixture();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let inventory = DeviceInventory::load_dir(&root.join("data/devices")).unwrap();
        let displays = DisplayCatalogue::load_dir(&root.join("data/displays")).unwrap();
        let dir = std::env::temp_dir().join(format!("dsc-v1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("old.json"),
            r#"{"schema_version": 1, "name": "Old", "aircraft": ["FA-18C_hornet"], "module": "FA-18C_hornet"}"#,
        )
        .unwrap();
        let loaded = load_profiles(
            &dir,
            &dir.join("no-user-devices"),
            &dir.join("pages"),
            &cat,
            &inventory,
            &displays,
            &NightlyOnly::default(),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.skipped, 1);
        assert!(
            loaded
                .messages
                .iter()
                .any(|m| m.contains("old.json") && m.contains("before MCDU pages")),
            "{:?}",
            loaded.messages
        );
    }
}

/// How often the profile directory is checked for edits.
const PROFILE_POLL: Duration = Duration::from_millis(500);

/// The result of reading a profile directory.
struct Loaded {
    profiles: Vec<Profile>,
    /// One line per profile accepted or skipped, for the caller to print. The
    /// loader is called again on every reload, and a reload should not repeat
    /// the whole startup listing unless something actually went wrong.
    messages: Vec<String>,
    skipped: usize,
}

/// Read every profile in a directory, keeping the ones that are usable.
///
/// One broken profile must not stop the others. A user with six aircraft
/// configured should lose the one they mistyped, not the whole session.
/// The profile at `path` with the user's rows for it joined in, leaving out
/// any row naming a board no longer in their folder, with a line saying so,
/// rather than the whole profile failing to validate.
fn load_with_rows(
    user_devices: &Path,
    path: &Path,
    name: &str,
    inventory: &DeviceInventory,
    messages: &mut Vec<String>,
) -> dsc_config::Result<Profile> {
    let mut p = Profile::load(path)?;
    let rows = dsc_config::user_devices::read_rows(user_devices, name)?;
    let gone: BTreeSet<String> = rows
        .devices()
        .into_iter()
        .filter(|d| inventory.device(d).is_none())
        .collect();
    if !gone.is_empty() {
        let names = gone.iter().cloned().collect::<Vec<_>>().join(", ");
        messages.push(format!(
            "caution  {name}: your rows for {names} are left out: no board of yours has that name now"
        ));
    }
    let rows = rows.without(&gone);
    p.join_user(rows);
    Ok(p)
}

fn load_profiles(
    dir: &PathBuf,
    user_devices: &Path,
    pages_dir: &Path,
    cat: &Catalogue,
    inventory: &DeviceInventory,
    displays: &DisplayCatalogue,
    nightly: &NightlyOnly,
) -> Loaded {
    let mut out = Loaded {
        profiles: Vec::new(),
        messages: Vec::new(),
        skipped: 0,
    };
    if !dir.is_dir() {
        return out;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    // Read with the profiles every time, so a page saved in the editor is
    // on the glass at the next reload like a profile saved there.
    let pages = PageLibrary::load_dir(pages_dir);
    for (file, why) in &pages.broken {
        out.messages.push(format!("warning  the page file {file}.json did not load, so every slot on its module is empty: {why}"));
    }
    for line in pages.problems() {
        out.messages.push(format!("caution  pages: {line}"));
    }
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    paths.sort();

    for path in paths {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        let p = match load_with_rows(user_devices, &path, &name, inventory, &mut out.messages) {
            Ok(p) => p,
            Err(e) => {
                out.messages.push(format!("skipped  {name}: {e}"));
                out.skipped += 1;
                continue;
            }
        };
        let Some(module) = cat.module(&p.module) else {
            out.messages.push(format!(
                "skipped  {name}: module {:?} has no catalogue entry. Either DCS-BIOS does not support it, or the catalogue needs rebuilding.",
                p.module
            ));
            out.skipped += 1;
            continue;
        };
        if let Err(e) = p.validate(module, inventory, displays, &pages) {
            out.messages.push(format!("skipped  {name}: {e}"));
            out.skipped += 1;
            continue;
        }
        for note in p.slot_notes(&pages) {
            out.messages
                .push(format!("caution  {name}: {}: {}", note.device, note.text));
        }
        // Each screen's start page becomes ordinary fields here, so what is
        // flagged and turned off below covers them like any other field.
        let p = p.with_pages(&pages);
        // What this DCS-BIOS cannot back is turned off rather than costing the
        // whole profile, and the copy that runs is the one without it.
        let flags = p.flags(module);
        if !flags.is_empty() {
            out.messages.extend(flag_lines(
                &name,
                &p.module,
                &flags,
                cat.bios_version(),
                nightly,
            ));
        }
        let p = p.runnable(module);

        for note in p.inert() {
            out.messages.push(format!("note     {name}: {note}"));
        }
        for caution in p.cautions(inventory) {
            out.messages.push(format!("caution  {name}: {caution}"));
        }
        let unset = p.bindings.iter().filter(|b| b.is_placeholder()).count();
        out.messages.push(format!(
            "profile  {:<22} {:>2} set, {:>2} unset  for {}",
            p.name,
            p.bindings.len() - unset,
            unset,
            p.aircraft.join(", ")
        ));
        out.profiles.push(p);
    }
    // The engine flies the first profile that claims an aircraft, which is
    // the first by file name. A second claim is never used, and nothing else
    // would say so.
    let mut owners: Vec<(&str, Vec<&str>)> = Vec::new();
    for p in &out.profiles {
        for a in &p.aircraft {
            match owners.iter_mut().find(|(k, _)| *k == a.as_str()) {
                Some((_, names)) => names.push(&p.name),
                None => owners.push((a, vec![&p.name])),
            }
        }
    }
    let twice: Vec<String> = owners
        .into_iter()
        .filter(|(_, names)| names.len() > 1)
        .map(|(a, names)| {
            format!(
                "caution  {a} is claimed by {}; {} is used and the rest are not",
                names.join(" and "),
                names[0]
            )
        })
        .collect();
    out.messages.extend(twice);
    if out.skipped > 0 {
        out.messages.push(format!(
            "{} profile(s) skipped; the rest still run.",
            out.skipped
        ));
    }
    out
}

/// One warning for a profile with flagged conditions, grouped by reason.
///
/// Says what is off and why, and, where the shipped list knows, that the
/// DCS-BIOS nightly has it, so the user can choose between updating and doing
/// without. Grouped because one missing signal is often read in many places:
/// the F-14's CDNU lines appear on all three MCDU names, and 24 lines saying
/// the same thing bury the one fact in them.
fn flag_lines(
    name: &str,
    module: &str,
    flags: &[Flag],
    version: Option<&str>,
    nightly: &NightlyOnly,
) -> Vec<String> {
    let mut out = vec![format!(
        "warning  {name}: DCS-BIOS {} lacks what some rows read, so those rows are off. Everything else runs.",
        version.unwrap_or("here")
    )];
    // Reason, then the sources with that reason and what turning them off cost.
    let mut groups: Vec<(String, Vec<&str>, [usize; 3], Vec<&str>)> = Vec::new();
    for f in flags {
        let reason = match (&f.why, nightly.get(module, &f.source)) {
            (Unsound::Missing, Some(_)) => {
                format!("need the DCS-BIOS nightly; stable {} does not have them", nightly.stable)
            }
            (Unsound::Missing, None) => "are not in this DCS-BIOS".to_string(),
            (Unsound::AboveRange { value, max }, Some(Change::Range { nightly: Some(n), .. })) => format!(
                "tested against {value}, above the highest here, {max}; the DCS-BIOS nightly goes to {n}"
            ),
            (Unsound::AboveRange { value, max }, _) => {
                format!("tested against {value}, above the highest, {max}")
            }
        };
        let i = match groups.iter().position(|g| g.0 == reason) {
            Some(i) => i,
            None => {
                groups.push((reason, Vec::new(), [0; 3], Vec::new()));
                groups.len() - 1
            }
        };
        let group = &mut groups[i];
        if !group.1.contains(&f.source.as_str()) {
            group.1.push(&f.source);
        }
        group.2[match f.place {
            // A stored signal's chain goes the way a lamp's own does; counted
            // with the lamps, since that is what it costs most often.
            Place::Condition { .. } | Place::Signal { .. } => 0,
            Place::Branch { .. } => 1,
            Place::Field { .. } => 2,
        }] += 1;
        if !group.3.contains(&f.device.as_str()) {
            group.3.push(&f.device);
        }
    }
    for (reason, sources, counts, devices) in groups {
        let cost: Vec<String> = [
            (counts[0], "lamp(s) off"),
            (counts[1], "alternative(s) dropped"),
            (counts[2], "field(s) blank"),
        ]
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("{n} {what}"))
        .collect();
        out.push(format!(
            "           {}: {reason}. {} on {}",
            sources.join(", "),
            cost.join(", "),
            devices.join(", ")
        ));
    }
    out
}

/// Put a line from the profile loader on the console and in the log, as loud
/// as its first word says it is.
fn emit(line: &str) {
    match line.split_whitespace().next() {
        Some("skipped" | "warning" | "caution") => warn!("{line}"),
        _ => say!("{line}"),
    }
}

/// A cheap summary of a profile directory: name, size and modification time.
///
/// Polled rather than watched with a filesystem notification API, because the
/// daemon already wakes every 100 ms for the socket and a directory of a dozen
/// small files costs nothing to stat. It also avoids a dependency whose
/// behaviour differs per platform, for a feature that is pure convenience.
fn profiles_fingerprint(dir: &PathBuf) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let stamp = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        out.push((
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            meta.len(),
            stamp,
        ));
    }
    out.sort();
    out
}

/// The PC's settings, or every default with a warning when the file will
/// not read: a broken file should cost the choice, not the panels.
/// Ask GitHub for a newer release, on a thread of its own so the panels light
/// without waiting for it. None when the user has turned the check off.
fn start_release_check(
    settings_path: &Path,
) -> Option<std::thread::JoinHandle<Option<dsc_config::release::Update>>> {
    // Read here as well as in `run`: this is before `run` has read it, and a
    // file that will not parse is reported there.
    let settings = dsc_config::settings::Settings::load(settings_path).unwrap_or_default();
    if !settings.release_check {
        dlog::header("release  check turned off in settings");
        return None;
    }
    std::thread::Builder::new()
        .name("release check".into())
        .spawn(dsc_config::release::find)
        .ok()
}

/// Once DCS has closed, offer the release the check found, if there is one the
/// user has not skipped, and act on the answer.
///
/// Everything worth logging is logged before the notice goes up, and the log
/// is then closed: a converter started by a DCS restart while this one waits
/// takes the log over and rotates it, and a line written here after that would
/// land in its backup.
fn offer_release(
    check: std::thread::JoinHandle<Option<dsc_config::release::Update>>,
    settings_path: &Path,
) {
    // A flight ends long after the check does; a check still running (DCS
    // closed within seconds of starting) gives up within its own timeout.
    let Some(update) = check.join().ok().flatten() else {
        return;
    };
    let settings = dsc_config::settings::Settings::load(settings_path).unwrap_or_default();
    // Turned off while flying: say nothing.
    if !settings.release_check {
        return;
    }
    if settings.skipped_release.as_deref() == Some(update.latest.as_str()) {
        dlog::record(
            Level::Info,
            &format!("release  {} is out, and was skipped", update.latest),
        );
        return;
    }
    let notice = match notify::Notice::new(&update.latest, &update.current) {
        Ok(notice) => notice,
        Err(why) => {
            dlog::record(
                Level::Info,
                &format!("release  {} is out, but no notice: {why}", update.latest),
            );
            return;
        }
    };
    dlog::record(
        Level::Info,
        &format!(
            "release  {} is out; offered now DCS has closed, waiting up to {} min",
            update.latest,
            notify::WAIT_FOR.as_secs() / 60
        ),
    );
    dlog::stop();

    match notice.ask(notify::WAIT_FOR) {
        notify::Answer::View => {
            let _ = dsc_config::release::open(&update);
        }
        notify::Answer::Skip => {
            // Read again: the editor may have saved a change while this waited.
            if let Ok(mut settings) = dsc_config::settings::Settings::load(settings_path) {
                settings.skipped_release = Some(update.latest.clone());
                let _ = settings.save(settings_path);
            }
        }
        notify::Answer::Later => {}
    }
}

fn load_settings(path: &Path) -> dsc_config::settings::Settings {
    dsc_config::settings::Settings::load(path).unwrap_or_else(|e| {
        warn!(
            "could not read {}, so the settings are the defaults: {e}",
            path.display()
        );
        dsc_config::settings::Settings::default()
    })
}

/// A file's size and modification time, or None when it is not there.
fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let stamp = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    Some((meta.len(), stamp))
}

/// Run the converter.
///
/// The loop is deliberately boring: decode, feed the engine, write whatever it
/// asks for. Every policy decision - when to sweep, what to leave alone - lives
/// in `dsc-engine`, where it is tested without DCS or hardware.
fn run(
    devices_path: &PathBuf,
    user_devices_path: &Path,
    catalogue_dir: &PathBuf,
    profiles_dir: &PathBuf,
    defaults_dir: &PathBuf,
    pages_dir: &PathBuf,
    default_pages_dir: &PathBuf,
    displays_dir: &PathBuf,
    haptics_dirs: &haptics::Dirs,
    nightly_path: &Path,
    settings_path: &Path,
    web_page: &Path,
    bios: Option<&Path>,
    dry_run: bool,
    verbose: bool,
    seconds: Option<u64>,
    exit_when_idle: Option<u64>,
    skip_protocols: &[String],
    // The single-instance lock, held for the lifetime of the run, or None for
    // a dry run. Taken by the caller before anything here is loaded, so that a
    // second daemon neither opens the panels nor touches the log.
    lock: Option<UdpSocket>,
) -> Result<Ended> {
    println!("DCS Signal Converter {}", dsc_config::build_label());
    // Where everything came from. Half of what a report needs is which files
    // were actually read, and an install, a checkout and a copy pointed
    // somewhere by DSC_DATA all look alike from the outside.
    for (what, path) in [
        ("devices  ", devices_path.as_path()),
        ("boards   ", user_devices_path),
        ("catalogue", catalogue_dir.as_path()),
        ("profiles ", profiles_dir.as_path()),
        ("defaults ", defaults_dir.as_path()),
        ("pages    ", pages_dir.as_path()),
        ("shipped pages", default_pages_dir.as_path()),
        ("displays ", displays_dir.as_path()),
        ("haptics  ", &haptics_dirs.shipped),
        ("your haptics", &haptics_dirs.user),
        ("nightly  ", nightly_path),
        ("settings ", settings_path),
    ] {
        dlog::header(&format!("paths    {what} {}", path.display()));
    }
    // The user's own boards after the shipped inventory. A problem with
    // theirs is said and left out; it never stops the run.
    let (inventory, notes) = DeviceInventory::load_with_user(devices_path, user_devices_path)
        .with_context(|| format!("loading {}", devices_path.display()))?;
    for note in notes {
        warn!("devices  {note}");
    }
    let cat = load_catalogue(catalogue_dir, bios)?;
    let bios_json = catalogue_build::locate_bios_json(catalogue_dir, bios);
    let displays = DisplayCatalogue::load_dir(displays_dir)
        .with_context(|| format!("loading {}", displays_dir.display()))?;
    let nightly = NightlyOnly::load(nightly_path).unwrap_or_else(|e| {
        warn!("could not read {}: {e}", nightly_path.display());
        NightlyOnly::default()
    });
    dlog::header(&format!(
        "catalogue built from DCS-BIOS {}",
        cat.bios_version().unwrap_or("an unknown version")
    ));

    // Shipped profiles are copied in rather than read from a second folder, so
    // there is only ever one place profiles live and one place the user edits.
    // Seeding adds and never replaces, so this is safe on every start.
    let seeded = Profiles::new(defaults_dir, profiles_dir)
        .seed()
        .with_context(|| {
            format!(
                "seeding {} from {}",
                profiles_dir.display(),
                defaults_dir.display()
            )
        })?;
    if !seeded.is_empty() {
        say!(
            "seeded   {} profile(s) from {}",
            seeded.len(),
            defaults_dir.display()
        );
    }

    // Seeding only helps a profile the user does not have. This is the other
    // half: a profile written before we supported a panel has no rows for it,
    // and their file is the one that runs, so without this the lamps on that
    // panel could never be configured at all.
    for note in Profiles::new(defaults_dir, profiles_dir)
        .merge_new(&inventory, dsc_config::update_key())
        .with_context(|| format!("updating profiles in {}", profiles_dir.display()))?
    {
        say!("updated  {note}");
    }

    // The page library the same way, and apart: each reconciles against its
    // own snapshot and neither reads the other's files.
    let pages = Pages::new(default_pages_dir, pages_dir);
    let seeded = pages.seed().with_context(|| {
        format!(
            "seeding {} from {}",
            pages_dir.display(),
            default_pages_dir.display()
        )
    })?;
    if !seeded.is_empty() {
        say!(
            "seeded   {} page file(s) from {}",
            seeded.len(),
            default_pages_dir.display()
        );
    }
    for note in pages
        .merge_new(dsc_config::update_key())
        .with_context(|| format!("updating pages in {}", pages_dir.display()))?
    {
        say!("updated  {note}");
    }

    let loaded = load_profiles(
        profiles_dir,
        user_devices_path,
        pages_dir,
        &cat,
        &inventory,
        &displays,
        &nightly,
    );
    for line in &loaded.messages {
        // Kept, not merely said: which profiles ran, and which were thrown out
        // and why, is the first thing to check when a lamp does nothing.
        match line.split_whitespace().next() {
            Some("profile") => kept!("{line}"),
            _ => emit(line),
        }
    }
    if loaded.profiles.is_empty() {
        warn!(
            "No usable profiles in {}. Every LED will be swept to zero on module load.",
            profiles_dir.display()
        );
    }
    let profiles = loaded.profiles;

    // Only drive hardware that is actually plugged in. A shared profile may
    // name panels this user does not own, which is not an error.
    let mut protocols = panels::all()?;
    protocols.retain(|p| !skip_protocols.iter().any(|s| s == p.name()));
    for name in skip_protocols {
        kept!("panels   skipping every {name} device, as asked");
    }
    // Everything of every known brand that is plugged in, known to this build
    // or not. A panel missing from the inventory and a panel nobody plugged in
    // look identical from the profile's side, and only this separates them.
    for protocol in protocols.iter_mut() {
        for line in protocol.lines() {
            kept!("{line}");
        }
    }
    for protocol in &protocols {
        for d in protocol.present()? {
            dlog::header(&format!(
                "{:<8} {}  {}{}",
                protocol.name(),
                d.ident,
                d.product,
                if d.serial.is_empty() {
                    String::new()
                } else {
                    format!("  serial {}", d.serial)
                }
            ));
        }
    }
    // The web view's page as a file too, for OpenKneeboard, which loads it
    // before any mission starts this converter. Kept current with the build.
    if inventory
        .devices
        .iter()
        .any(|d| d.protocol == dsc_config::WEB_PROTOCOL)
    {
        if let Err(e) = dsc_config::web::write_page(web_page) {
            warn!(
                "could not write the web view's page to {}: {e}",
                web_page.display()
            );
        }
    }
    let mut connected = Vec::new();
    let mut handles: HashMap<String, Box<dyn Panel>> = HashMap::new();
    for spec in &inventory.devices {
        // A device naming a protocol this build cannot drive is a newer
        // inventory, not a broken one. Say so once and carry on with the rest,
        // rather than failing the run over a panel the user may not even own.
        if skip_protocols.contains(&spec.protocol) {
            continue;
        }
        let Some(protocol) = protocols.iter().find(|p| p.name() == spec.protocol) else {
            warn!(
                "{} asks for the {} protocol, which this build cannot drive. Skipped.",
                spec.display_name, spec.protocol
            );
            continue;
        };
        if !protocol.is_connected(spec)? {
            continue;
        }
        let glass: Vec<&str> = spec.displays().map(|(_, k)| k).collect();
        kept!(
            "device   {:<22} pid {}{}",
            spec.display_name,
            spec.usb_pid,
            if glass.is_empty() {
                String::new()
            } else {
                // Say whether the map for that glass was actually found. A
                // display declared with no map is silent otherwise: the panel
                // simply never lights and nothing explains it.
                format!(
                    "  display {}",
                    glass
                        .iter()
                        .map(|k| if displays.get(k).is_some() {
                            (*k).to_string()
                        } else {
                            format!("{k} (NO MAP FOUND)")
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        );
        connected.push(spec.key.clone());
        if !dry_run {
            handles.insert(spec.key.clone(), protocol.open(spec, &displays)?);
        }
    }
    if connected.is_empty() {
        warn!("No known devices connected. Nothing to drive.");
        return Ok(Ended::Other);
    }

    let mut trace = Trace {
        verbose,
        lamps: Trace::lamp_names(&inventory),
        ..Trace::default()
    };

    // The page keys, read even on a dry run: reading a panel sends it nothing.
    let mut settings = load_settings(settings_path);
    let mut settings_seen = file_stamp(settings_path);
    let modifier = modifier::Watch::start(settings.page_modifier.clone());
    // Which panels the active profile drives, so a key reader runs only for
    // those. Nothing is driven until an aircraft is.
    let driven = Arc::new(page_keys::Driven::default());
    let mut reading_for: BTreeSet<String> = BTreeSet::new();
    let (keys, lines) = page_keys::start(&inventory, &connected, &modifier, &driven);
    for line in lines {
        kept!("{line}");
    }
    kept!("keys     page modifier {}", settings.page_modifier.name());

    let mut panels = Panels {
        writers: HashMap::new(),
        fitted: HashMap::new(),
        finished: HashMap::new(),
        displays: displays.clone(),
        reported: HashMap::new(),
    };
    for (key, panel) in handles {
        panels
            .add(&key, panel)
            .with_context(|| format!("starting the writer for {key}"))?;
    }
    let mut engine = Engine::new(inventory, cat, profiles).with_displays(displays.clone());
    engine.set_connected(connected);
    // The grips' motors, from the haptics script's lines, on their own
    // thread. Started only once a grip with a motor is plugged in.
    let mut motors = haptics::Motors::new(haptics_dirs.clone());
    motors.set(panels.grips(engine.devices()));

    // A panel unplugged in flight is dropped rather than stopping the run, and
    // one plugged in is opened and painted. Windows says when a HID device
    // comes or goes, and the panels are looked at again once the notices stop.
    let notices = Arc::new(AtomicU64::new(0));
    let _device_changes = {
        let notices = Arc::clone(&notices);
        match dsc_input::on_device_change(Box::new(move || {
            notices.fetch_add(1, Ordering::SeqCst);
        })) {
            Ok(changes) => Some(changes),
            Err(e) => {
                warn!("panels   Windows will not say when panels come and go ({e}), so one unplugged in flight stays off until the converter restarts");
                None
            }
        }
    };
    let mut notices_seen = 0;
    let mut look_at: Option<Instant> = None;
    // Panels lost and looked for again once already; see the drop below.
    let mut retried: BTreeSet<String> = BTreeSet::new();
    let mut lost: Vec<(String, String)> = Vec::new();

    let mut listener = Listener::bind(Ipv4Addr::UNSPECIFIED)
        .context("joining the DCS-BIOS multicast group on 239.255.50.10:5010")?;
    // Optional DCS-BIOS-shaped sources (docs/SOURCES.md). Nothing depends on
    // one being installed, so a port that is taken costs only their signals.
    match listener.read_sources() {
        Ok(()) => say!("sources  listening on 127.0.0.1:{}", dsc_bios::SOURCES_PORT),
        Err(e) => warn!(
            "sources  cannot listen on 127.0.0.1:{} ({e}); signals from DSC-Sources will not arrive",
            dsc_bios::SOURCES_PORT
        ),
    }
    // One frame, so lamps or a paint the frame cap held back go out on time
    // even when no datagram follows the one that moved them.
    listener.set_read_timeout(Some(dsc_engine::FRAME_EVERY))?;

    // The panels latch. Ctrl-C must reach the clearing code rather than killing
    // the process, or the lamps stay lit until something else writes them.
    let running = Arc::new(AtomicBool::new(true));
    {
        let flag = Arc::clone(&running);
        ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst))
            .context("installing the Ctrl-C handler")?;
    }
    // Windows shutting down or signing out stops the loop the same way, and
    // waits for the clearing, which ends when this is dropped on the way out.
    #[cfg(windows)]
    let _session = match endsession::watch(Arc::clone(&running)) {
        Ok(w) => Some(w),
        Err(e) => {
            warn!("cannot hear Windows shutting down ({e}); a shutdown will leave the panels as they are");
            None
        }
    };

    say!(
        "Running{}{}. Ctrl-C to stop and clear the panels.",
        if dry_run {
            " (dry run - no HID writes)"
        } else {
            ""
        },
        if verbose { " (verbose)" } else { "" }
    );

    let started = Instant::now();
    let mut writes: Vec<BiosWrite> = Vec::new();
    let mut last_aircraft: Option<String> = None;

    // Each mission, the DCS-BIOS that DCS actually loaded is asked which
    // release it is. `rebuilt` allows one catalogue rebuild per mission, so a
    // mismatch that a rebuild cannot fix ends the run instead of looping.
    let mut version_checked = false;
    let mut rebuilt = false;

    // Silence only counts once the stream has been heard at least once, so
    // starting before DCS does not exit immediately. `None` means nothing has
    // arrived yet, which is a wait rather than a death.
    let idle_limit = exit_when_idle.map(Duration::from_secs);
    let mut last_traffic: Option<Instant> = None;
    let mut next_dcs_check = Instant::now();

    // Profile hot reload. The directory is checked on a timer, and a change is
    // acted on only once it has stopped changing, so a profile caught halfway
    // through being written is not read.
    // The rows for the user's boards are kept apart from the profiles, so a
    // change saved only there must reload them too.
    let rows_dir = user_devices_path.join(dsc_config::user_devices::ROWS);
    let mut fingerprint = [
        profiles_fingerprint(profiles_dir),
        profiles_fingerprint(pages_dir),
        profiles_fingerprint(&rows_dir),
    ]
    .concat();
    let mut settling: Option<Vec<(String, u64, u64)>> = None;
    let mut next_check = Instant::now() + PROFILE_POLL;
    let mut next_status = Instant::now() + STATUS_EVERY;
    let mut ended = Ended::Other;

    while running.load(Ordering::SeqCst) {
        if let Some(limit) = seconds {
            if started.elapsed() >= Duration::from_secs(limit) {
                break;
            }
        }

        // Asked to stand down, by `dcs-signal stop` or by the editor's Restart
        // Converter. Breaking here rather than exiting means the same way out
        // as Ctrl-C: every lamp this process lit is cleared and every screen it
        // drove is blanked, which a killed process would not do.
        if lock.as_ref().is_some_and(daemon::stop_requested) {
            say!("Asked to stop. Clearing the panels.");
            break;
        }

        // A flashing lamp turns between frames, so the wait ends when it does.
        let wait = engine
            .next_beat(Instant::now())
            .map_or(dsc_engine::FRAME_EVERY, |d| d.min(dsc_engine::FRAME_EVERY))
            .max(Duration::from_millis(1));
        listener.set_read_timeout(Some(wait))?;
        writes.clear();
        let mut did = Did::default();
        match listener.recv(&mut writes) {
            Ok(_) => {
                if !writes.is_empty() {
                    did.add(Did::FRAME);
                    // Said once each way round, because "is DCS-BIOS talking to
                    // us at all" is the first question every report comes down
                    // to, and the answer is otherwise nowhere in the file.
                    if last_traffic.is_none() {
                        say!(
                            "stream   first frame after {} ms",
                            started.elapsed().as_millis()
                        );
                    }
                    trace.tally.frames += 1;
                    trace.tally.words += writes.len() as u64;
                    last_traffic = Some(Instant::now());
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e).context("reading the export stream"),
        }

        let now = Instant::now();
        let elapsed = started.elapsed().as_millis();

        // A quiet stream alone is not a reason to touch the panels: the options
        // and controls menus pause the export too, and clearing there only
        // meant rebuilding everything on the way back. The last cockpit stays
        // lit until a new aircraft sweeps it or DCS itself is gone, and leaving
        // the loop clears the panels on the way out.
        if let (Some(limit), Some(seen)) = (idle_limit, last_traffic) {
            if now.saturating_duration_since(seen) >= limit && now >= next_dcs_check {
                next_dcs_check = now + DCS_RECHECK;
                did.add(Did::DCS_CHECK);
                if !dcs_is_running() {
                    say!(
                        "stream quiet for {}s and DCS is no longer running. Exiting.",
                        limit.as_secs()
                    );
                    ended = Ended::DcsClosed;
                    break;
                }
            }
        }

        if now >= next_check {
            next_check = now + PROFILE_POLL;
            did.add(Did::PROFILE_CHECK);
            // The settings file is small and written in one step, so a change
            // is read at once rather than settled like a profile.
            let stamp = file_stamp(settings_path);
            if stamp != settings_seen {
                settings_seen = stamp;
                settings = load_settings(settings_path);
                modifier.set(settings.page_modifier.clone());
                say!(
                    "settings reloaded: page modifier {}",
                    settings.page_modifier.name()
                );
            }
            for line in modifier.lines() {
                match line {
                    modifier::Line::Say(line) => say!("{line}"),
                    modifier::Line::Warn(line) => warn!("{line}"),
                }
            }
            let current = [
                profiles_fingerprint(profiles_dir),
                profiles_fingerprint(pages_dir),
                profiles_fingerprint(&rows_dir),
            ]
            .concat();
            if current != fingerprint {
                // Seen changed once; act on it when it looks the same twice
                // running. An editor saving a file and a hand edit both settle
                // within one poll, and a half-written file does not.
                if settling.as_ref() == Some(&current) {
                    fingerprint = current;
                    settling = None;
                    did.add(Did::PROFILE_RELOAD);

                    let reloaded = load_profiles(
                        profiles_dir,
                        user_devices_path,
                        pages_dir,
                        engine.catalogue(),
                        engine.devices(),
                        &displays,
                        &nightly,
                    );
                    say!(
                        "reloaded {} profile(s) from {}",
                        reloaded.profiles.len(),
                        profiles_dir.display()
                    );
                    for line in &reloaded.messages {
                        if line.starts_with("skipped") || reloaded.skipped > 0 {
                            emit(line);
                        } else {
                            // Not worth interrupting a console for on every
                            // save, but the log wants the whole picture.
                            note!("{line}");
                        }
                    }
                    let batch = engine.set_profiles(reloaded.profiles);
                    apply(&batch, &mut panels, dry_run, &mut trace, elapsed)?;
                    if let Some(name) = engine.aircraft() {
                        if let Some(p) = engine.active_profile() {
                            let p = p.clone();
                            trace.follow(&p, engine.catalogue(), engine.connected());
                            let line = format!("aircraft {name}  ->  profile {}", p.name);
                            println!("{line}");
                            dlog::context(&line);
                        }
                    }
                } else {
                    settling = Some(current);
                }
            } else {
                settling = None;
            }
        }

        // The key readers run only for panels the active profile drives and
        // whose screen has a page to swap to. Compared in place, since the
        // answer moves only with the aircraft, the profile or a panel coming
        // or going; a new set is built only when it has.
        let reads = |k: &String| {
            engine
                .active_profile()
                .is_some_and(|p| p.reads_page_keys(k))
        };
        if engine
            .connected()
            .iter()
            .any(|k| reads(k) != reading_for.contains(k))
            || reading_for.iter().any(|k| !engine.connected().contains(k))
        {
            reading_for = engine
                .connected()
                .iter()
                .filter(|k| reads(k))
                .cloned()
                .collect();
            driven.set(reading_for.clone());
            // Everything in the set has slots, so page keys of its own.
            modifier.want(!reading_for.is_empty());
        }

        // Page keys pressed since the last pass. Before the stream's own
        // batch, so a swap goes out as soon as the loop wakes.
        while let Ok(event) = keys.try_recv() {
            match event {
                page_keys::KeyEvent::Down {
                    device,
                    number,
                    modifier,
                } => {
                    let Some(spec) = engine.devices().device(&device) else {
                        continue;
                    };
                    let Some(slot) = spec.slot_of_button(number) else {
                        continue;
                    };
                    let key = spec.page_keys[slot].clone();
                    // The chosen modifier alone, or the press is DCS's.
                    if !modifier {
                        continue;
                    }
                    // A panel this aircraft leaves alone has no page to swap,
                    // and a digit typed for a web view nobody turned on is
                    // not worth a line in the log.
                    if !engine.active_profile().is_some_and(|p| p.drives(&device)) {
                        continue;
                    }
                    match engine.show_slot(&device, slot) {
                        Some(batch) => {
                            did.add(Did::PAGE_KEY);
                            let what = engine
                                .active_profile()
                                .and_then(|p| p.page_runs.get(&device))
                                .and_then(|r| r.slots.get(slot))
                                .map_or(String::new(), |s| match s {
                                    dsc_config::SlotRun::Page { name, .. } => format!(", {name:?}"),
                                    dsc_config::SlotRun::Blank => ", blank".to_string(),
                                    dsc_config::SlotRun::Off => String::new(),
                                });
                            kept!("page     {device} {key}  ->  slot {}{what}", slot + 1);
                            apply(&batch, &mut panels, dry_run, &mut trace, elapsed)?;
                            // The fields on the glass changed, so the signals
                            // worth logging did too. Without this a blank slot
                            // went on logging the page it replaced. Flushed
                            // first, so the old page's last lines are not lost.
                            if let Some(p) = engine.active_profile() {
                                let p = p.clone();
                                trace.flush(now + dlog::THROTTLE);
                                trace.follow(&p, engine.catalogue(), engine.connected());
                            }
                        }
                        None => note!(
                            "page     {device} {key}  ->  slot {} changes nothing",
                            slot + 1
                        ),
                    }
                }
                page_keys::KeyEvent::Lost { device, why } => {
                    warn!("keys     {device}: stopped reading its keys ({why}); page keys do nothing until the converter restarts");
                }
                page_keys::KeyEvent::Gone { device, why } => {
                    lost.push((device, format!("reading its keys: {why}")));
                }
                page_keys::KeyEvent::Unseen { device } => {
                    warn!("keys     {device}: no collection with its buttons was found, so its page keys do nothing until the aircraft, the profile or the panel changes");
                }
            }
        }

        let batch = if writes.is_empty() {
            engine.tick(now)
        } else {
            engine.ingest(&writes, now)
        };

        // After ingest, so a signal line and the lamp it moved read in the
        // order they happened. Not gated on --verbose any more: what arrived
        // is half of what a report needs, and the console was never where it
        // was going to be read.
        trace.signals(&writes, engine.state(), elapsed);

        let current = engine.aircraft().map(str::to_string);
        if current != last_aircraft {
            did.add(Did::AIRCRAFT);
            if let Some(name) = &current {
                match engine.active_profile() {
                    Some(p) => {
                        let line = format!("aircraft {name}  ->  profile {}", p.name);
                        println!("{line}");
                        dlog::context(&line);
                        // Followed whether or not a console is watching: which
                        // signals this profile reads is most of what the log is
                        // for, and the console only ever saw it with --verbose.
                        trace.follow(p, engine.catalogue(), engine.connected());
                        note!(
                            "profile  following {} signal address(es) for {}",
                            trace.sources.len(),
                            p.name
                        );
                        if verbose {
                            println!(
                                "  following {} signal address(es) for this profile",
                                trace.sources.len()
                            );
                        }
                    }
                    None => {
                        let line = format!("aircraft {name}  ->  no profile; panels will clear");
                        println!("{line}");
                        dlog::context(&line);
                        // Write a stub so the aircraft shows up in the editor
                        // with every lamp listed and nothing assigned. Takes
                        // effect next run; the panel stays cleared this time.
                        if let Err(e) =
                            write_stub(profiles_dir, name, engine.catalogue(), engine.devices())
                        {
                            warn!("  could not write a starter profile: {e:#}");
                        }
                    }
                }
            }
            last_aircraft = current;
            version_checked = false;
            rebuilt = false;
        }

        // What the grips' motors play is the aircraft profile's choice. Every
        // pass, so an edit saved in the editor reaches them with the reload;
        // only a change goes to the haptics thread.
        if let (Some(p), Some(aircraft)) = (engine.active_profile(), engine.aircraft()) {
            motors.choose(&p.haptics, aircraft);
        }

        apply(&batch, &mut panels, dry_run, &mut trace, elapsed)?;

        if !version_checked && engine.aircraft().is_some() {
            match running_version(&engine) {
                Running::NotYet => {}
                Running::Matches => version_checked = true,
                Running::Unreported => {
                    version_checked = true;
                    warn!("DCS-BIOS does not report its version, so it cannot be checked against the catalogue.");
                }
                Running::Differs(running) => {
                    let built = engine
                        .catalogue()
                        .bios_version()
                        .unwrap_or("unknown")
                        .to_string();
                    let installed = catalogue_build::installed_version(&bios_json);
                    // The catalogue is behind the installed DCS-BIOS: it was
                    // updated between missions while this daemon ran. What DCS
                    // loaded this mission is what is installed, so rebuilding
                    // fixes it. The version is read again afterwards, through
                    // the new catalogue's address.
                    if !rebuilt && installed.as_deref() != Some(built.as_str()) {
                        rebuilt = true;
                        did.add(Did::CATALOGUE);
                        say!("catalogue rebuilt: DCS is running DCS-BIOS {running:?}");
                        let cat = load_catalogue(catalogue_dir, bios)?;
                        let reloaded = load_profiles(
                            profiles_dir,
                            user_devices_path,
                            pages_dir,
                            &cat,
                            engine.devices(),
                            &displays,
                            &nightly,
                        );
                        for line in &reloaded.messages {
                            emit(line);
                        }
                        let batch = engine.set_catalogue(cat, reloaded.profiles);
                        apply(&batch, &mut panels, dry_run, &mut trace, elapsed)?;
                        if let Some(p) = engine.active_profile() {
                            let p = p.clone();
                            trace.follow(&p, engine.catalogue(), engine.connected());
                        }
                    } else {
                        // DCS runs a release that is not installed, which is an
                        // update made while the mission was loaded, or one the
                        // catalogue cannot even read the version of. No
                        // catalogue matches the code DCS is running.
                        warn!(
                            "DCS is running DCS-BIOS {running:?}, but the catalogue is built from {built} and {} is installed. Signals would be read from the wrong addresses, so DCS Signal Converter is stopping. The next mission loads the installed DCS-BIOS and starts it again with a catalogue that matches it.",
                            installed.as_deref().unwrap_or("no version")
                        );
                        break;
                    }
                }
            }
        }

        // Panels that stopped answering, and panels Windows says came or went.
        // After everything above, so this pass's writes are already with the
        // writers, and a panel dropped here is not written again.
        let heard = notices.load(Ordering::SeqCst);
        if heard != notices_seen {
            notices_seen = heard;
            retried.clear();
            look_at = Some(now + REPLUG_SETTLE);
        }
        lost.extend(panels.failed());
        let looking = look_at.is_some_and(|t| now >= t);
        if looking || !lost.is_empty() {
            did.add(Did::PANELS);
            let mut present = engine.connected().to_vec();
            for (key, why) in lost.drain(..) {
                if !present.contains(&key) {
                    continue;
                }
                warn!("panels   {key} stopped answering ({why}); dropped until it is back");
                present.retain(|k| k != &key);
                panels.forget(&key);
                // Looked for again once, for a panel that never left: a quick
                // replug, or a glitch, sends no notice after the panel is
                // dropped. After that only a notice brings it back, so a panel
                // that fails every write is not reopened over and over.
                if retried.insert(key) {
                    look_at.get_or_insert(now + REPLUG_SETTLE);
                }
            }
            if looking {
                look_at = None;
                present = look_for_panels(
                    &mut protocols,
                    engine.devices(),
                    &present,
                    &displays,
                    dry_run,
                    &mut panels,
                );
            }
            motors.set(panels.grips(engine.devices()));
            if present != engine.connected() {
                let batch = engine.replug(present);
                apply(&batch, &mut panels, dry_run, &mut trace, elapsed)?;
                if let Some(p) = engine.active_profile() {
                    let p = p.clone();
                    trace.follow(&p, engine.catalogue(), engine.connected());
                }
            }
        }

        // The log's own housekeeping, last, because everything above may have
        // added to it. The status line goes out even on a pass that did
        // nothing: a quiet minute and a wedged daemon read alike otherwise.
        trace.flush(now);
        trace.tally.pass(now.elapsed(), did);
        if now >= next_status {
            next_status = now + STATUS_EVERY;
            note!("{}", trace.tally.report());
            for line in panels.report() {
                note!("{line}");
            }
        }
    }

    println!();
    let batch = engine.shutdown();
    let cleared = batch.writes.len();
    let elapsed = started.elapsed().as_millis();
    apply(&batch, &mut panels, dry_run, &mut trace, elapsed)?;
    // The motors' zeroes go to the writers before they finish.
    motors.finish();
    panels.finish()?;
    // Past the throttle's window, so the last second of a flight is written
    // rather than held back by a daemon that is about to exit.
    trace.flush(Instant::now() + dlog::THROTTLE);
    note!("{}", trace.tally.report());
    for line in panels.report() {
        note!("{line}");
    }
    say!("Stopped. Cleared {cleared} LED(s).");
    Ok(ended)
}

/// Why a run ended, as far as anything after it cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// DCS is gone, so the user is back on the desktop.
    DcsClosed,
    /// Anything else: asked to stop, Ctrl-C, a time limit, nothing to drive.
    Other,
}

/// The open panels, each written from its own thread.
///
/// The displays are kept for the trace, which reads a text screen back as the
/// lines it shows. Everything about how a panel is actually driven, including
/// which font its grid is holding, belongs to the backend behind [`Panel`].
struct Panels {
    writers: HashMap<String, panels::Writer>,
    /// The parts that answered when each panel was opened, for a panel whose
    /// protocol asks; see [`Panel::fitted`].
    fitted: HashMap<String, Vec<u32>>,
    /// What each writer had sent in all when it finished, for the last
    /// status line.
    finished: HashMap<String, panels::Sent>,
    displays: DisplayCatalogue,
    /// What each panel had been sent at the last status line.
    reported: HashMap<String, panels::Sent>,
}

/// How long the exit waits for a panel to take its clearing writes. Far more
/// than a clear takes; a panel still busy after it has stopped answering.
const FINISH_WITHIN: Duration = Duration::from_secs(5);

impl Panels {
    /// Give a panel just opened its writer.
    fn add(&mut self, key: &str, panel: Box<dyn Panel>) -> Result<()> {
        let fitted = panel.fitted();
        let writer = panels::Writer::start(key, panel)?;
        self.writers.insert(key.to_string(), writer);
        match fitted {
            Some(parts) => self.fitted.insert(key.to_string(), parts),
            None => self.fitted.remove(key),
        };
        Ok(())
    }

    /// Every grip motor on an open panel. A part is taken as fitted if it
    /// answered at open, or if nothing did: a throttle that does not answer
    /// the heartbeat still has the grips its pid says.
    fn grips(&self, inventory: &DeviceInventory) -> Vec<haptics::Grip> {
        let mut grips = Vec::new();
        for (key, writer) in &self.writers {
            let Some(spec) = inventory.device(key) else {
                continue;
            };
            let answered = self.fitted.get(key).filter(|p| !p.is_empty());
            for part in &spec.parts {
                let Some(index) = part.motor else {
                    continue;
                };
                if answered.is_some_and(|a| !part.part_ids().any(|id| a.contains(&id))) {
                    continue;
                }
                grips.push(haptics::Grip {
                    device: key.clone(),
                    device_name: spec.display_name.clone(),
                    name: part.name.clone(),
                    part_id: part.part_id,
                    index,
                    kind: part.grip,
                    poster: writer.poster(),
                });
            }
        }
        grips.sort_by(|a, b| (&a.device, a.part_id).cmp(&(&b.device, b.part_id)));
        grips
    }

    /// Leave a batch's writes with each panel's writer.
    fn post(&self, batch: &Batch) {
        for (key, writer) in &self.writers {
            let lamps = batch.writes.iter().filter(|w| &w.id.device == key);
            let screens = batch.lcd.iter().filter(|w| &w.device == key);
            writer.post(lamps, screens);
        }
    }

    /// Each panel whose writes have failed, and why.
    fn failed(&self) -> Vec<(String, String)> {
        self.writers
            .iter()
            .filter_map(|(key, writer)| {
                Some((key.clone(), format!("writing: {}", writer.failed()?)))
            })
            .collect()
    }

    /// Stop writing a panel that has gone. Its counts go with it, so one
    /// opened again in its place starts its status line from nothing.
    fn forget(&mut self, key: &str) {
        self.writers.remove(key);
        self.fitted.remove(key);
        self.reported.remove(key);
    }

    /// Let every writer finish what it has, the clear included, and stop.
    fn finish(&mut self) -> Result<()> {
        let mut first_error = None;
        for (key, writer) in self.writers.drain() {
            match writer.finish(FINISH_WITHIN) {
                Ok(sent) => {
                    self.finished.insert(key, sent);
                }
                Err(e) => {
                    first_error.get_or_insert(e.context(format!("finishing {key}")));
                }
            }
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// A status line per panel written to since the last one: what it was
    /// sent, how long its writer was blocked on USB, and how many screen
    /// pieces were replaced by a newer one before they went.
    fn report(&mut self) -> Vec<String> {
        let mut now: Vec<(String, panels::Sent)> = self
            .writers
            .iter()
            .map(|(k, w)| (k.clone(), w.sent()))
            .chain(self.finished.iter().map(|(k, s)| (k.clone(), *s)))
            .collect();
        now.sort_by(|a, b| a.0.cmp(&b.0));
        let mut lines = Vec::new();
        for (key, sent) in now {
            let then = self.reported.get(&key).copied().unwrap_or_default();
            let d = sent - then;
            if d.reports > 0 {
                lines.push(format!(
                    "status   {key:<22} {} report(s), {} KB, writing {} ms, {} superseded",
                    d.reports,
                    d.bytes.div_ceil(1024),
                    d.writing.as_millis(),
                    d.superseded
                ));
            }
            self.reported.insert(key, sent);
        }
        lines
    }
}

/// Which panels are plugged in now, in inventory order, as at the start. One
/// that has arrived is opened and given a writer, and one that has gone loses
/// its writer. `current` is what the engine has as connected.
fn look_for_panels(
    protocols: &mut [Box<dyn Protocol>],
    inventory: &DeviceInventory,
    current: &[String],
    displays: &DisplayCatalogue,
    dry_run: bool,
    panels: &mut Panels,
) -> Vec<String> {
    for protocol in protocols.iter_mut() {
        if let Err(e) = protocol.refresh() {
            warn!(
                "panels   could not look at the {} panels again: {e:#}",
                protocol.name()
            );
        }
        for line in protocol.lines() {
            kept!("{line}");
        }
    }
    let mut present = Vec::new();
    for spec in &inventory.devices {
        let Some(protocol) = protocols.iter().find(|p| p.name() == spec.protocol) else {
            continue;
        };
        let was = current.contains(&spec.key);
        // Not knowing is not a change.
        let here = protocol.is_connected(spec).unwrap_or(was);
        match (was, here) {
            (true, true) => present.push(spec.key.clone()),
            (true, false) => {
                kept!("panels   {} unplugged", spec.display_name);
                panels.forget(&spec.key);
            }
            (false, true) => {
                if !dry_run {
                    let opened = protocol
                        .open(spec, displays)
                        .and_then(|panel| panels.add(&spec.key, panel));
                    match opened {
                        Ok(()) => {}
                        Err(e) => {
                            warn!(
                                "panels   {} plugged in, but could not be opened: {e:#}",
                                spec.display_name
                            );
                            continue;
                        }
                    }
                }
                kept!("panels   {} plugged in", spec.display_name);
                present.push(spec.key.clone());
            }
            (false, false) => {}
        }
    }
    present
}

/// A text grid's buffer as the lines it shows, for the trace.
fn text_rows(w: &dsc_engine::LcdWrite, displays: &DisplayCatalogue) -> Vec<String> {
    let columns = w.grid.map(|g| g.columns).unwrap_or_else(|| {
        displays
            .get(&w.display)
            .and_then(|d| d.text.as_ref())
            .map_or(24, |t| t.columns)
    });
    dsc_config::text_cells(&w.bytes)
        .chunks(columns)
        .map(|row| row.iter().map(|c| c.ch).collect())
        .collect()
}

fn apply(
    batch: &Batch,
    panels: &mut Panels,
    dry_run: bool,
    trace: &mut Trace,
    elapsed: u128,
) -> Result<()> {
    // Before the early return: a reading can move without a cell changing.
    trace.drawn(&batch.drawn, elapsed);
    if batch.is_empty() {
        return Ok(());
    }
    let now = Instant::now();
    let verb = match batch.cause {
        Cause::ModuleLoad => "sweep",
        Cause::SignalChange => "write",
        Cause::Shutdown => "clear",
        Cause::ProfileReload => "reload",
        Cause::PageSwap => "page",
        Cause::Replug => "replug",
    };
    for w in &batch.writes {
        let lamp = trace.lamp(&w.id);
        let line = format!("{elapsed:>8} ms  {verb:<7} {lamp:<28} = {}", w.value);
        if trace.verbose {
            println!("{line}");
        } else if dry_run {
            // Without --verbose a dry run still says what it would have sent,
            // which is the whole point of a dry run.
            println!(
                "  {:?}  {} part 0x{:04x} index {:<2} = {}",
                batch.cause, w.id.device, w.id.part_id, w.id.index, w.value
            );
        }
        trace.log(&format!("led:{lamp}"), now, line);
        trace.tally.leds += 1;
    }

    // Displays. A write is a piece of a device-side bitmap, segments or pixels,
    // so it is not readable as text here; the engine has already decided what
    // the glass should say and this only carries it.
    for w in &batch.lcd {
        // A text grid is readable, so it is shown as its lines, blank ones
        // left out. Everything else is a bitmap and prints as bytes.
        let hex = || {
            if w.transport == Transport::Text {
                return text_rows(w, &panels.displays)
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| !row.trim().is_empty())
                    .map(|(n, row)| format!("\n      row {:>2} |{row}|", n + 1))
                    .collect::<String>();
            }
            w.bytes
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let verb = match batch.cause {
            Cause::Shutdown => "blank",
            _ => "paint",
        };
        let what = format!("{} group {}", w.device, w.group);
        // Every row of a blanked text screen is empty and empty rows are left
        // out, so say so rather than trailing off after the equals sign.
        let shown = match hex() {
            text if text.is_empty() => "(blank)".to_string(),
            text => text,
        };
        if trace.verbose {
            println!("{elapsed:>8} ms  {verb:<7} {what:<28} = {shown}");
        } else if dry_run {
            println!(
                "  {:?}  {} display group {:<2} = {}",
                batch.cause, w.device, w.group, shown
            );
        }
        // A text screen is logged as what it says, since that is the thing
        // worth reading afterwards. A bitmap is logged as its head and its
        // length: a screen's worth of hex, even once a second, would be most
        // of the file and tells nobody anything they could check.
        let logged = if w.transport == Transport::Text {
            shown
        } else {
            brief(&w.bytes)
        };
        trace.log(
            &format!("lcd:{}/{}", w.device, w.group),
            now,
            format!("{elapsed:>8} ms  {verb:<7} {what:<28} = {logged}"),
        );
        trace.tally.paints += 1;
    }

    // Each panel's writer takes it from here, on its own thread, lamps before
    // screens and flushed once, as this loop used to. Nothing here waits for
    // it; a write that fails is picked up by `Panels::check`.
    if !dry_run {
        panels.post(batch);
    }
    Ok(())
}

/// The head of a bitmap and how long it was, for the log.
fn brief(bytes: &[u8]) -> String {
    const SHOWN: usize = 16;
    let head = bytes
        .iter()
        .take(SHOWN)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > SHOWN {
        format!("{head} ... ({} bytes)", bytes.len())
    } else {
        format!("{head} ({} bytes)", bytes.len())
    }
}

/// Write a starter profile for an aircraft nothing is configured for.
///
/// Never overwrites: if the file exists the user has already started on it, and
/// a profile they are part-way through editing is worth more than a fresh stub.
fn write_stub(
    profiles_dir: &PathBuf,
    aircraft: &str,
    cat: &Catalogue,
    devices: &DeviceInventory,
) -> Result<()> {
    let Some(module) = cat.for_aircraft(aircraft) else {
        // No DCS-BIOS support means there is nothing to bind to, so a stub would
        // be a file that can never work. Say so instead of writing one.
        warn!("  {aircraft} has no DCS-BIOS catalogue entry, so nothing can be bound to it.");
        return Ok(());
    };

    // Named for a person, so NONE becomes "No aircraft"; the aircraft it claims
    // stays what DCS-BIOS reports, since that is what gets matched.
    let name = profile_name_for(aircraft);
    let stem = file_stem(name);
    if stem.is_empty() {
        warn!("  {aircraft:?} gives no usable file name, so no starter profile was written.");
        return Ok(());
    }
    let path = profiles_dir.join(format!("{stem}.json"));
    if path.exists() {
        return Ok(());
    }
    // No profile loaded is not the same as none claiming it: one that was
    // skipped still does, and a stub beside it would claim the aircraft twice
    // once that one is fixed. Only the active folder is read, so no defaults.
    if let Some(owner) = Profiles::new(PathBuf::new(), profiles_dir)
        .claimed_aircraft()
        .get(aircraft)
    {
        warn!("  {owner} claims {aircraft} but was skipped; fix it rather than starting another.");
        return Ok(());
    }

    std::fs::create_dir_all(profiles_dir)?;
    let profile = Profile::stub(name, aircraft, &module.module, devices);
    let lamps = profile.bindings.len();
    profile.save(&path)?;
    say!("  wrote {} with {lamps} unassigned lamp(s)", path.display());
    Ok(())
}
