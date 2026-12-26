//! The adapter protocol's reader, the printable-text filter and the pull
//! row mapping. Each test name says what an answer tries and what must
//! happen. `crates/sitesync/tests/adapters.rs` drives the same answers
//! through the fake adapter.

use sitesync_sdk::json;
use sitesync_sdk::manifest;
use sitesync_sdk::merge::{self, Pull};
use sitesync_sdk::protocol::{
    Answer, Call, Op, Paths, check_list_read, check_list_request, read_answer, row_to_input,
    valid_address, valid_host_id,
};
use sitesync_sdk::record::Record;
use sitesync_sdk::text::printable;

fn d() -> String {
    format!("sha256:{}", "a".repeat(64))
}

fn read(op: Op, lines: &[&str]) -> Result<Answer, String> {
    let mut s = lines.join("\n");
    s.push('\n');
    read_answer(op, s.as_bytes())
}

#[test]
fn each_answer_shape_is_read() {
    let a = read(
        Op::Describe,
        &[
            r#"{"ok":true,"versions":[1,2],"publish":"files","access":["write","form"],"agent":false,"limits":{"bytes":20971520}}"#,
        ],
    )
    .unwrap();
    let Answer::Describe(desc) = a else { panic!() };
    assert_eq!(desc.version(), Some(1));
    assert_eq!(desc.limit_bytes, Some(20971520));

    let line = format!(
        r#"{{"ok":true,"live":"{}","address":"https://example.test/reading-list","host_id":"site:1"}}"#,
        d()
    );
    let Answer::Status(Some(live)) = read(Op::Status, &[&line]).unwrap() else {
        panic!()
    };
    assert_eq!(live.host_id, "site:1");
    assert_eq!(
        read(Op::Status, &[r#"{"ok":true,"live":null}"#]).unwrap(),
        Answer::Status(None)
    );
    assert_eq!(
        read(
            Op::Publish,
            &[r#"{"ok":true,"address":"https://example.test/a","host_id":"a1"}"#]
        )
        .unwrap(),
        Answer::Published {
            address: "https://example.test/a".into(),
            host_id: "a1".into()
        }
    );
    let Answer::Page(p) = read(
        Op::Pull,
        &[
            r#"{"row":{"id":"c1","at":"2026-12-14T15:04:05Z","author":{"id":"u1","name":"Sam"},"fields":{"book":"dune"}}}"#,
            r#"{"ok":true,"cursor":"next"}"#,
        ],
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(
        (p.rows.len(), p.cursor.as_deref(), p.complete),
        (1, Some("next"), false)
    );
    let Answer::Page(p) =
        read(Op::Pull, &[r#"{"ok":true,"cursor":null,"complete":true}"#]).unwrap()
    else {
        panic!()
    };
    assert!(p.complete && p.cursor.is_none());
    assert_eq!(
        read(
            Op::Status,
            &[r#"{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"a"}}]}"#]
        )
        .unwrap(),
        Answer::Needs(vec![Call {
            tool: "get_artifact".into(),
            args: json::parse(r#"{"slug":"a"}"#, json::LIMITS).unwrap()
        }])
    );
    assert_eq!(
        read(Op::Pull, &[r#"{"ok":false,"error":"host down"}"#]).unwrap(),
        Answer::Failed("host down".into())
    );
}

#[test]
fn malformed_or_hostile_answers_are_refused() {
    let deep = format!(
        r#"{{"ok":true,"live":null,"x":{}{}}}"#,
        "[".repeat(33),
        "]".repeat(33)
    );
    let long_error = format!(r#"{{"ok":false,"error":"{}"}}"#, "e".repeat(5000));
    let cases: Vec<(&str, Op, Vec<String>)> = vec![
        (
            "unknown key",
            Op::Publish,
            vec![r#"{"ok":true,"address":"https://example.test","host_id":"a1","token":"x"}"#.into()],
        ),
        ("depth over 32", Op::Status, vec![deep]),
        ("no ok line", Op::Pull, vec![r#"{"row":{"id":"1"}}"#.into()]),
        (
            "two ok lines",
            Op::Status,
            vec![r#"{"ok":true,"live":null}"#.into(), r#"{"ok":true,"live":null}"#.into()],
        ),
        (
            "output after ok",
            Op::Pull,
            vec![r#"{"ok":true,"cursor":null,"complete":true}"#.into(), r#"{"row":{"id":"1"}}"#.into()],
        ),
        (
            "signed URL in address",
            Op::Publish,
            vec![r#"{"ok":true,"address":"https://example.test/a?X-Amz-Signature=abc","host_id":"a1"}"#.into()],
        ),
        (
            "fragment in address",
            Op::Publish,
            vec![r#"{"ok":true,"address":"https://example.test/a#token=abc","host_id":"a1"}"#.into()],
        ),
        (
            "space in address",
            Op::Publish,
            vec![r#"{"ok":true,"address":"https://example.test/a b","host_id":"a1"}"#.into()],
        ),
        (
            "host_id outside its pattern",
            Op::Publish,
            vec![r#"{"ok":true,"address":"https://example.test/a","host_id":"a/../b"}"#.into()],
        ),
        (
            "complete with a cursor",
            Op::Pull,
            vec![r#"{"ok":true,"cursor":"c","complete":true}"#.into()],
        ),
        (
            "last page that does not say whether it is complete",
            Op::Pull,
            vec![r#"{"ok":true,"cursor":null}"#.into()],
        ),
        (
            "row with an unknown key",
            Op::Pull,
            vec![r#"{"row":{"id":"1","host":"claude"}}"#.into(), r#"{"ok":true,"cursor":null,"complete":true}"#.into()],
        ),
        (
            "row in a publish answer",
            Op::Publish,
            vec![r#"{"row":{"id":"1"}}"#.into(), r#"{"ok":true,"address":"https://example.test","host_id":"a1"}"#.into()],
        ),
        (
            "needs in a describe answer",
            Op::Describe,
            vec![r#"{"ok":true,"needs":[{"tool":"a","args":{}}]}"#.into()],
        ),
        (
            "more than 20 calls",
            Op::Status,
            vec![format!(
                r#"{{"ok":true,"needs":[{}]}}"#,
                vec![r#"{"tool":"a","args":{}}"#; 21].join(",")
            )],
        ),
        ("error over 4 KiB", Op::Status, vec![long_error]),
        ("a blank line", Op::Status, vec![String::new(), r#"{"ok":true,"live":null}"#.into()]),
    ];
    for (what, op, lines) in cases {
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert!(read(op, &refs).is_err(), "{what} was accepted");
    }
    let big = format!(
        r#"{{"ok":true,"live":null,"x":"{}"}}"#,
        "a".repeat(16 << 20)
    );
    assert!(
        read_answer(Op::Status, big.as_bytes()).is_err(),
        "a line over 16 MiB was accepted"
    );
    assert!(
        read_answer(Op::Status, b"").is_err(),
        "an empty answer was accepted"
    );
}

#[test]
fn addresses_and_host_ids_that_could_carry_a_token_are_refused() {
    for good in [
        "https://example.test",
        "https://example.test/a/b.html",
        "https://example.test:8443/x",
    ] {
        assert!(valid_address(good), "{good}");
    }
    for bad in [
        "http://example.test",
        "https://",
        "https://user:pw@example.test",
        "https://example.test/?a=1",
        "https://example.test/#a",
        "https://example.test/a\u{7f}",
        "javascript:alert(1)",
    ] {
        assert!(!valid_address(bad), "{bad}");
    }
    assert!(!valid_address(&format!(
        "https://example.test/{}",
        "a".repeat(2048)
    )));
    assert!(valid_host_id("abc-1.2_3:x"));
    for bad in ["", "a b", "a/b", "ä", &"a".repeat(201)] {
        assert!(!valid_host_id(bad), "{bad}");
    }
}

#[test]
fn printable_removes_escape_sequences() {
    assert_eq!(printable("a\u{1b}[31mred\u{1b}[0m"), "ared");
    assert_eq!(printable("a\u{1b}]0;title\u{7}b"), "ab");
    assert_eq!(
        printable("a\u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{1b}\\b"),
        "alinkb"
    );
    assert_eq!(printable("a\u{1b}cb"), "ab");
}

#[test]
fn printable_removes_c0_controls_but_keeps_tab_and_newline() {
    assert_eq!(printable("a\u{0}\u{7}\u{8}\rb\tc\nd\u{7f}"), "ab\tc\nd");
}

#[test]
fn printable_removes_c1_controls() {
    assert_eq!(printable("a\u{9b}2Jb\u{85}c"), "a2Jbc");
}

#[test]
fn printable_removes_bidirectional_overrides() {
    assert_eq!(printable("invoice\u{202e}fdp.exe"), "invoicefdp.exe");
    assert_eq!(printable("a\u{2066}b\u{2069}c\u{200f}d\u{061c}"), "abcd");
}

#[test]
fn a_pull_row_maps_to_the_same_row_as_the_file_fed_input() {
    let m = manifest::parse(
        &json::parse(
            r#"{"site":"reading-list","copies":["claude"],"collections":{"comments":{"kind":"append","reach":"git","fields":{"book":{"type":"text"},"text":{"type":"text"}},"on":{"claude":"write"}}}}"#,
            json::LIMITS,
        )
        .unwrap(),
    )
    .unwrap();
    let col = &m.collections["comments"];
    let row = json::parse(
        r#"{"id":"c1","at":"2026-12-14T15:04:05Z","author":{"id":"u1","name":"Sam"},"fields":{"book":"dune","text":"Good.","created_at":"1999-01-01T00:00:00Z","host":"chatgpt","extra":"x"}}"#,
        json::LIMITS,
    )
    .unwrap();
    let file = json::parse(
        r#"{"id":"c1","created_at":"2026-12-14T15:04:05Z","author_id":"u1","author_name":"Sam","book":"dune","text":"Good."}"#,
        json::LIMITS,
    )
    .unwrap();
    assert_eq!(row_to_input(&row, col), file);
    let pull = Pull {
        col,
        host: "claude",
        complete: false,
        allow_removal: false,
    };
    let a = merge::merge(Vec::new(), &[row_to_input(&row, col)], &pull).unwrap();
    let b = merge::merge(Vec::new(), &[file], &pull).unwrap();
    assert_eq!(merge::write_rows(&a.rows), merge::write_rows(&b.rows));
    assert!(merge::write_rows(&a.rows).contains(r#""host":"claude""#));
}

#[test]
fn a_record_with_an_unknown_key_or_a_bad_value_is_refused() {
    let good = format!(
        r#"{{"v":1,"site":"reading-list","copy":"claude","address":"https://example.test/a","host_id":"a1","digest":"{}","commit":"{}"}}"#,
        d(),
        "b".repeat(40)
    );
    let v = json::parse(&good, json::LIMITS).unwrap();
    let r = Record::from_value(&v).unwrap();
    assert_eq!(Record::from_value(&r.to_value()).unwrap(), r);
    for bad in [
        good.replace(r#""v":1"#, r#""v":1,"token":"x""#),
        good.replace("https://example.test/a", "https://example.test/a?sig=1"),
        good.replace(&"b".repeat(40), "HEAD"),
        good.replace(&d(), "md5:abc"),
        good.replace(r#""host_id":"a1","#, ""),
    ] {
        let v = json::parse(&bad, json::LIMITS).unwrap();
        assert!(Record::from_value(&v).is_err(), "{bad}");
    }
}

// ---------- abilities in a describe answer ----------

fn describe_with(extra: &str) -> Result<Answer, String> {
    let line = format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":false{extra}}}"#
    );
    read(Op::Describe, &[&line])
}

#[test]
fn an_old_adapter_without_abilities_serves_none() {
    let Answer::Describe(d) = describe_with("").unwrap() else {
        panic!()
    };
    assert_eq!(d.abilities, None);
    assert!(!d.serves(manifest::Ability::Ai));
    let Answer::Describe(d) = describe_with(r#","abilities":["ai","speech"]"#).unwrap() else {
        panic!()
    };
    assert!(d.serves(manifest::Ability::Ai) && d.serves(manifest::Ability::Speech));
    assert!(!d.serves(manifest::Ability::Upload));
}

#[test]
fn an_unknown_ability_in_a_describe_answer_is_refused_and_named() {
    let e = describe_with(r#","abilities":["ai","mind-reading"]"#).unwrap_err();
    assert!(e.contains("mind-reading"), "{e}");
}

#[test]
fn a_repeated_ability_in_a_describe_answer_is_refused() {
    let e = describe_with(r#","abilities":["ai","ai"]"#).unwrap_err();
    assert!(e.contains("twice"), "{e}");
    assert!(describe_with(r#","abilities":"ai""#).is_err());
    assert!(describe_with(r#","abilities":[1]"#).is_err());
}

// ---------- checks_from in a describe answer ----------

#[test]
fn an_adapter_without_checks_from_does_not_check_from() {
    let Answer::Describe(d) = describe_with("").unwrap() else {
        panic!()
    };
    assert!(!d.checks_from);
    let Answer::Describe(d) = describe_with(r#","checks_from":true"#).unwrap() else {
        panic!()
    };
    assert!(d.checks_from);
}

#[test]
fn a_checks_from_that_is_not_true_or_false_is_refused() {
    for bad in [
        r#","checks_from":"yes""#,
        r#","checks_from":1"#,
        r#","checks_from":null"#,
        r#","checks_from":[true]"#,
    ] {
        let e = describe_with(bad).unwrap_err();
        assert!(e.contains("checks_from"), "{bad}: {e}");
    }
}

// ---------- status_build in a describe answer ----------

#[test]
fn an_adapter_without_status_build_gets_no_build_in_status() {
    let Answer::Describe(d) = describe_with("").unwrap() else {
        panic!()
    };
    assert!(!d.status_build);
    let Answer::Describe(d) = describe_with(r#","status_build":true"#).unwrap() else {
        panic!()
    };
    assert!(d.status_build);
}

#[test]
fn a_status_build_that_is_not_true_or_false_is_refused() {
    for bad in [
        r#","status_build":"yes""#,
        r#","status_build":1"#,
        r#","status_build":null"#,
    ] {
        let e = describe_with(bad).unwrap_err();
        assert!(e.contains("status_build"), "{bad}: {e}");
    }
}

// ---------- files and restore in a describe answer ----------

#[test]
fn an_adapter_without_files_or_restore_serves_neither() {
    let Answer::Describe(d) = describe_with("").unwrap() else {
        panic!()
    };
    assert!(!d.files && !d.restore);
    let Answer::Describe(d) = describe_with(r#","files":true,"restore":true"#).unwrap() else {
        panic!()
    };
    assert!(d.files && d.restore);
    let Answer::Describe(d) = describe_with(r#","files":true,"restore":false"#).unwrap() else {
        panic!()
    };
    assert!(d.files && !d.restore);
}

#[test]
fn a_files_or_restore_that_is_not_true_or_false_is_refused() {
    for key in ["files", "restore"] {
        for bad in [r#""yes""#, "1", "null", "[true]", "{}"] {
            let e = describe_with(&format!(r#","{key}":{bad}"#)).unwrap_err();
            assert!(e.contains(key), "{key} {bad}: {e}");
        }
    }
}

// ---------- host limits and paths in a describe answer ----------

fn described(extra: &str) -> sitesync_sdk::protocol::Describe {
    match describe_with(extra).unwrap() {
        Answer::Describe(d) => d,
        _ => panic!(),
    }
}

#[test]
fn an_adapter_that_reports_its_hosts_limits_is_read() {
    let d = described(
        r#","limits":{"files":511,"file_bytes":23000000,"types":["html","css","js",""]},"paths":"exact""#,
    );
    assert_eq!(d.limit_files, Some(511));
    assert_eq!(d.limit_file_bytes, Some(23000000));
    assert_eq!(d.limit_bytes, None);
    assert_eq!(
        d.limit_types,
        Some(vec![
            "html".into(),
            "css".into(),
            "js".into(),
            String::new()
        ])
    );
    assert_eq!(d.paths, Paths::Exact);
    assert_eq!(described(r#","paths":"pretty""#).paths, Paths::Pretty);
}

#[test]
fn an_adapter_that_predates_these_keys_reports_only_bytes_and_pretty_paths() {
    let d = described(r#","limits":{"bytes":20971520}"#);
    assert_eq!(d.limit_bytes, Some(20971520));
    assert_eq!((d.limit_files, d.limit_file_bytes), (None, None));
    assert_eq!(d.limit_types, None);
    assert_eq!(d.paths, Paths::Pretty);
    assert_eq!(described("").paths, Paths::Pretty);
}

#[test]
fn a_non_positive_or_non_integer_limit_is_refused() {
    for key in ["bytes", "files", "file_bytes"] {
        for bad in ["0", "-1", r#""511""#, "null", "true", "[1]"] {
            let e = describe_with(&format!(r#","limits":{{"{key}":{bad}}}"#)).unwrap_err();
            assert!(e.contains(&format!("limits.{key}")), "{key} {bad}: {e}");
        }
    }
}

#[test]
fn a_type_with_a_dot_or_a_capital_is_refused() {
    for bad in [
        ".html",
        "HTML",
        "Html",
        "tar.gz",
        "h-t",
        "abcdefghijklmnopq",
        "\\u001b[31m",
    ] {
        let e = describe_with(&format!(r#","limits":{{"types":["{bad}"]}}"#)).unwrap_err();
        assert!(e.contains("limits.types"), "{bad}: {e}");
        assert!(!e.contains('\u{1b}'), "{bad}: {e}");
    }
    let e = describe_with(r#","limits":{"types":[1]}"#).unwrap_err();
    assert!(e.contains("limits.types"), "{e}");
    let e = describe_with(r#","limits":{"types":"html"}"#).unwrap_err();
    assert!(e.contains("limits.types"), "{e}");
}

#[test]
fn a_repeated_type_is_refused() {
    let e = describe_with(r#","limits":{"types":["html","css","html"]}"#).unwrap_err();
    assert!(e.contains("twice"), "{e}");
    let e = describe_with(r#","limits":{"types":["",""]}"#).unwrap_err();
    assert!(e.contains("twice"), "{e}");
}

#[test]
fn more_than_200_types_are_refused() {
    let names = |n: usize| {
        (0..n)
            .map(|i| format!(r#""t{i}""#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let d = described(&format!(r#","limits":{{"types":[{}]}}"#, names(200)));
    assert_eq!(d.limit_types.map(|t| t.len()), Some(200));
    let e = describe_with(&format!(r#","limits":{{"types":[{}]}}"#, names(201))).unwrap_err();
    assert!(e.contains("more than 200"), "{e}");
}

#[test]
fn an_unknown_paths_value_is_refused() {
    for bad in [
        r#""folders""#,
        r#""Exact""#,
        r#""""#,
        "true",
        "null",
        r#"["exact"]"#,
    ] {
        let e = describe_with(&format!(r#","paths":{bad}"#)).unwrap_err();
        assert!(e.contains("paths"), "{bad}: {e}");
    }
}

#[test]
fn an_unknown_limits_key_is_refused() {
    let e = describe_with(r#","limits":{"files":10,"folders":3}"#).unwrap_err();
    assert!(e.contains("unknown key") && e.contains("folders"), "{e}");
    let e = describe_with(r#","limits":[]"#).unwrap_err();
    assert!(e.contains("limits"), "{e}");
}

// ---------- file and skipped lines in a pull answer ----------

/// Standard base64 with padding, for building file lines.
fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn file_line(reference: &str, bytes: &[u8]) -> String {
    format!(
        r#"{{"file":{{"ref":"{reference}","sha256":"{}","base64":"{}"}}}}"#,
        sitesync_sdk::files::sha256_hex(bytes),
        base64(bytes)
    )
}

const LAST: &str = r#"{"ok":true,"cursor":null,"complete":true}"#;

#[test]
fn file_and_skipped_lines_are_read_beside_rows() {
    let row = r#"{"row":{"id":"r1","fields":{"photo":"asset-1"}}}"#;
    let file = file_line("asset-1", b"not checked here");
    let skipped = r#"{"skipped":{"id":"r2","reason":"the asset is missing"}}"#;
    let Answer::Page(p) = read(Op::Pull, &[row, &file, skipped, LAST]).unwrap() else {
        panic!()
    };
    assert_eq!(p.rows.len(), 1);
    assert_eq!(p.files.len(), 1);
    assert_eq!(p.files[0].reference, "asset-1");
    assert_eq!(p.files[0].bytes, b"not checked here");
    assert_eq!(p.skipped.len(), 1);
    assert_eq!(p.skipped[0].id, "r2");
    assert_eq!(p.skipped[0].reason, "the asset is missing");
}

#[test]
fn file_line_with_unknown_key_is_refused() {
    let line = file_line("asset-1", b"x").replacen(r#""ref""#, r#""name":"a.png","ref""#, 1);
    let e = read(Op::Pull, &[&line, LAST]).unwrap_err();
    assert!(e.contains("unknown key"), "{e}");
    let line = file_line("asset-1", b"x").replacen(r#"{"file""#, r#"{"path":"x","file""#, 1);
    let e = read(Op::Pull, &[&line, LAST]).unwrap_err();
    assert!(e.contains("unknown key"), "{e}");
    let line = file_line("asset-1", b"x").replacen(r#","base64":"eA==""#, "", 1);
    let e = read(Op::Pull, &[&line, LAST]).unwrap_err();
    assert!(e.contains("has no base64"), "{e}");
}

#[test]
fn skipped_line_with_unknown_key_or_bad_id_is_refused() {
    for line in [
        r#"{"skipped":{"id":"r2","reason":"gone","path":"x"}}"#,
        r#"{"skipped":{"id":"../r2","reason":"gone"}}"#,
        r#"{"skipped":{"id":"r2"}}"#,
        r#"{"skipped":{"id":"r2","reason":7}}"#,
    ] {
        assert!(read(Op::Pull, &[line, LAST]).is_err(), "{line}");
    }
    let long = format!(
        r#"{{"skipped":{{"id":"r2","reason":"{}"}}}}"#,
        "a".repeat(5000)
    );
    assert!(read(Op::Pull, &[&long, LAST]).is_err());
}

#[test]
fn file_ref_shaped_like_a_path_is_refused() {
    for r in ["../../.git/config", "a/b", "", "x y"] {
        let e = read(Op::Pull, &[&file_line(r, b"x"), LAST]).unwrap_err();
        assert!(e.contains("the ref is not"), "{r}: {e}");
    }
}

#[test]
fn file_bytes_not_matching_sha256_are_refused() {
    let line = file_line("asset-1", b"one").replacen(&base64(b"one"), &base64(b"two"), 1);
    let e = read(Op::Pull, &[&line, LAST]).unwrap_err();
    assert!(e.contains("not the sha256 the adapter sent"), "{e}");
    let upper = file_line("asset-1", b"one").replace(
        &sitesync_sdk::files::sha256_hex(b"one"),
        &sitesync_sdk::files::sha256_hex(b"one").to_uppercase(),
    );
    assert!(read(Op::Pull, &[&upper, LAST]).is_err());
}

#[test]
fn file_line_outside_a_pull_answer_is_refused() {
    let e = read(
        Op::Status,
        &[&file_line("asset-1", b"x"), r#"{"ok":true,"live":null}"#],
    )
    .unwrap_err();
    assert!(e.contains("a file line in the answer to status"), "{e}");
}

fn page(lines: &[&str]) -> sitesync_sdk::protocol::Page {
    match read(Op::Pull, lines).unwrap() {
        Answer::Page(p) => p,
        a => panic!("{a:?}"),
    }
}

fn list_request() -> json::Value {
    json::parse(
        r#"{"v":1,"op":"pull","collection":"messages","lists":true}"#,
        json::LIMITS,
    )
    .unwrap()
}

fn plain_request() -> json::Value {
    json::parse(
        r#"{"v":1,"op":"pull","collection":"messages"}"#,
        json::LIMITS,
    )
    .unwrap()
}

const LIST_LAST: &str = r#"{"ok":true,"cursor":null,"complete":true,"lists":true}"#;

#[test]
fn list_lines_are_read_beside_rows() {
    let row = r#"{"row":{"id":"m1","author":{"id":"r1"},"fields":{}}}"#;
    let p = page(&[
        row,
        r#"{"list":{"author":"r1"}}"#,
        r#"{"list":{"author":"r2"}}"#,
        LIST_LAST,
    ]);
    assert_eq!(p.lists, ["r1", "r2"]);
    assert!(p.lists_ack);
    assert!(check_list_read(&list_request(), &p).is_ok());
}

#[test]
fn list_line_without_lists_request_is_refused() {
    let p = page(&[r#"{"list":{"author":"r1"}}"#, LAST]);
    let e = check_list_read(&plain_request(), &p).unwrap_err();
    assert!(e.contains("asked for no list read"), "{e}");
    let p = page(&[LIST_LAST]);
    let e = check_list_read(&plain_request(), &p).unwrap_err();
    assert!(e.contains("asked for no list read"), "{e}");
}

#[test]
fn repeated_list_author_is_refused() {
    let line = r#"{"list":{"author":"r1"}}"#;
    let e = read(Op::Pull, &[line, line, LIST_LAST]).unwrap_err();
    assert!(e.contains("a second list line for author r1"), "{e}");
}

#[test]
fn list_read_without_acknowledgement_is_refused() {
    let p = page(&[r#"{"list":{"author":"r1"}}"#, LAST]);
    let e = check_list_read(&list_request(), &p).unwrap_err();
    assert!(e.contains("does not say"), "{e}");
    // A page with a cursor may leave the acknowledgement to the last page.
    let p = page(&[r#"{"ok":true,"cursor":"c2"}"#]);
    assert!(check_list_read(&list_request(), &p).is_ok());
    // Only true acknowledges.
    let e = read(
        Op::Pull,
        &[r#"{"ok":true,"cursor":null,"complete":true,"lists":false}"#],
    )
    .unwrap_err();
    assert!(e.contains("lists is not true"), "{e}");
}

#[test]
fn file_line_in_list_read_is_refused() {
    let p = page(&[&file_line("asset-1", b"x"), LIST_LAST]);
    let e = check_list_read(&list_request(), &p).unwrap_err();
    assert!(e.contains("holds a file line"), "{e}");
    let p = page(&[r#"{"skipped":{"id":"m2","reason":"gone"}}"#, LIST_LAST]);
    let e = check_list_read(&list_request(), &p).unwrap_err();
    assert!(e.contains("holds a skipped line"), "{e}");
}

#[test]
fn list_line_with_an_author_shaped_like_a_path_is_refused() {
    for line in [
        r#"{"list":{"author":"../admin"}}"#,
        r#"{"list":{"author":""}}"#,
        r#"{"list":{"author":"r1","rows":3}}"#,
        r#"{"list":{}}"#,
        r#"{"list":"r1"}"#,
    ] {
        assert!(read(Op::Pull, &[line, LIST_LAST]).is_err(), "{line}");
    }
    let e = read(
        Op::Status,
        &[r#"{"list":{"author":"r1"}}"#, r#"{"ok":true,"live":null}"#],
    )
    .unwrap_err();
    assert!(e.contains("a list line in the answer to status"), "{e}");
}

#[test]
fn list_request_goes_only_to_an_adapter_that_says_restore() {
    let describe = |restore: bool| {
        let line = format!(
            r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":false,"restore":{restore}}}"#
        );
        match read(Op::Describe, &[&line]).unwrap() {
            Answer::Describe(d) => d,
            a => panic!("{a:?}"),
        }
    };
    let e = check_list_request(&list_request(), &describe(false)).unwrap_err();
    assert!(e.contains("says restore"), "{e}");
    assert!(check_list_request(&list_request(), &describe(true)).is_ok());
    assert!(check_list_request(&plain_request(), &describe(false)).is_ok());
    let with_have = json::parse(
        r#"{"v":1,"op":"pull","lists":true,"have":[]}"#,
        json::LIMITS,
    )
    .unwrap();
    let e = check_list_request(&with_have, &describe(true)).unwrap_err();
    assert!(e.contains("no have"), "{e}");
}

fn describe(extra: &str) -> sitesync_sdk::protocol::Describe {
    let line = format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":false{extra}}}"#
    );
    match read(Op::Describe, &[&line]).unwrap() {
        Answer::Describe(d) => d,
        a => panic!("{a:?}"),
    }
}

#[test]
fn row_schema_that_is_text_is_refused() {
    for bad in [r#""2""#, "0", "-1", "null", "true"] {
        let row = format!(r#"{{"row":{{"id":"r1-m1","schema":{bad},"fields":{{}}}}}}"#);
        let e = read(
            Op::Pull,
            &[&row, r#"{"ok":true,"cursor":null,"complete":true}"#],
        )
        .unwrap_err();
        assert!(e.contains("schema is not a positive integer"), "{bad}: {e}");
    }
    let e = read(
        Op::Describe,
        &[r#"{"ok":true,"versions":[1],"publish":"files","access":[],"agent":false,"row_schema":"yes"}"#],
    )
    .unwrap_err();
    assert!(e.contains("row_schema is not true or false"), "{e}");
}

#[test]
fn schema_from_an_adapter_without_row_schema_is_refused() {
    let p = page(&[
        r#"{"row":{"id":"r1-m1","schema":2,"fields":{}}}"#,
        r#"{"ok":true,"cursor":null,"complete":true}"#,
    ]);
    let e = sitesync_sdk::protocol::check_row_schema(&p, &describe("")).unwrap_err();
    assert!(e.contains("does not say row_schema"), "{e}");
    let with = describe(r#","row_schema":true"#);
    assert!(with.row_schema);
    sitesync_sdk::protocol::check_row_schema(&p, &with).unwrap();
    // A row without schema passes either way.
    let plain = page(&[
        r#"{"row":{"id":"r1-m1","fields":{}}}"#,
        r#"{"ok":true,"cursor":null,"complete":true}"#,
    ]);
    sitesync_sdk::protocol::check_row_schema(&plain, &describe("")).unwrap();
}

#[test]
fn schema_zero_is_refused() {
    let base = r#""copies":["claude"],"collections":{"n":{"kind":"append","reach":"git","fields":{"m":{"type":"text"}},"on":{"claude":"write"}}}"#;
    for bad in ["0", r#""2""#, "-3", "1.5", "true"] {
        let text = format!(r#"{{"site":"t","schema":{bad},{base}}}"#);
        let Ok(v) = json::parse(&text, json::LIMITS) else {
            continue; // the reader already refuses a fraction
        };
        let errs = manifest::parse(&v).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("schema: expected a positive integer")),
            "{bad}: {errs:?}"
        );
    }
    let m =
        manifest::parse(&json::parse(&format!(r#"{{"site":"t",{base}}}"#), json::LIMITS).unwrap())
            .unwrap();
    assert_eq!(m.schema, 1);
    let m = manifest::parse(
        &json::parse(
            &format!(r#"{{"site":"t","schema":3,{base}}}"#),
            json::LIMITS,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(m.schema, 3);
}

#[test]
fn rev_shaped_like_an_option_is_refused() {
    use sitesync_sdk::git::{Git, valid_rev};
    for bad in [
        "--output=/tmp/x",
        "-p",
        "",
        "HEAD:secret",
        "HEAD~1 HEAD",
        "a\nb",
    ] {
        assert!(!valid_rev(bad), "{bad:?}");
    }
    for good in ["HEAD", "HEAD~1", "main", "abc123", "origin/main"] {
        assert!(valid_rev(good), "{good:?}");
    }
    // git never runs for a refused rev: this folder is not a checkout.
    let g = Git::new(
        std::path::Path::new("/nonexistent-sitesync"),
        Default::default(),
    );
    let e = g.commit_at("--upload-pack=touch /tmp/x").unwrap_err();
    assert!(e.contains("not a revision"), "{e}");
}
