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

/// One machine that runs the script: its own clone and state folder, and
/// for a site with data, its own clone of the data repository.
struct Machine {
    work: PathBuf,
    state: PathBuf,
    xdg: PathBuf,
    data: PathBuf,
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
    /// For a site with data: the bare data repository and a clone that
    /// merges rows into it.
    data: Option<(PathBuf, PathBuf)>,
}

impl R {
    fn new(name: &str) -> R {
        R::build(name, false)
    }

    /// A site whose rows live in a data repository of their own.
    fn with_data(name: &str) -> R {
        R::build(name, true)
    }

    fn build(name: &str, with_data: bool) -> R {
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
                data: PathBuf::new(),
            },
            data: None,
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
        fs::create_dir_all(site.join("src")).unwrap();
        if with_data {
            fs::write(site.join("sitesync.json"), data_manifest()).unwrap();
            let (origin, seed) = (r.root.join("data.git"), r.root.join("data-seed"));
            r.git(
                &r.root,
                &["init", "--quiet", "--bare", origin.to_str().unwrap()],
            );
            r.git(
                &r.root,
                &[
                    "clone",
                    "--quiet",
                    origin.to_str().unwrap(),
                    seed.to_str().unwrap(),
                ],
            );
            let root = seed.join(DATA_ROOT);
            fs::create_dir_all(root.join("data")).unwrap();
            fs::write(
                root.join("sitesync-data.json"),
                format!(r#"{{"v":1,"id":"{DATA_ID}","schema":1}}"#),
            )
            .unwrap();
            fs::write(root.join("data/comments.jsonl"), comment("c1", "first")).unwrap();
            r.git(&seed, &["add", "-A"]);
            r.git(&seed, &["commit", "--quiet", "-m", "rows"]);
            r.git(
                &seed,
                &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
            );
            r.data = Some((origin, seed));
        } else {
            fs::create_dir_all(site.join("data")).unwrap();
            fs::write(site.join("sitesync.json"), MANIFEST).unwrap();
            fs::write(site.join("data/.keep"), "").unwrap();
        }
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
            data: dir.join("data"),
        };
        if let Some((origin, _)) = &self.data {
            self.git(
                &self.root,
                &[
                    "clone",
                    "--quiet",
                    origin.to_str().unwrap(),
                    m.data.to_str().unwrap(),
                ],
            );
        }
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
        self.command_with(m, copies, &script())
    }

    /// Run `sh` in place of the example script, as for a broken copy of it.
    fn command_with(&self, m: &Machine, copies: &str, sh: &Path) -> Command {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new("bash");
        c.arg(sh)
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
        if self.data.is_some() {
            c.env("RECONCILE_DATA", m.data.join(DATA_ROOT))
                .env("RECONCILE_BUILD", DATA_BUILD);
        }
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

// ---------- a site whose rows live in a data repository ----------

/// The made-up id a site with data and its data root share.
const DATA_ID: &str = "k7q2m9x4c1v8b3n6";
/// The data root's folder in the data repository.
const DATA_ROOT: &str = "reading-list";
const DATA_RECORD: &str = "reading-list/records/pages.json";
/// The build of a site with data: the page and the exported rows, into the
/// state folder.
const DATA_BUILD: &str = "for c in pages claude; do rm -rf \"$RECONCILE_STATE/dist/$c\" && mkdir -p \"$RECONCILE_STATE/dist/$c\" && cp site/src/index.html \"$RECONCILE_STATE/export/data/comments.jsonl\" \"$RECONCILE_STATE/dist/$c/\"; done";

fn data_manifest() -> String {
    MANIFEST
        .replacen(
            r#""copies""#,
            &format!(r#""data": {{"id": "{DATA_ID}"}}, "copies""#),
            1,
        )
        .replacen(
            r#""kind": "append""#,
            r#""kind": "append", "publish": true"#,
            1,
        )
}

fn comment(id: &str, text: &str) -> String {
    format!(
        "{{\"book\":\"dune\",\"host\":\"claude\",\"host_id\":\"{id}\",\"id\":\"claude:{id}\",\"text\":\"{text}\"}}\n"
    )
}

impl R {
    fn data_origin(&self) -> &Path {
        &self.data.as_ref().unwrap().0
    }

    fn data_main(&self) -> String {
        self.git(self.data_origin(), &["rev-parse", "refs/heads/main"])
    }

    /// Commit a new published row in the data seed; push it unless `hold`.
    fn add_row(&self, id: &str, text: &str, hold: bool) -> String {
        let seed = &self.data.as_ref().unwrap().1;
        self.git(seed, &["fetch", "--quiet", "origin"]);
        self.git(seed, &["reset", "--quiet", "--hard", "origin/main"]);
        let file = seed.join(DATA_ROOT).join("data/comments.jsonl");
        let mut rows = fs::read_to_string(&file).unwrap();
        rows.push_str(&comment(id, text));
        fs::write(&file, rows).unwrap();
        self.git(seed, &["commit", "--quiet", "-am", "a row"]);
        if !hold {
            self.git(seed, &["push", "--quiet", "origin", "HEAD:refs/heads/main"]);
        }
        self.git(seed, &["rev-parse", "HEAD"])
    }

    /// The data repository's newest commit: its message and the files it
    /// changed.
    fn data_last(&self) -> (String, String) {
        let head = self.data_main();
        let o = self.data_origin();
        (
            self.git(o, &["log", "-1", "--format=%B", &head]),
            self.git(o, &["diff", "--name-only", &format!("{head}^"), &head]),
        )
    }

    fn claim_message(&self, copy: &str) -> String {
        let c = self
            .origin_ref(&format!("refs/sitesync/claims/reading-list/{copy}"))
            .unwrap();
        self.git(&self.origin, &["log", "-1", "--format=%B", &c])
    }
}

#[test]
fn a_site_with_data_publishes_and_records_in_the_data_repository() {
    let r = R::with_data("data-first");
    let a = r.merge("A");
    let rows = r.data_main();
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    assert_eq!(r.origin_main(), a, "a record went to the code repository");
    assert_eq!(
        r.data_last(),
        (RECORD_MSG.to_string(), DATA_RECORD.to_string())
    );
    let record = r.git(
        r.data_origin(),
        &["show", &format!("refs/heads/main:{DATA_RECORD}")],
    );
    assert!(record.contains(&r.live("pages")), "{record}");
    assert!(record.contains(&rows), "{record}");
    assert_eq!(r.states("1"), ["queued", "in_progress", "success"]);
    assert_eq!(r.claim_state("pages").as_deref(), Some("released"));
    assert!(
        r.claim_message("pages").contains(&format!("data: {rows}")),
        "{}",
        r.claim_message("pages")
    );
}

#[test]
fn a_rerun_of_a_site_with_data_does_nothing() {
    let r = R::with_data("data-rerun");
    r.merge("A");
    assert_eq!(code(&r.run()), 0);
    let (main, data, claim, calls) = (
        r.origin_main(),
        r.data_main(),
        r.origin_ref("refs/sitesync/claims/reading-list/pages"),
        r.gh_calls().len(),
    );
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("pages shows"), "{}", out(&o));
    assert_eq!(r.published().len(), 1);
    assert_eq!(r.origin_main(), main);
    assert_eq!(r.data_main(), data);
    assert_eq!(
        r.origin_ref("refs/sitesync/claims/reading-list/pages"),
        claim
    );
    assert_eq!(r.gh_calls().len(), calls, "{:?}", r.gh_calls());
}

#[test]
fn a_fresh_state_folder_reads_the_record_from_the_data_repository() {
    let r = R::with_data("data-fresh-state");
    r.merge("A");
    assert_eq!(code(&r.run()), 0);
    let (data, calls) = (r.data_main(), r.gh_calls().len());
    for e in fs::read_dir(&r.a.state).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            fs::remove_dir_all(&p).unwrap();
        } else {
            fs::remove_file(&p).unwrap();
        }
    }
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("pages shows"), "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
    assert_eq!(r.data_main(), data);
    assert_eq!(r.gh_calls().len(), calls, "{:?}", r.gh_calls());
}

#[test]
fn a_code_merge_of_a_site_with_data_publishes() {
    let r = R::with_data("data-code-merge");
    r.merge("A");
    assert_eq!(code(&r.run()), 0);
    let first = r.data_main();
    let b = r.merge("B");
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 2, "{:?}", r.published());
    assert_eq!(r.origin_main(), b);
    assert_ne!(r.data_main(), first);
    assert_eq!(
        r.data_last(),
        (RECORD_MSG.to_string(), DATA_RECORD.to_string())
    );
    let shas: Vec<String> = r.deployments().into_iter().map(|d| d.0).collect();
    assert_eq!(shas.len(), 2, "{shas:?}");
    assert!(shas.contains(&b), "{shas:?}");
}

#[test]
fn a_row_merged_into_the_data_repository_publishes_with_no_code_merge() {
    let r = R::with_data("data-only");
    let a = r.merge("A");
    assert_eq!(code(&r.run()), 0);
    let before = r.live("pages");
    let row = r.add_row("c2", "second", false);
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 2, "{:?}", r.published());
    assert_ne!(r.live("pages"), before);
    assert_eq!(r.origin_main(), a);
    assert_eq!(
        r.data_last(),
        (RECORD_MSG.to_string(), DATA_RECORD.to_string())
    );
    assert_eq!(
        r.git(r.data_origin(), &["rev-parse", "refs/heads/main^"]),
        row
    );
    // The publish adds to the code commit's deployment.
    assert_eq!(r.deployments().len(), 1, "{:?}", r.deployments());
    assert_eq!(
        r.states("1"),
        [
            "queued",
            "in_progress",
            "success",
            "queued",
            "in_progress",
            "success"
        ]
    );
}

#[test]
fn a_claim_for_older_rows_does_not_hold_off_new_rows() {
    // An unreleased claim names the same code commit and the rows before c2.
    let r = R::with_data("data-claim-older-rows");
    let a = r.merge("A");
    let old_rows = r.data_main();
    r.add_row("c2", "second", false);
    let tree = r.git(&r.seed, &["hash-object", "-t", "tree", "/dev/null"]);
    let claim = r.git(
        &r.seed,
        &[
            "commit-tree",
            &tree,
            "-m",
            &format!(
                "sitesync claim\n\nsite: reading-list\ncopy: pages\ncommit: {a}\ndata: {old_rows}\nstate: claimed\nnonce: 00"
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
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 1, "{:?}", r.published());
}

#[test]
fn a_claim_for_the_same_rows_holds_off_a_run_of_a_site_with_data() {
    let r = R::with_data("data-claim-same-rows");
    let a = r.merge("A");
    let rows = r.data_main();
    let tree = r.git(&r.seed, &["hash-object", "-t", "tree", "/dev/null"]);
    let claim = r.git(
        &r.seed,
        &[
            "commit-tree",
            &tree,
            "-m",
            &format!(
                "sitesync claim\n\nsite: reading-list\ncopy: pages\ncommit: {a}\ndata: {rows}\nstate: claimed\nnonce: 00"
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
    assert_eq!(r.data_main(), rows);
}

#[test]
fn two_runs_of_a_site_with_data_started_together_publish_once() {
    let r = R::with_data("data-together");
    let a = r.merge("A");
    let b = r.machine("b");
    let path = format!(
        "{}:{}",
        r.root.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let other = format!(
        "env XDG_STATE_HOME='{}' RECONCILE_SITE='{}' RECONCILE_STATE='{}' RECONCILE_DATA='{}' SITESYNC=\"$real\" PATH='{path}' bash '{}' >&2",
        r.a.xdg.display(),
        r.a.work.join("site").display(),
        r.a.state.display(),
        r.a.data.join(DATA_ROOT).display(),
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
    assert_eq!(r.data_last().0, RECORD_MSG);
}

#[test]
fn an_agent_copy_of_a_site_with_data_stays_queued_and_pushes_nothing() {
    let r = R::with_data("data-agent");
    r.rules(&[(r#"{"op":"status","copy":"claude"}"#, NEEDS_READ)]);
    let a = r.merge("A");
    let rows = r.data_main();
    let o = r.command(&r.a, "claude").output().unwrap();
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains(r#""order":"#),
        "{}",
        out(&o)
    );
    let statuses = r.statuses("1");
    assert_eq!(statuses.len(), 1, "{statuses:?}");
    assert_eq!(statuses[0].0, "queued");
    assert!(statuses[0].1.contains("needs an agent session"));
    assert_eq!(r.origin_main(), a);
    assert_eq!(r.data_main(), rows);
    assert_eq!(
        r.origin_ref("refs/sitesync/claims/reading-list/claude"),
        None
    );
    assert!(r.published().is_empty());
}

#[test]
fn a_refused_push_to_the_data_repository_stops_the_run() {
    let r = R::with_data("data-refused");
    let a = r.merge("A");
    // A row is merged into the data repository while apply runs.
    let row = r.add_row("c2", "second", true);
    let seed = r.data.as_ref().unwrap().1.clone();
    let wrapper = r.wrapper(
        "sitesync-row-lands-during-apply",
        &format!(
            "\"$real\" \"$@\"; status=$?\nif [ \"$1\" = apply ]; then git -C '{}' push --quiet origin HEAD:refs/heads/main; fi\nexit $status\n",
            seed.display()
        ),
    );
    let o = r.run_with(&r.a, &wrapper);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("the push of the record was refused"),
        "{}",
        out(&o)
    );
    assert_eq!(r.published().len(), 1);
    assert_eq!(r.data_main(), row, "the record push used force");
    assert_eq!(r.origin_main(), a);
    assert_eq!(r.states("1"), ["queued", "in_progress", "error"]);
    assert_eq!(r.claim_state("pages").as_deref(), Some("released"));
    // The next run publishes the newer rows and records them.
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.published().len(), 2, "{:?}", r.published());
    assert_eq!(
        r.data_last(),
        (RECORD_MSG.to_string(), DATA_RECORD.to_string())
    );
    assert_eq!(
        r.git(r.data_origin(), &["rev-parse", "refs/heads/main^"]),
        row
    );
}

#[test]
fn a_data_clone_with_uncommitted_changes_changes_nothing() {
    let r = R::with_data("data-dirty");
    r.merge("A");
    fs::write(
        r.a.data.join(DATA_ROOT).join("data/comments.jsonl"),
        comment("c9", "unmerged"),
    )
    .unwrap();
    let o = r.run();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted changes"), "{}", out(&o));
    assert!(r.published().is_empty());
    assert!(r.gh_calls().is_empty());
}

// ---------- the synthetic check ----------
//
// The documented wrapper, run with `RECONCILE_DEPLOYMENTS=none` against the
// fake host, a code repository and a separate data repository whose rows
// are partly private. Each case first passes, then shows that a deliberate
// breakage of the build or of the script turns it red.

/// A word that appears only in the private collection's rows, so any build
/// file that holds it read rows the manifest does not publish.
const PRIVATE_MARK: &str = "unpublished-note-q8z3";
/// A build that reads only the approved export and stamps each copy.
const SYNTH_BUILD: &str = "for c in pages claude; do d=\"$RECONCILE_STATE/dist/$c\"; rm -rf \"$d\" && mkdir -p \"$d\" && cp site/src/index.html \"$RECONCILE_STATE\"/export/data/*.jsonl \"$d/\" && \"$SITESYNC\" stamp site --out \"$d\" || exit 1; done";
/// The same build, broken: it also reads the private rows straight from the
/// data clone.
const LEAKY_BUILD: &str = "for c in pages claude; do d=\"$RECONCILE_STATE/dist/$c\"; rm -rf \"$d\" && mkdir -p \"$d\" && cp site/src/index.html \"$RECONCILE_STATE\"/export/data/*.jsonl \"$RECONCILE_DATA/data/notes.jsonl\" \"$d/\" && \"$SITESYNC\" stamp site --out \"$d\" || exit 1; done";

fn note(id: &str, text: &str) -> String {
    format!(
        "{{\"book\":\"dune\",\"host\":\"claude\",\"host_id\":\"{id}\",\"id\":\"claude:{id}\",\"text\":\"{text}\"}}\n"
    )
}

/// The run's last line: the copies deployed, queued and already current.
struct Summary {
    deployed: Vec<String>,
    queued: Vec<String>,
    current: Vec<String>,
}

fn summary(o: &Output) -> Option<Summary> {
    let stdout = String::from_utf8_lossy(&o.stdout);
    let line = stdout
        .lines()
        .last()?
        .strip_prefix("reconcile: deployed: ")?;
    let (deployed, rest) = line.split_once("; queued: ")?;
    let (queued, current) = rest.split_once("; current: ")?;
    let list = |s: &str| -> Vec<String> {
        if s == "none" {
            Vec::new()
        } else {
            s.split(' ').map(str::to_string).collect()
        }
    };
    Some(Summary {
        deployed: list(deployed),
        queued: list(queued),
        current: list(current),
    })
}

impl R {
    /// A site with data whose manifest adds a private collection, `notes`,
    /// next to the published `comments`, and a data repository that holds
    /// a note.
    fn synthetic(name: &str) -> R {
        let r = R::with_data(name);
        let manifest = data_manifest().replacen(
            r#""collections": {"#,
            r#""collections": {
    "notes": {
      "kind": "append", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "pages": {"none": true, "reason": "Notes stay private."}}
    },"#,
            1,
        );
        fs::write(r.seed.join("site/sitesync.json"), manifest).unwrap();
        r.git(
            &r.seed,
            &["commit", "--quiet", "-am", "feat: private notes"],
        );
        r.git(
            &r.seed,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        );
        let seed = &r.data.as_ref().unwrap().1;
        fs::write(
            seed.join(DATA_ROOT).join("data/notes.jsonl"),
            note("n1", PRIVATE_MARK),
        )
        .unwrap();
        r.git(seed, &["add", "-A"]);
        r.git(seed, &["commit", "--quiet", "-m", "a note"]);
        r.git(seed, &["push", "--quiet", "origin", "HEAD:refs/heads/main"]);
        r.rules(&[(r#"{"op":"status","copy":"claude"}"#, NEEDS_READ)]);
        r
    }

    /// The synthetic run: both copies, the stamped build, no GitHub.
    fn run_synthetic(&self, build: &str, sh: &Path) -> Output {
        self.command_with(&self.a, "pages claude", sh)
            .env("RECONCILE_DEPLOYMENTS", "none")
            .env_remove("RECONCILE_REPOSITORY")
            .env("RECONCILE_BUILD", build)
            .output()
            .unwrap()
    }

    fn built(&self, copy: &str) -> PathBuf {
        self.a.state.join("dist").join(copy)
    }

    /// The stamp's source commit and version in a copy's build.
    fn stamp_of(&self, copy: &str) -> (String, String) {
        let s = fs::read_to_string(self.built(copy).join("sitesync-build.json")).unwrap();
        let v = sitesync_sdk::json::parse(&s, sitesync_sdk::json::LIMITS).unwrap();
        let sitesync_sdk::json::Value::Obj(o) = v else {
            panic!("{s}")
        };
        let field = |k: &str| match o.get(k) {
            Some(sitesync_sdk::json::Value::Str(t)) => t.clone(),
            other => panic!("{k}: {other:?} in {s}"),
        };
        (field("source_commit"), field("version"))
    }

    /// Whether the data repository's default branch holds a copy's record.
    fn data_record(&self, copy: &str) -> Option<String> {
        let o = Command::new("git")
            .current_dir(self.data_origin())
            .args([
                "show",
                &format!("refs/heads/main:{DATA_ROOT}/records/{copy}.json"),
            ])
            .output()
            .unwrap();
        o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).to_string())
    }

    /// Every way a synthetic run broke the rules, one line each: a build
    /// that read rows the export left out, a published digest that is not
    /// the build's, and a copy reported in a state its host and records do
    /// not show.
    fn synthetic_problems(&self, o: &Output) -> Vec<String> {
        let mut problems = Vec::new();
        let export = self.a.state.join("export");
        if export.join("data/notes.jsonl").exists() {
            problems.push("the export holds the private notes".to_string());
        }
        for copy in ["pages", "claude"] {
            for e in fs::read_dir(self.built(copy)).into_iter().flatten() {
                let p = e.unwrap().path();
                if fs::read_to_string(&p)
                    .unwrap_or_default()
                    .contains(PRIVATE_MARK)
                {
                    problems.push(format!("{}: the build read a private row", p.display()));
                }
            }
        }
        let Some(s) = summary(o) else {
            problems.push(format!("no summary line:\n{}", out(o)));
            return problems;
        };
        for copy in &s.deployed {
            let built = sitesync_sdk::digest::digest_folder(&self.built(copy))
                .unwrap()
                .digest;
            if self.live(copy) != built {
                problems.push(format!(
                    "{copy}: reported deployed, but the host shows another build"
                ));
            }
            match self.data_record(copy) {
                Some(rec) if rec.contains(&built) => {}
                _ => problems.push(format!(
                    "{copy}: reported deployed, but the data repository holds no record of this build"
                )),
            }
        }
        for copy in &s.queued {
            if !self.live(copy).is_empty() {
                problems.push(format!(
                    "{copy}: reported queued, but the host took a publish"
                ));
            }
            if self.data_record(copy).is_some() {
                problems.push(format!("{copy}: reported queued, but a record was pushed"));
            }
        }
        let mut named: Vec<&String> = s
            .deployed
            .iter()
            .chain(&s.queued)
            .chain(&s.current)
            .collect();
        named.sort();
        if named != ["claude", "pages"] {
            problems.push(format!("the summary names {named:?}, not each copy once"));
        }
        let queued = !s.queued.is_empty();
        if (code(o) == 4) != queued {
            problems.push(format!(
                "exit status {} with queued copies {:?}",
                code(o),
                s.queued
            ));
        }
        problems
    }
}

#[test]
fn synthetic_a_build_reads_only_the_approved_export() {
    let r = R::synthetic("synthetic-export");
    let o = r.run_synthetic(SYNTH_BUILD, &script());
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(
        r.synthetic_problems(&o).is_empty(),
        "{:#?}",
        r.synthetic_problems(&o)
    );
    assert!(
        fs::read_to_string(r.built("pages").join("comments.jsonl"))
            .unwrap()
            .contains("first")
    );
    assert!(r.gh_calls().is_empty(), "{:?}", r.gh_calls());
}

#[test]
fn synthetic_a_build_that_reads_a_private_file_fails_the_check() {
    let r = R::synthetic("synthetic-leak");
    let o = r.run_synthetic(LEAKY_BUILD, &script());
    let problems = r.synthetic_problems(&o);
    assert!(
        problems.iter().any(|p| p.contains("read a private row")),
        "{problems:#?}\n{}",
        out(&o)
    );
}

#[test]
fn synthetic_a_row_merged_alone_publishes_with_the_same_stamp() {
    let r = R::synthetic("synthetic-data-only");
    let o = r.run_synthetic(SYNTH_BUILD, &script());
    assert_eq!(code(&o), 4, "{}", out(&o));
    let (stamp, main, first) = (r.stamp_of("pages"), r.origin_main(), r.live("pages"));
    assert_eq!(stamp.0, main, "the stamp names another commit");
    r.add_row("c2", "second", false);
    let o = r.run_synthetic(SYNTH_BUILD, &script());
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(
        r.synthetic_problems(&o).is_empty(),
        "{:#?}",
        r.synthetic_problems(&o)
    );
    let s = summary(&o).unwrap();
    assert_eq!(s.deployed, ["pages"]);
    assert_eq!(r.published().len(), 2, "{:?}", r.published());
    assert_ne!(r.live("pages"), first);
    assert_eq!(r.stamp_of("pages"), stamp);
    assert_eq!(
        r.origin_main(),
        main,
        "a commit went to the code repository"
    );
    assert!(
        fs::read_to_string(r.built("pages").join("comments.jsonl"))
            .unwrap()
            .contains("second")
    );
}

#[test]
fn synthetic_a_queued_agent_copy_is_reported_apart_from_a_deploy() {
    let r = R::synthetic("synthetic-queued");
    let o = r.run_synthetic(SYNTH_BUILD, &script());
    assert_eq!(code(&o), 4, "{}", out(&o));
    let s = summary(&o).unwrap();
    assert_eq!(
        (s.deployed, s.queued, s.current),
        (
            vec!["pages".to_string()],
            vec!["claude".to_string()],
            vec![]
        )
    );
    assert!(String::from_utf8_lossy(&o.stdout).contains(r#""order":"#));
    assert!(r.data_record("pages").is_some());
    assert_eq!(r.data_record("claude"), None);
    let o = r.run_synthetic(SYNTH_BUILD, &script());
    let s = summary(&o).unwrap();
    assert_eq!(
        (s.deployed, s.queued, s.current),
        (
            vec![],
            vec!["claude".to_string()],
            vec!["pages".to_string()]
        )
    );
    assert!(
        r.synthetic_problems(&o).is_empty(),
        "{:#?}",
        r.synthetic_problems(&o)
    );
}

#[test]
fn synthetic_a_script_that_reports_a_queued_copy_as_deployed_fails_the_check() {
    let r = R::synthetic("synthetic-misreport");
    let sh = read_script();
    let line = "      queued=\"${queued:+$queued }$copy\"\n      waiting=true";
    assert!(sh.contains(line));
    let broken = r.root.join("reconcile-broken.sh");
    fs::write(
        &broken,
        sh.replacen(
            line,
            "      deployed=\"${deployed:+$deployed }$copy\"\n      waiting=true",
            1,
        ),
    )
    .unwrap();
    let o = r.run_synthetic(SYNTH_BUILD, &broken);
    let problems = r.synthetic_problems(&o);
    assert!(
        problems
            .iter()
            .any(|p| p.starts_with("claude: reported deployed")),
        "{problems:#?}\n{}",
        out(&o)
    );
}

// ---------- the address a status sends ----------

#[test]
fn a_site_with_data_sends_github_no_address() {
    let r = R::with_data("data-no-address");
    r.merge("A");
    let o = r.run();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.states("1"), ["queued", "in_progress", "success"]);
    for call in r.gh_calls() {
        assert!(!call.contains("environment_url"), "{call}");
        assert!(!call.contains("example.test"), "{call}");
    }
}

#[test]
fn a_site_with_data_refuses_to_send_its_address() {
    let r = R::with_data("data-address-refused");
    r.merge("A");
    let o = r
        .command(&r.a, "pages")
        .env("RECONCILE_ADDRESSES", "record")
        .output()
        .unwrap();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("private data repository"), "{}", out(&o));
    assert!(r.published().is_empty());
    assert!(r.gh_calls().is_empty());
}

#[test]
fn a_private_copy_can_report_statuses_only() {
    let r = R::new("status-only");
    r.merge("A");
    let o = r
        .command(&r.a, "pages")
        .env("RECONCILE_ADDRESSES", "none")
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(r.states("1"), ["queued", "in_progress", "success"]);
    for call in r.gh_calls() {
        assert!(!call.contains("environment_url"), "{call}");
    }
}
