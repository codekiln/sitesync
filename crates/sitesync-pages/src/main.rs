#![forbid(unsafe_code)]
//! `sitesync-pages`: a sitesync host adapter for GitHub Pages. sitesync
//! starts it once per request; see `docs/adapters.md`. A deploy workflow
//! runs `sitesync-pages digests <site>=<folder> ...` to record what it
//! uploads.

use std::collections::BTreeMap;
use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("-V" | "--version")) {
        println!("sitesync-pages {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().map(String::as_str) == Some("digests") {
        match sitesync_pages::workflow::digests_command(&args[1..]) {
            Ok(out) => println!("{out}"),
            Err(e) => {
                eprintln!("sitesync-pages digests: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let mut input = Vec::new();
    let _ = std::io::stdin().take(1 << 20).read_to_end(&mut input);
    let line = String::from_utf8_lossy(&input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let (lines, notes) = sitesync_pages::handle(&line, &env);
    let mut err = std::io::stderr().lock();
    for n in notes {
        let _ = writeln!(err, "{n}");
    }
    let mut out = std::io::stdout().lock();
    for l in lines {
        let _ = writeln!(out, "{l}");
    }
    let _ = out.flush();
}
