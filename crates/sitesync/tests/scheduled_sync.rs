//! A pull a schedule runs: `pull --detailed-exitcode` says whether it
//! changed anything and whether it was a full copy of the host, and the
//! same host rows give the same files whenever the pull runs. Every row is
//! made up; the host is the scripted fake adapter.

use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MANIFEST: &str = r#"{
  "site": "reading-list",
  "copies": ["claude", "pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "pages": {"form": "comment"}}
    },
    "ratings": {
      "kind": "state", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true}, "stars": {"type": "int", "min": 1, "max": 5}},
      "on": {"claude": "write", "pages": {"link": "claude", "reason": "A form cannot change a row."}}
    }
  }
}"#;

const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"limits":{"bytes":20971520}}"#;
const NEEDS_READ: &str =
    r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"reading-list"}}]}"#;
const DONE: &str = r#"{"ok":true,"cursor":null,"complete":true}"#;
const CUT_SHORT: &str = r#"{"ok":true,"cursor":null,"complete":false}"#;
/// A comment's text that must never reach a summary line.
const SECRET_TEXT: &str = "made-up-private-words";

fn parse(s: &str) -> Value {
    json::parse(s, json::LIMITS).unwrap()
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// A rule of the fake adapter's script: answer `lines` to a request whose
/// keys match `when`, in agent round `round` when given.
fn rule(when: &str, lines: &[String], round: Option<i64>) -> Value {
    let mut pairs = vec![
        ("when", parse(when)),
        (
            "lines",
            Value::Arr(lines.iter().map(|l| Value::Str(l.clone())).collect()),
        ),
    ];
    if let Some(r) = round {
        pairs.push(("round", Value::Int(r)));
    }
    obj(pairs)
}

/// One page of a collection that ends the read with `last`.
fn page(collection: &str, rows: &[&str], last: &str) -> Value {
    let mut lines: Vec<String> = rows.iter().map(|r| format!(r#"{{"row":{r}}}"#)).collect();
    lines.push(last.to_string());
    rule(
        &format!(r#"{{"op":"pull","collection":"{collection}","cursor":null}}"#),
        &lines,
        None,
    )
}

fn comment(id: &str, text: &str) -> String {
    format!(
        r#"{{"id":"{id}","at":"2026-12-14T15:04:05Z","author":{{"id":"u1","name":"Sam"}},"fields":{{"book":"dune","text":"{text}"}}}}"#
    )
}

const RATING: &str = r#"{"id":"r1","author":{"id":"u1"},"fields":{"book":"dune","stars":4}}"#;

fn private(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

struct T {
    repo: PathBuf,
    site: PathBuf,
    cfg: PathBuf,
    state_home: PathBuf,
}

impl T {
    /// A repository with the site in `site/`, one commit on `main`, the
    /// work on branch `rows`, and a folder outside it for the adapters
    /// file and the fake adapter's script. `env` is set on every git and
    /// sitesync command, so a test can change the clock a run sees.
    fn new(name: &str, env: &[(&str, &str)]) -> T {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("scheduled-sync")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let (repo, cfg, state_home) = (root.join("repo"), root.join("cfg"), root.join("xdg-state"));
        let site = repo.join("site");
        fs::create_dir_all(site.join("data")).unwrap();
        fs::create_dir_all(&cfg).unwrap();
        fs::create_dir_all(&state_home).unwrap();
        private(&cfg, 0o755);
        fs::write(site.join("sitesync.json"), MANIFEST).unwrap();
        let t = T {
            repo,
            site,
            cfg,
            state_home,
        };
        t.git(env, &["init", "--quiet", "--initial-branch=main"]);
        t.commit(env, "start");
        t.git(env, &["switch", "--quiet", "-c", "rows"]);
        t.git(
            env,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        let fake = fs::canonicalize(env!("CARGO_BIN_EXE_sitesync-fake-adapter")).unwrap();
        let entry = format!(
            r#"{{"program": "{}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{1}/script.json", "SITESYNC_FAKE_LOG": "{1}/log.jsonl", "SITESYNC_FAKE_STATE": "{1}/state"}}, "tools": {{"read": ["get_artifact"], "write": ["publish_files"]}}}}"#,
            fake.display(),
            t.cfg.display()
        );
        let p = t.cfg.join("adapters.json");
        fs::write(
            &p,
            format!(r#"{{"v": 1, "adapters": {{"claude": {entry}, "pages": {entry}}}}}"#),
        )
        .unwrap();
        private(&p, 0o644);
        t
    }

    fn git(&self, env: &[(&str, &str)], args: &[&str]) -> String {
        let o = Command::new("git")
            .current_dir(&self.repo)
            .envs(env.iter().copied())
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

    fn commit(&self, env: &[(&str, &str)], msg: &str) {
        self.git(env, &["add", "-A"]);
        self.git(env, &["commit", "--quiet", "--allow-empty", "-m", msg]);
    }

    /// Write the fake adapter's script; a describe rule is added.
    fn script(&self, rules: Vec<Value>) {
        self.script_describing(DESCRIBE, rules);
    }

    /// Write the script with `describe` as the adapter's describe answer.
    fn script_describing(&self, describe: &str, mut rules: Vec<Value>) {
        rules.push(rule(r#"{"op":"describe"}"#, &[describe.to_string()], None));
        let v = obj(vec![("rules", Value::Arr(rules))]);
        fs::write(self.cfg.join("script.json"), json::to_string(&v)).unwrap();
    }

    fn run(&self, env: &[(&str, &str)], args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sitesync"))
            .current_dir(&self.site)
            .env("XDG_STATE_HOME", &self.state_home)
            .envs(env.iter().copied())
            .args(args)
            .output()
            .unwrap()
    }

    /// `sitesync pull --from claude --detailed-exitcode` with this test's
    /// adapters file.
    fn pull(&self, env: &[(&str, &str)]) -> Output {
        let a = self.cfg.join("adapters.json");
        self.run(
            env,
            &[
                "pull",
                "--from",
                "claude",
                "--detailed-exitcode",
                "--adapters",
                a.to_str().unwrap(),
            ],
        )
    }

    fn rows(&self, c: &str) -> String {
        fs::read_to_string(self.site.join("data").join(format!("{c}.jsonl"))).unwrap_or_default()
    }

    /// Every file under `data/`, by its path from the site folder.
    fn data_files(&self) -> Vec<(String, Vec<u8>)> {
        fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            let mut entries: Vec<_> = fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            entries.sort();
            for p in entries {
                if p.is_dir() {
                    walk(&p, base, out);
                } else {
                    let rel = p.strip_prefix(base).unwrap().display().to_string();
                    out.push((rel, fs::read(&p).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.site.join("data"), &self.site, &mut out);
        out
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

/// The host holds two comments and one rating, every read complete.
fn full_host() -> Vec<Value> {
    vec![
        page(
            "comments",
            &[&comment("c1", "Good."), &comment("c2", "Long.")],
            DONE,
        ),
        page("ratings", &[RATING], DONE),
    ]
}

#[test]
fn pull_with_new_rows_exits_3() {
    let t = T::new("new-rows", &[]);
    t.script(full_host());
    let o = t.pull(&[]);
    assert_eq!(code(&o), 3, "{}", out(&o));
    assert_eq!(t.rows("comments").lines().count(), 2);
    assert_eq!(t.rows("ratings").lines().count(), 1);
}

#[test]
fn pull_with_nothing_new_exits_0() {
    let t = T::new("nothing-new", &[]);
    t.script(full_host());
    assert_eq!(code(&t.pull(&[])), 3);
    t.commit(&[], "rows");
    let o = t.pull(&[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.git(&[], &["status", "--porcelain"]), "", "a file changed");
}

#[test]
fn without_the_flag_a_pull_that_changed_rows_exits_0() {
    let t = T::new("no-flag", &[]);
    t.script(full_host());
    let a = t.cfg.join("adapters.json");
    let o = t.run(
        &[],
        &[
            "pull",
            "--from",
            "claude",
            "--adapters",
            a.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows("comments").lines().count(), 2);
}

#[test]
fn truncated_read_exits_1() {
    // The host's row limit cut the state collection's read short: its rows
    // are left unchanged, the complete collection is still written, and
    // the pull says it is not a full copy.
    let t = T::new("truncated-state", &[]);
    t.script(vec![
        page("comments", &[&comment("c1", SECRET_TEXT)], DONE),
        page("ratings", &[RATING], CUT_SHORT),
    ]);
    let o = t.pull(&[]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(t.rows("ratings").is_empty());
    assert_eq!(t.rows("comments").lines().count(), 1);
    let line = out(&o)
        .lines()
        .find(|l| l.starts_with("pull: not a full copy"))
        .map(str::to_string)
        .unwrap_or_else(|| panic!("no summary line: {}", out(&o)));
    assert_eq!(line, "pull: not a full copy: incomplete read of ratings");
}

#[test]
fn truncated_append_read_writes_its_rows_and_exits_1() {
    let t = T::new("truncated-append", &[]);
    t.script(vec![
        page("comments", &[&comment("c1", "Good.")], CUT_SHORT),
        page("ratings", &[RATING], DONE),
    ]);
    let o = t.pull(&[]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert_eq!(t.rows("comments").lines().count(), 1);
    assert!(
        out(&o).contains("incomplete read of comments"),
        "{}",
        out(&o)
    );
}

#[test]
fn a_rows_file_is_a_full_copy_only_when_it_says_so() {
    let t = T::new("rows-file", &[]);
    let file = t.cfg.join("claude-comments.json");
    fs::write(&file, r#"[{"id":"c1","book":"dune","text":"Good."}]"#).unwrap();
    let f = file.to_str().unwrap();
    let o = t.run(&[], &["pull", "--from", "claude", "--detailed-exitcode", f]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("incomplete read of comments"),
        "{}",
        out(&o)
    );
    t.commit(&[], "rows");
    let o = t.run(
        &[],
        &[
            "pull",
            "--from",
            "claude",
            "--detailed-exitcode",
            "--complete",
            f,
        ],
    );
    assert_eq!(code(&o), 0, "{}", out(&o));
    fs::write(
        &file,
        r#"{"rows":[{"id":"c1","book":"dune","text":"Good."},{"id":"c2","book":"emma","text":"Long."}],"complete":true}"#,
    )
    .unwrap();
    let o = t.run(&[], &["pull", "--from", "claude", "--detailed-exitcode", f]);
    assert_eq!(code(&o), 3, "{}", out(&o));
}

#[test]
fn pull_needing_an_agent_still_exits_4() {
    let t = T::new("agent", &[]);
    let mut rules = vec![rule(
        r#"{"op":"pull","collection":"comments","cursor":null}"#,
        &[NEEDS_READ.to_string()],
        Some(0),
    )];
    rules.extend(full_host());
    t.script(rules);
    let o = t.pull(&[]);
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(
        t.rows("comments").is_empty(),
        "rows written before the read ended"
    );
    let last = String::from_utf8_lossy(&o.stdout)
        .lines()
        .last()
        .unwrap()
        .to_string();
    let Value::Obj(m) = parse(&last) else {
        panic!("{last}")
    };
    let Some(Value::Str(order)) = m.get("order") else {
        panic!("{last}")
    };
    let saved = t.cfg.join("result-1.txt");
    fs::write(&saved, "made-up page").unwrap();
    let o = t.run(&[], &["result", order, "1", saved.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    // The order recorded --detailed-exitcode, so the resumed pull reports
    // its change the same way with no flag.
    let a = t.cfg.join("adapters.json");
    let o = t.run(&[], &["resume", order, "--adapters", a.to_str().unwrap()]);
    assert_eq!(code(&o), 3, "{}", out(&o));
    assert_eq!(t.rows("comments").lines().count(), 2);
}

#[test]
fn same_pull_twice_gives_the_same_files() {
    // Two checkouts made and pulled on different days, in different time
    // zones, from the same host rows and the same data: the files under
    // data/ are the same bytes, and hold neither day.
    let monday: &[(&str, &str)] = &[
        ("TZ", "UTC"),
        ("GIT_AUTHOR_DATE", "2026-03-02T09:00:00Z"),
        ("GIT_COMMITTER_DATE", "2026-03-02T09:00:00Z"),
        ("SOURCE_DATE_EPOCH", "1772442000"),
    ];
    let later: &[(&str, &str)] = &[
        ("TZ", "Pacific/Kiritimati"),
        ("GIT_AUTHOR_DATE", "2031-11-20T23:59:59+14:00"),
        ("GIT_COMMITTER_DATE", "2031-11-20T23:59:59+14:00"),
        ("SOURCE_DATE_EPOCH", "1953115199"),
    ];
    let a = T::new("same-a", monday);
    let b = T::new("same-b", later);
    for t in [&a, &b] {
        t.script(full_host());
    }
    assert_eq!(code(&a.pull(monday)), 3);
    assert_eq!(code(&b.pull(later)), 3);
    let (fa, fb) = (a.data_files(), b.data_files());
    assert!(!fa.is_empty());
    assert_eq!(fa, fb);
    for (name, bytes) in &fa {
        let text = String::from_utf8_lossy(bytes);
        for day in ["2026-03-02", "2031-11-20", "1772442000", "1953115199"] {
            assert!(!text.contains(day), "{name} holds {day}");
        }
    }
    // Pulled again the next day, the first checkout changes nothing.
    a.commit(monday, "rows");
    let tuesday: &[(&str, &str)] = &[("TZ", "Asia/Kolkata"), ("SOURCE_DATE_EPOCH", "1772528400")];
    let o = a.pull(tuesday);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(a.data_files(), fb);
}

#[test]
fn schema_skip_exits_1_after_writing() {
    // The manifest is at schema 2. The host returns two rows in the current
    // shape and one an old page wrote under schema 1: the two are written,
    // the old one is skipped, and the pull is not a full copy.
    let t = T::new("schema-skip", &[]);
    let manifest = MANIFEST.replacen(
        r#""site": "reading-list","#,
        r#""site": "reading-list", "schema": 2,"#,
        1,
    );
    fs::write(t.site.join("sitesync.json"), manifest).unwrap();
    fs::write(t.site.join("sitesync-data.json"), r#"{"schema":2,"v":1}"#).unwrap();
    t.commit(&[], "schema 2");
    let current = |id: &str, text: &str| {
        format!(r#"{{"id":"{id}","schema":2,"fields":{{"book":"dune","text":"{text}"}}}}"#)
    };
    let old = r#"{"id":"c9","schema":1,"fields":{"book":"dune","text":"From the old page."}}"#;
    t.script_describing(
        &DESCRIBE.replacen(r#""agent":true"#, r#""agent":true,"row_schema":true"#, 1),
        vec![
            page(
                "comments",
                &[&current("c1", "Good."), old, &current("c2", "Long.")],
                DONE,
            ),
            page("ratings", &[], DONE),
        ],
    );
    let o = t.pull(&[]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    let rows = t.rows("comments");
    assert_eq!(rows.lines().count(), 2, "{rows}");
    assert!(!rows.contains("claude:c9"), "{rows}");
    assert!(
        out(&o).contains("pull: not a full copy: 1 rows skipped for their schema"),
        "{}",
        out(&o)
    );
}
