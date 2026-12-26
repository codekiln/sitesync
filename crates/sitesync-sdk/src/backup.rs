//! `sitesync backup`: write a site's private rows and every upload they name
//! into one plain folder, and check such a folder before anyone relies on
//! it.
//!
//! A backup folder holds exactly:
//!
//! - `sitesync-data.json`, as the data root holds it;
//! - `data/<collection>.jsonl` for each collection kept in git that has a
//!   rows file, as the data root holds it, tombstones included; for a site
//!   without a media store, also `data/files/` with every upload a row names;
//! - `media/`, with every upload a row names, for a site with a media store,
//!   and empty otherwise.
//!
//! It holds no time, no credential and no file of the state folder, so the
//! same inputs give the same folder. It needs neither the git remote nor
//! the bucket: to restore, copy its `sitesync-data.json` and `data/` into a
//! data checkout and run `sitesync media push --from OUT/media`.

use crate::data_root::{self, DataRoot, MARKER};
use crate::files::{self, verify_named};
use crate::git::Git;
use crate::manifest::Reach;
use crate::media;
use crate::site::{self, Site, quoted, worktree_of};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The folder of a backup that holds the uploads of a site with a media
/// store.
pub const MEDIA: &str = "media";

/// What `backup --out` wrote.
#[derive(Debug, Default)]
pub struct Written {
    /// The folder written, absolute.
    pub out: PathBuf,
    /// Each collection's rows file copied, with how many lines it holds.
    pub collections: Vec<(String, usize)>,
    /// How many uploads were copied.
    pub files: usize,
}

/// Why `backup --out` wrote nothing, when the reason is the data rather than
/// the command: problems `check` reports, or uploads the verified media
/// folder lacks or holds with other content. The command exits 1 for these.
#[derive(Debug, Default)]
pub struct Refused {
    /// Problems `check` found in the data root.
    pub problems: Vec<String>,
    /// Named uploads the verified media folder lacks or holds damaged, each
    /// with why.
    pub missing: Vec<(String, String)>,
}

/// Check `out` as the folder a backup is written to: absolute, without `.`
/// or `..`, not yet present, in a folder that exists, and outside the
/// site's working tree and the data checkout. Returns the path with its
/// parent made real.
fn out_folder(site: &Site, out: &Path) -> Result<PathBuf, String> {
    let shown = format!("--out {}", out.display());
    if !out.is_absolute() {
        return Err(format!("{shown}: not an absolute path"));
    }
    if out
        .components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err(format!("{shown}: holds . or .."));
    }
    if fs::symlink_metadata(out).is_ok() {
        return Err(format!(
            "{shown}: already exists; a backup is written only into a new folder"
        ));
    }
    let (Some(parent), Some(name)) = (out.parent(), out.file_name()) else {
        return Err(format!("{shown}: names no folder"));
    };
    let parent = fs::canonicalize(parent).map_err(|e| format!("{shown}: {e}"))?;
    let real = parent.join(name);
    let app = worktree_of(&site.dir)
        .unwrap_or_else(|| fs::canonicalize(&site.dir).unwrap_or_else(|_| site.dir.clone()));
    if real.starts_with(&app) {
        return Err(format!(
            "{shown}: inside the site's working tree {}; a backup holds private rows, so write it outside both checkouts",
            app.display()
        ));
    }
    if let Some(d) = &site.data
        && real.starts_with(&d.top)
    {
        return Err(format!(
            "{shown}: inside the data checkout {}; write the backup outside both checkouts",
            d.top.display()
        ));
    }
    Ok(real)
}

/// The rows files a backup copies: each collection kept in git whose file
/// exists, with its path.
fn rows_files(site: &Site) -> Result<Vec<(String, PathBuf)>, String> {
    let mut out = Vec::new();
    for (name, col) in &site.manifest.collections {
        if col.reach != Reach::Git {
            continue;
        }
        let p = site.rows_path(name)?;
        if fs::symlink_metadata(&p).is_ok() {
            out.push((name.clone(), p));
        }
    }
    Ok(out)
}

/// Make a folder readable only by its owner: a backup holds private rows.
fn private_dir(p: &Path) -> Result<(), String> {
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Copy `from` to the new file `to`, readable only by its owner.
fn copy_new(from: &Path, to: &Path) -> Result<(), String> {
    let mut src = files::open_regular(from)?;
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut dst = o.open(to).map_err(|e| format!("{}: {e}", to.display()))?;
    std::io::copy(&mut src, &mut dst).map_err(|e| format!("{}: {e}", to.display()))?;
    dst.sync_all().map_err(|e| format!("{}: {e}", to.display()))
}

/// `backup --out OUT`: write a new folder holding the data root's
/// `sitesync-data.json` and rows files and every upload a row names.
///
/// Writes nothing, and returns `Ok(Err(..))`, when the data root fails
/// `check` or a named upload is not in the verified media folder with the
/// hash in its name. Returns `Err` for a site without `data`, an `OUT` that
/// exists or lies inside either checkout, and uncommitted changes to the
/// rows. The folder is written beside `OUT` under a hidden name and renamed
/// into place last, so a failure leaves no `OUT`.
pub fn write(site: &Site, git: &Git, out: &Path) -> Result<Result<Written, Refused>, String> {
    let Some(d) = &site.data else {
        return Err(format!(
            "backup: site {} keeps its rows beside its code, so its git repository is its backup; backup is for a site whose manifest says data",
            quoted(&site.manifest.site)
        ));
    };
    site.need_state("backup")?;
    let out = out_folder(site, out)?;
    // A pull holds this lock while it writes rows; holding it here keeps
    // another sitesync from writing while the backup reads.
    let _held = data_root::lock(d, git)?;
    // The uncommitted check reads the snapshot's own list of changes, so a
    // change made before the snapshot is never taken for a commit's rows.
    let before =
        data_root::snapshot(site, git)?.ok_or("backup: no snapshot of the data checkout")?;
    refuse_uncommitted(site, d, &before.changes)?;
    let report = site::check(site)?;
    if !report.problems.is_empty() {
        return Ok(Err(Refused {
            problems: report.problems,
            ..Refused::default()
        }));
    }
    let named = media::named(site)?;
    let uploads = uploads_folder(site)?;
    let mut missing = Vec::new();
    for n in &named {
        if let Err(e) = verify_named(&uploads.join(n), n) {
            missing.push((n.clone(), e));
        }
    }
    if !missing.is_empty() {
        return Ok(Err(Refused {
            missing,
            ..Refused::default()
        }));
    }
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned());
    let tmp = out.with_file_name(format!(".{}.partial", name.unwrap_or_default()));
    if fs::symlink_metadata(&tmp).is_ok() {
        return Err(format!(
            "{}: left by an earlier backup that stopped; remove it and run backup again",
            tmp.display()
        ));
    }
    private_dir(&tmp)?;
    let r = fill(site, d, &tmp, &named, &uploads).and_then(|w| {
        consistent(site, git, &before, &tmp)?;
        Ok(w)
    });
    match r {
        Ok(mut w) => {
            fs::rename(&tmp, &out).map_err(|e| {
                let _ = fs::remove_dir_all(&tmp);
                format!("{}: {e}", out.display())
            })?;
            w.out = out;
            Ok(Ok(w))
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            Err(e)
        }
    }
}

/// Where the site's uploads live: the verified media folder for a site with
/// a media store, else the data root's `data/files/`.
fn uploads_folder(site: &Site) -> Result<PathBuf, String> {
    if site.manifest.media.is_some() {
        media::media_dir(site)
    } else {
        Ok(site.data_dir()?.join("files"))
    }
}

/// Refuse uncommitted changes to the data root's marker or rows: a backup
/// is of a commit, so the same commit always gives the same folder.
fn refuse_uncommitted(site: &Site, d: &DataRoot, changes: &[String]) -> Result<(), String> {
    let mut watched: Vec<String> = Vec::new();
    if let Some(r) = d.relative(&d.dir.join(MARKER)) {
        watched.push(r);
    }
    let data = site.data_dir()?;
    let data_rel = d.relative(&data).unwrap_or_default();
    let dirty = changes.iter().filter(|c| {
        watched.contains(c) || (!data_rel.is_empty() && Path::new(c).starts_with(&data_rel))
    });
    let n = dirty.count();
    if n > 0 {
        return Err(format!(
            "backup: the data checkout {} has {n} uncommitted changes to the rows; commit them, then run backup again",
            d.top.display()
        ));
    }
    Ok(())
}

/// Refuse a backup whose inputs changed while it was written: the data
/// checkout's branch, commit, changes or any rows file, the marker, the
/// site's commit or its manifest, compared before and after; and a copied
/// rows file or marker that differs from the one the first snapshot read.
/// So every backup holds the rows of one commit.
fn consistent(
    site: &Site,
    git: &Git,
    before: &data_root::Snapshot,
    tmp: &Path,
) -> Result<(), String> {
    let after =
        data_root::snapshot(site, git)?.ok_or("backup: no snapshot of the data checkout")?;
    if let Some(what) = before.moved(&after).or_else(|| {
        (after.changes != before.changes).then(|| "the data checkout's changes".to_string())
    }) {
        return Err(format!(
            "{what} changed while backup ran, so another process is writing to the checkouts; nothing was written; run backup again"
        ));
    }
    if data_root::file_hash(&tmp.join(MARKER))? != before.marker {
        return Err(format!(
            "{MARKER} changed while backup copied it; nothing was written; run backup again"
        ));
    }
    for (name, hash) in &before.rows {
        let copied = data_root::file_hash(&tmp.join("data").join(format!("{name}.jsonl")))?;
        if &copied != hash {
            return Err(format!(
                "the rows file of {name} changed while backup copied it; nothing was written; run backup again"
            ));
        }
    }
    Ok(())
}

/// Copy the marker, the rows files and the uploads into `tmp`.
fn fill(
    site: &Site,
    d: &DataRoot,
    tmp: &Path,
    named: &BTreeSet<String>,
    uploads: &Path,
) -> Result<Written, String> {
    copy_new(&d.dir.join(MARKER), &tmp.join(MARKER))?;
    private_dir(&tmp.join("data"))?;
    let mut w = Written::default();
    for (name, p) in rows_files(site)? {
        let to = tmp.join("data").join(format!("{name}.jsonl"));
        copy_new(&p, &to)?;
        let lines = fs::read_to_string(&to)
            .map_err(|e| format!("{}: {e}", to.display()))?
            .lines()
            .count();
        w.collections.push((name, lines));
    }
    let files_to = if site.manifest.media.is_some() {
        tmp.join(MEDIA)
    } else {
        tmp.join("data").join("files")
    };
    private_dir(&tmp.join(MEDIA))?;
    if !named.is_empty() && site.manifest.media.is_none() {
        private_dir(&files_to)?;
    }
    for n in named {
        let to = files_to.join(n);
        copy_new(&uploads.join(n), &to)?;
        // The copy is what the backup holds, so it is checked too.
        verify_named(&to, n)?;
        w.files += 1;
    }
    Ok(w)
}

/// What `backup --verify` found.
#[derive(Debug, Default)]
pub struct Verified {
    /// Each collection's rows file, with how many lines it holds.
    pub collections: Vec<(String, usize)>,
    /// How many named uploads were checked.
    pub files: usize,
    /// Every problem found; the backup can be relied on only when empty.
    pub problems: Vec<String>,
}

/// `backup --verify OUT`: check a backup folder against the site's manifest.
/// Reports an id or schema that differs from the manifest's, a row that
/// fails `check`, a named upload that is missing, a file whose hash differs
/// from its name or that breaks its type's rules, an entry that is not a
/// regular file or folder where one is expected, and any file no row names.
/// Reads `OUT` and writes nothing, anywhere.
pub fn verify(site: &Site, out: &Path) -> Result<Verified, String> {
    let shown = format!("--verify {}", out.display());
    if !out.is_absolute() {
        return Err(format!("{shown}: not an absolute path"));
    }
    let md = fs::symlink_metadata(out).map_err(|e| format!("{shown}: {e}"))?;
    if md.file_type().is_symlink() {
        return Err(format!("{shown}: is a symbolic link; refusing"));
    }
    if !md.is_dir() {
        return Err(format!("{shown}: not a folder"));
    }
    let out = fs::canonicalize(out).map_err(|e| format!("{shown}: {e}"))?;
    let Some(want) = site.manifest.data.as_ref().map(|d| d.id.clone()) else {
        return Err(format!(
            "backup: site {} has no data in its manifest; backup is for a site whose manifest says data",
            quoted(&site.manifest.site)
        ));
    };
    let mut v = Verified::default();
    let media_site = site.manifest.media.is_some();
    // The top level holds the marker, data/ and media/ and nothing else.
    for (n, kind) in entries(&out, &mut v.problems) {
        match (n.as_str(), kind) {
            (MARKER, Kind::File) | ("data", Kind::Dir) | (MEDIA, Kind::Dir) => {}
            (MARKER | "data" | MEDIA, _) => v.problems.push(format!(
                "{}: not a {}",
                out.join(&n).display(),
                expected(&n)
            )),
            _ => v.problems.push(format!(
                "{}/{}: a backup holds only {MARKER}, data/ and {MEDIA}/",
                out.display(),
                quoted(&n)
            )),
        }
    }
    let (id, schema) = match data_root::read_marker(&out.join(MARKER)) {
        Ok(x) => x,
        Err(e) => {
            v.problems.push(e);
            return Ok(v);
        }
    };
    if id != want {
        v.problems.push(format!(
            "{}: holds data id {}, but the manifest's data id is {}",
            out.join(MARKER).display(),
            quoted(&id),
            quoted(&want)
        ));
        return Ok(v);
    }
    // The backup stands in for the data root: the rows checks read the
    // folder that holds data/, and nothing else.
    let mut backup = Site::open(&site.dir)?.with_show(site.show);
    backup.data = Some(DataRoot {
        dir: out.clone(),
        top: out.clone(),
        id,
        schema,
        default_branch: None,
    });
    // A backup at another schema cannot be restored under this manifest.
    if let Some(why) = crate::schema::mismatch(&backup)? {
        v.problems
            .push(format!("{}: {why}", out.join(MARKER).display()));
    }
    let data = out.join("data");
    if fs::symlink_metadata(&data).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        for (n, kind) in entries(&data, &mut v.problems) {
            let ok = match kind {
                Kind::File => n
                    .strip_suffix(".jsonl")
                    .is_some_and(|c| site.manifest.collections.contains_key(c)),
                Kind::Dir => n == "files",
                Kind::Other => false,
            };
            // A rows file of no collection is reported by the rows checks.
            if !ok && !(kind == Kind::File && n.ends_with(".jsonl")) {
                v.problems.push(format!(
                    "{}/{}: a backup's data/ holds only rows files and files/",
                    data.display(),
                    quoted(&n)
                ));
            }
        }
        match site::check_data(&backup) {
            Ok((_, problems)) => v.problems.extend(problems),
            Err(e) => {
                v.problems.push(e);
                return Ok(v);
            }
        }
        for (name, p) in rows_files(&backup)? {
            let lines = fs::read_to_string(&p)
                .map(|t| t.lines().count())
                .unwrap_or(0);
            v.collections.push((name, lines));
        }
    }
    let named = match media::named(&backup) {
        Ok(n) => n,
        Err(e) => {
            v.problems.push(e);
            return Ok(v);
        }
    };
    let media_dir = out.join(MEDIA);
    let media_ok =
        fs::symlink_metadata(&media_dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    if media_site {
        if !media_ok {
            if !named.is_empty() {
                v.problems.push(format!(
                    "{}: missing; it holds the {} files the rows name",
                    media_dir.display(),
                    named.len()
                ));
            }
            return Ok(v);
        }
        for n in &named {
            match verify_named(&media_dir.join(n), n) {
                Ok(()) => v.files += 1,
                Err(e) => v.problems.push(format!("{MEDIA}/{n}: {e}")),
            }
        }
    } else {
        // Without a media store the uploads are in data/files/, which the
        // rows checks above read file by file.
        v.files = named.len();
    }
    if media_ok {
        for (n, kind) in entries(&media_dir, &mut v.problems) {
            let p = format!("{}/{}", media_dir.display(), quoted(&n));
            if kind != Kind::File {
                v.problems.push(format!("{p}: not a regular file"));
            } else if !media_site {
                v.problems.push(format!(
                    "{p}: the site keeps its uploads in data/files/, so {MEDIA}/ stays empty"
                ));
            } else if !named.contains(&n) {
                v.problems.push(format!("{p}: no row names this file"));
            }
        }
    }
    Ok(v)
}

/// What a folder entry is, read without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    File,
    Dir,
    Other,
}

fn expected(name: &str) -> &'static str {
    if name == MARKER {
        "regular file"
    } else {
        "folder"
    }
}

/// The entries of `dir`, sorted, each with its kind; a symbolic link is
/// `Other`. A folder that cannot be read is a problem.
fn entries(dir: &Path, problems: &mut Vec<String>) -> Vec<(String, Kind)> {
    let list = match fs::read_dir(dir) {
        Ok(l) => l,
        Err(e) => {
            problems.push(format!("{}: {e}", dir.display()));
            return Vec::new();
        }
    };
    let mut out: Vec<(String, Kind)> = list
        .flatten()
        .map(|e| {
            let kind = match fs::symlink_metadata(e.path()) {
                Ok(m) if m.file_type().is_symlink() => Kind::Other,
                Ok(m) if m.is_file() => Kind::File,
                Ok(m) if m.is_dir() => Kind::Dir,
                _ => Kind::Other,
            };
            (e.file_name().to_string_lossy().into_owned(), kind)
        })
        .collect();
    out.sort();
    out
}
