//! A data root: the folder, given with `--data DIR`, that holds a site's
//! rows when its manifest says `data`. It sits in a git checkout of its own,
//! apart from the site's code, and holds `sitesync-data.json` beside the
//! `data/` folder the rows live in.
//!
//! The folder is trusted because the person names it on the command line;
//! nothing in either repository can choose it. The id in
//! `sitesync-data.json` only catches a wrong folder. The core builds no path
//! from the id.
//!
//! This module also takes a snapshot of the data checkout, the branch, the
//! commit, the changed paths and the hash of each rows file, so that `pull`
//! can stop when another process changed the checkout while it ran, and
//! `resume` can refuse a work order whose checkouts moved.

use crate::digest::{hex, sha256};
use crate::git::Git;
use crate::json::{self, Value};
use crate::manifest::valid_data_id;
use crate::protocol::obj;
use crate::site::{Site, quoted, worktree_of};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The file in a data root that carries the site's id.
pub const MARKER: &str = "sitesync-data.json";

/// The keys `sitesync-data.json` holds, all of them required.
pub const MARKER_KEYS: [&str; 3] = ["v", "id", "schema"];

/// The largest `sitesync-data.json` the core reads.
const MARKER_MAX: u64 = 4096;

/// A checked data root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRoot {
    /// The folder `--data` named: absolute, without links.
    pub dir: PathBuf,
    /// The top of the git working tree the folder lies in.
    pub top: PathBuf,
    /// The id `sitesync-data.json` holds, equal to the manifest's.
    pub id: String,
    /// The schema number `sitesync-data.json` holds: the rows' schema as
    /// stored.
    pub schema: u64,
    /// `--data-default-branch`; otherwise the data checkout's
    /// `refs/remotes/origin/HEAD`.
    pub default_branch: Option<String>,
}

fn owner_only(p: &Path, what: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(p)
            .map_err(|e| format!("{what}: {e}"))?
            .permissions()
            .mode();
        if mode & 0o022 != 0 {
            return Err(format!(
                "{what}: users other than its owner can write it (mode {:o})",
                mode & 0o7777
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = (p, what);
    Ok(())
}

impl DataRoot {
    /// Check `dir` as the data root of the site in `site_dir` whose manifest
    /// holds the id `want`, before any row is read. `default_branch` is
    /// `--data-default-branch`.
    pub fn open(
        dir: &Path,
        site_dir: &Path,
        want: &str,
        default_branch: Option<&str>,
    ) -> Result<DataRoot, String> {
        let shown = format!("--data {}", dir.display());
        if !dir.is_absolute() {
            return Err(format!("{shown}: not an absolute path"));
        }
        if dir
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
        {
            return Err(format!("{shown}: holds . or .."));
        }
        let real = fs::canonicalize(dir).map_err(|e| format!("{shown}: {e}"))?;
        if real != dir {
            return Err(format!(
                "{shown}: passes through a symbolic link (it is {})",
                real.display()
            ));
        }
        let meta = fs::symlink_metadata(&real).map_err(|e| format!("{shown}: {e}"))?;
        if !meta.is_dir() {
            return Err(format!("{shown}: not a folder"));
        }
        let top =
            worktree_of(&real).ok_or_else(|| format!("{shown}: not inside a git working tree"))?;
        let site_tree = worktree_of(site_dir)
            .or_else(|| fs::canonicalize(site_dir).ok())
            .unwrap_or_else(|| site_dir.to_path_buf());
        if real.starts_with(&site_tree) || site_tree.starts_with(&top) {
            return Err(format!(
                "{shown}: overlaps the site's working tree {}; the rows live in a checkout of their own, apart from the site's",
                site_tree.display()
            ));
        }
        if let (Some(a), Some(b)) = (common_dir(&top), common_dir(&site_tree))
            && a == b
        {
            return Err(format!(
                "{shown}: a working tree of the site's own repository; the rows live in a repository of their own"
            ));
        }
        owner_only(&real, &shown)?;
        let data = real.join("data");
        if let Ok(m) = fs::symlink_metadata(&data) {
            if m.file_type().is_symlink() {
                return Err(format!("{}: is a symbolic link; refusing", data.display()));
            }
            if !m.is_dir() {
                return Err(format!("{}: not a folder", data.display()));
            }
        }
        let (id, schema) = read_marker(&real.join(MARKER))?;
        if id != want {
            return Err(format!(
                "{shown}: holds the rows of data id {}, but the manifest's data id is {}; give the data root of this site",
                quoted(&id),
                quoted(want)
            ));
        }
        if let Some(b) = default_branch
            && (b.is_empty() || b.starts_with('-') || b.contains(".."))
        {
            return Err(format!(
                "--data-default-branch {}: not a branch name",
                quoted(b)
            ));
        }
        Ok(DataRoot {
            dir: real,
            top,
            id,
            schema,
            default_branch: default_branch.map(str::to_string),
        })
    }

    /// `git` in the data checkout, with the environment of `like`.
    pub fn git(&self, like: &Git) -> Git {
        Git::new(&self.dir, like.env.clone())
    }

    /// A path inside the data checkout, relative to its top, as
    /// `git status` names it.
    pub fn relative(&self, p: &Path) -> Option<String> {
        p.strip_prefix(&self.top)
            .ok()
            .map(|r| r.to_string_lossy().into_owned())
    }
}

/// The git folder a working tree's objects and refs live in, read from
/// the files git itself writes: `<top>/.git` when it is a folder, else the
/// `gitdir:` its `.git` file names and that folder's `commondir`. Two
/// worktrees of one repository share it.
pub fn common_dir(top: &Path) -> Option<PathBuf> {
    let dotgit = top.join(".git");
    let meta = fs::symlink_metadata(&dotgit).ok()?;
    if meta.is_dir() {
        return fs::canonicalize(&dotgit).ok();
    }
    let text = fs::read_to_string(&dotgit).ok()?;
    let gitdir = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let gitdir = top.join(gitdir);
    match fs::read_to_string(gitdir.join("commondir")) {
        Ok(c) => fs::canonicalize(gitdir.join(c.trim())).ok(),
        Err(_) => fs::canonicalize(&gitdir).ok(),
    }
}

/// Read `sitesync-data.json`: a regular file, not a link, with exactly
/// `v` 1, `id` and `schema`, a positive integer.
pub fn read_marker(path: &Path) -> Result<(String, u64), String> {
    let shown = path.display();
    let meta = fs::symlink_metadata(path).map_err(|_| {
        format!("{shown}: missing; a data root holds {MARKER} with v, id and schema")
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!("{shown}: is a symbolic link; refusing"));
    }
    if !meta.is_file() {
        return Err(format!("{shown}: not a regular file"));
    }
    if meta.len() > MARKER_MAX {
        return Err(format!("{shown}: larger than {MARKER_MAX} bytes"));
    }
    let bytes = fs::read(path).map_err(|e| format!("{shown}: {e}"))?;
    parse_marker(&bytes, &shown.to_string())
}

/// Parse the bytes of a data root's `sitesync-data.json`, named `shown` in
/// errors: exactly `v` 1, `id` and `schema`, a positive integer.
pub fn parse_marker(bytes: &[u8], shown: &str) -> Result<(String, u64), String> {
    if bytes.len() as u64 > MARKER_MAX {
        return Err(format!("{shown}: larger than {MARKER_MAX} bytes"));
    }
    let v = json::parse_bytes(bytes, json::LIMITS).map_err(|e| format!("{shown}: {e}"))?;
    let Value::Obj(o) = v else {
        return Err(format!("{shown}: not an object"));
    };
    if let Some(k) = o.keys().find(|k| !MARKER_KEYS.contains(&k.as_str())) {
        return Err(format!("{shown}: unknown key {}", quoted(k)));
    }
    if let Some(k) = MARKER_KEYS.iter().find(|k| !o.contains_key(**k)) {
        return Err(format!("{shown}: no {k}"));
    }
    if o["v"] != Value::Int(1) {
        return Err(format!("{shown}: v is not 1"));
    }
    let id = match &o["id"] {
        Value::Str(s) if valid_data_id(s) => s.clone(),
        _ => {
            return Err(format!(
                "{shown}: id is not 16 to 64 lowercase letters and digits"
            ));
        }
    };
    let schema = match &o["schema"] {
        Value::Int(n) if *n >= 1 => *n as u64,
        _ => return Err(format!("{shown}: schema is not a positive integer")),
    };
    Ok((id, schema))
}

/// The text of a `sitesync-data.json`, for tests and docs.
pub fn marker_text(id: &str, schema: u64) -> String {
    let mut s = json::to_string(&obj([
        ("v", Value::Int(1)),
        ("id", Value::Str(id.to_string())),
        ("schema", Value::Int(schema as i64)),
    ]));
    s.push('\n');
    s
}

/// The state of both checkouts at one moment, for a site with `data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The data root.
    pub root: PathBuf,
    /// `--data-default-branch`, so `resume` needs no flag.
    pub default_branch: Option<String>,
    /// The data checkout's branch, `None` for a detached HEAD.
    pub branch: Option<String>,
    /// The data checkout's HEAD, `None` before its first commit.
    pub commit: Option<String>,
    /// The site checkout's HEAD.
    pub app_commit: Option<String>,
    /// The data checkout's uncommitted paths, sorted.
    pub changes: Vec<String>,
    /// For each collection kept in git, `sha256:<hex>` of its rows file, or
    /// `none` when it is missing.
    pub rows: BTreeMap<String, String>,
    /// `sha256:<hex>` of the site's manifest and of `sitesync-data.json`.
    pub manifest: String,
    pub marker: String,
}

/// The hash of a rows file as a snapshot holds it.
pub fn file_hash(p: &Path) -> Result<String, String> {
    match fs::symlink_metadata(p) {
        Err(_) => Ok("none".into()),
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{}: is a symbolic link; refusing", p.display()))
        }
        Ok(_) => {
            let b = fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            Ok(format!("sha256:{}", hex(&sha256(&b))))
        }
    }
}

/// Take a snapshot of the site's data checkout and its own checkout.
/// `None` for a site without `data`. `git` runs in the site's checkout; its
/// environment runs `git` in the data checkout too.
pub fn snapshot(site: &Site, git: &Git) -> Result<Option<Snapshot>, String> {
    let Some(d) = &site.data else {
        return Ok(None);
    };
    let dg = d.git(git);
    let mut changes = dg.changes()?;
    changes.sort();
    let mut rows = BTreeMap::new();
    for name in site.manifest.collections.keys() {
        rows.insert(name.clone(), file_hash(&site.rows_path(name)?)?);
    }
    Ok(Some(Snapshot {
        manifest: file_hash(&site.dir.join(crate::site::MANIFEST))?,
        marker: file_hash(&d.dir.join(MARKER))?,
        root: d.dir.clone(),
        default_branch: d.default_branch.clone(),
        branch: dg.branch()?,
        commit: dg.head()?,
        app_commit: git.head()?,
        changes,
        rows,
    }))
}

impl Snapshot {
    pub fn to_value(&self) -> Value {
        let opt = |s: &Option<String>| s.clone().map_or(Value::Null, Value::Str);
        obj([
            ("root", Value::Str(self.root.display().to_string())),
            ("default_branch", opt(&self.default_branch)),
            ("branch", opt(&self.branch)),
            ("commit", opt(&self.commit)),
            ("app_commit", opt(&self.app_commit)),
            (
                "changes",
                Value::Arr(self.changes.iter().cloned().map(Value::Str).collect()),
            ),
            (
                "rows",
                Value::Obj(
                    self.rows
                        .iter()
                        .map(|(k, v)| (k.clone(), Value::Str(v.clone())))
                        .collect(),
                ),
            ),
            ("manifest", Value::Str(self.manifest.clone())),
            ("marker", Value::Str(self.marker.clone())),
        ])
    }

    pub fn from_value(v: &Value) -> Result<Snapshot, String> {
        let bad = || "the order's data is malformed".to_string();
        let Value::Obj(o) = v else {
            return Err(bad());
        };
        let keys = [
            "root",
            "default_branch",
            "branch",
            "commit",
            "app_commit",
            "changes",
            "rows",
            "manifest",
            "marker",
        ];
        if o.keys().any(|k| !keys.contains(&k.as_str())) || o.len() != keys.len() {
            return Err(bad());
        }
        let opt = |k: &str| match o.get(k) {
            Some(Value::Null) => Ok(None),
            Some(Value::Str(s)) => Ok(Some(s.clone())),
            _ => Err(bad()),
        };
        let root = match o.get("root") {
            Some(Value::Str(s)) if Path::new(s).is_absolute() => PathBuf::from(s),
            _ => return Err(bad()),
        };
        let changes = match o.get("changes") {
            Some(Value::Arr(a)) => a
                .iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    _ => Err(bad()),
                })
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(bad()),
        };
        let rows = match o.get("rows") {
            Some(Value::Obj(r)) => r
                .iter()
                .map(|(k, v)| match v {
                    Value::Str(s) => Ok((k.clone(), s.clone())),
                    _ => Err(bad()),
                })
                .collect::<Result<BTreeMap<_, _>, _>>()?,
            _ => return Err(bad()),
        };
        let hash = |k: &str| match o.get(k) {
            Some(Value::Str(s)) => Ok(s.clone()),
            _ => Err(bad()),
        };
        Ok(Snapshot {
            manifest: hash("manifest")?,
            marker: hash("marker")?,
            root,
            default_branch: opt("default_branch")?,
            branch: opt("branch")?,
            commit: opt("commit")?,
            app_commit: opt("app_commit")?,
            changes,
            rows,
        })
    }

    /// What differs between this snapshot and `now`, in words that name no
    /// row: `None` when nothing does.
    pub fn moved(&self, now: &Snapshot) -> Option<String> {
        let mut what = Vec::new();
        if self.root != now.root {
            what.push("the data root".to_string());
        }
        if self.branch != now.branch {
            what.push("the data checkout's branch".to_string());
        }
        if self.commit != now.commit {
            what.push("the data checkout's commit".to_string());
        }
        if self.app_commit != now.app_commit {
            what.push("the site checkout's commit".to_string());
        }
        if self.manifest != now.manifest {
            what.push("the site's manifest".to_string());
        }
        if self.marker != now.marker {
            what.push(format!("the data root's {MARKER}"));
        }
        let files: Vec<&str> = self
            .rows
            .iter()
            .filter(|(k, v)| now.rows.get(*k) != Some(*v))
            .map(|(k, _)| k.as_str())
            .chain(
                now.rows
                    .keys()
                    .filter(|k| !self.rows.contains_key(*k))
                    .map(String::as_str),
            )
            .collect();
        if !files.is_empty() {
            what.push(format!(
                "the rows file of {}",
                files
                    .iter()
                    .map(|f| format!("{f}.jsonl"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if files.is_empty() && self.changes != now.changes {
            what.push("the data checkout's uncommitted changes".to_string());
        }
        if what.is_empty() {
            None
        } else {
            Some(what.join(", "))
        }
    }
}

/// Before a pull of a site with `data` reads a row: refuse a rows file of
/// `collections` that has uncommitted changes, unless `allow_dirty`, and
/// take the snapshot [`before_write`] compares with. `None` for a site
/// without `data`, whose pull is as it always was.
pub fn start_pull(
    site: &Site,
    git: &Git,
    collections: &[String],
    allow_dirty: bool,
) -> Result<Option<Snapshot>, String> {
    let Some(d) = &site.data else {
        return Ok(None);
    };
    if !allow_dirty {
        let changes = d.git(git).changes()?;
        let mut dirty = Vec::new();
        for c in collections {
            let p = site.rows_path(c)?;
            if let Some(rel) = d.relative(&p)
                && changes.contains(&rel)
            {
                dirty.push(format!("{c}.jsonl"));
            }
        }
        if !dirty.is_empty() {
            return Err(format!(
                "the data checkout has uncommitted changes to {}; commit them first, or give --allow-dirty to pull into them",
                dirty.join(", ")
            ));
        }
    }
    snapshot(site, git)
}

/// The file a sitesync process holds in the data checkout's git folder
/// while it checks and writes rows files, so two writers never interleave.
pub const LOCK: &str = "sitesync-write.lock";

/// A held write lock; dropping it removes the lock file.
#[derive(Debug)]
pub struct WriteLock {
    path: PathBuf,
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Take the data checkout's write lock: create [`LOCK`] in its git folder,
/// refusing when another process holds it.
pub fn lock(d: &DataRoot, git: &Git) -> Result<WriteLock, String> {
    let path = d.git(git).git_dir()?.join(LOCK);
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    match o.open(&path) {
        Ok(_) => Ok(WriteLock { path }),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "another sitesync is writing to the data checkout: {} exists; nothing was written. If no sitesync is running, a run stopped while writing: check the rows files, then remove that file",
            path.display()
        )),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Just before a pull writes: take the data checkout's write lock, then
/// refuse when the data checkout's branch or commit, or any rows file, is
/// not as it was at `before`. The caller holds the lock until its writes
/// are done. Nothing has been written when this refuses.
pub fn before_write(
    site: &Site,
    git: &Git,
    before: Option<&Snapshot>,
) -> Result<Option<WriteLock>, String> {
    let (Some(before), Some(d)) = (before, &site.data) else {
        return Ok(None);
    };
    let held = lock(d, git)?;
    let Some(now) = snapshot(site, git)? else {
        return Ok(None);
    };
    let mut was = before.clone();
    // The pull's own work does not count: it changes nothing before it
    // writes, so every difference is another process's.
    was.changes = now.changes.clone();
    match was.moved(&now) {
        None => Ok(Some(held)),
        Some(what) => Err(format!(
            "{what} changed while pull ran, so another process is writing to the data checkout; nothing was written; run pull again"
        )),
    }
}
