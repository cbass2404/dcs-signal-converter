//! The grip vibration choice: picking a custom haptic profile and saying
//! when one a profile names will not play. See docs/HAPTICS.md, "Profiles".

use std::path::Path;

use tauri_plugin_dialog::DialogExt;

/// Ask for a haptic profile file, usually one made or downloaded in
/// SimAppPro, and check it loads. Null if the dialog was cancelled.
#[tauri::command]
pub async fn haptics_pick(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Choose a haptic profile")
        .add_filter("Haptic profile", &["json"])
        .blocking_pick_file();
    let Some(path) = crate::share::chosen(picked)? else {
        return Ok(None);
    };
    if let Some(why) = problem(&path) {
        return Err(why);
    }
    Ok(Some(path.display().to_string()))
}

/// Why the file a profile names will not play, or null if it will. The
/// converter plays fixed wing in its place.
#[tauri::command]
pub fn haptics_problem(path: String) -> Option<String> {
    problem(Path::new(&path))
}

fn problem(path: &Path) -> Option<String> {
    if !path.is_file() {
        return Some(format!(
            "{} is not there, so fixed wing plays instead.",
            path.display()
        ));
    }
    let profile = match dsc_haptics::Profile::load(path) {
        Ok(p) => p,
        Err(e) => return Some(format!("{e}. Fixed wing plays instead.")),
    };
    let (player, _) = dsc_haptics::Player::new(&profile);
    if player.effects().next().is_none() {
        return Some(format!(
            "{} has no effect turned on that the converter can play.",
            path.display()
        ));
    }
    None
}
