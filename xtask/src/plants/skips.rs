//! PLANTS-SKIP-NOT-CAUGHT: a skip is not a catch. A test that cannot run its checks (a tool or a capability absent)
//! returns early, passes and prints `SKIPPED <test set>: <reason>` (TEST-SILENT-SKIPS, the tests' `skip_note`). Under a
//! mutant such a test did not test the mutant, so a plant whose command printed skip lines is CAUGHT only by a failure
//! of something that ran: a failing test, a panic, a failing binary or the build ([`super::exec::catcher`] names one),
//! a `msg:` match on a line that is not a skip line, or its limit. Otherwise it is not caught: SURVIVED, the skipped test sets named, or WARN-SKIP when the plants file
//! declares every one of those skips expected (`skips:<set>[,<set>...]`, a field after the expectation).

use super::Verdict;

/// One distinct `SKIPPED <test set>: <reason>` line of a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub set: String,
    pub reason: String,
}

/// The distinct skip lines of `log`, in their order. The line's shape is the one `cargo xtask affected` counts: a word
/// (the test set), `: `, the reason; the fold count nextest's report adds (` (xN)`) is dropped, and the summary lines
/// `SKIPPED lines: ...` are not skips.
pub fn skips(log: &str) -> Vec<Skip> {
    let mut out: Vec<Skip> = Vec::new();
    for s in log.lines().filter_map(skip_line) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// The skip one line of a log reports, if it is a skip line.
fn skip_line(l: &str) -> Option<Skip> {
    let rest = l.trim_start().strip_prefix("SKIPPED ")?;
    let (set, reason) = rest.split_once(": ")?;
    if set.is_empty() || set == "lines" || set.contains(char::is_whitespace) {
        return None;
    }
    let reason = reason.trim_end();
    let reason = reason.strip_suffix(')').and_then(|r| r.rsplit_once(" (x")).filter(|(_, n)| n.parse::<u64>().is_ok()).map_or(reason, |(r, _)| r);
    Some(Skip { set: set.to_string(), reason: reason.to_string() })
}

/// `log` without its skip lines: where a `msg:` expectation must match for the failure it names to come from
/// something that ran, not from a skip's reason.
pub fn without_skips(log: &str) -> String {
    log.lines().filter(|l| skip_line(l).is_none()).collect::<Vec<_>>().join("\n")
}

/// The text [`super::exec::catcher`] gives when the log names nothing that failed.
pub const NOTHING_NAMED: &str = "no test the log names";

/// `skips` as one list: `set (reason); ...`.
pub fn named(skips: &[Skip]) -> String {
    skips.iter().map(|s| format!("{} ({})", s.set, s.reason)).collect::<Vec<_>>().join("; ")
}

/// The verdict on a plant whose log holds `skips`, from the one judged without them (`verdict`, `detail`) and what
/// caught it (`by`: the catcher's text for a command that failed, `None` for one that passed or ran into a limit).
/// `msg_ran`: the plant's `msg:` matched a line of the log that is not a skip line, so the failure it expects came
/// from something that ran (a transcript's `MISMATCH`, a script's message) even where the catcher names nothing.
/// `expected` are the test sets the plants file declares may skip. A catch by something that ran, a timeout, an
/// equivalent or a build timeout stands; a pass, or a failure the log attributes to nothing, is not a catch.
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
