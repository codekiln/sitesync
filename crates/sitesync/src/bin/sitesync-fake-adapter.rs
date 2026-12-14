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
