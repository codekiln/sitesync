//! Shared helpers: a fake transport that records each `curl` run and
//! answers from a closure, made-up settings, and fresh folders under the
//! target directory. No test opens a network connection.

#![allow(dead_code)]

use sitesync_s3::curl::{Outcome, Transport};
use sitesync_sdk::files::sha256_hex;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub const ENDPOINT: &str = "https://storage.example.test";
pub const HOST: &str = "storage.example.test";
pub const BUCKET: &str = "example-recipes-media";
pub const KEY_ID: &str = "EXAMPLEKEYID0001";
pub const SECRET: &str = "example/Secret+Key0001";

/// One recorded `curl` run.
#[derive(Clone, Debug)]
pub struct Call {
    pub args: Vec<String>,
    pub stdin: String,
}

impl Call {
    /// The value after `flag`, if present.
    pub fn value(&self, flag: &str) -> Option<&str> {
        let i = self.args.iter().position(|a| a == flag)?;
        self.args.get(i + 1).map(String::as_str)
    }
    pub fn url(&self) -> &str {
        self.value("--url").expect("every run has --url")
    }
    pub fn has(&self, flag: &str) -> bool {
        self.args.iter().any(|a| a == flag)
    }
}

type Reply = Box<dyn FnMut(&Call) -> Outcome>;

/// A transport that records every run and answers with `reply`.
pub struct Fake {
    pub calls: Vec<Call>,
    reply: Reply,
}

impl Fake {
    pub fn new(reply: impl FnMut(&Call) -> Outcome + 'static) -> Self {
        Fake {
            calls: Vec::new(),
            reply: Box::new(reply),
        }
    }
    /// A transport that fails the test if it is ever used.
    pub fn unused() -> Self {
        Fake::new(|c| panic!("curl started: {:?}", c.args))
    }
}

impl Transport for Fake {
    fn run(&mut self, args: &[String], stdin: &[u8]) -> Result<Outcome, String> {
        let call = Call {
            args: args.to_vec(),
            stdin: String::from_utf8(stdin.to_vec()).unwrap(),
        };
        self.calls.push(call.clone());
        Ok((self.reply)(&call))
    }
}

/// curl's standard output for a body and a status, as `--write-out`
/// prints it.
pub fn reply(status: u16, body: &str) -> Outcome {
    Outcome {
        exit: Some(0),
        stdout: format!("{body}\n{status:03}").into_bytes(),
    }
}

/// The made-up settings every test starts from.
pub fn env() -> BTreeMap<String, String> {
    [
        ("SITESYNC_S3_ENDPOINT", ENDPOINT),
        ("SITESYNC_S3_REGION", "us-test-001"),
        ("SITESYNC_S3_BUCKET", BUCKET),
        ("SITESYNC_S3_ACCESS_KEY_ID", KEY_ID),
        ("SITESYNC_S3_SECRET_ACCESS_KEY", SECRET),
        ("PATH", "/usr/bin:/bin"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

pub fn env_with(name: &str, value: Option<&str>) -> BTreeMap<String, String> {
    let mut e = env();
    match value {
        Some(v) => e.insert(name.to_string(), v.to_string()),
        None => e.remove(name),
    };
    e
}

/// `<sha256 of content>.<ext>`.
pub fn name_for(content: &[u8], ext: &str) -> String {
    format!("{}.{ext}", sha256_hex(content))
}

/// A fresh folder under the target directory, mode 700, by its real path.
pub fn temp(name: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("s3")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();
    fs::canonicalize(base).unwrap()
}

/// A request line.
pub fn req(op: &str, rest: &str) -> String {
    if rest.is_empty() {
        format!(r#"{{"v":1,"op":"{op}","site":"recipes","store":"photos"}}"#)
    } else {
        format!(r#"{{"v":1,"op":"{op}","site":"recipes","store":"photos",{rest}}}"#)
    }
}

/// The names list of a request.
pub fn names(list: &[&str]) -> String {
    let quoted: Vec<String> = list.iter().map(|n| format!("\"{n}\"")).collect();
    format!("\"names\":[{}]", quoted.join(","))
}

/// The last line of an answer, which carries `ok`.
pub fn last(lines: &[String]) -> &str {
    lines.last().expect("an answer has a line")
}

pub fn assert_refused(lines: &[String]) {
    assert!(
        last(lines).starts_with(r#"{"error":"#) && last(lines).ends_with(r#","ok":false}"#),
        "expected ok:false, got {lines:?}"
    );
}

/// Asserts no line holds either key part or the word Authorization.
pub fn assert_no_key(text: &str) {
    assert!(!text.contains(KEY_ID), "key id leaked: {text}");
    assert!(!text.contains(SECRET), "secret leaked: {text}");
    assert!(!text.contains("Authorization"), "header leaked: {text}");
}
