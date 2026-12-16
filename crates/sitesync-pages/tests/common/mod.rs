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

/// A stand-in for `gh` in workflow mode. `gh api <path>` prints the file
/// `$HOME/api/<path with / ? & = as _>`, which holds the status line,
/// headers and body as `gh api --include` prints them, or a 404. When
/// `<file>.then` exists and the path was asked for at least `<file>.after`
/// times, it prints `<file>.then` instead. `gh run download <id>` copies
/// `$HOME/runs/<id>.json` into the folder as the digests file.
pub const FAKE_GH_API: &str = r#"#!/bin/sh
printf '%s\n' "$*" >> "$HOME/gh.log"
if [ "$1" = run ] && [ "$2" = download ]; then
  id=$3; dir=""
  while [ $# -gt 0 ]; do
    if [ "$1" = --dir ]; then dir=$2; fi
    shift
  done
  f="$HOME/runs/$id.json"
  if [ ! -f "$f" ]; then echo "no valid artifacts found to download" >&2; exit 1; fi
  cp "$f" "$dir/sitesync-digests.json"
  exit 0
fi
if [ "$1" != api ]; then echo "unexpected gh call" >&2; exit 2; fi
for a in "$@"; do path=$a; done
key=$(printf '%s' "$path" | tr '/?&=' '____')
f="$HOME/api/$key"
n=0
if [ -f "$HOME/count-$key" ]; then n=$(cat "$HOME/count-$key"); fi
echo $((n + 1)) > "$HOME/count-$key"
if [ -f "$f.then" ] && [ "$n" -ge "$(cat "$f.after")" ]; then f="$f.then"; fi
if [ ! -f "$f" ]; then
  printf 'HTTP/2.0 404 Not Found\r\n\r\n{"message":"Not Found"}'
  echo "gh: Not Found (HTTP 404)" >&2
  exit 1
fi
cat "$f"
"#;

/// A made-up commit id.
pub fn sha(c: char) -> String {
    c.to_string().repeat(40)
}

/// A made-up build digest.
pub fn digest(c: char) -> String {
    format!("sha256:{}", c.to_string().repeat(64))
}

/// A workflow-mode world: the stand-in `gh` above, and the settings for
/// the `pages.yml` workflow of sam/reading-list.
pub fn workflow_world(name: &str) -> World {
    let mut w = World::new(name);
    let gh = w.home.join("bin/gh");
    fs::write(&gh, FAKE_GH_API).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(w.home.join("api")).unwrap();
    fs::create_dir_all(w.home.join("runs")).unwrap();
    w.extra
        .push(("SITESYNC_PAGES_MODE".into(), "workflow".into()));
    w.extra
        .push(("SITESYNC_PAGES_WORKFLOW".into(), "pages.yml".into()));
    w
}

fn api_key(path: &str) -> String {
    path.chars()
        .map(|c| {
            if matches!(c, '/' | '?' | '&' | '=') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// When every stand-in run started and last changed, and a time between.
pub const RUN_START: &str = "2026-12-14T10:00:00Z";
pub const RUN_MIDDLE: &str = "2026-12-14T10:00:30Z";
pub const RUN_END: &str = "2026-12-14T10:01:00Z";

/// The path of the workflow's newest runs on `main`, newest created first.
pub const NEWEST_SUCCESS: &str =
    "repos/sam/reading-list/actions/workflows/pages.yml/runs?branch=main&per_page=100";

/// One run as the runs list gives it.
pub fn run_item(id: u64, conclusion: &str, attempt: u64, started: &str) -> String {
    format!(
        r#"{{"id":{id},"event":"push","status":"completed","conclusion":"{conclusion}","run_attempt":{attempt},"run_started_at":"{started}"}}"#
    )
}

/// The runs list holding `items`, newest created first.
pub fn runs_json(items: &[String]) -> String {
    format!(
        r#"{{"total_count":{},"workflow_runs":[{}]}}"#,
        items.len(),
        items.join(",")
    )
}

/// The answer listing `run` as the newest successful run.
pub fn newest_success_json(run: u64) -> String {
    runs_json(&[run_item(run, "success", 1, RUN_START)])
}

/// One deployment as GitHub lists it.
pub struct Dep {
    pub id: u64,
    pub sha: String,
    pub creator: String,
    pub state: String,
    pub status_creator: String,
    pub created_at: String,
    pub status_created_at: String,
    pub log_url: String,
}

impl Dep {
    /// A deployment that run `run` made and marked as succeeded. GitHub
    /// names the person whose push started the run as its creator.
    pub fn good(id: u64, sha: &str, run: u64) -> Dep {
        Dep {
            id,
            sha: sha.to_string(),
            creator: "sam".into(),
            state: "success".into(),
            status_creator: "sam".into(),
            created_at: RUN_MIDDLE.into(),
            status_created_at: "2026-12-14T10:00:40Z".into(),
            log_url: format!("https://github.com/sam/reading-list/actions/runs/{run}/job/{run}7"),
        }
    }
}

impl World {
    /// Answer `GET <path>` with `body` and HTTP `status`.
    pub fn answer(&self, path: &str, status: u16, body: &str) {
        fs::write(
            self.home.join("api").join(api_key(path)),
            format!("HTTP/2.0 {status} X\r\nContent-Type: application/json\r\n\r\n{body}"),
        )
        .unwrap();
    }

    /// From the `after`th ask on, answer `GET <path>` with `body` instead.
    pub fn answer_later(&self, path: &str, after: usize, body: &str) {
        let f = self.home.join("api").join(api_key(path));
        let f = f.display();
        fs::write(
            format!("{f}.then"),
            format!("HTTP/2.0 200 OK\r\n\r\n{body}"),
        )
        .unwrap();
        fs::write(format!("{f}.after"), after.to_string()).unwrap();
        let _ = fs::remove_file(self.home.join(format!("count-{}", api_key(path))));
    }

    /// A repository on `main` whose Pages a workflow deploys, and whose
    /// environment lets only `main` deploy.
    pub fn pages_by_workflow(&self) {
        let r = "repos/sam/reading-list";
        self.answer(r, 200, r#"{"default_branch":"main"}"#);
        self.answer(&format!("{r}/pages"), 200, r#"{"build_type":"workflow"}"#);
        self.answer(
            &format!("{r}/environments/github-pages"),
            200,
            r#"{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}"#,
        );
        self.answer(
            &format!("{r}/environments/github-pages/deployment-branch-policies?per_page=100"),
            200,
            r#"{"total_count":1,"branch_policies":[{"name":"main","type":"branch"}]}"#,
        );
    }

    /// The deployments list, newest first, and each one's newest status.
    pub fn deployments_json(&self, deps: &[Dep]) -> String {
        for d in deps {
            self.answer(
                &format!(
                    "repos/sam/reading-list/deployments/{}/statuses?per_page=1",
                    d.id
                ),
                200,
                &format!(
                    r#"[{{"id":{},"state":"{}","created_at":"{}","creator":{{"login":"{}"}},"log_url":"{}"}}]"#,
                    d.id + 5000,
                    d.state,
                    d.status_created_at,
                    d.status_creator,
                    d.log_url
                ),
            );
        }
        let items: Vec<String> = deps
            .iter()
            .map(|d| {
                format!(
                    r#"{{"id":{},"sha":"{}","ref":"main","environment":"github-pages","created_at":"{}","creator":{{"login":"{}"}}}}"#,
                    d.id, d.sha, d.created_at, d.creator
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    }

    pub fn deployments(&self, deps: &[Dep]) {
        let body = self.deployments_json(deps);
        self.answer(
            "repos/sam/reading-list/deployments?environment=github-pages&per_page=30",
            200,
            &body,
        );
    }

    /// A completed run of `path` on `branch` for `sha`.
    pub fn run(&self, id: u64, path: &str, branch: &str, sha: &str, conclusion: &str) {
        self.answer(
            &format!("repos/sam/reading-list/actions/runs/{id}"),
            200,
            &format!(
                r#"{{"id":{id},"path":"{path}","head_branch":"{branch}","head_sha":"{sha}","event":"push","status":"completed","conclusion":"{conclusion}","run_attempt":1,"run_started_at":"{RUN_START}","updated_at":"{RUN_END}"}}"#
            ),
        );
    }

    /// Pages' own status of the deployment of `sha`.
    pub fn pages_status(&self, sha: &str, status: &str) {
        self.answer(
            &format!("repos/sam/reading-list/pages/deployments/{sha}"),
            200,
            &format!(r#"{{"status":"{status}"}}"#),
        );
    }

    /// The digests file run `id` saved.
    pub fn run_digests(&self, id: u64, body: &str) {
        fs::write(self.home.join("runs").join(format!("{id}.json")), body).unwrap();
    }

    /// Name `run` as the newest successful run of the workflow on `main`.
    pub fn newest_success(&self, run: u64) {
        self.answer(NEWEST_SUCCESS, 200, &newest_success_json(run));
    }

    /// A trusted deployment of `sha` by run `run`, recording `digests`.
    /// The caller names the newest successful run.
    pub fn trusted(&self, dep: u64, sha: &str, run: u64, digests: &str) -> Dep {
        self.run(run, ".github/workflows/pages.yml", "main", sha, "success");
        self.pages_status(sha, "succeed");
        self.run_digests(run, digests);
        Dep::good(dep, sha, run)
    }

    /// The default branch's tip and the workflow's newest run for it.
    pub fn tip_run(&self, sha: &str, run: Option<(u64, &str, &str)>) {
        self.answer(
            "repos/sam/reading-list/branches/main",
            200,
            &format!(r#"{{"name":"main","commit":{{"sha":"{sha}"}}}}"#),
        );
        let runs = match run {
            None => String::new(),
            Some((id, status, conclusion)) => format!(
                r#"{{"id":{id},"head_sha":"{sha}","status":"{status}","conclusion":{}}}"#,
                if conclusion.is_empty() {
                    "null".to_string()
                } else {
                    format!("\"{conclusion}\"")
                }
            ),
        };
        self.answer(
            &format!("repos/sam/reading-list/actions/workflows/pages.yml/runs?branch=main&head_sha={sha}&per_page=1"),
            200,
            &format!(r#"{{"total_count":1,"workflow_runs":[{runs}]}}"#),
        );
    }
}
