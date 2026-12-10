//! Run-time skips and measured counts that show (MSGFMT-SILENT-PASS, COST-TEST-COUNTS: [`measured`]). A test whose tool is missing (`cc`, `msgfmt`,
//! `gencat`, ...) returns early and passes; libtest hides an `eprintln!` of a passing test, so
//! that pass said nothing. [`skipped`] writes the line straight to the process's stderr, which
//! libtest does not capture (`cargo test` shows it in the log), and appends it to the file named
//! by `NIJI_SKIP_LOG` when that is set (`cargo xtask nextest` sets it, because nextest hides the
//! output of a passing test, and prints the collected lines after its report).
//!
//! The line is `SKIPPED <test binary>: <what is missing>` (TEST-SILENT-SKIPS; `cargo xtask affected` counts them): the convention of the namespace tests.
//! [`missing`] answers "is this tool absent", and `NIJI_FORCE_NO_TOOLS=msgfmt,gencat` makes it
//! answer yes for the named tools (no root, no uninstalling), to see the skip path on any host.
//! A tool that exists is never reported missing unless it is named there.
#![allow(dead_code)]

use std::io::Write;
use std::process::{Command, Stdio};

/// Whether `tool` cannot be run: named in `NIJI_FORCE_NO_TOOLS` (a comma list), or `tool --version`
/// does not start.
pub(crate) fn missing(tool: &str) -> bool {
    forced(tool, std::env::var("NIJI_FORCE_NO_TOOLS").ok().as_deref())
        || Command::new(tool).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_err()
}

/// Whether `list` (the value of `NIJI_FORCE_NO_TOOLS`) names `tool`.
fn forced(tool: &str, list: Option<&str>) -> bool {
    list.is_some_and(|l| l.split(',').any(|t| t.trim() == tool))
}

/// Report a run-time skip: `msg` is what was missing, with or without a leading `skipped: `.
pub(crate) fn skipped(msg: &str) {
    note("SKIPPED", msg.strip_prefix("skipped: ").unwrap_or(msg));
}

/// Record a measured number a cost or count test checks against its bound (COST-TEST-COUNTS): the
/// line `COUNT <test binary>: <msg>` goes where [`skipped`]'s does, so a passing run records the
/// number (`cargo xtask nextest` prints the collected lines after its report) and a green run
/// compares with a red one. `msg` names the quantity, the measured value and the bound.
pub(crate) fn measured(msg: &str) {
    note("COUNT", msg);
}

/// HOT-TEXT-COUNTS-ON-PASS: a measured value against its upper bound, on a pass as on a failure, in the one
/// line format the gate summary reads (`cargo xtask nextest` lists a line under 1% headroom as a WARN):
/// `COUNT <test binary>: <test> [<what>]: <value> of <bound> (headroom <n>, <p>%)`, then `; <detail>` when
/// `detail` is not empty. `<test>` is the running test (libtest names its thread after it), the headroom is
/// `bound - value` (negative when over) and `<p>` its percent of `bound`, truncated toward zero to two places
/// so it never shows more room than there is.
pub(crate) fn bounded(what: &str, value: u64, bound: u64, detail: &str) {
    let name = std::thread::current().name().map(str::to_owned).unwrap_or_default();
    let test = name.rsplit("::").next().unwrap_or_default();
    note("COUNT", &bounded_line(test, what, value, bound, detail));
}

/// The body of [`bounded`]'s line.
pub(crate) fn bounded_line(test: &str, what: &str, value: u64, bound: u64, detail: &str) -> String {
    let room = i128::from(bound).saturating_sub(i128::from(value));
    let hundredths = room.saturating_mul(10_000).checked_div(i128::from(bound)).unwrap_or(0);
    let sign = if hundredths < 0 { "-" } else { "" };
    let (whole, frac) = (hundredths.abs() / 100, hundredths.abs() % 100);
    let tail = if detail.is_empty() { String::new() } else { format!("; {detail}") };
    format!("{test} [{what}]: {value} of {bound} (headroom {room}, {sign}{whole}.{frac:02}%){tail}")
}

/// [`bounded`] for an exact ratchet: a bound set to the measured count that may only go down (ruling #9998), so a
/// value at it is its normal state, not a near edge. At the bound the line ends `(at its ratchet)`, under it
/// `(<n> under its ratchet: lower the bound to <value>)`; neither carries `(headroom `, so the gate summary does not
/// WARN them. Over the bound it is [`bounded`]'s line (negative headroom, warned), as the test fails.
pub(crate) fn ratchet(what: &str, value: u64, bound: u64, detail: &str) {
    let name = std::thread::current().name().map(str::to_owned).unwrap_or_default();
    let test = name.rsplit("::").next().unwrap_or_default();
    note("COUNT", &ratchet_line(test, what, value, bound, detail));
}

/// The body of [`ratchet`]'s line.
pub(crate) fn ratchet_line(test: &str, what: &str, value: u64, bound: u64, detail: &str) -> String {
    let Some(under) = bound.checked_sub(value) else { return bounded_line(test, what, value, bound, detail) };
    let state = if under == 0 { "at its ratchet".to_string() } else { format!("{under} under its ratchet: lower the bound to {value}") };
    let tail = if detail.is_empty() { String::new() } else { format!("; {detail}") };
    format!("{test} [{what}]: {value} of {bound} ({state}){tail}")
}

/// `<kind> <test binary>: <body>` to stderr and appended to `NIJI_SKIP_LOG` when that is set.
fn note(kind: &str, body: &str) {
    let exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let exe = exe.rsplit_once('-').map_or(exe.as_str(), |(stem, hash)| if hash.len() == 16 { stem } else { exe.as_str() });
    let line = format!("{kind} {exe}: {body}\n");
    let _ = std::io::stderr().write_all(line.as_bytes());
    if let Some(path) = std::env::var_os("NIJI_SKIP_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}
