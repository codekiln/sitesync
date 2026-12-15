//! Workflow mode through the adapter program and a stand-in `gh` that
//! answers GitHub API paths from files. Each test name says what a
//! repository, a deployment or a run tries and what must happen. The
//! waits themselves are tested in `src/workflow.rs` with a clock that does
//! not sleep; every `publish` here ends on its first look.

mod common;
use common::*;
use sitesync_sdk::json::Value;

const RUN: u64 = 301;

/// A repository whose workflow deployed `reading-list` with digest `d`.
fn served(name: &str, d: &str) -> World {
    let w = workflow_world(name);
    w.pages_by_workflow();
    let dep = w.trusted(21, &sha('a'), RUN, &format!(r#"{{"reading-list":"{d}"}}"#));
    w.deployments(&[dep]);
    w
}

fn unknown(v: &Value) -> bool {
    ok(v)
        && matches!(get(v, "live"), Value::Str(s) if s.starts_with("sha256:") && *s != digest('a'))
}

#[test]
fn the_served_run_s_digest_is_answered() {
    let w = served("live", &digest('a'));
    let a = w.status("reading-list");
    assert!(ok(&a), "{a:?}");
    assert_eq!(get(&a, "live"), &Value::Str(digest('a')));
    assert_eq!(
        get(&a, "host_id"),
        &Value::Str("sam:reading-list:workflow:reading-list".into())
    );
    assert_eq!(
        get(&a, "address"),
        &Value::Str("https://sam.github.io/reading-list/reading-list/".into())
    );
    let log = w.gh_log();
    assert!(
        log.contains("run download 301 --repo sam/reading-list --name sitesync-digests"),
        "{log}"
    );
}

#[test]
fn a_site_the_run_did_not_record_has_no_copy() {
    let w = served("unrecorded", &digest('a'));
    let a = w.status("chat");
    assert!(ok(&a));
    assert_eq!(get(&a, "live"), &Value::Null);
}

#[test]
fn an_expired_digests_artifact_answers_unknown_with_a_note() {
    let w = served("expired", &digest('a'));
    std::fs::remove_file(w.home.join("runs/301.json")).unwrap();
    let (lines, err) =
        w.ask(r#"{"v":1,"op":"status","site":"reading-list","copy":"pages","record":null}"#);
    assert!(unknown(lines.last().unwrap()), "{lines:?}");
    assert!(err.contains("run the deploy workflow again"), "{err}");
}

#[test]
fn a_branch_deployed_repository_in_workflow_mode_is_refused() {
    let w = served("legacy", &digest('a'));
    w.answer(
        "repos/sam/reading-list/pages",
        200,
        r#"{"build_type":"legacy"}"#,
    );
    let a = w.status("reading-list");
    assert!(!ok(&a));
    assert!(error(&a).contains("build type is legacy"), "{}", error(&a));
}

#[test]
fn an_environment_open_to_any_branch_is_refused() {
    let w = served("open", &digest('a'));
    let env = "repos/sam/reading-list/environments/github-pages";
    for policy in [
        "null",
        r#"{"protected_branches":true,"custom_branch_policies":false}"#,
    ] {
        w.answer(
            env,
            200,
            &format!(r#"{{"deployment_branch_policy":{policy}}}"#),
        );
        let a = w.status("reading-list");
        assert!(
            error(&a).contains("github-pages environment"),
            "{}",
            error(&a)
        );
    }
    w.answer(
        env,
        200,
        r#"{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}"#,
    );
    for list in [
        r#"[{"name":"main","type":"branch"},{"name":"feature/*","type":"branch"}]"#,
        r#"[{"name":"*","type":"branch"}]"#,
        r#"[{"name":"main","type":"tag"}]"#,
        "[]",
    ] {
        w.answer(
            &format!("{env}/deployment-branch-policies?per_page=100"),
            200,
            &format!(r#"{{"branch_policies":{list}}}"#),
        );
        let a = w.status("reading-list");
        assert!(
            error(&a).contains("github-pages environment"),
            "{list}: {a:?}"
        );
    }
}

#[test]
fn pages_turned_off_answers_no_copy_and_publish_refuses() {
    let w = served("off", &digest('a'));
    std::fs::remove_file(w.home.join("api/repos_sam_reading-list_pages")).unwrap();
    let a = w.status("reading-list");
    assert!(ok(&a));
    assert_eq!(get(&a, "live"), &Value::Null);
    let dir = build(&w.root.join("b"), &[("index.html", "hi")]);
    let a = w.publish("reading-list", &dir, None);
    assert!(error(&a).contains("GitHub Actions as its source"), "{a:?}");
}

#[test]
fn no_deployment_answers_no_copy() {
    let w = workflow_world("none");
    w.pages_by_workflow();
    w.deployments(&[]);
    let a = w.status("reading-list");
    assert!(ok(&a));
    assert_eq!(get(&a, "live"), &Value::Null);
    // An environment that does not exist yet holds no deployment either.
    std::fs::remove_file(
        w.home
            .join("api/repos_sam_reading-list_environments_github-pages"),
    )
    .unwrap();
    assert_eq!(get(&w.status("reading-list"), "live"), &Value::Null);
}

#[test]
fn a_running_newer_deployment_leaves_the_older_one_served() {
    let w = workflow_world("running");
    w.pages_by_workflow();
    let old = w.trusted(
        21,
        &sha('a'),
        RUN,
        &format!(r#"{{"reading-list":"{}"}}"#, digest('a')),
    );
    let mut new = Dep::good(22, &sha('b'), 302);
    new.state = "in_progress".into();
    let mut failed = Dep::good(23, &sha('c'), 303);
    failed.state = "failure".into();
    w.deployments(&[failed, new, old]);
    assert_eq!(
        get(&w.status("reading-list"), "live"),
        &Value::Str(digest('a'))
    );
}

#[test]
fn deployments_without_a_success_answer_a_digest_no_build_has() {
    let w = workflow_world("nosuccess");
    w.pages_by_workflow();
    let mut d = Dep::good(22, &sha('b'), 302);
    d.state = "failure".into();
    w.deployments(&[d]);
    let a = w.status("reading-list");
    assert!(unknown(&a), "{a:?}");
}

/// A served deployment changed by `edit`, then checked: it must not be
/// trusted, and must not be an error either.
fn not_trusted(name: &str, edit: impl FnOnce(&World, &mut Dep)) {
    let w = workflow_world(name);
    w.pages_by_workflow();
    let mut dep = w.trusted(
        21,
        &sha('a'),
        RUN,
        &format!(r#"{{"reading-list":"{}"}}"#, digest('a')),
    );
    edit(&w, &mut dep);
    w.deployments(&[dep]);
    let a = w.status("reading-list");
    assert!(unknown(&a), "{name}: {a:?}");
}

#[test]
fn a_deployment_made_by_hand_is_not_trusted() {
    not_trusted("byhand", |_, d| d.creator = "sam".into());
}

#[test]
fn a_success_status_added_by_hand_is_not_trusted() {
    not_trusted("statusbyhand", |_, d| d.status_creator = "sam".into());
}

#[test]
fn a_run_of_another_workflow_is_not_trusted() {
    not_trusted("otherworkflow", |w, _| {
        w.run(
            RUN,
            ".github/workflows/preview.yml",
            "main",
            &sha('a'),
            "success",
        )
    });
}

#[test]
fn a_run_from_another_branch_is_not_trusted() {
    not_trusted("otherbranch", |w, _| {
        w.run(
            RUN,
            ".github/workflows/pages.yml",
            "feature",
            &sha('a'),
            "success",
        )
    });
}

#[test]
fn a_run_for_another_sha_is_not_trusted() {
    not_trusted("othersha", |w, _| {
        w.run(
            RUN,
            ".github/workflows/pages.yml",
            "main",
            &sha('b'),
            "success",
        )
    });
}

#[test]
fn a_run_that_failed_is_not_trusted() {
    not_trusted("failedrun", |w, _| {
        w.run(
            RUN,
            ".github/workflows/pages.yml",
            "main",
            &sha('a'),
            "failure",
        )
    });
}

#[test]
fn a_log_url_on_another_host_is_not_trusted() {
    not_trusted("otherhost", |_, d| {
        d.log_url = "https://example.com/actions/runs/301".into()
    });
}

#[test]
fn a_run_id_with_letters_is_not_trusted() {
    not_trusted("letters", |_, d| {
        d.log_url = "https://github.com/sam/reading-list/actions/runs/30x1".into()
    });
}

#[test]
fn a_short_sha_is_not_trusted() {
    not_trusted("shortsha", |w, d| {
        d.sha = "aaaaaaa".into();
        w.run(
            RUN,
            ".github/workflows/pages.yml",
            "main",
            "aaaaaaa",
            "success",
        );
        w.pages_status("aaaaaaa", "succeed");
    });
}

#[test]
fn a_deployment_pages_did_not_finish_is_not_trusted() {
    not_trusted("pagesfailed", |w, _| {
        w.pages_status(&sha('a'), "deployment_failed")
    });
}

#[test]
fn a_hostile_digests_file_makes_the_run_unknown() {
    let d = digest('a');
    for (i, body) in [
        format!(r#"{{"reading-list":"{d}","reading-list":"{d}"}}"#),
        r#"{"reading-list":"sha256:zz"}"#.to_string(),
        format!(r#"{{"Reading/List":"{d}"}}"#),
        format!(r#"{{"reading-list":"{d}"}}{}"#, " ".repeat(64 << 10)),
    ]
    .iter()
    .enumerate()
    {
        let w = served(&format!("hostile{i}"), &d);
        w.run_digests(RUN, body);
        let a = w.status("reading-list");
        assert!(unknown(&a), "{body:.60}: {a:?}");
    }
}

#[test]
fn workflow_mode_publish_pushes_and_dispatches_nothing() {
    let dir_world = workflow_world("nopush-build");
    let dir = build(&dir_world.root.join("b"), &[("index.html", "<p>hi</p>")]);
    let d = sitesync_sdk::digest::digest_folder(&dir).unwrap().digest;
    let w = served("nopush", &d);
    w.tip_run(&sha('a'), Some((RUN, "completed", "success")));
    let a = w.publish("reading-list", &dir, Some(&digest('b')));
    assert!(ok(&a), "{a:?}");
    assert_eq!(
        get(&a, "host_id"),
        &Value::Str("sam:reading-list:workflow:reading-list".into())
    );
    let log = w.gh_log();
    for word in ["workflow run", "POST", "dispatch", "--input"] {
        assert!(!log.contains(word), "{word} in {log}");
    }
    assert!(
        git(&w.remote, &["for-each-ref"]).is_empty(),
        "nothing was pushed to the stand-in for GitHub"
    );
    // A folder that is not the planned build is refused before any wait.
    let a = w.publish_digest("reading-list", &dir, &digest('c'), None);
    assert!(error(&a).contains("not the planned"), "{a:?}");
}

#[test]
fn a_deployment_after_the_plan_stops_publish() {
    let dir = build(
        &workflow_world("after-build").root.join("b"),
        &[("index.html", "new")],
    );
    let w = served("after", &digest('e'));
    w.tip_run(&sha('f'), Some((302, "in_progress", "")));
    let a = w.publish("reading-list", &dir, Some(&digest('b')));
    let e = error(&a);
    assert!(e.contains("neither") && e.contains(&digest('e')), "{e}");
}

#[test]
fn a_failed_run_stops_publish() {
    let dir = build(
        &workflow_world("failed-build").root.join("b"),
        &[("index.html", "new")],
    );
    let w = served("failed", &digest('b'));
    w.tip_run(&sha('f'), Some((302, "completed", "failure")));
    let a = w.publish("reading-list", &dir, Some(&digest('b')));
    let e = error(&a);
    assert!(
        e.contains("did not succeed")
            && e.contains("https://github.com/sam/reading-list/actions/runs/302"),
        "{e}"
    );
}

#[test]
fn a_different_workflow_build_stops_publish() {
    let dir = build(
        &workflow_world("different-build").root.join("b"),
        &[("index.html", "new")],
    );
    let mine = sitesync_sdk::digest::digest_folder(&dir).unwrap().digest;
    let w = served("different", &digest('b'));
    w.tip_run(&sha('a'), Some((RUN, "completed", "success")));
    let a = w.publish("reading-list", &dir, Some(&digest('b')));
    let e = error(&a);
    assert!(
        e.contains(&digest('b')) && e.contains(&mine) && e.contains("local build differs"),
        "{e}"
    );
}

#[test]
fn a_digests_site_name_with_a_slash_is_refused() {
    let w = World::new("digests-slash");
    let dir = build(&w.root.join("b"), &[("index.html", "hi")]);
    for bad in ["reading/list", "../x", "Reading", ""] {
        let o = std::process::Command::new(adapter())
            .args(["digests", &format!("{bad}={}", dir.display())])
            .output()
            .unwrap();
        assert!(!o.status.success(), "{bad}");
        assert!(o.stdout.is_empty());
    }
}

#[test]
fn the_digests_command_matches_plan_and_leaves_out_nested_sites() {
    let w = World::new("digests");
    let site = build(
        &w.root.join("_site"),
        &[
            ("index.html", "home"),
            ("chat/index.html", "chat"),
            ("a/b.css", "x"),
        ],
    );
    let home_alone = build(
        &w.root.join("home"),
        &[("index.html", "home"), ("a/b.css", "x")],
    );
    let o = std::process::Command::new(adapter())
        .args([
            "digests",
            &format!("reading-list={}", site.display()),
            &format!("chat={}", site.join("chat").display()),
        ])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let want = format!(
        "{{\"chat\":\"{}\",\"reading-list\":\"{}\"}}\n",
        sitesync_sdk::digest::digest_folder(&site.join("chat"))
            .unwrap()
            .digest,
        sitesync_sdk::digest::digest_folder(&home_alone)
            .unwrap()
            .digest
    );
    assert_eq!(String::from_utf8_lossy(&o.stdout), want);
}
