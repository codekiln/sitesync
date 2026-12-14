//! From an empty folder to a published Pages copy with a comment form,
//! through `sitesync plan`, `apply` and `pull`, with a local bare
//! repository standing in for GitHub and a fake `gh`.

mod common;
use common::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MANIFEST: &str = r#"{
  "site": "reading-list",
  "copies": ["claude", "pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "pages": {"form": "comment"}}
    }
  }
}"#;

/// The `sitesync` program, built beside this adapter by
/// `cargo test --workspace`.
fn sitesync() -> PathBuf {
    let p = adapter().parent().unwrap().join("sitesync");
    assert!(
        p.exists(),
        "{} is missing; run the tests with cargo test --workspace",
        p.display()
    );
    p
}

fn run(repo: &Path, w: &World, args: &[&str]) -> Output {
    Command::new(sitesync())
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", &w.home)
        .current_dir(repo)
        .args(args)
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn an_empty_folder_becomes_a_published_copy_with_a_comment_form() {
    let w = World::new("e2e");
    // The site's repository, pushed to the stand-in for GitHub.
    let repo = w.root.join("repo");
    fs::create_dir_all(repo.join("site/data")).unwrap();
    fs::write(repo.join("site/sitesync.json"), MANIFEST).unwrap();
    fs::write(repo.join(".gitignore"), "dist/\n").unwrap();
    fs::create_dir_all(repo.join(".github/ISSUE_TEMPLATE")).unwrap();
    fs::write(
        repo.join(".github/ISSUE_TEMPLATE/comment.yml"),
        form("reading-list", "comments"),
    )
    .unwrap();
    let r = w.remote.display().to_string();
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["remote", "add", "origin", &r]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "--quiet", "-m", "start"]);
    git(&repo, &["push", "--quiet", "origin", "main"]);
    git(&repo, &["fetch", "--quiet", "origin"]);
    git(&repo, &["remote", "set-head", "origin", "main"]);
    // The build.
    build(
        &repo.join("site/dist/pages"),
        &[
            ("index.html", "<p>reading list</p>"),
            ("sitesync.json", MANIFEST),
        ],
    );
    // The adapters file, outside the repository.
    let cfg = w.root.join("cfg");
    fs::create_dir_all(&cfg).unwrap();
    fs::set_permissions(&cfg, fs::Permissions::from_mode(0o755)).unwrap();
    let env: Vec<String> = w
        .env()
        .into_iter()
        .map(|(k, v)| {
            let mut s = String::new();
            sitesync_sdk::json::write_str(&k, &mut s);
            s.push(':');
            sitesync_sdk::json::write_str(&v, &mut s);
            s
        })
        .collect();
    let adapters = cfg.join("adapters.json");
    fs::write(
        &adapters,
        format!(
            r#"{{"v":1,"adapters":{{"pages":{{"program":"{}","env":{{{}}}}}}}}}"#,
            adapter().display(),
            env.join(",")
        ),
    )
    .unwrap();
    let a = adapters.display().to_string();

    let check = run(&repo, &w, &["check", "site", "--adapters", &a]);
    assert!(
        !text(&check).contains("pages:"),
        "the adapter supports the form access: {}",
        text(&check)
    );

    let plan = run(
        &repo,
        &w,
        &[
            "plan",
            "site",
            "--copy",
            "pages",
            "--detailed-exitcode",
            "--adapters",
            &a,
        ],
    );
    assert_eq!(plan.status.code(), Some(3), "{}", text(&plan));
    assert!(text(&plan).contains("pages"));

    let apply = run(
        &repo,
        &w,
        &[
            "apply",
            "site",
            "site/.sitesync/plan.json",
            "--adapters",
            &a,
        ],
    );
    assert_eq!(apply.status.code(), Some(0), "{}", text(&apply));
    let record = fs::read_to_string(repo.join("site/records/pages.json")).unwrap();
    assert!(
        record.contains(r#""address":"https://sam.github.io/reading-list/reading-list/""#),
        "{record}"
    );
    assert!(
        w.branch_files()
            .iter()
            .any(|(p, t)| p == "reading-list/index.html" && t == "<p>reading list</p>")
    );

    git(&repo, &["add", "site/records"]);
    git(&repo, &["commit", "--quiet", "-m", "records"]);
    git(&repo, &["push", "--quiet", "origin", "main"]);
    let again = run(
        &repo,
        &w,
        &[
            "plan",
            "site",
            "--copy",
            "pages",
            "--detailed-exitcode",
            "--adapters",
            &a,
        ],
    );
    assert_eq!(again.status.code(), Some(0), "{}", text(&again));
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        "",
        "a second plan prints nothing"
    );

    // A reader sends a comment through the form; a pull on a branch brings it in.
    w.issues(
        &[vec![issue(
            7,
            &comment_body("dune", "Slow start, great end."),
        )]],
        None,
    );
    git(&repo, &["switch", "--quiet", "-c", "rows"]);
    let pull = run(
        &repo,
        &w,
        &["pull", "site", "--from", "pages", "--adapters", &a],
    );
    assert_eq!(pull.status.code(), Some(0), "{}", text(&pull));
    let data = fs::read_to_string(repo.join("site/data/comments.jsonl")).unwrap();
    assert!(data.contains(r#""id":"pages:7""#), "{data}");
    assert!(
        data.contains(r#""text":"Slow start, great end.""#),
        "{data}"
    );
    let again = run(
        &repo,
        &w,
        &["pull", "site", "--from", "pages", "--adapters", &a],
    );
    assert_eq!(again.status.code(), Some(0), "{}", text(&again));
    assert_eq!(
        fs::read_to_string(repo.join("site/data/comments.jsonl")).unwrap(),
        data
    );
}
