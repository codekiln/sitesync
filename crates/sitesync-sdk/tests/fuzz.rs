//! A fuzzer for the JSON reader and writer and the field-pattern matcher,
//! written with the standard library alone so it adds no package.
//!
//! `cargo test` runs a fixed number of cases from a fixed seed, so every run
//! checks the same inputs. `mise run fuzz` runs for a set time instead:
//! `SITESYNC_FUZZ_SECONDS` sets the time and `SITESYNC_FUZZ_SEED` the seed.
//! A failure prints the seed, the case number and the input.
//!
//! What every case checks:
//! - no input makes the reader, the writer or the matcher panic;
//! - a value the reader accepts, written out and read again, is the same value;
//! - a value the generator builds, written out, reads back as the same value;
//! - `parse_bytes` and `parse` agree on UTF-8 input;
//! - a pattern made of escaped literals matches only its own text;
//! - wrapping a pattern as `(p)`, `(p){1}` or `p|p` does not change what it
//!   matches;
//! - a match takes no more than a set time, whatever the pattern.

use sitesync_sdk::json::{self, Value};
use sitesync_sdk::text::Pattern;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

/// xorshift64*: small, fast and the same on every machine.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.max(1))
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// How long to run: a fixed count of cases, or a time from the environment.
enum Budget {
    Cases(u64),
    Until(Instant),
}

impl Budget {
    fn from_env(default_cases: u64) -> Budget {
        match std::env::var("SITESYNC_FUZZ_SECONDS") {
            Ok(s) => {
                let secs: u64 = s.parse().expect("SITESYNC_FUZZ_SECONDS is a whole number");
                Budget::Until(Instant::now() + Duration::from_secs(secs))
            }
            Err(_) => Budget::Cases(default_cases),
        }
    }
    fn more(&self, case: u64) -> bool {
        match self {
            Budget::Cases(n) => case < *n,
            Budget::Until(t) => !case.is_multiple_of(64) || Instant::now() < *t,
        }
    }
}

fn seed() -> u64 {
    match std::env::var("SITESYNC_FUZZ_SEED") {
        Ok(s) => s.parse().expect("SITESYNC_FUZZ_SEED is a whole number"),
        Err(_) => 0x5EED_0F51_755A_CE00,
    }
}

/// Run one case and turn a panic into a report naming the input.
fn guard(what: &str, seed: u64, case: u64, input: &dyn std::fmt::Debug, f: impl FnOnce()) {
    if let Err(e) = catch_unwind(AssertUnwindSafe(f)) {
        let msg = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        panic!("{what} failed: seed {seed}, case {case}, input {input:?}: {msg}");
    }
}

// ---------------------------------------------------------------- JSON

const JSON_SEEDS: &[&str] = &[
    r#"[]"#,
    r#"{}"#,
    r#"null"#,
    r#"true"#,
    r#"-9223372036854775808"#,
    r#"9223372036854775807"#,
    r#"[0,-1,12,"a",false,null,{"k":[[]]}]"#,
    r#"{"id":"r1","author":"Sample Reader","text":"hello","at":"2026-01-02T03:04:05Z"}"#,
    r#"["Aé😀\"\\\/\b\f\n\r\t"]"#,
    r#"{"a":{"b":{"c":{"d":[1,[2,[3]]]}}}}"#,
    "[\"caf\u{e9}\",\"\u{1f600}\",\"\u{2028}\"]",
    r#"  { "spaced" : [ 1 , 2 ] }  "#,
];

/// Bytes that matter to the JSON grammar, tried more often than random ones.
const JSON_BYTES: &[u8] = b"{}[]\",:\\/u0123456789abcdefABCDEF-+.eEtrufalsn \t\r\n\x00\x1f\x7f";

fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut b = base.to_vec();
    for _ in 0..=rng.below(4) {
        let pos = if b.is_empty() {
            0
        } else {
            rng.below(b.len() + 1)
        };
        let byte = if rng.chance(4) {
            rng.next() as u8
        } else {
            *rng.pick(JSON_BYTES)
        };
        match rng.below(6) {
            0 if pos < b.len() => b[pos] = byte,
            1 if pos < b.len() => {
                b.remove(pos);
            }
            2 if !b.is_empty() => {
                // Copy a run of the input to another place.
                let start = rng.below(b.len());
                let end = (start + 1 + rng.below(8)).min(b.len());
                let run: Vec<u8> = b[start..end].to_vec();
                let at = rng.below(b.len() + 1);
                b.splice(at..at, run);
            }
            3 => {
                // Splice in part of another seed.
                let other = rng.pick(JSON_SEEDS).as_bytes();
                let cut = rng.below(other.len() + 1);
                b.splice(pos..pos, other[..cut].iter().copied());
            }
            4 if pos < b.len() => b.truncate(pos),
            _ => b.insert(pos, byte),
        }
    }
    b
}

fn gen_char(rng: &mut Rng) -> char {
    match rng.below(8) {
        0 => *rng.pick(&['<', '>', '&', '"', '\\', '/', '\u{2028}', '\u{2029}']),
        1 => char::from_u32(rng.below(0x20) as u32).expect("control"),
        2 => *rng.pick(&[
            '\u{e9}',
            '\u{4e2d}',
            '\u{1f600}',
            '\u{10ffff}',
            '\u{feff}',
            '\u{7f}',
        ]),
        3 => char::from_u32(rng.below(0x11_0000) as u32).unwrap_or('?'),
        _ => (b'a' + rng.below(26) as u8) as char,
    }
}

fn gen_string(rng: &mut Rng) -> String {
    (0..rng.below(12)).map(|_| gen_char(rng)).collect()
}

fn gen_value(rng: &mut Rng, depth: usize) -> Value {
    let leaf = depth == 0 || rng.chance(3);
    match rng.below(if leaf { 4 } else { 6 }) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(2)),
        2 => Value::Int(match rng.below(4) {
            0 => i64::MIN,
            1 => i64::MAX,
            2 => rng.below(2000) as i64 - 1000,
            _ => rng.next() as i64,
        }),
        3 => Value::Str(gen_string(rng)),
        4 => Value::Arr(
            (0..rng.below(5))
                .map(|_| gen_value(rng, depth - 1))
                .collect(),
        ),
        _ => {
            let mut m = BTreeMap::new();
            for _ in 0..rng.below(5) {
                m.insert(gen_string(rng), gen_value(rng, depth - 1));
            }
            Value::Obj(m)
        }
    }
}

/// Small limits, so the depth and count refusals run often.
const SMALL: json::Limits = json::Limits {
    max_bytes: 4096,
    max_depth: 8,
    max_values: 200,
};

/// Returns whether the default limits accepted the input.
fn check_json_input(bytes: &[u8]) -> bool {
    let accepted = json::parse_bytes(bytes, json::LIMITS).is_ok();
    for lim in [json::LIMITS, SMALL] {
        let got = json::parse_bytes(bytes, lim);
        if let Ok(text) = std::str::from_utf8(bytes) {
            assert_eq!(
                got,
                json::parse(text, lim),
                "parse_bytes and parse disagree"
            );
        }
        if let Ok(v) = got {
            let out = json::to_string(&v);
            let back = json::parse(&out, json::LIMITS)
                .unwrap_or_else(|e| panic!("written value {out:?} is refused: {e}"));
            assert_eq!(back, v, "written value {out:?} reads back differently");
            assert_eq!(json::to_string(&back), out, "writing is not stable");
        }
    }
    accepted
}

fn check_json_value(v: &Value) {
    let out = json::to_string(v);
    assert!(
        !out.contains(['<', '>', '&', '\u{2028}', '\u{2029}']),
        "written value {out:?} holds a character that must be escaped"
    );
    let back = json::parse(&out, json::LIMITS)
        .unwrap_or_else(|e| panic!("written value {out:?} is refused: {e}"));
    assert_eq!(&back, v, "written value {out:?} reads back differently");
}

#[test]
fn json_reader_and_writer_survive_mutated_and_generated_input() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    let budget = Budget::from_env(30_000);
    let mut case = 0;
    let mut accepted = 0;
    while budget.more(case) {
        if rng.chance(4) {
            let v = gen_value(&mut rng, 5);
            guard("json value", seed, case, &v, || check_json_value(&v));
            let bytes = mutate(&mut rng, json::to_string(&v).as_bytes());
            guard(
                "json input",
                seed,
                case,
                &String::from_utf8_lossy(&bytes),
                || accepted += check_json_input(&bytes) as u64,
            );
        } else {
            let base = *rng.pick(JSON_SEEDS);
            let bytes = mutate(&mut rng, base.as_bytes());
            guard(
                "json input",
                seed,
                case,
                &String::from_utf8_lossy(&bytes),
                || accepted += check_json_input(&bytes) as u64,
            );
        }
        case += 1;
    }
    eprintln!("json: {case} cases from seed {seed}, {accepted} accepted");
}

// ------------------------------------------------------------- patterns

/// Characters a pattern may hold, weighted toward the ones with meaning.
const PATTERN_ATOMS: &[&str] = &[
    "a", "b", "z", "0", "9", "A", "-", ":", ",", " ", "\u{e9}", ".", "[a-z]", "[^a]", "[0-9]",
    "[a-]", "[]", "[^]", "[z-a]", "(", ")", "|", "?", "*", "+", "{", "}", "{2}", "{0,3}", "{1,}",
    "{3,1}", "{99999}", "\\", "\\.", "\\(", "\\d", "^", "$",
];

fn gen_pattern(rng: &mut Rng) -> String {
    (0..rng.below(10))
        .map(|_| *rng.pick(PATTERN_ATOMS))
        .collect()
}

fn gen_subject(rng: &mut Rng) -> String {
    let alphabet = [
        'a', 'b', 'z', '0', '9', 'A', '-', ':', ',', ' ', '\u{e9}', '.', '(',
    ];
    (0..rng.below(16)).map(|_| *rng.pick(&alphabet)).collect()
}

/// A literal the matcher must match exactly: punctuation escaped with `\`.
fn escape_literal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

const MATCH_TIME: Duration = Duration::from_secs(2);

fn timed_match(p: &Pattern, s: &str) -> bool {
    let t = Instant::now();
    let m = p.full_match(s);
    assert!(t.elapsed() < MATCH_TIME, "match took {:?}", t.elapsed());
    m
}

/// Returns whether the pattern was accepted.
fn check_pattern(src: &str, subjects: &[String]) -> bool {
    let Ok(p) = Pattern::parse(src) else {
        return false;
    };
    let results: Vec<bool> = subjects.iter().map(|s| timed_match(&p, s)).collect();
    for wrapped in [
        format!("({src})"),
        format!("({src}){{1}}"),
        format!("{src}|{src}"),
    ] {
        let Ok(q) = Pattern::parse(&wrapped) else {
            continue;
        };
        for (s, &want) in subjects.iter().zip(&results) {
            assert_eq!(
                timed_match(&q, s),
                want,
                "{wrapped:?} and {src:?} disagree on {s:?}"
            );
        }
    }
    true
}

fn check_literal(text: &str, subjects: &[String]) {
    let src = escape_literal(text);
    let p = Pattern::parse(&src).unwrap_or_else(|e| panic!("escaped literal refused: {e}"));
    assert!(timed_match(&p, text), "{src:?} does not match its own text");
    for s in subjects {
        assert_eq!(timed_match(&p, s), s == text, "{src:?} on {s:?}");
    }
}

#[test]
fn pattern_matcher_survives_generated_patterns() {
    let seed = seed();
    let mut rng = Rng::new(seed ^ 0xA5A5);
    let budget = Budget::from_env(5_000);
    let mut case = 0;
    let mut accepted = 0;
    while budget.more(case) {
        let subjects: Vec<String> = (0..4).map(|_| gen_subject(&mut rng)).collect();
        if rng.chance(5) {
            let text = gen_subject(&mut rng);
            guard("literal pattern", seed, case, &text, || {
                check_literal(&text, &subjects)
            });
        } else {
            let src = gen_pattern(&mut rng);
            guard("pattern", seed, case, &(&src, &subjects), || {
                accepted += check_pattern(&src, &subjects) as u64
            });
        }
        case += 1;
    }
    eprintln!("patterns: {case} cases from seed {seed}, {accepted} generated patterns accepted");
}
