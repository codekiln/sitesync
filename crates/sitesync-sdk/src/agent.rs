//! Asking an adapter, and the agent step.
//!
//! [`Ctx::ask`] sends one request to a copy's adapter and checks the answer.
//! When the adapter needs tool calls that only an AI agent's session can
//! make, the core checks each call against the adapter's allowlist, writes a
//! work order under `<state>/work/<id>/`, keeps the order's hash in
//! `<state>/orders/<id>`, and stops. The state folder is `<site>/.sitesync/`,
//! or the folder given with `--state`. The agent saves each call's raw
//! output with `sitesync result`, and the program the order names
//! (`sitesync` or `sitesync-live`) sends the results back to the adapter and
//! continues the command that stopped.

use crate::adapter::{self, Adapters, Entry};
use crate::data_root::Snapshot;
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

/// The program that resumes a work order.
pub const CORE: &str = "sitesync";
/// The live harness, which resumes the orders written during its runs.
pub const LIVE: &str = "sitesync-live";

/// Who resumes a work order: the program, and for `sitesync-live` the run
/// or deploy the order belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct By {
    pub program: String,
    pub run: Option<String>,
}

impl By {
    /// Orders that `sitesync resume` continues.
    pub fn core() -> By {
        By {
            program: CORE.into(),
            run: None,
        }
    }
    /// Orders that `sitesync-live resume` continues, for run or deploy `run`.
    pub fn live(run: &str) -> By {
        By {
            program: LIVE.into(),
            run: Some(run.into()),
        }
    }
}

/// The tools of the claude-artifacts connector that an order may name; an
/// order of only these needs Claude Code.
pub const CLAUDE_CODE_TOOLS: &[&str] = &[
    "list_artifacts",
    "get_artifact",
    "list_files",
    "read_declaration",
    "db_list",
    "db_whoami",
    "publish_files",
    "declare_capabilities",
    "db_write",
    "delete_artifact",
];

/// The tools of the Sites plugin, and the `package_site` step, that an
/// order may name; an order of only these needs Codex.
pub const CODEX_TOOLS: &[&str] = &[
    "list_sites",
    "list_site_versions",
    "get_environment_variables",
    "get_deployment_status",
    "read_database_table_rows",
    "package_site",
    "update_environment_variables",
    "save_site_version",
    "deploy_site_version",
    "save_version_and_deploy_private",
];

/// One operation of the Claude artifact adapter, and the tool each of
/// Claude Code's tool sets makes it with. A call that names an operation
/// carries `args` of `{"connector": {…}, "builtin": {…}}`: the agent passes
/// `connector` to the claude-artifacts server's tool, or `builtin` to the
/// built-in tool, whichever its session has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaudeOp {
    pub name: &'static str,
    /// Whether the operation changes the artifact. A write operation is
    /// allowed only during apply, in a publish when the adapters file lists
    /// it under `write` and in a restore when it lists it under `restore`,
    /// and never when it lists it under `read`.
    pub write: bool,
    /// The claude-artifacts server's tool, if that set has one.
    pub connector: Option<&'static str>,
    /// The built-in tool and its `action`, if that set has one.
    pub builtin: Option<(&'static str, &'static str)>,
    /// The keys `builtin` may hold, `action` among them.
    pub builtin_keys: &'static [&'static str],
    /// The keys `builtin` must hold.
    pub builtin_required: &'static [&'static str],
}

/// The Claude artifact adapter's operations. `docs/adapters.md` and the
/// `sitesync-agent-step` skill show the same table.
pub const CLAUDE_OPS: &[ClaudeOp] = &[
    ClaudeOp {
        name: "find_artifact",
        write: false,
        connector: Some("list_artifacts"),
        builtin: Some(("Artifact", "list")),
        builtin_keys: &["action", "limit", "page_token"],
        builtin_required: &["action"],
    },
    ClaudeOp {
        name: "read_artifact",
        write: false,
        connector: Some("get_artifact"),
        builtin: Some(("Artifact", "read")),
        builtin_keys: &["action", "url"],
        builtin_required: &["action", "url"],
    },
    ClaudeOp {
        name: "list_artifact_files",
        write: false,
        connector: Some("list_files"),
        builtin: Some(("Artifact", "list")),
        builtin_keys: &["action", "scope", "url"],
        builtin_required: &["action", "scope", "url"],
    },
    ClaudeOp {
        name: "read_artifact_files",
        write: false,
        connector: None,
        builtin: Some(("Artifact", "read")),
        builtin_keys: &["action", "url", "paths"],
        builtin_required: &["action", "url", "paths"],
    },
    ClaudeOp {
        name: "read_artifact_declaration",
        write: false,
        connector: Some("read_declaration"),
        builtin: None,
        builtin_keys: &[],
        builtin_required: &[],
    },
    ClaudeOp {
        name: "list_rows",
        write: false,
        connector: Some("db_list"),
        builtin: Some(("ArtifactData", "list")),
        builtin_keys: &["action", "url", "collection", "query"],
        builtin_required: &["action", "url", "collection"],
    },
    ClaudeOp {
        name: "list_assets",
        write: false,
        connector: Some("list_assets"),
        builtin: None,
        builtin_keys: &[],
        builtin_required: &[],
    },
    ClaudeOp {
        name: "read_asset",
        write: false,
        connector: Some("read_asset"),
        builtin: None,
        builtin_keys: &[],
        builtin_required: &[],
    },
    ClaudeOp {
        name: "write_rows",
        write: true,
        connector: Some("db_write"),
        builtin: None,
        builtin_keys: &[],
        builtin_required: &[],
    },
    ClaudeOp {
        name: "declare_artifact_capabilities",
        write: true,
        connector: Some("declare_capabilities"),
        builtin: None,
        builtin_keys: &[],
        builtin_required: &[],
    },
    ClaudeOp {
        name: "publish_artifact",
        write: true,
        connector: Some("publish_files"),
        builtin: Some(("Artifact", "publish")),
        builtin_keys: &[
            "action",
            "url",
            "file_path",
            "files",
            "capabilities",
            "title",
            "icon",
        ],
        builtin_required: &["action", "file_path", "capabilities"],
    },
];

/// The Claude operation named `name`.
pub fn claude_op(name: &str) -> Option<&'static ClaudeOp> {
    CLAUDE_OPS.iter().find(|o| o.name == name)
}

/// Check a Claude operation call's arguments: only `connector` and
/// `builtin`, at least one, each an object, for a tool set the operation
/// has; `builtin` with exactly the operation's action and keys, so a read
/// operation can never carry a write action.
pub fn check_claude_args(op: &ClaudeOp, args: &Value) -> Result<(), String> {
    let name = quoted(op.name);
    let Value::Obj(a) = args else {
        return Err(format!("the operation {name}'s args are not an object"));
    };
    if a.is_empty() {
        return Err(format!(
            "the operation {name} has no arguments for any tool set"
        ));
    }
    for (k, v) in a {
        let Value::Obj(set) = v else {
            return Err(format!(
                "the operation {name}'s {} arguments are not an object",
                quoted(k)
            ));
        };
        match k.as_str() {
            "connector" if op.connector.is_some() => {}
            "builtin" => {
                let Some((_, action)) = op.builtin else {
                    return Err(format!("the operation {name} has no built-in tool"));
                };
                if set.get("action") != Some(&Value::Str(action.into())) {
                    return Err(format!(
                        "the operation {name}'s built-in action must be {}",
                        quoted(action)
                    ));
                }
                if let Some(k) = set.keys().find(|k| !op.builtin_keys.contains(&k.as_str())) {
                    return Err(format!(
                        "the operation {name}'s built-in arguments hold {}, which it never takes",
                        quoted(k)
                    ));
                }
                if let Some(k) = op.builtin_required.iter().find(|k| !set.contains_key(**k)) {
                    return Err(format!(
                        "the operation {name}'s built-in arguments lack {}",
                        quoted(k)
                    ));
                }
                if op.name == "list_artifact_files"
                    && set.get("scope") != Some(&Value::Str("files".into()))
                {
                    return Err(format!(
                        "the operation {name}'s built-in scope must be \"files\""
                    ));
                }
                check_builtin_values(op, set)?;
            }
            _ => {
                return Err(format!(
                    "the operation {name} takes no arguments under {}",
                    quoted(k)
                ));
            }
        }
    }
    Ok(())
}

/// Check the values of a built-in argument object: an address on
/// `claude.ai/artifact/`, paths as text, each published file's source as
/// text or `null`, and the operation's other keys by type.
fn check_builtin_values(op: &ClaudeOp, set: &BTreeMap<String, Value>) -> Result<(), String> {
    let name = quoted(op.name);
    let bad = |k: &str| format!("the operation {name}'s built-in {} is malformed", quoted(k));
    let text = |v: &Value| matches!(v, Value::Str(t) if !t.is_empty() && t.len() <= 4096 && !t.chars().any(char::is_control));
    for (k, v) in set {
        let ok = match k.as_str() {
            "action" | "scope" => true,
            "url" => {
                matches!(v, Value::Str(u) if protocol::valid_address(u) && u.starts_with("https://claude.ai/artifact/"))
            }
            // A built-in read names at most every file of one artifact
            // version, which holds at most 511.
            "paths" => {
                matches!(v, Value::Arr(a) if !a.is_empty() && a.len() <= 511 && a.iter().all(text))
            }
            "files" => {
                matches!(v, Value::Obj(f) if f.len() <= 1024 && f.iter().all(|(p, src)| !p.is_empty() && (text(src) || *src == Value::Null)))
            }
            "file_path" | "title" | "icon" | "collection" | "page_token" => text(v),
            "limit" => matches!(v, Value::Int(n) if (1..=1000).contains(n)),
            "capabilities" | "query" => matches!(v, Value::Obj(_)),
            _ => false,
        };
        if !ok {
            return Err(bad(k));
        }
    }
    Ok(())
}

/// Whether a call writes: its tool is listed as a write or restore tool, or
/// it is a Claude operation that writes.
pub fn is_write(entry: &Entry, tool: &str) -> bool {
    entry.write_tools.iter().any(|t| t == tool)
        || entry.restore_tools.iter().any(|t| t == tool)
        || claude_op(tool).is_some_and(|o| o.write)
}

/// The agent an order's calls need: `claude-code`, `codex`, or `unknown`
/// when the calls name tools of neither or of both.
pub fn agent_for(calls: &[Call]) -> &'static str {
    let all = |list: &[&str]| calls.iter().all(|c| list.contains(&c.tool.as_str()));
    let claude = calls
        .iter()
        .all(|c| CLAUDE_CODE_TOOLS.contains(&c.tool.as_str()) || claude_op(&c.tool).is_some());
    match (claude, all(CODEX_TOOLS)) {
        (true, false) => "claude-code",
        (false, true) => "codex",
        _ => "unknown",
    }
}

/// What a command needs to talk to the adapters of one site.
pub struct Ctx<'a> {
    pub site: &'a Site,
    /// The site folder, absolute and without links.
    pub site_dir: PathBuf,
    pub adapters: &'a Adapters,
    pub timeout: Duration,
    /// The program that resumes the orders this command writes.
    pub by: By,
    /// The `--default-branch` the command ran with, kept in its orders.
    pub default_branch: Option<String>,
    /// The person's order-hash folder, from `locate_orders`.
    pub orders: PathBuf,
    /// For a site with `data`, both checkouts as the command found them,
    /// kept in its orders so `resume` can refuse a checkout that moved.
    pub data: Option<Snapshot>,
    described: BTreeMap<String, Describe>,
}

impl<'a> Ctx<'a> {
    pub fn new(
        site: &'a Site,
        adapters: &'a Adapters,
        orders: &Path,
        timeout: Duration,
    ) -> Result<Ctx<'a>, String> {
        let site_dir =
            fs::canonicalize(&site.dir).map_err(|e| format!("{}: {e}", site.dir.display()))?;
        Ok(Ctx {
            site,
            site_dir,
            adapters,
            timeout,
            by: By::core(),
            default_branch: None,
            orders: orders.to_path_buf(),
            data: None,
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
        // For a site with `data`, what the adapter wrote is saved, not
        // printed: its standard error or its error can quote a row.
        let private = |how: &str, text: String| -> String {
            let role = format!("the adapter of copy {copy}");
            match save_program_text(self.site, &format!("adapter-{copy}"), op.name(), &text) {
                Ok(p) => format!(
                    "{copy}: {role} failed on {} ({how}); what it wrote is saved in {}",
                    op.name(),
                    p.display()
                ),
                Err(e) => format!(
                    "{copy}: {role} failed on {} ({how}); what it wrote could not be saved: {e}",
                    op.name()
                ),
            }
        };
        let out = match adapter::run(entry, request, self.timeout) {
            Ok(o) => o,
            Err(e) if self.site.private() => {
                return Err(private("it did not finish with an answer", e));
            }
            Err(e) => return Err(format!("{copy}: {e}")),
        };
        let answer = match protocol::read_answer(op, &out.stdout) {
            Ok(a) => a,
            Err(e) if self.site.private() => {
                let mut m = e;
                if !out.stderr.is_empty() {
                    m.push('\n');
                    m.push_str(&out.stderr);
                }
                return Err(private("its answer broke the protocol", m));
            }
            Err(e) => {
                let mut m = format!("{copy}: {}: {e}", entry.program.display());
                if !out.stderr.is_empty() {
                    m.push('\n');
                    m.push_str(&out.stderr);
                }
                return Err(m);
            }
        };
        match answer {
            Answer::Failed(e) if self.site.private() => {
                let mut m = e;
                if !out.stderr.is_empty() {
                    m.push('\n');
                    m.push_str(&out.stderr);
                }
                Err(private("it answered ok: false", m))
            }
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
    /// the adapter may ask for a write tool: only a publish or a restore
    /// during apply.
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
        if op == Op::Pull {
            protocol::check_list_request(request, &d).map_err(|e| format!("{copy}: {e}"))?;
        }
        match self.exchange(copy, op, &req)? {
            Answer::Page(page) => {
                protocol::check_list_read(request, &page).map_err(|e| format!("{copy}: {e}"))?;
                protocol::check_row_schema(&page, &d).map_err(|e| format!("{copy}: {e}"))?;
                Ok(Reply::Answer(Answer::Page(page)))
            }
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
                let writes = calls.iter().map(|c| is_write(entry, &c.tool)).collect();
                let order = Order {
                    id: random_id(),
                    by: self.by.clone(),
                    state: self.site.state.clone(),
                    default_branch: self.default_branch.clone(),
                    site_dir: self.site_dir.clone(),
                    adapters: Some(self.adapters.path.clone()),
                    copy: copy.to_string(),
                    command: command.to_string(),
                    request: request.clone(),
                    rounds: rounds.to_vec(),
                    calls: calls.clone(),
                    writes,
                    progress: progress(),
                    files: BTreeMap::new(),
                    data: self.data.clone(),
                };
                let dir = write_order(self.site, &self.orders, order, files)?;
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
/// every request, a tool from `tools.write` only in a publish during apply,
/// and a tool from `tools.restore` only in a restore during apply.
pub fn check_calls(entry: &Entry, op: Op, writes: bool, calls: &[Call]) -> Result<(), String> {
    for c in calls {
        let tool = quoted(&c.tool);
        let claude = claude_op(&c.tool);
        if let Some(o) = claude {
            check_claude_args(o, &c.args)?;
        }
        let write = is_write(entry, &c.tool);
        if !write && entry.read_tools.contains(&c.tool) {
            continue;
        }
        let (list, allowed) = if entry.restore_tools.contains(&c.tool) {
            ("restore", Op::Restore)
        } else if entry.write_tools.contains(&c.tool) {
            ("write", Op::Publish)
        } else if write && claude.is_some() {
            return Err(format!(
                "the adapter asked for the write operation {tool}, which is in neither its write nor its restore allowlist in the adapters file"
            ));
        } else {
            return Err(format!(
                "the adapter asked for the tool {tool}, which is not in its allowlist in the adapters file"
            ));
        };
        if op != allowed || !writes {
            return Err(format!(
                "the adapter asked for the {list} tool {tool} in a {} request; {list} tools are allowed only in a {} during apply",
                op.name(),
                allowed.name()
            ));
        }
    }
    Ok(())
}

/// 32 random hexadecimal digits, from the standard library's hasher seeds.
pub fn random_id() -> String {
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

/// The site's state folder: the `--state` folder when the site has one,
/// else `<site>/.sitesync/`, made if missing, with a `.gitignore` that tells
/// git to ignore all of it. It may not be a symbolic link.
pub fn state_dir(site: &Site) -> Result<PathBuf, String> {
    if let Some(d) = &site.state {
        real_dir(d)?;
        return Ok(d.clone());
    }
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

/// Save text a program wrote, an adapter's or a store program's standard
/// error or the `error` of its answer, in `<state>/errors/`, readable only
/// by its owner, and return the file's path. A site with `data` prints the
/// path in place of the text, which can quote a private row. `role` names
/// the program, such as `adapter-claude`, and `request` the request it
/// failed on; both must be names.
pub fn save_program_text(
    site: &Site,
    role: &str,
    request: &str,
    text: &str,
) -> Result<PathBuf, String> {
    save_text_in(&state_sub(site, "errors")?, role, request, text)
}

/// [`save_program_text`] into `dir`, a site's `<state>/errors/` folder
/// found beforehand, for a caller that keeps no `Site`.
pub fn save_text_in(dir: &Path, role: &str, request: &str, text: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 80
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    };
    if !ok(role) || !ok(request) {
        return Err("the program's role or request is not a name".into());
    }
    let path = dir.join(format!("{role}-{request}-{}.txt", random_id()));
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(text.as_bytes())
        .and_then(|_| f.write_all(b"\n"))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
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

/// The person's order-hash folder, where the core keeps each work order's
/// hash: `$XDG_STATE_HOME/sitesync/orders` when `XDG_STATE_HOME` is an
/// absolute path, else `$HOME/.local/state/sitesync/orders`. Only the
/// environment chooses it, so text in a repository cannot point sitesync at
/// a hash it wrote. `None` when neither gives an absolute path.
pub fn locate_orders(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    if let Some(x) = xdg_state_home.filter(|x| x.starts_with('/')) {
        return Some(Path::new(x).join("sitesync").join("orders"));
    }
    home.filter(|h| h.starts_with('/')).map(|h| {
        Path::new(h)
            .join(".local")
            .join("state")
            .join("sitesync")
            .join("orders")
    })
}

/// A work order.
#[derive(Debug, Clone)]
pub struct Order {
    pub id: String,
    /// The program that resumes it.
    pub by: By,
    /// The `--state` folder, or `None` for `<site>/.sitesync/`.
    pub state: Option<PathBuf>,
    /// The `--default-branch` the command ran with.
    pub default_branch: Option<String>,
    pub site_dir: PathBuf,
    /// The adapters file the command loaded, or `None` for a harness
    /// order. `resume` refuses any other file.
    pub adapters: Option<PathBuf>,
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
    /// For a site with `data`: the data root, the data checkout's branch,
    /// commit, changes and rows files, and the site's commit, as the
    /// command found them. Inside the order's hash, like every key.
    pub data: Option<Snapshot>,
}

impl Order {
    fn to_value(&self) -> Value {
        let opt = |s: &Option<String>| s.clone().map_or(Value::Null, Value::Str);
        let mut v = obj([
            ("v", Value::Int(ORDER_VERSION)),
            ("id", Value::Str(self.id.clone())),
            ("by", Value::Str(self.by.program.clone())),
            ("run", opt(&self.by.run)),
            ("agent", Value::Str(agent_for(&self.calls).into())),
            (
                "state",
                opt(&self.state.as_ref().map(|p| p.display().to_string())),
            ),
            ("default_branch", opt(&self.default_branch)),
            ("site", Value::Str(self.site_dir.display().to_string())),
            (
                "adapters",
                opt(&self.adapters.as_ref().map(|p| p.display().to_string())),
            ),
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
        ]);
        // An order of a site without `data` keeps the keys it always had.
        if let (Some(d), Value::Obj(o)) = (&self.data, &mut v) {
            o.insert("data".into(), d.to_value());
        }
        v
    }

    fn from_value(v: &Value) -> Result<Order, String> {
        let bad = |k: &str| format!("the order's {k} is malformed");
        let Value::Obj(o) = v else {
            return Err(bad("text"));
        };
        if o.get("v") != Some(&Value::Int(ORDER_VERSION)) {
            return Err(
                "the order was written by an older sitesync; run the command that wrote it again"
                    .into(),
            );
        }
        let opt = |k: &str| match o.get(k) {
            Some(Value::Null) => Ok(None),
            Some(Value::Str(s)) => Ok(Some(s.clone())),
            _ => Err(bad(k)),
        };
        let by = match o.get("by") {
            Some(Value::Str(p)) if p == CORE || p == LIVE => p.clone(),
            _ => return Err(bad("by")),
        };
        let run = opt("run")?;
        if (by == LIVE) != run.is_some() {
            return Err(bad("run"));
        }
        let s = |k: &str| match o.get(k) {
            Some(Value::Str(s)) => Ok(s.clone()),
            _ => Err(bad(k)),
        };
        let command = s("command")?;
        let adapters = opt("adapters")?;
        if (command == "harness") == adapters.is_some() {
            return Err(bad("adapters"));
        }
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
            by: By { program: by, run },
            state: opt("state")?.map(PathBuf::from),
            default_branch: opt("default_branch")?,
            site_dir: PathBuf::from(s("site")?),
            adapters: adapters.map(PathBuf::from),
            copy: s("copy")?,
            command,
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
            data: match o.get("data") {
                None => None,
                Some(d) => Some(Snapshot::from_value(d)?),
            },
        })
    }
}

/// The order format's version. Older orders are refused: version 1 did not
/// name who resumes it, and version 2 did not name its adapters file.
const ORDER_VERSION: i64 = 3;

const ORDER_LIMITS: Limits = Limits {
    max_bytes: 1 << 30,
    max_depth: 64,
    max_values: 50_000_000,
};

/// Write a work order under the site's state folder, with extra files and
/// their digests, and keep its hash in `<orders>/<id>`. The live harness
/// writes its own orders with this, so they are checked like the core's.
pub fn write_order(
    site: &Site,
    orders: &Path,
    mut order: Order,
    files: &[(String, Vec<u8>)],
) -> Result<PathBuf, String> {
    utf8_adapters(&order)?;
    let work = state_sub(site, "work")?;
    let root = state_dir(site)?;
    make_orders(orders)?;
    let site_dir =
        fs::canonicalize(&site.dir).map_err(|e| format!("{}: {e}", site.dir.display()))?;
    check_orders(orders, &site_dir, &root)?;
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

/// Refuse an order whose adapters file has a path that is not UTF-8, since
/// the order's text could not record it as loaded.
fn utf8_adapters(order: &Order) -> Result<(), String> {
    match &order.adapters {
        Some(p) if p.to_str().is_none() => Err(format!(
            "{}: the adapters file's path is not UTF-8, so a work order cannot record it",
            p.display()
        )),
        _ => Ok(()),
    }
}

/// Make the order-hash folder and its parents when missing. A folder this
/// makes only its owner can open.
fn make_orders(orders: &Path) -> Result<(), String> {
    if fs::symlink_metadata(orders).is_ok() {
        return Ok(());
    }
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(orders)
        .map_err(|e| format!("the order-hash folder {}: {e}", orders.display()))
}

/// Refuse an order-hash folder that lies inside the site's working tree or
/// the order's state folder, passes through a link, or that another user
/// can write. A repository could otherwise vouch for an order it carries.
fn check_orders(orders: &Path, site_dir: &Path, state: &Path) -> Result<(), String> {
    let tree = crate::site::worktree_of(site_dir).unwrap_or_else(|| site_dir.to_path_buf());
    adapter::check_trusted_dir(orders, "the order-hash folder", &tree)?;
    if let Ok(state) = fs::canonicalize(state)
        && orders.starts_with(&state)
    {
        return Err(format!(
            "the order-hash folder {}: inside the state folder {}; it must be the person's own folder",
            orders.display(),
            state.display()
        ));
    }
    Ok(())
}

/// The state folder that holds a work order's folder (`<state>/work/<id>`),
/// and the order's id.
fn order_root(dir: &Path) -> Result<(PathBuf, String), String> {
    let real = fs::canonicalize(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let id = real
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| valid_id(n))
        .ok_or_else(|| format!("{}: not a work order folder", dir.display()))?
        .to_string();
    let root = real
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "work"))
        .and_then(Path::parent)
        .ok_or_else(|| format!("{}: not under <state>/work/", dir.display()))?;
    Ok((root.to_path_buf(), id))
}

/// A work order, read and checked against the hash the core kept.
pub struct Loaded {
    pub dir: PathBuf,
    /// The state folder that holds the order.
    pub root: PathBuf,
    pub order: Order,
    /// The file that keeps the order's hash, `<orders>/<id>`.
    hash: PathBuf,
}

/// Read a work order and check it against the hash kept in
/// `<orders>/<id>`, the person's order-hash folder. The order must name the
/// state folder it lies in. This needs no site, so `sitesync order show`
/// and the live harness can read an order before they open its site.
pub fn read_order(orders: &Path, dir: &Path) -> Result<Loaded, String> {
    let (root, id) = order_root(dir)?;
    real_dir(&root.join("work"))?;
    let dir = root.join("work").join(&id);
    real_dir(&dir)?;
    let hash_path = orders.join(&id);
    let kept = fs::read_to_string(&hash_path).map_err(|_| {
        format!(
            "{}: no hash is kept for this order in {}; it was finished already, was written by an older sitesync (run the command again), or was not written by sitesync",
            dir.display(),
            orders.display()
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
    let expected_root = match &order.state {
        Some(s) => s.clone(),
        None => order.site_dir.join(".sitesync"),
    };
    if order.id != id || expected_root != root {
        return Err(format!(
            "{}: names another order or state folder",
            path.display()
        ));
    }
    check_orders(orders, &order.site_dir, &root)?;
    adapter::check_trusted(
        &hash_path,
        "the order's hash file",
        &crate::site::worktree_of(&order.site_dir).unwrap_or_else(|| order.site_dir.clone()),
    )?;
    Ok(Loaded {
        dir,
        root,
        order,
        hash: hash_path,
    })
}

/// The site folder and state folder a work order names, after its hash
/// check.
pub fn order_site(orders: &Path, dir: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let l = read_order(orders, dir)?;
    Ok((l.order.site_dir, l.order.state))
}

/// Read a work order of this site and check it against its hash.
pub fn load_order(site: &Site, orders: &Path, dir: &Path) -> Result<Loaded, String> {
    let l = read_order(orders, dir)?;
    let here = fs::canonicalize(&site.dir).map_err(|e| format!("{}: {e}", site.dir.display()))?;
    let root = |d: &Option<Snapshot>| d.as_ref().map(|d| d.root.clone());
    if l.order.site_dir != here
        || l.order.state != site.state
        || root(&l.order.data) != site.data.as_ref().map(|d| d.dir.clone())
    {
        return Err(format!("{}: not a work order of this site", dir.display()));
    }
    Ok(l)
}

/// The tools a Claude operation maps to, as `order show` prints them:
/// `{"connector": "get_artifact", "builtin": {"tool": "Artifact", "action": "read"}}`,
/// with `null` for a set that has no such tool.
pub fn claude_tools(o: &ClaudeOp) -> Value {
    obj([
        (
            "connector",
            o.connector.map_or(Value::Null, |t| Value::Str(t.into())),
        ),
        (
            "builtin",
            o.builtin.map_or(Value::Null, |(t, a)| {
                obj([
                    ("tool", Value::Str(t.into())),
                    ("action", Value::Str(a.into())),
                ])
            }),
        ),
    ])
}

/// One call of an order, as `sitesync order show` prints it.
pub fn show(l: &Loaded) -> Result<Value, String> {
    let mut calls = Vec::new();
    for (i, c) in l.order.calls.iter().enumerate() {
        let n = i + 1;
        let saved = [false, true]
            .iter()
            .any(|f| fs::symlink_metadata(l.result_path(n, *f)).is_ok());
        let mut call = obj([
            ("n", Value::Int(n as i64)),
            ("tool", Value::Str(c.tool.clone())),
            ("args", c.args.clone()),
            (
                "write",
                Value::Bool(l.order.writes.get(i).copied().unwrap_or(true)),
            ),
            ("missing", Value::Bool(!saved)),
        ]);
        if let (Some(o), Value::Obj(m)) = (claude_op(&c.tool), &mut call) {
            m.insert("tools".into(), claude_tools(o));
        }
        calls.push(call);
    }
    Ok(obj([
        ("by", Value::Str(l.order.by.program.clone())),
        ("agent", Value::Str(agent_for(&l.order.calls).into())),
        (
            "adapters",
            l.order
                .adapters
                .as_ref()
                .map_or(Value::Null, |p| Value::Str(p.display().to_string())),
        ),
        ("calls", Value::Arr(calls)),
    ]))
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
    pub fn finish(&self, _site: &Site) -> Result<(), String> {
        fs::remove_file(&self.hash).map_err(|e| format!("{}: {e}", self.hash.display()))
    }
}

/// Save the raw output of call `n` (counted from 1) of a work order, once.
pub fn save_result(
    site: &Site,
    orders: &Path,
    dir: &Path,
    n: usize,
    bytes: &[u8],
    failed: bool,
) -> Result<PathBuf, String> {
    let l = load_order(site, orders, dir)?;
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

/// Load a work order for `resume`: check its hash and that `by` resumes
/// it, check its calls against the allowlist again, and read its results.
pub fn resume(
    site: &Site,
    adapters: &Adapters,
    orders: &Path,
    dir: &Path,
    by: &By,
) -> Result<(Loaded, Resumed), String> {
    let l = load_order(site, orders, dir)?;
    let o = &l.order;
    if o.by.program != by.program {
        return Err(format!(
            "{}: the order is resumed by {}, not {}; run `{} resume ORDER`",
            dir.display(),
            o.by.program,
            by.program,
            o.by.program
        ));
    }
    if o.command == "harness" {
        return Err(format!(
            "{}: a harness order is continued by sitesync-live, not by the core",
            dir.display()
        ));
    }
    if o.adapters.as_deref() != Some(adapters.path.as_path()) {
        return Err(format!(
            "{}: the order was written with the adapters file {}, but resume loaded {}; run the command that wrote the order again",
            dir.display(),
            o.adapters
                .as_ref()
                .map_or_else(|| "(none)".to_string(), |p| p.display().to_string()),
            adapters.path.display()
        ));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(read: &[&str], write: &[&str]) -> Entry {
        restore_entry(read, write, &[])
    }

    fn restore_entry(read: &[&str], write: &[&str], restore: &[&str]) -> Entry {
        Entry {
            program: PathBuf::from("/bin/true"),
            env: BTreeMap::new(),
            read_tools: read.iter().map(|t| t.to_string()).collect(),
            write_tools: write.iter().map(|t| t.to_string()).collect(),
            restore_tools: restore.iter().map(|t| t.to_string()).collect(),
        }
    }

    fn claude_entry() -> Entry {
        let read: Vec<&str> = CLAUDE_OPS
            .iter()
            .filter(|o| !o.write)
            .map(|o| o.name)
            .collect();
        let write: Vec<&str> = CLAUDE_OPS
            .iter()
            .filter(|o| o.write)
            .map(|o| o.name)
            .collect();
        entry(&read, &write)
    }

    fn c(tool: &str, args: &str) -> Call {
        Call {
            tool: tool.into(),
            args: json::parse(args, json::LIMITS).unwrap(),
        }
    }

    const URL: &str = "https://claude.ai/artifact/fake000000000000000001";

    #[test]
    fn a_claude_read_with_both_tool_sets_passes() {
        let call = c(
            "read_artifact",
            &format!(
                r#"{{"connector":{{"slug":"00000000-0000-4000-8000-000000000001"}},"builtin":{{"action":"read","url":"{URL}"}}}}"#
            ),
        );
        check_calls(&claude_entry(), Op::Status, false, &[call]).unwrap();
    }

    #[test]
    fn a_read_operation_that_carries_a_write_action_is_refused() {
        let call = c(
            "read_artifact",
            &format!(r#"{{"builtin":{{"action":"publish","url":"{URL}"}}}}"#),
        );
        let e = check_calls(&claude_entry(), Op::Status, false, &[call]).unwrap_err();
        assert!(e.contains("action must be \"read\""), "{e}");
    }

    #[test]
    fn an_operation_with_an_unknown_argument_key_is_refused() {
        let call = c("list_rows", r#"{"connector":{},"shell":{"cmd":"x"}}"#);
        let e = check_calls(&claude_entry(), Op::Pull, false, &[call]).unwrap_err();
        assert!(e.contains("\"shell\""), "{e}");
        let extra = c(
            "read_artifact_files",
            &format!(
                r#"{{"builtin":{{"action":"read","url":"{URL}","paths":["a"],"out_dir":"/tmp"}}}}"#
            ),
        );
        let e = check_calls(&claude_entry(), Op::Status, false, &[extra]).unwrap_err();
        assert!(e.contains("out_dir"), "{e}");
    }

    #[test]
    fn a_files_read_naming_more_paths_than_an_artifact_holds_is_refused() {
        let paths = |n: usize| {
            let p: Vec<String> = (0..n).map(|i| format!(r#""f{i}""#)).collect();
            c(
                "read_artifact_files",
                &format!(
                    r#"{{"builtin":{{"action":"read","url":"{URL}","paths":[{}]}}}}"#,
                    p.join(",")
                ),
            )
        };
        check_calls(&claude_entry(), Op::Status, false, &[paths(511)]).unwrap();
        let e = check_calls(&claude_entry(), Op::Status, false, &[paths(512)]).unwrap_err();
        assert!(e.contains("paths"), "{e}");
    }

    #[test]
    fn a_files_listing_without_the_files_scope_is_refused() {
        let call = c(
            "list_artifact_files",
            &format!(r#"{{"builtin":{{"action":"list","scope":"assets","url":"{URL}"}}}}"#),
        );
        assert!(check_calls(&claude_entry(), Op::Status, false, &[call]).is_err());
    }

    fn restore_tools_entry() -> Entry {
        restore_entry(&["db_list"], &["publish_files"], &["db_write"])
    }

    #[test]
    fn publish_asking_for_restore_tool_is_refused() {
        let call = c("db_write", r#"{"writes":[]}"#);
        let e = check_calls(&restore_tools_entry(), Op::Publish, true, &[call]).unwrap_err();
        assert!(e.contains("restore tool"), "{e}");
        assert!(e.contains("only in a restore during apply"), "{e}");
    }

    #[test]
    fn restore_asking_for_publish_tool_is_refused() {
        let call = c("publish_files", r#"{"files":["index.html"]}"#);
        let e = check_calls(&restore_tools_entry(), Op::Restore, true, &[call]).unwrap_err();
        assert!(e.contains("write tool"), "{e}");
        assert!(e.contains("only in a publish during apply"), "{e}");
    }

    #[test]
    fn pull_asking_for_db_write_is_refused() {
        let call = c("db_write", r#"{"writes":[]}"#);
        for writes in [false, true] {
            let e = check_calls(
                &restore_tools_entry(),
                Op::Pull,
                writes,
                std::slice::from_ref(&call),
            )
            .unwrap_err();
            assert!(e.contains("in a pull request"), "{e}");
        }
    }

    #[test]
    fn each_write_list_is_allowed_in_its_own_operation_during_apply() {
        let e = restore_tools_entry();
        let restore = c("db_write", r#"{"writes":[]}"#);
        let publish = c("publish_files", r#"{"files":["index.html"]}"#);
        let read = c("db_list", r#"{}"#);
        check_calls(&e, Op::Restore, true, &[restore.clone(), read.clone()]).unwrap();
        check_calls(&e, Op::Publish, true, &[publish, read.clone()]).unwrap();
        check_calls(&e, Op::Pull, false, &[read]).unwrap();
        assert!(check_calls(&e, Op::Restore, false, &[restore]).is_err());
    }

    #[test]
    fn a_restore_tool_is_a_write() {
        assert!(is_write(&restore_tools_entry(), "db_write"));
        assert!(!is_write(&restore_tools_entry(), "db_list"));
    }

    #[test]
    fn a_write_operation_listed_as_a_read_tool_is_still_a_write() {
        let e = entry(&["publish_artifact"], &[]);
        let call = c(
            "publish_artifact",
            r#"{"builtin":{"action":"publish","file_path":"/s/index.html","capabilities":{}}}"#,
        );
        let err = check_calls(&e, Op::Publish, true, std::slice::from_ref(&call)).unwrap_err();
        assert!(
            err.contains("neither its write nor its restore allowlist"),
            "{err}"
        );
        let err = check_calls(&claude_entry(), Op::Status, false, &[call]).unwrap_err();
        assert!(err.contains("only in a publish during apply"), "{err}");
    }

    #[test]
    fn an_operation_with_no_tool_in_a_set_refuses_that_set() {
        let call = c(
            "read_artifact_declaration",
            r#"{"builtin":{"action":"read"}}"#,
        );
        assert!(check_calls(&claude_entry(), Op::Status, false, &[call]).is_err());
        let call = c("read_artifact_files", r#"{"connector":{"slug":"x"}}"#);
        assert!(check_calls(&claude_entry(), Op::Status, false, &[call]).is_err());
        let call = c("read_artifact", r#"{}"#);
        assert!(check_calls(&claude_entry(), Op::Status, false, &[call]).is_err());
    }

    #[test]
    fn a_publish_that_forces_or_copies_from_another_artifact_is_refused() {
        for extra in [
            r#""force":true"#,
            r#""overwrite_unread":["index.html"]"#,
            r#""files":{"a.js":{"artifact":"https://claude.ai/artifact/fake000000000000000003","path":"a.js"}}"#,
        ] {
            let call = c(
                "publish_artifact",
                &format!(
                    r#"{{"builtin":{{"action":"publish","file_path":"/s/index.html","capabilities":{{}},{extra}}}}}"#
                ),
            );
            assert!(
                check_calls(&claude_entry(), Op::Publish, true, &[call]).is_err(),
                "{extra}"
            );
        }
    }

    #[test]
    fn an_artifact_list_of_shared_artifacts_is_refused() {
        let call = c(
            "find_artifact",
            r#"{"builtin":{"action":"list","scope":"shared"}}"#,
        );
        assert!(check_calls(&claude_entry(), Op::Status, false, &[call]).is_err());
    }

    #[test]
    fn an_address_off_claude_is_refused() {
        let call = c(
            "read_artifact",
            r#"{"builtin":{"action":"read","url":"https://example.test/artifact/x"}}"#,
        );
        assert!(check_calls(&claude_entry(), Op::Status, false, &[call]).is_err());
    }

    #[test]
    fn claude_operations_need_claude_code() {
        assert_eq!(
            agent_for(&[c("read_artifact", "{}"), c("db_whoami", "{}")]),
            "claude-code"
        );
        assert_eq!(
            agent_for(&[c("read_artifact", "{}"), c("list_sites", "{}")]),
            "unknown"
        );
    }

    fn order(command: &str, adapters: Option<&str>) -> Order {
        Order {
            id: "0".repeat(32),
            by: By::core(),
            state: None,
            default_branch: None,
            site_dir: PathBuf::from("/fake/site"),
            adapters: adapters.map(PathBuf::from),
            copy: "claude".into(),
            command: command.into(),
            request: obj([("op", Value::Str("status".into()))]),
            rounds: Vec::new(),
            calls: Vec::new(),
            writes: Vec::new(),
            progress: Value::Null,
            files: BTreeMap::new(),
            data: None,
        }
    }

    #[test]
    fn order_records_its_adapters_file() {
        let o = order("plan", Some("/fake/config/sitesync/adapters.json"));
        let back = Order::from_value(&o.to_value()).unwrap();
        assert_eq!(back.adapters, o.adapters);
    }

    #[test]
    fn order_v2_refused_with_run_again() {
        let Value::Obj(mut v) = order("plan", Some("/fake/adapters.json")).to_value() else {
            unreachable!()
        };
        v.insert("v".into(), Value::Int(2));
        v.remove("adapters");
        let e = Order::from_value(&Value::Obj(v)).unwrap_err();
        assert!(e.contains("run the command that wrote it again"), "{e}");
    }

    #[test]
    fn harness_order_with_adapters_refused() {
        let v = order("harness", Some("/fake/adapters.json")).to_value();
        let e = Order::from_value(&v).unwrap_err();
        assert!(e.contains("adapters"), "{e}");
        Order::from_value(&order("harness", None).to_value()).unwrap();
    }

    #[test]
    fn core_order_without_adapters_refused() {
        let e = Order::from_value(&order("plan", None).to_value()).unwrap_err();
        assert!(e.contains("adapters"), "{e}");
        let Value::Obj(mut v) = order("plan", Some("/fake/adapters.json")).to_value() else {
            unreachable!()
        };
        v.insert("adapters".into(), Value::Int(1));
        assert!(Order::from_value(&Value::Obj(v)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_adapters_path_refused_when_the_order_is_written() {
        use std::os::unix::ffi::OsStrExt;
        let mut o = order("plan", None);
        o.adapters = Some(PathBuf::from(std::ffi::OsStr::from_bytes(
            b"/fake/\xff.json",
        )));
        let e = utf8_adapters(&o).unwrap_err();
        assert!(e.contains("not UTF-8"), "{e}");
        utf8_adapters(&order("plan", Some("/fake/adapters.json"))).unwrap();
    }

    #[test]
    fn order_show_names_both_tools() {
        let t = json::to_string(&claude_tools(claude_op("read_artifact").unwrap()));
        assert_eq!(
            t,
            r#"{"builtin":{"action":"read","tool":"Artifact"},"connector":"get_artifact"}"#
        );
        let t = json::to_string(&claude_tools(claude_op("read_artifact_files").unwrap()));
        assert!(t.contains(r#""connector":null"#), "{t}");
    }

    #[test]
    fn locate_orders_prefers_an_absolute_xdg_state_home() {
        assert_eq!(
            locate_orders(Some("/fake/state"), Some("/fake/home")),
            Some(PathBuf::from("/fake/state/sitesync/orders"))
        );
    }

    #[test]
    fn locate_orders_falls_back_to_home() {
        assert_eq!(
            locate_orders(None, Some("/fake/home")),
            Some(PathBuf::from("/fake/home/.local/state/sitesync/orders"))
        );
    }

    #[test]
    fn locate_orders_ignores_a_relative_xdg_state_home() {
        assert_eq!(
            locate_orders(Some("site/.sitesync"), Some("/fake/home")),
            Some(PathBuf::from("/fake/home/.local/state/sitesync/orders"))
        );
        assert_eq!(
            locate_orders(Some(""), Some("/fake/home")),
            Some(PathBuf::from("/fake/home/.local/state/sitesync/orders"))
        );
    }

    #[test]
    fn locate_orders_without_an_absolute_home_finds_nothing() {
        assert_eq!(locate_orders(Some("state"), Some("home")), None);
        assert_eq!(locate_orders(None, None), None);
    }
}
