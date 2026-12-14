//! A site on disk: `<dir>/sitesync.json` and `<dir>/data/<collection>.jsonl`.
//!
//! `check` and `pull` read only the manifest, the rows files and the input
//! file they are given, and `pull` writes only `data/<collection>.jsonl`,
//! through a temporary file and a rename. Every path is built from names
//! the manifest parser has already checked, and a symbolic link where a
//! folder or a rows file belongs is refused.

use crate::json::{self, Value};
use crate::manifest::{self, Access, Collection, GIT_ORIGIN, Kind, Manifest, Reach, valid_name};
use crate::merge::{self, Pull, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The file name of a site's manifest.
pub const MANIFEST: &str = "sitesync.json";

/// A JSON string literal for `s`, with control characters escaped, so a
/// message that quotes input cannot write raw escape sequences to a terminal.
pub fn quoted(s: &str) -> String {
    let mut o = String::new();
    json::write_str(s, &mut o);
    o
}

fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{}: is a symbolic link; refusing", path.display()));
    }
    if !meta.is_file() {
        return Err(format!("{}: not a file", path.display()));
    }
    if meta.len() > json::LIMITS.max_bytes as u64 {
        return Err(format!(
            "{}: larger than {} bytes",
            path.display(),
            json::LIMITS.max_bytes
        ));
    }
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn real_dir(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{}: is a symbolic link; refusing", path.display()));
    }
    if !meta.is_dir() {
        return Err(format!("{}: not a folder", path.display()));
    }
    Ok(())
}

/// A site folder with its parsed manifest.
pub struct Site {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl Site {
    /// Read and check the manifest in `dir`. The manifest's errors come back
    /// one per line.
    pub fn open(dir: &Path) -> Result<Site, String> {
        real_dir(dir)?;
        let path = dir.join(MANIFEST);
        let v = json::parse_bytes(&read_limited(&path)?, json::LIMITS)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest = manifest::parse(&v).map_err(|errs| {
            errs.iter()
                .map(|e| format!("{}: {e}", path.display()))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        Ok(Site {
            dir: dir.to_path_buf(),
            manifest,
        })
    }

    /// The site's `data` folder. It may be missing; it may not be a link.
    pub fn data_dir(&self) -> Result<PathBuf, String> {
        let d = self.dir.join("data");
        if d.exists() || fs::symlink_metadata(&d).is_ok() {
            real_dir(&d)?;
        }
        Ok(d)
    }

    /// The rows file of a collection.
    pub fn rows_path(&self, collection: &str) -> Result<PathBuf, String> {
        // A checked name cannot hold a separator or "..".
        if !valid_name(collection) {
            return Err(format!("{}: not a collection name", quoted(collection)));
        }
        let p = self.data_dir()?.join(format!("{collection}.jsonl"));
        if let Ok(m) = fs::symlink_metadata(&p)
            && m.file_type().is_symlink()
        {
            return Err(format!("{}: is a symbolic link; refusing", p.display()));
        }
        Ok(p)
    }

    /// The rows git holds for a collection, and the file's text.
    pub fn load_rows(&self, collection: &str) -> Result<(Vec<Row>, String), String> {
        let p = self.rows_path(collection)?;
        if !p.exists() {
            return Ok((Vec::new(), String::new()));
        }
        let text = String::from_utf8(read_limited(&p)?)
            .map_err(|_| format!("{}: not UTF-8", p.display()))?;
        let rows = merge::read_rows(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok((rows, text))
    }
}

/// What a reader can do on one copy, in a word or two.
pub fn access_text(a: &Access) -> String {
    match a {
        Access::Write => "write".into(),
        Access::Form { template } => format!("form {template}"),
        Access::Link { to, .. } => format!("link to {to}"),
        Access::None { .. } => "none".into(),
    }
}

/// One collection's line in a check report.
pub struct CollectionSummary {
    pub name: String,
    pub kind: Kind,
    pub reach: Reach,
    pub on: Vec<(String, String)>,
    /// Rows per origin; empty for a collection kept on its host.
    pub rows: BTreeMap<String, usize>,
}

/// The result of `check`: what the site declares, and every problem found.
pub struct CheckReport {
    pub site: String,
    pub copies: Vec<String>,
    pub collections: Vec<CollectionSummary>,
    pub problems: Vec<String>,
}

fn row_str(r: &Row, k: &str) -> String {
    match r.get(k) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Check a site's rows against its manifest. The manifest itself was
/// checked when the site was opened.
pub fn check(site: &Site) -> Result<CheckReport, String> {
    let m = &site.manifest;
    let data = site.data_dir()?;
    let mut problems = Vec::new();
    let mut collections = Vec::new();
    for (name, col) in &m.collections {
        let on = col
            .on
            .iter()
            .map(|(h, a)| (h.clone(), access_text(a)))
            .collect();
        let path = site.rows_path(name)?;
        let mut rows = BTreeMap::new();
        if col.reach == Reach::HostOnly {
            if path.exists() {
                problems.push(format!(
                    "{name}: stays on its host, but {} exists",
                    path.display()
                ));
            }
        } else {
            let (list, text) = site.load_rows(name)?;
            check_rows(name, col, m, &list, &text, &path, &mut rows, &mut problems);
        }
        collections.push(CollectionSummary {
            name: name.clone(),
            kind: col.kind,
            reach: col.reach,
            on,
            rows,
        });
    }
    if let Ok(entries) = fs::read_dir(&data) {
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for n in names {
            if let Some(stem) = n.strip_suffix(".jsonl")
                && !m.collections.contains_key(stem)
            {
                problems.push(format!(
                    "{}: no collection {} in the manifest",
                    data.join(&n).display(),
                    quoted(stem)
                ));
            }
        }
    }
    Ok(CheckReport {
        site: m.site.clone(),
        copies: m.copies.clone(),
        collections,
        problems,
    })
}

#[allow(clippy::too_many_arguments)]
fn check_rows(
    name: &str,
    col: &Collection,
    m: &Manifest,
    rows: &[Row],
    text: &str,
    path: &Path,
    per_host: &mut BTreeMap<String, usize>,
    problems: &mut Vec<String>,
) {
    let mut seen = BTreeSet::new();
    for r in rows {
        let (id, host) = (row_str(r, "id"), row_str(r, "host"));
        *per_host.entry(host.clone()).or_default() += 1;
        if !seen.insert(id.clone()) {
            problems.push(format!("{name}: row {} appears twice", quoted(&id)));
        }
        if host != GIT_ORIGIN && !m.copies.contains(&host) {
            problems.push(format!(
                "{name}: row {} comes from {}, which is not a copy",
                quoted(&id),
                quoted(&host)
            ));
        }
        let mut body = r.clone();
        for k in ["id", "host", "host_id"] {
            body.remove(k);
        }
        match merge::clean(&body, col) {
            Ok(c) if c == body => {}
            Ok(_) => problems.push(format!(
                "{name}: row {} holds a key or value the manifest does not allow",
                quoted(&id)
            )),
            Err(e) => problems.push(format!("{name}: row {}: {e}", quoted(&id))),
        }
    }
    let mut sorted = rows.to_vec();
    sorted.sort_by_key(merge::sort_key);
    if merge::write_rows(&sorted) != text {
        problems.push(format!(
            "{name}: {} is not in sorted, canonical form",
            path.display()
        ));
    }
}

/// What to pull: one host's rows of one collection, from a file another
/// program saved.
pub struct PullFrom<'a> {
    pub host: &'a str,
    pub collection: Option<&'a str>,
    pub file: &'a Path,
    pub complete: bool,
    pub allow_removal: bool,
}

/// The result of a pull, after the rows file was written.
pub struct PullReport {
    pub site: String,
    pub collection: String,
    pub host: String,
    pub rows_in: usize,
    /// New and changed rows, as written.
    pub new: Vec<Row>,
    pub changed: Vec<Row>,
    pub removed: Vec<String>,
    pub skipped: Vec<(String, String)>,
    pub path: PathBuf,
    pub written: Option<usize>,
}

/// The collection a rows file holds: `--collection`, or the file's name
/// `<host>-<collection>.json`.
fn collection_of(p: &PullFrom) -> Result<String, String> {
    if let Some(c) = p.collection {
        return Ok(c.to_string());
    }
    let stem = p.file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    stem.strip_prefix(&format!("{}-", p.host))
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "give --collection, or name the rows file {}-COLLECTION.json",
                p.host
            )
        })
}

/// Merge one host's rows into `data/<collection>.jsonl`.
pub fn pull(site: &Site, p: &PullFrom) -> Result<PullReport, String> {
    let m = &site.manifest;
    if p.host == GIT_ORIGIN {
        return Err("rows written in git are edited in git, not pulled".into());
    }
    if !m.copies.iter().any(|c| c == p.host) {
        return Err(format!(
            "{}: not one of the copies ({})",
            quoted(p.host),
            m.copies.join(", ")
        ));
    }
    let collection = collection_of(p)?;
    let col = m
        .collections
        .get(&collection)
        .ok_or_else(|| format!("{}: not a collection in the manifest", quoted(&collection)))?;
    let data = site.data_dir()?;
    let path = site.rows_path(&collection)?;
    let raw = json::parse_bytes(&read_limited(p.file)?, json::LIMITS)
        .map_err(|e| format!("{}: {e}", p.file.display()))?;
    let shape = || {
        format!(
            "{}: expected a list of rows or {{\"rows\": [...], \"complete\": true}}",
            p.file.display()
        )
    };
    let (input, said_complete) = match raw {
        Value::Arr(rows) => (rows, false),
        Value::Obj(mut o) => {
            if let Some(k) = o.keys().find(|k| *k != "rows" && *k != "complete") {
                return Err(format!("{}: unknown key {}", p.file.display(), quoted(k)));
            }
            let complete = o.get("complete") == Some(&Value::Bool(true));
            match o.remove("rows") {
                Some(Value::Arr(rows)) => (rows, complete),
                _ => return Err(shape()),
            }
        }
        _ => return Err(shape()),
    };
    let (existing, old_text) = site.load_rows(&collection)?;
    let out = merge::merge(
        existing,
        &input,
        &Pull {
            col,
            host: p.host,
            complete: p.complete || said_complete,
            allow_removal: p.allow_removal,
        },
    )?;
    let by_id: BTreeMap<String, &Row> = out.rows.iter().map(|r| (row_str(r, "id"), r)).collect();
    let pick = |ids: &[String]| ids.iter().map(|id| by_id[id].clone()).collect();
    let new_text = merge::write_rows(&out.rows);
    let mut report = PullReport {
        site: m.site.clone(),
        collection: collection.clone(),
        host: p.host.to_string(),
        rows_in: input.len(),
        new: pick(&out.new),
        changed: pick(&out.changed),
        removed: out.removed.clone(),
        skipped: out.skipped.clone(),
        path: path.clone(),
        written: None,
    };
    if new_text == old_text && path.exists() {
        return Ok(report);
    }
    if !data.exists() {
        fs::create_dir(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    }
    let tmp = data.join(format!(".{collection}.jsonl.tmp"));
    {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        f.write_all(new_text.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    report.written = Some(out.rows.len());
    Ok(report)
}
