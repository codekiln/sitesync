//! A live run: for each host, make the test site, deploy a throwaway copy,
//! plan again, write rows, pull, check, pull again, tear down, and report.
//!
//! Every step is recorded in `live/<run>/state.json` before and after it
//! runs, so a run that stops for the agent continues with
//! `sitesync-live resume ORDER`, and a run that stops for any other reason
//! is finished with `sitesync-live teardown --run RUN`.

use crate::adapters::{self, File, Live, env_of, with_env};
use crate::harness::{self, Kind, Next};
use crate::report::{self, Line, Outcome, reason};
use crate::{Env, cmd, fsx, ids, testsite, text};
use sitesync_sdk::adapter::Adapters;
use sitesync_sdk::agent::{By, Ctx, Stop};
use sitesync_sdk::git::Git;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;
use sitesync_sdk::publish;
use sitesync_sdk::site::Site;
use sitesync_sdk::sync::{self, AdapterPull, ResumeDone};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The hosts a run can test, in the order that switches agents once:
/// Pages needs none, then Claude Code, then Codex.
pub const HOSTS: &[&str] = &["pages", "claude", "chatgpt"];

/// The steps of one host, in order.
pub fn steps(full: bool) -> Vec<&'static str> {
    let mut v = vec![
        "prepare",
        "deploy",
        "plan-again",
        "rows",
        "pull",
        "check",
        "pull-again",
    ];
    if full {
        v.push("second-publish");
    }
    v.push("teardown");
    v
}

/// How a command ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    /// Every step passed or did not apply.
    Pass,
    /// A step failed or was skipped, or the person declined.
    Fail,
    /// An agent must carry out the order; its folder was printed.
    Agent(PathBuf),
}

/// A run's state, kept in `state.json`.
#[derive(Debug, Clone)]
pub struct State {
    pub run: String,
    pub checkout: PathBuf,
    pub repo_name: String,
    pub hosts: Vec<String>,
    pub keep: bool,
    pub full: bool,
    /// Milliseconds since 1970 at the start, which orders the seed
    /// migration, and the same moment as text.
    pub started_ms: u64,
    pub started_at: String,
    /// `host/step` to (outcome word, code).
    pub outcomes: BTreeMap<String, (String, String)>,
    /// `host/step` to the part of the step that is under way.
    pub sub: BTreeMap<String, String>,
    /// The order the run waits for: (folder, host, step).
    pub pending: Option<(PathBuf, String, String)>,
    /// What the run created, each recorded before and after it is made:
    /// `branch`, `issue:<n>`, `artifact`, with their values.
    pub created: BTreeMap<String, String>,
    pub rounds: u64,
    pub writes: u64,
}

fn s(x: &str) -> Value {
    Value::Str(x.into())
}

fn map(m: &BTreeMap<String, String>) -> Value {
    Value::Obj(m.iter().map(|(k, v)| (k.clone(), s(v))).collect())
}

impl State {
    fn to_value(&self) -> Value {
        obj([
            ("v", Value::Int(1)),
            ("run", s(&self.run)),
            ("checkout", s(&text(&self.checkout))),
            ("repo", s(&self.repo_name)),
            (
                "hosts",
                Value::Arr(self.hosts.iter().map(|h| s(h)).collect()),
            ),
            ("keep", Value::Bool(self.keep)),
            ("full", Value::Bool(self.full)),
            ("started_ms", Value::Int(self.started_ms as i64)),
            ("started_at", s(&self.started_at)),
            (
                "outcomes",
                Value::Obj(
                    self.outcomes
                        .iter()
                        .map(|(k, (w, c))| (k.clone(), Value::Arr(vec![s(w), s(c)])))
                        .collect(),
                ),
            ),
            ("sub", map(&self.sub)),
            (
                "pending",
                match &self.pending {
                    None => Value::Null,
                    Some((o, h, st)) => Value::Arr(vec![s(&text(o)), s(h), s(st)]),
                },
            ),
            ("created", map(&self.created)),
            ("rounds", Value::Int(self.rounds as i64)),
            ("writes", Value::Int(self.writes as i64)),
        ])
    }

    fn from_value(v: &Value) -> Result<State, String> {
        let bad = |k: &str| format!("the run's state.json: {k} is malformed");
        let Value::Obj(o) = v else {
            return Err(bad("text"));
        };
        let st = |k: &str| match o.get(k) {
            Some(Value::Str(x)) => Ok(x.clone()),
            _ => Err(bad(k)),
        };
        let int = |k: &str| match o.get(k) {
            Some(Value::Int(x)) if *x >= 0 => Ok(*x as u64),
            _ => Err(bad(k)),
        };
        let boolean = |k: &str| match o.get(k) {
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(bad(k)),
        };
        let strmap = |k: &str| -> Result<BTreeMap<String, String>, String> {
            match o.get(k) {
                Some(Value::Obj(m)) => m
                    .iter()
                    .map(|(a, b)| match b {
                        Value::Str(b) => Ok((a.clone(), b.clone())),
                        _ => Err(bad(k)),
                    })
                    .collect(),
                _ => Err(bad(k)),
            }
        };
        let outcomes = match o.get("outcomes") {
            Some(Value::Obj(m)) => m
                .iter()
                .map(|(k, v)| match v {
                    Value::Arr(a) => match (a.first(), a.get(1)) {
                        (Some(Value::Str(w)), Some(Value::Str(c))) => {
                            Ok((k.clone(), (w.clone(), c.clone())))
                        }
                        _ => Err(bad("outcomes")),
                    },
                    _ => Err(bad("outcomes")),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err(bad("outcomes")),
        };
        let hosts = match o.get("hosts") {
            Some(Value::Arr(a)) => a
                .iter()
                .map(|h| match h {
                    Value::Str(h) if HOSTS.contains(&h.as_str()) => Ok(h.clone()),
                    _ => Err(bad("hosts")),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err(bad("hosts")),
        };
        let pending = match o.get("pending") {
            Some(Value::Null) => None,
            Some(Value::Arr(a)) => match (a.first(), a.get(1), a.get(2)) {
                (Some(Value::Str(p)), Some(Value::Str(h)), Some(Value::Str(x))) => {
                    Some((PathBuf::from(p), h.clone(), x.clone()))
                }
                _ => return Err(bad("pending")),
            },
            _ => return Err(bad("pending")),
        };
        let run = st("run")?;
        if !testsite::valid_run(&run) {
            return Err(bad("run"));
        }
        Ok(State {
            run,
            checkout: PathBuf::from(st("checkout")?),
            repo_name: st("repo")?,
            hosts,
            keep: boolean("keep")?,
            full: boolean("full")?,
            started_ms: int("started_ms")?,
            started_at: st("started_at")?,
            outcomes,
            sub: strmap("sub")?,
            pending,
            created: strmap("created")?,
            rounds: int("rounds")?,
            writes: int("writes")?,
        })
    }
}

/// A run's folders, all under `<state root>/live/<run>/`.
pub struct Dirs {
    pub run: PathBuf,
    pub repo: PathBuf,
    pub site: PathBuf,
    pub state: PathBuf,
    pub adapters: PathBuf,
    pub log: PathBuf,
}

pub fn dirs(env: &Env, run: &str) -> Dirs {
    let d = env.state_root().join("live").join(run);
    Dirs {
        repo: d.join("repo"),
        site: d.join("repo").join(testsite::SITE),
        state: d.join("state"),
        adapters: d.join("adapters.json"),
        log: d.join("log.txt"),
        run: d,
    }
}

/// What a run needs while it goes.
pub struct Runner<'a> {
    pub env: &'a Env,
    pub st: State,
    pub dirs: Dirs,
    /// The result of the core order that `resume` finished.
    resumed: Option<Result<ResumeDone, Stop>>,
    /// The rounds of the harness order that `resume` finished.
    harness: Option<harness::Resumed>,
    pub out: Vec<String>,
}

/// A step's result.
enum Step {
    Done(Outcome),
    Agent(PathBuf),
}

/// Map a failure to a step outcome, logging its text.
fn failed(r: &mut Runner, code: &str, msg: &str) -> Step {
    r.log(msg);
    Step::Done(Outcome::Fail(reason(code)))
}

impl<'a> Runner<'a> {
    pub fn log(&self, line: &str) {
        let mut text = fs::read_to_string(&self.dirs.log).unwrap_or_default();
        text.push_str(line);
        text.push('\n');
        let _ = fsx::write_private(&self.dirs.log, text.as_bytes());
    }

    pub fn save(&self) -> Result<(), String> {
        let mut t = json::to_string(&self.st.to_value());
        t.push('\n');
        fsx::write_private(&self.dirs.run.join("state.json"), t.as_bytes())
    }

    fn site(&self) -> Result<Site, String> {
        Site::open(&self.dirs.site)?.with_state(Some(&self.dirs.state))
    }

    fn adapters(&self) -> Result<Adapters, String> {
        Adapters::load(&self.dirs.adapters, &self.dirs.repo)
    }

    fn git(&self) -> Git {
        Git::new(&self.dirs.repo, self.env.child_env())
    }

    fn repo_git(&self, args: &[&str]) -> Result<String, String> {
        cmd::need(
            "git",
            &[
                &[
                    "-c",
                    "user.name=sitesync-live",
                    "-c",
                    "user.email=sitesync-live@example.invalid",
                ],
                args,
            ]
            .concat(),
            &self.dirs.repo,
            &self.env.child_env(),
        )
    }

    fn gh(&self, args: &[&str]) -> Result<cmd::Out, String> {
        cmd::run("gh", args, &self.dirs.run, &self.env.child_env(), None)
    }

    /// Add every private id in `texts` to the live-id list.
    fn list_ids(&self, texts: &[&str]) -> Result<(), String> {
        let found: Vec<String> = texts.iter().flat_map(|t| ids::scan(t)).collect();
        ids::add(&self.env.ids_file(), &found).map(|_| ())
    }

    fn key(host: &str, step: &str) -> String {
        format!("{host}/{step}")
    }

    fn sub(&self, host: &str, step: &str) -> String {
        self.st
            .sub
            .get(&Self::key(host, step))
            .cloned()
            .unwrap_or_default()
    }

    fn set_sub(&mut self, host: &str, step: &str, sub: &str) -> Result<(), String> {
        self.st.sub.insert(Self::key(host, step), sub.into());
        self.save()
    }

    /// Run a core command with orders that name this run, or take the
    /// result of the order `resume` finished.
    fn core(
        &mut self,
        f: impl FnOnce(&mut Ctx, &Git) -> Result<ResumeDone, Stop>,
    ) -> Result<Result<ResumeDone, PathBuf>, String> {
        let r = match self.resumed.take() {
            Some(r) => r,
            None => {
                let site = self.site()?;
                let adapters = self.adapters()?;
                let git = self.git();
                let mut ctx = Ctx::new(
                    &site,
                    &adapters,
                    &self.env.orders_dir(),
                    Duration::from_secs(300),
                )?;
                ctx.by = By::live(&self.st.run);
                ctx.default_branch = Some("main".into());
                f(&mut ctx, &git)
            }
        };
        match r {
            Ok(d) => Ok(Ok(d)),
            Err(Stop::Agent { dir, .. }) => Ok(Err(dir)),
            Err(Stop::Failed(e)) => Err(e),
        }
    }

    fn plan(&mut self, host: &str) -> Result<Result<publish::Plan, PathBuf>, String> {
        let out = self.dirs.state.join(format!("plan-{host}.json"));
        let only = vec![host.to_string()];
        Ok(
            match self.core(|ctx, git| {
                publish::plan(ctx, git, &out, &only, None).map(|(p, o)| ResumeDone::Plan(p, o))
            })? {
                Ok(ResumeDone::Plan(p, _)) => Ok(p),
                Ok(_) => return Err("a plan order ended as another command".into()),
                Err(o) => Err(o),
            },
        )
    }

    fn apply(&mut self, host: &str) -> Result<Option<PathBuf>, String> {
        let plan = self.dirs.state.join(format!("plan-{host}.json"));
        Ok(
            match self.core(|ctx, git| {
                publish::apply(ctx, git, &plan, Some("main"), None).map(ResumeDone::Apply)
            })? {
                Ok(ResumeDone::Apply(_)) => None,
                Ok(_) => return Err("an apply order ended as another command".into()),
                Err(o) => Some(o),
            },
        )
    }

    fn pull(&mut self, host: &str) -> Result<Result<sync::AdapterPullReport, PathBuf>, String> {
        let h = host.to_string();
        Ok(
            match self.core(|ctx, git| {
                sync::pull(
                    ctx,
                    git,
                    &AdapterPull {
                        copy: &h,
                        collection: None,
                        allow_removal: false,
                        allow_large_files: false,
                        default_branch: Some("main"),
                        allow_dirty: false,
                        detailed_exitcode: false,
                    },
                    None,
                )
                .map(ResumeDone::Pull)
            })? {
                Ok(ResumeDone::Pull(r)) => Ok(r),
                Ok(_) => return Err("a pull order ended as another command".into()),
                Err(o) => Err(o),
            },
        )
    }

    fn entry(&self, host: &str) -> Result<Value, String> {
        let f = File::read(&self.dirs.adapters)?;
        f.get(&format!("{}#{host}", text(&self.dirs.site)))
            .cloned()
            .ok_or_else(|| format!("the run's adapters file has no {host} entry"))
    }

    fn fork(&self) -> Result<String, String> {
        env_of(&self.entry("pages")?, "SITESYNC_PAGES_REPO").ok_or("no Pages repository".into())
    }

    fn remote(&self) -> Result<String, String> {
        let e = self.entry("pages")?;
        Ok(match env_of(&e, "SITESYNC_PAGES_REMOTE") {
            Some(r) => r,
            None => format!("https://github.com/{}.git", self.fork()?),
        })
    }

    fn branch(&self) -> String {
        format!("sitesync-live-{}", self.st.run)
    }

    /// The tip of the run's Pages branch, if it exists.
    fn branch_tip(&self) -> Result<Option<String>, String> {
        let r = self.remote()?;
        let refname = format!("refs/heads/{}", self.branch());
        let out = cmd::need(
            "git",
            &["ls-remote", &r, &refname],
            &self.dirs.run,
            &self.env.child_env(),
        )?;
        Ok(out.split_whitespace().next().map(str::to_string))
    }

    fn slug(&self) -> Option<String> {
        self.st
            .created
            .get("artifact")
            .filter(|s| !s.is_empty())
            .cloned()
    }

    fn live(&self) -> Result<Live, String> {
        Live::read(&self.env.live_file())
    }

    fn harness_order(
        &mut self,
        kind: Kind,
        rounds: &[sitesync_sdk::agent::Round],
        calls: Vec<sitesync_sdk::protocol::Call>,
        target: &[String],
    ) -> Result<Step, String> {
        let site = self.site()?;
        let o = harness::write(
            &site,
            &self.env.orders_dir(),
            &self.st.run,
            kind,
            rounds,
            calls,
            target,
            Value::Null,
        )?;
        Ok(Step::Agent(o))
    }

    /// The rounds of a finished harness order of `kind`, if `resume` just
    /// took one.
    fn harness_rounds(&mut self, kind: Kind) -> Result<Vec<sitesync_sdk::agent::Round>, String> {
        match self.harness.take() {
            None => Ok(Vec::new()),
            Some(h) if h.kind == kind => Ok(h.rounds),
            Some(_) => Err("the finished harness order is not the one this step waits for".into()),
        }
    }

    fn targets(&self, host: &str) -> Result<Vec<String>, String> {
        Ok(match host {
            "claude" => self.slug().into_iter().collect(),
            "chatgpt" => self.live()?.chatgpt_project.into_iter().collect(),
            _ => vec![],
        })
    }

    // ---- the steps ----

    fn prepare(&mut self, host: &str) -> Result<Step, String> {
        match host {
            "pages" => {
                let fork = self.fork()?;
                let o = self.gh(&[
                    "repo",
                    "view",
                    &fork,
                    "--json",
                    "hasIssuesEnabled",
                    "--jq",
                    ".hasIssuesEnabled",
                ])?;
                if !o.ok {
                    return Ok(failed(self, "host-error", &o.stderr));
                }
                if o.stdout.trim() != "true" {
                    return Ok(failed(self, "issues-off", "the fork's Issues are off"));
                }
                if let Err(e) = self.template() {
                    return Ok(failed(
                        self,
                        "template-missing",
                        &format!("sync your fork: {e}"),
                    ));
                }
                let o = self.gh(&[
                    "label", "list", "--repo", &fork, "--json", "name", "--jq", ".[].name",
                    "--limit", "500",
                ])?;
                if !o.ok {
                    return Ok(failed(self, "host-error", &o.stderr));
                }
                let have: Vec<&str> = o.stdout.lines().collect();
                for l in sitesync_pages::labels(testsite::SITE, "notes") {
                    if !have.contains(&l.as_str()) {
                        let c = self.gh(&["label", "create", &l, "--repo", &fork])?;
                        self.st.writes += 1;
                        if !c.ok {
                            return Ok(failed(self, "host-error", &c.stderr));
                        }
                    }
                }
                Ok(Step::Done(Outcome::Pass(None)))
            }
            "chatgpt" => {
                let live = self.live()?;
                let project = live
                    .chatgpt_project
                    .clone()
                    .ok_or("live.json names no ChatGPT test Site; run mise run adapters:init --hosts chatgpt")?;
                let rounds = self.harness_rounds(Kind::ChatgptCheck)?;
                match harness::chatgpt_check(&project, &live.chatgpt_title, &rounds) {
                    Next::Calls(c) => {
                        self.harness_order(Kind::ChatgptCheck, &rounds, c, &[project])
                    }
                    Next::Done(_) => Ok(Step::Done(Outcome::Pass(None))),
                    Next::Fail(code, t) => Ok(failed(self, code, &t)),
                }
            }
            _ => Ok(Step::Done(Outcome::NotApplicable(None))),
        }
    }

    /// The test site's issue form on the fork's default branch.
    fn template(&self) -> Result<sitesync_pages::template::Template, String> {
        let fork = self.fork()?;
        let path = format!("repos/{fork}/contents/.github/ISSUE_TEMPLATE/live-test-note.yml");
        let o = self.gh(&["api", "-H", "Accept: application/vnd.github.raw", &path])?;
        if !o.ok {
            return Err(
                "no .github/ISSUE_TEMPLATE/live-test-note.yml on the default branch".into(),
            );
        }
        sitesync_pages::template::parse(&o.stdout)
    }

    fn build(&self, host: &str) -> Result<(), String> {
        let forms = match host {
            "pages" => Some(format!("https://github.com/{}/issues/new", self.fork()?)),
            _ => None,
        };
        let project = self.live()?.chatgpt_project;
        fsx::secure_dir(&self.dirs.state.join("dist"))?;
        testsite::build(
            &self.dirs.state.join("dist"),
            host,
            &self.st.run,
            forms.as_deref(),
            project.as_deref(),
            self.st.started_ms,
            &self.st.started_at,
        )?;
        // The build carries the rows in git, so a second publish after a
        // merged pull has something new to publish.
        for c in ["notes", "marks"] {
            let from = self.dirs.site.join("data").join(format!("{c}.jsonl"));
            let rel = if host == "chatgpt" {
                "dist/data"
            } else {
                "data"
            };
            let to = self.dirs.state.join("dist").join(host).join(rel);
            fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            fs::copy(&from, to.join(format!("{c}.jsonl")))
                .map_err(|e| format!("{}: {e}", from.display()))?;
        }
        Ok(())
    }

    fn deploy(&mut self, host: &str, step: &str) -> Result<Step, String> {
        if self.sub(host, step).is_empty() {
            // An earlier host's pull left the test repository on its own
            // branch; apply publishes only from the default branch.
            self.repo_git(&["checkout", "--quiet", "main"])?;
            self.build(host)?;
            match host {
                "pages" => {
                    self.st.created.insert("branch".into(), String::new());
                }
                "claude" => {
                    self.st.created.insert("artifact".into(), String::new());
                }
                _ => {}
            }
            self.set_sub(host, step, "plan")?;
        }
        if self.sub(host, step) == "plan" {
            let p = match self.plan(host)? {
                Ok(p) => p,
                Err(o) => return Ok(Step::Agent(o)),
            };
            let publishes = p
                .steps
                .iter()
                .filter(|s| s.op == publish::StepOp::Publish)
                .count();
            if publishes != 1 || p.steps.len() != 1 {
                return Ok(failed(
                    self,
                    "publish-count",
                    &format!("the plan has {} steps", p.steps.len()),
                ));
            }
            self.set_sub(host, step, "apply")?;
        }
        if let Some(o) = self.apply(host)? {
            return Ok(Step::Agent(o));
        }
        self.st.writes += 1;
        self.after_publish(host)?;
        Ok(Step::Done(Outcome::Pass(None)))
    }

    /// Record what a publish made, and list its private ids.
    fn after_publish(&mut self, host: &str) -> Result<(), String> {
        let rec = self.dirs.state.join("records").join(format!("{host}.json"));
        let bytes = fs::read(&rec).map_err(|e| format!("{}: {e}", rec.display()))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        self.list_ids(&[&text])?;
        let v = json::parse_bytes(&bytes, json::LIMITS).map_err(|e| e.to_string())?;
        let field = |k: &str| match &v {
            Value::Obj(o) => match o.get(k) {
                Some(Value::Str(x)) => x.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        };
        let (address, host_id) = (field("address"), field("host_id"));
        ids::add(&self.env.ids_file(), &[address, host_id.clone()])?;
        match host {
            "pages" => {
                let tip = self.branch_tip()?.unwrap_or_default();
                self.st.created.insert("branch".into(), tip);
            }
            "claude" => {
                self.st.created.insert("artifact".into(), host_id);
            }
            _ => {}
        }
        self.save()
    }

    fn plan_again(&mut self, host: &str) -> Result<Step, String> {
        match self.plan(host)? {
            Err(o) => Ok(Step::Agent(o)),
            Ok(p) if p.steps.is_empty() => Ok(Step::Done(Outcome::Pass(None))),
            Ok(p) => Ok(failed(
                self,
                "plan-not-empty",
                &format!("the plan has {} steps", p.steps.len()),
            )),
        }
    }

    fn rows(&mut self, host: &str) -> Result<Step, String> {
        match host {
            "pages" => self.pages_row(),
            "claude" => {
                let slug = self.slug().ok_or("the run has no artifact")?;
                let rounds = self.harness_rounds(Kind::ClaudeRows)?;
                if !rounds.is_empty() {
                    self.list_ids(&harness::outputs(&rounds))?;
                }
                match harness::claude_rows(&slug, &self.st.run, &rounds) {
                    Next::Calls(c) => {
                        if c.iter().any(|c| c.tool == "db_write") {
                            self.st.writes += 1;
                        }
                        self.harness_order(Kind::ClaudeRows, &rounds, c, &[slug])
                    }
                    Next::Done(_) => Ok(Step::Done(Outcome::Pass(None))),
                    Next::Fail(code, t) => Ok(failed(self, code, &t)),
                }
            }
            _ => Ok(Step::Done(Outcome::Pass(Some("seeded-by-migration")))),
        }
    }

    /// The issue body a submitted form would have: one `### <label>`
    /// heading and answer per element.
    pub fn render_body(
        t: &sitesync_pages::template::Template,
        values: &BTreeMap<String, String>,
    ) -> String {
        let mut b = String::new();
        for e in &t.elements {
            let v = values
                .get(&e.id)
                .map(String::as_str)
                .unwrap_or("_No response_");
            b.push_str(&format!("### {}\n\n{v}\n\n", e.label));
        }
        b.trim_end().to_string()
    }

    fn pages_row(&mut self) -> Result<Step, String> {
        let fork = self.fork()?;
        let t = self.template()?;
        let values: BTreeMap<String, String> = testsite::row_fields("notes", &self.st.run)
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let body = Self::render_body(&t, &values);
        let f = self.dirs.run.join("issue-body.md");
        fsx::write_private(&f, body.as_bytes())?;
        let title = format!("[live-test] {}", self.st.run);
        self.st.created.insert("issue".into(), String::new());
        self.save()?;
        let labels = sitesync_pages::labels(testsite::SITE, "notes");
        let mut args = vec!["issue", "create", "--repo", &fork, "--title", &title];
        for l in &labels {
            args.push("--label");
            args.push(l);
        }
        let fs_ = text(&f);
        args.extend(["--body-file", &fs_]);
        let o = self.gh(&args)?;
        self.st.writes += 1;
        if !o.ok {
            return Ok(failed(self, "host-error", &o.stderr));
        }
        let number = o.stdout.trim().rsplit('/').next().unwrap_or("").to_string();
        self.st.created.insert("issue".into(), number);
        Ok(Step::Done(Outcome::Pass(None)))
    }

    fn pull_step(&mut self, host: &str, again: bool) -> Result<Step, String> {
        let branch = format!("live-pull-{host}");
        if self.resumed.is_none() {
            if again {
                self.repo_git(&["checkout", "--quiet", &branch])?;
            } else {
                self.repo_git(&["checkout", "--quiet", "-B", &branch, "main"])?;
            }
        }
        let r = match self.pull(host)? {
            Ok(r) => r,
            Err(o) => return Ok(Step::Agent(o)),
        };
        for n in &r.notes {
            self.log(&format!("{host} pull: {n}"));
        }
        let incomplete: Vec<String> = testsite::writable(host)
            .into_iter()
            .filter(|c| r.notes.iter().any(|n| n.contains(c)))
            .map(str::to_string)
            .collect();
        self.st
            .sub
            .insert(Self::key(host, "incomplete"), incomplete.join(","));
        self.repo_git(&["add", "-A"])?;
        self.repo_git(&["commit", "--quiet", "--allow-empty", "-m", "live pull"])?;
        if again && r.reports.iter().any(|p| p.written.is_some()) {
            return Ok(failed(
                self,
                "second-pull-changed",
                "the second pull changed the rows files",
            ));
        }
        Ok(Step::Done(Outcome::Pass(None)))
    }

    /// Check the pulled rows: exactly one row per written collection with
    /// this run's id, from this copy, with the fields as written.
    /// `merged` names the hosts tested earlier in this run whose rows a
    /// `--full` run merged into the test repository's `main`.
    pub fn check_rows(
        site_dir: &Path,
        host: &str,
        run: &str,
        incomplete: &str,
        merged: &[String],
    ) -> (Outcome, usize) {
        let mut leftovers = 0;
        for c in testsite::writable(host) {
            if incomplete.split(',').any(|x| x == c) {
                return (Outcome::Fail("pull-incomplete"), leftovers);
            }
            let text = fs::read_to_string(site_dir.join("data").join(format!("{c}.jsonl")))
                .unwrap_or_default();
            let rows = match sitesync_sdk::merge::read_rows(&text) {
                Ok(r) => r,
                Err(_) => return (Outcome::Fail("host-error"), leftovers),
            };
            let field = |r: &sitesync_sdk::merge::Row, k: &str| match r.get(k) {
                Some(Value::Str(v)) => v.clone(),
                _ => String::new(),
            };
            let this_run: Vec<_> = rows.iter().filter(|r| field(r, "run") == run).collect();
            if this_run
                .iter()
                .any(|r| field(r, "host") != host && !merged.contains(&field(r, "host")))
            {
                return (Outcome::Fail("wrong-origin"), leftovers);
            }
            let ours: Vec<_> = this_run
                .into_iter()
                .filter(|r| field(r, "host") == host)
                .collect();
            leftovers += rows
                .iter()
                .filter(|r| field(r, "run") != run && field(r, "host") == host)
                .count();
            match ours.len() {
                0 => return (Outcome::Fail("row-missing"), leftovers),
                1 => {}
                _ => return (Outcome::Fail("row-duplicate"), leftovers),
            }
            let r = ours[0];
            if field(r, "host") != host {
                return (Outcome::Fail("wrong-origin"), leftovers);
            }
            if testsite::row_fields(c, run)
                .iter()
                .any(|(k, v)| &field(r, k) != v)
            {
                return (Outcome::Fail("wrong-fields"), leftovers);
            }
        }
        (Outcome::Pass(None), leftovers)
    }

    fn check(&mut self, host: &str) -> Result<Step, String> {
        let inc = self.sub(host, "incomplete");
        let merged: Vec<String> = self
            .st
            .hosts
            .iter()
            .take_while(|h| *h != host)
            .cloned()
            .collect();
        let (o, left) = Self::check_rows(&self.dirs.site, host, &self.st.run, &inc, &merged);
        if left > 0 {
            self.out.push(format!(
                "{host}: {left} rows left by other runs (not a failure)"
            ));
        }
        Ok(Step::Done(o))
    }

    fn second_publish(&mut self, host: &str, step: &str) -> Result<Step, String> {
        if self.sub(host, step).is_empty() {
            self.repo_git(&["checkout", "--quiet", "main"])?;
            self.repo_git(&[
                "merge",
                "--quiet",
                "--ff-only",
                &format!("live-pull-{host}"),
            ])?;
            self.build(host)?;
            self.set_sub(host, step, "plan")?;
        }
        if self.sub(host, step) == "plan" {
            match self.plan(host)? {
                Err(o) => return Ok(Step::Agent(o)),
                Ok(p) if p.steps.len() == 1 => {}
                Ok(p) => {
                    return Ok(failed(
                        self,
                        "publish-count",
                        &format!("{} steps", p.steps.len()),
                    ));
                }
            }
            self.set_sub(host, step, "apply")?;
        }
        if self.sub(host, step) == "apply" {
            if let Some(o) = self.apply(host)? {
                return Ok(Step::Agent(o));
            }
            self.st.writes += 1;
            self.after_publish(host)?;
            self.set_sub(host, step, "again")?;
        }
        match self.plan(host)? {
            Err(o) => Ok(Step::Agent(o)),
            Ok(p) if p.steps.is_empty() => Ok(Step::Done(Outcome::Pass(None))),
            Ok(_) => Ok(failed(
                self,
                "plan-not-empty",
                "the plan after the second publish is not empty",
            )),
        }
    }

    fn teardown(&mut self, host: &str) -> Result<Step, String> {
        if self.st.keep {
            return Ok(Step::Done(Outcome::Skipped("stopped")));
        }
        match host {
            "pages" => self.teardown_pages(),
            "claude" => {
                if !self.st.created.contains_key("artifact") {
                    return Ok(Step::Done(Outcome::NotApplicable(Some(
                        "nothing-to-remove",
                    ))));
                }
                let slug = self.slug();
                let rounds = self.harness_rounds(Kind::ClaudeDelete)?;
                if !rounds.is_empty() {
                    self.list_ids(&harness::outputs(&rounds))?;
                }
                let (next, slugs) = harness::claude_delete(slug.as_deref(), &self.st.run, &rounds);
                match next {
                    Next::Calls(c) => {
                        let target = if c.iter().any(|c| c.tool == "list_artifacts") {
                            vec![]
                        } else {
                            slugs
                        };
                        if c.iter().any(|c| c.tool == "delete_artifact") {
                            self.st.writes += c.len() as u64;
                        }
                        self.harness_order(Kind::ClaudeDelete, &rounds, c, &target)
                    }
                    Next::Done(code) => {
                        self.st.created.remove("artifact");
                        Ok(Step::Done(Outcome::Pass(code)))
                    }
                    Next::Fail(code, t) => Ok(failed(self, code, &t)),
                }
            }
            _ => Ok(Step::Done(Outcome::NotApplicable(Some(
                "nothing-to-remove",
            )))),
        }
    }

    fn teardown_pages(&mut self) -> Result<Step, String> {
        let fork = self.fork()?;
        let title = format!("[live-test] {}", self.st.run);
        let mut outcome = Outcome::Pass(None);
        if self.st.created.contains_key("issue") {
            let search = format!("{} in:title", self.st.run);
            let o = self.gh(&[
                "issue",
                "list",
                "--repo",
                &fork,
                "--state",
                "all",
                "--label",
                "site:live-test",
                "--search",
                &search,
                "--json",
                "number,title",
                "--jq",
                ".[] | [.number, .title] | @tsv",
            ])?;
            // A failed listing keeps the issue in the run's state, for a
            // later teardown, and goes on to the branch.
            let listed = if o.ok {
                o.stdout.clone()
            } else {
                self.log(&o.stderr);
                outcome = Outcome::Fail("host-error");
                String::new()
            };
            for line in listed.lines() {
                let (n, t) = line.split_once('\t').unwrap_or((line, ""));
                if t != title || !n.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                self.st.writes += 1;
                let d = self.gh(&["issue", "delete", n, "--repo", &fork, "--yes"])?;
                if !d.ok {
                    // An account that cannot delete closes the issue and
                    // takes it out of the next pull.
                    self.log(&d.stderr);
                    let c = self.gh(&["issue", "close", n, "--repo", &fork])?;
                    let e = self.gh(&[
                        "issue",
                        "edit",
                        n,
                        "--repo",
                        &fork,
                        "--remove-label",
                        "sitesync row",
                    ])?;
                    if !c.ok || !e.ok {
                        outcome = Outcome::Fail("host-error");
                    }
                }
            }
            if o.ok {
                self.st.created.remove("issue");
            }
            self.save()?;
        }
        if self.st.created.contains_key("branch") {
            let tip = self.branch_tip()?;
            let pushed = self.st.created.get("branch").cloned().unwrap_or_default();
            match tip {
                None => {}
                Some(t) if !pushed.is_empty() && t != pushed => {
                    self.log("the run's Pages branch changed after the run pushed it; it was left");
                    return Ok(Step::Done(Outcome::Fail("branch-changed")));
                }
                Some(t) => {
                    let b = self.branch();
                    let lease = format!("--force-with-lease=refs/heads/{b}:{t}");
                    let remote = self.remote()?;
                    let o = cmd::run(
                        "git",
                        &[
                            "push",
                            "--quiet",
                            &lease,
                            &remote,
                            "--delete",
                            &format!("refs/heads/{b}"),
                        ],
                        &self.dirs.repo,
                        &self.env.child_env(),
                        None,
                    )?;
                    self.st.writes += 1;
                    if !o.ok {
                        self.log(&o.stderr);
                        return Ok(Step::Done(Outcome::Fail("branch-changed")));
                    }
                }
            }
            self.st.created.remove("branch");
        }
        Ok(Step::Done(outcome))
    }

    fn exec(&mut self, host: &str, step: &str) -> Result<Step, String> {
        let r = match step {
            "prepare" => self.prepare(host),
            "deploy" => self.deploy(host, step),
            "plan-again" => self.plan_again(host),
            "rows" => self.rows(host),
            "pull" => self.pull_step(host, false),
            "check" => self.check(host),
            "pull-again" => self.pull_step(host, true),
            "second-publish" => self.second_publish(host, step),
            _ => self.teardown(host),
        };
        // A failure of the harness itself, such as a core refusal, fails
        // the step with its text in the log only.
        Ok(match r {
            Ok(s) => s,
            Err(e) => failed(self, "host-error", &e),
        })
    }

    /// The next step to run, if any.
    fn next(&self) -> Option<(String, &'static str)> {
        for h in &self.st.hosts {
            for st in steps(self.st.full) {
                if !self.st.outcomes.contains_key(&Self::key(h, st)) {
                    return Some((h.clone(), st));
                }
            }
        }
        None
    }

    fn set_outcome(&mut self, host: &str, step: &str, o: &Outcome) {
        self.st.outcomes.insert(
            Self::key(host, step),
            (o.word().to_string(), o.code().unwrap_or("").to_string()),
        );
    }

    /// Skip every step that has not run, except teardown: after a failure
    /// the run stops and tears down what it made.
    pub fn stop_all(&mut self, code: &'static str) {
        let hosts = self.st.hosts.clone();
        for h in hosts {
            for st in steps(self.st.full) {
                if st != "teardown" && !self.st.outcomes.contains_key(&Self::key(&h, st)) {
                    self.set_outcome(&h, st, &Outcome::Skipped(code));
                }
            }
        }
    }

    /// Run steps until the run ends or stops for the agent.
    pub fn advance(&mut self) -> Result<Exit, String> {
        while let Some((host, step)) = self.next() {
            match self.exec(&host, step)? {
                Step::Agent(o) => {
                    self.st.pending = Some((o.clone(), host, step.to_string()));
                    self.st.rounds += 1;
                    self.save()?;
                    return Ok(Exit::Agent(o));
                }
                Step::Done(outcome) => {
                    let failed = !outcome.ok() && step != "teardown";
                    self.set_outcome(&host, step, &outcome);
                    if failed {
                        self.stop_all("earlier-step-failed");
                    }
                    self.save()?;
                }
            }
        }
        self.finish()
    }

    fn finish(&mut self) -> Result<Exit, String> {
        let mut lines = Vec::new();
        for h in &self.st.hosts {
            for st in steps(self.st.full) {
                if let Some((w, c)) = self.st.outcomes.get(&Self::key(h, st))
                    && let Some(o) = Outcome::parse(w, c)
                {
                    lines.push(Line {
                        host: h.clone(),
                        step: st.to_string(),
                        outcome: o,
                    });
                }
            }
        }
        // The Pages form cannot take a state row; the report says so.
        if self.st.hosts.iter().any(|h| h == "pages") {
            lines.push(Line {
                host: "pages".into(),
                step: "rows:marks".into(),
                outcome: Outcome::NotApplicable(Some("form-only")),
            });
        }
        let (text_, passed) = report::render(
            &self.st.run,
            &self.st.hosts,
            &lines,
            self.st.rounds,
            self.st.writes,
        );
        let reports = fsx::secure_dir(&self.env.state_root().join("reports"))?;
        let path = reports.join(format!("{}.txt", self.st.run));
        fsx::write_private(&path, text_.as_bytes())?;
        self.out.push(text_);
        self.out.push(format!("report saved to {}", path.display()));
        // The log holds host text and ids, so it stays private beside the
        // report, for the person to read when a step failed.
        if let Ok(log) = fs::read(&self.dirs.log) {
            let p = reports.join(format!("{}.log", self.st.run));
            fsx::write_private(&p, &log)?;
            self.out.push(format!(
                "its log, which may name private ids, is {}",
                p.display()
            ));
        }
        let torn = self.st.created.is_empty();
        if torn && !self.st.keep {
            fs::remove_dir_all(&self.dirs.run)
                .map_err(|e| format!("{}: {e}", self.dirs.run.display()))?;
        } else {
            self.out.push(format!(
                "the run left copies behind; remove them with `mise run live:teardown -- --run {}`",
                self.st.run
            ));
        }
        Ok(if passed { Exit::Pass } else { Exit::Fail })
    }
}

/// The current time as milliseconds and as ISO 8601 text in UTC.
pub fn now() -> (u64, String) {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    (ms, iso(ms / 1000))
}

/// Seconds since 1970 as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days, after Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// The options of `sitesync-live test`.
pub struct TestOpts {
    pub hosts: Option<Vec<String>>,
    pub keep: bool,
    pub full: bool,
    pub yes: bool,
}

/// The checkout's `owner/name` on GitHub, from `origin`.
pub fn origin_repo(checkout: &Path, env: &Env) -> Result<String, String> {
    let url = cmd::need(
        "git",
        &["remote", "get-url", "origin"],
        checkout,
        &env.child_env(),
    )?;
    let url = url.trim();
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .ok_or_else(|| "origin is not a GitHub repository".to_string())?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    sitesync_pages::config::valid_repo(rest)
        .map(|_| rest.to_string())
        .ok_or_else(|| "origin is not a GitHub owner/name".to_string())
}

/// The person's entry for a copy in this checkout: the first entry keyed
/// `<checkout>/…#<copy>`.
pub fn checkout_entry(file: &File, checkout: &Path, copy: &str) -> Option<(String, Value)> {
    let prefix = format!("{}/", text(checkout));
    let suffix = format!("#{copy}");
    file.entries()
        .iter()
        .find(|(k, _)| k.starts_with(&prefix) && k.ends_with(&suffix))
        .map(|(k, v)| (k.clone(), v.clone()))
}

/// Check the person's Pages entries for this checkout name the repository
/// `origin` names.
pub fn check_entries(file: &File, checkout: &Path, origin: &str) -> Result<(), String> {
    let prefix = format!("{}/", text(checkout));
    for (k, e) in file.entries() {
        if k.starts_with(&prefix)
            && k.ends_with("#pages")
            && env_of(e, "SITESYNC_PAGES_REPO").as_deref() != Some(origin)
        {
            return Err(format!(
                "the adapter entry {} publishes to {}, not to {origin}, the repository origin names; fix or remove the entry",
                sitesync_sdk::site::quoted(k),
                env_of(e, "SITESYNC_PAGES_REPO").unwrap_or_default()
            ));
        }
    }
    Ok(())
}

/// The run's adapters file: this checkout's entries for the chosen hosts,
/// changed only to make each copy a throwaway one.
pub fn run_adapters(
    file: &File,
    checkout: &Path,
    hosts: &[String],
    d: &Dirs,
    run: &str,
    live: &Live,
) -> Result<File, String> {
    let mut out = File::empty();
    if let Some(g) = file.top.get("git") {
        out.top.insert("git".into(), g.clone());
    }
    let title = harness::claude_title(run);
    let branch = format!("sitesync-live-{run}");
    for (k, e) in file.entries() {
        if env_of(e, "SITESYNC_CLAUDE_TITLE").as_deref() == Some(&title)
            || env_of(e, "SITESYNC_PAGES_BRANCH").as_deref() == Some(&branch)
        {
            return Err(format!(
                "the adapter entry {} names this run's copy; the live test writes only to copies of its own",
                sitesync_sdk::site::quoted(k)
            ));
        }
    }
    for h in hosts {
        let (_, e) = checkout_entry(file, checkout, h).ok_or_else(|| {
            format!("no {h} entry for this checkout in the adapters file; run `mise run adapters:init -- --hosts {h}`")
        })?;
        let entry = match h.as_str() {
            "pages" => with_env(
                &e,
                &[
                    ("SITESYNC_PAGES_BRANCH", branch.clone()),
                    ("SITESYNC_PAGES_WORK", text(&d.run.join("pages-work"))),
                ],
                &["SITESYNC_PAGES_ROOT_SITE", "SITESYNC_PAGES_URL"],
            ),
            "claude" => with_env(
                &e,
                &[("SITESYNC_CLAUDE_TITLE", title.clone())],
                &["SITESYNC_CLAUDE_SLUG"],
            ),
            _ => {
                let project = live
                    .chatgpt_project
                    .clone()
                    .ok_or("live.json names no ChatGPT test Site; run `mise run adapters:init -- --hosts chatgpt`")?;
                adapters::refuse_real_site(file, &project)?;
                with_env(
                    &e,
                    &[
                        ("SITESYNC_CHATGPT_PROJECT_ID", project),
                        ("SITESYNC_CHATGPT_TITLE", live.chatgpt_title.clone()),
                    ],
                    &[],
                )
            }
        };
        out.add(&format!("{}#{h}", text(&d.site)), entry);
    }
    Ok(out)
}

/// The writes a run may make, for the person to agree to.
pub fn writes_list(hosts: &[String], fork: Option<&str>, run: &str, full: bool) -> Vec<String> {
    let n = if full { 2 } else { 1 };
    let mut v = Vec::new();
    for h in hosts {
        match h.as_str() {
            "pages" => {
                let f = fork.unwrap_or("?");
                v.push(format!("pages: create missing labels in {f}; push the branch sitesync-live-{run} to {f} {n} times and delete it; open one issue titled [live-test] {run} and delete it"));
            }
            "claude" => v.push(format!(
                "claude: create one private artifact titled \"{}\", publish to it {n} times, write one reader document in it, and delete it (your client asks you to confirm the delete)",
                harness::claude_title(run)
            )),
            _ => v.push(format!(
                "chatgpt: deploy the test Site from live.json {n} times; each deployment's migration replaces the rows earlier runs seeded"
            )),
        }
    }
    v
}

/// Start a live run.
pub fn start(
    env: &Env,
    checkout: &Path,
    o: &TestOpts,
    input: &mut dyn std::io::BufRead,
) -> Result<(Exit, Vec<String>), String> {
    let file = File::read(&env.adapters_file())?;
    let origin = origin_repo(checkout, env)?;
    check_entries(&file, checkout, &origin)?;
    let hosts: Vec<String> = match &o.hosts {
        Some(h) => h.clone(),
        None => HOSTS
            .iter()
            .filter(|h| checkout_entry(&file, checkout, h).is_some())
            .map(|h| h.to_string())
            .collect(),
    };
    if hosts.is_empty() {
        return Err(
            "no adapter entry for this checkout; run `mise run adapters:init` first".into(),
        );
    }
    let hosts: Vec<String> = HOSTS
        .iter()
        .filter(|h| hosts.iter().any(|x| x == *h))
        .map(|h| h.to_string())
        .collect();
    let live = Live::read(&env.live_file())?;
    let (ms, at) = now();
    let run = sitesync_sdk::agent::random_id()[..8].to_string();
    let d = dirs(env, &run);
    let run_file = run_adapters(&file, checkout, &hosts, &d, &run, &live)?;
    let mut out = Vec::new();
    let fork = run_file
        .get(&format!("{}#pages", text(&d.site)))
        .and_then(|e| env_of(e, "SITESYNC_PAGES_REPO"));
    let mut sink = Vec::new();
    let agreed = crate::confirm::ask(
        &writes_list(&hosts, fork.as_deref(), &run, o.full),
        o.yes,
        env.tty,
        input,
        &mut sink,
    )?;
    out.push(String::from_utf8_lossy(&sink).into_owned());
    if !agreed {
        out.push("nothing was written".into());
        return Ok((Exit::Fail, out));
    }
    fsx::secure_dir(&d.run)?;
    fsx::secure_dir(&d.state)?;
    fs::create_dir_all(&d.repo).map_err(|e| e.to_string())?;
    testsite::make_repo(&d.repo, &env.child_env())?;
    run_file.write(&d.adapters)?;
    let st = State {
        run: run.clone(),
        checkout: checkout.to_path_buf(),
        repo_name: origin,
        hosts,
        keep: o.keep,
        full: o.full,
        started_ms: ms,
        started_at: at,
        outcomes: BTreeMap::new(),
        sub: BTreeMap::new(),
        pending: None,
        created: BTreeMap::new(),
        rounds: 0,
        writes: 0,
    };
    let mut r = Runner {
        env,
        st,
        dirs: d,
        resumed: None,
        harness: None,
        out,
    };
    r.out.push(format!("live run {run}"));
    r.save()?;
    let exit = r.advance()?;
    Ok((exit, r.out))
}

/// Load a run.
pub fn load<'a>(env: &'a Env, run: &str) -> Result<Runner<'a>, String> {
    if !testsite::valid_run(run) {
        return Err(format!("{run:?} is not a run id"));
    }
    let d = dirs(env, run);
    fsx::check_dir(&d.run)?;
    let bytes =
        fsx::read_private(&d.run.join("state.json"))?.ok_or_else(|| format!("no run {run}"))?;
    let v = json::parse_bytes(&bytes, json::LIMITS).map_err(|e| e.to_string())?;
    let st = State::from_value(&v)?;
    if st.run != run {
        return Err("the run's state names another run".into());
    }
    Ok(Runner {
        env,
        st,
        dirs: d,
        resumed: None,
        harness: None,
        out: Vec::new(),
    })
}

/// Continue a run after the agent saved an order's results.
pub fn resume(env: &Env, order: &Path, run: &str) -> Result<(Exit, Vec<String>), String> {
    let mut r = load(env, run)?;
    let (pend, host, step) = r.st.pending.clone().ok_or("the run waits for no order")?;
    let real = fs::canonicalize(order).map_err(|e| format!("{}: {e}", order.display()))?;
    if real != pend {
        return Err(format!(
            "{}: the run waits for another order",
            order.display()
        ));
    }
    let l = sitesync_sdk::agent::read_order(&env.orders_dir(), order)?;
    // Every saved result is read for private ids before anything else
    // writes a record, state or report.
    if let Ok(results) = l.results() {
        let texts: Vec<String> = results
            .unwrap_or_default()
            .into_iter()
            .map(|x| x.output)
            .collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        r.list_ids(&refs)?;
    }
    if l.order.command == "harness" {
        let site = r.site()?;
        // A teardown order names the slugs the run found by its own title
        // in an earlier round; every other order names the run's target.
        let target = if step == "teardown" {
            l.order
                .calls
                .iter()
                .filter_map(|c| match &c.args {
                    Value::Obj(a) => match a.get("slug") {
                        Some(Value::Str(sl)) => Some(sl.clone()),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        } else {
            r.targets(&host)?
        };
        r.harness = Some(harness::resume(
            &site,
            &env.orders_dir(),
            order,
            &r.st.run,
            &target,
        )?);
    } else {
        let site = r.site()?;
        let adapters = r.adapters()?;
        let git = r.git();
        let mut ctx = Ctx::new(
            &site,
            &adapters,
            &env.orders_dir(),
            Duration::from_secs(300),
        )?;
        ctx.by = By::live(&r.st.run);
        r.resumed = Some(sync::resume(&mut ctx, &git, order, None));
    }
    r.st.pending = None;
    r.out
        .push(format!("live run {run}: continuing {host} {step}"));
    r.save()?;
    let exit = r.advance()?;
    Ok((exit, r.out))
}

/// Finish an earlier run's teardown.
pub fn teardown(env: &Env, run: &str) -> Result<(Exit, Vec<String>), String> {
    let mut r = load(env, run)?;
    if let Some((o, _, _)) = &r.st.pending {
        r.out.push(format!(
            "the run waited for {}; that order is dropped",
            o.display()
        ));
        r.st.pending = None;
    }
    r.st.keep = false;
    r.stop_all("stopped");
    for h in r.st.hosts.clone() {
        r.st.outcomes.remove(&Runner::key(&h, "teardown"));
    }
    r.save()?;
    let exit = r.advance()?;
    Ok((exit, r.out))
}

/// Every run that still has something to remove.
pub fn leftovers(env: &Env) -> Result<Vec<String>, String> {
    let live = env.state_root().join("live");
    let Ok(rd) = fs::read_dir(&live) else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if testsite::valid_run(&name)
            && let Ok(r) = load(env, &name)
        {
            out.push(format!(
                "{name}: {}",
                if r.st.created.is_empty() {
                    "nothing left on any host".to_string()
                } else {
                    r.st.created.keys().cloned().collect::<Vec<_>>().join(", ")
                }
            ));
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_time() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_765_670_400), "2025-12-14T00:00:00Z");
    }

    #[test]
    fn a_pages_body_reads_back_as_the_row() {
        let t = sitesync_pages::template::parse(include_str!(
            "../../../.github/ISSUE_TEMPLATE/live-test-note.yml"
        ))
        .unwrap();
        let values: BTreeMap<String, String> = testsite::row_fields("notes", "0a1b2c3d")
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let body = Runner::render_body(&t, &values);
        let f = sitesync_pages::issues::fields(&t, &body).unwrap();
        assert_eq!(f.get("run").map(String::as_str), Some("0a1b2c3d"));
        assert_eq!(
            f.get("text").map(String::as_str),
            Some("A made-up note from the live test.")
        );
    }

    fn rows_dir(name: &str, notes: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sitesync-live-check-{name}"));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("data")).unwrap();
        fs::write(d.join("data/notes.jsonl"), notes).unwrap();
        d
    }

    fn row(host: &str, id: &str, run: &str) -> String {
        format!(
            "{{\"host\":\"{host}\",\"host_id\":\"{id}\",\"id\":\"{host}:{id}\",\"run\":\"{run}\",\"text\":\"A made-up note from the live test.\"}}\n"
        )
    }

    #[test]
    fn check_passes_one_row_and_counts_leftovers_from_other_runs() {
        let d = rows_dir(
            "ok",
            &(row("pages", "1", "0a1b2c3d") + &row("pages", "2", "99999999")),
        );
        let (o, left) = Runner::check_rows(&d, "pages", "0a1b2c3d", "", &[]);
        assert_eq!(o, Outcome::Pass(None));
        assert_eq!(left, 1);
    }

    #[test]
    fn a_row_that_arrives_twice_fails_the_check() {
        let d = rows_dir(
            "dup",
            &(row("pages", "1", "0a1b2c3d") + &row("pages", "2", "0a1b2c3d")),
        );
        assert_eq!(
            Runner::check_rows(&d, "pages", "0a1b2c3d", "", &[]).0,
            Outcome::Fail("row-duplicate")
        );
    }

    #[test]
    fn a_row_with_another_origin_fails_the_check() {
        let d = rows_dir("origin", &row("claude", "1", "0a1b2c3d"));
        assert_eq!(
            Runner::check_rows(&d, "pages", "0a1b2c3d", "", &[]).0,
            Outcome::Fail("wrong-origin")
        );
    }

    #[test]
    fn rows_an_earlier_host_merged_in_a_full_run_are_not_another_origin() {
        let d = rows_dir(
            "merged",
            &(row("claude", "1", "0a1b2c3d") + &row("chatgpt", "1", "0a1b2c3d")),
        );
        let mark = "{\"host\":\"chatgpt\",\"host_id\":\"1\",\"id\":\"chatgpt:1\",\"run\":\"0a1b2c3d\",\"mark\":\"checked\"}\n";
        fs::write(d.join("data/marks.jsonl"), mark).unwrap();
        let merged = ["claude".to_string()];
        assert_eq!(
            Runner::check_rows(&d, "chatgpt", "0a1b2c3d", "", &merged).0,
            Outcome::Pass(None)
        );
        assert_eq!(
            Runner::check_rows(&d, "chatgpt", "0a1b2c3d", "", &[]).0,
            Outcome::Fail("wrong-origin")
        );
    }

    #[test]
    fn a_missing_row_fails_the_check() {
        let d = rows_dir("missing", &row("pages", "2", "99999999"));
        assert_eq!(
            Runner::check_rows(&d, "pages", "0a1b2c3d", "", &[]).0,
            Outcome::Fail("row-missing")
        );
    }

    #[test]
    fn an_incomplete_state_read_fails_the_check() {
        let d = rows_dir("incomplete", &row("claude", "1", "0a1b2c3d"));
        assert_eq!(
            Runner::check_rows(&d, "claude", "0a1b2c3d", "marks", &[]).0,
            Outcome::Fail("pull-incomplete")
        );
    }

    #[test]
    fn a_configured_claude_slug_is_left_out_of_the_runs_entry() {
        let mut f = File::empty();
        let checkout = Path::new("/home/sam/src/sitesync");
        let mut e = adapters::claude_entry("/bin/c", "sitesync demo: chat");
        e = with_env(
            &e,
            &[(
                "SITESYNC_CLAUDE_SLUG",
                "00000000-0000-4000-8000-0000000000a1".into(),
            )],
            &[],
        );
        f.add("/home/sam/src/sitesync/site/chat#claude", e);
        let env = Env {
            home: "/home/sam".into(),
            state_home: None,
            config_home: None,
            path: "/usr/bin".into(),
            tty: false,
        };
        let d = dirs(&env, "0a1b2c3d");
        let live = Live {
            chatgpt_project: None,
            chatgpt_title: "t".into(),
        };
        let out = run_adapters(&f, checkout, &["claude".into()], &d, "0a1b2c3d", &live).unwrap();
        let e = out.get(&format!("{}#claude", text(&d.site))).unwrap();
        assert_eq!(env_of(e, "SITESYNC_CLAUDE_SLUG"), None);
        assert_eq!(
            env_of(e, "SITESYNC_CLAUDE_TITLE").unwrap(),
            "sitesync live test 0a1b2c3d"
        );
    }

    #[test]
    fn the_chatgpt_test_site_equal_to_a_real_entry_stops_the_run() {
        let mut f = File::empty();
        f.add(
            "/home/sam/src/sitesync/site/chat#chatgpt",
            adapters::chatgpt_entry("/bin/c", "appgprj_fake0000000001", "sitesync demo: chat"),
        );
        let env = Env {
            home: "/home/sam".into(),
            state_home: None,
            config_home: None,
            path: "/usr/bin".into(),
            tty: false,
        };
        let d = dirs(&env, "0a1b2c3d");
        let live = Live {
            chatgpt_project: Some("appgprj_fake0000000001".into()),
            chatgpt_title: "t".into(),
        };
        let e = run_adapters(
            &f,
            Path::new("/home/sam/src/sitesync"),
            &["chatgpt".into()],
            &d,
            "0a1b2c3d",
            &live,
        )
        .unwrap_err();
        assert!(e.contains("site/chat#chatgpt"), "{e}");
    }

    #[test]
    fn an_entry_whose_repository_differs_from_origin_stops_the_command() {
        let mut f = File::empty();
        f.add(
            "/home/sam/src/sitesync/site/chat#pages",
            adapters::pages_entry(&adapters::PagesEntry {
                program: "/bin/p",
                path: "/usr/bin",
                home: "/home/sam",
                repo: "someone-else/sitesync",
                work: "/tmp/w",
                root_site: None,
                branch: None,
            }),
        );
        let e = check_entries(&f, Path::new("/home/sam/src/sitesync"), "sam/sitesync").unwrap_err();
        assert!(
            e.contains("site/chat#pages") && e.contains("someone-else/sitesync"),
            "{e}"
        );
        assert!(check_entries(&f, Path::new("/home/sam/src/other"), "sam/sitesync").is_ok());
    }
}
