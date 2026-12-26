//! The restore planner, from git's rows and one list read. Each test name
//! says what the host or git holds and what the plan must do.

use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::{self, Manifest};
use sitesync_sdk::merge::{self, Row};
use sitesync_sdk::protocol::{Op, read_answer};
use sitesync_sdk::publish::RestoreStep;
use sitesync_sdk::record::Record;
use sitesync_sdk::restore::{self, Decision, ListRead, Plan};

const IMG: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png";

fn manifest() -> Manifest {
    let text = r#"{"site":"t","copies":["claude","claude-team","chatgpt"],"collections":{
        "messages":{"kind":"append","reach":"git","fields":{"message":{"type":"text","max":200}},"on":{"claude":"write","claude-team":"write","chatgpt":"write"}},
        "photos":{"kind":"append","reach":"git","fields":{"image":{"type":"image","max_bytes":100000}},"on":{"claude":"write","claude-team":"write","chatgpt":"write"}},
        "reactions":{"kind":"state","reach":"git","target":"message_id","fields":{"message_id":{"type":"text","max":100},"emoji":{"type":"text","max":10}},"on":{"claude":"write","claude-team":"write","chatgpt":"write"}},
        "drafts":{"kind":"append","reach":"host","fields":{"message":{"type":"text","max":200}},"on":{"claude":"write","claude-team":"write","chatgpt":"write"}}}}"#;
    manifest::parse(&json::parse(text, json::LIMITS).unwrap()).unwrap()
}

fn rows(lines: &[&str]) -> Vec<Row> {
    merge::read_rows(&lines.join("\n")).unwrap()
}

fn msg(host: &str, hid: &str, author: &str) -> String {
    format!(
        r#"{{"author_id":"{author}","host":"{host}","host_id":"{hid}","id":"{host}:{hid}","message":"hi {hid}"}}"#
    )
}

fn host_msg(hid: &str, author: &str) -> Value {
    json::parse(
        &format!(r#"{{"id":"{hid}","author_id":"{author}","message":"hi {hid}"}}"#),
        json::LIMITS,
    )
    .unwrap()
}

fn read(rows: Vec<Value>, lists: &[&str]) -> ListRead {
    ListRead {
        rows,
        lists: lists.iter().map(|a| a.to_string()).collect(),
        complete: true,
    }
}

fn plan(git: &[Row], col: &str, copy: &str, r: &ListRead) -> Decision {
    let m = manifest();
    restore::plan(git, &m.collections[col], copy, r).unwrap()
}

fn planned(d: Decision) -> Plan {
    match d {
        Decision::Restore(p) => p,
        Decision::Skip(why) => panic!("skipped: {why}"),
    }
}

fn ids(p: &Plan) -> Vec<&str> {
    p.rows
        .iter()
        .map(|r| match r.get("id") {
            Some(Value::Str(s)) => s.as_str(),
            _ => "",
        })
        .collect()
}

fn skip(d: Decision) -> String {
    match d {
        Decision::Skip(why) => why,
        Decision::Restore(p) => panic!("planned {p:?}"),
    }
}

#[test]
fn restore_lists_only_missing_rows_of_that_copy() {
    let git = rows(&[
        &msg("claude", "r1-m1", "r1"),
        &msg("claude", "r1-m2", "r1"),
        &msg("claude", "r2-m1", "r2"),
    ]);
    // The host holds r1's whole list; r2's list is gone.
    let r = read(
        vec![host_msg("r1-m1", "r1"), host_msg("r1-m2", "r1")],
        &["r1"],
    );
    let p = planned(plan(&git, "messages", "claude", &r));
    assert_eq!(ids(&p), ["claude:r2-m1"]);
    assert_eq!(p.held, ["claude:r1-m1", "claude:r1-m2"]);
    assert_eq!(p.rows[0], git[2], "a planned row is git's row unchanged");
}

#[test]
fn restore_of_a_cleared_database_plans_every_row() {
    let git = rows(&[
        &msg("claude", "r1-m1", "r1"),
        &msg("claude", "r1-m2", "r1"),
        &msg("claude", "r2-m1", "r2"),
    ]);
    let p = planned(plan(&git, "messages", "claude", &read(vec![], &[])));
    assert_eq!(p.rows.len(), 3);
    assert!(p.held.is_empty() && p.lists.is_empty());
}

#[test]
fn restore_never_sends_git_or_other_host_rows() {
    let git = rows(&[
        &msg("chatgpt", "r1-m1", "r1"),
        &msg("claude", "r1-m1", "r1"),
        &msg("git", "g1", "r1"),
    ]);
    let p = planned(plan(&git, "messages", "claude", &read(vec![], &[])));
    assert_eq!(ids(&p), ["claude:r1-m1"]);
}

#[test]
fn restore_of_one_copy_leaves_another_copy_on_the_same_adapter() {
    let git = rows(&[
        &msg("claude", "r1-m1", "r1"),
        &msg("claude-team", "r1-m1", "r1"),
        &msg("claude-team", "r2-m1", "r2"),
    ]);
    let p = planned(plan(&git, "messages", "claude-team", &read(vec![], &[])));
    assert_eq!(ids(&p), ["claude-team:r1-m1", "claude-team:r2-m1"]);
}

#[test]
fn restore_never_adds_to_a_list_that_exists() {
    let git = rows(&[&msg("claude", "r1-m1", "r1"), &msg("claude", "r1-m2", "r1")]);
    // The reader deleted m2; their list still holds m1.
    let r = read(vec![host_msg("r1-m1", "r1")], &["r1"]);
    let p = planned(plan(&git, "messages", "claude", &r));
    assert!(p.rows.is_empty());
    assert_eq!(p.readers_left_out, 1);
}

#[test]
fn restore_never_refills_an_emptied_list() {
    let git = rows(&[&msg("claude", "r1-m1", "r1"), &msg("claude", "r2-m1", "r2")]);
    // r1 emptied their list; r2 has no list.
    let p = planned(plan(&git, "messages", "claude", &read(vec![], &["r1"])));
    assert_eq!(ids(&p), ["claude:r2-m1"]);
    assert_eq!(p.readers_left_out, 1);
}

#[test]
fn restore_needs_a_complete_read() {
    let git = rows(&[&msg("claude", "r1-m1", "r1")]);
    let mut r = read(vec![], &[]);
    r.complete = false;
    assert!(skip(plan(&git, "messages", "claude", &r)).contains("not complete"));
    // A host row with no list line for its author makes the read incomplete.
    let r = read(vec![host_msg("r1-m1", "r1")], &[]);
    assert!(skip(plan(&git, "messages", "claude", &r)).contains("without a list line"));
    // So does a row the merge's field checks would skip.
    let long = json::parse(
        &format!(
            r#"{{"id":"r1-m9","author_id":"r1","message":"{}"}}"#,
            "x".repeat(300)
        ),
        json::LIMITS,
    )
    .unwrap();
    let r = read(vec![long], &["r1"]);
    assert!(skip(plan(&git, "messages", "claude", &r)).contains("a pull would skip"));
    // And a row without an id.
    let r = read(
        vec![json::parse(r#"{"author_id":"r1"}"#, json::LIMITS).unwrap()],
        &["r1"],
    );
    assert!(skip(plan(&git, "messages", "claude", &r)).contains("usable id"));
}

#[test]
fn restore_waits_for_a_pull_when_host_has_new_rows() {
    let git = rows(&[&msg("claude", "r1-m1", "r1"), &msg("claude", "r2-m1", "r2")]);
    let r = read(
        vec![host_msg("r1-m1", "r1"), host_msg("r1-m2", "r1")],
        &["r1"],
    );
    assert!(skip(plan(&git, "messages", "claude", &r)).contains("pull first"));
}

#[test]
fn restore_waits_when_host_row_differs_from_git() {
    let git = rows(&[&msg("claude", "r1-m1", "r1"), &msg("claude", "r2-m1", "r2")]);
    let edited = json::parse(
        r#"{"id":"r1-m1","author_id":"r1","message":"changed"}"#,
        json::LIMITS,
    )
    .unwrap();
    let r = read(vec![edited], &["r1"]);
    assert!(skip(plan(&git, "messages", "claude", &r)).contains("other fields"));
}

#[test]
fn restore_waits_for_a_pull_when_host_holds_an_upload_ref() {
    let git_row = format!(
        r#"{{"author_id":"r1","host":"claude","host_id":"r1-p1","id":"claude:r1-p1","image":"{IMG}"}}"#
    );
    let git = rows(&[&git_row]);
    let host = json::parse(
        r#"{"id":"r1-p1","author_id":"r1","image":"upload-ref-0001"}"#,
        json::LIMITS,
    )
    .unwrap();
    let why = skip(plan(&git, "photos", "claude", &read(vec![host], &["r1"])));
    assert!(
        why.contains("upload") && why.contains("pull first"),
        "{why}"
    );
}

#[test]
fn restore_plans_image_rows_by_file_name() {
    let git_row = format!(
        r#"{{"author_id":"r1","host":"claude","host_id":"r1-p1","id":"claude:r1-p1","image":"{IMG}"}}"#
    );
    let git = rows(&[&git_row]);
    let p = planned(plan(&git, "photos", "claude", &read(vec![], &[])));
    assert_eq!(p.rows[0].get("image"), Some(&Value::Str(IMG.into())));
    // A host row holding the same file name counts as held.
    let host = json::parse(
        &format!(r#"{{"id":"r1-p1","author_id":"r1","image":"{IMG}"}}"#),
        json::LIMITS,
    )
    .unwrap();
    let p = planned(plan(&git, "photos", "claude", &read(vec![host], &["r1"])));
    assert!(p.rows.is_empty());
    assert_eq!(p.held, ["claude:r1-p1"]);
}

#[test]
fn restore_skips_state_collection_host_partly_holds() {
    let reaction = |hid: &str| {
        format!(
            r#"{{"author_id":"r1","emoji":"+1","host":"claude","host_id":"{hid}","id":"claude:{hid}","message_id":"m{hid}"}}"#
        )
    };
    let git: Vec<Row> = rows(&[&reaction("1"), &reaction("2"), &reaction("3")]);
    let host = json::parse(
        r#"{"id":"1","author_id":"r1","emoji":"+1","message_id":"m1"}"#,
        json::LIMITS,
    )
    .unwrap();
    let why = skip(plan(
        &git,
        "reactions",
        "claude",
        &read(vec![host], &["r1"]),
    ));
    assert!(why.contains("still holds 1 rows"), "{why}");
    let p = planned(plan(&git, "reactions", "claude", &read(vec![], &[])));
    assert_eq!(p.rows.len(), 3);
}

#[test]
fn restore_leaves_out_rows_without_author_id() {
    let git = rows(&[
        r#"{"host":"claude","host_id":"m7","id":"claude:m7","message":"hi"}"#,
        r#"{"author_id":"../admin","host":"claude","host_id":"m8","id":"claude:m8","message":"hi"}"#,
        &msg("claude", "r1-m1", "r1"),
    ]);
    let p = planned(plan(&git, "messages", "claude", &read(vec![], &[])));
    assert_eq!(ids(&p), ["claude:r1-m1"]);
    assert_eq!(p.no_author, 2);
}

#[test]
fn repeated_list_author_in_a_restore_read_is_refused() {
    let m = manifest();
    let r = read(vec![], &["r1", "r1"]);
    assert!(restore::plan(&[], &m.collections["messages"], "claude", &r).is_err());
}

#[test]
fn restore_of_host_only_collection_or_git_is_refused() {
    let m = manifest();
    let r = read(vec![], &[]);
    assert!(restore::plan(&[], &m.collections["drafts"], "claude", &r).is_err());
    assert!(restore::plan(&[], &m.collections["messages"], "git", &r).is_err());
}

#[test]
fn restore_digest_covers_held_rows_and_list_authors() {
    let git = rows(&[&msg("claude", "r1-m1", "r1"), &msg("claude", "r2-m1", "r2")]);
    let a = planned(plan(
        &git,
        "messages",
        "claude",
        &read(vec![host_msg("r1-m1", "r1")], &["r1"]),
    ));
    let b = planned(plan(
        &git,
        "messages",
        "claude",
        &read(vec![host_msg("r1-m1", "r1")], &["r1", "r3"]),
    ));
    let c = planned(plan(&git, "messages", "claude", &read(vec![], &["r1"])));
    assert_ne!(a.digest, b.digest, "a new empty list changes the digest");
    assert_ne!(a.digest, c.digest, "a held row changes the digest");
    let again = planned(plan(
        &git,
        "messages",
        "claude",
        &read(vec![host_msg("r1-m1", "r1")], &["r1"]),
    ));
    assert_eq!(a.digest, again.digest);
}

// The restore request and its answer.

fn step(collection: &str, git: &[String]) -> RestoreStep {
    let refs: Vec<&str> = git.iter().map(String::as_str).collect();
    RestoreStep {
        copy: "claude".into(),
        adapter: "sitesync-claude".into(),
        collection: collection.into(),
        address: "https://example.invalid/artifact/fake-1".into(),
        host_id: "fake-1".into(),
        digest: format!("sha256:{}", "0".repeat(64)),
        held: Vec::new(),
        lists: Vec::new(),
        rows: rows(&refs),
    }
}

fn record(copy: &str) -> Record {
    Record {
        site: "t".into(),
        copy: copy.into(),
        address: "https://example.invalid/artifact/fake-1".into(),
        host_id: "fake-1".into(),
        digest: format!("sha256:{}", "1".repeat(64)),
        commit: "2".repeat(40),
        data_commit: None,
    }
}

fn twelve() -> RestoreStep {
    let git: Vec<String> = (1..=12)
        .map(|n| msg("claude", &format!("m{n:02}"), "ann"))
        .collect();
    step("messages", &git)
}

#[test]
fn restore_answer_with_wrong_count_is_refused() {
    let s = twelve();
    let short = read_answer(Op::Restore, b"{\"ok\":true,\"restored\":11}\n").unwrap();
    let e = s.check_answer(&short).unwrap_err();
    assert!(e.contains("11 of the 12"), "{e}");
    let over = read_answer(Op::Restore, b"{\"ok\":true,\"restored\":13}\n").unwrap();
    assert!(s.check_answer(&over).is_err());
    let exact = read_answer(Op::Restore, b"{\"ok\":true,\"restored\":12}\n").unwrap();
    assert!(s.check_answer(&exact).is_ok());
}

#[test]
fn restore_answer_that_failed_is_refused() {
    let failed = read_answer(Op::Restore, b"{\"ok\":false,\"error\":\"no\"}\n").unwrap();
    assert!(twelve().check_answer(&failed).is_err());
}

#[test]
fn restore_answer_with_a_negative_count_is_refused() {
    assert!(read_answer(Op::Restore, b"{\"ok\":true,\"restored\":-12}\n").is_err());
}

#[test]
fn restore_request_carries_rows_exactly_as_git_holds_them() {
    let s = twelve();
    let r = s.request("t", &record("claude")).unwrap();
    let Value::Obj(o) = &r else { panic!() };
    let keys: Vec<&str> = o.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "collection",
            "copy",
            "key",
            "op",
            "record",
            "rows",
            "site",
            "v"
        ]
    );
    assert_eq!(o["op"], Value::Str("restore".into()));
    assert_eq!(o["collection"], Value::Str("messages".into()));
    assert_eq!(o["key"], Value::Str(s.key()));
    let Value::Arr(sent) = &o["rows"] else {
        panic!()
    };
    let sent: Vec<Value> = sent.clone();
    let git: Vec<Value> = s.rows.iter().map(|r| Value::Obj(r.clone())).collect();
    assert_eq!(sent, git);
}

#[test]
fn restore_request_with_another_copys_record_is_refused() {
    assert!(twelve().request("t", &record("claude-team")).is_err());
    assert!(twelve().request("other", &record("claude")).is_err());
}

#[test]
fn restore_keys_differ_between_collections_of_an_empty_host() {
    let a = step("messages", &[msg("claude", "m1", "ann")]);
    let b = step("drafts", &[msg("claude", "m1", "ann")]);
    assert_eq!(a.digest, b.digest);
    assert_ne!(a.key(), b.key());
    assert!(a.key().starts_with("sha256:") && a.key().len() == 71);
    let mut c = a.clone();
    c.rows[0].insert("message".into(), Value::Str("edited".into()));
    assert_ne!(a.key(), c.key());
}

fn tombstone(host: &str, hid: &str) -> String {
    format!(r#"{{"host":"{host}","host_id":"{hid}","id":"{host}:{hid}","removed":true}}"#)
}

/// The requirement "A tombstoned row never comes back": git holds 3
/// messages and a tombstone for a fourth, the host holds none, and the plan
/// holds the 3 rows and not the fourth.
#[test]
fn restore_never_sends_a_removed_row() {
    let git = rows(&[
        &msg("claude", "r1-m1", "r1"),
        &tombstone("claude", "r1-m2"),
        &msg("claude", "r2-m1", "r2"),
        &msg("claude", "r3-m1", "r3"),
    ]);
    let p = planned(plan(&git, "messages", "claude", &read(vec![], &[])));
    assert_eq!(
        ids(&p),
        vec!["claude:r1-m1", "claude:r2-m1", "claude:r3-m1"]
    );
    assert_eq!(p.no_author, 0);
}

/// A host row whose id has a tombstone counts as a row git holds, so it
/// stops neither the restore of the other rows nor, in a state
/// collection, the rule that the host holds none.
#[test]
fn tombstone_does_not_stop_the_restore_of_other_rows() {
    let git = rows(&[
        &msg("claude", "r1-m1", "r1"),
        &tombstone("claude", "r2-m9"),
        &msg("claude", "r3-m1", "r3"),
    ]);
    // The host still holds the removed row, with no list line for its author.
    let p = planned(plan(
        &git,
        "messages",
        "claude",
        &read(vec![host_msg("r2-m9", "r2")], &[]),
    ));
    assert_eq!(ids(&p), vec!["claude:r1-m1", "claude:r3-m1"]);
    assert_eq!(p.held, vec!["claude:r2-m9".to_string()]);

    let reaction = |hid: &str, author: &str| {
        format!(
            r#"{{"author_id":"{author}","emoji":"+1","host":"claude","host_id":"{hid}","id":"claude:{hid}","message_id":"git:m1"}}"#
        )
    };
    let git = rows(&[&reaction("r1-x1", "r1"), &tombstone("claude", "r2-x1")]);
    let host_row = json::parse(
        r#"{"id":"r2-x1","author_id":"r2","emoji":"+1","message_id":"git:m1"}"#,
        json::LIMITS,
    )
    .unwrap();
    let p = planned(plan(
        &git,
        "reactions",
        "claude",
        &read(vec![host_row], &[]),
    ));
    assert_eq!(ids(&p), vec!["claude:r1-x1"]);
}

/// In a collection that declares a field named `removed`, `"removed": true`
/// is a value: the row is restored like any other.
#[test]
fn legacy_removed_field_rows_are_restored() {
    let text = r#"{"site":"t","copies":["claude"],"collections":{"todos":{"kind":"append","reach":"git","fields":{"title":{"type":"text"},"removed":{"type":"bool"}},"on":{"claude":"write"}}}}"#;
    let m = manifest::parse(&json::parse(text, json::LIMITS).unwrap()).unwrap();
    let git = rows(&[
        r#"{"author_id":"r1","host":"claude","host_id":"r1-t1","id":"claude:r1-t1","removed":true,"title":"a"}"#,
        r#"{"author_id":"r2","host":"claude","host_id":"r2-t1","id":"claude:r2-t1","removed":false,"title":"b"}"#,
    ]);
    let p = planned(
        restore::plan(&git, &m.collections["todos"], "claude", &read(vec![], &[])).unwrap(),
    );
    assert_eq!(ids(&p), vec!["claude:r1-t1", "claude:r2-t1"]);
}

#[test]
fn restore_request_carries_the_schema_only_when_given() {
    let s = twelve();
    let with = s
        .request_rows("t", &record("claude"), &s.rows, Some(2))
        .unwrap();
    let Value::Obj(o) = &with else { panic!() };
    assert_eq!(o["schema"], Value::Int(2));
    assert_eq!(o["key"], Value::Str(s.key()));
    let without = s
        .request_rows("t", &record("claude"), &s.rows, None)
        .unwrap();
    let Value::Obj(o) = &without else { panic!() };
    assert!(!o.contains_key("schema"));
}
