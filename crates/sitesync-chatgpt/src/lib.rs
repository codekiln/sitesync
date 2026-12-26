#![forbid(unsafe_code)]
//! A sitesync host adapter for ChatGPT Sites.
//!
//! A ChatGPT Site can be read and published only through the Sites plugin's
//! tools in a Codex session, so this adapter never talks to a host. It
//! answers every request but `describe` with the exact tool calls it needs;
//! the agent makes them and saves their raw output, and `sitesync resume`
//! sends the request again with the results in `rounds`. See
//! `docs/adapters.md`.
//!
//! - [`site`]: finding the Site, checking it is this copy, and the marker
//!   that says which build it serves.
//! - [`publish`]: packaging the staged build, setting the marker, saving
//!   and deploying.
//! - [`rows`]: rows from the Site's D1 rows table.
//! - [`results`]: reading saved tool output.

pub mod config;
pub mod publish;
pub mod results;
pub mod rows;
pub mod site;

use config::{Config, valid_project_id};
use sitesync_agent_step::request::{self, abilities_of, kind_of, name_of, opt_text, text};
use sitesync_agent_step::session::{self, Flow, Session, call};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;

/// The tools the adapter may ask for, as the adapters file should list them.
pub const READ_TOOLS: [&str; 5] = [
    "list_sites",
    "list_site_versions",
    "get_environment_variables",
    "get_deployment_status",
    "read_database_table_rows",
];
pub const WRITE_TOOLS: [&str; 5] = [
    "package_site",
    "update_environment_variables",
    "save_site_version",
    "deploy_site_version",
    "save_version_and_deploy_private",
];

/// The answer to `describe`.
pub fn describe() -> String {
    format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":true,"limits":{{"bytes":{}}},"abilities":["ai"],"checks_from":true,"row_schema":true}}"#,
        sitesync_sdk::digest::MAX_BYTES
    )
}

/// The project id in the request's record, if it has one.
fn record_project(o: &BTreeMap<String, Value>) -> Result<Option<String>, String> {
    match o.get("record") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Obj(r)) => match r.get("host_id") {
            Some(Value::Str(h)) if valid_project_id(h) => Ok(Some(h.clone())),
            _ => Err(
                "the record's host_id is not a Site's project id; was the record written by another adapter?"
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
    // The Site's own server code serves `ai` through a route that holds
    // the owner's key; no other ability has a ChatGPT backend yet.
    let uses = abilities_of(o)?;
    if let Some(other) = uses
        .abilities()
        .iter()
        .find(|a| **a != sitesync_sdk::manifest::Ability::Ai)
    {
        return Err(Flow::Fail(format!(
            "a ChatGPT Site copy serves only ai, but the request asks for {}; give this copy link or none for that feature",
            other.name()
        )));
    }
    let site_name = name_of(o, "site")?;
    name_of(o, "copy")?;
    let cfg = Config::from_env(env, &site_name)?;
    let project = site::project_of(record_project(o)?.as_deref(), &cfg)?;
    let mut sess = Session::new(session::rounds_of(o.get("rounds"))?, results::max_result);
    let out = match req.op.as_str() {
        "status" => {
            let shown = site::inspect(&mut sess, &project, &cfg)?;
            vec![json::to_string(&obj([
                ("ok", Value::Bool(true)),
                ("live", Value::Str(shown.digest)),
                ("address", Value::Str(shown.listed.url)),
                ("host_id", Value::Str(project.clone())),
            ]))]
        }
        "publish" => {
            let dir = text(o, "dir")?;
            let digest = text(o, "digest")?;
            let from = opt_text(o, "from")?;
            let st = publish::stage(dir, digest, &project)?;
            let shown = site::inspect(&mut sess, &project, &cfg)?;
            // apply asks for no status before a publish through this
            // adapter (`checks_from`), so this read is the check against
            // the plan, and a Site that already shows the build gets no
            // write.
            if shown.digest == digest {
                sess.done()?;
                return Ok(vec![json::to_string(&obj([
                    ("ok", Value::Bool(true)),
                    ("address", Value::Str(shown.listed.url)),
                    ("host_id", Value::Str(project.clone())),
                ]))]);
            }
            if from != Some(shown.digest.as_str()) {
                return Err(Flow::Fail(format!(
                    "the Site changed after the plan (the plan saw {}, the Site shows {}); run plan again",
                    from.unwrap_or("no copy"),
                    shown.digest
                )));
            }
            let dep = publish::run(
                &mut sess,
                &project,
                &shown.listed,
                shown.env_revision,
                &st,
                digest,
            )?;
            vec![json::to_string(&obj([
                ("ok", Value::Bool(true)),
                ("address", Value::Str(dep.url.unwrap_or(shown.listed.url))),
                ("host_id", Value::Str(project.clone())),
            ]))]
        }
        _ => {
            let collection = name_of(o, "collection")?;
            let kind = kind_of(o)?;
            let cursor = opt_text(o, "cursor")?;
            pull(&mut sess, &cfg, &project, &collection, &kind, cursor, notes)?
        }
    };
    sess.done()?;
    Ok(out)
}

fn pull(
    sess: &mut Session,
    cfg: &Config,
    project: &str,
    collection: &str,
    kind: &str,
    cursor: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let (whole, offset) = rows::cursor_of(cursor)?;
    // On the first page, check that the Site is this copy.
    if cursor.is_none() {
        site::check_owner(sess, project, cfg)?;
    }
    let c = call(
        "read_database_table_rows",
        [
            ("project_id", Value::Str(project.to_string())),
            ("binding_name", Value::Str(cfg.binding.clone())),
            ("table_name", Value::Str(cfg.table.clone())),
            ("limit", Value::Int(rows::PAGE_ROWS)),
            ("offset", Value::Int(offset)),
        ],
    );
    let out = sess.ask(vec![c])?;
    let o = results::structured("read_database_table_rows", &out[0])?;
    let page = rows::page(&o, project, &cfg.binding, &cfg.table, offset, collection)?;
    let mut whole = whole && page.skipped.is_empty();
    for s in &page.skipped {
        notes.push(format!("{collection}: skipped {s}"));
    }
    // A state collection is replaced from a complete read. Pages read at
    // different times can miss a row when another is deleted in between,
    // so only a table that fits one page gives a complete read.
    if kind == "state" && (offset > 0 || page.next.is_some()) && whole {
        whole = false;
        notes.push(format!(
            "{collection}: the rows table holds more than one page, so this state collection is left unchanged; see docs/adapters.md"
        ));
    }
    let mut lines: Vec<String> = page
        .rows
        .into_iter()
        .map(|r| json::to_string(&obj([("row", r)])))
        .collect();
    lines.push(match page.next {
        Some(n) if n > rows::MAX_OFFSET => {
            notes.push(format!(
                "{collection}: the rows table holds more rows than the Sites plugin reads ({}); the read is incomplete",
                rows::MAX_OFFSET
            ));
            rows::ok_line(None, false)
        }
        Some(n) => rows::ok_line(Some(rows::cursor(whole, n)), false),
        None => rows::ok_line(None, whole),
    });
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> BTreeMap<String, String> {
        BTreeMap::from([(
            "SITESYNC_CHATGPT_PROJECT_ID".to_string(),
            "appgprj_0001".to_string(),
        )])
    }

    fn one(line: &str) -> String {
        let (l, _) = handle(line, &env());
        assert_eq!(l.len(), 1);
        l[0].clone()
    }

    #[test]
    fn describe_says_agent_and_write() {
        let d = one(r#"{"v":1,"op":"describe"}"#);
        assert!(d.contains(r#""agent":true"#) && d.contains(r#""access":["write"]"#));
        assert!(d.contains(r#""abilities":["ai"]"#), "{d}");
        assert!(d.contains(r#""checks_from":true"#), "{d}");
    }

    #[test]
    fn a_publish_that_asks_for_uploads_asks_for_no_call() {
        let a = one(
            r#"{"v":1,"op":"publish","site":"chat","copy":"chatgpt","record":null,"dir":"/x","digest":"sha256:0","from":null,"abilities":{"upload":{}}}"#,
        );
        assert!(a.contains(r#""ok":false"#) && a.contains("upload"), "{a}");
        assert!(!a.contains("needs"), "{a}");
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"chatgpt","record":null,"abilities":{"ai":{}}}"#,
        );
        assert!(a.contains(r#""needs""#), "{a}");
    }

    #[test]
    fn status_asks_only_read_tools() {
        let a = one(r#"{"v":1,"op":"status","site":"chat","copy":"chatgpt","record":null}"#);
        assert!(a.contains(r#""needs""#), "{a}");
        for t in [
            "list_sites",
            "list_site_versions",
            "get_environment_variables",
        ] {
            assert!(a.contains(t), "{a}");
        }
        for t in WRITE_TOOLS {
            assert!(!a.contains(t), "{a}");
        }
    }

    #[test]
    fn a_request_without_a_configured_site_asks_for_nothing() {
        let (l, _) = handle(
            r#"{"v":1,"op":"status","site":"chat","copy":"chatgpt","record":null}"#,
            &BTreeMap::new(),
        );
        assert!(l[0].contains("SITESYNC_CHATGPT_PROJECT_ID"), "{}", l[0]);
        assert!(!l[0].contains("needs"));
    }

    #[test]
    fn a_record_from_another_adapter_or_site_is_refused() {
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"chatgpt","record":{"host_id":"owner:repo:gh-pages:chat"}}"#,
        );
        assert!(a.contains("not a Site's project id"), "{a}");
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"chatgpt","record":{"host_id":"appgprj_9999"}}"#,
        );
        assert!(a.contains("configured Site"), "{a}");
    }

    #[test]
    fn a_request_with_an_unknown_key_is_refused() {
        assert!(
            one(
                r#"{"v":1,"op":"status","site":"chat","copy":"chatgpt","record":null,"token":"x"}"#
            )
            .contains("unknown key")
        );
    }
}
