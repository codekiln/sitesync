#![forbid(unsafe_code)]
//! `sitesync-claude`: a sitesync host adapter for Claude artifacts. sitesync
//! starts it once per request; see `docs/adapters.md`.

fn main() {
    sitesync_agent_step::request::main_with(|line, env, notes| {
        let (lines, n) = sitesync_claude::handle(line, env);
        notes.extend(n);
        Ok(lines)
    });
}
