//! Keeping SimAppPro's HID log long enough to read it.
//!
//! With `"HIDLog": true` in its config, SimAppPro writes every frame it sends
//! a panel to `WWTHID.log`. That is how a WinWing device we do not ship yet is
//! measured: each light SimAppPro turns on shows as the exact write behind it.
//! The log also holds every joystick poll, and SimAppPro truncates it in place
//! at about 43 MB, which with a few panels connected is under a minute. Read
//! afterwards, only the last few seconds survive.
//!
//! So this follows the log while it grows, keeps every line that is not a
//! poll (`InputData`), and starts again from the top when the file shrinks.
//! The result is one file a user can attach to an issue.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

/// Fast enough that the log cannot fill and wrap between two reads.
const POLL: Duration = Duration::from_millis(20);

fn appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

/// Where SimAppPro writes its HID log.
pub fn log_path() -> Option<PathBuf> {
    appdata().map(|a| a.join("WWTHID").join("SimAppPro").join("WWTHID.log"))
}

/// SimAppPro's own settings, holding the HIDLog switch.
pub fn config_path() -> Option<PathBuf> {
    appdata().map(|a| a.join("SimAppPro").join("config.json"))
}

/// Whether SimAppPro's config turns the HID log on. `None` when there is no
/// config to read, which is SimAppPro not installed or never started.
pub fn hid_log_on(config: &Path) -> Option<bool> {
    let text = fs::read_to_string(config).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(json.get("HIDLog").and_then(|v| v.as_bool()) == Some(true))
}

/// Splits what was read onto lines, carrying an unfinished last line into
/// `partial`, and returns the complete ones that are not joystick polls.
pub fn keep_lines(partial: &mut Vec<u8>, chunk: &[u8]) -> Vec<Vec<u8>> {
    partial.extend_from_slice(chunk);
    let mut kept = Vec::new();
    let mut start = 0;
    while let Some(end) = partial[start..].iter().position(|&b| b == b'\n') {
        let line = &partial[start..start + end + 1];
        if !contains(line, b"InputData:") {
            kept.push(line.to_vec());
        }
        start += end + 1;
    }
    partial.drain(..start);
    kept
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

pub fn capture(out: &Path, seconds: Option<u64>) -> Result<()> {
    let log = log_path().context("APPDATA is not set, so SimAppPro's log cannot be found")?;
    let config = config_path().context("APPDATA is not set")?;
    match hid_log_on(&config) {
        Some(true) => {}
        Some(false) => {
            println!("SimAppPro's HID log is off, so nothing will be written to capture.");
            println!(
                "Close SimAppPro, add  \"HIDLog\": true,  to {}",
                config.display()
            );
            println!("and start SimAppPro again: it reads that setting only at startup.");
        }
        None => println!(
            "Could not read {}. Is SimAppPro installed and started once?",
            config.display()
        ),
    }

    let running = Arc::new(AtomicBool::new(true));
    {
        let flag = Arc::clone(&running);
        ctrlc::set_handler(move || flag.store(false, Ordering::SeqCst))
            .context("installing the Ctrl-C handler")?;
    }

    let mut file = File::create(out).with_context(|| format!("creating {}", out.display()))?;
    // Said in full, so the file can be found to attach wherever this ran.
    let out = std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf());
    let out = out.as_path();
    // What is already in the log is from before the user started; begin at
    // its end so the capture holds only what they do now.
    let mut pos = fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
    let mut partial = Vec::new();
    let (mut kept, mut wraps) = (0usize, 0usize);
    let start = Instant::now();
    let deadline = seconds.map(|s| start + Duration::from_secs(s));

    println!("Following {}", log.display());
    println!("Writing to {}", out.display());
    println!("Now work each light in SimAppPro, one at a time. Ctrl-C to stop.");

    while running.load(Ordering::SeqCst) && deadline.is_none_or(|d| Instant::now() < d) {
        let size = match fs::metadata(&log) {
            Ok(m) => m.len(),
            Err(_) => {
                std::thread::sleep(POLL);
                continue;
            }
        };
        if size < pos {
            wraps += 1;
            pos = 0;
            partial.clear();
            writeln!(
                file,
                "# log wrapped ({wraps}) at {:.1}s",
                start.elapsed().as_secs_f64()
            )?;
        }
        if size > pos {
            let mut f = match File::open(&log) {
                Ok(f) => f,
                Err(_) => {
                    std::thread::sleep(POLL);
                    continue;
                }
            };
            f.seek(SeekFrom::Start(pos))?;
            let mut chunk = Vec::with_capacity((size - pos) as usize);
            f.take(size - pos).read_to_end(&mut chunk)?;
            pos += chunk.len() as u64;
            for line in keep_lines(&mut partial, &chunk) {
                file.write_all(&line)?;
                kept += 1;
            }
            file.flush()?;
        }
        std::thread::sleep(POLL);
    }

    println!("Kept {kept} lines in {}.", out.display());
    if kept == 0 {
        println!("Nothing was captured. Check the HID log is on and SimAppPro was started after turning it on.");
    } else {
        println!("Attach that file to the issue. Turn \"HIDLog\" back off when you are done: the log grows quickly.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_sends_and_drops_polls() {
        let mut partial = Vec::new();
        let chunk = b"HidData:PTO,SET_LEDX,send,channel:2,id: 05 bf 00 00,len:1,data: 00\r\n\
InputData:PTO,01 02 03\r\n\
HidData:PTO,SET_LEDX,accept,chan";
        let kept = keep_lines(&mut partial, chunk);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].starts_with(b"HidData:PTO,SET_LEDX,send"));
        assert_eq!(partial, b"HidData:PTO,SET_LEDX,accept,chan");

        let kept = keep_lines(&mut partial, b"nel:2\r\n");
        assert_eq!(
            kept,
            vec![b"HidData:PTO,SET_LEDX,accept,channel:2\r\n".to_vec()]
        );
        assert!(partial.is_empty());
    }

    #[test]
    fn reads_the_hid_log_switch() {
        let dir = std::env::temp_dir().join(format!("dsc-simapppro-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.json");
        fs::write(&config, r#"{"HIDLog": true, "Other": 1}"#).unwrap();
        assert_eq!(hid_log_on(&config), Some(true));
        fs::write(&config, r#"{"Other": 1}"#).unwrap();
        assert_eq!(hid_log_on(&config), Some(false));
        assert_eq!(hid_log_on(&dir.join("missing.json")), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
