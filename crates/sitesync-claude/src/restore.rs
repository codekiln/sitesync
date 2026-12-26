//! Putting a copy's rows back into the artifact's database.
//!
//! A `restore` request carries rows exactly as git holds them, each from
//! this copy and with the reader's id as its author id. The adapter reads
//! every reader document with `list_rows`, refuses a reader whose document
//! already holds the collection's list, and writes each reader's list with
//! a `merge` of that one field, conditioned on the version it read or on the
//! document's absence. It writes at most [`BATCH_DOCS`] documents per
//! `write_rows` call, one call per round. The core reads the host again
//! afterwards; that read, not this answer, decides whether the restore
//! worked.

use crate::artifact::{self, READERS, Set, Target};
use crate::config::{Config, valid_reader, valid_row_id};
use crate::results::{self, Doc};
use crate::session::{Flow, Session};
use sitesync_sdk::digest::{hex, sha256};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::{Call, obj};
use std::collections::BTreeMap;

/// The most documents one `write_rows` call writes: the connector's
/// `db_write` commits at most 50 operations, all or none.
pub const BATCH_DOCS: usize = 50;

/// The keys a restored row may hold that are not the collection's fields.
const ROW_KEYS: [&str; 7] = [
    "id",
    "host",
    "host_id",
    "author_id",
    "author_name",
    "created_at",
    "source_url",
];

/// The rows to restore, grouped by reader: the reader's id, then each row
/// as the reader's document holds it.
pub type Lists = BTreeMap<String, Vec<Value>>;

/// Check every row and build each reader's list. A row whose author id is
/// missing or not a reader's id, whose host id is not that author id, `-`
/// and a row id, or which holds a value other than text, a number or
/// true/false, refuses the whole request, before any call.
///
/// With `schema`, each restored row holds it as `_schema`, as a page built
/// with `site/shared/sitesync.js` stores it, so a later pull reads the row
/// as written under the manifest's current schema.
pub fn lists_of(copy: &str, rows: &[Value], schema: Option<i64>) -> Result<Lists, String> {
    let mut out: Lists = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for (n, r) in rows.iter().enumerate() {
        let at = format!("row {}", n + 1);
        let Value::Obj(r) = r else {
            return Err(format!("{at} is not an object"));
        };
        let text = |k: &str| match r.get(k) {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        let host_id = text("host_id").ok_or_else(|| format!("{at} has no host_id"))?;
        let shown = sitesync_sdk::text::printable(&crate::session::cut(host_id, 80));
        if text("host") != Some(copy) || text("id") != Some(&format!("{copy}:{host_id}")) {
            return Err(format!("row {shown:?} did not come from copy {copy:?}"));
        }
        let author = match text("author_id") {
            Some(a) if valid_reader(a) => a,
            Some(_) => {
                return Err(format!(
                    "row {shown:?}'s author id is not a reader's id on a Claude artifact"
                ));
            }
            None => return Err(format!("row {shown:?} has no author id")),
        };
        let row_id = host_id
            .strip_prefix(author)
            .and_then(|rest| rest.strip_prefix('-'))
            .filter(|id| valid_row_id(id))
            .ok_or_else(|| {
                format!("row {shown:?}'s host id does not belong to its author {author}")
            })?;
        if !seen.insert(host_id.to_string()) {
            return Err(format!("row {shown:?} appears twice"));
        }
        let mut item = BTreeMap::new();
        item.insert("id".to_string(), Value::Str(row_id.to_string()));
        for k in ["created_at", "author_name"] {
            match r.get(k) {
                None | Some(Value::Null) => {}
                Some(Value::Str(v)) => {
                    item.insert(k.to_string(), Value::Str(v.clone()));
                }
                Some(_) => return Err(format!("row {shown:?}'s {k} is not text")),
            }
        }
        for (k, v) in r {
            if ROW_KEYS.contains(&k.as_str()) {
                continue;
            }
            if !matches!(
                v,
                Value::Null | Value::Bool(_) | Value::Int(_) | Value::Str(_)
            ) {
                return Err(format!(
                    "row {shown:?}'s {} is not text, a number or true/false",
                    sitesync_sdk::text::printable(&crate::session::cut(k, 80))
                ));
            }
            item.insert(k.clone(), v.clone());
        }
        if let Some(n) = schema {
            item.insert("_schema".to_string(), Value::Int(n));
        }
        out.entry(author.to_string())
            .or_default()
            .push(Value::Obj(item));
    }
    Ok(out)
}

/// A reader document as the read found it: absent, or present at a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Absent,
    At(i64),
}

fn list_call(slug: &str, cursor: Option<&str>) -> Call {
    let mut args = vec![
        ("slug", Value::Str(slug.to_string())),
        ("collection", Value::Str(READERS.into())),
        ("limit", Value::Int(crate::rows::PAGE_DOCS)),
    ];
    if let Some(c) = cursor {
        args.push(("cursor", Value::Str(c.to_string())));
    }
    artifact::op(
        "list_rows",
        Some(Value::Obj(
            args.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        )),
        None,
    )
}

/// Read every reader document with the connector, page by page, and say
/// for each reader in `lists` whether its document is absent or at which
/// version. Refuses a reader whose document holds the collection's field,
/// whose document could not be read, or whose version the read lacks.
fn read_readers(
    sess: &mut Session,
    slug: &str,
    collection: &str,
    lists: &Lists,
) -> Result<BTreeMap<String, Found>, Flow> {
    let mut found: BTreeMap<String, Found> =
        lists.keys().map(|r| (r.clone(), Found::Absent)).collect();
    let mut cursor: Option<String> = None;
    loop {
        let out = sess.ask(vec![list_call(slug, cursor.as_deref())])?;
        artifact::one_set(&out, Some(Set::Connector))?;
        let page = results::db_page(&out[0]).map_err(|e| format!("the list_rows result: {e}"))?;
        for d in &page.docs {
            let (id, data, too_large, version) = match d {
                Doc::Unreadable(e) => {
                    return Err(Flow::Fail(format!(
                        "the artifact holds a reader document sitesync cannot read ({e}), so it cannot tell whether a restored reader's list exists; nothing was written"
                    )));
                }
                Doc::Read {
                    id,
                    data,
                    too_large,
                    version,
                } => (id, data, *too_large, *version),
            };
            let Some(slot) = found.get_mut(id) else {
                continue;
            };
            if too_large {
                return Err(Flow::Fail(format!(
                    "reader {id}'s document is too large to list, so sitesync cannot tell whether it holds {collection}; nothing was written"
                )));
            }
            if !matches!(
                data.as_ref().and_then(|d| d.get(collection)),
                None | Some(Value::Null)
            ) {
                return Err(Flow::Fail(format!(
                    "reader {id} already has a {collection} list on the artifact, so sitesync restores none of their rows; run plan --restore again"
                )));
            }
            match version {
                Some(v) => *slot = Found::At(v),
                None => {
                    return Err(Flow::Fail(format!(
                        "the list_rows result gives no version for reader {id}'s document; nothing was written"
                    )));
                }
            }
        }
        match page.next {
            None => return Ok(found),
            Some(n) if cursor.as_deref() == Some(n.as_str()) => {
                return Err(Flow::Fail(
                    "list_rows returned the cursor it was given".into(),
                ));
            }
            Some(n) => cursor = Some(n),
        }
    }
}

/// The idempotency key of one batch: from the request's `key`, the
/// collection, the batch's number and each document's path and version.
pub fn batch_key(key: &str, collection: &str, batch: usize, docs: &[(&str, Found)]) -> String {
    let mut text = format!("{key}\n{collection}\n{batch}\n");
    for (reader, f) in docs {
        match f {
            Found::Absent => text.push_str(&format!("{READERS}/{reader} absent\n")),
            Found::At(v) => text.push_str(&format!("{READERS}/{reader} {v}\n")),
        }
    }
    format!("sitesync-restore-{}", &hex(&sha256(text.as_bytes()))[..40])
}

/// The `write_rows` call for one batch of readers.
fn write_call(
    slug: &str,
    collection: &str,
    key: &str,
    batch: usize,
    docs: &[(&str, Found)],
    lists: &Lists,
) -> Call {
    let ops = docs
        .iter()
        .map(|(reader, f)| {
            let mut op = vec![
                ("op", Value::Str("merge".into())),
                ("path", Value::Str(format!("{READERS}/{reader}"))),
                (
                    "data",
                    obj([(collection, Value::Arr(lists[*reader].clone()))]),
                ),
            ];
            if let Found::At(v) = f {
                op.push(("ifVersion", Value::Int(*v)));
            }
            Value::Obj(op.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        })
        .collect();
    artifact::op(
        "write_rows",
        Some(obj([
            ("slug", Value::Str(slug.to_string())),
            ("ops", Value::Arr(ops)),
            (
                "idempotencyKey",
                Value::Str(batch_key(key, collection, batch, docs)),
            ),
        ])),
        None,
    )
}

/// Answer a `restore` request.
#[allow(clippy::too_many_arguments)]
pub fn restore(
    sess: &mut Session,
    cfg: &Config,
    known: Option<Target>,
    copy: &str,
    collection: &str,
    key: &str,
    rows: &[Value],
    schema: Option<i64>,
) -> Result<Vec<String>, Flow> {
    let Some(t) = known else {
        return Err(Flow::Fail(
            "the restore names no record; publish the copy first".into(),
        ));
    };
    if !key.starts_with("sha256:") || key.len() > 200 {
        return Err(Flow::Fail("the restore's key is not sha256:<hex>".into()));
    }
    let lists = lists_of(copy, rows, schema)?;
    let shown = artifact::inspect(sess, &t, cfg, false)?;
    if shown.set != Set::Connector {
        return Err(Flow::Fail(
            "a restore writes with the claude-artifacts connector's db_write, which the built-in Artifact tools lack; carry out the order in a session with the connector"
                .into(),
        ));
    }
    artifact::check_rules(&shown.capabilities)?;
    let found = read_readers(sess, &shown.slug, collection, &lists)?;
    let docs: Vec<(&str, Found)> = found.iter().map(|(r, f)| (r.as_str(), *f)).collect();
    for (n, batch) in docs.chunks(BATCH_DOCS).enumerate() {
        let out = sess.ask(vec![write_call(
            &shown.slug,
            collection,
            key,
            n + 1,
            batch,
            &lists,
        )])?;
        artifact::one_set(&out, Some(Set::Connector))?;
    }
    Ok(vec![json::to_string(&obj([
        ("ok", Value::Bool(true)),
        ("restored", Value::Int(rows.len() as i64)),
    ]))])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(host_id: &str, author: Option<&str>) -> Value {
        let mut r = vec![
            ("id", Value::Str(format!("claude:{host_id}"))),
            ("host", Value::Str("claude".into())),
            ("host_id", Value::Str(host_id.into())),
            ("created_at", Value::Str("2026-12-10T14:03:00Z".into())),
            ("text", Value::Str("A made-up comment.".into())),
        ];
        if let Some(a) = author {
            r.push(("author_id", Value::Str(a.into())));
        }
        Value::Obj(r.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    #[test]
    fn restore_row_naming_another_reader_is_refused() {
        let e = lists_of("claude", &[row("r2-m4", Some("r1"))], None).unwrap_err();
        assert!(e.contains("does not belong"), "{e}");
    }

    #[test]
    fn restore_row_without_author_id_is_refused() {
        let e = lists_of("claude", &[row("r1-m4", None)], None).unwrap_err();
        assert!(e.contains("no author id"), "{e}");
        let e = lists_of("claude", &[row("r1-m4", Some("../r1"))], None).unwrap_err();
        assert!(e.contains("not a reader's id"), "{e}");
    }

    #[test]
    fn a_row_from_another_copy_is_refused() {
        let mut r = row("r1-m4", Some("r1"));
        if let Value::Obj(o) = &mut r {
            o.insert("host".into(), Value::Str("chatgpt".into()));
        }
        assert!(lists_of("claude", &[r], None).is_err());
    }

    #[test]
    fn a_row_becomes_the_readers_list_item() {
        let l = lists_of("claude", &[row("r1-m4", Some("r1"))], None).unwrap();
        assert_eq!(
            json::to_string(&Value::Arr(l["r1"].clone())),
            r#"[{"created_at":"2026-12-10T14:03:00Z","id":"m4","text":"A made-up comment."}]"#
        );
    }

    #[test]
    fn restored_row_carries_the_schema() {
        let l = lists_of("claude", &[row("r1-m4", Some("r1"))], Some(2)).unwrap();
        assert_eq!(
            json::to_string(&Value::Arr(l["r1"].clone())),
            r#"[{"_schema":2,"created_at":"2026-12-10T14:03:00Z","id":"m4","text":"A made-up comment."}]"#
        );
    }

    #[test]
    fn batch_keys_differ_by_batch_and_version() {
        let a = batch_key("sha256:00", "c", 1, &[("r1", Found::Absent)]);
        assert_ne!(a, batch_key("sha256:00", "c", 2, &[("r1", Found::Absent)]));
        assert_ne!(a, batch_key("sha256:00", "c", 1, &[("r1", Found::At(3))]));
        assert_ne!(a, batch_key("sha256:01", "c", 1, &[("r1", Found::Absent)]));
    }
}
