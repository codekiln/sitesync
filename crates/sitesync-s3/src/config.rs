//! The program's settings, read from its environment and checked before any
//! connection.
//!
//! An error names the setting and never repeats its value, so a key that a
//! launcher put under the wrong name cannot reach an answer.

use std::collections::BTreeMap;

pub const ENDPOINT: &str = "SITESYNC_S3_ENDPOINT";
pub const REGION: &str = "SITESYNC_S3_REGION";
pub const BUCKET: &str = "SITESYNC_S3_BUCKET";
pub const PREFIX: &str = "SITESYNC_S3_PREFIX";
pub const ACCESS_KEY_ID: &str = "SITESYNC_S3_ACCESS_KEY_ID";
pub const SECRET_ACCESS_KEY: &str = "SITESYNC_S3_SECRET_ACCESS_KEY";

/// The longest key setting the program accepts.
const MAX_KEY: usize = 256;

/// Checked settings for one request.
pub struct Config {
    /// `https://host` or `https://host:port`, without a trailing slash.
    pub origin: String,
    pub region: String,
    pub bucket: String,
    /// Empty, or ends with `/`.
    pub prefix: String,
    pub key: Key,
}

/// The key pair. It has no `Debug` or `Display`, so no format string can
/// print it.
pub struct Key {
    id: String,
    secret: String,
}

impl Key {
    /// The `user` line of a curl configuration read from standard input.
    /// Both parts hold only printable ASCII; the quote and backslash are
    /// escaped as curl's configuration format asks.
    pub fn curl_config(&self) -> String {
        let mut line = String::from("user = \"");
        for c in self
            .id
            .chars()
            .chain(std::iter::once(':'))
            .chain(self.secret.chars())
        {
            if c == '"' || c == '\\' {
                line.push('\\');
            }
            line.push(c);
        }
        line.push_str("\"\n");
        line
    }

    /// Both parts, for a caller that must make sure neither appears in text.
    pub fn parts(&self) -> [&str; 2] {
        [&self.id, &self.secret]
    }
}

fn get<'a>(env: &'a BTreeMap<String, String>, name: &str) -> Result<&'a str, String> {
    match env.get(name).map(String::as_str) {
        None | Some("") => Err(format!("{name} is not set")),
        Some(v) => Ok(v),
    }
}

/// Reads and checks every setting. `site` gives the default prefix.
pub fn from_env(env: &BTreeMap<String, String>, site: &str) -> Result<Config, String> {
    let endpoint = get(env, ENDPOINT)?;
    let origin = origin(endpoint).ok_or_else(|| {
        format!("{ENDPOINT} is not an https address with only a host and an optional port")
    })?;
    let region = get(env, REGION)?;
    if !plain_word(region) {
        return Err(format!(
            "{REGION} may hold only letters, digits, '.', '-' and '_', and must start with a letter or digit"
        ));
    }
    let bucket = get(env, BUCKET)?;
    if !plain_word(bucket) {
        return Err(format!(
            "{BUCKET} may hold only letters, digits, '.', '-' and '_', and must start with a letter or digit"
        ));
    }
    let prefix = match env.get(PREFIX) {
        None => format!("{site}/"),
        Some(p) if valid_prefix(p) => p.clone(),
        Some(_) => {
            return Err(format!(
                "{PREFIX} must be folders of letters, digits, '.', '-' and '_', each ending in '/'"
            ));
        }
    };
    let id = get(env, ACCESS_KEY_ID)?;
    if id.len() > MAX_KEY || !id.bytes().all(|b| b.is_ascii_graphic() && b != b':') {
        return Err(format!(
            "{ACCESS_KEY_ID} must be printable ASCII without spaces or ':'"
        ));
    }
    let secret = get(env, SECRET_ACCESS_KEY)?;
    if secret.len() > MAX_KEY || !secret.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(format!(
            "{SECRET_ACCESS_KEY} must be printable ASCII without spaces"
        ));
    }
    Ok(Config {
        origin,
        region: region.to_string(),
        bucket: bucket.to_string(),
        prefix,
        key: Key {
            id: id.to_string(),
            secret: secret.to_string(),
        },
    })
}

/// A region or bucket: letters, digits, `.`, `-` and `_`, starting with a
/// letter or digit, at most 63 characters. A value shaped like an option
/// or a path fails.
pub fn plain_word(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
}

/// A prefix: one or more folders of letters, digits, `.`, `-` and `_`, each
/// followed by `/`. No folder is `.` or `..`, and the prefix does not start
/// with `/`.
pub fn valid_prefix(p: &str) -> bool {
    if p.is_empty() || p.len() > 512 || !p.ends_with('/') {
        return false;
    }
    p[..p.len() - 1].split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
    })
}

/// `https://host[:port][/]` to `https://host[:port]`, or `None` for any
/// other scheme, a user, a path, a query or a fragment. The host is
/// lowercase letters, digits, `.` and `-`.
pub fn origin(endpoint: &str) -> Option<String> {
    let rest = endpoint.strip_prefix("https://")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && host.as_bytes()[0].is_ascii_alphanumeric()
        && host
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'-')
        && !host.contains("..");
    let port_ok = match port {
        None => true,
        Some(p) => {
            !p.is_empty()
                && p.len() <= 5
                && p.bytes().all(|c| c.is_ascii_digit())
                && p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n))
        }
    };
    (host_ok && port_ok).then(|| format!("https://{rest}"))
}
