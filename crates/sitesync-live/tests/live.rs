//! A live run end to end against stand-ins: the Pages adapter against a
//! local bare repository and a stand-in `gh`, and a stand-in agent adapter
//! for the Claude and ChatGPT copies. Nothing here reaches a network.

use sitesync_live::Env;
use sitesync_live::adapters::{File, PagesEntry, pages_entry};
use sitesync_live::run::{self, Exit, TestOpts};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const FORK: &str = "sam/reading-list";

/// A stand-in for `gh`. It keeps the fork's issues as files under
/// `$HOME/gh`, answers the template from the bare repository's `main`, and
/// fails when `$HOME/gh/fail-<word>` exists for its first argument.
const FAKE_GH: &str = r#"#!/bin/sh
d="$HOME/gh"; mkdir -p "$d"
printf '%s\n' "$*" >> "$d/log"
[ -f "$d/fail-$1" ] && { echo "HTTP 502 for appgprj_fake0000000099" >&2; exit 1; }
case "$1 $2" in
"repo view") echo true ;;
"label list") cat "$d/labels" 2>/dev/null; true ;;
"label create") printf '%s\n' "$3" >> "$d/labels" ;;
"issue create")
  printf '%s' "$6" > "$d/title"
  while [ $# -gt 0 ]; do [ "$1" = "--body-file" ] && cp "$2" "$d/issue-1.md"; shift; done
  echo "https://github.com/sam/reading-list/issues/1" ;;
"issue list") [ -f "$d/issue-1.md" ] && printf '1\t%s\n' "$(cat "$d/title")" ;;
"issue delete") rm -f "$d/issue-1.md"; echo deleted >> "$d/deleted" ;;
"issue close"|"issue edit") ;;
"api -H") git -C "$REMOTE" show main:.github/ISSUE_TEMPLATE/live-test-note.yml ;;
"api "*)
  if [ -f "$d/issue-1.md" ]; then
    jq -Rs '{n:1, items:[{number:1, created_at:"2026-12-14T15:04:01Z", body:., pr:false, uid:1001, login:"reader1"}]}' "$d/issue-1.md"
  else echo '{"n":0,"items":[]}'; fi ;;
*) echo "unexpected gh $*" >&2; exit 1 ;;
esac
"#;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("sitesync-live-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
    d
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

struct World {
    root: PathBuf,
    remote: PathBuf,
    checkout: PathBuf,
    env: Env,
}

fn world(name: &str) -> World {
    let root = temp(name);
    let home = root.join("home");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let remote = root.join("remote.git");
    git(&root, &["init", "--quiet", "--bare", "remote.git"]);
    git(&remote, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    // The fork's main holds the issue form, as the upstream's does.
    let checkout = root.join("checkout");
    fs::create_dir_all(checkout.join(".github/ISSUE_TEMPLATE")).unwrap();
    let form = include_str!("../../../.github/ISSUE_TEMPLATE/live-test-note.yml");
    fs::write(
        checkout.join(".github/ISSUE_TEMPLATE/live-test-note.yml"),
        form,
    )
    .unwrap();
    fs::create_dir_all(checkout.join("site")).unwrap();
    git(&checkout, &["init", "--quiet"]);
    git(&checkout, &["add", "-A"]);
    git(&checkout, &["commit", "--quiet", "-m", "main"]);
    git(
        &checkout,
        &[
            "remote",
            "add",
            "origin",
            &format!("https://github.com/{FORK}.git"),
        ],
    );
    git(
        &checkout,
        &[
            "push",
            "--quiet",
            &remote.display().to_string(),
            "HEAD:refs/heads/main",
        ],
    );
    fs::write(
        bin.join("gh"),
        FAKE_GH.replace("$REMOTE", &remote.display().to_string()),
    )
    .unwrap();
    fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let env = Env {
        home: home.clone(),
        state_home: Some(root.join("state")),
        config_home: Some(root.join("config")),
        path,
        tty: false,
    };
    fs::create_dir_all(env.config_dir()).unwrap();
    fs::set_permissions(env.config_dir(), fs::Permissions::from_mode(0o700)).unwrap();
    World {
        root,
        remote,
        checkout,
        env,
    }
}

impl World {
    fn pages(&self) {
        let mut f = File::empty();
        let program = &real(env!("CARGO_BIN_EXE_sitesync-live-test-pages"));
        let home = self.env.home.display().to_string();
        let work = self.root.join("pages-work").display().to_string();
        let mut e = pages_entry(&PagesEntry {
            program,
            path: &self.env.path,
            home: &home,
            repo: FORK,
            work: &work,
            root_site: None,
            branch: None,
        });
        if let sitesync_sdk::json::Value::Obj(o) = &mut e
            && let Some(sitesync_sdk::json::Value::Obj(env)) = o.get_mut("env")
        {
            env.insert(
                "SITESYNC_PAGES_REMOTE".into(),
                sitesync_sdk::json::Value::Str(self.remote.display().to_string()),
            );
        }
        f.add(&format!("{}/site#pages", self.checkout.display()), e);
        f.write(&self.env.adapters_file()).unwrap();
    }

    fn gh_dir(&self) -> PathBuf {
        self.env.home.join("gh")
    }

    fn start(&self) -> (Exit, Vec<String>) {
        let o = TestOpts {
            hosts: Some(vec!["pages".into()]),
            keep: false,
            full: false,
            yes: true,
        };
        let mut input: &[u8] = b"";
        run::start(&self.env, &self.checkout, &o, &mut input).unwrap()
    }

    fn report(&self) -> String {
        let dir = self.env.state_root().join("reports");
        let mut out = String::new();
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "log") {
                continue;
            }
            out.push_str(&fs::read_to_string(e.path()).unwrap());
        }
        out
    }

    fn log(&self) -> String {
        let dir = self.env.state_root().join("reports");
        let mut out = String::new();
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "log") {
                out.push_str(&fs::read_to_string(e.path()).unwrap());
            }
        }
        out
    }

    fn branches(&self) -> String {
        git(&self.remote, &["branch", "--list", "sitesync-live-*"])
    }
}

/// Record the issue title the stand-in `gh` lists, once the run id is known.
fn title_from(out: &[String]) -> String {
    let run = out
        .iter()
        .find_map(|l| l.strip_prefix("live run "))
        .expect("the run prints its id")
        .trim()
        .to_string();
    format!("[live-test] {run}")
}

#[test]
fn a_pages_run_passes_and_leaves_nothing_behind() {
    let w = world("pages-pass");
    w.pages();
    let (exit, out) = w.start();
    let report = w.report();
    assert!(matches!(exit, Exit::Pass), "{out:?}\n{report}");
    assert!(!title_from(&out).is_empty());
    for step in [
        "prepare",
        "deploy",
        "plan-again",
        "rows",
        "pull",
        "check",
        "pull-again",
        "teardown",
    ] {
        assert!(report.contains(step), "{step} missing from\n{report}");
    }
    assert!(!report.contains("fail"), "{report}");
    // Teardown deleted the issue and the branch.
    assert!(!w.gh_dir().join("issue-1.md").exists());
    assert_eq!(w.branches(), "");
    // Nothing was written into the checkout.
    assert_eq!(git(&w.checkout, &["status", "--porcelain"]), "");
    // The labels the form needs were created once.
    let labels = fs::read_to_string(w.gh_dir().join("labels")).unwrap();
    assert!(labels.contains("site:live-test"), "{labels}");
    assert!(run::leftovers(&w.env).unwrap().is_empty());
}

#[test]
fn a_pages_run_that_fails_to_open_the_issue_still_deletes_the_branch() {
    let w = world("pages-fail-issue");
    w.pages();
    fs::create_dir_all(w.gh_dir()).unwrap();
    fs::write(w.gh_dir().join("fail-issue"), "").unwrap();
    let (exit, out) = w.start();
    let report = w.report();
    assert!(matches!(exit, Exit::Fail), "{out:?}\n{report}");
    assert!(report.contains("host-error"), "{report}");
    // The host error named an id; the report shows only the reason code.
    assert!(!report.contains("appgprj_"), "{report}");
    assert_eq!(w.branches(), "", "the branch was left behind");
}

#[test]
fn a_fork_without_the_issue_form_on_main_fails_with_template_missing() {
    let w = world("pages-no-template");
    w.pages();
    let gh = w.env.home.join("bin/gh");
    let s = fs::read_to_string(&gh)
        .unwrap()
        .replace("git -C", "false && git -C");
    fs::write(&gh, s).unwrap();
    let (exit, _) = w.start();
    let report = w.report();
    assert!(matches!(exit, Exit::Fail));
    assert!(report.contains("template-missing"), "{report}");
    // Nothing was published, so nothing needs removing.
    assert_eq!(w.branches(), "");
}

// ---- the agent copies, with the test acting as the agent ----

use sitesync_sdk::agent;
use sitesync_sdk::json::{self, Value};

const SLUG: &str = "00000000-0000-4000-8000-0000000000c1";
const TEST_SITE: &str = "appgprj_fake0000000001";
const READER: &str = "fakeuser0001";

fn sites_result() -> String {
    format!(
        r#"{{"content":[],"structuredContent":{{"items":[{{"id":"{TEST_SITE}","title":"sitesync live test","status":"active","current_live_url":"https://fake-site-00000001.example.chatgpt.site","current_user_role":"owner","access_mode":"custom","access_policy":{{"allowed_account_user_ids":["fake-user"],"allowed_users":[{{"role":"owner"}}]}}}}],"cursor":null}},"isError":false}}"#
    )
}

fn str_arg(args: &Value, k: &str) -> String {
    match args {
        Value::Obj(o) => match o.get(k) {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// What the stand-in hosts answer, and what each call changes on them.
struct Hosts {
    dir: PathBuf,
    /// A tool whose next call fails, once.
    fail: Option<&'static str>,
    /// Whether the person declines the delete.
    decline_delete: bool,
}

impl Hosts {
    fn answer(&mut self, tool: &str, args: &Value) -> (bool, String) {
        if self.fail == Some(tool) {
            self.fail = None;
            return (false, format!("the host failed for {SLUG}"));
        }
        let read = |f: &str| fs::read_to_string(self.dir.join(f)).unwrap_or_else(|_| "{}".into());
        match tool {
            "get_artifact" if !str_arg(args, "slug").is_empty() => {
                let title = read("claude.title");
                (
                    true,
                    format!(
                        r#"{{"slug":"{}","title":"{title}","read":"owner"}}"#,
                        str_arg(args, "slug")
                    ),
                )
            }
            "read_declaration" => (true, format!(r#"{{"slug":"{}"}}"#, str_arg(args, "slug"))),
            "db_whoami" => (true, format!(r#"{{"uid":"{READER}"}}"#)),
            "db_write" => {
                let Value::Obj(o) = args else { panic!() };
                let Some(Value::Arr(ops)) = o.get("ops") else {
                    panic!()
                };
                let Value::Obj(op) = &ops[0] else { panic!() };
                let Some(Value::Obj(doc)) = op.get("data") else {
                    panic!()
                };
                let mut out = std::collections::BTreeMap::new();
                for (c, rows) in doc {
                    let Value::Arr(rows) = rows else { panic!() };
                    let rows: Vec<Value> = rows
                        .iter()
                        .map(|r| {
                            let Value::Obj(r) = r else { panic!() };
                            let mut fields = r.clone();
                            let id = fields.remove("id").unwrap();
                            json::parse(
                                &format!(
                                    r#"{{"id":{},"at":"2026-12-14T15:04:00Z","author":{{"id":"{READER}","name":null}},"fields":{}}}"#,
                                    json::to_string(&id),
                                    json::to_string(&Value::Obj(fields))
                                ),
                                json::LIMITS,
                            )
                            .unwrap()
                        })
                        .collect();
                    out.insert(c.clone(), Value::Arr(rows));
                }
                fs::write(
                    self.dir.join("claude.rows.json"),
                    json::to_string(&Value::Obj(out)),
                )
                .unwrap();
                (true, "{}".into())
            }
            "db_list" => (true, read("claude.rows.json")),
            "read_database_table_rows" => (true, read("chatgpt.rows.json")),
            "list_sites" => (true, sites_result()),
            "list_artifacts" => (true, r#"{"artifacts":[]}"#.into()),
            "delete_artifact" if self.decline_delete => (false, "The user declined.".into()),
            "delete_artifact" => {
                let _ = fs::remove_file(self.dir.join("claude.digest"));
                let _ = fs::remove_file(self.dir.join("claude.rows.json"));
                (true, "{}".into())
            }
            _ => (true, "{}".into()),
        }
    }
}

/// Carry out an order as an agent would: save a result for each call that
/// has none, then resume. Returns the agent the order named.
fn act(env: &Env, hosts: &mut Hosts, dir: &Path) -> (String, (Exit, Vec<String>)) {
    let who = answer_calls(&env.orders_dir(), hosts, dir);
    let run = agent::read_order(&env.orders_dir(), dir)
        .unwrap()
        .order
        .by
        .run
        .clone()
        .unwrap();
    (who, run::resume(env, dir, &run).unwrap())
}

/// Save a result for each call of the order that has none. Returns the
/// agent the order named.
fn answer_calls(orders: &Path, hosts: &mut Hosts, dir: &Path) -> String {
    let l = agent::read_order(orders, dir).unwrap();
    let shown = agent::show(&l).unwrap();
    let who = str_arg(&shown, "agent");
    let (site_dir, state) = agent::order_site(orders, dir).unwrap();
    let site = sitesync_sdk::site::Site::open(&site_dir)
        .unwrap()
        .with_state(state.as_deref())
        .unwrap();
    let Value::Obj(o) = &shown else { panic!() };
    let Some(Value::Arr(calls)) = o.get("calls") else {
        panic!()
    };
    for (i, c) in calls.iter().enumerate() {
        let Value::Obj(c) = c else { panic!() };
        if c.get("missing") != Some(&Value::Bool(true)) {
            continue;
        }
        let mut tool = str_arg(&Value::Obj(c.clone()), "tool");
        let mut args = c.get("args").cloned().unwrap_or(Value::Null);
        // An agent with the connector makes a Claude operation with its
        // connector tool and arguments.
        if let Some(op) = agent::claude_op(&tool) {
            tool = op.connector.unwrap().to_string();
            if let Value::Obj(a) = &args {
                args = a.get("connector").cloned().unwrap();
            }
        }
        let (ok, out) = hosts.answer(&tool, &args);
        agent::save_result(&site, orders, dir, i + 1, out.as_bytes(), !ok).unwrap();
    }
    who
}

fn agents_world(name: &str) -> (World, Hosts) {
    let w = world(name);
    let host = w.root.join("host");
    fs::create_dir_all(&host).unwrap();
    let program = &real(env!("CARGO_BIN_EXE_sitesync-live-test-adapter"));
    let mut f = File::empty();
    let mut c = sitesync_live::adapters::claude_entry(program, "Reading list");
    let mut g =
        sitesync_live::adapters::chatgpt_entry(program, "appgprj_fake0000000002", "Reading list");
    for e in [&mut c, &mut g] {
        if let Value::Obj(o) = e
            && let Some(Value::Obj(env)) = o.get_mut("env")
        {
            env.insert(
                "SITESYNC_TEST_HOST".into(),
                Value::Str(host.display().to_string()),
            );
        }
    }
    f.add(&format!("{}/site#claude", w.checkout.display()), c);
    f.add(&format!("{}/site#chatgpt", w.checkout.display()), g);
    f.write(&w.env.adapters_file()).unwrap();
    sitesync_live::adapters::Live {
        chatgpt_project: Some(TEST_SITE.into()),
        chatgpt_title: "sitesync live test".into(),
    }
    .write(&w.env.live_file())
    .unwrap();
    (
        w,
        Hosts {
            dir: host,
            fail: None,
            decline_delete: false,
        },
    )
}

/// Run the test over both agent copies, acting as the agent at each stop.
fn drive(w: &World, hosts: &mut Hosts, full: bool) -> (Exit, Vec<String>) {
    let o = TestOpts {
        hosts: Some(vec!["claude".into(), "chatgpt".into()]),
        keep: false,
        full,
        yes: true,
    };
    let mut input: &[u8] = b"";
    let (mut exit, _) = run::start(&w.env, &w.checkout, &o, &mut input).unwrap();
    let mut agents: Vec<String> = Vec::new();
    let mut stops = 0;
    while let Exit::Agent(dir) = &exit {
        let dir = dir.clone();
        stops += 1;
        assert!(stops < 60, "the run did not end");
        let (who, (e, _)) = act(&w.env, hosts, &dir);
        if agents.last() != Some(&who) {
            agents.push(who);
        }
        exit = e;
    }
    (exit, agents)
}

#[test]
fn a_run_over_claude_and_chatgpt_switches_agents_once_and_passes() {
    let (w, mut hosts) = agents_world("agents-pass");
    let (exit, agents) = drive(&w, &mut hosts, false);
    let report = w.report() + &w.log();
    assert!(matches!(exit, Exit::Pass), "{report}");
    assert_eq!(agents, ["claude-code", "codex"], "{report}");
    assert!(report.contains("seeded-by-migration"), "{report}");
    // The artifact was deleted; ids reached the live-id list, not the report.
    assert!(!hosts.dir.join("claude.digest").exists());
    assert!(
        !report.contains(SLUG) && !report.contains(TEST_SITE),
        "{report}"
    );
    let ids = fs::read_to_string(w.env.ids_file()).unwrap();
    assert!(ids.contains(SLUG) && ids.contains(TEST_SITE), "{ids}");
    assert_eq!(git(&w.checkout, &["status", "--porcelain"]), "");
    assert!(run::leftovers(&w.env).unwrap().is_empty());
}

#[test]
fn a_full_run_publishes_twice_and_passes() {
    let (w, mut hosts) = agents_world("agents-full");
    let (exit, _) = drive(&w, &mut hosts, true);
    let report = w.report();
    assert!(matches!(exit, Exit::Pass), "{report}");
    assert!(report.contains("second-publish"), "{report}");
}

#[test]
fn a_failed_rows_write_still_deletes_the_artifact() {
    let (w, mut hosts) = agents_world("agents-fail-write");
    hosts.fail = Some("db_write");
    let (exit, _) = drive(&w, &mut hosts, false);
    let report = w.report();
    assert!(matches!(exit, Exit::Fail), "{report}");
    assert!(report.contains("host-error"), "{report}");
    assert!(!report.contains(SLUG), "{report}");
    assert!(
        !hosts.dir.join("claude.digest").exists(),
        "the artifact was left"
    );
}

#[test]
fn a_declined_delete_leaves_the_run_for_teardown() {
    let (w, mut hosts) = agents_world("agents-declined");
    hosts.decline_delete = true;
    let (exit, _) = drive(&w, &mut hosts, false);
    let report = w.report();
    assert!(matches!(exit, Exit::Fail), "{report}");
    assert!(report.contains("delete-declined"), "{report}");
    let left = run::leftovers(&w.env).unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    // `live:teardown --run` asks again; this time the person agrees.
    hosts.decline_delete = false;
    let run_id = left[0].split(':').next().unwrap().to_string();
    let (mut exit, _) = run::teardown(&w.env, &run_id).unwrap();
    while let Exit::Agent(dir) = &exit {
        let dir = dir.clone();
        exit = act(&w.env, &mut hosts, &dir).1.0;
    }
    assert!(
        !hosts.dir.join("claude.digest").exists(),
        "the artifact was left"
    );
    assert!(run::leftovers(&w.env).unwrap().is_empty());
}

#[test]
fn a_forged_order_naming_another_adapters_file_stops_the_run() {
    let (w, mut hosts) = agents_world("agents-forged-adapters");
    let o = TestOpts {
        hosts: Some(vec!["claude".into()]),
        keep: false,
        full: false,
        yes: true,
    };
    let mut input: &[u8] = b"";
    let (mut exit, _) = run::start(&w.env, &w.checkout, &o, &mut input).unwrap();
    let forged = w.root.join("elsewhere/adapters.json");
    let mut recorded = None;
    let mut stops = 0;
    while let Exit::Agent(dir) = &exit {
        let dir = dir.clone();
        stops += 1;
        assert!(stops < 60, "the run did not end");
        let l = agent::read_order(&w.env.orders_dir(), &dir).unwrap();
        if recorded.is_some() || l.order.command == "harness" {
            exit = act(&w.env, &mut hosts, &dir).1.0;
            continue;
        }
        // The first core order: a repository that holds the state folder
        // rewrites it, and its hash, to name another adapters file.
        answer_calls(&w.env.orders_dir(), &mut hosts, &dir);
        recorded = Some(forge_adapters(&w.env.orders_dir(), &dir, &forged));
        let started = starts(&hosts);
        assert!(started > 0, "the plan started no adapter");
        let run = l.order.by.run.clone().unwrap();
        let (e, _) = run::resume(&w.env, &dir, &run).unwrap();
        assert_eq!(starts(&hosts), started, "an adapter started");
        exit = e;
    }
    let recorded = recorded.expect("the run wrote no core order");
    let report = w.report();
    let log = w.log();
    assert!(matches!(exit, Exit::Fail), "{report}{log}");
    assert!(report.contains("host-error"), "{report}");
    assert!(log.contains(forged.to_str().unwrap()), "{log}");
    assert!(log.contains(&recorded), "{log}");
    assert!(run::leftovers(&w.env).unwrap().is_empty());
}

/// Point an order's `adapters` at `other` and write the matching hash, as
/// someone who can write the state folder could. Returns the path the
/// order named before.
fn forge_adapters(orders: &Path, dir: &Path, other: &Path) -> String {
    use sitesync_sdk::digest::{hex, sha256};
    let p = dir.join("order.json");
    let text = fs::read_to_string(&p).unwrap();
    let v = json::parse(&text, json::LIMITS).unwrap();
    let was = str_arg(&v, "adapters");
    assert!(!was.is_empty(), "{text}");
    let field = |s: &str| format!("\"adapters\":{}", json::to_string(&Value::Str(s.into())));
    assert!(text.contains(&field(&was)), "{text}");
    let text = text.replace(&field(&was), &field(other.to_str().unwrap()));
    fs::write(&p, &text).unwrap();
    let hash = orders.join(dir.file_name().unwrap());
    fs::write(hash, format!("sha256:{}\n", hex(&sha256(text.as_bytes())))).unwrap();
    was
}

/// How many times the stand-in agent adapter has started.
fn starts(hosts: &Hosts) -> usize {
    fs::read_to_string(hosts.dir.join("starts"))
        .unwrap_or_default()
        .lines()
        .count()
}

/// A test program by its real path: the core refuses a program path that
/// passes through a symbolic link, and a build folder may be one.
fn real(p: &str) -> String {
    fs::canonicalize(p).unwrap().display().to_string()
}
