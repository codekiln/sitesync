//! The live run's report: each tested host's steps with `pass`, `fail`,
//! `skipped` or `not applicable`, a fixed reason code for each failure and
//! skip, and the number of agent rounds and host writes. It holds no id
//! and no text a host returned; that text goes only to the run's log.

/// The reason codes a report may show. A code not in this list is shown as
/// `host-error`, so no host text can reach the report.
pub const REASONS: &[&str] = &[
    "branch-changed",
    "delete-declined",
    "earlier-step-failed",
    "form-only",
    "host-error",
    "issues-off",
    "no-adapter-entry",
    "not-owner",
    "not-private",
    "nothing-to-remove",
    "plan-not-empty",
    "publish-count",
    "pull-incomplete",
    "row-duplicate",
    "row-missing",
    "second-pull-changed",
    "seeded-by-migration",
    "site-missing",
    "stopped",
    "template-missing",
    "wrong-fields",
    "wrong-origin",
    "wrong-title",
];

/// A step's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Passed; the code, if any, names how (such as `seeded-by-migration`).
    Pass(Option<&'static str>),
    Fail(&'static str),
    Skipped(&'static str),
    NotApplicable(Option<&'static str>),
}

/// The fixed code for `code`, or `host-error`.
pub fn reason(code: &str) -> &'static str {
    REASONS
        .iter()
        .find(|r| **r == code)
        .copied()
        .unwrap_or("host-error")
}

impl Outcome {
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Pass(_) => "pass",
            Outcome::Fail(_) => "fail",
            Outcome::Skipped(_) => "skipped",
            Outcome::NotApplicable(_) => "not applicable",
        }
    }
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Outcome::Pass(c) | Outcome::NotApplicable(c) => *c,
            Outcome::Fail(c) | Outcome::Skipped(c) => Some(c),
        }
    }
    /// Read an outcome back from its word and code.
    pub fn parse(word: &str, code: &str) -> Option<Outcome> {
        let c = (!code.is_empty()).then(|| reason(code));
        match word {
            "pass" => Some(Outcome::Pass(c)),
            "fail" => Some(Outcome::Fail(c.unwrap_or("host-error"))),
            "skipped" => Some(Outcome::Skipped(c.unwrap_or("stopped"))),
            "not applicable" => Some(Outcome::NotApplicable(c)),
            _ => None,
        }
    }
    pub fn ok(&self) -> bool {
        matches!(self, Outcome::Pass(_) | Outcome::NotApplicable(_))
    }
}

/// One line of the report.
#[derive(Debug, Clone)]
pub struct Line {
    pub host: String,
    pub step: String,
    pub outcome: Outcome,
}

/// The report's text, and whether the run passed.
pub fn render(
    run: &str,
    hosts: &[String],
    lines: &[Line],
    rounds: u64,
    writes: u64,
) -> (String, bool) {
    let passed = !lines.is_empty() && lines.iter().all(|l| l.outcome.ok());
    let mut s = String::new();
    s.push_str(&format!("sitesync live test, run {run}\n"));
    s.push_str(&format!("hosts tested: {}\n\n", hosts.join(", ")));
    s.push_str(&format!(
        "{:<8} {:<15} {:<15} {}\n",
        "host", "step", "outcome", "reason"
    ));
    for l in lines {
        s.push_str(&format!(
            "{:<8} {:<15} {:<15} {}\n",
            l.host,
            l.step,
            l.outcome.word(),
            l.outcome.code().unwrap_or("")
        ));
    }
    s.push_str(&format!(
        "\nagent rounds: {rounds}\nhost writes: {writes}\n"
    ));
    s.push_str(if passed {
        "result: pass\n"
    } else {
        "result: fail\n"
    });
    (s, passed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_error_that_quotes_a_slug_shows_only_its_reason_code() {
        let slug = "00000000-0000-4000-8000-0000000000aa";
        let text = format!("artifact {slug} is titled \"x\"");
        let o = Outcome::parse("fail", &text).unwrap();
        let (r, passed) = render(
            "0a1b2c3d",
            &["claude".into()],
            &[Line {
                host: "claude".into(),
                step: "rows".into(),
                outcome: o,
            }],
            2,
            1,
        );
        assert!(!passed);
        assert!(!r.contains(slug), "{r}");
        assert!(r.contains("host-error"), "{r}");
    }

    #[test]
    fn a_skipped_step_fails_the_run_and_not_applicable_does_not() {
        let line = |o| Line {
            host: "pages".into(),
            step: "rows".into(),
            outcome: o,
        };
        assert!(!render("0a1b2c3d", &[], &[line(Outcome::Skipped("stopped"))], 0, 0).1);
        assert!(
            render(
                "0a1b2c3d",
                &[],
                &[line(Outcome::NotApplicable(Some("form-only")))],
                0,
                0
            )
            .1
        );
    }
}
