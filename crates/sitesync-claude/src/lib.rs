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
//! - [`page`]: the `<title>` of the build's `index.html`.
//! - [`rows`]: rows from one database document per reader.
//! - [`results`]: reading saved tool output.
//! - [`session`]: the agent rounds of one request, from the
//!   `sitesync-agent-step` crate the agent-step adapters share.

pub mod artifact;
pub mod config;
pub mod page;
pub mod results;
pub mod rows;
pub use sitesync_agent_step::session;

use artifact::{READERS, Source};
use config::{Config, valid_slug};
use session::{Flow, Session};
use sitesync_agent_step::request::{self, abilities_of, kind_of, name_of, opt_text};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::Uses;
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;

/// The largest request line the adapter reads.
pub const MAX_REQUEST: usize = request::MAX_REQUEST;

/// The tools the adapter may ask for, as the adapters file should list them.
pub const READ_TOOLS: [&str; 5] = [
    "list_artifacts",
    "get_artifact",
    "list_files",
    "read_declaration",
    "db_list",
];
pub const WRITE_TOOLS: [&str; 2] = ["publish_files", "declare_capabilities"];

/// The answer to `describe`.
pub fn describe() -> String {
    format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":true,"limits":{{"bytes":{}}},"abilities":["ai","presence","speech","dictation","upload","connectors"],"checks_from":true}}"#,
        artifact::MAX_TOTAL_BYTES
    )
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
    request::handle_bytes(input, |l, notes| answer(l, env, notes))
}

/// Answer one request line with the adapter's environment `env`. Returns
/// the answer's lines, the last one with an `ok` key, and notes for
/// standard error.
pub fn handle(line: &str, env: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    request::handle(line, |l, notes| answer(l, env, notes))
}

fn answer(
    line: &str,
    env: &BTreeMap<String, String>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let req = request::parse(line)?;
    let o = &req.obj;
    if req.op == "describe" {
        return Ok(vec![describe()]);
    }
    let uses = abilities_of(o)?;
    let site = name_of(o, "site")?;
    name_of(o, "copy")?;
    let cfg = Config::from_env(env, &site)?;
    let known = artifact::known_slug(record_slug(o)?.as_deref(), &cfg)?;
    let mut sess = Session::new(session::rounds_of(o.get("rounds"))?, results::max_result);
    let out = match req.op.as_str() {
        "status" => status(&mut sess, &cfg, known, &uses)?,
        "publish" => {
            let dir =
                opt_text(o, "dir")?.ok_or_else(|| Flow::Fail("the request has no dir".into()))?;
            let digest = opt_text(o, "digest")?
                .ok_or_else(|| Flow::Fail("the request has no digest".into()))?;
            let from = opt_text(o, "from")?;
            publish(&mut sess, &cfg, known, &uses, dir, digest, from, notes)?
        }
        _ => {
            let collection = name_of(o, "collection")?;
            kind_of(o)?;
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
    uses: &Uses,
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
        ("live", Value::Str(artifact::shown_digest(&shown, uses))),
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

#[allow(clippy::too_many_arguments)]
fn publish(
    sess: &mut Session,
    cfg: &Config,
    known: Option<(String, Source)>,
    uses: &Uses,
    dir: &str,
    digest: &str,
    from: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let st = artifact::stage(dir, digest)?;
    // Claude rewrites a page whose title is not the artifact's, which would
    // change the files after the publish; refuse before any call.
    if st.title != cfg.title {
        return Err(Flow::Fail(format!(
            "the build's index.html is titled {:?}, but the artifact's title is {:?} (SITESYNC_CLAUDE_TITLE, or else the site's name). Claude would rewrite the page's title to the artifact's, so the published files would not match the build. Make the two titles the same; nothing was published",
            st.title, cfg.title
        )));
    }
    let p = match known {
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
            // A new artifact: publish first, then declare on the version
            // the publish returned.
            let out = sess.ask(vec![artifact::create_call(cfg, &st)])?;
            let p = artifact::published(&out[0], None)?;
            let c = artifact::declare_call(&p.slug, &p.version, artifact::wanted_caps(None, uses));
            if let Err(e) = sess.ask_one_lenient(c)? {
                notes.push(format!(
                    "published, but declaring the capabilities failed: {e}. The next plan lists this copy again; declare the database as docs/adapters.md shows before readers write rows"
                ));
            }
            p
        }
        Some((slug, _)) => {
            // Check the artifact against the plan before any write. apply
            // asks for no status before a publish through this adapter
            // (`checks_from`), so this read is the only one, and an
            // artifact that already shows the build gets no write.
            let shown = artifact::inspect(sess, &slug, cfg)?;
            let now = artifact::shown_digest(&shown, uses);
            if now == digest {
                return Ok(vec![json::to_string(&obj([
                    ("ok", Value::Bool(true)),
                    ("address", Value::Str(shown.url)),
                    ("host_id", Value::Str(shown.slug)),
                ]))]);
            }
            if Some(now.as_str()) != from {
                return Err(Flow::Fail(format!(
                    "the copy changed after the plan (the plan saw {}, the artifact shows {now}); run plan again",
                    from.unwrap_or("no copy"),
                )));
            }
            // An existing artifact whose declaration changes: declare first,
            // then publish on the version the declare returned, so the
            // publish stays conditional on what was read.
            let mut base = shown.clone();
            if artifact::needs_declare(Some(&shown.capabilities), uses) {
                let c = artifact::declare_call(
                    &slug,
                    &shown.version,
                    artifact::wanted_caps(Some(&shown.capabilities), uses),
                );
                let out = sess.ask(vec![c])?;
                base.version = artifact::declared_version(&out[0])?;
            }
            let out = sess.ask(vec![artifact::republish_call(&base, &st)])?;
            artifact::published(&out[0], Some(&slug))?
        }
    };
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
        assert!(d.contains(r#""checks_from":true"#), "{d}");
        assert!(
            d.contains(
                r#""abilities":["ai","presence","speech","dictation","upload","connectors"]"#
            ),
            "{d}"
        );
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
