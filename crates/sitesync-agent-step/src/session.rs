//! The agent rounds of one request.
//!
//! The adapter works out each round's calls from the results before it. A
//! request that arrives with rounds is walked again from the start: each
//! round's calls must be the calls the adapter would ask for at that point,
//! and the first round it has no results for becomes the answer's `needs`.

use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::{Call, obj};
use sitesync_sdk::text::printable;

/// The longest error text the protocol allows.
pub const MAX_ERROR: usize = sitesync_sdk::protocol::MAX_ERROR;

/// Why a request stops before its answer.
#[derive(Debug)]
pub enum Flow {
    /// The agent must make these calls.
    Need(Vec<Call>),
    /// The answer is `ok:false` with this text.
    Fail(String),
}

impl From<String> for Flow {
    fn from(e: String) -> Flow {
        Flow::Fail(e)
    }
}

/// One saved result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub ok: bool,
    pub output: String,
}

/// One round as the request carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub calls: Vec<Call>,
    pub results: Vec<Saved>,
}

/// Read the request's `rounds`.
pub fn rounds_of(v: Option<&Value>) -> Result<Vec<Round>, String> {
    let bad = || "the request's rounds are malformed".to_string();
    let list = match v {
        None => return Ok(Vec::new()),
        Some(Value::Arr(a)) => a,
        Some(_) => return Err(bad()),
    };
    let mut out = Vec::new();
    for r in list {
        let Value::Obj(o) = r else { return Err(bad()) };
        if o.len() != 2 {
            return Err(bad());
        }
        let (Some(Value::Arr(c)), Some(Value::Arr(res))) = (o.get("calls"), o.get("results"))
        else {
            return Err(bad());
        };
        let calls = c
            .iter()
            .map(Call::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let results = res
            .iter()
            .map(|x| match x {
                Value::Obj(x) if x.len() == 2 => match (x.get("ok"), x.get("output")) {
                    (Some(Value::Bool(ok)), Some(Value::Str(s))) => Ok(Saved {
                        ok: *ok,
                        output: s.clone(),
                    }),
                    _ => Err(bad()),
                },
                _ => Err(bad()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        if results.len() != calls.len() {
            return Err(bad());
        }
        out.push(Round { calls, results });
    }
    Ok(out)
}

/// A call to a tool with arguments.
pub fn call<const N: usize>(tool: &str, args: [(&str, Value); N]) -> Call {
    Call {
        tool: tool.to_string(),
        args: obj(args),
    }
}

/// Cut text to at most `max` bytes on a character boundary.
pub fn cut(s: &str, max: usize) -> String {
    let mut t = s.to_string();
    if t.len() > max {
        let mut n = max;
        while !t.is_char_boundary(n) {
            n -= 1;
        }
        t.truncate(n);
    }
    t
}

/// The rounds of one request, walked in order.
pub struct Session {
    rounds: Vec<Round>,
    next: usize,
    /// The largest saved result the adapter reads for a tool.
    limit: fn(&str) -> usize,
}

impl Session {
    /// A session over `rounds`, refusing a saved result longer than
    /// `limit(tool)` bytes.
    pub fn new(rounds: Vec<Round>, limit: fn(&str) -> usize) -> Session {
        Session {
            rounds,
            next: 0,
            limit,
        }
    }

    fn take(&mut self, calls: &[Call]) -> Result<&Round, Flow> {
        let Some(r) = self.rounds.get(self.next) else {
            if self.next >= sitesync_sdk::protocol::MAX_ROUNDS {
                return Err(Flow::Fail(format!(
                    "this request needs more than the {} agent rounds sitesync allows; run the command again",
                    sitesync_sdk::protocol::MAX_ROUNDS
                )));
            }
            return Err(Flow::Need(calls.to_vec()));
        };
        if r.calls != calls {
            return Err(Flow::Fail(format!(
                "round {} of the request holds other calls than this adapter asks for at that point; run the command again",
                self.next + 1
            )));
        }
        self.next += 1;
        Ok(r)
    }

    fn check_size(limit: fn(&str) -> usize, c: &Call, s: &Saved) -> Result<(), Flow> {
        let max = limit(&c.tool);
        if s.output.len() > max {
            return Err(Flow::Fail(format!(
                "the result of {} is {} bytes, over this adapter's limit of {max} for that tool",
                c.tool,
                s.output.len(),
            )));
        }
        Ok(())
    }

    /// The results of these calls, when the request carries them; otherwise
    /// stop and ask the agent for them. A failed or oversized result stops
    /// the request with `ok:false`.
    pub fn ask(&mut self, calls: Vec<Call>) -> Result<Vec<String>, Flow> {
        let limit = self.limit;
        let r = self.take(&calls)?.clone();
        let mut out = Vec::new();
        for (c, s) in calls.iter().zip(&r.results) {
            Session::check_size(limit, c, s)?;
            if !s.ok {
                return Err(Flow::Fail(cut(
                    &format!("{} failed: {}", c.tool, printable(s.output.trim())),
                    MAX_ERROR,
                )));
            }
            out.push(s.output.clone());
        }
        Ok(out)
    }

    /// Like [`Session::ask`] for one call, but a failed call is returned as
    /// its text instead of stopping the request.
    pub fn ask_one_lenient(&mut self, c: Call) -> Result<Result<String, String>, Flow> {
        let calls = vec![c];
        let r = self.take(&calls)?.clone();
        let s = &r.results[0];
        Session::check_size(self.limit, &calls[0], s)?;
        Ok(if s.ok {
            Ok(s.output.clone())
        } else {
            Err(cut(&printable(s.output.trim()), 1000))
        })
    }

    /// Like [`Session::ask`], but each failed call is returned as its text
    /// instead of stopping the request, so one bad call among several does
    /// not stop the others. An oversized result still stops the request.
    pub fn ask_lenient(&mut self, calls: Vec<Call>) -> Result<Vec<Result<String, String>>, Flow> {
        let limit = self.limit;
        let r = self.take(&calls)?.clone();
        let mut out = Vec::new();
        for (c, s) in calls.iter().zip(&r.results) {
            Session::check_size(limit, c, s)?;
            out.push(if s.ok {
                Ok(s.output.clone())
            } else {
                Err(cut(&printable(s.output.trim()), 1000))
            });
        }
        Ok(out)
    }

    /// How many rounds the adapter has walked so far in this request.
    pub fn used(&self) -> usize {
        self.next
    }

    /// Fail when the request carries rounds the adapter never asked for.
    pub fn done(&self) -> Result<(), String> {
        if self.next < self.rounds.len() {
            return Err("the request holds more rounds than this adapter asked for".into());
        }
        Ok(())
    }
}

/// The `needs` answer.
pub fn needs(calls: &[Call]) -> String {
    json::to_string(&obj([
        ("ok", Value::Bool(true)),
        (
            "needs",
            Value::Arr(calls.iter().map(Call::to_value).collect()),
        ),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(_: &str) -> usize {
        1 << 20
    }

    fn round(tool: &str, ok: bool, out: &str) -> Round {
        Round {
            calls: vec![call(tool, [("slug", Value::Str("s".into()))])],
            results: vec![Saved {
                ok,
                output: out.into(),
            }],
        }
    }

    #[test]
    fn a_round_with_other_calls_is_refused() {
        let mut s = Session::new(vec![round("list_files", true, "{}")], limit);
        let r = s.ask(vec![call(
            "get_artifact",
            [("slug", Value::Str("s".into()))],
        )]);
        assert!(matches!(r, Err(Flow::Fail(e)) if e.contains("other calls")));
    }

    #[test]
    fn a_failed_call_is_reported_without_escape_sequences() {
        let mut s = Session::new(
            vec![round("list_files", false, "not found\u{1b}[2J")],
            limit,
        );
        let r = s.ask(vec![call("list_files", [("slug", Value::Str("s".into()))])]);
        let Err(Flow::Fail(e)) = r else { panic!() };
        assert!(
            e.contains("list_files failed: not found") && !e.contains('\u{1b}'),
            "{e}"
        );
    }

    #[test]
    fn an_oversized_result_is_refused() {
        let big = "x".repeat((1 << 20) + 1);
        let mut s = Session::new(vec![round("list_files", true, &big)], limit);
        let r = s.ask(vec![call("list_files", [("slug", Value::Str("s".into()))])]);
        assert!(matches!(r, Err(Flow::Fail(e)) if e.contains("over this adapter's limit")));
        let mut s = Session::new(vec![round("list_files", true, &big)], limit);
        let r = s.ask_one_lenient(call("list_files", [("slug", Value::Str("s".into()))]));
        assert!(matches!(r, Err(Flow::Fail(e)) if e.contains("over this adapter's limit")));
    }

    #[test]
    fn a_lenient_round_returns_each_failure_and_keeps_the_others() {
        let c = |n: &str| call("read", [("id", Value::Str(n.into()))]);
        let r = Round {
            calls: vec![c("a"), c("b")],
            results: vec![
                Saved {
                    ok: false,
                    output: "gone".into(),
                },
                Saved {
                    ok: true,
                    output: "{}".into(),
                },
            ],
        };
        let mut s = Session::new(vec![r], limit);
        let out = s.ask_lenient(vec![c("a"), c("b")]).unwrap();
        assert_eq!(out, vec![Err("gone".to_string()), Ok("{}".to_string())]);
    }

    #[test]
    fn a_missing_round_asks_for_the_calls() {
        let mut s = Session::new(Vec::new(), limit);
        let c = call("get_site", [("project_id", Value::Str("p".into()))]);
        let r = s.ask(vec![c.clone()]);
        assert!(matches!(r, Err(Flow::Need(v)) if v == vec![c]));
    }

    #[test]
    fn a_request_past_the_round_limit_asks_for_nothing() {
        let rounds = (0..sitesync_sdk::protocol::MAX_ROUNDS)
            .map(|_| round("list_files", true, "{}"))
            .collect();
        let mut s = Session::new(rounds, limit);
        let c = || vec![call("list_files", [("slug", Value::Str("s".into()))])];
        for _ in 0..sitesync_sdk::protocol::MAX_ROUNDS {
            s.ask(c()).unwrap();
        }
        assert!(matches!(s.ask(c()), Err(Flow::Fail(e)) if e.contains("agent rounds")));
    }

    #[test]
    fn extra_rounds_are_refused() {
        let s = Session::new(vec![round("list_files", true, "{}")], limit);
        assert!(s.done().is_err());
    }

    #[test]
    fn cut_keeps_a_character_whole() {
        assert_eq!(cut("aé", 2), "a");
    }
}
