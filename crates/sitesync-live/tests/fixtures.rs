//! The recorded tool shapes in `tests/fixtures/` against the harness: the
//! calls it makes match the recorded arguments, and it reads the recorded
//! results.

use sitesync_live::harness::{self, Next};
use sitesync_sdk::agent::{CallResult, Round};
use sitesync_sdk::json::{self, Value};

const SLUG: &str = "00000000-0000-4000-8000-0000000000f1";
const RUN: &str = "0a1b2c3d";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .trim()
    .to_string()
}

fn parsed(name: &str) -> Value {
    json::parse(&fixture(name), json::LIMITS).unwrap()
}

fn ok(output: String) -> CallResult {
    CallResult { ok: true, output }
}

#[test]
fn the_rows_calls_match_the_recorded_arguments() {
    let Next::Calls(first) = harness::claude_rows(SLUG, RUN, &[]) else {
        panic!()
    };
    let whoami = first.iter().find(|c| c.tool == "db_whoami").unwrap();
    assert_eq!(whoami.args, parsed("claude-db_whoami.args.json"));
    let decl = first.iter().find(|c| c.tool == "read_declaration").unwrap();
    assert_eq!(decl.args, parsed("claude-read_declaration.args.json"));
    let r1 = Round {
        calls: first,
        results: vec![
            ok(fixture("claude-get_artifact.result.json")),
            ok(format!(r#"{{"slug":"{SLUG}"}}"#)),
            ok(fixture("claude-db_whoami.result.json")),
        ],
    };
    let Next::Calls(second) = harness::claude_rows(SLUG, RUN, &[r1]) else {
        panic!()
    };
    assert_eq!(second[0].tool, "db_write");
    assert_eq!(second[0].args, parsed("claude-db_write.args.json"));
}

#[test]
fn the_delete_call_matches_the_recorded_arguments() {
    let (Next::Calls(first), _) = harness::claude_delete(Some(SLUG), RUN, &[]) else {
        panic!()
    };
    let r1 = Round {
        calls: first,
        results: vec![
            ok(fixture("claude-get_artifact.result.json")),
            ok(format!(r#"{{"slug":"{SLUG}"}}"#)),
        ],
    };
    let (Next::Calls(second), _) = harness::claude_delete(Some(SLUG), RUN, &[r1]) else {
        panic!()
    };
    assert_eq!(second[0].tool, "delete_artifact");
    assert_eq!(second[0].args, parsed("claude-delete_artifact.args.json"));
}

#[test]
fn the_recorded_list_sites_result_passes_the_test_site_check() {
    let Next::Calls(c) =
        harness::chatgpt_check("appgprj_fake0000000001", "sitesync live test", &[])
    else {
        panic!()
    };
    let r = Round {
        calls: c,
        results: vec![ok(fixture("chatgpt-list_sites.result.json"))],
    };
    assert_eq!(
        harness::chatgpt_check("appgprj_fake0000000001", "sitesync live test", &[r]),
        Next::Done(None)
    );
}
