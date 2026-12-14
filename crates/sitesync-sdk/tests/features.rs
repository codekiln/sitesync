//! A manifest's `features`: what a reader gets from a host ability on each
//! copy. Each test name says what a manifest tries and what must happen.

use sitesync_sdk::json;
use sitesync_sdk::manifest::{self, Ability, Entry, Manifest};

/// A manifest with the three copies, a `tips` collection and `features`.
fn with_features(features: &str) -> String {
    format!(
        r#"{{
  "site": "coach",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {{
    "tips": {{"kind": "append", "reach": "git", "fields": {{"text": {{"type": "text"}}}},
              "on": {{"claude": "write", "chatgpt": "write", "pages": {{"none": true, "reason": "No store."}}}}}}
  }},
  "features": {features}
}}"#
    )
}

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    manifest::parse(&json::parse(text, json::LIMITS).unwrap())
}

fn refused(features: &str) -> String {
    match parse(&with_features(features)) {
        Ok(_) => panic!("the manifest should be refused: {features}"),
        Err(e) => e.join("\n"),
    }
}

const LINK: &str = r#"{"link": "claude", "reason": "Only the Claude copy has a model."}"#;

fn coach(claude: &str, chatgpt: &str, pages: &str) -> String {
    format!(
        r#"{{"coach": {{"needs": "ai", "on": {{"claude": {claude}, "chatgpt": {chatgpt}, "pages": {pages}}}}}}}"#
    )
}

#[test]
fn a_full_manifest_with_features_is_read() {
    let m = parse(&with_features(&format!(
        r#"{{
      "coach": {{"needs": "ai", "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}},
      "read-aloud": {{"needs": "speech", "on": {{"claude": "use", "chatgpt": {{"none": true, "reason": "No speech here."}}, "pages": {{"none": true, "reason": "No speech here."}}}}}},
      "calendar": {{"needs": "connectors", "connector": {{"server": "Calendar", "tools": ["list_events"]}},
                    "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}
    }}"#
    )))
    .unwrap();
    assert_eq!(m.features.len(), 3);
    let c = &m.features["coach"];
    assert_eq!(c.ability(), Ability::Ai);
    assert_eq!(c.on()["claude"], Entry::Use);
    assert!(matches!(&c.on()["pages"], Entry::Link { to, .. } if to == "claude"));
    let cal = m.features["calendar"].connector().unwrap();
    assert_eq!(cal.server(), "Calendar");
    assert_eq!(cal.tools(), ["list_events"]);
    let u = m.uses("claude");
    assert_eq!(u.text(), "ai, speech, connectors: Calendar (list_events)");
    assert_eq!(
        json::to_string(&u.to_value()),
        r#"{"ai":{},"connectors":{"servers":[{"server":"Calendar","tools":["list_events"]}]},"speech":{}}"#
    );
    assert!(m.uses("pages").is_empty());
}

#[test]
fn a_manifest_without_features_is_read() {
    let m = parse(r#"{"site": "s", "copies": ["pages"], "collections": {}}"#).unwrap();
    assert!(m.features.is_empty());
    assert!(m.uses("pages").is_empty());
}

#[test]
fn a_feature_that_leaves_a_copy_out_is_refused_and_names_it() {
    let e = refused(&format!(
        r#"{{"coach": {{"needs": "ai", "on": {{"claude": "use", "pages": {LINK}}}}}}}"#
    ));
    assert!(
        e.contains("features.coach") && e.contains("\"chatgpt\""),
        "{e}"
    );
}

#[test]
fn a_feature_entry_for_an_unknown_copy_is_refused() {
    let e = refused(&format!(
        r#"{{"coach": {{"needs": "ai", "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}, "netlify": "use"}}}}}}"#
    ));
    assert!(
        e.contains("netlify") && e.contains("not one of the copies"),
        "{e}"
    );
}

#[test]
fn an_unknown_ability_is_refused_and_the_known_ones_are_listed() {
    let e = refused(&format!(
        r#"{{"coach": {{"needs": "telepathy", "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}}}"#
    ));
    assert!(e.contains("telepathy"), "{e}");
    assert!(e.contains(&Ability::names()), "{e}");
}

#[test]
fn a_link_or_none_without_a_reason_is_refused() {
    refused(&coach(r#""use""#, LINK, r#"{"none": true}"#));
    refused(&coach(r#""use""#, r#"{"link": "claude"}"#, LINK));
    refused(&coach(
        r#""use""#,
        LINK,
        r#"{"none": true, "reason": "  "}"#,
    ));
}

#[test]
fn an_entry_with_options_is_refused() {
    let e = refused(&coach(r#"{"use": {"model": "large"}}"#, LINK, LINK));
    assert!(e.contains("no options"), "{e}");
    refused(&coach(
        r#""use""#,
        LINK,
        r#"{"none": true, "reason": "x", "extra": 1}"#,
    ));
}

#[test]
fn a_form_in_a_feature_is_refused_because_a_form_sends_a_row() {
    let e = refused(&coach(r#""use""#, LINK, r#"{"form": "ask"}"#));
    assert!(e.contains("a form sends a row"), "{e}");
}

#[test]
fn a_link_to_a_copy_that_does_not_use_the_feature_is_refused_and_names_both() {
    let e = refused(&coach(
        r#""use""#,
        r#"{"none": true, "reason": "No key."}"#,
        r#"{"link": "chatgpt", "reason": "Go there."}"#,
    ));
    assert!(e.contains("on.pages") && e.contains("\"chatgpt\""), "{e}");
}

#[test]
fn a_link_to_itself_is_refused() {
    let e = refused(&coach(
        r#"{"link": "claude", "reason": "Here."}"#,
        r#""use""#,
        r#"{"link": "chatgpt", "reason": "There."}"#,
    ));
    assert!(e.contains("links to itself"), "{e}");
}

#[test]
fn a_feature_no_copy_uses_is_refused_as_unused() {
    let none = r#"{"none": true, "reason": "Not here."}"#;
    let e = refused(&coach(none, none, none));
    assert!(e.contains("unused"), "{e}");
}

#[test]
fn a_connectors_feature_without_its_connector_is_refused() {
    let e = refused(&format!(
        r#"{{"cal": {{"needs": "connectors", "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}}}"#
    ));
    assert!(e.contains("server and tools"), "{e}");
}

fn connector(c: &str) -> String {
    format!(
        r#"{{"cal": {{"needs": "connectors", "connector": {c}, "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}}}"#
    )
}

#[test]
fn a_tool_name_shaped_like_a_path_is_refused() {
    refused(&connector(
        r#"{"server": "Calendar", "tools": ["../list"]}"#,
    ));
    refused(&connector(
        r#"{"server": "Calendar", "tools": ["list events"]}"#,
    ));
    refused(&connector(r#"{"server": "Calendar", "tools": []}"#));
}

#[test]
fn a_repeated_tool_is_refused() {
    let e = refused(&connector(
        r#"{"server": "Calendar", "tools": ["list_events", "list_events"]}"#,
    ));
    assert!(e.contains("twice"), "{e}");
}

#[test]
fn a_bad_server_name_is_refused() {
    refused(&connector(r#"{"server": " Calendar", "tools": ["a"]}"#));
    refused(&connector(r#"{"server": "Cal/../endar", "tools": ["a"]}"#));
    refused(&connector(r#"{"server": "", "tools": ["a"]}"#));
    refused(&connector(&format!(
        r#"{{"server": "{}", "tools": ["a"]}}"#,
        "a".repeat(65)
    )));
    refused(&connector(
        r#"{"server": "Calendar", "tools": ["a"], "scopes": ["all"]}"#,
    ));
}

#[test]
fn a_connector_on_an_ai_feature_is_refused() {
    let e = refused(&format!(
        r#"{{"coach": {{"needs": "ai", "connector": {{"server": "Calendar", "tools": ["a"]}}, "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}}}"#
    ));
    assert!(e.contains("only a connectors feature"), "{e}");
}

fn tools(prefix: &str, n: usize) -> String {
    (0..n)
        .map(|i| format!(r#""{prefix}{i}""#))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn two_connectors_features_that_together_ask_too_much_are_refused() {
    let e = refused(&format!(
        r#"{{
      "one": {{"needs": "connectors", "connector": {{"server": "Calendar", "tools": [{}]}}, "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}},
      "two": {{"needs": "connectors", "connector": {{"server": "Calendar", "tools": [{}]}}, "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}
    }}"#,
        tools("a", 20),
        tools("b", 20)
    ));
    assert!(e.contains("\"claude\"") && e.contains("Calendar"), "{e}");
}

#[test]
fn more_than_eight_connector_servers_on_one_copy_are_refused() {
    let features: Vec<String> = (0..9)
        .map(|i| {
            format!(
                r#""f{i}": {{"needs": "connectors", "connector": {{"server": "Server {i}", "tools": ["a"]}}, "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}"#
            )
        })
        .collect();
    let e = refused(&format!("{{{}}}", features.join(",")));
    assert!(e.contains("9 connector servers"), "{e}");
}

#[test]
fn a_feature_named_like_a_collection_is_refused() {
    let e = refused(&format!(
        r#"{{"tips": {{"needs": "ai", "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}}}"#
    ));
    assert!(
        e.contains("features.tips") && e.contains("collection"),
        "{e}"
    );
}

#[test]
fn a_feature_name_shaped_like_a_path_is_refused() {
    let e = refused(&format!(
        r#"{{"../coach": {{"needs": "ai", "on": {{"claude": "use", "chatgpt": {LINK}, "pages": {LINK}}}}}}}"#
    ));
    assert!(e.contains("not a name"), "{e}");
}

#[test]
fn features_that_are_not_an_object_are_refused() {
    refused("[]");
}
