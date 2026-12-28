#![forbid(unsafe_code)]
//! A scripted host adapter for sitesync's tests. It is not an adapter for
//! any host.
//!
//! It reads one request from standard input and answers from the script
//! file named by `SITESYNC_FAKE_SCRIPT`:
//!
//! ```json
//! {"rules": [{"when": {"op": "status"}, "round": 0, "if_state": "",
//!             "then_state": "published", "lines": ["{\"ok\":true,\"live\":null}"],
//!             "stderr": "text", "exit": 0, "hang": false, "long_line": 0}]}
//! ```
//!
//! The first rule whose `when` keys all equal the request's keys, whose
//! `round` equals the number of agent rounds in the request, and whose
//! `if_state` equals the text in `SITESYNC_FAKE_STATE` (empty when the file
//! is missing) answers. Its `lines` are written as they are, so a test can
//! send malformed output. Each request is appended to `SITESYNC_FAKE_LOG`
//! with the adapter's environment and working folder.
//!
//! When no rule answers and `SITESYNC_FAKE_HOST` names a folder, the adapter
//! acts as a host that keeps rows: `<folder>/<collection>.jsonl` holds one
//! row per line in the form a pull answer sends it. A `pull` answers every
//! row there, and for a list read one `list` line per author; a `restore`
//! appends the rows it carries, so a later pull reads them back. A missing
//! file is an empty host.
//!
//! In the same mode the folder also holds what each copy shows: a `publish`
//! writes `<folder>/live-<copy>.json` with the request's digest and appends
//! `<copy> <digest>` to `<folder>/published.log`, and a `status` answers that
//! digest, with the address `https://example.test/<copy>` and the host id
//! `<copy>-1`, or `live: null` when the copy was never published.

use sitesync_sdk::json::{self, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};

fn main() {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let request = json::parse(input.trim_end(), json::LIMITS).unwrap_or(Value::Null);
    if let Some(log) = env.get("SITESYNC_FAKE_LOG") {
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
        let cwd = std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        o.insert("cwd".to_string(), Value::Str(cwd));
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
    let script = env
        .get("SITESYNC_FAKE_SCRIPT")
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| json::parse_bytes(&b, json::LIMITS).ok())
        .unwrap_or(Value::Null);
    let state_path = env.get("SITESYNC_FAKE_STATE");
    let state = state_path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let Value::Obj(req) = &request else {
        println!(r#"{{"ok":false,"error":"the request is not an object"}}"#);
        return;
    };
    let rounds = match req.get("rounds") {
        Some(Value::Arr(a)) => a.len() as i64,
        _ => 0,
    };
    let rules = match &script {
        Value::Obj(o) => match o.get("rules") {
            Some(Value::Arr(r)) => r.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let rule = rules.iter().find_map(|r| {
        let Value::Obj(r) = r else { return None };
        if let Some(Value::Obj(when)) = r.get("when")
            && when.iter().any(|(k, v)| req.get(k) != Some(v))
        {
            return None;
        }
        if r.get("round").is_some_and(|n| *n != Value::Int(rounds)) {
            return None;
        }
        if let Some(Value::Str(s)) = r.get("if_state")
            && *s != state
        {
            return None;
        }
        Some(r.clone())
    });
    let Some(rule) = rule else {
        if let Some(host) = env.get("SITESYNC_FAKE_HOST") {
            serve_host(std::path::Path::new(host), req);
            return;
        }
        println!(r#"{{"ok":false,"error":"the fake adapter has no rule for this request"}}"#);
        return;
    };
    if let (Some(Value::Str(next)), Some(p)) = (rule.get("then_state"), state_path) {
        let _ = std::fs::write(p, next);
    }
    if let Some(Value::Str(e)) = rule.get("stderr") {
        let _ = std::io::stderr().write_all(e.as_bytes());
    }
    let mut out = std::io::stdout().lock();
    if let Some(Value::Arr(lines)) = rule.get("lines") {
        for l in lines {
            if let Value::Str(l) = l {
                let _ = out.write_all(l.as_bytes());
                let _ = out.write_all(b"\n");
            }
        }
    }
    if let Some(Value::Int(n)) = rule.get("long_line") {
        let _ = out.write_all(b"{\"ok\":true,\"pad\":\"");
        let chunk = vec![b'a'; 1 << 20];
        let mut left = *n as usize;
        while left > 0 {
            let k = left.min(chunk.len());
            if out.write_all(&chunk[..k]).is_err() {
                break;
            }
            left -= k;
        }
        let _ = out.write_all(b"\"}\n");
    }
    let _ = out.flush();
    drop(out);
    if rule.get("hang") == Some(&Value::Bool(true)) {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    if let Some(Value::Int(code)) = rule.get("exit") {
        std::process::exit(*code as i32);
    }
}

/// A string field of a request or row.
fn text(o: &BTreeMap<String, Value>, k: &str) -> Option<String> {
    match o.get(k) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// Serve `pull` and `restore` from the rows kept in `host`, and `publish`
/// and `status` from the digest each copy shows.
fn serve_host(host: &std::path::Path, req: &BTreeMap<String, Value>) {
    if let Some(op @ ("publish" | "status")) = text(req, "op").as_deref() {
        serve_copy(host, op, req);
        return;
    }
    let Some(collection) = text(req, "collection").filter(|c| {
        !c.is_empty()
            && c.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    }) else {
        println!(r#"{{"ok":false,"error":"the fake host needs a collection"}}"#);
        return;
    };
    let file = host.join(format!("{collection}.jsonl"));
    let held: Vec<Value> = std::fs::read_to_string(&file)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| json::parse(l, json::LIMITS).ok())
        .collect();
    match text(req, "op").as_deref() {
        Some("pull") => {
            let lists = req.get("lists") == Some(&Value::Bool(true));
            let mut authors: Vec<String> = Vec::new();
            for row in &held {
                let mut o = BTreeMap::new();
                o.insert("row".to_string(), row.clone());
                println!("{}", json::to_string(&Value::Obj(o)));
                if let Value::Obj(r) = row
                    && let Some(Value::Obj(a)) = r.get("author")
                    && let Some(id) = text(a, "id")
                    && !authors.contains(&id)
                {
                    authors.push(id);
                }
            }
            if lists {
                for a in &authors {
                    println!(
                        r#"{{"list":{{"author":{}}}}}"#,
                        json::to_string(&Value::Str(a.clone()))
                    );
                }
                println!(r#"{{"ok":true,"cursor":null,"complete":true,"lists":true}}"#);
            } else {
                println!(r#"{{"ok":true,"cursor":null,"complete":true}}"#);
            }
        }
        Some("restore") => {
            let rows = match req.get("rows") {
                Some(Value::Arr(r)) => r.clone(),
                _ => Vec::new(),
            };
            let mut body = String::new();
            for r in &held {
                body.push_str(&json::to_string(r));
                body.push('\n');
            }
            for r in &rows {
                let Value::Obj(r) = r else { continue };
                let mut out = BTreeMap::new();
                let mut author = BTreeMap::new();
                let mut fields = BTreeMap::new();
                for (k, v) in r {
                    match k.as_str() {
                        "id" | "host" => {}
                        "host_id" => {
                            out.insert("id".to_string(), v.clone());
                        }
                        "author_id" => {
                            author.insert("id".to_string(), v.clone());
                        }
                        "author_name" => {
                            author.insert("name".to_string(), v.clone());
                        }
                        "created_at" => {
                            out.insert("at".to_string(), v.clone());
                        }
                        _ => {
                            fields.insert(k.clone(), v.clone());
                        }
                    }
                }
                out.insert("author".to_string(), Value::Obj(author));
                out.insert("fields".to_string(), Value::Obj(fields));
                body.push_str(&json::to_string(&Value::Obj(out)));
                body.push('\n');
            }
            let _ = std::fs::create_dir_all(host);
            if std::fs::write(&file, body).is_err() {
                println!(r#"{{"ok":false,"error":"the fake host could not keep the rows"}}"#);
                return;
            }
            println!(r#"{{"ok":true,"restored":{}}}"#, rows.len());
        }
        _ => println!(r#"{{"ok":false,"error":"the fake host serves only pull and restore"}}"#),
    }
}

/// Serve `publish` and `status` for one copy from `<host>/live-<copy>.json`.
fn serve_copy(host: &std::path::Path, op: &str, req: &BTreeMap<String, Value>) {
    let Some(copy) = text(req, "copy").filter(|c| {
        !c.is_empty()
            && c.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    }) else {
        println!(r#"{{"ok":false,"error":"the fake host needs a copy"}}"#);
        return;
    };
    let live = host.join(format!("live-{copy}.json"));
    let address = format!("https://example.test/{copy}");
    let host_id = format!("{copy}-1");
    if op == "publish" {
        let Some(digest) = text(req, "digest") else {
            println!(r#"{{"ok":false,"error":"the fake host needs a digest"}}"#);
            return;
        };
        let _ = std::fs::create_dir_all(host);
        let logged = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(host.join("published.log"))
            .and_then(|mut f| f.write_all(format!("{copy} {digest}\n").as_bytes()));
        if logged.is_err() || std::fs::write(&live, &digest).is_err() {
            println!(r#"{{"ok":false,"error":"the fake host could not keep the copy"}}"#);
            return;
        }
        let mut o = BTreeMap::new();
        o.insert("ok".to_string(), Value::Bool(true));
        o.insert("address".to_string(), Value::Str(address));
        o.insert("host_id".to_string(), Value::Str(host_id));
        println!("{}", json::to_string(&Value::Obj(o)));
        return;
    }
    match std::fs::read_to_string(&live) {
        Ok(digest) => {
            let mut o = BTreeMap::new();
            o.insert("ok".to_string(), Value::Bool(true));
            o.insert("live".to_string(), Value::Str(digest));
            o.insert("address".to_string(), Value::Str(address));
            o.insert("host_id".to_string(), Value::Str(host_id));
            println!("{}", json::to_string(&Value::Obj(o)));
        }
        Err(_) => println!(r#"{{"ok":true,"live":null}}"#),
    }
}
