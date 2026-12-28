#![forbid(unsafe_code)]
//! A sitesync host adapter for Claude artifacts.
//!
//! A Claude artifact can be read and published only through Claude Code's
//! artifact tools in an AI agent's session, so this adapter never talks to
//! a host. It answers every request but `describe` with the operations it
//! needs (`{"ok":true,"needs":[…]}`), each with arguments for the built-in
//! `Artifact` and `ArtifactData` tools and for the claude-artifacts
//! connector; the agent makes them with the set its session has and saves
//! their raw output, and `sitesync resume` sends the request again with the
//! results in `rounds`. See `docs/adapters.md`.
//!
//! - [`assets`]: reading the uploads rows point to.
//! - [`artifact`]: finding the artifact, its build digest, and the publish
//!   calls in each tool set.
//! - [`builtin`]: reading the built-in tools' text results.
//! - [`host`]: the form in which the built-in publish stores a build.
//! - [`page`]: the `<title>` of the build's `index.html`.
//! - [`restore`]: putting a copy's rows back into the database.
//! - [`rows`]: rows from one database document per reader.
//! - [`results`]: reading the connector's JSON results.
//! - [`session`]: the agent rounds of one request, from the
//!   `sitesync-agent-step` crate the agent-step adapters share.

pub mod artifact;
pub mod assets;
pub mod builtin;
pub mod config;
pub mod host;
pub mod page;
pub mod restore;
pub mod results;
pub mod rows;
pub use sitesync_agent_step::session;

use artifact::{READERS, Set, Target};
use config::{Config, valid_slug};
use session::{Flow, Session};
use sitesync_agent_step::request::{self, abilities_of, kind_of, name_of, opt_text};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::Uses;
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;

/// The largest request line the adapter reads.
pub const MAX_REQUEST: usize = request::MAX_REQUEST;

/// The operations the adapter may ask for, as the adapters file should list
/// them. `sitesync_sdk::agent::CLAUDE_OPS` maps each to its tools.
pub const READ_TOOLS: [&str; 8] = [
    "find_artifact",
    "read_artifact",
    "list_artifact_files",
    "read_artifact_files",
    "read_artifact_declaration",
    "list_rows",
    "list_assets",
    "read_asset",
];
pub const WRITE_TOOLS: [&str; 2] = ["publish_artifact", "declare_artifact_capabilities"];
pub const RESTORE_TOOLS: [&str; 1] = ["write_rows"];

/// The answer to `describe`.
pub fn describe() -> String {
    let types: Vec<String> = artifact::SERVED_TYPES
        .iter()
        .map(|t| format!("\"{t}\""))
        .collect();
    format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":true,"limits":{{"files":{},"bytes":{},"file_bytes":{},"types":[{}]}},"paths":"exact","abilities":["ai","presence","speech","dictation","upload","connectors"],"checks_from":true,"status_build":true,"files":true,"restore":true,"row_schema":true}}"#,
        artifact::MAX_FILES,
        artifact::MAX_TOTAL_BYTES,
        artifact::MAX_FILE_BYTES,
        types.join(",")
    )
}

/// The slug and address in the request's record, if it has one.
fn record_of(o: &BTreeMap<String, Value>) -> Result<Option<(String, String)>, String> {
    match o.get("record") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Obj(r)) => match (r.get("host_id"), r.get("address")) {
            (Some(Value::Str(h)), Some(Value::Str(a))) if valid_slug(h) => {
                Ok(Some((h.clone(), a.clone())))
            }
            _ => Err(
                "the record's host_id is not an artifact slug; was the record written by another adapter?"
                    .into(),
            ),
        },
        Some(_) => Err("the request's record is not an object".into()),
    }
}

/// Refuse `what` when the request carries no record. A restore and the list
/// read before it act on the artifact the copy's record names, and never on
/// one that SITESYNC_CLAUDE_SLUG, SITESYNC_CLAUDE_URL or a title lookup finds.
fn require_record(rec: &Option<(String, String)>, what: &str) -> Result<(), Flow> {
    match rec {
        Some(_) => Ok(()),
        None => Err(Flow::Fail(format!(
            "{what} acts only on the artifact the copy's record names, and the request has no record; publish the copy first"
        ))),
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
    let req = request::parse_with(
        line,
        request::Accepts {
            status_build: true,
            lists: true,
            restore: true,
            files: true,
        },
    )?;
    let o = &req.obj;
    if req.op == "describe" {
        return Ok(vec![describe()]);
    }
    let uses = abilities_of(o)?;
    let site = name_of(o, "site")?;
    name_of(o, "copy")?;
    let cfg = Config::from_env(env, &site)?;
    let rec = record_of(o)?;
    let known = artifact::known(rec.as_ref().map(|(h, a)| (h.as_str(), a.as_str())), &cfg)?;
    let mut sess = Session::new(session::rounds_of(o.get("rounds"))?, results::max_result);
    let out = match req.op.as_str() {
        "status" => {
            let build = match (opt_text(o, "dir")?, opt_text(o, "digest")?) {
                (Some(dir), Some(digest)) => Some(host::read_build(dir, digest)?),
                (None, None) => None,
                _ => {
                    return Err(Flow::Fail(
                        "the status request holds only one of dir and digest".into(),
                    ));
                }
            };
            status(&mut sess, &cfg, known, rec.is_some(), &uses, build.as_ref())?
        }
        "publish" => {
            let dir =
                opt_text(o, "dir")?.ok_or_else(|| Flow::Fail("the request has no dir".into()))?;
            let digest = opt_text(o, "digest")?
                .ok_or_else(|| Flow::Fail("the request has no digest".into()))?;
            let from = opt_text(o, "from")?;
            publish(&mut sess, &cfg, known, &uses, dir, digest, from, notes)?
        }
        "restore" => {
            require_record(&rec, "a restore")?;
            let collection = name_of(o, "collection")?;
            let key = request::text(o, "key")?;
            let Some(Value::Arr(rows)) = o.get("rows") else {
                return Err(Flow::Fail("the restore's rows are not a list".into()));
            };
            let copy = name_of(o, "copy")?;
            let schema = match o.get("schema") {
                None => None,
                Some(Value::Int(n)) if *n > 0 => Some(*n),
                Some(_) => {
                    return Err(Flow::Fail(
                        "the restore's schema is not a positive integer".into(),
                    ));
                }
            };
            restore::restore(
                &mut sess,
                &cfg,
                known,
                &copy,
                &collection,
                key,
                rows,
                schema,
            )?
        }
        _ => {
            let collection = name_of(o, "collection")?;
            kind_of(o)?;
            let cursor = opt_text(o, "cursor")?;
            let lists = match o.get(request::LISTS) {
                None => false,
                Some(Value::Bool(true)) => true,
                Some(_) => return Err(Flow::Fail("the request's lists is not true".into())),
            };
            if lists {
                require_record(&rec, "a list read")?;
            }
            // A list read reports each image value as the host stores it
            // and reads no asset.
            let wanted = assets::wanted_of(o)?.filter(|_| !lists);
            pull(
                &mut sess,
                &cfg,
                known,
                &collection,
                cursor,
                lists,
                wanted.as_ref(),
                notes,
            )?
        }
    };
    sess.done()?;
    Ok(out)
}

fn status(
    sess: &mut Session,
    cfg: &Config,
    known: Option<Target>,
    recorded: bool,
    uses: &Uses,
    build: Option<&host::Build>,
) -> Result<Vec<String>, Flow> {
    let t = match known {
        Some(t) => t,
        None => {
            let found = artifact::lookup(sess, &cfg.title)?;
            match found.matches.len() {
                0 => return Ok(vec![r#"{"ok":true,"live":null}"#.to_string()]),
                1 => found.matches[0].clone(),
                _ => return Err(Flow::Fail(many(&cfg.title, &found.matches))),
            }
        }
    };
    // With a record, a listing that shows the build answers alone, so a
    // plan with nothing to publish never reads the page.
    // Otherwise the full read reuses that listing.
    let light = match build {
        Some(b) if recorded => artifact::listing_shows_build(sess, &t, cfg, b)?,
        _ => artifact::Light::Skipped,
    };
    let shown = match light {
        artifact::Light::Shown(s) => s,
        artifact::Light::Listed(set, listing) => {
            artifact::inspect_after(sess, &t, cfg, true, set, listing)?
        }
        artifact::Light::Skipped => artifact::inspect(sess, &t, cfg, true)?,
    };
    Ok(vec![json::to_string(&obj([
        ("ok", Value::Bool(true)),
        (
            "live",
            Value::Str(artifact::shown_digest(&shown, uses, build)),
        ),
        ("address", Value::Str(shown.url)),
        ("host_id", Value::Str(shown.slug)),
    ]))])
}

fn many(title: &str, found: &[Target]) -> String {
    let names: Vec<String> = found.iter().map(Target::name).collect();
    format!(
        "{} of your artifacts are titled {title:?} ({}); set SITESYNC_CLAUDE_SLUG or SITESYNC_CLAUDE_URL to this copy's artifact",
        found.len(),
        names.join(", ")
    )
}

fn answer_at(url: String, slug: String) -> Vec<String> {
    vec![json::to_string(&obj([
        ("ok", Value::Bool(true)),
        ("address", Value::Str(url)),
        ("host_id", Value::Str(slug)),
    ]))]
}

#[allow(clippy::too_many_arguments)]
fn publish(
    sess: &mut Session,
    cfg: &Config,
    known: Option<Target>,
    uses: &Uses,
    dir: &str,
    digest: &str,
    from: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let st = artifact::stage(dir, digest)?;
    let build = host::read_build(dir, digest)?;
    // Claude rewrites a page whose title is not the artifact's, which would
    // change the files after the publish; refuse before any call.
    if st.title != cfg.title {
        return Err(Flow::Fail(format!(
            "the build's index.html is titled {:?}, but the artifact's title is {:?} (SITESYNC_CLAUDE_TITLE, or else the site's name). Claude would rewrite the page's title to the artifact's, so the published files would not match the build. Make the two titles the same; nothing was published",
            st.title, cfg.title
        )));
    }
    let Some(t) = known else {
        return create(sess, cfg, uses, &st, &build, from, notes);
    };
    // Check the artifact against the plan before any write. apply asks for
    // no status before a publish through this adapter (`checks_from`), so
    // this read is the only one, and an artifact that already shows the
    // build gets no write.
    let shown = artifact::inspect(sess, &t, cfg, true)?;
    let now = artifact::shown_digest(&shown, uses, Some(&build));
    if now == digest {
        return Ok(answer_at(shown.url, shown.slug));
    }
    if Some(now.as_str()) != from {
        return Err(Flow::Fail(format!(
            "the copy changed after the plan (the plan saw {}, the artifact shows {now}); run plan again",
            from.unwrap_or("no copy"),
        )));
    }
    let caps = artifact::wanted_caps(Some(&shown.capabilities), uses);
    match shown.set {
        Set::Connector => {
            artifact::fits_one_call(&st)?;
            // An existing artifact whose declaration changes: declare
            // first, then publish on the version the declare returned, so
            // the publish stays conditional on what was read.
            let mut base = shown.clone();
            if artifact::needs_declare(Some(&shown.capabilities), uses) {
                let c = artifact::declare_call(&shown.slug, &shown.version, caps);
                let out = sess.ask(vec![c])?;
                base.version = artifact::declared_version(&out[0])?;
            }
            let out = sess.ask(vec![artifact::republish_call(&base, &st)])?;
            let p = artifact::published(&out[0], Some(&shown.slug))?;
            Ok(answer_at(p.url, p.slug))
        }
        Set::Builtin => {
            // One write per batch, each declaring too, then a read that
            // decides: the results' wording is not relied on to say what
            // happened.
            let batches = artifact::builtin_batches(&st, &shown.paths)?;
            check_rounds(sess, batches.len())?;
            let mut said = None;
            for (i, b) in batches.iter().enumerate() {
                let call = artifact::builtin_republish_call(&shown.url, b, caps.clone());
                match sess.ask_one_lenient(call)? {
                    Ok(out) => artifact::check_republished(&out, &shown.url)?,
                    Err(e) => {
                        said = Some(call_failed(i, batches.len(), &e));
                        break;
                    }
                }
            }
            let t = Target {
                slug: Some(shown.slug.clone()),
                url: Some(shown.url.clone()),
            };
            match artifact::confirm(sess, &t, cfg, Some(&shown), &build, &caps) {
                Ok(c) => Ok(answer_at(c.url, c.slug)),
                Err(Flow::Fail(e)) => Err(Flow::Fail(match said {
                    Some(s) => format!("{s}, and {e}"),
                    None => e,
                })),
                Err(f) => Err(f),
            }
        }
    }
}

/// The rounds a built-in publish's confirming read takes: the artifact and
/// its listing, then its files' SHA-256 values.
const CONFIRM_ROUNDS: usize = 2;

/// Refuse before any write a built-in publish whose calls and confirming
/// read would pass the rounds one request may take.
fn check_rounds(sess: &Session, calls: usize) -> Result<(), Flow> {
    let max = sitesync_sdk::protocol::MAX_ROUNDS;
    let need = sess.used() + calls + CONFIRM_ROUNDS;
    if need > max {
        return Err(Flow::Fail(format!(
            "the build goes up in {calls} publish calls, which with the reads before and after need {need} agent rounds, over the {max} one request may take; nothing was published"
        )));
    }
    Ok(())
}

/// What a failed built-in publish call said, naming which call it was.
fn call_failed(i: usize, n: usize, e: &str) -> String {
    if n == 1 {
        format!("the publish failed ({e})")
    } else {
        format!(
            "publish call {} of {n} failed ({e}), so no later call was made",
            i + 1
        )
    }
}

/// A publish with no record and no configured artifact: create one, only
/// when none of the user's artifacts has the title.
fn create(
    sess: &mut Session,
    cfg: &Config,
    uses: &Uses,
    st: &artifact::Staged,
    build: &host::Build,
    from: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let found = artifact::lookup(sess, &cfg.title)?;
    if !found.matches.is_empty() {
        let names: Vec<String> = found.matches.iter().map(Target::name).collect();
        return Err(Flow::Fail(format!(
            "an artifact of yours is titled {:?} ({}), but no record, SITESYNC_CLAUDE_SLUG or SITESYNC_CLAUDE_URL names it, so sitesync will not replace it. If it is this copy, set SITESYNC_CLAUDE_SLUG or SITESYNC_CLAUDE_URL to it",
            cfg.title,
            names.join(", ")
        )));
    }
    if from.is_some() {
        return Err(Flow::Fail(
            "the plan saw a copy, and now no artifact has the title; run plan again".into(),
        ));
    }
    let caps = artifact::wanted_caps(None, uses);
    match found.set {
        Set::Connector => {
            artifact::fits_one_call(st)?;
            // Publish first, then declare on the version the publish
            // returned.
            let out = sess.ask(vec![artifact::create_call(cfg, st)])?;
            let p = artifact::published(&out[0], None)?;
            let c = artifact::declare_call(&p.slug, &p.version, caps);
            if let Err(e) = sess.ask_one_lenient(c)? {
                notes.push(format!(
                    "published, but declaring the capabilities failed: {e}. The next plan lists this copy again; declare the database as docs/adapters.md shows before readers write rows"
                ));
            }
            Ok(answer_at(p.url, p.slug))
        }
        Set::Builtin => {
            let batches = artifact::builtin_batches(st, &[])?;
            check_rounds(sess, batches.len())?;
            let call = artifact::builtin_create_call(cfg, &batches[0], caps.clone());
            let out = match sess.ask_one_lenient(call)? {
                Ok(out) => out,
                Err(e) => {
                    return Err(Flow::Fail(format!(
                        "the publish that creates the artifact failed: {e}. Nothing was recorded; if an artifact titled {:?} now exists, set SITESYNC_CLAUDE_URL to its address and run plan again",
                        cfg.title
                    )));
                }
            };
            let url = artifact::created_address(&out, &found.seen)?;
            let mut said = None;
            for (i, b) in batches.iter().enumerate().skip(1) {
                let call = artifact::builtin_republish_call(&url, b, caps.clone());
                match sess.ask_one_lenient(call)? {
                    Ok(out) => artifact::check_republished(&out, &url)?,
                    Err(e) => {
                        said = Some(call_failed(i, batches.len(), &e));
                        break;
                    }
                }
            }
            let t = Target {
                slug: None,
                url: Some(url.clone()),
            };
            match artifact::confirm(sess, &t, cfg, None, build, &caps) {
                Ok(c) => Ok(answer_at(c.url, c.slug)),
                Err(Flow::Fail(e)) => Err(Flow::Fail(format!(
                    "published {url}, but {}{e}. Nothing was recorded; set SITESYNC_CLAUDE_URL to {url} and run plan again",
                    said.map_or(String::new(), |s| format!("{s}, and "))
                ))),
                Err(f) => Err(f),
            }
        }
    }
}

/// The `list_rows` call in tool set `set`: the connector pages ten
/// documents at a time, the built-in tool reads up to 1,000 in one page.
fn rows_call(
    set: Set,
    t: &Target,
    cursor: Option<&str>,
) -> Result<sitesync_sdk::protocol::Call, String> {
    Ok(match set {
        Set::Connector => {
            let slug = t
                .slug
                .as_ref()
                .ok_or("the copy's slug is not known; set SITESYNC_CLAUDE_SLUG")?;
            let mut args = vec![
                ("slug", Value::Str(slug.clone())),
                ("collection", Value::Str(READERS.into())),
                ("limit", Value::Int(rows::PAGE_DOCS)),
            ];
            if let Some(n) = cursor {
                args.push(("cursor", Value::Str(n.to_string())));
            }
            artifact::op(
                "list_rows",
                Some(Value::Obj(
                    args.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
                )),
                None,
            )
        }
        Set::Builtin => {
            let url = t
                .url
                .as_ref()
                .ok_or("the copy's address is not known; set SITESYNC_CLAUDE_URL")?;
            artifact::op(
                "list_rows",
                None,
                Some(obj([
                    ("action", Value::Str("list".into())),
                    ("url", Value::Str(url.clone())),
                    ("collection", Value::Str(READERS.into())),
                    (
                        "query",
                        obj([("limit", Value::Int(rows::BUILTIN_PAGE_DOCS))]),
                    ),
                ])),
            )
        }
    })
}

/// One page of a pull. With `lists`, a list read: the page also carries a
/// `list` line for every reader whose document holds the collection's list,
/// and the last page says `"lists": true`. Both read the documents with
/// `list_rows` alone. With `wanted`, the page also reads the uploads its rows
/// point to with `list_assets` and `read_asset`, and answers a file line per
/// asset and a skipped line per row whose upload is bad.
#[allow(clippy::too_many_arguments)]
fn pull(
    sess: &mut Session,
    cfg: &Config,
    known: Option<Target>,
    collection: &str,
    cursor: Option<&str>,
    lists: bool,
    wanted: Option<&assets::Wanted>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Flow> {
    let Some(t) = known else {
        return Err(Flow::Fail(
            "the copy has no record and neither SITESYNC_CLAUDE_SLUG nor SITESYNC_CLAUDE_URL is set; publish the copy first"
                .into(),
        ));
    };
    let (whole, next) = rows::cursor_of(cursor)?;
    // On the first page, check that the artifact is this copy and that its
    // rules keep each reader to their own document, so a row's author can
    // be trusted. Only the connector pages, so a later page is the
    // connector's.
    let (set, out) = match &next {
        None => {
            let shown = artifact::inspect(sess, &t, cfg, false)?;
            artifact::check_rules(&shown.capabilities)?;
            let out = sess.ask(vec![rows_call(shown.set, &t, None)?])?;
            artifact::one_set(&out, Some(shown.set))?;
            (shown.set, out[0].clone())
        }
        Some(n) => {
            let out = sess.ask(vec![rows_call(Set::Connector, &t, Some(n))?])?;
            artifact::one_set(&out, Some(Set::Connector))?;
            (Set::Connector, out[0].clone())
        }
    };
    let page = match set {
        Set::Connector => {
            results::db_page(&out).map_err(|e| format!("the list_rows result: {e}"))?
        }
        Set::Builtin => {
            let p = builtin::rows_page(&out, READERS)
                .map_err(|e| format!("the list_rows result: {e}"))?;
            if p.docs.len() as i64 >= rows::BUILTIN_PAGE_DOCS {
                return Err(Flow::Fail(format!(
                    "the artifact holds {} or more reader documents, more than sitesync reads through the built-in tools; run the pull from a session with the claude-artifacts connector",
                    rows::BUILTIN_PAGE_DOCS
                )));
            }
            p
        }
    };
    if page.next.is_some() && page.next == next {
        return Err(Flow::Fail(
            "list_rows returned the cursor it was given".into(),
        ));
    }
    let m = rows::map(&page, collection);
    let whole = whole && m.skipped.is_empty();
    for s in &m.skipped {
        notes.push(format!("{collection}: skipped {s}"));
    }
    let (rows, files, skipped) = match wanted {
        Some(w) => {
            let r = assets::read(sess, set, &t, m.rows, w, notes)?;
            (r.rows, r.files, r.skipped)
        }
        None => (m.rows, Vec::new(), Vec::new()),
    };
    let mut lines: Vec<String> = rows
        .into_iter()
        .map(|r| json::to_string(&obj([("row", r)])))
        .collect();
    lines.extend(files);
    lines.extend(skipped);
    if lists {
        lines.extend(
            m.lists
                .into_iter()
                .map(|a| json::to_string(&obj([("list", obj([("author", Value::Str(a))]))]))),
        );
    }
    lines.push(match page.next {
        None if lists => json::to_string(&obj([
            ("ok", Value::Bool(true)),
            ("cursor", Value::Null),
            ("complete", Value::Bool(whole)),
            ("lists", Value::Bool(true)),
        ])),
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
        assert!(d.contains(r#""status_build":true"#), "{d}");
        assert!(d.contains(r#""restore":true"#), "{d}");
        assert!(d.contains(r#""files":true"#), "{d}");
        assert!(
            d.contains(
                r#""abilities":["ai","presence","speech","dictation","upload","connectors"]"#
            ),
            "{d}"
        );
    }

    #[test]
    fn describe_reports_the_artifact_hosts_limits() {
        use sitesync_sdk::protocol::{Answer, Op, read_answer};
        let Ok(Answer::Describe(d)) = read_answer(Op::Describe, describe().as_bytes()) else {
            panic!("the core cannot read {}", describe());
        };
        assert_eq!(d.paths, sitesync_sdk::protocol::Paths::Exact);
        assert_eq!(d.limit_files, Some(511));
        assert_eq!(d.limit_file_bytes, Some(23_000_000));
        assert_eq!(d.limit_bytes, Some(256_000_000));
        let types = d.limit_types.expect("types");
        for t in ["html", "css", "js", "json", "png", "svg", "webp", "woff2"] {
            assert!(types.iter().any(|x| x == t), "{t} in {types:?}");
        }
        assert!(!types.iter().any(|x| x == "vtt"), "{types:?}");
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
    fn a_status_request_with_a_dir_but_no_digest_is_refused() {
        for extra in [r#","dir":"/tmp/x""#, r#","digest":"sha256:00""#] {
            let a = one(&format!(
                r#"{{"v":1,"op":"status","site":"chat","copy":"claude","record":null{extra}}}"#
            ));
            assert!(a.contains("only one of dir and digest"), "{a}");
            assert!(!a.contains("needs"), "{a}");
        }
    }

    #[test]
    fn a_status_request_whose_dir_does_not_hold_its_digest_is_refused() {
        let d = std::env::temp_dir().join(format!("sitesync-claude-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("index.html"), "<title>chat</title>").unwrap();
        let a = one(&format!(
            r#"{{"v":1,"op":"status","site":"chat","copy":"claude","record":null,"dir":{},"digest":"sha256:{}"}}"#,
            json::to_string(&Value::Str(d.display().to_string())),
            "0".repeat(64)
        ));
        assert!(a.contains("not the request's"), "{a}");
        assert!(!a.contains("needs"), "{a}");
    }

    #[test]
    fn a_status_request_with_a_relative_dir_is_refused() {
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"claude","record":null,"dir":"dist/claude","digest":"sha256:00"}"#,
        );
        assert!(a.contains("plain absolute"), "{a}");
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
            r#"{"needs":[{"args":{"builtin":{"action":"list","limit":200},"connector":{"limit":50,"query":"chat"}},"tool":"find_artifact"}],"ok":true}"#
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
    fn a_list_read_whose_lists_is_not_true_is_refused() {
        for v in ["false", "1", r#""true""#] {
            let a = one(&format!(
                r#"{{"v":1,"op":"pull","site":"chat","copy":"claude","record":null,"collection":"messages","kind":"append","cursor":null,"lists":{v}}}"#
            ));
            assert!(a.contains("lists is not true"), "{a}");
        }
    }

    #[test]
    fn an_oversized_request_is_refused() {
        let (l, _) = handle_bytes(&vec![b' '; MAX_REQUEST + 1], &BTreeMap::new());
        assert!(l[0].contains("over"));
    }
}
