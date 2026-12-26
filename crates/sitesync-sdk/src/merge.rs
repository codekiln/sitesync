//! Rows in git and the merge of one host's rows of one collection.
//!
//! A row file is data/<collection>.jsonl: one row per line, keys sorted,
//! rows sorted by origin host and the row's id there.

use crate::json::{self, Value};
use crate::manifest::{Collection, GIT_ORIGIN, Kind, REMOVED, Reach, Type};
use crate::text::{author_name, bad_control, mask_email, strip, timestamp_shape};
use std::collections::{BTreeMap, BTreeSet};

pub type Row = BTreeMap<String, Value>;

pub const KEEP: [&str; 4] = ["author_id", "author_name", "created_at", "source_url"];
const MAX_ID_CHARS: usize = 512;

fn s<'a>(r: &'a Row, k: &str) -> &'a str {
    match r.get(k) {
        Some(Value::Str(v)) => v,
        _ => "",
    }
}

/// Whether a line says `"removed": true`, which makes it a tombstone in a
/// collection that has them.
pub fn marks_removed(r: &Row) -> bool {
    r.get(REMOVED) == Some(&Value::Bool(true))
}

/// Whether a line of `col`'s rows file is a tombstone: it says `"removed":
/// true` and the collection declares no field named `removed`. A tombstone
/// marks a row the owner removed, such as a message a reader asked to have
/// erased; `check` reports one that holds any key besides `id`, `host`,
/// `host_id` and `removed`.
pub fn is_tombstone(r: &Row, col: &Collection) -> bool {
    col.has_tombstones() && marks_removed(r)
}

/// The ids of the tombstones among `col`'s rows.
pub fn tombstoned(rows: &[Row], col: &Collection) -> BTreeSet<String> {
    rows.iter()
        .filter(|r| is_tombstone(r, col))
        .map(|r| s(r, "id").to_string())
        .collect()
}

pub fn sort_key(r: &Row) -> (String, String) {
    (s(r, "host").to_string(), s(r, "host_id").to_string())
}

pub fn read_rows(text: &str) -> Result<Vec<Row>, String> {
    let mut out = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let v = json::parse(line, json::LIMITS).map_err(|e| format!("line {}: {e}", n + 1))?;
        let Value::Obj(r) = v else {
            return Err(format!("line {}: not an object", n + 1));
        };
        let (id, host, hid) = (s(&r, "id"), s(&r, "host"), s(&r, "host_id"));
        if host.is_empty() || hid.is_empty() || id != format!("{host}:{hid}") {
            return Err(format!(
                "line {}: a row needs host, host_id and id = host:host_id",
                n + 1
            ));
        }
        out.push(r);
    }
    Ok(out)
}

pub fn write_rows(rows: &[Row]) -> String {
    let mut out = String::new();
    for r in rows {
        json::write(&Value::Obj(r.clone()), &mut out);
        out.push('\n');
    }
    out
}

fn raw_empty(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null)) || matches!(v, Some(Value::Str(s)) if s.is_empty())
}

/// Whether `t` is `<64 lowercase hex>.<png|jpg|gif|webp>`, the only form
/// an `image` value takes in git.
pub fn image_name(t: &str) -> bool {
    let Some((hash, ext)) = t.split_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(ext, "png" | "jpg" | "gif" | "webp")
}

/// Whether `t` is `<64 lowercase hex>.<ext>` with `ext` one of `exts`: the
/// only form an `image` or `file` value takes in git.
pub fn upload_name(t: &str, exts: &[&str]) -> bool {
    let Some((hash, ext)) = t.split_once('.') else {
        return false;
    };
    crate::files::is_sha256_hex(hash) && exts.contains(&ext)
}

/// Whether `t` follows the author-id rule: 1 to 128 ASCII letters, digits,
/// `_` or `-`. An adapter builds paths and host ids from an author id, so
/// one such as `../admin` must never reach git.
pub fn author_id(t: &str) -> bool {
    (1..=128).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A row with only its declared fields, checked, and no email.
pub fn clean(row: &Row, col: &Collection) -> Result<Row, String> {
    let mut out = Row::new();
    for (f, spec) in &col.fields {
        let mut v = row.get(f).filter(|v| **v != Value::Null).cloned();
        if let Some(Value::Str(t)) = &v {
            v = Some(Value::Str(strip(t).to_string()));
        }
        let empty = raw_empty(v.as_ref());
        if spec.required && empty {
            return Err(format!("missing {f}"));
        }
        match (&spec.ty, &v) {
            (_, None) => {}
            (_, Some(Value::Str(t))) if t.is_empty() => {}
            (Type::Text { max, pattern }, Some(Value::Str(t))) => {
                if t.chars().any(bad_control) {
                    return Err(format!("{f} holds a control character"));
                }
                // The checks apply to the text as stored, after the mask,
                // so a row this function keeps passes it again unchanged:
                // the mask can make a text longer than its maximum or
                // stop it matching its pattern.
                let t = mask_email(t);
                if let Some(m) = max
                    && t.chars().count() > *m
                {
                    return Err(format!("{f} is longer than {m}"));
                }
                if let Some(p) = pattern
                    && !p.full_match(&t)
                {
                    return Err(format!("{f} does not match {}", p.source()));
                }
                v = Some(Value::Str(t));
            }
            // An int or bool field takes only its type, within its range.
            (Type::Int { min, max }, Some(Value::Int(n))) => {
                if min.is_some_and(|m| *n < m) || max.is_some_and(|m| *n > m) {
                    return Err(format!("{f} is out of range"));
                }
            }
            (Type::Bool, Some(Value::Bool(_))) => {}
            // An image value is the name of a file in `data/files/`, which
            // the core computes from the bytes; anything else is refused.
            (Type::Image { .. }, Some(Value::Str(t))) => {
                if !image_name(t) {
                    return Err(format!(
                        "{f} is not a file name of the form <sha256>.<png|jpg|gif|webp>"
                    ));
                }
            }
            // A file value is the name of an object in the site's media
            // store, `<sha256>.<ext>` with one of the field's types.
            (Type::File { types, .. }, Some(Value::Str(t))) => {
                if !upload_name(t, &spec.ty.extensions()) {
                    let list: Vec<&str> = types.iter().map(|t| t.name()).collect();
                    return Err(format!(
                        "{f} is not a file name of the form <sha256>.<{}>",
                        list.join("|")
                    ));
                }
            }
            (ty, Some(_)) => {
                let want = match ty {
                    Type::Text { .. } => "text",
                    Type::Int { .. } => "an integer",
                    Type::Bool => "true or false",
                    Type::Image { .. } | Type::File { .. } => "a file name",
                };
                return Err(format!("{f} is not {want}"));
            }
        }
        if !empty {
            out.insert(f.clone(), v.expect("not empty"));
        }
    }
    for k in KEEP {
        if let Some(Value::Str(t)) = row.get(k) {
            // A name is optional display text: one that breaks the rule is
            // dropped and the row kept, so a name never costs a row.
            if k == "author_name" {
                if let Some(n) = author_name(t) {
                    out.insert(k.to_string(), Value::Str(n.to_string()));
                }
                continue;
            }
            let t = strip(t);
            if t.is_empty() {
                continue;
            }
            // An author id that breaks the rule is dropped and the row kept,
            // as the requirement "An author id is one plain name" asks.
            if k == "author_id" {
                if author_id(t) {
                    out.insert(k.to_string(), Value::Str(t.to_string()));
                }
                continue;
            }
            if t.chars().any(bad_control) {
                return Err(format!("{k} holds a control character"));
            }
            if k == "created_at" && !timestamp_shape(t) {
                return Err("created_at is not a UTC timestamp".into());
            }
            out.insert(k.to_string(), Value::Str(mask_email(t)));
        }
    }
    Ok(out)
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub rows: Vec<Row>,
    pub new: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub skipped: Vec<(String, String)>,
    /// The ids of input rows left out because git holds a tombstone for
    /// them.
    pub left_out: Vec<String>,
}

pub struct Pull<'a> {
    pub col: &'a Collection,
    pub host: &'a str,
    pub complete: bool,
    pub allow_removal: bool,
}

/// Merge one host's rows into the rows git holds. The core stamps the origin:
/// whatever the input says about its host, the rows it adds are `host`'s.
/// Rows written in git and every other host's rows come through unchanged,
/// even one with the same id on its own host. This is the requirement "The
/// core stamps the origin" in `openspec/specs/row-merge/spec.md`; a change
/// here names the requirement it affects and runs `tests/merge.rs`.
pub fn merge(existing: Vec<Row>, input: &[Value], p: &Pull) -> Result<Outcome, String> {
    merge_keeping(existing, input, p, &BTreeSet::new())
}

/// [`merge`], keeping git's row for every host id in `keep`: the rows the
/// adapter or the core skipped. An input row with such an id is left out,
/// and in a `state` collection git's row stays instead of being replaced;
/// the removal guard counts only the rows the read really removes. This is
/// the requirement "A skipped row does not remove a state row" in the
/// `add-uploads-and-restore` change's `row-merge` spec.
///
/// A tombstone in git always stays, and an input row whose id has one is
/// left out and counted in [`Outcome::left_out`]. This is the requirement
/// "A tombstoned row never comes back" in the
/// `add-data-repository-and-media-store` change's `data-repository` spec.
pub fn merge_keeping(
    existing: Vec<Row>,
    input: &[Value],
    p: &Pull,
    keep: &BTreeSet<String>,
) -> Result<Outcome, String> {
    let (col, host) = (p.col, p.host);
    if host == GIT_ORIGIN {
        return Err("rows written in git are edited in git, not pulled".into());
    }
    if col.reach == Reach::HostOnly {
        return Err("this collection stays on its host and is never read".into());
    }
    let state = col.kind == Kind::State;
    if state && !p.complete {
        return Err("a state collection is replaced by the host's read, so the read must say it is complete (--complete)".into());
    }
    let before: BTreeMap<String, Row> = existing
        .iter()
        .map(|r| (s(r, "id").to_string(), r.clone()))
        .collect();
    let removed_ids = tombstoned(&existing, col);
    let mut rows: Vec<Row> = if state {
        existing
            .into_iter()
            .filter(|r| {
                s(r, "host") != host || keep.contains(s(r, "host_id")) || is_tombstone(r, col)
            })
            .collect()
    } else {
        existing
    };
    let mut have: BTreeSet<String> = rows.iter().map(|r| s(r, "id").to_string()).collect();
    let values: Vec<&String> = col
        .fields
        .iter()
        .map(|(f, _)| f)
        .filter(|f| Some(*f) != col.target.as_ref())
        .collect();
    let mut out = Outcome::default();
    for v in input {
        let Value::Obj(row) = v else {
            out.skipped.push((String::new(), "not an object".into()));
            continue;
        };
        let hid = match row.get("id") {
            Some(Value::Str(t)) => strip(t).to_string(),
            Some(Value::Int(n)) if *n != 0 => n.to_string(),
            None | Some(Value::Null | Value::Bool(false) | Value::Int(0)) => String::new(),
            Some(_) => {
                out.skipped
                    .push((String::new(), "id is not text or a number".into()));
                continue;
            }
        };
        if hid.is_empty() {
            out.skipped.push((String::new(), "no id".into()));
            continue;
        }
        // An id is short and has no control characters.
        if hid.chars().any(bad_control) || hid.chars().count() > MAX_ID_CHARS {
            out.skipped.push((
                String::new(),
                "id has a control character or is too long".into(),
            ));
            continue;
        }
        let rid = format!("{host}:{hid}");
        if removed_ids.contains(&rid) {
            if !out.left_out.contains(&rid) {
                out.left_out.push(rid);
            }
            continue;
        }
        if keep.contains(&hid) || have.contains(&rid) {
            continue;
        }
        if state && values.iter().all(|f| raw_empty(row.get(*f))) {
            continue; // a cleared mark
        }
        let mut new = match clean(row, col) {
            Ok(c) => c,
            Err(e) => {
                out.skipped.push((rid, e));
                continue;
            }
        };
        new.insert("id".into(), Value::Str(rid.clone()));
        new.insert("host".into(), Value::Str(host.to_string()));
        new.insert("host_id".into(), Value::Str(hid));
        match before.get(&rid) {
            None => out.new.push(rid.clone()),
            Some(old) if *old != new => out.changed.push(rid.clone()),
            Some(_) => {}
        }
        rows.push(new);
        have.insert(rid);
    }
    if state {
        let had: Vec<&String> = before
            .iter()
            .filter(|(_, r)| s(r, "host") == host && !is_tombstone(r, col))
            .map(|(id, _)| id)
            .collect();
        out.removed = had
            .iter()
            .filter(|id| !have.contains(**id))
            .map(|id| (*id).clone())
            .collect();
        // The removal guard: an empty read of a host that held rows always
        // stops, and so does a read that removes more than half of them.
        // Removing a single row is always allowed, since on a small
        // collection one row can be more than half.
        let empty_read = input.is_empty() && !out.removed.is_empty();
        let too_many = out.removed.len() > 1 && out.removed.len() * 2 > had.len();
        if (empty_read || too_many) && !p.allow_removal {
            return Err(format!(
                "the read would remove {} of the {} rows git holds from {host}; nothing was written. If the host really lost them, run again with --allow-removal",
                out.removed.len(),
                had.len()
            ));
        }
    }
    rows.sort_by_key(sort_key);
    out.rows = rows;
    Ok(out)
}
