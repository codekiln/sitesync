//! The messages between the core and a host adapter.
//!
//! The core writes one request line to the adapter and reads its answer:
//! zero or more `{"row": …}`, `{"file": …}` and `{"skipped": …}` lines for
//! a `pull`, then exactly one line with
//! an `ok` key, then nothing. Every line is one JSON object read with the
//! strict reader, and a key the protocol does not define is an error. Every
//! text an adapter supplies is treated as hostile: an address or a host id
//! that reaches git must match a narrow pattern, and text the core prints
//! goes through [`crate::text::printable`].

use crate::json::{self, Limits, Value};
use crate::manifest::{Ability, Collection, Kind, RESERVED};
use crate::text::printable;
use std::collections::BTreeMap;

/// The protocol versions this core speaks.
pub const VERSIONS: [i64; 1] = [1];
/// The longest answer line.
pub const MAX_LINE: usize = 16 << 20;
/// The deepest nesting in an answer line.
pub const MAX_DEPTH: usize = 32;
/// The longest error text in an `ok:false` answer.
pub const MAX_ERROR: usize = 4096;
/// The most rows one collection's pull may return, over all its pages.
pub const MAX_ROWS: usize = 100_000;
/// The most bytes of row lines one collection's pull may return.
pub const MAX_PULL_BYTES: usize = 256 << 20;
/// The most pages one collection's pull may take.
pub const MAX_PAGES: usize = 1000;
/// The longest cursor.
pub const MAX_CURSOR: usize = 4096;
/// The most tool calls in one agent round.
pub const MAX_CALLS: usize = 20;
/// The most agent rounds one request may take.
pub const MAX_ROUNDS: usize = 10;
/// The largest saved result of one tool call.
pub const MAX_RESULT: usize = 16 << 20;
/// The most bytes of an adapter's standard output the core keeps.
pub const MAX_OUTPUT: usize = MAX_PULL_BYTES + MAX_LINE;

const LINE_LIMITS: Limits = Limits {
    max_bytes: MAX_LINE,
    max_depth: MAX_DEPTH,
    max_values: 1_000_000,
};

/// The request an answer belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Describe,
    Status,
    Publish,
    Pull,
    Restore,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::Describe => "describe",
            Op::Status => "status",
            Op::Publish => "publish",
            Op::Pull => "pull",
            Op::Restore => "restore",
        }
    }
    pub fn from_name(s: &str) -> Option<Op> {
        match s {
            "describe" => Some(Op::Describe),
            "status" => Some(Op::Status),
            "publish" => Some(Op::Publish),
            "pull" => Some(Op::Pull),
            "restore" => Some(Op::Restore),
            _ => None,
        }
    }
}

/// An `https` URL of at most 2,048 printable ASCII bytes with no user,
/// password, query string, fragment or space.
pub fn valid_address(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    s.len() <= 2048
        && !host.is_empty()
        && s.bytes().all(|b| b.is_ascii_graphic())
        && !s.contains(['?', '#', '@', '\\'])
}

/// `[A-Za-z0-9._:-]{1,200}`.
pub fn valid_host_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// `sha256:` and 64 lowercase hexadecimal digits.
pub fn valid_digest(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(|h| {
        h.len() == 64
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// A tool name in an agent call: `[A-Za-z0-9._-]{1,128}`.
pub fn valid_tool(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// How a host finds the file for a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paths {
    /// The host serves a file only at its own path.
    Exact,
    /// The host also serves `x.html` for `x`, and `x/index.html` for `x`
    /// and `x/`. A `describe` answer without `paths` means this.
    Pretty,
}

/// The most names `limits.types` may hold.
pub const MAX_TYPES: usize = 200;

/// Whether `s` can name a file type in `limits.types`: 1 to 16 lowercase
/// ASCII letters or digits, or the empty string for no extension.
fn valid_type(s: &str) -> bool {
    s.len() <= 16
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// What an adapter says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Describe {
    pub versions: Vec<i64>,
    pub publish: String,
    pub access: Vec<String>,
    pub agent: bool,
    /// The most bytes in one copy, from `limits.bytes`.
    pub limit_bytes: Option<i64>,
    /// The most files in one copy, from `limits.files`.
    pub limit_files: Option<i64>,
    /// The most bytes in one file, from `limits.file_bytes`.
    pub limit_file_bytes: Option<i64>,
    /// The file extensions the host serves, from `limits.types`, without
    /// the dot; the empty string stands for a file with no extension.
    /// `None` when the answer names no types: the host serves any type.
    pub limit_types: Option<Vec<String>>,
    /// How the host finds a path, from `paths`.
    pub paths: Paths,
    /// The abilities the host can serve, or `None` when the answer has no
    /// `abilities` key: an adapter that predates abilities serves none and
    /// gets requests without the key.
    pub abilities: Option<Vec<Ability>>,
    /// Whether `publish` reads the copy before its first write, refuses a
    /// copy that shows neither `from` nor `digest`, and writes nothing to a
    /// copy that already shows `digest`. `false` when the answer has no
    /// `checks_from` key. `apply` then leaves the check against the plan to
    /// the adapter and asks for no `status` before a publish.
    pub checks_from: bool,
    /// Whether every `status` request of `plan` and `apply` carries the
    /// build the answer is compared with: `dir`, an absolute path to a
    /// folder that holds it, and `digest`, its build digest. `false` when
    /// the answer has no `status_build` key.
    pub status_build: bool,
    /// Whether `pull` sends the files an `image` field names. `false` when
    /// the answer has no `files` key; a copy with `write` on a collection
    /// that has an `image` field is then refused.
    pub files: bool,
    /// Whether the adapter takes a `restore` request. `false` when the
    /// answer has no `restore` key; the core then sends none.
    pub restore: bool,
    /// Whether a pull row may carry `schema`, the schema the page that
    /// wrote it followed. `false` when the answer has no `row_schema` key;
    /// the core then refuses a row that carries one.
    pub row_schema: bool,
}

impl Describe {
    /// Whether the adapter lists `a`.
    pub fn serves(&self, a: Ability) -> bool {
        self.abilities.as_ref().is_some_and(|l| l.contains(&a))
    }
}

impl Describe {
    /// The highest version both sides speak.
    pub fn version(&self) -> Option<i64> {
        self.versions
            .iter()
            .filter(|v| VERSIONS.contains(v))
            .max()
            .copied()
    }
}

/// A copy the host holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    pub digest: String,
    pub address: String,
    pub host_id: String,
}

/// One tool call an adapter needs an agent to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub tool: String,
    pub args: Value,
}

impl Call {
    pub fn to_value(&self) -> Value {
        obj([
            ("tool", Value::Str(self.tool.clone())),
            ("args", self.args.clone()),
        ])
    }
    pub fn from_value(v: &Value) -> Result<Call, String> {
        let o = keys(v, "a call", &["tool", "args"], &["tool", "args"])?;
        let tool = match &o["tool"] {
            Value::Str(t) if valid_tool(t) => t.clone(),
            _ => return Err("a call's tool is not a tool name".into()),
        };
        let args = match &o["args"] {
            a @ Value::Obj(_) => a.clone(),
            _ => return Err("a call's args is not an object".into()),
        };
        Ok(Call { tool, args })
    }
}

/// One page of a pull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The rows as the adapter sent them, each already checked.
    pub rows: Vec<Value>,
    /// The bytes of the row lines.
    pub bytes: usize,
    pub cursor: Option<String>,
    pub complete: bool,
    /// The files the adapter sent, each already decoded and checked
    /// against its `sha256`.
    pub files: Vec<PulledFile>,
    /// The rows the adapter skipped, and why.
    pub skipped: Vec<Skipped>,
    /// The authors of the `{"list":{"author"}}` lines: in a list read, the
    /// readers whose list of the collection exists on the host.
    pub lists: Vec<String>,
    /// Whether the ok line says `"lists": true`, the acknowledgement that
    /// the adapter answered a list read.
    pub lists_ack: bool,
}

/// A `{"file":{"ref","sha256","base64"}}` line: the bytes of the host asset
/// `ref`, decoded and checked against `sha256`. Neither `ref` nor `sha256`
/// ever builds a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PulledFile {
    pub reference: String,
    pub sha256: String,
    pub bytes: Vec<u8>,
}

/// A `{"skipped":{"id","reason"}}` line: a row the adapter left out, such
/// as one whose asset is missing or too large, without making the read
/// incomplete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub id: String,
    pub reason: String,
}

/// A checked answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Describe(Describe),
    Status(Option<Live>),
    Published {
        address: String,
        host_id: String,
    },
    Page(Page),
    /// How many rows the adapter says a restore wrote.
    Restored(i64),
    Needs(Vec<Call>),
    /// `ok:false`, with the error text made printable.
    Failed(String),
}

/// An object from key and value pairs.
pub fn obj<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn keys<'a>(
    v: &'a Value,
    what: &str,
    allowed: &[&str],
    required: &[&str],
) -> Result<&'a BTreeMap<String, Value>, String> {
    let Value::Obj(o) = v else {
        return Err(format!("{what} is not an object"));
    };
    if let Some(k) = o.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "{what} has the unknown key {}",
            crate::site::quoted(&printable(k))
        ));
    }
    if let Some(k) = required.iter().find(|k| !o.contains_key(**k)) {
        return Err(format!("{what} has no {k}"));
    }
    Ok(o)
}

fn text<'a>(o: &'a BTreeMap<String, Value>, k: &str, what: &str) -> Result<&'a str, String> {
    match o.get(k) {
        Some(Value::Str(s)) => Ok(s),
        _ => Err(format!("{what}: {k} is not text")),
    }
}

fn address_and_id(o: &BTreeMap<String, Value>, what: &str) -> Result<(String, String), String> {
    let address = text(o, "address", what)?;
    if !valid_address(address) {
        return Err(format!(
            "{what}: the address is not a plain https URL without a user, query string or fragment"
        ));
    }
    let host_id = text(o, "host_id", what)?;
    if !valid_host_id(host_id) {
        return Err(format!(
            "{what}: the host_id is not [A-Za-z0-9._:-]{{1,200}}"
        ));
    }
    Ok((address.to_string(), host_id.to_string()))
}

/// Check one pull row: `{"id", "at", "author": {"id", "name"}, "schema",
/// "fields"}`. `schema` is a positive integer; whether the adapter may send
/// it is [`check_row_schema`]'s question.
pub fn check_row(v: &Value) -> Result<(), String> {
    let o = keys(
        v,
        "a row",
        &["id", "at", "author", "schema", "fields"],
        &["id"],
    )?;
    match o.get("schema") {
        None | Some(Value::Int(1..)) => {}
        _ => return Err("a row's schema is not a positive integer".into()),
    }
    match o.get("id") {
        Some(Value::Str(s)) if !s.is_empty() => {}
        _ => return Err("a row's id is not text".into()),
    }
    match o.get("at") {
        None | Some(Value::Null | Value::Str(_)) => {}
        _ => return Err("a row's at is not text".into()),
    }
    match o.get("author") {
        None | Some(Value::Null) => {}
        Some(a) => {
            let a = keys(a, "a row's author", &["id", "name"], &[])?;
            if a.values()
                .any(|x| !matches!(x, Value::Str(_) | Value::Null))
            {
                return Err("a row's author holds something other than text".into());
            }
        }
    }
    match o.get("fields") {
        None | Some(Value::Obj(_)) => Ok(()),
        _ => Err("a row's fields is not an object".into()),
    }
}

/// Refuse a page whose rows carry `schema` from an adapter whose describe
/// answer does not say `row_schema`.
pub fn check_row_schema(page: &Page, d: &Describe) -> Result<(), String> {
    if d.row_schema {
        return Ok(());
    }
    let carries = |r: &Value| matches!(r, Value::Obj(o) if o.contains_key("schema"));
    if page.rows.iter().any(carries) {
        return Err(
            "a row carries schema, but the adapter's describe answer does not say row_schema"
                .into(),
        );
    }
    Ok(())
}

/// Check a file line's object and decode its bytes.
fn read_file(v: &Value, at: &str) -> Result<PulledFile, String> {
    let what = format!("{at}: the file");
    let o = keys(
        v,
        &what,
        &["ref", "sha256", "base64"],
        &["ref", "sha256", "base64"],
    )?;
    let reference = text(o, "ref", &what)?;
    if !valid_host_id(reference) {
        return Err(format!("{what}: the ref is not [A-Za-z0-9._:-]{{1,200}}"));
    }
    let sha256 = text(o, "sha256", &what)?;
    let base64 = text(o, "base64", &what)?;
    let bytes = crate::files::decode_checked(base64, sha256)
        .map_err(|e| format!("{what} {}: {e}", reference))?;
    Ok(PulledFile {
        reference: reference.to_string(),
        sha256: sha256.to_string(),
        bytes,
    })
}

/// Check a list line's object and give its author id, which follows the
/// author-id rule.
fn read_list(v: &Value, at: &str) -> Result<String, String> {
    let what = format!("{at}: the list");
    let o = keys(v, &what, &["author"], &["author"])?;
    let author = text(o, "author", &what)?;
    if !crate::merge::author_id(author) {
        return Err(format!(
            "{what}: the author is not 1 to 128 letters, digits, _ or -"
        ));
    }
    Ok(author.to_string())
}

/// Whether a pull request asks for a list read: `"lists": true`.
pub fn asks_lists(request: &Value) -> bool {
    matches!(request, Value::Obj(o) if o.get("lists") == Some(&Value::Bool(true)))
}

/// Check a pull request before it is sent: a list read goes only to an
/// adapter that says `restore`, and never carries `have`.
pub fn check_list_request(request: &Value, d: &Describe) -> Result<(), String> {
    let Value::Obj(o) = request else {
        return Ok(());
    };
    match o.get("lists") {
        None => Ok(()),
        Some(Value::Bool(true)) if !d.restore => {
            Err("a list read goes only to an adapter whose describe answer says restore".into())
        }
        Some(Value::Bool(true)) if o.contains_key("have") => {
            Err("a list read carries no have".into())
        }
        Some(Value::Bool(true)) => Ok(()),
        Some(_) => Err("a request's lists is not true".into()),
    }
}

/// Check one page of a pull answer against the request it answers. A list
/// line, or `"lists": true` on the ok line, answers only a list read. A list
/// read's answer carries no file or skipped lines, and its last page says
/// `"lists": true`. A repeated author across pages is the caller's to find.
pub fn check_list_read(request: &Value, page: &Page) -> Result<(), String> {
    if !asks_lists(request) {
        if !page.lists.is_empty() {
            return Err(
                "the answer holds a list line, but the request asked for no list read".into(),
            );
        }
        if page.lists_ack {
            return Err("the answer says lists, but the request asked for no list read".into());
        }
        return Ok(());
    }
    if !page.files.is_empty() {
        return Err("the answer to a list read holds a file line".into());
    }
    if !page.skipped.is_empty() {
        return Err("the answer to a list read holds a skipped line".into());
    }
    if page.cursor.is_none() && !page.lists_ack {
        return Err(
            "the last page of a list read does not say \"lists\": true, so the adapter may have ignored the request".into(),
        );
    }
    Ok(())
}

/// Check a skipped line's object.
fn read_skipped(v: &Value, at: &str) -> Result<Skipped, String> {
    let what = format!("{at}: the skipped row");
    let o = keys(v, &what, &["id", "reason"], &["id", "reason"])?;
    let id = text(o, "id", &what)?;
    if !valid_host_id(id) {
        return Err(format!("{what}: the id is not [A-Za-z0-9._:-]{{1,200}}"));
    }
    let reason = text(o, "reason", &what)?;
    if reason.len() > MAX_ERROR {
        return Err(format!("{what}: the reason is over {MAX_ERROR} bytes"));
    }
    Ok(Skipped {
        id: id.to_string(),
        reason: reason.to_string(),
    })
}

/// Map a checked pull row to the merge's input: `id` stays `id` (the merge
/// makes it the host id), `at` becomes `created_at`, the author's id and
/// name become `author_id` and `author_name`, and `fields` gives the
/// collection's fields. A field that takes a name the merge stamps is
/// dropped, so a row cannot set its own origin.
pub fn row_to_input(row: &Value, col: &Collection) -> Value {
    let Value::Obj(o) = row else {
        return Value::Null;
    };
    let mut out = BTreeMap::new();
    if let Some(Value::Obj(f)) = o.get("fields") {
        for (k, v) in f {
            if !RESERVED.contains(&k.as_str()) && col.fields.iter().any(|(n, _)| n == k) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(v) = o.get("id") {
        out.insert("id".into(), v.clone());
    }
    if let Some(v @ Value::Str(_)) = o.get("at") {
        out.insert("created_at".into(), v.clone());
    }
    if let Some(Value::Obj(a)) = o.get("author") {
        if let Some(v @ Value::Str(_)) = a.get("id") {
            out.insert("author_id".into(), v.clone());
        }
        if let Some(v @ Value::Str(_)) = a.get("name") {
            out.insert("author_name".into(), v.clone());
        }
    }
    Value::Obj(out)
}

/// The `kind` a pull request carries.
pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Append => "append",
        Kind::State => "state",
    }
}

/// Read an adapter's whole standard output as the answer to `op`.
pub fn read_answer(op: Op, out: &[u8]) -> Result<Answer, String> {
    if out.is_empty() {
        return Err("the adapter wrote no answer (no ok line)".into());
    }
    let body = out.strip_suffix(b"\n").unwrap_or(out);
    let lines: Vec<&[u8]> = body.split(|b| *b == b'\n').collect();
    let mut rows = Vec::new();
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut lists: Vec<String> = Vec::new();
    let mut bytes = 0usize;
    let mut last: Option<Value> = None;
    for (n, line) in lines.iter().enumerate() {
        let at = format!("answer line {}", n + 1);
        if line.len() > MAX_LINE {
            return Err(format!("{at} is over {MAX_LINE} bytes"));
        }
        let v = json::parse_bytes(line, LINE_LIMITS).map_err(|e| format!("{at}: {e}"))?;
        let Value::Obj(o) = &v else {
            return Err(format!("{at} is not an object"));
        };
        if o.contains_key("ok") {
            if last.is_some() {
                return Err(format!("{at}: a second ok line"));
            }
            last = Some(v);
            continue;
        }
        if last.is_some() {
            return Err(format!("{at}: output after the ok line"));
        }
        let kind = ["row", "file", "skipped", "list"]
            .into_iter()
            .find(|k| o.contains_key(*k))
            .ok_or_else(|| {
                format!("{at}: neither a row, a file, a skipped row, a list nor an ok line")
            })?;
        if op != Op::Pull {
            return Err(format!(
                "{at}: a {kind} line in the answer to {}",
                op.name()
            ));
        }
        let o = keys(&v, &at, &[kind], &[kind])?;
        if kind == "file" {
            files.push(read_file(&o["file"], &at)?);
            continue;
        }
        if kind == "skipped" {
            skipped.push(read_skipped(&o["skipped"], &at)?);
            continue;
        }
        if kind == "list" {
            let author = read_list(&o["list"], &at)?;
            if lists.contains(&author) {
                return Err(format!("{at}: a second list line for author {author}"));
            }
            lists.push(author);
            if lists.len() > MAX_ROWS {
                return Err(format!("the answer holds more than {MAX_ROWS} list lines"));
            }
            continue;
        }
        check_row(&o["row"]).map_err(|e| format!("{at}: {e}"))?;
        bytes += line.len() + 1;
        rows.push(o["row"].clone());
        if rows.len() > MAX_ROWS {
            return Err(format!("the answer holds more than {MAX_ROWS} rows"));
        }
    }
    let Some(last) = last else {
        return Err("the answer has no ok line".into());
    };
    let what = format!("the {} answer", op.name());
    let Value::Obj(o) = &last else {
        unreachable!("checked above")
    };
    match o.get("ok") {
        Some(Value::Bool(false)) => {
            let o = keys(&last, &what, &["ok", "error"], &["ok", "error"])?;
            let e = text(o, "error", &what)?;
            if e.len() > MAX_ERROR {
                return Err(format!("{what}: the error is over {MAX_ERROR} bytes"));
            }
            return Ok(Answer::Failed(printable(e)));
        }
        Some(Value::Bool(true)) => {}
        _ => return Err(format!("{what}: ok is not true or false")),
    }
    if o.contains_key("needs") {
        if op == Op::Describe {
            return Err("the describe answer asks for an agent".into());
        }
        if !rows.is_empty() {
            return Err(format!("{what} holds rows and needs together"));
        }
        let o = keys(&last, &what, &["ok", "needs"], &["ok", "needs"])?;
        let Value::Arr(list) = &o["needs"] else {
            return Err(format!("{what}: needs is not a list"));
        };
        if list.is_empty() || list.len() > MAX_CALLS {
            return Err(format!("{what}: needs must hold 1 to {MAX_CALLS} calls"));
        }
        let calls = list
            .iter()
            .map(Call::from_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{what}: {e}"))?;
        return Ok(Answer::Needs(calls));
    }
    match op {
        Op::Describe => {
            let o = keys(
                &last,
                &what,
                &[
                    "ok",
                    "versions",
                    "publish",
                    "access",
                    "agent",
                    "limits",
                    "abilities",
                    "checks_from",
                    "status_build",
                    "files",
                    "restore",
                    "row_schema",
                    "paths",
                ],
                &["ok", "versions", "publish", "access", "agent"],
            )?;
            let versions = match &o["versions"] {
                Value::Arr(a) if !a.is_empty() && a.len() <= 16 => a
                    .iter()
                    .map(|x| match x {
                        Value::Int(n) if *n > 0 => Ok(*n),
                        _ => Err(format!(
                            "{what}: versions holds something other than a version"
                        )),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                _ => return Err(format!("{what}: versions is not a list of versions")),
            };
            let publish = text(o, "publish", &what)?;
            if !crate::manifest::valid_name(publish) {
                return Err(format!("{what}: publish is not a name"));
            }
            let access = match &o["access"] {
                Value::Arr(a) => a
                    .iter()
                    .map(|x| match x {
                        Value::Str(s) if s == "write" || s == "form" => Ok(s.clone()),
                        _ => Err(format!(
                            "{what}: access holds something other than write or form"
                        )),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                _ => return Err(format!("{what}: access is not a list")),
            };
            let agent = match &o["agent"] {
                Value::Bool(b) => *b,
                _ => return Err(format!("{what}: agent is not true or false")),
            };
            let mut limit_bytes = None;
            let mut limit_files = None;
            let mut limit_file_bytes = None;
            let mut limit_types = None;
            if let Some(l) = o.get("limits") {
                let l = keys(
                    l,
                    &format!("{what}: limits"),
                    &["bytes", "files", "file_bytes", "types"],
                    &[],
                )?;
                let positive = |k: &str| match l.get(k) {
                    None => Ok(None),
                    Some(Value::Int(n)) if *n > 0 => Ok(Some(*n)),
                    _ => Err(format!("{what}: limits.{k} is not a positive integer")),
                };
                limit_bytes = positive("bytes")?;
                limit_files = positive("files")?;
                limit_file_bytes = positive("file_bytes")?;
                limit_types = match l.get("types") {
                    None => None,
                    Some(Value::Arr(a)) if a.len() <= MAX_TYPES => {
                        let mut list: Vec<String> = Vec::new();
                        for x in a {
                            let Value::Str(t) = x else {
                                return Err(format!(
                                    "{what}: limits.types holds something other than a name"
                                ));
                            };
                            if !valid_type(t) {
                                return Err(format!(
                                    "{what}: limits.types names {}, which is not 1 to 16 lowercase letters or digits without a dot",
                                    crate::site::quoted(&printable(
                                        &t.chars().take(40).collect::<String>()
                                    ))
                                ));
                            }
                            if list.contains(t) {
                                return Err(format!(
                                    "{what}: limits.types names {} twice",
                                    crate::site::quoted(t)
                                ));
                            }
                            list.push(t.clone());
                        }
                        Some(list)
                    }
                    Some(Value::Arr(_)) => {
                        return Err(format!(
                            "{what}: limits.types names more than {MAX_TYPES} types"
                        ));
                    }
                    Some(_) => return Err(format!("{what}: limits.types is not a list")),
                };
            }
            let paths = match o.get("paths") {
                None => Paths::Pretty,
                Some(Value::Str(s)) if s == "exact" => Paths::Exact,
                Some(Value::Str(s)) if s == "pretty" => Paths::Pretty,
                Some(_) => return Err(format!("{what}: paths is not exact or pretty")),
            };
            let abilities = match o.get("abilities") {
                None => None,
                Some(Value::Arr(a)) if a.len() <= Ability::ALL.len() * 2 => {
                    let mut list = Vec::new();
                    for x in a {
                        let Value::Str(n) = x else {
                            return Err(format!(
                                "{what}: abilities holds something other than a name"
                            ));
                        };
                        let Some(ab) = Ability::from_name(n) else {
                            return Err(format!(
                                "{what}: abilities names {}, which is not one of {}",
                                crate::site::quoted(&printable(
                                    &n.chars().take(40).collect::<String>()
                                )),
                                Ability::names()
                            ));
                        };
                        if list.contains(&ab) {
                            return Err(format!("{what}: abilities names {n} twice"));
                        }
                        list.push(ab);
                    }
                    Some(list)
                }
                Some(_) => return Err(format!("{what}: abilities is not a short list")),
            };
            let checks_from = match o.get("checks_from") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(format!("{what}: checks_from is not true or false")),
            };
            let flag = |k: &str| match o.get(k) {
                None => Ok(false),
                Some(Value::Bool(b)) => Ok(*b),
                Some(_) => Err(format!("{what}: {k} is not true or false")),
            };
            let status_build = flag("status_build")?;
            let files = flag("files")?;
            let restore = flag("restore")?;
            let row_schema = flag("row_schema")?;
            Ok(Answer::Describe(Describe {
                versions,
                publish: publish.to_string(),
                access,
                agent,
                limit_bytes,
                limit_files,
                limit_file_bytes,
                limit_types,
                paths,
                abilities,
                checks_from,
                status_build,
                files,
                restore,
                row_schema,
            }))
        }
        Op::Status => match o.get("live") {
            Some(Value::Null) => {
                keys(&last, &what, &["ok", "live"], &["ok", "live"])?;
                Ok(Answer::Status(None))
            }
            Some(Value::Str(d)) => {
                let o = keys(
                    &last,
                    &what,
                    &["ok", "live", "address", "host_id"],
                    &["ok", "live", "address", "host_id"],
                )?;
                if !valid_digest(d) {
                    return Err(format!("{what}: live is not a sha256 digest"));
                }
                let (address, host_id) = address_and_id(o, &what)?;
                Ok(Answer::Status(Some(Live {
                    digest: d.clone(),
                    address,
                    host_id,
                })))
            }
            _ => Err(format!("{what}: live is not a digest or null")),
        },
        Op::Publish => {
            let o = keys(
                &last,
                &what,
                &["ok", "address", "host_id"],
                &["ok", "address", "host_id"],
            )?;
            let (address, host_id) = address_and_id(o, &what)?;
            Ok(Answer::Published { address, host_id })
        }
        Op::Pull => {
            let o = keys(
                &last,
                &what,
                &["ok", "cursor", "complete", "lists"],
                &["ok", "cursor"],
            )?;
            let lists_ack = match o.get("lists") {
                None => false,
                Some(Value::Bool(true)) => true,
                Some(_) => return Err(format!("{what}: lists is not true")),
            };
            let (cursor, complete) = match (&o["cursor"], o.get("complete")) {
                (Value::Null, Some(Value::Bool(c))) => (None, *c),
                (Value::Null, None) => {
                    return Err(format!(
                        "{what}: the last page must say whether it is complete"
                    ));
                }
                (Value::Null, Some(_)) => {
                    return Err(format!("{what}: complete is not true or false"));
                }
                (Value::Str(c), None) => {
                    if c.is_empty() || c.len() > MAX_CURSOR {
                        return Err(format!(
                            "{what}: the cursor is empty or over {MAX_CURSOR} bytes"
                        ));
                    }
                    (Some(c.clone()), false)
                }
                (Value::Str(_), Some(_)) => {
                    return Err(format!(
                        "{what}: says complete on a page that still has a cursor"
                    ));
                }
                _ => return Err(format!("{what}: cursor is not text or null")),
            };
            Ok(Answer::Page(Page {
                rows,
                bytes,
                cursor,
                complete,
                files,
                skipped,
                lists,
                lists_ack,
            }))
        }
        Op::Restore => {
            let o = keys(&last, &what, &["ok", "restored"], &["ok", "restored"])?;
            match o["restored"] {
                Value::Int(n) if n >= 0 => Ok(Answer::Restored(n)),
                _ => Err(format!("{what}: restored is not a count")),
            }
        }
    }
}
