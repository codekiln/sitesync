//! A Pages copy that a GitHub Actions workflow deploys, through
//! `sitesync plan` and `apply`, with a stand-in `gh` answering GitHub API
//! paths from files. The test lives beside the adapter, as `e2e.rs` does,
//! because it runs both programs.

mod common;
use common::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MANIFEST: &str = r#"{
  "site": "reading-list",
  "copies": ["pages"],
  "collections": {}
}"#;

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
fn apply_waits_for_the_workflow_and_records_what_it_deployed() {
    let w = workflow_world("wf-e2e");
    let repo = w.root.join("repo");
    fs::create_dir_all(repo.join("site/data")).unwrap();
    fs::write(repo.join("site/sitesync.json"), MANIFEST).unwrap();
    fs::write(repo.join(".gitignore"), "dist/\n").unwrap();
    let r = w.remote.display().to_string();
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["remote", "add", "origin", &r]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "--quiet", "-m", "start"]);
    git(&repo, &["push", "--quiet", "origin", "main"]);
    git(&repo, &["fetch", "--quiet", "origin"]);
    git(&repo, &["remote", "set-head", "origin", "main"]);
    let dist = build(
        &repo.join("site/dist/pages"),
        &[
            ("index.html", "<p>reading list</p>"),
            ("sitesync.json", MANIFEST),
        ],
    );
    let planned = sitesync_sdk::digest::digest_folder(&dist).unwrap().digest;

    // GitHub: the last deployment, by run 301, recorded no reading-list.
    w.pages_by_workflow();
    let old = w.trusted(
        21,
        &sha('a'),
        301,
        r#"{"home":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
    );
    w.deployments(&[old]);
    w.newest_success(301);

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
    let plan_args = ["plan", "site", "--detailed-exitcode", "--adapters", &a];

    let plan = run(&repo, &w, &plan_args);
    assert_eq!(plan.status.code(), Some(3), "{}", text(&plan));
    assert!(text(&plan).contains("pages"), "{}", text(&plan));

    // The merge reaches the default branch, and run 302 deploys it while
    // apply waits: apply's first status still sees run 301, its publish
    // sees run 302.
    let new = w.trusted(
        22,
        &sha('b'),
        302,
        &format!(r#"{{"reading-list":"{planned}"}}"#),
    );
    let old = Dep::good(21, &sha('a'), 301);
    let later = w.deployments_json(&[new, old]);
    w.answer_later(
        "repos/sam/reading-list/deployments?environment=github-pages&per_page=30",
        1,
        &later,
    );
    w.answer_later(NEWEST_SUCCESS, 1, &newest_success_json(302));
    w.tip_run(&sha('b'), Some((302, "completed", "success")));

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
    assert!(
        text(&apply).contains(&format!("pages: published {planned}")),
        "apply waited in publish: {}",
        text(&apply)
    );
    let record = fs::read_to_string(repo.join("site/records/pages.json")).unwrap();
    assert!(record.contains(&planned), "{record}");
    assert!(
        record.contains(r#""host_id":"sam:reading-list:workflow:reading-list""#),
        "{record}"
    );
    assert_eq!(
        git(&w.remote, &["for-each-ref", "--format=%(refname)"]),
        "refs/heads/main",
        "workflow mode pushes nothing"
    );
    let log = w.gh_log();
    assert!(
        !log.contains("workflow run") && !log.contains("POST"),
        "{log}"
    );

    // The record commit changes nothing Pages serves, so the next plan
    // settles at once.
    git(&repo, &["add", "site/records"]);
    git(&repo, &["commit", "--quiet", "-m", "records"]);
    git(&repo, &["push", "--quiet", "origin", "main"]);
    let again = run(&repo, &w, &plan_args);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again));
}
