//! The export: the only data a build of a site with `data` may read.
//!
//! A collection of a site whose manifest says `data` is private unless it
//! says `"publish": true`. `sitesync export` writes `<state>/export/`:
//!
//! - `data/<collection>.jsonl` for each published collection, its rows
//!   without tombstones, and
//! - `files/<sha256>.<ext>` for each upload those rows name, copied from the
//!   verified media folder (or, for a site without `media`, from the data
//!   root's `data/files/`) and checked against its name.
//!
//! Nothing of a private collection enters it, not even a file only a
//! private row names. `plan` and `apply` compute the same export again from
//! the data checkout, which they have already required to be clean at its
//! default branch's commit, and refuse an export folder that differs.

use crate::agent::{random_id, state_dir};
use crate::files::verify_named;
use crate::json::Value;
use crate::manifest::{Collection, Reach};
use crate::merge::{Row, author_id, clean, is_tombstone, tombstoned, upload_name, write_rows};
use crate::site::{Site, quoted};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// What an export of the site's current rows holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Contents {
    /// Each published collection's rows file text, without tombstones.
    pub rows: BTreeMap<String, String>,
    /// How many rows each published collection's file holds.
    pub counts: BTreeMap<String, usize>,
    /// The upload names the published rows hold.
    pub files: BTreeSet<String>,
    /// The collections left out because they do not say `publish`.
    pub private: Vec<String>,
}

/// The export folder, `<state>/export/`. Its path only; it may be missing.
pub fn export_dir(site: &Site) -> Result<PathBuf, String> {
    Ok(state_dir(site)?.join("export"))
}

/// Refuse a site the export is not for: one without `data`, whose build
/// reads its own `data/` folder, or one run without `--state`.
fn need_private(site: &Site, what: &str) -> Result<(), String> {
    if !site.private() {
        return Err(format!(
            "{what}: site {} keeps its rows in its own data/ folder, which its build reads; export is for a site with data",
            quoted(&site.manifest.site)
        ));
    }
    site.need_state(what)
}

/// Whether a published row is one `check` accepts: its fields and kept
/// keys are exactly what [`clean`] keeps, and its author id follows the
/// rule. A row that is not would reach a build with a value no reader could
/// have written through the manifest, such as a key the manifest does not
/// declare, so the export refuses it rather than drop or rewrite it.
fn row_is_clean(row: &Row, col: &Collection) -> bool {
    let mut body = row.clone();
    for k in ["id", "host", "host_id"] {
        body.remove(k);
    }
    if let Some(a) = body.get("author_id")
        && !matches!(a, Value::Str(t) if author_id(t))
    {
        return false;
    }
    matches!(clean(&body, col), Ok(c) if c == body)
}

/// What an export of the rows in the data root holds now. Fails, naming
/// only the collection and a count, when a published rows file cannot be
/// read or holds a row that breaks the manifest; a private collection's
/// rows are not read at all.
pub fn contents(site: &Site) -> Result<Contents, String> {
    // Rows of another schema than the manifest's would reach a page that
    // reads them in the manifest's shape.
    crate::schema::refuse_mismatch(site, "export")?;
    let mut out = Contents::default();
    for (name, col) in &site.manifest.collections {
        if !col.publish || col.reach != Reach::Git {
            out.private.push(name.clone());
            continue;
        }
        let (rows, _) = site.load_rows(name).map_err(|_| {
            format!(
                "published collection {}: its rows file cannot be read as rows; run sitesync check",
                quoted(name)
            )
        })?;
        // A row whose id a tombstone also holds is one the owner removed;
        // `check` reports the pair, and the export refuses it.
        let removed = tombstoned(&rows, col);
        let kept: Vec<Row> = rows.into_iter().filter(|r| !is_tombstone(r, col)).collect();
        let bad = kept
            .iter()
            .filter(|r| {
                !row_is_clean(r, col)
                    || matches!(r.get("id"), Some(Value::Str(id)) if removed.contains(id))
            })
            .count();
        if bad > 0 {
            return Err(format!(
                "published collection {}: {bad} rows break the manifest or share an id with a tombstone, so none is exported; run sitesync check",
                quoted(name)
            ));
        }
        for row in &kept {
            for (f, field) in &col.fields {
                if let Some(Value::Str(v)) = row.get(f)
                    && field.ty.is_upload()
                    && upload_name(v, &field.ty.extensions())
                {
                    out.files.insert(v.clone());
                }
            }
        }
        out.counts.insert(name.clone(), kept.len());
        out.rows.insert(name.clone(), write_rows(&kept));
    }
    Ok(out)
}

/// The folder uploads are copied from: the verified media folder for a
/// site with `media`, else the data root's `data/files/`.
fn source_dir(site: &Site) -> Result<PathBuf, String> {
    if site.manifest.media.is_some() {
        crate::media::media_dir(site)
    } else {
        Ok(site.data_dir()?.join("files"))
    }
}

/// What `sitesync export` wrote, or why it wrote nothing.
#[derive(Debug, Default)]
pub struct Report {
    pub dir: PathBuf,
    pub contents: Contents,
    /// Each upload a published row names that has no good source, and why.
    /// When this is not empty, no export folder is left.
    pub missing: Vec<(String, String)>,
}

/// Remove `p`, a folder or anything else, if it is there.
fn remove(p: &Path) -> Result<(), String> {
    match fs::symlink_metadata(p) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(p).map_err(|e| format!("{}: {e}", p.display())),
        Ok(_) => fs::remove_file(p).map_err(|e| format!("{}: {e}", p.display())),
    }
}

/// `sitesync export`: write `<state>/export/` anew from the data root's
/// rows, replacing what an earlier export left. The earlier export is
/// removed first, so whatever fails afterwards, such as a row that breaks
/// the manifest or an upload a published row names that is missing or fails
/// its check, leaves no export for a build to read. A missing upload is
/// named in the report.
pub fn export(site: &Site) -> Result<Report, String> {
    need_private(site, "export")?;
    let state = state_dir(site)?;
    let dir = state.join("export");
    remove(&dir)?;
    let contents = contents(site)?;
    let tmp = state.join(format!(".export-{}", random_id()));
    let built = write_folder(site, &tmp, &contents);
    let missing = match built {
        Ok(m) => m,
        Err(e) => {
            let _ = remove(&tmp);
            return Err(e);
        }
    };
    if !missing.is_empty() {
        remove(&tmp)?;
    } else {
        fs::rename(&tmp, &dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(Report {
        dir,
        contents,
        missing,
    })
}

/// Write `contents` into the new folder `tmp`. Returns each upload that
/// could not be copied with the content its name gives.
fn write_folder(
    site: &Site,
    tmp: &Path,
    contents: &Contents,
) -> Result<Vec<(String, String)>, String> {
    let (data, files) = (tmp.join("data"), tmp.join("files"));
    for d in [tmp, &data, &files] {
        fs::create_dir(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    for (name, text) in &contents.rows {
        let p = data.join(format!("{name}.jsonl"));
        fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let src = source_dir(site)?;
    let mut missing = Vec::new();
    for name in &contents.files {
        let from = src.join(name);
        let to = files.join(name);
        let copied = crate::files::open_regular(&from)
            .and_then(|_| fs::copy(&from, &to).map_err(|e| format!("{name}: {e}")))
            .and_then(|_| verify_named(&to, name));
        if let Err(e) = copied {
            let why = if fs::symlink_metadata(&from).is_err() {
                format!("{name}: missing from {}", src.display())
            } else {
                e
            };
            missing.push((name.clone(), why));
        }
    }
    Ok(missing)
}

/// For a site with `data`, refuse an export folder that is missing or does
/// not hold exactly what [`contents`] gives for the rows in the data root:
/// the same rows files, byte for byte, and the same uploads, each hashing
/// to its name. `plan` and `apply` call it after they have checked that the
/// data checkout is clean at its commit, so the rows read are that
/// commit's. Returns the export folder.
pub fn verify(site: &Site) -> Result<PathBuf, String> {
    need_private(site, "the export check")?;
    let dir = export_dir(site)?;
    let again = "; run sitesync export and build again";
    match fs::symlink_metadata(&dir) {
        Err(_) => {
            return Err(format!(
                "site {} keeps its rows in a data repository, and {} holds no export{again}",
                quoted(&site.manifest.site),
                dir.display()
            ));
        }
        Ok(m) if !m.is_dir() => {
            return Err(format!("{}: not a folder{again}", dir.display()));
        }
        Ok(_) => {}
    }
    let want = contents(site)?;
    let mut expected: BTreeSet<String> = ["data".into(), "files".into()].into();
    for name in want.rows.keys() {
        expected.insert(format!("data/{name}.jsonl"));
    }
    for name in &want.files {
        expected.insert(format!("files/{name}"));
    }
    let found = walk(&dir)?;
    let differs = |what: &str, rel: &str| {
        format!(
            "the export in {} differs from the rows at the data checkout's commit: {what} {}{again}",
            dir.display(),
            quoted(rel)
        )
    };
    for rel in &found {
        if !expected.contains(rel) {
            return Err(differs("it holds", rel));
        }
    }
    for rel in &expected {
        if !found.contains(rel) {
            return Err(differs("it lacks", rel));
        }
    }
    for (name, text) in &want.rows {
        let rel = format!("data/{name}.jsonl");
        let bytes = fs::read(dir.join(&rel)).map_err(|e| format!("{rel}: {e}"))?;
        if bytes != text.as_bytes() {
            return Err(differs("it holds other rows in", &rel));
        }
    }
    for name in &want.files {
        let rel = format!("files/{name}");
        if verify_named(&dir.join(&rel), name).is_err() {
            return Err(differs("its content does not match the name of", &rel));
        }
    }
    Ok(dir)
}

/// Every path under `root`, relative to it, folders included. Refuses a
/// symbolic link and anything that is neither a file nor a folder.
fn walk(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let here = root.join(&rel);
        let entries = fs::read_dir(&here).map_err(|e| format!("{}: {e}", here.display()))?;
        for e in entries {
            let e = e.map_err(|e| format!("{}: {e}", here.display()))?;
            let r = rel.join(e.file_name());
            let shown = r.to_string_lossy().into_owned();
            let m = fs::symlink_metadata(e.path()).map_err(|e| format!("{shown}: {e}"))?;
            if m.file_type().is_symlink() {
                return Err(format!(
                    "the export holds a symbolic link {}; run sitesync export and build again",
                    quoted(&shown)
                ));
            }
            if m.is_dir() {
                stack.push(r);
            } else if !m.is_file() {
                return Err(format!(
                    "the export holds {}, which is not a regular file; run sitesync export and build again",
                    quoted(&shown)
                ));
            }
            out.insert(shown);
        }
    }
    Ok(out)
}
