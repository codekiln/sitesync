//! Cleaning a pulled row. Each test name says what a row tries and what
//! must happen.

use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::{self, Manifest};
use sitesync_sdk::merge::{self, Row};

fn manifest(fields: &str) -> Manifest {
    let text = format!(
        r#"{{"site":"t","copies":["claude"],"collections":{{"notes":{{"kind":"append","reach":"git","fields":{fields},"on":{{"claude":"write"}}}}}}}}"#
    );
    manifest::parse(&json::parse(&text, json::LIMITS).unwrap()).unwrap()
}

fn row(pairs: &[(&str, &str)]) -> Row {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), Value::Str(v.to_string())))
        .collect()
}

#[test]
fn a_message_at_its_maximum_holding_an_email_is_refused_rather_than_stored_past_it() {
    let m = manifest(r#"{"message":{"type":"text","max":2000}}"#);
    let col = &m.collections["notes"];
    let message = format!("{} a@b.co", "x".repeat(1993));
    assert_eq!(message.chars().count(), 2000);
    let e = merge::clean(&row(&[("message", &message)]), col).unwrap_err();
    assert_eq!(e, "message is longer than 2000");
}

#[test]
fn a_text_the_mask_keeps_within_its_maximum_is_stored_masked_and_cleans_again_unchanged() {
    let m = manifest(r#"{"message":{"type":"text","max":2000}}"#);
    let col = &m.collections["notes"];
    let message = format!("{} a@b.co", "x".repeat(1984));
    let c = merge::clean(&row(&[("message", &message)]), col).unwrap();
    let Some(Value::Str(stored)) = c.get("message") else {
        panic!("no message");
    };
    assert_eq!(stored.chars().count(), 2000);
    assert!(stored.ends_with("[email removed]"));
    assert_eq!(merge::clean(&c, col).unwrap(), c);
}

#[test]
fn a_text_that_matches_its_pattern_only_before_the_mask_is_refused() {
    let m = manifest(r#"{"handle":{"type":"text","pattern":"[a-z@.]{1,40}"}}"#);
    let col = &m.collections["notes"];
    let e = merge::clean(&row(&[("handle", "a@b.co")]), col).unwrap_err();
    assert!(e.starts_with("handle does not match"), "{e}");
}

/// The row-merge requirement "The core stamps the origin": a pull from one
/// host leaves rows written in git and every other host's rows unchanged,
/// even a row whose id on its own host is the same as a pulled row's.
#[test]
fn a_complete_pull_from_one_host_keeps_git_rows_and_another_hosts_row_with_the_same_id() {
    let text = r#"{"site":"t","copies":["claude","chatgpt"],"collections":{"marks":{"kind":"state","reach":"git","fields":{"mark":{"type":"text","max":40}},"on":{"claude":"write","chatgpt":"write"}}}}"#;
    let m = manifest::parse(&json::parse(text, json::LIMITS).unwrap()).unwrap();
    let col = &m.collections["marks"];
    let git_row = r#"{"host":"git","host_id":"r1","id":"git:r1","mark":"from git"}"#;
    let chatgpt_row =
        r#"{"host":"chatgpt","host_id":"r1","id":"chatgpt:r1","mark":"from chatgpt"}"#;
    let claude_row = r#"{"host":"claude","host_id":"r1","id":"claude:r1","mark":"old"}"#;
    let existing = merge::read_rows(&format!("{git_row}\n{chatgpt_row}\n{claude_row}\n")).unwrap();
    let input = [json::parse(r#"{"id":"r1","mark":"new"}"#, json::LIMITS).unwrap()];
    let pull = merge::Pull {
        col,
        host: "claude",
        complete: true,
        allow_removal: false,
    };
    let out = merge::merge(existing, &input, &pull).unwrap();
    assert_eq!(out.changed, vec!["claude:r1".to_string()]);
    assert!(out.new.is_empty() && out.removed.is_empty());
    let written = merge::write_rows(&out.rows);
    let lines: Vec<&str> = written.lines().collect();
    assert_eq!(lines.len(), 3, "{written}");
    assert!(lines.contains(&git_row), "{written}");
    assert!(lines.contains(&chatgpt_row), "{written}");
    assert!(
        lines.contains(&r#"{"host":"claude","host_id":"r1","id":"claude:r1","mark":"new"}"#),
        "{written}"
    );
}

/// The row-merge requirement "An author id is one plain name": a pulled
/// author id that could name another path or document is dropped, and the
/// row is kept without it.
#[test]
fn author_id_shaped_like_a_path_is_dropped() {
    let m = manifest(r#"{"message":{"type":"text","max":200}}"#);
    let col = &m.collections["notes"];
    let long = "a".repeat(129);
    for bad in [
        "../admin",
        "readers/u_a",
        "u_a/../u_b",
        "u a",
        "u.a",
        "u_a\u{202e}",
        "ü",
        long.as_str(),
    ] {
        let input = [Value::Obj(row(&[
            ("id", "m1"),
            ("message", "hello"),
            ("author_id", bad),
            ("author_name", "Imani"),
        ]))];
        let pull = merge::Pull {
            col,
            host: "claude",
            complete: false,
            allow_removal: false,
        };
        let out = merge::merge(Vec::new(), &input, &pull).unwrap();
        assert_eq!(out.rows.len(), 1, "{bad:?}");
        let r = &out.rows[0];
        assert!(!r.contains_key("author_id"), "{bad:?}: {r:?}");
        assert_eq!(r.get("message"), Some(&Value::Str("hello".into())));
        assert_eq!(r.get("author_name"), Some(&Value::Str("Imani".into())));
    }
}

#[test]
fn author_id_that_follows_the_rule_is_kept() {
    let m = manifest(r#"{"message":{"type":"text","max":200}}"#);
    let col = &m.collections["notes"];
    let longest = "a".repeat(128);
    for good in ["u_a", "U-9", longest.as_str()] {
        let c = merge::clean(&row(&[("message", "hi"), ("author_id", good)]), col).unwrap();
        assert_eq!(
            c.get("author_id"),
            Some(&Value::Str(good.into())),
            "{good:?}"
        );
        assert_eq!(merge::clean(&c, col).unwrap(), c);
    }
}

/// The row-merge requirement "A skipped row does not remove a state row":
/// git's row stays for every skipped host id, even when the host sends a
/// row with that id, and the removal guard counts only rows the read
/// really removes, so a read whose every row was skipped removes nothing.
#[test]
fn skipped_state_row_keeps_git_row_and_is_not_counted_as_removed() {
    let text = r#"{"site":"t","copies":["claude"],"collections":{"marks":{"kind":"state","reach":"git","fields":{"mark":{"type":"text","max":40}},"on":{"claude":"write"}}}}"#;
    let m = manifest::parse(&json::parse(text, json::LIMITS).unwrap()).unwrap();
    let col = &m.collections["marks"];
    let rows = [
        r#"{"host":"claude","host_id":"a1","id":"claude:a1","mark":"old"}"#,
        r#"{"host":"claude","host_id":"a2","id":"claude:a2","mark":"old"}"#,
        r#"{"host":"claude","host_id":"a3","id":"claude:a3","mark":"old"}"#,
    ];
    let existing = || merge::read_rows(&(rows.join("\n") + "\n")).unwrap();
    let pull = merge::Pull {
        col,
        host: "claude",
        complete: true,
        allow_removal: false,
    };
    let keep = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect();
    let input = [
        json::parse(r#"{"id":"a1","mark":"new"}"#, json::LIMITS).unwrap(),
        json::parse(r#"{"id":"a2","mark":"new"}"#, json::LIMITS).unwrap(),
    ];
    let out = merge::merge_keeping(existing(), &input, &pull, &keep(&["a2", "a3"])).unwrap();
    assert_eq!(out.changed, vec!["claude:a1".to_string()]);
    assert!(out.removed.is_empty(), "{:?}", out.removed);
    let written = merge::write_rows(&out.rows);
    assert!(
        written.contains(rows[1]) && written.contains(rows[2]),
        "{written}"
    );
    // Every row skipped: an empty read that removes nothing passes.
    let out = merge::merge_keeping(existing(), &[], &pull, &keep(&["a1", "a2", "a3"])).unwrap();
    assert!(out.removed.is_empty());
    assert_eq!(merge::write_rows(&out.rows), rows.join("\n") + "\n");
    // Without the skipped ids, the same empty read is refused.
    assert!(merge::merge_keeping(existing(), &[], &pull, &keep(&[])).is_err());
}

fn state_manifest() -> Manifest {
    let text = r#"{"site":"t","copies":["claude","chatgpt"],"collections":{"marks":{"kind":"state","reach":"git","fields":{"mark":{"type":"text","max":40}},"on":{"claude":"write","chatgpt":"write"}}}}"#;
    manifest::parse(&json::parse(text, json::LIMITS).unwrap()).unwrap()
}

const TOMBSTONE: &str = r#"{"host":"claude","host_id":"r1-m2","id":"claude:r1-m2","removed":true}"#;

/// The requirement "A tombstoned row never comes back": a host that still
/// holds a removed row cannot add it back, and the pull counts it.
#[test]
fn host_row_with_a_tombstone_is_not_added() {
    let m = manifest(r#"{"message":{"type":"text","max":200}}"#);
    let col = &m.collections["notes"];
    let existing = merge::read_rows(&format!("{TOMBSTONE}\n")).unwrap();
    let input = [
        json::parse(r#"{"id":"r1-m2","message":"erase me"}"#, json::LIMITS).unwrap(),
        json::parse(r#"{"id":"r1-m3","message":"keep me"}"#, json::LIMITS).unwrap(),
    ];
    let pull = merge::Pull {
        col,
        host: "claude",
        complete: true,
        allow_removal: false,
    };
    let out = merge::merge(existing, &input, &pull).unwrap();
    assert_eq!(out.left_out, vec!["claude:r1-m2".to_string()]);
    assert_eq!(out.new, vec!["claude:r1-m3".to_string()]);
    let written = merge::write_rows(&out.rows);
    assert!(written.contains(TOMBSTONE), "{written}");
    assert!(!written.contains("erase me"), "{written}");
}

/// A complete read of a state collection that no longer holds a
/// tombstoned row keeps the tombstone, and the removal guard does not count
/// it as a row the read removes.
#[test]
fn state_read_keeps_the_tombstone() {
    let m = state_manifest();
    let col = &m.collections["marks"];
    let keep = r#"{"host":"claude","host_id":"r1-m1","id":"claude:r1-m1","mark":"a"}"#;
    let existing = merge::read_rows(&format!("{keep}\n{TOMBSTONE}\n")).unwrap();
    let input = [json::parse(r#"{"id":"r1-m1","mark":"a"}"#, json::LIMITS).unwrap()];
    let pull = merge::Pull {
        col,
        host: "claude",
        complete: true,
        allow_removal: false,
    };
    let out = merge::merge(existing, &input, &pull).unwrap();
    assert!(out.removed.is_empty(), "{:?}", out.removed);
    assert_eq!(
        merge::write_rows(&out.rows),
        format!("{keep}\n{TOMBSTONE}\n")
    );
}

/// An empty read of a host whose only row in git is a tombstone removes
/// nothing and does not trip the removal guard.
#[test]
fn empty_state_read_keeps_a_lone_tombstone() {
    let m = state_manifest();
    let col = &m.collections["marks"];
    let existing = merge::read_rows(&format!("{TOMBSTONE}\n")).unwrap();
    let pull = merge::Pull {
        col,
        host: "claude",
        complete: true,
        allow_removal: false,
    };
    let out = merge::merge(existing, &[], &pull).unwrap();
    assert!(out.removed.is_empty());
    assert_eq!(merge::write_rows(&out.rows), format!("{TOMBSTONE}\n"));
}

/// A collection written before tombstones may declare a field named
/// `removed`; there `"removed": true` is that field's value, and every line
/// is a row a pull may add, change and remove as before.
#[test]
fn legacy_field_named_removed_is_a_field_not_a_tombstone() {
    let text = r#"{"site":"t","copies":["claude"],"collections":{"todos":{"kind":"state","reach":"git","fields":{"title":{"type":"text"},"removed":{"type":"bool"}},"on":{"claude":"write"}}}}"#;
    let m = manifest::parse(&json::parse(text, json::LIMITS).unwrap()).unwrap();
    let col = &m.collections["todos"];
    assert!(!col.has_tombstones());
    let done = r#"{"host":"claude","host_id":"t1","id":"claude:t1","removed":true,"title":"a"}"#;
    let open = r#"{"host":"claude","host_id":"t2","id":"claude:t2","removed":false,"title":"b"}"#;
    let existing = merge::read_rows(&format!("{done}\n{open}\n")).unwrap();
    assert!(merge::tombstoned(&existing, col).is_empty());
    let input = [
        json::parse(r#"{"id":"t1","title":"a","removed":false}"#, json::LIMITS).unwrap(),
        json::parse(r#"{"id":"t2","title":"b","removed":true}"#, json::LIMITS).unwrap(),
    ];
    let pull = merge::Pull {
        col,
        host: "claude",
        complete: true,
        allow_removal: false,
    };
    let out = merge::merge(existing, &input, &pull).unwrap();
    assert!(out.left_out.is_empty());
    assert_eq!(
        out.changed,
        vec!["claude:t1".to_string(), "claude:t2".to_string()]
    );
    let written = merge::write_rows(&out.rows);
    assert!(
        written.contains(r#""id":"claude:t1","removed":false"#),
        "{written}"
    );
    assert!(
        written.contains(r#""id":"claude:t2","removed":true"#),
        "{written}"
    );
    // A complete read without t1 removes it, as any state row.
    let existing = merge::read_rows(&written).unwrap();
    let input = [json::parse(r#"{"id":"t2","title":"b","removed":true}"#, json::LIMITS).unwrap()];
    let out = merge::merge(existing, &input, &pull).unwrap();
    assert_eq!(out.removed, vec!["claude:t1".to_string()]);
}
