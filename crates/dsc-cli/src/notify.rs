//! The Windows notification that offers a newer release once DCS has closed.
//!
//! Raised under the AppUserModelID the installer stamps on the Start Menu
//! shortcut (Tauri's template sets the bundle identifier), so Windows shows it
//! with the program's name and icon. Without that shortcut (an install made
//! with no shortcuts) Windows drops the notice, and the wait runs out as for
//! one that was ignored. That cannot be told apart beforehand: Windows gives
//! the same answer for an app it knows but that has never shown a notice.
//!
//! The buttons reach only a process that is still running, so the caller waits
//! here for an answer, and it must have released the panels and the
//! single-instance lock first. Anything but a button (closing the notice, a
//! notice that times out unread, Focus Assist holding it back) counts as Later,
//! once [`WAIT_FOR`] runs out.

use std::time::Duration;

/// How long the converter stays to hear an answer. Past it, Later.
pub const WAIT_FOR: Duration = Duration::from_secs(10 * 60);

/// The installer's Start Menu shortcut carries this as its AppUserModelID.
/// Keep it in step with `identifier` in `editor/src-tauri/tauri.conf.json`.
#[cfg_attr(not(windows), allow(dead_code))]
const APP_ID: &str = "com.xhworx.dcs-signal-converter";

/// What the user answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    View,
    Later,
    Skip,
}

impl Answer {
    /// The notice's button arguments, and the notice's own for a click on its
    /// body, which opens the release as View does.
    fn from_arguments(arguments: &str) -> Answer {
        match arguments {
            "view" => Answer::View,
            "skip" => Answer::Skip,
            _ => Answer::Later,
        }
    }
}

/// The notice's content. The version comes from a tag the release check has
/// already limited to letters, digits, dots and dashes, so it needs no escaping.
#[cfg_attr(not(windows), allow(dead_code))]
fn toast_xml(latest: &str, current: &str) -> String {
    format!(
        r#"<toast launch="view" duration="long">
  <visual>
    <binding template="ToastGeneric">
      <text>DCS Signal Converter {latest} is available</text>
      <text>You have {current}.</text>
    </binding>
  </visual>
  <actions>
    <action content="View release" arguments="view" activationType="foreground"/>
    <action content="Later" arguments="later" activationType="foreground"/>
    <action content="Skip this release" arguments="skip" activationType="foreground"/>
  </actions>
</toast>"#
    )
}

/// A notice ready to show, or why there is none.
#[cfg(windows)]
pub struct Notice {
    notifier: windows::UI::Notifications::ToastNotifier,
    xml: String,
}

#[cfg(windows)]
impl Notice {
    /// Prepare a notice, failing if Windows would not show it: notifications
    /// turned off for the app, for the PC or by policy.
    /// Asked before showing, so the reason can go in the log while the caller
    /// still has one.
    pub fn new(latest: &str, current: &str) -> Result<Notice, String> {
        use windows::core::HSTRING;
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};

        // Already initialised is as good; a thread in another apartment is the
        // one error, and the calls below still work from it.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
            .map_err(|e| format!("Windows would not raise notifications for {APP_ID}: {e}"))?;
        match notifier.Setting() {
            Ok(NotificationSetting::Enabled) => {}
            Ok(NotificationSetting::DisabledForApplication) => {
                return Err("notifications are turned off for DCS Signal Converter".into())
            }
            Ok(NotificationSetting::DisabledForUser) => {
                return Err("notifications are turned off in Windows".into())
            }
            Ok(_) => return Err("notifications are turned off by policy".into()),
            // Element not found: an app that has never shown a notice has no
            // settings entry yet, and the first notice makes one. Seen
            // 2026-12-09 with the shortcut registered. It also cannot tell a
            // missing shortcut apart, so show it either way; one Windows
            // drops is waited out like an ignored one.
            Err(_) => {}
        }
        Ok(Notice {
            notifier,
            xml: toast_xml(latest, current),
        })
    }

    /// Show it, and wait for an answer or for `wait` to pass.
    pub fn ask(self, wait: Duration) -> Answer {
        self.show_and_wait(wait).unwrap_or(Answer::Later)
    }

    fn show_and_wait(self, wait: Duration) -> windows::core::Result<Answer> {
        use std::sync::mpsc;
        use windows::core::{IInspectable, Interface, HSTRING};
        use windows::Data::Xml::Dom::XmlDocument;
        use windows::Foundation::{DateTime, IReference, PropertyValue, TypedEventHandler};
        use windows::UI::Notifications::{
            ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs,
            ToastFailedEventArgs, ToastNotification,
        };

        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(self.xml.as_str()))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;

        // Gone from the Action Center when the wait ends, so nothing is left
        // there to click with no converter to hear it.
        let expires = std::time::SystemTime::now() + wait;
        let since_1601 = expires
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            + Duration::from_secs(11_644_473_600);
        let ticks = (since_1601.as_nanos() / 100) as i64;
        let expiry: IReference<DateTime> = PropertyValue::CreateDateTime(DateTime {
            UniversalTime: ticks,
        })?
        .cast()?;
        toast.SetExpirationTime(&expiry)?;

        // The handlers run on Windows' threads, so the answer comes back
        // through a channel. `None` is a notice gone from the screen with no
        // answer, which may yet be clicked in the Action Center.
        let (tx, rx) = mpsc::channel::<Option<Answer>>();
        let activated = tx.clone();
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            move |_, args| {
                let answer = args
                    .as_ref()
                    .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
                    .and_then(|a| a.Arguments().ok())
                    .map_or(Answer::Later, |a| Answer::from_arguments(&a.to_string()));
                let _ = activated.send(Some(answer));
                Ok(())
            },
        ))?;
        let dismissed = tx.clone();
        toast.Dismissed(&TypedEventHandler::<
            ToastNotification,
            ToastDismissedEventArgs,
        >::new(move |_, args| {
            // Closed by the user is Later now. Timed out goes to the Action
            // Center and may still be answered there.
            let closed = args
                .as_ref()
                .and_then(|a| a.Reason().ok())
                .is_some_and(|r| r == ToastDismissalReason::UserCanceled);
            let _ = dismissed.send(closed.then_some(Answer::Later));
            Ok(())
        }))?;
        let failed = tx;
        toast.Failed(
            &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, _| {
                let _ = failed.send(Some(Answer::Later));
                Ok(())
            }),
        )?;

        self.notifier.Show(&toast)?;

        let deadline = std::time::Instant::now() + wait;
        let answer = loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left) {
                Ok(Some(answer)) => break answer,
                Ok(None) => continue,
                Err(_) => break Answer::Later,
            }
        };
        let _ = self.notifier.Hide(&toast);
        Ok(answer)
    }
}

#[cfg(not(windows))]
pub struct Notice;

#[cfg(not(windows))]
impl Notice {
    pub fn new(_latest: &str, _current: &str) -> Result<Notice, String> {
        Err("notifications are only raised on Windows".into())
    }

    pub fn ask(self, _wait: Duration) -> Answer {
        Answer::Later
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_view_and_skip_do_anything() {
        assert_eq!(Answer::from_arguments("view"), Answer::View);
        assert_eq!(Answer::from_arguments("skip"), Answer::Skip);
        assert_eq!(Answer::from_arguments("later"), Answer::Later);
        assert_eq!(Answer::from_arguments(""), Answer::Later);
        assert_eq!(Answer::from_arguments("something else"), Answer::Later);
    }

    /// Raises a real notice and prints the answer, for trying the buttons
    /// without flying. Needs the installed app's Start Menu shortcut.
    ///
    /// cargo test -p dsc-cli show_a_real_notice -- --ignored --nocapture
    #[test]
    #[ignore = "raises a Windows notification and waits for a click"]
    fn show_a_real_notice() {
        let notice = Notice::new("9.9.9", "1.0.0").expect("a notice Windows will show");
        println!("answered {:?}", notice.ask(Duration::from_secs(120)));
    }

    #[test]
    fn the_notice_names_both_versions_and_offers_three_buttons() {
        let xml = toast_xml("1.0.3", "1.0.2");
        assert!(xml.contains("DCS Signal Converter 1.0.3 is available"));
        assert!(xml.contains("You have 1.0.2."));
        for button in ["View release", "Later", "Skip this release"] {
            assert!(xml.contains(&format!(r#"content="{button}""#)), "{button}");
        }
    }
}
