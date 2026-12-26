//! The verified media folder and the commands that move a site's uploads
//! between it, the owner's disk and the site's media store.
//!
//! A site whose manifest names a `media` store keeps every upload in that
//! store under the name its row holds, `<sha256>.<ext>`, and a copy of each
//! file it accepted or fetched in the verified media folder,
//! `<state>/media/`, or `SITE/.sitesync/media/` without `--state`. A file in
//! that folder is checked against its name every time it is used. A file
//! the store returns is trusted only after it hashes to its name. Nothing
//! here removes an object from a store.

use crate::agent;
use crate::files::{self, hash_stream, open_regular, verify_named};
use crate::json::Value;
use crate::manifest::{FileType, Reach, Type};
use crate::merge::upload_name;
use crate::site::{Site, quoted};
use crate::store::{self, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The verified media folder, made if missing, readable only by its owner.
pub fn media_dir(site: &Site) -> Result<PathBuf, String> {
    let d = agent::state_sub(site, "media")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&d)
            .map_err(|e| format!("{}: {e}", d.display()))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            fs::set_permissions(&d, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("{}: {e}", d.display()))?;
        }
    }
    Ok(d)
}

/// Every upload name the site's rows hold in an `image` or `file` field, in
/// the form the field allows. A value in any other form is left to `check`.
pub fn named(site: &Site) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    for (name, col) in &site.manifest.collections {
        if col.reach != Reach::Git || !col.has_upload() {
            continue;
        }
        let (rows, _) = site.load_rows(name)?;
        for row in &rows {
            for (f, field) in &col.fields {
                if let Some(Value::Str(v)) = row.get(f)
                    && upload_name(v, &field.ty.extensions())
                {
                    out.insert(v.clone());
                }
            }
        }
    }
    Ok(out)
}

/// Whether the verified media folder holds a regular file named `name`.
fn held_locally(dir: &Path, name: &str) -> bool {
    fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.is_file())
}

/// Write `bytes` into `dir` as `name`, through a temporary file and a
/// rename, replacing what was there.
pub fn write_into(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let tmp = dir.join(format!(".{name}.tmp"));
    let _ = fs::remove_file(&tmp);
    fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, dir.join(name)).map_err(|e| format!("{}: {e}", dir.join(name).display()))
}

/// Copy `from` into `dir` as `name`, through a temporary file and a rename.
fn copy_into(from: &Path, dir: &Path, name: &str) -> Result<(), String> {
    let tmp = dir.join(format!(".{name}.tmp"));
    let _ = fs::remove_file(&tmp);
    fs::copy(from, &tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, dir.join(name)).map_err(|e| format!("{}: {e}", dir.join(name).display()))
}

/// What reading objects back from the store found, by name: `Ok` for a
/// file that hashes to its name and passes its type's rules, else why not.
type Checked = BTreeMap<String, Result<(), String>>;

/// `get` every name into a new work folder and check each file there.
/// Returns the folder, which the caller removes, and the result per name.
fn read_back(
    site: &Site,
    store: &mut Store,
    names: &[String],
) -> Result<(PathBuf, Checked), String> {
    let dir = store::work_folder(site, "get")?;
    let present = match store.get(&dir, names) {
        Ok(p) => p,
        Err(e) => {
            store::remove_work_folder(&dir);
            return Err(e);
        }
    };
    let mut out = BTreeMap::new();
    for n in names {
        let r = if present.contains(n) {
            verify_named(&dir.join(n), n)
        } else {
            Err(format!("{n}: the store returned no file for it"))
        };
        out.insert(n.clone(), r);
    }
    Ok((dir, out))
}

/// Make sure the store holds each of `names` with the content its name
/// gives: ask which it holds, `put` the others from `sources` after checking
/// each against its name, then `get` every one of them and require the hash
/// in its name. An object of the right name and other content fails the last
/// step. Returns how many files were sent.
pub fn ensure_stored(
    site: &Site,
    store: &mut Store,
    names: &[String],
    sources: &BTreeMap<String, PathBuf>,
) -> Result<usize, String> {
    if names.is_empty() {
        return Ok(0);
    }
    let held = store.stat(names)?;
    let missing: Vec<String> = names
        .iter()
        .filter(|n| !held.contains(*n))
        .cloned()
        .collect();
    send(site, store, &missing, sources)?;
    let (dir, checked) = read_back(site, store, names)?;
    store::remove_work_folder(&dir);
    let bad: Vec<String> = checked.into_values().filter_map(|r| r.err()).collect();
    if !bad.is_empty() {
        return Err(format!(
            "store {}: read back failed: {}",
            store.name(),
            bad.join("; ")
        ));
    }
    Ok(missing.len())
}

/// `put` each of `names` from `sources`, each checked against its name
/// first, through a folder the core made that holds exactly those files.
fn send(
    site: &Site,
    store: &mut Store,
    names: &[String],
    sources: &BTreeMap<String, PathBuf>,
) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let dir = store::work_folder(site, "put")?;
    let r = (|| {
        for n in names {
            let src = sources
                .get(n)
                .ok_or_else(|| format!("{n}: no file to send"))?;
            verify_named(src, n)?;
            copy_into(src, &dir, n)?;
            // The copy is checked too: it is what the program reads.
            verify_named(&dir.join(n), n)?;
        }
        store.put(&dir, names)
    })();
    store::remove_work_folder(&dir);
    r
}

/// What `media check` found.
#[derive(Debug, Default)]
pub struct CheckReport {
    /// Names rows hold that the store lacks.
    pub missing: Vec<String>,
    /// Objects the store holds that no row names.
    pub unnamed: Vec<String>,
    /// How many names the rows hold.
    pub named: usize,
}

/// `media check`: ask the store for every name the rows hold, and list the
/// objects no row names.
pub fn check(site: &Site, store: &mut Store) -> Result<CheckReport, String> {
    let named: Vec<String> = named(site)?.into_iter().collect();
    let held = store.stat(&named)?;
    let listed = store.list()?;
    Ok(CheckReport {
        missing: named
            .iter()
            .filter(|n| !held.contains(*n))
            .cloned()
            .collect(),
        unnamed: listed.into_iter().filter(|n| !named.contains(n)).collect(),
        named: named.len(),
    })
}

/// What `media fetch` did.
#[derive(Debug, Default)]
pub struct FetchReport {
    pub fetched: Vec<String>,
    /// Names the store lacks or whose content fails, and why.
    pub failed: Vec<(String, String)>,
    /// Names the verified media folder already held and that were not
    /// fetched.
    pub kept: usize,
}

/// `media fetch`: bring every named file the verified media folder lacks
/// into it, or every named file with `fresh`, keeping a file only when it
/// hashes to its name and passes its type's rules. Sends no `get` when
/// nothing is to fetch.
pub fn fetch(site: &Site, store: &mut Store, fresh: bool) -> Result<FetchReport, String> {
    let media = media_dir(site)?;
    let named = named(site)?;
    let todo: Vec<String> = named
        .iter()
        .filter(|n| fresh || !held_locally(&media, n))
        .cloned()
        .collect();
    let mut report = FetchReport {
        kept: named.len() - todo.len(),
        ..FetchReport::default()
    };
    if todo.is_empty() {
        return Ok(report);
    }
    let (dir, checked) = read_back(site, store, &todo)?;
    for (n, r) in checked {
        match r {
            Ok(()) => match copy_into(&dir.join(&n), &media, &n) {
                Ok(()) => report.fetched.push(n),
                Err(e) => report.failed.push((n, e)),
            },
            Err(e) => report.failed.push((n, e)),
        }
    }
    store::remove_work_folder(&dir);
    Ok(report)
}

/// What `media push` did.
#[derive(Debug, Default)]
pub struct PushReport {
    /// Names sent because the store lacked them.
    pub sent: Vec<String>,
    /// Names sent again because the stored content failed.
    pub repaired: Vec<String>,
    /// Names with no good source, and why.
    pub failed: Vec<(String, String)>,
    /// Names the store already held, not sent.
    pub held: usize,
}

/// `media push`: send each named file the store lacks, from `from` or the
/// verified media folder, after it passes the hash and type rules, and read
/// each one back. With `repair`, also fetch every named object the store
/// holds and send again each one whose content fails. A good file from
/// `from` is also kept in the verified media folder.
pub fn push(
    site: &Site,
    store: &mut Store,
    from: Option<&Path>,
    repair: bool,
) -> Result<PushReport, String> {
    let media = media_dir(site)?;
    let named: Vec<String> = named(site)?.into_iter().collect();
    let held = store.stat(&named)?;
    let mut report = PushReport::default();
    let mut todo: Vec<String> = named
        .iter()
        .filter(|n| !held.contains(*n))
        .cloned()
        .collect();
    if repair {
        let held: Vec<String> = held.iter().cloned().collect();
        if !held.is_empty() {
            let (dir, checked) = read_back(site, store, &held)?;
            store::remove_work_folder(&dir);
            for (n, r) in checked {
                if r.is_err() {
                    report.repaired.push(n.clone());
                    todo.push(n);
                }
            }
        }
    }
    report.held = named.len() - todo.len();
    let mut sources = BTreeMap::new();
    let mut good = Vec::new();
    for n in &todo {
        let mut why = Vec::new();
        let mut found = None;
        let mut places = Vec::new();
        if let Some(f) = from {
            places.push(f.join(n));
        }
        places.push(media.join(n));
        for p in places {
            match verify_named(&p, n) {
                Ok(()) => {
                    found = Some(p);
                    break;
                }
                Err(e) => why.push(e),
            }
        }
        match found {
            Some(p) => {
                if !p.starts_with(&media) {
                    copy_into(&p, &media, n)?;
                    verify_named(&media.join(n), n)?;
                }
                sources.insert(n.clone(), media.join(n));
                good.push(n.clone());
            }
            None => report.failed.push((n.clone(), why.join("; "))),
        }
    }
    report.repaired.retain(|n| good.contains(n));
    send(site, store, &good, &sources)?;
    if !good.is_empty() {
        let (dir, checked) = read_back(site, store, &good)?;
        store::remove_work_folder(&dir);
        let bad: Vec<String> = checked.into_values().filter_map(|r| r.err()).collect();
        if !bad.is_empty() {
            return Err(format!(
                "store {}: read back failed: {}",
                store.name(),
                bad.join("; ")
            ));
        }
    }
    report.sent = good
        .into_iter()
        .filter(|n| !report.repaired.contains(n))
        .collect();
    Ok(report)
}

/// The `file` kinds the manifest declares, each with the largest
/// `max_bytes` of the fields that take it.
fn declared_kinds(site: &Site) -> BTreeMap<FileType, usize> {
    let mut out: BTreeMap<FileType, usize> = BTreeMap::new();
    for col in site.manifest.collections.values() {
        for (_, f) in &col.fields {
            if let Type::File { types, max_bytes } = &f.ty {
                for t in types {
                    let cap = out.entry(*t).or_insert(0);
                    *cap = (*cap).max(*max_bytes);
                }
            }
        }
    }
    out
}

/// `media import FILE...`: for each file on the owner's disk, refuse a
/// symbolic link, anything but a regular file and an image; accept it by a
/// leading signature among the `file` kinds the manifest declares, within
/// the largest `max_bytes` of the fields taking that kind; copy it into the
/// verified media folder as `<sha256>.<ext>`, hashing while copying; then
/// store it and read it back. Returns each file's value. Nothing is stored
/// unless every file passes.
pub fn import(site: &Site, store: &mut Store, paths: &[PathBuf]) -> Result<Vec<String>, String> {
    let kinds = declared_kinds(site);
    if kinds.is_empty() {
        return Err("the manifest declares no file field, so no file can be imported".into());
    }
    let media = media_dir(site)?;
    let mut names = Vec::new();
    for p in paths {
        let shown = quoted(&p.display().to_string());
        let mut f = open_regular(p).map_err(|e| format!("{shown}: {e}"))?;
        let mut head = [0u8; files::HEAD];
        let mut got = 0;
        while got < head.len() {
            match std::io::Read::read(&mut f, &mut head[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => return Err(format!("{shown}: {e}")),
            }
        }
        let kind = files::file_kind(&head[..got]).map_err(|e| format!("{shown}: {e}"))?;
        let Some(cap) = kinds.get(&kind) else {
            return Err(format!(
                "{shown}: is {}, which no file field takes",
                kind.name()
            ));
        };
        let f = open_regular(p).map_err(|e| format!("{shown}: {e}"))?;
        let tmp = media.join(".import.tmp");
        let _ = fs::remove_file(&tmp);
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        let h = match hash_stream(f, Some(&mut out), *cap as u64) {
            Ok(h) => h,
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(format!(
                    "{shown}: {e}, the most a file field taking {} allows",
                    kind.name()
                ));
            }
        };
        drop(out);
        if h.head != head[..got] || files::file_kind(&h.head) != Ok(kind) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("{shown}: changed while it was read"));
        }
        let name = format!("{}.{}", h.sha256, kind.name());
        fs::rename(&tmp, media.join(&name))
            .map_err(|e| format!("{}: {e}", media.join(&name).display()))?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let sources = names.iter().map(|n| (n.clone(), media.join(n))).collect();
    ensure_stored(site, store, &names, &sources)?;
    Ok(names)
}
