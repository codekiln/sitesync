//! The four storage requests, each made of `curl` runs against
//! `<origin>/<bucket>/<prefix><name>`.
//!
//! The bucket is in the path, never in the host name, so every connection
//! goes to the configured host. `curl` is told to follow no redirect and to
//! speak only HTTPS. A response other than the expected status fails the
//! request with that status alone.

use crate::config::Config;
use crate::curl::Transport;
use crate::{MAX_CURSOR, is_object_name, object_line};
use sitesync_sdk::digest::{Sha256, hex};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

/// The largest object `get` writes: the largest `file` field a manifest may
/// declare.
pub const MAX_OBJECT: u64 = 1 << 30;

/// Seconds `curl` may take to connect.
const CONNECT_TIMEOUT: &str = "30";

/// Whether `c` is a cursor this program accepts and answers: printable
/// ASCII, at most [`MAX_CURSOR`] bytes.
pub fn valid_cursor(c: &str) -> bool {
    !c.is_empty() && c.len() <= MAX_CURSOR && c.bytes().all(|b| b.is_ascii_graphic())
}

/// Percent-encodes every byte but the unreserved ones, as a signed query
/// value needs.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One answer from one `curl` run.
struct Reply {
    status: u16,
    body: Vec<u8>,
}

pub struct Store<'a> {
    pub cfg: &'a Config,
    pub t: &'a mut dyn Transport,
}

impl Store<'_> {
    fn object_url(&self, name: &str) -> String {
        format!(
            "{}/{}/{}{}",
            self.cfg.origin, self.cfg.bucket, self.cfg.prefix, name
        )
    }

    /// The arguments every run starts with. `-q` must come first: it stops
    /// curl from reading a `.curlrc` that could add a redirect, a proxy or
    /// a trace file.
    fn base_args(&self) -> Vec<String> {
        [
            "-q",
            "--config",
            "-",
            "--silent",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "0",
            "--noproxy",
            "*",
            "--connect-timeout",
            CONNECT_TIMEOUT,
            "--aws-sigv4",
        ]
        .iter()
        .map(|s| s.to_string())
        .chain([
            format!("aws:amz:{}:s3", self.cfg.region),
            "--write-out".to_string(),
            "\\n%{response_code}".to_string(),
        ])
        .collect()
    }

    /// Runs curl and splits its output into the body and the status. `what`
    /// names the request and object for an error.
    fn run(&mut self, extra: &[String], url: &str, what: &str) -> Result<Reply, String> {
        let mut args = self.base_args();
        args.extend(extra.iter().cloned());
        args.push("--url".into());
        args.push(url.to_string());
        let config = self.cfg.key.curl_config();
        let out = self.t.run(&args, config.as_bytes())?;
        let status = status_of(&out.stdout);
        match out.exit {
            Some(0) => {}
            Some(n) => return Err(format!("{what}: curl stopped with exit status {n}")),
            None => return Err(format!("{what}: curl was stopped by a signal")),
        }
        let Some((status, body_len)) = status else {
            return Err(format!("{what}: curl reported no HTTP status"));
        };
        let mut body = out.stdout;
        body.truncate(body_len);
        Ok(Reply { status, body })
    }

    /// `stat`: one HEAD request per name. 200 means the store holds it and
    /// 404 that it does not; anything else fails the request.
    pub fn stat(&mut self, names: &[String]) -> Result<Vec<String>, String> {
        let mut lines = Vec::new();
        for name in names {
            let what = format!("stat {name}");
            let r = self.run(&["--head".to_string()], &self.object_url(name), &what)?;
            match r.status {
                200 => lines.push(object_line(name)),
                404 => {}
                s => return Err(format!("{what}: the store answered HTTP {s}")),
            }
        }
        lines.push(r#"{"ok":true}"#.to_string());
        Ok(lines)
    }

    /// `list`: one page of ListObjectsV2 under the prefix. Only keys of the
    /// form `<prefix><sha256>.<ext>` are answered; any other key under the
    /// prefix is left out.
    pub fn list(&mut self, cursor: Option<&str>) -> Result<Vec<String>, String> {
        // The query names in the order a signed request sorts them.
        let mut url = format!("{}/{}?", self.cfg.origin, self.cfg.bucket);
        if let Some(c) = cursor {
            url.push_str(&format!("continuation-token={}&", encode(c)));
        }
        url.push_str(&format!(
            "list-type=2&max-keys=1000&prefix={}",
            encode(&self.cfg.prefix)
        ));
        let r = self.run(&[], &url, "list")?;
        if r.status != 200 {
            return Err(format!("list: the store answered HTTP {}", r.status));
        }
        let page = parse_list(&r.body).ok_or("list: the store's answer is not a list page")?;
        let mut lines = Vec::new();
        for key in &page.keys {
            if let Some(name) = key.strip_prefix(self.cfg.prefix.as_str())
                && is_object_name(name)
            {
                lines.push(object_line(name));
            }
        }
        let last = match page.next {
            Some(next) if valid_cursor(&next) && Some(next.as_str()) != cursor => {
                json::to_string(&obj([
                    ("ok", Value::Bool(true)),
                    ("cursor", Value::Str(next)),
                ]))
            }
            Some(_) => return Err("list: the store's next cursor is not one to send back".into()),
            None => r#"{"ok":true}"#.to_string(),
        };
        lines.push(last);
        Ok(lines)
    }

    /// `put`: checks every file before any upload, then sends each with one
    /// PUT. A file must be a regular file whose SHA-256 is the hash in its
    /// name, and that hash is sent as the signed `x-amz-content-sha256`, so
    /// a service that checks it refuses bytes changed on the way. The first
    /// upload the store does not accept with 200 fails the request.
    pub fn put(&mut self, dir: &str, names: &[String]) -> Result<Vec<String>, String> {
        let dir = Path::new(dir);
        real_folder(dir, "put")?;
        for name in names {
            check_file(&dir.join(name), name)?;
        }
        let mut stored = 0i64;
        for name in names {
            let what = format!("put {name}");
            let path = dir.join(name);
            // The hash in the name, already checked against the file, is
            // the signed payload hash. Without it curl signs
            // UNSIGNED-PAYLOAD, and the signature would not cover the bytes.
            let hash = name.split_once('.').map(|(h, _)| h).unwrap_or("");
            let extra = [
                "--header".to_string(),
                format!("x-amz-content-sha256: {hash}"),
                "--upload-file".to_string(),
                path.to_string_lossy().into_owned(),
            ];
            let r = self.run(&extra, &self.object_url(name), &what)?;
            if r.status != 200 {
                return Err(format!("{what}: the store answered HTTP {}", r.status));
            }
            stored += 1;
        }
        Ok(vec![json::to_string(&obj([
            ("ok", Value::Bool(true)),
            ("stored", Value::Int(stored)),
        ]))])
    }

    /// `get`: writes each object the store holds to `dir/<name>` through a
    /// temporary file in `dir` and a rename. A name the store answers 404
    /// for is skipped. The content is written as the store sent it: the
    /// core checks each file against its name.
    pub fn get(&mut self, dir: &str, names: &[String]) -> Result<Vec<String>, String> {
        let dir = Path::new(dir);
        real_folder(dir, "get")?;
        let empty = fs::read_dir(dir)
            .map_err(|_| "get: the folder cannot be read".to_string())?
            .next()
            .is_none();
        if !empty {
            return Err("get: the folder is not empty".into());
        }
        for name in names {
            let what = format!("get {name}");
            let part = dir.join(format!(".{name}.part"));
            let result = self.get_one(name, &part, &dir.join(name), &what);
            if result.is_err() {
                let _ = fs::remove_file(&part);
            }
            result?;
        }
        Ok(vec![r#"{"ok":true}"#.to_string()])
    }

    fn get_one(&mut self, name: &str, part: &Path, to: &Path, what: &str) -> Result<(), String> {
        match fs::symlink_metadata(part) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => return Err(format!("{what}: the folder changed while it was written")),
        }
        let extra = [
            "--max-filesize".to_string(),
            MAX_OBJECT.to_string(),
            "--output".to_string(),
            part.to_string_lossy().into_owned(),
        ];
        let r = self.run(&extra, &self.object_url(name), what)?;
        match r.status {
            200 => {}
            404 => {
                let _ = fs::remove_file(part);
                return Ok(());
            }
            s => return Err(format!("{what}: the store answered HTTP {s}")),
        }
        match fs::symlink_metadata(part) {
            Ok(m) if m.file_type().is_file() => {}
            _ => return Err(format!("{what}: curl wrote no regular file")),
        }
        fs::rename(part, to).map_err(|_| format!("{what}: the file could not be renamed"))
    }
}

/// The status `--write-out '\n%{response_code}'` printed at the end of
/// `stdout`, and the length of the body before it.
fn status_of(stdout: &[u8]) -> Option<(u16, usize)> {
    let at = stdout.iter().rposition(|&b| b == b'\n')?;
    let code = std::str::from_utf8(&stdout[at + 1..]).ok()?;
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match code.parse::<u16>().ok()? {
        0 => None,
        n => Some((n, at)),
    }
}

/// Refuses a folder that is a symbolic link or not a folder.
fn real_folder(dir: &Path, op: &str) -> Result<(), String> {
    match fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_symlink() => Err(format!("{op}: the folder is a symbolic link")),
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(format!("{op}: the folder is not a folder")),
        Err(_) => Err(format!("{op}: the folder cannot be read")),
    }
}

/// Refuses a file that is not a regular file or whose SHA-256, computed
/// while reading, is not the hash in its name.
fn check_file(path: &Path, name: &str) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => {}
        Ok(_) => return Err(format!("put {name}: not a regular file")),
        Err(_) => return Err(format!("put {name}: the file is missing")),
    }
    let mut f = fs::File::open(path).map_err(|_| format!("put {name}: the file cannot be read"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|_| format!("put {name}: the file cannot be read"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let hash = name.split_once('.').map(|(h, _)| h).unwrap_or("");
    if hex(&h.finish()) != hash {
        return Err(format!(
            "put {name}: the file's SHA-256 is not the hash in its name"
        ));
    }
    Ok(())
}

/// What one ListObjectsV2 page says.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub keys: Vec<String>,
    /// The cursor for the next page, when the list is truncated.
    pub next: Option<String>,
}

/// Reads the `Key`, `IsTruncated` and `NextContinuationToken` elements of a
/// ListObjectsV2 answer. Returns `None` when the body is not such an
/// answer, or says it is truncated without a token.
pub fn parse_list(body: &[u8]) -> Option<Page> {
    let text = std::str::from_utf8(body).ok()?;
    if !text.contains("<ListBucketResult") {
        return None;
    }
    let truncated = match elements(text, "IsTruncated").first().map(String::as_str) {
        Some("true") => true,
        Some("false") | None => false,
        Some(_) => return None,
    };
    let next = elements(text, "NextContinuationToken").into_iter().next();
    if truncated && next.is_none() {
        return None;
    }
    Some(Page {
        keys: elements(text, "Key"),
        next: if truncated { next } else { None },
    })
}

/// The unescaped text of every `<tag>…</tag>` in `text`. An element whose
/// text holds markup or an entity it cannot read is skipped.
fn elements(text: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(&open) {
        rest = &rest[i + open.len()..];
        let Some(j) = rest.find(&close) else { break };
        if let Some(v) = unescape(&rest[..j]) {
            out.push(v);
        }
        rest = &rest[j + close.len()..];
    }
    out
}

fn unescape(s: &str) -> Option<String> {
    if s.contains('<') {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let j = rest.find(';')?;
        out.push(match &rest[..=j] {
            "&amp;" => '&',
            "&lt;" => '<',
            "&gt;" => '>',
            "&quot;" => '"',
            "&apos;" => '\'',
            _ => return None,
        });
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    Some(out)
}
