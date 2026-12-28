//! Reading one request line strictly, and writing the answer lines.

use crate::session::{Flow, MAX_ERROR, cut, needs};
use sitesync_sdk::json::{self, Limits, Value};
use sitesync_sdk::manifest::{Uses, valid_name};
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;

/// The largest request line an adapter reads. A request carries every
/// saved result of its rounds, so it is larger than an answer line.
pub const MAX_REQUEST: usize = 64 << 20;

const REQUEST_LIMITS: Limits = Limits {
    max_bytes: MAX_REQUEST,
    max_depth: 32,
    max_values: 5_000_000,
};

/// The keys every request but `describe` may hold.
pub const COMMON: [&str; 6] = ["v", "op", "site", "copy", "record", "rounds"];
/// The extra keys of a `publish` request.
pub const PUBLISH: [&str; 3] = ["dir", "digest", "from"];
/// The key `status` and `publish` requests carry to an adapter that lists
/// abilities.
pub const ABILITIES: &str = "abilities";
/// The extra keys of a `status` request to an adapter whose `describe`
/// says `status_build`: the build the answer is compared with.
pub const STATUS_BUILD: [&str; 2] = ["dir", "digest"];
/// The extra keys of a `pull` request.
pub const PULL: [&str; 3] = ["collection", "kind", "cursor"];
/// The key a list read adds to a `pull` request, sent only to an adapter
/// whose `describe` says `restore`.
pub const LISTS: &str = "lists";
/// The keys a `pull` request for a collection with `image` or `file` fields
/// adds, sent only to an adapter whose `describe` says `files`: each field's
/// `max_bytes`, and for an `append` collection the host ids git holds.
pub const FILES: [&str; 2] = ["images", "have"];
/// The extra keys of a `restore` request, sent only to an adapter whose
/// `describe` says `restore`. `schema`, the manifest's schema number, comes
/// only to an adapter whose `describe` also says `row_schema`.
pub const RESTORE: [&str; 4] = ["collection", "key", "rows", "schema"];

/// The request keys an adapter accepts beyond every adapter's.
#[derive(Clone, Copy, Debug, Default)]
pub struct Accepts {
    /// [`STATUS_BUILD`] in a `status` request: the adapter's `describe`
    /// says `status_build`.
    pub status_build: bool,
    /// [`LISTS`] in a `pull` request: the adapter's `describe` says
    /// `restore`.
    pub lists: bool,
    /// The `restore` request: the adapter's `describe` says `restore`.
    pub restore: bool,
    /// [`FILES`] in a `pull` request: the adapter's `describe` says `files`.
    pub files: bool,
}

/// An `ok:false` answer line with at most the protocol's error length.
pub fn failed(e: &str) -> String {
    json::to_string(&obj([
        ("ok", Value::Bool(false)),
        ("error", Value::Str(cut(e, MAX_ERROR))),
    ]))
}

/// Refuse an object with a key outside `allowed`.
pub fn keys(o: &BTreeMap<String, Value>, allowed: &[&str]) -> Result<(), String> {
    match o.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "the request has the unknown key {}",
            sitesync_sdk::text::printable(&cut(k, 80))
        )),
        None => Ok(()),
    }
}

/// A key that must hold a manifest name, such as `site` or `collection`.
pub fn name_of(o: &BTreeMap<String, Value>, k: &str) -> Result<String, String> {
    match o.get(k) {
        Some(Value::Str(s)) if valid_name(s) => Ok(s.clone()),
        _ => Err(format!("the request's {k} is not a name")),
    }
}

/// A key that may hold text, or be null or missing.
pub fn opt_text<'a>(o: &'a BTreeMap<String, Value>, k: &str) -> Result<Option<&'a str>, String> {
    match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s)),
        _ => Err(format!("the request's {k} is not text")),
    }
}

/// A key that must hold text.
pub fn text<'a>(o: &'a BTreeMap<String, Value>, k: &str) -> Result<&'a str, String> {
    opt_text(o, k)?.ok_or_else(|| format!("the request has no {k}"))
}

/// The abilities a `status` or `publish` request carries, checked strictly;
/// none when the key is missing.
pub fn abilities_of(o: &BTreeMap<String, Value>) -> Result<Uses, String> {
    match o.get(ABILITIES) {
        None => Ok(Uses::default()),
        Some(v) => Uses::from_value(v).map_err(|e| format!("the request's {e}")),
    }
}

/// The pull's `kind`: `append` or `state`.
pub fn kind_of(o: &BTreeMap<String, Value>) -> Result<String, String> {
    match o.get("kind") {
        Some(Value::Str(k)) if k == "append" || k == "state" => Ok(k.clone()),
        _ => Err("the request's kind is not append or state".into()),
    }
}

/// One request, read and checked: its op and its object. `describe` is
/// checked for extra keys here; other ops are checked with [`keys`] by the
/// adapter, which knows which it answers.
pub struct Request {
    pub op: String,
    pub obj: BTreeMap<String, Value>,
}

/// Read one request line: a JSON object with `v: 1` and an `op`.
pub fn parse(line: &str) -> Result<Request, String> {
    parse_with(line, Accepts::default())
}

/// Read one request line, as [`parse`] does, also accepting the keys
/// `accepts` names.
pub fn parse_with(line: &str, accepts: Accepts) -> Result<Request, String> {
    let req = json::parse(line.trim_end(), REQUEST_LIMITS)
        .map_err(|e| format!("the request is not JSON: {e}"))?;
    let Value::Obj(o) = req else {
        return Err("the request is not an object".into());
    };
    if o.get("v") != Some(&Value::Int(1)) {
        return Err("this adapter speaks protocol version 1".into());
    }
    let op = match o.get("op") {
        Some(Value::Str(s)) => s.clone(),
        _ => return Err("the request has no op".into()),
    };
    match op.as_str() {
        "describe" => keys(&o, &["v", "op"])?,
        "status" if accepts.status_build => {
            keys(&o, &[&COMMON[..], &[ABILITIES], &STATUS_BUILD[..]].concat())?
        }
        "status" => keys(&o, &[&COMMON[..], &[ABILITIES]].concat())?,
        "publish" => keys(&o, &[&COMMON[..], &PUBLISH[..], &[ABILITIES]].concat())?,
        "pull" => {
            let mut allowed = [&COMMON[..], &PULL[..]].concat();
            if accepts.lists {
                allowed.push(LISTS);
            }
            if accepts.files {
                allowed.extend(FILES);
            }
            keys(&o, &allowed)?
        }
        "restore" if accepts.restore => keys(&o, &[&COMMON[..], &RESTORE[..]].concat())?,
        _ => return Err(format!("this adapter does not answer {op:?}")),
    }
    Ok(Request { op, obj: o })
}

/// Answer one request given as bytes, with `answer` doing the work.
/// Returns the answer's lines, the last one with an `ok` key, and notes for
/// standard error.
pub fn handle_bytes(
    input: &[u8],
    answer: impl FnOnce(&str, &mut Vec<String>) -> Result<Vec<String>, Flow>,
) -> (Vec<String>, Vec<String>) {
    if input.len() > MAX_REQUEST {
        return (
            vec![failed(&format!(
                "the request is over {MAX_REQUEST} bytes; ask for fewer or smaller results"
            ))],
            Vec::new(),
        );
    }
    match std::str::from_utf8(input) {
        Ok(t) => handle(t, answer),
        Err(_) => (vec![failed("the request is not UTF-8")], Vec::new()),
    }
}

/// Answer one request line with `answer`, turning its stop into a `needs`
/// or `ok:false` line.
pub fn handle(
    line: &str,
    answer: impl FnOnce(&str, &mut Vec<String>) -> Result<Vec<String>, Flow>,
) -> (Vec<String>, Vec<String>) {
    let mut notes = Vec::new();
    let lines = match answer(line, &mut notes) {
        Ok(l) => l,
        Err(Flow::Need(calls)) => vec![needs(&calls)],
        Err(Flow::Fail(e)) => vec![failed(&e)],
    };
    (lines, notes)
}

/// Read standard input, answer it with `answer`, and write the notes to
/// standard error and the lines to standard output: the whole `main` of an
/// adapter.
pub fn main_with(
    answer: impl FnOnce(&str, &BTreeMap<String, String>, &mut Vec<String>) -> Result<Vec<String>, Flow>,
) {
    use std::io::{Read, Write};
    let mut input = Vec::new();
    let _ = std::io::stdin()
        .take(MAX_REQUEST as u64 + 1)
        .read_to_end(&mut input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let (lines, notes) = handle_bytes(&input, |l, n| answer(l, &env, n));
    let mut err = std::io::stderr().lock();
    for n in notes {
        let _ = writeln!(err, "{n}");
    }
    let mut out = std::io::stdout().lock();
    for l in lines {
        let _ = writeln!(out, "{l}");
    }
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_in_status_is_refused_unless_the_adapter_asks() {
        let line = r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"dir":"/tmp/x","digest":"sha256:00"}"#;
        assert!(parse(line).err().unwrap().contains("unknown key"));
        let build = Accepts {
            status_build: true,
            ..Accepts::default()
        };
        assert!(parse_with(line, build).is_ok());
        let publish = r#"{"v":1,"op":"pull","site":"a","copy":"b","record":null,"collection":"c","kind":"append","cursor":null,"dir":"/tmp/x"}"#;
        assert!(parse_with(publish, build).is_err());
    }

    #[test]
    fn a_list_read_is_refused_unless_the_adapter_restores() {
        let line = r#"{"v":1,"op":"pull","site":"a","copy":"b","record":null,"collection":"c","kind":"append","cursor":null,"lists":true}"#;
        assert!(parse(line).err().unwrap().contains("unknown key"));
        let lists = Accepts {
            lists: true,
            ..Accepts::default()
        };
        assert!(parse_with(line, lists).is_ok());
        let status = r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"lists":true}"#;
        assert!(parse_with(status, lists).is_err());
    }

    #[test]
    fn images_and_have_are_refused_unless_the_adapter_reads_files() {
        let line = r#"{"v":1,"op":"pull","site":"a","copy":"b","record":null,"collection":"c","kind":"append","cursor":null,"images":{"photo":2097152},"have":["r1"]}"#;
        assert!(parse(line).err().unwrap().contains("unknown key"));
        let files = Accepts {
            files: true,
            ..Accepts::default()
        };
        assert!(parse_with(line, files).is_ok());
        let status = r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"images":{}}"#;
        assert!(parse_with(status, files).is_err());
    }

    #[test]
    fn a_restore_is_refused_unless_the_adapter_restores() {
        let line = r#"{"v":1,"op":"restore","site":"a","copy":"b","record":null,"collection":"c","key":"sha256:00","rows":[]}"#;
        assert!(parse(line).err().unwrap().contains("does not answer"));
        let restore = Accepts {
            restore: true,
            ..Accepts::default()
        };
        assert!(parse_with(line, restore).is_ok());
        let extra = r#"{"v":1,"op":"restore","site":"a","copy":"b","record":null,"collection":"c","key":"sha256:00","rows":[],"cursor":null}"#;
        assert!(parse_with(extra, restore).is_err());
    }

    #[test]
    fn an_unknown_key_is_refused() {
        assert!(
            parse(r#"{"v":1,"op":"describe","x":1}"#)
                .err()
                .unwrap()
                .contains("unknown key")
        );
        assert!(
            parse(r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"token":"x"}"#)
                .is_err()
        );
    }

    #[test]
    fn a_status_or_publish_request_carries_checked_abilities() {
        let r = parse(
            r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"abilities":{"ai":{},"connectors":{"servers":[{"server":"Calendar","tools":["list_events"]}]}}}"#,
        )
        .unwrap();
        let u = abilities_of(&r.obj).unwrap();
        assert_eq!(u.text(), "ai, connectors: Calendar (list_events)");
        let r = parse(r#"{"v":1,"op":"publish","site":"a","copy":"b","record":null,"dir":"/x","digest":"d","from":null,"abilities":{}}"#).unwrap();
        assert!(abilities_of(&r.obj).unwrap().is_empty());
    }

    #[test]
    fn an_unknown_ability_in_a_request_is_refused() {
        let r = parse(
            r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"abilities":{"mind-reading":{}}}"#,
        )
        .unwrap();
        assert!(abilities_of(&r.obj).unwrap_err().contains("mind-reading"));
        let r = parse(
            r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"abilities":{"ai":{"model":"large"}}}"#,
        )
        .unwrap();
        assert!(abilities_of(&r.obj).unwrap_err().contains("no options"));
        let r = parse(
            r#"{"v":1,"op":"status","site":"a","copy":"b","record":null,"abilities":{"connectors":{"servers":[{"server":"Calendar","tools":["../list"]}]}}}"#,
        )
        .unwrap();
        assert!(abilities_of(&r.obj).is_err());
        // A pull carries no abilities.
        assert!(
            parse(r#"{"v":1,"op":"pull","site":"a","copy":"b","record":null,"collection":"c","kind":"append","cursor":null,"abilities":{}}"#)
                .is_err()
        );
    }

    #[test]
    fn another_version_or_op_is_refused() {
        assert!(parse(r#"{"v":2,"op":"describe"}"#).is_err());
        assert!(parse(r#"{"v":1,"op":"delete"}"#).is_err());
        assert!(parse(r#"[1]"#).is_err());
    }

    #[test]
    fn an_oversized_or_non_utf8_request_is_refused() {
        let (l, _) = handle_bytes(&vec![b' '; MAX_REQUEST + 1], |_, _| Ok(vec![]));
        assert!(l[0].contains("over"));
        let (l, _) = handle_bytes(&[0xff, 0xfe], |_, _| Ok(vec![]));
        assert!(l[0].contains("UTF-8"));
    }

    #[test]
    fn an_error_is_cut_to_the_protocol_limit() {
        let (l, _) = handle("x", |_, _| Err(Flow::Fail("é".repeat(5000))));
        assert!(l[0].len() < MAX_ERROR + 40);
    }
}
