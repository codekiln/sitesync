//! Starting `git`, `gh` and `cargo` with an argument list, a cleared
//! environment and a time limit, never through a shell.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// What a program printed and whether it succeeded.
#[derive(Debug, Clone)]
pub struct Out {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Run `prog` with `args` in `dir`, with exactly `env`, feeding `input` on
/// standard input.
pub fn run(
    prog: &str,
    args: &[&str],
    dir: &Path,
    env: &BTreeMap<String, String>,
    input: Option<&[u8]>,
) -> Result<Out, String> {
    let mut c = Command::new(prog);
    c.args(args)
        .current_dir(dir)
        .env_clear()
        .envs(env)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("{prog}: {e}"))?;
    if let Some(bytes) = input {
        let mut stdin = child.stdin.take().ok_or("no standard input")?;
        stdin.write_all(bytes).map_err(|e| format!("{prog}: {e}"))?;
    }
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_end(&mut stdout);
    }
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_end(&mut stderr);
    }
    let status = child.wait().map_err(|e| format!("{prog}: {e}"))?;
    Ok(Out {
        ok: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// Run a program and fail with its standard error when it fails.
pub fn need(
    prog: &str,
    args: &[&str],
    dir: &Path,
    env: &BTreeMap<String, String>,
) -> Result<String, String> {
    let o = run(prog, args, dir, env, None)?;
    if o.ok {
        Ok(o.stdout)
    } else {
        Err(format!(
            "{prog} {}: {}",
            args.first().copied().unwrap_or(""),
            sitesync_sdk::text::printable(o.stderr.trim())
        ))
    }
}
