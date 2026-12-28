//! Reading the uploads a page's rows point to, as artifact assets.
//!
//! A reader's page stores the id that `upload(file)` returned in the row's
//! `image` or `file` field. For a pull request with `images`, the adapter
//! lists the artifact's assets with `list_assets`, reads each asset a row
//! points to once with `read_asset`, in parts, joins the parts, checks them
//! against the SHA-256 the listing gave, and sends them as one file line
//! whose `ref` is the asset's id. The core checks the bytes again, decides
//! the type and names the file.
//!
//! A bad upload costs only its rows: a row whose asset is missing, larger
//! than its field allows, not readable, sends parts past its listed size, or
//! joins to another hash than the listing's is answered with a skipped line,
//! and the read stays complete. Everything in a result is hostile: the
//! listing and every part are read with the strict JSON reader, the part's
//! id and offset must be the ones asked for, and a read stops as soon as it
//! passes the listed size.
//!
//! No tool result shape for `list_assets` or `read_asset` has been recorded
//! from a live run yet; the shapes this module reads are the ones
//! `docs/adapters.md` names, and the live test of the change records them.

use crate::artifact::{self, Set, Target};
use crate::results::first_object;
use crate::session::{Flow, Session, cut};
use sitesync_sdk::files::{decode_base64, encode_base64, is_sha256_hex, sha256_hex};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::valid_name;
use sitesync_sdk::protocol::{MAX_CALLS, MAX_ERROR, MAX_ROUNDS, MAX_ROWS, obj, valid_host_id};
use sitesync_sdk::text::printable;
use std::collections::{BTreeMap, BTreeSet};

/// The largest part `read_asset` returns: 4 MiB of bytes.
pub const PART_BYTES: usize = 4 << 20;
/// The largest `max_bytes` a request may name: the core sends at most
/// 8 MiB for a `file` field and 4 MiB for an `image` field.
pub const MAX_ASSET_BYTES: usize = 8 << 20;
/// The listed bytes one request reads at most. Each read's result travels
/// back in the request as base64, a third larger, beside the page's other
/// results, and a request may be 64 MiB.
pub const READ_BUDGET: usize = 24 << 20;
/// The assets one request reads at most: one round holds one part of each.
pub const MAX_ASSETS: usize = MAX_CALLS;

/// What a pull request asks about uploads: each field's `max_bytes`, and the
/// host ids of the rows git already holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub images: BTreeMap<String, usize>,
    pub have: BTreeSet<String>,
}

/// Read a pull request's `images` and `have`, strictly. None when the
/// request carries neither.
pub fn wanted_of(o: &BTreeMap<String, Value>) -> Result<Option<Wanted>, String> {
    let images = match o.get("images") {
        None => {
            if o.contains_key("have") {
                return Err("the request has have but no images".into());
            }
            return Ok(None);
        }
        Some(Value::Obj(m)) => m,
        Some(_) => return Err("the request's images is not an object".into()),
    };
    let mut w = Wanted::default();
    for (f, v) in images {
        if !valid_name(f) {
            return Err("the request's images names a field that is not a name".into());
        }
        match v {
            Value::Int(n) if *n > 0 && (*n as u64) <= MAX_ASSET_BYTES as u64 => {
                w.images.insert(f.clone(), *n as usize);
            }
            _ => {
                return Err(format!(
                    "the request's images gives {f} a max_bytes that is not 1 to {MAX_ASSET_BYTES}"
                ));
            }
        }
    }
    match o.get("have") {
        None => {}
        Some(Value::Arr(a)) if a.len() <= MAX_ROWS => {
            for id in a {
                match id {
                    Value::Str(s) if valid_host_id(s) => {
                        w.have.insert(s.clone());
                    }
                    _ => {
                        return Err(
                            "the request's have holds an entry that is not a host id".into()
                        );
                    }
                }
            }
        }
        Some(_) => return Err("the request's have is not a list of host ids".into()),
    }
    Ok(Some(w))
}

/// Whether `v` is already a file name, `<sha256>.<ext>`, as git holds an
/// `image` or `file` value: a restored row, whose file git has.
pub fn is_stored_name(v: &str) -> bool {
    match v.split_once('.') {
        Some((hash, ext)) => {
            is_sha256_hex(hash)
                && (1..=5).contains(&ext.len())
                && ext
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        None => false,
    }
}

/// One asset as `list_assets` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub size: usize,
    pub sha256: String,
}

/// One page of `list_assets`: the assets with a readable entry, the ids
/// whose entry is not readable, and the next page's cursor.
#[derive(Debug, Default)]
pub struct AssetPage {
    pub assets: BTreeMap<String, Listed>,
    pub bad: BTreeSet<String>,
    pub next: Option<String>,
}

/// Read a saved `list_assets` result. An entry for an id that appears twice
/// refuses the whole result, so a listing cannot give one asset two hashes.
pub fn asset_page(text: &str, slug: &str) -> Result<AssetPage, String> {
    let (o, _) = first_object(text)?;
    if let Some(v) = o.get("slug")
        && v != &Value::Str(slug.to_string())
    {
        return Err("it names another artifact".into());
    }
    let Some(Value::Arr(list)) = o.get("assets") else {
        return Err("it has no assets list".into());
    };
    let next = match o.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::Str(c)) if c.is_empty() => None,
        Some(Value::Str(c)) if crate::config::valid_cursor(c) => Some(c.clone()),
        Some(_) => return Err("its nextCursor is not a plain cursor".into()),
    };
    let mut p = AssetPage {
        next,
        ..AssetPage::default()
    };
    for a in list {
        let Value::Obj(a) = a else {
            return Err("an entry is not an object".into());
        };
        let Some(Value::Str(id)) = a.get("id") else {
            return Err("an entry has no id".into());
        };
        if !valid_host_id(id) {
            // No row can name such an id, so it is never needed.
            continue;
        }
        if p.assets.contains_key(id) || p.bad.contains(id) {
            return Err(format!("it lists asset {id} twice"));
        }
        match (a.get("size"), a.get("sha256")) {
            (Some(Value::Int(n)), Some(Value::Str(h))) if *n >= 0 && is_sha256_hex(h) => {
                let size = usize::try_from(*n).unwrap_or(usize::MAX);
                p.assets.insert(
                    id.clone(),
                    Listed {
                        size,
                        sha256: h.clone(),
                    },
                );
            }
            _ => {
                p.bad.insert(id.clone());
            }
        }
    }
    Ok(p)
}

/// One part `read_asset` returned.
#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    pub bytes: Vec<u8>,
    pub next: Option<usize>,
}

/// Read a saved `read_asset` result for asset `id` at `offset`.
pub fn part_of(text: &str, id: &str, offset: usize) -> Result<Part, String> {
    let (o, _) = first_object(text)?;
    if o.get("id") != Some(&Value::Str(id.to_string())) {
        return Err("it names another asset".into());
    }
    if o.get("offset") != Some(&Value::Int(offset as i64)) {
        return Err("it starts at another offset than the one asked for".into());
    }
    let Some(Value::Str(b64)) = o.get("base64") else {
        return Err("it holds no base64 text".into());
    };
    let bytes = decode_base64(b64)?;
    let next = match o.get("nextOffset") {
        None | Some(Value::Null) => None,
        Some(Value::Int(n)) if *n >= 0 => Some(usize::try_from(*n).unwrap_or(usize::MAX)),
        Some(_) => return Err("its nextOffset is not a whole number".into()),
    };
    if bytes.len() > PART_BYTES {
        return Err(format!(
            "it returned more than {PART_BYTES} bytes in one part"
        ));
    }
    if let Some(n) = next
        && (bytes.is_empty() || n != offset + bytes.len())
    {
        return Err("its nextOffset does not follow the bytes it returned".into());
    }
    Ok(Part { bytes, next })
}

fn conn(t: &Target, extra: Vec<(&str, Value)>) -> Result<Value, String> {
    let slug = t
        .slug
        .as_ref()
        .ok_or("the copy's slug is not known; set SITESYNC_CLAUDE_SLUG")?;
    let mut v = vec![("slug", Value::Str(slug.clone()))];
    v.extend(extra);
    Ok(Value::Obj(
        v.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
    ))
}

/// The `list_assets` call: the connector's tool, which gives each asset's
/// size and SHA-256. The built-in tools cannot read an asset's bytes, so the
/// operation has no built-in form.
pub fn list_call(t: &Target, cursor: Option<&str>) -> Result<sitesync_sdk::protocol::Call, String> {
    let mut extra = Vec::new();
    if let Some(c) = cursor {
        extra.push(("cursor", Value::Str(c.to_string())));
    }
    Ok(artifact::op("list_assets", Some(conn(t, extra)?), None))
}

/// The `read_asset` call for one part of asset `id`.
pub fn read_call(
    t: &Target,
    id: &str,
    offset: usize,
) -> Result<sitesync_sdk::protocol::Call, String> {
    let extra = vec![
        ("id", Value::Str(id.to_string())),
        ("offset", Value::Int(offset as i64)),
    ];
    Ok(artifact::op("read_asset", Some(conn(t, extra)?), None))
}

/// One field of one row that points to an asset.
struct Use {
    row: usize,
    field: String,
    cap: usize,
}

/// What became of one asset.
enum Got {
    Bytes(Vec<u8>),
    Bad(String),
}

/// A row's id, `<reader>-<row id>`.
fn row_id(r: &Value) -> &str {
    match r {
        Value::Obj(o) => match o.get("id") {
            Some(Value::Str(s)) => s,
            _ => "",
        },
        _ => "",
    }
}

fn field_text<'a>(r: &'a Value, f: &str) -> Option<&'a str> {
    let Value::Obj(o) = r else { return None };
    let Some(Value::Obj(fields)) = o.get("fields") else {
        return None;
    };
    match fields.get(f) {
        Some(Value::Str(s)) => Some(s),
        _ => None,
    }
}

/// The answer lines one page's uploads add: the rows to send, then one file
/// line per asset a sent row names, then one skipped line per row left out.
pub struct Read {
    pub rows: Vec<Value>,
    pub files: Vec<String>,
    pub skipped: Vec<String>,
}

fn skipped_line(id: &str, reason: &str) -> String {
    json::to_string(&obj([(
        "skipped",
        obj([
            ("id", Value::Str(id.to_string())),
            ("reason", Value::Str(cut(&printable(reason), MAX_ERROR))),
        ]),
    )]))
}

/// Read the uploads `rows` point to, for the fields in `w`, in tool set
/// `set`, on the artifact `t`.
pub fn read(
    sess: &mut Session,
    set: Set,
    t: &Target,
    rows: Vec<Value>,
    w: &Wanted,
    notes: &mut Vec<String>,
) -> Result<Read, Flow> {
    let mut why: BTreeMap<usize, String> = BTreeMap::new();
    let mut uses: BTreeMap<String, Vec<Use>> = BTreeMap::new();
    for (i, r) in rows.iter().enumerate() {
        let id = row_id(r);
        if w.have.contains(id) {
            continue;
        }
        for (f, cap) in &w.images {
            let Some(v) = field_text(r, f) else { continue };
            if is_stored_name(v) {
                continue;
            }
            if !valid_host_id(v) {
                why.entry(i)
                    .or_insert_with(|| format!("its {f} is not an upload's id"));
                continue;
            }
            uses.entry(v.to_string()).or_default().push(Use {
                row: i,
                field: f.clone(),
                cap: *cap,
            });
        }
    }
    // The assets still needed by a row that is not already left out.
    uses.retain(|_, us| us.iter().any(|u| !why.contains_key(&u.row)));
    let mut got: BTreeMap<String, Got> = BTreeMap::new();
    if !uses.is_empty() {
        if set == Set::Builtin {
            return Err(Flow::Fail(
                "rows point to uploads, which the built-in Artifact tools cannot read; run the pull from a session with the claude-artifacts connector".into(),
            ));
        }
        read_assets(sess, t, &uses, &mut got)?;
    }
    for (asset, us) in &uses {
        for u in us {
            let reason = match &got[asset] {
                Got::Bad(e) => Some(format!("its {} upload {asset}: {e}", u.field)),
                Got::Bytes(b) if b.len() > u.cap => Some(format!(
                    "its {} upload {asset} is {} bytes, over the field's max_bytes of {}",
                    u.field,
                    b.len(),
                    u.cap
                )),
                Got::Bytes(_) => None,
            };
            if let Some(e) = reason {
                why.entry(u.row).or_insert(e);
            }
        }
    }
    let mut files = Vec::new();
    for (asset, us) in &uses {
        if let Got::Bytes(b) = &got[asset]
            && us.iter().any(|u| !why.contains_key(&u.row))
        {
            files.push(json::to_string(&obj([(
                "file",
                obj([
                    ("ref", Value::Str(asset.clone())),
                    ("sha256", Value::Str(sha256_hex(b))),
                    ("base64", Value::Str(encode_base64(b))),
                ]),
            )])));
        }
    }
    let mut skipped = Vec::new();
    let mut kept = Vec::new();
    for (i, r) in rows.into_iter().enumerate() {
        match why.get(&i) {
            Some(e) => {
                let id = row_id(&r).to_string();
                notes.push(format!("skipped row {id}: {e}"));
                skipped.push(skipped_line(&id, e));
            }
            None => kept.push(r),
        }
    }
    Ok(Read {
        rows: kept,
        files,
        skipped,
    })
}

/// The reason given to an asset this request did not get to.
const LATER: &str = "one request reads at most 20 uploads and 24 MiB of them, in at most 10 agent rounds; pull again to read it";

/// List the needed assets, then read each in parts, one round per part.
fn read_assets(
    sess: &mut Session,
    t: &Target,
    uses: &BTreeMap<String, Vec<Use>>,
    got: &mut BTreeMap<String, Got>,
) -> Result<(), Flow> {
    let slug = t.slug.clone().unwrap_or_default();
    // The listing, page by page, until every needed asset is found.
    let mut listed: BTreeMap<String, Listed> = BTreeMap::new();
    let mut cursor: Option<String> = None;
    let mut whole = false;
    loop {
        if sess.used() >= MAX_ROUNDS {
            break;
        }
        let out = sess.ask(vec![list_call(t, cursor.as_deref())?])?;
        artifact::one_set(&out, Some(Set::Connector))?;
        let p = asset_page(&out[0], &slug).map_err(|e| format!("the list_assets result: {e}"))?;
        for id in p.bad {
            if uses.contains_key(&id) && !got.contains_key(&id) && !listed.contains_key(&id) {
                got.insert(
                    id,
                    Got::Bad("list_assets gives no size and SHA-256 for it".into()),
                );
            }
        }
        for (id, a) in p.assets {
            if uses.contains_key(&id) && !got.contains_key(&id) {
                if listed.contains_key(&id) {
                    return Err(Flow::Fail(format!(
                        "the list_assets results list asset {id} twice"
                    )));
                }
                listed.insert(id, a);
            }
        }
        if uses
            .keys()
            .all(|k| listed.contains_key(k) || got.contains_key(k))
        {
            whole = true;
            break;
        }
        match p.next {
            None => {
                whole = true;
                break;
            }
            Some(n) if Some(&n) == cursor.as_ref() => {
                return Err(Flow::Fail(
                    "list_assets returned the cursor it was given".into(),
                ));
            }
            Some(n) => cursor = Some(n),
        }
    }
    for id in uses.keys() {
        if !listed.contains_key(id) && !got.contains_key(id) {
            got.insert(
                id.clone(),
                Got::Bad(if whole {
                    "the artifact holds no such asset".into()
                } else {
                    LATER.into()
                }),
            );
        }
    }
    // Choose what this request reads: an asset over every field's cap is
    // never read, and the rest go in id order within the budget.
    let mut reading: BTreeMap<String, (usize, Vec<u8>)> = BTreeMap::new();
    let mut budget = 0usize;
    for (id, a) in &listed {
        let cap = uses[id].iter().map(|u| u.cap).max().unwrap_or(0);
        if a.size > cap {
            got.insert(
                id.clone(),
                Got::Bad(format!(
                    "list_assets gives it as {} bytes, over the field's max_bytes of {cap}",
                    a.size
                )),
            );
        } else if reading.len() < MAX_ASSETS && budget + a.size <= READ_BUDGET {
            budget += a.size;
            reading.insert(id.clone(), (0, Vec::new()));
        } else {
            got.insert(id.clone(), Got::Bad(LATER.into()));
        }
    }
    // One round per part, with one call for every asset still being read.
    while !reading.is_empty() {
        if sess.used() >= MAX_ROUNDS {
            for id in reading.keys() {
                got.insert(id.clone(), Got::Bad(LATER.into()));
            }
            break;
        }
        let ids: Vec<String> = reading.keys().cloned().collect();
        let calls = ids
            .iter()
            .map(|id| read_call(t, id, reading[id].0))
            .collect::<Result<Vec<_>, _>>()?;
        let outs = sess.ask_lenient(calls)?;
        for (id, out) in ids.iter().zip(outs) {
            let a = &listed[id];
            let (offset, mut bytes) = reading.remove(id).expect("being read");
            let part = match out {
                Err(e) => Err(format!("read_asset failed: {e}")),
                Ok(text) => {
                    part_of(&text, id, offset).map_err(|e| format!("the read_asset result: {e}"))
                }
            };
            let part = match part {
                Ok(p) => p,
                Err(e) => {
                    got.insert(id.clone(), Got::Bad(e));
                    continue;
                }
            };
            bytes.extend_from_slice(&part.bytes);
            if bytes.len() > a.size {
                got.insert(
                    id.clone(),
                    Got::Bad(format!(
                        "read_asset kept sending parts past the {} bytes list_assets gives; reading stopped",
                        a.size
                    )),
                );
                continue;
            }
            match part.next {
                Some(n) => {
                    reading.insert(id.clone(), (n, bytes));
                }
                None => {
                    let h = sha256_hex(&bytes);
                    got.insert(
                        id.clone(),
                        if h == a.sha256 {
                            Got::Bytes(bytes)
                        } else {
                            Got::Bad(format!(
                                "its joined parts hash to {h}, not the {} list_assets gives",
                                a.sha256
                            ))
                        },
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(text: &str) -> BTreeMap<String, Value> {
        match json::parse(text, json::LIMITS).unwrap() {
            Value::Obj(o) => o,
            _ => panic!(),
        }
    }

    #[test]
    fn images_and_have_are_read_strictly() {
        let w = wanted_of(&req(r#"{"images":{"photo":2097152},"have":["u_a-m1"]}"#))
            .unwrap()
            .unwrap();
        assert_eq!(w.images["photo"], 2_097_152);
        assert!(w.have.contains("u_a-m1"));
        assert_eq!(wanted_of(&req("{}")).unwrap(), None);
        for bad in [
            r#"{"have":["u_a-m1"]}"#,
            r#"{"images":{"photo":0}}"#,
            r#"{"images":{"photo":9000000000}}"#,
            r#"{"images":{"../x":10}}"#,
            r#"{"images":{"photo":10},"have":["a/b"]}"#,
            r#"{"images":{"photo":10},"have":"u_a-m1"}"#,
        ] {
            assert!(wanted_of(&req(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_stored_name_is_a_hash_and_a_short_extension() {
        let h = "a".repeat(64);
        assert!(is_stored_name(&format!("{h}.png")));
        assert!(is_stored_name(&format!("{h}.mp4")));
        assert!(!is_stored_name("asset-1"));
        assert!(!is_stored_name(&format!("{h}.PNG")));
        assert!(!is_stored_name(&format!("{h}.png.html")));
    }

    #[test]
    fn a_listing_that_names_one_asset_twice_is_refused() {
        let h = "b".repeat(64);
        let t = format!(
            r#"{{"assets":[{{"id":"a1","size":3,"sha256":"{h}"}},{{"id":"a1","size":4,"sha256":"{h}"}}],"nextCursor":""}}"#
        );
        assert!(asset_page(&t, "s").unwrap_err().contains("twice"));
    }

    #[test]
    fn a_listing_for_another_artifact_is_refused() {
        let t = r#"{"slug":"other","assets":[],"nextCursor":""}"#;
        assert!(asset_page(t, "s").unwrap_err().contains("another artifact"));
    }

    #[test]
    fn a_listing_entry_without_a_hash_marks_the_asset_bad() {
        let t = r#"{"assets":[{"id":"a1","size":3}],"nextCursor":""}"#;
        let p = asset_page(t, "s").unwrap();
        assert!(p.bad.contains("a1") && p.assets.is_empty());
    }

    #[test]
    fn a_part_must_be_the_one_asked_for() {
        let ok = r#"{"id":"a1","offset":0,"base64":"Zm9v","nextOffset":3}"#;
        assert_eq!(
            part_of(ok, "a1", 0).unwrap(),
            Part {
                bytes: b"foo".to_vec(),
                next: Some(3)
            }
        );
        assert!(part_of(ok, "a2", 0).is_err());
        assert!(part_of(ok, "a1", 3).is_err());
        let gap = r#"{"id":"a1","offset":0,"base64":"Zm9v","nextOffset":9}"#;
        assert!(
            part_of(gap, "a1", 0)
                .unwrap_err()
                .contains("does not follow")
        );
        let empty = r#"{"id":"a1","offset":0,"base64":"","nextOffset":0}"#;
        assert!(part_of(empty, "a1", 0).is_err());
        let bad = r#"{"id":"a1","offset":0,"base64":"Zm9","nextOffset":null}"#;
        assert!(part_of(bad, "a1", 0).is_err());
    }
}
