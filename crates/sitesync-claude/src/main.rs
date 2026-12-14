#![forbid(unsafe_code)]
//! `sitesync-claude`: a sitesync host adapter for Claude artifacts. sitesync
//! starts it once per request; see `docs/adapters.md`.

use std::collections::BTreeMap;
use std::io::{Read, Write};

fn main() {
    let mut input = Vec::new();
    let _ = std::io::stdin()
        .take(sitesync_claude::MAX_REQUEST as u64 + 1)
        .read_to_end(&mut input);
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let (lines, notes) = sitesync_claude::handle_bytes(&input, &env);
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
