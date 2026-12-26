#![forbid(unsafe_code)]
//! A sitesync host adapter for GitHub Pages.
//!
//! It reads one request line, answers on standard output and exits 0, as
//! `docs/adapters.md` describes. `publish` writes a site's build to its
//! folder on the Pages branch and pushes it without force; `status`
//! computes the digest of the files the branch holds for the site; `pull`
//! turns issues sent through the site's issue forms into rows. It runs
//! `git` and `gh` with argument lists and reads its settings only from its
//! environment; see [`config`].
//!
//! In workflow mode a GitHub Actions workflow deploys Pages instead:
//! `status` reads the digest the served run recorded and `publish` waits
//! for the workflow's deployment; see [`workflow`].

pub mod branch;
pub mod config;
pub mod git;
pub mod issues;
pub mod template;
pub mod workflow;

use config::{Config, Mode};
use git::Repo;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::valid_name;
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;
use std::path::Path;

/// The longest error text the protocol allows.
const MAX_ERROR: usize = 4096;

fn failed(e: &str) -> String {
    let mut text = e.to_string();
    if text.len() > MAX_ERROR {
        let mut cut = MAX_ERROR;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    json::to_string(&obj([
        ("ok", Value::Bool(false)),
        ("error", Value::Str(text)),
    ]))
}

/// The answer to `describe`.
pub fn describe() -> String {
    r#"{"ok":true,"versions":[1],"publish":"files","access":["form"],"agent":false,"abilities":[],"row_schema":true}"#
        .to_string()
}

fn keys<'a>(
    o: &'a BTreeMap<String, Value>,
    allowed: &[&str],
) -> Result<&'a BTreeMap<String, Value>, String> {
    match o.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!("the request has the unknown key {k:?}")),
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

/// Answer one request line with the adapter's environment `env`. Returns
/// the answer's lines, the last one with an `ok` key, and notes for
/// standard error.
pub fn handle(line: &str, env: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    let mut notes = Vec::new();
    let lines = match answer(line, env, &mut notes) {
        Ok(l) => l,
        Err(e) => vec![failed(&e)],
    };
    (lines, notes)
}

fn answer(
    line: &str,
    env: &BTreeMap<String, String>,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let req = json::parse(line.trim_end(), json::LIMITS)
        .map_err(|e| format!("the request is not JSON: {e}"))?;
    let Value::Obj(o) = &req else {
        return Err("the request is not an object".into());
    };
    if o.get("v") != Some(&Value::Int(1)) {
        return Err("this adapter speaks protocol version 1".into());
    }
    let op = match o.get("op") {
        Some(Value::Str(s)) => s.as_str(),
        _ => return Err("the request has no op".into()),
    };
    if op == "describe" {
        keys(o, &["v", "op"])?;
        config::mode_from_env(env)?;
        return Ok(vec![describe()]);
    }
    let common = ["v", "op", "site", "copy", "record"];
    let o = match op {
        "status" => keys(o, &[&common[..], &["abilities"]].concat())?,
        "publish" => keys(
            o,
            &[&common[..], &["dir", "digest", "from", "abilities"]].concat(),
        )?,
        "pull" => keys(
            o,
            &[&common[..], &["collection", "kind", "cursor"]].concat(),
        )?,
        _ => return Err(format!("this adapter does not answer {op:?}")),
    };
    // A static host serves no ability: `{}` is the only answer it accepts.
    if let Some(a) = o.get("abilities") {
        let uses = sitesync_sdk::manifest::Uses::from_value(a)
            .map_err(|e| format!("the request's {e}"))?;
        if !uses.is_empty() {
            return Err(format!(
                "GitHub Pages serves static files and no host ability, but the request asks for {}; give this copy link or none for those features",
                uses.text()
            ));
        }
    }
    let site = name_of(o, "site")?;
    name_of(o, "copy")?;
    let cfg = Config::from_env(env)?;
    if !sitesync_sdk::protocol::valid_host_id(&cfg.host_id(&site)) {
        return Err("the repository, branch and site names are too long together for a host id (200 characters)".into());
    }
    let repo = Repo::open(&cfg)?;
    if let Mode::Workflow { file, wait } = &cfg.mode
        && op != "pull"
    {
        let mut api = workflow::GhApi {
            repo: &repo,
            cfg: &cfg,
        };
        let mut clock = workflow::SystemClock::new();
        let mut pages = workflow::Pages::new(&mut api, &mut clock, &cfg.owner, &cfg.name, file);
        return workflow_answer(o, op, &cfg, &site, &mut pages, *wait, notes);
    }
    match op {
        "status" => Ok(vec![match branch::status(&repo, &cfg, &site)? {
            None => r#"{"ok":true,"live":null}"#.to_string(),
            Some(d) => json::to_string(&obj([
                ("ok", Value::Bool(true)),
                ("live", Value::Str(d)),
                ("address", Value::Str(cfg.address(&site))),
                ("host_id", Value::Str(cfg.host_id(&site))),
            ])),
        }]),
        "publish" => {
            let dir = opt_text(o, "dir")?.ok_or("the request has no dir")?;
            let dir = Path::new(dir);
            if !config::plain_absolute(dir) {
                return Err("the request's dir is not an absolute path".into());
            }
            let digest = opt_text(o, "digest")?.ok_or("the request has no digest")?;
            let p = branch::Publish {
                site: &site,
                dir,
                digest,
                from: opt_text(o, "from")?,
            };
            branch::publish(&repo, &cfg, &p)?;
            Ok(vec![json::to_string(&obj([
                ("ok", Value::Bool(true)),
                ("address", Value::Str(cfg.address(&site))),
                ("host_id", Value::Str(cfg.host_id(&site))),
            ]))])
        }
        _ => {
            let collection = name_of(o, "collection")?;
            if o.get("kind") != Some(&Value::Str("append".into())) {
                return Err(
                    "an issue form can only add rows, so this adapter pulls only append collections"
                        .into(),
                );
            }
            let page = issues::page_of(opt_text(o, "cursor")?)?;
            pull(&repo, &cfg, &site, &collection, page, notes)
        }
    }
}

/// Answer `status` or `publish` in workflow mode.
pub fn workflow_answer<A: workflow::Api, C: workflow::Clock>(
    o: &BTreeMap<String, Value>,
    op: &str,
    cfg: &Config,
    site: &str,
    pages: &mut workflow::Pages<A, C>,
    wait: u64,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let placed = |ok_live: Option<String>| {
        let mut pairs = vec![("ok", Value::Bool(true))];
        if op == "status" {
            pairs.push(("live", ok_live.map_or(Value::Null, Value::Str)));
        }
        pairs.push(("address", Value::Str(cfg.address(site))));
        pairs.push(("host_id", Value::Str(cfg.host_id(site))));
        json::to_string(&Value::Obj(
            pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        ))
    };
    if op == "status" {
        let (live, note) = pages.served()?.live(site);
        if let Some(n) = note {
            notes.push(n);
        }
        return Ok(vec![match live {
            None => r#"{"ok":true,"live":null}"#.to_string(),
            Some(d) => placed(Some(d)),
        }]);
    }
    let dir = opt_text(o, "dir")?.ok_or("the request has no dir")?;
    let dir = Path::new(dir);
    if !config::plain_absolute(dir) {
        return Err("the request's dir is not an absolute path".into());
    }
    let digest = opt_text(o, "digest")?.ok_or("the request has no digest")?;
    workflow::publish(pages, site, dir, digest, opt_text(o, "from")?, wait)?;
    Ok(vec![placed(None)])
}

/// The labels a site's form for one collection applies.
pub fn labels(site: &str, collection: &str) -> [String; 3] {
    [
        "sitesync row".to_string(),
        format!("site:{site}"),
        format!("collection:{collection}"),
    ]
}

/// Find and read the one issue form on the default branch that applies the
/// three labels.
pub fn find_template(
    repo: &Repo,
    cfg: &Config,
    site: &str,
    collection: &str,
) -> Result<template::Template, String> {
    let want = labels(site, collection);
    let commit = branch::fetch_ref(repo, cfg, "HEAD")?;
    let entries = branch::list_tree(repo, &commit)?;
    let forms: Vec<&branch::Entry> = entries
        .iter()
        .filter(|e| {
            e.path
                .strip_prefix(".github/ISSUE_TEMPLATE/")
                .is_some_and(|n| !n.contains('/') && (n.ends_with(".yml") || n.ends_with(".yaml")))
                && (e.mode == "100644" || e.mode == "100755")
                && e.size <= 256 << 10
        })
        .collect();
    let shas: Vec<&str> = forms.iter().map(|e| e.sha.as_str()).collect();
    let blobs = branch::read_blobs(repo, &shas)?;
    let mut found = Vec::new();
    for (e, b) in forms.iter().zip(blobs) {
        let Ok(text) = String::from_utf8(b) else {
            continue;
        };
        if template::labels_line(&text).is_some_and(|l| want.iter().all(|w| l.contains(w))) {
            found.push((e.path.clone(), text));
        }
    }
    match found.len() {
        1 => {
            let (path, text) = found.remove(0);
            template::parse(&text).map_err(|e| format!("{path}: {e}"))
        }
        0 => Err(format!(
            "no issue form in .github/ISSUE_TEMPLATE/ on the default branch applies the labels {want:?}"
        )),
        _ => Err(format!(
            "more than one issue form applies the labels {want:?}: {}",
            found
                .iter()
                .map(|(p, _)| p.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn pull(
    repo: &Repo,
    cfg: &Config,
    site: &str,
    collection: &str,
    page: i64,
    notes: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let t = find_template(repo, cfg, site, collection)?;
    let path = format!("repos/{}/{}/issues", cfg.owner, cfg.name);
    let labels = format!("labels={}", labels(site, collection).join(","));
    let page_arg = format!("page={page}");
    let per_page = format!("per_page={}", issues::PER_PAGE);
    let out = repo.gh(&[
        "api",
        "--method",
        "GET",
        "-H",
        "Accept: application/vnd.github+json",
        &path,
        "-f",
        "state=all",
        "-f",
        &labels,
        "-f",
        "sort=created",
        "-f",
        "direction=asc",
        "-f",
        &per_page,
        "-f",
        &page_arg,
        "--jq",
        issues::JQ,
    ])?;
    if !out.ok {
        return Err(format!("gh api {path} failed: {}", out.stderr.trim()));
    }
    let p = issues::parse_page(&out.stdout)?;
    let mut lines = Vec::new();
    for item in &p.items {
        match issues::row(&t, item) {
            Ok(Some(r)) => lines.push(json::to_string(&obj([("row", r)]))),
            Ok(None) => {}
            Err(e) => notes.push(format!("skipped issue {e}")),
        }
    }
    let last = p.n < issues::PER_PAGE || page >= issues::MAX_PAGE;
    lines.push(if last {
        r#"{"ok":true,"cursor":null,"complete":true}"#.to_string()
    } else {
        json::to_string(&obj([
            ("ok", Value::Bool(true)),
            ("cursor", Value::Str((page + 1).to_string())),
        ]))
    });
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    fn one(line: &str) -> String {
        let (l, _) = handle(line, &env());
        assert_eq!(l.len(), 1);
        l[0].clone()
    }

    #[test]
    fn describe_says_files_and_forms() {
        assert_eq!(one(r#"{"v":1,"op":"describe"}"#), describe());
    }

    #[test]
    fn a_request_with_an_unknown_key_is_refused() {
        assert!(one(r#"{"v":1,"op":"describe","x":1}"#).contains("unknown key"));
        assert!(
            one(r#"{"v":1,"op":"status","site":"chat","copy":"pages","record":null,"token":"x"}"#)
                .contains("unknown key")
        );
    }

    #[test]
    fn a_site_shaped_like_a_path_is_refused() {
        let a = one(r#"{"v":1,"op":"status","site":"../x","copy":"pages","record":null}"#);
        assert!(a.contains(r#""ok":false"#) && a.contains("site"), "{a}");
    }

    #[test]
    fn no_work_folder_answers_ok_false() {
        let a = one(r#"{"v":1,"op":"status","site":"chat","copy":"pages","record":null}"#);
        assert!(a.contains("SITESYNC_PAGES_REPO"), "{a}");
    }

    #[test]
    fn describe_refuses_a_bad_mode_setting() {
        for pairs in [
            vec![("SITESYNC_PAGES_MODE", "actions")],
            vec![("SITESYNC_PAGES_MODE", "workflow")],
            vec![
                ("SITESYNC_PAGES_MODE", "workflow"),
                ("SITESYNC_PAGES_WORKFLOW", "../pages.yml"),
            ],
            vec![
                ("SITESYNC_PAGES_MODE", "workflow"),
                ("SITESYNC_PAGES_WORKFLOW", "pages.yml"),
                ("SITESYNC_PAGES_WAIT", "7200"),
            ],
            vec![
                ("SITESYNC_PAGES_MODE", "workflow"),
                ("SITESYNC_PAGES_WORKFLOW", "pages.yml"),
                ("SITESYNC_PAGES_BRANCH", "gh-pages"),
            ],
        ] {
            let e: BTreeMap<String, String> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            let (l, _) = handle(r#"{"v":1,"op":"describe"}"#, &e);
            assert!(l[0].contains(r#""ok":false"#), "{pairs:?}: {}", l[0]);
            assert!(l[0].contains("SITESYNC_PAGES_"), "{}", l[0]);
        }
        let e: BTreeMap<String, String> = [
            ("SITESYNC_PAGES_MODE", "workflow"),
            ("SITESYNC_PAGES_WORKFLOW", "pages.yml"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert_eq!(handle(r#"{"v":1,"op":"describe"}"#, &e).0, vec![describe()]);
    }

    #[test]
    fn describe_lists_no_ability() {
        assert!(describe().contains(r#""abilities":[]"#));
    }

    #[test]
    fn a_publish_that_asks_for_a_model_is_refused_before_anything_runs() {
        let a = one(
            r#"{"v":1,"op":"publish","site":"chat","copy":"pages","record":null,"dir":"/x","digest":"sha256:0","from":null,"abilities":{"ai":{}}}"#,
        );
        assert!(a.contains(r#""ok":false"#) && a.contains("ai"), "{a}");
        // Refused before the settings are read, so nothing is pushed.
        assert!(!a.contains("SITESYNC_PAGES_REPO"), "{a}");
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"pages","record":null,"abilities":{"upload":{}}}"#,
        );
        assert!(a.contains("upload"), "{a}");
    }

    #[test]
    fn empty_abilities_are_accepted() {
        let a = one(
            r#"{"v":1,"op":"status","site":"chat","copy":"pages","record":null,"abilities":{}}"#,
        );
        // It goes on to read its settings, which this test does not give.
        assert!(a.contains("SITESYNC_PAGES_REPO"), "{a}");
    }

    #[test]
    fn a_long_error_is_cut_to_the_limit() {
        let f = failed(&"é".repeat(5000));
        assert!(f.len() < MAX_ERROR + 40);
    }
}
