//! Choosing and starting a host adapter.
//!
//! The user's adapters file, outside the repository, maps each copy to the
//! absolute path of its adapter and gives the exact environment it runs
//! with. The repository can change what is published, never what runs.
//! Each request starts the adapter once: one request line on its input, its
//! answer read from its output until it exits.

use crate::json::{self, Value};
use crate::manifest::{GIT_ORIGIN, valid_name};
use crate::protocol::{self, valid_tool};
use crate::site::quoted;
use crate::text::printable;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// The default time limit of one request.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);
/// The most bytes of an adapter's standard error the core keeps.
pub const MAX_STDERR: usize = 64 * 1024;
/// The working folder every adapter starts in: fixed, and outside any
/// checkout.
pub const WORK_DIR: &str = "/";

/// One adapter entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub program: PathBuf,
    pub env: BTreeMap<String, String>,
    pub read_tools: Vec<String>,
    /// Tools an adapter may ask for only in a publish during apply.
    pub write_tools: Vec<String>,
    /// Tools an adapter may ask for only in a restore during apply.
    pub restore_tools: Vec<String>,
}

/// The adapters file, read and checked.
#[derive(Debug, Clone)]
pub struct Adapters {
    pub path: PathBuf,
    entries: BTreeMap<String, Entry>,
    /// Store programs, by store name or `<site folder>#<store>`.
    stores: BTreeMap<String, Entry>,
    /// The environment `git` runs with, when the file gives one.
    pub git_env: Option<BTreeMap<String, String>>,
}

/// Where the adapters file is: `--adapters`, then
/// `$XDG_CONFIG_HOME/sitesync/adapters.json`, then
/// `~/.config/sitesync/adapters.json`. The caller passes the two
/// environment values; the SDK reads no environment variable.
pub fn locate(
    flag: Option<&Path>,
    xdg_config_home: Option<&str>,
    home: Option<&str>,
) -> Option<PathBuf> {
    if let Some(f) = flag {
        return Some(f.to_path_buf());
    }
    if let Some(x) = xdg_config_home.filter(|x| x.starts_with('/')) {
        return Some(Path::new(x).join("sitesync").join("adapters.json"));
    }
    home.filter(|h| h.starts_with('/')).map(|h| {
        Path::new(h)
            .join(".config")
            .join("sitesync")
            .join("adapters.json")
    })
}

/// Refuse a path that is relative, has `.` or `..` in it, passes through a
/// symbolic link, lies inside the working tree, or that a user other than
/// its owner can write, and the same for the folder that holds it.
pub fn check_trusted(p: &Path, what: &str, worktree: &Path) -> Result<(), String> {
    let real = trusted_path(p, what, worktree)?;
    let shown = p.display();
    let meta = fs::metadata(&real).map_err(|e| format!("{what} {shown}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{what} {shown}: not a regular file"));
    }
    writable_by_others(&real, what)?;
    if let Some(parent) = real.parent() {
        writable_by_others(parent, &format!("the folder of {what}"))?;
    }
    Ok(())
}

/// Refuse a folder that is relative, has `.` or `..` in it, passes through
/// a symbolic link, lies inside the working tree, or that a user other than
/// its owner can write.
pub fn check_trusted_dir(p: &Path, what: &str, worktree: &Path) -> Result<(), String> {
    let real = trusted_path(p, what, worktree)?;
    let shown = p.display();
    let meta = fs::metadata(&real).map_err(|e| format!("{what} {shown}: {e}"))?;
    if !meta.is_dir() {
        return Err(format!("{what} {shown}: not a folder"));
    }
    writable_by_others(&real, what)
}

/// The checks `check_trusted` and `check_trusted_dir` share; the path,
/// which has no link in it.
fn trusted_path(p: &Path, what: &str, worktree: &Path) -> Result<PathBuf, String> {
    let shown = p.display();
    if !p.is_absolute() {
        return Err(format!("{what} {shown}: not an absolute path"));
    }
    if p.components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err(format!("{what} {shown}: holds . or .."));
    }
    let real = fs::canonicalize(p).map_err(|e| format!("{what} {shown}: {e}"))?;
    if real != p {
        return Err(format!(
            "{what} {shown}: passes through a symbolic link (it is {})",
            real.display()
        ));
    }
    if let Ok(tree) = fs::canonicalize(worktree)
        && real.starts_with(&tree)
    {
        return Err(format!(
            "{what} {shown}: inside the working tree {}; it must live outside the repository",
            tree.display()
        ));
    }
    Ok(real)
}

#[cfg(unix)]
fn writable_by_others(p: &Path, what: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(p)
        .map_err(|e| format!("{what} {}: {e}", p.display()))?
        .permissions()
        .mode();
    if mode & 0o022 != 0 {
        return Err(format!(
            "{what} {}: users other than its owner can write it (mode {:o})",
            p.display(),
            mode & 0o7777
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn writable_by_others(p: &Path, what: &str) -> Result<(), String> {
    Err(format!(
        "{what} {}: adapters run only on Unix, where the core can check who may write a file",
        p.display()
    ))
}

fn strings(v: Option<&Value>, at: &str) -> Result<Vec<String>, String> {
    match v {
        None => Ok(Vec::new()),
        Some(Value::Arr(a)) => a
            .iter()
            .map(|x| match x {
                Value::Str(s) if valid_tool(s) => Ok(s.clone()),
                _ => Err(format!("{at}: holds something other than a tool name")),
            })
            .collect(),
        _ => Err(format!("{at}: not a list")),
    }
}

fn env(v: Option<&Value>, at: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(Value::Obj(o)) = v else {
        return Err(format!("{at}: expected an object of names and values"));
    };
    let mut out = BTreeMap::new();
    for (k, x) in o {
        let good_name = !k.is_empty()
            && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !k.as_bytes()[0].is_ascii_digit();
        match x {
            Value::Str(s) if good_name && !s.contains('\0') => {
                out.insert(k.clone(), s.clone());
            }
            _ => {
                return Err(format!(
                    "{at}: {} is not a name with a text value",
                    quoted(k)
                ));
            }
        }
    }
    Ok(out)
}

/// Whether an environment name looks like it holds a credential: it
/// contains `KEY`, `SECRET`, `TOKEN` or `PASSWORD` in any letter case.
pub fn credential_name(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    ["KEY", "SECRET", "TOKEN", "PASSWORD"]
        .iter()
        .any(|w| up.contains(w))
}

/// Read the `stores` object: each entry has `program` and `env` under the
/// rules an adapter's have, and no `env` name that looks like it holds a
/// credential. A store's key reaches its program only from a launcher the
/// entry names as its program, never from this file.
fn store_entries(
    list: &BTreeMap<String, Value>,
    shown: &str,
    worktree: &Path,
) -> Result<BTreeMap<String, Entry>, String> {
    let mut out = BTreeMap::new();
    for (key, ev) in list {
        let at = format!("{shown}: stores.{}", quoted(key));
        let store = match key.rsplit_once('#') {
            Some((dir, store)) if dir.starts_with('/') => store,
            Some(_) => return Err(format!("{at}: a site folder before # must be absolute")),
            None => key.as_str(),
        };
        if !valid_name(store) {
            return Err(format!("{at}: not a store name"));
        }
        let e = only(ev, &at, &["program", "env"])?;
        let program = match e.get("program") {
            Some(Value::Str(p)) => PathBuf::from(p),
            _ => return Err(format!("{at}: program must be an absolute path")),
        };
        check_trusted(&program, "the store program", worktree).map_err(|m| format!("{at}: {m}"))?;
        let env = env(e.get("env"), &format!("{at}.env"))?;
        if let Some(name) = env.keys().find(|k| credential_name(k)) {
            return Err(format!(
                "{at}.env: {} looks like it holds a credential; a store's key must come from a launcher program, never from the adapters file",
                quoted(name)
            ));
        }
        out.insert(
            key.clone(),
            Entry {
                program,
                env,
                read_tools: Vec::new(),
                write_tools: Vec::new(),
                restore_tools: Vec::new(),
            },
        );
    }
    Ok(out)
}

fn only<'a>(
    v: &'a Value,
    at: &str,
    allowed: &[&str],
) -> Result<&'a BTreeMap<String, Value>, String> {
    let Value::Obj(o) = v else {
        return Err(format!("{at}: expected an object"));
    };
    if let Some(k) = o.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!("{at}: unknown key {}", quoted(k)));
    }
    Ok(o)
}

impl Adapters {
    /// Read and check the adapters file. `worktree` is the top of the site's
    /// checkout; the file and every program must lie outside it.
    pub fn load(path: &Path, worktree: &Path) -> Result<Adapters, String> {
        check_trusted(path, "the adapters file", worktree)?;
        let shown = path.display();
        let bytes = fs::read(path).map_err(|e| format!("{shown}: {e}"))?;
        let v = json::parse_bytes(&bytes, json::LIMITS).map_err(|e| format!("{shown}: {e}"))?;
        let top = only(&v, &shown.to_string(), &["v", "adapters", "git", "stores"])?;
        if top.get("v") != Some(&Value::Int(1)) {
            return Err(format!("{shown}: v must be 1"));
        }
        let git_env = match top.get("git") {
            None => None,
            Some(g) => {
                let g = only(g, &format!("{shown}: git"), &["env"])?;
                Some(env(g.get("env"), &format!("{shown}: git.env"))?)
            }
        };
        let Some(Value::Obj(list)) = top.get("adapters") else {
            return Err(format!("{shown}: adapters must be an object"));
        };
        let mut entries = BTreeMap::new();
        for (key, ev) in list {
            let at = format!("{shown}: adapters.{}", quoted(key));
            let copy = match key.rsplit_once('#') {
                Some((dir, copy)) if dir.starts_with('/') => copy,
                Some(_) => return Err(format!("{at}: a site folder before # must be absolute")),
                None => key.as_str(),
            };
            if !valid_name(copy) || copy == GIT_ORIGIN {
                return Err(format!("{at}: not a copy name"));
            }
            let e = only(ev, &at, &["program", "env", "tools"])?;
            let program = match e.get("program") {
                Some(Value::Str(p)) => PathBuf::from(p),
                _ => return Err(format!("{at}: program must be an absolute path")),
            };
            check_trusted(&program, "the adapter program", worktree)
                .map_err(|m| format!("{at}: {m}"))?;
            let (read_tools, write_tools, restore_tools) = match e.get("tools") {
                None => (Vec::new(), Vec::new(), Vec::new()),
                Some(t) => {
                    let t = only(t, &format!("{at}.tools"), &["read", "write", "restore"])?;
                    let read = strings(t.get("read"), &format!("{at}.tools.read"))?;
                    let write = strings(t.get("write"), &format!("{at}.tools.write"))?;
                    let restore = strings(t.get("restore"), &format!("{at}.tools.restore"))?;
                    // A tool in two lists would pass under the looser rule of
                    // either list, so the stricter rule would never apply.
                    let lists = [("read", &read), ("write", &write), ("restore", &restore)];
                    for (i, (a, la)) in lists.iter().enumerate() {
                        for (b, lb) in &lists[i + 1..] {
                            if let Some(both) = la.iter().find(|x| lb.contains(x)) {
                                return Err(format!(
                                    "{at}.tools: {} is in both {a} and {b}; list a tool once",
                                    quoted(both)
                                ));
                            }
                        }
                    }
                    (read, write, restore)
                }
            };
            entries.insert(
                key.clone(),
                Entry {
                    program,
                    env: env(e.get("env"), &format!("{at}.env"))?,
                    read_tools,
                    write_tools,
                    restore_tools,
                },
            );
        }
        let stores = match top.get("stores") {
            None => BTreeMap::new(),
            Some(Value::Obj(list)) => store_entries(list, &shown.to_string(), worktree)?,
            Some(_) => return Err(format!("{shown}: stores must be an object")),
        };
        Ok(Adapters {
            path: path.to_path_buf(),
            entries,
            stores,
            git_env,
        })
    }

    /// The store program of `store` for the site in `site_dir`, an absolute
    /// path: `<site_dir>#<store>` first, then `<store>`.
    pub fn store(&self, site_dir: &Path, store: &str) -> Option<&Entry> {
        let key = format!("{}#{store}", site_dir.display());
        self.stores.get(&key).or_else(|| self.stores.get(store))
    }

    /// The adapter of `copy` for the site in `site_dir`, an absolute path:
    /// `<site_dir>#<copy>` first, then `<copy>`.
    pub fn entry(&self, site_dir: &Path, copy: &str) -> Option<&Entry> {
        let key = format!("{}#{copy}", site_dir.display());
        self.entries.get(&key).or_else(|| self.entries.get(copy))
    }
}

/// What came back from one run of an adapter.
#[derive(Debug)]
pub struct Output {
    pub stdout: Vec<u8>,
    /// Standard error, at most [`MAX_STDERR`] bytes, made printable.
    pub stderr: String,
}

fn read_capped(mut r: impl Read, cap: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut over = false;
    let mut buf = [0u8; 64 * 1024];
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = cap.saturating_sub(kept.len());
                if n > room {
                    over = true;
                }
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
        }
    }
    (kept, over)
}

/// Start the adapter, write `request` as one line, and read its answer.
/// The program runs with no shell and no arguments, in [`WORK_DIR`], with
/// exactly the entry's environment. Both output pipes are drained on their
/// own threads. An adapter that runs past `timeout` is killed, and its
/// reader threads are left behind so a child that still holds a pipe cannot
/// hold up the core.
pub fn run(entry: &Entry, request: &Value, timeout: Duration) -> Result<Output, String> {
    let mut line = json::to_string(request);
    line.push('\n');
    let mut child = Command::new(&entry.program)
        .env_clear()
        .envs(&entry.env)
        .current_dir(WORK_DIR)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: cannot start: {e}", entry.program.display()))?;
    let mut stdin = child.stdin.take().expect("piped");
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    // The request is written on its own thread, so an adapter that never
    // reads its input cannot block the core; dropping the pipe closes it.
    std::thread::spawn(move || {
        let _ = stdin.write_all(line.as_bytes());
    });
    let (otx, orx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = otx.send(read_capped(stdout, protocol::MAX_OUTPUT));
    });
    let (etx, erx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = etx.send(read_capped(stderr, MAX_STDERR));
    });
    // The time limit reads the monotonic clock. This is the one place the
    // core measures time: it bounds how long an adapter may run, and nothing
    // the core writes depends on it.
    let start = std::time::Instant::now();
    let left = |start: std::time::Instant| timeout.saturating_sub(start.elapsed());
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => return Err(format!("{}: {e}", entry.program.display())),
        }
        if left(start).is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "{}: no answer within {} seconds; stopped it",
                entry.program.display(),
                timeout.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let gone = || {
        format!(
            "{}: exited, but something it started still holds its output open past the time limit",
            entry.program.display()
        )
    };
    let (stdout, out_over) = orx.recv_timeout(left(start)).map_err(|_| gone())?;
    let (err_bytes, _) = erx.recv_timeout(left(start)).map_err(|_| gone())?;
    let stderr = printable(&String::from_utf8_lossy(&err_bytes));
    if !status.success() {
        let code = status
            .code()
            .map_or("a signal".to_string(), |c| c.to_string());
        return Err(format!(
            "{}: exited with {code}{}",
            entry.program.display(),
            if stderr.is_empty() {
                String::new()
            } else {
                format!("\n{stderr}")
            }
        ));
    }
    if out_over {
        return Err(format!(
            "{}: wrote more than {} bytes",
            entry.program.display(),
            protocol::MAX_OUTPUT
        ));
    }
    Ok(Output { stdout, stderr })
}
