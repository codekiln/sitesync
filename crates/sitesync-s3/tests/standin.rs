//! The `sitesync-s3` program with a stand-in `curl` first on `PATH`. The
//! stand-in records its arguments, standard input and environment, and
//! answers with the body and status a test gives it, so these tests see
//! exactly what the real program hands to `curl`.

mod common;
use common::*;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const STANDIN: &str = r#"#!/bin/sh
here=$(dirname "$0")
n=$(( $(ls "$here/calls" | wc -l) / 3 ))
for a in "$@"; do printf '%s\n' "$a"; done > "$here/calls/$n.args"
cat > "$here/calls/$n.stdin"
env > "$here/calls/$n.env"
out=""
prev=""
for a in "$@"; do
  if [ "$prev" = "--output" ]; then out="$a"; fi
  prev="$a"
done
if [ -n "$out" ]; then cat "$here/reply.body" > "$out"; else cat "$here/reply.body"; fi
printf '\n%s' "$(cat "$here/reply.code")"
echo "curl: (22) a message that repeats $(cat "$here/calls/$n.stdin")" >&2
exit "$(cat "$here/reply.exit")"
"#;

struct World {
    bin: PathBuf,
}

impl World {
    fn new(status: &str, body: &str, exit: i32) -> World {
        let bin = temp("standin");
        fs::create_dir(bin.join("calls")).unwrap();
        fs::write(bin.join("curl"), STANDIN).unwrap();
        fs::set_permissions(bin.join("curl"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(bin.join("reply.body"), body).unwrap();
        fs::write(bin.join("reply.code"), status).unwrap();
        fs::write(bin.join("reply.exit"), exit.to_string()).unwrap();
        World { bin }
    }

    fn calls(&self) -> usize {
        fs::read_dir(self.bin.join("calls")).unwrap().count() / 3
    }

    fn call(&self, n: usize, what: &str) -> String {
        fs::read_to_string(self.bin.join("calls").join(format!("{n}.{what}"))).unwrap()
    }

    /// Runs the program with `env` and the shell variables a user might
    /// have set, which must never reach `curl`.
    fn run(&self, line: &str, env: &[(String, String)]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sitesync-s3"));
        cmd.env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("HOME", &self.bin)
            .env("AWS_SECRET_ACCESS_KEY", "example-shell-secret")
            .env("https_proxy", "https://proxy.example.test")
            .env("CURL_HOME", &self.bin)
            .envs(env.iter().cloned())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
}

fn settings() -> Vec<(String, String)> {
    env().into_iter().filter(|(k, _)| k != "PATH").collect()
}

fn without(name: &str) -> Vec<(String, String)> {
    settings().into_iter().filter(|(k, _)| k != name).collect()
}

fn text(o: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn photo() -> String {
    name_for(b"made-up photo bytes", "png")
}

fn put_dir() -> PathBuf {
    let dir = temp("standin-put");
    fs::write(dir.join(photo()), b"made-up photo bytes").unwrap();
    dir
}

fn put_line(dir: &Path) -> String {
    req(
        "put",
        &format!(r#""dir":"{}",{}"#, dir.display(), names(&[&photo()])),
    )
}

#[test]
fn key_is_in_no_argument() {
    let w = World::new("200", "", 0);
    let dir = put_dir();
    let o = w.run(&put_line(&dir), &settings());
    let (out, err) = text(&o);
    assert_eq!(out, "{\"ok\":true,\"stored\":1}\n");
    assert_eq!(err, "");
    assert!(o.status.success());
    assert_eq!(w.calls(), 1);
    let args = w.call(0, "args");
    assert!(!args.contains(KEY_ID) && !args.contains(SECRET), "{args}");
    assert_eq!(args.lines().next(), Some("-q"));
    assert_eq!(
        w.call(0, "stdin"),
        format!("user = \"{KEY_ID}:{SECRET}\"\n")
    );
}

#[test]
fn environment_reaching_curl_is_cleared() {
    let w = World::new("404", "", 0);
    let o = w.run(&req("stat", &names(&[&photo()])), &settings());
    assert!(o.status.success());
    let env = w.call(0, "env");
    for name in [
        "AWS_SECRET_ACCESS_KEY",
        "SITESYNC_S3_SECRET_ACCESS_KEY",
        "SITESYNC_S3_ACCESS_KEY_ID",
        "https_proxy",
        "HOME",
        "CURL_HOME",
    ] {
        assert!(
            !env.lines().any(|l| l.starts_with(&format!("{name}="))),
            "{name} reached curl"
        );
    }
    assert!(!env.contains(SECRET) && !env.contains(KEY_ID));
}

#[test]
fn missing_key_starts_no_curl() {
    let w = World::new("200", "", 0);
    let o = w.run(
        &req("stat", &names(&[&photo()])),
        &without("SITESYNC_S3_SECRET_ACCESS_KEY"),
    );
    let (out, err) = text(&o);
    assert!(
        out.contains("SITESYNC_S3_SECRET_ACCESS_KEY is not set"),
        "{out}"
    );
    assert!(out.contains("\"ok\":false"));
    assert_eq!(err, "");
    assert_eq!(w.calls(), 0);
}

#[test]
fn plain_http_endpoint_is_refused() {
    let w = World::new("200", "", 0);
    let mut env = without("SITESYNC_S3_ENDPOINT");
    env.push((
        "SITESYNC_S3_ENDPOINT".into(),
        "http://storage.example.test".into(),
    ));
    let (out, _) = text(&w.run(&req("list", ""), &env));
    assert!(out.contains("\"ok\":false"));
    assert_eq!(w.calls(), 0);
}

#[test]
fn bucket_shaped_like_an_option_is_refused() {
    let w = World::new("200", "", 0);
    let mut env = without("SITESYNC_S3_BUCKET");
    env.push(("SITESYNC_S3_BUCKET".into(), "--config /tmp/x".into()));
    let (out, _) = text(&w.run(&req("list", ""), &env));
    assert!(out.contains("\"ok\":false"));
    assert!(!out.contains("/tmp/x"));
    assert_eq!(w.calls(), 0);
}

#[test]
fn describe_needs_no_settings() {
    let w = World::new("200", "", 0);
    let (out, err) = text(&w.run(r#"{"v":1,"op":"describe"}"#, &[]));
    assert_eq!(out, "{\"ok\":true,\"versions\":[1]}\n");
    assert_eq!(err, "");
    assert_eq!(w.calls(), 0);
}

#[test]
fn redirect_to_another_host_is_not_followed() {
    let w = World::new(
        "307",
        "<Error><Code>TemporaryRedirect</Code><Endpoint>other.example.test</Endpoint></Error>",
        0,
    );
    let (out, err) = text(&w.run(&req("stat", &names(&[&photo()])), &settings()));
    assert_eq!(
        out,
        format!(
            "{{\"error\":\"stat {}: the store answered HTTP 307\",\"ok\":false}}\n",
            photo()
        )
    );
    assert_eq!(err, "");
    assert_eq!(w.calls(), 1);
    let args = w.call(0, "args");
    let args: Vec<&str> = args.lines().collect();
    assert!(!args.contains(&"-L") && !args.contains(&"--location"));
    let url = args[args.iter().position(|a| *a == "--url").unwrap() + 1];
    assert!(
        url.starts_with(&format!("https://{HOST}/{BUCKET}/")),
        "{url}"
    );
}

#[test]
fn storage_error_repeating_headers_leaks_no_key() {
    let body = format!(
        "<Error><Code>SignatureDoesNotMatch</Code><StringToSign>Authorization: AWS4-HMAC-SHA256 Credential={KEY_ID}/20261226/us-test-001/s3/aws4_request</StringToSign><Note>{SECRET}</Note></Error>"
    );
    let w = World::new("403", &body, 0);
    let dir = put_dir();
    let (out, err) = text(&w.run(&put_line(&dir), &settings()));
    assert!(out.contains("\"ok\":false") && out.contains("403"), "{out}");
    assert_no_key(&out);
    assert_no_key(&err);
    assert!(!out.contains("SignatureDoesNotMatch"));
}

#[test]
fn curl_error_text_is_not_repeated() {
    // The stand-in writes the key to its standard error and exits 22.
    let w = World::new("000", "", 22);
    let (out, err) = text(&w.run(&req("list", ""), &settings()));
    assert_eq!(
        out,
        "{\"error\":\"list: curl stopped with exit status 22\",\"ok\":false}\n"
    );
    assert_eq!(err, "");
}

#[test]
fn version_flag_prints_the_workspace_version() {
    for flag in ["--version", "-V"] {
        let o = Command::new(env!("CARGO_BIN_EXE_sitesync-s3"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(o.status.success());
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            concat!("sitesync-s3 ", env!("CARGO_PKG_VERSION"), "\n")
        );
    }
}
