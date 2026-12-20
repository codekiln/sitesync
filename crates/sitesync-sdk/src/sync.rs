//! Pull through an adapter, `check --adapters`, and `resume`.
//!
//! `pull --from COPY` without a rows file asks the copy's adapter for every
//! collection the manifest keeps in git and lets readers write on that copy.
//! It gathers every page of every collection, checks them all, and only then
//! writes the rows files, all together.

use crate::agent::{self, Ctx, Loaded, Pending, Resumed, Stop};
use crate::files;
use crate::git::{Git, refuse_default_branch};
use crate::json::{self, Value};
use crate::manifest::{Access, Collection, Kind, Type};
use crate::protocol::{
    self, Answer, MAX_PAGES, MAX_PULL_BYTES, MAX_ROWS, Skipped, kind_name, obj, row_to_input,
};
use crate::publish::{self, ApplyReport, Plan, pull_collections, request};
use crate::record;
use crate::site::{self, PullReport, Site, quoted};
use crate::text::{printable, strip};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// What to pull through an adapter.
pub struct AdapterPull<'a> {
    pub copy: &'a str,
    pub collection: Option<&'a str>,
    pub allow_removal: bool,
    /// Accept a pull that adds more than [`MAX_NEW_FILES`] files or
    /// [`MAX_NEW_FILE_BYTES`] bytes of files.
    pub allow_large_files: bool,
    pub default_branch: Option<&'a str>,
}

/// The most new files one pull may add without `--allow-large-files`.
pub const MAX_NEW_FILES: usize = 200;
/// The most bytes of new files, as sent, one pull may add without
/// `--allow-large-files`.
pub const MAX_NEW_FILE_BYTES: usize = 64 << 20;

/// The result of a pull through an adapter.
#[derive(Default)]
pub struct AdapterPullReport {
    pub reports: Vec<PullReport>,
    /// Collections left unchanged, rows the adapter skipped, and why.
    pub notes: Vec<String>,
    /// File lines no row named, which were not written.
    pub ignored_files: usize,
    /// Files written to `data/files/`.
    pub files_written: usize,
    /// Files removed from `data/files/` because no row names them any more.
    pub files_removed: Vec<String>,
}

/// The rows of one collection gathered so far.
#[derive(Default, Clone)]
struct Gathered {
    rows: Vec<Value>,
    bytes: usize,
    complete: bool,
    skipped: Vec<Skipped>,
}

/// A file the adapter sent, kept by its `ref` until the pull ends.
#[derive(Clone)]
struct Held {
    sha256: String,
    bytes: Vec<u8>,
}

/// The order file that lists the files gathered so far, one
/// `{"ref","sha256"}` line each; each file's bytes are in `pulled-<sha256>`.
const PULLED_FILES: &str = "pulled-files.jsonl";

fn pulled_file(sha256: &str) -> String {
    format!("pulled-{sha256}")
}

fn skipped_file(name: &str) -> String {
    format!("skipped-{name}.jsonl")
}

fn encode_skipped(skipped: &[Skipped]) -> Vec<u8> {
    let mut s = String::new();
    for k in skipped {
        json::write(
            &obj([
                ("id", Value::Str(k.id.clone())),
                ("reason", Value::Str(k.reason.clone())),
            ]),
            &mut s,
        );
        s.push('\n');
    }
    s.into_bytes()
}

/// The value of key `k` in an object.
fn key<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Obj(o) => o.get(k),
        _ => None,
    }
}

fn decode_skipped(bytes: &[u8]) -> Result<Vec<Skipped>, String> {
    let bad = || "a saved skipped list is malformed".to_string();
    let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
    text.split('\n')
        .filter(|l| !l.is_empty())
        .map(|l| {
            let v = json::parse(l, json::LIMITS)?;
            match (key(&v, "id"), key(&v, "reason")) {
                (Some(Value::Str(id)), Some(Value::Str(reason)))
                    if protocol::valid_host_id(id.as_str()) =>
                {
                    Ok(Skipped {
                        id: id.clone(),
                        reason: reason.clone(),
                    })
                }
                _ => Err(bad()),
            }
        })
        .collect()
}

pub(crate) fn rows_file(name: &str) -> String {
    format!("rows-{name}.jsonl")
}

pub(crate) fn encode(rows: &[Value]) -> Vec<u8> {
    let mut s = String::new();
    for r in rows {
        json::write(r, &mut s);
        s.push('\n');
    }
    s.into_bytes()
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "a saved page is not UTF-8".to_string())?;
    text.split('\n')
        .filter(|l| !l.is_empty())
        .map(|l| {
            let v = json::parse(l, json::LIMITS)?;
            protocol::check_row(&v)?;
            Ok(v)
        })
        .collect()
}

struct PullState {
    names: Vec<String>,
    index: usize,
    cursor: Option<String>,
    seen: Vec<String>,
    pages: usize,
    gathered: BTreeMap<String, Gathered>,
    /// Every file sent so far in this pull, by `ref`.
    files: BTreeMap<String, Held>,
}

impl PullState {
    fn progress(&self, p: &AdapterPull) -> Value {
        obj([
            (
                "collections",
                Value::Arr(self.names.iter().map(|n| Value::Str(n.clone())).collect()),
            ),
            ("index", Value::Int(self.index as i64)),
            (
                "cursor",
                self.cursor.clone().map_or(Value::Null, Value::Str),
            ),
            (
                "seen",
                Value::Arr(self.seen.iter().map(|c| Value::Str(c.clone())).collect()),
            ),
            ("pages", Value::Int(self.pages as i64)),
            (
                "complete",
                Value::Obj(
                    self.gathered
                        .iter()
                        .map(|(k, g)| (k.clone(), Value::Bool(g.complete)))
                        .collect(),
                ),
            ),
            ("allow_removal", Value::Bool(p.allow_removal)),
            ("allow_large_files", Value::Bool(p.allow_large_files)),
            (
                "default_branch",
                p.default_branch
                    .map_or(Value::Null, |b| Value::Str(b.to_string())),
            ),
        ])
    }

    fn files(&self) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        for (k, g) in &self.gathered {
            out.push((rows_file(k), encode(&g.rows)));
            out.push((skipped_file(k), encode_skipped(&g.skipped)));
        }
        let mut index = String::new();
        let mut seen = BTreeSet::new();
        for (r, h) in &self.files {
            json::write(
                &obj([
                    ("ref", Value::Str(r.clone())),
                    ("sha256", Value::Str(h.sha256.clone())),
                ]),
                &mut index,
            );
            index.push('\n');
            if seen.insert(h.sha256.clone()) {
                out.push((pulled_file(&h.sha256), h.bytes.clone()));
            }
        }
        out.push((PULLED_FILES.to_string(), index.into_bytes()));
        out
    }

    fn from_order(l: &Loaded) -> Result<PullState, String> {
        let bad = || "the order's progress is malformed".to_string();
        let Value::Obj(o) = &l.order.progress else {
            return Err(bad());
        };
        let strs = |k: &str| match o.get(k) {
            Some(Value::Arr(a)) => a
                .iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    _ => Err(bad()),
                })
                .collect::<Result<Vec<_>, _>>(),
            _ => Err(bad()),
        };
        let int = |k: &str| match o.get(k) {
            Some(Value::Int(n)) if *n >= 0 => Ok(*n as usize),
            _ => Err(bad()),
        };
        let mut gathered = BTreeMap::new();
        if let Some(Value::Obj(c)) = o.get("complete") {
            for (k, v) in c {
                let bytes = l.file(&rows_file(k))?;
                gathered.insert(
                    k.clone(),
                    Gathered {
                        bytes: bytes.len(),
                        rows: decode(&bytes)?,
                        complete: *v == Value::Bool(true),
                        skipped: decode_skipped(&l.file(&skipped_file(k))?)?,
                    },
                );
            }
        }
        let mut held = BTreeMap::new();
        let index = l.file(PULLED_FILES)?;
        let index = std::str::from_utf8(&index).map_err(|_| bad())?;
        for line in index.split('\n').filter(|x| !x.is_empty()) {
            let v = json::parse(line, json::LIMITS)?;
            let (Some(Value::Str(r)), Some(Value::Str(sha))) = (key(&v, "ref"), key(&v, "sha256"))
            else {
                return Err(bad());
            };
            if !protocol::valid_host_id(r) || !files::is_sha256_hex(sha) {
                return Err(bad());
            }
            let bytes = l.file(&pulled_file(sha))?;
            if files::sha256_hex(&bytes) != *sha {
                return Err(bad());
            }
            held.insert(
                r.clone(),
                Held {
                    sha256: sha.clone(),
                    bytes,
                },
            );
        }
        Ok(PullState {
            names: strs("collections")?,
            index: int("index")?,
            cursor: match o.get("cursor") {
                Some(Value::Str(c)) => Some(c.clone()),
                _ => None,
            },
            seen: strs("seen")?,
            pages: int("pages")?,
            gathered,
            files: held,
        })
    }
}

/// The options a pull order was started with: `--allow-removal`,
/// `--allow-large-files` and the default branch.
pub fn pull_options(progress: &Value) -> (bool, bool, Option<String>) {
    let Value::Obj(o) = progress else {
        return (false, false, None);
    };
    (
        o.get("allow_removal") == Some(&Value::Bool(true)),
        o.get("allow_large_files") == Some(&Value::Bool(true)),
        match o.get("default_branch") {
            Some(Value::Str(b)) => Some(b.clone()),
            _ => None,
        },
    )
}

/// The keys a pull request adds for a collection with `image` fields:
/// `images`, each field's name and `max_bytes`, and, for an `append`
/// collection, `have`, the host ids of this copy's rows git already holds,
/// sorted. A collection with no `image` field adds neither.
fn image_inputs(
    site: &Site,
    name: &str,
    col: &Collection,
    copy: &str,
) -> Result<Vec<(&'static str, Value)>, Stop> {
    let images: BTreeMap<String, Value> = col
        .fields
        .iter()
        .filter_map(|(f, field)| match field.ty {
            Type::Image { max_bytes } => {
                Some((f.clone(), Value::Int(i64::try_from(max_bytes).ok()?)))
            }
            _ => None,
        })
        .collect();
    if images.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = vec![("images", Value::Obj(images))];
    if col.kind == Kind::Append {
        let have = copy_host_ids(site, name, copy)?;
        out.push((
            "have",
            Value::Arr(have.into_iter().map(Value::Str).collect()),
        ));
    }
    Ok(out)
}

/// Pull every eligible collection from one copy through its adapter.
pub fn pull(
    ctx: &mut Ctx,
    git: &Git,
    p: &AdapterPull,
    resumed: Option<(&Loaded, Pending)>,
) -> Result<AdapterPullReport, Stop> {
    let site = ctx.site;
    refuse_default_branch(git, p.default_branch, "pull")?;
    site::check_host(&site.manifest, p.copy)?;
    publish::refuse_without_files(ctx, p.copy)?;
    let (mut st, mut pend) = match resumed {
        Some((l, pending)) => (
            PullState::from_order(l)?,
            Some((pending.request, pending.rounds)),
        ),
        None => {
            let eligible = pull_collections(site, p.copy);
            let names = match p.collection {
                None => eligible,
                Some(c) => {
                    let col = site.manifest.collections.get(c).ok_or_else(|| {
                        format!("{}: not a collection in the manifest", quoted(c))
                    })?;
                    if !eligible.iter().any(|e| e == c) {
                        let why = match col.on.get(p.copy) {
                            Some(Access::Link { to, .. }) => format!("links to {to}"),
                            Some(Access::None { .. }) => "gives readers no access".into(),
                            _ => "stays on its host".into(),
                        };
                        return Err(Stop::Failed(format!(
                            "{c}: on {} it {why}, so that copy holds none of its rows",
                            p.copy
                        )));
                    }
                    vec![c.to_string()]
                }
            };
            (
                PullState {
                    names,
                    index: 0,
                    cursor: None,
                    seen: Vec::new(),
                    pages: 0,
                    gathered: BTreeMap::new(),
                    files: BTreeMap::new(),
                },
                None,
            )
        }
    };
    let rec = record::read(site, p.copy)?;
    while st.index < st.names.len() {
        let name = st.names[st.index].clone();
        let col = site
            .manifest
            .collections
            .get(&name)
            .ok_or_else(|| format!("{}: not a collection in the manifest", quoted(&name)))?;
        st.gathered.entry(name.clone()).or_default();
        let images = image_inputs(site, &name, col, p.copy)?;
        loop {
            let (req, rounds) = pend.take().unwrap_or_else(|| {
                let mut r = request("pull", site, p.copy, rec.as_ref());
                if let Value::Obj(o) = &mut r {
                    o.insert("collection".into(), Value::Str(name.clone()));
                    o.insert("kind".into(), Value::Str(kind_name(col.kind).into()));
                    o.insert(
                        "cursor".into(),
                        st.cursor.clone().map_or(Value::Null, Value::Str),
                    );
                    for (k, v) in &images {
                        o.insert(k.to_string(), v.clone());
                    }
                }
                (r, Vec::new())
            });
            let progress = st.progress(p);
            let files = st.files();
            let answer =
                ctx.ask_or_stop("pull", p.copy, &req, &rounds, false, || progress, &files)?;
            let Answer::Page(page) = answer else {
                unreachable!("a pull request gets a page")
            };
            st.pages += 1;
            if st.pages > MAX_PAGES {
                return Err(Stop::Failed(format!("{name}: more than {MAX_PAGES} pages")));
            }
            for f in page.files {
                match st.files.get(&f.reference) {
                    Some(h) if h.sha256 != f.sha256 => {
                        return Err(Stop::Failed(format!(
                            "{name}: the adapter sent ref {} twice with different bytes; nothing was written",
                            f.reference
                        )));
                    }
                    Some(_) => {}
                    None => {
                        let total: usize =
                            st.files.values().map(|h| h.bytes.len()).sum::<usize>() + f.bytes.len();
                        if total > MAX_PULL_BYTES {
                            return Err(Stop::Failed(format!(
                                "{name}: the adapter sent more than {MAX_PULL_BYTES} bytes of files; nothing was written"
                            )));
                        }
                        st.files.insert(
                            f.reference,
                            Held {
                                sha256: f.sha256,
                                bytes: f.bytes,
                            },
                        );
                    }
                }
            }
            let g = st.gathered.get_mut(&name).expect("inserted above");
            g.bytes += page.bytes;
            g.rows.extend(page.rows);
            g.skipped.extend(page.skipped);
            if g.rows.len() > MAX_ROWS || g.bytes > MAX_PULL_BYTES {
                return Err(Stop::Failed(format!(
                    "{name}: the host returned more than {MAX_ROWS} rows or {MAX_PULL_BYTES} bytes; nothing was written"
                )));
            }
            match page.cursor {
                Some(c) => {
                    if st.seen.contains(&c) {
                        return Err(Stop::Failed(format!(
                            "{name}: the adapter returned the same cursor twice; nothing was written"
                        )));
                    }
                    st.seen.push(c.clone());
                    st.cursor = Some(c);
                }
                None => {
                    g.complete = page.complete;
                    break;
                }
            }
        }
        st.index += 1;
        st.cursor = None;
        st.seen.clear();
        st.pages = 0;
    }
    let mut report = AdapterPullReport {
        ignored_files: check_files(site, &st, p.allow_large_files)?,
        ..AdapterPullReport::default()
    };
    let resolved = resolve_files(&st);
    let files_dir = site.dir.join("data").join("files");
    let mut candidates: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut prepared = Vec::new();
    for name in &st.names {
        let col = &site.manifest.collections[name];
        let g = &st.gathered[name];
        if col.kind == Kind::State && !g.complete {
            report.notes.push(format!(
                "{name}: unchanged; the adapter did not say its read of this state collection was complete"
            ));
            continue;
        }
        for k in &g.skipped {
            report.notes.push(format!(
                "{name}: the adapter skipped row {}: {}",
                k.id,
                printable(&k.reason)
            ));
        }
        let have = if col.kind == Kind::Append && col.has_image() {
            copy_host_ids(site, name, p.copy)?
        } else {
            BTreeSet::new()
        };
        let mut keep: BTreeSet<String> = g.skipped.iter().map(|k| k.id.clone()).collect();
        let mut skipped = Vec::new();
        let mut input = Vec::new();
        for r in &g.rows {
            let mut v = row_to_input(r, col);
            let Some(hid) = host_id(&v) else {
                input.push(v); // the merge skips a row without an id
                continue;
            };
            if have.contains(&hid) {
                input.push(v); // the merge keeps git's append row
                continue;
            }
            match resolve_images(&mut v, col, &resolved, &files_dir, &mut candidates) {
                Ok(()) => input.push(v),
                Err(why) => {
                    skipped.push((format!("{}:{hid}", p.copy), why));
                    keep.insert(hid);
                }
            }
        }
        let mut one = site::prepare(
            site,
            name,
            p.copy,
            &input,
            g.complete,
            p.allow_removal,
            &keep,
        )?;
        one.report.rows_in = g.rows.len();
        skipped.append(&mut one.report.skipped);
        one.report.skipped = skipped;
        prepared.push(one);
    }
    let named = site_image_names(site, &prepared)?;
    if prepared.iter().any(site::Prepared::writes) {
        let write: Vec<(String, Vec<u8>)> = candidates
            .into_iter()
            .filter(|(n, _)| named.as_ref().is_some_and(|s| s.contains(n)))
            .collect();
        report.files_written = files::write_files(&site.dir, &write)?;
    }
    report.reports = site::write_prepared(site, prepared)?;
    if let Some(named) = &named {
        report.files_removed = remove_unnamed_files(&files_dir, named)?;
    }
    Ok(report)
}

/// The host ids of `copy`'s rows of `collection` that git holds, which a
/// pull request sends as `have`.
fn copy_host_ids(site: &Site, collection: &str, copy: &str) -> Result<BTreeSet<String>, String> {
    let (rows, _) = site.load_rows(collection)?;
    Ok(rows
        .iter()
        .filter(|r| r.get("host") == Some(&Value::Str(copy.to_string())))
        .filter_map(|r| match r.get("host_id") {
            Some(Value::Str(h)) => Some(h.clone()),
            _ => None,
        })
        .collect())
}

/// A row's host id as the merge reads it, or `None` when it has none.
fn host_id(row: &Value) -> Option<String> {
    let id = match key(row, "id") {
        Some(Value::Str(t)) => strip(t).to_string(),
        Some(Value::Int(n)) if *n != 0 => n.to_string(),
        _ => return None,
    };
    (!id.is_empty()).then_some(id)
}

/// A file the adapter sent, rebuilt: its name in `data/files/`, the
/// rebuilt bytes, and the length of the bytes as sent.
struct Resolved {
    name: String,
    bytes: Vec<u8>,
    sent: usize,
}

/// Rebuild every file the adapter sent, by `ref`, or say why it was refused.
fn resolve_files(st: &PullState) -> BTreeMap<String, Result<Resolved, String>> {
    st.files
        .iter()
        .map(|(r, h)| {
            let out = files::rebuild_image(&h.bytes).map(|(kind, rebuilt)| Resolved {
                name: format!("{}.{}", files::sha256_hex(&rebuilt), kind.extension()),
                bytes: rebuilt,
                sent: h.bytes.len(),
            });
            (r.clone(), out)
        })
        .collect()
}

/// Turn each `image` value of an input row into the name of a file: a
/// `ref` the pull carried a file for, within the field's `max_bytes`, or
/// the name of a file git already holds. A file a value resolves to is
/// added to `candidates`; any other value refuses the row with the reason.
fn resolve_images(
    row: &mut Value,
    col: &Collection,
    resolved: &BTreeMap<String, Result<Resolved, String>>,
    files_dir: &Path,
    candidates: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let Value::Obj(o) = row else {
        return Ok(());
    };
    for (f, field) in &col.fields {
        let Type::Image { max_bytes } = field.ty else {
            continue;
        };
        let t = match o.get(f) {
            None | Some(Value::Null) => continue,
            Some(Value::Str(t)) if t.is_empty() => continue,
            Some(Value::Str(t)) => t.clone(),
            Some(_) => return Err(format!("{f} is not a file reference")),
        };
        match resolved.get(&t) {
            Some(Ok(r)) if r.sent > max_bytes => {
                return Err(format!(
                    "{f}: the file for {} is {} bytes, more than its max_bytes {max_bytes}",
                    printable(&t),
                    r.sent
                ));
            }
            Some(Ok(r)) => {
                candidates
                    .entry(r.name.clone())
                    .or_insert_with(|| r.bytes.clone());
                o.insert(f.clone(), Value::Str(r.name.clone()));
            }
            Some(Err(e)) => {
                return Err(format!(
                    "{f}: the file for {} was refused: {e}",
                    printable(&t)
                ));
            }
            None if files::is_file_name(&t)
                && std::fs::symlink_metadata(files_dir.join(&t)).is_ok_and(|m| m.is_file()) => {}
            None => {
                return Err(format!(
                    "{f}: the pull carried no file for {}, and it names no file in data/files",
                    printable(&t)
                ));
            }
        }
    }
    Ok(())
}

/// Every file name the site's rows will hold in an `image` field once the
/// prepared collections are written, or `None` when the manifest has no
/// `image` field.
fn site_image_names(
    site: &Site,
    prepared: &[site::Prepared],
) -> Result<Option<BTreeSet<String>>, String> {
    let mut named = BTreeSet::new();
    let mut any = false;
    for (name, col) in &site.manifest.collections {
        if !col.has_image() {
            continue;
        }
        any = true;
        let loaded;
        let rows = match prepared.iter().find(|p| p.report.collection == *name) {
            Some(p) => &p.rows,
            None => {
                loaded = site.load_rows(name)?.0;
                &loaded
            }
        };
        for row in rows {
            for (f, field) in &col.fields {
                if let (Type::Image { .. }, Some(Value::Str(t))) = (&field.ty, row.get(f)) {
                    named.insert(t.clone());
                }
            }
        }
    }
    Ok(any.then_some(named))
}

/// Remove each regular file in `data/files/` named `<sha256>.<ext>` that
/// no row names, and return their names. A symbolic link at `data/files`
/// is left alone; `check` reports it.
fn remove_unnamed_files(dir: &Path, named: &BTreeSet<String>) -> Result<Vec<String>, String> {
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return Ok(Vec::new());
    }
    let mut removed = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        let Some(n) = e.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !files::is_file_name(&n) || named.contains(&n) {
            continue;
        }
        if e.file_type().is_ok_and(|t| t.is_file()) {
            std::fs::remove_file(e.path()).map_err(|x| format!("{}: {x}", e.path().display()))?;
            removed.push(n);
        }
    }
    removed.sort();
    Ok(removed)
}

/// The refs the gathered rows name in an `image` field.
fn named_refs(site: &Site, st: &PullState) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    for (name, g) in &st.gathered {
        let Some(col) = site.manifest.collections.get(name) else {
            continue;
        };
        for row in &g.rows {
            let Some(Value::Obj(fields)) = key(row, "fields") else {
                continue;
            };
            for (f, field) in &col.fields {
                if let (Type::Image { .. }, Some(Value::Str(r))) = (&field.ty, fields.get(f)) {
                    named.insert(r.clone());
                }
            }
        }
    }
    named
}

/// Bound the files a pull adds, and count the file lines no row names.
/// A named file is new unless its rebuilt form is already in `data/files/`;
/// one that cannot be rebuilt counts as new.
fn check_files(site: &Site, st: &PullState, allow_large: bool) -> Result<usize, Stop> {
    let named = named_refs(site, st);
    let ignored = st.files.keys().filter(|r| !named.contains(*r)).count();
    let dir = site.dir.join("data").join("files");
    let mut new = BTreeSet::new();
    let mut new_bytes = 0usize;
    for (r, h) in &st.files {
        if !named.contains(r) || new.contains(&h.sha256) {
            continue;
        }
        let held = files::rebuild_image(&h.bytes).is_ok_and(|(kind, rebuilt)| {
            let file = format!("{}.{}", files::sha256_hex(&rebuilt), kind.extension());
            std::fs::symlink_metadata(dir.join(file)).is_ok_and(|m| m.is_file())
        });
        if !held {
            new.insert(h.sha256.clone());
            new_bytes += h.bytes.len();
        }
    }
    if !allow_large && (new.len() > MAX_NEW_FILES || new_bytes > MAX_NEW_FILE_BYTES) {
        return Err(Stop::Failed(format!(
            "the adapter sent {} new files, {new_bytes} bytes; a pull adds at most {MAX_NEW_FILES} files and {MAX_NEW_FILE_BYTES} bytes without --allow-large-files; nothing was written",
            new.len()
        )));
    }
    Ok(ignored)
}

/// `check --adapters`: ask each copy's adapter to describe itself and
/// compare what it supports with the access the manifest declares, and the
/// abilities it serves with every feature the manifest gives it as `use`,
/// and whether it sends files for every image collection the copy writes.
pub fn check_adapters(ctx: &mut Ctx) -> Vec<String> {
    let m = &ctx.site.manifest;
    let mut problems = Vec::new();
    for copy in &m.copies {
        let d = match ctx.describe(copy) {
            Ok(d) => d,
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        for (name, col) in &m.collections {
            let need = match col.on.get(copy) {
                Some(Access::Write) => "write",
                Some(Access::Form { .. }) => "form",
                _ => continue,
            };
            if !d.access.iter().any(|a| a == need) {
                problems.push(format!(
                    "{name}: the manifest gives {copy} {need} access, but its adapter supports {}",
                    if d.access.is_empty() {
                        "none".to_string()
                    } else {
                        d.access.join(", ")
                    }
                ));
            }
        }
    }
    for copy in &m.copies {
        if let Ok(d) = ctx.describe(copy) {
            problems.extend(publish::feature_problems(ctx.site, copy, &d));
            problems.extend(publish::image_problems(ctx.site, copy, &d));
            // A copy not built yet has nothing to check.
            if publish::dist_dir(ctx.site).join(copy).exists() {
                match publish::fit_problems(ctx.site, copy, &d) {
                    Ok(list) => problems.extend(list.into_iter().map(|p| format!("{copy}: {p}"))),
                    Err(e) => problems.push(e),
                }
            }
        }
    }
    problems
}

/// What a resumed command finished with.
pub enum ResumeDone {
    /// The plan, and the file it was written to.
    Plan(Plan, PathBuf),
    /// A restore plan from `plan --restore`, and the file it was written to.
    RestorePlan(Plan, PathBuf),
    Apply(ApplyReport),
    Pull(AdapterPullReport),
}

/// Continue the command a work order stopped, when `ctx.by` is the program
/// the order names. A resumed apply uses the default branch the order
/// recorded, or else `default_branch`; a resumed pull keeps the options it
/// started with.
pub fn resume(
    ctx: &mut Ctx,
    git: &Git,
    dir: &Path,
    default_branch: Option<&str>,
) -> Result<ResumeDone, Stop> {
    let site: &Site = ctx.site;
    let (loaded, state) = agent::resume(site, ctx.adapters, &ctx.orders, dir, &ctx.by)?;
    if ctx.by.run.is_some() && loaded.order.by.run != ctx.by.run {
        return Err(Stop::Failed(format!(
            "{}: the order belongs to another run",
            loaded.dir.display()
        )));
    }
    let branch = match (&loaded.order.default_branch, default_branch) {
        (Some(a), Some(b)) if a != b => {
            return Err(Stop::Failed(format!(
                "the order was written with --default-branch {}, not {}",
                quoted(a),
                quoted(b)
            )));
        }
        (Some(a), _) => Some(a.clone()),
        (None, b) => b.map(str::to_string),
    };
    ctx.default_branch = branch.clone();
    let default_branch = branch.as_deref();
    let command = loaded.order.command.clone();
    let out = match (command.as_str(), state) {
        ("plan", Resumed::Ready(p)) => publish::plan(ctx, git, Path::new(""), &[], Some(p))
            .map(|(p, out)| ResumeDone::Plan(p, out)),
        (crate::restore_plan::COMMAND, Resumed::Ready(p)) => {
            let copy = p.copy.clone();
            crate::restore_plan::plan(ctx, git, Path::new(""), &copy, Some((&loaded, p)))
                .map(|r| ResumeDone::RestorePlan(r.plan, r.out))
        }
        ("apply", state) => {
            let (progress, pending) = match state {
                Resumed::Ready(p) => (p.progress.clone(), Some(p)),
                Resumed::WriteMissing { progress, .. } => (progress, None),
            };
            let (plan, digest, r) = publish::apply_resume(&loaded, &progress, pending)?;
            publish::apply(ctx, git, &plan, default_branch, Some((digest, r)))
                .map(ResumeDone::Apply)
        }
        ("pull", Resumed::Ready(p)) => {
            let (allow_removal, allow_large_files, branch) = pull_options(&p.progress);
            let copy = p.copy.clone();
            pull(
                ctx,
                git,
                &AdapterPull {
                    copy: &copy,
                    collection: None,
                    allow_removal,
                    allow_large_files,
                    default_branch: branch.as_deref(),
                },
                Some((&loaded, p)),
            )
            .map(ResumeDone::Pull)
        }
        (c, _) => Err(Stop::Failed(format!(
            "{}: a {} order cannot continue",
            loaded.dir.display(),
            quoted(c)
        ))),
    };
    match out {
        Ok(_) | Err(Stop::Agent { .. }) => {
            loaded.finish(site)?;
            out
        }
        // The order stays, and the error names its folder, so a person can
        // find it again, or delete it when an adapter says it holds a secret.
        Err(Stop::Failed(e)) => Err(Stop::Failed(format!(
            "{e}\nthe work order stays in {}",
            loaded.dir.display()
        ))),
    }
}

/// The site a work order belongs to, opened with the state folder the
/// order recorded, which is checked again.
pub fn order_site(orders: &Path, dir: &Path) -> Result<Site, String> {
    let (site_dir, state) = agent::order_site(orders, dir)?;
    Site::open(&site_dir)?.with_state(state.as_deref())
}
