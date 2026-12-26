//! A site whose rows live in a data repository: `--data`, `--state`, what
//! such a site prints, and what plans and work orders record about the two
//! checkouts. Every test runs `sitesync` against made-up repositories and
//! the scripted fake adapter. Each test name says what a person, a checkout
//! or an adapter tries and what must happen.

use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ID: &str = "k7q2m9x4c1v8b3n6";
const OTHER_ID: &str = "p4w8z1r6t3y9u2e5";

fn manifest(data: &str) -> String {
    format!(
        r#"{{
  "site": "recipes",
  {data}
  "copies": ["claude"],
  "collections": {{
    "messages": {{
      "kind": "append", "reach": "git",
      "fields": {{"text": {{"type": "text", "required": true, "max": 40}}}},
      "on": {{"claude": "write"}}
    }}
  }}
}}"#
    )
}

fn data_manifest() -> String {
    manifest(&format!(r#""data": {{"id": "{ID}"}},"#))
}

const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"restore":true,"limits":{"bytes":20971520}}"#;
const NEEDS_READ: &str =
    r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"recipes"}}]}"#;
const LAST: &str = r#"{"ok":true,"cursor":null,"complete":true}"#;

/// A message row as git holds it.
fn msg(hid: &str, author: &str, text: &str) -> String {
    format!(
        r#"{{"author_id":"{author}","host":"claude","host_id":"{hid}","id":"claude:{hid}","text":"{text}"}}"#
    )
}

/// A message row as the adapter sends it.
fn sent(hid: &str, author: &str, text: &str) -> String {
    format!(
        r#"{{"row":{{"id":"{hid}","author":{{"id":"{author}"}},"fields":{{"text":"{text}"}}}}}}"#
    )
}

fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-data-root");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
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

fn rule(when: &str, lines: &[&str]) -> Value {
    let v = set(parse("{}"), "when", parse(when));
    set(
        v,
        "lines",
        Value::Arr(lines.iter().map(|l| Value::Str(l.to_string())).collect()),
    )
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

fn mode(p: &Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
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

fn git_in(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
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

/// A repository with one commit on `main`, whose `origin/HEAD` names
/// `main`, so its default branch needs no flag.
fn init_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git_in(dir, &["init", "--quiet", "--initial-branch=main"]);
    commit_all(dir, "start");
    git_in(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git_in(
        dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
}

fn commit_all(dir: &Path, m: &str) {
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "--quiet", "--allow-empty", "-m", m]);
}

/// Move `main` and `origin/main` to HEAD, as merging a pull request does.
fn land(dir: &Path) {
    git_in(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

struct T {
    /// The site's checkout, with the site in `site/`.
    app: PathBuf,
    site: PathBuf,
    /// The data repository's checkout, with the data root in `recipes/`.
    repo: PathBuf,
    data: PathBuf,
    state: PathBuf,
    cfg: PathBuf,
}

impl T {
    /// An app checkout on `main`, a data checkout on `main` holding the
    /// data root with no rows, a state folder path outside both, and the
    /// fake adapter for `claude`.
    fn new(name: &str) -> T {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("data-root")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let (app, repo, cfg) = (root.join("app"), root.join("data-repo"), root.join("cfg"));
        let site = app.join("site");
        let data = repo.join("recipes");
        fs::create_dir_all(&site).unwrap();
        fs::write(site.join("sitesync.json"), data_manifest()).unwrap();
        fs::write(app.join(".gitignore"), "dist/\n").unwrap();
        init_repo(&app);
        fs::create_dir_all(data.join("data")).unwrap();
        fs::write(
            data.join("sitesync-data.json"),
            format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#),
        )
        .unwrap();
        init_repo(&repo);
        fs::create_dir_all(&cfg).unwrap();
        mode(&cfg, 0o755);
        let t = T {
            app,
            site,
            repo,
            data,
            state: root.join("state"),
            cfg,
        };
        t.adapters(&fake());
        t.script(vec![]);
        t
    }

    fn adapters(&self, program: &str) {
        let env = format!(
            r#"{{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{0}/script.json", "SITESYNC_FAKE_LOG": "{0}/log.jsonl", "SITESYNC_FAKE_STATE": "{0}/state"}}"#,
            self.cfg.display()
        );
        let body = format!(
            r#"{{"v": 1, "adapters": {{"claude": {{"program": "{program}", "env": {env}, "tools": {{"read": ["get_artifact", "db_list"], "write": ["publish_files"], "restore": ["db_write"]}}}}}}}}"#
        );
        let p = self.cfg.join("adapters.json");
        fs::write(&p, body).unwrap();
        mode(&p, 0o644);
    }

    /// Run the fake adapter through a shell script that runs `action` on
    /// its `n`th start, counting from 1. A command's first start is its
    /// describe request.
    fn adapter_acting(&self, n: u32, action: &str) {
        let script = self.cfg.join("acting-adapter.sh");
        let count = self.cfg.join("starts");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nn=$(cat '{c}' 2>/dev/null || echo 0)\nn=$((n+1))\necho $n > '{c}'\nif [ \"$n\" = {n} ]; then\n{action}\nfi\nexec '{fake}'\n",
                c = count.display(),
                fake = fake()
            ),
        )
        .unwrap();
        mode(&script, 0o755);
        self.adapters(&script.display().to_string());
    }

    fn script(&self, mut rules: Vec<Value>) {
        rules.push(rule(r#"{"op":"describe"}"#, &[DESCRIBE]));
        let v = set(parse("{}"), "rules", Value::Arr(rules));
        fs::write(self.cfg.join("script.json"), json::to_string(&v)).unwrap();
    }

    fn set_state(&self, s: &str) {
        fs::write(self.cfg.join("state"), s).unwrap();
    }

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

    fn clear_log(&self) {
        let _ = fs::remove_file(self.cfg.join("log.jsonl"));
    }

    /// Run `sitesync` in the site folder, exactly as given.
    fn bare(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sitesync"))
            .env("XDG_STATE_HOME", state_home())
            .current_dir(&self.site)
            .args(args)
            .output()
            .unwrap()
    }

    /// Run `sitesync` with the adapters file, `--data` and `--state`.
    fn run(&self, args: &[&str]) -> Output {
        let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let resume = args.first() == Some(&"resume");
        let result = args.first() == Some(&"result");
        if !result {
            v.extend([
                "--adapters".into(),
                self.cfg.join("adapters.json").display().to_string(),
            ]);
        }
        if !resume && !result {
            v.extend([
                "--data".into(),
                self.data.display().to_string(),
                "--state".into(),
                self.state.display().to_string(),
            ]);
        }
        let refs: Vec<&str> = v.iter().map(String::as_str).collect();
        self.bare(&refs)
    }

    fn rows(&self) -> String {
        fs::read_to_string(self.data.join("data/messages.jsonl")).unwrap_or_default()
    }

    fn write_rows(&self, rows: &[String]) {
        let mut body = rows.join("\n");
        body.push('\n');
        fs::write(self.data.join("data/messages.jsonl"), body).unwrap();
    }

    /// Put the data checkout on a branch for pulled rows.
    fn data_branch(&self) {
        git_in(&self.repo, &["switch", "--quiet", "-c", "pull-rows"]);
    }

    fn pull_rule(&self, rows: &[&str]) -> Value {
        let mut lines: Vec<&str> = rows.to_vec();
        lines.push(LAST);
        rule(
            r#"{"op":"pull","collection":"messages","cursor":null}"#,
            &lines,
        )
    }

    fn record(&self) {
        let d = self.state.join("records");
        fs::create_dir_all(&d).unwrap();
        mode(&self.state, 0o700);
        fs::write(
            d.join("claude.json"),
            format!(
                r#"{{"address":"https://example.test/claude","commit":"{}","copy":"claude","digest":"sha256:{}","host_id":"claude-1","site":"recipes","v":1}}"#,
                "0".repeat(40),
                "1".repeat(64)
            ),
        )
        .unwrap();
    }

    fn plan_file(&self) -> PathBuf {
        self.state.join("plan.json")
    }

    fn snapshot_of_app(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut all = Vec::new();
        let mut stack = vec![self.app.clone()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.file_name().is_some_and(|n| n == ".git") {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                } else {
                    all.push((p.clone(), fs::read(&p).unwrap()));
                }
            }
        }
        all.sort();
        all
    }
}

/// The order folder named on the last line of an exit-4 run.
fn order_of(o: &Output) -> String {
    assert_eq!(code(o), 4, "{}", out(o));
    let text = String::from_utf8_lossy(&o.stdout);
    get(&parse(text.lines().last().unwrap()), "order")
}

fn save(t: &T, order: &str, n: usize, body: &str) -> Output {
    let f = t.cfg.join(format!("result-{n}.txt"));
    fs::write(&f, body).unwrap();
    t.run(&["result", order, &n.to_string(), f.to_str().unwrap()])
}

/// A pull that stops for the agent on its first page, then reads one row.
fn agent_pull_script(t: &T) {
    let first = set(
        rule(
            r#"{"op":"pull","collection":"messages","cursor":null}"#,
            &[NEEDS_READ],
        ),
        "round",
        Value::Int(0),
    );
    t.script(vec![first, t.pull_rule(&[&sent("r1", "u1", "Hello.")])]);
}

// ---------- 1.1 the data id ----------

#[test]
fn data_id_naming_a_repository_is_refused() {
    let t = T::new("id-repo");
    fs::write(
        t.site.join("sitesync.json"),
        manifest(r#""data": {"id": "example/recipes-data"},"#),
    )
    .unwrap();
    let o = t.bare(&["check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("data.id"), "{}", out(&o));
}

#[test]
fn data_with_an_address_key_is_refused() {
    let t = T::new("id-url");
    fs::write(
        t.site.join("sitesync.json"),
        manifest(&format!(
            r#""data": {{"id": "{ID}", "url": "https://example.test/recipes-data.git"}},"#
        )),
    )
    .unwrap();
    let o = t.bare(&["check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("unknown key \"url\""), "{}", out(&o));
}

#[test]
fn a_declared_data_id_passes_check() {
    let t = T::new("id-ok");
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

// ---------- 1.2 the data root ----------

#[test]
fn data_root_inside_the_app_checkout_is_refused() {
    let t = T::new("root-inside-app");
    let inside = t.app.join("rows");
    fs::create_dir_all(inside.join("data")).unwrap();
    fs::write(
        inside.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#),
    )
    .unwrap();
    let o = t.bare(&["check", "--data", inside.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("site's working tree"), "{}", out(&o));
}

#[test]
fn site_inside_the_data_checkout_is_refused() {
    let t = T::new("site-inside-data");
    let site = t.repo.join("app-site");
    fs::create_dir_all(&site).unwrap();
    fs::write(site.join("sitesync.json"), data_manifest()).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_sitesync"))
        .current_dir(&site)
        .args(["check", "--data", t.data.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("overlaps the site's working tree"),
        "{}",
        out(&o)
    );
}

#[test]
fn data_root_in_a_worktree_of_the_app_repository_is_refused() {
    let t = T::new("root-sibling-worktree");
    let wt = t.app.parent().unwrap().join("app-rows");
    git_in(
        &t.app,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "rows",
            wt.to_str().unwrap(),
        ],
    );
    let root = wt.join("recipes");
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(
        root.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#),
    )
    .unwrap();
    let o = t.bare(&["check", "--data", root.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("site's own repository"), "{}", out(&o));
}

#[test]
fn data_root_behind_a_symlink_is_refused() {
    let t = T::new("root-link");
    let link = t.cfg.join("rows-link");
    std::os::unix::fs::symlink(&t.data, &link).unwrap();
    let o = t.bare(&["check", "--data", link.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("symbolic link"), "{}", out(&o));
}

#[test]
fn relative_data_root_is_refused() {
    let t = T::new("root-relative");
    let o = t.bare(&["check", "--data", "../../data-repo/recipes"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("not an absolute path"), "{}", out(&o));
}

#[test]
fn data_root_outside_a_git_checkout_is_refused() {
    let t = T::new("root-no-git");
    // The target folder may itself lie in a checkout, as it does in CI,
    // where it is inside the repository; then use the system's temporary
    // folder, which lies in none.
    let in_a_checkout = |p: &Path| p.ancestors().any(|a| a.join(".git").exists());
    let mut loose = t.cfg.join("loose");
    if in_a_checkout(&t.cfg) {
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        loose = base.join(format!("sitesync-data-root-no-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&loose);
        assert!(
            !in_a_checkout(&base),
            "no folder outside a checkout to test with"
        );
    }
    fs::create_dir_all(loose.join("data")).unwrap();
    fs::write(
        loose.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#),
    )
    .unwrap();
    mode(&loose, 0o755);
    let o = t.bare(&["check", "--data", loose.to_str().unwrap()]);
    if !loose.starts_with(&t.cfg) {
        let _ = fs::remove_dir_all(&loose);
    }
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("not inside a git working tree"),
        "{}",
        out(&o)
    );
}

#[test]
fn data_root_writable_by_another_user_is_refused() {
    let t = T::new("root-writable");
    mode(&t.data, 0o777);
    let o = t.bare(&["check", "--data", t.data.to_str().unwrap()]);
    mode(&t.data, 0o755);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("other than its owner"), "{}", out(&o));
}

#[test]
fn data_marker_with_extra_key_is_refused() {
    let t = T::new("marker-extra");
    fs::write(
        t.data.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":1,"token":"x"}}"#),
    )
    .unwrap();
    let o = t.bare(&["check", "--data", t.data.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("unknown key \"token\""), "{}", out(&o));
}

#[test]
fn data_marker_that_is_a_symlink_is_refused() {
    let t = T::new("marker-link");
    let real = t.cfg.join("marker.json");
    fs::write(&real, format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#)).unwrap();
    fs::remove_file(t.data.join("sitesync-data.json")).unwrap();
    std::os::unix::fs::symlink(&real, t.data.join("sitesync-data.json")).unwrap();
    let o = t.bare(&["check", "--data", t.data.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("symbolic link"), "{}", out(&o));
}

#[test]
fn data_root_without_marker_is_refused() {
    let t = T::new("marker-missing");
    fs::remove_file(t.data.join("sitesync-data.json")).unwrap();
    let o = t.bare(&["check", "--data", t.data.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("missing"), "{}", out(&o));
}

#[test]
fn data_root_of_another_site_is_refused() {
    let t = T::new("root-other-site");
    t.write_rows(&[msg("r1", "u1", "Private text.")]);
    fs::write(
        t.data.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{OTHER_ID}","schema":1}}"#),
    )
    .unwrap();
    let o = t.bare(&["check", "--data", t.data.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let text = out(&o);
    assert!(text.contains(ID) && text.contains(OTHER_ID), "{text}");
    assert!(!text.contains("Private text."), "{text}");
}

#[test]
fn data_flag_for_a_site_without_data_is_refused() {
    let t = T::new("flag-without-data");
    fs::write(t.site.join("sitesync.json"), manifest("")).unwrap();
    let o = t.bare(&["check", "--data", t.data.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("has no data in its manifest"),
        "{}",
        out(&o)
    );
}

// ---------- 1.3 rows live only in the data root ----------

#[test]
fn check_without_data_root_is_refused() {
    let t = T::new("check-no-data");
    let o = t.bare(&["check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("give --data DIR"), "{}", out(&o));
}

#[test]
fn pull_without_data_root_starts_no_adapter() {
    let t = T::new("pull-no-data");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.bare(&[
        "pull",
        "--from",
        "claude",
        "--adapters",
        t.cfg.join("adapters.json").to_str().unwrap(),
        "--state",
        t.state.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("give --data"), "{}", out(&o));
    assert!(!t.cfg.join("log.jsonl").exists(), "an adapter started");
}

#[test]
fn rows_left_beside_the_code_are_reported() {
    let t = T::new("rows-beside-code");
    fs::create_dir_all(t.site.join("data")).unwrap();
    fs::write(
        t.site.join("data/messages.jsonl"),
        msg("r1", "u1", "Old.") + "\n",
    )
    .unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("messages.jsonl"), "{}", out(&o));
    assert!(out(&o).contains("rows here are never read"), "{}", out(&o));
}

#[test]
fn pull_changes_only_the_data_checkout() {
    let t = T::new("pull-only-data");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hello.")])]);
    let before = t.snapshot_of_app();
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows().lines().count(), 1, "{}", t.rows());
    assert_eq!(
        t.snapshot_of_app(),
        before,
        "a file in the site's checkout changed"
    );
    assert!(git_in(&t.app, &["status", "--porcelain"]).is_empty());
}

// ---------- 1.4 the state folder ----------

#[test]
fn pull_with_data_and_no_state_is_refused() {
    let t = T::new("pull-no-state");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.bare(&[
        "pull",
        "--from",
        "claude",
        "--adapters",
        t.cfg.join("adapters.json").to_str().unwrap(),
        "--data",
        t.data.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("give --state DIR"), "{}", out(&o));
    assert!(!t.cfg.join("log.jsonl").exists(), "an adapter started");
    assert!(
        !t.site.join(".sitesync").exists(),
        "a work order folder was made"
    );
}

#[test]
fn state_folder_inside_the_data_checkout_is_refused() {
    let t = T::new("state-in-data");
    let state = t.repo.join("state");
    let o = t.bare(&[
        "check",
        "--data",
        t.data.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("inside the data checkout"), "{}", out(&o));
}

#[test]
fn state_folder_holding_the_data_checkout_is_refused() {
    let t = T::new("state-holds-data");
    let state = t.repo.parent().unwrap().to_path_buf();
    mode(&state, 0o755);
    let o = t.bare(&[
        "check",
        "--data",
        t.data.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("inside the data checkout"), "{}", out(&o));
}

// ---------- 1.5 the default branch ----------

#[test]
fn pull_on_the_data_default_branch_is_refused() {
    let t = T::new("pull-data-main");
    git_in(&t.app, &["switch", "--quiet", "-c", "feature"]);
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("data checkout"), "{}", out(&o));
    assert!(t.rows().is_empty());
    assert!(t.requests().is_empty());
}

#[test]
fn pull_with_the_app_on_its_default_branch_runs() {
    let t = T::new("pull-app-main");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows().lines().count(), 1);
}

#[test]
fn data_default_branch_flag_names_the_data_default() {
    let t = T::new("pull-data-flag");
    git_in(&t.repo, &["switch", "--quiet", "-c", "trunk"]);
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude", "--data-default-branch", "trunk"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("\"trunk\""), "{}", out(&o));
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn rows_file_pull_into_a_data_root_follows_the_same_rules() {
    let t = T::new("pull-file");
    let file = t.cfg.join("claude-messages.json");
    fs::write(
        &file,
        r#"[{"id":"r1","author_id":"u1","text":"From a file."}]"#,
    )
    .unwrap();
    let o = t.run(&["pull", "--from", "claude", file.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("data checkout"), "{}", out(&o));
    t.data_branch();
    let o = t.run(&["pull", "--from", "claude", file.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.rows().contains("From a file."));
    assert!(!out(&o).contains("From a file."), "{}", out(&o));
}

// ---------- 1.6 moving rows ----------

#[test]
fn moved_rows_keep_their_ids() {
    let t = T::new("moved-rows");
    let rows = [msg("r1", "u1", "One."), msg("r2", "u2", "Two.")];
    t.write_rows(&rows);
    commit_all(&t.repo, "rows moved from the site folder");
    let before = t.rows();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("rows: 2 from claude"), "{}", out(&o));
    t.data_branch();
    t.script(vec![t.pull_rule(&[
        &sent("r1", "u1", "One."),
        &sent("r2", "u2", "Two."),
    ])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("unchanged"), "{}", out(&o));
    assert_eq!(t.rows(), before);
    assert!(git_in(&t.repo, &["status", "--porcelain"]).is_empty());
}

// ---------- 2.1 counts, ids and rows ----------

#[test]
fn skipped_row_prints_no_id_or_text() {
    let t = T::new("print-skipped");
    t.data_branch();
    let long = "x".repeat(60);
    t.script(vec![t.pull_rule(&[
        &sent("r1", "u1", "Fine."),
        &sent("secret-id-7", "u2", &long),
    ])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("! skipped 1 row: \"text is longer than 40\""),
        "{text}"
    );
    for absent in ["secret-id-7", &long, "Fine.", "r1", "u1", "u2"] {
        assert!(!text.contains(absent), "{absent}\n{text}");
    }
}

#[test]
fn reader_chosen_id_is_not_printed() {
    let t = T::new("print-reader-id");
    t.data_branch();
    t.script(vec![
        t.pull_rule(&[r#"{"row":{"id":"my-diary-entry","fields":{}}}"#]),
    ]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("1 skipped"), "{}", out(&o));
    assert!(!out(&o).contains("my-diary-entry"), "{}", out(&o));
}

#[test]
fn check_problems_print_no_row_id() {
    let t = T::new("print-check");
    t.write_rows(&[
        msg("secret-a", "u1", &"y".repeat(50)),
        msg("secret-b", "u1", &"z".repeat(50)),
    ]);
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    let text = out(&o);
    assert!(text.contains("(2 times)"), "{text}");
    assert!(
        !text.contains("secret-a") && !text.contains("yyyy"),
        "{text}"
    );
    let o = t.run(&["check", "--show-ids"]);
    assert!(out(&o).contains("secret-a"), "{}", out(&o));
}

/// A data checkout on `main` that holds three rows from `claude`, of which
/// the host still holds one, and a record of `claude` in the state folder.
fn restorable(name: &str) -> T {
    let t = T::new(name);
    t.write_rows(&[
        msg("u1-m1", "u1", "Still there."),
        msg("u2-m1", "u2", "Lost one."),
        msg("u2-m2", "u2", "Lost two."),
    ]);
    commit_all(&t.repo, "rows");
    land(&t.repo);
    t.record();
    t
}

const HOST_U1: &str =
    r#"{"row":{"id":"u1-m1","author":{"id":"u1"},"fields":{"text":"Still there."}}}"#;
const HOST_U2A: &str =
    r#"{"row":{"id":"u2-m1","author":{"id":"u2"},"fields":{"text":"Lost one."}}}"#;
const HOST_U2B: &str =
    r#"{"row":{"id":"u2-m2","author":{"id":"u2"},"fields":{"text":"Lost two."}}}"#;
const LAST_LIST: &str = r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#;

fn list_in(state: &str, lines: &[&str]) -> Value {
    let mut all = lines.to_vec();
    all.push(LAST_LIST);
    set(
        rule(
            r#"{"op":"pull","copy":"claude","collection":"messages","lists":true}"#,
            &all,
        ),
        "if_state",
        Value::Str(state.into()),
    )
}

fn restore_script(t: &T) {
    t.script(vec![
        list_in("", &[HOST_U1, r#"{"list":{"author":"u1"}}"#]),
        list_in(
            "done",
            &[
                HOST_U1,
                HOST_U2A,
                HOST_U2B,
                r#"{"list":{"author":"u1"}}"#,
                r#"{"list":{"author":"u2"}}"#,
            ],
        ),
        set(
            rule(
                r#"{"op":"restore","copy":"claude","collection":"messages"}"#,
                &[r#"{"ok":true,"restored":2}"#],
            ),
            "then_state",
            Value::Str("done".into()),
        ),
    ]);
    t.set_state("");
}

#[test]
fn restore_plan_prints_counts_only() {
    let t = restorable("print-restore");
    restore_script(&t);
    let o = t.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = out(&o);
    assert!(text.contains("claude: restore messages, 2 rows"), "{text}");
    for absent in ["u2-m1", "Lost one.", "author", "claude-1", "u2"] {
        assert!(!text.contains(absent), "{absent}\n{text}");
    }
}

#[test]
fn show_ids_prints_ids_and_no_values() {
    let t = restorable("print-restore-ids");
    restore_script(&t);
    let o = t.run(&["plan", "--restore", "claude", "--show-ids"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("claude:u2-m1") && text.contains("claude:u2-m2"),
        "{text}"
    );
    assert!(!text.contains("Lost one."), "{text}");
}

#[test]
fn show_rows_prints_the_plan_rows() {
    let t = restorable("print-restore-rows");
    restore_script(&t);
    let o = t.run(&["plan", "--restore", "claude", "--show-rows"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("Lost one.") && text.contains("Lost two."),
        "{text}"
    );
    assert!(text.contains("claude:u2-m1 author u2"), "{text}");
}

#[test]
fn pull_with_show_ids_prints_ids_and_with_show_rows_the_rows() {
    let t = T::new("print-pull-ids");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hello.")])]);
    let o = t.run(&["pull", "--from", "claude", "--show-ids"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("+ \"claude:r1\""), "{}", out(&o));
    assert!(!out(&o).contains("Hello."), "{}", out(&o));
    let t = T::new("print-pull-rows");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hello.")])]);
    let o = t.run(&["pull", "--from", "claude", "--show-rows"]);
    assert!(out(&o).contains("Hello."), "{}", out(&o));
}

// ---------- 2.2 program text ----------

#[test]
fn adapter_error_holding_a_row_is_not_printed() {
    let t = T::new("adapter-error");
    t.data_branch();
    t.script(vec![rule(
        r#"{"op":"pull"}"#,
        &[r#"{"ok":false,"error":"bad row: Dear diary, my secret"}"#],
    )]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let text = out(&o);
    assert!(!text.contains("Dear diary"), "{text}");
    assert!(
        text.contains("the adapter of copy claude failed on pull"),
        "{text}"
    );
    let saved: Vec<PathBuf> = fs::read_dir(t.state.join("errors"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(saved.len(), 1);
    assert!(text.contains(saved[0].to_str().unwrap()), "{text}");
    assert!(
        fs::read_to_string(&saved[0])
            .unwrap()
            .contains("Dear diary")
    );
}

#[test]
fn adapter_stderr_is_saved_not_printed() {
    let t = T::new("adapter-stderr");
    t.data_branch();
    let mut r = rule(r#"{"op":"pull"}"#, &[]);
    r = set(r, "stderr", Value::Str("row text: Dear diary".into()));
    r = set(r, "exit", Value::Int(3));
    t.script(vec![r]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(!out(&o).contains("Dear diary"), "{}", out(&o));
    let saved: Vec<PathBuf> = fs::read_dir(t.state.join("errors"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(saved.len(), 1);
    assert!(
        fs::read_to_string(&saved[0])
            .unwrap()
            .contains("Dear diary")
    );
}

// ---------- 2.3 a site without data prints as before ----------

#[test]
fn site_without_data_still_prints_rows() {
    let t = T::new("single-repo");
    fs::write(t.site.join("sitesync.json"), manifest("")).unwrap();
    commit_all(&t.app, "single repository");
    git_in(&t.app, &["switch", "--quiet", "-c", "rows"]);
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hello.")])]);
    let o = t.bare(&[
        "pull",
        "--from",
        "claude",
        "--adapters",
        t.cfg.join("adapters.json").to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("+ {"), "{}", out(&o));
    assert!(out(&o).contains("Hello."), "{}", out(&o));
    assert!(t.site.join("data/messages.jsonl").exists());
}

// ---------- 5.1 plan ----------

#[test]
fn plan_from_a_pull_branch_is_refused() {
    let t = restorable("plan-pull-branch");
    restore_script(&t);
    t.data_branch();
    let o = t.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("not on its default branch"), "{}", out(&o));
    assert!(t.requests().is_empty());
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("not on its default branch"), "{}", out(&o));
}

#[test]
fn plan_with_uncommitted_rows_is_refused() {
    let t = restorable("plan-dirty");
    restore_script(&t);
    t.write_rows(&[msg("u1-m1", "u1", "Still there.")]);
    let o = t.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted changes"), "{}", out(&o));
}

#[test]
fn private_publish_is_refused_without_an_export() {
    let t = restorable("publish-fail-closed");
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("holds no export"), "{}", out(&o));
    assert!(t.requests().is_empty());
    assert!(!t.plan_file().exists());
}

#[test]
fn restore_plan_records_data_commit() {
    let t = restorable("plan-data-commit");
    restore_script(&t);
    let o = t.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let plan = parse(&fs::read_to_string(t.plan_file()).unwrap());
    assert_eq!(
        get(&plan, "data_commit"),
        git_in(&t.repo, &["rev-parse", "HEAD"])
    );
    assert_eq!(get(&plan, "commit"), git_in(&t.app, &["rev-parse", "HEAD"]));
}

#[test]
fn data_commit_in_a_site_without_data_is_reported() {
    let t = T::new("record-data-commit");
    fs::write(t.site.join("sitesync.json"), manifest("")).unwrap();
    fs::create_dir_all(t.site.join("records")).unwrap();
    fs::write(
        t.site.join("records/claude.json"),
        format!(
            r#"{{"address":"https://example.test/claude","commit":"{0}","copy":"claude","data_commit":"{0}","digest":"sha256:{1}","host_id":"claude-1","site":"recipes","v":1}}"#,
            "0".repeat(40),
            "1".repeat(64)
        ),
    )
    .unwrap();
    let o = t.bare(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("holds data_commit"), "{}", out(&o));
}

#[test]
fn record_of_a_site_with_data_may_hold_data_commit() {
    let t = restorable("record-with-data-commit");
    fs::write(
        t.state.join("records/claude.json"),
        format!(
            r#"{{"address":"https://example.test/claude","commit":"{0}","copy":"claude","data_commit":"{0}","digest":"sha256:{1}","host_id":"claude-1","site":"recipes","v":1}}"#,
            "0".repeat(40),
            "1".repeat(64)
        ),
    )
    .unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

// ---------- 5.2 apply ----------

fn planned_restore(name: &str) -> T {
    let t = restorable(name);
    restore_script(&t);
    let o = t.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    t.clear_log();
    t
}

fn apply(t: &T) -> Output {
    let plan = t.plan_file();
    t.run(&["apply", plan.to_str().unwrap()])
}

#[test]
fn apply_refuses_rows_merged_after_the_plan() {
    let t = planned_restore("apply-moved");
    let mut rows: Vec<String> = t.rows().lines().map(str::to_string).collect();
    rows.push(msg("u3-m1", "u3", "Merged later."));
    rows.sort();
    t.write_rows(&rows);
    commit_all(&t.repo, "merge pulled rows");
    land(&t.repo);
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("run plan again"), "{}", out(&o));
    assert!(t.requests().is_empty(), "{:?}", t.requests());
}

#[test]
fn apply_refuses_uncommitted_rows() {
    let t = planned_restore("apply-dirty");
    fs::write(t.data.join("data/messages.jsonl"), "").unwrap();
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted changes"), "{}", out(&o));
    assert!(t.requests().is_empty());
}

#[test]
fn apply_refuses_a_plan_without_data_commit() {
    let t = planned_restore("apply-no-data-commit");
    let text = fs::read_to_string(t.plan_file()).unwrap();
    let Value::Obj(mut o) = parse(&text) else {
        panic!()
    };
    o.remove("data_commit");
    fs::write(t.plan_file(), json::to_string(&Value::Obj(o))).unwrap();
    let o = apply(&t);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("no data_commit"), "{}", out(&o));
}

#[test]
fn apply_restores_the_planned_rows_and_prints_counts() {
    let t = planned_restore("apply-ok");
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("restored; the host now holds all 2 planned rows"),
        "{}",
        out(&o)
    );
    assert!(!out(&o).contains("Lost one."), "{}", out(&o));
}

// ---------- 5.3 work orders ----------

#[test]
fn resume_needs_no_data_flag() {
    let t = T::new("resume-no-flag");
    t.data_branch();
    agent_pull_script(&t);
    let o = t.run(&["pull", "--from", "claude"]);
    let order = order_of(&o);
    let text = fs::read_to_string(Path::new(&order).join("order.json")).unwrap();
    let v = parse(&text);
    let data = match &v {
        Value::Obj(o) => o.get("data").cloned().unwrap(),
        _ => panic!(),
    };
    assert_eq!(get(&data, "root"), t.data.display().to_string());
    assert_eq!(get(&data, "branch"), "pull-rows");
    assert_eq!(
        get(&data, "commit"),
        git_in(&t.repo, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        get(&data, "app_commit"),
        git_in(&t.app, &["rev-parse", "HEAD"])
    );
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows().lines().count(), 1, "{}", t.rows());
    assert!(!out(&o).contains("Hello."), "{}", out(&o));
}

#[test]
fn resume_refuses_a_moved_data_checkout() {
    let t = T::new("resume-moved-data");
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    fs::write(t.repo.join("README.md"), "notes\n").unwrap();
    commit_all(&t.repo, "a commit after the order");
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the data checkout's commit"),
        "{}",
        out(&o)
    );
    assert!(t.rows().is_empty());
}

#[test]
fn resume_refuses_a_moved_app_checkout() {
    let t = T::new("resume-moved-app");
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    fs::write(t.app.join("README.md"), "notes\n").unwrap();
    commit_all(&t.app, "a commit after the order");
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the site checkout's commit"),
        "{}",
        out(&o)
    );
    assert!(t.rows().is_empty());
}

#[test]
fn resume_refuses_uncommitted_rows_it_did_not_write() {
    let t = T::new("resume-dirty");
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    t.write_rows(&[msg("x1", "u9", "Typed by hand.")]);
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("messages.jsonl"), "{}", out(&o));
}

#[test]
fn resume_refuses_a_changed_data_marker() {
    let t = T::new("resume-marker");
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    fs::write(
        t.data.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":2}}"#),
    )
    .unwrap();
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("sitesync-data.json"), "{}", out(&o));
}

#[test]
fn resume_refuses_a_data_root_of_another_site() {
    let t = T::new("resume-marker-id");
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    fs::write(
        t.data.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{OTHER_ID}","schema":1}}"#),
    )
    .unwrap();
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains(OTHER_ID), "{}", out(&o));
}

#[test]
fn resume_refuses_an_edited_manifest() {
    let t = T::new("resume-manifest");
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    let edited = data_manifest().replace("\"max\": 40", "\"max\": 41");
    fs::write(t.site.join("sitesync.json"), edited).unwrap();
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("the site's manifest"), "{}", out(&o));
}

// ---------- 5.4 pull and concurrent writers ----------

#[test]
fn pull_refuses_uncommitted_rows() {
    let t = T::new("pull-dirty");
    t.data_branch();
    t.write_rows(&[msg("x1", "u9", "Typed by hand.")]);
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("messages.jsonl"), "{}", out(&o));
    assert!(t.requests().is_empty(), "an adapter started");
    let o = t.run(&["pull", "--from", "claude", "--allow-dirty"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows().lines().count(), 2, "{}", t.rows());
}

#[test]
fn second_writer_between_read_and_write_is_detected() {
    let t = T::new("pull-second-writer");
    t.data_branch();
    let file = t.data.join("data/messages.jsonl");
    t.adapter_acting(
        2,
        &format!(
            "printf '%s\\n' '{}' > '{}'",
            msg("w2", "u5", "Other writer."),
            file.display()
        ),
    );
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("messages.jsonl"), "{}", out(&o));
    assert!(out(&o).contains("nothing was written"), "{}", out(&o));
    assert!(!t.rows().contains("claude:r1"), "{}", t.rows());
}

#[test]
fn branch_switched_during_pull_is_detected() {
    let t = T::new("pull-branch-switch");
    t.data_branch();
    t.adapter_acting(
        2,
        &format!(
            "git -C '{}' switch --quiet -c elsewhere >/dev/null 2>&1",
            t.repo.display()
        ),
    );
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the data checkout's branch"),
        "{}",
        out(&o)
    );
    assert!(t.rows().is_empty());
}

#[test]
fn held_write_lock_stops_a_second_writer() {
    let t = T::new("pull-locked");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let lock = t.repo.join(".git").join("sitesync-write.lock");
    fs::write(&lock, "").unwrap();
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("another sitesync is writing"),
        "{}",
        out(&o)
    );
    assert!(t.rows().is_empty());
    assert!(lock.exists(), "the other writer's lock was removed");
    fs::remove_file(&lock).unwrap();
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!lock.exists(), "the lock was left behind");
}

// ---------- the whole flow through the command line ----------

#[test]
fn data_site_runs_check_pull_twice_plan_apply_and_resume() {
    let t = T::new("whole-flow");
    // check
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    // pull, stopping for the agent, then resume
    t.data_branch();
    agent_pull_script(&t);
    let order = order_of(&t.run(&["pull", "--from", "claude"]));
    assert_eq!(code(&save(&t, &order, 1, "the artifact")), 0);
    let o = t.run(&["resume", &order]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("1 new"), "{}", out(&o));
    // the second pull of the same rows writes nothing
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hello.")])]);
    commit_all(&t.repo, "pulled rows");
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("unchanged"), "{}", out(&o));
    assert!(git_in(&t.repo, &["status", "--porcelain"]).is_empty());
    // merge the pull branch, then plan and apply a restore of the lost row
    git_in(&t.repo, &["switch", "--quiet", "main"]);
    git_in(&t.repo, &["merge", "--quiet", "--ff-only", "pull-rows"]);
    land(&t.repo);
    t.record();
    let host_row = r#"{"row":{"id":"r1","author":{"id":"u1"},"fields":{"text":"Hello."}}}"#;
    t.script(vec![
        list_in("", &[]),
        list_in("done", &[host_row, r#"{"list":{"author":"u1"}}"#]),
        set(
            rule(
                r#"{"op":"restore","copy":"claude","collection":"messages"}"#,
                &[r#"{"ok":true,"restored":1}"#],
            ),
            "then_state",
            Value::Str("done".into()),
        ),
    ]);
    t.set_state("");
    let o = t.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("restore messages, 1 rows"), "{}", out(&o));
    let o = apply(&t);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("restored"), "{}", out(&o));
    assert!(!out(&o).contains("Hello."), "{}", out(&o));
    assert!(git_in(&t.app, &["status", "--porcelain"]).is_empty());
}

#[test]
fn store_text_of_a_site_with_data_is_saved_not_printed() {
    let t = T::new("store-text");
    let m = data_manifest().replacen(
        r#""copies""#,
        r#""media": {"store": "photos"},
  "copies""#,
        1,
    );
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    commit_all(&t.app, "media store");
    let store = t.cfg.join("leaky-store.sh");
    fs::write(
        &store,
        "#!/bin/sh\necho 'fake-private-row-text' >&2\necho 'fake-private-row-text'\nexit 1\n",
    )
    .unwrap();
    mode(&store, 0o755);
    let p = t.cfg.join("adapters.json");
    let body = fs::read_to_string(&p).unwrap();
    let body = format!(
        r#"{}, "stores": {{"photos": {{"program": "{}", "env": {{"PATH": "/usr/bin:/bin"}}}}}}}}"#,
        body.trim_end().strip_suffix('}').unwrap(),
        store.display()
    );
    fs::write(&p, body).unwrap();
    let o = t.run(&["media", "check"]);
    let text = out(&o);
    assert_ne!(code(&o), 0, "{text}");
    assert!(!text.contains("fake-private-row-text"), "{text}");
    assert!(text.contains("saved in"), "{text}");
    let errors = t.state.join("errors");
    let saved: Vec<_> = fs::read_dir(&errors).unwrap().flatten().collect();
    assert_eq!(saved.len(), 1, "{text}");
    let f = saved[0].path();
    assert!(
        fs::read_to_string(&f)
            .unwrap()
            .contains("fake-private-row-text")
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&f).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn check_of_a_media_site_with_data_hides_a_file_name_in_git() {
    let t = T::new("media-file-name");
    let m = data_manifest().replacen(
        r#""copies""#,
        r#""media": {"store": "photos"},
  "copies""#,
        1,
    );
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    commit_all(&t.app, "media store");
    fs::create_dir_all(t.data.join("data/files")).unwrap();
    fs::write(t.data.join("data/files/fake-private-name.png"), "x").unwrap();
    commit_all(&t.repo, "a file in git");
    let o = t.run(&["check"]);
    let text = out(&o);
    assert_ne!(code(&o), 0, "{text}");
    assert!(text.contains("media store"), "{text}");
    assert!(!text.contains("fake-private-name"), "{text}");
    let o = t.run(&["check", "--show-ids"]);
    assert!(out(&o).contains("fake-private-name"), "{}", out(&o));
}

// ---------- tombstones, schema numbers and migrations on a data root ----------

const TOMB_R2: &str = r#"{"host":"claude","host_id":"r2","id":"claude:r2","removed":true}"#;
const TEXT_FIELD: &str = r#""text": {"type": "text", "required": true, "max": 40}"#;

impl T {
    /// Give the manifest `schema` and write the data root's marker at
    /// `stored`.
    fn schemas(&self, schema: u64, stored: u64) {
        let m = data_manifest().replace(
            r#""site": "recipes","#,
            &format!(r#""site": "recipes", "schema": {schema},"#),
        );
        fs::write(self.site.join("sitesync.json"), m).unwrap();
        fs::write(
            self.data.join("sitesync-data.json"),
            format!(r#"{{"v":1,"id":"{ID}","schema":{stored}}}"#),
        )
        .unwrap();
    }

    /// `check --data` with `extra`, and no adapters file.
    fn check_data(&self, extra: &[&str]) -> Output {
        let mut v = vec!["check", "--data", self.data.to_str().unwrap()];
        v.extend(extra);
        self.bare(&v)
    }
}

#[test]
fn data_root_behind_the_manifest_schema_is_reported() {
    let t = T::new("schema-behind");
    t.schemas(2, 1);
    let o = t.check_data(&[]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("the rows are at schema 1, behind the manifest's schema 2"),
        "{}",
        out(&o)
    );
}

#[test]
fn pull_into_a_data_root_at_another_schema_starts_no_adapter() {
    let t = T::new("schema-pull");
    t.schemas(1, 2);
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r1", "u1", "Hi.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_ne!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("pull refused"), "{}", out(&o));
    assert!(t.requests().is_empty(), "an adapter was asked to pull");
    assert!(t.rows().is_empty(), "{}", t.rows());
}

#[test]
fn migration_on_the_data_root_passes() {
    let t = T::new("migrate-ok");
    t.write_rows(&[msg("r1", "u1", "Hello."), msg("r2", "u2", "Hi.")]);
    commit_all(&t.repo, "rows at schema 1");
    let rev = git_in(&t.repo, &["rev-parse", "HEAD"]);
    t.schemas(2, 2);
    t.write_rows(&[msg("r1", "u1", "Hello!"), msg("r2", "u2", "Hi!")]);
    let o = t.check_data(&["--migrated-from", &rev]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("schema 1 to 2"), "{}", out(&o));
    assert!(out(&o).contains("messages: 2 changed"), "{}", out(&o));
}

#[test]
fn migration_on_the_data_root_that_drops_a_row_names_it_only_with_show_ids() {
    let t = T::new("migrate-drop");
    t.write_rows(&[msg("r1", "u1", "Hello."), msg("r2", "u2", "Hi.")]);
    commit_all(&t.repo, "rows at schema 1");
    let rev = git_in(&t.repo, &["rev-parse", "HEAD"]);
    t.schemas(2, 2);
    t.write_rows(&[msg("r1", "u1", "Hello.")]);
    let o = t.check_data(&["--migrated-from", &rev]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("missing now"), "{}", out(&o));
    assert!(!out(&o).contains("claude:r2"), "{}", out(&o));
    let o = t.check_data(&["--migrated-from", &rev, "--show-ids"]);
    assert!(out(&o).contains("claude:r2"), "{}", out(&o));
    let o = t.check_data(&["--migrated-from", &rev, "--allow-removal"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn migration_that_skips_a_schema_on_the_data_root_is_reported() {
    let t = T::new("migrate-skip");
    t.write_rows(&[msg("r1", "u1", "Hello.")]);
    commit_all(&t.repo, "rows at schema 1");
    let rev = git_in(&t.repo, &["rev-parse", "HEAD"]);
    t.schemas(3, 3);
    let o = t.check_data(&["--migrated-from", &rev]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("from schema 1 to schema 3; a migration raises the schema by one"),
        "{}",
        out(&o)
    );
}

#[test]
fn migration_from_a_commit_of_another_data_root_is_refused() {
    let t = T::new("migrate-other-id");
    fs::write(
        t.data.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{OTHER_ID}","schema":1}}"#),
    )
    .unwrap();
    commit_all(&t.repo, "another site's rows");
    let rev = git_in(&t.repo, &["rev-parse", "HEAD"]);
    t.schemas(2, 2);
    let o = t.check_data(&["--migrated-from", &rev]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("another data id"), "{}", out(&o));
}

#[test]
fn migration_from_a_commit_of_the_site_checkout_is_refused() {
    let t = T::new("migrate-app-rev");
    let app_rev = git_in(&t.app, &["rev-parse", "HEAD"]);
    t.schemas(2, 2);
    let o = t.check_data(&["--migrated-from", &app_rev]);
    assert_eq!(code(&o), 2, "{}", out(&o));
}

#[test]
fn host_row_tombstoned_in_the_data_root_is_left_out() {
    let t = T::new("tomb-pull");
    t.write_rows(&[msg("r1", "u1", "Hello."), TOMB_R2.to_string()]);
    commit_all(&t.repo, "rows");
    t.data_branch();
    let before = t.rows();
    t.script(vec![t.pull_rule(&[
        &sent("r1", "u1", "Hello."),
        &sent("r2", "u2", "Removed."),
    ])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows(), before);
    assert!(out(&o).contains("left out 1 removed row"), "{}", out(&o));
    assert!(!out(&o).contains("claude:r2"), "{}", out(&o));
    // A second pull of the same page changes nothing.
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows(), before);
}

#[test]
fn tombstone_problem_on_a_data_root_names_no_id() {
    let t = T::new("tomb-check");
    t.write_rows(&[
        r#"{"host":"claude","host_id":"r2","id":"claude:r2","removed":true,"text":"left"}"#
            .to_string(),
    ]);
    let o = t.check_data(&[]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("a tombstone holds"), "{}", out(&o));
    assert!(!out(&o).contains("claude:r2"), "{}", out(&o));
    let o = t.check_data(&["--show-ids"]);
    assert!(out(&o).contains("claude:r2"), "{}", out(&o));
}

#[test]
fn legacy_field_named_removed_on_a_data_root_keeps_working() {
    let t = T::new("legacy-removed");
    let m = data_manifest().replace(
        TEXT_FIELD,
        &format!(r#"{TEXT_FIELD}, "removed": {{"type": "bool"}}"#),
    );
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    t.write_rows(&[
        r#"{"author_id":"u1","host":"claude","host_id":"r1","id":"claude:r1","removed":true,"text":"Old."}"#
            .to_string(),
    ]);
    let o = t.check_data(&[]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    commit_all(&t.repo, "rows");
    t.data_branch();
    t.script(vec![t.pull_rule(&[&sent("r2", "u2", "New.")])]);
    let o = t.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.rows().lines().count(), 2, "{}", t.rows());
    assert!(t.rows().contains("Old."), "{}", t.rows());
}
