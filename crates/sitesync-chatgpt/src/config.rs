//! The adapter's settings, read only from the environment the adapters file
//! gives it, and the patterns for the values a tool result supplies.

use std::collections::BTreeMap;

/// The adapter's settings for one site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The Site's project id, when the user names it.
    pub project_id: Option<String>,
    /// The Site's title, checked on every request.
    pub title: String,
    /// The D1 binding that holds the rows table.
    pub binding: String,
    /// The rows table.
    pub table: String,
}

impl Config {
    /// Read `SITESYNC_CHATGPT_PROJECT_ID`, `SITESYNC_CHATGPT_TITLE` (default:
    /// the site's name), `SITESYNC_CHATGPT_BINDING` (default `DB`) and
    /// `SITESYNC_CHATGPT_TABLE` (default `rows`).
    pub fn from_env(env: &BTreeMap<String, String>, site: &str) -> Result<Config, String> {
        let get = |k: &str| env.get(k).filter(|v| !v.is_empty());
        let project_id = match get("SITESYNC_CHATGPT_PROJECT_ID") {
            None => None,
            Some(p) if valid_project_id(p) => Some(p.clone()),
            Some(_) => {
                return Err(
                    "SITESYNC_CHATGPT_PROJECT_ID is not a project id ([A-Za-z0-9_]{1,100}, the id list_sites gives)"
                        .into(),
                );
            }
        };
        let title = get("SITESYNC_CHATGPT_TITLE").map_or(site, |v| v.as_str());
        if !valid_title(title) {
            return Err(
                "SITESYNC_CHATGPT_TITLE must be 1 to 200 characters with no control character"
                    .into(),
            );
        }
        let binding = get("SITESYNC_CHATGPT_BINDING").map_or("DB", |v| v.as_str());
        let table = get("SITESYNC_CHATGPT_TABLE").map_or("rows", |v| v.as_str());
        for (k, v) in [
            ("SITESYNC_CHATGPT_BINDING", binding),
            ("SITESYNC_CHATGPT_TABLE", table),
        ] {
            if !valid_ident(v) {
                return Err(format!("{k} must match [A-Za-z_][A-Za-z0-9_]{{0,63}}"));
            }
        }
        Ok(Config {
            project_id,
            title: title.to_string(),
            binding: binding.to_string(),
            table: table.to_string(),
        })
    }
}

/// A Site's project id: `[A-Za-z0-9_]{1,100}`. It is also the record's
/// `host_id`.
pub fn valid_project_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// An id the plugin gives a version or a deployment: `[A-Za-z0-9_~.-]{1,200}`.
pub fn valid_plugin_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'~' | b'.' | b'-'))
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

/// A D1 binding or table name.
pub fn valid_ident(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// A git commit: 40 lowercase hexadecimal digits.
pub fn valid_commit(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A Site's address: the protocol's address rules, on a host under
/// `chatgpt.site`, with nothing after the host but an optional `/`.
pub fn valid_url(s: &str) -> bool {
    if !sitesync_sdk::protocol::valid_address(s) {
        return false;
    }
    let rest = &s["https://".len()..];
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    (path.is_empty() || path == "/")
        && host.ends_with(".chatgpt.site")
        && host.len() > ".chatgpt.site".len()
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        && !host.contains("..")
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
    fn the_defaults() {
        let c = Config::from_env(&env(&[]), "chat").unwrap();
        assert_eq!(c.title, "chat");
        assert_eq!(c.binding, "DB");
        assert_eq!(c.table, "rows");
        assert_eq!(c.project_id, None);
    }

    #[test]
    fn a_table_name_shaped_like_sql_is_refused() {
        for t in ["rows; DROP TABLE rows", "1rows", "a-b", ""] {
            let r = Config::from_env(&env(&[("SITESYNC_CHATGPT_TABLE", t)]), "chat");
            assert_eq!(r.is_err(), !t.is_empty(), "{t:?}");
        }
    }

    #[test]
    fn a_project_id_shaped_like_a_path_is_refused() {
        for p in ["../x", "a b", "appgprj_x~appgver_y", &"a".repeat(101)] {
            assert!(
                Config::from_env(&env(&[("SITESYNC_CHATGPT_PROJECT_ID", p)]), "chat").is_err(),
                "{p}"
            );
        }
        let c = Config::from_env(
            &env(&[("SITESYNC_CHATGPT_PROJECT_ID", "appgprj_0123abcd")]),
            "chat",
        )
        .unwrap();
        assert_eq!(c.project_id.as_deref(), Some("appgprj_0123abcd"));
    }

    #[test]
    fn a_title_with_a_control_character_is_refused() {
        assert!(Config::from_env(&env(&[("SITESYNC_CHATGPT_TITLE", "a\u{1b}[2J")]), "c").is_err());
        assert!(Config::from_env(&env(&[("SITESYNC_CHATGPT_TITLE", "a\u{202e}b")]), "c").is_err());
    }

    #[test]
    fn only_chatgpt_site_addresses_are_accepted() {
        assert!(valid_url("https://reading-list.chatgpt.site"));
        assert!(valid_url("https://reading-list.example.chatgpt.site/"));
        for u in [
            "https://chatgpt.site",
            "https://evil.test/x.chatgpt.site",
            "https://a.chatgpt.site.evil.test",
            "https://a.chatgpt.site/path",
            "https://a.chatgpt.site?x=1",
            "http://a.chatgpt.site",
            "https://user@a.chatgpt.site",
        ] {
            assert!(!valid_url(u), "{u}");
        }
    }
}
