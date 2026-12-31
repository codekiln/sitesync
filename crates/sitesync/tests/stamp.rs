//! `sitesync stamp`: the build stamp and changelog, derived from a made-up
//! repository's history. Each refusal has a test named for the attack it
//! stops, because history is input a contributor controls.

use sitesync_sdk::json::{self, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MANIFEST: &str = r#"{
  "site": "reading-list",
  "copies": ["pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"pages": {"form": "comment"}}
    }
  }
}"#;

/// 2026-03-04 00:00:00 UTC, and one day per later commit.
const T0: i64 = 1_772_582_400;

struct R {
    root: PathBuf,
    repo: PathBuf,
    clock: std::cell::Cell<i64>,
}

impl R {
    fn new(name: &str) -> R {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("stamp")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        fs::write(
            root.join("gitconfig"),
            "[user]\n\tname = sitesync-test\n\temail = test@example.invalid\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        let r = R {
            repo: root.join("repo"),
            root,
            clock: std::cell::Cell::new(T0),
        };
        fs::create_dir_all(r.repo.join("site/src")).unwrap();
        r.git(&["init", "--quiet"]);
        fs::write(r.repo.join("site/sitesync.json"), MANIFEST).unwrap();
        fs::write(r.repo.join("site/src/index.html"), "<p>start</p>\n").unwrap();
        fs::write(r.repo.join("README.md"), "made-up app\n").unwrap();
        fs::write(r.repo.join(".gitignore"), "dist/\n.sitesync/\n").unwrap();
        r.commit("✨ feat(site): start the reading list (#1)\n\n#9 Start a reading list");
        r
    }

    fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let when = format!("@{} +0000", self.clock.get());
        let o = Command::new("git")
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", &when)
            .env("GIT_COMMITTER_DATE", &when)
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

    fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.repo, args)
    }

    /// Commit every change with `msg`, a day after the last commit, and
    /// return the commit.
    fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", msg]);
        self.clock.set(self.clock.get() + 86_400);
        self.git(&["rev-parse", "HEAD"])
    }

    fn change(&self, path: &str, text: &str, msg: &str) -> String {
        let p = self.repo.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
        self.commit(msg)
    }

    /// The build `site:build` would make: the page, in a fresh folder.
    fn build(&self) -> PathBuf {
        let out = self.repo.join("site/dist/pages");
        let _ = fs::remove_dir_all(&out);
        fs::create_dir_all(&out).unwrap();
        fs::copy(
            self.repo.join("site/src/index.html"),
            out.join("index.html"),
        )
        .unwrap();
        out
    }

    fn stamp_in(&self, dir: &Path, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sitesync"))
            .current_dir(dir)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", &self.root)
            .arg("stamp")
            .args(extra)
            .output()
            .unwrap()
    }

    fn stamp(&self, extra: &[&str]) -> Output {
        let mut args = vec!["site", "--out", "site/dist/pages"];
        args.extend_from_slice(extra);
        self.stamp_in(&self.repo, &args)
    }

    fn read(&self, file: &str) -> BTreeMap<String, Value> {
        let text = fs::read_to_string(self.repo.join("site/dist/pages").join(file)).unwrap();
        match json::parse(&text, json::LIMITS).unwrap() {
            Value::Obj(o) => o,
            v => panic!("{v:?}"),
        }
    }

    fn digest(&self) -> String {
        sitesync_sdk::digest::digest_folder(&self.repo.join("site/dist/pages"))
            .unwrap()
            .digest
    }
}

fn ok(o: &Output) {
    assert!(
        o.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

/// The command refused: status 2, a message naming `why`, and no stamp.
fn refused(r: &R, o: &Output, why: &str) {
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "stderr: {err}");
    assert!(err.contains(why), "stderr: {err}");
    let out = r.repo.join("site/dist/pages");
    assert!(!out.join("sitesync-changelog.json").exists());
    assert!(!out.join("sitesync-changelog.html").exists());
}

fn str_of<'a>(o: &'a BTreeMap<String, Value>, k: &str) -> &'a str {
    match o.get(k) {
        Some(Value::Str(s)) => s,
        v => panic!("{k}: {v:?}"),
    }
}

#[test]
fn stamp_names_the_last_commit_that_changed_the_site() {
    let r = R::new("names");
    let site_commit = r.git(&["rev-parse", "HEAD"]);
    r.build();
    ok(&r.stamp(&[]));
    let b = r.read("sitesync-build.json");
    let keys: Vec<&str> = b.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "label",
            "site",
            "source_commit",
            "source_date_epoch",
            "v",
            "version"
        ]
    );
    assert_eq!(str_of(&b, "source_commit"), site_commit);
    assert_eq!(b["source_date_epoch"], Value::Int(T0));
    assert_eq!(str_of(&b, "site"), "reading-list");
    assert_eq!(str_of(&b, "version"), &site_commit[..12]);
    assert_eq!(
        str_of(&b, "label"),
        format!("{} (2026-03-04)", &site_commit[..12])
    );
    assert!(!b.contains_key("digest"));
}

#[test]
fn a_tag_names_the_version() {
    let r = R::new("tag");
    r.git(&["tag", "v1.2.0"]);
    r.build();
    ok(&r.stamp(&[]));
    let b = r.read("sitesync-build.json");
    assert_eq!(str_of(&b, "version"), "v1.2.0");
    assert_eq!(str_of(&b, "label"), "v1.2.0 (2026-03-04)");
}

#[test]
fn a_record_commit_leaves_the_stamp_unchanged() {
    let r = R::new("record");
    let site_commit = r.git(&["rev-parse", "HEAD"]);
    r.change(
        "site/records/pages.json",
        "{}\n",
        "🍱 chore(site): record the pages copy of reading-list",
    );
    r.build();
    ok(&r.stamp(&[]));
    assert_eq!(
        str_of(&r.read("sitesync-build.json"), "source_commit"),
        site_commit
    );
}

#[test]
fn an_unrelated_merge_leaves_the_build_digest_unchanged() {
    let r = R::new("unrelated");
    r.build();
    ok(&r.stamp(&[]));
    let before = r.digest();
    r.change(
        "README.md",
        "made-up app, now with a longer readme\n",
        "📝 docs: grow the readme",
    );
    r.build();
    ok(&r.stamp(&[]));
    assert_eq!(r.digest(), before);

    let changed = r.change(
        "site/src/index.html",
        "<p>new</p>\n",
        "✨ feat(site): a new page",
    );
    r.build();
    ok(&r.stamp(&[]));
    assert_ne!(r.digest(), before);
    assert_eq!(
        str_of(&r.read("sitesync-build.json"), "source_commit"),
        changed
    );
}

#[test]
fn inputs_replace_the_site_folder() {
    let r = R::new("inputs");
    let shared = r.change("shared/site.css", "p {}\n", "💄 style(shared): a style");
    r.build();
    ok(&r.stamp(&["--input", "site", "--input", "shared"]));
    assert_eq!(
        str_of(&r.read("sitesync-build.json"), "source_commit"),
        shared
    );
    // Without the input, the shared change does not count.
    r.build();
    ok(&r.stamp(&[]));
    assert_ne!(
        str_of(&r.read("sitesync-build.json"), "source_commit"),
        shared
    );
}

#[test]
fn links_name_the_pull_request_and_issue_with_a_repository() {
    let r = R::new("links");
    r.build();
    ok(&r.stamp(&[]));
    let b = r.read("sitesync-build.json");
    assert!(!b.contains_key("pull_request") && !b.contains_key("issue"));
    r.build();
    ok(&r.stamp(&[
        "--repository",
        "https://github.com/example-owner/example-app",
    ]));
    let b = r.read("sitesync-build.json");
    assert_eq!(
        str_of(&b, "pull_request"),
        "https://github.com/example-owner/example-app/pull/1"
    );
    assert_eq!(
        str_of(&b, "issue"),
        "https://github.com/example-owner/example-app/issues/9"
    );
}

#[test]
fn changelog_lists_only_conventional_titles_that_changed_the_site() {
    let r = R::new("changelog");
    r.change("site/src/a.html", "a\n", "update stuff");
    r.change("site/src/b.html", "b\n", "🐛 fix(site): keep drafts (#4)");
    r.change("README.md", "x\n", "📝 docs: outside the site");
    // A merge commit that brings a site change from a branch.
    r.git(&["switch", "--quiet", "-c", "side"]);
    r.change("site/src/c.html", "c\n", "feat!: a breaking change");
    r.git(&["switch", "--quiet", "main"]);
    r.change("site/src/d.html", "d\n", "fix: bell\u{7} in the title");
    r.git(&[
        "merge",
        "--quiet",
        "--no-ff",
        "-m",
        "chore: merge side",
        "side",
    ]);
    r.build();
    ok(&r.stamp(&[]));
    let c = r.read("sitesync-changelog.json");
    let Value::Arr(entries) = &c["entries"] else {
        panic!("{c:?}")
    };
    let titles: Vec<(String, String)> = entries
        .iter()
        .map(|e| match e {
            Value::Obj(o) => (
                str_of(o, "type").to_string(),
                str_of(o, "title").to_string(),
            ),
            v => panic!("{v:?}"),
        })
        .collect();
    let want = [
        ("feat", "a breaking change"),
        ("fix", "keep drafts"),
        ("feat", "start the reading list"),
    ];
    let mut got = titles.clone();
    got.sort();
    let mut want: Vec<(String, String)> = want
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    want.sort();
    assert_eq!(got, want, "{titles:?}");
    let fix = entries
        .iter()
        .find_map(|e| match e {
            Value::Obj(o) if str_of(o, "type") == "fix" => Some(o.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(fix["pull_request"], Value::Int(4));
    assert_eq!(fix["scope"], Value::Str("site".into()));
}

// ---------- the changelog page ----------

fn page(r: &R) -> String {
    fs::read_to_string(r.repo.join("site/dist/pages/sitesync-changelog.html")).unwrap()
}

#[test]
fn the_changelog_page_shows_a_hostile_title_as_text() {
    let r = R::new("page-hostile");
    r.change(
        "site/src/a.html",
        "a\n",
        "fix(site): <script>alert(1)</script> & \"quotes\" <a href=javascript:x>",
    );
    r.build();
    ok(&r.stamp(&[
        "--repository",
        "https://github.com/example-owner/example-app",
    ]));
    let h = page(&r);
    assert!(
        h.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;quotes&quot; &lt;a href=javascript:x&gt;"),
        "{h}"
    );
    let lower = h.to_ascii_lowercase();
    assert!(!lower.contains("<script"), "{h}");
    assert!(!lower.contains("javascript:x\""), "{h}");
    assert!(lower.contains("default-src 'none'"));
}

#[test]
fn the_changelog_page_links_only_the_repository_and_the_site() {
    let r = R::new("page-links");
    let fix = r.change("site/src/b.html", "b\n", "🐛 fix(site): keep drafts (#4)");
    r.build();
    let repo = "https://github.com/example-owner/example-app";
    ok(&r.stamp(&["--repository", repo]));
    let h = page(&r);
    let hrefs: Vec<&str> = h
        .split("href=\"")
        .skip(1)
        .filter_map(|x| x.split('"').next())
        .collect();
    assert!(
        hrefs.contains(&format!("{repo}/pull/4").as_str()),
        "{hrefs:?}"
    );
    assert!(
        hrefs.contains(&format!("{repo}/commit/{fix}").as_str()),
        "{hrefs:?}"
    );
    for href in &hrefs {
        assert!(
            *href == "./" || href.starts_with(&format!("{repo}/")),
            "{href}"
        );
    }
    assert!(!h.contains("src="), "the page loads nothing: {h}");

    r.build();
    ok(&r.stamp(&[]));
    let plain = page(&r);
    assert_eq!(plain.matches("href=").count(), 1, "{plain}");
    assert!(plain.contains("href=\"./\""));
}

#[test]
fn the_changelog_page_is_the_same_bytes_for_the_same_history() {
    let r = R::new("page-same");
    r.change("site/src/b.html", "b\n", "🐛 fix(site): keep drafts (#4)");
    r.build();
    let repo = [
        "--repository",
        "https://github.com/example-owner/example-app",
    ];
    ok(&r.stamp(&repo));
    let first: Vec<Vec<u8>> = [
        "sitesync-build.json",
        "sitesync-changelog.json",
        "sitesync-changelog.html",
    ]
    .iter()
    .map(|f| fs::read(r.repo.join("site/dist/pages").join(f)).unwrap())
    .collect();
    // A later commit outside the site changes nothing.
    r.change("README.md", "later\n", "📝 docs: a readme");
    r.build();
    ok(&r.stamp(&repo));
    for (i, f) in [
        "sitesync-build.json",
        "sitesync-changelog.json",
        "sitesync-changelog.html",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            fs::read(r.repo.join("site/dist/pages").join(f)).unwrap(),
            first[i],
            "{f}"
        );
    }
}

#[test]
fn the_json_files_keep_their_keys_beside_the_page() {
    let r = R::new("page-json");
    r.build();
    ok(&r.stamp(&[]));
    let c = r.read("sitesync-changelog.json");
    let keys: Vec<&str> = c.keys().map(String::as_str).collect();
    assert_eq!(keys, ["entries", "site", "v"]);
    let Value::Arr(entries) = &c["entries"] else {
        panic!("{c:?}")
    };
    let Value::Obj(e) = &entries[0] else {
        panic!("{entries:?}")
    };
    let keys: Vec<&str> = e.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "breaking",
            "commit",
            "pull_request",
            "scope",
            "time",
            "title",
            "type"
        ]
    );
    assert!(page(&r).contains("start the reading list (#1)"));
}

// ---------- refusals ----------

#[test]
fn stamp_refuses_a_build_that_already_holds_a_stamp() {
    let r = R::new("planted");
    let out = r.build();
    let forged = r#"{"source_commit":"0000000000000000000000000000000000000000"}"#;
    fs::write(out.join("sitesync-build.json"), forged).unwrap();
    let o = r.stamp(&[]);
    refused(&r, &o, "already holds a stamp");
    assert_eq!(
        fs::read_to_string(out.join("sitesync-build.json")).unwrap(),
        forged
    );
}

#[test]
fn stamp_refuses_a_build_that_already_holds_a_changelog_page() {
    let r = R::new("planted-page");
    let out = r.build();
    let forged = "<!doctype html><title>forged</title><script>alert(1)</script>\n";
    fs::write(out.join("sitesync-changelog.html"), forged).unwrap();
    let o = r.stamp(&[]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "stderr: {err}");
    assert!(err.contains("already holds a stamp"), "stderr: {err}");
    assert!(!out.join("sitesync-build.json").exists());
    assert!(!out.join("sitesync-changelog.json").exists());
    assert_eq!(
        fs::read_to_string(out.join("sitesync-changelog.html")).unwrap(),
        forged
    );
}

#[test]
fn stamp_refuses_a_symbolic_link_for_the_build() {
    let r = R::new("symlink");
    let elsewhere = r.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(r.repo.join("site/dist")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, r.repo.join("site/dist/pages")).unwrap();
    let o = r.stamp(&[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("symbolic link"));
    assert!(fs::read_dir(&elsewhere).unwrap().next().is_none());
}

#[test]
fn stamp_refuses_a_shallow_clone() {
    let r = R::new("shallow");
    r.change("README.md", "later\n", "📝 docs: a later commit");
    let url = format!("file://{}", r.repo.display());
    let shallow = r.root.join("shallow");
    r.git_in(
        &r.root,
        &[
            "clone",
            "--quiet",
            "--depth",
            "1",
            &url,
            shallow.to_str().unwrap(),
        ],
    );
    fs::create_dir_all(shallow.join("site/dist/pages")).unwrap();
    let o = r.stamp_in(&shallow, &["site", "--out", "site/dist/pages"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("shallow clone"));
    assert!(!shallow.join("site/dist/pages/sitesync-build.json").exists());
}

#[test]
fn stamp_refuses_an_input_outside_the_checkout() {
    let r = R::new("outside");
    r.build();
    let o = r.stamp(&["--input", "site/../.."]);
    refused(&r, &o, "may not hold ..");
    let elsewhere = r.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let o = r.stamp(&["--input", elsewhere.to_str().unwrap()]);
    refused(&r, &o, "inside the checkout");
    // A link inside the checkout that points outside it.
    std::os::unix::fs::symlink(&elsewhere, r.repo.join("site/escape")).unwrap();
    let o = r.stamp(&["--input", "site/escape"]);
    refused(&r, &o, "inside the checkout");
}

#[test]
fn stamp_refuses_a_label_that_could_carry_markup() {
    let r = R::new("label");
    r.build();
    for label in ["v1\"><script>", "a&amp;b", "line\nbreak", &"a".repeat(81)] {
        let o = r.stamp(&["--label", label]);
        refused(&r, &o, "a label is 1 to 80");
    }
}

#[test]
fn stamp_refuses_a_tag_that_carries_markup() {
    let r = R::new("bad-tag");
    r.git(&["tag", "v1\"><script>"]);
    r.build();
    let o = r.stamp(&[]);
    refused(&r, &o, "git describe printed");
}

#[test]
fn stamp_refuses_a_repository_that_is_not_a_github_address() {
    let r = R::new("repository");
    r.build();
    for url in [
        "javascript:alert(1)",
        "https://example.com/example-owner/example-app",
        "https://github.com/example-owner/example-app\"><script>",
    ] {
        let o = r.stamp(&["--repository", url]);
        refused(&r, &o, "GitHub repository address");
    }
}

#[test]
fn stamp_refuses_uncommitted_changes_to_the_inputs() {
    let r = R::new("dirty");
    fs::write(r.repo.join("site/src/index.html"), "<p>not committed</p>\n").unwrap();
    r.build();
    let o = r.stamp(&[]);
    refused(&r, &o, "uncommitted changes");
    // A change outside the inputs does not matter.
    r.git(&["checkout", "--", "site/src/index.html"]);
    fs::write(r.repo.join("README.md"), "not committed\n").unwrap();
    r.build();
    ok(&r.stamp(&[]));
}

#[test]
fn stamp_refuses_a_site_no_commit_changed() {
    let r = R::new("untracked-input");
    // An ignored folder holds no commit at all.
    fs::create_dir_all(r.repo.join("site/.sitesync/extra")).unwrap();
    r.build();
    let o = r.stamp(&["--input", "site/.sitesync/extra"]);
    refused(&r, &o, "no commit changed");
}

#[test]
fn stamp_refuses_a_commit_time_after_9999() {
    let r = R::new("future");
    r.clock.set(253_402_300_800);
    r.change(
        "site/src/index.html",
        "<p>from the future</p>\n",
        "fix: travel",
    );
    r.build();
    let o = r.stamp(&[]);
    refused(&r, &o, "outside the years 1970 to 9999");
}

#[test]
fn links_skip_the_trailers_of_a_squash_merge() {
    let r = R::new("squash-trailers");
    // The message GitHub writes for a squash merge of one commit with a
    // co-author: the commit's message, a rule, then the trailers again.
    r.change(
        "site/src/index.html",
        "<p>replies</p>\n",
        "✨ feat(site): add replies (#12)\n\nReaders can reply.\n\n#7 Let readers reply\n\nCo-Authored-By: Example Helper <helper@example.invalid>\n\n---------\n\nCo-authored-by: Example Helper <helper@example.invalid>\n",
    );
    r.build();
    ok(&r.stamp(&[
        "--repository",
        "https://github.com/example-owner/example-app",
    ]));
    let b = r.read("sitesync-build.json");
    assert_eq!(
        str_of(&b, "pull_request"),
        "https://github.com/example-owner/example-app/pull/12"
    );
    assert_eq!(
        str_of(&b, "issue"),
        "https://github.com/example-owner/example-app/issues/7"
    );
}
