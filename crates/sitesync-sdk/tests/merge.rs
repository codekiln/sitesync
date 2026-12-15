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
