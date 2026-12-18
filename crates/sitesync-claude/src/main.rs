#![forbid(unsafe_code)]
//! `sitesync-claude`: a sitesync host adapter for Claude artifacts. sitesync
//! starts it once per request; see `docs/adapters.md`.

fn main() {
    let first = std::env::args().nth(1);
    if matches!(first.as_deref(), Some("-V" | "--version")) {
        println!("sitesync-claude {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    sitesync_agent_step::request::main_with(|line, env, notes| {
        let (lines, n) = sitesync_claude::handle(line, env);
        notes.extend(n);
        Ok(lines)
    });
}
