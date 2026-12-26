//! The few questions the core asks `git`: where the checkout is, which
//! commit and branch it is on, what the default branch is, and whether it
//! has changes. `git` runs with an argument list and no shell, with only the
//! environment the caller gives it and never a `GIT_*` variable, so a value
//! in the user's shell cannot point it at another repository.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How to run `git` for one site.
#[derive(Debug, Clone)]
pub struct Git {
    /// The folder `git` runs in.
    pub dir: PathBuf,
    pub env: BTreeMap<String, String>,
}

/// The default branch: a name given with `--default-branch`, or
/// `refs/remotes/origin/HEAD`.
#[derive(Debug, Clone)]
pub struct DefaultBranch {
    pub name: String,
    /// The commit at its tip, when the branch exists.
    pub tip: Option<String>,
}

impl Git {
    /// `env` is the adapters file's `git` environment, or else `PATH` and
    /// `HOME` from the caller's environment. `GIT_*` names are removed.
    pub fn new(dir: &Path, env: BTreeMap<String, String>) -> Git {
        let env = env
            .into_iter()
            .filter(|(k, _)| !k.starts_with("GIT_"))
            .collect();
        Git {
            dir: dir.to_path_buf(),
            env,
        }
    }

    fn run(&self, args: &[&str]) -> Result<(bool, String), String> {
        let o = Command::new("git")
            .env_clear()
            .envs(&self.env)
            .current_dir(&self.dir)
            .args(args)
            .output()
            .map_err(|e| format!("cannot run git: {e}"))?;
        Ok((
            o.status.success(),
            String::from_utf8_lossy(&o.stdout)
                .trim_end_matches('\n')
                .to_string(),
        ))
    }

    fn need(&self, args: &[&str]) -> Result<String, String> {
        match self.run(args)? {
            (true, out) => Ok(out),
            (false, _) => Err(format!(
                "git {} failed in {}",
                args.join(" "),
                self.dir.display()
            )),
        }
    }

    /// The top of the working tree, or an error when the folder is not in a
    /// git checkout.
    pub fn toplevel(&self) -> Result<PathBuf, String> {
        match self.run(&["rev-parse", "--show-toplevel"])? {
            (true, out) if !out.is_empty() => Ok(PathBuf::from(out)),
            _ => Err(format!("{}: not in a git checkout", self.dir.display())),
        }
    }

    /// This working tree's own git folder, absolute: `.git`, or for a
    /// linked worktree its folder under the repository's `worktrees/`.
    pub fn git_dir(&self) -> Result<PathBuf, String> {
        match self.run(&["rev-parse", "--absolute-git-dir"])? {
            (true, out) if !out.is_empty() => Ok(PathBuf::from(out)),
            _ => Err(format!("{}: not in a git checkout", self.dir.display())),
        }
    }

    /// The commit HEAD names, or `None` before the first commit.
    pub fn head(&self) -> Result<Option<String>, String> {
        match self.run(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])? {
            (true, out) => Ok(Some(out)),
            (false, _) => Ok(None),
        }
    }

    /// The current branch's short name, or `None` for a detached HEAD.
    pub fn branch(&self) -> Result<Option<String>, String> {
        match self.run(&["symbolic-ref", "--quiet", "HEAD"])? {
            (true, out) => Ok(out.strip_prefix("refs/heads/").map(str::to_string)),
            (false, _) => Ok(None),
        }
    }

    fn commit_of(&self, reference: &str) -> Result<Option<String>, String> {
        let spec = format!("{reference}^{{commit}}");
        match self.run(&["rev-parse", "--verify", "--quiet", &spec])? {
            (true, out) => Ok(Some(out)),
            (false, _) => Ok(None),
        }
    }

    /// The default branch: `flag`, or the branch `refs/remotes/origin/HEAD`
    /// points to. With neither, an error.
    pub fn default_branch(&self, flag: Option<&str>) -> Result<DefaultBranch, String> {
        if let Some(name) = flag {
            if name.is_empty() || name.starts_with('-') || name.contains("..") {
                return Err(format!("{}: not a branch name", crate::site::quoted(name)));
            }
            let mut tip = self.commit_of(&format!("refs/heads/{name}"))?;
            if tip.is_none() {
                tip = self.commit_of(&format!("refs/remotes/origin/{name}"))?;
            }
            return Ok(DefaultBranch {
                name: name.to_string(),
                tip,
            });
        }
        match self.run(&["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"])? {
            (true, target) => {
                let name = target
                    .strip_prefix("refs/remotes/origin/")
                    .unwrap_or(&target)
                    .to_string();
                let tip = self.commit_of(&target)?;
                Ok(DefaultBranch { name, tip })
            }
            (false, _) => Err(
                "cannot tell which branch is the default: give --default-branch NAME, or set refs/remotes/origin/HEAD (git remote set-head origin --auto)"
                    .into(),
            ),
        }
    }

    /// Paths with uncommitted changes, untracked files included, relative
    /// to the top of the working tree. Ignored files are left out.
    pub fn changes(&self) -> Result<Vec<String>, String> {
        let out = self.need(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
        let mut paths = Vec::new();
        let mut parts = out.split('\0').filter(|p| !p.is_empty());
        while let Some(entry) = parts.next() {
            let (code, path) = entry.split_at(entry.len().min(3));
            paths.push(path.to_string());
            // A rename or copy is followed by its old path.
            if (code.starts_with('R') || code.starts_with('C'))
                && let Some(old) = parts.next()
            {
                paths.push(old.to_string());
            }
        }
        Ok(paths)
    }

    /// Whether a path is ignored by git.
    pub fn ignored(&self, path: &Path) -> Result<bool, String> {
        let p = path.to_string_lossy();
        Ok(self.run(&["check-ignore", "--quiet", "--", &p])?.0)
    }
}

/// Refuse to go on when the checkout is on its default branch: its current
/// branch is the default, or HEAD is detached at the default branch's tip.
pub fn refuse_default_branch(git: &Git, flag: Option<&str>, what: &str) -> Result<(), String> {
    git.toplevel()?;
    let default = git.default_branch(flag)?;
    let on_default = match git.branch()? {
        Some(b) => b == default.name,
        None => default.tip.is_some() && git.head()? == default.tip,
    };
    if on_default {
        return Err(format!(
            "{what} writes rows for a pull request, so it does not run on the default branch {}; create a branch first (git switch -c pull-rows)",
            crate::site::quoted(&default.name)
        ));
    }
    Ok(())
}
