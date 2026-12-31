//! `sitesync-live deploy`, behind `mise run demo:deploy`: build each demo
//! for every copy that has an adapter entry for this checkout, then plan
//! and apply it with a state folder outside the repository, so no id of a
//! person's copies is written inside the checkout.

use crate::adapters::{File, env_of};
use crate::init::sites;
use crate::run::{Exit, check_entries, origin_repo};
use crate::{Env, cmd, fsx, ids, text};
use sitesync_sdk::adapter::Adapters;
use sitesync_sdk::agent::{By, Ctx, Stop};
use sitesync_sdk::git::Git;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::Access;
use sitesync_sdk::protocol::obj;
use sitesync_sdk::publish;
use sitesync_sdk::site::Site;
use sitesync_sdk::sync::{self, ResumeDone};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One copy of one demo.
#[derive(Debug, Clone)]
pub struct Job {
    pub site_dir: PathBuf,
    pub copy: String,
    /// "", "plan" or "apply" while under way; then the line to print.
    pub status: String,
}

/// A deploy's state, `deploys/<id>/state.json`.
pub struct Deploy<'a> {
    pub env: &'a Env,
    pub id: String,
    pub checkout: PathBuf,
    pub repo: String,
    pub jobs: Vec<Job>,
    pub pending: Option<PathBuf>,
    resumed: Option<Result<ResumeDone, Stop>>,
    pub out: Vec<String>,
}

fn s(x: &str) -> Value {
    Value::Str(x.into())
}

/// A deploy id: `deploy-` and 8 hexadecimal digits.
pub fn valid_id(id: &str) -> bool {
    id.strip_prefix("deploy-")
        .is_some_and(crate::testsite::valid_run)
}

/// The state folder of a demo's copies.
pub fn state_of(env: &Env, repo: &str, site: &Site) -> PathBuf {
    env.state_root()
        .join("sites")
        .join(repo.replace('/', "-"))
        .join(&site.manifest.site)
}

/// The copies of each demo that have an entry keyed to this checkout,
/// grouped by the agent they need: Pages, then Claude, then ChatGPT.
pub fn jobs(file: &File, checkout: &Path) -> Result<(Vec<Job>, Vec<String>), String> {
    let sites = sites(checkout)?;
    let mut jobs = Vec::new();
    let mut lines = Vec::new();
    for host in crate::run::HOSTS {
        for (dir, s) in &sites {
            if !s.manifest.copies.iter().any(|c| c == host) {
                continue;
            }
            if file.get(&format!("{}#{host}", text(dir))).is_some() {
                jobs.push(Job {
                    site_dir: dir.clone(),
                    copy: host.to_string(),
                    status: String::new(),
                });
            } else {
                lines.push(format!(
                    "{} {host}: skipped, no adapter entry for this checkout",
                    s.manifest.site
                ));
            }
        }
    }
    Ok((jobs, lines))
}

impl<'a> Deploy<'a> {
    fn dir(&self) -> PathBuf {
        self.env.state_root().join("deploys").join(&self.id)
    }

    fn save(&self) -> Result<(), String> {
        let v = obj([
            ("v", Value::Int(1)),
            ("id", s(&self.id)),
            ("checkout", s(&text(&self.checkout))),
            ("repo", s(&self.repo)),
            (
                "jobs",
                Value::Arr(
                    self.jobs
                        .iter()
                        .map(|j| Value::Arr(vec![s(&text(&j.site_dir)), s(&j.copy), s(&j.status)]))
                        .collect(),
                ),
            ),
            (
                "pending",
                self.pending.as_ref().map_or(Value::Null, |p| s(&text(p))),
            ),
        ]);
        fsx::secure_dir(&self.dir())?;
        fsx::write_private(
            &self.dir().join("state.json"),
            (json::to_string(&v) + "\n").as_bytes(),
        )
    }

    pub fn load(env: &'a Env, id: &str) -> Result<Deploy<'a>, String> {
        if !valid_id(id) {
            return Err(format!("{id:?} is not a deploy id"));
        }
        let p = env.state_root().join("deploys").join(id).join("state.json");
        let bytes = fsx::read_private(&p)?.ok_or_else(|| format!("no deploy {id}"))?;
        let v = json::parse_bytes(&bytes, json::LIMITS).map_err(|e| e.to_string())?;
        let bad = || format!("{}: malformed", p.display());
        let Value::Obj(o) = v else { return Err(bad()) };
        let st = |k: &str| match o.get(k) {
            Some(Value::Str(x)) => Ok(x.clone()),
            _ => Err(bad()),
        };
        let jobs = match o.get("jobs") {
            Some(Value::Arr(a)) => a
                .iter()
                .map(|j| match j {
                    Value::Arr(x) => match (x.first(), x.get(1), x.get(2)) {
                        (Some(Value::Str(a)), Some(Value::Str(b)), Some(Value::Str(c))) => {
                            Ok(Job {
                                site_dir: PathBuf::from(a),
                                copy: b.clone(),
                                status: c.clone(),
                            })
                        }
                        _ => Err(bad()),
                    },
                    _ => Err(bad()),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err(bad()),
        };
        Ok(Deploy {
            env,
            id: st("id")?,
            checkout: PathBuf::from(st("checkout")?),
            repo: st("repo")?,
            jobs,
            pending: match o.get("pending") {
                Some(Value::Str(p)) => Some(PathBuf::from(p)),
                _ => None,
            },
            resumed: None,
            out: Vec::new(),
        })
    }

    fn site(&self, j: &Job) -> Result<Site, String> {
        let site = Site::open(&j.site_dir)?;
        let state = fsx::secure_dir(&state_of(self.env, &self.repo, &site))?;
        site.with_state(Some(&state))
    }

    fn core(
        &mut self,
        j: &Job,
        f: impl FnOnce(&mut Ctx, &Git) -> Result<ResumeDone, Stop>,
    ) -> Result<Result<ResumeDone, PathBuf>, String> {
        let r = match self.resumed.take() {
            Some(r) => r,
            None => {
                let site = self.site(j)?;
                let adapters = Adapters::load(&self.env.adapters_file(), &self.checkout)?;
                let git = Git::new(
                    &j.site_dir,
                    adapters
                        .git_env
                        .clone()
                        .unwrap_or_else(|| self.env.child_env()),
                );
                let mut ctx = Ctx::new(
                    &site,
                    &adapters,
                    &self.env.orders_dir(),
                    Duration::from_secs(300),
                )?;
                ctx.by = By::live(&self.id);
                f(&mut ctx, &git)
            }
        };
        match r {
            Ok(d) => Ok(Ok(d)),
            Err(Stop::Agent { dir, .. }) => Ok(Err(dir)),
            Err(Stop::Failed(e)) => Err(e),
        }
    }

    /// Build a copy with `site:build`, into the state folder. The build is
    /// stamped with the `sitesync` that `init` installed on `PATH`, so the
    /// copy shows its version and links its changelog page; the stamp
    /// refuses a shallow clone.
    fn build(&self, j: &Job) -> Result<(), String> {
        let site = self.site(j)?;
        let out = fsx::secure_dir(&site.state.clone().unwrap_or_default().join("dist"))?;
        let forms = format!("https://github.com/{}/issues/new", self.repo);
        let rel = j
            .site_dir
            .strip_prefix(&self.checkout)
            .map_err(|_| "the site is outside the checkout".to_string())?;
        let rel = text(rel);
        let out_s = text(&out);
        let mut args = vec![
            "run",
            "site:build",
            "--site",
            &rel,
            "--copy",
            &j.copy,
            "--forms",
            &forms,
            "--out",
            &out_s,
            "--stamp",
            "sitesync",
        ];
        let file = File::read(&self.env.adapters_file())?;
        let project = file
            .get(&format!("{}#chatgpt", text(&j.site_dir)))
            .and_then(|e| env_of(e, "SITESYNC_CHATGPT_PROJECT_ID"))
            .unwrap_or_default();
        if j.copy == "chatgpt" {
            args.extend(["--project-id", &project]);
        }
        cmd::need("mise", &args, &self.checkout, &self.env.child_env()).map(|_| ())
    }

    /// Create the labels a demo's issue forms apply, when missing.
    fn labels(&self, j: &Job) -> Result<(), String> {
        let site = Site::open(&j.site_dir)?;
        let e = self.env.child_env();
        let have = cmd::need(
            "gh",
            &[
                "label", "list", "--repo", &self.repo, "--json", "name", "--jq", ".[].name",
                "--limit", "500",
            ],
            &self.checkout,
            &e,
        )?;
        let mut have: BTreeSet<String> = have.lines().map(str::to_owned).collect();
        for (name, c) in &site.manifest.collections {
            if matches!(c.on.get("pages"), Some(Access::Form { .. })) {
                for l in sitesync_pages::labels(&site.manifest.site, name) {
                    if !have.contains(&l) {
                        cmd::need(
                            "gh",
                            &["label", "create", &l, "--repo", &self.repo],
                            &self.checkout,
                            &e,
                        )?;
                        have.insert(l);
                    }
                }
            }
        }
        Ok(())
    }

    fn after(&self, j: &Job) -> Result<String, String> {
        let site = self.site(j)?;
        let rec = site
            .state
            .clone()
            .unwrap_or_default()
            .join("records")
            .join(format!("{}.json", j.copy));
        if let Ok(t) = std::fs::read_to_string(&rec) {
            let mut found = ids::scan(&t);
            for k in ["address", "host_id"] {
                if let Some(v) = sitesync_sdk::record::read(&site, &j.copy)?
                    .map(|r| if k == "address" { r.address } else { r.host_id })
                {
                    found.push(v);
                }
            }
            if j.copy != "pages" {
                ids::add(&self.env.ids_file(), &found)?;
            }
        }
        let writable = site
            .manifest
            .collections
            .values()
            .any(|c| matches!(c.on.get(&j.copy), Some(Access::Write)));
        Ok(if j.copy != "pages" && writable {
            "published; read-only on this host until the browser module can write there".into()
        } else {
            "published".into()
        })
    }

    fn job(&mut self, i: usize) -> Result<Option<PathBuf>, String> {
        let mut j = self.jobs[i].clone();
        if j.status.is_empty() {
            self.build(&j)?;
            if j.copy == "pages" {
                self.labels(&j)?;
            }
            j.status = "plan".into();
            self.jobs[i] = j.clone();
            self.save()?;
        }
        if j.status == "plan" {
            let site = self.site(&j)?;
            let out = site
                .state
                .clone()
                .unwrap_or_default()
                .join(format!("plan-{}.json", j.copy));
            let only = vec![j.copy.clone()];
            match self.core(&j, |ctx, git| {
                publish::plan(ctx, git, &out, &only, None).map(|(p, o)| ResumeDone::Plan(p, o))
            })? {
                Err(o) => return Ok(Some(o)),
                Ok(ResumeDone::Plan(p, _)) if p.steps.is_empty() => {
                    self.jobs[i].status = "already current".into();
                    return Ok(None);
                }
                Ok(_) => {}
            }
            j.status = "apply".into();
            self.jobs[i] = j.clone();
            self.save()?;
        }
        let site = self.site(&j)?;
        let plan = site
            .state
            .clone()
            .unwrap_or_default()
            .join(format!("plan-{}.json", j.copy));
        match self.core(&j, |ctx, git| {
            publish::apply(ctx, git, &plan, None, None).map(ResumeDone::Apply)
        })? {
            Err(o) => Ok(Some(o)),
            Ok(_) => {
                self.jobs[i].status = self.after(&j)?;
                Ok(None)
            }
        }
    }

    pub fn advance(&mut self) -> Result<Exit, String> {
        for i in 0..self.jobs.len() {
            let done = !matches!(self.jobs[i].status.as_str(), "" | "plan" | "apply");
            if done {
                continue;
            }
            match self.job(i) {
                Ok(Some(o)) => {
                    self.pending = Some(o.clone());
                    self.save()?;
                    return Ok(Exit::Agent(o));
                }
                Ok(None) => {}
                Err(e) => {
                    self.jobs[i].status = format!("failed: {}", sitesync_sdk::text::printable(&e));
                }
            }
            self.save()?;
        }
        let mut failed = false;
        for j in &self.jobs {
            let site = Site::open(&j.site_dir)
                .map(|s| s.manifest.site)
                .unwrap_or_default();
            failed |= j.status.starts_with("failed");
            self.out.push(format!("{site} {}: {}", j.copy, j.status));
        }
        Ok(if failed { Exit::Fail } else { Exit::Pass })
    }
}

/// The writes a deploy may make, for the person to agree to.
fn writes(jobs: &[Job], file: &File, repo: &str) -> Vec<String> {
    jobs.iter()
        .map(|j| {
            let site = Site::open(&j.site_dir)
                .map(|s| s.manifest.site)
                .unwrap_or_default();
            match j.copy.as_str() {
                "pages" => format!(
                    "{site} pages: create missing labels in {repo}, publish to its Pages branch"
                ),
                "claude" => {
                    // The adapter's default title is the site's name.
                    let title = file
                        .get(&format!("{}#claude", text(&j.site_dir)))
                        .and_then(|e| env_of(e, "SITESYNC_CLAUDE_TITLE"))
                        .unwrap_or_else(|| site.clone());
                    format!(
                        "{site} claude: publish to the artifact {title:?}, creating it if missing"
                    )
                }
                _ => format!("{site} chatgpt: deploy the ChatGPT Site of its adapter entry"),
            }
        })
        .collect()
}

pub fn start(
    env: &Env,
    checkout: &Path,
    hosts: Option<&[String]>,
    yes: bool,
    input: &mut dyn std::io::BufRead,
) -> Result<(Exit, Vec<String>), String> {
    let file = File::read(&env.adapters_file())?;
    let repo = origin_repo(checkout, env)?;
    check_entries(&file, checkout, &repo)?;
    let (mut jobs, mut lines) = jobs(&file, checkout)?;
    if let Some(h) = hosts {
        jobs.retain(|j| h.contains(&j.copy));
    }
    let mut sink = Vec::new();
    let agreed = crate::confirm::ask(&writes(&jobs, &file, &repo), yes, env.tty, input, &mut sink)?;
    lines.insert(0, String::from_utf8_lossy(&sink).into_owned());
    if !agreed {
        lines.push("nothing was written".into());
        return Ok((Exit::Fail, lines));
    }
    let id = format!("deploy-{}", &sitesync_sdk::agent::random_id()[..8]);
    let mut d = Deploy {
        env,
        id,
        checkout: checkout.to_path_buf(),
        repo,
        jobs,
        pending: None,
        resumed: None,
        out: lines,
    };
    d.save()?;
    let exit = d.advance()?;
    Ok((exit, d.out))
}

pub fn resume(env: &Env, order: &Path, id: &str) -> Result<(Exit, Vec<String>), String> {
    let mut d = Deploy::load(env, id)?;
    let pend = d.pending.clone().ok_or("the deploy waits for no order")?;
    let real = std::fs::canonicalize(order).map_err(|e| e.to_string())?;
    if real != pend {
        return Err(format!(
            "{}: the deploy waits for another order",
            order.display()
        ));
    }
    let l = sitesync_sdk::agent::read_order(&env.orders_dir(), order)?;
    if let Ok(Ok(results)) = l.results() {
        let found: Vec<String> = results.iter().flat_map(|r| ids::scan(&r.output)).collect();
        ids::add(&env.ids_file(), &found)?;
    }
    let i = d
        .jobs
        .iter()
        .position(|j| matches!(j.status.as_str(), "plan" | "apply"))
        .ok_or("no job is under way")?;
    let j = d.jobs[i].clone();
    let site = d.site(&j)?;
    let adapters = Adapters::load(&env.adapters_file(), &d.checkout)?;
    let git = Git::new(
        &j.site_dir,
        adapters.git_env.clone().unwrap_or_else(|| env.child_env()),
    );
    let mut ctx = Ctx::new(
        &site,
        &adapters,
        &env.orders_dir(),
        Duration::from_secs(300),
    )?;
    ctx.by = By::live(&d.id);
    d.resumed = Some(sync::resume(&mut ctx, &git, order, None));
    d.pending = None;
    d.save()?;
    let exit = d.advance()?;
    Ok((exit, d.out))
}
