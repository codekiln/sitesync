//! Schema numbers and the migration check.
//!
//! The manifest's `schema` says which shape its rows follow; the stored
//! rows' number is in `sitesync-data.json`. `check`, `pull`, `plan` and
//! `apply` refuse a site whose two numbers differ. `check --migrated-from
//! REV` compares the rows at a commit with the working files and reports
//! every row, tombstone, identity key and field value a migration lost.
//! The rules are the `data-schema` requirements in the
//! `add-data-repository-and-media-store` change.

use crate::git::Git;
use crate::json::{self, Value};
use crate::manifest::{Manifest, REMOVED, valid_name};
use crate::merge::{self, KEEP, Row};
use crate::site::{self, Site, quoted};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The file that holds the stored rows' schema number.
pub const MARKER: &str = "sitesync-data.json";

/// Read a schema marker of a site without `data`: exactly `v`, which is 1,
/// and `schema`, a positive integer.
pub fn parse_marker(bytes: &[u8], what: &str) -> Result<u64, String> {
    let v = json::parse_bytes(bytes, json::LIMITS).map_err(|e| format!("{what}: {e}"))?;
    let Value::Obj(o) = &v else {
        return Err(format!("{what}: not an object"));
    };
    if let Some(k) = o.keys().find(|k| *k != "v" && *k != "schema") {
        return Err(format!(
            "{what}: unknown key {}; a site without data keeps only v and schema there",
            quoted(k)
        ));
    }
    if o.get("v") != Some(&Value::Int(1)) {
        return Err(format!("{what}: v is not 1"));
    }
    match o.get("schema") {
        Some(Value::Int(n)) if *n > 0 => Ok(*n as u64),
        _ => Err(format!("{what}: schema is not a positive integer")),
    }
}

/// The marker's path: the data root's `sitesync-data.json` for a site with
/// `data`, else `<site>/sitesync-data.json`.
pub fn marker_path(site: &Site) -> PathBuf {
    site.rows_root().join(MARKER)
}

/// The schema of the rows as stored. For a site with `data` it is the data
/// root's marker, which the data root was opened with. Otherwise it is the
/// site's marker's `schema`, or 1 when there is no marker. A marker reached
/// through a symbolic link is refused.
pub fn stored_schema(site: &Site) -> Result<u64, String> {
    if let Some(d) = &site.data {
        return Ok(d.schema);
    }
    if site.private() {
        return Err(format!(
            "site {} keeps its rows in a data repository: give --data DIR",
            quoted(&site.manifest.site)
        ));
    }
    let p = marker_path(site);
    match fs::symlink_metadata(&p) {
        Err(_) => Ok(1),
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{}: is a symbolic link; refusing", p.display()))
        }
        Ok(m) if !m.is_file() => Err(format!("{}: not a file", p.display())),
        Ok(m) if m.len() > 4096 => Err(format!("{}: larger than 4096 bytes", p.display())),
        Ok(_) => {
            let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            parse_marker(&bytes, &p.display().to_string())
        }
    }
}

/// The schema in the marker at `commit`, read as [`stored_schema`] reads
/// the working one: for a site with `data`, the data root's marker, which
/// must be there and name the manifest's data id.
fn schema_at(site: &Site, git: &Git, commit: &str, rel: &str, rev: &str) -> Result<u64, String> {
    let shown = format!("{rel} at {rev}");
    let bytes = git.file_at(commit, rel, 4096)?;
    let Some(want) = &site.manifest.data else {
        return match bytes {
            None => Ok(1),
            Some(b) => parse_marker(&b, &shown),
        };
    };
    let b = bytes.ok_or_else(|| {
        format!("{shown}: missing; give a commit of the data checkout that holds the site's rows")
    })?;
    let (id, schema) = crate::data_root::parse_marker(&b, &shown)?;
    if id != want.id {
        return Err(format!(
            "{shown}: holds the rows of another data id; give a commit of this site's data checkout"
        ));
    }
    Ok(schema)
}

/// Why the manifest's schema and the stored rows' schema differ, saying
/// which is behind, or `None` when they agree.
pub fn mismatch(site: &Site) -> Result<Option<String>, String> {
    let (want, have) = (site.manifest.schema, stored_schema(site)?);
    Ok(match have.cmp(&want) {
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Less => Some(format!(
            "the rows are at schema {have}, behind the manifest's schema {want}; migrate the rows and raise schema in {MARKER} in the same commit"
        )),
        std::cmp::Ordering::Greater => Some(format!(
            "the site's checkout is behind its rows: the manifest says schema {want}, and the rows are at schema {have}"
        )),
    })
}

/// Refuse a site whose manifest and stored rows follow different schemas.
pub fn refuse_mismatch(site: &Site, what: &str) -> Result<(), String> {
    match mismatch(site)? {
        None => Ok(()),
        Some(why) => Err(format!("{what} refused: {why}; nothing was written")),
    }
}

/// The schema a pulled row says it was written under: its `schema`, or 1
/// when it has none.
pub fn row_schema(row: &Value) -> u64 {
    match row {
        Value::Obj(o) => match o.get("schema") {
            Some(Value::Int(n)) if *n > 0 => *n as u64,
            _ => 1,
        },
        _ => 1,
    }
}

/// A field named for retirement: `COLLECTION.FIELD`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Retired {
    pub collection: String,
    pub field: String,
}

impl Retired {
    /// Parse `COLLECTION.FIELD`; both parts follow the name rule.
    pub fn parse(s: &str) -> Result<Retired, String> {
        match s.split_once('.') {
            Some((c, f)) if valid_name(c) && valid_name(f) => Ok(Retired {
                collection: c.to_string(),
                field: f.to_string(),
            }),
            _ => Err(format!("--retire {}: expected COLLECTION.FIELD", quoted(s))),
        }
    }
}

/// What `check --migrated-from` compares.
pub struct Migration<'a> {
    /// The commit before the migration.
    pub rev: &'a str,
    pub retire: &'a [Retired],
    /// Accept a row present at `rev` and absent now.
    pub allow_removal: bool,
}

/// What a migration did to one collection.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CollectionChange {
    pub name: String,
    /// Rows at `rev` that are absent now, as rows; sorted ids.
    pub missing: Vec<String>,
    /// Rows or tombstones present now whose id `rev` lacks.
    pub added: Vec<String>,
    /// Tombstones at `rev` that are not tombstones now.
    pub missing_tombstones: Vec<String>,
    /// Rows whose author, time or source address changed.
    pub identity_changed: Vec<String>,
    /// Rows present at both whose fields changed.
    pub changed: usize,
    /// Each retired field, and how many rows held a value at `rev`.
    pub retired: Vec<(String, usize)>,
    /// Each field that held a value at `rev`, holds none now, and was not
    /// retired, with the number of rows that held it.
    pub dropped: Vec<(String, usize)>,
}

/// The result of `check --migrated-from`.
#[derive(Debug, Default)]
pub struct MigrationReport {
    /// The commit `rev` names.
    pub commit: String,
    pub from: u64,
    pub to: u64,
    pub collections: Vec<CollectionChange>,
    /// Every problem, counts only; ids are in `collections`.
    pub problems: Vec<String>,
}

/// The path of `p` from the top of `top`, with `/` between parts.
fn relative(top: &Path, p: &Path) -> Result<String, String> {
    let top = fs::canonicalize(top).map_err(|e| format!("{}: {e}", top.display()))?;
    let parent = p.parent().unwrap_or(Path::new("."));
    let real = fs::canonicalize(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let real = match p.file_name() {
        Some(n) => real.join(n),
        None => real,
    };
    let rel = real
        .strip_prefix(&top)
        .map_err(|_| format!("{}: outside the checkout {}", p.display(), top.display()))?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Ok(parts.join("/"))
}

fn s<'a>(r: &'a Row, k: &str) -> &'a str {
    match r.get(k) {
        Some(Value::Str(v)) => v,
        _ => "",
    }
}

/// The keys of a row that hold the collection's field values: `removed`
/// among them only in a collection without tombstones, which declares it.
fn field_keys(r: &Row, tombstones: bool) -> impl Iterator<Item = &String> {
    r.keys().filter(move |k| {
        !matches!(k.as_str(), "id" | "host" | "host_id")
            && !(tombstones && k.as_str() == REMOVED)
            && !KEEP.contains(&k.as_str())
    })
}

/// Compare one collection's rows at `rev` with the rows now.
#[allow(clippy::too_many_arguments)]
fn compare(
    name: &str,
    tombstones: (bool, bool),
    before: &[Row],
    after: &[Row],
    retire: &[Retired],
    allow_removal: bool,
    problems: &mut Vec<String>,
) -> CollectionChange {
    let index = |rows: &[Row]| -> BTreeMap<String, Row> {
        rows.iter()
            .map(|r| (s(r, "id").to_string(), r.clone()))
            .collect()
    };
    let (b, a) = (index(before), index(after));
    // Whether a line is a tombstone depends on the manifest each side was
    // written under: a collection that declares a field named removed has
    // none.
    let was_tombstone = |r: &Row| tombstones.0 && merge::marks_removed(r);
    let is_tombstone = |r: &Row| tombstones.1 && merge::marks_removed(r);
    let mut c = CollectionChange {
        name: name.to_string(),
        ..CollectionChange::default()
    };
    for (id, old) in &b {
        let now = a.get(id);
        if was_tombstone(old) {
            if !now.is_some_and(is_tombstone) {
                c.missing_tombstones.push(id.clone());
            }
            continue;
        }
        match now {
            None => c.missing.push(id.clone()),
            Some(n) if is_tombstone(n) => c.missing.push(id.clone()),
            Some(n) => {
                if KEEP.iter().any(|k| old.get(*k) != n.get(*k)) {
                    c.identity_changed.push(id.clone());
                } else if old != n {
                    c.changed += 1;
                }
            }
        }
    }
    c.added = a
        .keys()
        .filter(|id| !b.contains_key(*id))
        .cloned()
        .collect();
    let held = |rows: &[Row], tombstones: bool| -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for r in rows
            .iter()
            .filter(|r| !(tombstones && merge::marks_removed(r)))
        {
            for k in field_keys(r, tombstones) {
                *m.entry(k.clone()).or_default() += 1;
            }
        }
        m
    };
    let (then, now) = (held(before, tombstones.0), held(after, tombstones.1));
    let retired: BTreeSet<&str> = retire
        .iter()
        .filter(|r| r.collection == name)
        .map(|r| r.field.as_str())
        .collect();
    for f in &retired {
        c.retired
            .push((f.to_string(), then.get(*f).copied().unwrap_or(0)));
    }
    for (f, n) in &then {
        if !now.contains_key(f) && !retired.contains(f.as_str()) {
            c.dropped.push((f.clone(), *n));
        }
    }
    let rows = |n: usize| if n == 1 { "row" } else { "rows" };
    if !c.missing.is_empty() && !allow_removal {
        problems.push(format!(
            "{name}: {} {} at the earlier commit {} missing now; give --allow-removal if the migration removes {}",
            c.missing.len(),
            rows(c.missing.len()),
            if c.missing.len() == 1 { "is" } else { "are" },
            if c.missing.len() == 1 { "it" } else { "them" }
        ));
    }
    if !c.added.is_empty() {
        problems.push(format!(
            "{name}: {} {} or tombstones the earlier commit lacks; a migration adds none",
            c.added.len(),
            rows(c.added.len())
        ));
    }
    if !c.missing_tombstones.is_empty() {
        problems.push(format!(
            "{name}: {} {} at the earlier commit missing now; a migration keeps every tombstone",
            c.missing_tombstones.len(),
            if c.missing_tombstones.len() == 1 {
                "tombstone"
            } else {
                "tombstones"
            }
        ));
    }
    if !c.identity_changed.is_empty() {
        problems.push(format!(
            "{name}: {} {} with a changed author_id, author_name, created_at or source_url",
            c.identity_changed.len(),
            rows(c.identity_changed.len())
        ));
    }
    for (f, n) in &c.dropped {
        problems.push(format!(
            "{name}.{f}: held a value in {n} {} at the earlier commit and in none now; give --retire {name}.{f} if the migration drops it",
            rows(*n)
        ));
    }
    c
}

fn read_rows_at(git: &Git, commit: &str, path: &str) -> Result<Vec<Row>, String> {
    match git.file_at(commit, path, json::LIMITS.max_bytes as u64)? {
        None => Ok(Vec::new()),
        Some(bytes) => {
            let text =
                String::from_utf8(bytes).map_err(|_| format!("{path} at {commit}: not UTF-8"))?;
            merge::read_rows(&text).map_err(|e| format!("{path} at {commit}: {e}"))
        }
    }
}

/// `check --migrated-from REV`: compare the rows and the schema marker at
/// commit `REV` of the checkout that holds the rows with the working files.
/// It writes nothing. The working files' own problems are left to
/// [`site::check`], which the caller runs as well.
pub fn check_migration(site: &Site, git: &Git, m: &Migration) -> Result<MigrationReport, String> {
    // A site with `data` keeps its rows, marker and history in the data
    // checkout; the manifest stays in the site's.
    let (git, _) = site.rows_git(git, None);
    let git = &git;
    let commit = git.commit_at(m.rev)?;
    let top = git.toplevel()?;
    let data = site.data_dir()?;
    let data_rel = relative(&top, &data)?;
    let marker_rel = relative(&top, &marker_path(site))?;
    let mut report = MigrationReport {
        commit: commit.clone(),
        ..MigrationReport::default()
    };
    report.from = schema_at(site, git, &commit, &marker_rel, m.rev)?;
    report.to = stored_schema(site)?;
    // The manifest at REV, when the checkout holds it there, says how the
    // rows at REV were written; otherwise the current one does. A data
    // checkout never holds the manifest.
    let manifest_rel = match &site.data {
        Some(_) => None,
        None => Some(relative(&top, &site.dir.join(site::MANIFEST))?),
    };
    let earlier_bytes = match &manifest_rel {
        Some(rel) => git.file_at(&commit, rel, json::LIMITS.max_bytes as u64)?,
        None => None,
    };
    let manifest_rel = manifest_rel.unwrap_or_default();
    let earlier = match earlier_bytes {
        None => None,
        Some(b) => {
            let v = json::parse_bytes(&b, json::LIMITS)
                .map_err(|e| format!("{manifest_rel} at {}: {e}", m.rev))?;
            Some(
                crate::manifest::parse(&v)
                    .map_err(|errs| format!("{manifest_rel} at {}: {}", m.rev, errs.join("; ")))?,
            )
        }
    };
    if report.to != report.from + 1 {
        report.problems.push(format!(
            "the rows went from schema {} to schema {}; a migration raises the schema by one",
            report.from, report.to
        ));
    }
    for r in m.retire {
        if !site.manifest.collections.contains_key(&r.collection) {
            report.problems.push(format!(
                "--retire {}.{}: no collection {} in the manifest",
                r.collection,
                r.field,
                quoted(&r.collection)
            ));
        }
    }
    // Every collection that has a rows file at REV or in the manifest now.
    let mut names: BTreeSet<String> = site.manifest.collections.keys().cloned().collect();
    let prefix = format!("{data_rel}/");
    for e in git.entries_at(&commit, &prefix)? {
        let Some(file) = e.path.strip_prefix(&prefix) else {
            continue;
        };
        if let Some(stem) = file.strip_suffix(".jsonl")
            && valid_name(stem)
        {
            names.insert(stem.to_string());
        }
    }
    for name in names {
        let before = read_rows_at(git, &commit, &format!("{prefix}{name}.jsonl"))?;
        let after = if site.manifest.collections.contains_key(&name) {
            site.load_rows(&name)?.0
        } else {
            let p = data.join(format!("{name}.jsonl"));
            if fs::symlink_metadata(&p).is_ok() {
                site::read_rows_file(&p)?.0
            } else {
                Vec::new()
            }
        };
        if before.is_empty() && after.is_empty() {
            continue;
        }
        // A collection a manifest lacks is read as one with tombstones, as
        // every collection without a field named removed is.
        let has = |m: &Manifest| m.collections.get(&name).is_none_or(|c| c.has_tombstones());
        let tombstones = (
            has(earlier.as_ref().unwrap_or(&site.manifest)),
            has(&site.manifest),
        );
        let c = compare(
            &name,
            tombstones,
            &before,
            &after,
            m.retire,
            m.allow_removal,
            &mut report.problems,
        );
        report.collections.push(c);
    }
    Ok(report)
}
