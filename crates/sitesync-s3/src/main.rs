#![forbid(unsafe_code)]
//! `sitesync-s3`: a sitesync store program for S3-compatible object
//! storage. sitesync starts it once per request; see `docs/media-store.md`.

use std::collections::BTreeMap;
use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("-V" | "--version")) {
        println!("sitesync-s3 {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut input = Vec::new();
    let _ = std::io::stdin().take(1 << 20).read_to_end(&mut input);
    let line = String::from_utf8_lossy(&input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let mut curl = sitesync_s3::curl::Curl::new(&env);
    let lines = sitesync_s3::handle(&line, &env, &mut curl);
    let mut out = std::io::stdout().lock();
    for l in lines {
        let _ = writeln!(out, "{l}");
    }
    let _ = out.flush();
}
