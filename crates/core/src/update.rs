//! Is there a newer FClient? Asks GitHub for the project's releases (no account and no FClient server involved).
//! A beta is offered newer betas and full versions; a full version only newer full versions. Nothing is downloaded
//! or installed: the app shows the version and opens its release page.

use semver::Version;
use serde::{Deserialize, Serialize};

const RELEASES: &str = "https://api.github.com/repos/SnepCnep/FClient/releases?per_page=30";
/// Release pages are built from the version, never taken from the answer, so the button only opens GitHub.
const RELEASE_PAGE: &str = "https://github.com/SnepCnep/FClient/releases/tag/v";
/// The release list with its notes; far more than 30 releases need.
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    pub url: String,
}

/// The newest release worth offering to `current` (None when it's up to date or its version can't be read).
pub fn pick(current: &str, releases: &[Release]) -> Option<Update> {
    let current = Version::parse(current).ok()?;
    let beta = !current.pre.is_empty();
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Version::parse(r.tag_name.strip_prefix('v')?).ok())
        .filter(|v| v.build.is_empty() && (beta || v.pre.is_empty()) && *v > current)
        .max()
        .map(|v| Update { url: format!("{RELEASE_PAGE}{v}"), version: v.to_string() })
}

/// Asks GitHub (None when it can't be reached, or the answer is too big or not what's expected).
pub async fn check(http: &reqwest::Client, current: &str) -> Option<Update> {
    let mut response = http.get(RELEASES).header("Accept", "application/vnd.github+json").send().await.ok()?.error_for_status().ok()?;
    if response.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let releases: Vec<Release> = serde_json::from_slice(&body).ok()?;
    pick(current, &releases)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn releases(tags: &[&str]) -> Vec<Release> {
        tags.iter().map(|t| Release { tag_name: t.to_string(), draft: false }).collect()
    }

    #[test]
    fn betas_get_betas_and_full_versions_get_full_versions() {
        let list = releases(&["v0.9.7", "v2.0.0-beta.1", "v2.0.0-beta.2", "v2.0.0-beta.10", "v1.0.0", "not-a-version"]);
        let pick = |current| pick(current, &list).map(|u| u.version);
        assert_eq!(pick("2.0.0-beta.1").as_deref(), Some("2.0.0-beta.10"), "numeric beta order, not text order");
        assert_eq!(pick("2.0.0-beta.10"), None);
        assert_eq!(pick("0.9.7").as_deref(), Some("1.0.0"), "a full version isn't offered betas");

        let with_full = releases(&["v2.0.0-beta.3", "v2.0.0", "v2.0.1-beta.1"]);
        assert_eq!(super::pick("2.0.0-beta.3", &with_full).unwrap().version, "2.0.1-beta.1");
        assert_eq!(super::pick("2.0.0", &with_full), None);
        assert_eq!(super::pick("not a version", &with_full), None);
    }

    #[test]
    fn drafts_and_odd_tags_are_skipped_and_the_link_is_built_here() {
        let mut list = releases(&["v2.0.0-beta.2", "v3.0.0+evil", "../../evil"]);
        list.push(Release { tag_name: "v9.0.0".into(), draft: true });
        let update = pick("2.0.0-beta.1", &list).unwrap();
        assert_eq!(update, Update { version: "2.0.0-beta.2".into(), url: "https://github.com/SnepCnep/FClient/releases/tag/v2.0.0-beta.2".into() });
    }
}
