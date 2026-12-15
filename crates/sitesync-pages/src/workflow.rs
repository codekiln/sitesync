//! Workflow mode: a GitHub Actions workflow deploys Pages, and the adapter
//! reads what it deployed.
//!
//! The deploy workflow runs `sitesync-pages digests` on the folders it
//! uploads and saves the output as an artifact named
//! `sitesync-digests-<attempt>`. `status` finds the deployment Pages
//! serves, checks that the latest attempt of the newest successful run of
//! the named workflow on the default branch made it, and answers the
//! digest that attempt recorded for the site. `publish` uploads nothing: it waits
//! until Pages serves a build with the planned digest. Every answer from
//! GitHub is treated as hostile; a deployment that fails a check counts as
//! unknown, never as trusted.

use crate::config::{Config, valid_branch};
use crate::git::Repo;
use sitesync_sdk::digest::{Sha256, digest_folder, hex};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::valid_name;
use sitesync_sdk::protocol::valid_digest;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::Path;

/// The start of the artifact's name the deploy workflow saves, and the
/// file it holds. Each attempt of a run saves its own artifact,
/// `sitesync-digests-<attempt>`.
pub const ARTIFACT: &str = "sitesync-digests";
/// How many of the workflow's newest runs the adapter reads.
pub const RUNS: usize = 100;

/// The artifact attempt `attempt` of a run saves.
pub fn artifact_name(attempt: u64) -> String {
    format!("{ARTIFACT}-{attempt}")
}

fn attempt_of(v: &Value) -> Option<u64> {
    match field(v, "run_attempt") {
        Value::Int(n) if *n > 0 => Some(*n as u64),
        _ => None,
    }
}
pub const ARTIFACT_FILE: &str = "sitesync-digests.json";
/// The largest digests file the adapter reads.
pub const MAX_DIGESTS: usize = 64 << 10;
/// How many of the newest deployments `status` looks through.
pub const DEPLOYMENTS: usize = 30;
/// Seconds between two looks while `publish` waits.
pub const POLL: u64 = 15;
/// The text an unknown digest hashes, so it differs from any build's.
const UNKNOWN_TAG: &str = "sitesync-pages unknown build";

/// One HTTP answer from the GitHub API.
#[derive(Debug, Clone)]
pub struct Resp {
    pub status: u16,
    /// `Retry-After` in seconds, when the answer gives one.
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

/// The GitHub calls workflow mode makes. [`GhApi`] makes them with `gh`;
/// tests answer them from memory.
pub trait Api {
    /// `GET <path>`, the path relative to the API root and with its query.
    fn get(&mut self, path: &str) -> Result<Resp, String>;
    /// The `sitesync-digests.json` file of the artifact one attempt of a
    /// run saved, `sitesync-digests-<attempt>`, at most [`MAX_DIGESTS`]
    /// bytes plus one.
    fn digests(&mut self, run: u64, attempt: u64) -> Result<Vec<u8>, String>;
}

/// Seconds and sleeping. The adapter uses [`SystemClock`]; tests count
/// time without waiting.
pub trait Clock {
    fn now(&self) -> u64;
    fn sleep(&mut self, secs: u64);
}

/// The machine's clock.
pub struct SystemClock(std::time::Instant);

impl SystemClock {
    pub fn new() -> SystemClock {
        SystemClock(std::time::Instant::now())
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        self.0.elapsed().as_secs()
    }
    fn sleep(&mut self, secs: u64) {
        std::thread::sleep(std::time::Duration::from_secs(secs));
    }
}

/// Split `gh api --include` output into the status, `Retry-After` and body.
pub fn parse_included(out: &[u8]) -> Option<Resp> {
    let split = |sep: &[u8]| {
        out.windows(sep.len())
            .position(|w| w == sep)
            .map(|i| (i, sep.len()))
    };
    let (at, len) = match (split(b"\r\n\r\n"), split(b"\n\n")) {
        (Some(a), Some(b)) => {
            if a.0 <= b.0 {
                a
            } else {
                b
            }
        }
        (a, b) => a.or(b)?,
    };
    let head = std::str::from_utf8(&out[..at]).ok()?;
    let mut lines = head.lines().map(|l| l.trim_end_matches('\r'));
    let first = lines.next()?;
    let mut parts = first.split(' ');
    if !parts.next()?.starts_with("HTTP/") {
        return None;
    }
    let status: u16 = parts.next()?.parse().ok()?;
    let mut retry_after = None;
    for l in lines {
        if let Some((k, v)) = l.split_once(':')
            && k.trim().eq_ignore_ascii_case("retry-after")
        {
            retry_after = v.trim().parse::<u64>().ok();
        }
    }
    Some(Resp {
        status,
        retry_after,
        body: out[at + len..].to_vec(),
    })
}

/// [`Api`] through `gh`.
pub struct GhApi<'a> {
    pub repo: &'a Repo,
    pub cfg: &'a Config,
}

impl Api for GhApi<'_> {
    fn get(&mut self, path: &str) -> Result<Resp, String> {
        let out = self.repo.gh(&[
            "api",
            "--include",
            "--method",
            "GET",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            path,
        ])?;
        parse_included(&out.stdout).ok_or_else(|| {
            format!(
                "gh api {} gave no HTTP answer: {}",
                strip_query(path),
                out.stderr.trim()
            )
        })
    }

    fn digests(&mut self, run: u64, attempt: u64) -> Result<Vec<u8>, String> {
        let name = artifact_name(attempt);
        let dest = self.repo.temp_path("digests")?;
        fs::create_dir(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        let result = (|| {
            let d = dest.to_string_lossy().into_owned();
            let id = run.to_string();
            let repo = format!("{}/{}", self.cfg.owner, self.cfg.name);
            let out = self.repo.gh(&[
                "run", "download", &id, "--repo", &repo, "--name", &name, "--dir", &d,
            ])?;
            if !out.ok {
                return Err(format!(
                    "gh run download {id} failed: {}",
                    out.stderr.trim()
                ));
            }
            let f = dest.join(ARTIFACT_FILE);
            let m = fs::symlink_metadata(&f)
                .map_err(|_| format!("the {name} artifact holds no {ARTIFACT_FILE}"))?;
            if !m.is_file() {
                return Err(format!("{ARTIFACT_FILE} in the artifact is not a file"));
            }
            let mut bytes = Vec::new();
            fs::File::open(&f)
                .and_then(|h| h.take(MAX_DIGESTS as u64 + 1).read_to_end(&mut bytes))
                .map_err(|e| format!("{ARTIFACT_FILE}: {e}"))?;
            Ok(bytes)
        })();
        let _ = fs::remove_dir_all(&dest);
        result
    }
}

fn strip_query(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

/// The `sitesync-pages digests` command: digest each `site=folder` pair as
/// `plan` digests a build, and answer one JSON object of site names to
/// digests. A folder inside another pair's folder is left out of the outer
/// site's digest, because it is another site's build.
pub fn digests_command(args: &[String]) -> Result<String, String> {
    if args.is_empty() {
        return Err("usage: sitesync-pages digests <site>=<folder> ...".into());
    }
    let mut pairs: Vec<(String, std::path::PathBuf)> = Vec::new();
    for a in args {
        let (site, folder) = a
            .split_once('=')
            .ok_or_else(|| format!("{a:?} is not <site>=<folder>"))?;
        if !valid_name(site) {
            return Err(format!(
                "{site:?} is not a site name: lowercase letters, digits, '-' and '_', starting with a letter"
            ));
        }
        if pairs.iter().any(|(s, _)| s == site) {
            return Err(format!("the site {site} is given twice"));
        }
        if folder.is_empty() {
            return Err(format!("{site} has no folder"));
        }
        let real = fs::canonicalize(folder).map_err(|e| format!("{folder}: {e}"))?;
        pairs.push((site.to_string(), real));
    }
    let mut out = BTreeMap::new();
    for (site, folder) in &pairs {
        let build = digest_folder(folder)?;
        let inner: Vec<String> = pairs
            .iter()
            .filter_map(|(_, f)| f.strip_prefix(folder).ok())
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| format!("{}/", rel.to_string_lossy()))
            .collect();
        let digest = if inner.is_empty() {
            build.digest
        } else {
            let mut items = Vec::new();
            for rel in build
                .files
                .iter()
                .filter(|f| !inner.iter().any(|i| f.starts_with(i)))
            {
                let bytes = fs::read(folder.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
                items.push((rel.clone(), sitesync_sdk::digest::sha256(&bytes)));
            }
            crate::branch::digest_of_hashes(items)
        };
        out.insert(site.clone(), Value::Str(digest));
    }
    Ok(json::to_string(&Value::Obj(out)))
}

/// Read a downloaded `sitesync-digests.json`: at most [`MAX_DIGESTS`]
/// bytes, strict JSON, one object of site names to build digests.
pub fn read_digests(bytes: &[u8]) -> Result<BTreeMap<String, String>, String> {
    if bytes.len() > MAX_DIGESTS {
        return Err(format!(
            "{ARTIFACT_FILE} is larger than {MAX_DIGESTS} bytes"
        ));
    }
    let v = json::parse_bytes(bytes, json::LIMITS).map_err(|e| format!("{ARTIFACT_FILE}: {e}"))?;
    let Value::Obj(o) = v else {
        return Err(format!("{ARTIFACT_FILE} is not an object"));
    };
    let mut out = BTreeMap::new();
    for (k, v) in o {
        if !valid_name(&k) {
            return Err(format!(
                "{ARTIFACT_FILE} names something that is not a site"
            ));
        }
        match v {
            Value::Str(d) if valid_digest(&d) => {
                out.insert(k, d);
            }
            _ => {
                return Err(format!(
                    "{ARTIFACT_FILE} gives {k} a value that is not a build digest"
                ));
            }
        }
    }
    Ok(out)
}

/// What Pages serves, as far as the adapter can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Served {
    /// The repository has no Pages site.
    Off,
    /// The `github-pages` environment holds no deployment.
    Nothing,
    /// A trusted run's deployment, with the digests it recorded.
    Trusted {
        run: u64,
        digests: BTreeMap<String, String>,
    },
    /// The served deployment's run has not finished, so it cannot be
    /// checked yet.
    Pending { run: u64, unknown: String },
    /// The adapter cannot tell which build is served: `digest` is one no
    /// build has, and `why` says what to do.
    Unknown { digest: String, why: String },
}

impl Served {
    /// What `status` answers for `site`: the digest, `None` for no copy,
    /// and a note.
    pub fn live(&self, site: &str) -> (Option<String>, Option<String>) {
        match self {
            Served::Off | Served::Nothing => (None, None),
            Served::Trusted { digests, .. } => (digests.get(site).cloned(), None),
            Served::Pending { run, unknown } => (
                Some(unknown.clone()),
                Some(format!(
                    "the run that made the served deployment, {}, has not finished; ask again when it has",
                    run
                )),
            ),
            Served::Unknown { digest, why } => (Some(digest.clone()), Some(why.clone())),
        }
    }
}

/// The digest no build has, for the deployment `parts` describe.
pub fn unknown_digest(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    h.update(UNKNOWN_TAG.as_bytes());
    for p in parts {
        h.update(b"\0");
        h.update(p.as_bytes());
    }
    format!("sha256:{}", hex(&h.finish()))
}

fn sha40(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Obj(o) => o.get(k).unwrap_or(&Value::Null),
        _ => &Value::Null,
    }
}

fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    match field(v, k) {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

fn id_of(v: &Value) -> Option<u64> {
    match field(v, "id") {
        Value::Int(n) if *n > 0 => Some(*n as u64),
        _ => None,
    }
}

/// A short, safe form of a value GitHub gave, for an error message.
fn shown(s: &str) -> String {
    if !s.is_empty()
        && s.len() <= 40
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        s.to_string()
    } else {
        "an unexpected value".to_string()
    }
}

/// The run a status's `log_url` names, when it has exactly the form
/// `https://github.com/<owner>/<repo>/actions/runs/<digits>`, optionally
/// followed by `/job/<digits>`.
pub fn run_of_link(url: &str, owner: &str, name: &str) -> Option<u64> {
    let rest = url.strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let (o, n, a, r, id) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let digits = |s: &str| !s.is_empty() && s.len() <= 19 && s.bytes().all(|b| b.is_ascii_digit());
    match (parts.next(), parts.next(), parts.next()) {
        (None, _, _) => {}
        (Some("job"), Some(job), None) if digits(job) => {}
        _ => return None,
    }
    if !o.eq_ignore_ascii_case(owner)
        || !n.eq_ignore_ascii_case(name)
        || a != "actions"
        || r != "runs"
        || !digits(id)
    {
        return None;
    }
    id.parse().ok().filter(|n| *n > 0)
}

/// A time GitHub gave, when it has exactly the form
/// `YYYY-MM-DDTHH:MM:SSZ`, so two such times compare as text.
fn stamp(s: Option<&str>) -> Option<&str> {
    let s = s?;
    let ok = s.len() == 20
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        });
    ok.then_some(s)
}

/// One run of the workflow on the default branch, newest first.
#[derive(Debug, Clone)]
pub struct TipRun {
    pub id: u64,
    pub done: bool,
    pub success: bool,
}

/// Workflow mode's view of one repository, with the run checks it has
/// already made.
pub struct Pages<'a, A: Api, C: Clock> {
    pub api: &'a mut A,
    pub clock: &'a mut C,
    owner: String,
    name: String,
    workflow: String,
    /// When waiting for a `Retry-After` must end.
    deadline: u64,
    default_branch: Option<String>,
    /// The digests file of a run's attempt, read once.
    files: HashMap<(u64, u64), Result<BTreeMap<String, String>, String>>,
    /// Whether the check for a tag named like the default branch passed.
    no_tag: bool,
}

impl<'a, A: Api, C: Clock> Pages<'a, A, C> {
    pub fn new(api: &'a mut A, clock: &'a mut C, owner: &str, name: &str, workflow: &str) -> Self {
        let deadline = clock.now();
        Pages {
            api,
            clock,
            owner: owner.to_string(),
            name: name.to_string(),
            workflow: workflow.to_string(),
            deadline,
            default_branch: None,
            files: HashMap::new(),
            no_tag: false,
        }
    }

    fn repo_path(&self, rest: &str) -> String {
        format!("repos/{}/{}{rest}", self.owner, self.name)
    }

    fn run_link(&self, id: u64) -> String {
        format!(
            "https://github.com/{}/{}/actions/runs/{id}",
            self.owner, self.name
        )
    }

    /// `GET`, waiting out a `403` or `429` answer's `Retry-After` until the
    /// deadline. `Ok(None)` for `404`.
    fn get(&mut self, path: &str) -> Result<Option<Value>, String> {
        loop {
            let r = self.api.get(path)?;
            match r.status {
                200 => {
                    return json::parse_bytes(&r.body, json::LIMITS)
                        .map(Some)
                        .map_err(|e| {
                            format!(
                                "GET {} gave an answer that is not JSON: {e}",
                                strip_query(path)
                            )
                        });
                }
                404 => return Ok(None),
                403 | 429 if r.retry_after.is_some() => {
                    let wait = r.retry_after.unwrap_or(0).max(1);
                    if self.clock.now() + wait > self.deadline {
                        return Err(format!(
                            "GitHub asked to wait {wait} seconds before GET {}, longer than the wait allows; run again later",
                            strip_query(path)
                        ));
                    }
                    self.clock.sleep(wait);
                }
                s => {
                    return Err(format!("GET {} answered HTTP {s}", strip_query(path)));
                }
            }
        }
    }

    fn need(&mut self, path: &str) -> Result<Value, String> {
        self.get(path)?
            .ok_or_else(|| format!("GET {} answered HTTP 404", strip_query(path)))
    }

    /// The repository's default branch.
    pub fn default_branch(&mut self) -> Result<String, String> {
        if let Some(b) = &self.default_branch {
            return Ok(b.clone());
        }
        let p = self.repo_path("");
        let v = self.need(&p)?;
        let b = text(&v, "default_branch")
            .filter(|b| valid_branch(b))
            .ok_or("GitHub gave the repository a default branch that is not a plain branch name")?
            .to_string();
        self.default_branch = Some(b.clone());
        Ok(b)
    }

    /// Refuse an environment that lets a branch other than `default` deploy.
    /// `Ok(false)` when the environment does not exist yet.
    fn check_environment(&mut self, default: &str) -> Result<bool, String> {
        if !self.no_tag {
            // A run for a tag named like the default branch reports that
            // name as its head_branch.
            let p = self.repo_path(&format!("/git/ref/tags/{default}"));
            if self.get(&p)?.is_some() {
                return Err(format!(
                    "the repository has a tag named {default}, like its default branch, so a run for that tag would look like a run on the branch; delete or rename the tag"
                ));
            }
            self.no_tag = true;
        }
        let p = self.repo_path("/environments/github-pages");
        let Some(env) = self.get(&p)? else {
            return Ok(false);
        };
        let open = "the github-pages environment lets branches other than the default branch deploy; in Settings, Environments, github-pages, set Deployment branches and tags to Selected branches and tags with only";
        let policy = field(&env, "deployment_branch_policy");
        if policy == &Value::Null {
            return Err(format!("{open} {default}"));
        }
        if field(policy, "protected_branches") != &Value::Bool(false)
            || field(policy, "custom_branch_policies") != &Value::Bool(true)
        {
            return Err(format!("{open} {default}"));
        }
        let p =
            self.repo_path("/environments/github-pages/deployment-branch-policies?per_page=100");
        let list = self.need(&p)?;
        let Value::Arr(items) = field(&list, "branch_policies") else {
            return Err(
                "GitHub gave the github-pages branch policies in an unexpected form".into(),
            );
        };
        let only_default = |i: &Value| {
            text(i, "name") == Some(default)
                && matches!(field(i, "type"), Value::Null | Value::Str(_))
                && text(i, "type").is_none_or(|t| t == "branch")
        };
        if items.is_empty() || !items.iter().all(only_default) {
            return Err(format!("{open} {default}"));
        }
        Ok(true)
    }

    /// Find what Pages serves. Errors are for a repository the adapter
    /// refuses or an API failure; a deployment that fails a check is
    /// [`Served::Unknown`].
    pub fn served(&mut self) -> Result<Served, String> {
        let default = self.default_branch()?;
        let p = self.repo_path("/pages");
        let Some(pages) = self.get(&p)? else {
            return Ok(Served::Off);
        };
        match text(&pages, "build_type") {
            Some("workflow") => {}
            other => {
                return Err(format!(
                    "the repository's Pages build type is {}, not workflow; set Settings, Pages, Source to GitHub Actions, or use branch mode",
                    other.map_or("not given".to_string(), shown)
                ));
            }
        }
        if !self.check_environment(&default)? {
            return Ok(Served::Nothing);
        }
        let p = self.repo_path(&format!(
            "/deployments?environment=github-pages&per_page={DEPLOYMENTS}"
        ));
        let Value::Arr(deps) = self.need(&p)? else {
            return Err("GitHub gave the deployments in an unexpected form".into());
        };
        if deps.is_empty() {
            return Ok(Served::Nothing);
        }
        let newest = id_of(&deps[0]).map(|i| i.to_string()).unwrap_or_default();
        for d in deps.iter().take(DEPLOYMENTS) {
            let Some(id) = id_of(d) else {
                return Err("GitHub gave a deployment without an id".into());
            };
            let p = self.repo_path(&format!("/deployments/{id}/statuses?per_page=1"));
            let Value::Arr(st) = self.need(&p)? else {
                return Err("GitHub gave a deployment's statuses in an unexpected form".into());
            };
            match st.first() {
                Some(s) if text(s, "state") == Some("success") => {
                    return self.check(d, id, s);
                }
                _ => continue,
            }
        }
        Ok(Served::Unknown {
            digest: unknown_digest(&["none succeeded", &newest]),
            why: format!(
                "none of the {DEPLOYMENTS} newest github-pages deployments succeeded, so the adapter cannot tell which build Pages serves"
            ),
        })
    }

    /// Apply the deployment and run checks to the served deployment. Who
    /// created the deployment is not checked: GitHub attributes a Pages
    /// deployment to the person whose push started the workflow. Trust
    /// rests on what the deployments API alone cannot forge: the linked
    /// run, when the deployment was made, and Pages' own status.
    fn check(&mut self, dep: &Value, id: u64, status: &Value) -> Result<Served, String> {
        let sha = text(dep, "sha").unwrap_or("");
        let unknown = |why: String| Served::Unknown {
            digest: unknown_digest(&["untrusted", &id.to_string(), sha]),
            why,
        };
        let not = |why: &str| {
            unknown(format!(
                "the deployment Pages serves is not trusted: {why}; sitesync trusts only a deployment made by the newest successful run of the deploy workflow on the default branch"
            ))
        };
        if !sha40(sha) {
            return Ok(not("its commit is not 40 hexadecimal characters"));
        }
        let Some(run) =
            text(status, "log_url").and_then(|u| run_of_link(u, &self.owner, &self.name))
        else {
            return Ok(not("its status does not link a run of this repository"));
        };
        // The run is read on every look, so a new attempt is never hidden
        // behind an earlier answer.
        let p = self.repo_path(&format!("/actions/runs/{run}"));
        let Some(r) = self.get(&p)? else {
            return Ok(not("the run it links does not exist"));
        };
        if text(&r, "status") != Some("completed") {
            return Ok(Served::Pending {
                run,
                unknown: unknown_digest(&["pending", &id.to_string(), sha]),
            });
        }
        if let Some(why) = self.run_problem(&r, sha)? {
            return Ok(not(&why));
        }
        let Some(attempt) = attempt_of(&r) else {
            return Ok(not("its run has no attempt number"));
        };
        let (began, ended) = (
            stamp(text(&r, "run_started_at")),
            stamp(text(&r, "updated_at")),
        );
        let within = |t: Option<&str>| matches!((began, t, ended), (Some(b), Some(m), Some(e)) if b <= m && m <= e);
        if !within(stamp(text(dep, "created_at"))) {
            return Ok(not(
                "it was not made while the latest attempt of the run it links was running",
            ));
        }
        if !within(stamp(text(status, "created_at"))) {
            return Ok(not(
                "its success status was not set while the latest attempt of the run it links was running",
            ));
        }
        let runs = self.recent_runs()?;
        let newest = runs.iter().find(|r| {
            text(r, "status") == Some("completed")
                && text(r, "conclusion") == Some("success")
                && matches!(text(r, "event"), Some("push" | "workflow_dispatch"))
        });
        if newest.and_then(id_of) != Some(run) {
            return Ok(not(
                "the run it links is not the newest successful run of the workflow on the default branch",
            ));
        }
        let began = began.unwrap_or_default();
        if runs.iter().any(|o| {
            id_of(o) != Some(run)
                && attempt_of(o).is_some_and(|a| a > 1)
                && stamp(text(o, "run_started_at")).is_some_and(|t| t > began)
        }) {
            return Ok(not(
                "an older run of the workflow was run again after it, so Pages may serve that run's build",
            ));
        }
        if !self.pages_succeeded(sha)? {
            return Ok(not("Pages does not report the deployment as succeeded"));
        }
        Ok(match self.digests_of(run, attempt) {
            Ok(digests) => Served::Trusted { run, digests },
            Err(why) => unknown(why),
        })
    }

    /// Why a completed run cannot have made a trusted deployment of `sha`.
    fn run_problem(&mut self, r: &Value, sha: &str) -> Result<Option<String>, String> {
        let default = self.default_branch()?;
        let want = format!(".github/workflows/{}", self.workflow);
        let path_ok = text(r, "path").is_some_and(|p| {
            p == want
                || p.strip_prefix(want.as_str()).is_some_and(|rest| {
                    rest == format!("@{default}") || rest == format!("@refs/heads/{default}")
                })
        });
        Ok(if !path_ok {
            Some(format!("its run is not a run of {want}"))
        } else if text(r, "head_branch") != Some(default.as_str()) {
            Some(format!("its run is not on the default branch, {default}"))
        } else if text(r, "head_sha") != Some(sha) {
            Some("its run built another commit".to_string())
        } else if !matches!(text(r, "event"), Some("push" | "workflow_dispatch")) {
            Some("its run was not started by a push or by hand".to_string())
        } else if text(r, "conclusion") != Some("success") {
            Some("its run did not succeed".to_string())
        } else {
            None
        })
    }

    /// The newest runs of the workflow on the default branch, newest
    /// created first.
    fn recent_runs(&mut self) -> Result<Vec<Value>, String> {
        let default = self.default_branch()?;
        let p = self.repo_path(&format!(
            "/actions/workflows/{}/runs?branch={default}&per_page={RUNS}",
            self.workflow
        ));
        let Some(v) = self.get(&p)? else {
            return Ok(Vec::new());
        };
        match field(&v, "workflow_runs") {
            Value::Arr(runs) => Ok(runs.clone()),
            _ => Err("GitHub gave the workflow's runs in an unexpected form".into()),
        }
    }

    /// Whether Pages' own record of the deployment of `sha` says it
    /// succeeded. Only Pages sets it.
    fn pages_succeeded(&mut self, sha: &str) -> Result<bool, String> {
        let p = self.repo_path(&format!("/pages/deployments/{sha}"));
        Ok(matches!(self.get(&p)?, Some(v) if text(&v, "status") == Some("succeed")))
    }

    /// The digests one attempt of a trusted run recorded, or why they
    /// cannot be read.
    fn digests_of(&mut self, run: u64, attempt: u64) -> Result<BTreeMap<String, String>, String> {
        let got = match self.files.get(&(run, attempt)) {
            Some(g) => g.clone(),
            None => {
                let g = self
                    .api
                    .digests(run, attempt)
                    .and_then(|b| read_digests(&b));
                self.files.insert((run, attempt), g.clone());
                g
            }
        };
        got.map_err(|e| {
            format!(
                "the {} artifact of run {} cannot be read ({e}); it may have expired, so run the deploy workflow again",
                artifact_name(attempt),
                self.run_link(run)
            )
        })
    }

    /// The newest run of the workflow for the default branch's tip, if any.
    pub fn tip_run(&mut self) -> Result<Option<TipRun>, String> {
        let default = self.default_branch()?;
        let p = self.repo_path(&format!("/branches/{default}"));
        let b = self.need(&p)?;
        let tip = text(field(&b, "commit"), "sha")
            .filter(|s| sha40(s))
            .ok_or("GitHub gave the default branch's tip in an unexpected form")?
            .to_string();
        let p = self.repo_path(&format!(
            "/actions/workflows/{}/runs?branch={default}&head_sha={tip}&per_page=1",
            self.workflow
        ));
        let Some(v) = self.get(&p)? else {
            return Err(format!(
                "GitHub has no workflow {} in .github/workflows/ on the default branch",
                self.workflow
            ));
        };
        let Value::Arr(runs) = field(&v, "workflow_runs") else {
            return Err("GitHub gave the workflow's runs in an unexpected form".into());
        };
        let Some(r) = runs.first() else {
            return Ok(None);
        };
        let id = id_of(r).ok_or("GitHub gave a run without an id")?;
        if text(r, "head_sha") != Some(tip.as_str()) {
            return Ok(None);
        }
        let done = text(r, "status") == Some("completed");
        Ok(Some(TipRun {
            id,
            done,
            success: done && text(r, "conclusion") == Some("success"),
        }))
    }

    /// The newest run of the workflow on the default branch, for a message.
    fn newest_run(&mut self) -> Result<Option<u64>, String> {
        let default = self.default_branch()?;
        let p = self.repo_path(&format!(
            "/actions/workflows/{}/runs?branch={default}&per_page=1",
            self.workflow
        ));
        Ok(match self.get(&p)? {
            Some(v) => match field(&v, "workflow_runs") {
                Value::Arr(r) => r.first().and_then(id_of),
                _ => None,
            },
            None => None,
        })
    }

    /// Wait up to `wait` seconds until Pages serves `digest` for `site`.
    /// Ends early when the result is known.
    pub fn wait_for(
        &mut self,
        site: &str,
        digest: &str,
        from: Option<&str>,
        wait: u64,
    ) -> Result<(), String> {
        let deadline = self.clock.now() + wait;
        self.deadline = deadline;
        loop {
            let served = self.served()?;
            if served == Served::Off {
                return Err("the repository has no Pages site; turn it on in Settings, Pages, with GitHub Actions as its source, then run the deploy workflow".into());
            }
            let pending = matches!(served, Served::Pending { .. });
            let (live, _) = served.live(site);
            if !pending && live.as_deref() == Some(digest) {
                return Ok(());
            }
            let tip = self.tip_run()?;
            if let (Some(t), Served::Trusted { run, .. }) = (&tip, &served)
                && t.id == *run
            {
                return Err(format!(
                    "the deploy workflow's run {} for the default branch's tip is served and recorded {} for {site}, but the plan's build is {digest}; the local build differs from the workflow's, so build the same way locally or plan from the workflow's output",
                    self.run_link(t.id),
                    live.as_deref().unwrap_or("no copy")
                ));
            }
            if !pending && live.as_deref() != from {
                return Err(format!(
                    "Pages now serves {} for {site}, which is neither the plan's {} nor its build {digest}; something was deployed after the plan, so run plan again",
                    live.as_deref().unwrap_or("no copy"),
                    from.unwrap_or("no copy")
                ));
            }
            if let Some(t) = &tip
                && t.done
                && !t.success
            {
                return Err(format!(
                    "the deploy workflow's run {} for the default branch's tip did not succeed; fix it, run it again, and run apply again",
                    self.run_link(t.id)
                ));
            }
            let now = self.clock.now();
            if now >= deadline {
                let named = match tip.map(|t| t.id) {
                    Some(id) => Some(id),
                    None => self.newest_run()?,
                };
                return Err(format!(
                    "Pages did not serve {digest} for {site} within {wait} seconds; {}. No record is written; run apply again when the workflow has deployed",
                    match named {
                        Some(id) => format!(
                            "the newest run of {} is {}",
                            self.workflow,
                            self.run_link(id)
                        ),
                        None => format!("{} has no run on the default branch", self.workflow),
                    }
                ));
            }
            self.clock.sleep(POLL.min(deadline - now));
        }
    }
}

/// `publish` in workflow mode: check the build folder against the planned
/// digest, then wait for the workflow's deployment.
pub fn publish<A: Api, C: Clock>(
    pages: &mut Pages<A, C>,
    site: &str,
    dir: &Path,
    digest: &str,
    from: Option<&str>,
    wait: u64,
) -> Result<(), String> {
    if !valid_digest(digest) || from.is_some_and(|f| !valid_digest(f)) {
        return Err("the request's digest or from is not a build digest".into());
    }
    let got = digest_folder(dir)?.digest;
    if got != digest {
        return Err(format!(
            "the build folder is {got}, not the planned {digest}; nothing was published"
        ));
    }
    pages.wait_for(site, digest, from, wait)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_included_answer_is_split() {
        let r = parse_included(
            b"HTTP/2.0 429 Too Many Requests\r\nRetry-After: 30\r\nX: y\r\n\r\n{\"a\":1}",
        )
        .unwrap();
        assert_eq!(r.status, 429);
        assert_eq!(r.retry_after, Some(30));
        assert_eq!(r.body, b"{\"a\":1}");
        let r = parse_included(b"HTTP/1.1 200 OK\nA: b\n\n[]").unwrap();
        assert_eq!(
            (r.status, r.retry_after, r.body.as_slice()),
            (200, None, &b"[]"[..])
        );
        assert!(parse_included(b"gh: not found").is_none());
    }

    #[test]
    fn only_a_run_link_of_the_exact_form_names_a_run() {
        let ok = |u: &str| run_of_link(u, "sam", "reading-list");
        assert_eq!(
            ok("https://github.com/sam/reading-list/actions/runs/12345"),
            Some(12345)
        );
        assert_eq!(
            ok("https://github.com/Sam/Reading-List/actions/runs/7"),
            Some(7)
        );
        assert_eq!(
            ok("https://github.com/sam/reading-list/actions/runs/12345/job/678"),
            Some(12345)
        );
        for bad in [
            "https://example.com/actions/runs/12345",
            "https://example.com/sam/reading-list/actions/runs/12345",
            "https://github.com/sam/reading-list/actions/runs/12a45",
            "https://github.com/sam/reading-list/actions/runs/12345/job/",
            "https://github.com/sam/reading-list/actions/runs/12345/job/1a",
            "https://github.com/sam/reading-list/actions/runs/12345/job/1/x",
            "https://github.com/sam/reading-list/actions/runs/12345/jobs/1",
            "https://github.com/sam/reading-list/actions/runs/12345/attempts/2",
            "https://github.com/sam/reading-list/actions/runs/12345/",
            "https://github.com/sam/reading-list/actions/runs/",
            "https://github.com/eve/reading-list/actions/runs/1",
            "http://github.com/sam/reading-list/actions/runs/1",
            "https://github.com/sam/reading-list/actions/runs/0",
            "https://github.com/sam/reading-list/actions/runs/99999999999999999999",
        ] {
            assert_eq!(ok(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_digests_file_with_a_duplicate_key_is_refused() {
        let d = format!("sha256:{}", "a".repeat(64));
        let f = format!(r#"{{"chat":"{d}","chat":"{d}"}}"#);
        assert!(read_digests(f.as_bytes()).is_err());
    }

    #[test]
    fn a_digests_file_with_a_bad_digest_is_refused() {
        for bad in [
            r#"{"chat":"sha256:zz"}"#.to_string(),
            format!(r#"{{"chat":"SHA256:{}"}}"#, "a".repeat(64)),
            r#"{"chat":1}"#.to_string(),
            format!(r#"{{"../x":"sha256:{}"}}"#, "a".repeat(64)),
            r#"["sha256:aa"]"#.to_string(),
        ] {
            assert!(read_digests(bad.as_bytes()).is_err(), "{bad}");
        }
        let good = format!(r#"{{"chat":"sha256:{}"}}"#, "a".repeat(64));
        assert_eq!(read_digests(good.as_bytes()).unwrap().len(), 1);
    }

    #[test]
    fn an_oversized_digests_file_is_refused() {
        let mut f = format!(r#"{{"chat":"sha256:{}"}}"#, "a".repeat(64)).into_bytes();
        f.resize(MAX_DIGESTS + 1, b' ');
        assert!(read_digests(&f).unwrap_err().contains("larger"));
    }

    #[test]
    fn an_unknown_digest_is_a_digest_and_differs_by_deployment() {
        let a = unknown_digest(&["untrusted", "1"]);
        assert!(valid_digest(&a));
        assert_ne!(a, unknown_digest(&["untrusted", "2"]));
    }

    /// A stand-in for GitHub held in memory: each path has a list of
    /// answers, and the last one repeats.
    #[derive(Default)]
    struct FakeApi {
        answers: HashMap<String, Vec<Resp>>,
        calls: HashMap<String, usize>,
        /// A path whose answer follows how often another path was asked.
        follows: HashMap<String, String>,
        files: HashMap<u64, Vec<u8>>,
        downloads: usize,
    }

    fn ok200(body: &str) -> Resp {
        Resp {
            status: 200,
            retry_after: None,
            body: body.as_bytes().to_vec(),
        }
    }

    impl FakeApi {
        fn set(&mut self, path: &str, answers: Vec<Resp>) {
            self.answers.insert(path.to_string(), answers);
        }
        fn body(&mut self, path: &str, body: &str) {
            self.set(path, vec![ok200(body)]);
        }
        fn count(&self, path: &str) -> usize {
            self.calls.get(path).copied().unwrap_or(0)
        }
    }

    impl Api for FakeApi {
        fn get(&mut self, path: &str) -> Result<Resp, String> {
            let n = self.calls.entry(path.to_string()).or_default();
            *n += 1;
            let mut n = *n;
            if let Some(leader) = self.follows.get(path) {
                n = self.count(leader).max(1);
            }
            let Some(list) = self.answers.get(path) else {
                return Ok(Resp {
                    status: 404,
                    retry_after: None,
                    body: b"{}".to_vec(),
                });
            };
            Ok(list[(n - 1).min(list.len() - 1)].clone())
        }
        fn digests(&mut self, run: u64, attempt: u64) -> Result<Vec<u8>, String> {
            self.downloads += 1;
            assert_eq!(attempt, 1);
            self.files
                .get(&run)
                .cloned()
                .ok_or("no valid artifacts found".into())
        }
    }

    /// A clock that counts the seconds it is asked to sleep.
    #[derive(Default)]
    struct FakeClock {
        t: u64,
        sleeps: Vec<u64>,
    }

    impl Clock for FakeClock {
        fn now(&self) -> u64 {
            self.t
        }
        fn sleep(&mut self, secs: u64) {
            self.sleeps.push(secs);
            self.t += secs;
        }
    }

    const R: &str = "repos/sam/reading-list";
    const DEPS: &str = "repos/sam/reading-list/deployments?environment=github-pages&per_page=30";
    const NEWEST: &str =
        "repos/sam/reading-list/actions/workflows/pages.yml/runs?branch=main&per_page=100";

    fn d(c: char) -> String {
        format!("sha256:{}", c.to_string().repeat(64))
    }

    fn sha(c: char) -> String {
        c.to_string().repeat(40)
    }

    /// The deployments list for `(deployment, sha)` pairs; deployment `n`
    /// is made by run `n + 100`.
    fn deps(api: &mut FakeApi, list: &[(u64, char)]) -> String {
        for (id, c) in list {
            let run = id + 100;
            api.body(
                &format!("{R}/deployments/{id}/statuses?per_page=1"),
                &format!(
                    r#"[{{"state":"success","created_at":"2026-12-14T10:0{id}:40Z","creator":{{"login":"sam"}},"log_url":"https://github.com/sam/reading-list/actions/runs/{run}/job/{}"}}]"#,
                    run + 7000
                ),
            );
            api.body(
                &format!("{R}/actions/runs/{run}"),
                &format!(
                    r#"{{"path":".github/workflows/pages.yml","head_branch":"main","head_sha":"{}","event":"push","status":"completed","conclusion":"success","run_attempt":1,"run_started_at":"2026-12-14T10:0{id}:00Z","updated_at":"2026-12-14T10:0{id}:50Z"}}"#,
                    sha(*c)
                ),
            );
            api.body(
                &format!("{R}/pages/deployments/{}", sha(*c)),
                r#"{"status":"succeed"}"#,
            );
            api.files.insert(
                run,
                format!(r#"{{"reading-list":"{}"}}"#, d(*c)).into_bytes(),
            );
        }
        let items: Vec<String> = list
            .iter()
            .map(|(id, c)| {
                format!(
                    r#"{{"id":{id},"sha":"{}","created_at":"2026-12-14T10:0{id}:30Z","creator":{{"login":"sam"}}}}"#,
                    sha(*c)
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    }

    /// A repository on `main` with Pages by workflow, the tip `tip` with a
    /// run in progress, and `served` deployments in turn.
    fn repo(served: &[&[(u64, char)]], tip: char) -> FakeApi {
        let mut api = FakeApi::default();
        api.body(R, r#"{"default_branch":"main"}"#);
        api.body(&format!("{R}/pages"), r#"{"build_type":"workflow"}"#);
        api.body(
            &format!("{R}/environments/github-pages"),
            r#"{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}"#,
        );
        api.body(
            &format!("{R}/environments/github-pages/deployment-branch-policies?per_page=100"),
            r#"{"branch_policies":[{"name":"main","type":"branch"}]}"#,
        );
        let lists: Vec<Resp> = served.iter().map(|l| ok200(&deps(&mut api, l))).collect();
        api.set(DEPS, lists);
        // The newest successful run is the one that made the newest
        // deployment the list shows at the time.
        let newest: Vec<Resp> = served
            .iter()
            .map(|l| {
                ok200(&match l.first() {
                    Some((id, _)) => format!(
                        r#"{{"workflow_runs":[{{"id":{},"event":"push","status":"completed","conclusion":"success","run_attempt":1,"run_started_at":"2026-12-14T10:0{id}:00Z"}}]}}"#,
                        id + 100
                    ),
                    None => r#"{"workflow_runs":[]}"#.to_string(),
                })
            })
            .collect();
        api.set(NEWEST, newest);
        api.follows.insert(NEWEST.to_string(), DEPS.to_string());
        api.body(
            &format!("{R}/branches/main"),
            &format!(r#"{{"commit":{{"sha":"{}"}}}}"#, sha(tip)),
        );
        api.body(
            &format!("{R}/actions/workflows/pages.yml/runs?branch=main&head_sha={}&per_page=1", sha(tip)),
            &format!(r#"{{"workflow_runs":[{{"id":999,"head_sha":"{}","status":"in_progress","conclusion":null}}]}}"#, sha(tip)),
        );
        api.body(
            &format!("{R}/actions/workflows/pages.yml/runs?branch=main&per_page=1"),
            r#"{"workflow_runs":[{"id":999}]}"#,
        );
        api
    }

    fn wait(
        api: &mut FakeApi,
        clock: &mut FakeClock,
        digest: &str,
        from: Option<&str>,
        secs: u64,
    ) -> Result<(), String> {
        let mut p = Pages::new(api, clock, "sam", "reading-list", "pages.yml");
        p.wait_for("reading-list", digest, from, secs)
    }

    #[test]
    fn an_already_deployed_build_ends_the_wait_at_once() {
        let mut api = repo(&[&[(1, 'a')]], 'a');
        let mut clock = FakeClock::default();
        wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 240).unwrap();
        assert!(clock.sleeps.is_empty());
    }

    #[test]
    fn publish_waits_every_15_seconds_until_the_deployment() {
        let mut api = repo(
            &[&[(1, 'b')], &[(1, 'b')], &[(1, 'b')], &[(2, 'a'), (1, 'b')]],
            'a',
        );
        let mut clock = FakeClock::default();
        wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 240).unwrap();
        assert_eq!(clock.sleeps, [15, 15, 15]);
        assert_eq!(api.count(DEPS), 4);
        // Each run is read on every look, but its digests only once.
        assert_eq!(api.count(&format!("{R}/actions/runs/101")), 3);
        assert_eq!(api.downloads, 2);
    }

    #[test]
    fn no_deployment_within_the_wait_names_the_newest_run() {
        let mut api = repo(&[&[(1, 'b')]], 'a');
        let mut clock = FakeClock::default();
        let e = wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 40).unwrap_err();
        assert_eq!(clock.sleeps, [15, 15, 10]);
        assert!(
            e.contains("within 40 seconds") && e.contains("actions/runs/999"),
            "{e}"
        );
    }

    #[test]
    fn a_first_publish_waits_while_no_deployment_exists() {
        let mut api = repo(&[&[], &[(1, 'a')]], 'a');
        let mut clock = FakeClock::default();
        wait(&mut api, &mut clock, &d('a'), None, 240).unwrap();
        assert_eq!(clock.sleeps, [15]);
    }

    #[test]
    fn a_served_run_that_has_not_finished_keeps_publish_waiting() {
        let mut api = repo(&[&[(1, 'b')], &[(2, 'a'), (1, 'b')]], 'a');
        let running = r#"{"path":".github/workflows/pages.yml","head_branch":"main","head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","event":"push","status":"in_progress","conclusion":null}"#;
        let done = String::from_utf8(
            api.answers[&format!("{R}/actions/runs/102")][0]
                .body
                .clone(),
        )
        .unwrap();
        api.set(
            &format!("{R}/actions/runs/102"),
            vec![ok200(running), ok200(&done)],
        );
        let mut clock = FakeClock::default();
        wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 240).unwrap();
        assert_eq!(clock.sleeps, [15, 15]);
    }

    #[test]
    fn retry_after_is_waited_out_within_the_wait() {
        let mut api = repo(&[&[(1, 'a')]], 'a');
        let list = api.answers[DEPS][0].clone();
        api.set(
            DEPS,
            vec![
                Resp {
                    status: 429,
                    retry_after: Some(30),
                    body: b"{}".to_vec(),
                },
                Resp {
                    status: 403,
                    retry_after: Some(20),
                    body: b"{}".to_vec(),
                },
                list,
            ],
        );
        let mut clock = FakeClock::default();
        wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 240).unwrap();
        assert_eq!(clock.sleeps, [30, 20]);
    }

    #[test]
    fn retry_after_past_the_wait_fails() {
        let mut api = repo(&[&[(1, 'a')]], 'a');
        api.set(
            DEPS,
            vec![Resp {
                status: 429,
                retry_after: Some(600),
                body: b"{}".to_vec(),
            }],
        );
        let mut clock = FakeClock::default();
        let e = wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 240).unwrap_err();
        assert!(e.contains("600 seconds"), "{e}");
        assert!(clock.sleeps.is_empty());
        // A 403 without Retry-After is a refusal, not a rate limit.
        api.set(
            DEPS,
            vec![Resp {
                status: 403,
                retry_after: None,
                body: b"{}".to_vec(),
            }],
        );
        let e = wait(&mut api, &mut clock, &d('a'), Some(&d('b')), 240).unwrap_err();
        assert!(e.contains("HTTP 403"), "{e}");
    }

    #[test]
    fn status_reads_no_more_than_once_without_waiting() {
        let mut api = repo(&[&[(1, 'a')]], 'a');
        api.set(
            DEPS,
            vec![Resp {
                status: 429,
                retry_after: Some(5),
                body: b"{}".to_vec(),
            }],
        );
        let mut clock = FakeClock::default();
        let mut p = Pages::new(&mut api, &mut clock, "sam", "reading-list", "pages.yml");
        assert!(p.served().is_err());
        assert!(clock.sleeps.is_empty());
    }
}
