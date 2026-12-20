#![forbid(unsafe_code)]
//! `sitesync-live`: deploy sitesync's demos to a person's own copies and run
//! the live tests against the person's own accounts.
//!
//! It is not part of the core. It starts `git`, `gh` and `cargo`, reads the
//! clock for its report, and reads `HOME` and the `XDG_*` folders. It reads
//! no credential: `gh` holds the GitHub sign-in, and the agent holds the
//! sign-ins of the Claude and ChatGPT hosts. Every plan, apply, pull and
//! check goes through `sitesync-sdk`, so its checks are the core's.

pub mod adapters;
pub mod cmd;
pub mod confirm;
pub mod deploy;
pub mod fsx;
pub mod harness;
pub mod ids;
pub mod init;
pub mod report;
pub mod run;
pub mod testsite;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The repository the demos come from. `init` refuses it as the Pages
/// repository unless the signed-in account owns it.
pub const UPSTREAM: &str = "codekiln/sitesync";

/// Where the program looks for its folders and which programs it runs.
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    /// `$XDG_STATE_HOME`, when set.
    pub state_home: Option<PathBuf>,
    /// `$XDG_CONFIG_HOME`, when set.
    pub config_home: Option<PathBuf>,
    /// The `PATH` given to `git`, `gh` and `cargo`.
    pub path: String,
    /// Whether standard input is a terminal.
    pub tty: bool,
}

impl Env {
    /// Read the process's environment.
    pub fn from_process() -> Result<Env, String> {
        use std::io::IsTerminal;
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let abs = |k: &str| var(k).map(PathBuf::from).filter(|p| p.is_absolute());
        Ok(Env {
            home: abs("HOME").ok_or("HOME is not set to an absolute folder")?,
            state_home: abs("XDG_STATE_HOME"),
            config_home: abs("XDG_CONFIG_HOME"),
            path: var("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
            tty: std::io::stdin().is_terminal(),
        })
    }

    /// `$XDG_STATE_HOME/sitesync`, or `~/.local/state/sitesync`.
    pub fn state_root(&self) -> PathBuf {
        self.state_home
            .clone()
            .unwrap_or_else(|| self.home.join(".local/state"))
            .join("sitesync")
    }

    /// Where the core keeps work order hashes: `orders` under
    /// `state_root`, the folder `agent::locate_orders` finds.
    pub fn orders_dir(&self) -> PathBuf {
        self.state_root().join("orders")
    }

    /// `$XDG_CONFIG_HOME/sitesync`, or `~/.config/sitesync`.
    pub fn config_dir(&self) -> PathBuf {
        self.config_home
            .clone()
            .unwrap_or_else(|| self.home.join(".config"))
            .join("sitesync")
    }

    /// The adapters file the core reads by default.
    pub fn adapters_file(&self) -> PathBuf {
        self.config_dir().join("adapters.json")
    }

    /// The harness's own settings.
    pub fn live_file(&self) -> PathBuf {
        self.config_dir().join("live.json")
    }

    /// The live-id list of #44.
    pub fn ids_file(&self) -> PathBuf {
        self.config_dir().join("live-ids.txt")
    }

    /// The whole environment of a program the harness starts.
    pub fn child_env(&self) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("PATH".to_string(), self.path.clone()),
            ("HOME".to_string(), self.home.display().to_string()),
        ])
    }
}

/// A path as text, for JSON and messages.
pub fn text(p: &Path) -> String {
    p.display().to_string()
}
