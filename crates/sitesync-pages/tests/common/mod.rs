//! Shared helpers: a local bare repository stands in for GitHub, and a
//! fake `gh` on `PATH` answers from files, so no test opens a network
//! connection.

#![allow(dead_code)]

use sitesync_sdk::json::{self, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

pub fn adapter() -> PathBuf {
    fs::canonicalize(env!("CARGO_BIN_EXE_sitesync-pages")).unwrap()
}

/// A fresh folder under the target directory, mode 700.
pub fn temp(name: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("pages")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();
    // The real path: a target folder may sit behind a symbolic link.
    fs::canonicalize(base).unwrap()
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A world: a bare repository for GitHub, a home folder with a fake `gh`,
/// and a work folder for the adapter.
pub struct World {
    pub root: PathBuf,
    pub remote: PathBuf,
    pub home: PathBuf,
    pub work: PathBuf,
    pub extra: Vec<(String, String)>,
}

pub const FAKE_GH: &str = r#"#!/bin/sh
# A stand-in for gh: logs its arguments and prints the page file.
printf '%s\n' "$*" >> "$HOME/gh.log"
page=1
for a in "$@"; do
  case "$a" in page=*) page="${a#page=}" ;; esac
done
if [ -f "$HOME/gh-fail" ]; then echo "HTTP 502" >&2; exit 1; fi
cat "$HOME/page-$page.json"
"#;

impl World {
    pub fn new(name: &str) -> World {
        let root = temp(name);
        let remote = root.join("remote.git");
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        git(&root, &["init", "--quiet", "--bare", "remote.git"]);
        git(&remote, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        let bin = home.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("gh"), FAKE_GH).unwrap();
        fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
        World {
            work: root.join("work"),
            root,
            remote,
            home,
            extra: Vec::new(),
        }
    }

    pub fn env(&self) -> Vec<(String, String)> {
        let path = format!(
            "{}:{}",
            self.home.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut e = vec![
            ("PATH".to_string(), path),
            ("HOME".to_string(), self.home.display().to_string()),
            ("SITESYNC_PAGES_REPO".into(), "sam/reading-list".into()),
            (
                "SITESYNC_PAGES_WORK".into(),
                self.work.display().to_string(),
            ),
            (
                "SITESYNC_PAGES_REMOTE".into(),
                self.remote.display().to_string(),
            ),
            ("SITESYNC_PAGES_ROOT_SITE".into(), "home".into()),
        ];
        e.extend(self.extra.iter().cloned());
        e
    }

    /// Send one request; return the answer's lines and standard error.
    pub fn ask(&self, req: &str) -> (Vec<Value>, String) {
        let mut child = Command::new(adapter())
            .env_clear()
            .envs(self.env())
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{req}\n").as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(o.status.success(), "the adapter exits 0");
        let lines = String::from_utf8(o.stdout)
            .unwrap()
            .lines()
            .map(|l| json::parse(l, json::LIMITS).unwrap())
            .collect();
        (lines, String::from_utf8_lossy(&o.stderr).into_owned())
    }

    pub fn last(&self, req: &str) -> Value {
        self.ask(req).0.pop().unwrap()
    }

    pub fn status(&self, site: &str) -> Value {
        self.last(&format!(
            r#"{{"v":1,"op":"status","site":"{site}","copy":"pages","record":null}}"#
        ))
    }

    pub fn publish(&self, site: &str, dir: &Path, from: Option<&str>) -> Value {
        let d = sitesync_sdk::digest::digest_folder(dir).unwrap().digest;
        self.publish_digest(site, dir, &d, from)
    }

    pub fn publish_digest(
        &self,
        site: &str,
        dir: &Path,
        digest: &str,
        from: Option<&str>,
    ) -> Value {
        let from = from.map_or("null".to_string(), |f| format!("\"{f}\""));
        self.last(&format!(
            r#"{{"v":1,"op":"publish","site":"{site}","copy":"pages","record":null,"dir":"{}","digest":"{digest}","from":{from}}}"#,
            dir.display()
        ))
    }

    /// The files of the Pages branch, by path, as text.
    pub fn branch_files(&self) -> Vec<(String, String)> {
        let list = git(&self.remote, &["ls-tree", "-r", "--name-only", "gh-pages"]);
        list.lines()
            .map(|p| {
                let spec = format!("gh-pages:{p}");
                (p.to_string(), git(&self.remote, &["show", &spec]))
            })
            .collect()
    }

    pub fn tip(&self) -> String {
        git(&self.remote, &["rev-parse", "refs/heads/gh-pages"])
    }

    /// Commit a change to the Pages branch by hand, as someone with push
    /// access might: `edit` gets a checkout of the branch.
    pub fn edit_branch(&self, edit: impl FnOnce(&Path)) {
        let c = self.root.join(format!("hand-{}", self.tip()));
        let r = self.remote.display().to_string();
        let cs = c.display().to_string();
        git(
            &self.root,
            &["clone", "--quiet", "--branch", "gh-pages", &r, &cs],
        );
        edit(&c);
        git(&c, &["add", "-A"]);
        git(&c, &["commit", "--quiet", "-m", "by hand"]);
        git(&c, &["push", "--quiet", "origin", "gh-pages"]);
    }
}

/// Write a build folder from `(path, text)` pairs.
pub fn build(dir: &Path, files: &[(&str, &str)]) -> PathBuf {
    let _ = fs::remove_dir_all(dir);
    for (p, t) in files {
        let f = dir.join(p);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, t).unwrap();
    }
    dir.to_path_buf()
}

pub fn ok(v: &Value) -> bool {
    matches!(v, Value::Obj(o) if o.get("ok") == Some(&Value::Bool(true)))
}

pub fn get<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Obj(o) => o.get(k).unwrap_or(&Value::Null),
        _ => &Value::Null,
    }
}

pub fn error(v: &Value) -> String {
    match get(v, "error") {
        Value::Str(s) => s.clone(),
        other => panic!("expected an error, got {other:?} in {}", json::to_string(v)),
    }
}

/// An issue form template for `site` and `collection`.
pub fn form(site: &str, collection: &str) -> String {
    format!(
        "name: Comment\ndescription: A comment.\ntitle: \"[{site}] comment\"\nlabels: [\"sitesync row\", \"site:{site}\", \"collection:{collection}\"]\nbody:\n  - type: markdown\n    attributes:\n      value: |\n        A row, not a work item.\n  - type: input\n    id: book\n    attributes:\n      label: Book\n    validations:\n      required: true\n  - type: textarea\n    id: text\n    attributes:\n      label: Comment\n"
    )
}

/// One issue as the fake `gh` returns it after `--jq`.
pub fn issue(number: i64, body: &str) -> String {
    let mut b = String::new();
    json::write_str(body, &mut b);
    format!(
        r#"{{"number":{number},"created_at":"2026-12-14T15:04:{:02}Z","body":{b},"pr":false,"uid":{},"login":"reader{number}"}}"#,
        number % 60,
        1000 + number
    )
}

pub fn comment_body(book: &str, text: &str) -> String {
    format!("### Book\r\n\r\n{book}\r\n\r\n### Comment\r\n\r\n{text}")
}

impl World {
    /// Push a `main` branch holding `files` to the stand-in for GitHub.
    pub fn push_main(&self, files: &[(&str, &str)]) {
        let c = self.root.join("main-src");
        let _ = fs::remove_dir_all(&c);
        build(&c, files);
        git(&c, &["init", "--quiet"]);
        git(&c, &["add", "-A"]);
        git(&c, &["commit", "--quiet", "-m", "main"]);
        let r = self.remote.display().to_string();
        git(
            &c,
            &["push", "--quiet", "--force", &r, "HEAD:refs/heads/main"],
        );
    }

    /// Set the fake `gh`'s pages: each a list of issues.
    pub fn issues(&self, pages: &[Vec<String>], n_override: Option<i64>) {
        for (i, items) in pages.iter().enumerate() {
            let n = if i + 1 < pages.len() {
                100
            } else {
                n_override.unwrap_or(items.len() as i64)
            };
            fs::write(
                self.home.join(format!("page-{}.json", i + 1)),
                format!(r#"{{"n":{n},"items":[{}]}}"#, items.join(",")),
            )
            .unwrap();
        }
    }

    pub fn pull(&self, site: &str, collection: &str, cursor: Option<&str>) -> (Vec<Value>, String) {
        let c = cursor.map_or("null".to_string(), |c| format!("\"{c}\""));
        self.ask(&format!(
            r#"{{"v":1,"op":"pull","site":"{site}","copy":"pages","record":null,"collection":"{collection}","kind":"append","cursor":{c}}}"#
        ))
    }

    pub fn gh_log(&self) -> String {
        fs::read_to_string(self.home.join("gh.log")).unwrap_or_default()
    }
}
