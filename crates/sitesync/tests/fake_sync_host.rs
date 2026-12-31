//! `sitesync-fake-sync-host`, the stand-in host for the offline-sync
//! conformance fixture: the write and cursor contract it keeps, each of its
//! switches, the rules it breaks on purpose when told to, and the requests
//! it refuses. Each test starts its own host
//! on 127.0.0.1 and talks to it over a loopback socket. Every row, id and
//! reader is made up.

use sitesync_sdk::json::{self, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct Host {
    child: Child,
    port: u16,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(args: &[&str]) -> Host {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sitesync-fake-sync-host"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let v = parse(line.trim());
    let url = text(&v, "listening");
    let port = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap_or_else(|| panic!("the host listens somewhere other than 127.0.0.1: {url}"))
        .parse()
        .unwrap();
    Host { child, port }
}

fn root(name: &str) -> PathBuf {
    let r = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("fake_sync_host")
        .join(name);
    let _ = fs::remove_dir_all(&r);
    fs::create_dir_all(&r).unwrap();
    fs::canonicalize(&r).unwrap()
}

fn parse(s: &str) -> Value {
    json::parse(s, json::LIMITS).unwrap_or_else(|e| panic!("{e}: {s}"))
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Obj(o) => o.get(k).unwrap_or(&Value::Null),
        _ => &Value::Null,
    }
}

fn text(v: &Value, k: &str) -> String {
    match field(v, k) {
        Value::Str(s) => s.clone(),
        _ => String::new(),
    }
}

fn int(v: &Value, k: &str) -> i64 {
    match field(v, k) {
        Value::Int(n) => *n,
        x => panic!("{k} is not a number: {x:?}"),
    }
}

fn rows(v: &Value) -> Vec<Value> {
    match field(v, "rows") {
        Value::Arr(a) => a.clone(),
        x => panic!("rows is not a list: {x:?}"),
    }
}

/// Send raw bytes and return the raw answer, empty when the host closed the
/// connection without one.
fn raw(h: &Host, bytes: &[u8]) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", h.port)).unwrap();
    s.write_all(bytes).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// Send one request; return the status (0 for no answer) and the body.
fn call(h: &Host, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    let answer = raw(h, req.as_bytes());
    if answer.is_empty() {
        return (0, String::new());
    }
    let status = answer[9..12].parse().unwrap();
    let body = answer.split_once("\r\n\r\n").unwrap().1.to_string();
    (status, body)
}

fn write_as(h: &Host, author: &str, body: &str) -> (u16, Value) {
    let (s, b) = call(h, "POST", "/api/write", &[("x-fake-author", author)], body);
    (s, if b.is_empty() { Value::Null } else { parse(&b) })
}

fn write(h: &Host, body: &str) -> (u16, Value) {
    write_as(h, "u_fake0001", body)
}

fn get(h: &Host, path: &str) -> (u16, Value) {
    let (s, b) = call(h, "GET", path, &[], "");
    (s, parse(&b))
}

fn control(h: &Host, body: &str) -> Value {
    let (s, b) = call(h, "POST", "/api/control", &[], body);
    assert_eq!(s, 200, "{b}");
    parse(&b)
}

fn message(mutation: &str, words: &str) -> String {
    format!(
        r#"{{"collection":"messages","kind":"append","mutation":"{mutation}","at":"2026-12-28T09:00:00Z","fields":{{"text":"{words}"}}}}"#
    )
}

fn topic(base: Option<i64>, mutation: &str, words: &str) -> String {
    let base = base.map_or("null".to_string(), |b| b.to_string());
    format!(
        r#"{{"collection":"channels","kind":"state","mutation":"{mutation}","id":"general","base":{base},"fields":{{"topic":"{words}","_version":"page-kept"}}}}"#
    )
}

fn all(h: &Host, collection: &str) -> Vec<Value> {
    let (s, v) = get(h, &format!("/api/changes?collection={collection}"));
    assert_eq!(s, 200);
    rows(&v)
}

// The contract it keeps.

#[test]
fn it_listens_on_loopback_and_names_its_store() {
    let h = start(&[]);
    let (s, v) = get(&h, "/api/store");
    assert_eq!(s, 200);
    assert_eq!(text(&v, "store"), "fake-store-1");
}

#[test]
fn an_append_write_is_stored_under_its_mutation_id_with_version_and_seq() {
    let h = start(&[]);
    let (s, v) = write(&h, &message("m-fake-1", "A made-up hello."));
    assert_eq!(s, 200);
    assert_eq!(field(&v, "applied"), &Value::Bool(true));
    let row = field(&v, "row");
    assert_eq!(text(row, "id"), "m-fake-1");
    assert_eq!(int(row, "version"), 1);
    assert_eq!(int(row, "seq"), 1);
    assert_eq!(text(field(row, "author"), "id"), "u_fake0001");
}

#[test]
fn a_second_delivery_of_a_mutation_id_succeeds_and_keeps_one_row() {
    let h = start(&[]);
    let (_, first) = write(&h, &message("m-fake-1", "A made-up hello."));
    let (s, again) = write(&h, &message("m-fake-1", "A made-up hello, sent again."));
    assert_eq!(s, 200);
    assert_eq!(field(&again, "applied"), &Value::Bool(false));
    assert_eq!(field(&again, "row"), field(&first, "row"));
    let held = all(&h, "messages");
    assert_eq!(held.len(), 1);
    assert_eq!(text(field(&held[0], "fields"), "text"), "A made-up hello.");
}

#[test]
fn a_state_write_applies_against_the_version_its_writer_saw() {
    let h = start(&[]);
    let (s, v) = write(&h, &topic(None, "t-fake-1", "Made-up plans"));
    assert_eq!(s, 200, "{v:?}");
    assert_eq!(int(field(&v, "row"), "version"), 1);
    let (s, v) = write(&h, &topic(Some(1), "t-fake-2", "Made-up lunch"));
    assert_eq!(s, 200, "{v:?}");
    assert_eq!(int(field(&v, "row"), "version"), 2);
    assert_eq!(
        text(field(field(&v, "row"), "fields"), "_version"),
        "page-kept"
    );
}

#[test]
fn a_state_write_against_an_old_version_is_refused_with_the_current_row() {
    let h = start(&[]);
    write(&h, &topic(None, "t-fake-1", "Made-up plans"));
    write(&h, &topic(Some(1), "t-fake-2", "Phone topic"));
    let (s, v) = write(&h, &topic(Some(1), "t-fake-3", "Laptop topic"));
    assert_eq!(s, 409);
    assert_eq!(field(&v, "conflict"), &Value::Bool(true));
    assert_eq!(
        text(field(field(&v, "row"), "fields"), "topic"),
        "Phone topic"
    );
    // Conflict recovery: the reader sends their version again against the
    // phone's, with a new mutation id, and the host applies it.
    let (s, v) = write(&h, &topic(Some(2), "t-fake-4", "Laptop topic"));
    assert_eq!(s, 200);
    assert_eq!(int(field(&v, "row"), "version"), 3);
}

#[test]
fn a_new_state_row_written_twice_without_a_base_is_refused_the_second_time() {
    let h = start(&[]);
    write(&h, &topic(None, "t-fake-1", "First"));
    let (s, v) = write(&h, &topic(None, "t-fake-2", "Second"));
    assert_eq!(s, 409);
    assert_eq!(text(field(field(&v, "row"), "fields"), "topic"), "First");
}

#[test]
fn reads_after_a_cursor_return_exactly_the_newer_rows_in_order_across_pages() {
    let h = start(&[]);
    write(&h, &message("m-fake-old", "Read before the flight."));
    let (_, first) = get(&h, "/api/changes?collection=messages");
    let cursor = text(&first, "cursor");
    assert_eq!(cursor, "fake-store-1:1");
    for i in 0..30 {
        write_as(
            &h,
            "u_fake0002",
            &message(&format!("m-fake-{i:02}"), "Written meanwhile."),
        );
    }
    let mut seen = Vec::new();
    let mut at = cursor;
    loop {
        let (s, v) = get(
            &h,
            &format!("/api/changes?collection=messages&after={at}&limit=7"),
        );
        assert_eq!(s, 200);
        seen.extend(rows(&v).iter().map(|r| text(r, "id")));
        at = text(&v, "cursor");
        if field(&v, "more") != &Value::Bool(true) {
            break;
        }
    }
    let want: Vec<String> = (0..30).map(|i| format!("m-fake-{i:02}")).collect();
    assert_eq!(seen, want);
    assert_eq!(at, "fake-store-1:31");
    let (_, after_last) = get(&h, &format!("/api/changes?collection=messages&after={at}"));
    assert!(rows(&after_last).is_empty());
    assert_eq!(text(&after_last, "cursor"), at);
}

#[test]
fn reads_keep_each_collection_apart() {
    let h = start(&[]);
    write(&h, &message("m-fake-1", "A message."));
    write(&h, &topic(None, "t-fake-1", "A topic"));
    assert_eq!(all(&h, "messages").len(), 1);
    assert_eq!(all(&h, "channels").len(), 1);
    assert!(all(&h, "photos").is_empty());
}

// The switches.

#[test]
fn the_drop_switch_applies_the_write_but_sends_no_answer() {
    let h = start(&[]);
    control(&h, r#"{"drop_answers":1}"#);
    let (s, _) = write(&h, &message("m-fake-1", "Lost answer."));
    assert_eq!(s, 0, "the answer should have been dropped");
    assert_eq!(all(&h, "messages").len(), 1);
    // The page sends again after reconnecting: success without a second row.
    let (s, v) = write(&h, &message("m-fake-1", "Lost answer."));
    assert_eq!(s, 200);
    assert_eq!(field(&v, "applied"), &Value::Bool(false));
    assert_eq!(all(&h, "messages").len(), 1);
    assert_eq!(int(&control(&h, "{}"), "drop_answers"), 0);
}

#[test]
fn the_deliver_twice_switch_keeps_one_row_and_one_place_in_the_sequence() {
    let h = start(&[]);
    control(&h, r#"{"deliver_twice":1}"#);
    let (s, v) = write(&h, &message("m-fake-1", "Sent once, delivered twice."));
    assert_eq!(s, 200);
    // The answer is the second handling's: already applied.
    assert_eq!(field(&v, "applied"), &Value::Bool(false));
    let held = all(&h, "messages");
    assert_eq!(held.len(), 1);
    assert_eq!(int(&held[0], "seq"), 1);
    let (_, v) = write(&h, &message("m-fake-2", "Next one."));
    assert_eq!(int(field(&v, "row"), "seq"), 2);
}

#[test]
fn the_deliver_twice_switch_never_applies_a_state_write_twice() {
    let h = start(&[]);
    write(&h, &topic(None, "t-fake-1", "One"));
    control(&h, r#"{"deliver_twice":1}"#);
    let (s, v) = write(&h, &topic(Some(1), "t-fake-2", "Two"));
    assert_eq!(s, 200, "{v:?}");
    assert_eq!(int(field(&v, "row"), "version"), 2);
}

#[test]
fn the_change_switch_moves_a_row_behind_the_page_and_refuses_its_old_base() {
    let h = start(&[]);
    write(&h, &topic(None, "t-fake-1", "Mine"));
    let (_, read) = get(&h, "/api/changes?collection=channels");
    let cursor = text(&read, "cursor");
    control(
        &h,
        r#"{"change":{"collection":"channels","id":"general","fields":{"topic":"Another device"}}}"#,
    );
    let (_, v) = get(
        &h,
        &format!("/api/changes?collection=channels&after={cursor}"),
    );
    let changed = rows(&v);
    assert_eq!(changed.len(), 1);
    assert_eq!(int(&changed[0], "version"), 2);
    assert_eq!(int(&changed[0], "seq"), 2);
    let (s, v) = write(&h, &topic(Some(1), "t-fake-2", "Mine again"));
    assert_eq!(s, 409);
    assert_eq!(
        text(field(field(&v, "row"), "fields"), "topic"),
        "Another device"
    );
}

#[test]
fn the_change_switch_refuses_a_row_that_does_not_exist() {
    let h = start(&[]);
    let (s, _) = call(
        &h,
        "POST",
        "/api/control",
        &[],
        r#"{"change":{"collection":"channels","id":"general","fields":{}}}"#,
    );
    assert_eq!(s, 404);
}

#[test]
fn the_new_store_switch_refuses_old_cursors_and_rereads_from_the_start() {
    let h = start(&[]);
    write(&h, &message("m-fake-1", "One."));
    write(&h, &message("m-fake-2", "Two."));
    let (_, v) = get(&h, "/api/changes?collection=messages");
    let old = text(&v, "cursor");
    let v = control(&h, r#"{"new_store":true}"#);
    assert_eq!(text(&v, "store"), "fake-store-2");
    let (s, v) = get(&h, &format!("/api/changes?collection=messages&after={old}"));
    assert_eq!(s, 409);
    assert_eq!(field(&v, "stale_cursor"), &Value::Bool(true));
    assert_eq!(text(&v, "store"), "fake-store-2");
    let again = all(&h, "messages");
    assert_eq!(
        again.iter().map(|r| int(r, "seq")).collect::<Vec<_>>(),
        vec![1, 2]
    );
    // An outbox write the page still holds reaches the new store once.
    let (s, v) = write(&h, &message("m-fake-1", "One."));
    assert_eq!(s, 200);
    assert_eq!(field(&v, "applied"), &Value::Bool(false));
    let (s, v) = write(&h, &message("m-fake-3", "Three."));
    assert_eq!(s, 200);
    assert_eq!(int(field(&v, "row"), "seq"), 3);
}

#[test]
fn a_bad_control_call_changes_no_switch() {
    let h = start(&[]);
    let (s, _) = call(
        &h,
        "POST",
        "/api/control",
        &[],
        r#"{"drop_answers":2,"lose_rows":true}"#,
    );
    assert_eq!(s, 400);
    assert_eq!(int(&control(&h, "{}"), "drop_answers"), 0);
}

// The rules it breaks on purpose, so a browser case can show it fails
// against a host that does not keep the matching rule.

#[test]
fn the_apply_twice_break_stores_a_repeated_mutation_as_a_second_row() {
    let h = start(&[]);
    assert_eq!(
        text(&control(&h, r#"{"break":"apply_twice"}"#), "break"),
        "apply_twice"
    );
    write(&h, &message("m-fake-1", "Sent twice."));
    let (s, v) = write(&h, &message("m-fake-1", "Sent twice."));
    assert_eq!(s, 200);
    assert_eq!(field(&v, "applied"), &Value::Bool(true));
    let held = all(&h, "messages");
    assert_eq!(held.len(), 2);
    assert_eq!(text(&held[1], "id"), "m-fake-1-again-2");
}

#[test]
fn the_read_from_start_break_ignores_the_cursor() {
    let h = start(&[]);
    control(&h, r#"{"break":"read_from_start"}"#);
    write(&h, &message("m-fake-1", "One."));
    write(&h, &message("m-fake-2", "Two."));
    let (s, v) = get(&h, "/api/changes?collection=messages&after=fake-store-1:1");
    assert_eq!(s, 200);
    assert_eq!(rows(&v).len(), 2);
}

#[test]
fn the_accept_any_store_break_reads_an_old_stores_cursor() {
    let h = start(&[]);
    control(&h, r#"{"break":"accept_any_store"}"#);
    write(&h, &message("m-fake-1", "One."));
    write(&h, &message("m-fake-2", "Two."));
    control(&h, r#"{"new_store":true}"#);
    let (s, v) = get(&h, "/api/changes?collection=messages&after=fake-store-1:1");
    assert_eq!(s, 200, "{v:?}");
    assert_eq!(rows(&v).len(), 1);
}

#[test]
fn the_ignore_base_break_applies_a_write_against_an_old_version() {
    let h = start(&[]);
    control(&h, r#"{"break":"ignore_base"}"#);
    write(&h, &topic(None, "t-fake-1", "First"));
    write(&h, &topic(Some(1), "t-fake-2", "Second"));
    let (s, v) = write(&h, &topic(Some(1), "t-fake-3", "Written blind"));
    assert_eq!(s, 200, "{v:?}");
    assert_eq!(int(field(&v, "row"), "version"), 3);
}

#[test]
fn the_append_replaces_break_keeps_only_the_writers_newest_row() {
    let h = start(&[]);
    control(&h, r#"{"break":"append_replaces"}"#);
    write(&h, &message("m-fake-1", "From the laptop."));
    write_as(&h, "u_fake0002", &message("m-fake-9", "Another reader's."));
    let (s, v) = write(&h, &message("m-fake-2", "From the phone."));
    assert_eq!(s, 200, "{v:?}");
    let ids: Vec<String> = all(&h, "messages").iter().map(|r| text(r, "id")).collect();
    assert_eq!(ids, ["m-fake-9", "m-fake-2"]);
}

#[test]
fn the_none_break_keeps_every_rule_again() {
    let h = start(&[]);
    control(&h, r#"{"break":"apply_twice"}"#);
    assert_eq!(text(&control(&h, r#"{"break":"none"}"#), "break"), "none");
    write(&h, &message("m-fake-1", "Once."));
    write(&h, &message("m-fake-1", "Once."));
    assert_eq!(all(&h, "messages").len(), 1);
}

#[test]
fn a_break_naming_no_rule_changes_nothing() {
    let h = start(&[]);
    let (s, _) = call(&h, "POST", "/api/control", &[], r#"{"break":"lose_rows"}"#);
    assert_eq!(s, 400);
    assert_eq!(text(&control(&h, "{}"), "break"), "none");
}

// What reaches git.

#[test]
fn the_rows_file_is_what_the_fake_adapter_pulls_with_one_row_per_mutation() {
    let r = root("rows-file");
    let dir = r.join("host");
    let h = start(&["--rows", dir.to_str().unwrap()]);
    control(&h, r#"{"deliver_twice":1}"#);
    write(&h, &message("m-fake-1", "Delivered twice."));
    write(&h, &message("m-fake-1", "Delivered twice."));
    write(
        &h,
        r#"{"collection":"messages","kind":"append","mutation":"m-fake-2","fields":{"text":"With a page key.","_version":3,"_seen":["x"]}}"#,
    );
    let o = pull_through_fake_adapter(&dir, "messages");
    let pulled: Vec<Value> = o
        .lines()
        .map(parse)
        .filter(|v| *field(v, "row") != Value::Null)
        .collect();
    assert_eq!(pulled.len(), 2, "{o}");
    for p in &pulled {
        let row = field(p, "row");
        sitesync_sdk::protocol::check_row(row).unwrap();
        let Value::Obj(f) = field(row, "fields") else {
            panic!("no fields")
        };
        assert!(f.keys().all(|k| !k.starts_with('_')), "{row:?}");
    }
    assert_eq!(text(field(&pulled[0], "row"), "id"), "m-fake-1");
    assert_eq!(text(field(&pulled[1], "row"), "id"), "m-fake-2");
}

fn pull_through_fake_adapter(host: &Path, collection: &str) -> String {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sitesync-fake-adapter"))
        .env_clear()
        .env("SITESYNC_FAKE_HOST", host)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let req = format!(r#"{{"v":1,"op":"pull","collection":"{collection}","cursor":null}}"#);
    c.stdin.take().unwrap().write_all(req.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    String::from_utf8(o.stdout).unwrap()
}

// The files it serves.

#[test]
fn it_serves_the_site_folder_on_its_own_origin() {
    let r = root("site");
    fs::write(
        r.join("index.html"),
        "<!doctype html><title>Made-up page</title>",
    )
    .unwrap();
    fs::write(r.join("app.js"), "export const fake = 1;").unwrap();
    let h = start(&["--site", r.to_str().unwrap()]);
    let answer = raw(&h, b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("text/html"));
    assert!(answer.ends_with("<title>Made-up page</title>"));
    let answer = raw(&h, b"GET /app.js HTTP/1.1\r\n\r\n");
    assert!(answer.contains("text/javascript"), "{answer}");
    assert!(answer.contains("Cache-Control: no-store"));
}

// Attacks it refuses.

#[test]
fn a_path_out_of_the_site_folder_is_refused() {
    let r = root("traversal");
    let site = r.join("site");
    fs::create_dir_all(&site).unwrap();
    fs::write(site.join("index.html"), "page").unwrap();
    fs::write(r.join("secret.txt"), "made-up secret").unwrap();
    std::os::unix::fs::symlink(r.join("secret.txt"), site.join("link.txt")).unwrap();
    fs::write(site.join(".hidden"), "made-up secret").unwrap();
    let h = start(&["--site", site.to_str().unwrap()]);
    for p in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/link.txt",
        "/.hidden",
        "/a\\..\\secret.txt",
    ] {
        let answer = raw(&h, format!("GET {p} HTTP/1.1\r\n\r\n").as_bytes());
        assert!(answer.starts_with("HTTP/1.1 404"), "{p}: {answer}");
        assert!(!answer.contains("made-up secret"), "{p}");
    }
}

#[test]
fn a_write_without_an_author_header_is_refused() {
    let h = start(&[]);
    let (s, _) = call(
        &h,
        "POST",
        "/api/write",
        &[],
        &message("m-fake-1", "Anonymous."),
    );
    assert_eq!(s, 400);
    assert!(all(&h, "messages").is_empty());
}

#[test]
fn an_author_in_the_body_is_refused() {
    let h = start(&[]);
    let (s, _) = write(
        &h,
        r#"{"collection":"messages","kind":"append","mutation":"m-fake-1","author":"u_fake0002","fields":{}}"#,
    );
    assert_eq!(s, 400);
}

#[test]
fn ids_outside_the_adapters_alphabet_are_refused() {
    let h = start(&[]);
    for (col, mutation) in [
        ("messages", "../m"),
        ("messages", "m fake"),
        ("../messages", "m-fake-1"),
        ("messages", &"m".repeat(65)),
    ] {
        let body = format!(
            r#"{{"collection":"{col}","kind":"append","mutation":"{mutation}","fields":{{}}}}"#
        );
        let (s, _) = write(&h, &body);
        assert_eq!(s, 400, "{col} {mutation}");
    }
    let (s, _) = write_as(&h, "u/fake", &message("m-fake-1", "Bad author."));
    assert_eq!(s, 400);
}

#[test]
fn an_append_write_into_a_state_collection_is_refused() {
    let h = start(&[]);
    write(&h, &topic(None, "t-fake-1", "Guarded"));
    // An append write would skip the version check on the state row.
    let (s, _) = write(
        &h,
        r#"{"collection":"channels","kind":"append","mutation":"general","fields":{"topic":"Overwritten"}}"#,
    );
    assert_eq!(s, 400);
    assert_eq!(
        text(field(&all(&h, "channels")[0], "fields"), "topic"),
        "Guarded"
    );
}

#[test]
fn an_append_write_whose_id_differs_from_its_mutation_is_refused() {
    let h = start(&[]);
    write(&h, &message("m-fake-1", "Original."));
    let (s, _) = write(
        &h,
        r#"{"collection":"messages","kind":"append","mutation":"m-fake-2","id":"m-fake-1","fields":{"text":"Replaced."}}"#,
    );
    assert_eq!(s, 400);
    assert_eq!(
        text(field(&all(&h, "messages")[0], "fields"), "text"),
        "Original."
    );
}

#[test]
fn an_oversized_body_is_refused_before_it_is_read() {
    let h = start(&[]);
    let answer = raw(
        &h,
        b"POST /api/write HTTP/1.1\r\nx-fake-author: u_fake0001\r\nContent-Length: 999999999\r\n\r\n",
    );
    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
}

#[test]
fn a_chunked_body_is_refused() {
    let h = start(&[]);
    let answer = raw(
        &h,
        b"POST /api/write HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    );
    assert!(answer.starts_with("HTTP/1.1 411"), "{answer}");
}

#[test]
fn an_overlong_header_line_is_refused() {
    let h = start(&[]);
    let mut req = b"GET /api/store HTTP/1.1\r\nx-pad: ".to_vec();
    req.extend(std::iter::repeat_n(b'a', 10_000));
    req.extend_from_slice(b"\r\n\r\n");
    let answer = raw(&h, &req);
    assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
}

#[test]
fn a_body_that_is_not_json_is_refused() {
    let h = start(&[]);
    let (s, _) = call(
        &h,
        "POST",
        "/api/write",
        &[("x-fake-author", "u_fake0001")],
        "not json",
    );
    assert_eq!(s, 400);
}

#[test]
fn a_cursor_escaped_as_a_browser_sends_it_is_read() {
    let h = start(&[]);
    write(&h, &message("m-fake-1", "One."));
    write(&h, &message("m-fake-2", "Two."));
    let (s, v) = get(
        &h,
        "/api/changes?collection=messages&after=fake-store-1%3A1",
    );
    assert_eq!(s, 200, "{v:?}");
    assert_eq!(rows(&v).len(), 1);
    let (s, _) = get(&h, "/api/changes?collection=messages&after=fake-store-1%3");
    assert_eq!(s, 400);
    let (s, _) = get(&h, "/api/changes?collection=messages&after=%FF");
    assert_eq!(s, 400);
}

#[test]
fn a_malformed_or_future_cursor_is_refused() {
    let h = start(&[]);
    write(&h, &message("m-fake-1", "One."));
    let (s, _) = get(&h, "/api/changes?collection=messages&after=nonsense");
    assert_eq!(s, 400);
    // A cursor past the host's sequence did not come from this store.
    let (s, v) = get(&h, "/api/changes?collection=messages&after=fake-store-1:99");
    assert_eq!(s, 409);
    assert_eq!(field(&v, "stale_cursor"), &Value::Bool(true));
    let (s, _) = get(&h, "/api/changes?collection=messages&limit=0");
    assert_eq!(s, 400);
}

#[test]
fn a_write_is_never_taken_from_a_get() {
    let h = start(&[]);
    let (s, _) = get(&h, "/api/write");
    assert_eq!(s, 405);
}

/// A made-up SHA-256: the host stores a file under the hash its writer
/// names, and the browser case checks the hash.
const FAKE_SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn upload(h: &Host, sha: &str, bytes: &str) -> (u16, Value) {
    let (s, b) = call(
        h,
        "POST",
        &format!("/api/upload?sha256={sha}"),
        &[("x-fake-author", "u_fake0001")],
        bytes,
    );
    (s, parse(&b))
}

fn stored(h: &Host) -> Vec<Value> {
    let (s, v) = get(h, "/api/uploads");
    assert_eq!(s, 200);
    match field(&v, "uploads") {
        Value::Arr(a) => a.clone(),
        x => panic!("uploads is not a list: {x:?}"),
    }
}

#[test]
fn an_upload_is_stored_once_under_its_hash_and_answers_one_reference() {
    let h = start(&[]);
    let (s, first) = upload(&h, FAKE_SHA, "made-up photo bytes");
    assert_eq!(s, 200);
    assert_eq!(field(&first, "applied"), &Value::Bool(true));
    assert_eq!(int(&first, "size"), 19);
    let reference = text(&first, "ref");
    assert_eq!(reference, format!("fake-upload-{}", &FAKE_SHA[..32]));

    let (s, again) = upload(&h, FAKE_SHA, "made-up photo bytes");
    assert_eq!(s, 200);
    assert_eq!(field(&again, "applied"), &Value::Bool(false));
    assert_eq!(text(&again, "ref"), reference);

    let up = stored(&h);
    assert_eq!(up.len(), 1);
    assert_eq!(text(&up[0], "sha256"), FAKE_SHA);
    assert_eq!(int(&up[0], "deliveries"), 2);
    let hex: String = "made-up photo bytes"
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(text(&up[0], "hex"), hex);
}

#[test]
fn an_upload_without_an_author_a_hash_or_bytes_is_refused() {
    let h = start(&[]);
    let path = format!("/api/upload?sha256={FAKE_SHA}");
    let (s, _) = call(&h, "POST", &path, &[], "made-up bytes");
    assert_eq!(s, 400);
    for sha in ["", "ABC", &FAKE_SHA.to_uppercase(), &FAKE_SHA[..63], "../x"] {
        let (s, _) = upload(&h, sha, "made-up bytes");
        assert_eq!(s, 400, "{sha}");
    }
    let (s, _) = upload(&h, FAKE_SHA, "");
    assert_eq!(s, 400);
    assert!(stored(&h).is_empty());
}

#[test]
fn the_fail_uploads_switch_stores_nothing_until_a_later_delivery() {
    let h = start(&[]);
    control(&h, r#"{"fail_uploads":1}"#);
    let (s, _) = upload(&h, FAKE_SHA, "made-up photo bytes");
    assert_eq!(s, 503);
    assert!(stored(&h).is_empty(), "a failed upload stored the file");
    assert_eq!(int(&control(&h, "{}"), "fail_uploads"), 0);
    let (s, v) = upload(&h, FAKE_SHA, "made-up photo bytes");
    assert_eq!(s, 200);
    assert_eq!(field(&v, "applied"), &Value::Bool(true));
    assert_eq!(int(&stored(&h)[0], "deliveries"), 1);
}

#[test]
fn the_drop_upload_answers_switch_stores_the_file_but_sends_no_answer() {
    let h = start(&[]);
    control(&h, r#"{"drop_upload_answers":1}"#);
    let path = format!("/api/upload?sha256={FAKE_SHA}");
    let (s, _) = call(
        &h,
        "POST",
        &path,
        &[("x-fake-author", "u_fake0001")],
        "made-up photo bytes",
    );
    assert_eq!(s, 0, "the answer should have been dropped");
    assert_eq!(stored(&h).len(), 1);
    // The page sends the file again: the same reference, no second copy.
    let (s, v) = upload(&h, FAKE_SHA, "made-up photo bytes");
    assert_eq!(s, 200);
    assert_eq!(field(&v, "applied"), &Value::Bool(false));
    assert_eq!(text(&v, "ref"), format!("fake-upload-{}", &FAKE_SHA[..32]));
    let up = stored(&h);
    assert_eq!(up.len(), 1);
    assert_eq!(int(&up[0], "deliveries"), 2);
    assert_eq!(int(&control(&h, "{}"), "drop_upload_answers"), 0);
}

#[test]
fn the_upload_switches_leave_writes_alone() {
    let h = start(&[]);
    control(&h, r#"{"fail_uploads":1,"drop_upload_answers":1}"#);
    let (s, _) = write(&h, &message("m-fake-1", "No file here."));
    assert_eq!(s, 200);
    let sw = control(&h, "{}");
    assert_eq!(int(&sw, "fail_uploads"), 1);
    assert_eq!(int(&sw, "drop_upload_answers"), 1);
}

// The whole-document stand-in.

fn document(h: &Host, author: &str) -> Vec<Value> {
    let (s, b) = call(
        h,
        "GET",
        "/api/document?collection=messages",
        &[("x-fake-author", author)],
        "",
    );
    assert_eq!(s, 200, "{b}");
    rows(&parse(&b))
}

fn put_document(h: &Host, author: &str, body: &str) -> (u16, String) {
    call(
        h,
        "PUT",
        "/api/document?collection=messages",
        &[("x-fake-author", author)],
        body,
    )
}

fn doc_row(id: &str, words: &str) -> String {
    format!(r#"{{"id":"{id}","at":"2026-12-28T09:00:00Z","fields":{{"text":"{words}"}}}}"#)
}

#[test]
fn the_document_host_refuses_a_row_write_and_names_its_model() {
    let h = start(&["--writes", "document"]);
    let (s, _) = write(&h, &message("m-fake-1", "A made-up hello."));
    assert_eq!(s, 405);
    assert_eq!(text(&get(&h, "/api/store").1, "writes"), "document");
    assert_eq!(text(&get(&start(&[]), "/api/store").1, "writes"), "rows");
    let (s, _) = put_document(&start(&[]), "u_fake0001", r#"{"rows":[]}"#);
    assert_eq!(s, 405);
}

#[test]
fn two_writes_from_one_snapshot_leave_only_the_second_row() {
    let h = start(&["--writes", "document"]);
    // Both devices read the same empty document.
    assert!(document(&h, "u_fake0001").is_empty());
    let (s, b) = put_document(
        &h,
        "u_fake0001",
        &format!(r#"{{"rows":[{}]}}"#, doc_row("m-fake-a", "From A.")),
    );
    assert_eq!(s, 200, "{b}");
    assert_eq!(document(&h, "u_fake0001").len(), 1);
    // B writes from its stale, empty snapshot; nothing refuses it.
    let (s, b) = put_document(
        &h,
        "u_fake0001",
        &format!(r#"{{"rows":[{}]}}"#, doc_row("m-fake-b", "From B.")),
    );
    assert_eq!(s, 200, "{b}");
    let ids: Vec<String> = all(&h, "messages").iter().map(|r| text(r, "id")).collect();
    assert_eq!(ids, ["m-fake-b"]);
}

#[test]
fn a_document_write_keeps_unchanged_rows_in_place_and_other_readers_rows() {
    let h = start(&["--writes", "document"]);
    put_document(
        &h,
        "u_fake0002",
        &format!(
            r#"{{"rows":[{}]}}"#,
            doc_row("m-fake-z", "Another reader's.")
        ),
    );
    put_document(
        &h,
        "u_fake0001",
        &format!(r#"{{"rows":[{}]}}"#, doc_row("m-fake-a", "From A.")),
    );
    let before = all(&h, "messages");
    put_document(
        &h,
        "u_fake0001",
        &format!(
            r#"{{"rows":[{},{}]}}"#,
            doc_row("m-fake-a", "From A."),
            doc_row("m-fake-b", "From B.")
        ),
    );
    let after = all(&h, "messages");
    assert_eq!(after.len(), 3);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(document(&h, "u_fake0002").len(), 1);
}

#[test]
fn a_bad_document_changes_nothing() {
    let h = start(&["--writes", "document"]);
    put_document(
        &h,
        "u_fake0001",
        &format!(r#"{{"rows":[{}]}}"#, doc_row("m-fake-a", "From A.")),
    );
    put_document(
        &h,
        "u_fake0002",
        &format!(r#"{{"rows":[{}]}}"#, doc_row("m-fake-z", "Theirs.")),
    );
    for bad in [
        format!(
            r#"{{"rows":[{},{}]}}"#,
            doc_row("m-fake-b", "One."),
            doc_row("m-fake-b", "Twice.")
        ),
        format!(
            r#"{{"rows":[{}]}}"#,
            doc_row("m-fake-z", "Taking another reader's row.")
        ),
        format!(r#"{{"rows":[{}]}}"#, doc_row("../m", "A path for an id.")),
        r#"{"rows":[{"id":"m-fake-c","fields":{},"version":3}]}"#.to_string(),
        r#"{"rows":[],"base":1}"#.to_string(),
    ] {
        let (s, b) = put_document(&h, "u_fake0001", &bad);
        assert_eq!(s, 400, "{bad}: {b}");
    }
    let ids: Vec<String> = all(&h, "messages").iter().map(|r| text(r, "id")).collect();
    assert_eq!(ids, ["m-fake-a", "m-fake-z"]);
    let (s, _) = call(&h, "GET", "/api/document?collection=messages", &[], "");
    assert_eq!(s, 400);
}
