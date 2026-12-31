#![forbid(unsafe_code)]
//! A stand-in host for the offline-sync conformance fixture. It is not a
//! host for any real service, and it keeps every row in memory.
//!
//! It keeps the host's half of the `offline-sync` contract: each mutation
//! id is applied at most once, a `state` write is applied only against the
//! version its writer saw, and changed rows are read after a cursor that
//! names the store and a position in the host's own sequence. Each row it
//! answers carries `version` and `seq`, as the columns a ChatGPT Site's
//! `rows` table adds, and a page may keep keys such as `_version` in a
//! row's fields, as a Claude artifact page does.
//!
//! ```text
//! sitesync-fake-sync-host [--port N] [--site DIR] [--rows DIR] [--writes rows|document]
//! ```
//!
//! It listens on 127.0.0.1 only, on port N (0, the default, lets the system
//! choose), and prints one line, `{"listening":"http://127.0.0.1:<port>"}`,
//! before it serves. It answers HTTP/1.1, one request per connection:
//!
//! - `POST /api/write`: one write, `{"collection", "kind": "append" |
//!   "state", "mutation", "id", "base", "at", "fields"}`. The writer's id
//!   comes from the `x-fake-author` header, never from the body, as a real
//!   host takes it from its own sign-in. An `append` row's id is its
//!   mutation id. Answers `{"ok":true,"applied":true|false,"row":…}`, or
//!   status 409 with `{"ok":false,"conflict":true,"row":…}`.
//! - `GET /api/changes?collection=C&after=CURSOR&limit=N`: the rows of C
//!   changed after CURSOR, in sequence order, with `cursor` and `more`. No
//!   `after` reads from the start. A cursor from another store gets status
//!   409 with `{"ok":false,"stale_cursor":true,"store":…}`.
//! - `POST /api/upload?sha256=HEX`: one file, its bytes as the body, under
//!   the SHA-256 the page names in 64 lowercase hex digits. The writer comes
//!   from `x-fake-author`, as for a write. The first delivery stores the
//!   file; a later delivery of the same hash stores nothing and answers the
//!   same reference. Answers `{"ok":true,"applied":true|false,"ref":…,
//!   "size":…}`. The host does not hash the bytes itself, since it has no
//!   SHA-256 without a crate; a fixture case checks the hash from
//!   `GET /api/uploads`.
//! - `GET /api/uploads`: every stored file: `sha256`, `ref`, `size`,
//!   `deliveries` and its bytes as `hex`.
//! - `GET /api/store`: the store's identity, and `writes`, the write model.
//! - `GET /api/control` and `POST /api/control`: the switches, below.
//! - Any other `GET` serves a file from `--site DIR`, so a test page and the
//!   host share one origin on `localhost`.
//!
//! The switches a test sets with `POST /api/control`:
//!
//! - `{"drop_answers": N}`: apply the next N writes, then close each
//!   connection without an answer.
//! - `{"deliver_twice": N}`: handle each of the next N writes twice, as a
//!   network that repeats a request, and answer the second handling.
//! - `{"fail_uploads": N}`: answer each of the next N uploads with status
//!   503 and store nothing, as a host that could not take the file.
//! - `{"drop_upload_answers": N}`: store each of the next N uploads, then
//!   close the connection without an answer, as a network that lost it.
//! - `{"change": {"collection", "id", "fields"}}`: change a row behind every
//!   page's back, as another device would, which moves its version and its
//!   place in the sequence.
//! - `{"new_store": true}`: become a new store holding the same rows, as a
//!   copy published again and refilled with `plan --restore`. Rows are
//!   numbered again from 1 and every older cursor is refused.
//! - `{"break": RULE}`: break one rule of the contract on purpose, so a
//!   conformance case can show it fails against a host that does not keep
//!   that rule. `"none"` keeps every rule again. The rules:
//!   - `apply_twice`: a repeated mutation id is applied again, as a new row.
//!   - `read_from_start`: a read ignores its cursor and answers every row.
//!   - `accept_any_store`: a cursor from another store is read as if it
//!     were this store's, never refused.
//!   - `ignore_base`: a `state` write is applied whatever version it names.
//!   - `append_replaces`: an `append` write first removes every other row
//!     its writer holds in that collection, as a page that writes the
//!     reader's whole document from an old snapshot would.
//!
//! With `--writes document`, the host is a synthetic stand-in for a host
//! that saves a reader's rows only as one whole document, with no atomic
//! append and no conditional write: the model `docs/adapters.md` describes
//! for a Claude artifact's database. It models only that documented save,
//! not any real host. `POST /api/write` is refused, and a page uses:
//!
//! - `GET /api/document?collection=C`: `{"ok":true,"rows":[…]}`, the rows of
//!   C the `x-fake-author` reader holds, in sequence order, each with `id`,
//!   `at` when it has one, and `fields`. It answers no version.
//! - `PUT /api/document?collection=C`: `{"rows":[…]}` in the same form
//!   replaces that reader's rows of C. A row missing from the body is
//!   removed; a new or changed row takes the next place in the sequence.
//!   Nothing makes the write conditional on what its writer read.
//!
//! `GET /api/changes` and `--rows` still report every row the host holds.
//!
//! With `--rows DIR`, every change rewrites `DIR/<collection>.jsonl` with
//! the collection's rows in the form `sitesync-fake-adapter` serves from
//! `SITESYNC_FAKE_HOST`, without `version`, `seq` or any field whose name
//! starts with `_`, so a `sitesync pull` through the fake adapter reads what
//! the page wrote.

use sitesync_sdk::json::{self, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The largest request body the host reads.
const MAX_BODY: usize = 1 << 20;
/// The largest request line or header line the host reads.
const MAX_LINE: usize = 8 << 10;
/// The most header lines in one request.
const MAX_HEADERS: usize = 64;
/// The most rows one read after a cursor answers.
const MAX_LIMIT: usize = 1000;

#[derive(Clone)]
struct Row {
    collection: String,
    id: String,
    mutation: String,
    author: String,
    author_name: Option<String>,
    at: Option<String>,
    fields: BTreeMap<String, Value>,
    version: i64,
    seq: i64,
}

impl Row {
    fn to_value(&self) -> Value {
        let mut o = BTreeMap::new();
        o.insert("collection".into(), Value::Str(self.collection.clone()));
        o.insert("id".into(), Value::Str(self.id.clone()));
        o.insert("mutation".into(), Value::Str(self.mutation.clone()));
        let mut a = BTreeMap::new();
        a.insert("id".into(), Value::Str(self.author.clone()));
        if let Some(n) = &self.author_name {
            a.insert("name".into(), Value::Str(n.clone()));
        }
        o.insert("author".into(), Value::Obj(a));
        if let Some(at) = &self.at {
            o.insert("at".into(), Value::Str(at.clone()));
        }
        o.insert("fields".into(), Value::Obj(self.fields.clone()));
        o.insert("version".into(), Value::Int(self.version));
        o.insert("seq".into(), Value::Int(self.seq));
        Value::Obj(o)
    }

    /// The row as `sitesync-fake-adapter` answers it in a pull.
    fn to_pull_row(&self) -> Value {
        let mut o = BTreeMap::new();
        o.insert("id".into(), Value::Str(self.id.clone()));
        if let Some(at) = &self.at {
            o.insert("at".into(), Value::Str(at.clone()));
        }
        let mut a = BTreeMap::new();
        a.insert("id".into(), Value::Str(self.author.clone()));
        if let Some(n) = &self.author_name {
            a.insert("name".into(), Value::Str(n.clone()));
        }
        o.insert("author".into(), Value::Obj(a));
        let fields = self
            .fields
            .iter()
            .filter(|(k, _)| !k.starts_with('_'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        o.insert("fields".into(), Value::Obj(fields));
        Value::Obj(o)
    }
}

/// A rule of the contract the host can be told to break.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Broken {
    #[default]
    None,
    ApplyTwice,
    ReadFromStart,
    AcceptAnyStore,
    IgnoreBase,
    AppendReplaces,
}

impl Broken {
    const ALL: [(Broken, &'static str); 6] = [
        (Broken::None, "none"),
        (Broken::ApplyTwice, "apply_twice"),
        (Broken::ReadFromStart, "read_from_start"),
        (Broken::AcceptAnyStore, "accept_any_store"),
        (Broken::IgnoreBase, "ignore_base"),
        (Broken::AppendReplaces, "append_replaces"),
    ];

    fn name(self) -> &'static str {
        Broken::ALL
            .iter()
            .find(|(b, _)| *b == self)
            .map_or("none", |(_, n)| n)
    }

    fn parse(s: &str) -> Option<Broken> {
        Broken::ALL.iter().find(|(_, n)| *n == s).map(|(b, _)| *b)
    }
}

/// A file a page uploaded.
struct Upload {
    reference: String,
    bytes: Vec<u8>,
    deliveries: i64,
}

#[derive(Default)]
struct Host {
    /// Which store this is; the n in `fake-store-<n>`.
    generation: u32,
    /// The last number the sequence gave out.
    seq: i64,
    /// Rows by collection, then id.
    rows: BTreeMap<String, BTreeMap<String, Row>>,
    /// Each collection's kind, fixed by its first write.
    kinds: BTreeMap<String, String>,
    /// Each applied mutation id and the row as that write left it.
    applied: BTreeMap<String, Row>,
    /// Stored files by the SHA-256 their writer named.
    uploads: BTreeMap<String, Upload>,
    drop_answers: i64,
    deliver_twice: i64,
    fail_uploads: i64,
    drop_upload_answers: i64,
    /// The rule the host breaks on purpose, if any.
    broken: Broken,
    rows_dir: Option<PathBuf>,
    /// Whether pages save a reader's rows as one whole document.
    whole_document: bool,
}

impl Host {
    fn store(&self) -> String {
        format!("fake-store-{}", self.generation)
    }

    fn next_seq(&mut self) -> i64 {
        self.seq += 1;
        self.seq
    }

    /// Rewrite the `--rows` file of `collection`.
    fn export(&self, collection: &str) -> Result<(), String> {
        let Some(dir) = &self.rows_dir else {
            return Ok(());
        };
        let mut rows: Vec<&Row> = self
            .rows
            .get(collection)
            .map(|m| m.values().collect())
            .unwrap_or_default();
        rows.sort_by_key(|r| r.seq);
        let mut body = String::new();
        for r in rows {
            body.push_str(&json::to_string(&r.to_pull_row()));
            body.push('\n');
        }
        let file = dir.join(format!("{collection}.jsonl"));
        let part = dir.join(format!(".{collection}.jsonl.part"));
        std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&part, body))
            .and_then(|()| std::fs::rename(&part, &file))
            .map_err(|e| format!("the fake host could not write its rows file: {e}"))
    }
}

struct Request {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

struct Answer {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Answer {
    fn json(status: u16, v: &Value) -> Self {
        let mut body = json::to_string(v).into_bytes();
        body.push(b'\n');
        Answer {
            status,
            content_type: "application/json",
            body,
        }
    }

    fn error(status: u16, message: &str) -> Self {
        let mut o = BTreeMap::new();
        o.insert("ok".into(), Value::Bool(false));
        o.insert("error".into(), Value::Str(message.into()));
        Answer::json(status, &Value::Obj(o))
    }
}

fn main() {
    let mut port: u16 = 0;
    let mut site: Option<PathBuf> = None;
    let mut rows_dir: Option<PathBuf> = None;
    let mut whole_document = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let value = args.next();
        match (a.as_str(), value) {
            ("--port", Some(v)) => match v.parse() {
                Ok(p) => port = p,
                Err(_) => usage(&format!("--port {v} is not a port number")),
            },
            ("--site", Some(v)) => site = Some(PathBuf::from(v)),
            ("--rows", Some(v)) => rows_dir = Some(PathBuf::from(v)),
            ("--writes", Some(v)) => match v.as_str() {
                "rows" => whole_document = false,
                "document" => whole_document = true,
                _ => usage(&format!("--writes {v} is not rows or document")),
            },
            (other, _) => usage(&format!("unknown argument {other}")),
        }
    }
    let site =
        site.map(|s| std::fs::canonicalize(&s).unwrap_or_else(|_| usage("--site is not a folder")));
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|e| {
        eprintln!("sitesync-fake-sync-host: cannot listen on 127.0.0.1:{port}: {e}");
        std::process::exit(1);
    });
    let local = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    println!(r#"{{"listening":"http://127.0.0.1:{local}"}}"#);
    let _ = std::io::stdout().flush();
    let host = Arc::new(Mutex::new(Host {
        generation: 1,
        rows_dir,
        whole_document,
        ..Host::default()
    }));
    let site = Arc::new(site);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let host = Arc::clone(&host);
        let site = Arc::clone(&site);
        std::thread::spawn(move || serve(stream, &host, site.as_deref()));
    }
}

fn usage(problem: &str) -> ! {
    eprintln!("sitesync-fake-sync-host: {problem}");
    eprintln!(
        "usage: sitesync-fake-sync-host [--port N] [--site DIR] [--rows DIR] [--writes rows|document]"
    );
    std::process::exit(2);
}

fn serve(stream: TcpStream, host: &Mutex<Host>, site: Option<&Path>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let answer = match read_request(&mut reader) {
        Ok(req) => match route(&req, host, site) {
            Some(a) => a,
            // A dropped answer: close the connection without a byte.
            None => return,
        },
        Err((status, message)) => Answer::error(status, &message),
    };
    let mut stream = stream;
    let _ = write_answer(&mut stream, &answer);
}

fn write_answer(stream: &mut TcpStream, a: &Answer) -> std::io::Result<()> {
    let reason = match a.status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        a.status,
        a.content_type,
        a.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&a.body)?;
    stream.flush()
}

/// Read one line of at most [`MAX_LINE`] bytes, without its line ending.
fn read_line(r: &mut impl BufRead) -> Result<String, (u16, String)> {
    let mut buf = Vec::new();
    let n = r
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut buf)
        .map_err(|_| (400, "the request could not be read".to_string()))?;
    if n == 0 {
        return Err((400, "the request ended early".into()));
    }
    if buf.last() != Some(&b'\n') {
        return Err((400, "a request line is too long".into()));
    }
    buf.pop();
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    String::from_utf8(buf).map_err(|_| (400, "a request line is not UTF-8".to_string()))
}

fn read_request(r: &mut impl BufRead) -> Result<Request, (u16, String)> {
    let line = read_line(r)?;
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err((400, "the request line is malformed".into()));
    };
    if !version.starts_with("HTTP/1.") {
        return Err((400, "the host speaks only HTTP/1.x".into()));
    }
    let mut headers = BTreeMap::new();
    loop {
        let h = read_line(r)?;
        if h.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS {
            return Err((400, "the request has too many headers".into()));
        }
        let Some((k, v)) = h.split_once(':') else {
            return Err((400, "a header line is malformed".into()));
        };
        let k = k.trim().to_ascii_lowercase();
        if headers.insert(k, v.trim().to_string()).is_some() {
            return Err((400, "a header appears twice".into()));
        }
    }
    if headers.contains_key("transfer-encoding") {
        return Err((
            411,
            "the host reads only bodies with a Content-Length".into(),
        ));
    }
    let len = match headers.get("content-length") {
        None => 0,
        Some(v) => v
            .parse::<usize>()
            .map_err(|_| (400, "the Content-Length is not a number".to_string()))?,
    };
    if len > MAX_BODY {
        return Err((413, format!("the body is over {MAX_BODY} bytes")));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)
        .map_err(|_| (400, "the body ended early".to_string()))?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let mut q = BTreeMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let (Some(k), Some(v)) = (unescape(k), unescape(v)) else {
            return Err((400, "the query has a malformed % escape".into()));
        };
        if q.insert(k.clone(), v).is_some() {
            return Err((400, format!("the query names {k} twice")));
        }
    }
    Ok(Request {
        method: method.to_string(),
        path: path.to_string(),
        query: q,
        headers,
        body,
    })
}

/// Decode a query part as a browser's `URLSearchParams` writes it: `+` is
/// a space and `%XX` a byte. `None` for a bad escape or bytes that are not
/// UTF-8.
fn unescape(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hi = (bytes.next()? as char).to_digit(16)?;
                let lo = (bytes.next()? as char).to_digit(16)?;
                out.push(u8::try_from(hi * 16 + lo).ok()?);
            }
            _ => out.push(b),
        }
    }
    String::from_utf8(out).ok()
}

/// Answer one request, or `None` when the drop switch swallows the answer.
fn route(req: &Request, host: &Mutex<Host>, site: Option<&Path>) -> Option<Answer> {
    let mut h = host
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let a = match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/write") if h.whole_document => Answer::error(
            405,
            "this host saves a reader's rows only as a whole document: use PUT /api/document",
        ),
        ("GET", "/api/document") if h.whole_document => document_get(&h, req),
        ("PUT", "/api/document") if h.whole_document => document_put(&mut h, req),
        ("POST", "/api/write") => {
            let a = write(&mut h, req);
            if h.deliver_twice > 0 && a.status == 200 {
                h.deliver_twice -= 1;
                let again = write(&mut h, req);
                if h.drop_answers > 0 {
                    h.drop_answers -= 1;
                    return None;
                }
                return Some(again);
            }
            if h.drop_answers > 0 && a.status == 200 {
                h.drop_answers -= 1;
                return None;
            }
            a
        }
        ("POST", "/api/upload") => {
            if h.fail_uploads > 0 {
                h.fail_uploads -= 1;
                return Some(Answer::error(503, "the host could not take the file"));
            }
            let a = upload(&mut h, req);
            if h.drop_upload_answers > 0 && a.status == 200 {
                h.drop_upload_answers -= 1;
                return None;
            }
            a
        }
        ("GET", "/api/uploads") => uploads(&h),
        ("GET", "/api/changes") => changes(&h, req),
        ("GET", "/api/store") => {
            let mut o = BTreeMap::new();
            o.insert("ok".into(), Value::Bool(true));
            o.insert("store".into(), Value::Str(h.store()));
            let writes = if h.whole_document { "document" } else { "rows" };
            o.insert("writes".into(), Value::Str(writes.into()));
            Answer::json(200, &Value::Obj(o))
        }
        ("GET", "/api/control") => switches(&h),
        ("POST", "/api/control") => control(&mut h, req),
        (_, p) if p.starts_with("/api/") => Answer::error(405, "no such call"),
        ("GET", p) => {
            drop(h);
            file(site, p)
        }
        _ => Answer::error(405, "the host serves files only to GET"),
    };
    Some(a)
}

/// True for an id the adapters accept: letters, digits, `_` and `-`, at most
/// 64 characters.
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn body_object(req: &Request) -> Result<BTreeMap<String, Value>, Answer> {
    match json::parse_bytes(&req.body, json::LIMITS) {
        Ok(Value::Obj(o)) => Ok(o),
        Ok(_) => Err(Answer::error(400, "the body is not a JSON object")),
        Err(e) => Err(Answer::error(400, &format!("the body is not JSON: {e}"))),
    }
}

fn row_answer(applied: bool, row: &Row) -> Answer {
    let mut o = BTreeMap::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert("applied".into(), Value::Bool(applied));
    o.insert("row".into(), row.to_value());
    Answer::json(200, &Value::Obj(o))
}

fn write(h: &mut Host, req: &Request) -> Answer {
    let Some(author) = req.headers.get("x-fake-author").filter(|a| valid_id(a)) else {
        return Answer::error(400, "a write needs an x-fake-author header holding an id");
    };
    let author_name = req.headers.get("x-fake-author-name").cloned();
    let o = match body_object(req) {
        Ok(o) => o,
        Err(a) => return a,
    };
    for k in o.keys() {
        if ![
            "collection",
            "kind",
            "mutation",
            "id",
            "base",
            "at",
            "fields",
        ]
        .contains(&k.as_str())
        {
            return Answer::error(400, &format!("a write has the unknown key {k}"));
        }
    }
    let text = |k: &str| match o.get(k) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    };
    let Some(collection) = text("collection").filter(|c| valid_id(c)) else {
        return Answer::error(400, "a write's collection is not an id");
    };
    let Some(mutation) = text("mutation").filter(|m| valid_id(m)) else {
        return Answer::error(400, "a write's mutation is not an id");
    };
    let kind = match text("kind").as_deref() {
        Some(k @ ("append" | "state")) => k.to_string(),
        _ => return Answer::error(400, "a write's kind is not append or state"),
    };
    let fields = match o.get("fields") {
        Some(Value::Obj(f)) => f.clone(),
        _ => return Answer::error(400, "a write's fields is not an object"),
    };
    let at = match o.get("at") {
        None | Some(Value::Null) => None,
        Some(Value::Str(s)) => Some(s.clone()),
        _ => return Answer::error(400, "a write's at is not text"),
    };
    let id = match (kind.as_str(), text("id")) {
        ("append", None) => mutation.clone(),
        ("append", Some(i)) if i == mutation => i,
        ("append", Some(_)) => {
            return Answer::error(400, "an append write's id is not its mutation id");
        }
        (_, Some(i)) if valid_id(&i) => i,
        _ => return Answer::error(400, "a state write's id is not an id"),
    };
    let base = match o.get("base") {
        None | Some(Value::Null) => None,
        Some(Value::Int(n)) if *n >= 1 => Some(*n),
        _ => return Answer::error(400, "a write's base is not a positive version"),
    };
    if kind == "append" && base.is_some() {
        return Answer::error(400, "an append write carries no base");
    }
    if let Some(k) = h.kinds.get(&collection)
        && *k != kind
    {
        return Answer::error(
            400,
            &format!("collection {collection} takes {k} writes, not {kind}"),
        );
    }
    // A mutation id already applied: success, and the row as it was left.
    let twice = h.broken == Broken::ApplyTwice;
    if let Some(done) = h.applied.get(&mutation)
        && !twice
    {
        return row_answer(false, &done.clone());
    }
    let mut id = id;
    let current = h.rows.get(&collection).and_then(|m| m.get(&id)).cloned();
    if kind == "append" {
        // A store refilled after a new identity has forgotten its mutation
        // ids, but an append row's id is its mutation id.
        if let Some(row) = &current {
            if !twice {
                return row_answer(false, row);
            }
            // The broken host stores the repeat as a row of its own.
            id = format!("{}-again-{}", row.id, h.seq + 1);
        }
    } else if h.broken != Broken::IgnoreBase && current.as_ref().map(|r| r.version) != base {
        let mut o = BTreeMap::new();
        o.insert("ok".into(), Value::Bool(false));
        o.insert("conflict".into(), Value::Bool(true));
        o.insert("row".into(), current.map_or(Value::Null, |r| r.to_value()));
        return Answer::json(409, &Value::Obj(o));
    }
    if kind == "append" && h.broken == Broken::AppendReplaces {
        // The broken host keeps only this writer's newest row.
        if let Some(m) = h.rows.get_mut(&collection) {
            m.retain(|_, r| r.author != *author);
        }
    }
    let row = Row {
        collection: collection.clone(),
        id: id.clone(),
        mutation: mutation.clone(),
        author: author.clone(),
        author_name,
        at,
        fields,
        version: if kind == "state" {
            current.as_ref().map_or(0, |r| r.version) + 1
        } else {
            1
        },
        seq: h.next_seq(),
    };
    h.kinds.insert(collection.clone(), kind);
    h.rows
        .entry(collection.clone())
        .or_default()
        .insert(id, row.clone());
    h.applied.insert(mutation, row.clone());
    if let Err(e) = h.export(&collection) {
        return Answer::error(500, &e);
    }
    row_answer(true, &row)
}

/// The reader and collection a whole-document call names.
fn document_target(req: &Request) -> Result<(String, String), Answer> {
    let Some(author) = req.headers.get("x-fake-author").filter(|a| valid_id(a)) else {
        return Err(Answer::error(
            400,
            "a document call needs an x-fake-author header holding an id",
        ));
    };
    let Some(collection) = req.query.get("collection").filter(|c| valid_id(c)) else {
        return Err(Answer::error(
            400,
            "a document call needs a collection that is an id",
        ));
    };
    Ok((author.clone(), collection.clone()))
}

/// One row of a reader's document as the page sees it: no version.
fn document_row(r: &Row) -> Value {
    let mut o = BTreeMap::new();
    o.insert("id".into(), Value::Str(r.id.clone()));
    if let Some(at) = &r.at {
        o.insert("at".into(), Value::Str(at.clone()));
    }
    o.insert("fields".into(), Value::Obj(r.fields.clone()));
    Value::Obj(o)
}

fn document_get(h: &Host, req: &Request) -> Answer {
    let (author, collection) = match document_target(req) {
        Ok(t) => t,
        Err(a) => return a,
    };
    let mut rows: Vec<&Row> = h
        .rows
        .get(&collection)
        .map(|m| m.values().filter(|r| r.author == author).collect())
        .unwrap_or_default();
    rows.sort_by_key(|r| r.seq);
    let mut o = BTreeMap::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert(
        "rows".into(),
        Value::Arr(rows.into_iter().map(document_row).collect()),
    );
    Answer::json(200, &Value::Obj(o))
}

/// Replace a reader's rows of one collection with the body's, whatever the
/// writer read before.
fn document_put(h: &mut Host, req: &Request) -> Answer {
    let (author, collection) = match document_target(req) {
        Ok(t) => t,
        Err(a) => return a,
    };
    let author_name = req.headers.get("x-fake-author-name").cloned();
    let o = match body_object(req) {
        Ok(o) => o,
        Err(a) => return a,
    };
    let (Some(Value::Arr(list)), 1) = (o.get("rows"), o.len()) else {
        return Answer::error(400, "a document holds exactly one key, rows, a list");
    };
    // Check every row before changing any, so a bad document changes nothing.
    let mut wanted: BTreeMap<String, (Option<String>, BTreeMap<String, Value>)> = BTreeMap::new();
    let mut order = Vec::new();
    for v in list {
        let Value::Obj(r) = v else {
            return Answer::error(400, "a document row is not an object");
        };
        if r.keys()
            .any(|k| !["id", "at", "fields"].contains(&k.as_str()))
        {
            return Answer::error(400, "a document row has an unknown key");
        }
        let Some(Value::Str(id)) = r
            .get("id")
            .filter(|i| matches!(i, Value::Str(s) if valid_id(s)))
        else {
            return Answer::error(400, "a document row's id is not an id");
        };
        let Some(Value::Obj(fields)) = r.get("fields") else {
            return Answer::error(400, "a document row's fields is not an object");
        };
        let at = match r.get("at") {
            None | Some(Value::Null) => None,
            Some(Value::Str(s)) => Some(s.clone()),
            _ => return Answer::error(400, "a document row's at is not text"),
        };
        if h.rows
            .get(&collection)
            .and_then(|m| m.get(id))
            .is_some_and(|row| row.author != author)
        {
            return Answer::error(400, &format!("row {id} belongs to another reader"));
        }
        if wanted.insert(id.clone(), (at, fields.clone())).is_some() {
            return Answer::error(400, &format!("the document holds row {id} twice"));
        }
        order.push(id.clone());
    }
    let mut kept = h.rows.remove(&collection).unwrap_or_default();
    kept.retain(|id, r| r.author != author || wanted.contains_key(id));
    for id in order {
        let (at, fields) = wanted.remove(&id).unwrap_or_default();
        let same = kept
            .get(&id)
            .is_some_and(|r| r.at == at && r.fields == fields);
        if same {
            continue;
        }
        let version = kept.get(&id).map_or(0, |r| r.version) + 1;
        let row = Row {
            collection: collection.clone(),
            id: id.clone(),
            mutation: id.clone(),
            author: author.clone(),
            author_name: author_name.clone(),
            at,
            fields,
            version,
            seq: h.next_seq(),
        };
        kept.insert(id, row);
    }
    h.rows.insert(collection.clone(), kept);
    if let Err(e) = h.export(&collection) {
        return Answer::error(500, &e);
    }
    let mut a = BTreeMap::new();
    a.insert("ok".into(), Value::Bool(true));
    Answer::json(200, &Value::Obj(a))
}

fn changes(h: &Host, req: &Request) -> Answer {
    let Some(collection) = req.query.get("collection").filter(|c| valid_id(c)) else {
        return Answer::error(400, "a read needs a collection that is an id");
    };
    let limit = match req.query.get("limit") {
        None => 100,
        Some(v) => match v.parse::<usize>() {
            Ok(n @ 1..=MAX_LIMIT) => n,
            _ => return Answer::error(400, &format!("the limit is not 1 to {MAX_LIMIT}")),
        },
    };
    let after = match req.query.get("after").map(String::as_str) {
        None | Some("") => 0,
        Some(c) => {
            let Some((store, pos)) = c.rsplit_once(':') else {
                return Answer::error(400, "the cursor is malformed");
            };
            let Ok(pos) = pos.parse::<i64>() else {
                return Answer::error(400, "the cursor is malformed");
            };
            if h.broken == Broken::AcceptAnyStore {
                pos.clamp(0, h.seq)
            } else if store != h.store() || pos < 0 || pos > h.seq {
                let mut o = BTreeMap::new();
                o.insert("ok".into(), Value::Bool(false));
                o.insert("stale_cursor".into(), Value::Bool(true));
                o.insert("store".into(), Value::Str(h.store()));
                return Answer::json(409, &Value::Obj(o));
            } else {
                pos
            }
        }
    };
    let after = if h.broken == Broken::ReadFromStart {
        0
    } else {
        after
    };
    let mut rows: Vec<&Row> = h
        .rows
        .get(collection)
        .map(|m| m.values().filter(|r| r.seq > after).collect())
        .unwrap_or_default();
    rows.sort_by_key(|r| r.seq);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let last = rows.last().map_or(after, |r| r.seq);
    let mut o = BTreeMap::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert(
        "rows".into(),
        Value::Arr(rows.iter().map(|r| r.to_value()).collect()),
    );
    o.insert("cursor".into(), Value::Str(format!("{}:{last}", h.store())));
    o.insert("more".into(), Value::Bool(more));
    Answer::json(200, &Value::Obj(o))
}

/// Store one file under the SHA-256 its writer named, once.
fn upload(h: &mut Host, req: &Request) -> Answer {
    if !req
        .headers
        .get("x-fake-author")
        .is_some_and(|a| valid_id(a))
    {
        return Answer::error(400, "an upload needs an x-fake-author header holding an id");
    }
    let Some(sha) = req
        .query
        .get("sha256")
        .filter(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    else {
        return Answer::error(400, "an upload needs sha256: 64 lowercase hex digits");
    };
    if req.body.is_empty() {
        return Answer::error(400, "an upload needs the file's bytes as its body");
    }
    let applied = !h.uploads.contains_key(sha);
    let up = h.uploads.entry(sha.clone()).or_insert_with(|| Upload {
        reference: format!("fake-upload-{}", &sha[..32]),
        bytes: req.body.clone(),
        deliveries: 0,
    });
    up.deliveries += 1;
    let mut o = BTreeMap::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert("applied".into(), Value::Bool(applied));
    o.insert("ref".into(), Value::Str(up.reference.clone()));
    o.insert(
        "size".into(),
        Value::Int(i64::try_from(up.bytes.len()).unwrap_or(i64::MAX)),
    );
    Answer::json(200, &Value::Obj(o))
}

/// Every stored file, with its bytes in hex so a test can hash them.
fn uploads(h: &Host) -> Answer {
    let list = h
        .uploads
        .iter()
        .map(|(sha, up)| {
            let mut o = BTreeMap::new();
            o.insert("sha256".into(), Value::Str(sha.clone()));
            o.insert("ref".into(), Value::Str(up.reference.clone()));
            o.insert(
                "size".into(),
                Value::Int(i64::try_from(up.bytes.len()).unwrap_or(i64::MAX)),
            );
            o.insert("deliveries".into(), Value::Int(up.deliveries));
            let hex: String = up.bytes.iter().map(|b| format!("{b:02x}")).collect();
            o.insert("hex".into(), Value::Str(hex));
            Value::Obj(o)
        })
        .collect();
    let mut o = BTreeMap::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert("uploads".into(), Value::Arr(list));
    Answer::json(200, &Value::Obj(o))
}

fn switches(h: &Host) -> Answer {
    let mut o = BTreeMap::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert("store".into(), Value::Str(h.store()));
    o.insert("drop_answers".into(), Value::Int(h.drop_answers));
    o.insert("deliver_twice".into(), Value::Int(h.deliver_twice));
    o.insert("fail_uploads".into(), Value::Int(h.fail_uploads));
    o.insert(
        "drop_upload_answers".into(),
        Value::Int(h.drop_upload_answers),
    );
    o.insert("break".into(), Value::Str(h.broken.name().into()));
    Answer::json(200, &Value::Obj(o))
}

fn control(h: &mut Host, req: &Request) -> Answer {
    let o = match body_object(req) {
        Ok(o) => o,
        Err(a) => return a,
    };
    // Check every switch before setting any, so a bad call changes nothing.
    let mut drop_answers = None;
    let mut deliver_twice = None;
    let mut fail_uploads = None;
    let mut drop_upload_answers = None;
    let mut change = None;
    let mut new_store = false;
    let mut broken = None;
    for (k, v) in &o {
        match (k.as_str(), v) {
            ("drop_answers", Value::Int(n @ 0..=1000)) => drop_answers = Some(*n),
            ("deliver_twice", Value::Int(n @ 0..=1000)) => deliver_twice = Some(*n),
            ("fail_uploads", Value::Int(n @ 0..=1000)) => fail_uploads = Some(*n),
            ("drop_upload_answers", Value::Int(n @ 0..=1000)) => drop_upload_answers = Some(*n),
            ("new_store", Value::Bool(b)) => new_store = *b,
            ("break", Value::Str(r)) => match Broken::parse(r) {
                Some(b) => broken = Some(b),
                None => return Answer::error(400, &format!("break names no rule: {r}")),
            },
            ("change", Value::Obj(c)) => {
                let text = |k: &str| match c.get(k) {
                    Some(Value::Str(s)) if valid_id(s) => Some(s.clone()),
                    _ => None,
                };
                let (Some(col), Some(id), Some(Value::Obj(fields))) =
                    (text("collection"), text("id"), c.get("fields"))
                else {
                    return Answer::error(
                        400,
                        "change needs a collection, an id and a fields object",
                    );
                };
                if c.len() != 3 {
                    return Answer::error(400, "change has an unknown key");
                }
                if !h.rows.get(&col).is_some_and(|m| m.contains_key(&id)) {
                    return Answer::error(404, &format!("no row {id} in {col}"));
                }
                change = Some((col, id, fields.clone()));
            }
            _ => return Answer::error(400, &format!("{k} is not a switch, or its value is wrong")),
        }
    }
    if let Some(n) = drop_answers {
        h.drop_answers = n;
    }
    if let Some(n) = deliver_twice {
        h.deliver_twice = n;
    }
    if let Some(n) = fail_uploads {
        h.fail_uploads = n;
    }
    if let Some(n) = drop_upload_answers {
        h.drop_upload_answers = n;
    }
    if let Some(b) = broken {
        h.broken = b;
    }
    if let Some((col, id, fields)) = change {
        let seq = h.next_seq();
        if let Some(row) = h.rows.get_mut(&col).and_then(|m| m.get_mut(&id)) {
            row.fields = fields;
            row.version += 1;
            row.seq = seq;
        }
        if let Err(e) = h.export(&col) {
            return Answer::error(500, &e);
        }
    }
    if new_store {
        h.generation += 1;
        let mut all: Vec<(String, String, i64)> = h
            .rows
            .iter()
            .flat_map(|(c, m)| m.values().map(move |r| (c.clone(), r.id.clone(), r.seq)))
            .collect();
        all.sort_by_key(|(_, _, s)| *s);
        h.seq = 0;
        for (c, id, _) in all {
            let seq = h.next_seq();
            if let Some(row) = h.rows.get_mut(&c).and_then(|m| m.get_mut(&id)) {
                row.seq = seq;
            }
        }
        h.applied.clear();
    }
    switches(h)
}

/// Serve a file from the site folder. A path with `..`, a backslash, a `%`
/// escape or a NUL is refused, so no request reaches outside the folder.
fn file(site: Option<&Path>, path: &str) -> Answer {
    let Some(site) = site else {
        return Answer::error(404, "the host serves no files without --site");
    };
    let rel = path.trim_start_matches('/');
    if rel
        .split('/')
        .any(|s| s == ".." || s == "." || s.starts_with('.'))
        || rel.contains(['\\', '%', '\0'])
    {
        return Answer::error(404, "no such file");
    }
    let mut p = site.join(rel);
    if rel.is_empty() || rel.ends_with('/') || p.is_dir() {
        p = p.join("index.html");
    }
    // A link inside the folder that points outside it is refused too.
    match std::fs::canonicalize(&p) {
        Ok(real) if real.starts_with(site) && real.is_file() => p = real,
        _ => return Answer::error(404, "no such file"),
    }
    let content_type = match p.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    match std::fs::read(&p) {
        Ok(body) => Answer {
            status: 200,
            content_type,
            body,
        },
        Err(_) => Answer::error(404, "no such file"),
    }
}
