#![forbid(unsafe_code)]
//! `sitesync-chatgpt`: a sitesync host adapter for ChatGPT Sites. sitesync
//! starts it once per request; see `docs/adapters.md`.

fn main() {
    sitesync_agent_step::request::main_with(|line, env, notes| {
        let (lines, n) = sitesync_chatgpt::handle(line, env);
        notes.extend(n);
        Ok(lines)
    });
}
