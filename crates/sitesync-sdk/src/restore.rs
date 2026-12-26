//! The restore planner: which rows git holds from one copy that the copy's
//! host lost, decided from git's rows and one list read, with no adapter.
//!
//! The rules are the `host-restore` requirements in the
//! `add-uploads-and-restore` change. A collection is planned only when the
//! host holds nothing git lacks; a reader's rows only when the host holds no
//! list of that reader; a row only when a pull brought it from the copy and
//! it names its author.

use crate::digest::{Sha256, hex};
use crate::json::{self, Value};
use crate::manifest::{Collection, Field, GIT_ORIGIN, Kind, Reach};
use crate::merge::{Row, author_id, clean, is_tombstone, tombstoned, upload_name};
use crate::text::{bad_control, strip};
use std::collections::{BTreeMap, BTreeSet};

/// One collection's list read, gathered across its pages.
pub struct ListRead {
    /// The rows the host holds, as the adapter sent them.
    pub rows: Vec<Value>,
    /// The authors of the `list` lines: the readers whose list of the
    /// collection exists on the host, empty or not.
    pub lists: Vec<String>,
    /// Whether every page said `complete: true`.
    pub complete: bool,
}

/// A planned restore of one collection.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// The rows to write, exactly as git holds them, sorted by id.
    pub rows: Vec<Row>,
    /// The ids of the rows the host holds, each in git unchanged, sorted.
    pub held: Vec<String>,
    /// The readers whose list exists on the host, sorted.
    pub lists: Vec<String>,
    /// SHA-256 over the rows the host holds and the list authors; see
    /// [`host_digest`].
    pub digest: String,
    /// Readers left out because their list exists while git holds rows of
    /// theirs that the list lacks.
    pub readers_left_out: usize,
    /// The copy's rows in git left out because they have no author id.
    pub no_author: usize,
}

/// What the planner decided for one collection.
#[derive(Debug, PartialEq)]
pub enum Decision {
    /// Restore these rows.
    Restore(Plan),
    /// Plan nothing for the collection, and say why.
    Skip(String),
}

fn s<'a>(r: &'a Row, k: &str) -> &'a str {
    match r.get(k) {
        Some(Value::Str(v)) => v,
        _ => "",
    }
}

/// A host row's id, by the rules `merge` uses, or `None` when the merge
/// would skip the row for its id.
fn host_row_id(row: &Row) -> Option<String> {
    let hid = match row.get("id") {
        Some(Value::Str(t)) => strip(t).to_string(),
        Some(Value::Int(n)) if *n != 0 => n.to_string(),
        _ => return None,
    };
    if hid.is_empty() || hid.chars().any(bad_control) || hid.chars().count() > 512 {
        return None;
    }
    Some(hid)
}

/// SHA-256 over one line per row the host holds, `row <json>`, sorted by
/// the row's id, then one line per list author, `list <author>`, sorted.
/// The rows are git's, which equal the host's after cleaning. `apply`
/// computes the same digest from its own read to see the host unchanged.
pub fn host_digest(held: &[&Row], lists: &BTreeSet<String>) -> String {
    let mut sorted: Vec<&&Row> = held.iter().collect();
    sorted.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));
    let mut h = Sha256::new();
    for r in sorted {
        let mut line = String::from("row ");
        json::write(&Value::Obj((*r).clone()), &mut line);
        line.push('\n');
        h.update(line.as_bytes());
    }
    for a in lists {
        h.update(format!("list {a}\n").as_bytes());
    }
    hex(&h.finish())
}

/// Plan the restore of one collection to `copy` from git's rows of the
/// collection and one list read of it. It refuses a copy named `git`, a
/// collection that stays on its host and a list read that names an author
/// twice; every other reason to plan nothing is a [`Decision::Skip`].
pub fn plan(
    git: &[Row],
    col: &Collection,
    copy: &str,
    read: &ListRead,
) -> Result<Decision, String> {
    decide(git, col, copy, read, true)
}

/// What a list read shows of a host during `apply`'s restore step, by the
/// planner's rules except the one that a `state` collection's host holds
/// none of it, since a restore that ran, fully or halfway, leaves rows
/// there. `apply` compares the held rows and lists with the plan's.
pub fn host_now(
    git: &[Row],
    col: &Collection,
    copy: &str,
    read: &ListRead,
) -> Result<Decision, String> {
    decide(git, col, copy, read, false)
}

fn decide(
    git: &[Row],
    col: &Collection,
    copy: &str,
    read: &ListRead,
    planning: bool,
) -> Result<Decision, String> {
    if copy == GIT_ORIGIN {
        return Err("rows written in git are never restored to a host".into());
    }
    if col.reach == Reach::HostOnly {
        return Err("this collection stays on its host and is never restored".into());
    }
    let mut lists = BTreeSet::new();
    for a in &read.lists {
        if !lists.insert(a.clone()) {
            return Err(format!("the list read names reader {a:?} twice"));
        }
    }
    if !read.complete {
        return Ok(Decision::Skip(
            "the host's read is not complete, so it may hold rows git lacks".into(),
        ));
    }
    // A host row whose id has a tombstone in git counts as a row git holds,
    // so the tombstone stops neither the restore of other rows nor, in a
    // `state` collection, the rule that the host holds none of it.
    let removed = tombstoned(git, col);
    let is_removed = |v: &Value| match v {
        Value::Obj(row) => {
            host_row_id(row).is_some_and(|h| removed.contains(&format!("{copy}:{h}")))
        }
        _ => false,
    };
    let live = read.rows.iter().filter(|v| !is_removed(v)).count();
    if planning && col.kind == Kind::State && live > 0 {
        return Ok(Decision::Skip(format!(
            "the host still holds {live} rows of this collection, and a state collection is restored only to a host that holds none"
        )));
    }
    let by_id: BTreeMap<&str, &Row> = git.iter().map(|r| (s(r, "id"), r)).collect();
    let images: Vec<&(String, Field)> = col
        .fields
        .iter()
        .filter(|(_, f)| f.ty.is_upload())
        .collect();
    let mut held: Vec<&Row> = Vec::new();
    for v in &read.rows {
        let Value::Obj(row) = v else {
            return Ok(Decision::Skip(
                "the host's read holds a row that is not an object, so it is not complete".into(),
            ));
        };
        let Some(hid) = host_row_id(row) else {
            return Ok(Decision::Skip(
                "the host's read holds a row without a usable id, so it is not complete".into(),
            ));
        };
        let rid = format!("{copy}:{hid}");
        if removed.contains(&rid) {
            held.push(by_id[rid.as_str()]);
            continue;
        }
        // An upload the host still holds by its ref can't be compared with
        // git's file name without its bytes.
        for (f, field) in &images {
            if let Some(Value::Str(t)) = row.get(f.as_str())
                && !strip(t).is_empty()
                && !upload_name(strip(t), &field.ty.extensions())
            {
                return Ok(Decision::Skip(format!(
                    "the host holds {rid} with an upload in {f} that git holds by file name; pull first"
                )));
            }
        }
        let mut cleaned = match clean(row, col) {
            Ok(c) => c,
            Err(e) => {
                return Ok(Decision::Skip(format!(
                    "the host's read holds {rid}, which a pull would skip ({e}), so it is not complete"
                )));
            }
        };
        let author = s(&cleaned, "author_id").to_string();
        if author.is_empty() || !lists.contains(&author) {
            return Ok(Decision::Skip(format!(
                "the host's read holds {rid} without a list line for its author, so it is not complete"
            )));
        }
        cleaned.insert("id".into(), Value::Str(rid.clone()));
        cleaned.insert("host".into(), Value::Str(copy.to_string()));
        cleaned.insert("host_id".into(), Value::Str(hid));
        match by_id.get(rid.as_str()) {
            Some(g) if **g == cleaned => held.push(g),
            Some(_) => {
                return Ok(Decision::Skip(format!(
                    "the host holds {rid} with other fields than git holds; the two must match before a restore"
                )));
            }
            None => {
                return Ok(Decision::Skip(format!(
                    "the host holds {rid}, which git lacks; pull first"
                )));
            }
        }
    }
    let held_ids: BTreeSet<&str> = held.iter().map(|r| s(r, "id")).collect();
    let mut rows = Vec::new();
    let mut left_out = BTreeSet::new();
    let mut no_author = 0;
    for r in git {
        let (id, host, hid) = (s(r, "id"), s(r, "host"), s(r, "host_id"));
        if host != copy || hid.is_empty() || id != format!("{copy}:{hid}") || is_tombstone(r, col) {
            continue;
        }
        let author = s(r, "author_id");
        if !author_id(author) {
            no_author += 1;
            continue;
        }
        if held_ids.contains(id) {
            continue;
        }
        if lists.contains(author) {
            left_out.insert(author);
            continue;
        }
        rows.push(r.clone());
    }
    rows.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));
    let digest = host_digest(&held, &lists);
    Ok(Decision::Restore(Plan {
        rows,
        held: held_ids.iter().map(|i| i.to_string()).collect(),
        lists: lists.into_iter().collect(),
        digest,
        readers_left_out: left_out.len(),
        no_author,
    }))
}
