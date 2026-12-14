#![forbid(unsafe_code)]
//! A sitesync host adapter for Claude artifacts.
//!
//! A Claude artifact can be read and published only through the
//! claude-artifacts connector's tools in an AI agent's session, so this
//! adapter never talks to a host. It answers every request but `describe`
//! with the exact tool calls it needs (`{"ok":true,"needs":[…]}`); the agent
//! makes them and saves their raw output, and `sitesync resume` sends the
//! request again with the results in `rounds`. The adapter reads them with
//! the core's strict JSON reader and answers. See `docs/adapters.md`.
//!
//! - [`artifact`]: finding the artifact, its build digest from `list_files`,
//!   and the conditional `publish_files` call.
//! - [`rows`]: rows from one database document per reader.
//! - [`results`]: reading saved tool output.
//! - [`session`]: the agent rounds of one request.

pub mod artifact;
pub mod config;
pub mod results;
pub mod rows;
pub mod session;

use artifact::{READERS, Source};
use config::{Config, valid_slug};
use session::{Flow, MAX_ERROR, Session, cut, needs};
use sitesync_sdk::json::{self, Limits, Value};
use sitesync_sdk::manifest::valid_name;
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;

/// The largest request line the adapter reads.
pub const MAX_REQUEST: usize = 64 << 20;

const REQUEST_LIMITS: Limits = Limits {
    max_bytes: MAX_REQUEST,
    max_depth: 32,
    max_values: 5_000_000,
};

/// The tools the adapter may ask for, as the adapters file should list them.
pub const READ_TOOLS: [&str; 5] = [
    "list_artifacts",
    "get_artifact",
    "list_files",
    "read_declaration",
    "db_list",
];
pub const WRITE_TOOLS: [&str; 2] = ["publish_files", "declare_capabilities"];

fn failed(e: &str) -> String {
    json::to_string(&obj([
        ("ok", Value::Bool(false)),
        ("error", Value::Str(cut(e, MAX_ERROR))),
    ]))
}

/// The answer to `describe`.
pub fn describe() -> String {
    format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":true,"limits":{{"bytes":{}}}}}"#,
        artifact::MAX_TOTAL_BYTES
    )
}

fn keys<'a>(
    o: &'a BTreeMap<String, Value>,
    allowed: &[&str],
) -> Result<&'a BTreeMap<String, Value>, String> {
    match o.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "the request has the unknown key {}",
            sitesync_sdk::text::printable(&cut(k, 80))
        )),
        None => Ok(o),
    }
}

fn name_of(o: &BTreeMap<String, Value>, k: &str) -> Result<String, String> {
    match o.get(k) {
        Some(Value::Str(s)) if valid_name(s) => Ok(s.clone()),
        _ => Err(format!("the request's {k} is not a name")),
    }
}

fn opt_text<'a>(o: &'a BTreeMap<String, Value>, k: &str) -> Result<Option<&'a str>, String> {
    match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s)),
        _ => Err(format!("the request's {k} is not text")),
    }
}

/// The slug in the request's record, if it has one.
fn record_slug(o: &BTreeMap<String, Value>) -> Result<Option<String>, String> {
    match o.get("record") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Obj(r)) => match r.get("host_id") {
            Some(Value::Str(h)) if valid_slug(h) => Ok(Some(h.clone())),
            _ => Err(
                "the record's host_id is not an artifact slug; was the record written by another adapter?"
                    .into(),
            ),
        },
        Some(_) => Err("the request's record is not an object".into()),
    }
}

/// Answer one request given as bytes.
pub fn handle_bytes(input: &[u8], env: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    if input.len() > MAX_REQUEST {
        return (
            vec![failed(&format!(
                "the request is over {MAX_REQUEST} bytes; ask for fewer or smaller results"
            ))],
            Vec::new(),
        );
    }
    match std::str::from_utf8(input) {
        Ok(t) => handle(t, env),
        Err(_) => (vec![failed("the request is not UTF-8")], Vec::new()),
    }
}

/// Answer one request line with the adapter's environment `env`. Returns
/// the answer's lines, the last one with an `ok` key, and notes for
/// standard error.
pub fn handle(line: &str, env: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    let mut notes = Vec::new();
    let lines = match answer(line, env, &mut notes) {
        Ok(l) => l,
        Err(Flow::Need(calls)) => vec![needs(&calls)],
        Err(Flow::Fail(e)) => vec![failed(&e)],
    };
    (lines, notes)
}

fn answer(
    line: &str,
    env: &BTreeMap<String, String>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let req = json::parse(line.trim_end(), REQUEST_LIMITS)
        .map_err(|e| format!("the request is not JSON: {e}"))?;
    let Value::Obj(o) = &req else {
        return Err(Flow::Fail("the request is not an object".into()));
    };
    if o.get("v") != Some(&Value::Int(1)) {
        return Err(Flow::Fail("this adapter speaks protocol version 1".into()));
    }
    let op = match o.get("op") {
        Some(Value::Str(s)) => s.as_str(),
        _ => return Err(Flow::Fail("the request has no op".into())),
    };
    if op == "describe" {
        keys(o, &["v", "op"])?;
        return Ok(vec![describe()]);
    }
    let common = ["v", "op", "site", "copy", "record", "rounds"];
    let o = match op {
        "status" => keys(o, &common)?,
        "publish" => keys(o, &[&common[..], &["dir", "digest", "from"]].concat())?,
        "pull" => keys(
            o,
            &[&common[..], &["collection", "kind", "cursor"]].concat(),
        )?,
        _ => return Err(Flow::Fail(format!("this adapter does not answer {op:?}"))),
    };
    let site = name_of(o, "site")?;
    name_of(o, "copy")?;
    let cfg = Config::from_env(env, &site)?;
    let known = artifact::known_slug(record_slug(o)?.as_deref(), &cfg)?;
    let mut sess = Session::new(session::rounds_of(o.get("rounds"))?);
    let out = match op {
        "status" => status(&mut sess, &cfg, known)?,
        "publish" => {
            let dir =
                opt_text(o, "dir")?.ok_or_else(|| Flow::Fail("the request has no dir".into()))?;
            let digest = opt_text(o, "digest")?
                .ok_or_else(|| Flow::Fail("the request has no digest".into()))?;
            let from = opt_text(o, "from")?;
            publish(&mut sess, &cfg, known, dir, digest, from, notes)?
        }
        _ => {
            let collection = name_of(o, "collection")?;
            match o.get("kind") {
                Some(Value::Str(k)) if k == "append" || k == "state" => {}
                _ => {
                    return Err(Flow::Fail(
                        "the request's kind is not append or state".into(),
                    ));
                }
            }
            let cursor = opt_text(o, "cursor")?;
            pull(&mut sess, &cfg, known, &collection, cursor, notes)?
        }
    };
    sess.done()?;
    Ok(out)
}

fn status(
    sess: &mut Session,
    cfg: &Config,
    known: Option<(String, Source)>,
) -> Result<Vec<String>, Flow> {
    let slug = match known {
        Some((s, _)) => s,
        None => {
            let found = artifact::lookup(sess, &cfg.title)?;
            match found.len() {
                0 => return Ok(vec![r#"{"ok":true,"live":null}"#.to_string()]),
                1 => found[0].clone(),
                _ => return Err(Flow::Fail(many(&cfg.title, &found))),
            }
        }
    };
    let shown = artifact::inspect(sess, &slug, cfg)?;
    Ok(vec![json::to_string(&obj([
        ("ok", Value::Bool(true)),
        ("live", Value::Str(shown.digest)),
        ("address", Value::Str(shown.url)),
        ("host_id", Value::Str(shown.slug)),
    ]))])
}

fn many(title: &str, found: &[String]) -> String {
    format!(
        "{} of your artifacts are titled {title:?} ({}); set SITESYNC_CLAUDE_SLUG to this copy's slug",
        found.len(),
        found.join(", ")
    )
}

fn publish(
    sess: &mut Session,
    cfg: &Config,
    known: Option<(String, Source)>,
    dir: &str,
    digest: &str,
    from: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let st = artifact::stage(dir, digest)?;
    let (p, caps) = match known {
        None => {
            let found = artifact::lookup(sess, &cfg.title)?;
            if !found.is_empty() {
                return Err(Flow::Fail(format!(
                    "an artifact of yours is titled {:?} ({}), but no record or SITESYNC_CLAUDE_SLUG names it, so sitesync will not replace it. If it is this copy, set SITESYNC_CLAUDE_SLUG to its slug",
                    cfg.title,
                    found.join(", ")
                )));
            }
            if from.is_some() {
                return Err(Flow::Fail(
                    "the plan saw a copy, and now no artifact has the title; run plan again".into(),
                ));
            }
            let out = sess.ask(vec![artifact::create_call(cfg, &st)])?;
            (artifact::published(&out[0], None)?, None)
        }
        Some((slug, _)) => {
            let shown = artifact::inspect(sess, &slug, cfg)?;
            if Some(shown.digest.as_str()) != from {
                return Err(Flow::Fail(format!(
                    "the copy changed after the plan (the plan saw {}, the artifact shows {}); run plan again",
                    from.unwrap_or("no copy"),
                    shown.digest
                )));
            }
            let out = sess.ask(vec![artifact::republish_call(&shown, &st)])?;
            let p = artifact::published(&out[0], Some(&slug))?;
            (p, Some(shown.capabilities))
        }
    };
    // Declare the reader layout's database when the page declares none: on
    // a new artifact, or one whose declaration was never made. A page that
    // declares a database keeps the owner's own rules.
    if caps.as_ref().is_none_or(|c| !c.contains_key("db")) {
        let c = artifact::declare_call(&p, caps.as_ref());
        if let Err(e) = sess.ask_one_lenient(c)? {
            notes.push(format!(
                "published, but declaring the database failed: {e}. Declare it as docs/adapters.md shows before readers write rows"
            ));
        }
    }
    Ok(vec![json::to_string(&obj([
        ("ok", Value::Bool(true)),
        ("address", Value::Str(p.url)),
        ("host_id", Value::Str(p.slug)),
    ]))])
}

fn pull(
    sess: &mut Session,
    cfg: &Config,
    known: Option<(String, Source)>,
    collection: &str,
    cursor: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let Some((slug, _)) = known else {
        return Err(Flow::Fail(
            "the copy has no record and SITESYNC_CLAUDE_SLUG is not set; publish the copy first"
                .into(),
        ));
    };
    let (whole, next) = rows::cursor_of(cursor)?;
    // On the first page, check that the artifact is this copy and that its
    // rules keep each reader to their own document, so a row's author can
    // be trusted.
    if cursor.is_none() {
        let shown = artifact::inspect_owner(sess, &slug, cfg)?;
        artifact::check_rules(&shown.capabilities)?;
    }
    let mut args = vec![
        ("slug", Value::Str(slug.clone())),
        ("collection", Value::Str(READERS.into())),
        ("limit", Value::Int(rows::PAGE_DOCS)),
    ];
    if let Some(n) = &next {
        args.push(("cursor", Value::Str(n.clone())));
    }
    let c = sitesync_sdk::protocol::Call {
        tool: "db_list".into(),
        args: Value::Obj(args.into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
    };
    let out = sess.ask(vec![c])?;
    let page = results::db_page(&out[0]).map_err(|e| format!("the db_list result: {e}"))?;
    if page.next.is_some() && page.next == next {
        return Err(Flow::Fail(
            "db_list returned the cursor it was given".into(),
        ));
    }
    let m = rows::map(&page, collection);
    let whole = whole && m.skipped.is_empty();
    for s in &m.skipped {
        notes.push(format!("{collection}: skipped {s}"));
    }
    let mut lines: Vec<String> = m
        .rows
        .into_iter()
        .map(|r| json::to_string(&obj([("row", r)])))
        .collect();
    lines.push(match page.next {
        None => json::to_string(&obj([
            ("ok", Value::Bool(true)),
            ("cursor", Value::Null),
            ("complete", Value::Bool(whole)),
        ])),
        Some(n) => json::to_string(&obj([
            ("ok", Value::Bool(true)),
            (
                "cursor",
                Value::Str(format!("{}{n}", if whole { '1' } else { '0' })),
            ),
        ])),
    });
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> String {
        let (l, _) = handle(line, &BTreeMap::new());
        assert_eq!(l.len(), 1);
        l[0].clone()
    }

    #[test]
    fn describe_says_agent_and_write() {
        let d = one(r#"{"v":1,"op":"describe"}"#);
        assert_eq!(d, describe());
        assert!(d.contains(r#""agent":true"#) && d.contains(r#""access":["write"]"#));
    }

    #[test]
    fn a_request_with_an_unknown_key_is_refused() {
        assert!(one(r#"{"v":1,"op":"describe","x":1}"#).contains("unknown key"));
        assert!(
            one(r#"{"v":1,"op":"status","site":"chat","copy":"claude","record":null,"token":"x"}"#)
                .contains("unknown key")
        );
    }

    #[test]
    fn a_site_shaped_like_a_path_is_refused() {
        let a = one(r#"{"v":1,"op":"status","site":"../x","copy":"claude","record":null}"#);
        assert!(a.contains(r#""ok":false"#) && a.contains("site"), "{a}");
    }

    #[test]
    fn status_without_a_record_asks_to_find_the_artifact_by_title() {
        let a = one(r#"{"v":1,"op":"status","site":"chat","copy":"claude","record":null}"#);
        assert_eq!(
            a,
            r#"{"needs":[{"args":{"limit":50,"query":"chat"},"tool":"list_artifacts"}],"ok":true}"#
        );
    }

    #[test]
    fn a_record_from_another_adapter_is_refused() {
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"claude","record":{"host_id":"owner:repo:gh-pages:chat"}}"#,
        );
        assert!(a.contains("not an artifact slug"), "{a}");
    }

    #[test]
    fn a_pull_without_a_record_asks_for_nothing() {
        let a = one(
            r#"{"v":1,"op":"pull","site":"chat","copy":"claude","record":null,"collection":"messages","kind":"append","cursor":null}"#,
        );
        assert!(a.contains("publish the copy first"), "{a}");
    }

    #[test]
    fn an_oversized_request_is_refused() {
        let (l, _) = handle_bytes(&vec![b' '; MAX_REQUEST + 1], &BTreeMap::new());
        assert!(l[0].contains("over"));
    }
}
