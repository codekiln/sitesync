//! Tests for the two pieces most exposed to hostile input: the JSON reader
//! and writer, and the field-pattern matcher. Each name says what the input
//! tries and what must happen.

use sitesync_sdk::json::{self, Value};
use sitesync_sdk::text::{
    MAX_AUTHOR_NAME, Pattern, author_name, mask_email, strip, timestamp_shape,
};
use std::time::Instant;

#[test]
fn malformed_json_is_refused() {
    let deep = "[".repeat(100_000);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("truncated", br#"[{"id":"a"}"#.to_vec()),
        ("trailing comma", br#"[{"id":"a"},]"#.to_vec()),
        ("duplicate key", br#"[{"id":"a","id":"b"}]"#.to_vec()),
        ("lone surrogate", br#"["\ud800"]"#.to_vec()),
        ("NaN", br#"[NaN]"#.to_vec()),
        ("fraction", br#"[1.5]"#.to_vec()),
        ("exponent", br#"[1e3]"#.to_vec()),
        (
            "integer out of range",
            br#"[99999999999999999999]"#.to_vec(),
        ),
        ("raw control character in a string", b"[\"t\x01\"]".to_vec()),
        ("byte order mark", b"\xef\xbb\xbf[]".to_vec()),
        ("invalid UTF-8", b"[\"\xff\"]".to_vec()),
        ("single quotes", b"['a']".to_vec()),
        ("two values", b"[] []".to_vec()),
        ("deep nesting", deep.into_bytes()),
        ("comment", b"[/* x */]".to_vec()),
        ("empty input", b"".to_vec()),
    ];
    for (name, body) in cases {
        assert!(
            json::parse_bytes(&body, json::LIMITS).is_err(),
            "{name} was accepted"
        );
    }
}

#[test]
fn input_over_the_size_limit_is_refused() {
    let big = vec![b' '; json::LIMITS.max_bytes + 1];
    let e = json::parse_bytes(&big, json::LIMITS).unwrap_err();
    assert!(e.contains("over the limit"), "{e}");
}

#[test]
fn nesting_at_the_depth_limit_parses_and_one_more_level_is_refused() {
    let at = format!("{}{}", "[".repeat(32), "]".repeat(32));
    let over = format!("{}{}", "[".repeat(33), "]".repeat(33));
    assert!(json::parse(&at, json::LIMITS).is_ok());
    assert!(json::parse(&over, json::LIMITS).is_err());
}

#[test]
fn writer_round_trips_every_value_and_escapes_what_could_close_a_script_element() {
    let text = "\"quote\" \\ / \n\t\r \u{0} \u{7f} \u{85} \u{2028} \u{2029} <>& é 😀";
    let v = Value::Obj(
        [(
            "k".to_string(),
            Value::Arr(vec![
                Value::Str(text.into()),
                Value::Int(-7),
                Value::Bool(true),
                Value::Null,
            ]),
        )]
        .into(),
    );
    let s = json::to_string(&v);
    assert!(
        !s.contains([
            '\u{2028}', '\u{2029}', '<', '>', '&', '\u{85}', '\u{0}', '\u{7f}'
        ]),
        "{s}"
    );
    assert_eq!(json::parse(&s, json::LIMITS).unwrap(), v);
}

#[test]
fn writer_sorts_keys_so_the_same_value_always_gives_the_same_text() {
    let a = json::parse(r#"{"b":1,"a":{"d":2,"c":3}}"#, json::LIMITS).unwrap();
    assert_eq!(json::to_string(&a), r#"{"a":{"c":3,"d":2},"b":1}"#);
}

#[test]
fn pattern_matching_takes_linear_time_on_values_that_make_backtracking_explode() {
    let p = Pattern::parse("([a-z]{1,20}:[a-z]{1,20}(,[a-z]{1,20}:[a-z]{1,20}){0,30})?").unwrap();
    let hostile = format!("{}!", "a:a,".repeat(5000));
    let t = Instant::now();
    assert!(!p.full_match(&hostile));
    assert!(t.elapsed().as_secs() < 2, "took {:?}", t.elapsed());
    let q = Pattern::parse("(a+)+b").unwrap();
    let t = Instant::now();
    assert!(!q.full_match(&"a".repeat(100_000)));
    assert!(t.elapsed().as_secs() < 2, "took {:?}", t.elapsed());
}

#[test]
fn patterns_match_the_whole_value() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "c[0-9]{2}|lobby|random",
            &["c01", "lobby", "random"],
            &["c1", "c001", "lobbyx", ""],
        ),
        ("[A-Z0-9]{6,10}|", &["", "PLAYER42"], &["player42", "P4"]),
        (
            "(claude|chatgpt|pages):[A-Za-z0-9_-]{1,90}",
            &["claude:abc_1-2"],
            &["git:a", "claude:", "claude:a b"],
        ),
        (
            "[a-z]{1,20}(,[a-z]{1,20}){0,30}",
            &["a,b,c"],
            &["a,", ",a", "A"],
        ),
        ("b[0-9]{1,4}", &["b1", "b2048"], &["b", "b12345", "B1"]),
        (
            "insert-after|replace|remove",
            &["replace"],
            &["insert", "removed"],
        ),
        ("[^<>]{1,8}", &["plain"], &["a<b", ""]),
        ("on|off", &["on", "off"], &["onoff", "o"]),
    ];
    for (src, yes, no) in cases {
        let p = Pattern::parse(src).unwrap_or_else(|e| panic!("{e}"));
        for y in *yes {
            assert!(p.full_match(y), "{src} should match {y:?}");
        }
        for n in *no {
            assert!(!p.full_match(n), "{src} should not match {n:?}");
        }
    }
}

#[test]
fn patterns_outside_the_subset_are_refused() {
    for bad in [r"\d+", "(?i)a", "a**", "^a$", "[a-", "(a", "a{3,1}"] {
        assert!(Pattern::parse(bad).is_err(), "{bad} should be refused");
    }
}

#[test]
fn email_mask_removes_addresses_and_leaves_other_text() {
    let cases = [
        ("mail a.b+c@ex-ample.co.uk now", "mail [email removed] now"),
        ("x@y.z", "x@y.z"),
        ("x@y.zz.1", "[email removed].1"),
        ("a@b.cc-d@e.ff", "[email removed][email removed]"),
        ("@@a@b.co", "@@[email removed]"),
        ("a@.co", "a@.co"),
        ("é@b.co ü", "é@b.co ü"),
        ("a@b..cc", "[email removed]"),
    ];
    for (input, want) in cases {
        assert_eq!(mask_email(input), want, "{input}");
    }
}

#[test]
fn strip_removes_unicode_whitespace_and_separators() {
    assert_eq!(strip("\u{1c} \u{a0}text\t\u{2003}\n"), "text");
}

#[test]
fn timestamps_must_be_utc_with_seconds() {
    assert!(timestamp_shape("2026-12-11T15:04:05Z"));
    assert!(timestamp_shape("2026-12-11T15:04:05.123Z"));
    for bad in [
        "2026-12-11 15:04:05Z",
        "2026-12-11T15:04Z",
        "2026-12-11T15:04:05+00:00",
        "2026-12-11T15:04:05.Z",
    ] {
        assert!(!timestamp_shape(bad), "{bad}");
    }
}

#[test]
fn an_author_name_over_100_characters_is_dropped_and_one_at_100_is_kept() {
    // Each letter is 3 bytes, so the limit counts characters, not bytes.
    let at = "\u{3042}".repeat(MAX_AUTHOR_NAME);
    assert_eq!(author_name(&format!("  {at} ")), Some(at.as_str()));
    let over = "x".repeat(MAX_AUTHOR_NAME + 1);
    assert_eq!(author_name(&over), None);
    assert_eq!(author_name(&"y".repeat(1 << 20)), None);
}

#[test]
fn an_author_name_that_is_blank_gives_no_name() {
    assert_eq!(author_name(""), None);
    assert_eq!(author_name(" \n\t "), None);
    assert_eq!(author_name("\nImani\n"), Some("Imani"));
}

#[test]
fn an_author_name_with_a_control_or_hidden_character_is_dropped() {
    for bad in [
        "Im\tani",
        "Im\nani",
        "Im\rani",
        "\u{1b}[2JImani",
        "Im\u{7f}ani",
        "Im\u{9b}ani",
        "Imani\u{202e}nimda",
        "Im\u{2066}ani",
        "Im\u{200f}ani",
        "Im\u{2028}ani",
        "Im\u{2029}ani",
        "Im\u{200b}ani",
        "Im\u{2060}ani",
        "Im\u{feff}ani",
    ] {
        assert_eq!(author_name(bad), None, "{bad:?}");
    }
    // Joiners that scripts and emoji need stay.
    assert!(author_name("\u{645}\u{200c}\u{6cc}").is_some());
}

#[test]
fn an_author_name_holding_an_email_is_dropped() {
    assert_eq!(author_name("sam@example.org"), None);
    assert_eq!(author_name("Sam <sam@example.org>"), None);
}

#[test]
fn an_author_name_with_markup_stays_text() {
    let n = "<img src=x onerror=alert(1)>";
    assert_eq!(author_name(n), Some(n));
}
