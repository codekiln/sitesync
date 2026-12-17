//! `status` and `publish` against a local bare repository standing in for
//! GitHub. Each test name says what a branch or a request tries and what
//! must happen.

mod common;
use common::*;
use sitesync_sdk::json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn live(v: &Value) -> Option<String> {
    match get(v, "live") {
        Value::Str(s) => Some(s.clone()),
        _ => None,
    }
}

#[test]
fn a_branch_that_does_not_exist_yet_has_no_copy() {
    let w = World::new("nobranch");
    let s = w.status("chat");
    assert!(ok(&s), "{s:?}");
    assert_eq!(live(&s), None);
}

#[test]
fn publish_then_status_shows_the_build() {
    let w = World::new("publish");
    let b = build(
        &w.root.join("chat-build"),
        &[("index.html", "<p>chat</p>"), ("data/messages.jsonl", "")],
    );
    let d = sitesync_sdk::digest::digest_folder(&b).unwrap().digest;
    let p = w.publish("chat", &b, None);
    assert!(ok(&p), "{p:?}");
    assert_eq!(
        get(&p, "address"),
        &Value::Str("https://sam.github.io/reading-list/chat/".into())
    );
    assert_eq!(
        get(&p, "host_id"),
        &Value::Str("sam:reading-list:gh-pages:chat".into())
    );
    let s = w.status("chat");
    assert_eq!(live(&s).as_deref(), Some(d.as_str()));
    let files = w.branch_files();
    let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        names,
        [
            ".nojekyll",
            "chat/.sitesync-digest",
            "chat/data/messages.jsonl",
            "chat/index.html"
        ]
    );
    let author = git(&w.remote, &["log", "-1", "--format=%an <%ae>", "gh-pages"]);
    assert_eq!(
        author,
        "sitesync-pages <sitesync-pages@users.noreply.github.com>"
    );
}

#[test]
fn publishing_one_site_keeps_another() {
    let w = World::new("keep");
    let game = build(&w.root.join("g"), &[("index.html", "game")]);
    assert!(ok(&w.publish("game", &game, None)));
    let before: Vec<_> = w
        .branch_files()
        .into_iter()
        .filter(|(p, _)| p.starts_with("game/"))
        .collect();
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    let chat2 = build(&w.root.join("c2"), &[("index.html", "chat 2")]);
    let from = live(&w.status("chat")).unwrap();
    assert!(ok(&w.publish("chat", &chat2, Some(&from))));
    let after: Vec<_> = w
        .branch_files()
        .into_iter()
        .filter(|(p, _)| p.starts_with("game/"))
        .collect();
    assert_eq!(before, after);
    assert_eq!(
        git(&w.remote, &["rev-list", "--count", "gh-pages"]),
        "3",
        "each publish is one commit on top of the last, never forced"
    );
}

#[test]
fn publishing_the_root_keeps_the_sites_and_removes_its_own_old_files() {
    let w = World::new("root");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    let home = build(
        &w.root.join("h1"),
        &[
            ("index.html", "home"),
            ("old.html", "old"),
            ("shared/site.css", "a"),
        ],
    );
    let p = w.publish("home", &home, None);
    assert!(ok(&p), "{p:?}");
    assert_eq!(
        get(&p, "address"),
        &Value::Str("https://sam.github.io/reading-list/".into())
    );
    let from = live(&w.status("home")).unwrap();
    let home2 = build(
        &w.root.join("h2"),
        &[("index.html", "home 2"), ("shared/site.css", "b")],
    );
    assert!(ok(&w.publish("home", &home2, Some(&from))));
    let files = w.branch_files();
    let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        names,
        [
            ".nojekyll",
            ".sitesync-digest",
            ".sitesync-root",
            "chat/.sitesync-digest",
            "chat/index.html",
            "index.html",
            "shared/site.css"
        ]
    );
    assert!(
        files
            .iter()
            .any(|(p, t)| p == ".sitesync-root" && t == "index.html\nshared")
    );
    let d = sitesync_sdk::digest::digest_folder(&home2).unwrap().digest;
    assert_eq!(live(&w.status("home")).as_deref(), Some(d.as_str()));
}

#[test]
fn a_site_folder_without_its_marker_survives_a_root_publish() {
    let w = World::new("nomarker");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    w.edit_branch(|c| fs::remove_file(c.join("chat/.sitesync-digest")).unwrap());
    let home = build(&w.root.join("h"), &[("index.html", "home")]);
    assert!(ok(&w.publish("home", &home, None)));
    assert!(w.branch_files().iter().any(|(p, _)| p == "chat/index.html"));
}

#[test]
fn a_root_build_that_claims_a_site_folder_is_refused() {
    let w = World::new("rootclash");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    let tip = w.tip();
    let home = build(
        &w.root.join("h"),
        &[("index.html", "home"), ("chat/x.html", "mine")],
    );
    let e = error(&w.publish("home", &home, None));
    assert!(e.contains("did not write"), "{e}");
    assert_eq!(w.tip(), tip, "nothing was pushed");
}

#[test]
fn a_site_whose_folder_the_root_owns_is_refused() {
    let w = World::new("siteclash");
    let home = build(
        &w.root.join("h"),
        &[("index.html", "home"), ("shared/a.css", "a")],
    );
    assert!(ok(&w.publish("home", &home, None)));
    let shared = build(&w.root.join("s"), &[("index.html", "x")]);
    let e = error(&w.publish("shared", &shared, None));
    assert!(e.contains("owns"), "{e}");
}

#[test]
fn a_folder_sitesync_did_not_make_is_not_replaced() {
    let w = World::new("foreign");
    let game = build(&w.root.join("g"), &[("index.html", "game")]);
    assert!(ok(&w.publish("game", &game, None)));
    w.edit_branch(|c| {
        fs::create_dir_all(c.join("chat")).unwrap();
        fs::write(c.join("chat/notes.html"), "hand made").unwrap();
    });
    let tip = w.tip();
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    let e = error(&w.publish("chat", &chat, None));
    assert!(e.contains("did not make"), "{e}");
    assert_eq!(w.tip(), tip);
}

#[test]
fn a_marker_with_a_bad_digest_stops_status() {
    let w = World::new("badmarker");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    w.edit_branch(|c| fs::write(c.join("chat/.sitesync-digest"), "sha256:zz\n").unwrap());
    let e = error(&w.status("chat"));
    assert!(e.contains("chat/.sitesync-digest"), "{e}");
}

#[test]
fn a_file_changed_by_hand_shows_as_another_digest() {
    let w = World::new("handedit");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    let before = live(&w.status("chat")).unwrap();
    w.edit_branch(|c| fs::write(c.join("chat/index.html"), "defaced").unwrap());
    let after = live(&w.status("chat")).unwrap();
    assert_ne!(before, after);
}

#[test]
fn someone_published_after_the_plan() {
    let w = World::new("stale");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    let planned = live(&w.status("chat"));
    assert!(ok(&w.publish("chat", &chat, planned.as_deref())));
    let tip = w.tip();
    let chat2 = build(&w.root.join("c2"), &[("index.html", "chat 2")]);
    let e = error(&w.publish("chat", &chat2, planned.as_deref()));
    assert!(e.contains("run plan again"), "{e}");
    assert_eq!(w.tip(), tip);
}

#[test]
fn a_staging_folder_that_differs_from_the_digest_is_refused() {
    let w = World::new("staged");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    let wrong = format!("sha256:{}", "0".repeat(64));
    let e = error(&w.publish_digest("chat", &chat, &wrong, None));
    assert!(e.contains("nothing was published"), "{e}");
    assert_eq!(
        git(&w.remote, &["branch", "--list", "gh-pages"]),
        "",
        "no branch was made"
    );
}

#[test]
fn a_build_holding_a_marker_or_a_link_is_refused() {
    let w = World::new("badbuild");
    let b = build(
        &w.root.join("b"),
        &[("index.html", "x"), ("sub/.sitesync-digest", "x")],
    );
    error(&w.publish("chat", &b, None));
    let h = build(
        &w.root.join("h"),
        &[("index.html", "x"), ("CNAME", "books.example")],
    );
    error(&w.publish("home", &h, None));
    let l = build(&w.root.join("l"), &[("index.html", "x")]);
    std::os::unix::fs::symlink("/etc/passwd", l.join("passwd")).unwrap();
    let any = format!("sha256:{}", "1".repeat(64));
    let e = error(&w.publish_digest("chat", &l, &any, None));
    assert!(e.contains("symbolic link"), "{e}");
}

#[test]
fn a_link_on_the_branch_stops_status() {
    let w = World::new("branchlink");
    let chat = build(&w.root.join("c"), &[("index.html", "chat")]);
    assert!(ok(&w.publish("chat", &chat, None)));
    w.edit_branch(|c| std::os::unix::fs::symlink("/etc/passwd", c.join("chat/p")).unwrap());
    let e = error(&w.status("chat"));
    assert!(e.contains("link"), "{e}");
}

#[test]
fn a_cname_written_by_github_is_kept() {
    let w = World::new("cname");
    let home = build(&w.root.join("h"), &[("index.html", "home")]);
    assert!(ok(&w.publish("home", &home, None)));
    w.edit_branch(|c| fs::write(c.join("CNAME"), "books.example\n").unwrap());
    let from = live(&w.status("home")).unwrap();
    let home2 = build(&w.root.join("h2"), &[("index.html", "home 2")]);
    assert!(ok(&w.publish("home", &home2, Some(&from))));
    assert!(w.branch_files().iter().any(|(p, _)| p == "CNAME"));
}

#[test]
fn an_unreachable_repository_answers_not_ok() {
    let mut w = World::new("unreachable");
    w.extra.push((
        "SITESYNC_PAGES_REMOTE".into(),
        w.root.join("missing.git").display().to_string(),
    ));
    let e = error(&w.status("chat"));
    assert!(e.contains("cannot reach"), "{e}");
}

#[test]
fn a_work_folder_others_can_write_is_refused() {
    let w = World::new("openwork");
    fs::create_dir_all(&w.work).unwrap();
    fs::set_permissions(&w.work, fs::Permissions::from_mode(0o777)).unwrap();
    let e = error(&w.status("chat"));
    assert!(e.contains("other than its owner"), "{e}");
}

#[test]
fn a_work_folder_that_is_a_link_is_refused() {
    let w = World::new("linkwork");
    let real = w.root.join("real");
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, &w.work).unwrap();
    let e = error(&w.status("chat"));
    assert!(e.contains("symbolic link"), "{e}");
}

#[test]
fn a_build_over_64_mib_publishes_and_reads_back_in_two_batches() {
    let w = World::new("large");
    let big = "a".repeat(40 << 20);
    let other = "b".repeat(30 << 20);
    let b = build(
        &w.root.join("large-build"),
        &[
            ("index.html", "<p>large</p>"),
            ("big.bin", &big),
            ("other.bin", &other),
        ],
    );
    let d = sitesync_sdk::digest::digest_folder(&b).unwrap().digest;
    let p = w.publish("large", &b, None);
    assert!(ok(&p), "{p:?}");
    assert_eq!(live(&w.status("large")).as_deref(), Some(d.as_str()));
}
