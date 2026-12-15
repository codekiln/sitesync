#![forbid(unsafe_code)]
//! The GitHub Pages adapter, built inside this crate so its tests can run
//! a live run against a local bare repository. It serves no host.

use std::collections::BTreeMap;
use std::io::{Read, Write};

fn main() {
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
