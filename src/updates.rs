use semver::Version;
use serde_json::Value;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/webprofusion/agent-usage/releases?per_page=100";
const RELEASES: &str = "https://github.com/webprofusion/agent-usage/releases";

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Checking,
    Current,
    NoReleases,
    Available(String),
    Failed,
}

impl Status {
    pub fn label(&self) -> String {
        match self {
            Self::Idle => "Check for updates".into(),
            Self::Checking => "Checking for updates…".into(),
            Self::Current => "Up to date · Check again".into(),
            Self::NoReleases => "No releases yet · Check again".into(),
            Self::Available(tag) => format!("Get {tag} on GitHub"),
            Self::Failed => "Update check failed · Retry".into(),
        }
    }

    pub fn release_url(&self) -> Option<String> {
        if let Self::Available(tag) = self {
            Some(format!("{RELEASES}/tag/{tag}"))
        } else {
            None
        }
    }
}

pub fn check() -> Status {
    fetch()
        .and_then(|data| compare(&data, VERSION))
        .unwrap_or(Status::Failed)
}

fn fetch() -> Option<Value> {
    // Use the OS trust store. No GitHub credentials or provider data are sent.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent(concat!("agent-usage/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_vec()
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn compare(data: &Value, current: &str) -> Option<Status> {
    let current = Version::parse(current).ok()?;
    let mut latest: Option<(Version, &str)> = None;
    for item in data.as_array()? {
        if item["draft"].as_bool()? || item["prerelease"].as_bool()? {
            continue;
        }
        let tag = item["tag_name"].as_str()?;
        let Ok(version) = Version::parse(tag.strip_prefix('v').unwrap_or(tag)) else {
            continue;
        };
        if version.pre.is_empty()
            && latest
                .as_ref()
                .is_none_or(|(v, _)| version.cmp_precedence(v).is_gt())
        {
            latest = Some((version, tag));
        }
    }
    Some(match latest {
        Some((v, tag)) if v.cmp_precedence(&current).is_gt() => Status::Available(tag.to_owned()),
        Some(_) => Status::Current,
        None => Status::NoReleases,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_highest_stable_version_and_only_links_to_our_repository() {
        let releases = json!([
            {"tag_name":"v2.0.0","draft":true,"prerelease":false},
            {"tag_name":"v3.0.0","draft":false,"prerelease":true},
            {"tag_name":"v4.0.0-rc.1","draft":false,"prerelease":false},
            {"tag_name":"v1.9.0","draft":false,"prerelease":false},
            {"tag_name":"v1.10.0","draft":false,"prerelease":false,"html_url":"https://example.com"},
            {"tag_name":"../../elsewhere","draft":false,"prerelease":false}
        ]);
        let status = compare(&releases, "1.9.1").unwrap();
        assert_eq!(
            status.release_url(),
            Some(format!("{RELEASES}/tag/v1.10.0"))
        );
        assert_eq!(compare(&releases, "1.10.0"), Some(Status::Current));
        assert_eq!(compare(&releases, "2.0.0"), Some(Status::Current));
    }

    #[test]
    fn empty_repository_differs_from_api_failure() {
        assert_eq!(compare(&json!([]), VERSION), Some(Status::NoReleases));
        assert_eq!(compare(&json!({"message":"rate limited"}), VERSION), None);
        assert_eq!(compare(&json!([{}]), VERSION), None);
    }

    #[test]
    #[ignore = "queries the public GitHub releases API"]
    fn github_api() {
        let result = check();
        println!("{result:?}");
        assert_ne!(result, Status::Failed);
    }
}
