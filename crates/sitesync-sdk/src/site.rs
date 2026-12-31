//! A site on disk: `<dir>/sitesync.json` and `<dir>/data/<collection>.jsonl`.
//!
//! `check` reads only the manifest, the rows files and the uploaded files in
//! `data/files/`; `pull` reads the manifest, the rows files and the input
//! file it is given, and writes only `data/<collection>.jsonl`,
//! through a temporary file and a rename. Every path is built from names
//! the manifest parser has already checked, and a symbolic link where a
//! folder or a rows file belongs is refused.

use crate::data_root::DataRoot;
use crate::files;
use crate::git::{Git, refuse_default_branch};
use crate::json::{self, Value};
use crate::manifest::{
    self, Ability, Access, Collection, Entry, GIT_ORIGIN, IMAGE_MAX_BYTES_CAP, Kind, Manifest,
    Reach, Type, valid_name,
};
use crate::merge::{self, Pull, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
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
    /// The state folder given with `--state`: it holds the records, plans,
    /// work orders and stage in place of `<dir>/records/` and
    /// `<dir>/.sitesync/`. Absolute and without links.
    pub state: Option<PathBuf>,
    /// The data root given with `--data`, for a site whose manifest says
    /// `data`. Its `data/` folder holds the rows in place of `<dir>/data/`.
    pub data: Option<DataRoot>,
    /// What a site with `data` may print about its rows.
    pub show: Show,
}

/// What the commands of a site with `data` print beyond counts: ids with
/// `--show-ids`, rows with `--show-rows`. A site without `data` prints
/// both, as it always has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Show {
    pub ids: bool,
    pub rows: bool,
}

/// The nearest folder at or above `p` that holds `.git`: the top of the git
/// working tree `p` lies in, if any.
pub fn worktree_of(p: &Path) -> Option<PathBuf> {
    let real = fs::canonicalize(p).ok()?;
    real.ancestors()
        .find(|a| fs::symlink_metadata(a.join(".git")).is_ok())
        .map(Path::to_path_buf)
}

/// Check a state folder, creating it with mode 700 when it is missing:
/// it must be absolute, without `.` or `..`, reached through no symbolic
/// link, outside the git working tree of `site_dir`, and writable only by
/// its owner.
pub fn check_state_dir(dir: &Path, site_dir: &Path) -> Result<PathBuf, String> {
    use std::path::Component;
    let shown = dir.display();
    if !dir.is_absolute() {
        return Err(format!("--state {shown}: not an absolute path"));
    }
    if dir
        .components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err(format!("--state {shown}: holds . or .."));
    }
    if fs::symlink_metadata(dir).is_err() {
        let mut b = fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(dir).map_err(|e| format!("--state {shown}: {e}"))?;
    }
    let real = fs::canonicalize(dir).map_err(|e| format!("--state {shown}: {e}"))?;
    if real != dir {
        return Err(format!(
            "--state {shown}: passes through a symbolic link (it is {})",
            real.display()
        ));
    }
    real_dir(&real).map_err(|e| format!("--state {e}"))?;
    let tree = worktree_of(site_dir)
        .unwrap_or_else(|| fs::canonicalize(site_dir).unwrap_or_else(|_| site_dir.to_path_buf()));
    if real.starts_with(&tree) {
        return Err(format!(
            "--state {shown}: inside the working tree {}; the state folder must live outside the repository",
            tree.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&real)
            .map_err(|e| format!("--state {shown}: {e}"))?
            .permissions()
            .mode();
        if mode & 0o022 != 0 {
            return Err(format!(
                "--state {shown}: users other than its owner can write it (mode {:o})",
                mode & 0o7777
            ));
        }
    }
    Ok(real)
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
            state: None,
            data: None,
            show: Show::default(),
        })
    }

    /// Keep the site's records, plans, work orders and stage in `dir`, a
    /// folder outside the working tree, after [`check_state_dir`]. For a
    /// site with `data`, the folder may not lie in the data checkout either.
    pub fn with_state(mut self, dir: Option<&Path>) -> Result<Site, String> {
        self.state = match dir {
            Some(d) => Some(check_state_dir(d, &self.dir)?),
            None => None,
        };
        self.refuse_state_in_data()?;
        Ok(self)
    }

    /// Read and write the rows in `dir`, the data root `--data` names, after
    /// [`DataRoot::open`]. A site whose manifest says `data` needs one, and
    /// a site without `data` takes none. `default_branch` is
    /// `--data-default-branch`.
    pub fn with_data(
        mut self,
        dir: Option<&Path>,
        default_branch: Option<&str>,
    ) -> Result<Site, String> {
        self.data = match (&self.manifest.data, dir) {
            (Some(d), Some(dir)) => Some(DataRoot::open(dir, &self.dir, &d.id, default_branch)?),
            (Some(_), None) => {
                return Err(format!(
                    "site {} keeps its rows in a data repository: give --data DIR, the folder in a checkout of it that holds sitesync-data.json",
                    quoted(&self.manifest.site)
                ));
            }
            (None, Some(dir)) => {
                return Err(format!(
                    "--data {}: site {} has no data in its manifest; its rows live in its own data/ folder",
                    dir.display(),
                    quoted(&self.manifest.site)
                ));
            }
            (None, None) => {
                if default_branch.is_some() {
                    return Err("--data-default-branch applies only with --data".into());
                }
                None
            }
        };
        self.refuse_state_in_data()?;
        Ok(self)
    }

    /// Print beyond counts what `show` allows.
    pub fn with_show(mut self, show: Show) -> Site {
        self.show = show;
        self
    }

    fn refuse_state_in_data(&self) -> Result<(), String> {
        if let (Some(state), Some(d)) = (&self.state, &self.data)
            && (state.starts_with(&d.top) || d.top.starts_with(state))
        {
            return Err(format!(
                "--state {}: inside the data checkout {}; the state folder must live outside both checkouts",
                state.display(),
                d.top.display()
            ));
        }
        if let (Some(state), Some(_)) = (&self.state, &self.data)
            && let Some(tree) = worktree_of(&self.dir)
            && tree.starts_with(state)
        {
            return Err(format!(
                "--state {}: holds the site's working tree {}; the state folder must live outside both checkouts",
                state.display(),
                tree.display()
            ));
        }
        Ok(())
    }

    /// Whether the site's rows are private: its manifest says `data`.
    pub fn private(&self) -> bool {
        self.manifest.data.is_some()
    }

    /// Whether a row's id may be printed.
    pub fn shows_ids(&self) -> bool {
        !self.private() || self.show.ids || self.show.rows
    }

    /// Whether a row's content may be printed.
    pub fn shows_rows(&self) -> bool {
        !self.private() || self.show.rows
    }

    /// Refuse a command of a site with `data` that runs without `--state`,
    /// since its work orders and plans can repeat a private row.
    pub fn need_state(&self, what: &str) -> Result<(), String> {
        if self.private() && self.state.is_none() {
            return Err(format!(
                "{what}: site {} keeps its rows in a data repository, so give --state DIR, a folder outside both checkouts",
                quoted(&self.manifest.site)
            ));
        }
        Ok(())
    }

    /// The folder that holds `data/`: the data root for a site with `data`,
    /// else the site folder.
    pub fn rows_root(&self) -> PathBuf {
        match &self.data {
            Some(d) => d.dir.clone(),
            None => self.dir.clone(),
        }
    }

    /// `git` in the checkout that holds the rows, with the default branch
    /// `pull` refuses there: for a site with `data`, the data checkout and
    /// `--data-default-branch`; else the site's checkout and `flag`.
    pub fn rows_git<'a>(&'a self, git: &Git, flag: Option<&'a str>) -> (Git, Option<&'a str>) {
        match &self.data {
            Some(d) => (d.git(git), d.default_branch.as_deref()),
            None => (git.clone(), flag),
        }
    }

    /// The site's `data` folder, or the data root's for a site with `data`.
    /// It may be missing; it may not be a link.
    pub fn data_dir(&self) -> Result<PathBuf, String> {
        if self.private() && self.data.is_none() {
            // Fail closed: a caller that did not give the data root must
            // not fall back to rows beside the code.
            return Err(format!(
                "site {} keeps its rows in a data repository: give --data DIR",
                quoted(&self.manifest.site)
            ));
        }
        let d = self.rows_root().join("data");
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
        read_rows_file(&p)
    }
}

/// The rows of a rows file, and its text. A symbolic link is refused.
pub fn read_rows_file(p: &Path) -> Result<(Vec<Row>, String), String> {
    let text =
        String::from_utf8(read_limited(p)?).map_err(|_| format!("{}: not UTF-8", p.display()))?;
    let rows = merge::read_rows(&text).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok((rows, text))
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

/// What a reader gets from a feature on one copy, in a word or two, with
/// the same words `access_text` uses for `link` and `none`.
pub fn entry_text(e: &Entry) -> String {
    match e {
        Entry::Use => "use".into(),
        Entry::Link { to, .. } => format!("link to {to}"),
        Entry::None { .. } => "none".into(),
    }
}

/// The largest instructions file of an `ai` feature.
pub const MAX_INSTRUCTIONS: u64 = 16 << 10;

/// The instructions file of an `ai` feature: `ai/<feature>.md`.
pub fn instructions_path(site: &Site, feature: &str) -> Result<PathBuf, String> {
    if !valid_name(feature) {
        return Err(format!("{}: not a feature name", quoted(feature)));
    }
    Ok(site.dir.join("ai").join(format!("{feature}.md")))
}

/// Check an `ai` feature's instructions: a regular file of at most 16 KiB
/// of UTF-8 text, not reached through a symbolic link.
fn check_instructions(site: &Site, feature: &str) -> Option<String> {
    let path = match instructions_path(site, feature) {
        Ok(p) => p,
        Err(e) => return Some(e),
    };
    let dir = site.dir.join("ai");
    if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Some(format!("{}: is a symbolic link; refusing", dir.display()));
    }
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(_) => {
            return Some(format!(
                "{feature}: needs ai, but its instructions {} do not exist",
                path.display()
            ));
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Some(format!(
            "{feature}: {} is not a regular file",
            path.display()
        ));
    }
    if meta.len() > MAX_INSTRUCTIONS {
        return Some(format!(
            "{feature}: {} is over {MAX_INSTRUCTIONS} bytes",
            path.display()
        ));
    }
    match fs::read(&path) {
        Ok(b) if std::str::from_utf8(&b).is_ok() => None,
        Ok(_) => Some(format!("{feature}: {} is not UTF-8 text", path.display())),
        Err(e) => Some(format!("{}: {e}", path.display())),
    }
}

/// One feature's line in a check report.
pub struct FeatureSummary {
    pub name: String,
    pub ability: Ability,
    /// For `connectors`, the server and its tools.
    pub connector: Option<(String, Vec<String>)>,
    pub on: Vec<(String, String)>,
}

/// One secret's line in a check report: its name and each copy's answer,
/// never its purpose or reasons.
pub struct SecretSummary {
    pub name: String,
    pub on: Vec<(String, String)>,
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
    pub features: Vec<FeatureSummary>,
    pub secrets: Vec<SecretSummary>,
    pub problems: Vec<String>,
}

fn row_str(r: &Row, k: &str) -> String {
    match r.get(k) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

/// The rows-and-files part of `check`: each collection's rows against the
/// manifest, rows files no collection declares, and the uploads `data/files/`
/// holds. It reads only the folder that holds `data/`, so `backup --verify`
/// runs it on a backup folder. Returns each collection's summary and every
/// problem found.
pub fn check_data(site: &Site) -> Result<(Vec<CollectionSummary>, Vec<String>), String> {
    let m = &site.manifest;
    let data = site.data_dir()?;
    let mut problems = Vec::new();
    let mut collections = Vec::new();
    let mut named = BTreeMap::new();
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
            check_rows(
                name,
                col,
                m,
                &list,
                &text,
                &path,
                &mut rows,
                &mut named,
                &mut problems,
                site.shows_ids(),
            );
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
    if m.media.is_some() {
        check_no_files(&data, &mut problems, site.shows_ids());
    } else {
        check_files(&data, &named, &mut problems, site.shows_ids());
    }
    Ok((collections, problems))
}

/// Check a site's rows against its manifest. The manifest itself was
/// checked when the site was opened.
pub fn check(site: &Site) -> Result<CheckReport, String> {
    let m = &site.manifest;
    let (collections, mut problems) = check_data(site)?;
    if site.data.is_some() {
        problems.extend(rows_beside_the_code(&site.dir));
    }
    let mut features = Vec::new();
    for (name, f) in &m.features {
        if f.ability() == Ability::Ai
            && let Some(p) = check_instructions(site, name)
        {
            problems.push(p);
        }
        features.push(FeatureSummary {
            name: name.clone(),
            ability: f.ability(),
            connector: f
                .connector()
                .map(|c| (c.server().to_string(), c.tools().to_vec())),
            on: f
                .on()
                .iter()
                .map(|(c, e)| (c.clone(), entry_text(e)))
                .collect(),
        });
    }
    let secrets = m
        .secrets
        .iter()
        .map(|(name, s)| SecretSummary {
            name: name.clone(),
            on: s
                .on()
                .iter()
                .map(|(c, a)| (c.clone(), a.text().to_string()))
                .collect(),
        })
        .collect();
    match crate::schema::mismatch(site) {
        Ok(None) => {}
        Ok(Some(why)) => problems.push(why),
        Err(e) => problems.push(e),
    }
    problems.extend(crate::record::check(site)?);
    Ok(CheckReport {
        site: m.site.clone(),
        copies: m.copies.clone(),
        collections,
        features,
        secrets,
        problems,
    })
}

/// For a site with `data`, report `<site>/data/` and each entry in it: the
/// rows of such a site live only in the data root.
fn rows_beside_the_code(site_dir: &Path) -> Vec<String> {
    let d = site_dir.join("data");
    if fs::symlink_metadata(&d).is_err() {
        return Vec::new();
    }
    let why = "the site keeps its rows in a data repository, so rows here are never read; move them into the data root";
    let mut names: Vec<String> = fs::read_dir(&d)
        .map(|es| {
            es.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    if names.is_empty() {
        return vec![format!("{}: {why}", d.display())];
    }
    names
        .iter()
        .map(|n| format!("{}/{}: {why}", d.display(), quoted(n)))
        .collect()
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
    named: &mut BTreeMap<String, usize>,
    problems: &mut Vec<String>,
    show_ids: bool,
) {
    let files = path.parent().unwrap_or(Path::new(".")).join("files");
    let mut seen = BTreeSet::new();
    let removed = merge::tombstoned(rows, col);
    let mut both = BTreeSet::new();
    for r in rows {
        let (id, host) = (row_str(r, "id"), row_str(r, "host"));
        // A row's id can hold text a reader chose: a site with `data`
        // names it only with --show-ids.
        let who = if show_ids {
            format!("row {}", quoted(&id))
        } else {
            "a row".to_string()
        };
        if merge::is_tombstone(r, col) {
            check_tombstone(name, r, &id, m, &mut seen, problems, show_ids);
            continue;
        }
        *per_host.entry(host.clone()).or_default() += 1;
        if removed.contains(&id) {
            if both.insert(id.clone()) {
                let shown = if show_ids {
                    format!("id {}", quoted(&id))
                } else {
                    "an id".to_string()
                };
                problems.push(format!(
                    "{name}: {shown} is held by both a tombstone and a row"
                ));
            }
            continue;
        }
        if !seen.insert(id.clone()) {
            problems.push(format!("{name}: {who} appears twice"));
        }
        if host != GIT_ORIGIN && !m.copies.contains(&host) {
            problems.push(format!(
                "{name}: {who} comes from {}, which is not a copy",
                if show_ids {
                    quoted(&host)
                } else {
                    "a host".into()
                }
            ));
        }
        let mut body = r.clone();
        for k in ["id", "host", "host_id"] {
            body.remove(k);
        }
        // An author id that breaks the rule gets its own report; `clean`
        // drops it, so the comparison below leaves it out.
        if let Some(a) = body.get("author_id")
            && !matches!(a, Value::Str(t) if merge::author_id(t))
        {
            problems.push(format!(
                "{name}: {who}: author_id is not 1 to 128 letters, digits, _ or -"
            ));
            body.remove("author_id");
        }
        match merge::clean(&body, col) {
            Ok(c) if c == body => {}
            Ok(_) => problems.push(format!(
                "{name}: {who} holds a key or value the manifest does not allow"
            )),
            Err(e) => problems.push(format!("{name}: {who}: {e}")),
        }
        // An image value in the file-name form must name a regular file in
        // `data/files/`; a value in any other form was reported above.
        for (f, field) in &col.fields {
            // A site with a media store keeps its files there; `media
            // check` compares the rows with the store.
            if m.media.is_some() {
                break;
            }
            if let (Type::Image { max_bytes }, Some(Value::Str(v))) = (&field.ty, r.get(f))
                && merge::image_name(v)
            {
                let cap = named.entry(v.clone()).or_insert(*max_bytes);
                *cap = (*cap).min(*max_bytes);
                let file = files.join(v);
                let regular = fs::symlink_metadata(&file).is_ok_and(|md| md.is_file());
                if !regular {
                    let shown = if show_ids {
                        file.display().to_string()
                    } else {
                        "a file".to_string()
                    };
                    problems.push(format!(
                        "{name}: {who}: {f} names {shown}, which is missing or not a regular file"
                    ));
                }
            }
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

/// Check one tombstone: exactly `id`, `host`, `host_id` and `"removed":
/// true`, from a copy, and once per id. A site with `data` names it only
/// with --show-ids.
fn check_tombstone(
    name: &str,
    r: &Row,
    id: &str,
    m: &Manifest,
    seen: &mut BTreeSet<String>,
    problems: &mut Vec<String>,
    show_ids: bool,
) {
    let which = if show_ids {
        format!("the tombstone for {}", quoted(id))
    } else {
        "a tombstone".to_string()
    };
    if let Some(k) = r
        .keys()
        .find(|k| !matches!(k.as_str(), "id" | "host" | "host_id" | manifest::REMOVED))
    {
        problems.push(format!(
            "{name}: {which} holds {}; a tombstone holds only id, host, host_id and removed",
            quoted(k)
        ));
    }
    let host = row_str(r, "host");
    if host != GIT_ORIGIN && !m.copies.contains(&host) {
        let from = if show_ids {
            quoted(&host)
        } else {
            "a host".to_string()
        };
        problems.push(format!("{name}: {which} names {from}, which is not a copy"));
    }
    if !seen.insert(format!("\0removed:{id}")) {
        problems.push(format!("{name}: {which} appears twice"));
    }
}

/// Report each entry in `data/files/` that breaks a rule an uploaded file is
/// written under, and each file no row names. `named` maps every file name a
/// row holds to the smallest `max_bytes` of the fields naming it. A file is
/// read only when it is a regular file within that cap, or within
/// [`IMAGE_MAX_BYTES_CAP`] when no row names it.
fn check_files(
    data: &Path,
    named: &BTreeMap<String, usize>,
    problems: &mut Vec<String>,
    show_ids: bool,
) {
    let dir = data.join("files");
    match fs::symlink_metadata(&dir) {
        Err(_) => return,
        Ok(md) if md.file_type().is_symlink() => {
            problems.push(format!("{}: is a symbolic link", dir.display()));
            return;
        }
        Ok(md) if !md.is_dir() => {
            problems.push(format!("{}: not a folder", dir.display()));
            return;
        }
        Ok(_) => {}
    }
    let mut entries: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(list) => list.flatten().map(|e| e.path()).collect(),
        Err(e) => {
            problems.push(format!("{}: {e}", dir.display()));
            return;
        }
    };
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // The name comes from the folder, so it is quoted: a name may hold
        // control characters.
        let shown = if show_ids {
            format!("{}/{}", dir.display(), quoted(&name))
        } else {
            format!("a file in {}", dir.display())
        };
        let md = match fs::symlink_metadata(&path) {
            Ok(md) => md,
            Err(e) => {
                problems.push(format!("{shown}: {e}"));
                continue;
            }
        };
        if md.file_type().is_symlink() {
            problems.push(format!("{shown}: is a symbolic link"));
            continue;
        }
        if !md.is_file() {
            problems.push(format!("{shown}: not a regular file"));
            continue;
        }
        if !files::is_file_name(&name) {
            problems.push(format!("{shown}: not a file named <sha256>.<ext>"));
            continue;
        }
        let (cap, allowed_by) = match named.get(&name) {
            Some(cap) => (*cap, "the fields naming it"),
            None => {
                problems.push(format!("{shown}: no row names this file"));
                (IMAGE_MAX_BYTES_CAP, "any image field")
            }
        };
        let too_large = format!("{shown}: larger than {cap} bytes, the most {allowed_by} allow");
        if md.len() > cap as u64 {
            problems.push(too_large);
            continue;
        }
        let mut bytes = Vec::new();
        let read =
            fs::File::open(&path).and_then(|f| f.take(cap as u64 + 1).read_to_end(&mut bytes));
        if let Err(e) = read {
            problems.push(format!("{shown}: {e}"));
            continue;
        }
        if bytes.len() > cap {
            problems.push(too_large);
            continue;
        }
        let (hash, ext) = name.split_once('.').unwrap_or_default();
        if files::sha256_hex(&bytes) != hash {
            problems.push(format!("{shown}: its bytes do not hash to its name"));
            continue;
        }
        match files::rebuild_image(&bytes) {
            Err(e) => problems.push(format!("{shown}: {e}")),
            Ok((kind, _)) if kind.extension() != ext => problems.push(format!(
                "{shown}: its bytes are {}, not .{ext}",
                kind.extension()
            )),
            Ok((_, rebuilt)) if rebuilt != bytes => problems.push(format!(
                "{shown}: cleaning would change it; it holds parts beyond what an image needs to display"
            )),
            Ok(_) => {}
        }
    }
}

/// For a site with a media store, report `data/files/` and every entry in
/// it: such a site keeps no upload in git.
fn check_no_files(data: &Path, problems: &mut Vec<String>, show_ids: bool) {
    let dir = data.join("files");
    let Ok(md) = fs::symlink_metadata(&dir) else {
        return;
    };
    if !md.is_dir() || md.file_type().is_symlink() {
        problems.push(format!(
            "{}: the site keeps its uploads in its media store, so no file belongs here",
            dir.display()
        ));
        return;
    }
    let mut names: Vec<String> = match fs::read_dir(&dir) {
        Ok(list) => list
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(e) => {
            problems.push(format!("{}: {e}", dir.display()));
            return;
        }
    };
    names.sort();
    for n in names {
        // A file's name is a row's value: a site with `data` names it only
        // with --show-ids.
        let shown = if show_ids {
            format!("{}/{}", dir.display(), quoted(&n))
        } else {
            format!("a file in {}", dir.display())
        };
        problems.push(format!(
            "{shown}: the site keeps its uploads in its media store; move it with sitesync media push --from {} and remove it from git",
            dir.display()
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
    /// The checkout's git, to refuse the default branch.
    pub git: &'a Git,
    /// `--default-branch`; otherwise `refs/remotes/origin/HEAD`.
    pub default_branch: Option<&'a str>,
    /// Pull into a rows file of a site with `data` that has uncommitted
    /// changes.
    pub allow_dirty: bool,
}

/// Refuse a pull on the default branch of the checkout that holds the
/// rows: the data checkout for a site with `data`, else the site's.
pub fn refuse_pull_on_default(site: &Site, git: &Git, flag: Option<&str>) -> Result<(), String> {
    let (rows_git, branch) = site.rows_git(git, flag);
    let what = if site.data.is_some() {
        "pull into the data checkout"
    } else {
        "pull"
    };
    refuse_default_branch(&rows_git, branch, what)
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
    /// Rows left out because git holds a tombstone for their id.
    pub left_out: usize,
    /// Rows skipped because a page of another schema wrote them, by schema.
    pub schema_skipped: BTreeMap<u64, usize>,
    /// Whether the read was everything the host holds of the collection.
    pub complete: bool,
    pub path: PathBuf,
    pub written: Option<usize>,
}

/// What a pull did, for a schedule that runs it with `--detailed-exitcode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullOutcome {
    /// A full copy of the host that changed no file in the data folder.
    Unchanged,
    /// A full copy of the host that changed at least one file.
    Changed,
    /// A read that was not complete, or a row skipped for its schema,
    /// whether or not other rows were written.
    Partial,
}

impl PullReport {
    /// Whether the pull changed the collection's rows file.
    pub fn changed(&self) -> bool {
        self.written.is_some()
    }

    /// The outcome of a pull from a rows file.
    pub fn outcome(&self) -> PullOutcome {
        if !self.complete || !self.schema_skipped.is_empty() {
            PullOutcome::Partial
        } else if self.changed() {
            PullOutcome::Changed
        } else {
            PullOutcome::Unchanged
        }
    }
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

/// Refuse a host that is not one of the site's copies.
pub fn check_host(m: &Manifest, host: &str) -> Result<(), String> {
    if host == GIT_ORIGIN {
        return Err("rows written in git are edited in git, not pulled".into());
    }
    if !m.copies.iter().any(|c| c == host) {
        return Err(format!(
            "{}: not one of the copies ({})",
            quoted(host),
            m.copies.join(", ")
        ));
    }
    Ok(())
}

/// A merged collection, checked and ready to write.
pub struct Prepared {
    pub report: PullReport,
    text: Option<String>,
    /// Every row of the collection after the merge.
    pub rows: Vec<Row>,
}

impl Prepared {
    /// Whether writing this collection changes its rows file.
    pub fn writes(&self) -> bool {
        self.text.is_some()
    }
}

/// Merge one host's rows of one collection in memory, keeping git's row
/// for every host id in `keep`. Nothing is written.
pub fn prepare(
    site: &Site,
    collection: &str,
    host: &str,
    input: &[Value],
    complete: bool,
    allow_removal: bool,
    keep: &BTreeSet<String>,
) -> Result<Prepared, String> {
    let m = &site.manifest;
    let col = m
        .collections
        .get(collection)
        .ok_or_else(|| format!("{}: not a collection in the manifest", quoted(collection)))?;
    let path = site.rows_path(collection)?;
    let (existing, old_text) = site.load_rows(collection)?;
    let out = merge::merge_keeping(
        existing,
        input,
        &Pull {
            col,
            host,
            complete,
            allow_removal,
        },
        keep,
    )
    .map_err(|e| format!("{collection}: {e}"))?;
    let by_id: BTreeMap<String, &Row> = out.rows.iter().map(|r| (row_str(r, "id"), r)).collect();
    let pick = |ids: &[String]| ids.iter().map(|id| by_id[id].clone()).collect();
    let new_text = merge::write_rows(&out.rows);
    let unchanged = new_text == old_text && path.exists();
    Ok(Prepared {
        report: PullReport {
            site: m.site.clone(),
            collection: collection.to_string(),
            host: host.to_string(),
            rows_in: input.len(),
            new: pick(&out.new),
            changed: pick(&out.changed),
            removed: out.removed.clone(),
            skipped: out.skipped.clone(),
            left_out: out.left_out.len(),
            schema_skipped: BTreeMap::new(),
            complete,
            path,
            written: if unchanged {
                None
            } else {
                Some(out.rows.len())
            },
        },
        text: if unchanged { None } else { Some(new_text) },
        rows: out.rows,
    })
}

/// Write `body` to `tmp`, a new file, then rename it over `path`.
pub fn write_new_then_rename(tmp: &Path, path: &Path, body: &str) -> Result<(), String> {
    use std::io::Write;
    if let Ok(m) = fs::symlink_metadata(tmp)
        && m.is_file()
    {
        // Left by a run that stopped before its rename.
        let _ = fs::remove_file(tmp);
    }
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(body.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Write every merged collection: all temporary files first, then all the
/// renames, so a failure while writing leaves every rows file as it was.
pub fn write_prepared(site: &Site, all: Vec<Prepared>) -> Result<Vec<PullReport>, String> {
    let data = site.data_dir()?;
    if all.iter().any(|p| p.text.is_some()) && !data.exists() {
        fs::create_dir(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    }
    let mut staged = Vec::new();
    for p in &all {
        if let Some(text) = &p.text {
            let tmp = data.join(format!(".{}.jsonl.tmp", p.report.collection));
            if let Ok(m) = fs::symlink_metadata(&tmp)
                && m.is_file()
            {
                let _ = fs::remove_file(&tmp);
            }
            use std::io::Write;
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|e| format!("{}: {e}", tmp.display()))?;
            f.write_all(text.as_bytes())
                .and_then(|_| f.sync_all())
                .map_err(|e| format!("{}: {e}", tmp.display()))?;
            staged.push((tmp, p.report.path.clone()));
        }
    }
    for (tmp, path) in staged {
        fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(all.into_iter().map(|p| p.report).collect())
}

/// Merge one host's rows from a file into `data/<collection>.jsonl`.
pub fn pull(site: &Site, p: &PullFrom) -> Result<PullReport, String> {
    site.need_state("pull")?;
    refuse_pull_on_default(site, p.git, p.default_branch)?;
    crate::schema::refuse_mismatch(site, "pull")?;
    let m = &site.manifest;
    check_host(m, p.host)?;
    let collection = collection_of(p)?;
    let Some(col) = m.collections.get(&collection) else {
        return Err(format!(
            "{}: not a collection in the manifest",
            quoted(&collection)
        ));
    };
    // A rows file carries no image bytes, so an image value in it could
    // only name a file without the checks a pull through an adapter makes.
    if col.has_upload() {
        return Err(format!(
            "{}: has an image or file field; images arrive only through an adapter, and files through an adapter or sitesync media import, so pull it without a rows file",
            quoted(&collection)
        ));
    }
    site.rows_path(&collection)?;
    let snap = crate::data_root::start_pull(
        site,
        p.git,
        std::slice::from_ref(&collection),
        p.allow_dirty,
    )?;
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
    let prepared = prepare(
        site,
        &collection,
        p.host,
        &input,
        p.complete || said_complete,
        p.allow_removal,
        &BTreeSet::new(),
    )
    .map_err(|e| {
        e.strip_prefix(&format!("{collection}: "))
            .unwrap_or(&e)
            .to_string()
    })?;
    let _lock = crate::data_root::before_write(site, p.git, snap.as_ref())?;
    let mut reports = write_prepared(site, vec![prepared])?;
    Ok(reports.remove(0))
}
