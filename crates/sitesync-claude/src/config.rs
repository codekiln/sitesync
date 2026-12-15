//! The adapter's settings, read only from the environment the adapters file
//! gives it, and the patterns for the values a tool result supplies.

use std::collections::BTreeMap;

/// The adapter's settings for one site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The artifact's title: used to create it and to find it without a record.
    pub title: String,
    /// The artifact's slug, when the user pins it.
    pub slug: Option<String>,
    /// The artifact's address, when the user pins it; the built-in tools
    /// name an artifact by it.
    pub url: Option<String>,
    /// The tab icon a first publish passes.
    pub icon: String,
}

impl Config {
    /// Read `SITESYNC_CLAUDE_TITLE` (default: the site's name),
    /// `SITESYNC_CLAUDE_SLUG` and `SITESYNC_CLAUDE_ICON` (default `page`).
    pub fn from_env(env: &BTreeMap<String, String>, site: &str) -> Result<Config, String> {
        let get = |k: &str| env.get(k).filter(|v| !v.is_empty());
        let title = get("SITESYNC_CLAUDE_TITLE").map_or(site, |v| v.as_str());
        if !valid_title(title) {
            return Err(
                "SITESYNC_CLAUDE_TITLE must be 1 to 200 characters with no control character"
                    .into(),
            );
        }
        let slug = match get("SITESYNC_CLAUDE_SLUG") {
            None => None,
            Some(s) if valid_slug(s) => Some(s.clone()),
            Some(_) => {
                return Err(
                    "SITESYNC_CLAUDE_SLUG is not an artifact slug (the UUID get_artifact names as slug)"
                        .into(),
                );
            }
        };
        let url = match get("SITESYNC_CLAUDE_URL") {
            None => None,
            Some(u) if valid_artifact_url(u) => Some(u.clone()),
            Some(_) => {
                return Err(
                    "SITESYNC_CLAUDE_URL is not an artifact address such as https://claude.ai/artifact/<id>"
                        .into(),
                );
            }
        };
        let icon = get("SITESYNC_CLAUDE_ICON").map_or("page", |v| v.as_str());
        if icon.is_empty() || icon.len() > 32 || !icon.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err("SITESYNC_CLAUDE_ICON must be 1 to 32 lowercase letters".into());
        }
        Ok(Config {
            title: title.to_string(),
            slug,
            url,
            icon: icon.to_string(),
        })
    }
}

/// 1 to 200 characters with no control or bidirectional formatting
/// character.
pub fn valid_title(s: &str) -> bool {
    let n = s.chars().count();
    (1..=200).contains(&n)
        && !s
            .chars()
            .any(|c| c.is_control() || sitesync_sdk::text::bidi_control(c))
}

/// An artifact slug: a UUID in lowercase, `8-4-4-4-12` hexadecimal digits.
pub fn valid_slug(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts.iter().zip([8, 4, 4, 4, 12]).all(|(p, n)| {
            p.len() == n
                && p.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// An artifact version, such as `1700000000-a1b2`: `[A-Za-z0-9._-]{1,100}`.
pub fn valid_version(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// An artifact's address: the protocol's address rules, on `claude.ai`.
pub fn valid_url(s: &str) -> bool {
    sitesync_sdk::protocol::valid_address(s) && s.starts_with("https://claude.ai/")
}

/// An artifact's address as the built-in tools name it:
/// `https://claude.ai/artifact/` and 1 to 64 letters and digits.
pub fn valid_artifact_url(s: &str) -> bool {
    s.strip_prefix("https://claude.ai/artifact/")
        .is_some_and(|id| {
            !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// A cursor from the connector: 1 to 4,000 printable ASCII characters
/// without a space.
pub fn valid_cursor(s: &str) -> bool {
    !s.is_empty() && s.len() <= 4000 && s.bytes().all(|b| b.is_ascii_graphic())
}

/// A reader's id, the id of the reader's document: `[A-Za-z0-9_]{1,64}`.
/// It has no `-`, so the first `-` of a row's id ends the reader's id.
pub fn valid_reader(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A row's id within a reader's document: `[A-Za-z0-9_-]{1,64}`.
pub fn valid_row_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A served path from `list_files`: parts that are not empty, `.` or `..`,
/// no `\`, no control character, at most 1,024 bytes.
pub fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 1024
        && !p.contains('\\')
        && !p
            .chars()
            .any(|c| c.is_control() || sitesync_sdk::text::bidi_control(c))
        && p.split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn the_title_defaults_to_the_site_name() {
        let c = Config::from_env(&env(&[]), "chat").unwrap();
        assert_eq!(c.title, "chat");
        assert_eq!(c.icon, "page");
        assert_eq!(c.slug, None);
    }

    #[test]
    fn a_title_with_a_control_character_is_refused() {
        assert!(
            Config::from_env(&env(&[("SITESYNC_CLAUDE_TITLE", "a\u{1b}[2J")]), "chat").is_err()
        );
        assert!(
            Config::from_env(&env(&[("SITESYNC_CLAUDE_TITLE", "a\u{202e}b")]), "chat").is_err()
        );
        assert!(
            Config::from_env(&env(&[("SITESYNC_CLAUDE_TITLE", &"x".repeat(201))]), "chat").is_err()
        );
    }

    #[test]
    fn a_slug_that_is_not_a_uuid_is_refused() {
        for s in [
            "FakeSlug00000000000000",
            "https://claude.ai/artifact/x",
            "7D3E9A10-5b2c-4f6e-8a1d-0c9b8e7f6a5c",
            "7d3e9a10-5b2c-4f6e-8a1d-0c9b8e7f6a5",
        ] {
            assert!(
                Config::from_env(&env(&[("SITESYNC_CLAUDE_SLUG", s)]), "chat").is_err(),
                "{s}"
            );
        }
        let ok = "7d3e9a10-5b2c-4f6e-8a1d-0c9b8e7f6a5c";
        let c = Config::from_env(&env(&[("SITESYNC_CLAUDE_SLUG", ok)]), "chat").unwrap();
        assert_eq!(c.slug.as_deref(), Some(ok));
    }

    #[test]
    fn an_address_that_is_not_an_artifact_is_refused() {
        for u in [
            "https://claude.ai/chat/x",
            "https://claude.ai/artifact/a/b",
            "https://claude.ai/artifact/",
            "http://claude.ai/artifact/fake000000000000000001",
        ] {
            assert!(
                Config::from_env(&env(&[("SITESYNC_CLAUDE_URL", u)]), "chat").is_err(),
                "{u}"
            );
        }
        let ok = "https://claude.ai/artifact/fake000000000000000001";
        let c = Config::from_env(&env(&[("SITESYNC_CLAUDE_URL", ok)]), "chat").unwrap();
        assert_eq!(c.url.as_deref(), Some(ok));
    }

    #[test]
    fn an_icon_shaped_like_an_argument_is_refused() {
        assert!(Config::from_env(&env(&[("SITESYNC_CLAUDE_ICON", "--x")]), "chat").is_err());
    }

    #[test]
    fn paths_that_escape_are_refused() {
        for p in ["", "/a", "a//b", "../a", "a/./b", "a\\b", "a\nb"] {
            assert!(!valid_path(p), "{p:?}");
        }
        assert!(valid_path("index.html"));
        assert!(valid_path("shared/site.css"));
    }

    #[test]
    fn only_claude_addresses_are_accepted() {
        assert!(valid_url(
            "https://claude.ai/artifact/FakeSlug00000000000000"
        ));
        assert!(!valid_url("https://example.test/artifact/x"));
        assert!(!valid_url("https://claude.ai/artifact/x?token=1"));
        assert!(!valid_url("https://claude.ai.example.test/x"));
    }
}
