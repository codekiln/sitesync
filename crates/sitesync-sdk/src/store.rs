//! Talking to a store program: the requests and the checks on every answer.
//!
//! A site whose manifest names a `media` store keeps its uploads in that
//! store, under the names its rows hold, `<sha256>.<ext>`. The user's
//! adapters file chooses the program that serves the store and its
//! environment, as it does for an adapter. The core starts the program once
//! per request, writes one JSON line on its input and reads JSON lines back:
//!
//! | Request | Answer |
//! | --- | --- |
//! | `describe` | `{"ok":true,"versions":[1]}` |
//! | `stat` with `names` | one `{"object":{"name":…}}` per held name, then `{"ok":true}` |
//! | `list` with `cursor` | object lines, then `{"ok":true,"cursor":…}`, or `{"ok":true}` at the end |
//! | `put` with `dir` and `names` | `{"ok":true,"stored":N}` |
//! | `get` with `dir` and `names` | `{"ok":true}`, after writing `dir/<name>` for each held name |
//!
//! A failed request answers `{"ok":false,"error":…}`. No request removes or
//! renames an object, and no answer has a key that could hold an address,
//! so a signed link cannot reach git, a plan or the terminal. A store cannot
//! ask for an agent step. The core trusts a file a store returned only by
//! hashing it; nothing a store says about an object's content is proof.

use crate::adapter::{self, Adapters, Entry};
use crate::json::{self, Value};
use crate::manifest::{Manifest, valid_name};
use crate::merge::upload_name;
use crate::protocol::{MAX_CURSOR, MAX_ERROR, MAX_LINE, MAX_PAGES, obj};
use crate::site::{Site, quoted};
use crate::text::printable;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The store protocol versions the core speaks.
pub const VERSIONS: [i64; 1] = [1];
/// The most names one `stat`, `put` or `get` request carries.
pub const MAX_NAMES: usize = 1000;

/// One store program, ready to take requests for one site's store.
pub struct Store<'a> {
    entry: &'a Entry,
    site: String,
    name: String,
    timeout: Duration,
    /// The extensions an object's name may end with: those the manifest's
    /// `image` and `file` fields allow.
    exts: Vec<&'static str>,
    described: bool,
    /// For a site with `data`, `<state>/errors/`: what the program writes
    /// is saved there and not printed, since it can quote a private row.
    errors: Option<PathBuf>,
}

/// Every extension the manifest's upload fields allow.
pub fn extensions(m: &Manifest) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for col in m.collections.values() {
        for (_, f) in &col.fields {
            for e in f.ty.extensions() {
                if !out.contains(&e) {
                    out.push(e);
                }
            }
        }
    }
    out.sort();
    out
}

/// The store entry the site's manifest needs, or why there is none. A
/// command that needs a store calls this before it starts any program.
pub fn entry_for<'a>(
    site: &Site,
    site_dir: &Path,
    adapters: &'a Adapters,
) -> Result<&'a Entry, String> {
    let Some(media) = &site.manifest.media else {
        return Err(format!(
            "{}: the manifest names no media store",
            site.manifest.site
        ));
    };
    adapters.store(site_dir, &media.store).ok_or_else(|| {
        format!(
            "{}: no entry for store {} under stores; add one before running a command that needs it",
            adapters.path.display(),
            quoted(&media.store)
        )
    })
}

impl<'a> Store<'a> {
    /// The store of `site`, served by `entry`.
    pub fn new(site: &Site, entry: &'a Entry, timeout: Duration) -> Result<Store<'a>, String> {
        let Some(media) = &site.manifest.media else {
            return Err(format!(
                "{}: the manifest names no media store",
                site.manifest.site
            ));
        };
        Ok(Store {
            entry,
            site: site.manifest.site.clone(),
            name: media.store.clone(),
            timeout,
            exts: extensions(&site.manifest),
            described: false,
            errors: if site.private() {
                site.need_state("a store request")?;
                Some(crate::agent::state_sub(site, "errors")?)
            } else {
                None
            },
        })
    }

    /// The store's name, from the manifest.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether `name` is an object name the manifest allows.
    pub fn valid_object(&self, name: &str) -> bool {
        upload_name(name, &self.exts)
    }

    fn who(&self) -> String {
        format!("store {}", self.name)
    }

    fn request(&self, op: &str, extra: Vec<(&str, Value)>) -> Value {
        let mut o = BTreeMap::new();
        o.insert("v".to_string(), Value::Int(1));
        o.insert("op".to_string(), Value::Str(op.into()));
        o.insert("site".to_string(), Value::Str(self.site.clone()));
        o.insert("store".to_string(), Value::Str(self.name.clone()));
        for (k, v) in extra {
            o.insert(k.to_string(), v);
        }
        Value::Obj(o)
    }

    /// Run one request and return its object lines and its last line.
    fn send(&mut self, op: &str, req: &Value) -> Result<Answer, String> {
        if !self.described {
            self.describe()?;
        }
        self.run(op, req)
    }

    fn run(&self, op: &str, req: &Value) -> Result<Answer, String> {
        let out = adapter::run(self.entry, req, self.timeout)
            .map_err(|e| self.failed(op, "it did not finish with an answer", e))?;
        read_answer(op, &out.stdout).map_err(|e| {
            let mut text = e;
            if self.errors.is_some() && !out.stderr.is_empty() {
                text.push('\n');
                text.push_str(&out.stderr);
            }
            self.failed(op, "its answer was refused", text)
        })
    }

    /// The message for a failed request. For a site with `data`, the text
    /// the program wrote is saved under the state folder and only the
    /// program's role, the request, how it failed and the file are named.
    fn failed(&self, op: &str, how: &str, text: String) -> String {
        let Some(dir) = &self.errors else {
            return format!("{}: {op}: {text}", self.who());
        };
        let role = format!("store-{}", self.name);
        match crate::agent::save_text_in(dir, &role, op, &text) {
            Ok(p) => format!(
                "{}: {op} failed ({how}); what the store program wrote is saved in {}",
                self.who(),
                p.display()
            ),
            Err(e) => format!(
                "{}: {op} failed ({how}); what it wrote could not be saved: {e}",
                self.who()
            ),
        }
    }

    /// `describe`: refuse a program that does not speak version 1.
    pub fn describe(&mut self) -> Result<(), String> {
        let req = obj([("v", Value::Int(1)), ("op", Value::Str("describe".into()))]);
        let a = self.run("describe", &req)?;
        let versions = match a.last.get("versions") {
            Some(Value::Arr(v)) if !v.is_empty() && v.len() <= 16 => v,
            _ => {
                return Err(format!(
                    "{}: describe: versions must be a list of 1 to 16 integers",
                    self.who()
                ));
            }
        };
        if !versions
            .iter()
            .any(|v| matches!(v, Value::Int(n) if VERSIONS.contains(n)))
        {
            return Err(format!(
                "{}: describe: the program speaks no store protocol version sitesync knows (it knows {})",
                self.who(),
                VERSIONS.map(|v| v.to_string()).join(", ")
            ));
        }
        self.described = true;
        Ok(())
    }

    fn check_names(&self, names: &[String]) -> Result<(), String> {
        if let Some(n) = names.iter().find(|n| !self.valid_object(n)) {
            return Err(format!(
                "{}: {} is not an object name this site allows",
                self.who(),
                quoted(n)
            ));
        }
        Ok(())
    }

    /// `stat`: the names among `names` that the store holds.
    pub fn stat(&mut self, names: &[String]) -> Result<BTreeSet<String>, String> {
        self.check_names(names)?;
        let mut held = BTreeSet::new();
        for chunk in names.chunks(MAX_NAMES) {
            let asked: BTreeSet<&str> = chunk.iter().map(String::as_str).collect();
            let req = self.request("stat", vec![("names", strs(chunk))]);
            let a = self.send("stat", &req)?;
            for n in a.objects {
                self.object_name(&n, "stat")?;
                if !asked.contains(n.as_str()) {
                    return Err(format!(
                        "{}: stat: the answer names {}, which the request did not ask for",
                        self.who(),
                        quoted(&n)
                    ));
                }
                held.insert(n);
            }
        }
        Ok(held)
    }

    fn object_name(&self, n: &str, op: &str) -> Result<(), String> {
        if self.valid_object(n) {
            Ok(())
        } else {
            Err(format!(
                "{}: {op}: the answer names {}, which is not an object name this site allows",
                self.who(),
                quoted(n)
            ))
        }
    }

    /// `list`: every object the store holds for the site, page by page.
    pub fn list(&mut self) -> Result<BTreeSet<String>, String> {
        let mut all = BTreeSet::new();
        let mut cursor: Option<String> = None;
        let mut seen = BTreeSet::new();
        for _ in 0..MAX_PAGES {
            let req = self.request(
                "list",
                vec![("cursor", cursor.clone().map_or(Value::Null, Value::Str))],
            );
            let a = self.send("list", &req)?;
            for n in a.objects {
                self.object_name(&n, "list")?;
                all.insert(n);
            }
            match a.last.get("cursor") {
                None | Some(Value::Null) => return Ok(all),
                Some(Value::Str(c))
                    if !c.is_empty()
                        && c.len() <= MAX_CURSOR
                        && c.bytes().all(|b| (0x20..0x7f).contains(&b)) =>
                {
                    if !seen.insert(c.clone()) {
                        return Err(format!(
                            "{}: list: the program returned the same cursor twice",
                            self.who()
                        ));
                    }
                    cursor = Some(c.clone());
                }
                Some(_) => {
                    return Err(format!(
                        "{}: list: cursor must be printable text of 1 to {MAX_CURSOR} bytes",
                        self.who()
                    ));
                }
            }
        }
        Err(format!("{}: list: more than {MAX_PAGES} pages", self.who()))
    }

    /// `put`: store `dir/<name>` for each name. `dir` is a folder the core
    /// made that holds exactly those files, each checked against its name.
    pub fn put(&mut self, dir: &Path, names: &[String]) -> Result<(), String> {
        self.check_names(names)?;
        for chunk in names.chunks(MAX_NAMES) {
            let req = self.request(
                "put",
                vec![
                    ("dir", Value::Str(dir.display().to_string())),
                    ("names", strs(chunk)),
                ],
            );
            let a = self.send("put", &req)?;
            match a.last.get("stored") {
                Some(Value::Int(n)) if *n == chunk.len() as i64 => {}
                Some(Value::Int(n)) => {
                    return Err(format!(
                        "{}: put: the program says it stored {n} of {} files; treating the put as failed",
                        self.who(),
                        chunk.len()
                    ));
                }
                _ => {
                    return Err(format!(
                        "{}: put: the answer has no stored count",
                        self.who()
                    ));
                }
            }
        }
        Ok(())
    }

    /// `get`: ask the store to write `dir/<name>` for each name it holds.
    /// `dir` must be an empty folder the core made. Afterwards the folder is
    /// refused whole, and no file in it used, when it holds a symbolic link,
    /// an entry that is not a regular file, or a name that was not asked
    /// for. Returns the names it holds; the caller hashes each file.
    pub fn get(&mut self, dir: &Path, names: &[String]) -> Result<BTreeSet<String>, String> {
        self.check_names(names)?;
        for chunk in names.chunks(MAX_NAMES) {
            let req = self.request(
                "get",
                vec![
                    ("dir", Value::Str(dir.display().to_string())),
                    ("names", strs(chunk)),
                ],
            );
            self.send("get", &req)?;
        }
        let asked: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        let mut present = BTreeSet::new();
        for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
            let n = e.file_name().to_string_lossy().into_owned();
            let md = fs::symlink_metadata(e.path())
                .map_err(|x| format!("{}: {x}", e.path().display()))?;
            let what = if md.file_type().is_symlink() {
                Some("a symbolic link")
            } else if !md.is_file() {
                Some("an entry that is not a regular file")
            } else if !asked.contains(n.as_str()) {
                Some("a file that was not asked for")
            } else {
                None
            };
            if let Some(what) = what {
                return Err(format!(
                    "{}: get: the folder holds {what}, {}; no file from it is used",
                    self.who(),
                    quoted(&n)
                ));
            }
            present.insert(n);
        }
        Ok(present)
    }
}

fn strs(names: &[String]) -> Value {
    Value::Arr(names.iter().map(|n| Value::Str(n.clone())).collect())
}

/// A store program's answer: the object names it listed, and its last line.
#[derive(Debug)]
pub struct Answer {
    pub objects: Vec<String>,
    pub last: BTreeMap<String, Value>,
}

/// Whether a value holds the key `needs` at any depth: a request for an
/// agent step, which a store program may never make.
fn asks_agent(v: &Value) -> bool {
    match v {
        Value::Obj(o) => o.contains_key("needs") || o.values().any(asks_agent),
        Value::Arr(a) => a.iter().any(asks_agent),
        _ => false,
    }
}

/// Read a store program's answer to `op` strictly: JSON object lines, each
/// within [`MAX_LINE`], object lines only for `stat` and `list`, and a last
/// line with exactly the keys `op` defines.
pub fn read_answer(op: &str, out: &[u8]) -> Result<Answer, String> {
    let text = std::str::from_utf8(out).map_err(|_| "the answer is not UTF-8".to_string())?;
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.is_empty() {
        return Err("no answer".into());
    }
    let mut objects = Vec::new();
    let n = lines.len();
    for (i, line) in lines.iter().enumerate() {
        if line.len() > MAX_LINE {
            return Err(format!("a line is longer than {MAX_LINE} bytes"));
        }
        let v = json::parse(line, json::LIMITS).map_err(|e| format!("line {}: {e}", i + 1))?;
        if asks_agent(&v) {
            return Err("the answer asks for an agent step; a store program cannot".into());
        }
        let Value::Obj(o) = v else {
            return Err(format!("line {}: not an object", i + 1));
        };
        if i + 1 < n {
            if !matches!(op, "stat" | "list") {
                return Err(format!(
                    "line {}: a {op} answer is one line, {{\"ok\":…}}",
                    i + 1
                ));
            }
            objects.push(object_line(&o).map_err(|e| format!("line {}: {e}", i + 1))?);
            continue;
        }
        match o.get("ok") {
            Some(Value::Bool(false)) => {
                only(&o, &["ok", "error"])?;
                let e = match o.get("error") {
                    Some(Value::Str(e)) => {
                        printable(&e.chars().take(MAX_ERROR).collect::<String>())
                    }
                    _ => "no error text".into(),
                };
                return Err(format!("the program says it failed: {e}"));
            }
            Some(Value::Bool(true)) => {}
            _ => {
                return Err(format!(
                    "line {}: expected an object line or {{\"ok\":…}} as the last line",
                    i + 1
                ));
            }
        }
        let keys: &[&str] = match op {
            "describe" => &["ok", "versions"],
            "list" => &["ok", "cursor"],
            "put" => &["ok", "stored"],
            _ => &["ok"],
        };
        only(&o, keys)?;
        return Ok(Answer { objects, last: o });
    }
    unreachable!("the last line returns")
}

fn only(o: &BTreeMap<String, Value>, keys: &[&str]) -> Result<(), String> {
    match o.keys().find(|k| !keys.contains(&k.as_str())) {
        Some(k) => Err(format!("unknown key {}", quoted(k))),
        None => Ok(()),
    }
}

/// `{"object":{"name":N}}`, with an optional `size` the core never uses as
/// proof of anything.
fn object_line(o: &BTreeMap<String, Value>) -> Result<String, String> {
    only(o, &["object"])?;
    let Some(Value::Obj(x)) = o.get("object") else {
        return Err("expected {\"object\":{\"name\":…}}".into());
    };
    only(x, &["name", "size"])?;
    if let Some(s) = x.get("size")
        && !matches!(s, Value::Int(n) if *n >= 0)
    {
        return Err("size must be a whole number".into());
    }
    match x.get("name") {
        Some(Value::Str(n)) if n.len() <= 128 => Ok(n.clone()),
        _ => Err("object.name must be a name".into()),
    }
}

/// A new, empty folder under the state folder's `store` folder for one
/// `put` or `get`: `<state>/store/<what>-<n>`. The core chooses every name.
pub fn work_folder(site: &Site, what: &str) -> Result<PathBuf, String> {
    debug_assert!(valid_name(what));
    let base = crate::agent::state_sub(site, "store")?;
    for n in 1..10_000 {
        let d = base.join(format!("{what}-{n}"));
        match fs::create_dir(&d) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&d, fs::Permissions::from_mode(0o700))
                        .map_err(|e| format!("{}: {e}", d.display()))?;
                }
                return Ok(d);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", d.display())),
        }
    }
    Err(format!("{}: too many work folders", base.display()))
}

/// Remove a work folder the core made, and what is in it. A folder that a
/// symbolic link replaced is left alone.
pub fn remove_work_folder(d: &Path) {
    if fs::symlink_metadata(d).is_ok_and(|m| m.is_dir()) {
        let _ = fs::remove_dir_all(d);
    }
}
