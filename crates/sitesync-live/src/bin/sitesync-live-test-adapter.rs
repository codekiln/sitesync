#![forbid(unsafe_code)]
//! A stand-in agent adapter for this crate's tests. Like the Claude and
//! ChatGPT adapters, it answers each request with a tool call first, and
//! answers from a host folder (`SITESYNC_TEST_HOST`) once the call's result
//! is saved, and adds a line to `starts` in that folder each time it starts.
//! It serves no host.

use sitesync_sdk::json::{self, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

pub const CLAUDE_SLUG: &str = "00000000-0000-4000-8000-0000000000c1";
pub const CHATGPT_ID: &str = "appgprj_fake0000000001";

fn get<'a>(o: &'a BTreeMap<String, Value>, k: &str) -> &'a str {
    match o.get(k) {
        Some(Value::Str(s)) => s,
        _ => "",
    }
}

fn needs(tool: &str, args: Value) -> String {
    // A Claude operation carries its arguments per tool set.
    let args = if sitesync_sdk::agent::claude_op(tool).is_some() {
        let mut a = BTreeMap::new();
        a.insert("connector".to_string(), args);
        Value::Obj(a)
    } else {
        args
    };
    let mut c = BTreeMap::new();
    c.insert("tool".to_string(), Value::Str(tool.into()));
    c.insert("args".to_string(), args);
    let mut o = BTreeMap::new();
    o.insert("ok".to_string(), Value::Bool(true));
    o.insert("needs".to_string(), Value::Arr(vec![Value::Obj(c)]));
    json::to_string(&Value::Obj(o))
}

fn answer(line: &str, host: &Path, env: &BTreeMap<String, String>) -> Vec<String> {
    let Ok(Value::Obj(o)) = json::parse(line.trim(), json::LIMITS) else {
        return vec![r#"{"ok":false,"error":"bad request"}"#.into()];
    };
    let op = get(&o, "op");
    let copy = get(&o, "copy").to_string();
    let collection = get(&o, "collection").to_string();
    if op == "describe" {
        return vec![r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true}"#.into()];
    }
    let rounds = match o.get("rounds") {
        Some(Value::Arr(r)) => r.clone(),
        _ => vec![],
    };
    let (read, write, pull) = if copy == "chatgpt" {
        ("list_sites", "package_site", "read_database_table_rows")
    } else {
        ("read_artifact", "publish_artifact", "list_rows")
    };
    let (address, host_id) = if copy == "chatgpt" {
        (
            "https://fake-site-00000001.example.chatgpt.site".to_string(),
            CHATGPT_ID.to_string(),
        )
    } else {
        (
            format!("https://claude.ai/artifact/{CLAUDE_SLUG}"),
            CLAUDE_SLUG.to_string(),
        )
    };
    let digest_file = host.join(format!("{copy}.digest"));
    let mut a = BTreeMap::new();
    a.insert("copy".to_string(), Value::Str(copy.clone()));
    match op {
        "status" if rounds.is_empty() => vec![needs(read, Value::Obj(a))],
        "status" => match std::fs::read_to_string(&digest_file) {
            Ok(d) => vec![format!(
                r#"{{"ok":true,"live":"{}","address":"{address}","host_id":"{host_id}"}}"#,
                d.trim()
            )],
            Err(_) => vec![r#"{"ok":true,"live":null}"#.into()],
        },
        "publish" if rounds.is_empty() => {
            a.insert("dir".to_string(), Value::Str(get(&o, "dir").into()));
            vec![needs(write, Value::Obj(a))]
        }
        "publish" => {
            let dir = Path::new(get(&o, "dir"));
            let d = sitesync_sdk::digest::digest_folder(dir)
                .map(|b| b.digest)
                .unwrap_or_default();
            if d != get(&o, "digest") {
                return vec![r#"{"ok":false,"error":"the staged build changed"}"#.into()];
            }
            let _ = std::fs::write(&digest_file, &d);
            if copy == "claude" {
                let _ = std::fs::write(
                    host.join("claude.title"),
                    env.get("SITESYNC_CLAUDE_TITLE")
                        .cloned()
                        .unwrap_or_default(),
                );
            }
            // A ChatGPT deployment applies the build's seed migration.
            if let Ok(rd) = std::fs::read_dir(dir.join("drizzle")) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if let Some(run) = n
                        .strip_prefix("0001_live_")
                        .and_then(|r| r.strip_suffix(".sql"))
                    {
                        let row = |id: &str, f: &str| {
                            format!(
                                r#"[{{"id":"{id}","at":"2026-12-14T15:04:00Z","author":{{"id":"live-test","name":null}},"fields":{{"run":"{run}",{f}}}}}]"#
                            )
                        };
                        let rows = format!(
                            r#"{{"notes":{},"marks":{}}}"#,
                            row(
                                &format!("n-{run}"),
                                r#""text":"A made-up note from the live test.""#
                            ),
                            row(&format!("m-{run}"), r#""mark":"checked""#)
                        );
                        let _ = std::fs::write(host.join("chatgpt.rows.json"), rows);
                    }
                }
            }
            vec![format!(
                r#"{{"ok":true,"address":"{address}","host_id":"{host_id}"}}"#
            )]
        }
        "pull" if rounds.is_empty() => {
            a.insert(
                "collection".to_string(),
                Value::Str(get(&o, "collection").into()),
            );
            vec![needs(pull, Value::Obj(a))]
        }
        "pull" => {
            let out = match &rounds[0] {
                Value::Obj(r) => match r.get("results") {
                    Some(Value::Arr(x)) => match x.first() {
                        Some(Value::Obj(x)) => get(x, "output").to_string(),
                        _ => String::new(),
                    },
                    _ => String::new(),
                },
                _ => String::new(),
            };
            let mut lines = Vec::new();
            // The agent saved the host's rows as `{collection: [row, …]}`.
            let rows = match json::parse(&out, json::LIMITS) {
                Ok(Value::Obj(mut rows)) => rows.remove(&collection),
                _ => None,
            };
            if let Some(Value::Arr(rows)) = rows {
                for r in rows {
                    let mut o = BTreeMap::new();
                    o.insert("row".to_string(), r);
                    lines.push(json::to_string(&Value::Obj(o)));
                }
            }
            lines.push(r#"{"ok":true,"cursor":null,"complete":true}"#.into());
            lines
        }
        _ => vec![r#"{"ok":false,"error":"unknown op"}"#.into()],
    }
}

fn main() {
    let mut input = Vec::new();
    let _ = std::io::stdin().take(1 << 20).read_to_end(&mut input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let host = env.get("SITESYNC_TEST_HOST").cloned().unwrap_or_default();
    // Each start adds a line to `starts`, so a test can tell none happened.
    if !host.is_empty()
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(Path::new(&host).join("starts"))
    {
        let _ = writeln!(f, "start");
    }
    let lines = answer(&String::from_utf8_lossy(&input), Path::new(&host), &env);
    let mut out = std::io::stdout().lock();
    for l in lines {
        let _ = writeln!(out, "{l}");
    }
}
