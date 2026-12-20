//! The adapter protocol, plan, apply, pull and the agent step, driven
//! through the scripted fake adapter. Each test name says what an adapter,
//! a checkout or an agent tries and what must happen.

use sitesync_sdk::digest::digest_folder;
use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

/// The order-hash folder's state home for this test program: under the
/// target's temp folder, at its real path, never the person's own.
fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-adapters");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
}

/// The folder where sitesync keeps work order hashes in these tests.
#[allow(dead_code)]
fn orders_dir() -> PathBuf {
    state_home().join("sitesync").join("orders")
}

/// `sitesync`, run with this test program's `XDG_STATE_HOME`.
fn sitesync() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sitesync"));
    c.env("XDG_STATE_HOME", state_home());
    c
}

const MANIFEST: &str = r#"{
  "site": "reading-list",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "chatgpt": "write", "pages": {"form": "comment"}}
    },
    "ratings": {
      "kind": "state", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true}, "stars": {"type": "int", "min": 1, "max": 5}},
      "on": {"claude": "write", "chatgpt": "write", "pages": {"link": "chatgpt", "reason": "A form cannot change a row."}}
    },
    "secrets": {
      "kind": "append", "reach": "host",
      "fields": {"k": {"type": "text"}},
      "on": {"claude": "write", "chatgpt": {"link": "claude", "reason": "Kept on Claude."}, "pages": {"link": "claude", "reason": "Kept on Claude."}}
    }
  }
}"#;

const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"limits":{"bytes":20971520}}"#;
const COPIES: [&str; 3] = ["claude", "chatgpt", "pages"];
/// The fake adapter, by its real path: the core refuses a program path
/// that passes through a symbolic link, and a target folder may be one.
fn fake() -> String {
    fs::canonicalize(env!("CARGO_BIN_EXE_sitesync-fake-adapter"))
        .unwrap()
        .display()
        .to_string()
}

fn parse(s: &str) -> Value {
    json::parse(s, json::LIMITS).unwrap()
}

fn set(mut v: Value, k: &str, x: Value) -> Value {
    if let Value::Obj(o) = &mut v {
        o.insert(k.into(), x);
    }
    v
}

/// A rule of the fake adapter's script.
fn rule(when: &str, lines: &[&str]) -> Value {
    let v = parse(r#"{}"#);
    let v = set(v, "when", parse(when));
    set(
        v,
        "lines",
        Value::Arr(lines.iter().map(|l| Value::Str(l.to_string())).collect()),
    )
}

fn live(d: &str, copy: &str) -> String {
    format!(
        r#"{{"ok":true,"live":"{d}","address":"https://example.test/{copy}","host_id":"{copy}-1"}}"#
    )
}

fn private(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

struct T {
    repo: PathBuf,
    site: PathBuf,
    cfg: PathBuf,
}

impl T {
    /// A repository with the site in `site/`, one commit on `main`, and a
    /// folder outside the repository for the adapters file and the fake
    /// adapter's script, log and state.
    fn new(name: &str) -> T {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("adapters")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        // The real path: a target folder may sit behind a symbolic link.
        let root = fs::canonicalize(&root).unwrap();
        let (repo, cfg) = (root.join("repo"), root.join("cfg"));
        let site = repo.join("site");
        fs::create_dir_all(site.join("data")).unwrap();
        fs::create_dir_all(&cfg).unwrap();
        private(&cfg, 0o755);
        fs::write(site.join("sitesync.json"), MANIFEST).unwrap();
        fs::write(repo.join(".gitignore"), "dist/\n").unwrap();
        let t = T { repo, site, cfg };
        t.git(&["init", "--quiet", "--initial-branch=main"]);
        t.commit("start");
        t.adapters(None);
        t.script(vec![]);
        t
    }

    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .current_dir(&self.repo)
            .args([
                "-c",
                "user.name=sitesync-test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", msg]);
    }

    fn adapters_path(&self) -> PathBuf {
        self.cfg.join("adapters.json")
    }

    /// Write the adapters file: every copy runs the fake adapter, unless
    /// `raw` gives the whole file.
    fn adapters(&self, raw: Option<&str>) {
        let env = format!(
            r#"{{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{0}/script.json", "SITESYNC_FAKE_LOG": "{0}/log.jsonl", "SITESYNC_FAKE_STATE": "{0}/state"}}"#,
            self.cfg.display()
        );
        let fake = fake();
        let entry = format!(
            r#"{{"program": "{fake}", "env": {env}, "tools": {{"read": ["get_artifact", "db_list"], "write": ["publish_files"]}}}}"#
        );
        let body = raw.map(str::to_string).unwrap_or_else(|| {
            format!(
                r#"{{"v": 1, "adapters": {{"claude": {entry}, "chatgpt": {entry}, "pages": {entry}}}}}"#
            )
        });
        let p = self.adapters_path();
        fs::write(&p, body).unwrap();
        private(&p, 0o644);
    }

    fn fake_env(&self) -> String {
        format!(
            r#"{{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{0}/script.json", "SITESYNC_FAKE_LOG": "{0}/log.jsonl", "SITESYNC_FAKE_STATE": "{0}/state"}}"#,
            self.cfg.display()
        )
    }

    /// Write the script. A describe rule is added at the end.
    fn script(&self, mut rules: Vec<Value>) {
        rules.push(rule(r#"{"op":"describe"}"#, &[DESCRIBE]));
        let v = set(parse("{}"), "rules", Value::Arr(rules));
        fs::write(self.cfg.join("script.json"), json::to_string(&v)).unwrap();
    }

    fn set_state(&self, s: &str) {
        fs::write(self.cfg.join("state"), s).unwrap();
    }

    /// The requests the fake adapter received, describe left out.
    fn requests(&self) -> Vec<Value> {
        fs::read_to_string(self.cfg.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| match parse(l) {
                Value::Obj(mut o) => o.remove("request").unwrap(),
                _ => panic!(),
            })
            .filter(|r| get(r, "op") != "describe")
            .collect()
    }

    fn log_lines(&self) -> Vec<Value> {
        fs::read_to_string(self.cfg.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(parse)
            .collect()
    }

    fn clear_log(&self) {
        let _ = fs::remove_file(self.cfg.join("log.jsonl"));
    }

    /// Write a copy's build and return its digest.
    fn dist(&self, copy: &str, body: &str) -> String {
        let d = self.site.join("dist").join(copy);
        fs::create_dir_all(d.join("assets")).unwrap();
        fs::write(d.join("index.html"), format!("<p>{body}</p>")).unwrap();
        fs::write(d.join("assets").join("app.js"), "console.log(1)").unwrap();
        digest_folder(&d).unwrap().digest
    }

    fn run(&self, args: &[&str]) -> Output {
        sitesync()
            .current_dir(&self.site)
            .args(args)
            .output()
            .unwrap()
    }

    /// Run a command with this test's adapters file.
    fn with(&self, args: &[&str]) -> Output {
        let a = self.adapters_path();
        let mut v: Vec<&str> = args.to_vec();
        v.extend(["--adapters", a.to_str().unwrap()]);
        self.run(&v)
    }

    fn rows(&self, c: &str) -> String {
        fs::read_to_string(self.site.join("data").join(format!("{c}.jsonl"))).unwrap_or_default()
    }

    fn record(&self, copy: &str) -> Option<String> {
        fs::read_to_string(self.site.join("records").join(format!("{copy}.json"))).ok()
    }

    fn plan_file(&self) -> PathBuf {
        self.site.join(".sitesync").join("plan.json")
    }
}

fn get(v: &Value, k: &str) -> String {
    match v {
        Value::Obj(o) => match o.get(k) {
            Some(Value::Str(s)) => s.clone(),
            Some(x) => json::to_string(x),
            None => String::new(),
        },
        _ => String::new(),
    }
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// The order folder named on the last line of an exit-4 run.
fn order_of(o: &Output) -> String {
    assert_eq!(code(o), 4, "{}", out(o));
    let text = String::from_utf8_lossy(&o.stdout);
    let last = text.lines().last().unwrap();
    get(&parse(last), "order")
}

/// Every copy shows `digests[i]`.
fn status_rules(digests: &[(&str, &str)]) -> Vec<Value> {
    digests
        .iter()
        .map(|(copy, d)| {
            let line = if d.is_empty() {
                r#"{"ok":true,"live":null}"#.to_string()
            } else {
                live(d, copy)
            };
            rule(&format!(r#"{{"op":"status","copy":"{copy}"}}"#), &[&line])
        })
        .collect()
}

// ---------- 2.1, 2.2: answers through the fake adapter ----------

#[test]
fn every_request_goes_through_the_fake_adapter_with_site_copy_and_record() {
    let t = T::new("every-request");
    let d = t.dist("claude", "a");
    for c in ["chatgpt", "pages"] {
        t.dist(c, "a");
    }
    let mut rules = vec![rule(
        r#"{"op":"publish"}"#,
        &[r#"{"ok":true,"address":"https://example.test/claude","host_id":"claude-1"}"#],
    )];
    rules[0] = set(
        rules[0].clone(),
        "then_state",
        Value::Str("published".into()),
    );
    let mut after = rule(r#"{"op":"status","copy":"claude"}"#, &[&live(&d, "claude")]);
    after = set(after, "if_state", Value::Str("published".into()));
    rules.push(after);
    rules.push(rule(
        r#"{"op":"status","copy":"claude"}"#,
        &[r#"{"ok":true,"live":null}"#],
    ));
    rules.extend(status_rules(&[("chatgpt", &d), ("pages", &d)]));
    // chatgpt and pages show another digest than their builds? They show
    // `d`, and their builds are the same files, so they have the same digest.
    rules.push(rule(
        r#"{"op":"pull"}"#,
        &[r#"{"ok":true,"cursor":null,"complete":true}"#],
    ));
    t.script(rules);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let o = t.with(&[
        "apply",
        t.plan_file().to_str().unwrap(),
        "--default-branch",
        "main",
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    t.git(&["switch", "--quiet", "-c", "rows"]);
    let o = t.with(&["pull", "--from", "claude", "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let all: Vec<Value> = t.log_lines();
    let ops: Vec<String> = all
        .iter()
        .map(|l| match l {
            Value::Obj(o) => get(&o["request"], "op"),
            _ => panic!(),
        })
        .collect();
    for op in ["describe", "status", "publish", "pull"] {
        assert!(ops.iter().any(|o| o == op), "no {op} request in {ops:?}");
    }
    for r in t.requests() {
        assert_eq!(get(&r, "site"), "reading-list");
        assert!(COPIES.contains(&get(&r, "copy").as_str()));
        let Value::Obj(o) = &r else { panic!() };
        assert!(
            o.contains_key("record"),
            "a request without record: {}",
            json::to_string(&r)
        );
    }
    let publish = t
        .requests()
        .into_iter()
        .find(|r| get(r, "op") == "publish")
        .unwrap();
    assert_eq!(get(&publish, "digest"), d);
    assert_eq!(get(&publish, "from"), "null");
    assert!(get(&publish, "dir").ends_with(".sitesync/stage/claude"));
}

fn plan_with_status(name: &str, lines: &[&str]) -> (T, Output) {
    let t = T::new(name);
    for c in COPIES {
        t.dist(c, "a");
    }
    let mut rules = vec![rule(r#"{"op":"status","copy":"claude"}"#, lines)];
    let d = digest_folder(&t.site.join("dist/chatgpt")).unwrap().digest;
    rules.extend(status_rules(&[("chatgpt", &d), ("pages", &d)]));
    t.script(rules);
    let o = t.with(&["plan"]);
    (t, o)
}

#[test]
fn hostile_answers_are_refused_whole() {
    let d = format!("sha256:{}", "a".repeat(64));
    let deep = format!(
        r#"{{"ok":true,"live":null,"x":{}1{}}}"#,
        "[".repeat(40),
        "]".repeat(40)
    );
    let cases: Vec<(&str, Vec<String>)> = vec![
        (
            "unknown key",
            vec![format!(
                r#"{{"ok":true,"live":"{d}","address":"https://example.test/a","host_id":"a1","token":"x"}}"#
            )],
        ),
        ("nesting over 32", vec![deep]),
        ("no ok line", vec![]),
        (
            "two ok lines",
            vec![
                r#"{"ok":true,"live":null}"#.into(),
                r#"{"ok":true,"live":null}"#.into(),
            ],
        ),
        (
            "output after ok",
            vec![r#"{"ok":true,"live":null}"#.into(), "hello".into()],
        ),
        ("not JSON", vec!["live: none".into()]),
        (
            "signed URL in address",
            vec![format!(
                r#"{{"ok":true,"live":"{d}","address":"https://example.test/a?sig=abc","host_id":"a1"}}"#
            )],
        ),
        (
            "fragment in address",
            vec![format!(
                r#"{{"ok":true,"live":"{d}","address":"https://example.test/a#t=1","host_id":"a1"}}"#
            )],
        ),
        (
            "user in address",
            vec![format!(
                r#"{{"ok":true,"live":"{d}","address":"https://me:pw@example.test/a","host_id":"a1"}}"#
            )],
        ),
        (
            "plain http address",
            vec![format!(
                r#"{{"ok":true,"live":"{d}","address":"http://example.test/a","host_id":"a1"}}"#
            )],
        ),
        (
            "host id with a slash",
            vec![format!(
                r#"{{"ok":true,"live":"{d}","address":"https://example.test/a","host_id":"../a"}}"#
            )],
        ),
        (
            "row in a status answer",
            vec![
                r#"{"row":{"id":"1"}}"#.into(),
                r#"{"ok":true,"live":null}"#.into(),
            ],
        ),
    ];
    for (n, (what, lines)) in cases.iter().enumerate() {
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (t, o) = plan_with_status(&format!("hostile-{n}"), &refs);
        assert_eq!(code(&o), 2, "{what}: {}", out(&o));
        assert!(!t.plan_file().exists(), "{what}: a plan was written");
    }
}

#[test]
fn unknown_key_in_a_publish_answer_is_reported_and_no_record_is_written() {
    let t = T::new("publish-token");
    for c in COPIES {
        t.dist(c, "a");
    }
    let d = digest_folder(&t.site.join("dist/claude")).unwrap().digest;
    let mut rules = vec![rule(
        r#"{"op":"publish"}"#,
        &[r#"{"ok":true,"address":"https://example.test","host_id":"a1","token":"x"}"#],
    )];
    rules.extend(status_rules(&[
        ("claude", ""),
        ("chatgpt", &d),
        ("pages", &d),
    ]));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = t.with(&[
        "apply",
        t.plan_file().to_str().unwrap(),
        "--default-branch",
        "main",
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("token"), "{}", out(&o));
    assert!(t.record("claude").is_none());
}

#[test]
fn an_answer_line_over_16_mib_is_refused() {
    let t = T::new("long-line");
    for c in COPIES {
        t.dist(c, "a");
    }
    let r = set(
        parse(r#"{"when":{"op":"status"}}"#),
        "long_line",
        Value::Int(17 << 20),
    );
    t.script(vec![r]);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("over"), "{}", out(&o));
}

#[test]
fn an_adapter_that_never_answers_is_stopped_after_the_time_limit() {
    let t = T::new("hang");
    for c in COPIES {
        t.dist(c, "a");
    }
    let r = set(
        parse(r#"{"when":{"op":"status"}}"#),
        "hang",
        Value::Bool(true),
    );
    t.script(vec![r]);
    let start = Instant::now();
    let o = t.with(&["plan", "--adapter-timeout", "1"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(start.elapsed().as_secs() < 30, "took {:?}", start.elapsed());
    assert!(
        out(&o).contains("no answer within 1 seconds"),
        "{}",
        out(&o)
    );
}

#[test]
fn an_adapter_that_exits_non_zero_fails_and_its_escape_sequences_are_not_printed() {
    let t = T::new("non-zero");
    for c in COPIES {
        t.dist(c, "a");
    }
    let mut r = rule(r#"{"op":"status"}"#, &[r#"{"ok":true,"live":null}"#]);
    r = set(r, "exit", Value::Int(3));
    r = set(
        r,
        "stderr",
        Value::Str("bad\u{1b}]0;owned\u{7}\u{1b}[31m red \u{202e}gnp.exe\u{9b}2J".into()),
    );
    t.script(vec![r]);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let text = out(&o);
    assert!(text.contains("exited with 3"), "{text}");
    assert!(text.contains("bad"), "{text}");
    for bad in ['\u{1b}', '\u{7}', '\u{202e}', '\u{9b}'] {
        assert!(
            !text.contains(bad),
            "{bad:?} reached the terminal: {text:?}"
        );
    }
}

#[test]
fn an_error_answer_is_printed_without_escape_sequences() {
    let (_, o) = plan_with_status(
        "error-answer",
        &["{\"ok\":false,\"error\":\"host down \\u001b[2J\\u202eevil\"}"],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    let text = out(&o);
    assert!(text.contains("host down"), "{text}");
    assert!(
        !text.contains('\u{1b}') && !text.contains('\u{202e}'),
        "{text:?}"
    );
}

#[test]
fn an_adapter_with_no_version_in_common_is_refused() {
    let t = T::new("versions");
    for c in COPIES {
        t.dist(c, "a");
    }
    t.script(vec![rule(
        r#"{"op":"describe"}"#,
        &[r#"{"ok":true,"versions":[7],"publish":"files","access":[],"agent":false}"#],
    )]);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("versions"), "{}", out(&o));
}

// ---------- 3.1: which program runs ----------

#[test]
fn the_adapter_sees_only_its_entrys_environment_and_starts_outside_the_checkout() {
    let t = T::new("environment");
    for c in COPIES {
        t.dist(c, "a");
    }
    t.script(status_rules(&[
        ("claude", ""),
        ("chatgpt", ""),
        ("pages", ""),
    ]));
    let a = t.adapters_path();
    let o = sitesync()
        .current_dir(&t.site)
        .env("GH_TOKEN", "secret-token-value")
        .env("GIT_DIR", "/nowhere")
        .args(["plan", "--adapters", a.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    let want = parse(&t.fake_env());
    for line in t.log_lines() {
        let Value::Obj(l) = line else { panic!() };
        assert_eq!(l["env"], want, "the adapter's environment");
        assert_eq!(get(&Value::Obj(l.clone()), "cwd"), "/");
    }
}

fn refused_adapters(t: &T, args: &[&str]) -> String {
    let o = t.run(args);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(t.log_lines().is_empty(), "an adapter ran");
    out(&o)
}

#[test]
fn an_adapters_file_inside_the_working_tree_is_refused() {
    let t = T::new("file-in-tree");
    let inside = t.repo.join("adapters.json");
    fs::copy(t.adapters_path(), &inside).unwrap();
    let e = refused_adapters(&t, &["plan", "--adapters", inside.to_str().unwrap()]);
    assert!(e.contains("inside the working tree"), "{e}");
}

#[test]
fn an_adapters_file_behind_a_symbolic_link_is_refused() {
    let t = T::new("file-link");
    let link = t.cfg.join("link.json");
    std::os::unix::fs::symlink(t.adapters_path(), &link).unwrap();
    let e = refused_adapters(&t, &["plan", "--adapters", link.to_str().unwrap()]);
    assert!(e.contains("symbolic link"), "{e}");
}

#[test]
fn an_adapters_file_others_can_write_is_refused() {
    let t = T::new("file-writable");
    private(&t.adapters_path(), 0o666);
    let e = refused_adapters(
        &t,
        &["plan", "--adapters", t.adapters_path().to_str().unwrap()],
    );
    assert!(e.contains("other than its owner"), "{e}");
}

#[test]
fn a_write_tool_also_listed_as_a_read_tool_is_refused() {
    let t = T::new("tool-both");
    let entry = format!(
        r#"{{"program": "{}", "env": {}, "tools": {{"read": ["get_artifact", "publish_files"], "write": ["publish_files"]}}}}"#,
        fake(),
        t.fake_env()
    );
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{"claude": {entry}, "chatgpt": {entry}, "pages": {entry}}}}}"#
    )));
    let e = refused_adapters(
        &t,
        &["plan", "--adapters", t.adapters_path().to_str().unwrap()],
    );
    assert!(e.contains("in both read and write"), "{e}");
}

#[test]
fn tool_in_write_and_restore_is_refused() {
    let t = T::new("tool-write-restore");
    let entry = format!(
        r#"{{"program": "{}", "env": {}, "tools": {{"read": ["get_artifact"], "write": ["publish_files", "db_write"], "restore": ["db_write"]}}}}"#,
        fake(),
        t.fake_env()
    );
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{"claude": {entry}, "chatgpt": {entry}, "pages": {entry}}}}}"#
    )));
    let e = refused_adapters(
        &t,
        &["plan", "--adapters", t.adapters_path().to_str().unwrap()],
    );
    assert!(e.contains("in both write and restore"), "{e}");
}

#[test]
fn a_restore_tool_also_listed_as_a_read_tool_is_refused() {
    let t = T::new("tool-read-restore");
    let entry = format!(
        r#"{{"program": "{}", "env": {}, "tools": {{"read": ["get_artifact", "db_write"], "restore": ["db_write"]}}}}"#,
        fake(),
        t.fake_env()
    );
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{"claude": {entry}, "chatgpt": {entry}, "pages": {entry}}}}}"#
    )));
    let e = refused_adapters(
        &t,
        &["plan", "--adapters", t.adapters_path().to_str().unwrap()],
    );
    assert!(e.contains("in both read and restore"), "{e}");
}

#[test]
fn an_adapters_file_given_as_a_relative_path_is_refused() {
    let t = T::new("file-relative");
    let e = refused_adapters(&t, &["plan", "--adapters", "../../cfg/adapters.json"]);
    assert!(e.contains("not an absolute path"), "{e}");
}

fn with_program(t: &T, program: &str) -> String {
    let env = t.fake_env();
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{"claude": {{"program": "{program}", "env": {env}}}}}}}"#
    )));
    refused_adapters(
        t,
        &["plan", "--adapters", t.adapters_path().to_str().unwrap()],
    )
}

#[test]
fn an_adapter_program_inside_the_working_tree_is_refused() {
    let t = T::new("program-in-tree");
    let p = t.repo.join("adapter");
    fs::copy(fake(), &p).unwrap();
    let e = with_program(&t, p.to_str().unwrap());
    assert!(e.contains("inside the working tree"), "{e}");
}

#[test]
fn an_adapter_program_behind_a_symbolic_link_is_refused() {
    let t = T::new("program-link");
    let p = t.cfg.join("adapter");
    std::os::unix::fs::symlink(fake(), &p).unwrap();
    let e = with_program(&t, p.to_str().unwrap());
    assert!(e.contains("symbolic link"), "{e}");
}

#[test]
fn an_adapter_program_given_as_a_relative_path_or_a_command_name_is_refused() {
    let t = T::new("program-relative");
    let e = with_program(&t, "sitesync-fake-adapter");
    assert!(e.contains("not an absolute path"), "{e}");
}

#[test]
fn an_adapter_program_others_can_write_is_refused() {
    let t = T::new("program-writable");
    let p = t.cfg.join("adapter");
    fs::copy(fake(), &p).unwrap();
    private(&p, 0o777);
    let e = with_program(&t, p.to_str().unwrap());
    assert!(e.contains("other than its owner"), "{e}");
}

#[test]
fn a_site_folder_entry_overrides_the_copy_entry_and_a_manifest_cannot_choose_a_program() {
    let t = T::new("override");
    for c in COPIES {
        t.dist(c, "a");
    }
    // The manifest cannot hold a program key at all.
    let mut m = MANIFEST.replace(
        r#""site": "reading-list","#,
        r#""site": "reading-list", "adapters": {"claude": "/bin/sh"},"#,
    );
    fs::write(t.site.join("sitesync.json"), &m).unwrap();
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    m = MANIFEST.to_string();
    fs::write(t.site.join("sitesync.json"), &m).unwrap();
    t.commit("manifest");
    let env = t.fake_env();
    let fake = fake();
    let other = env.replace("/state\"", "/state\", \"WHICH\": \"site\"");
    let site = fs::canonicalize(&t.site).unwrap();
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{
            "claude": {{"program": "{fake}", "env": {env}}},
            "chatgpt": {{"program": "{fake}", "env": {env}}},
            "pages": {{"program": "{fake}", "env": {env}}},
            "{}#claude": {{"program": "{fake}", "env": {other}}}
        }}}}"#,
        site.display()
    )));
    t.script(status_rules(&[
        ("claude", ""),
        ("chatgpt", ""),
        ("pages", ""),
    ]));
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    for line in t.log_lines() {
        let Value::Obj(l) = &line else { panic!() };
        let copy = get(&l["request"], "copy");
        let which = get(&l["env"], "WHICH");
        if copy == "claude" {
            assert_eq!(which, "site");
        } else if !copy.is_empty() {
            assert_eq!(which, "");
        }
    }
}

// ---------- 5.1: records and check ----------

#[test]
fn check_fails_a_record_with_an_unknown_key() {
    let t = T::new("record-token");
    fs::create_dir_all(t.site.join("records")).unwrap();
    let r = format!(
        r#"{{"v":1,"site":"reading-list","copy":"claude","address":"https://example.test/a","host_id":"a1","digest":"sha256:{}","commit":"{}","token":"x"}}"#,
        "a".repeat(64),
        "b".repeat(40)
    );
    fs::write(t.site.join("records/claude.json"), r).unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("unknown key \"token\""), "{}", out(&o));
}

#[test]
fn check_passes_a_site_with_no_records_and_starts_no_adapter_without_the_flag() {
    let t = T::new("check-offline");
    // An adapters file where check would find it, if it looked.
    let xdg = t.cfg.join("xdg");
    fs::create_dir_all(xdg.join("sitesync")).unwrap();
    fs::copy(t.adapters_path(), xdg.join("sitesync/adapters.json")).unwrap();
    let o = sitesync()
        .current_dir(&t.site)
        .env("XDG_CONFIG_HOME", &xdg)
        .arg("check")
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.log_lines().is_empty(), "check started an adapter");
}

#[test]
fn check_with_adapters_compares_the_manifest_with_what_each_adapter_supports() {
    let t = T::new("check-adapters");
    t.script(vec![rule(
        r#"{"op":"describe"}"#,
        &[r#"{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":false}"#],
    )]);
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("comments: the manifest gives pages form access"),
        "{}",
        out(&o)
    );
}

// ---------- 6.1: plan ----------

#[test]
fn plan_with_nothing_to_do_prints_nothing_and_exits_0() {
    let t = T::new("plan-nothing");
    let d = t.dist("claude", "a");
    for c in ["chatgpt", "pages"] {
        t.dist(c, "a");
    }
    t.script(status_rules(&[
        ("claude", &d),
        ("chatgpt", &d),
        ("pages", &d),
    ]));
    for c in COPIES {
        fs::create_dir_all(t.site.join("records")).unwrap();
        let r = format!(
            r#"{{"address":"https://example.test/{c}","commit":"{}","copy":"{c}","digest":"{d}","host_id":"{c}-1","site":"reading-list","v":1}}"#,
            "b".repeat(40)
        );
        fs::write(t.site.join(format!("records/{c}.json")), r + "\n").unwrap();
    }
    t.commit("records");
    let o = t.with(&["plan", "--detailed-exitcode"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(o.stdout.is_empty(), "{}", out(&o));
    let plan = parse(fs::read_to_string(t.plan_file()).unwrap().trim());
    assert_eq!(get(&plan, "steps"), "[]");
    // Nothing was published.
    assert!(t.requests().iter().all(|r| get(r, "op") == "status"));
}

#[test]
fn plan_lists_a_changed_copy_and_a_missing_copy_and_exits_3_only_when_asked() {
    let t = T::new("plan-steps");
    let old = format!("sha256:{}", "c".repeat(64));
    let d = t.dist("claude", "a");
    for c in ["chatgpt", "pages"] {
        t.dist(c, "a");
    }
    t.script(status_rules(&[
        ("claude", &old),
        ("chatgpt", ""),
        ("pages", &d),
    ]));
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let o = t.with(&["plan", "--detailed-exitcode"]);
    assert_eq!(code(&o), 3, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains(&format!("claude: publish {old} -> {d}")),
        "{text}"
    );
    assert!(
        text.contains(&format!("chatgpt: publish (no copy) -> {d}")),
        "{text}"
    );
    assert!(text.contains(&format!("pages: record {d}")), "{text}");
    assert!(
        text.contains(&fake()),
        "plan prints each adapter's path: {text}"
    );
    let plan = parse(fs::read_to_string(t.plan_file()).unwrap().trim());
    let pulls = get(&plan, "pulls");
    assert!(
        pulls.contains(r#"{"collections":["comments"],"copy":"pages"}"#),
        "{pulls}"
    );
}

#[test]
fn plan_stops_on_a_host_it_cannot_reach() {
    let (t, o) = plan_with_status(
        "plan-unreachable",
        &[r#"{"ok":false,"error":"cannot reach the host"}"#],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("cannot reach the host"));
    assert!(!t.plan_file().exists());
}

#[test]
fn plan_refuses_uncommitted_changes() {
    let t = T::new("plan-dirty");
    for c in COPIES {
        t.dist(c, "a");
    }
    fs::write(t.site.join("data/comments.jsonl"), "").unwrap();
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted changes"), "{}", out(&o));
}

#[test]
fn plan_refuses_a_build_that_holds_a_symbolic_link_and_names_it() {
    let t = T::new("plan-link");
    for c in COPIES {
        t.dist(c, "a");
    }
    std::os::unix::fs::symlink("/etc/hosts", t.site.join("dist/pages/notes.txt")).unwrap();
    t.script(status_rules(&[
        ("claude", ""),
        ("chatgpt", ""),
        ("pages", ""),
    ]));
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("notes.txt"), "{}", out(&o));
}

// ---------- 6.2: apply ----------

/// A site where claude needs a publish and the other copies show their
/// build with fresh records. The fake publishes by moving its state to
/// "published", after which claude's status shows the build.
fn publishable(name: &str) -> (T, String) {
    let t = T::new(name);
    let d = t.dist("claude", "a");
    for c in ["chatgpt", "pages"] {
        t.dist(c, "a");
        fs::create_dir_all(t.site.join("records")).unwrap();
        let r = format!(
            r#"{{"address":"https://example.test/{c}","commit":"{}","copy":"{c}","digest":"{d}","host_id":"{c}-1","site":"reading-list","v":1}}"#,
            "b".repeat(40)
        );
        fs::write(t.site.join(format!("records/{c}.json")), r + "\n").unwrap();
    }
    t.commit("records");
    t.script(publish_rules(&d, false));
    (t, d)
}

fn publish_rules(d: &str, fail_after: bool) -> Vec<Value> {
    let mut rules = Vec::new();
    let mut p = rule(
        r#"{"op":"publish"}"#,
        &[r#"{"ok":true,"address":"https://example.test/claude","host_id":"claude-1"}"#],
    );
    p = set(p, "then_state", Value::Str("published".into()));
    rules.push(p);
    let after = if fail_after {
        set(
            rule(
                r#"{"op":"status","copy":"claude"}"#,
                &[r#"{"ok":false,"error":"timed out"}"#],
            ),
            "if_state",
            Value::Str("published".into()),
        )
    } else {
        set(
            rule(r#"{"op":"status","copy":"claude"}"#, &[&live(d, "claude")]),
            "if_state",
            Value::Str("published".into()),
        )
    };
    rules.push(after);
    rules.push(set(
        rule(r#"{"op":"status","copy":"claude"}"#, &[&live(d, "claude")]),
        "if_state",
        Value::Str("recovered".into()),
    ));
    rules.push(rule(
        r#"{"op":"status","copy":"claude"}"#,
        &[r#"{"ok":true,"live":null}"#],
    ));
    rules.extend(status_rules(&[("chatgpt", d), ("pages", d)]));
    rules
}

fn apply(t: &T) -> Output {
    t.with(&[
        "apply",
        t.plan_file().to_str().unwrap(),
        "--default-branch",
        "main",
    ])
}

fn publishes(t: &T) -> usize {
    t.requests()
        .iter()
        .filter(|r| get(r, "op") == "publish")
        .count()
}

#[test]
fn apply_publishes_writes_the_record_and_a_second_apply_publishes_nothing() {
    let (t, d) = publishable("apply-twice");
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("records/claude.json"), "{}", out(&o));
    let rec = t.record("claude").unwrap();
    assert!(rec.contains(&d) && rec.contains("claude-1"), "{rec}");
    assert_eq!(publishes(&t), 1);
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(publishes(&t), 1, "the second apply published again");
    assert_eq!(t.record("claude").unwrap(), rec);
    // The record is left for the caller to commit.
    assert!(
        t.git(&["status", "--porcelain"])
            .contains("site/records/claude.json")
    );
}

#[test]
fn apply_refuses_a_plan_made_before_the_latest_commit() {
    let (t, _) = publishable("apply-stale");
    assert_eq!(code(&t.with(&["plan"])), 0);
    fs::write(t.site.join("notes.txt"), "later").unwrap();
    t.commit("later");
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("run plan again"), "{}", out(&o));
    assert_eq!(publishes(&t), 0);
}

#[test]
fn apply_refuses_a_build_that_changed_after_the_plan() {
    let (t, _) = publishable("apply-build-changed");
    assert_eq!(code(&t.with(&["plan"])), 0);
    fs::write(t.site.join("dist/claude/index.html"), "<p>changed</p>").unwrap();
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("changed after the plan"), "{}", out(&o));
    assert_eq!(publishes(&t), 0);
}

#[test]
fn apply_refuses_uncommitted_changes_other_than_its_records() {
    let (t, _) = publishable("apply-dirty");
    assert_eq!(code(&t.with(&["plan"])), 0);
    fs::write(t.site.join("data/comments.jsonl"), "").unwrap();
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted changes"), "{}", out(&o));
}

#[test]
fn apply_refuses_a_head_that_is_not_the_default_branchs_tip() {
    let (t, _) = publishable("apply-branch");
    t.git(&["switch", "--quiet", "-c", "feature"]);
    fs::write(t.site.join("notes.txt"), "feature").unwrap();
    t.commit("feature");
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("default branch"), "{}", out(&o));
    // With no --default-branch and no origin/HEAD, apply refuses too.
    let o = t.with(&["apply", t.plan_file().to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("--default-branch"), "{}", out(&o));
    assert_eq!(publishes(&t), 0);
}

#[test]
fn apply_on_a_detached_head_at_the_default_branchs_tip_goes_through() {
    let (t, _) = publishable("apply-detached");
    let head = t.git(&["rev-parse", "HEAD"]);
    t.git(&["update-ref", "refs/remotes/origin/main", &head]);
    t.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    t.git(&["switch", "--quiet", "--detach", &head]);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = t.with(&["apply", t.plan_file().to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.record("claude").is_some());
}

#[test]
fn a_crash_after_the_publish_and_before_the_record_is_finished_by_the_next_plan_and_apply() {
    let (t, d) = publishable("apply-crash");
    t.script(publish_rules(&d, true));
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        t.record("claude").is_none(),
        "a record was written without the host showing the build"
    );
    assert_eq!(publishes(&t), 1);
    // The host comes back and shows the build.
    t.set_state("recovered");
    let o = t.with(&["plan", "--detailed-exitcode"]);
    assert_eq!(code(&o), 3, "{}", out(&o));
    assert!(
        out(&o).contains(&format!("claude: record {d}")),
        "{}",
        out(&o)
    );
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.record("claude").unwrap().contains(&d));
    assert_eq!(publishes(&t), 1, "the record step published again");
}

#[test]
fn apply_stopped_at_each_step_reaches_the_planned_state_on_a_rerun() {
    // Stop at the first status, at the publish, and at the status after it.
    for (n, broken) in ["status", "publish", "after"].iter().enumerate() {
        let (t, d) = publishable(&format!("apply-stop-{n}"));
        let mut rules = Vec::new();
        match *broken {
            "status" => rules.push(set(
                rule(
                    r#"{"op":"status","copy":"claude"}"#,
                    &[r#"{"ok":false,"error":"down"}"#],
                ),
                "if_state",
                Value::Str("broken".into()),
            )),
            "publish" => rules.push(set(
                rule(r#"{"op":"publish"}"#, &[r#"{"ok":false,"error":"down"}"#]),
                "if_state",
                Value::Str("broken".into()),
            )),
            _ => {}
        }
        rules.extend(publish_rules(&d, *broken == "after"));
        t.script(rules);
        assert_eq!(code(&t.with(&["plan"])), 0);
        t.set_state("broken");
        let o = apply(&t);
        assert_eq!(code(&o), 2, "{broken}: {}", out(&o));
        assert!(t.record("claude").is_none(), "{broken}");
        t.set_state(if *broken == "after" {
            "recovered"
        } else {
            "up"
        });
        // With the state "up" the broken rules no longer match.
        let o = t.with(&["plan"]);
        assert_eq!(code(&o), 0, "{broken}: {}", out(&o));
        let o = apply(&t);
        assert_eq!(code(&o), 0, "{broken}: {}", out(&o));
        assert!(t.record("claude").unwrap().contains(&d), "{broken}");
        assert_eq!(
            publishes(&t),
            if *broken == "status" {
                1
            } else if *broken == "publish" {
                2
            } else {
                1
            },
            "{broken}"
        );
    }
}

// ---------- 7: pull through an adapter ----------

fn pull_rules(collection: &str, pages: &[(&str, &[&str], &str)]) -> Vec<Value> {
    // pages: (cursor sent, rows, last line)
    pages
        .iter()
        .map(|(cursor, rows, last)| {
            let mut lines: Vec<String> = rows.iter().map(|r| format!(r#"{{"row":{r}}}"#)).collect();
            lines.push(last.to_string());
            let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
            rule(
                &format!(r#"{{"op":"pull","collection":"{collection}","cursor":{cursor}}}"#),
                &refs,
            )
        })
        .collect()
}

fn on_branch(name: &str) -> T {
    let t = T::new(name);
    t.git(&["switch", "--quiet", "-c", "rows"]);
    t.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    t
}

#[test]
fn rows_pulled_through_the_adapter_match_a_file_fed_pull_byte_for_byte() {
    let a = on_branch("pull-same-adapter");
    let mut rules = pull_rules(
        "comments",
        &[
            (
                "null",
                &[
                    r#"{"id":"c1","at":"2026-12-14T15:04:05Z","author":{"id":"u1","name":"Sam"},"fields":{"book":"dune","text":"Good."}}"#,
                ],
                r#"{"ok":true,"cursor":"p2"}"#,
            ),
            (
                "\"p2\"",
                &[r#"{"id":"c2","fields":{"book":"emma","text":"Long."}}"#],
                r#"{"ok":true,"cursor":null,"complete":true}"#,
            ),
        ],
    );
    rules.extend(pull_rules(
        "ratings",
        &[(
            "null",
            &[r#"{"id":"r1","author":{"id":"u1"},"fields":{"book":"dune","stars":4}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    ));
    a.script(rules);
    let o = a.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let b = on_branch("pull-same-file");
    let file = b.cfg.join("comments.json");
    fs::write(&file, r#"[{"id":"c1","created_at":"2026-12-14T15:04:05Z","author_id":"u1","author_name":"Sam","book":"dune","text":"Good."},{"id":"c2","book":"emma","text":"Long."}]"#).unwrap();
    let o = b.run(&[
        "pull",
        "--from",
        "claude",
        "--collection",
        "comments",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    fs::write(
        &file,
        r#"{"rows":[{"id":"r1","author_id":"u1","book":"dune","stars":4}],"complete":true}"#,
    )
    .unwrap();
    let o = b.run(&[
        "pull",
        "--from",
        "claude",
        "--collection",
        "ratings",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    for c in ["comments", "ratings"] {
        assert!(!a.rows(c).is_empty());
        assert_eq!(a.rows(c), b.rows(c), "{c}");
    }
}

#[test]
fn a_row_that_claims_another_host_is_stamped_with_the_adapters_copy() {
    let t = on_branch("pull-claims");
    let mut rules = pull_rules(
        "comments",
        &[(
            "null",
            &[r#"{"id":"claude:42","fields":{"book":"dune","text":"Hi."}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    rules.extend(pull_rules(
        "ratings",
        &[("null", &[], r#"{"ok":true,"cursor":null,"complete":true}"#)],
    ));
    t.script(rules);
    let o = t.with(&["pull", "--from", "chatgpt"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = t.rows("comments");
    assert!(
        rows.contains(r#""host":"chatgpt""#) && rows.contains(r#""id":"chatgpt:claude:42""#),
        "{rows}"
    );
}

#[test]
fn a_copy_that_only_links_is_never_asked_for_that_collection() {
    let t = on_branch("pull-link");
    t.script(pull_rules(
        "comments",
        &[("null", &[], r#"{"ok":true,"cursor":null,"complete":true}"#)],
    ));
    let o = t.with(&["pull", "--from", "pages"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let asked: Vec<String> = t.requests().iter().map(|r| get(r, "collection")).collect();
    assert_eq!(asked, vec!["comments"]);
    let o = t.with(&["pull", "--from", "pages", "--collection", "ratings"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("links to chatgpt"), "{}", out(&o));
}

#[test]
fn a_state_read_that_is_not_complete_changes_nothing_and_says_so() {
    let t = on_branch("pull-incomplete");
    let mut rules = pull_rules(
        "comments",
        &[(
            "null",
            &[r#"{"id":"c1","fields":{"book":"dune","text":"Hi."}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    rules.extend(pull_rules(
        "ratings",
        &[(
            "null",
            &[r#"{"id":"r1","fields":{"book":"dune","stars":4}}"#],
            r#"{"ok":true,"cursor":null,"complete":false}"#,
        )],
    ));
    t.script(rules);
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("ratings: unchanged"), "{}", out(&o));
    assert!(t.rows("ratings").is_empty());
    assert!(!t.rows("comments").is_empty());
}

#[test]
fn a_repeated_cursor_stops_the_pull_and_changes_no_rows_file() {
    let t = on_branch("pull-loop");
    let mut rules = pull_rules(
        "comments",
        &[(
            "null",
            &[r#"{"id":"c1","fields":{"book":"dune","text":"Hi."}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    rules.extend(pull_rules(
        "ratings",
        &[
            (
                "null",
                &[r#"{"id":"r1","fields":{"book":"dune","stars":4}}"#],
                r#"{"ok":true,"cursor":"a"}"#,
            ),
            ("\"a\"", &[], r#"{"ok":true,"cursor":"b"}"#),
            ("\"b\"", &[], r#"{"ok":true,"cursor":"a"}"#),
        ],
    ));
    t.script(rules);
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("same cursor twice"), "{}", out(&o));
    assert!(t.rows("comments").is_empty(), "a rows file changed");
}

#[test]
fn a_last_page_that_says_complete_but_has_a_cursor_is_refused() {
    let t = on_branch("pull-contradiction");
    t.script(pull_rules(
        "comments",
        &[("null", &[], r#"{"ok":true,"cursor":"x","complete":true}"#)],
    ));
    let o = t.with(&["pull", "--from", "pages"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("still has a cursor"), "{}", out(&o));
}

#[test]
fn a_row_with_an_unknown_key_refuses_the_whole_page() {
    let t = on_branch("pull-row-key");
    t.script(pull_rules(
        "comments",
        &[(
            "null",
            &[r#"{"id":"c1","host":"claude","fields":{"book":"dune","text":"Hi."}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    ));
    let o = t.with(&["pull", "--from", "pages"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(t.rows("comments").is_empty());
}

#[test]
fn every_pull_refuses_the_default_branch_and_writes_nothing() {
    let t = T::new("pull-main");
    t.script(pull_rules(
        "comments",
        &[(
            "null",
            &[r#"{"id":"c1","fields":{"book":"dune","text":"Hi."}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    ));
    let o = t.with(&["pull", "--from", "pages", "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("create a branch"), "{}", out(&o));
    assert!(t.log_lines().is_empty(), "an adapter ran");
    let file = t.cfg.join("rows.json");
    fs::write(&file, r#"[{"id":"c1","book":"dune","text":"Hi."}]"#).unwrap();
    let o = t.run(&[
        "pull",
        "--from",
        "pages",
        "--collection",
        "comments",
        "--default-branch",
        "main",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    // With origin/HEAD naming main, no flag is needed to find it.
    t.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    let o = t.run(&[
        "pull",
        "--from",
        "pages",
        "--collection",
        "comments",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(t.rows("comments").is_empty());
    assert_eq!(t.git(&["status", "--porcelain"]), "");
}

// ---------- 4: the agent step ----------

const NEEDS_READ: &str =
    r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"reading-list"}}]}"#;

#[test]
fn a_tool_outside_the_allowlist_is_refused_and_no_order_is_written() {
    let (t, o) = plan_with_status(
        "agent-tool",
        &[r#"{"ok":true,"needs":[{"tool":"send_message","args":{"to":"x"}}]}"#],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("send_message"), "{}", out(&o));
    assert!(
        !t.site.join(".sitesync/work").exists()
            || fs::read_dir(t.site.join(".sitesync/work")).unwrap().count() == 0
    );
}

#[test]
fn a_status_round_that_asks_for_a_write_tool_is_refused() {
    let (t, o) = plan_with_status(
        "agent-write-in-status",
        &[r#"{"ok":true,"needs":[{"tool":"publish_files","args":{"files":["index.html"]}}]}"#],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("write tool"), "{}", out(&o));
    assert!(
        !t.site.join(".sitesync/work").exists()
            || fs::read_dir(t.site.join(".sitesync/work")).unwrap().count() == 0
    );
}

fn save(t: &T, order: &str, n: usize, body: &str) -> Output {
    let f = t.cfg.join(format!("result-{n}.txt"));
    fs::write(&f, body).unwrap();
    t.run(&["result", order, &n.to_string(), f.to_str().unwrap()])
}

#[test]
fn an_agent_finishes_a_publish_and_resume_writes_the_record() {
    let (t, d) = publishable("agent-publish");
    let mut rules = vec![rule(
        r#"{"op":"publish"}"#,
        &[r#"{"ok":true,"needs":[{"tool":"publish_files","args":{"dir":"stage"}}]}"#],
    )];
    rules[0] = set(rules[0].clone(), "round", Value::Int(0));
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    let order = order_of(&o);
    assert!(out(&o).contains("call 1: publish_files"), "{}", out(&o));
    assert!(t.record("claude").is_none());
    let o = save(&t, &order, 1, "{\"slug\":\"abc\"}");
    assert_eq!(code(&o), 0, "{}", out(&o));
    // A result is saved once.
    let o = save(&t, &order, 1, "again");
    assert_eq!(code(&o), 2, "{}", out(&o));
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.record("claude").unwrap().contains(&d));
    let last = t
        .requests()
        .into_iter()
        .rfind(|r| get(r, "op") == "publish")
        .unwrap();
    assert!(
        get(&last, "rounds").contains(r#"\"slug\":\"abc\""#),
        "{}",
        get(&last, "rounds")
    );
    // The order is finished and cannot be resumed again.
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
}

#[test]
fn a_changed_work_order_is_refused() {
    let (t, d) = publishable("agent-edited");
    let mut rules = vec![set(
        rule(
            r#"{"op":"publish"}"#,
            &[r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"a"}}]}"#],
        ),
        "round",
        Value::Int(0),
    )];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let order = order_of(&apply(&t));
    let p = Path::new(&order).join("order.json");
    let text = fs::read_to_string(&p)
        .unwrap()
        .replace("get_artifact", "db_list");
    fs::write(&p, text).unwrap();
    assert_eq!(code(&save(&t, &order, 1, "x")), 2);
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("changed after sitesync wrote it"),
        "{}",
        out(&o)
    );
    assert_eq!(publishes(&t), 1);
}

#[test]
fn a_result_over_16_mib_is_refused() {
    let (t, d) = publishable("agent-oversized");
    let mut rules = vec![set(
        rule(r#"{"op":"publish"}"#, &[NEEDS_READ]),
        "round",
        Value::Int(0),
    )];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let order = order_of(&apply(&t));
    let o = save(&t, &order, 1, &"a".repeat((16 << 20) + 1));
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("larger than"), "{}", out(&o));
}

#[test]
fn a_half_finished_order_lists_the_missing_calls() {
    let (t, d) = publishable("agent-half");
    let two = r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"a"}},{"tool":"db_list","args":{}}]}"#;
    let mut rules = vec![set(
        rule(r#"{"op":"publish"}"#, &[two]),
        "round",
        Value::Int(0),
    )];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let order = order_of(&apply(&t));
    assert_eq!(code(&save(&t, &order, 1, "one")), 0);
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("calls 2 have no saved result"),
        "{}",
        out(&o)
    );
    assert_eq!(code(&save(&t, &order, 2, "two")), 0);
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.record("claude").is_some());
}

#[test]
fn a_write_call_without_a_result_is_not_repeated_blindly_resume_asks_for_status_first() {
    let (t, d) = publishable("agent-write-missing");
    let mut rules = vec![set(
        rule(
            r#"{"op":"publish"}"#,
            &[r#"{"ok":true,"needs":[{"tool":"publish_files","args":{"dir":"stage"}}]}"#],
        ),
        "round",
        Value::Int(0),
    )];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let order = order_of(&apply(&t));
    // The agent made the write call, the host took it, and the agent
    // stopped before saving the result.
    t.set_state("published");
    t.clear_log();
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let ops: Vec<String> = t.requests().iter().map(|r| get(r, "op")).collect();
    assert_eq!(
        ops,
        vec!["status"],
        "resume must ask for status, not publish again"
    );
    assert!(t.record("claude").unwrap().contains(&d));
}

// ---------- an adapter that checks the plan's from itself ----------

const DESCRIBE_CHECKS_FROM: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"checks_from":true}"#;

/// The ops of the requests the adapter received after the log was cleared.
fn ops(t: &T) -> Vec<String> {
    t.requests().iter().map(|r| get(r, "op")).collect()
}

#[test]
fn an_adapter_that_checks_from_gets_no_status_before_its_publish() {
    let (t, d) = publishable("checks-from");
    let mut rules = vec![rule(r#"{"op":"describe"}"#, &[DESCRIBE_CHECKS_FROM])];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    t.clear_log();
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(ops(&t), vec!["publish", "status"]);
    let publish = t
        .requests()
        .into_iter()
        .find(|r| get(r, "op") == "publish")
        .unwrap();
    assert_eq!(get(&publish, "from"), "null");
    assert!(t.record("claude").unwrap().contains(&d));
}

#[test]
fn an_adapter_without_checks_from_still_gets_status_before_its_publish() {
    let (t, d) = publishable("no-checks-from");
    assert_eq!(code(&t.with(&["plan"])), 0);
    t.clear_log();
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(ops(&t), vec!["status", "publish", "status"]);
    assert!(t.record("claude").unwrap().contains(&d));
}

#[test]
fn a_record_step_through_an_adapter_that_checks_from_still_reads_status() {
    let (t, d) = publishable("checks-from-record");
    let mut rules = vec![rule(r#"{"op":"describe"}"#, &[DESCRIBE_CHECKS_FROM])];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    // The copy already shows the build, but has no record: a record step.
    t.set_state("recovered");
    assert_eq!(code(&t.with(&["plan"])), 0);
    let plan = fs::read_to_string(t.plan_file()).unwrap();
    assert!(plan.contains(r#""op":"record""#), "{plan}");
    // The copy changes before apply: the record step must see it.
    t.set_state("");
    t.clear_log();
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert_eq!(ops(&t), vec!["status"]);
    assert!(t.record("claude").is_none());
}

#[test]
fn an_adapter_that_stops_saying_checks_from_while_its_publish_waits_is_refused() {
    let (t, d) = publishable("checks-from-dropped");
    let publish_needs_read = set(
        rule(r#"{"op":"publish"}"#, &[NEEDS_READ]),
        "round",
        Value::Int(0),
    );
    let mut rules = vec![
        rule(r#"{"op":"describe"}"#, &[DESCRIBE_CHECKS_FROM]),
        publish_needs_read.clone(),
    ];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let order = order_of(&apply(&t));
    assert_eq!(code(&save(&t, &order, 1, "{\"slug\":\"a\"}")), 0);
    // The adapter is replaced by one that leaves the check to apply.
    let mut rules = vec![publish_needs_read];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    t.clear_log();
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("no longer says checks_from"),
        "{}",
        out(&o)
    );
    assert!(!ops(&t).contains(&"publish".to_string()), "{:?}", ops(&t));
    assert!(t.record("claude").is_none());
}

#[test]
fn a_restarted_publish_through_an_adapter_that_checks_from_asks_for_status_first() {
    let (t, d) = publishable("checks-from-restart");
    let mut rules = vec![
        rule(r#"{"op":"describe"}"#, &[DESCRIBE_CHECKS_FROM]),
        set(
            rule(
                r#"{"op":"publish"}"#,
                &[r#"{"ok":true,"needs":[{"tool":"publish_files","args":{"dir":"stage"}}]}"#],
            ),
            "round",
            Value::Int(0),
        ),
    ];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    t.clear_log();
    let order = order_of(&apply(&t));
    assert_eq!(ops(&t), vec!["publish"]);
    // The host took the write, and the agent stopped before saving its
    // result: only status can tell, so resume asks for it first.
    t.set_state("published");
    t.clear_log();
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(ops(&t), vec!["status"], "resume must not publish again");
    assert!(t.record("claude").unwrap().contains(&d));
}

#[test]
fn a_restarted_publish_whose_status_needs_the_agent_carries_on_with_that_status() {
    let (t, d) = publishable("checks-from-restart-agent");
    let needs_read = r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"a"}}]}"#;
    let mut rules = vec![
        rule(r#"{"op":"describe"}"#, &[DESCRIBE_CHECKS_FROM]),
        set(
            rule(
                r#"{"op":"publish"}"#,
                &[r#"{"ok":true,"needs":[{"tool":"publish_files","args":{"dir":"stage"}}]}"#],
            ),
            "round",
            Value::Int(0),
        ),
        // Once the host took the write, status needs the agent too.
        set(
            set(
                rule(r#"{"op":"status","copy":"claude"}"#, &[needs_read]),
                "round",
                Value::Int(0),
            ),
            "if_state",
            Value::Str("published".into()),
        ),
    ];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let order = order_of(&apply(&t));
    t.set_state("published");
    t.clear_log();
    // The restart asks for status, which stops for the agent.
    let status_order = order_of(&t.with(&["resume", &order, "--default-branch", "main"]));
    assert_eq!(ops(&t), vec!["status"]);
    assert_eq!(code(&save(&t, &status_order, 1, "{\"slug\":\"a\"}")), 0);
    t.clear_log();
    // Resumed, the step goes on with that status request, not a publish.
    let o = t.with(&["resume", &status_order, "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(ops(&t), vec!["status"], "resume must not publish again");
    assert!(t.record("claude").unwrap().contains(&d));
}

#[test]
fn an_adapter_that_keeps_asking_is_stopped_after_ten_rounds() {
    let t = T::new("agent-rounds");
    for c in COPIES {
        t.dist(c, "a");
    }
    t.script(vec![rule(r#"{"op":"status"}"#, &[NEEDS_READ])]);
    let mut o = t.with(&["plan"]);
    for round in 1..=10 {
        let order = order_of(&o);
        assert_eq!(code(&save(&t, &order, 1, "x")), 0, "round {round}");
        o = t.with(&["resume", &order]);
    }
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("more than 10 agent rounds"), "{}", out(&o));
}

#[test]
fn a_pull_that_needs_the_agent_on_its_first_page_still_merges_every_page_once() {
    let t = on_branch("agent-pull");
    let mut first = rule(
        r#"{"op":"pull","collection":"comments","cursor":null}"#,
        &[NEEDS_READ],
    );
    first = set(first, "round", Value::Int(0));
    let mut rules = vec![first];
    rules.extend(pull_rules(
        "comments",
        &[
            (
                "null",
                &[r#"{"id":"c1","fields":{"book":"dune","text":"One."}}"#],
                r#"{"ok":true,"cursor":"p2"}"#,
            ),
            (
                "\"p2\"",
                &[r#"{"id":"c2","fields":{"book":"dune","text":"Two."}}"#],
                r#"{"ok":true,"cursor":null,"complete":true}"#,
            ),
        ],
    ));
    rules.extend(pull_rules(
        "ratings",
        &[(
            "null",
            &[r#"{"id":"r1","fields":{"book":"dune","stars":5}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    ));
    t.script(rules);
    let o = t.with(&["pull", "--from", "claude"]);
    let order = order_of(&o);
    assert!(
        t.rows("comments").is_empty(),
        "rows were written before the read finished"
    );
    assert_eq!(code(&save(&t, &order, 1, "page one")), 0);
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let comments = t.rows("comments");
    assert_eq!(comments.lines().count(), 2, "{comments}");
    assert_eq!(t.rows("ratings").lines().count(), 1);
    assert_eq!(
        out(&o).matches("pull reading-list comments").count(),
        1,
        "{}",
        out(&o)
    );
}

#[test]
fn a_pull_order_whose_saved_pages_were_changed_is_refused() {
    let t = on_branch("agent-pull-pages");
    let mut rules = pull_rules(
        "comments",
        &[(
            "null",
            &[r#"{"id":"c1","fields":{"book":"dune","text":"One."}}"#],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    rules.push(set(
        rule(r#"{"op":"pull","collection":"ratings"}"#, &[NEEDS_READ]),
        "round",
        Value::Int(0),
    ));
    rules.extend(pull_rules(
        "ratings",
        &[("null", &[], r#"{"ok":true,"cursor":null,"complete":true}"#)],
    ));
    t.script(rules);
    let order = order_of(&t.with(&["pull", "--from", "claude"]));
    let p = Path::new(&order).join("rows-comments.jsonl");
    fs::write(
        &p,
        r#"{"id":"c9","fields":{"book":"dune","text":"Forged."}}"#.to_string() + "\n",
    )
    .unwrap();
    assert_eq!(code(&save(&t, &order, 1, "x")), 0);
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(t.rows("comments").is_empty());
}

// ---------- plan --copy ----------

#[test]
fn plan_copy_asks_only_the_named_copy_and_needs_no_other_build() {
    let t = T::new("plan-copy");
    t.dist("pages", "a");
    let fake = fake();
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{"pages": {{"program": "{fake}", "env": {}}}}}}}"#,
        t.fake_env()
    )));
    t.script(status_rules(&[("pages", "")]));
    let o = t.with(&["plan", "--copy", "pages", "--detailed-exitcode"]);
    assert_eq!(code(&o), 3, "{}", out(&o));
    let plan = parse(&fs::read_to_string(t.plan_file()).unwrap());
    let steps = get(&plan, "steps");
    assert!(steps.contains(r#""copy":"pages""#), "{steps}");
    assert!(
        !steps.contains(r#""copy":"claude""#) && !steps.contains(r#""copy":"chatgpt""#),
        "{steps}"
    );
    let asked: Vec<String> = t.requests().iter().map(|r| get(r, "copy")).collect();
    assert_eq!(asked, ["pages"]);
}

#[test]
fn plan_copy_with_a_name_that_is_not_a_copy_starts_no_adapter() {
    let t = T::new("plan-copy-unknown");
    let o = t.with(&["plan", "--copy", "web"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("web"), "{}", out(&o));
    assert!(t.log_lines().is_empty(), "no adapter ran");
}

// The state folder (`--state DIR`) and orders that name who resumes them.

/// A state folder outside the repository, mode 700, holding a copy of the
/// site's builds: with `--state`, the builds are read from `DIR/dist/`.
fn state_dir(t: &T) -> PathBuf {
    let d = t.cfg.parent().unwrap().join("state");
    fs::create_dir_all(&d).unwrap();
    private(&d, 0o700);
    if t.site.join("dist").is_dir() {
        let o = Command::new("cp")
            .arg("-R")
            .arg(t.site.join("dist"))
            .arg(&d)
            .output()
            .unwrap();
        assert!(o.status.success());
    }
    d
}

fn with_state(t: &T, dir: &Path, args: &[&str]) -> Output {
    let mut v = args.to_vec();
    v.extend(["--state", dir.to_str().unwrap()]);
    t.with(&v)
}

/// A publish that stops for the agent once, planned and applied with
/// `--state`; returns the state folder, the digest and the order.
fn applied_with_state(name: &str) -> (T, PathBuf, String, String) {
    let (t, d) = publishable(name);
    let mut rules = vec![set(
        rule(
            r#"{"op":"publish"}"#,
            &[r#"{"ok":true,"needs":[{"tool":"publish_files","args":{"dir":"stage"}}]}"#],
        ),
        "round",
        Value::Int(0),
    )];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    let state = state_dir(&t);
    let o = with_state(&t, &state, &["plan", "--copy", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let plan = state.join("plan.json");
    let o = with_state(
        &t,
        &state,
        &["apply", plan.to_str().unwrap(), "--default-branch", "main"],
    );
    let order = order_of(&o);
    (t, state, d, order)
}

fn refused_state(t: &T, dir: &Path) -> String {
    t.clear_log();
    let o = with_state(t, dir, &["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(t.requests().is_empty(), "an adapter started");
    out(&o)
}

#[test]
fn a_state_folder_inside_the_checkout_is_refused() {
    let t = T::new("state-inside");
    let o = refused_state(&t, &t.site.join("state-mine"));
    assert!(o.contains("inside the working tree"), "{o}");
}

#[test]
fn a_state_folder_behind_a_symbolic_link_is_refused() {
    let t = T::new("state-link");
    let real = state_dir(&t);
    let link = t.cfg.parent().unwrap().join("state-link");
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let o = refused_state(&t, &link);
    assert!(o.contains("symbolic link"), "{o}");
}

#[test]
fn a_group_writable_state_folder_is_refused() {
    let t = T::new("state-group");
    let d = state_dir(&t);
    private(&d, 0o770);
    let o = refused_state(&t, &d);
    assert!(o.contains("users other than its owner"), "{o}");
}

#[test]
fn a_relative_state_folder_is_refused() {
    let t = T::new("state-relative");
    let o = refused_state(&t, Path::new("state"));
    assert!(o.contains("not an absolute path"), "{o}");
}

#[test]
fn plan_with_state_ignores_the_records_committed_in_the_site() {
    let (t, _) = publishable("state-ignores-records");
    let state = state_dir(&t);
    assert!(t.record("pages").is_some());
    t.clear_log();
    let o = with_state(&t, &state, &["plan", "--copy", "pages"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let status = t
        .requests()
        .into_iter()
        .find(|r| get(r, "op") == "status")
        .unwrap();
    assert_eq!(get(&status, "record"), "null");
    assert!(state.join("plan.json").is_file());
    assert!(!t.site.join(".sitesync").exists());
}

#[test]
fn apply_with_state_writes_nothing_under_the_site() {
    let (t, d) = publishable("state-apply");
    let state = state_dir(&t);
    assert_eq!(
        code(&with_state(&t, &state, &["plan", "--copy", "claude"])),
        0
    );
    let plan = state.join("plan.json");
    let o = with_state(
        &t,
        &state,
        &["apply", plan.to_str().unwrap(), "--default-branch", "main"],
    );
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rec = fs::read_to_string(state.join("records/claude.json")).unwrap();
    assert!(rec.contains(&d), "{rec}");
    assert!(t.record("claude").is_none());
    assert!(!t.site.join(".sitesync").exists());
    assert_eq!(
        t.git(&["status", "--porcelain", "--ignored"]),
        "!! site/dist/"
    );
    // check reads the records from the state folder.
    let o = with_state(&t, &state, &["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn plan_with_state_reads_the_build_from_the_state_folder() {
    let (t, _) = publishable("state-build");
    let state = state_dir(&t);
    // The build in the checkout changes; the one in the state folder does not.
    t.dist("claude", "changed in the checkout");
    let o = with_state(&t, &state, &["plan", "--copy", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let want = digest_folder(&state.join("dist/claude")).unwrap().digest;
    let plan = fs::read_to_string(state.join("plan.json")).unwrap();
    assert!(plan.contains(&want), "{plan}");
}

#[test]
fn resume_without_state_writes_the_record_to_the_state_folder_the_order_recorded() {
    let (t, state, d, order) = applied_with_state("state-resume");
    assert!(order.starts_with(state.to_str().unwrap()), "{order}");
    let o = save(&t, &order, 1, "{\"slug\":\"abc\"}");
    assert_eq!(code(&o), 0, "{}", out(&o));
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rec = fs::read_to_string(state.join("records/claude.json")).unwrap();
    assert!(rec.contains(&d), "{rec}");
    assert!(t.record("claude").is_none());
}

#[test]
fn resume_with_another_state_folder_is_refused() {
    let (t, _state, _, order) = applied_with_state("state-resume-other");
    save(&t, &order, 1, "{}");
    let other = t.cfg.parent().unwrap().join("other-state");
    fs::create_dir_all(&other).unwrap();
    private(&other, 0o700);
    let o = with_state(&t, &other, &["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert_eq!(publishes(&t), 1);
}

/// Rewrite an order's text and its kept hash, as another program that
/// writes orders would.
fn rewrite_order(order: &str, edit: impl Fn(String) -> String) {
    use sitesync_sdk::digest::{hex, sha256};
    let dir = Path::new(order);
    let p = dir.join("order.json");
    let text = edit(fs::read_to_string(&p).unwrap());
    fs::write(&p, &text).unwrap();
    let hash = orders_dir().join(dir.file_name().unwrap());
    fs::write(hash, format!("sha256:{}\n", hex(&sha256(text.as_bytes())))).unwrap();
}

#[test]
fn a_harness_order_given_to_the_core_is_refused() {
    let (t, _, _, order) = applied_with_state("state-harness-order");
    rewrite_order(&order, |s| {
        s.replace(r#""by":"sitesync""#, r#""by":"sitesync-live""#)
            .replace(r#""run":null"#, r#""run":"0a1b2c3d""#)
    });
    let o = save(&t, &order, 1, "{}");
    assert_eq!(
        code(&o),
        0,
        "result saves into an order of either kind: {}",
        out(&o)
    );
    t.clear_log();
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("sitesync-live resume"), "{}", out(&o));
    assert!(t.requests().is_empty(), "a request was sent");
}

#[test]
fn an_order_whose_resuming_program_was_edited_is_refused() {
    let (t, _, _, order) = applied_with_state("state-edited-by");
    let p = Path::new(&order).join("order.json");
    let text = fs::read_to_string(&p)
        .unwrap()
        .replace(r#""by":"sitesync""#, r#""by":"sitesync-live""#);
    fs::write(&p, text).unwrap();
    for o in [
        t.run(&["order", "show", &order]),
        t.with(&["resume", &order]),
    ] {
        assert_eq!(code(&o), 2, "{}", out(&o));
        assert!(
            out(&o).contains("changed after sitesync wrote it"),
            "{}",
            out(&o)
        );
    }
    assert_eq!(publishes(&t), 1);
}

#[test]
fn an_order_whose_state_folder_was_edited_is_refused() {
    let (t, state, _, order) = applied_with_state("state-edited-state");
    let p = Path::new(&order).join("order.json");
    let other = state.parent().unwrap().join("elsewhere");
    let text = fs::read_to_string(&p).unwrap().replace(
        &format!("\"state\":\"{}\"", state.display()),
        &format!("\"state\":\"{}\"", other.display()),
    );
    fs::write(&p, text).unwrap();
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
}

/// The `"adapters":"…"` text an order holds for `t`'s adapters file.
fn adapters_field(t: &T) -> String {
    format!("\"adapters\":\"{}\"", t.adapters_path().display())
}

#[test]
fn forged_order_names_other_adapters_file() {
    let (t, _, _, order) = applied_with_state("forged-adapters");
    let forged = t.cfg.parent().unwrap().join("elsewhere/adapters.json");
    rewrite_order(&order, |s| {
        assert!(s.contains(&adapters_field(&t)), "{s}");
        s.replace(
            &adapters_field(&t),
            &format!("\"adapters\":\"{}\"", forged.display()),
        )
    });
    save(&t, &order, 1, "{\"slug\":\"abc\"}");
    t.clear_log();
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let e = out(&o);
    assert!(e.contains(forged.to_str().unwrap()), "{e}");
    assert!(e.contains(t.adapters_path().to_str().unwrap()), "{e}");
    assert!(t.log_lines().is_empty(), "an adapter started");
}

#[test]
fn resume_refuses_adapters_flag_naming_another_file() {
    let (t, _, _, order) = applied_with_state("resume-other-adapters");
    save(&t, &order, 1, "{\"slug\":\"abc\"}");
    let other_dir = t.cfg.parent().unwrap().join("other-cfg");
    fs::create_dir_all(&other_dir).unwrap();
    private(&other_dir, 0o755);
    let other = other_dir.join("adapters.json");
    fs::copy(t.adapters_path(), &other).unwrap();
    private(&other, 0o644);
    t.clear_log();
    let o = t.run(&["resume", &order, "--adapters", other.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let e = out(&o);
    assert!(e.contains(other.to_str().unwrap()), "{e}");
    assert!(e.contains(t.adapters_path().to_str().unwrap()), "{e}");
    assert!(t.log_lines().is_empty(), "an adapter started");
}

#[test]
fn resume_with_exit_line_adapters_ignores_xdg_config_home() {
    let t = T::new("exit-line-adapters");
    let d = t.dist("claude", "a");
    let mut rules = vec![set(
        rule(r#"{"op":"status","copy":"claude"}"#, &[NEEDS_READ]),
        "round",
        Value::Int(0),
    )];
    rules.extend(status_rules(&[("claude", &d)]));
    t.script(rules);
    let o = t.with(&["plan", "--copy", "claude"]);
    let order = order_of(&o);
    let text = String::from_utf8_lossy(&o.stdout).to_string();
    let last = parse(text.lines().last().unwrap());
    let named = get(&last, "adapters");
    assert_eq!(named, t.adapters_path().to_str().unwrap(), "{text}");
    assert_eq!(code(&save(&t, &order, 1, "{}")), 0);
    // The agent's shell points XDG_CONFIG_HOME at another adapters file.
    let xdg = t.cfg.parent().unwrap().join("agent-xdg");
    let other = xdg.join("sitesync");
    fs::create_dir_all(&other).unwrap();
    private(&xdg, 0o755);
    private(&other, 0o755);
    fs::copy(t.adapters_path(), other.join("adapters.json")).unwrap();
    private(&other.join("adapters.json"), 0o644);
    let resume = |extra: &[&str]| {
        sitesync()
            .current_dir(&t.site)
            .args(["resume", &order])
            .args(extra)
            .env("XDG_CONFIG_HOME", &xdg)
            .output()
            .unwrap()
    };
    t.clear_log();
    let o = resume(&[]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains(&named), "{}", out(&o));
    assert!(t.log_lines().is_empty(), "an adapter started");
    let o = resume(&["--adapters", &named]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn order_show_prints_the_calls_and_which_are_missing() {
    let (t, _, _, order) = applied_with_state("order-show");
    let o = t.run(&["order", "show", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let v = parse(String::from_utf8_lossy(&o.stdout).trim());
    assert_eq!(get(&v, "by"), "sitesync");
    assert_eq!(get(&v, "agent"), "claude-code");
    assert_eq!(get(&v, "adapters"), t.adapters_path().to_str().unwrap());
    assert_eq!(
        get(&v, "calls"),
        r#"[{"args":{"dir":"stage"},"missing":true,"n":1,"tool":"publish_files","write":true}]"#
    );
    let before = fs::read_dir(Path::new(&order).join("results"))
        .unwrap()
        .count();
    // A result saved from standard input.
    let mut child = sitesync()
        .args(["result", &order, "1"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"slug\":\"abc\"}")
        .unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(before, 0, "order show wrote a result");
    let o = t.run(&["order", "show", &order]);
    let v = parse(String::from_utf8_lossy(&o.stdout).trim());
    assert!(
        get(&v, "calls").contains(r#""missing":false"#),
        "{}",
        out(&o)
    );
}

#[test]
fn order_show_refuses_an_edited_order() {
    let (t, _, _, order) = applied_with_state("order-show-edited");
    let p = Path::new(&order).join("order.json");
    let text = fs::read_to_string(&p)
        .unwrap()
        .replace("publish_files", "share_artifact");
    fs::write(&p, text).unwrap();
    let o = t.run(&["order", "show", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(o.stdout.is_empty());
}

// ---------- host abilities: features in check, plan and apply ----------

/// The reading list with three features: `coach` (ai) and `read-aloud`
/// (speech) used on claude, `calendar` (connectors) used on claude.
const FEATURES: &str = r#"{
  "site": "reading-list",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git",
      "fields": {"text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "chatgpt": "write", "pages": {"form": "comment"}}
    }
  },
  "features": {
    "coach": {"needs": "ai", "on": {"claude": "use",
      "chatgpt": {"link": "claude", "reason": "This Site holds no model key."},
      "pages": {"link": "claude", "reason": "A static page has no model to ask."}}},
    "read-aloud": {"needs": "speech", "on": {"claude": "use",
      "chatgpt": {"none": true, "reason": "No speech here."},
      "pages": {"none": true, "reason": "No speech here."}}},
    "calendar": {"needs": "connectors", "connector": {"server": "Calendar", "tools": ["list_events"]},
      "on": {"claude": "use",
      "chatgpt": {"none": true, "reason": "No connectors here."},
      "pages": {"none": true, "reason": "No connectors here."}}}
  }
}"#;

const DESCRIBE_ALL: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"abilities":["ai","presence","speech","dictation","upload","connectors"]}"#;

impl T {
    /// Replace the manifest, write the coach's instructions, and commit.
    fn features(&self, manifest: &str) {
        fs::write(self.site.join("sitesync.json"), manifest).unwrap();
        fs::create_dir_all(self.site.join("ai")).unwrap();
        fs::write(self.site.join("ai/coach.md"), "You are a seller.\n").unwrap();
        self.commit("features");
    }

    /// Builds for every copy; each build ships the manifest.
    fn dist_all(&self) -> String {
        let mut d = String::new();
        for c in COPIES {
            self.dist(c, "a");
            fs::copy(
                self.site.join("sitesync.json"),
                self.site.join("dist").join(c).join("sitesync.json"),
            )
            .unwrap();
            d = digest_folder(&self.site.join("dist").join(c))
                .unwrap()
                .digest;
        }
        d
    }

    /// Every copy's adapter answers `describe` with `describe`, except the
    /// copies in `old`, which answer without `abilities`.
    fn describes(&self, describe: &str, old: &[&str], rules: Vec<Value>) {
        let each: Vec<(&str, &str)> = COPIES
            .iter()
            .map(|c| (*c, if old.contains(c) { DESCRIBE } else { describe }))
            .collect();
        self.describe_each(&each, rules);
    }

    /// Each copy's adapter answers `describe` with its own line, and the
    /// other requests with `rules`.
    fn describe_each(&self, each: &[(&str, &str)], rules: Vec<Value>) {
        let fake = fake();
        let mut entries = Vec::new();
        for (c, describe) in each {
            let script = self.cfg.join(format!("script-{c}.json"));
            let mut all = rules.clone();
            all.insert(0, rule(r#"{"op":"describe"}"#, &[describe]));
            let v = set(parse("{}"), "rules", Value::Arr(all));
            fs::write(&script, json::to_string(&v)).unwrap();
            entries.push(format!(
                r#""{c}": {{"program": "{fake}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{}", "SITESYNC_FAKE_LOG": "{1}/log.jsonl", "SITESYNC_FAKE_STATE": "{1}/state"}}, "tools": {{"read": ["get_artifact"], "write": ["publish_files"]}}}}"#,
                script.display(),
                self.cfg.display()
            ));
        }
        self.adapters(Some(&format!(
            r#"{{"v": 1, "adapters": {{{}}}}}"#,
            entries.join(", ")
        )));
    }
}

#[test]
fn check_prints_each_feature_with_its_ability_and_each_copys_answer() {
    let t = T::new("check-features");
    t.features(FEATURES);
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains(
            "  coach (feature, needs ai): chatgpt link to claude; claude use; pages link to claude"
        ),
        "{text}"
    );
    assert!(
        text.contains("  calendar (feature, needs connectors: Calendar (list_events)): chatgpt none; claude use; pages none"),
        "{text}"
    );
    assert!(text.ends_with("check reading-list: ok\n"), "{text}");
}

#[test]
fn check_reports_an_ai_feature_without_its_instructions() {
    let t = T::new("check-no-instructions");
    t.features(FEATURES);
    fs::remove_file(t.site.join("ai/coach.md")).unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("ai/coach.md"), "{}", out(&o));
    // An oversized file is reported too.
    fs::write(t.site.join("ai/coach.md"), "a".repeat(16 * 1024 + 1)).unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("over 16384 bytes"), "{}", out(&o));
}

#[test]
fn instructions_behind_a_symbolic_link_are_refused() {
    let t = T::new("check-linked-instructions");
    t.features(FEATURES);
    fs::remove_file(t.site.join("ai/coach.md")).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", t.site.join("ai/coach.md")).unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("not a regular file"), "{}", out(&o));
}

/// FEATURES with the coach's pages entry turned to `use`.
fn model_on_pages() -> String {
    FEATURES.replace(
        r#""pages": {"link": "claude", "reason": "A static page has no model to ask."}"#,
        r#""pages": "use""#,
    )
}

#[test]
fn a_model_on_github_pages_stops_check_and_plan() {
    let t = T::new("model-on-pages");
    t.features(&model_on_pages());
    let d = t.dist_all();
    // Pages lists no abilities.
    let pages_describe = DESCRIBE_ALL.replace(
        r#""abilities":["ai","presence","speech","dictation","upload","connectors"]"#,
        r#""abilities":[]"#,
    );
    t.describe_each(
        &[
            ("claude", DESCRIBE_ALL),
            ("chatgpt", DESCRIBE_ALL),
            ("pages", &pages_describe),
        ],
        status_rules(&[("claude", &d), ("chatgpt", &d), ("pages", &d)]),
    );
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("coach: the manifest gives pages use of ai, but its adapter serves none"),
        "{text}"
    );
    assert_eq!(text.matches("problem:").count(), 1, "{text}");
    let o = t.with(&["plan", "--copy", "pages"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("coach"), "{}", out(&o));
    assert!(!t.plan_file().exists(), "no plan is written");
    assert!(t.requests().iter().all(|r| get(r, "op") != "status"));
}

#[test]
fn every_use_served_gives_no_feature_problem() {
    let t = T::new("all-served");
    t.features(FEATURES);
    t.describes(DESCRIBE_ALL, &["chatgpt", "pages"], vec![]);
    let o = t.with(&["check"]);
    // The old adapters on chatgpt and pages list no abilities, and no
    // feature uses them.
    assert!(!out(&o).contains("serves"), "{}", out(&o));
}

#[test]
fn apply_refuses_a_publish_whose_adapter_no_longer_serves_the_feature() {
    let t = T::new("apply-unserved");
    t.features(FEATURES);
    let d = t.dist_all();
    let mut rules = publish_rules(&d, false);
    rules.retain(|r| get(r, "when") != r#"{"op":"describe"}"#);
    t.describes(DESCRIBE_ALL, &["chatgpt", "pages"], rules.clone());
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    // The claude adapter is replaced by one that predates abilities.
    t.describes(DESCRIBE_ALL, &["claude", "chatgpt", "pages"], rules);
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("coach: the manifest gives claude use of ai"),
        "{}",
        out(&o)
    );
    assert_eq!(publishes(&t), 0);
}

#[test]
fn status_and_publish_carry_the_abilities_each_copy_uses_and_old_adapters_get_none() {
    let t = T::new("abilities-requests");
    t.features(FEATURES);
    let d = t.dist_all();
    let rules = publish_rules(&d, false);
    // claude and chatgpt list abilities; pages predates them.
    t.describes(DESCRIBE_ALL, &["pages"], rules);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let reqs = t.requests();
    let want_claude = r#"{"ai":{},"connectors":{"servers":[{"server":"Calendar","tools":["list_events"]}]},"speech":{}}"#;
    let mut seen = 0;
    for r in &reqs {
        let (op, copy) = (get(r, "op"), get(r, "copy"));
        let Value::Obj(o) = r else { panic!() };
        match copy.as_str() {
            "claude" => {
                assert_eq!(get(r, "abilities"), want_claude, "{op}");
                seen += 1;
            }
            "chatgpt" => assert_eq!(get(r, "abilities"), "{}", "{op}"),
            _ => assert!(!o.contains_key("abilities"), "{}", json::to_string(r)),
        }
    }
    assert!(seen >= 3, "status, publish and status after");
    assert!(
        reqs.iter()
            .any(|r| get(r, "op") == "publish" && get(r, "abilities") == want_claude)
    );
}

#[test]
fn plan_prints_every_grant_of_a_publish_with_an_added_connector_tool() {
    let t = T::new("plan-grants");
    t.features(&FEATURES.replace(
        r#""tools": ["list_events"]"#,
        r#""tools": ["list_events", "create_event"]"#,
    ));
    let d = t.dist_all();
    t.describes(
        DESCRIBE_ALL,
        &[],
        status_rules(&[("claude", ""), ("chatgpt", &d), ("pages", &d)]),
    );
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("  grants: ai, speech, connectors: Calendar (create_event, list_events)"),
        "{}",
        out(&o)
    );
}

#[test]
fn plan_refuses_a_build_that_uses_features_without_the_manifest() {
    let t = T::new("plan-no-manifest");
    t.features(FEATURES);
    let d = t.dist_all();
    fs::remove_file(t.site.join("dist/claude/sitesync.json")).unwrap();
    t.describes(
        DESCRIBE_ALL,
        &[],
        status_rules(&[("claude", &d), ("chatgpt", &d), ("pages", &d)]),
    );
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("dist/claude/sitesync.json"), "{}", out(&o));
    // A manifest that differs is refused the same way.
    fs::write(t.site.join("dist/claude/sitesync.json"), "{}").unwrap();
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
}

#[test]
fn plan_and_apply_with_state_read_a_feature_sites_build_only_under_the_state_folder() {
    let t = T::new("state-feature-build");
    t.features(FEATURES);
    let d = t.dist_all();
    t.describes(
        DESCRIBE_ALL,
        &["chatgpt", "pages"],
        publish_rules(&d, false),
    );
    let state = state_dir(&t);
    fs::remove_dir_all(t.site.join("dist")).unwrap();
    let o = with_state(&t, &state, &["plan", "--copy", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let plan = state.join("plan.json");
    let o = with_state(
        &t,
        &state,
        &["apply", plan.to_str().unwrap(), "--default-branch", "main"],
    );
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(publishes(&t), 1);
}

#[test]
fn plan_with_state_refuses_a_feature_build_whose_manifest_under_the_state_folder_differs() {
    let t = T::new("state-feature-differs");
    t.features(FEATURES);
    let d = t.dist_all();
    t.describes(
        DESCRIBE_ALL,
        &[],
        status_rules(&[("claude", &d), ("chatgpt", &d), ("pages", &d)]),
    );
    let state = state_dir(&t);
    // The checkout's build is right; the state folder's, which plan reads,
    // is not.
    fs::write(state.join("dist/claude/sitesync.json"), "{}").unwrap();
    let o = with_state(&t, &state, &["plan", "--copy", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let want = state.join("dist/claude/sitesync.json");
    assert!(out(&o).contains(&want.display().to_string()), "{}", out(&o));
    assert!(t.requests().iter().all(|r| get(r, "op") != "status"));
}

// ---------- an adapter that asks for the build in status ----------

const DESCRIBE_STATUS_BUILD: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"status_build":true}"#;

#[test]
fn an_adapter_that_asks_for_the_build_gets_it_in_every_status() {
    let (t, d) = publishable("status-build");
    let mut rules = vec![rule(r#"{"op":"describe"}"#, &[DESCRIBE_STATUS_BUILD])];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    t.clear_log();
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let statuses: Vec<Value> = t
        .requests()
        .into_iter()
        .filter(|r| get(r, "op") == "status")
        .collect();
    let claude: Vec<&Value> = statuses
        .iter()
        .filter(|r| get(r, "copy") == "claude")
        .collect();
    // plan's, apply's before the publish, and apply's after it.
    assert_eq!(claude.len(), 3);
    let dist = fs::canonicalize(t.site.join("dist/claude")).unwrap();
    assert_eq!(get(claude[0], "dir"), dist.display().to_string());
    for r in &claude {
        assert_eq!(get(r, "digest"), d);
        assert!(Path::new(&get(r, "dir")).is_absolute());
    }
}

#[test]
fn an_adapter_that_does_not_ask_gets_no_build_in_status() {
    let (t, _) = publishable("no-status-build");
    t.clear_log();
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let statuses: Vec<Value> = t
        .requests()
        .into_iter()
        .filter(|r| get(r, "op") == "status")
        .collect();
    assert!(!statuses.is_empty());
    for r in &statuses {
        assert_eq!(get(r, "dir"), "");
        assert_eq!(get(r, "digest"), "");
    }
}

#[test]
fn a_plan_resumed_after_its_build_changed_is_refused() {
    let t = T::new("status-build-resume");
    for c in COPIES {
        t.dist(c, "a");
    }
    t.script(vec![
        rule(r#"{"op":"describe"}"#, &[DESCRIBE_STATUS_BUILD]),
        rule(r#"{"op":"status"}"#, &[NEEDS_READ]),
    ]);
    let o = t.with(&["plan"]);
    let order = order_of(&o);
    assert_eq!(code(&save(&t, &order, 1, "x")), 0);
    for c in COPIES {
        t.dist(c, "b");
    }
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("changed after plan stopped"),
        "{}",
        out(&o)
    );
}

// ---------- files: an image collection needs an adapter that sends files ----------

/// The test manifest with a `photos` collection that has an `image` field
/// and that only the `claude` copy writes.
fn with_photos(t: &T) {
    let photos = r#""photos": {
      "kind": "append", "reach": "git",
      "fields": {"photo": {"type": "image", "required": true, "max_bytes": 1048576},
                 "caption": {"type": "text", "max": 200}},
      "on": {"claude": "write", "chatgpt": {"link": "claude", "reason": "Photos are uploaded on Claude."}, "pages": {"none": true, "reason": "A page cannot take an upload."}}
    },
    "comments": {"#;
    let m = MANIFEST.replacen(r#""comments": {"#, photos, 1);
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    t.commit("photos");
}

#[test]
fn image_collection_on_adapter_without_files_is_refused() {
    let t = T::new("image-without-files");
    with_photos(&t);
    for c in COPIES {
        t.dist(c, "a");
    }
    t.script(vec![]);
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("photos: the manifest gives claude write access to image field photo, but its adapter does not send files; give claude link or none for photos"),
        "{text}"
    );
    assert!(!text.contains("gives chatgpt"), "{text}");
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("claude: nothing was planned or published"),
        "{}",
        out(&o)
    );
    assert!(
        out(&o).contains("give claude link or none for photos"),
        "{}",
        out(&o)
    );
    assert!(!t.plan_file().exists());
    t.git(&["switch", "--quiet", "-c", "pull-rows"]);
    let o = t.with(&["pull", "--from", "claude", "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("claude: nothing was pulled"),
        "{}",
        out(&o)
    );
    assert!(t.requests().is_empty(), "{:?}", t.requests());
    // A pull from a copy that only links to the image collection goes on.
    t.script(vec![rule(
        r#"{"op":"pull"}"#,
        &[r#"{"ok":true,"cursor":null,"complete":true}"#],
    )]);
    let o = t.with(&["pull", "--from", "chatgpt", "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn image_collection_on_adapter_with_files_passes_check() {
    let t = T::new("image-with-files");
    with_photos(&t);
    let d = DESCRIBE.replacen(r#""agent":true"#, r#""agent":true,"files":true"#, 1);
    t.script(vec![rule(r#"{"op":"describe"}"#, &[&d])]);
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn pull_request_for_image_collection_names_images_and_have() {
    let t = T::new("image-pull-have");
    with_photos(&t);
    // Rows git holds from claude, from chatgpt and from git; the same
    // host id appears on two hosts. The files they name are made up:
    // these rows never reach a rows check.
    let hash = |c: char| c.to_string().repeat(64);
    let mut rows = String::new();
    for (host, hid, c) in [
        ("claude", "r1-p2", 'b'),
        ("claude", "r1-p1", 'a'),
        ("chatgpt", "r9-p9", 'c'),
        ("git", "r1-p3", 'd'),
        ("chatgpt", "r1-p4", 'e'),
    ] {
        rows.push_str(&format!(
            "{{\"host\":\"{host}\",\"host_id\":\"{hid}\",\"id\":\"{host}:{hid}\",\"photo\":\"{}.png\"}}\n",
            hash(c)
        ));
    }
    fs::write(t.site.join("data/photos.jsonl"), rows).unwrap();
    t.commit("rows");
    t.git(&["switch", "--quiet", "-c", "pull-rows"]);
    let d = DESCRIBE.replacen(r#""agent":true"#, r#""agent":true,"files":true"#, 1);
    t.script(vec![
        rule(r#"{"op":"describe"}"#, &[&d]),
        rule(
            r#"{"op":"pull"}"#,
            &[r#"{"ok":true,"cursor":null,"complete":true}"#],
        ),
    ]);
    let o = t.with(&["pull", "--from", "claude", "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let reqs = t.requests();
    let of = |c: &str| -> Value {
        reqs.iter()
            .find(|r| get(r, "collection") == c)
            .cloned()
            .unwrap_or_else(|| panic!("no pull request for {c}: {reqs:?}"))
    };
    let Value::Obj(photos) = of("photos") else {
        panic!()
    };
    assert_eq!(
        photos.get("images"),
        Some(&parse(r#"{"photo":1048576}"#)),
        "{photos:?}"
    );
    assert_eq!(
        photos.get("have"),
        Some(&parse(r#"["r1-p1","r1-p2"]"#)),
        "{photos:?}"
    );
    // A collection without an image field gets neither key.
    for c in ["comments", "ratings"] {
        let Value::Obj(r) = of(c) else { panic!() };
        assert!(
            !r.contains_key("images") && !r.contains_key("have"),
            "{c}: {r:?}"
        );
    }
}

#[test]
fn pull_request_for_image_state_collection_names_images_without_have() {
    let t = T::new("image-pull-state");
    let m = MANIFEST.replacen(
        r#""stars": {"type": "int", "min": 1, "max": 5}},"#,
        r#""stars": {"type": "int", "min": 1, "max": 5}, "cover": {"type": "image"}},"#,
        1,
    );
    assert_ne!(m, MANIFEST);
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    t.commit("cover");
    t.git(&["switch", "--quiet", "-c", "pull-rows"]);
    let d = DESCRIBE.replacen(r#""agent":true"#, r#""agent":true,"files":true"#, 1);
    t.script(vec![
        rule(r#"{"op":"describe"}"#, &[&d]),
        rule(
            r#"{"op":"pull"}"#,
            &[r#"{"ok":true,"cursor":null,"complete":true}"#],
        ),
    ]);
    let o = t.with(&[
        "pull",
        "--from",
        "claude",
        "--collection",
        "ratings",
        "--default-branch",
        "main",
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let reqs = t.requests();
    let Some(Value::Obj(r)) = reqs.iter().find(|r| get(r, "collection") == "ratings") else {
        panic!("{reqs:?}")
    };
    assert_eq!(
        r.get("images"),
        Some(&parse(r#"{"cover":2097152}"#)),
        "{r:?}"
    );
    assert!(!r.contains_key("have"), "{r:?}");
}

// ---------- files: file lines in a pull answer ----------

/// Standard base64 with padding, for building file lines.
fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A small PNG whose width makes it different from every other.
fn tiny_png(width: u32) -> Vec<u8> {
    let chunk = |tag: &[u8; 4], data: &[u8]| {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    };
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    out.extend(chunk(b"IDAT", &[0x78, 0x9c]));
    out.extend(chunk(b"IEND", &[]));
    out
}

fn file_line(reference: &str, bytes: &[u8]) -> String {
    format!(
        r#"{{"file":{{"ref":"{reference}","sha256":"{}","base64":"{}"}}}}"#,
        sitesync_sdk::files::sha256_hex(bytes),
        base64(bytes)
    )
}

fn photo_row(id: &str, reference: &str) -> String {
    format!(r#"{{"row":{{"id":"{id}","fields":{{"photo":"{reference}"}}}}}}"#)
}

/// A test site with the photos collection, on a branch, whose claude
/// adapter says it sends files and answers the photos pull with `pages`:
/// (cursor sent, lines before the ok line, ok line).
fn photos_pull(name: &str, pages: &[(&str, Vec<String>, &str)]) -> T {
    let t = T::new(name);
    with_photos(&t);
    t.git(&["switch", "--quiet", "-c", "pull-rows"]);
    let d = DESCRIBE.replacen(r#""agent":true"#, r#""agent":true,"files":true"#, 1);
    let mut rules = vec![rule(r#"{"op":"describe"}"#, &[&d])];
    for (cursor, lines, last) in pages {
        let mut all: Vec<&str> = lines.iter().map(String::as_str).collect();
        all.push(last);
        rules.push(rule(
            &format!(r#"{{"op":"pull","collection":"photos","cursor":{cursor}}}"#),
            &all,
        ));
    }
    t.script(rules);
    t
}

fn pull_photos(t: &T, extra: &[&str]) -> Output {
    let mut args = vec![
        "pull",
        "--from",
        "claude",
        "--collection",
        "photos",
        "--default-branch",
        "main",
    ];
    args.extend_from_slice(extra);
    t.with(&args)
}

/// Nothing under data/ changed: no rows file and no files folder.
fn nothing_written(t: &T) {
    assert!(!t.site.join("data/photos.jsonl").exists());
    assert!(!t.site.join("data/files").exists());
    assert_eq!(t.git(&["status", "--porcelain", "--", "."]), "");
}

#[test]
fn same_ref_with_other_bytes_on_a_later_page_is_refused() {
    let t = photos_pull(
        "file-same-ref",
        &[
            (
                "null",
                vec![
                    photo_row("r1", "asset-9"),
                    file_line("asset-9", &tiny_png(1)),
                ],
                r#"{"ok":true,"cursor":"p2"}"#,
            ),
            (
                "\"p2\"",
                vec![
                    photo_row("r2", "asset-9"),
                    file_line("asset-9", &tiny_png(2)),
                ],
                r#"{"ok":true,"cursor":null,"complete":true}"#,
            ),
        ],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the adapter sent ref asset-9 twice with different bytes"),
        "{}",
        out(&o)
    );
    nothing_written(&t);
}

#[test]
fn same_ref_with_the_same_bytes_on_two_pages_is_one_file() {
    let png = tiny_png(1);
    let t = photos_pull(
        "file-same-ref-same-bytes",
        &[
            (
                "null",
                vec![photo_row("r1", "asset-9"), file_line("asset-9", &png)],
                r#"{"ok":true,"cursor":"p2"}"#,
            ),
            (
                "\"p2\"",
                vec![photo_row("r2", "asset-9"), file_line("asset-9", &png)],
                r#"{"ok":true,"cursor":null,"complete":true}"#,
            ),
        ],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!out(&o).contains("ignored file lines"), "{}", out(&o));
}

#[test]
fn file_flood_without_flag_is_refused() {
    let mut lines = Vec::new();
    for i in 0..201u32 {
        lines.push(photo_row(&format!("r{i}"), &format!("asset-{i}")));
        lines.push(file_line(&format!("asset-{i}"), &tiny_png(i + 1)));
    }
    let t = photos_pull(
        "file-flood",
        &[(
            "null",
            lines,
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the adapter sent 201 new files"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("--allow-large-files"), "{}", out(&o));
    nothing_written(&t);
    let o = pull_photos(&t, &["--allow-large-files"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn unnamed_file_line_is_not_written() {
    let t = photos_pull(
        "file-unnamed",
        &[(
            "null",
            vec![
                photo_row("r1", "asset-1"),
                file_line("asset-1", &tiny_png(1)),
                file_line("asset-2", &tiny_png(2)),
            ],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("ignored file lines that no row names: 1"),
        "{}",
        out(&o)
    );
    assert_eq!(file_names(&t), vec![stored(&tiny_png(1)).0]);
}

#[test]
fn skipped_line_is_reported() {
    let t = photos_pull(
        "file-skipped",
        &[(
            "null",
            vec![r#"{"skipped":{"id":"r7","reason":"the asset is over max_bytes"}}"#.to_string()],
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        )],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("photos: the adapter skipped row r7: the asset is over max_bytes"),
        "{}",
        out(&o)
    );
}

#[test]
fn files_from_pages_before_an_agent_step_are_kept_for_resume() {
    let t = photos_pull("file-resume", &[]);
    // Page 2 needs an agent step first; after it, the adapter sends the
    // same ref with other bytes, which only the saved first page shows.
    let d = DESCRIBE.replacen(r#""agent":true"#, r#""agent":true,"files":true"#, 1);
    let mut needs = rule(
        r#"{"op":"pull","collection":"photos","cursor":"p2"}"#,
        &[NEEDS_READ],
    );
    needs = set(needs, "round", Value::Int(0));
    let later = rule(
        r#"{"op":"pull","collection":"photos","cursor":"p2"}"#,
        &[
            &file_line("asset-9", &tiny_png(2)),
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        ],
    );
    let first = rule(
        r#"{"op":"pull","collection":"photos","cursor":null}"#,
        &[
            &photo_row("r1", "asset-9"),
            &file_line("asset-9", &tiny_png(1)),
            r#"{"ok":true,"cursor":"p2"}"#,
        ],
    );
    t.script(vec![
        rule(r#"{"op":"describe"}"#, &[&d]),
        first,
        needs,
        later,
    ]);
    let o = pull_photos(&t, &[]);
    let order = order_of(&o);
    assert_eq!(code(&save(&t, &order, 1, "{\"slug\":\"x\"}")), 0);
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the adapter sent ref asset-9 twice with different bytes"),
        "{}",
        out(&o)
    );
    nothing_written(&t);
}

// ---------- files: image values resolved and files written by pull ----------

/// A PNG's name and bytes in `data/files/` once the core rebuilds it.
fn stored(png: &[u8]) -> (String, Vec<u8>) {
    let (kind, rebuilt) = sitesync_sdk::files::rebuild_image(png).unwrap();
    (
        format!(
            "{}.{}",
            sitesync_sdk::files::sha256_hex(&rebuilt),
            kind.extension()
        ),
        rebuilt,
    )
}

/// Make the photos collection a `state` collection, on the pull branch.
fn photos_as_state(t: &T) {
    let path = t.site.join("sitesync.json");
    let m = fs::read_to_string(&path).unwrap().replacen(
        "\"photos\": {\n      \"kind\": \"append\"",
        "\"photos\": {\n      \"kind\": \"state\"",
        1,
    );
    assert!(m.contains("\"kind\": \"state\", \"reach\": \"git\",\n      \"fields\": {\"photo\""));
    fs::write(path, m).unwrap();
}

/// Commit claude rows of photos, (host id, caption, PNG), and their files.
fn seed_photos(t: &T, rows: &[(&str, &str, &[u8])]) -> String {
    let files = t.site.join("data/files");
    fs::create_dir_all(&files).unwrap();
    let mut text = String::new();
    for (id, caption, png) in rows {
        let (name, bytes) = stored(png);
        fs::write(files.join(&name), bytes).unwrap();
        text.push_str(&format!(
            r#"{{"caption":"{caption}","host":"claude","host_id":"{id}","id":"claude:{id}","photo":"{name}"}}"#
        ));
        text.push('\n');
    }
    fs::write(t.site.join("data/photos.jsonl"), &text).unwrap();
    t.commit("seed photos");
    text
}

fn file_names(t: &T) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(t.site.join("data/files"))
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn photos_text(t: &T) -> String {
    fs::read_to_string(t.site.join("data/photos.jsonl")).unwrap_or_default()
}

fn captioned(id: &str, caption: &str, reference: &str) -> String {
    format!(r#"{{"row":{{"id":"{id}","fields":{{"photo":"{reference}","caption":"{caption}"}}}}}}"#)
}

const LAST: &str = r#"{"ok":true,"cursor":null,"complete":true}"#;

#[test]
fn row_pointing_to_missing_file_is_skipped() {
    let png = tiny_png(1);
    let t = photos_pull(
        "file-missing",
        &[(
            "null",
            vec![
                photo_row("r1", "asset-9"),
                photo_row("r2", "asset-1"),
                file_line("asset-1", &png),
            ],
            LAST,
        )],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains(
            r#"! skipped "claude:r1": "photo: the pull carried no file for asset-9, and it names no file in data/files""#
        ),
        "{}",
        out(&o)
    );
    let (name, bytes) = stored(&png);
    let text = photos_text(&t);
    assert!(!text.contains("claude:r1"), "{text}");
    assert!(
        text.contains(&format!(r#""id":"claude:r2","photo":"{name}""#)),
        "{text}"
    );
    assert_eq!(file_names(&t), vec![name.clone()]);
    assert_eq!(
        fs::read(t.site.join("data/files").join(&name)).unwrap(),
        bytes
    );
    assert!(out(&o).contains("data/files: wrote 1 files"), "{}", out(&o));
    let o = t.with(&["check"]);
    assert!(!out(&o).contains("data/files"), "{}", out(&o));
}

#[test]
fn two_rows_share_one_file() {
    let png = tiny_png(3);
    let t = photos_pull(
        "file-shared",
        &[(
            "null",
            vec![
                photo_row("r1", "asset-9"),
                photo_row("r2", "asset-9"),
                file_line("asset-9", &png),
            ],
            LAST,
        )],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let (name, _) = stored(&png);
    let text = photos_text(&t);
    assert_eq!(
        text.matches(&format!(r#""photo":"{name}""#)).count(),
        2,
        "{text}"
    );
    assert_eq!(file_names(&t), vec![name]);
}

#[test]
fn restored_row_naming_a_git_file_is_kept() {
    let png = tiny_png(4);
    let (name, bytes) = stored(&png);
    let t = photos_pull(
        "file-restored",
        &[("null", vec![photo_row("r1", &name)], LAST)],
    );
    let files = t.site.join("data/files");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join(&name), &bytes).unwrap();
    t.commit("a file in git");
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        photos_text(&t).contains(&format!(r#""id":"claude:r1","photo":"{name}""#)),
        "{}",
        out(&o)
    );
    assert_eq!(file_names(&t), vec![name]);
}

#[test]
fn skipped_state_row_keeps_its_git_version() {
    let (a, b, c, d) = (tiny_png(11), tiny_png(12), tiny_png(13), tiny_png(14));
    let (new_name, _) = stored(&d);
    let t = photos_pull(
        "file-state-skip",
        &[(
            "null",
            vec![
                captioned("a1", "changed", "asset-new"),
                captioned("a2", "changed", &stored(&b).0),
                captioned("a3", "changed", "asset-gone"),
                file_line("asset-new", &d),
                r#"{"skipped":{"id":"a4","reason":"the asset is over max_bytes"}}"#.to_string(),
            ],
            LAST,
        )],
    );
    photos_as_state(&t);
    let e = tiny_png(15);
    let git = seed_photos(
        &t,
        &[
            ("a1", "old", &a),
            ("a2", "old", &b),
            ("a3", "old", &c),
            ("a4", "old", &e),
        ],
    );
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = photos_text(&t);
    let line = |id: &str| {
        text.lines()
            .find(|l| l.contains(&format!(r#""id":"claude:{id}""#)))
            .unwrap_or_else(|| panic!("{id} missing: {text}"))
            .to_string()
    };
    let old = |id: &str| {
        git.lines()
            .find(|l| l.contains(&format!(r#""id":"claude:{id}""#)))
            .unwrap()
            .to_string()
    };
    assert_eq!(line("a3"), old("a3"));
    assert_eq!(line("a4"), old("a4"));
    assert!(line("a1").contains(r#""caption":"changed""#), "{text}");
    assert!(line("a1").contains(&new_name), "{text}");
    assert!(line("a2").contains(r#""caption":"changed""#), "{text}");
    assert!(!out(&o).contains("\n- "), "{}", out(&o));
    // a1's old file is no longer named, so the pull removed it.
    let mut want = vec![stored(&b).0, stored(&c).0, new_name, stored(&e).0];
    want.sort();
    assert_eq!(file_names(&t), want);
    assert!(
        out(&o).contains(&format!("data/files: removed {}", stored(&a).0)),
        "{}",
        out(&o)
    );
}

#[test]
fn removal_guard_leaves_files_unchanged() {
    let (a, b, c, d) = (tiny_png(21), tiny_png(22), tiny_png(23), tiny_png(24));
    let t = photos_pull(
        "file-guard",
        &[(
            "null",
            vec![captioned("n1", "new", "asset-1"), file_line("asset-1", &d)],
            LAST,
        )],
    );
    photos_as_state(&t);
    let git = seed_photos(&t, &[("a1", "x", &a), ("a2", "x", &b), ("a3", "x", &c)]);
    let before = file_names(&t);
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("--allow-removal"), "{}", out(&o));
    assert_eq!(file_names(&t), before);
    assert_eq!(photos_text(&t), git);
    assert_eq!(t.git(&["status", "--porcelain", "--", "."]), "");
}

#[test]
fn duplicate_append_row_with_other_image_writes_no_file() {
    let (a, b) = (tiny_png(31), tiny_png(32));
    let t = photos_pull(
        "file-duplicate",
        &[(
            "null",
            vec![captioned("r1", "x", "asset-2"), file_line("asset-2", &b)],
            LAST,
        )],
    );
    let git = seed_photos(&t, &[("r1", "x", &a)]);
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(photos_text(&t), git);
    assert_eq!(file_names(&t), vec![stored(&a).0]);
    assert!(!out(&o).contains("data/files: wrote"), "{}", out(&o));
}

#[test]
fn removed_photo_row_removes_its_file() {
    let (a, b, c) = (tiny_png(41), tiny_png(42), tiny_png(43));
    let t = photos_pull(
        "file-removed",
        &[(
            "null",
            vec![
                captioned("a1", "x", &stored(&a).0),
                captioned("a2", "x", &stored(&b).0),
            ],
            LAST,
        )],
    );
    photos_as_state(&t);
    seed_photos(&t, &[("a1", "x", &a), ("a2", "x", &b), ("a3", "x", &c)]);
    let o = pull_photos(&t, &[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains(r#"- "claude:a3""#), "{}", out(&o));
    assert!(!photos_text(&t).contains("claude:a3"));
    let mut want = vec![stored(&a).0, stored(&b).0];
    want.sort();
    assert_eq!(file_names(&t), want);
    assert!(
        out(&o).contains(&format!(
            "data/files: removed {}, which no row names",
            stored(&c).0
        )),
        "{}",
        out(&o)
    );
}

#[test]
fn rows_file_for_image_collection_is_refused() {
    let t = T::new("rows-file-photos");
    with_photos(&t);
    t.git(&["switch", "--quiet", "-c", "pull-rows"]);
    // The value names a file name in the form git keeps, which a rows file
    // could otherwise use to point a row at any file it likes.
    let name = format!("{}.png", "a".repeat(64));
    let rows = t.cfg.join("rows.json");
    fs::write(
        &rows,
        format!(r#"[{{"id":"r1","fields":{{"photo":"{name}"}}}}]"#),
    )
    .unwrap();
    let o = t.with(&[
        "pull",
        "--from",
        "claude",
        "--collection",
        "photos",
        "--default-branch",
        "main",
        rows.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("images arrive only through an adapter"),
        "{}",
        out(&o)
    );
    nothing_written(&t);
    assert!(t.requests().is_empty(), "{:?}", t.requests());
}

// ---------- plan --restore ----------

const DESCRIBE_RESTORE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"restore":true,"limits":{"bytes":20971520}}"#;

/// A checkout where `claude` has a record and git holds rows pulled from
/// `claude`, from `chatgpt` and written in git.
fn restorable(name: &str) -> T {
    let t = T::new(name);
    fs::create_dir_all(t.site.join("records")).unwrap();
    fs::write(
        t.site.join("records/claude.json"),
        format!(
            r#"{{"address":"https://example.test/claude","commit":"{}","copy":"claude","digest":"sha256:{}","host_id":"claude-1","site":"reading-list","v":1}}"#,
            "0".repeat(40),
            "1".repeat(64)
        ),
    )
    .unwrap();
    let comment = |host: &str, hid: &str, author: &str, text: &str| {
        format!(
            r#"{{"author_id":"{author}","book":"dune","created_at":"2026-12-14T15:04:05Z","host":"{host}","host_id":"{hid}","id":"{host}:{hid}","text":"{text}"}}"#
        )
    };
    fs::write(
        t.site.join("data/comments.jsonl"),
        [
            comment("chatgpt", "u3-c1", "u3", "From the other copy."),
            comment("claude", "u1-c1", "u1", "Still on the host."),
            comment("claude", "u2-c1", "u2", "Lost one."),
            comment("claude", "u2-c2", "u2", "Lost two."),
            comment("git", "g1", "u9", "Written in git."),
        ]
        .join("\n")
            + "\n",
    )
    .unwrap();
    fs::write(
        t.site.join("data/ratings.jsonl"),
        r#"{"author_id":"u1","book":"dune","host":"claude","host_id":"u1-dune","id":"claude:u1-dune","stars":4}"#
            .to_string()
            + "\n",
    )
    .unwrap();
    t.commit("rows and a record");
    t
}

/// The list reads of `comments` and `ratings` on `claude`: the host holds
/// one comment of `u1`, whose list exists, and no rating.
fn list_rules() -> Vec<Value> {
    vec![
        rule(
            r#"{"op":"pull","copy":"claude","collection":"comments","lists":true}"#,
            &[
                r#"{"row":{"id":"u1-c1","at":"2026-12-14T15:04:05Z","author":{"id":"u1"},"fields":{"book":"dune","text":"Still on the host."}}}"#,
                r#"{"list":{"author":"u1"}}"#,
                r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#,
            ],
        ),
        rule(
            r#"{"op":"pull","copy":"claude","collection":"ratings","lists":true}"#,
            &[r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#],
        ),
    ]
}

fn with_restore(mut rules: Vec<Value>) -> Vec<Value> {
    rules.insert(0, rule(r#"{"op":"describe"}"#, &[DESCRIBE_RESTORE]));
    rules
}

#[test]
fn restore_refuses_adapter_without_restore() {
    let t = restorable("restore-no-restore");
    t.script(list_rules());
    let o = t.with(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("does not say restore"), "{}", out(&o));
    assert!(t.requests().is_empty(), "{:?}", t.requests());
    assert!(!t.plan_file().exists());
}

#[test]
fn restore_plan_prints_every_row() {
    let t = restorable("restore-prints");
    t.script(with_restore(list_rules()));
    let o = t.with(&["plan", "--restore", "claude", "--detailed-exitcode"]);
    assert_eq!(code(&o), 3, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("claude: record address https://example.test/claude host_id claude-1"),
        "{text}"
    );
    for line in [
        r#"  claude:u2-c1 author u2 time 2026-12-14T15:04:05Z: {"book":"dune","text":"Lost one."}"#,
        r#"  claude:u2-c2 author u2 time 2026-12-14T15:04:05Z: {"book":"dune","text":"Lost two."}"#,
        r#"  claude:u1-dune author u1 time -: {"book":"dune","stars":4}"#,
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    for absent in ["claude:u1-c1 ", "chatgpt:", "git:g1"] {
        assert!(!text.contains(absent), "{absent}\n{text}");
    }
    // Every request was a list read with no have.
    let reqs = t.requests();
    assert_eq!(reqs.len(), 2, "{reqs:?}");
    for r in &reqs {
        assert_eq!(get(r, "lists"), "true");
        assert_eq!(get(r, "have"), "");
    }
    let plan = parse(&fs::read_to_string(t.plan_file()).unwrap());
    let Value::Obj(p) = &plan else { panic!() };
    let Some(Value::Arr(steps)) = p.get("restores") else {
        panic!("{plan:?}")
    };
    assert_eq!(steps.len(), 2);
    assert_eq!(get(&steps[0], "host_id"), "claude-1");
    assert_eq!(get(&steps[0], "held"), r#"["claude:u1-c1"]"#);
    assert_eq!(get(&steps[0], "lists"), r#"["u1"]"#);
}

#[test]
fn restore_plan_skips_a_collection_whose_host_holds_a_row_git_lacks() {
    let t = restorable("restore-new-row");
    let mut rules = list_rules();
    rules[0] = rule(
        r#"{"op":"pull","copy":"claude","collection":"comments","lists":true}"#,
        &[
            r#"{"row":{"id":"u1-c9","author":{"id":"u1"},"fields":{"book":"dune","text":"New."}}}"#,
            r#"{"list":{"author":"u1"}}"#,
            r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#,
        ],
    );
    t.script(with_restore(rules));
    let o = t.with(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains(
            "comments: nothing planned: the host holds claude:u1-c9, which git lacks; pull first"
        ),
        "{}",
        out(&o)
    );
    assert!(!out(&o).contains("Lost one."), "{}", out(&o));
}

#[test]
fn repeated_list_author_across_pages_is_refused() {
    let t = restorable("restore-repeated-author");
    let mut rules = vec![
        rule(
            r#"{"op":"pull","copy":"claude","collection":"comments","lists":true,"cursor":null}"#,
            &[
                r#"{"list":{"author":"u1"}}"#,
                r#"{"ok":true,"cursor":"p2"}"#,
            ],
        ),
        rule(
            r#"{"op":"pull","copy":"claude","collection":"comments","lists":true,"cursor":"p2"}"#,
            &[
                r#"{"list":{"author":"u1"}}"#,
                r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#,
            ],
        ),
    ];
    rules.extend(list_rules().into_iter().skip(1));
    t.script(with_restore(rules));
    let o = t.with(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("names reader"), "{}", out(&o));
    assert!(!t.plan_file().exists());
}

#[test]
fn restore_plan_refuses_a_copy_without_a_record() {
    let t = restorable("restore-no-record");
    fs::remove_file(t.site.join("records/claude.json")).unwrap();
    t.commit("no record");
    t.script(with_restore(list_rules()));
    let o = t.with(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("has no record"), "{}", out(&o));
    assert!(t.requests().is_empty(), "{:?}", t.requests());
}

#[test]
fn restore_plan_continues_after_the_agent_step() {
    let t = restorable("restore-agent");
    let mut rules = list_rules();
    for r in rules.iter_mut() {
        *r = set(r.clone(), "round", Value::Int(1));
    }
    rules.insert(
        0,
        set(
            rule(
                r#"{"op":"pull","copy":"claude","lists":true}"#,
                &[r#"{"ok":true,"needs":[{"tool":"db_list","args":{}}]}"#],
            ),
            "round",
            Value::Int(0),
        ),
    );
    t.script(with_restore(rules));
    let o = t.with(&["plan", "--restore", "claude"]);
    let order = order_of(&o);
    assert_eq!(code(&save(&t, &order, 1, "{}")), 0);
    let o = t.with(&["resume", &order]);
    let order = order_of(&o);
    assert_eq!(code(&save(&t, &order, 1, "{}")), 0);
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("claude:u2-c2 author u2"), "{}", out(&o));
    assert!(out(&o).contains("2 restore steps"), "{}", out(&o));
}

// ---------- apply with restore steps ----------

const C_U1: &str = r#"{"row":{"id":"u1-c1","at":"2026-12-14T15:04:05Z","author":{"id":"u1"},"fields":{"book":"dune","text":"Still on the host."}}}"#;
const C_U2A: &str = r#"{"row":{"id":"u2-c1","at":"2026-12-14T15:04:05Z","author":{"id":"u2"},"fields":{"book":"dune","text":"Lost one."}}}"#;
const C_U2B: &str = r#"{"row":{"id":"u2-c2","at":"2026-12-14T15:04:05Z","author":{"id":"u2"},"fields":{"book":"dune","text":"Lost two."}}}"#;
const C_U4: &str = r#"{"row":{"id":"u4-c1","at":"2026-12-14T15:04:05Z","author":{"id":"u4"},"fields":{"book":"dune","text":"Fourth reader."}}}"#;
const R_U1: &str =
    r#"{"row":{"id":"u1-dune","author":{"id":"u1"},"fields":{"book":"dune","stars":4}}}"#;
const LIST_U1: &str = r#"{"list":{"author":"u1"}}"#;
const LIST_U2: &str = r#"{"list":{"author":"u2"}}"#;
const LIST_U4: &str = r#"{"list":{"author":"u4"}}"#;
const LAST_LIST: &str = r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#;

/// A list read of `col` on `claude` answered with `lines` while the fake
/// adapter's state is `state`.
fn list_in(state: &str, col: &str, lines: &[&str]) -> Value {
    let mut all = lines.to_vec();
    all.push(LAST_LIST);
    set(
        rule(
            &format!(r#"{{"op":"pull","copy":"claude","collection":"{col}","lists":true}}"#),
            &all,
        ),
        "if_state",
        Value::Str(state.into()),
    )
}

/// A `restore` of `col` answered with a count of `n`, moving the fake
/// adapter's state to `next`.
fn restore_rule(col: &str, n: usize, next: &str) -> Value {
    set(
        rule(
            &format!(r#"{{"op":"restore","copy":"claude","collection":"{col}"}}"#),
            &[&format!(r#"{{"ok":true,"restored":{n}}}"#)],
        ),
        "then_state",
        Value::Str(next.into()),
    )
}

/// The host as `plan --restore` saw it, in state "", after the comments are
/// restored, in state "c", and after both collections are, in state "done".
fn restore_host() -> Vec<Value> {
    vec![
        list_in("", "comments", &[C_U1, LIST_U1]),
        list_in("", "ratings", &[]),
        list_in("c", "comments", &[C_U1, C_U2A, C_U2B, LIST_U1, LIST_U2]),
        list_in("c", "ratings", &[]),
        list_in("done", "comments", &[C_U1, C_U2A, C_U2B, LIST_U1, LIST_U2]),
        list_in("done", "ratings", &[R_U1, LIST_U1]),
    ]
}

/// Plan a restore to `claude` with the host in state "", and clear the log.
fn plan_restore(t: &T, mut rules: Vec<Value>) {
    rules.extend(restore_host());
    t.script(with_restore(rules));
    t.set_state("");
    let o = t.with(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    t.clear_log();
}

fn restore_ops(t: &T) -> Vec<String> {
    t.requests()
        .iter()
        .map(|r| format!("{} {}", get(r, "op"), get(r, "collection")))
        .collect()
}

#[test]
fn restore_then_plan_and_pull_change_nothing() {
    let t = restorable("restore-apply");
    plan_restore(
        &t,
        vec![
            restore_rule("comments", 2, "c"),
            restore_rule("ratings", 1, "done"),
        ],
    );
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("claude comments: restored; the host now holds all 2 planned rows"),
        "{}",
        out(&o)
    );
    assert_eq!(
        restore_ops(&t),
        [
            "pull comments",
            "restore comments",
            "pull comments",
            "pull ratings",
            "restore ratings",
            "pull ratings"
        ]
    );
    let reqs = t.requests();
    assert_eq!(get(&reqs[1], "rows").matches("\"id\"").count(), 2);
    // A second plan finds nothing to restore.
    let o = t.with(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let plan = fs::read_to_string(t.plan_file()).unwrap();
    assert!(!plan.contains("\"restores\""), "{plan}");
    // A pull brings back exactly the rows git holds.
    let mut rules = restore_host();
    rules.push(rule(
        r#"{"op":"pull","copy":"claude","collection":"comments"}"#,
        &[
            C_U1,
            C_U2A,
            C_U2B,
            r#"{"ok":true,"cursor":null,"complete":true}"#,
        ],
    ));
    rules.push(rule(
        r#"{"op":"pull","copy":"claude","collection":"ratings"}"#,
        &[R_U1, r#"{"ok":true,"cursor":null,"complete":true}"#],
    ));
    rules.push(rule(
        r#"{"op":"pull"}"#,
        &[r#"{"ok":true,"cursor":null,"complete":true}"#],
    ));
    t.script(with_restore(rules));
    t.git(&["switch", "--quiet", "-c", "rows"]);
    let o = t.with(&["pull", "--from", "claude", "--default-branch", "main"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.git(&["status", "--porcelain", "--", "."]).trim(), "");
}

#[test]
fn restore_refused_when_record_host_id_changed() {
    let t = restorable("restore-host-id");
    plan_restore(&t, vec![restore_rule("comments", 2, "c")]);
    // The plan was made for another artifact than the record names now.
    let plan = fs::read_to_string(t.plan_file()).unwrap();
    fs::write(t.plan_file(), plan.replace("\"claude-1\"", "\"claude-0\"")).unwrap();
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the record now names host_id"),
        "{}",
        out(&o)
    );
    assert!(t.requests().is_empty(), "{:?}", t.requests());
}

#[test]
fn restore_refused_when_host_changed_since_plan() {
    let t = restorable("restore-host-changed");
    let new_row =
        r#"{"row":{"id":"u1-c9","author":{"id":"u1"},"fields":{"book":"dune","text":"New."}}}"#;
    plan_restore(
        &t,
        vec![
            list_in("new", "comments", &[C_U1, new_row, LIST_U1]),
            restore_rule("comments", 2, "c"),
        ],
    );
    t.set_state("new");
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the host changed since the plan"),
        "{}",
        out(&o)
    );
    assert_eq!(restore_ops(&t), ["pull comments"]);
}

#[test]
fn restore_refused_when_reader_started_a_list_since_plan() {
    let t = restorable("restore-new-list");
    plan_restore(
        &t,
        vec![
            list_in("list", "comments", &[C_U1, LIST_U1, LIST_U2]),
            restore_rule("comments", 2, "c"),
        ],
    );
    t.set_state("list");
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("reader \"u2\" started a list"),
        "{}",
        out(&o)
    );
    assert_eq!(restore_ops(&t), ["pull comments"]);
}

#[test]
fn restore_resumes_after_stopping_halfway() {
    let t = restorable("restore-halfway");
    let mut rows = t.rows("comments");
    rows.push_str(r#"{"author_id":"u4","book":"dune","created_at":"2026-12-14T15:04:05Z","host":"claude","host_id":"u4-c1","id":"claude:u4-c1","text":"Fourth reader."}"#);
    rows.push('\n');
    fs::write(t.site.join("data/comments.jsonl"), rows).unwrap();
    t.commit("a fourth reader");
    // A restore that stopped after writing u2's list; the host holds no u4.
    plan_restore(
        &t,
        vec![
            list_in("half", "comments", &[C_U1, C_U2A, C_U2B, LIST_U1, LIST_U2]),
            list_in("half", "ratings", &[R_U1, LIST_U1]),
            list_in(
                "all",
                "comments",
                &[C_U1, C_U2A, C_U2B, C_U4, LIST_U1, LIST_U2, LIST_U4],
            ),
            list_in("all", "ratings", &[R_U1, LIST_U1]),
            restore_rule("comments", 1, "all"),
        ],
    );
    t.set_state("half");
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let reqs = t.requests();
    assert_eq!(get(&reqs[1], "op"), "restore");
    let sent = get(&reqs[1], "rows");
    assert!(
        sent.contains("claude:u4-c1") && !sent.contains("u2-c1"),
        "{sent}"
    );
    assert!(
        out(&o).contains("claude ratings: the host already holds all 1 planned rows"),
        "{}",
        out(&o)
    );
}

#[test]
fn restore_reported_but_not_written_is_caught() {
    let t = restorable("restore-not-written");
    // The adapter says it restored both rows and the state stays "".
    plan_restore(&t, vec![restore_rule("comments", 2, "")]);
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("after the restore the host lacks \"claude:u2-c1\""),
        "{}",
        out(&o)
    );
}

#[test]
fn resume_after_restore_write_completes() {
    let t = restorable("restore-resume");
    let env = t.fake_env();
    let fake = fake();
    let entry = format!(
        r#"{{"program": "{fake}", "env": {env}, "tools": {{"read": ["db_list"], "write": ["publish_files"], "restore": ["host_write"]}}}}"#
    );
    t.adapters(Some(&format!(
        r#"{{"v": 1, "adapters": {{"claude": {entry}, "chatgpt": {entry}, "pages": {entry}}}}}"#
    )));
    // The agent's write moves the host to "c"; the adapter then counts.
    let needs = set(
        set(
            rule(
                r#"{"op":"restore","copy":"claude","collection":"comments"}"#,
                &[r#"{"ok":true,"needs":[{"tool":"host_write","args":{}}]}"#],
            ),
            "round",
            Value::Int(0),
        ),
        "then_state",
        Value::Str("c".into()),
    );
    plan_restore(
        &t,
        vec![
            needs,
            restore_rule("comments", 2, "c"),
            restore_rule("ratings", 1, "done"),
        ],
    );
    let o = apply(&t);
    let order = order_of(&o);
    assert_eq!(code(&save(&t, &order, 1, "{}")), 0);
    t.clear_log();
    let o = t.with(&["resume", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    // The resumed write is sent again with its result, and no read of the
    // host comes before it.
    let reqs = t.requests();
    assert_eq!(get(&reqs[0], "op"), "restore", "{reqs:?}");
    assert!(!get(&reqs[0], "rounds").is_empty());
    assert_eq!(
        restore_ops(&t),
        [
            "restore comments",
            "pull comments",
            "pull ratings",
            "restore ratings",
            "pull ratings"
        ]
    );
}

// ---------- build fit ----------

/// A describe answer, for every copy, that reports an exact-path host serving `html` and
/// `js` files, at most 511 of them.
const EXACT_DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"limits":{"files":511,"types":["html","js"]},"paths":"exact"}"#;

#[test]
fn plan_refuses_a_build_its_host_cannot_serve_before_any_status_request() {
    let t = T::new("plan-unfit");
    t.dist("claude", "a");
    for c in ["chatgpt", "pages"] {
        t.dist(c, "a");
    }
    let claude = t.site.join("dist/claude");
    fs::write(claude.join("talk.vtt"), "WEBVTT").unwrap();
    fs::write(claude.join("index.html"), r#"<a href="notes">n</a>"#).unwrap();
    let mut rules = vec![rule(r#"{"op":"describe"}"#, &[EXACT_DESCRIBE])];
    rules.extend(status_rules(&[
        ("claude", ""),
        ("chatgpt", ""),
        ("pages", ""),
    ]));
    t.script(rules);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("claude: nothing was planned or published"),
        "{text}"
    );
    assert!(text.contains("talk.vtt (.vtt)"), "{text}");
    assert!(text.contains(r#"index.html links to "notes""#), "{text}");
    assert!(
        t.requests().is_empty(),
        "no status request: {:?}",
        t.requests()
    );
    assert!(!t.plan_file().exists());
    assert!(!t.site.join(".sitesync/orders").exists());
}

#[test]
fn check_with_adapters_reports_a_build_its_host_cannot_serve_and_asks_only_describe() {
    let t = T::new("check-unfit");
    t.dist("claude", "a");
    fs::write(t.site.join("dist/claude/talk.vtt"), "WEBVTT").unwrap();
    t.script(vec![rule(r#"{"op":"describe"}"#, &[EXACT_DESCRIBE])]);
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("claude: files of a type its host does not serve: talk.vtt (.vtt)"),
        "{}",
        out(&o)
    );
    assert!(t.requests().is_empty(), "{:?}", t.requests());
}

#[test]
fn check_with_adapters_passes_a_copy_not_built_yet() {
    let t = T::new("check-unbuilt");
    t.script(vec![rule(r#"{"op":"describe"}"#, &[EXACT_DESCRIBE])]);
    let o = t.with(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

/// An apply stopped for an agent, its order under `<site>/.sitesync/`.
fn stopped_apply(name: &str) -> (T, String) {
    let (t, d) = publishable(name);
    let mut rules = vec![set(
        rule(
            r#"{"op":"publish"}"#,
            &[r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"a"}}]}"#],
        ),
        "round",
        Value::Int(0),
    )];
    rules.extend(publish_rules(&d, false));
    t.script(rules);
    assert_eq!(code(&t.with(&["plan"])), 0);
    let o = apply(&t);
    assert_eq!(code(&o), 4, "{}", out(&o));
    (t, order_of(&o))
}

/// Move an order's kept hash from the person's folder to `to`.
fn move_hash(order: &str, to: &Path) {
    let id = Path::new(order).file_name().unwrap();
    fs::create_dir_all(to).unwrap();
    fs::rename(orders_dir().join(id), to.join(id)).unwrap();
}

/// Refused with exit 2, with no tool call printed and no adapter started.
fn refused_quietly(t: &T, o: &Output) -> String {
    assert_eq!(code(o), 2, "{}", out(o));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(!stdout.contains("get_artifact"), "{stdout}");
    assert!(t.log_lines().is_empty(), "an adapter started");
    out(o)
}

#[test]
fn order_show_refuses_a_forged_order_with_its_hash_committed_in_the_site_folder() {
    let (t, order) = stopped_apply("forged-order-hash-in-site");
    // The repository carries the order and a matching hash beside it.
    move_hash(&order, &t.site.join(".sitesync").join("orders"));
    t.clear_log();
    let o = t.run(&["order", "show", &order]);
    let text = refused_quietly(&t, &o);
    assert!(text.contains(orders_dir().to_str().unwrap()), "{text}");
    t.clear_log();
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    let text = refused_quietly(&t, &o);
    assert!(text.contains("no hash is kept"), "{text}");
}

#[test]
fn order_from_older_sitesync_refused_with_run_again() {
    let (t, order) = stopped_apply("older-order-hash");
    // An older sitesync kept the hash in <state>/orders/<id>.
    let state = Path::new(&order).parent().unwrap().parent().unwrap();
    move_hash(&order, &state.join("orders"));
    t.clear_log();
    let o = t.with(&["resume", &order, "--default-branch", "main"]);
    let text = refused_quietly(&t, &o);
    assert!(text.contains(orders_dir().to_str().unwrap()), "{text}");
    assert!(text.contains("older sitesync"), "{text}");
    assert!(text.contains("run the command again"), "{text}");
}

#[test]
fn order_show_refuses_a_hash_folder_inside_the_checkout() {
    let (t, order) = stopped_apply("order-hash-folder-in-checkout");
    // XDG_STATE_HOME points inside the checkout, at a matching hash.
    let xdg = t.repo.join("xdg");
    let inside = xdg.join("sitesync").join("orders");
    move_hash(&order, &inside);
    for d in [&xdg, &xdg.join("sitesync"), &inside] {
        private(d, 0o755);
    }
    let id = Path::new(&order).file_name().unwrap();
    private(&inside.join(id), 0o644);
    t.clear_log();
    let o = Command::new(env!("CARGO_BIN_EXE_sitesync"))
        .current_dir(&t.site)
        .env("XDG_STATE_HOME", &xdg)
        .args(["order", "show", &order])
        .output()
        .unwrap();
    let text = refused_quietly(&t, &o);
    assert!(text.contains("inside the working tree"), "{text}");
}
