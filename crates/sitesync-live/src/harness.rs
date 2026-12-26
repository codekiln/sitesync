//! Harness orders: the agent calls a live run makes itself, for the rows it
//! writes on a Claude artifact, for removing the throwaway artifact, and
//! for checking the ChatGPT test Site. A harness order is a work order in
//! the core's format, written with the SDK's order writer, that names
//! `sitesync-live`. Its tools come from a list fixed here, and each write
//! follows a read, in an earlier round, that shows the target is the run's
//! own copy.

use crate::report::reason;
use crate::testsite;
use sitesync_chatgpt::config::Config as GptConfig;
use sitesync_claude::results::first_object;
use sitesync_sdk::agent::{self, By, CallResult, Order, Round};
use sitesync_sdk::json::Value;
use sitesync_sdk::protocol::{Call, obj};
use sitesync_sdk::site::Site;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The tools a harness order may name, per host: (read, write).
pub const CLAUDE_READ: &[&str] = &[
    "list_artifacts",
    "get_artifact",
    "read_declaration",
    "db_whoami",
];
pub const CLAUDE_WRITE: &[&str] = &["db_write", "delete_artifact"];
pub const CHATGPT_READ: &[&str] = &["list_sites"];
pub const CHATGPT_WRITE: &[&str] = &[];

/// The title of a run's throwaway artifact.
pub fn claude_title(run: &str) -> String {
    format!("sitesync live test {run}")
}

fn s(x: &str) -> Value {
    Value::Str(x.into())
}

fn call(tool: &str, args: Value) -> Call {
    Call {
        tool: tool.into(),
        args,
    }
}

fn tools(host: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match host {
        "claude" => (CLAUDE_READ, CLAUDE_WRITE),
        "chatgpt" => (CHATGPT_READ, CHATGPT_WRITE),
        _ => (&[], &[]),
    }
}

/// What a harness order is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    ClaudeRows,
    ClaudeDelete,
    ChatgptCheck,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::ClaudeRows => "claude-rows",
            Kind::ClaudeDelete => "claude-delete",
            Kind::ChatgptCheck => "chatgpt-check",
        }
    }
    pub fn from_name(n: &str) -> Option<Kind> {
        [Kind::ClaudeRows, Kind::ClaudeDelete, Kind::ChatgptCheck]
            .into_iter()
            .find(|k| k.name() == n)
    }
    pub fn host(self) -> &'static str {
        match self {
            Kind::ClaudeRows | Kind::ClaudeDelete => "claude",
            Kind::ChatgptCheck => "chatgpt",
        }
    }
}

/// The next thing a harness step does after the rounds so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Write an order with these calls.
    Calls(Vec<Call>),
    /// The step is done; the code says how, if it matters.
    Done(Option<&'static str>),
    /// The step failed with this reason; the text goes to the run's log.
    Fail(&'static str, String),
}

fn fail(code: &str, text: impl Into<String>) -> Next {
    Next::Fail(reason(code), text.into())
}

/// Check calls against the fixed list for their host, and that every
/// call that names an artifact or Site names the run's own.
pub fn guard(kind: Kind, calls: &[Call], target: &[String]) -> Result<(), String> {
    let (read, write) = tools(kind.host());
    for c in calls {
        if !read.contains(&c.tool.as_str()) && !write.contains(&c.tool.as_str()) {
            return Err(format!("the harness will not ask for the tool {}", c.tool));
        }
        let named = match &c.args {
            Value::Obj(o) => o.get("slug").or_else(|| o.get("project_id")),
            _ => None,
        };
        if let Some(Value::Str(id)) = named
            && !target.contains(id)
        {
            return Err(format!(
                "a {} call would name a copy this run did not create; no order was written",
                c.tool
            ));
        }
    }
    Ok(())
}

/// Write a harness order for the run's test site.
#[allow(clippy::too_many_arguments)]
pub fn write(
    site: &Site,
    orders: &Path,
    run: &str,
    kind: Kind,
    rounds: &[Round],
    calls: Vec<Call>,
    target: &[String],
    progress: Value,
) -> Result<PathBuf, String> {
    guard(kind, &calls, target)?;
    let (_, write) = tools(kind.host());
    let order = Order {
        id: agent::random_id(),
        by: By::live(run),
        state: site.state.clone(),
        default_branch: None,
        site_dir: std::fs::canonicalize(&site.dir).map_err(|e| e.to_string())?,
        adapters: None,
        copy: kind.host().into(),
        command: "harness".into(),
        request: obj([("op", s("harness")), ("kind", s(kind.name()))]),
        rounds: rounds.to_vec(),
        writes: calls
            .iter()
            .map(|c| write.contains(&c.tool.as_str()))
            .collect(),
        calls,
        progress,
        files: BTreeMap::new(),
        data: None,
    };
    agent::write_order(site, orders, order, &[])
}

/// A harness order whose results are all saved: its kind, every round
/// with this one added, and its progress. The order is finished.
pub struct Resumed {
    pub kind: Kind,
    pub rounds: Vec<Round>,
    pub progress: Value,
}

/// Read a harness order of this run, check its calls against the fixed
/// list again, and take its results.
pub fn resume(
    site: &Site,
    orders: &Path,
    dir: &Path,
    run: &str,
    target: &[String],
) -> Result<Resumed, String> {
    let l = agent::load_order(site, orders, dir)?;
    let o = &l.order;
    if o.command != "harness" || o.by != By::live(run) {
        return Err(format!(
            "{}: not a harness order of run {run}",
            dir.display()
        ));
    }
    let kind = match &o.request {
        Value::Obj(r) => match r.get("kind") {
            Some(Value::Str(k)) => Kind::from_name(k),
            _ => None,
        },
        _ => None,
    }
    .ok_or("the harness order's kind is malformed")?;
    guard(kind, &o.calls, target)?;
    for r in &o.rounds {
        guard(kind, &r.calls, target)?;
    }
    let results = match l.results()? {
        Ok(r) => r,
        Err(missing) => {
            let list: Vec<String> = missing.iter().map(|n| n.to_string()).collect();
            return Err(format!(
                "{}: calls {} have no saved result; make only those calls and save each with sitesync result",
                l.dir.display(),
                list.join(", ")
            ));
        }
    };
    let mut rounds = o.rounds.clone();
    rounds.push(Round {
        calls: o.calls.clone(),
        results,
    });
    let progress = o.progress.clone();
    l.finish(site)?;
    Ok(Resumed {
        kind,
        rounds,
        progress,
    })
}

/// Every saved output of every round, for the live-id scan.
pub fn outputs(rounds: &[Round]) -> Vec<&str> {
    rounds
        .iter()
        .flat_map(|r| r.results.iter().map(|x| x.output.as_str()))
        .collect()
}

fn ok_object(r: &CallResult, tool: &str) -> Result<BTreeMap<String, Value>, Next> {
    if !r.ok {
        return Err(fail("host-error", format!("{tool} failed: {}", r.output)));
    }
    first_object(&r.output)
        .map(|(o, _)| o)
        .map_err(|e| fail("host-error", format!("the {tool} result: {e}")))
}

fn str_of<'a>(o: &'a BTreeMap<String, Value>, k: &str) -> Option<&'a str> {
    match o.get(k) {
        Some(Value::Str(v)) => Some(v),
        _ => None,
    }
}

/// Check a `get_artifact` and a `read_declaration` result: the artifact is
/// `slug`, has the run's title, and is the person's own, which a
/// `read_declaration` that answers shows.
fn check_artifact(
    get: &CallResult,
    decl: &CallResult,
    slug: &str,
    title: &str,
) -> Result<(), Next> {
    let a = ok_object(get, "get_artifact")?;
    if str_of(&a, "slug") != Some(slug) {
        return Err(fail(
            "wrong-title",
            "the get_artifact result names another artifact",
        ));
    }
    if str_of(&a, "title") != Some(title) {
        return Err(fail(
            "wrong-title",
            "the artifact does not have the run's title",
        ));
    }
    if !decl.ok {
        return Err(fail(
            "not-owner",
            format!(
                "read_declaration failed, so the artifact may not be the person's own: {}",
                decl.output
            ),
        ));
    }
    let d = ok_object(decl, "read_declaration")?;
    if str_of(&d, "slug").is_some_and(|x| x != slug) {
        return Err(fail(
            "wrong-title",
            "the read_declaration result names another artifact",
        ));
    }
    Ok(())
}

/// The reader id `db_whoami` gives.
pub fn whoami(r: &CallResult) -> Result<String, Next> {
    let o = ok_object(r, "db_whoami")?;
    for k in ["uid", "user_id", "userId", "id"] {
        if let Some(v) = str_of(&o, k) {
            return if sitesync_claude::config::valid_reader(v) {
                Ok(v.to_string())
            } else {
                Err(fail(
                    "host-error",
                    "the db_whoami result's user id is malformed",
                ))
            };
        }
    }
    Err(fail("host-error", "the db_whoami result has no user id"))
}

/// The document the run writes as the owner: one row per collection, in
/// the reader layout of `docs/adapters.md`.
pub fn reader_doc(run: &str) -> Value {
    let mut doc = BTreeMap::new();
    for c in testsite::writable("claude") {
        let mut row: BTreeMap<String, Value> = testsite::row_fields(c, run)
            .into_iter()
            .map(|(k, v)| (k.to_string(), Value::Str(v)))
            .collect();
        row.insert("id".into(), Value::Str(testsite::row_id(c, run)));
        doc.insert(c.to_string(), Value::Arr(vec![Value::Obj(row)]));
    }
    Value::Obj(doc)
}

/// The rows on a Claude artifact: read who the run's artifact is and who
/// the person is, then write the person's reader document.
pub fn claude_rows(slug: &str, run: &str, rounds: &[Round]) -> Next {
    let title = claude_title(run);
    match rounds.len() {
        0 => Next::Calls(vec![
            call("get_artifact", obj([("slug", s(slug))])),
            call("read_declaration", obj([("slug", s(slug))])),
            call("db_whoami", obj([("slug", s(slug))])),
        ]),
        1 => {
            let r = &rounds[0].results;
            if let Err(n) = check_artifact(&r[0], &r[1], slug, &title) {
                return n;
            }
            let uid = match whoami(&r[2]) {
                Ok(u) => u,
                Err(n) => return n,
            };
            let op = obj([
                ("op", s("set")),
                ("path", Value::Str(format!("readers/{uid}"))),
                ("data", reader_doc(run)),
            ]);
            Next::Calls(vec![call(
                "db_write",
                obj([
                    ("slug", s(slug)),
                    ("ops", Value::Arr(vec![op])),
                    (
                        "idempotencyKey",
                        Value::Str(format!("sitesync-live-{run}-rows")),
                    ),
                ]),
            )])
        }
        _ => match &rounds[rounds.len() - 1].results[0] {
            r if r.ok => Next::Done(None),
            r => fail("host-error", format!("db_write failed: {}", r.output)),
        },
    }
}

/// The slugs of the person's own artifacts with the run's title, from a
/// `list_artifacts` result.
fn listed(r: &CallResult, title: &str) -> Result<Vec<String>, Next> {
    let o = ok_object(r, "list_artifacts")?;
    let Some(Value::Arr(items)) = o.get("artifacts") else {
        return Err(fail(
            "host-error",
            "the list_artifacts result has no artifacts list",
        ));
    };
    let mut out = Vec::new();
    for a in items {
        let Value::Obj(a) = a else { continue };
        let mine = str_of(a, "rel") == Some("mine");
        let deleted = a.get("soft_deleted") == Some(&Value::Bool(true));
        if !mine || deleted || str_of(a, "title") != Some(title) {
            continue;
        }
        match str_of(a, "slug") {
            Some(sl) if sitesync_claude::config::valid_slug(sl) => {
                if !out.contains(&sl.to_string()) {
                    out.push(sl.to_string())
                }
            }
            _ => return Err(fail("host-error", "list_artifacts named a malformed slug")),
        }
    }
    Ok(out)
}

/// What the delete found: the slugs it may remove. `progress` carries
/// them between rounds.
pub fn claude_delete(known: Option<&str>, run: &str, rounds: &[Round]) -> (Next, Vec<String>) {
    let title = claude_title(run);
    let mut slugs: Vec<String> = known.map(|k| vec![k.to_string()]).unwrap_or_default();
    let mut rest = rounds;
    if known.is_none() {
        if rounds.is_empty() {
            return (
                Next::Calls(vec![call(
                    "list_artifacts",
                    obj([
                        ("query", Value::Str(title.clone())),
                        ("limit", Value::Int(50)),
                    ]),
                )]),
                slugs,
            );
        }
        slugs = match listed(&rounds[0].results[0], &title) {
            Ok(x) => x,
            Err(n) => return (n, vec![]),
        };
        if slugs.is_empty() {
            return (Next::Done(Some("nothing-to-remove")), slugs);
        }
        rest = &rounds[1..];
    }
    match rest.len() {
        0 => {
            let mut calls = Vec::new();
            for sl in &slugs {
                calls.push(call("get_artifact", obj([("slug", s(sl))])));
                calls.push(call("read_declaration", obj([("slug", s(sl))])));
            }
            (Next::Calls(calls), slugs)
        }
        1 => {
            let r = &rest[0].results;
            for (i, sl) in slugs.iter().enumerate() {
                if let Err(n) = check_artifact(&r[2 * i], &r[2 * i + 1], sl, &title) {
                    return (n, slugs);
                }
            }
            let calls = slugs
                .iter()
                .map(|sl| {
                    call(
                        "delete_artifact",
                        obj([
                            ("slug", s(sl)),
                            ("artifact_title", Value::Str(title.clone())),
                        ]),
                    )
                })
                .collect();
            (Next::Calls(calls), slugs)
        }
        _ => {
            let last = &rest[rest.len() - 1].results;
            if let Some(r) = last.iter().find(|r| !r.ok) {
                return (
                    fail(
                        "delete-declined",
                        format!("delete_artifact failed: {}", r.output),
                    ),
                    slugs,
                );
            }
            (Next::Done(None), slugs)
        }
    }
}

/// The most `list_sites` pages the check reads.
const MAX_SITE_PAGES: usize = 10;

/// Check the ChatGPT test Site with `list_sites`: the person's own, titled
/// as configured, and visible to its owner alone.
pub fn chatgpt_check(project: &str, title: &str, rounds: &[Round]) -> Next {
    let ask = |cursor: Option<&str>| {
        let mut a = vec![("role", s("owner")), ("limit", Value::Int(50))];
        if let Some(c) = cursor {
            a.push(("cursor", s(c)));
        }
        Next::Calls(vec![call(
            "list_sites",
            Value::Obj(a.into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
        )])
    };
    let Some(last) = rounds.last() else {
        return ask(None);
    };
    let r = &last.results[0];
    if !r.ok {
        return fail("host-error", format!("list_sites failed: {}", r.output));
    }
    let cfg = GptConfig {
        project_id: Some(project.into()),
        title: title.into(),
        binding: "DB".into(),
        table: "rows".into(),
    };
    match sitesync_chatgpt::site::read_page(&r.output, project, &cfg) {
        Ok((Some(l), _)) if l.private => Next::Done(None),
        Ok((Some(_), _)) => fail(
            "not-private",
            "the test Site is visible to more than its owner",
        ),
        Ok((None, Some(c))) if rounds.len() < MAX_SITE_PAGES => ask(Some(&c)),
        Ok((None, _)) => fail("site-missing", "list_sites does not show the test Site"),
        Err(e) if e.contains("not yours") => fail("not-owner", e),
        Err(e) if e.contains("titled") => fail("wrong-title", e),
        Err(e) => fail("host-error", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLUG: &str = "00000000-0000-4000-8000-0000000000a1";
    const OTHER: &str = "00000000-0000-4000-8000-0000000000b2";
    const RUN: &str = "0a1b2c3d";

    fn round(calls: Vec<Call>, outs: &[(&str, bool)]) -> Round {
        Round {
            calls,
            results: outs
                .iter()
                .map(|(o, ok)| CallResult {
                    ok: *ok,
                    output: o.to_string(),
                })
                .collect(),
        }
    }

    fn artifact(slug: &str, title: &str) -> String {
        format!(
            r#"{{"slug":"{slug}","title":"{title}","url":"https://claude.ai/artifact/{slug}","version":"v1","read":"owner"}}"#
        )
    }

    fn first_round(title: &str) -> Round {
        let Next::Calls(c) = claude_rows(SLUG, RUN, &[]) else {
            panic!()
        };
        round(
            c,
            &[
                (&artifact(SLUG, title), true),
                (
                    &format!(r#"{{"slug":"{SLUG}","version":"v1","capabilities":{{}}}}"#),
                    true,
                ),
                (r#"{"uid":"fakeuser0001","role":"admin"}"#, true),
            ],
        )
    }

    #[test]
    fn the_rows_write_follows_a_read_of_the_runs_own_artifact() {
        let Next::Calls(c) = claude_rows(SLUG, RUN, &[]) else {
            panic!()
        };
        let tools: Vec<&str> = c.iter().map(|c| c.tool.as_str()).collect();
        assert_eq!(tools, ["get_artifact", "read_declaration", "db_whoami"]);
        let Next::Calls(c) = claude_rows(SLUG, RUN, &[first_round(&claude_title(RUN))]) else {
            panic!()
        };
        assert_eq!(c[0].tool, "db_write");
        let args = sitesync_sdk::json::to_string(&c[0].args);
        assert!(args.contains(r#""path":"readers/fakeuser0001""#), "{args}");
        assert!(
            args.contains(r#""notes":[{"id":"n-0a1b2c3d","run":"0a1b2c3d""#),
            "{args}"
        );
        assert!(guard(Kind::ClaudeRows, &c, &[SLUG.into()]).is_ok());
    }

    #[test]
    fn a_result_naming_an_artifact_with_another_title_stops_the_rows() {
        let n = claude_rows(SLUG, RUN, &[first_round("Reading list")]);
        assert!(matches!(n, Next::Fail("wrong-title", _)), "{n:?}");
    }

    #[test]
    fn a_get_artifact_result_for_another_artifact_stops_the_rows() {
        let mut r = first_round(&claude_title(RUN));
        r.results[0].output = artifact(OTHER, &claude_title(RUN));
        assert!(matches!(
            claude_rows(SLUG, RUN, &[r]),
            Next::Fail("wrong-title", _)
        ));
    }

    #[test]
    fn an_order_aimed_at_another_artifact_is_not_written() {
        let c = vec![call(
            "db_write",
            obj([("slug", s(OTHER)), ("ops", Value::Arr(vec![]))]),
        )];
        let e = guard(Kind::ClaudeRows, &c, &[SLUG.into()]).unwrap_err();
        assert!(e.contains("did not create"), "{e}");
    }

    #[test]
    fn a_tool_outside_the_harness_list_is_not_written() {
        for tool in ["publish_files", "share_artifact", "update_site_access"] {
            let c = vec![call(tool, obj([("slug", s(SLUG))]))];
            assert!(
                guard(Kind::ClaudeRows, &c, &[SLUG.into()]).is_err(),
                "{tool}"
            );
        }
    }

    #[test]
    fn delete_finds_a_lost_artifact_by_the_runs_title_and_checks_it_first() {
        let (n, _) = claude_delete(None, RUN, &[]);
        let Next::Calls(c) = n else { panic!() };
        assert_eq!(c[0].tool, "list_artifacts");
        let list = format!(
            r#"{{"artifacts":[{{"slug":"{SLUG}","title":"{}","rel":"mine"}},{{"slug":"{OTHER}","title":"{}","rel":"shared"}}]}}"#,
            claude_title(RUN),
            claude_title(RUN)
        );
        let r0 = round(c, &[(&list, true)]);
        let (n, slugs) = claude_delete(None, RUN, std::slice::from_ref(&r0));
        assert_eq!(slugs, [SLUG]);
        let Next::Calls(c) = n else { panic!() };
        assert_eq!(c.len(), 2);
        let r1 = round(
            c,
            &[
                (&artifact(SLUG, &claude_title(RUN)), true),
                (r#"{"capabilities":{}}"#, true),
            ],
        );
        let (n, _) = claude_delete(None, RUN, &[r0.clone(), r1.clone()]);
        let Next::Calls(c) = n else { panic!() };
        assert_eq!(c[0].tool, "delete_artifact");
        let r2 = round(c, &[("deleted", true)]);
        assert_eq!(claude_delete(None, RUN, &[r0, r1, r2]).0, Next::Done(None));
    }

    #[test]
    fn delete_with_nothing_found_removes_nothing() {
        let (n, _) = claude_delete(None, RUN, &[]);
        let Next::Calls(c) = n else { panic!() };
        let r0 = round(c, &[(r#"{"artifacts":[]}"#, true)]);
        assert_eq!(
            claude_delete(None, RUN, &[r0]).0,
            Next::Done(Some("nothing-to-remove"))
        );
    }

    #[test]
    fn a_declined_delete_is_reported() {
        let (n, _) = claude_delete(Some(SLUG), RUN, &[]);
        let Next::Calls(c) = n else { panic!() };
        let r1 = round(
            c,
            &[(&artifact(SLUG, &claude_title(RUN)), true), ("{}", true)],
        );
        let (n, _) = claude_delete(Some(SLUG), RUN, std::slice::from_ref(&r1));
        let Next::Calls(c) = n else { panic!() };
        let r2 = round(c, &[("The user declined.", false)]);
        assert!(matches!(
            claude_delete(Some(SLUG), RUN, &[r1, r2]).0,
            Next::Fail("delete-declined", _)
        ));
    }

    fn sites(item: &str) -> String {
        format!(
            r#"{{"content":[],"structuredContent":{{"items":[{item}],"cursor":null}},"isError":false}}"#
        )
    }

    const PRIVATE: &str = r#"{"id":"appgprj_fake0000000001","title":"sitesync live test","status":"active","current_live_url":"https://fake-site-00000001.example.chatgpt.site","current_user_role":"owner","access_mode":"custom","access_policy":{"allowed_account_user_ids":["fake-user"],"allowed_users":[{"role":"owner"}]}}"#;

    #[test]
    fn the_chatgpt_test_site_must_be_private_to_its_owner() {
        let Next::Calls(c) = chatgpt_check("appgprj_fake0000000001", "sitesync live test", &[])
        else {
            panic!()
        };
        let ok = round(c.clone(), &[(&sites(PRIVATE), true)]);
        assert_eq!(
            chatgpt_check("appgprj_fake0000000001", "sitesync live test", &[ok]),
            Next::Done(None)
        );
        let shared = PRIVATE.replace(r#""access_mode":"custom""#, r#""access_mode":"public""#);
        let r = round(c.clone(), &[(&sites(&shared), true)]);
        assert!(matches!(
            chatgpt_check("appgprj_fake0000000001", "sitesync live test", &[r]),
            Next::Fail("not-private", _)
        ));
        let r = round(c.clone(), &[(&sites(PRIVATE), true)]);
        assert!(matches!(
            chatgpt_check("appgprj_fake0000000001", "Reading list", &[r]),
            Next::Fail("wrong-title", _)
        ));
        let r = round(c, &[(&sites(PRIVATE), true)]);
        assert!(matches!(
            chatgpt_check("appgprj_fake0000000002", "sitesync live test", &[r]),
            Next::Fail("site-missing", _)
        ));
    }
}
