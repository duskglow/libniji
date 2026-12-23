//! A skip is not a catch. A test that cannot run its checks (a tool or a capability absent) returns early, passes
//! and prints a skip line ([`crate::skip_line`]); under a mutant it did not test the mutant. So a plant whose log
//! holds skip lines is CAUGHT only by a failure of something that ran (a failing test, a panic, a failing binary or
//! the build, as [`super::exec::catcher`] names it; a `msg:` match on a line that is not a skip line) or by its
//! limit. Otherwise it is SURVIVED with the skipped test sets named, or `Verdict::WarnSkip` when the plants file
//! declares every one of them expected (`skips:<set>[,<set>...]`, a field after the expectation). D-X.250.

use super::Verdict;
use crate::skip_line;

/// One distinct skip line of a log, without its fold count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub set: String,
    pub reason: String,
}

/// The distinct skip lines of `log`, in their order.
pub fn skips(log: &str) -> Vec<Skip> {
    let mut out: Vec<Skip> = Vec::new();
    for s in log.lines().filter_map(skip_line::parse) {
        let s = Skip { set: s.set.to_string(), reason: s.reason.to_string() };
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// `log` without its skip lines: where a `msg:` expectation must match for the failure it names to come from
/// something that ran, not from a skip's reason.
pub fn without_skips(log: &str) -> String {
    log.lines().filter(|l| skip_line::parse(l).is_none()).collect::<Vec<_>>().join("\n")
}

/// The text [`super::exec::catcher`] gives when the log names nothing that failed.
pub const NOTHING_NAMED: &str = "no test the log names";

/// `skips` as one list: `set (reason); ...`.
pub fn named(skips: &[Skip]) -> String {
    skips.iter().map(|s| format!("{} ({})", s.set, s.reason)).collect::<Vec<_>>().join("; ")
}

/// The verdict on a plant whose log holds `skips`, from the one judged without them (`verdict`, `detail`).
/// `by`: what ended the command, `None` for a pass or a build timeout, `timeout: ...` for its limit, else the
/// catcher's text. `msg_ran`: the plant's `msg:` matched a line that is not a skip line, so the failure it expects
/// came from something that ran (a transcript's `MISMATCH`) even where the catcher names nothing. `expected`: the
/// test sets the plants file declares may skip. A catch by something that ran, a timeout, an equivalent or a build
/// timeout stands; a pass, or a failure the log attributes to nothing, is not a catch.
pub fn judge(verdict: Verdict, detail: String, by: Option<&str>, msg_ran: bool, skips: &[Skip], expected: &[String]) -> (Verdict, String) {
    if skips.is_empty() {
        return (verdict, detail);
    }
    let caught = matches!(verdict, Verdict::Caught | Verdict::WarnNoMsg | Verdict::WarnRcOnly);
    let stands = match verdict {
        Verdict::Survived => false,
        Verdict::Caught if msg_ran => true,
        _ if caught => by.is_some_and(|b| b != NOTHING_NAMED),
        _ => true,
    };
    if stands {
        return (verdict, detail);
    }
    let unexpected: Vec<Skip> = skips.iter().filter(|s| !expected.contains(&s.set)).cloned().collect();
    if unexpected.is_empty() {
        (Verdict::WarnSkip, format!("{detail}; not caught: skipped under the mutant, as the plants file expects (a skip is not a catch): {}", named(skips)))
    } else {
        (Verdict::Survived, format!("{detail}; not caught: skipped under the mutant (a skip is not a catch): {}", named(&unexpected)))
    }
}
