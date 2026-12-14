//! Asking an adapter, and the agent step.
//!
//! [`Ctx::ask`] sends one request to a copy's adapter and checks the answer.
//! When the adapter needs tool calls that only an AI agent's session can
//! make, the core checks each call against the adapter's allowlist, writes a
//! work order under `<site>/.sitesync/work/<id>/`, keeps the order's hash in
//! `<site>/.sitesync/orders/<id>`, and stops. The agent saves each call's raw
//! output with `sitesync result`, and `sitesync resume` sends the results
//! back to the adapter and continues the command that stopped.

use crate::adapter::{self, Adapters, Entry};
use crate::digest::{hex, sha256};
use crate::json::{self, Limits, Value};
use crate::protocol::{self, Answer, Call, Describe, MAX_RESULT, MAX_ROUNDS, Op, obj};
use crate::site::{Site, quoted, write_new_then_rename};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Why a command stopped before it finished.
#[derive(Debug)]
pub enum Stop {
    /// An error; the CLI prints it and exits 2.
    Failed(String),
    /// An agent must make tool calls; the CLI prints them and exits 4.
    Agent { dir: PathBuf, calls: Vec<Call> },
}

impl From<String> for Stop {
    fn from(e: String) -> Stop {
        Stop::Failed(e)
    }
}

/// One call's saved result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallResult {
    pub ok: bool,
    pub output: String,
}

/// One finished agent round: the calls and their results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub calls: Vec<Call>,
    pub results: Vec<CallResult>,
}

impl Round {
    fn to_value(&self) -> Value {
        obj([
            (
                "calls",
                Value::Arr(self.calls.iter().map(Call::to_value).collect()),
            ),
            (
                "results",
                Value::Arr(
                    self.results
                        .iter()
                        .map(|r| {
                            obj([
                                ("ok", Value::Bool(r.ok)),
                                ("output", Value::Str(r.output.clone())),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
    fn from_value(v: &Value) -> Result<Round, String> {
        let bad = || "a round in the order is malformed".to_string();
        let Value::Obj(o) = v else { return Err(bad()) };
        let (Some(Value::Arr(c)), Some(Value::Arr(r))) = (o.get("calls"), o.get("results")) else {
            return Err(bad());
        };
        let calls = c
            .iter()
            .map(Call::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let results = r
            .iter()
            .map(|x| match x {
                Value::Obj(x) => match (x.get("ok"), x.get("output")) {
                    (Some(Value::Bool(ok)), Some(Value::Str(out))) => Ok(CallResult {
                        ok: *ok,
                        output: out.clone(),
                    }),
                    _ => Err(bad()),
                },
                _ => Err(bad()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Round { calls, results })
    }
}

/// A request that stopped for the agent, handed back to its command by
/// `resume` with the round's results added.
#[derive(Debug, Clone)]
pub struct Pending {
    pub copy: String,
    pub request: Value,
    pub rounds: Vec<Round>,
    pub progress: Value,
}

/// An adapter's reply to one request: an answer, or calls for an agent.
#[derive(Debug)]
pub enum Reply {
    Answer(Answer),
    Needs(Vec<Call>),
}

/// What a command needs to talk to the adapters of one site.
pub struct Ctx<'a> {
    pub site: &'a Site,
    /// The site folder, absolute and without links.
    pub site_dir: PathBuf,
    pub adapters: &'a Adapters,
    pub timeout: Duration,
    described: BTreeMap<String, Describe>,
}

impl<'a> Ctx<'a> {
    pub fn new(
        site: &'a Site,
        adapters: &'a Adapters,
        timeout: Duration,
    ) -> Result<Ctx<'a>, String> {
        let site_dir =
            fs::canonicalize(&site.dir).map_err(|e| format!("{}: {e}", site.dir.display()))?;
        Ok(Ctx {
            site,
            site_dir,
            adapters,
            timeout,
            described: BTreeMap::new(),
        })
    }

    pub fn entry(&self, copy: &str) -> Result<&'a Entry, String> {
        self.adapters.entry(&self.site_dir, copy).ok_or_else(|| {
            format!(
                "no adapter for copy {} in {}",
                quoted(copy),
                self.adapters.path.display()
            )
        })
    }

    fn exchange(&self, copy: &str, op: Op, request: &Value) -> Result<Answer, String> {
        let entry = self.entry(copy)?;
        let out = adapter::run(entry, request, self.timeout).map_err(|e| format!("{copy}: {e}"))?;
        let answer = protocol::read_answer(op, &out.stdout).map_err(|e| {
            let mut m = format!("{copy}: {}: {e}", entry.program.display());
            if !out.stderr.is_empty() {
                m.push('\n');
                m.push_str(&out.stderr);
            }
            m
        })?;
        match answer {
            Answer::Failed(e) => Err(format!("{copy}: the adapter answered: {e}")),
            a => Ok(a),
        }
    }

    /// Ask a copy's adapter to describe itself, once per command, and check
    /// that it speaks a version this core speaks.
    pub fn describe(&mut self, copy: &str) -> Result<Describe, String> {
        if let Some(d) = self.described.get(copy) {
            return Ok(d.clone());
        }
        let req = obj([("v", Value::Int(1)), ("op", Value::Str("describe".into()))]);
        let Answer::Describe(d) = self.exchange(copy, Op::Describe, &req)? else {
            unreachable!("read_answer gives a describe answer for describe")
        };
        if d.version().is_none() {
            return Err(format!(
                "{copy}: the adapter speaks protocol versions {:?}; this sitesync speaks {:?}",
                d.versions,
                protocol::VERSIONS
            ));
        }
        self.described.insert(copy.to_string(), d.clone());
        Ok(d)
    }

    /// Send one request, with the agent rounds so far. `writes` says whether
    /// the adapter may ask for its write tools: only a publish during apply.
    pub fn ask(
        &mut self,
        copy: &str,
        request: &Value,
        rounds: &[Round],
        writes: bool,
    ) -> Result<Reply, String> {
        let d = self.describe(copy)?;
        let op = op_of(request)?;
        let mut req = request.clone();
        if !rounds.is_empty()
            && let Value::Obj(o) = &mut req
        {
            o.insert(
                "rounds".into(),
                Value::Arr(rounds.iter().map(Round::to_value).collect()),
            );
        }
        match self.exchange(copy, op, &req)? {
            Answer::Needs(calls) => {
                if !d.agent {
                    return Err(format!(
                        "{copy}: the adapter asked for an agent, but its describe answer says it needs none"
                    ));
                }
                if rounds.len() >= MAX_ROUNDS {
                    return Err(format!(
                        "{copy}: the adapter asked for more than {MAX_ROUNDS} agent rounds for one request"
                    ));
                }
                check_calls(self.entry(copy)?, op, writes, &calls)?;
                Ok(Reply::Needs(calls))
            }
            a => Ok(Reply::Answer(a)),
        }
    }

    /// Send a request, and when the adapter needs an agent, write the work
    /// order and stop. `progress` is what the command needs to continue.
    #[allow(clippy::too_many_arguments)]
    pub fn ask_or_stop(
        &mut self,
        command: &str,
        copy: &str,
        request: &Value,
        rounds: &[Round],
        writes: bool,
        progress: impl FnOnce() -> Value,
        files: &[(String, Vec<u8>)],
    ) -> Result<Answer, Stop> {
        match self.ask(copy, request, rounds, writes)? {
            Reply::Answer(a) => Ok(a),
            Reply::Needs(calls) => {
                let entry = self.entry(copy)?;
                let writes = calls
                    .iter()
                    .map(|c| entry.write_tools.contains(&c.tool))
                    .collect();
                let order = Order {
                    id: random_id(),
                    site_dir: self.site_dir.clone(),
                    copy: copy.to_string(),
                    command: command.to_string(),
                    request: request.clone(),
                    rounds: rounds.to_vec(),
                    calls: calls.clone(),
                    writes,
                    progress: progress(),
                    files: BTreeMap::new(),
                };
                let dir = write_order(self.site, order, files)?;
                Err(Stop::Agent { dir, calls })
            }
        }
    }
}

fn op_of(request: &Value) -> Result<Op, String> {
    match request {
        Value::Obj(o) => match o.get("op") {
            Some(Value::Str(s)) => Op::from_name(s).ok_or_else(|| format!("unknown op {s}")),
            _ => Err("a request has no op".into()),
        },
        _ => Err("a request is not an object".into()),
    }
}

/// Check calls against the adapter's allowlist: a read tool is allowed in
/// every request, a write tool only in a publish during apply.
pub fn check_calls(entry: &Entry, op: Op, writes: bool, calls: &[Call]) -> Result<(), String> {
    for c in calls {
        let tool = quoted(&c.tool);
        if entry.read_tools.contains(&c.tool) {
            continue;
        }
        if entry.write_tools.contains(&c.tool) {
            if op == Op::Publish && writes {
                continue;
            }
            return Err(format!(
                "the adapter asked for the write tool {tool} in a {} request; write tools are allowed only in a publish during apply",
                op.name()
            ));
        }
        return Err(format!(
            "the adapter asked for the tool {tool}, which is not in its allowlist in the adapters file"
        ));
    }
    Ok(())
}

fn random_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut seed = Vec::new();
    for i in 0..4u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i);
        seed.extend_from_slice(&h.finish().to_le_bytes());
    }
    hex(&sha256(&seed))[..32].to_string()
}

fn valid_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn real_dir(p: &Path) -> Result<(), String> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{}: is a symbolic link; refusing", p.display()))
        }
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(format!("{}: not a folder", p.display())),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// `<site>/.sitesync/`, made if missing, with a `.gitignore` that tells git
/// to ignore all of it. It may not be a symbolic link.
pub fn state_dir(site: &Site) -> Result<PathBuf, String> {
    let d = site.dir.join(".sitesync");
    if fs::symlink_metadata(&d).is_err() {
        fs::create_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    real_dir(&d)?;
    let ignore = d.join(".gitignore");
    if fs::symlink_metadata(&ignore).is_err() {
        fs::write(&ignore, "*\n").map_err(|e| format!("{}: {e}", ignore.display()))?;
    }
    Ok(d)
}

/// A folder under the state folder, made if missing; not a link.
pub fn state_sub(site: &Site, name: &str) -> Result<PathBuf, String> {
    let d = state_dir(site)?.join(name);
    if fs::symlink_metadata(&d).is_err() {
        fs::create_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    real_dir(&d)?;
    Ok(d)
}

/// A work order.
#[derive(Debug, Clone)]
pub struct Order {
    pub id: String,
    pub site_dir: PathBuf,
    pub copy: String,
    pub command: String,
    pub request: Value,
    pub rounds: Vec<Round>,
    pub calls: Vec<Call>,
    /// For each call, whether its tool is a write tool.
    pub writes: Vec<bool>,
    pub progress: Value,
    /// Extra files in the order's folder and their digests.
    pub files: BTreeMap<String, String>,
}

impl Order {
    fn to_value(&self) -> Value {
        obj([
            ("v", Value::Int(1)),
            ("id", Value::Str(self.id.clone())),
            ("site", Value::Str(self.site_dir.display().to_string())),
            ("copy", Value::Str(self.copy.clone())),
            ("command", Value::Str(self.command.clone())),
            ("round", Value::Int(self.rounds.len() as i64 + 1)),
            ("request", self.request.clone()),
            (
                "rounds",
                Value::Arr(self.rounds.iter().map(Round::to_value).collect()),
            ),
            (
                "calls",
                Value::Arr(self.calls.iter().map(Call::to_value).collect()),
            ),
            (
                "writes",
                Value::Arr(self.writes.iter().map(|w| Value::Bool(*w)).collect()),
            ),
            ("progress", self.progress.clone()),
            (
                "files",
                Value::Obj(
                    self.files
                        .iter()
                        .map(|(k, v)| (k.clone(), Value::Str(v.clone())))
                        .collect(),
                ),
            ),
        ])
    }

    fn from_value(v: &Value) -> Result<Order, String> {
        let bad = |k: &str| format!("the order's {k} is malformed");
        let Value::Obj(o) = v else {
            return Err(bad("text"));
        };
        let s = |k: &str| match o.get(k) {
            Some(Value::Str(s)) => Ok(s.clone()),
            _ => Err(bad(k)),
        };
        let arr = |k: &str| match o.get(k) {
            Some(Value::Arr(a)) => Ok(a.clone()),
            _ => Err(bad(k)),
        };
        let files = match o.get("files") {
            Some(Value::Obj(f)) => f
                .iter()
                .map(|(k, v)| match v {
                    Value::Str(d) => Ok((k.clone(), d.clone())),
                    _ => Err(bad("files")),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err(bad("files")),
        };
        Ok(Order {
            id: s("id")?,
            site_dir: PathBuf::from(s("site")?),
            copy: s("copy")?,
            command: s("command")?,
            request: o.get("request").cloned().ok_or_else(|| bad("request"))?,
            rounds: arr("rounds")?
                .iter()
                .map(Round::from_value)
                .collect::<Result<_, _>>()?,
            calls: arr("calls")?
                .iter()
                .map(Call::from_value)
                .collect::<Result<_, _>>()?,
            writes: arr("writes")?
                .iter()
                .map(|w| match w {
                    Value::Bool(b) => Ok(*b),
                    _ => Err(bad("writes")),
                })
                .collect::<Result<_, _>>()?,
            progress: o.get("progress").cloned().ok_or_else(|| bad("progress"))?,
            files,
        })
    }
}

const ORDER_LIMITS: Limits = Limits {
    max_bytes: 1 << 30,
    max_depth: 64,
    max_values: 50_000_000,
};

fn write_order(
    site: &Site,
    mut order: Order,
    files: &[(String, Vec<u8>)],
) -> Result<PathBuf, String> {
    let work = state_sub(site, "work")?;
    let orders = state_sub(site, "orders")?;
    let dir = work.join(&order.id);
    fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    fs::create_dir(dir.join("results")).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, bytes) in files {
        fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
        order
            .files
            .insert(name.clone(), format!("sha256:{}", hex(&sha256(bytes))));
    }
    let mut text = json::to_string(&order.to_value());
    text.push('\n');
    fs::write(dir.join("order.json"), &text).map_err(|e| format!("{}: {e}", dir.display()))?;
    let hash = format!("sha256:{}\n", hex(&sha256(text.as_bytes())));
    write_new_then_rename(
        &orders.join(format!(".{}.tmp", order.id)),
        &orders.join(&order.id),
        &hash,
    )?;
    Ok(fs::canonicalize(&dir).unwrap_or(dir))
}

/// The site folder that holds a work order's folder
/// (`<site>/.sitesync/work/<id>`), and the order's id.
pub fn order_site(dir: &Path) -> Result<(PathBuf, String), String> {
    let real = fs::canonicalize(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let id = real
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| valid_id(n))
        .ok_or_else(|| format!("{}: not a work order folder", dir.display()))?
        .to_string();
    let work = real.parent().filter(|p| p.ends_with(".sitesync/work"));
    let site = work
        .and_then(Path::parent)
        .and_then(Path::parent)
        .ok_or_else(|| format!("{}: not under <site>/.sitesync/work/", dir.display()))?;
    Ok((site.to_path_buf(), id))
}

/// A work order, read and checked against the hash the core kept.
pub struct Loaded {
    pub dir: PathBuf,
    pub order: Order,
}

/// Read a work order and check it against its hash.
pub fn load_order(site: &Site, dir: &Path) -> Result<Loaded, String> {
    let (site_dir, id) = order_site(dir)?;
    let here = fs::canonicalize(&site.dir).map_err(|e| format!("{}: {e}", site.dir.display()))?;
    if site_dir != here {
        return Err(format!("{}: not a work order of this site", dir.display()));
    }
    let state = state_dir(site)?;
    let dir = state.join("work").join(&id);
    real_dir(&state.join("work"))?;
    real_dir(&dir)?;
    let hash_path = state.join("orders").join(&id);
    let kept = fs::read_to_string(&hash_path).map_err(|_| {
        format!(
            "{}: the core keeps no hash for this order; it was finished already or was not written by sitesync",
            dir.display()
        )
    })?;
    let path = dir.join("order.json");
    if fs::symlink_metadata(&path)
        .map(|m| !m.is_file())
        .unwrap_or(true)
    {
        return Err(format!("{}: not a regular file", path.display()));
    }
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if format!("sha256:{}\n", hex(&sha256(&bytes))) != kept {
        return Err(format!(
            "{}: the order changed after sitesync wrote it; refusing it",
            path.display()
        ));
    }
    let v =
        json::parse_bytes(&bytes, ORDER_LIMITS).map_err(|e| format!("{}: {e}", path.display()))?;
    let order = Order::from_value(&v)?;
    if order.id != id || order.site_dir != here {
        return Err(format!("{}: names another order or site", path.display()));
    }
    Ok(Loaded { dir, order })
}

impl Loaded {
    /// One of the order's extra files, checked against its digest.
    pub fn file(&self, name: &str) -> Result<Vec<u8>, String> {
        let want = self
            .order
            .files
            .get(name)
            .ok_or_else(|| format!("the order has no file {name}"))?;
        let p = self.dir.join(name);
        if fs::symlink_metadata(&p)
            .map(|m| !m.is_file())
            .unwrap_or(true)
        {
            return Err(format!("{}: not a regular file", p.display()));
        }
        let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if &format!("sha256:{}", hex(&sha256(&bytes))) != want {
            return Err(format!("{}: changed after sitesync wrote it", p.display()));
        }
        Ok(bytes)
    }

    fn result_path(&self, n: usize, failed: bool) -> PathBuf {
        self.dir
            .join("results")
            .join(format!("{n}.{}", if failed { "failed" } else { "ok" }))
    }

    /// The saved results, in call order, or the numbers of the calls that
    /// have none.
    pub fn results(&self) -> Result<Result<Vec<CallResult>, Vec<usize>>, String> {
        let mut out = Vec::new();
        let mut missing = Vec::new();
        for n in 1..=self.order.calls.len() {
            let (okp, failp) = (self.result_path(n, false), self.result_path(n, true));
            let (p, ok) = match (
                fs::symlink_metadata(&okp).is_ok(),
                fs::symlink_metadata(&failp).is_ok(),
            ) {
                (true, false) => (okp, true),
                (false, true) => (failp, false),
                (false, false) => {
                    missing.push(n);
                    continue;
                }
                (true, true) => return Err(format!("call {n} has two results")),
            };
            let meta = fs::symlink_metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            if !meta.is_file() {
                return Err(format!("{}: not a regular file", p.display()));
            }
            if meta.len() > MAX_RESULT as u64 {
                return Err(format!("{}: larger than {MAX_RESULT} bytes", p.display()));
            }
            let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let output =
                String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8 text", p.display()))?;
            out.push(CallResult { ok, output });
        }
        Ok(if missing.is_empty() {
            Ok(out)
        } else {
            Err(missing)
        })
    }

    /// Mark the order finished: its hash is removed, so it cannot be
    /// resumed twice.
    pub fn finish(&self, site: &Site) -> Result<(), String> {
        let p = state_dir(site)?.join("orders").join(&self.order.id);
        fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))
    }
}

/// Save the raw output of call `n` (counted from 1) of a work order, once.
pub fn save_result(
    site: &Site,
    dir: &Path,
    n: usize,
    bytes: &[u8],
    failed: bool,
) -> Result<PathBuf, String> {
    let l = load_order(site, dir)?;
    if n == 0 || n > l.order.calls.len() {
        return Err(format!(
            "the order has calls 1 to {}; there is no call {n}",
            l.order.calls.len()
        ));
    }
    if bytes.len() > MAX_RESULT {
        return Err(format!("the result is larger than {MAX_RESULT} bytes"));
    }
    if std::str::from_utf8(bytes).is_err() {
        return Err("the result is not UTF-8 text".into());
    }
    let results = l.dir.join("results");
    real_dir(&results)?;
    for f in [false, true] {
        if fs::symlink_metadata(l.result_path(n, f)).is_ok() {
            return Err(format!(
                "call {n} already has a result; a result is saved once"
            ));
        }
    }
    let p = l.result_path(n, failed);
    {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .map_err(|e| format!("{}: {e}", p.display()))?;
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(p)
}

/// What `resume` found in a work order.
pub enum Resumed {
    /// Every result is saved: the request goes on with this round added.
    Ready(Pending),
    /// A write call has no result. The command asks the adapter for
    /// `status` before anything is written again.
    WriteMissing { copy: String, progress: Value },
}

/// Load a work order for `resume`: check its hash, check its calls against
/// the allowlist again, and read its results.
pub fn resume(site: &Site, adapters: &Adapters, dir: &Path) -> Result<(Loaded, Resumed), String> {
    let l = load_order(site, dir)?;
    let o = &l.order;
    let writes = o.command == "apply";
    let entry = adapters.entry(&o.site_dir, &o.copy).ok_or_else(|| {
        format!(
            "no adapter for copy {} in {}",
            quoted(&o.copy),
            adapters.path.display()
        )
    })?;
    let op = op_of(&o.request)?;
    check_calls(entry, op, writes, &o.calls)?;
    for prev in &o.rounds {
        check_calls(entry, op, writes, &prev.calls)?;
    }
    let results = l.results()?;
    let state = match results {
        Ok(results) => {
            let mut rounds = o.rounds.clone();
            rounds.push(Round {
                calls: o.calls.clone(),
                results,
            });
            Resumed::Ready(Pending {
                copy: o.copy.clone(),
                request: o.request.clone(),
                rounds,
                progress: o.progress.clone(),
            })
        }
        Err(missing) => {
            if missing.iter().any(|n| {
                o.writes.get(n - 1) == Some(&true)
                    || !entry.read_tools.contains(&o.calls[n - 1].tool)
            }) {
                Resumed::WriteMissing {
                    copy: o.copy.clone(),
                    progress: o.progress.clone(),
                }
            } else {
                let list: Vec<String> = missing.iter().map(|n| n.to_string()).collect();
                return Err(format!(
                    "{}: calls {} have no saved result; make only those calls and save each with sitesync result",
                    l.dir.display(),
                    list.join(", ")
                ));
            }
        }
    };
    Ok((l, state))
}
