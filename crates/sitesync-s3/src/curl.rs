//! Running `curl`.
//!
//! [`Transport`] is the one place the program reaches the network, so tests
//! put a fake in its place. [`Curl`] starts the real `curl` with an argument
//! list, a cleared environment and the key on standard input.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// The most standard output the program reads from one `curl` run: a list
/// page of 1,000 keys is far smaller.
pub const MAX_STDOUT: u64 = 16 << 20;

/// What one `curl` run gave back.
pub struct Outcome {
    /// `curl`'s exit status, or `None` when it was stopped by a signal.
    pub exit: Option<i32>,
    /// Standard output: a response body, if one was not sent to a file,
    /// then a newline and the HTTP status `--write-out` prints.
    pub stdout: Vec<u8>,
}

/// Runs `curl` once with `args`, writing `stdin` to its standard input.
pub trait Transport {
    fn run(&mut self, args: &[String], stdin: &[u8]) -> Result<Outcome, String>;
}

/// The environment names passed through to `curl`: where to find it and
/// which certificate authorities to trust. Everything else, including a
/// proxy setting and `HOME`, is dropped.
const PASSED: [&str; 5] = [
    "PATH",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "SYSTEMROOT",
];

/// The real `curl`, found on `PATH`.
pub struct Curl {
    env: BTreeMap<String, String>,
}

impl Curl {
    pub fn new(env: &BTreeMap<String, String>) -> Self {
        Curl {
            env: env
                .iter()
                .filter(|(k, _)| PASSED.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }
}

impl Transport for Curl {
    fn run(&mut self, args: &[String], stdin: &[u8]) -> Result<Outcome, String> {
        let mut child = Command::new("curl")
            .env_clear()
            .envs(&self.env)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // curl's own messages can repeat a URL or a header; none of it
            // is shown.
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "curl could not be started".to_string())?;
        if let Some(mut input) = child.stdin.take() {
            // A curl that exits early closes its input; the exit status
            // then says what happened.
            let _ = input.write_all(stdin);
        }
        let mut stdout = Vec::new();
        if let Some(out) = child.stdout.take() {
            let _ = out.take(MAX_STDOUT).read_to_end(&mut stdout);
        }
        let status = child
            .wait()
            .map_err(|_| "curl could not be waited for".to_string())?;
        Ok(Outcome {
            exit: status.code(),
            stdout,
        })
    }
}
