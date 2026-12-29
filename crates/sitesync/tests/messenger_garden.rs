//! A rehearsal of an app repository and a data repository kept apart, with a
//! made-up messenger knowledge garden (`tests/fixtures/messenger-garden`).
//! It runs the commands a real site would: `check`, `export`, `backup`,
//! `backup --verify`, then a restore into an empty data repository. It adds
//! no schema and no backup format. The Markdown writer below reads the
//! backup folder as documented in `docs/data-repository.md`, the way any
//! program may; `sitesync` has no Markdown export of its own yet.
//!
//! Every repository, row and name is made up. A private value holds
//! `PRIVATE-SENTINEL`.

use sitesync_sdk::json::{self, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SENTINEL: &str = "PRIVATE-SENTINEL";

fn parse(s: &str) -> Value {
    json::parse(s, json::LIMITS).unwrap()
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

/// A repository on `main` with everything committed and `origin/main` and
/// `origin/HEAD` set, as a merged pull request leaves it.
fn init_repo(dir: &Path) {
    git_in(dir, &["init", "--quiet", "--initial-branch=main"]);
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "--quiet", "--allow-empty", "-m", "start"]);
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

fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if fs::symlink_metadata(&p).unwrap().is_dir() {
                if p.file_name().is_some_and(|n| n == ".git") {
                    continue;
                }
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                all.insert(rel, fs::read(&p).unwrap());
            }
        }
    }
    all
}

fn copy_tree(from: &Path, to: &Path) {
    for (rel, bytes) in tree(from) {
        let p = to.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
}

fn text_of(files: &BTreeMap<String, Vec<u8>>) -> String {
    files
        .iter()
        .map(|(n, b)| format!("{n}\n{}", String::from_utf8_lossy(b)))
        .collect()
}

/// The garden as two repositories, a state folder outside both, and a made-up
/// adapters file that the commands here never call.
struct Garden {
    root: PathBuf,
    app: PathBuf,
    site: PathBuf,
    repo: PathBuf,
    data: PathBuf,
    state: PathBuf,
}

impl Garden {
    /// The app repository holds the fixture's site; the data repository holds
    /// the fixture's data root when `rows` is true and an empty `main` when not.
    fn new(name: &str, rows: bool) -> Garden {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("messenger-garden")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let g = Garden {
            app: root.join("app"),
            site: root.join("app/site"),
            repo: root.join("data-repo"),
            data: root.join("data-repo/messenger"),
            state: root.join("state"),
            root,
        };
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messenger-garden");
        fs::create_dir_all(&g.site).unwrap();
        fs::create_dir_all(&g.repo).unwrap();
        fs::create_dir_all(&g.state).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&g.state, fs::Permissions::from_mode(0o700)).unwrap();
        copy_tree(&fixture.join("site"), &g.site);
        if rows {
            copy_tree(&fixture.join("data-root"), &g.data);
        }
        init_repo(&g.app);
        init_repo(&g.repo);
        g
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        v.extend([
            "--data".into(),
            self.data.display().to_string(),
            "--state".into(),
            self.state.display().to_string(),
        ]);
        Command::new(env!("CARGO_BIN_EXE_sitesync"))
            .env("XDG_STATE_HOME", self.root.join("state-home"))
            .current_dir(&self.site)
            .args(&v)
            .output()
            .unwrap()
    }

    fn verify(&self, backup: &Path) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sitesync"))
            .current_dir(&self.site)
            .args(["backup", "--verify", backup.to_str().unwrap()])
            .output()
            .unwrap()
    }
}

fn rows(dir: &Path, collection: &str) -> Vec<Value> {
    fs::read_to_string(dir.join(format!("data/{collection}.jsonl")))
        .unwrap_or_default()
        .lines()
        .map(parse)
        .filter(|r| get(r, "removed") != "true")
        .collect()
}

/// Write the garden as an Obsidian-style folder of Markdown: one file per
/// page at its namespace, links to its parent and children, and each thread
/// with its replies nested under their parent message. `with_private` adds
/// the threads and messages, which only a backup holds. Rows with a
/// tombstone are never read, so they never appear.
fn markdown(dir: &Path, with_private: bool) -> BTreeMap<String, String> {
    let pages = rows(dir, "pages");
    let mut files = BTreeMap::new();
    for page in &pages {
        let ns = get(page, "namespace");
        let hid = get(page, "host_id");
        let mut md = format!("---\nid: {}\nnamespace: {ns}\n", get(page, "id"));
        if let Some((parent, _)) = ns.rsplit_once('/') {
            md.push_str(&format!("parent: \"[[{parent}]]\"\n"));
        }
        md.push_str(&format!(
            "---\n# {}\n\n{}\n",
            get(page, "title"),
            get(page, "body")
        ));
        let children: Vec<String> = pages
            .iter()
            .map(|c| get(c, "namespace"))
            .filter(|c| c.rsplit_once('/').is_some_and(|(p, _)| p == ns))
            .collect();
        if !children.is_empty() {
            md.push_str("\n## Pages under this one\n\n");
            for c in children {
                md.push_str(&format!("- [[{c}]]\n"));
            }
        }
        if with_private {
            let messages = rows(dir, "messages");
            for th in rows(dir, "threads")
                .iter()
                .filter(|t| get(t, "page") == hid)
            {
                md.push_str(&format!(
                    "\n## Thread: {} (`{}`)\n\n",
                    get(th, "title"),
                    get(th, "id")
                ));
                let inthread: Vec<&Value> = messages
                    .iter()
                    .filter(|m| get(m, "thread") == get(th, "host_id"))
                    .collect();
                fn walk(md: &mut String, all: &[&Value], parent: &str, depth: usize) {
                    for m in all.iter().filter(|m| get(m, "parent") == parent) {
                        md.push_str(&format!(
                            "{}- **{}** ({}): {} ^{}\n",
                            "  ".repeat(depth),
                            get(m, "author_name"),
                            get(m, "created_at"),
                            get(m, "text"),
                            get(m, "host_id"),
                        ));
                        walk(md, all, &get(m, "host_id"), depth + 1);
                    }
                }
                walk(&mut md, &inthread, "", 0);
            }
        }
        files.insert(format!("{ns}.md"), md);
    }
    files
}

#[test]
fn garden_fixture_passes_check() {
    let g = Garden::new("check", true);
    let o = g.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn private_threads_and_messages_reach_no_export_and_no_app_repository() {
    let g = Garden::new("leak", true);
    let o = g.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!out(&o).contains(SENTINEL), "{}", out(&o));
    let export = g.state.join("export");
    let names: Vec<String> = tree(&export).into_keys().collect();
    assert_eq!(names, ["data/pages.jsonl"], "only the published collection");
    assert!(!text_of(&tree(&export)).contains(SENTINEL));
    // The app repository never held a row: no file, no git history.
    assert!(!text_of(&tree(&g.app)).contains(SENTINEL));
    assert!(!git_in(&g.app, &["log", "-p", "--all"]).contains(SENTINEL));
    assert!(!g.site.join("data").exists());
    // Published pages alone give a public garden with no discussion.
    let public = markdown(&export, false);
    assert_eq!(public.len(), 3);
    assert!(!public.values().any(|m| m.contains(SENTINEL)));
}

#[test]
fn backup_makes_a_garden_with_hierarchy_and_discussion() {
    let g = Garden::new("markdown", true);
    let to = g.root.join("backup-1");
    let o = g.run(&["backup", "--out", to.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!out(&o).contains(SENTINEL), "{}", out(&o));
    let o = g.verify(&to);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!out(&o).contains(SENTINEL), "{}", out(&o));
    let md = markdown(&to, true);
    let names: Vec<&String> = md.keys().collect();
    assert_eq!(
        names,
        [
            "Garden.md",
            "Garden/Agents.md",
            "Garden/Agents/Messenger.md"
        ]
    );
    let messenger = &md["Garden/Agents/Messenger.md"];
    assert!(
        messenger.contains("parent: \"[[Garden/Agents]]\""),
        "{messenger}"
    );
    assert!(
        messenger.contains("## Thread: PRIVATE-SENTINEL thread: delivery order (`claude:th-1`)")
    );
    // The reply sits under the message it answers; the removed one is gone.
    assert!(messenger.contains("- **Agent A** (2026-12-01T09:01:00Z): PRIVATE-SENTINEL does order matter? ^m-1\n  - **Agent B**"));
    assert!(!md.values().any(|m| m.contains("m-3")));
    assert!(md["Garden.md"].contains("- [[Garden/Agents]]"));
    assert!(md["Garden/Agents.md"].contains("## Thread: PRIVATE-SENTINEL thread: naming"));
    assert!(md["Garden/Agents.md"].contains("- [[Garden/Agents/Messenger]]"));
}

#[test]
fn restore_into_an_empty_data_repository_gives_the_same_backup_and_garden() {
    let g = Garden::new("original", true);
    let b1 = g.root.join("backup-1");
    assert_eq!(code(&g.run(&["backup", "--out", b1.to_str().unwrap()])), 0);
    assert_eq!(code(&g.run(&["export"])), 0);
    let export1 = tree(&g.state.join("export"));
    let garden1 = markdown(&b1, true);

    // A new data repository and state folder; the app repository is the
    // fixture's again. Nothing of the first data checkout is used.
    let r = Garden::new("restored", false);
    assert!(!r.data.exists());
    assert_eq!(code(&r.verify(&b1)), 0);
    fs::create_dir_all(&r.data).unwrap();
    git_in(&r.repo, &["switch", "--quiet", "-c", "restore"]);
    fs::copy(
        b1.join("sitesync-data.json"),
        r.data.join("sitesync-data.json"),
    )
    .unwrap();
    copy_tree(&b1.join("data"), &r.data.join("data"));
    git_in(&r.repo, &["add", "-A"]);
    git_in(
        &r.repo,
        &["commit", "--quiet", "-m", "restore rows from a backup"],
    );
    git_in(&r.repo, &["switch", "--quiet", "main"]);
    git_in(&r.repo, &["merge", "--quiet", "--ff-only", "restore"]);
    git_in(&r.repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let o = r.run(&["check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));

    let b2 = r.root.join("backup-2");
    let o = r.run(&["backup", "--out", b2.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(tree(&b1), tree(&b2), "the restored backup differs");
    assert_eq!(markdown(&b2, true), garden1, "the restored garden differs");
    assert_eq!(code(&r.run(&["export"])), 0);
    assert_eq!(tree(&r.state.join("export")), export1);
    // Ids, including the removed message's, are unchanged.
    let ids = |d: &Path| -> Vec<String> {
        ["pages", "threads", "messages"]
            .iter()
            .flat_map(|c| {
                fs::read_to_string(d.join(format!("data/{c}.jsonl")))
                    .unwrap()
                    .lines()
                    .map(|l| get(&parse(l), "id"))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    assert_eq!(ids(&b1), ids(&b2));
    assert!(ids(&b2).contains(&"claude:m-3".to_string()));
}

#[test]
fn a_garden_with_the_wrong_data_id_is_refused() {
    let g = Garden::new("wrong-id", true);
    fs::write(
        g.data.join("sitesync-data.json"),
        r#"{"v":1,"id":"zzzzzzzzzzzzzzzz","schema":1}"#,
    )
    .unwrap();
    git_in(&g.repo, &["add", "-A"]);
    git_in(&g.repo, &["commit", "--quiet", "-m", "other id"]);
    git_in(&g.repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let o = g.run(&["export"]);
    assert_ne!(code(&o), 0, "{}", out(&o));
    assert!(!g.state.join("export").exists());
    assert!(!out(&o).contains(SENTINEL));
}
