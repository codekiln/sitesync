//! Tombstones, schema numbers and the migration check, driven through the
//! built binary and the scripted fake adapter. Each test name says what a
//! host, a rows file or a migration tries and what must happen. Every id
//! and row is made up.

use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The order-hash folder's state home for this test program: under the
/// target's temp folder, at its real path, never the person's own.
fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-row_history");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
}

fn sitesync() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sitesync"));
    c.env("XDG_STATE_HOME", state_home());
    c
}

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

fn rule(when: &str, lines: &[String]) -> Value {
    let v = set(parse("{}"), "when", parse(when));
    set(
        v,
        "lines",
        Value::Arr(lines.iter().map(|l| Value::Str(l.clone())).collect()),
    )
}

/// One page of one collection: the rows, then the ok line.
fn page(collection: &str, rows: &[&str], complete: bool) -> Value {
    let mut lines: Vec<String> = rows.iter().map(|r| format!(r#"{{"row":{r}}}"#)).collect();
    lines.push(format!(
        r#"{{"ok":true,"cursor":null,"complete":{complete}}}"#
    ));
    rule(
        &format!(r#"{{"op":"pull","collection":"{collection}","cursor":null}}"#),
        &lines,
    )
}

fn private(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

/// The test site: a chat with an append collection and a state collection.
fn manifest(schema: Option<u64>, message_fields: &str) -> String {
    let schema = schema
        .map(|n| format!(r#""schema": {n},"#))
        .unwrap_or_default();
    format!(
        r#"{{
  "site": "chat", {schema}
  "copies": ["claude", "chatgpt"],
  "collections": {{
    "messages": {{
      "kind": "append", "reach": "git",
      "fields": {message_fields},
      "on": {{"claude": "write", "chatgpt": "write"}}
    }},
    "marks": {{
      "kind": "state", "reach": "git",
      "fields": {{"mark": {{"type": "text", "max": 40}}}},
      "on": {{"claude": "write", "chatgpt": "write"}}
    }}
  }}
}}"#
    )
}

const MESSAGE: &str = r#"{"message": {"type": "text", "max": 200}}"#;
const DESCRIBE: &str =
    r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":false}"#;
const DESCRIBE_SCHEMA: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":false,"row_schema":true}"#;
const TOMB: &str = r#"{"host":"claude","host_id":"r1-m2","id":"claude:r1-m2","removed":true}"#;

struct T {
    repo: PathBuf,
    site: PathBuf,
    cfg: PathBuf,
}

impl T {
    /// A repository with the site in `site/`, one commit on `main`, then a
    /// branch `rows`, and the adapters file outside the repository.
    fn new(name: &str, manifest: &str) -> T {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("row_history")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let (repo, cfg) = (root.join("repo"), root.join("cfg"));
        let site = repo.join("site");
        fs::create_dir_all(site.join("data")).unwrap();
        fs::create_dir_all(&cfg).unwrap();
        private(&cfg, 0o755);
        fs::write(site.join("sitesync.json"), manifest).unwrap();
        let t = T { repo, site, cfg };
        t.git(&["init", "--quiet", "--initial-branch=main"]);
        t.commit("start");
        t.git(&["switch", "--quiet", "-c", "rows"]);
        t.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);
        let env = format!(
            r#"{{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{0}/script.json", "SITESYNC_FAKE_LOG": "{0}/log.jsonl", "SITESYNC_FAKE_STATE": "{0}/state"}}"#,
            t.cfg.display()
        );
        let entry = format!(
            r#"{{"program": "{}", "env": {env}, "tools": {{"read": ["get_artifact"], "write": ["publish_files"]}}}}"#,
            fake()
        );
        let p = t.cfg.join("adapters.json");
        fs::write(
            &p,
            format!(r#"{{"v": 1, "adapters": {{"claude": {entry}, "chatgpt": {entry}}}}}"#),
        )
        .unwrap();
        private(&p, 0o644);
        t.script(DESCRIBE, vec![]);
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

    fn script(&self, describe: &str, mut rules: Vec<Value>) {
        rules.push(rule(r#"{"op":"describe"}"#, &[describe.to_string()]));
        let v = set(parse("{}"), "rules", Value::Arr(rules));
        fs::write(self.cfg.join("script.json"), json::to_string(&v)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        sitesync()
            .current_dir(&self.site)
            .args(args)
            .output()
            .unwrap()
    }

    fn with(&self, args: &[&str]) -> Output {
        let a = self.cfg.join("adapters.json");
        let mut v: Vec<&str> = args.to_vec();
        v.extend(["--adapters", a.to_str().unwrap()]);
        self.run(&v)
    }

    fn rows(&self, c: &str) -> String {
        fs::read_to_string(self.site.join("data").join(format!("{c}.jsonl"))).unwrap_or_default()
    }

    fn write_rows(&self, c: &str, lines: &[&str]) {
        let mut body = lines.join("\n");
        if !body.is_empty() {
            body.push('\n');
        }
        fs::write(self.site.join("data").join(format!("{c}.jsonl")), body).unwrap();
    }

    fn marker(&self, schema: u64) {
        fs::write(
            self.site.join("sitesync-data.json"),
            format!(r#"{{"schema":{schema},"v":1}}"#),
        )
        .unwrap();
    }

    fn requests(&self) -> usize {
        fs::read_to_string(self.cfg.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.contains(r#""op":"describe""#))
            .count()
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

fn msg(hid: &str, text: &str) -> String {
    format!(
        r#"{{"author_id":"r1","host":"claude","host_id":"{hid}","id":"claude:{hid}","message":"{text}"}}"#
    )
}

// Tombstones

#[test]
fn removed_message_passes_check() {
    let t = T::new("tomb-ok", &manifest(None, MESSAGE));
    t.write_rows("messages", &[&msg("r1-m1", "hi"), TOMB]);
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn tombstone_with_a_field_is_reported() {
    let t = T::new("tomb-field", &manifest(None, MESSAGE));
    t.write_rows(
        "messages",
        &[r#"{"host":"claude","host_id":"r1-m2","id":"claude:r1-m2","message":"still here","removed":true}"#],
    );
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(r#"holds "message""#), "{}", out(&o));
}

#[test]
fn tombstone_and_row_with_one_id_are_reported() {
    let t = T::new("tomb-both", &manifest(None, MESSAGE));
    t.write_rows("messages", &[&msg("r1-m2", "hi"), TOMB]);
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("is held by both a tombstone and a row"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("1 problems"), "{}", out(&o));
}

#[test]
fn rows_file_cannot_bring_back_a_removed_row() {
    let t = T::new("tomb-file", &manifest(None, MESSAGE));
    t.write_rows("messages", &[TOMB]);
    t.commit("removed");
    let file = t.cfg.join("claude-messages.json");
    fs::write(
        &file,
        r#"[{"id":"r1-m2","author_id":"r1","message":"erase me"},{"id":"r1-m3","author_id":"r1","message":"new"}]"#,
    )
    .unwrap();
    let o = t.run(&["pull", "--from", "claude", file.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("left out 1 removed row"), "{}", out(&o));
    let rows = t.rows("messages");
    assert!(rows.contains(TOMB), "{rows}");
    assert!(!rows.contains("erase me"), "{rows}");
    assert!(rows.contains("r1-m3"), "{rows}");
}

#[test]
fn pull_twice_keeps_the_tombstone() {
    let t = T::new("tomb-twice", &manifest(None, MESSAGE));
    t.write_rows("messages", &[&msg("r1-m1", "hi"), TOMB]);
    t.write_rows(
        "marks",
        &[r#"{"host":"claude","host_id":"r1-k1","id":"claude:r1-k1","removed":true}"#],
    );
    t.commit("removed");
    // The host still holds both removed rows, in both collections.
    t.script(
        DESCRIBE,
        vec![
            page(
                "messages",
                &[
                    r#"{"id":"r1-m1","author":{"id":"r1"},"fields":{"message":"hi"}}"#,
                    r#"{"id":"r1-m2","author":{"id":"r1"},"fields":{"message":"erase me"}}"#,
                ],
                true,
            ),
            page(
                "marks",
                &[r#"{"id":"r1-k1","author":{"id":"r1"},"fields":{"mark":"x"}}"#],
                true,
            ),
        ],
    );
    let (messages, marks) = (t.rows("messages"), t.rows("marks"));
    for n in 0..2 {
        let o = t.with(&["pull", "--from", "claude"]);
        assert_eq!(code(&o), 0, "pull {n}: {}", out(&o));
        assert!(out(&o).contains("left out 1 removed row"), "{}", out(&o));
        assert_eq!(t.rows("messages"), messages, "pull {n}");
        assert_eq!(t.rows("marks"), marks, "pull {n}");
    }
}

#[test]
fn incomplete_state_read_removes_no_row() {
    let t = T::new("tomb-incomplete", &manifest(None, MESSAGE));
    let mark = r#"{"host":"claude","host_id":"r1-k1","id":"claude:r1-k1","mark":"x"}"#;
    t.write_rows("marks", &[mark]);
    t.commit("marks");
    // The read stopped early: the first page names a cursor, and the
    // second says it is not complete and lacks the row git holds.
    t.script(
        DESCRIBE,
        vec![
            page("messages", &[], true),
            rule(
                r#"{"op":"pull","collection":"marks","cursor":null}"#,
                &[
                    r#"{"row":{"id":"r2-k1","fields":{"mark":"y"}}}"#.to_string(),
                    r#"{"ok":true,"cursor":"p2"}"#.to_string(),
                ],
            ),
            rule(
                r#"{"op":"pull","collection":"marks","cursor":"p2"}"#,
                &[r#"{"ok":true,"cursor":null,"complete":false}"#.to_string()],
            ),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("marks: unchanged"), "{}", out(&o));
    assert_eq!(t.rows("marks"), format!("{mark}\n"));
}

// Schema numbers

#[test]
fn rows_behind_the_manifest_are_refused() {
    let t = T::new("schema-rows-behind", &manifest(Some(3), MESSAGE));
    t.marker(2);
    t.commit("schema");
    t.script(DESCRIBE_SCHEMA, vec![page("messages", &[], true)]);
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("the rows are at schema 2"), "{}", out(&o));
    assert_eq!(t.requests(), 0, "no adapter request");
    assert!(t.rows("messages").is_empty());
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("the rows are at schema 2"), "{}", out(&o));
}

#[test]
fn manifest_behind_the_rows_is_refused() {
    let t = T::new("schema-manifest-behind", &manifest(Some(2), MESSAGE));
    t.marker(3);
    t.commit("schema");
    t.git(&["switch", "--quiet", "main"]);
    t.git(&["merge", "--quiet", "rows"]);
    let o = t.with(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the site's checkout is behind its rows"),
        "{}",
        out(&o)
    );
}

#[test]
fn a_site_without_a_marker_is_at_schema_1() {
    let t = T::new("schema-none", &manifest(None, MESSAGE));
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let t = T::new("schema-two-none", &manifest(Some(2), MESSAGE));
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("the rows are at schema 1"), "{}", out(&o));
}

#[test]
fn marker_with_another_key_is_refused() {
    let t = T::new("schema-marker-key", &manifest(Some(2), MESSAGE));
    fs::write(
        t.site.join("sitesync-data.json"),
        r#"{"schema":2,"v":1,"repo":"elsewhere"}"#,
    )
    .unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("unknown key"), "{}", out(&o));
}

#[test]
fn adapter_without_row_schema_is_refused_above_schema_1() {
    let t = T::new("schema-no-row-schema", &manifest(Some(2), MESSAGE));
    t.marker(2);
    t.commit("schema");
    t.script(DESCRIBE, vec![page("messages", &[], true)]);
    let o = t.with(&["pull", "--from", "chatgpt"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("does not say row_schema"), "{}", out(&o));
    assert!(out(&o).contains("chatgpt"), "{}", out(&o));
    assert_eq!(t.requests(), 0);
    let o = t.with(&[
        "check",
        "--adapters",
        &t.cfg.join("adapters.json").display().to_string(),
    ]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("does not say row_schema"), "{}", out(&o));
    // At schema 1 the same adapter serves the site as before.
    let t = T::new("schema-one-no-row-schema", &manifest(None, MESSAGE));
    t.script(
        DESCRIBE,
        vec![page("messages", &[], true), page("marks", &[], true)],
    );
    let o = t.with(&["pull", "--from", "chatgpt"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn schema_from_an_adapter_without_row_schema_is_refused_through_the_cli() {
    let t = T::new("schema-unasked", &manifest(None, MESSAGE));
    t.script(
        DESCRIBE,
        vec![
            page("marks", &[], true),
            page(
                "messages",
                &[r#"{"id":"r1-m1","schema":1,"fields":{"message":"hi"}}"#],
                true,
            ),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("does not say row_schema"), "{}", out(&o));
    assert!(t.rows("messages").is_empty());
}

/// A site at schema 2 whose rows were migrated: `note` became `comment`.
fn migrated(name: &str) -> T {
    let t = T::new(
        name,
        &manifest(Some(2), r#"{"comment": {"type": "text", "max": 200}}"#),
    );
    t.marker(2);
    t
}

#[test]
fn old_schema_state_row_keeps_git_row() {
    let t = migrated("schema-old-state");
    let git_row = r#"{"host":"claude","host_id":"r1-s1","id":"claude:r1-s1","mark":"migrated"}"#;
    t.write_rows("marks", &[git_row]);
    t.commit("rows");
    t.script(
        DESCRIBE_SCHEMA,
        vec![
            page("messages", &[], true),
            page(
                "marks",
                &[r#"{"id":"r1-s1","schema":1,"fields":{"mark":"old shape"}}"#],
                true,
            ),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows("marks"), format!("{git_row}\n"));
    assert!(
        out(&o).contains("skipped 1 row written under schema 1"),
        "{}",
        out(&o)
    );
}

#[test]
fn old_schema_new_row_is_skipped_whole() {
    let t = migrated("schema-old-new");
    let kept = r#"{"comment":"kept","host":"claude","host_id":"r1-m1","id":"claude:r1-m1"}"#;
    t.write_rows("messages", &[kept]);
    t.commit("rows");
    t.script(
        DESCRIBE_SCHEMA,
        vec![
            page(
                "messages",
                &[
                    // git holds this append row: it stays, uncounted
                    r#"{"id":"r1-m1","schema":1,"fields":{"note":"old"}}"#,
                    // git lacks this one: skipped and counted
                    r#"{"id":"r1-m9","schema":1,"fields":{"note":"from the old page"}}"#,
                    // the current shape comes in
                    r#"{"id":"r1-m5","schema":2,"fields":{"comment":"new"}}"#,
                ],
                true,
            ),
            page("marks", &[], true),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = t.rows("messages");
    assert!(rows.contains(kept), "{rows}");
    assert!(!rows.contains("r1-m9"), "{rows}");
    assert!(rows.contains(r#""comment":"new""#), "{rows}");
    assert!(
        out(&o).contains("skipped 1 row written under schema 1"),
        "{}",
        out(&o)
    );
}

#[test]
fn row_without_schema_is_schema_1() {
    let t = migrated("schema-missing");
    t.commit("rows");
    t.script(
        DESCRIBE_SCHEMA,
        vec![
            page(
                "messages",
                &[r#"{"id":"r1-m9","fields":{"comment":"no schema"}}"#],
                true,
            ),
            page("marks", &[], true),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.rows("messages").is_empty(), "{}", t.rows("messages"));
    assert!(
        out(&o).contains("skipped 1 row written under schema 1"),
        "{}",
        out(&o)
    );
}

#[test]
fn future_schema_row_at_schema_1_is_skipped() {
    let t = T::new("schema-future", &manifest(None, MESSAGE));
    t.script(
        DESCRIBE_SCHEMA,
        vec![
            page(
                "messages",
                &[
                    r#"{"id":"r1-m1","schema":2,"fields":{"message":"from a newer page"}}"#,
                    r#"{"id":"r1-m2","schema":1,"fields":{"message":"current"}}"#,
                ],
                true,
            ),
            page("marks", &[], true),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = t.rows("messages");
    assert!(!rows.contains("newer page"), "{rows}");
    assert!(rows.contains("current"), "{rows}");
    assert!(
        out(&o).contains("skipped 1 row written under schema 2"),
        "{}",
        out(&o)
    );
}

#[test]
fn row_claiming_the_current_schema_loses_undeclared_fields() {
    let t = migrated("schema-claims-current");
    t.commit("rows");
    t.script(
        DESCRIBE_SCHEMA,
        vec![
            page(
                "messages",
                &[r#"{"id":"r1-m1","schema":2,"fields":{"comment":"ok","note":"undeclared"}}"#],
                true,
            ),
            page("marks", &[], true),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = t.rows("messages");
    assert!(rows.contains(r#""comment":"ok""#), "{rows}");
    assert!(!rows.contains("undeclared"), "{rows}");
}

#[test]
fn skipped_row_comes_in_through_a_rows_file() {
    let t = migrated("schema-rows-file");
    t.commit("rows");
    let old = vec![
        page(
            "messages",
            &[r#"{"id":"r1-m9","schema":1,"fields":{"note":"old shape"}}"#],
            true,
        ),
        page("marks", &[], true),
    ];
    t.script(DESCRIBE_SCHEMA, old);
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.rows("messages").is_empty());
    // The owner rewrites the row in the current shape and pulls the file.
    let file = t.cfg.join("claude-messages.json");
    fs::write(&file, r#"[{"id":"r1-m9","comment":"old shape"}]"#).unwrap();
    let o = t.run(&["pull", "--from", "claude", file.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let after = t.rows("messages");
    assert!(after.contains(r#""id":"claude:r1-m9""#), "{after}");
    // The next pull through the adapter, still holding the old row, leaves
    // it unchanged.
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows("messages"), after);
    assert!(!out(&o).contains("skipped 1 row"), "{}", out(&o));
}

// The migration check

/// A site at schema 1 with three messages and a tombstone, committed; the
/// test then rewrites the working files as a migration would.
fn before_migration(name: &str) -> T {
    let t = T::new(
        name,
        &manifest(
            None,
            r#"{"note": {"type": "text", "max": 200}, "source": {"type": "text", "max": 200}}"#,
        ),
    );
    t.write_rows(
        "messages",
        &[
            r#"{"author_id":"r1","host":"claude","host_id":"r1-m1","id":"claude:r1-m1","note":"a","source":"s1"}"#,
            TOMB,
            r#"{"author_id":"r1","host":"claude","host_id":"r1-m4","id":"claude:r1-m4","note":"b","source":"s2"}"#,
        ],
    );
    t.commit("before");
    t
}

/// Migrate to schema 2: `note` becomes `comment`, `source` stays unless
/// `drop_source`.
fn migrate(t: &T, drop_source: bool, rows: &[&str]) {
    let fields = if drop_source {
        r#"{"comment": {"type": "text", "max": 200}}"#
    } else {
        r#"{"comment": {"type": "text", "max": 200}, "source": {"type": "text", "max": 200}}"#
    };
    fs::write(t.site.join("sitesync.json"), manifest(Some(2), fields)).unwrap();
    t.marker(2);
    t.write_rows("messages", rows);
}

const M1: &str = r#"{"author_id":"r1","comment":"a","host":"claude","host_id":"r1-m1","id":"claude:r1-m1","source":"s1"}"#;
const M4: &str = r#"{"author_id":"r1","comment":"b","host":"claude","host_id":"r1-m4","id":"claude:r1-m4","source":"s2"}"#;

fn migration_check(t: &T, extra: &[&str]) -> Output {
    let mut args = vec!["check", "--migrated-from", "HEAD"];
    args.extend(extra);
    t.run(&args)
}

#[test]
fn renamed_field_passes_with_retire() {
    let t = before_migration("mig-rename");
    migrate(&t, false, &[M1, TOMB, M4]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("schema 1 to 2"), "{}", out(&o));
    assert!(
        out(&o).contains("messages.note: retired; 2 rows held a value"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("2 changed"), "{}", out(&o));
}

#[test]
fn field_dropped_without_retire_is_reported() {
    let t = before_migration("mig-drop");
    let m1 =
        r#"{"author_id":"r1","comment":"a","host":"claude","host_id":"r1-m1","id":"claude:r1-m1"}"#;
    let m4 =
        r#"{"author_id":"r1","comment":"b","host":"claude","host_id":"r1-m4","id":"claude:r1-m4"}"#;
    migrate(&t, true, &[m1, TOMB, m4]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("messages.source: held a value in 2 rows"),
        "{}",
        out(&o)
    );
    let o = migration_check(
        &t,
        &["--retire", "messages.note", "--retire", "messages.source"],
    );
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn row_lost_by_a_migration_is_reported() {
    let t = before_migration("mig-lost");
    migrate(&t, false, &[M1, TOMB]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("1 row at the earlier commit is missing now"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains(r#"missing "claude:r1-m4""#), "{}", out(&o));
    let o = migration_check(&t, &["--retire", "messages.note", "--allow-removal"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn changed_id_is_reported_as_missing_and_added() {
    let t = before_migration("mig-id");
    let moved = r#"{"author_id":"r1","comment":"b","host":"claude","host_id":"m4","id":"claude:m4","source":"s2"}"#;
    migrate(&t, false, &[moved, M1, TOMB]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("1 missing, 1 added"), "{}", out(&o));
    assert!(out(&o).contains(r#"missing "claude:r1-m4""#), "{}", out(&o));
    assert!(out(&o).contains(r#"added "claude:m4""#), "{}", out(&o));
}

#[test]
fn tombstone_lost_by_a_migration_is_reported_even_with_allow_removal() {
    let t = before_migration("mig-tomb");
    migrate(&t, false, &[M1, M4]);
    let o = migration_check(&t, &["--retire", "messages.note", "--allow-removal"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("1 tombstone at the earlier commit missing now"),
        "{}",
        out(&o)
    );
}

#[test]
fn identity_key_changed_by_a_migration_is_reported() {
    let t = before_migration("mig-author");
    let m1 = r#"{"author_id":"r2","comment":"a","host":"claude","host_id":"r1-m1","id":"claude:r1-m1","source":"s1"}"#;
    migrate(&t, false, &[m1, TOMB, M4]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("changed author_id"), "{}", out(&o));
}

#[test]
fn migration_raising_schema_by_two_is_reported() {
    let t = before_migration("mig-two");
    migrate(&t, false, &[M1, TOMB, M4]);
    fs::write(
        t.site.join("sitesync.json"),
        manifest(
            Some(3),
            r#"{"comment": {"type": "text", "max": 200}, "source": {"type": "text", "max": 200}}"#,
        ),
    )
    .unwrap();
    t.marker(3);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("from schema 1 to schema 3; a migration raises the schema by one"),
        "{}",
        out(&o)
    );
}

#[test]
fn rewritten_row_that_breaks_the_manifest_is_reported() {
    let t = before_migration("mig-breaks");
    let m1 = r#"{"author_id":"r1","comment":"a","extra":"x","host":"claude","host_id":"r1-m1","id":"claude:r1-m1","source":"s1"}"#;
    migrate(&t, false, &[m1, TOMB, M4]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("the manifest does not allow"),
        "{}",
        out(&o)
    );
}

#[test]
fn migration_check_writes_nothing() {
    let t = before_migration("mig-nothing");
    migrate(&t, false, &[M1, TOMB, M4]);
    let status = t.git(&["status", "--porcelain=v1", "--untracked-files=all"]);
    let head = t.git(&["rev-parse", "HEAD"]);
    let o = migration_check(&t, &["--retire", "messages.note"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(
        t.git(&["status", "--porcelain=v1", "--untracked-files=all"]),
        status
    );
    assert_eq!(t.git(&["rev-parse", "HEAD"]), head);
    // A revision shaped like an option never reaches git.
    let o = t.run(&["check", "--migrated-from", "--output=/tmp/x"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("not a revision"), "{}", out(&o));
}

// Fields named like the new keys, in a site written before them

const LEGACY: &str = r#"{
  "site": "todo",
  "copies": ["claude", "chatgpt"],
  "collections": {
    "todos": {
      "kind": "state", "reach": "git",
      "fields": {"title": {"type": "text", "max": 80}, "removed": {"type": "bool"}},
      "on": {"claude": "write", "chatgpt": "write"}
    }
  }
}"#;

#[test]
fn legacy_field_named_removed_keeps_working() {
    let t = T::new("legacy-removed", LEGACY);
    let done = r#"{"host":"claude","host_id":"r1-t1","id":"claude:r1-t1","removed":true,"title":"buy seeds"}"#;
    let open = r#"{"host":"claude","host_id":"r1-t2","id":"claude:r1-t2","removed":false,"title":"water"}"#;
    t.write_rows("todos", &[done, open]);
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("rows: 2 from claude"), "{}", out(&o));
    t.commit("todos");
    // The host flips both values; the pull changes both rows and leaves
    // nothing out.
    t.script(
        DESCRIBE,
        vec![page(
            "todos",
            &[
                r#"{"id":"r1-t1","fields":{"title":"buy seeds","removed":false}}"#,
                r#"{"id":"r1-t2","fields":{"title":"water","removed":true}}"#,
            ],
            true,
        )],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("2 changed"), "{}", out(&o));
    assert!(!out(&o).contains("left out"), "{}", out(&o));
    let rows = t.rows("todos");
    assert!(
        rows.contains(r#""id":"claude:r1-t1","removed":false"#),
        "{rows}"
    );
    assert!(
        rows.contains(r#""id":"claude:r1-t2","removed":true"#),
        "{rows}"
    );
    t.commit("pulled");
    // A migration that drops the field's values must name it.
    fs::write(
        t.site.join("sitesync.json"),
        LEGACY
            .replace(r#""site": "todo","#, r#""site": "todo", "schema": 2,"#)
            .replace(r#", "removed": {"type": "bool"}"#, ""),
    )
    .unwrap();
    t.marker(2);
    t.write_rows(
        "todos",
        &[
            r#"{"host":"claude","host_id":"r1-t1","id":"claude:r1-t1","title":"buy seeds"}"#,
            r#"{"host":"claude","host_id":"r1-t2","id":"claude:r1-t2","title":"water"}"#,
        ],
    );
    let o = t.run(&["check", "--migrated-from", "HEAD"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("todos.removed: held a value in 2 rows"),
        "{}",
        out(&o)
    );
    let o = t.run(&[
        "check",
        "--migrated-from",
        "HEAD",
        "--retire",
        "todos.removed",
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn data_field_named_schema_is_kept() {
    let t = T::new(
        "field-named-schema",
        &manifest(Some(2), r#"{"schema": {"type": "text", "max": 40}}"#),
    );
    t.marker(2);
    t.commit("schema 2");
    t.script(
        DESCRIBE_SCHEMA,
        vec![
            page("marks", &[], true),
            page(
                "messages",
                &[
                    // The row's schema number and a field named schema.
                    r#"{"id":"r1-m1","schema":2,"fields":{"schema":"contact-v2"}}"#,
                    // A field holding "2" is not the row's schema number.
                    r#"{"id":"r1-m2","fields":{"schema":"2"}}"#,
                ],
                true,
            ),
        ],
    );
    let o = t.with(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = t.rows("messages");
    assert!(
        rows.contains(r#""id":"claude:r1-m1","schema":"contact-v2""#),
        "{rows}"
    );
    assert!(!rows.contains("r1-m2"), "{rows}");
    assert!(
        out(&o).contains("skipped 1 row written under schema 1"),
        "{}",
        out(&o)
    );
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}
