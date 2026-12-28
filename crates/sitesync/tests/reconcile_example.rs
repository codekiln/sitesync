//! `docs/examples/reconcile.sh`, the example that brings each copy of a
//! site in line with the default branch's head. The script runs against a
//! bare repository standing in for GitHub, the fake adapter acting as a
//! host that remembers what was published, and a stand-in for `gh` that
//! keeps deployments and their statuses, with made-up data only. Each test
//! is one case of the deploy-reconcile spec.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/reconcile.sh")
}

fn read_script() -> String {
    fs::read_to_string(script()).unwrap()
}

// ---------- the checks ----------

/// Every way the script breaks its rules, one line each.
fn check_script(sh: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let header: String = sh
        .lines()
        .take_while(|l| l.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let mut pushes = 0;
    for (i, l) in sh.lines().enumerate() {
        let n = i + 1;
        let t = l.trim_start();
        if t.starts_with('#') {
            continue;
        }
        if t.contains("git push") {
            pushes += 1;
            let forced = ["--force", " -f", "--mirror", "--delete", " +", "\"+", ":+"]
                .iter()
                .any(|w| t.contains(w));
            if forced {
                problems.push(format!("reconcile.sh line {n}: a push with force: {t}"));
            }
        }
        let mut rest = t;
        while let Some(i) = rest.find("RECONCILE_") {
            let name: String = rest[i..]
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || *c == '_')
                .collect();
            if !header.contains(&format!("#   {name} ")) {
                problems.push(format!(
                    "reconcile.sh line {n}: {name} is not listed in the settings"
                ));
            }
            rest = &rest[i + name.len()..];
        }
    }
    if pushes == 0 {
        problems.push("reconcile.sh: no git push".into());
    }
    problems
}

#[test]
fn the_example_script_passes_its_checks() {
    let problems = check_script(&read_script());
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn force_push_fails_ci() {
    let sh = read_script();
    let line = "git push --quiet \"$remote\" \"HEAD:refs/heads/$default\"";
    assert!(sh.contains(line));
    for forced in [
        "git push --force --quiet \"$remote\" \"HEAD:refs/heads/$default\"",
        "git push --quiet \"$remote\" \"+HEAD:refs/heads/$default\"",
        "git push --force-with-lease \"$remote\" \"HEAD:refs/heads/$default\"",
    ] {
        let problems = check_script(&sh.replacen(line, forced, 1));
        assert_eq!(problems.len(), 1, "{forced}: {problems:#?}");
    }
}

#[test]
fn a_setting_missing_from_the_header_fails_ci() {
    let sh = read_script().replacen(
        "sitesync=${SITESYNC:-sitesync}",
        "sitesync=${SITESYNC:-sitesync}\nextra=${RECONCILE_EXTRA:-}",
        1,
    );
    let problems = check_script(&sh);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("RECONCILE_EXTRA"), "{problems:#?}");
}

// ---------- the script ----------

const MANIFEST: &str = r#"{
  "site": "reading-list",
  "copies": ["claude", "pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "pages": {"form": "comment"}}
    }
  }
}"#;
const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"limits":{"bytes":20971520}}"#;
const NEEDS_READ: &str =
    r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"reading-list"}}]}"#;
const BUILD: &str = "mkdir -p site/dist/pages site/dist/claude && cp site/src/index.html site/dist/pages/ && cp site/src/index.html site/dist/claude/";
const ENV_PAGES: &str = "reading-list/pages";
const RECORD_MSG: &str = "🍱 chore(site): record the pages copy of reading-list";

/// The stand-in for `gh`: it logs each call, keeps one line per
/// deployment as `<sha> <environment> <id>`, answers a lookup from those
/// lines and a creation with the next id.
const GH: &str = r#"#!/bin/sh
input=""
url=""
for a in "$@"; do
  [ "$a" = --input ] && input=$(cat)
  case "$a" in repos/*) url=$a ;; esac
done
printf '%s\t%s\n' "$*" "$input" >> "$GH_DIR/gh.log"
case "$url" in
  *'/deployments?'*)
    sha=$(printf '%s' "$url" | sed -n 's/.*sha=\([^&]*\).*/\1/p')
    env=$(printf '%s' "$url" | sed -n 's/.*environment=\([^&]*\).*/\1/p' | sed 's/%2F/\//g')
    grep "^$sha $env " "$GH_DIR/deployments" 2> /dev/null | cut -d' ' -f3
    ;;
  */statuses) ;;
  */deployments)
    sha=$(printf '%s' "$input" | sed -n 's/.*"ref":"\([^"]*\)".*/\1/p')
    env=$(printf '%s' "$input" | sed -n 's/.*"environment":"\([^"]*\)".*/\1/p')
    n=$(($(cat "$GH_DIR/deployments" 2> /dev/null | wc -l) + 1))
    echo "$sha $env $n" >> "$GH_DIR/deployments"
    echo "$n"
    ;;
esac
"#;

fn private(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

/// A JSON string literal.
fn quote(s: &str) -> String {
    sitesync_sdk::json::to_string(&sitesync_sdk::json::Value::Str(s.to_string()))
}

/// One machine that runs the script: its own clone and state folder.
struct Machine {
    work: PathBuf,
    state: PathBuf,
    xdg: PathBuf,
}

/// A bare repository standing in for GitHub, a clone that merges pull
/// requests into it, the fake host, the adapters file and the `gh`
/// stand-in, all under one folder.
struct R {
    root: PathBuf,
    origin: PathBuf,
    seed: PathBuf,
    cfg: PathBuf,
    host: PathBuf,
    a: Machine,
}

impl R {
    fn new(name: &str) -> R {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("reconcile-script")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        fs::write(
            root.join("gitconfig"),
            "[user]\n\tname = sitesync-test\n\temail = test@example.invalid\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        let mut r = R {
            origin: root.join("origin.git"),
            seed: root.join("seed"),
            cfg: root.join("cfg"),
            host: root.join("host"),
            a: Machine {
                work: PathBuf::new(),
                state: PathBuf::new(),
                xdg: PathBuf::new(),
            },
            root,
        };
        fs::create_dir_all(&r.cfg).unwrap();
        private(&r.cfg, 0o755);
        r.git(
            &r.root,
            &["init", "--quiet", "--bare", r.origin.to_str().unwrap()],
        );
        r.git(
            &r.root,
            &[
                "clone",
                "--quiet",
                r.origin.to_str().unwrap(),
                r.seed.to_str().unwrap(),
            ],
        );
        let site = r.seed.join("site");
        fs::create_dir_all(site.join("data")).unwrap();
        fs::create_dir_all(site.join("src")).unwrap();
        fs::write(site.join("sitesync.json"), MANIFEST).unwrap();
        fs::write(site.join("data/.keep"), "").unwrap();
        fs::write(site.join("src/index.html"), page("start")).unwrap();
        fs::write(r.seed.join(".gitignore"), "dist/\n.sitesync/\n").unwrap();
        r.git(&r.seed, &["add", "-A"]);
        r.git(&r.seed, &["commit", "--quiet", "-m", "start"]);
        r.git(
            &r.seed,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        );
        let fake = fs::canonicalize(env!("CARGO_BIN_EXE_sitesync-fake-adapter")).unwrap();
        let entry = format!(
            r#"{{"program": "{}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{1}/script.json", "SITESYNC_FAKE_LOG": "{1}/log.jsonl", "SITESYNC_FAKE_HOST": "{2}"}}, "tools": {{"read": ["get_artifact"], "write": ["publish_files"]}}}}"#,
            fake.display(),
            r.cfg.display(),
            r.host.display()
        );
        let adapters = r.cfg.join("adapters.json");
        fs::write(
            &adapters,
            format!(r#"{{"v": 1, "adapters": {{"claude": {entry}, "pages": {entry}}}}}"#),
        )
        .unwrap();
        private(&adapters, 0o644);
        r.rules(&[]);
        let bin = r.root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("gh"), GH).unwrap();
        private(&bin.join("gh"), 0o755);
        r.a = r.machine("a");
        r
    }

    fn machine(&self, name: &str) -> Machine {
        let dir = self.root.join("machines").join(name);
        let m = Machine {
            work: dir.join("work"),
            state: dir.join("state"),
            xdg: dir.join("xdg-state"),
        };
        fs::create_dir_all(&m.state).unwrap();
        private(&m.state, 0o700);
        self.git(
            &self.root,
            &[
                "clone",
                "--quiet",
                self.origin.to_str().unwrap(),
                m.work.to_str().unwrap(),
            ],
        );
        m
    }

    /// The fake adapter's rules, before its host mode: `describe` always,
    /// and `extra` first.
    fn rules(&self, extra: &[(&str, &str)]) {
        let mut rules: Vec<String> = extra
            .iter()
            .map(|(when, line)| format!(r#"{{"when":{when},"lines":[{}]}}"#, quote(line)))
            .collect();
        rules.push(format!(
            r#"{{"when":{{"op":"describe"}},"lines":[{}]}}"#,
            quote(DESCRIBE)
        ));
        fs::write(
            self.cfg.join("script.json"),
            format!(r#"{{"rules":[{}]}}"#, rules.join(",")),
        )
        .unwrap();
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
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

    /// Merge a pull request that changes the page to `text`, as GitHub
    /// does, and return the merge's commit.
    fn merge(&self, text: &str) -> String {
        self.git(&self.seed, &["fetch", "--quiet", "origin"]);
        self.git(&self.seed, &["reset", "--quiet", "--hard", "origin/main"]);
        fs::write(self.seed.join("site/src/index.html"), page(text)).unwrap();
        self.git(&self.seed, &["commit", "--quiet", "-am", text]);
        self.git(
            &self.seed,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        );
        self.git(&self.seed, &["rev-parse", "HEAD"])
    }

    fn revert(&self, commit: &str) -> String {
        self.git(&self.seed, &["fetch", "--quiet", "origin"]);
        self.git(&self.seed, &["reset", "--quiet", "--hard", "origin/main"]);
        self.git(&self.seed, &["revert", "--quiet", "--no-edit", commit]);
        self.git(
            &self.seed,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        );
        self.git(&self.seed, &["rev-parse", "HEAD"])
    }

    fn command(&self, m: &Machine, copies: &str) -> Command {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new("bash");
        c.arg(script())
            .current_dir(&self.root)
            .env("PATH", path)
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("XDG_STATE_HOME", &m.xdg)
            .env("GH_DIR", &self.root)
            .env("SITESYNC", env!("CARGO_BIN_EXE_sitesync"))
            .env("RECONCILE_SITE", m.work.join("site"))
            .env("RECONCILE_COPIES", copies)
            .env("RECONCILE_STATE", &m.state)
            .env("RECONCILE_ADAPTERS", self.cfg.join("adapters.json"))
            .env("RECONCILE_BUILD", BUILD)
            .env("RECONCILE_REPOSITORY", "example-owner/example-app");
        c
    }

    fn run(&self) -> Output {
        self.command(&self.a, "pages").output().unwrap()
    }

    /// Run machine `m` with `sitesync` as the sitesync program.
    fn run_with(&self, m: &Machine, sitesync: &Path) -> Output {
        self.command(m, "pages")
            .env("SITESYNC", sitesync)
            .output()
            .unwrap()
    }

    /// A shell script in `bin/` that stands in for sitesync.
    fn wrapper(&self, name: &str, body: &str) -> PathBuf {
        let p = self.root.join("bin").join(name);
        fs::write(
            &p,
            format!(
                "#!/bin/sh\nreal=\"{}\"\n{body}",
                env!("CARGO_BIN_EXE_sitesync")
            ),
        )
        .unwrap();
        private(&p, 0o755);
        p
    }

    /// Every publish the host took, as `<copy> <digest>`.
    fn published(&self) -> Vec<String> {
        fs::read_to_string(self.host.join("published.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn live(&self, copy: &str) -> String {
        fs::read_to_string(self.host.join(format!("live-{copy}.json"))).unwrap_or_default()
    }

    /// Each deployment as (sha, environment, id).
    fn deployments(&self) -> Vec<(String, String, String)> {
        fs::read_to_string(self.root.join("deployments"))
            .unwrap_or_default()
            .lines()
            .map(|l| {
                let v: Vec<&str> = l.split(' ').collect();
                (v[0].to_string(), v[1].to_string(), v[2].to_string())
            })
            .collect()
    }

    fn gh_calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("gh.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// The states posted to deployment `id`, in order, each with the JSON
    /// that was sent.
    fn statuses(&self, id: &str) -> Vec<(String, String)> {
        let path = format!("/deployments/{id}/statuses");
        self.gh_calls()
            .into_iter()
            .filter(|c| c.contains(&path))
            .map(|c| {
                let body = c.split('\t').nth(1).unwrap_or("").to_string();
                let state = body
                    .split("\"state\":\"")
                    .nth(1)
                    .and_then(|s| s.split('"').next())
                    .unwrap_or("")
                    .to_string();
                (state, body)
            })
            .collect()
    }

    fn states(&self, id: &str) -> Vec<String> {
        self.statuses(id).into_iter().map(|(s, _)| s).collect()
    }

    fn origin_main(&self) -> String {
        self.git(&self.origin, &["rev-parse", "refs/heads/main"])
    }

    fn origin_ref(&self, name: &str) -> Option<String> {
        let o = Command::new("git")
            .current_dir(&self.origin)
            .args(["rev-parse", "--verify", "--quiet", name])
            .output()
            .unwrap();
        o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }

    fn claim_state(&self, copy: &str) -> Option<String> {
        let c = self.origin_ref(&format!("refs/sitesync/claims/reading-list/{copy}"))?;
        let msg = self.git(&self.origin, &["log", "-1", "--format=%B", &c]);
        msg.lines()
            .find_map(|l| l.strip_prefix("state: "))
            .map(str::to_string)
    }
}

fn page(text: &str) -> String {
    format!("<!doctype html><title>reading-list</title><p>{text}</p>\n")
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

#[test]
fn merge_a_publishes_and_leaves_one_success_deployment() {
    let r = R::new("first-merge");
    let a = r.merge("A");
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    assert_eq!(
        r.deployments(),
        vec![(a.clone(), ENV_PAGES.to_string(), "1".to_string())]
    );
    assert_eq!(r.states("1"), ["queued", "in_progress", "success"]);
    let (_, success) = r.statuses("1").pop().unwrap();
    assert!(
        success.contains(r#""environment_url":"https://example.test/pages""#),
        "{success}"
    );
    let head = r.origin_main();
    assert_eq!(
        r.git(&r.origin, &["log", "-1", "--format=%B", &head]),
        RECORD_MSG
    );
    assert_eq!(r.git(&r.origin, &["rev-parse", &format!("{head}^")]), a);
    assert_eq!(
        r.git(
            &r.origin,
            &["diff", "--name-only", &format!("{head}^"), &head]
        ),
        "site/records/pages.json"
    );
    let record = r.git(
        &r.origin,
        &["show", &format!("{head}:site/records/pages.json")],
    );
    assert!(record.contains(&r.live("pages")), "{record}");
    assert_eq!(r.claim_state("pages").as_deref(), Some("released"));
}

#[test]
fn a_rerun_publishes_nothing_and_writes_nothing() {
    let r = R::new("rerun");
    r.merge("A");
    assert_eq!(code(&r.run()), 0);
    let (main, claim, calls) = (
        r.origin_main(),
        r.origin_ref("refs/sitesync/claims/reading-list/pages"),
        r.gh_calls().len(),
    );
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("pages shows"), "{}", out(&o));
    assert_eq!(r.published().len(), 1);
    assert_eq!(r.origin_main(), main);
    assert_eq!(
        r.origin_ref("refs/sitesync/claims/reading-list/pages"),
        claim
    );
    assert_eq!(r.gh_calls().len(), calls, "{:?}", r.gh_calls());
}

#[test]
fn b_and_c_with_no_run_between_deploy_c_only() {
    let r = R::new("collapse");
    r.merge("A");
    assert_eq!(code(&r.run()), 0);
    let b = r.merge("B");
    let c = r.merge("C");
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 2, "{:?}", r.published());
    let built = sitesync_sdk::digest::digest_folder(&r.a.work.join("site/dist/pages"))
        .unwrap()
        .digest;
    assert_eq!(r.live("pages"), built);
    let shas: Vec<String> = r.deployments().into_iter().map(|d| d.0).collect();
    assert!(!shas.contains(&b), "{shas:?}");
    assert!(shas.contains(&c), "{shas:?}");
    assert_eq!(shas.len(), 2, "{shas:?}");
}

#[test]
fn a_revert_of_c_redeploys_bs_digest() {
    let r = R::new("revert");
    r.merge("B");
    assert_eq!(code(&r.run()), 0);
    let b_digest = r.live("pages");
    let c = r.merge("C");
    assert_eq!(code(&r.run()), 0);
    assert_ne!(r.live("pages"), b_digest);
    r.revert(&c);
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.live("pages"), b_digest);
    assert_eq!(r.published().len(), 3, "{:?}", r.published());
}

#[test]
fn two_runs_started_together_publish_once() {
    // Machine b plans, and before it claims, machine a runs to the end.
    // b's claim was made on the claim b fetched, so its push is refused.
    let r = R::new("together");
    let a = r.merge("A");
    let b = r.machine("b");
    let path = format!(
        "{}:{}",
        r.root.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let other = format!(
        "env XDG_STATE_HOME='{}' RECONCILE_SITE='{}' RECONCILE_STATE='{}' SITESYNC=\"$real\" PATH='{path}' bash '{}' >&2",
        r.a.xdg.display(),
        r.a.work.join("site").display(),
        r.a.state.display(),
        script().display()
    );
    let wrapper = r.wrapper(
        "sitesync-then-other",
        &format!(
            "\"$real\" \"$@\"; status=$?\nif [ \"$1\" = plan ] && [ ! -e '{0}/other-ran' ]; then\n  touch '{0}/other-ran'\n  {other}\nfi\nexit $status\n",
            r.root.display()
        ),
    );
    let o = r.run_with(&b, &wrapper);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("another run claimed the copy after this run started"),
        "{}",
        out(&o)
    );
    assert!(r.root.join("other-ran").exists());
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    assert_eq!(
        r.deployments(),
        vec![(a, ENV_PAGES.to_string(), "1".to_string())]
    );
    assert_eq!(r.states("1"), ["queued", "in_progress", "success"]);
}

#[test]
fn a_run_that_finds_a_claim_in_progress_publishes_nothing() {
    // Another machine claimed this commit a moment ago and is publishing.
    let r = R::new("in-progress");
    let a = r.merge("A");
    let tree = r.git(&r.seed, &["hash-object", "-t", "tree", "/dev/null"]);
    let claim = r.git(
        &r.seed,
        &[
            "commit-tree",
            &tree,
            "-m",
            &format!(
                "sitesync claim\n\nsite: reading-list\ncopy: pages\ncommit: {a}\nstate: claimed\nnonce: 00"
            ),
        ],
    );
    r.git(
        &r.seed,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("{claim}:refs/sitesync/claims/reading-list/pages"),
        ],
    );
    let o = r.run();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("has not released it"), "{}", out(&o));
    assert!(r.published().is_empty());
    assert!(r.gh_calls().is_empty(), "{:?}", r.gh_calls());
    // Once the claim is older than the limit, a run takes over.
    let o = r
        .command(&r.a, "pages")
        .env("RECONCILE_CLAIM_SECONDS", "0")
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 1);
}

#[test]
fn a_run_stopped_after_the_publish_writes_only_the_record_next_time() {
    let r = R::new("stopped");
    let a = r.merge("A");
    // apply publishes, then the run stops before the record is written.
    let wrapper = r.wrapper(
        "sitesync-stop-after-publish",
        "\"$real\" \"$@\"; status=$?\nif [ \"$1\" = apply ]; then rm -f \"$2/records/pages.json\"; exit 2; fi\nexit $status\n",
    );
    let o = r.run_with(&r.a, &wrapper);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert_eq!(r.published().len(), 1);
    assert_eq!(r.origin_main(), a, "a record was pushed");
    assert_eq!(r.states("1"), ["queued", "in_progress", "error"]);
    assert_eq!(r.claim_state("pages").as_deref(), Some("released"));
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    let head = r.origin_main();
    assert_eq!(
        r.git(&r.origin, &["log", "-1", "--format=%B", &head]),
        RECORD_MSG
    );
    assert_eq!(r.deployments().len(), 1, "{:?}", r.deployments());
    assert_eq!(
        r.states("1"),
        [
            "queued",
            "in_progress",
            "error",
            "queued",
            "in_progress",
            "success"
        ]
    );
}

#[test]
fn an_agent_copy_stays_queued_and_pushes_nothing() {
    let r = R::new("agent");
    r.rules(&[(r#"{"op":"status","copy":"claude"}"#, NEEDS_READ)]);
    let a = r.merge("A");
    let o = r.command(&r.a, "claude").output().unwrap();
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains(r#""order":"#),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("needs an agent session"), "{}", out(&o));
    assert_eq!(
        r.deployments(),
        vec![(
            a.clone(),
            "reading-list/claude".to_string(),
            "1".to_string()
        )]
    );
    let statuses = r.statuses("1");
    assert_eq!(statuses.len(), 1, "{statuses:?}");
    assert_eq!(statuses[0].0, "queued");
    assert!(statuses[0].1.contains("needs an agent session"));
    assert_eq!(r.origin_main(), a);
    assert_eq!(
        r.origin_ref("refs/sitesync/claims/reading-list/claude"),
        None
    );
    assert!(r.published().is_empty());
}

#[test]
fn a_second_run_while_one_holds_the_lock_changes_nothing() {
    let r = R::new("locked");
    let a = r.merge("A");
    fs::create_dir(r.a.state.join("reconcile.lock")).unwrap();
    let o = r.run();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("another reconcile run holds"),
        "{}",
        out(&o)
    );
    assert!(r.published().is_empty());
    assert_eq!(r.origin_main(), a);
    assert!(r.a.state.join("reconcile.lock").is_dir());
}

#[test]
fn a_clone_with_uncommitted_changes_changes_nothing() {
    let r = R::new("dirty");
    r.merge("A");
    fs::write(r.a.work.join("site/sitesync.json"), "{}").unwrap();
    let o = r.run();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted changes"), "{}", out(&o));
    assert!(r.published().is_empty());
    assert!(r.gh_calls().is_empty());
}

/// The build with a stamp: the page, then `sitesync stamp`.
const STAMPED_BUILD: &str = "rm -rf site/dist/pages && mkdir -p site/dist/pages && cp site/src/index.html site/dist/pages/ && \"$SITESYNC\" stamp site --out site/dist/pages";

impl R {
    /// Merge a pull request that changes only a file outside the site.
    fn merge_outside(&self, text: &str) -> String {
        self.git(&self.seed, &["fetch", "--quiet", "origin"]);
        self.git(&self.seed, &["reset", "--quiet", "--hard", "origin/main"]);
        fs::write(self.seed.join("README.md"), format!("{text}\n")).unwrap();
        self.git(&self.seed, &["add", "README.md"]);
        self.git(&self.seed, &["commit", "--quiet", "-m", text]);
        self.git(
            &self.seed,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        );
        self.git(&self.seed, &["rev-parse", "HEAD"])
    }

    fn run_stamped(&self) -> Output {
        self.command(&self.a, "pages")
            .env("RECONCILE_BUILD", STAMPED_BUILD)
            .output()
            .unwrap()
    }

    fn stamp_commit(&self) -> String {
        let s =
            fs::read_to_string(self.a.work.join("site/dist/pages/sitesync-build.json")).unwrap();
        s.split("\"source_commit\":\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .unwrap()
            .to_string()
    }
}

#[test]
fn an_unrelated_merge_publishes_nothing_with_a_stamped_build() {
    let r = R::new("stamped-unrelated");
    let a = r.merge("A");
    let o = r.run_stamped();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    assert_eq!(r.stamp_commit(), a);
    let (main, calls) = (r.origin_main(), r.gh_calls().len());

    // A merge outside the site, after the record commit: the stamp still
    // names A, the digest is the same, and the run publishes nothing.
    let unrelated = r.merge_outside("docs: a readme");
    let o = r.run_stamped();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("pages shows"), "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    assert_eq!(r.stamp_commit(), a);
    assert_eq!(r.origin_main(), unrelated);
    assert_ne!(main, unrelated);
    assert_eq!(r.gh_calls().len(), calls, "{:?}", r.gh_calls());

    // A merge inside the site publishes, stamped with its own commit.
    let b = r.merge("B");
    let o = r.run_stamped();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 2, "{:?}", r.published());
    assert_eq!(r.stamp_commit(), b);
}
