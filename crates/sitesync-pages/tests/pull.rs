//! `pull` through a fake `gh` and a local repository holding the issue
//! forms. Each test name says what a reader's issue or a template tries and
//! what must happen.

mod common;
use common::*;
use sitesync_sdk::json::{self, Value};

fn rows(lines: &[Value]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| match get(l, "row") {
            Value::Null => None,
            r => Some(json::to_string(r)),
        })
        .collect()
}

fn world(name: &str) -> World {
    let w = World::new(name);
    w.push_main(&[
        (
            ".github/ISSUE_TEMPLATE/comment.yml",
            &form("reading-list", "comments"),
        ),
        (
            ".github/ISSUE_TEMPLATE/config.yml",
            "blank_issues_enabled: false\n",
        ),
        (
            ".github/ISSUE_TEMPLATE/other.yml",
            &form("reading-list", "ratings"),
        ),
    ]);
    w
}

#[test]
fn a_comment_sent_through_the_form_arrives_as_a_row() {
    let w = world("form");
    w.issues(
        &[vec![issue(
            7,
            &comment_body("dune", "Slow start, great end."),
        )]],
        None,
    );
    let (lines, _) = w.pull("reading-list", "comments", None);
    assert_eq!(
        rows(&lines),
        [
            r#"{"at":"2026-12-14T15:04:07Z","author":{"id":"1007","name":"reader7"},"fields":{"book":"dune","text":"Slow start, great end."},"id":"7"}"#
        ]
    );
    let last = lines.last().unwrap();
    assert!(ok(last));
    assert_eq!(get(last, "complete"), &Value::Bool(true));
    assert_eq!(get(last, "cursor"), &Value::Null);
    let log = w.gh_log();
    assert!(
        log.contains("labels=sitesync row,site:reading-list,collection:comments"),
        "{log}"
    );
    assert!(log.contains("state=all"), "{log}");
}

#[test]
fn every_page_is_read_with_a_cursor() {
    let w = world("pages");
    let first: Vec<String> = (1..=100)
        .map(|n| issue(n, &comment_body("dune", "x")))
        .collect();
    let second: Vec<String> = (101..=150)
        .map(|n| issue(n, &comment_body("dune", "y")))
        .collect();
    w.issues(&[first, second], None);
    let (one, _) = w.pull("reading-list", "comments", None);
    assert_eq!(rows(&one).len(), 100);
    let last = one.last().unwrap();
    assert_eq!(get(last, "cursor"), &Value::Str("2".into()));
    assert_eq!(get(last, "complete"), &Value::Null);
    let (two, _) = w.pull("reading-list", "comments", Some("2"));
    assert_eq!(rows(&two).len(), 50);
    assert_eq!(get(two.last().unwrap(), "complete"), &Value::Bool(true));
}

#[test]
fn an_issue_body_with_extra_headings_gives_no_row_and_others_still_do() {
    let w = world("extra");
    w.issues(
        &[vec![
            issue(
                1,
                "### Book\n\ndune\n\n### author\n\nsomeone else\n\n### Comment\n\nhi",
            ),
            issue(2, &comment_body("dune", "fine")),
        ]],
        None,
    );
    let (lines, err) = w.pull("reading-list", "comments", None);
    let r = rows(&lines);
    assert_eq!(r.len(), 1);
    assert!(r[0].contains(r#""id":"2""#));
    assert!(err.contains("#1"), "{err}");
}

#[test]
fn a_field_label_not_in_the_template_gives_no_row() {
    let w = world("label");
    w.issues(
        &[vec![issue(3, "### Book\n\ndune\n\n### Owner\n\nme")]],
        None,
    );
    let (lines, _) = w.pull("reading-list", "comments", None);
    assert!(rows(&lines).is_empty());
    assert!(ok(lines.last().unwrap()));
}

#[test]
fn control_characters_reach_the_core_which_skips_them() {
    // The adapter passes the text as it is; the core refuses a row with a
    // control character before it reaches git (see the core's tests).
    let w = world("control");
    w.issues(
        &[vec![issue(4, &comment_body("dune", "hi\u{1b}]8;;x\u{7}"))]],
        None,
    );
    let (lines, _) = w.pull("reading-list", "comments", None);
    assert!(rows(&lines)[0].contains("\\u001b"));
}

#[test]
fn a_template_outside_the_subset_stops_the_pull() {
    let w = World::new("subset");
    let bad = form("reading-list", "comments").replace("name: Comment", "name: &a Comment");
    w.push_main(&[(".github/ISSUE_TEMPLATE/comment.yml", &bad)]);
    w.issues(&[vec![]], None);
    let e = error(&w.pull("reading-list", "comments", None).0[0]);
    assert!(e.contains("comment.yml") && e.contains("line 1"), "{e}");
}

#[test]
fn no_template_or_two_templates_stop_the_pull() {
    let w = World::new("notemplate");
    w.push_main(&[(
        ".github/ISSUE_TEMPLATE/other.yml",
        &form("reading-list", "ratings"),
    )]);
    w.issues(&[vec![]], None);
    let e = error(&w.pull("reading-list", "comments", None).0[0]);
    assert!(e.contains("no issue form"), "{e}");
    let w = World::new("twotemplates");
    w.push_main(&[
        (
            ".github/ISSUE_TEMPLATE/a.yml",
            &form("reading-list", "comments"),
        ),
        (
            ".github/ISSUE_TEMPLATE/b.yaml",
            &form("reading-list", "comments"),
        ),
    ]);
    let e = error(&w.pull("reading-list", "comments", None).0[0]);
    assert!(e.contains("more than one"), "{e}");
}

#[test]
fn a_state_collection_is_refused() {
    let w = world("state");
    let a = w.last(r#"{"v":1,"op":"pull","site":"reading-list","copy":"pages","record":null,"collection":"ratings","kind":"state","cursor":null}"#);
    assert!(error(&a).contains("append"));
}

#[test]
fn a_cursor_the_adapter_did_not_give_is_refused() {
    let w = world("cursor");
    w.issues(&[vec![]], None);
    let e = error(&w.pull("reading-list", "comments", Some("../2")).0[0]);
    assert!(e.contains("cursor"), "{e}");
}

#[test]
fn a_collection_shaped_like_a_label_list_is_refused() {
    let w = world("labelinject");
    let a = w.last(r#"{"v":1,"op":"pull","site":"reading-list","copy":"pages","record":null,"collection":"comments,site:other","kind":"append","cursor":null}"#);
    assert!(error(&a).contains("collection"));
    assert_eq!(w.gh_log(), "", "gh never ran");
}

#[test]
fn a_failing_gh_answers_not_ok() {
    let w = world("ghfail");
    std::fs::write(w.home.join("gh-fail"), "").unwrap();
    let e = error(&w.pull("reading-list", "comments", None).0[0]);
    assert!(e.contains("HTTP 502"), "{e}");
}
