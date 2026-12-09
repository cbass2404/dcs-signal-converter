//! Whether a different release is out, for the banner at the foot of the window.
//!
//! Asked of GitHub once per start, by the rules in `dsc_config::release`, which
//! the converter shares. Any failure means no banner.
//!
//! The window never opens a URL itself. It asks for "the update" and the
//! backend opens the release page the check built, so nothing on the page can
//! steer it to any other address.
//!
//! A release skipped from the converter's notice is still shown here: the bar
//! asks nothing of anyone, and is only seen by someone who opened the editor.

use std::sync::Mutex;

use dsc_config::release::{self, Update};

/// What the last check found, for `open_update`.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

/// A release other than this one, or none. Never an error: see the module note.
#[tauri::command]
pub async fn update_check(found: tauri::State<'_, Found>) -> Result<Option<Update>, String> {
    // The check blocks, so it runs where blocking is allowed.
    let update = tauri::async_runtime::spawn_blocking(release::find)
        .await
        .unwrap_or(None);
    if let Ok(mut slot) = found.0.lock() {
        *slot = update.clone();
    }
    Ok(update)
}

/// Opens the release the last check found in the default browser.
#[tauri::command]
pub fn open_update(found: tauri::State<'_, Found>) -> Result<(), String> {
    let update = found
        .0
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .ok_or("no update has been found")?;
    release::open(&update).map_err(|e| format!("opening the release page: {e}"))
}
