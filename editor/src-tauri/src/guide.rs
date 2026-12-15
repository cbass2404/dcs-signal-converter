//! The pages the help dialog opens: the profile language guide, on the
//! project's site, the Discord, and the forms for filing an issue.
//!
//! The window may not open URLs itself (see the capability file), so the
//! addresses are fixed here and the window can only ask for these pages.

/// Where the guide is published, beside the landing page.
const GUIDE: &str = "https://cbass2404.github.io/dcs-signal-converter/language.html";

/// The issue list rather than the new-issue forms, so what is already
/// tracked is seen before a duplicate is filed. New issue there leads on to
/// the forms.
const ISSUES: &str = "https://github.com/cbass2404/dcs-signal-converter/issues";

/// The Discord's invite. This one never expires.
const DISCORD: &str = "https://discord.gg/smc3rAzphE";

fn open(url: &str) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(url)
        .spawn()
        .map_err(|e| format!("opening {url}: {e}"))?;
    Ok(())
}

/// Opens the profile language guide in the default browser.
#[tauri::command]
pub fn open_guide() -> Result<(), String> {
    open(GUIDE)
}

/// Opens the Discord invite in the default browser.
#[tauri::command]
pub fn open_discord() -> Result<(), String> {
    open(DISCORD)
}

/// Opens the issue list in the default browser.
#[tauri::command]
pub fn open_issues() -> Result<(), String> {
    open(ISSUES)
}
