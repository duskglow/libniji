//! The line a test prints when it skipped part of its checks, `SKIPPED <test set>: <reason>` (the tests'
//! `skip_note`, `cargo xtask transcript`), with the fold count ` (xN)` that `cargo xtask nextest`'s report adds to a
//! repeated line. The one parser of it: `cargo xtask affected` counts these lines and `cargo xtask plants` judges a
//! plant by them.

/// One skip line: its test set, its reason (without the fold count) and how many lines it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkipLine<'a> {
    pub set: &'a str,
    pub reason: &'a str,
    pub n: u64,
}

/// Whether `s` can be a test set: one word, no white space (a test binary, a products module, a transcript path).
pub fn is_set(s: &str) -> bool {
    !s.is_empty() && !s.contains(char::is_whitespace)
}

/// The skip `line` reports, if it is a skip line. A line whose `set` is not one word (`SKIPPED (as wanted): ...`)
/// is not one, and neither is `cargo xtask affected`'s summary, `SKIPPED lines: ...`.
pub fn parse(line: &str) -> Option<SkipLine<'_>> {
    let rest = line.trim_start().strip_prefix("SKIPPED ")?;
    let (set, reason) = rest.split_once(": ")?;
    if !is_set(set) || set == "lines" {
        return None;
    }
    let reason = reason.trim_end();
    let folded = reason.strip_suffix(')').and_then(|r| r.rsplit_once(" (x")).and_then(|(r, n)| Some((r, n.parse::<u64>().ok()?)));
    let (reason, n) = folded.unwrap_or((reason, 1));
    Some(SkipLine { set, reason, n })
}

/// The skip line of test set `set` (one word, [`is_set`]) for `reason`, in the form [`parse`] reads. A check that
/// passes without checking prints it.
pub fn line(set: &str, reason: &str) -> String {
    format!("SKIPPED {set}: {reason}")
}
