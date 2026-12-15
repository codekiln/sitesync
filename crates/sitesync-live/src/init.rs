//! `sitesync-live init`, behind `mise run adapters:init`: check what each
//! chosen host needs, install the programs outside the repository, and add
//! entries keyed to this checkout to the person's adapters file, never
//! changing an entry that exists.

use crate::adapters::{self, File, Live, PagesEntry, env_of};
use crate::run::origin_repo;
use crate::{Env, UPSTREAM, cmd, fsx, ids, text};
use sitesync_sdk::site::Site;
use std::io::BufRead;
use std::path::{Path, PathBuf};

pub struct InitOpts {
    pub hosts: Option<Vec<String>>,
    /// Where to install the programs; default `~/.local/bin`.
    pub bin: Option<PathBuf>,
    /// `<site>=<project id>` for each demo's ChatGPT Site.
    pub projects: Vec<(String, String)>,
    /// The ChatGPT test Site's project id, for `live.json`.
    pub test_site: Option<String>,
    /// Take the programs from this folder instead of building them.
    pub programs: Option<PathBuf>,
}

/// The site folders of a checkout: `site/` and each `site/<demo>/`.
pub fn sites(checkout: &Path) -> Result<Vec<(PathBuf, Site)>, String> {
    let root = checkout.join("site");
    let mut out = Vec::new();
    if root.join("sitesync.json").is_file() {
        out.push((root.clone(), Site::open(&root)?));
    }
    let mut demos: Vec<PathBuf> = std::fs::read_dir(&root)
        .map_err(|e| format!("{}: {e}", root.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("sitesync.json").is_file())
        .collect();
    demos.sort();
    for d in demos {
        let s = Site::open(&d)?;
        out.push((d, s));
    }
    Ok(out)
}

/// The title a site's Claude copy must have: the `<title>` of its
/// `index.html`, read the way the Claude adapter reads the build's page,
/// since the adapter refuses a publish whose page title differs from the
/// artifact's.
pub fn claude_title(dir: &Path) -> Result<String, String> {
    sitesync_claude::page::title_of_file(&dir.join("index.html"))
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// The folder of `prog` on `path`, if it is there.
fn which(prog: &str, path: &str) -> Option<PathBuf> {
    path.split(':')
        .map(PathBuf::from)
        .find(|d| d.join(prog).is_file())
}

/// Why the Pages host cannot be set up, if it cannot: `gh` signed in,
/// `git` using `gh`'s sign-in, push permission, Issues on, and not the
/// upstream repository unless the account owns it.
pub fn pages_problems(env: &Env, checkout: &Path, repo: &str) -> Result<Vec<String>, String> {
    let e = env.child_env();
    let mut p = Vec::new();
    let st = cmd::run("gh", &["auth", "status"], checkout, &e, None)?;
    if !st.ok {
        return Ok(vec!["gh is not signed in: run `gh auth login`".into()]);
    }
    let account = cmd::need("gh", &["api", "user", "--jq", ".login"], checkout, &e)?
        .trim()
        .to_string();
    let helpers = cmd::run(
        "git",
        &["config", "--get-regexp", "^credential\\..*helper$"],
        checkout,
        &e,
        None,
    )?;
    if !helpers.stdout.contains("gh auth git-credential") {
        p.push(format!(
            "git does not use gh's sign-in for {account}: run `gh auth setup-git`"
        ));
    }
    let v = cmd::need(
        "gh",
        &[
            "repo",
            "view",
            repo,
            "--json",
            "viewerPermission,hasIssuesEnabled,owner",
            "--jq",
            "[.viewerPermission, .hasIssuesEnabled, .owner.login] | @tsv",
        ],
        checkout,
        &e,
    )?;
    let f: Vec<&str> = v.trim().split('\t').collect();
    if !matches!(f.first(), Some(&"ADMIN" | &"MAINTAIN" | &"WRITE")) {
        p.push(format!("the account {account} cannot push to {repo}"));
    }
    if f.get(1) != Some(&"true") {
        p.push(format!(
            "{repo} has Issues turned off: turn them on in its settings"
        ));
    }
    if repo.eq_ignore_ascii_case(UPSTREAM)
        && f.get(2).is_some_and(|o| !o.eq_ignore_ascii_case(&account))
    {
        p.push(format!("{repo} is the upstream repository and {account} does not own it: fork it and run this in your fork"));
    }
    Ok(p)
}

fn ask(
    env: &Env,
    input: &mut dyn BufRead,
    out: &mut Vec<String>,
    q: &str,
) -> Result<String, String> {
    if !env.tty {
        return Err(format!("{q}: give it as an option, or run in a terminal"));
    }
    eprint!("{q}: ");
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| e.to_string())?;
    out.push(format!("{q}: {}", line.trim()));
    Ok(line.trim().to_string())
}

const PROGRAMS: &[&str] = &[
    "sitesync",
    "sitesync-live",
    "sitesync-pages",
    "sitesync-claude",
    "sitesync-chatgpt",
];

fn install(
    env: &Env,
    checkout: &Path,
    o: &InitOpts,
    out: &mut Vec<String>,
) -> Result<PathBuf, String> {
    let bin = o.bin.clone().unwrap_or_else(|| env.home.join(".local/bin"));
    if !bin.is_absolute() {
        return Err(format!("--bin {}: not an absolute path", bin.display()));
    }
    let real_checkout = std::fs::canonicalize(checkout).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&bin).map_err(|e| format!("{}: {e}", bin.display()))?;
    let real_bin = std::fs::canonicalize(&bin).map_err(|e| e.to_string())?;
    if real_bin.starts_with(&real_checkout) {
        return Err(format!(
            "--bin {}: inside the repository; sitesync refuses an adapter there",
            bin.display()
        ));
    }
    let from = match &o.programs {
        Some(d) => d.clone(),
        None => {
            let mut args = vec!["build", "--release", "--locked", "--quiet"];
            for p in PROGRAMS {
                args.extend(["-p", p]);
            }
            cmd::need("cargo", &args, checkout, &env.child_env())?;
            checkout.join("target/release")
        }
    };
    for p in PROGRAMS {
        let bytes =
            std::fs::read(from.join(p)).map_err(|e| format!("{}: {e}", from.join(p).display()))?;
        let to = real_bin.join(p);
        let tmp = real_bin.join(format!(".{p}.tmp"));
        std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    out.push(format!(
        "installed {} to {}",
        PROGRAMS.join(", "),
        real_bin.display()
    ));
    if !env
        .path
        .split(':')
        .any(|d| Path::new(d) == real_bin || Path::new(d) == bin)
    {
        out.push(format!(
            "warning: {} is not on PATH; add it so your agent can run sitesync",
            real_bin.display()
        ));
    }
    Ok(real_bin)
}

/// Run `init`. Returns the lines to print and whether every chosen host was
/// set up.
pub fn init(
    env: &Env,
    checkout: &Path,
    o: &InitOpts,
    input: &mut dyn BufRead,
) -> Result<(bool, Vec<String>), String> {
    let mut out = Vec::new();
    let hosts: Vec<String> = match &o.hosts {
        Some(h) => h.clone(),
        None => ask(
            env,
            input,
            &mut out,
            "Hosts to set up (pages, claude, chatgpt, separated by commas)",
        )?
        .split(',')
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .collect(),
    };
    for h in &hosts {
        if !crate::run::HOSTS.contains(&h.as_str()) {
            return Err(format!(
                "{h:?} is not a host; choose from pages, claude, chatgpt"
            ));
        }
    }
    let repo = origin_repo(checkout, env)?;
    let mut ok = true;
    let mut chosen = hosts.clone();
    if hosts.iter().any(|h| h == "pages") {
        let problems = pages_problems(env, checkout, &repo)?;
        if !problems.is_empty() {
            ok = false;
            chosen.retain(|h| h != "pages");
            out.push(format!("pages: no entry added for {repo}:"));
            out.extend(problems.into_iter().map(|p| format!("  {p}")));
        }
    }
    let sites = sites(checkout)?;
    // Every value comes before any write.
    let mut projects: Vec<(String, String)> = Vec::new();
    if chosen.iter().any(|h| h == "chatgpt") {
        for (_, s) in &sites {
            if !s.manifest.copies.iter().any(|c| c == "chatgpt") {
                continue;
            }
            let name = &s.manifest.site;
            let id = match o.projects.iter().find(|(k, _)| k == name) {
                Some((_, v)) => v.clone(),
                None => ask(
                    env,
                    input,
                    &mut out,
                    &format!(
                        "Project id of the ChatGPT Site for {name} (--chatgpt-project {name}=ID)"
                    ),
                )?,
            };
            if !sitesync_chatgpt::config::valid_project_id(&id) {
                return Err(format!("{id:?} is not a ChatGPT project id"));
            }
            projects.push((name.clone(), id));
        }
    }
    let mut titles: Vec<(PathBuf, String)> = Vec::new();
    if chosen.iter().any(|h| h == "claude") {
        for (dir, s) in &sites {
            if s.manifest.copies.iter().any(|c| c == "claude") {
                titles.push((dir.clone(), claude_title(dir)?));
            }
        }
    }
    let path_dirs = {
        let mut v: Vec<String> = ["git", "gh"]
            .iter()
            .filter_map(|p| which(p, &env.path))
            .map(|d| text(&d))
            .collect();
        v.extend(["/usr/bin".to_string(), "/bin".to_string()]);
        v.dedup();
        v.join(":")
    };
    let bin = install(env, checkout, o, &mut out)?;
    let program = |p: &str| text(&bin.join(p));
    let file_path = env.adapters_file();
    fsx::secure_dir(&env.config_dir())?;
    let mut file = File::read(&file_path)?;
    let home = text(&env.home);
    let state = env.state_root();
    let (owner, name) = repo.split_once('/').unwrap_or((&repo, ""));
    let mut added = Vec::new();
    let mut skipped = Vec::new();
    let mut stale = Vec::new();
    for (dir, s) in &sites {
        for h in &chosen {
            if !s.manifest.copies.iter().any(|c| c == h) {
                continue;
            }
            let key = format!("{}#{h}", text(dir));
            let site_name = &s.manifest.site;
            let entry = match h.as_str() {
                "pages" => adapters::pages_entry(&PagesEntry {
                    program: &program("sitesync-pages"),
                    path: &path_dirs,
                    home: &home,
                    repo: &repo,
                    work: &text(&state.join("pages-work").join(format!("{owner}-{name}"))),
                    root_site: Some("home"),
                    branch: None,
                }),
                "claude" => {
                    let Some((_, title)) = titles.iter().find(|(d, _)| d == dir) else {
                        continue;
                    };
                    // An entry kept from an earlier run may name another
                    // title, such as the `sitesync demo: <site>` that init
                    // wrote before; the adapter would refuse its publish.
                    if let Some(had) = file
                        .get(&key)
                        .map(|e| env_of(e, "SITESYNC_CLAUDE_TITLE").unwrap_or(site_name.clone()))
                        .filter(|had| had != title)
                    {
                        stale.push(format!(
                            "warning: the existing entry {key} titles the artifact {had:?}, but the page is titled {title:?}, so the Claude adapter will refuse to publish it. Set its SITESYNC_CLAUDE_TITLE to {title:?} in {}, or remove the entry and run adapters:init again",
                            env.adapters_file().display()
                        ));
                    }
                    adapters::claude_entry(&program("sitesync-claude"), title)
                }
                _ => {
                    let Some((_, id)) = projects.iter().find(|(k, _)| k == site_name) else {
                        continue;
                    };
                    adapters::chatgpt_entry(
                        &program("sitesync-chatgpt"),
                        id,
                        &format!("sitesync demo: {site_name}"),
                    )
                }
            };
            if file.add(&key, entry) {
                added.push(key);
            } else {
                skipped.push(key);
            }
        }
    }
    file.git_env_if_missing(&path_dirs, &home);
    ids::add(
        &env.ids_file(),
        &projects
            .iter()
            .map(|(_, id)| id.clone())
            .collect::<Vec<_>>(),
    )?;
    if chosen.iter().any(|h| h == "chatgpt") {
        let mut live = Live::read(&env.live_file())?;
        let id = match &o.test_site {
            Some(id) => Some(id.clone()),
            None if live.chatgpt_project.is_none() => {
                let a = ask(
                    env,
                    input,
                    &mut out,
                    "Project id of your private ChatGPT test Site, titled \"sitesync live test\" (empty to skip)",
                )?;
                (!a.is_empty()).then_some(a)
            }
            None => None,
        };
        if let Some(id) = id {
            if !sitesync_chatgpt::config::valid_project_id(&id) {
                return Err(format!("{id:?} is not a ChatGPT project id"));
            }
            adapters::refuse_real_site(&file, &id)?;
            ids::add(&env.ids_file(), std::slice::from_ref(&id))?;
            live.chatgpt_project = Some(id);
            live.write(&env.live_file())?;
            out.push(format!(
                "wrote the test Site to {}",
                env.live_file().display()
            ));
        }
    }
    file.write(&file_path)?;
    // The core must accept what was written.
    sitesync_sdk::adapter::Adapters::load(&file_path, checkout)?;
    for k in &added {
        out.push(format!("added {k}"));
    }
    for k in &skipped {
        out.push(format!("kept the existing entry {k}"));
    }
    out.extend(stale);
    if chosen.iter().any(|h| h == "claude") {
        out.push("claude: start Claude Code in this checkout with the claude-artifacts connector, and add the state folder: `claude --add-dir ~/.local/state/sitesync`".into());
    }
    if chosen.iter().any(|h| h == "chatgpt") {
        out.push("chatgpt: create each ChatGPT Site once with the Sites plugin and deploy it once; run Codex in this checkout with `--add-dir ~/.local/state/sitesync`".into());
    }
    out.push(format!("wrote {}", file_path.display()));
    out.push("next: mise run demo:deploy, or mise run live:test".into());
    Ok((ok, out))
}
