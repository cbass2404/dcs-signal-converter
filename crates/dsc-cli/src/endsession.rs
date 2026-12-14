//! Windows shutting down, restarting or signing out, heard in time to clear
//! the panels.
//!
//! The lamps and the grip motors latch, so a converter ended without running
//! its shutdown leaves them as they were: a motor left running buzzes all
//! night on a port that stays powered with the PC off. Ctrl-C reaches the
//! console handler, but Windows does not tell a console process that has
//! loaded user32 (this one has, for Raw Input) about a shutdown or a sign-out
//! that way. It tells top-level windows. So a hidden one listens, stops the
//! main loop the way Ctrl-C does, and holds Windows until the panels are
//! cleared or [`WAIT`] has passed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use dsc_config::log::{self as dlog, Level};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, MSG, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
};

/// How long Windows is held for the clearing. A clear takes well under a
/// second; this matches how long the exit waits for a panel, and Windows ends
/// a process that keeps it waiting much longer on its own.
const WAIT: Duration = Duration::from_secs(5);

/// What the window's procedure needs, which Windows gives it no way to carry.
struct Shared {
    /// The run's own flag, the one Ctrl-C clears. `None` between runs.
    running: Mutex<Option<Arc<AtomicBool>>>,
    /// Set once the run has cleared the panels and let go.
    cleared: Mutex<bool>,
    done: Condvar,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

/// Held for a run. Dropped once the panels are cleared, which lets a waiting
/// shutdown go on.
pub struct Watch;

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(s) = SHARED.get() {
            *lock(&s.running) = None;
            *lock(&s.cleared) = true;
            s.done.notify_all();
        }
    }
}

/// Clear `running` if Windows starts to end the session, and keep it waiting
/// until the returned [`Watch`] is dropped. The window is made once a process;
/// a later run only hands over its own flag.
pub fn watch(running: Arc<AtomicBool>) -> std::io::Result<Watch> {
    let mut first = false;
    let shared = SHARED.get_or_init(|| {
        first = true;
        Shared {
            running: Mutex::new(None),
            cleared: Mutex::new(false),
            done: Condvar::new(),
        }
    });
    *lock(&shared.running) = Some(running);
    *lock(&shared.cleared) = false;
    if first {
        let (made, told) = mpsc::channel();
        std::thread::Builder::new()
            .name("end session".into())
            .spawn(move || {
                let window = make_window();
                let ok = window.is_ok();
                let _ = made.send(window);
                if ok {
                    pump();
                }
            })?;
        told.recv()
            .map_err(|_| std::io::Error::other("the end session thread stopped"))??;
    }
    Ok(Watch)
}

fn make_window() -> std::io::Result<()> {
    let class: Vec<u16> = "DcsSignalEndSession\0".encode_utf16().collect();
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        // SAFETY: every other field of WNDCLASSW is a number or a handle,
        // for which zero means none.
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { RegisterClassW(&wc) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Top-level, so the session messages reach it, and never shown. A
    // message-only window would be simpler and is never sent them.
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if window.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn pump() {
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // Never stands in the way: the clearing happens at the end.
        WM_QUERYENDSESSION => 1,
        // Windows may end the process as soon as this returns, so it returns
        // only once the panels are cleared.
        WM_ENDSESSION => {
            if wparam != 0 {
                ending();
            }
            0
        }
        _ => unsafe { DefWindowProcW(window, msg, wparam, lparam) },
    }
}

fn ending() {
    let Some(s) = SHARED.get() else { return };
    let Some(running) = lock(&s.running).clone() else {
        return;
    };
    let line = "Windows is ending the session. Clearing the panels.";
    println!("{line}");
    dlog::record(Level::Info, line);
    running.store(false, Ordering::SeqCst);
    let cleared = lock(&s.cleared);
    let (cleared, _) = s
        .done
        .wait_timeout_while(cleared, WAIT, |c| !*c)
        .unwrap_or_else(|e| e.into_inner());
    if !*cleared {
        dlog::record(
            Level::Warn,
            &format!(
                "the panels were not cleared within {} s of Windows asking",
                WAIT.as_secs()
            ),
        );
    }
}

/// A poisoned lock still holds a usable value here: a flag and a bool.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
