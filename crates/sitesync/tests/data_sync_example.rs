//! `docs/examples/data-sync.yml` and `docs/examples/data-sync.sh`, the
//! example schedule for a data repository. The checks here run in
//! `mise run ci`: the workflow names every action by a commit, asks for no
//! permission beyond contents and pull requests, runs one sync at a time on
//! a fixed branch, pushes without force, uploads no artifact, and keeps its
//! state folder outside every checkout. The script then runs against a
//! bare repository, the scripted fake adapter and a fake `gh`, with
//! made-up rows only.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples")
        .join(name)
}

fn read_example(name: &str) -> String {
    fs::read_to_string(example(name)).unwrap()
}

// ---------- the checks ----------

/// The text of a line before a ` #` comment, trimmed.
fn value_of(s: &str) -> &str {
    let s = match s.find(" #") {
        Some(i) => &s[..i],
        None => s,
    };
    s.trim().trim_matches('"')
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

fn is_commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The lines indented under line `i`, with their numbers, comments and
/// blank lines left out.
fn children(lines: &[&str], i: usize) -> Vec<(usize, String)> {
    let base = indent(lines[i]);
    lines[i + 1..]
        .iter()
        .enumerate()
        .take_while(|(_, l)| l.trim().is_empty() || indent(l) > base)
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|(j, l)| (i + j + 2, l.trim().to_string()))
        .collect()
}

/// Whether `l` sets `name`, as a YAML key or a shell assignment, and to what.
fn setting<'a>(l: &'a str, name: &str) -> Option<&'a str> {
    let t = l.trim_start().trim_start_matches("- ");
    let rest = t.strip_prefix(name)?;
    let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('='))?;
    Some(value_of(rest.trim_end_matches('\\')))
}

const CREDENTIAL_WORDS: [&str; 5] = ["TOKEN", "KEY", "SECRET", "PASSWORD", "CREDENTIAL"];

/// Every way the example workflow and its script break the rules, one line
/// each, naming the file's line.
fn check_example(yml: &str, sh: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let lines: Vec<&str> = yml.lines().collect();
    let (mut top_permissions, mut concurrency, mut schedule) = (false, false, false);
    let (mut branch, mut state) = (0, 0);
    for (i, l) in lines.iter().enumerate() {
        let n = i + 1;
        let t = l.trim_start().trim_start_matches("- ");
        if t.starts_with('#') {
            continue;
        }
        if let Some(v) = t.strip_prefix("uses:") {
            let v = value_of(v);
            match v.rsplit_once('@') {
                Some((name, rev)) if is_commit(rev) && !name.starts_with('.') => {}
                _ => problems.push(format!(
                    "data-sync.yml line {n}: {v} is not named by a commit"
                )),
            }
            if v.contains("upload") || v.starts_with("actions/cache") {
                problems.push(format!(
                    "data-sync.yml line {n}: {v} uploads files out of the run"
                ));
            }
        }
        if t.starts_with("repository:") {
            let step = lines[..i]
                .iter()
                .rposition(|x| x.trim_start().starts_with("- "))
                .unwrap_or(0);
            let end = lines[i..]
                .iter()
                .position(|x| x.trim_start().starts_with("- "))
                .map_or(lines.len(), |j| i + j);
            if !lines[step..end]
                .iter()
                .any(|x| x.trim_start().starts_with("ref:"))
            {
                problems.push(format!(
                    "data-sync.yml line {n}: a checkout of another repository names no commit with ref"
                ));
            }
        }
        if let Some(v) = t.strip_prefix("permissions:") {
            if indent(l) == 0 {
                top_permissions = true;
            }
            let v = value_of(v);
            if !v.is_empty() && v != "{}" {
                problems.push(format!(
                    "data-sync.yml line {n}: permissions: {v} is not allowed"
                ));
            }
            for (m, c) in children(&lines, i) {
                let (k, v) = c.split_once(':').unwrap_or((&c, ""));
                let ok = matches!(k.trim(), "contents" | "pull-requests")
                    && matches!(value_of(v), "read" | "write");
                if !ok {
                    problems.push(format!(
                        "data-sync.yml line {m}: the permission {} is not allowed; the job writes only contents and pull requests",
                        c
                    ));
                }
            }
        }
        if indent(l) == 0 && t.starts_with("concurrency:") {
            let c = children(&lines, i);
            concurrency = c.iter().any(|(_, x)| x.starts_with("group:"))
                && c.iter().any(|(_, x)| x == "cancel-in-progress: false");
        }
        if t.starts_with("schedule:")
            && children(&lines, i).iter().any(|(_, x)| x.contains("cron:"))
        {
            schedule = true;
        }
        if let Some(v) = setting(l, "SYNC_BRANCH") {
            branch += 1;
            if v.is_empty() || v.contains('$') || v.contains("{{") {
                problems.push(format!(
                    "data-sync.yml line {n}: SYNC_BRANCH must be a fixed name, not {v}"
                ));
            }
        }
        if let Some(v) = setting(l, "SYNC_STATE") {
            state += 1;
            let outside = ["$RUNNER_TEMP/", "${RUNNER_TEMP}/", "${{ runner.temp }}/"]
                .iter()
                .any(|p| v.starts_with(p));
            if !outside {
                problems.push(format!(
                    "data-sync.yml line {n}: the state folder {v} is not under the runner's temporary folder"
                ));
            }
        }
        if let Some((k, v)) = t.split_once(':') {
            let k = k.trim();
            let named = k == "token"
                || k.chars()
                    .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
                    && CREDENTIAL_WORDS.iter().any(|w| k.contains(w));
            let v = value_of(v);
            if k.ends_with("_REV") && !is_commit(v) {
                problems.push(format!(
                    "data-sync.yml line {n}: {k} must be a commit, not {v}"
                ));
            }
            let from_secrets =
                (v.starts_with("${{ secrets.") || v == "${{ github.token }}") && v.ends_with("}}");
            if named && !from_secrets {
                problems.push(format!(
                    "data-sync.yml line {n}: {k} must come from the repository's secrets"
                ));
            }
        }
    }
    if !top_permissions {
        problems.push("data-sync.yml: no top-level permissions".into());
    }
    if !concurrency {
        problems.push(
            "data-sync.yml: no top-level concurrency group with cancel-in-progress: false".into(),
        );
    }
    if !schedule {
        problems.push("data-sync.yml: no schedule".into());
    }
    if branch == 0 {
        problems.push("data-sync.yml: SYNC_BRANCH is not set".into());
    }
    if state == 0 {
        problems.push("data-sync.yml: SYNC_STATE is not set".into());
    }
    let mut pushes = 0;
    for (file, text) in [("data-sync.yml", yml), ("data-sync.sh", sh)] {
        for (i, l) in text.lines().enumerate() {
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
                    problems.push(format!("{file} line {}: a push with force: {t}", i + 1));
                }
            }
            if t.contains("$(date") || t.contains("`date") || t.contains("github.run_") {
                problems.push(format!(
                    "{file} line {}: a time or run number would make two runs differ",
                    i + 1
                ));
            }
        }
    }
    if pushes == 0 {
        problems.push("data-sync.sh: no git push".into());
    }
    problems
}

fn problems_with(yml: &str) -> Vec<String> {
    check_example(yml, &read_example("data-sync.sh"))
}

#[test]
fn the_example_workflow_passes_its_checks() {
    let problems = problems_with(&read_example("data-sync.yml"));
    assert!(problems.is_empty(), "{problems:#?}");
}

fn changed(from: &str, to: &str) -> String {
    let yml = read_example("data-sync.yml");
    assert!(yml.contains(from), "{from}");
    yml.replacen(from, to, 1)
}

#[test]
fn action_named_by_a_tag_fails_ci() {
    let yml = changed(
        "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1",
        "actions/checkout@v4",
    );
    let line = yml
        .lines()
        .position(|l| l.contains("@v4"))
        .map(|i| i + 1)
        .unwrap();
    let problems = problems_with(&yml);
    assert_eq!(
        problems,
        vec![format!(
            "data-sync.yml line {line}: actions/checkout@v4 is not named by a commit"
        )]
    );
}

#[test]
fn added_permission_fails_ci() {
    let yml = changed(
        "      pull-requests: write\n",
        "      pull-requests: write\n      actions: write\n",
    );
    let problems = problems_with(&yml);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("actions: write"), "{problems:#?}");
    let yml = changed("permissions: {}", "permissions: write-all");
    assert_eq!(problems_with(&yml).len(), 1);
    let yml = changed("permissions: {}\n", "");
    assert_eq!(
        problems_with(&yml),
        vec!["data-sync.yml: no top-level permissions".to_string()]
    );
}

#[test]
fn artifact_upload_fails_ci() {
    let yml = changed(
        "      - name: Pull, commit and push\n",
        "      - uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02 # v4.6.2\n        with:\n          path: ${{ runner.temp }}/sitesync-state\n      - name: Pull, commit and push\n",
    );
    let problems = problems_with(&yml);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("uploads files out of the run"));
}

#[test]
fn force_push_fails_ci() {
    let sh = read_example("data-sync.sh");
    let line = "git push --quiet \"$remote\" \"HEAD:refs/heads/$branch\"";
    assert!(sh.contains(line));
    for forced in [
        "git push --force --quiet \"$remote\" \"HEAD:refs/heads/$branch\"",
        "git push --quiet \"$remote\" \"+HEAD:refs/heads/$branch\"",
        "git push --force-with-lease \"$remote\" \"HEAD:refs/heads/$branch\"",
    ] {
        let problems = check_example(
            &read_example("data-sync.yml"),
            &sh.replacen(line, forced, 1),
        );
        assert_eq!(problems.len(), 1, "{forced}: {problems:#?}");
    }
}

#[test]
fn a_branch_named_for_the_run_fails_ci() {
    let yml = changed(
        "SYNC_BRANCH: sitesync/data-sync",
        "SYNC_BRANCH: sitesync/data-sync-${{ github.run_id }}",
    );
    assert_eq!(problems_with(&yml).len(), 2, "{:#?}", problems_with(&yml));
}

#[test]
fn a_state_folder_in_the_checkout_fails_ci() {
    let yml = changed(
        "SYNC_STATE=\"$RUNNER_TEMP/sitesync-state\"",
        "SYNC_STATE=\"$GITHUB_WORKSPACE/data/.sitesync\"",
    );
    let problems = problems_with(&yml);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("not under the runner's temporary folder"));
}

#[test]
fn overlapping_runs_fail_ci() {
    let yml = changed("cancel-in-progress: false", "cancel-in-progress: true");
    assert_eq!(problems_with(&yml).len(), 1);
    let yml = changed(
        "concurrency:\n  group: data-sync\n  cancel-in-progress: false\n",
        "",
    );
    assert_eq!(
        problems_with(&yml),
        vec![
            "data-sync.yml: no top-level concurrency group with cancel-in-progress: false"
                .to_string()
        ]
    );
}

#[test]
fn a_checkout_that_follows_a_branch_fails_ci() {
    let yml = changed("          ref: ${{ env.APP_REV }}\n", "");
    let problems = problems_with(&yml);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("names no commit"), "{problems:#?}");
    let yml = changed(
        "APP_REV: \"1111111111111111111111111111111111111111\"",
        "APP_REV: main",
    );
    assert_eq!(problems_with(&yml).len(), 1, "{:#?}", problems_with(&yml));
}

#[test]
fn a_credential_written_into_the_workflow_fails_ci() {
    let yml = changed(
        "GH_TOKEN: ${{ github.token }}",
        "GH_TOKEN: made-up-token-value",
    );
    let problems = problems_with(&yml);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    let yml = changed(
        "token: ${{ secrets.SITESYNC_APP_READ_TOKEN }}",
        "token: made-up-token-value",
    );
    let problems = problems_with(&yml);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("must come from the repository's secrets"));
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
const BRANCH: &str = "sitesync/data-sync";

fn private(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

/// A JSON string literal.
fn quote(s: &str) -> String {
    sitesync_sdk::json::to_string(&sitesync_sdk::json::Value::Str(s.to_string()))
}

fn comment(id: &str, text: &str) -> String {
    format!(r#"{{"row":{{"id":"{id}","fields":{{"book":"dune","text":"{text}"}}}}}}"#)
}

/// A bare repository standing in for GitHub, a checkout of it, the
/// adapters file and a fake `gh` outside both.
struct S {
    root: PathBuf,
    origin: PathBuf,
    work: PathBuf,
    cfg: PathBuf,
    state: PathBuf,
    /// The site folder, and for a site with `data`, the data root.
    site: PathBuf,
    data: Option<PathBuf>,
}

/// The made-up id a site with `data` and its data root share.
const DATA_ID: &str = "k7q2m9x4c1v8b3n6";

impl S {
    /// The run's output with this test's own folder taken out of every
    /// path it prints, so a row id is not found in the cargo target folder.
    fn output_without_paths(&self, o: &Output) -> String {
        out(o).replace(self.root.to_str().unwrap(), "<root>")
    }

    /// A site whose rows live beside it, in the checkout the script pushes.
    fn new(name: &str) -> S {
        S::build(name, false)
    }

    /// A site in an app checkout of its own, whose rows live in a data
    /// repository: the checkout the script pushes holds the data root.
    fn with_data(name: &str) -> S {
        S::build(name, true)
    }

    fn build(name: &str, with_data: bool) -> S {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("data-sync-script")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let work = root.join("work");
        let (site, data) = if with_data {
            (root.join("app/site"), Some(work.join("reading-list")))
        } else {
            (work.join("site"), None)
        };
        let s = S {
            origin: root.join("origin.git"),
            work,
            cfg: root.join("cfg"),
            state: root.join("state"),
            site,
            data,
            root,
        };
        for d in [&s.cfg, &s.state] {
            fs::create_dir_all(d).unwrap();
        }
        private(&s.cfg, 0o755);
        private(&s.state, 0o700);
        fs::write(
            s.root.join("gitconfig"),
            "[user]\n\tname = sitesync-test\n\temail = test@example.invalid\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        s.git(
            &s.root,
            &["init", "--quiet", "--bare", s.origin.to_str().unwrap()],
        );
        s.git(
            &s.root,
            &[
                "clone",
                "--quiet",
                s.origin.to_str().unwrap(),
                s.work.to_str().unwrap(),
            ],
        );
        if let Some(data) = &s.data {
            let manifest = MANIFEST.replacen(
                r#""copies""#,
                &format!(r#""data": {{"id": "{DATA_ID}"}}, "copies""#),
                1,
            );
            fs::create_dir_all(&s.site).unwrap();
            fs::write(s.site.join("sitesync.json"), manifest).unwrap();
            let app = s.root.join("app");
            s.git(&app, &["init", "--quiet"]);
            s.git(&app, &["add", "-A"]);
            s.git(&app, &["commit", "--quiet", "-m", "start"]);
            fs::create_dir_all(data.join("data")).unwrap();
            fs::write(
                data.join("sitesync-data.json"),
                format!(r#"{{"v":1,"id":"{DATA_ID}","schema":1}}"#),
            )
            .unwrap();
            fs::write(data.join("data/.keep"), "").unwrap();
        } else {
            fs::create_dir_all(s.site.join("data")).unwrap();
            fs::write(s.site.join("sitesync.json"), MANIFEST).unwrap();
            fs::write(s.site.join("data/.keep"), "").unwrap();
        }
        s.git(&s.work, &["add", "-A"]);
        s.git(&s.work, &["commit", "--quiet", "-m", "start"]);
        s.git(
            &s.work,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        );
        let fake = fs::canonicalize(env!("CARGO_BIN_EXE_sitesync-fake-adapter")).unwrap();
        let entry = format!(
            r#"{{"program": "{}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{1}/script.json", "SITESYNC_FAKE_LOG": "{1}/log.jsonl", "SITESYNC_FAKE_STATE": "{1}/fake-state"}}, "tools": {{"read": ["get_artifact"], "write": ["publish_files"]}}}}"#,
            fake.display(),
            s.cfg.display()
        );
        let a = s.cfg.join("adapters.json");
        fs::write(
            &a,
            format!(r#"{{"v": 1, "adapters": {{"claude": {entry}, "pages": {entry}}}}}"#),
        )
        .unwrap();
        private(&a, 0o644);
        let bin = s.root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let gh = bin.join("gh");
        fs::write(
            &gh,
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$GH_LOG\"\ncase \"$1 $2\" in \"pr list\") cat \"$GH_OPEN\" ;; esac\n",
        )
        .unwrap();
        private(&gh, 0o755);
        s.open_prs(0);
        s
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

    /// The host's rows: one rule per collection.
    fn host(&self, comments: &[String], comments_end: &str, ratings_end: &str) {
        let mut c: Vec<String> = comments.to_vec();
        c.push(comments_end.to_string());
        let lines = |v: &[String]| v.iter().map(|l| quote(l)).collect::<Vec<_>>().join(",");
        let script = format!(
            r#"{{"rules":[{{"when":{{"op":"pull","collection":"comments","cursor":null}},"lines":[{}]}},{{"when":{{"op":"pull","collection":"ratings","cursor":null}},"lines":[{}]}},{{"when":{{"op":"describe"}},"lines":[{}]}}]}}"#,
            lines(&c),
            lines(&[ratings_end.to_string()]),
            quote(DESCRIBE)
        );
        fs::write(self.cfg.join("script.json"), script).unwrap();
    }

    fn open_prs(&self, n: usize) {
        fs::write(self.root.join("gh-open"), format!("{n}\n")).unwrap();
    }

    fn gh_calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("gh.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn sync(&self) -> Output {
        self.sync_with(Path::new(env!("CARGO_BIN_EXE_sitesync")))
    }

    /// Run the script with `sitesync` as the sitesync program.
    fn sync_with(&self, sitesync: &Path) -> Output {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new("bash")
            .arg(example("data-sync.sh"))
            .current_dir(&self.root)
            .env("PATH", path)
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("XDG_STATE_HOME", self.root.join("xdg-state"))
            .env("GH_LOG", self.root.join("gh.log"))
            .env("GH_OPEN", self.root.join("gh-open"))
            .env("SITESYNC", sitesync)
            .env("SYNC_SITE", &self.site)
            .env("SYNC_COPY", "claude")
            .env("SYNC_STATE", &self.state)
            .env("SYNC_ADAPTERS", self.cfg.join("adapters.json"))
            .env("SYNC_DATA", self.data.as_deref().unwrap_or(Path::new("")))
            .output()
            .unwrap()
    }

    /// The commit the origin's branch points at, if it has the branch.
    fn remote_branch(&self) -> Option<String> {
        let o = Command::new("git")
            .current_dir(&self.origin)
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{BRANCH}"),
            ])
            .output()
            .unwrap();
        o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }

    fn remote_file(&self, rev: &str, path: &str) -> String {
        self.git(&self.origin, &["show", &format!("{rev}:{path}")])
    }

    /// Merge the sync branch into main on the origin and delete it, as a
    /// person merging the pull request does.
    fn merge_pull_request(&self) {
        let head = self.remote_branch().unwrap();
        self.git(&self.origin, &["update-ref", "refs/heads/main", &head]);
        self.git(
            &self.origin,
            &["update-ref", "-d", &format!("refs/heads/{BRANCH}")],
        );
    }
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// Whether `word` stands in `text` as a whole word, so that a row id such
/// as `c1` is not found inside a commit hash, the made-up data id or a
/// longer name.
fn names_word(text: &str, word: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    text.match_indices(word).any(|(i, _)| {
        !text[..i].chars().next_back().is_some_and(part)
            && !text[i + word.len()..].chars().next().is_some_and(part)
    })
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn new_rows_are_pushed_to_the_fixed_branch_with_one_pull_request() {
    let s = S::new("new-rows");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    let o = s.sync();
    assert_eq!(code(&o), 0, "{}", out(&o));
    let head = s.remote_branch().expect("the branch was not pushed");
    assert!(
        s.remote_file(&head, "site/data/comments.jsonl")
            .contains("claude:c1")
    );
    let creates: Vec<_> = s
        .gh_calls()
        .into_iter()
        .filter(|c| c.starts_with("pr create"))
        .collect();
    assert_eq!(creates.len(), 1, "{:?}", s.gh_calls());
    assert!(
        creates[0].contains(&format!("--head {BRANCH} --base main")),
        "{creates:?}"
    );
    let msg = s.git(&s.origin, &["log", "-1", "--format=%B", &head]);
    assert_eq!(msg.trim(), "🍱 chore(data): pull rows from claude");
}

#[test]
fn new_rows_while_a_pull_request_is_open_add_one_commit_to_it() {
    let s = S::new("open-pr");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    assert_eq!(code(&s.sync()), 0);
    let first = s.remote_branch().unwrap();
    s.open_prs(1);
    s.host(
        &[comment("c1", "Good."), comment("c2", "Long.")],
        DONE,
        DONE,
    );
    let o = s.sync();
    assert_eq!(code(&o), 0, "{}", out(&o));
    let second = s.remote_branch().unwrap();
    assert_eq!(
        s.git(
            &s.origin,
            &["rev-list", "--count", &format!("{first}..{second}")]
        ),
        "1"
    );
    assert_eq!(
        s.git(&s.origin, &["rev-parse", &format!("{second}^")]),
        first
    );
    let creates = s
        .gh_calls()
        .iter()
        .filter(|c| c.starts_with("pr create"))
        .count();
    assert_eq!(creates, 1, "{:?}", s.gh_calls());
}

#[test]
fn nothing_new_pushes_nothing_and_opens_no_pull_request() {
    let s = S::new("nothing-new");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    assert_eq!(code(&s.sync()), 0);
    s.merge_pull_request();
    let calls = s.gh_calls().len();
    let o = s.sync();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("data-sync: nothing new from claude"),
        "{}",
        out(&o)
    );
    assert_eq!(s.remote_branch(), None);
    assert_eq!(s.gh_calls().len(), calls, "{:?}", s.gh_calls());
}

#[test]
fn a_pull_that_is_not_a_full_copy_pushes_its_rows_and_fails() {
    let s = S::new("partial");
    s.host(&[comment("c1", "Good.")], DONE, CUT_SHORT);
    let o = s.sync();
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("not a full copy"), "{}", out(&o));
    let head = s.remote_branch().expect("the rows read were not pushed");
    assert!(
        s.remote_file(&head, "site/data/comments.jsonl")
            .contains("claude:c1")
    );
}

#[test]
fn a_copy_that_needs_an_agent_stops_with_nothing_pushed() {
    let s = S::new("agent");
    let script = format!(
        r#"{{"rules":[{{"when":{{"op":"pull"}},"lines":[{}]}},{{"when":{{"op":"describe"}},"lines":[{}]}}]}}"#,
        quote(NEEDS_READ),
        quote(DESCRIBE)
    );
    fs::write(s.cfg.join("script.json"), script).unwrap();
    let o = s.sync();
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(out(&o).contains("nothing was pushed"), "{}", out(&o));
    assert_eq!(s.remote_branch(), None);
    assert!(s.gh_calls().is_empty());
}

/// Run `sitesync` from a terminal in the checkout, as a person does,
/// with the same state folder for the order's hash as the script.
fn attended(s: &S, args: &[&str], stdin: &str) -> Output {
    use std::io::Write;
    let mut c = Command::new(env!("CARGO_BIN_EXE_sitesync"))
        .current_dir(&s.work)
        .env("GIT_CONFIG_GLOBAL", s.root.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("XDG_STATE_HOME", s.root.join("xdg-state"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    c.wait_with_output().unwrap()
}

/// The scheduled run refuses a copy that needs an agent, and the attended
/// route in `docs/data-sync.md` then pulls it: a person runs `pull` from a
/// terminal, an agent session makes the one read the work order lists and
/// saves its result, and `resume` writes the rows. Nothing is pushed until
/// the person commits and pushes, and no unattended agent runs.
#[test]
fn a_copy_that_needs_an_agent_is_refused_on_schedule_and_pulled_when_attended() {
    let s = S::new("agent-attended");
    let script = format!(
        r#"{{"rules":[{{"when":{{"op":"pull","collection":"comments","cursor":null}},"round":0,"lines":[{}]}},{{"when":{{"op":"pull","collection":"comments","cursor":null}},"round":1,"lines":[{},{}]}},{{"when":{{"op":"pull","collection":"ratings","cursor":null}},"lines":[{}]}},{{"when":{{"op":"describe"}},"lines":[{}]}}]}}"#,
        quote(NEEDS_READ),
        quote(&comment("c1", "attended")),
        quote(DONE),
        quote(DONE),
        quote(DESCRIBE)
    );
    fs::write(s.cfg.join("script.json"), script).unwrap();

    // The schedule stops with status 4 and pushes nothing.
    let o = s.sync();
    assert_eq!(code(&o), 4, "{}", out(&o));
    assert!(out(&o).contains("nothing was pushed"), "{}", out(&o));
    assert_eq!(s.remote_branch(), None);
    assert!(s.gh_calls().is_empty());

    // The attended route: a pull from a terminal writes a work order.
    let adapters = s.cfg.join("adapters.json");
    let adapters = adapters.to_str().unwrap();
    let state = s.root.join("attended-state");
    let site = s.site.to_str().unwrap();
    let o = attended(
        &s,
        &[
            "pull",
            site,
            "--from",
            "claude",
            "--state",
            state.to_str().unwrap(),
            "--adapters",
            adapters,
            "--default-branch",
            "main",
        ],
        "",
    );
    assert_eq!(code(&o), 4, "{}", out(&o));
    let last = String::from_utf8_lossy(&o.stdout)
        .lines()
        .last()
        .unwrap()
        .to_string();
    let order = match sitesync_sdk::json::parse(&last, sitesync_sdk::json::LIMITS).unwrap() {
        sitesync_sdk::json::Value::Obj(m) => match m.get("order") {
            Some(sitesync_sdk::json::Value::Str(p)) => p.clone(),
            v => panic!("no order in {last}: {v:?}"),
        },
        v => panic!("not an object: {v:?}"),
    };

    // The agent reads the order: one read, nothing that writes.
    let o = attended(&s, &["order", "show", &order], "");
    assert_eq!(code(&o), 0, "{}", out(&o));
    let shown = out(&o);
    assert!(shown.contains("get_artifact"), "{shown}");
    assert!(!shown.contains("publish_files"), "{shown}");

    // It saves the read's raw result, and `resume` writes the rows.
    let o = attended(&s, &["result", &order, "1"], "the artifact");
    assert_eq!(code(&o), 0, "{}", out(&o));
    let o = attended(&s, &["resume", &order, "--adapters", adapters], "");
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = fs::read_to_string(s.site.join("data/comments.jsonl")).unwrap();
    assert!(names_word(&rows, "c1"), "{rows}");

    // The rows wait in the checkout for the person to commit and push.
    assert_eq!(s.remote_branch(), None);
    assert!(s.gh_calls().is_empty());
}

#[test]
fn a_second_run_while_one_holds_the_lock_changes_nothing() {
    let s = S::new("locked");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    fs::create_dir(s.state.join("data-sync.lock")).unwrap();
    let o = s.sync();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("another data-sync run holds"),
        "{}",
        out(&o)
    );
    assert_eq!(s.remote_branch(), None);
    assert!(
        s.state.join("data-sync.lock").is_dir(),
        "the other run's lock was removed"
    );
}

#[test]
fn a_branch_moved_by_another_run_is_not_overwritten() {
    // Another run pushed to the branch after this run fetched it: the push
    // without force is refused and the other run's commit stays.
    let s = S::new("moved");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    assert_eq!(code(&s.sync()), 0);
    s.host(
        &[comment("c1", "Good."), comment("c2", "Long.")],
        DONE,
        DONE,
    );
    // A fake sitesync that moves the remote branch, then runs the real one.
    let other = s.root.join("other");
    s.git(
        &s.root,
        &[
            "clone",
            "--quiet",
            "--branch",
            BRANCH,
            s.origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    s.git(
        &other,
        &["commit", "--quiet", "--allow-empty", "-m", "another run"],
    );
    let moved = s.git(&other, &["rev-parse", "HEAD"]);
    let wrapper = s.root.join("bin/sitesync-then-move");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n\"{}\" \"$@\"; status=$?\ngit -C \"{}\" push --quiet origin HEAD:refs/heads/{BRANCH}\nexit $status\n",
            env!("CARGO_BIN_EXE_sitesync"),
            other.display()
        ),
    )
    .unwrap();
    private(&wrapper, 0o755);
    let o = s.sync_with(&wrapper);
    assert_ne!(code(&o), 0, "{}", out(&o));
    assert_eq!(s.remote_branch().as_deref(), Some(moved.as_str()));
}

#[test]
fn a_retry_after_a_refused_push_keeps_the_unpushed_commit() {
    // The push of the run before was refused, so its commit is only in
    // the checkout. The next run stops and leaves that commit in place.
    let s = S::new("retry");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    assert_eq!(code(&s.sync()), 0);
    let other = s.root.join("other");
    s.git(
        &s.root,
        &[
            "clone",
            "--quiet",
            "--branch",
            BRANCH,
            s.origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    s.git(
        &other,
        &["commit", "--quiet", "--allow-empty", "-m", "another run"],
    );
    s.git(
        &other,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("HEAD:refs/heads/{BRANCH}"),
        ],
    );
    let moved = s.remote_branch().unwrap();
    // This checkout still thinks the branch is where it pushed it, and
    // commits a new row on top of that.
    s.host(
        &[comment("c1", "Good."), comment("c2", "Long.")],
        DONE,
        DONE,
    );
    s.git(&s.work, &["switch", "--quiet", BRANCH]);
    let pulled = Command::new(env!("CARGO_BIN_EXE_sitesync"))
        .current_dir(&s.work)
        .env("XDG_STATE_HOME", s.root.join("xdg-state"))
        .args([
            "pull",
            "site",
            "--from",
            "claude",
            "--default-branch",
            "main",
            "--state",
        ])
        .arg(&s.state)
        .arg("--adapters")
        .arg(s.cfg.join("adapters.json"))
        .output()
        .unwrap();
    assert_eq!(code(&pulled), 0, "{}", out(&pulled));
    s.git(
        &s.work,
        &[
            "commit",
            "--quiet",
            "-am",
            "🍱 chore(data): pull rows from claude",
        ],
    );
    let unpushed = s.git(&s.work, &["rev-parse", "HEAD"]);
    let refused = Command::new("git")
        .current_dir(&s.work)
        .env("GIT_CONFIG_GLOBAL", s.root.join("gitconfig"))
        .args([
            "push",
            "--quiet",
            "origin",
            &format!("HEAD:refs/heads/{BRANCH}"),
        ])
        .output()
        .unwrap();
    assert!(
        !refused.status.success(),
        "a push without force overwrote another run"
    );
    let o = s.sync();
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("never pushed"), "{}", out(&o));
    assert_eq!(
        s.git(&s.work, &["rev-parse", &format!("refs/heads/{BRANCH}")]),
        unpushed
    );
    assert_eq!(s.remote_branch().as_deref(), Some(moved.as_str()));
}

#[test]
fn a_run_with_nothing_new_on_an_open_branch_leaves_it_as_it_was() {
    // The default branch moved while the pull request was open: the run
    // merges it in to pull, finds nothing new, and drops its own merge, so
    // the next run starts clean.
    let s = S::new("noop-open");
    s.host(&[comment("c1", "Good.")], DONE, DONE);
    assert_eq!(code(&s.sync()), 0);
    let head = s.remote_branch().unwrap();
    s.open_prs(1);
    let other = s.root.join("other");
    s.git(
        &s.root,
        &[
            "clone",
            "--quiet",
            s.origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    fs::write(other.join("NOTES.md"), "Made-up notes.\n").unwrap();
    s.git(&other, &["add", "-A"]);
    s.git(&other, &["commit", "--quiet", "-m", "notes"]);
    s.git(
        &other,
        &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
    );
    let calls = s.gh_calls().len();
    for _ in 0..2 {
        let o = s.sync();
        assert_eq!(code(&o), 0, "{}", out(&o));
        assert!(out(&o).contains("nothing new from claude"), "{}", out(&o));
        assert_eq!(s.remote_branch().as_deref(), Some(head.as_str()));
        assert_eq!(
            s.git(&s.work, &["rev-parse", &format!("refs/heads/{BRANCH}")]),
            head
        );
    }
    assert_eq!(s.gh_calls().len(), calls, "{:?}", s.gh_calls());
}

#[test]
fn a_site_with_a_data_repository_pushes_its_rows_and_prints_none() {
    let s = S::with_data("data-repo");
    s.host(&[comment("c1", "made-up-private-words")], DONE, DONE);
    let o = s.sync();
    assert_eq!(code(&o), 0, "{}", out(&o));
    let head = s.remote_branch().expect("the branch was not pushed");
    let rows = s.remote_file(&head, "reading-list/data/comments.jsonl");
    assert!(rows.contains("made-up-private-words"), "{rows}");
    let printed = s.output_without_paths(&o);
    for private in ["made-up-private-words", "claude:c1", "c1"] {
        assert!(
            !names_word(&printed, private),
            "the run printed {private}: {}",
            out(&o)
        );
    }
    assert_eq!(
        s.gh_calls()
            .iter()
            .filter(|c| c.starts_with("pr create"))
            .count(),
        1
    );
}

#[test]
fn a_partial_pull_of_a_data_repository_fails_and_prints_no_row() {
    let s = S::with_data("data-partial");
    s.host(&[comment("c1", "made-up-private-words")], DONE, CUT_SHORT);
    let o = s.sync();
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("pull: not a full copy: incomplete read of ratings"),
        "{}",
        out(&o)
    );
    assert!(!out(&o).contains("made-up-private-words"), "{}", out(&o));
    let head = s.remote_branch().expect("the rows read were not pushed");
    assert!(
        s.remote_file(&head, "reading-list/data/comments.jsonl")
            .contains("claude:c1")
    );
}
