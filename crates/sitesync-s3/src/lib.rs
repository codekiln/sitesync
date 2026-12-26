#![forbid(unsafe_code)]
//! A sitesync store program for S3-compatible object storage.
//!
//! sitesync starts it once per request with one JSON line on standard
//! input; it answers with JSON lines on standard output, the last one with
//! an `ok` key, and exits 0. `docs/media-store.md` describes the requests
//! and the settings. Every object it reads or writes is
//! `<bucket>/<prefix><name>`, with `<name>` of the form `<sha256>.<ext>`.
//!
//! It reaches the store only through `curl`, which signs each request with
//! `--aws-sigv4`; see [`curl`]. Its settings come only from its environment
//! and are checked before any `curl` starts; see [`config`]. An error names
//! the request, the object and the HTTP or `curl` status, and repeats
//! nothing the store or `curl` wrote.

pub mod config;
pub mod curl;
pub mod s3;

use config::Config;
use curl::Transport;
use sitesync_sdk::files::is_sha256_hex;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::valid_name;
use sitesync_sdk::protocol::obj;
use std::collections::{BTreeMap, BTreeSet};

/// The most names one `stat`, `put` or `get` request may carry.
pub const MAX_NAMES: usize = 1000;

/// The longest `list` cursor accepted or answered.
pub const MAX_CURSOR: usize = 4096;

/// The extensions an object's name may end with: the image types and the
/// `file` field types.
pub const EXTENSIONS: [&str; 8] = ["png", "jpg", "gif", "webp", "pdf", "mp3", "mp4", "wav"];

/// Whether `name` has the form `<64 lowercase hex>.<ext>`, the only object
/// name the program serves.
pub fn is_object_name(name: &str) -> bool {
    match name.split_once('.') {
        Some((hash, ext)) => is_sha256_hex(hash) && EXTENSIONS.contains(&ext),
        None => false,
    }
}

/// The answer to `describe`.
pub fn describe() -> String {
    r#"{"ok":true,"versions":[1]}"#.to_string()
}

fn failed(e: &str) -> String {
    json::to_string(&obj([
        ("ok", Value::Bool(false)),
        ("error", Value::Str(e.to_string())),
    ]))
}

/// One object line of a `stat` or `list` answer.
pub fn object_line(name: &str) -> String {
    json::to_string(&obj([(
        "object",
        obj([("name", Value::Str(name.to_string()))]),
    )]))
}

/// A checked request.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Describe,
    Stat {
        site: String,
        names: Vec<String>,
    },
    List {
        site: String,
        cursor: Option<String>,
    },
    Put {
        site: String,
        dir: String,
        names: Vec<String>,
    },
    Get {
        site: String,
        dir: String,
        names: Vec<String>,
    },
}

impl Request {
    fn site(&self) -> Option<&str> {
        match self {
            Request::Describe => None,
            Request::Stat { site, .. }
            | Request::List { site, .. }
            | Request::Put { site, .. }
            | Request::Get { site, .. } => Some(site),
        }
    }
}

fn keys(o: &BTreeMap<String, Value>, allowed: &[&str]) -> Result<(), String> {
    match o.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!("the request has the unknown key {k:?}")),
        None => Ok(()),
    }
}

fn name_of(o: &BTreeMap<String, Value>, k: &str) -> Result<String, String> {
    match o.get(k) {
        Some(Value::Str(s)) if valid_name(s) => Ok(s.clone()),
        _ => Err(format!("the request's {k} is not a name")),
    }
}

fn names_of(o: &BTreeMap<String, Value>) -> Result<Vec<String>, String> {
    let Some(Value::Arr(items)) = o.get("names") else {
        return Err("the request's names is not a list".into());
    };
    if items.len() > MAX_NAMES {
        return Err(format!("the request carries more than {MAX_NAMES} names"));
    }
    let mut seen = BTreeSet::new();
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        let Value::Str(s) = item else {
            return Err("the request's names holds a value that is not text".into());
        };
        if !is_object_name(s) {
            return Err("the request's names holds a name not of the form <sha256>.<ext>".into());
        }
        if !seen.insert(s.as_str()) {
            return Err(format!("the request names {s} twice"));
        }
        names.push(s.clone());
    }
    Ok(names)
}

fn dir_of(o: &BTreeMap<String, Value>) -> Result<String, String> {
    match o.get("dir") {
        Some(Value::Str(s)) if s.starts_with('/') && !s.contains('\0') => Ok(s.clone()),
        _ => Err("the request's dir is not an absolute path".into()),
    }
}

/// Parses and checks one request line.
pub fn parse_request(line: &str) -> Result<Request, String> {
    let req = json::parse(line.trim_end(), json::LIMITS)
        .map_err(|e| format!("the request is not JSON: {e}"))?;
    let Value::Obj(o) = &req else {
        return Err("the request is not an object".into());
    };
    if o.get("v") != Some(&Value::Int(1)) {
        return Err("this store program speaks protocol version 1".into());
    }
    let op = match o.get("op") {
        Some(Value::Str(s)) => s.as_str(),
        _ => return Err("the request has no op".into()),
    };
    let common = ["v", "op", "site", "store"];
    match op {
        "describe" => {
            keys(o, &["v", "op"])?;
            Ok(Request::Describe)
        }
        "stat" => {
            keys(o, &[&common[..], &["names"]].concat())?;
            name_of(o, "store")?;
            Ok(Request::Stat {
                site: name_of(o, "site")?,
                names: names_of(o)?,
            })
        }
        "list" => {
            keys(o, &[&common[..], &["cursor"]].concat())?;
            name_of(o, "store")?;
            let cursor = match o.get("cursor") {
                None | Some(Value::Null) => None,
                Some(Value::Str(c)) if s3::valid_cursor(c) => Some(c.clone()),
                Some(_) => return Err("the request's cursor is not a cursor".into()),
            };
            Ok(Request::List {
                site: name_of(o, "site")?,
                cursor,
            })
        }
        "put" | "get" => {
            keys(o, &[&common[..], &["dir", "names"]].concat())?;
            name_of(o, "store")?;
            let site = name_of(o, "site")?;
            let dir = dir_of(o)?;
            let names = names_of(o)?;
            Ok(if op == "put" {
                Request::Put { site, dir, names }
            } else {
                Request::Get { site, dir, names }
            })
        }
        _ => Err("the request's op is not one this store program serves".into()),
    }
}

/// Answers one request line, with the program's environment `env` and the
/// transport `t`. Returns the answer's lines, the last one with an `ok`
/// key. Settings are read only after the request is checked, and `curl`
/// starts only after the settings are checked.
pub fn handle(line: &str, env: &BTreeMap<String, String>, t: &mut dyn Transport) -> Vec<String> {
    let req = match parse_request(line) {
        Ok(r) => r,
        Err(e) => return vec![failed(&e)],
    };
    let Some(site) = req.site() else {
        return vec![describe()];
    };
    let cfg = match config::from_env(env, site) {
        Ok(c) => c,
        Err(e) => return vec![failed(&e)],
    };
    match serve(&req, &cfg, t) {
        Ok(lines) => lines,
        Err(e) => vec![failed(&redact(&e, &cfg))],
    }
}

/// Removes either key part from `text`. Every error is built from the
/// program's own words, so this is a second guard, not the first.
fn redact(text: &str, cfg: &Config) -> String {
    let mut out = text.to_string();
    for part in cfg.key.parts() {
        if !part.is_empty() {
            out = out.replace(part, "[key]");
        }
    }
    out
}

fn serve(req: &Request, cfg: &Config, t: &mut dyn Transport) -> Result<Vec<String>, String> {
    let mut s = s3::Store { cfg, t };
    match req {
        Request::Describe => Ok(vec![describe()]),
        Request::Stat { names, .. } => s.stat(names),
        Request::List { cursor, .. } => s.list(cursor.as_deref()),
        Request::Put { dir, names, .. } => s.put(dir, names),
        Request::Get { dir, names, .. } => s.get(dir, names),
    }
}
