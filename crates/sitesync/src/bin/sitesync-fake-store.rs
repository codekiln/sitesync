#![forbid(unsafe_code)]
//! A store program for sitesync's tests, driven by a script file. It keeps
//! objects as files in a folder and is not a store for any service.
//!
//! It reads one request from standard input and serves it from the folder
//! named by `SITESYNC_FAKE_STORE_DIR`. The optional script file named by
//! `SITESYNC_FAKE_STORE_SCRIPT` changes what it does:
//!
//! ```json
//! {"answer": {"stat": ["{\"ok\":true}"]},
//!  "fail": {"put": "the store is unreachable"},
//!  "lose": ["<name>"], "lose_all": false,
//!  "other_content": ["<name>"],
//!  "stop_after": {"put": 10},
//!  "plant": [{"name": "extra.png", "text": "x"}, {"name": "<name>", "link": "/etc/hosts"}],
//!  "page_size": 2, "exit": 0}
//! ```
//!
//! - `answer` writes the given lines for an op, as they are.
//! - `fail` answers `ok:false` with the text for an op.
//! - `lose` names objects a `put` reports as stored but does not keep;
//!   `lose_all` does so for every object.
//! - `other_content` names objects a `get` returns with other content of
//!   the same size.
//! - `stop_after` writes only that many bytes of the first file of a `put`
//!   or `get`, then exits 1, as a transfer cut off halfway does. A cut-off
//!   `put` leaves its bytes in a hidden `.<name>.part` file and no object,
//!   as an object store's upload does; a cut-off `get` leaves the partial
//!   file in the folder.
//! - `plant` puts entries in a `get` folder after the objects: a file with
//!   `text`, or a symbolic link to `link`.
//! - `page_size` is how many objects one `list` page holds (default 2).
//!
//! Each request is appended to `SITESYNC_FAKE_STORE_LOG`, with the
//! program's environment. It never removes an object, because no request
//! asks it to.

use sitesync_sdk::json::{self, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn say(line: &str) {
    println!("{line}");
}

fn fail(text: &str) {
    let mut o = BTreeMap::new();
    o.insert("ok".to_string(), Value::Bool(false));
    o.insert("error".to_string(), Value::Str(text.to_string()));
    say(&json::to_string(&Value::Obj(o)));
}

fn names(req: &BTreeMap<String, Value>) -> Vec<String> {
    match req.get("names") {
        Some(Value::Arr(a)) => a
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn object(name: &str) -> String {
    let mut x = BTreeMap::new();
    x.insert("name".to_string(), Value::Str(name.to_string()));
    let mut o = BTreeMap::new();
    o.insert("object".to_string(), Value::Obj(x));
    json::to_string(&Value::Obj(o))
}

fn strs(script: &BTreeMap<String, Value>, k: &str) -> Vec<String> {
    match script.get(k) {
        Some(Value::Arr(a)) => a
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Copy `from` to `to`, or only its first `stop` bytes and then exit 1.
fn copy(from: &Path, to: &Path, stop: Option<usize>) {
    let bytes = std::fs::read(from).unwrap_or_default();
    match stop {
        Some(n) => {
            let _ = std::fs::write(to, &bytes[..n.min(bytes.len())]);
            std::process::exit(1);
        }
        None => {
            let _ = std::fs::write(to, &bytes);
        }
    }
}

fn main() {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let request = json::parse(input.trim_end(), json::LIMITS).unwrap_or(Value::Null);
    if let Some(log) = env.get("SITESYNC_FAKE_STORE_LOG") {
        let mut o = BTreeMap::new();
        o.insert("request".to_string(), request.clone());
        o.insert(
            "env".to_string(),
            Value::Obj(
                env.iter()
                    .map(|(k, v)| (k.clone(), Value::Str(v.clone())))
                    .collect(),
            ),
        );
        let mut line = json::to_string(&Value::Obj(o));
        line.push('\n');
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
        {
            let _ = f.write_all(line.as_bytes());
        }
    }
    let script = match env
        .get("SITESYNC_FAKE_STORE_SCRIPT")
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| json::parse_bytes(&b, json::LIMITS).ok())
    {
        Some(Value::Obj(o)) => o,
        _ => BTreeMap::new(),
    };
    let Value::Obj(req) = &request else {
        fail("the request is not an object");
        return;
    };
    let op = match req.get("op") {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    };
    if let Some(Value::Int(code)) = script.get("exit") {
        std::process::exit(*code as i32);
    }
    if let Some(Value::Obj(answers)) = script.get("answer")
        && let Some(Value::Arr(lines)) = answers.get(&op)
    {
        for l in lines {
            if let Value::Str(l) = l {
                say(l);
            }
        }
        return;
    }
    if let Some(Value::Obj(fails)) = script.get("fail")
        && let Some(Value::Str(text)) = fails.get(&op)
    {
        fail(text);
        return;
    }
    if op == "describe" {
        say(r#"{"ok":true,"versions":[1]}"#);
        return;
    }
    let Some(store) = env.get("SITESYNC_FAKE_STORE_DIR").map(PathBuf::from) else {
        fail("SITESYNC_FAKE_STORE_DIR is not set");
        return;
    };
    let _ = std::fs::create_dir_all(&store);
    let stop = match script.get("stop_after") {
        Some(Value::Obj(o)) => match o.get(&op) {
            Some(Value::Int(n)) => Some(*n as usize),
            _ => None,
        },
        _ => None,
    };
    let dir = match req.get("dir") {
        Some(Value::Str(d)) => PathBuf::from(d),
        _ => PathBuf::new(),
    };
    match op.as_str() {
        "stat" => {
            for n in names(req) {
                if store.join(&n).is_file() {
                    say(&object(&n));
                }
            }
            say(r#"{"ok":true}"#);
        }
        "list" => {
            let mut all: Vec<String> = std::fs::read_dir(&store)
                .map(|d| {
                    d.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|n| !n.starts_with('.'))
                        .collect()
                })
                .unwrap_or_default();
            all.sort();
            let size = match script.get("page_size") {
                Some(Value::Int(n)) if *n > 0 => *n as usize,
                _ => 2,
            };
            let start: usize = match req.get("cursor") {
                Some(Value::Str(c)) => c.parse().unwrap_or(0),
                _ => 0,
            };
            for n in all.iter().skip(start).take(size) {
                say(&object(n));
            }
            if start + size < all.len() {
                say(&format!(r#"{{"ok":true,"cursor":"{}"}}"#, start + size));
            } else {
                say(r#"{"ok":true}"#);
            }
        }
        "put" => {
            let lose = strs(&script, "lose");
            let lose_all = script.get("lose_all") == Some(&Value::Bool(true));
            let list = names(req);
            for n in &list {
                if lose_all || lose.contains(n) {
                    continue;
                }
                match stop {
                    Some(_) => copy(&dir.join(n), &store.join(format!(".{n}.part")), stop),
                    None => copy(&dir.join(n), &store.join(n), None),
                }
            }
            say(&format!(r#"{{"ok":true,"stored":{}}}"#, list.len()));
        }
        "get" => {
            let other = strs(&script, "other_content");
            for n in names(req) {
                let from = store.join(&n);
                if !from.is_file() {
                    continue;
                }
                if other.contains(&n) {
                    let mut bytes = std::fs::read(&from).unwrap_or_default();
                    if let Some(b) = bytes.last_mut() {
                        *b ^= 0xff;
                    }
                    let _ = std::fs::write(dir.join(&n), bytes);
                    continue;
                }
                copy(&from, &dir.join(&n), stop);
            }
            if let Some(Value::Arr(plants)) = script.get("plant") {
                for p in plants {
                    let Value::Obj(p) = p else { continue };
                    let Some(Value::Str(n)) = p.get("name") else {
                        continue;
                    };
                    let to = dir.join(n);
                    let _ = std::fs::remove_file(&to);
                    match (p.get("text"), p.get("link")) {
                        (Some(Value::Str(t)), _) => {
                            let _ = std::fs::write(&to, t);
                        }
                        (_, Some(Value::Str(l))) => {
                            let _ = std::os::unix::fs::symlink(l, &to);
                        }
                        _ => {}
                    }
                }
            }
            say(r#"{"ok":true}"#);
        }
        _ => fail("the fake store has no such request"),
    }
}
