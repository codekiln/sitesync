//! The adapter's settings. Every value comes from the environment the
//! user's adapters file gives, and every value that reaches an argument
//! list is checked against a narrow pattern first.

use sitesync_sdk::manifest::valid_name;
use sitesync_sdk::protocol::valid_address;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// How the copy reaches Pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// The adapter pushes each build to a branch that Pages serves.
    Branch,
    /// A GitHub Actions workflow deploys Pages; the adapter only reads
    /// what it deployed and waits for it.
    Workflow {
        /// The deploy workflow's file name in `.github/workflows/`.
        file: String,
        /// How many seconds `publish` waits for the deployment.
        wait: u64,
    },
}

/// The shortest and longest wait `SITESYNC_PAGES_WAIT` may set, and the
/// default, under the core's 300-second adapter time limit.
pub const WAIT_MIN: u64 = 15;
pub const WAIT_MAX: u64 = 1800;
pub const WAIT_DEFAULT: u64 = 240;

/// A workflow file name: letters, digits, `.`, `_` and `-`, ending in
/// `.yml` or `.yaml`, not starting with `.` or `-`.
pub fn valid_workflow(s: &str) -> bool {
    part_ok(s, 100, b"._-") && (s.ends_with(".yml") || s.ends_with(".yaml"))
}

/// Read the mode settings alone: no other setting and no network call,
/// so `describe` can check them.
pub fn mode_from_env(env: &BTreeMap<String, String>) -> Result<Mode, String> {
    let get = |k: &str| env.get(k).map(String::as_str).filter(|v| !v.is_empty());
    match get("SITESYNC_PAGES_MODE") {
        None | Some("branch") => Ok(Mode::Branch),
        Some("workflow") => {
            let file = get("SITESYNC_PAGES_WORKFLOW").ok_or(
                "SITESYNC_PAGES_MODE is workflow, but SITESYNC_PAGES_WORKFLOW is not set; give the deploy workflow's file name, such as pages.yml",
            )?;
            if !valid_workflow(file) {
                return Err("SITESYNC_PAGES_WORKFLOW is not a file name of letters, digits, '.', '_' and '-' ending in .yml or .yaml".into());
            }
            if get("SITESYNC_PAGES_BRANCH").is_some() {
                return Err("SITESYNC_PAGES_BRANCH is set, but in workflow mode the workflow, not the adapter, chooses what Pages serves; remove the setting".into());
            }
            let wait = match get("SITESYNC_PAGES_WAIT") {
                None => WAIT_DEFAULT,
                Some(w) => match w.parse::<u64>() {
                    Ok(n) if (WAIT_MIN..=WAIT_MAX).contains(&n) && !w.starts_with('+') => n,
                    _ => {
                        return Err(format!(
                            "SITESYNC_PAGES_WAIT is not a whole number of seconds from {WAIT_MIN} to {WAIT_MAX}"
                        ));
                    }
                },
            };
            Ok(Mode::Workflow {
                file: file.to_string(),
                wait,
            })
        }
        Some(_) => Err("SITESYNC_PAGES_MODE is neither branch nor workflow".into()),
    }
}

/// Where the adapter publishes and reads.
#[derive(Debug, Clone)]
pub struct Config {
    pub owner: String,
    pub name: String,
    pub mode: Mode,
    pub branch: String,
    /// The folder that holds the adapter's own bare repository.
    pub work: PathBuf,
    pub root_site: Option<String>,
    /// The Pages address, ending in `/`.
    pub base_url: String,
    /// What `git` fetches from and pushes to.
    pub remote: String,
    /// `PATH` and `HOME`, passed to `git` and `gh`.
    pub env: BTreeMap<String, String>,
}

fn part_ok(s: &str, max: usize, extra: &[u8]) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !s.starts_with(['-', '.'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

/// `owner/name`: `[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}`, no part
/// starting with `-` or `.`.
pub fn valid_repo(s: &str) -> Option<(String, String)> {
    let (owner, name) = s.split_once('/')?;
    (part_ok(owner, 39, b"-") && part_ok(name, 100, b"._-") && !name.contains(".."))
        .then(|| (owner.to_string(), name.to_string()))
}

/// A branch name: `[A-Za-z0-9._-]{1,100}`, not starting with `-` or `.`,
/// with no `..` and not ending in `.lock`.
pub fn valid_branch(s: &str) -> bool {
    part_ok(s, 100, b"._-") && !s.contains("..") && !s.ends_with(".lock")
}

/// An absolute path with no `.` or `..` part.
pub fn plain_absolute(p: &Path) -> bool {
    // `components` hides a `.` part, so check the text as well.
    p.is_absolute()
        && p.components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
        && p.to_str().is_some_and(|s| {
            !s.chars().any(char::is_control) && s.split('/').all(|part| part != "." && part != "..")
        })
}

impl Config {
    /// Read the settings from `env`, the adapter's whole environment.
    pub fn from_env(env: &BTreeMap<String, String>) -> Result<Config, String> {
        let get = |k: &str| env.get(k).map(String::as_str).filter(|v| !v.is_empty());
        let mode = mode_from_env(env)?;
        let repo = get("SITESYNC_PAGES_REPO")
            .ok_or("SITESYNC_PAGES_REPO is not set; give owner/name in the adapters file")?;
        let (owner, name) = valid_repo(repo).ok_or(
            "SITESYNC_PAGES_REPO is not owner/name made of letters, digits, '.', '_' and '-'",
        )?;
        let branch = get("SITESYNC_PAGES_BRANCH").unwrap_or("gh-pages");
        if !valid_branch(branch) {
            return Err("SITESYNC_PAGES_BRANCH is not a plain branch name".into());
        }
        let work = PathBuf::from(
            get("SITESYNC_PAGES_WORK").ok_or("SITESYNC_PAGES_WORK is not set; give an absolute folder for the adapter's own repository")?,
        );
        if !plain_absolute(&work) {
            return Err("SITESYNC_PAGES_WORK is not an absolute path without . or ..".into());
        }
        let root_site = match get("SITESYNC_PAGES_ROOT_SITE") {
            None => None,
            Some(s) if valid_name(s) => Some(s.to_string()),
            Some(_) => return Err("SITESYNC_PAGES_ROOT_SITE is not a site name".into()),
        };
        let base_url = match get("SITESYNC_PAGES_URL") {
            Some(u) if valid_address(u) && u.ends_with('/') => u.to_string(),
            Some(_) => {
                return Err("SITESYNC_PAGES_URL is not an https address ending in / without a user, query string or fragment".into());
            }
            None => {
                let host = format!("{}.github.io", owner.to_ascii_lowercase());
                if name.eq_ignore_ascii_case(&host) {
                    format!("https://{host}/")
                } else {
                    format!("https://{host}/{name}/")
                }
            }
        };
        let remote = match get("SITESYNC_PAGES_REMOTE") {
            None => format!("https://github.com/{owner}/{name}.git"),
            Some(r) if plain_absolute(Path::new(r)) => r.to_string(),
            Some(_) => return Err("SITESYNC_PAGES_REMOTE is not an absolute path".into()),
        };
        let env = ["PATH", "HOME"]
            .iter()
            .filter_map(|k| env.get(*k).map(|v| (k.to_string(), v.clone())))
            .collect();
        Ok(Config {
            owner,
            name,
            mode,
            branch: branch.to_string(),
            work,
            root_site,
            base_url,
            remote,
            env,
        })
    }

    /// Whether `site` is published at the branch's top level.
    pub fn is_root(&self, site: &str) -> bool {
        self.root_site.as_deref() == Some(site)
    }

    /// The address of a site's copy.
    pub fn address(&self, site: &str) -> String {
        if self.is_root(site) {
            self.base_url.clone()
        } else {
            format!("{}{site}/", self.base_url)
        }
    }

    /// `<owner>:<name>:<branch>:<site>`, or `<owner>:<name>:workflow:<site>`
    /// in workflow mode.
    pub fn host_id(&self, site: &str) -> String {
        let place = match self.mode {
            Mode::Branch => self.branch.as_str(),
            Mode::Workflow { .. } => "workflow",
        };
        format!("{}:{}:{place}:{site}", self.owner, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn base() -> Vec<(&'static str, &'static str)> {
        vec![
            ("SITESYNC_PAGES_REPO", "sam/reading-list"),
            ("SITESYNC_PAGES_WORK", "/var/tmp/pages"),
            ("PATH", "/usr/bin"),
            ("GH_TOKEN", "secret"),
        ]
    }

    #[test]
    fn derives_the_address_and_host_id() {
        let c = Config::from_env(&env(&base())).unwrap();
        assert_eq!(c.base_url, "https://sam.github.io/reading-list/");
        assert_eq!(
            c.address("chat"),
            "https://sam.github.io/reading-list/chat/"
        );
        assert_eq!(c.host_id("chat"), "sam:reading-list:gh-pages:chat");
        assert_eq!(c.remote, "https://github.com/sam/reading-list.git");
        assert!(!c.env.contains_key("GH_TOKEN"));
    }

    #[test]
    fn a_user_site_lives_at_the_top() {
        let mut e = base();
        e[0] = ("SITESYNC_PAGES_REPO", "Sam/sam.github.io");
        let c = Config::from_env(&env(&e)).unwrap();
        assert_eq!(c.base_url, "https://sam.github.io/");
    }

    #[test]
    fn a_configured_address_and_root() {
        let mut e = base();
        e.push(("SITESYNC_PAGES_URL", "https://books.example/"));
        e.push(("SITESYNC_PAGES_ROOT_SITE", "home"));
        let c = Config::from_env(&env(&e)).unwrap();
        assert_eq!(c.address("home"), "https://books.example/");
        assert_eq!(c.address("chat"), "https://books.example/chat/");
    }

    #[test]
    fn a_repository_shaped_like_an_option_is_refused() {
        for bad in [
            "--upload-pack=x/y",
            "sam/-x",
            "sam/.git",
            "sam",
            "sam/a/b",
            "sam/a b",
            "sam/..",
        ] {
            let mut e = base();
            e[0] = ("SITESYNC_PAGES_REPO", bad);
            assert!(Config::from_env(&env(&e)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_branch_shaped_like_an_option_or_a_path_is_refused() {
        for bad in ["-f", "a..b", "x.lock", ".hidden", "a/b", "a b"] {
            let mut e = base();
            e.push(("SITESYNC_PAGES_BRANCH", bad));
            assert!(Config::from_env(&env(&e)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_relative_or_dotted_work_folder_is_refused() {
        for bad in ["pages", "/var/../tmp", "/var/./tmp"] {
            let mut e = base();
            e[1] = ("SITESYNC_PAGES_WORK", bad);
            assert!(Config::from_env(&env(&e)).is_err(), "{bad}");
        }
        let mut e = base();
        e.remove(1);
        assert!(Config::from_env(&env(&e)).is_err());
    }

    #[test]
    fn an_address_with_a_token_is_refused() {
        for bad in [
            "http://books.example/",
            "https://books.example/?t=1",
            "https://u:p@books.example/",
            "https://books.example",
        ] {
            let mut e = base();
            e.push(("SITESYNC_PAGES_URL", bad));
            assert!(Config::from_env(&env(&e)).is_err(), "{bad}");
        }
    }

    fn workflow() -> Vec<(&'static str, &'static str)> {
        let mut e = base();
        e.push(("SITESYNC_PAGES_MODE", "workflow"));
        e.push(("SITESYNC_PAGES_WORKFLOW", "pages.yml"));
        e
    }

    #[test]
    fn an_unset_mode_is_branch_mode() {
        let c = Config::from_env(&env(&base())).unwrap();
        assert_eq!(c.mode, Mode::Branch);
        let mut e = base();
        e.push(("SITESYNC_PAGES_MODE", "branch"));
        assert_eq!(Config::from_env(&env(&e)).unwrap().mode, Mode::Branch);
    }

    #[test]
    fn an_unknown_mode_is_refused() {
        let e = env(&[("SITESYNC_PAGES_MODE", "actions")]);
        assert!(
            mode_from_env(&e)
                .unwrap_err()
                .contains("SITESYNC_PAGES_MODE")
        );
        let mut e = base();
        e.push(("SITESYNC_PAGES_MODE", "actions"));
        assert!(
            Config::from_env(&env(&e))
                .unwrap_err()
                .contains("SITESYNC_PAGES_MODE")
        );
    }

    #[test]
    fn workflow_mode_without_a_workflow_is_refused() {
        let e = env(&[("SITESYNC_PAGES_MODE", "workflow")]);
        assert!(
            mode_from_env(&e)
                .unwrap_err()
                .contains("SITESYNC_PAGES_WORKFLOW")
        );
    }

    #[test]
    fn a_workflow_path_is_refused() {
        for bad in [
            "../pages.yml",
            ".github/workflows/pages.yml",
            "pages",
            "pages.yml.sh",
            "-pages.yml",
            ".yml",
            "pa ges.yml",
        ] {
            let e = env(&[
                ("SITESYNC_PAGES_MODE", "workflow"),
                ("SITESYNC_PAGES_WORKFLOW", bad),
            ]);
            assert!(mode_from_env(&e).is_err(), "{bad}");
        }
        for good in ["pages.yml", "deploy-pages.yaml", "Pages_2.yml"] {
            let e = env(&[
                ("SITESYNC_PAGES_MODE", "workflow"),
                ("SITESYNC_PAGES_WORKFLOW", good),
            ]);
            assert!(mode_from_env(&e).is_ok(), "{good}");
        }
    }

    #[test]
    fn a_wait_out_of_bounds_is_refused() {
        for bad in ["5", "7200", "14", "1801", "-1", "+60", "60s", "1e3"] {
            let mut e = workflow();
            e.push(("SITESYNC_PAGES_WAIT", bad));
            assert!(mode_from_env(&env(&e)).is_err(), "{bad}");
        }
        let mut e = workflow();
        e.push(("SITESYNC_PAGES_WAIT", "900"));
        assert!(matches!(
            mode_from_env(&env(&e)),
            Ok(Mode::Workflow { wait: 900, .. })
        ));
        assert!(matches!(
            mode_from_env(&env(&workflow())),
            Ok(Mode::Workflow { wait: 240, .. })
        ));
    }

    #[test]
    fn a_branch_setting_in_workflow_mode_is_refused() {
        let mut e = workflow();
        e.push(("SITESYNC_PAGES_BRANCH", "gh-pages"));
        assert!(
            mode_from_env(&env(&e))
                .unwrap_err()
                .contains("SITESYNC_PAGES_BRANCH")
        );
    }

    #[test]
    fn workflow_mode_has_its_own_host_id_and_the_same_address() {
        let c = Config::from_env(&env(&workflow())).unwrap();
        assert_eq!(c.host_id("chat"), "sam:reading-list:workflow:chat");
        assert_eq!(
            c.address("chat"),
            "https://sam.github.io/reading-list/chat/"
        );
        let mut e = workflow();
        e.push(("SITESYNC_PAGES_ROOT_SITE", "home"));
        e.push(("SITESYNC_PAGES_URL", "https://books.example/"));
        let c = Config::from_env(&env(&e)).unwrap();
        assert_eq!(c.address("home"), "https://books.example/");
        assert_eq!(c.address("chat"), "https://books.example/chat/");
    }

    #[test]
    fn a_remote_must_be_an_absolute_path() {
        let mut e = base();
        e.push(("SITESYNC_PAGES_REMOTE", "ext::sh -c touch% /tmp/x"));
        assert!(Config::from_env(&env(&e)).is_err());
    }
}
