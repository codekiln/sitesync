//! A copy's record: `<site>/records/<copy>.json`, the address, host id and
//! digest of what the host holds, and the commit it was published from.
//!
//! The keys are fixed. A record holds no time (the commit dates the publish),
//! no reader data and no credential, so a scheduled job may commit it.

use crate::json::{self, Value};
use crate::manifest::valid_name;
use crate::protocol::{obj, valid_address, valid_digest, valid_host_id};
use crate::site::{Site, quoted};
use std::fs;
use std::path::{Path, PathBuf};

/// The keys a record holds, all of them required.
pub const KEYS: [&str; 7] = [
    "v", "site", "copy", "address", "host_id", "digest", "commit",
];

/// The key a record of a site with `data` adds: the data checkout's
/// commit the copy was published from.
pub const DATA_COMMIT: &str = "data_commit";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub site: String,
    pub copy: String,
    pub address: String,
    pub host_id: String,
    pub digest: String,
    pub commit: String,
    /// For a site with `data`, the data checkout's commit.
    pub data_commit: Option<String>,
}

/// 40 lowercase hexadecimal digits.
pub fn valid_commit(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Record {
    pub fn to_value(&self) -> Value {
        let mut v = obj([
            ("v", Value::Int(1)),
            ("site", Value::Str(self.site.clone())),
            ("copy", Value::Str(self.copy.clone())),
            ("address", Value::Str(self.address.clone())),
            ("host_id", Value::Str(self.host_id.clone())),
            ("digest", Value::Str(self.digest.clone())),
            ("commit", Value::Str(self.commit.clone())),
        ]);
        if let (Some(d), Value::Obj(o)) = (&self.data_commit, &mut v) {
            o.insert(DATA_COMMIT.into(), Value::Str(d.clone()));
        }
        v
    }

    /// Read a record value, refusing any key outside [`KEYS`] and any value
    /// outside its pattern.
    pub fn from_value(v: &Value) -> Result<Record, String> {
        let Value::Obj(o) = v else {
            return Err("not an object".into());
        };
        if let Some(k) = o
            .keys()
            .find(|k| !KEYS.contains(&k.as_str()) && k.as_str() != DATA_COMMIT)
        {
            return Err(format!("unknown key {}", quoted(k)));
        }
        if let Some(k) = KEYS.iter().find(|k| !o.contains_key(**k)) {
            return Err(format!("no {k}"));
        }
        if o["v"] != Value::Int(1) {
            return Err("v is not 1".into());
        }
        let s = |k: &str| match &o[k] {
            Value::Str(s) => Ok(s.clone()),
            _ => Err(format!("{k} is not text")),
        };
        let r = Record {
            site: s("site")?,
            copy: s("copy")?,
            address: s("address")?,
            host_id: s("host_id")?,
            digest: s("digest")?,
            commit: s("commit")?,
            data_commit: match o.get(DATA_COMMIT) {
                None => None,
                Some(_) => Some(s(DATA_COMMIT)?),
            },
        };
        if !valid_name(&r.site) || !valid_name(&r.copy) {
            return Err("site or copy is not a name".into());
        }
        if !valid_address(&r.address) {
            return Err("address is not a plain https URL".into());
        }
        if !valid_host_id(&r.host_id) {
            return Err("host_id is not [A-Za-z0-9._:-]{1,200}".into());
        }
        if !valid_digest(&r.digest) {
            return Err("digest is not a sha256 digest".into());
        }
        if !valid_commit(&r.commit) {
            return Err("commit is not 40 hexadecimal digits".into());
        }
        if let Some(d) = &r.data_commit
            && !valid_commit(d)
        {
            return Err("data_commit is not 40 hexadecimal digits".into());
        }
        Ok(r)
    }
}

fn not_a_link(p: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(p) {
        Err(_) => Ok(false),
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{}: is a symbolic link; refusing", p.display()))
        }
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => Err(format!("{}: not a folder", p.display())),
    }
}

/// The site's `records` folder, or `records` in the state folder when the
/// site has one. It may be missing; it may not be a link.
pub fn records_dir(site: &Site) -> Result<PathBuf, String> {
    let d = match &site.state {
        Some(state) => state.join("records"),
        None => site.dir.join("records"),
    };
    not_a_link(&d)?;
    Ok(d)
}

/// The path of a copy's record.
pub fn record_path(site: &Site, copy: &str) -> Result<PathBuf, String> {
    if !valid_name(copy) {
        return Err(format!("{}: not a copy name", quoted(copy)));
    }
    Ok(records_dir(site)?.join(format!("{copy}.json")))
}

/// Read a copy's record, or `None` when it has none. The record must name
/// this site and this copy.
pub fn read(site: &Site, copy: &str) -> Result<Option<Record>, String> {
    let p = record_path(site, copy)?;
    let meta = match fs::symlink_metadata(&p) {
        Err(_) => return Ok(None),
        Ok(m) => m,
    };
    if !meta.is_file() {
        return Err(format!("{}: not a regular file", p.display()));
    }
    if meta.len() > 64 * 1024 {
        return Err(format!("{}: larger than 64 KiB", p.display()));
    }
    let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v = json::parse_bytes(&bytes, json::LIMITS).map_err(|e| format!("{}: {e}", p.display()))?;
    let r = Record::from_value(&v).map_err(|e| format!("{}: {e}", p.display()))?;
    if r.data_commit.is_some() && !site.private() {
        return Err(format!(
            "{}: holds data_commit, but the site keeps its rows in its own data/ folder",
            p.display()
        ));
    }
    if r.site != site.manifest.site || r.copy != copy {
        return Err(format!(
            "{}: names site {} and copy {}, not {} and {}",
            p.display(),
            quoted(&r.site),
            quoted(&r.copy),
            quoted(&site.manifest.site),
            quoted(copy)
        ));
    }
    Ok(Some(r))
}

/// Every problem with the site's records, for `check`. A site with no
/// `records` folder has none.
pub fn check(site: &Site) -> Result<Vec<String>, String> {
    let d = records_dir(site)?;
    let mut problems = Vec::new();
    let Ok(entries) = fs::read_dir(&d) else {
        return Ok(problems);
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for n in names {
        let copy = n.strip_suffix(".json").unwrap_or("");
        if !site.manifest.copies.iter().any(|c| c == copy) {
            problems.push(format!(
                "{}: not the record of a copy in the manifest",
                d.join(&n).display()
            ));
            continue;
        }
        if let Err(e) = read(site, copy) {
            problems.push(e);
        }
    }
    Ok(problems)
}

/// The text a record file holds.
pub fn text(r: &Record) -> String {
    let mut s = json::to_string(&r.to_value());
    s.push('\n');
    s
}

/// Write a copy's record through a temporary file and a rename. Returns
/// false when the file already holds this record.
pub fn write(site: &Site, r: &Record) -> Result<bool, String> {
    let d = records_dir(site)?;
    let p = record_path(site, &r.copy)?;
    let body = text(r);
    if fs::read_to_string(&p).ok().as_deref() == Some(body.as_str()) {
        return Ok(false);
    }
    if !d.exists() {
        fs::create_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    if let Ok(m) = fs::symlink_metadata(&p)
        && !m.is_file()
    {
        return Err(format!("{}: not a regular file", p.display()));
    }
    crate::site::write_new_then_rename(&d.join(format!(".{}.json.tmp", r.copy)), &p, &body)?;
    Ok(true)
}
