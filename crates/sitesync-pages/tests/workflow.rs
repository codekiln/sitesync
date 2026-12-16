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
    w.newest_success(RUN);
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
        log.contains("run download 301 --repo sam/reading-list --name sitesync-digests-1 "),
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
    w.newest_success(RUN);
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
fn not_trusted(name: &str, why: &str, edit: impl FnOnce(&World, &mut Dep)) {
    let w = workflow_world(name);
    w.pages_by_workflow();
    let mut dep = w.trusted(
        21,
        &sha('a'),
        RUN,
        &format!(r#"{{"reading-list":"{}"}}"#, digest('a')),
    );
    w.newest_success(RUN);
    edit(&w, &mut dep);
    w.deployments(&[dep]);
    let (lines, err) =
        w.ask(r#"{"v":1,"op":"status","site":"reading-list","copy":"pages","record":null}"#);
    let a = lines.last().unwrap();
    assert!(unknown(a), "{name}: {a:?}");
    assert!(err.contains(why), "{name}: expected {why:?} in {err}");
}

#[test]
fn a_deployment_attributed_to_the_pushing_person_is_trusted() {
    // GitHub names the person whose push started the run as the creator
    // of the deployment and its statuses, not github-actions[bot].
    let w = served("person", &digest('a'));
    let a = w.status("reading-list");
    assert_eq!(get(&a, "live"), &Value::Str(digest('a')), "{a:?}");
}

#[test]
fn a_hand_made_deployment_replaying_an_older_run_is_not_trusted() {
    // Someone with write access adds a deployment and a success status
    // that link run 301, a genuine run for the same commit, while Pages
    // serves the build of a newer run.
    not_trusted("replay", "not made while", |w, d| {
        d.created_at = "2026-12-14T12:00:00Z".into();
        w.newest_success(302);
    });
}

#[test]
fn a_deployment_made_after_its_run_ended_is_not_trusted() {
    not_trusted("after-run", "not made while", |_, d| {
        d.created_at = "2026-12-14T10:01:01Z".into()
    });
}

#[test]
fn a_deployment_made_before_its_run_started_is_not_trusted() {
    not_trusted("before-run", "not made while", |_, d| {
        d.created_at = "2026-12-14T09:59:59Z".into()
    });
}

#[test]
fn a_deployment_with_a_time_in_another_form_is_not_trusted() {
    not_trusted("time-form", "not made while", |_, d| {
        d.created_at = "2026-12-14 10:00:30".into()
    });
}

#[test]
fn a_deployment_linking_a_run_older_than_the_newest_success_is_not_trusted() {
    // Made during run 301, but run 302 succeeded since, so Pages may serve
    // 302's build while a later deployment by 302 was marked failed by hand.
    not_trusted("older-run", "not the newest successful run", |w, _| {
        w.newest_success(302)
    });
}

#[test]
fn a_success_status_set_after_its_run_ended_is_not_trusted() {
    // A real deployment of run 301, which Pages has since replaced, given a
    // fresh success status by hand.
    not_trusted("late-status", "success status was not set while", |_, d| {
        d.status_created_at = "2026-12-14T12:00:00Z".into()
    });
}

#[test]
fn an_older_run_run_again_after_the_served_one_is_not_trusted() {
    // Run 300 is older than 301, but someone ran it again after 301
    // started, so Pages may serve 300's build; its deployment can be
    // marked failed or deleted by hand.
    not_trusted("rerun", "run again after it", |w, _| {
        w.answer(
            NEWEST_SUCCESS,
            200,
            &runs_json(&[
                run_item(RUN, "success", 1, RUN_START),
                run_item(300, "success", 2, "2026-12-14T11:00:00Z"),
            ]),
        )
    });
}

#[test]
fn an_older_run_run_again_before_the_served_one_started_is_harmless() {
    let w = served("rerun-before", &digest('a'));
    w.answer(
        NEWEST_SUCCESS,
        200,
        &runs_json(&[
            run_item(RUN, "success", 1, RUN_START),
            run_item(300, "success", 2, "2026-12-14T09:00:00Z"),
        ]),
    );
    assert_eq!(
        get(&w.status("reading-list"), "live"),
        &Value::Str(digest('a'))
    );
}

#[test]
fn a_run_path_naming_the_default_branch_is_trusted() {
    let w = served("ref-path", &digest('a'));
    w.run(
        RUN,
        ".github/workflows/pages.yml@refs/heads/main",
        "main",
        &sha('a'),
        "success",
    );
    assert_eq!(
        get(&w.status("reading-list"), "live"),
        &Value::Str(digest('a'))
    );
    w.run(
        RUN,
        ".github/workflows/pages.yml@refs/heads/feature",
        "main",
        &sha('a'),
        "success",
    );
    assert!(unknown(&w.status("reading-list")));
}

#[test]
fn a_tag_named_like_the_default_branch_is_refused() {
    let w = served("tag", &digest('a'));
    w.answer(
        "repos/sam/reading-list/git/ref/tags/main",
        200,
        r#"{"ref":"refs/tags/main"}"#,
    );
    let a = w.status("reading-list");
    assert!(error(&a).contains("tag named main"), "{a:?}");
}

#[test]
fn a_log_url_with_a_job_is_trusted() {
    let w = workflow_world("job");
    w.pages_by_workflow();
    let mut dep = w.trusted(
        21,
        &sha('a'),
        RUN,
        &format!(r#"{{"reading-list":"{}"}}"#, digest('a')),
    );
    dep.log_url = "https://github.com/sam/reading-list/actions/runs/301/job/8812".into();
    assert!(dep.log_url.ends_with("/job/8812"));
    w.deployments(&[dep]);
    w.newest_success(RUN);
    assert_eq!(
        get(&w.status("reading-list"), "live"),
        &Value::Str(digest('a'))
    );
}

#[test]
fn a_log_url_with_another_suffix_is_not_trusted() {
    for (i, suffix) in [
        "/job/",
        "/job/88a",
        "/job/8812/x",
        "/jobs/8812",
        "/attempts/2",
        "/",
    ]
    .iter()
    .enumerate()
    {
        not_trusted(&format!("suffix{i}"), "does not link a run", |_, d| {
            d.log_url = format!("https://github.com/sam/reading-list/actions/runs/301{suffix}");
        });
    }
}

#[test]
fn a_run_of_another_workflow_is_not_trusted() {
    not_trusted("otherworkflow", "not a run of", |w, _| {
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
    not_trusted("otherbranch", "not on the default branch", |w, _| {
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
    not_trusted("othersha", "built another commit", |w, _| {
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
    not_trusted("failedrun", "did not succeed", |w, _| {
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
    not_trusted("otherhost", "does not link a run", |_, d| {
        d.log_url = "https://example.com/actions/runs/301".into()
    });
}

#[test]
fn a_run_id_with_letters_is_not_trusted() {
    not_trusted("letters", "does not link a run", |_, d| {
        d.log_url = "https://github.com/sam/reading-list/actions/runs/30x1".into()
    });
}

#[test]
fn a_short_sha_is_not_trusted() {
    not_trusted("shortsha", "40 hexadecimal", |w, d| {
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
    not_trusted("pagesfailed", "Pages does not report", |w, _| {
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
