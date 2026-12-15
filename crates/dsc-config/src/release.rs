//! Whether a different release is out, asked of GitHub by the editor and the
//! converter alike, so both offer the same release by the same rules.
//!
//! Any failure (offline, a proxy in the way, GitHub down, the rate limit)
//! means nothing is offered: both programs work the same without a network,
//! and a check that cannot answer has nothing to say.
//!
//! Neither program opens an address it was handed. The release page is built
//! here from a tag that has been checked, and [`open`] is the only way to it,
//! so nothing in GitHub's answer can steer either one to any other address.

use std::time::Duration;

use serde::{Deserialize, Serialize};

const REPO: &str = "cbass2404/dcs-signal-converter";

/// The fields of GitHub's release listing this reads.
#[derive(Debug, Deserialize)]
pub struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    /// ISO 8601, so it orders as text. Absent on a draft.
    #[serde(default)]
    published_at: Option<String>,
}

/// A release other than the one running.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Update {
    /// `VERSION.md` as this build carries it.
    pub current: String,
    /// The newest release's tag, less its `v`.
    pub latest: String,
    #[serde(skip)]
    url: String,
}

/// The newest published release a user of `current` should be offered.
///
/// While `current` is a pre-release, pre-releases count, or an alpha user would
/// never hear of the next alpha. A stable user is offered only stable ones.
/// Only `v*` tags are releases of the program: the repository once held a
/// pinned DCS-BIOS nightly as a release of its own, and holds `preview-*`
/// builds, which testers are pointed at rather than offered.
///
/// A preview is newer than every release published before its commit, though
/// its version names the release still to come, so only a release published
/// after `since` is offered. That includes the release built from the same
/// commit: the same program, but a named release on the normal update track.
fn newest<'a>(current: &str, since: Option<&str>, releases: &'a [Release]) -> Option<&'a Release> {
    let stable = !current.contains('-');
    releases
        .iter()
        .filter(|r| !r.draft && r.tag_name.starts_with('v') && !(stable && r.prerelease))
        .filter(|r| match (&r.published_at, since) {
            (None, _) => false,
            (Some(at), Some(since)) => at.as_str() > since,
            (Some(_), None) => true,
        })
        .max_by(|a, b| a.published_at.cmp(&b.published_at))
}

/// A tag safe to put in a URL, a toast or a file: what `tools/release.cmd`
/// makes and no more.
fn plain_tag(tag: &str) -> bool {
    tag.len() <= 64
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// The release to point at, or none when the newest one is the one running.
/// `since` is a preview's commit time, and none for any other build.
pub fn check(current: &str, since: Option<&str>, releases: &[Release]) -> Option<Update> {
    let release = newest(current, since, releases)?;
    let latest = release.tag_name.strip_prefix('v')?;
    if latest == current || !plain_tag(&release.tag_name) {
        return None;
    }
    Some(Update {
        current: current.to_string(),
        latest: latest.to_string(),
        url: format!(
            "https://github.com/{REPO}/releases/tag/{}",
            release.tag_name
        ),
    })
}

/// GitHub's release listing. Blocking: the editor calls it off its async
/// threads and the converter from a thread of its own.
pub fn fetch() -> reqwest::Result<Vec<Release>> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        // GitHub refuses API calls without one.
        .user_agent(concat!("dcs-signal-converter/", env!("CARGO_PKG_VERSION")))
        .build()?
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases?per_page=30"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()?
        .error_for_status()?
        .json()
}

/// A release other than this one, or none. Never an error: see the module note.
pub fn find() -> Option<Update> {
    fetch().ok().and_then(|releases| {
        let since = crate::preview().map(|p| p.committed);
        check(crate::version(), since, &releases)
    })
}

/// Open the release's page in the default browser.
pub fn open(update: &Update) -> std::io::Result<()> {
    std::process::Command::new("explorer")
        .arg(&update.url)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool, published: Option<&str>) -> Release {
        Release {
            tag_name: tag.into(),
            draft: published.is_none(),
            prerelease,
            published_at: published.map(Into::into),
        }
    }

    #[test]
    fn the_running_release_is_no_update() {
        let list = [release(
            "v1.0.0-alpha.001",
            true,
            Some("2026-09-20T00:00:00Z"),
        )];
        assert_eq!(check("1.0.0-alpha.001", None, &list), None);
    }

    #[test]
    fn a_different_release_is_offered_with_its_page() {
        let list = [
            release("v1.0.0-alpha.001", true, Some("2026-09-20T00:00:00Z")),
            release("v1.0.0-alpha.002", true, Some("2026-10-01T00:00:00Z")),
        ];
        let update = check("1.0.0-alpha.001", None, &list).expect("an update");
        assert_eq!(update.latest, "1.0.0-alpha.002");
        assert_eq!(
            update.url,
            format!("https://github.com/{REPO}/releases/tag/v1.0.0-alpha.002")
        );
    }

    #[test]
    fn alpha_to_beta_is_offered_though_the_number_drops() {
        // The newest is chosen by date, not by comparing versions.
        let list = [
            release("v1.0.0-alpha.010", true, Some("2026-09-24T00:00:00Z")),
            release("v1.0.0-beta.001", true, Some("2026-10-01T00:00:00Z")),
        ];
        assert_eq!(
            check("1.0.0-alpha.010", None, &list).unwrap().latest,
            "1.0.0-beta.001"
        );
        assert_eq!(check("1.0.0-beta.001", None, &list), None);
    }

    #[test]
    fn drafts_and_the_dcs_bios_pin_are_not_releases() {
        let list = [
            release("v1.0.0-alpha.001", true, Some("2026-09-20T00:00:00Z")),
            release("v1.0.0-alpha.002", true, None),
            release(
                "dcs-bios-2026.10.01-nightly",
                true,
                Some("2026-10-02T00:00:00Z"),
            ),
        ];
        assert_eq!(check("1.0.0-alpha.001", None, &list), None);
    }

    #[test]
    fn a_stable_user_is_not_offered_a_pre_release() {
        let list = [
            release("v1.0.0", false, Some("2026-11-01T00:00:00Z")),
            release("v1.1.0-alpha.001", true, Some("2026-12-01T00:00:00Z")),
        ];
        assert_eq!(check("1.0.0", None, &list), None);
        assert_eq!(
            check("1.0.0-alpha.009", None, &list).unwrap().latest,
            "1.1.0-alpha.001"
        );
    }

    #[test]
    fn a_tag_that_would_bend_the_url_is_ignored() {
        let list = [release(
            "v2/../../evil",
            false,
            Some("2026-11-01T00:00:00Z"),
        )];
        assert_eq!(check("1.0.0", None, &list), None);
    }

    #[test]
    fn nothing_published_is_no_update() {
        assert_eq!(check("1.0.0-alpha.001", None, &[]), None);
    }

    #[test]
    fn previews_are_not_offered() {
        let list = [
            release("v1.0.0-beta.020", true, Some("2026-12-01T00:00:00Z")),
            release("preview-0a9fe68", true, Some("2026-12-16T00:00:00Z")),
        ];
        assert_eq!(check("1.0.0-beta.020", None, &list), None);
    }

    #[test]
    fn a_preview_is_not_offered_the_release_before_it() {
        let list = [release(
            "v1.0.0-beta.020",
            true,
            Some("2026-12-01T00:00:00Z"),
        )];
        let since = Some("2026-12-15T09:00:00Z");
        assert_eq!(check("1.0.0-beta.021-preview.0a9fe68", since, &list), None);
    }

    #[test]
    fn a_preview_is_offered_the_release_of_its_commit() {
        let list = [
            release("v1.0.0-beta.020", true, Some("2026-12-01T00:00:00Z")),
            release("v1.0.0-beta.021", true, Some("2026-12-24T00:00:00Z")),
        ];
        let since = Some("2026-12-15T09:00:00Z");
        assert_eq!(
            check("1.0.0-beta.021-preview.0a9fe68", since, &list)
                .unwrap()
                .latest,
            "1.0.0-beta.021"
        );
    }
}
