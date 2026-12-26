//! Pull through an adapter, `check --adapters`, and `resume`.
//!
//! `pull --from COPY` without a rows file asks the copy's adapter for every
//! collection the manifest keeps in git and lets readers write on that copy.
//! It gathers every page of every collection, checks them all, and only then
//! writes the rows files, all together.

use crate::agent::{self, Ctx, Loaded, Pending, Resumed, Stop};
use crate::data_root;
use crate::files;
use crate::git::Git;
use crate::json::{self, Value};
use crate::manifest::{Access, Collection, FILE_ADAPTER_MAX_BYTES, Kind, Type};
use crate::media;
use crate::merge::upload_name;
use crate::protocol::{
    self, Answer, MAX_PAGES, MAX_PULL_BYTES, MAX_ROWS, Skipped, kind_name, obj, row_to_input,
};
use crate::publish::{self, ApplyReport, Plan, pull_collections, request};
use crate::record;
use crate::site::{self, PullOutcome, PullReport, Site, quoted};
use crate::store::{self, Store};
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
    /// Pull into a rows file of a site with `data` that has uncommitted
    /// changes.
    pub allow_dirty: bool,
    /// Kept in a work order so a resumed pull reports its outcome the same
    /// way: see [`AdapterPullReport::outcome`].
    pub detailed_exitcode: bool,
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
    /// For a site with a media store: files sent to the store, and files
    /// newly named by a row and read back from it.
    pub files_stored: usize,
    pub files_read_back: usize,
    /// Files removed from `data/files/` because no row names them any more.
    pub files_removed: Vec<String>,
    /// Collections whose read the adapter did not call complete, such as a
    /// table cut short by the host's row limit.
    pub incomplete: Vec<String>,
    /// Whether the pull was started with `--detailed-exitcode`.
    pub detailed_exitcode: bool,
}

impl AdapterPullReport {
    /// Rows skipped because they were written under another schema.
    pub fn schema_skipped(&self) -> usize {
        self.reports
            .iter()
            .flat_map(|r| r.schema_skipped.values())
            .sum()
    }

    /// Whether the pull changed any rows file or any file in `data/files/`.
    pub fn changed(&self) -> bool {
        self.reports.iter().any(PullReport::changed)
            || self.files_written > 0
            || !self.files_removed.is_empty()
    }

    pub fn outcome(&self) -> PullOutcome {
        if !self.incomplete.is_empty() || self.schema_skipped() > 0 {
            PullOutcome::Partial
        } else if self.changed() {
            PullOutcome::Changed
        } else {
            PullOutcome::Unchanged
        }
    }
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
            ("allow_dirty", Value::Bool(p.allow_dirty)),
            ("detailed_exitcode", Value::Bool(p.detailed_exitcode)),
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

/// The options a pull order was started with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullOptions {
    pub allow_removal: bool,
    pub allow_large_files: bool,
    pub allow_dirty: bool,
    pub default_branch: Option<String>,
    pub detailed_exitcode: bool,
}

/// The options a pull order was started with: `--allow-removal`,
/// `--allow-large-files`, `--allow-dirty`, the default branch and
/// `--detailed-exitcode`.
pub fn pull_options(progress: &Value) -> PullOptions {
    let Value::Obj(o) = progress else {
        return PullOptions::default();
    };
    PullOptions {
        allow_removal: o.get("allow_removal") == Some(&Value::Bool(true)),
        allow_large_files: o.get("allow_large_files") == Some(&Value::Bool(true)),
        allow_dirty: o.get("allow_dirty") == Some(&Value::Bool(true)),
        default_branch: match o.get("default_branch") {
            Some(Value::Str(b)) => Some(b.clone()),
            _ => None,
        },
        detailed_exitcode: o.get("detailed_exitcode") == Some(&Value::Bool(true)),
    }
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
            // A host adapter carries at most 8 MiB of a `file` field;
            // a larger file comes in through `media import`.
            Type::File { max_bytes, .. } => Some((
                f.clone(),
                Value::Int(i64::try_from(max_bytes.min(FILE_ADAPTER_MAX_BYTES)).ok()?),
            )),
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
    site.need_state("pull")?;
    site::refuse_pull_on_default(site, git, p.default_branch)?;
    crate::schema::refuse_mismatch(site, "pull")?;
    site::check_host(&site.manifest, p.copy)?;
    // A site with a media store needs its store program; without one the
    // pull stops here, before any adapter or store program starts.
    let adapters = ctx.adapters;
    let store_entry = match site.manifest.media {
        Some(_) => Some(store::entry_for(site, &ctx.site_dir, adapters)?),
        None => None,
    };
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
    // Before any adapter starts: the rows files this pull would write must
    // be committed, and their hashes are noted for the check before writing.
    let snap = data_root::start_pull(site, git, &st.names, p.allow_dirty)?;
    ctx.data = snap.clone();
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
        detailed_exitcode: p.detailed_exitcode,
        ..AdapterPullReport::default()
    };
    let resolved = resolve_files(&st);
    let files_dir = site.data_dir()?.join("files");
    let mut candidates: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // For a site with a media store: the names git's rows hold now, and
    // the names a pulled row holds already that the store returned with the
    // hash in their name. Any other name a row holds skips the row.
    let mut store = match store_entry {
        Some(e) => Some(Store::new(site, e, ctx.timeout)?),
        None => None,
    };
    let mut known = Known::default();
    if let Some(store) = store.as_mut() {
        known.git = media::named(site)?;
        let bare = bare_names(site, &st, &resolved, &known.git);
        if !bare.is_empty() {
            let held: Vec<String> = store.stat(&bare)?.into_iter().collect();
            if !held.is_empty() {
                let mdir = media::media_dir(site)?;
                let dir = store::work_folder(site, "get")?;
                let present = store.get(&dir, &held);
                let present = match present {
                    Ok(p) => p,
                    Err(e) => {
                        store::remove_work_folder(&dir);
                        return Err(Stop::Failed(e));
                    }
                };
                for n in &held {
                    if present.contains(n)
                        && files::verify_named(&dir.join(n), n).is_ok()
                        && std::fs::rename(dir.join(n), mdir.join(n)).is_ok()
                    {
                        known.stored.insert(n.clone());
                    }
                }
                store::remove_work_folder(&dir);
            }
        }
    }
    let media_site = store.is_some();
    let mut prepared = Vec::new();
    for name in &st.names {
        let col = &site.manifest.collections[name];
        let g = &st.gathered[name];
        if !g.complete {
            report.incomplete.push(name.clone());
        }
        if col.kind == Kind::State && !g.complete {
            report.notes.push(format!(
                "{name}: unchanged; the adapter did not say its read of this state collection was complete"
            ));
            continue;
        }
        if site.shows_ids() {
            for k in &g.skipped {
                report.notes.push(format!(
                    "{name}: the adapter skipped row {}: {}",
                    k.id,
                    printable(&k.reason)
                ));
            }
        } else if !g.skipped.is_empty() {
            // The reason is the adapter's text, which can quote the row.
            report.notes.push(format!(
                "{name}: the adapter skipped {} rows",
                g.skipped.len()
            ));
        }
        let have = if col.kind == Kind::Append && col.has_upload() {
            copy_host_ids(site, name, p.copy)?
        } else {
            BTreeSet::new()
        };
        let mut keep: BTreeSet<String> = g.skipped.iter().map(|k| k.id.clone()).collect();
        let mut skipped = Vec::new();
        let mut input = Vec::new();
        let (git_rows, _) = site.load_rows(name)?;
        let removed = crate::merge::tombstoned(&git_rows, col);
        let git_ids: BTreeSet<&str> = git_rows
            .iter()
            .filter(|r| r.get("host") == Some(&Value::Str(p.copy.to_string())))
            .filter_map(|r| match r.get("host_id") {
                Some(Value::Str(h)) => Some(h.as_str()),
                _ => None,
            })
            .collect();
        let mut schema_skipped: BTreeMap<u64, usize> = BTreeMap::new();
        for r in &g.rows {
            let mut v = row_to_input(r, col);
            let Some(hid) = host_id(&v) else {
                input.push(v); // the merge skips a row without an id
                continue;
            };
            // A row a page of another schema wrote is left whole: git's row
            // stays, and a row git lacks is skipped and counted. A row whose
            // id has a tombstone goes to the merge, which leaves it out.
            // This is the requirement "A row from another schema is left
            // whole" in the change's `data-schema` spec.
            let written = crate::schema::row_schema(r);
            if written != site.manifest.schema && !removed.contains(&format!("{}:{hid}", p.copy)) {
                let held = git_ids.contains(hid.as_str());
                if !(held && col.kind == Kind::Append) {
                    *schema_skipped.entry(written).or_default() += 1;
                }
                keep.insert(hid);
                continue;
            }
            if have.contains(&hid) {
                input.push(v); // the merge keeps git's append row
                continue;
            }
            let place = if media_site {
                Place::Store(&known)
            } else {
                Place::Git(&files_dir)
            };
            match resolve_images(
                &mut v,
                col,
                &resolved,
                &st.files,
                place,
                &mut candidates,
                site.shows_ids(),
            ) {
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
        one.report.schema_skipped = schema_skipped;
        prepared.push(one);
    }
    let named = site_image_names(site, &prepared)?;
    if let Some(store) = store.as_mut() {
        // A row is written only after its file is read back: every file
        // the merged rows newly name is stored, if the store lacks it, and
        // read back with the hash in its name before any rows file changes.
        let newly: Vec<String> = candidates
            .keys()
            .filter(|n| named.as_ref().is_some_and(|s| s.contains(*n)) && !known.git.contains(*n))
            .cloned()
            .collect();
        if !newly.is_empty() {
            let mdir = media::media_dir(site)?;
            let mut sources = BTreeMap::new();
            for n in &newly {
                media::write_into(&mdir, n, &candidates[n])?;
                sources.insert(n.clone(), mdir.join(n));
            }
            report.files_stored = media::ensure_stored(site, store, &newly, &sources)
                .map_err(|e| format!("{e}; no rows file was written"))?;
            report.files_read_back = newly.len();
        }
        // Held until the rows files are written, when it is dropped.
        let _lock = data_root::before_write(site, git, snap.as_ref())?;
        report.reports = site::write_prepared(site, prepared)?;
        return Ok(report);
    }
    // Held until the rows files are written, when it is dropped.
    let _lock = data_root::before_write(site, git, snap.as_ref())?;
    if prepared.iter().any(site::Prepared::writes) {
        let write: Vec<(String, Vec<u8>)> = candidates
            .into_iter()
            .filter(|(n, _)| named.as_ref().is_some_and(|s| s.contains(n)))
            .collect();
        report.files_written = files::write_files(&site.rows_root(), &write)?;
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
    sent: &BTreeMap<String, Held>,
    place: Place,
    candidates: &mut BTreeMap<String, Vec<u8>>,
    show: bool,
) -> Result<(), String> {
    let Value::Obj(o) = row else {
        return Ok(());
    };
    for (f, field) in &col.fields {
        let max_bytes = match &field.ty {
            Type::Image { max_bytes } => *max_bytes,
            Type::File { types, max_bytes } => {
                let t = match o.get(f) {
                    None | Some(Value::Null) => continue,
                    Some(Value::Str(t)) if t.is_empty() => continue,
                    Some(Value::Str(t)) => t.clone(),
                    Some(_) => return Err(format!("{f} is not a file reference")),
                };
                // A site with `data` names no value in a reason.
                let shown = if show {
                    printable(&t)
                } else {
                    "the row".into()
                };
                let name = match sent.get(&t) {
                    Some(h) => {
                        let cap = (*max_bytes).min(FILE_ADAPTER_MAX_BYTES);
                        if h.bytes.len() > cap {
                            return Err(format!(
                                "{f}: the file for {} is {} bytes, more than the {cap} a pull carries for this field; import a larger file with sitesync media import",
                                shown,
                                h.bytes.len()
                            ));
                        }
                        let kind = files::check_file_kind(
                            &h.bytes[..h.bytes.len().min(files::HEAD)],
                            types,
                        )
                        .map_err(|e| format!("{f}: the file for {} was refused: {e}", shown))?;
                        let name = format!("{}.{}", files::sha256_hex(&h.bytes), kind.name());
                        candidates
                            .entry(name.clone())
                            .or_insert_with(|| h.bytes.clone());
                        name
                    }
                    None => {
                        place.allows(&t, &field.ty).map_err(|e| {
                            if show {
                                format!("{f}: {e}")
                            } else {
                                format!("{f}: the pull carried no file for the row, and the file it names is not where the site keeps uploads")
                            }
                        })?;
                        t
                    }
                };
                o.insert(f.clone(), Value::Str(name));
                continue;
            }
            _ => continue,
        };
        let t = match o.get(f) {
            None | Some(Value::Null) => continue,
            Some(Value::Str(t)) if t.is_empty() => continue,
            Some(Value::Str(t)) => t.clone(),
            Some(_) => return Err(format!("{f} is not a file reference")),
        };
        // A site with `data` names no value in a reason: the reason is
        // printed, and the value is a row's.
        let shown = if show {
            printable(&t)
        } else {
            "the row".into()
        };
        match resolved.get(&t) {
            Some(Ok(r)) if r.sent > max_bytes => {
                return Err(format!(
                    "{f}: the file for {} is {} bytes, more than its max_bytes {max_bytes}",
                    shown, r.sent
                ));
            }
            Some(Ok(r)) => {
                candidates
                    .entry(r.name.clone())
                    .or_insert_with(|| r.bytes.clone());
                o.insert(f.clone(), Value::Str(r.name.clone()));
            }
            Some(Err(e)) => {
                return Err(format!("{f}: the file for {} was refused: {e}", shown));
            }
            None => place.allows(&t, &field.ty).map_err(|e| {
                if show {
                    format!("{f}: {e}")
                } else {
                    format!("{f}: the pull carried no file for the row, and the file it names is not where the site keeps uploads")
                }
            })?,
        }
    }
    Ok(())
}

/// Where a pulled value that already names a file must find it.
#[derive(Clone, Copy)]
enum Place<'a> {
    /// `data/files/`, for a site without a media store.
    Git(&'a Path),
    /// A site's media store.
    Store(&'a Known),
}

/// The names a pull for a site with a media store accepts as they are.
#[derive(Default)]
struct Known {
    /// Names a row in git already holds.
    git: BTreeSet<String>,
    /// Names the store returned in this pull with the hash in their name.
    stored: BTreeSet<String>,
}

impl Place<'_> {
    /// Accept a value that names a file without carrying it.
    fn allows(&self, t: &str, ty: &Type) -> Result<(), String> {
        // The merge trims a value before it is stored; compare that form.
        let t = strip(t);
        match self {
            Place::Git(dir) => {
                if files::is_file_name(t)
                    && std::fs::symlink_metadata(dir.join(t)).is_ok_and(|m| m.is_file())
                {
                    Ok(())
                } else {
                    Err(format!(
                        "the pull carried no file for {}, and it names no file in data/files",
                        printable(t)
                    ))
                }
            }
            Place::Store(k) => {
                if upload_name(t, &ty.extensions()) && (k.git.contains(t) || k.stored.contains(t)) {
                    Ok(())
                } else {
                    Err(format!(
                        "the pull carried no file for {}, no row in git names it, and the store did not return it",
                        printable(t)
                    ))
                }
            }
        }
    }
}

/// The values gathered rows hold in an upload field that name a file in
/// the form the field allows, that the pull carried no file for, and that no
/// row in git holds: each needs the store to return it.
fn bare_names(
    site: &Site,
    st: &PullState,
    resolved: &BTreeMap<String, Result<Resolved, String>>,
    git: &BTreeSet<String>,
) -> Vec<String> {
    let mut out = BTreeSet::new();
    for (name, g) in &st.gathered {
        let Some(col) = site.manifest.collections.get(name) else {
            continue;
        };
        for row in &g.rows {
            let Some(Value::Obj(fields)) = key(row, "fields") else {
                continue;
            };
            for (f, field) in &col.fields {
                if let Some(Value::Str(t)) = fields.get(f) {
                    let t = strip(t);
                    if upload_name(t, &field.ty.extensions())
                        && !resolved.contains_key(t)
                        && !git.contains(t)
                    {
                        out.insert(t.to_string());
                    }
                }
            }
        }
    }
    out.into_iter().collect()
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
        if !col.has_upload() {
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
                if let (true, Some(Value::Str(t))) = (field.ty.is_upload(), row.get(f)) {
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
                if let (true, Some(Value::Str(r))) = (field.ty.is_upload(), fields.get(f)) {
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
    let dir = match site.manifest.media {
        Some(_) => media::media_dir(site)?,
        None => site.data_dir()?.join("files"),
    };
    let mut new = BTreeSet::new();
    let mut new_bytes = 0usize;
    for (r, h) in &st.files {
        if !named.contains(r) || new.contains(&h.sha256) {
            continue;
        }
        let as_image = files::rebuild_image(&h.bytes).is_ok_and(|(kind, rebuilt)| {
            let file = format!("{}.{}", files::sha256_hex(&rebuilt), kind.extension());
            std::fs::symlink_metadata(dir.join(file)).is_ok_and(|m| m.is_file())
        });
        let as_file = files::file_kind(&h.bytes[..h.bytes.len().min(files::HEAD)]).is_ok_and(|k| {
            let file = format!("{}.{}", h.sha256, k.name());
            std::fs::symlink_metadata(dir.join(file)).is_ok_and(|m| m.is_file())
        });
        let held = as_image || as_file;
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
            problems.extend(publish::schema_problems(ctx.site, copy, &d));
            // A copy not built yet has nothing to check.
            if publish::dist_dir(ctx.site).join(copy).exists() {
                match publish::fit_problems(ctx.site, copy, &d) {
                    Ok(list) => problems.extend(list.into_iter().map(|p| format!("{copy}: {p}"))),
                    Err(e) => problems.push(e),
                }
            }
        }
    }
    if m.media.is_some() {
        match store::entry_for(ctx.site, &ctx.site_dir, ctx.adapters) {
            Err(e) => problems.push(e),
            Ok(entry) => {
                if let Err(e) =
                    Store::new(ctx.site, entry, ctx.timeout).and_then(|mut s| s.describe())
                {
                    problems.push(e);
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
    refuse_moved_checkouts(site, git, &loaded)?;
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
            let o = pull_options(&p.progress);
            let copy = p.copy.clone();
            pull(
                ctx,
                git,
                &AdapterPull {
                    copy: &copy,
                    collection: None,
                    allow_removal: o.allow_removal,
                    allow_large_files: o.allow_large_files,
                    default_branch: o.default_branch.as_deref(),
                    allow_dirty: o.allow_dirty,
                    detailed_exitcode: o.detailed_exitcode,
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

/// Refuse to continue an order of a site with `data` when either checkout
/// moved after the order was written: the data root, the data checkout's
/// branch, commit, uncommitted changes or rows files, or the site's commit.
pub fn refuse_moved_checkouts(site: &Site, git: &Git, l: &Loaded) -> Result<(), String> {
    let now = data_root::snapshot(site, git)?;
    match (&l.order.data, &now) {
        (None, None) => Ok(()),
        (Some(was), Some(now)) => match was.moved(now) {
            None => Ok(()),
            Some(what) => Err(format!(
                "{}: {what} changed after the work order was written; run the command again",
                l.dir.display()
            )),
        },
        _ => Err(format!(
            "{}: the order and the site disagree on whether the rows live in a data repository; run the command again",
            l.dir.display()
        )),
    }
}

/// The site a work order belongs to, opened with the state folder and,
/// for a site with `data`, the data root the order recorded, each checked
/// again, so `resume` needs neither flag.
pub fn order_site(orders: &Path, dir: &Path) -> Result<Site, String> {
    let l = agent::read_order(orders, dir)?;
    let o = l.order;
    let (data, branch) = match &o.data {
        Some(d) => (Some(d.root.as_path()), d.default_branch.as_deref()),
        None => (None, None),
    };
    Site::open(&o.site_dir)?
        .with_state(o.state.as_deref())?
        .with_data(data, branch)
}
