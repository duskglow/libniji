//! `time-bounds` (D-X.236): no test asserts on a raw elapsed time; each goes through `spectest::elapsed`.
//!
//! A bound on elapsed time is either "not too early" (wall clock: `assert_not_before`) or "not too late" (the time
//! the operation could run, its waits for a CPU counted out: `Took::assert_within`). A raw `Instant` difference in
//! an assertion is the second kind measured on the wall clock, which a busy host fails. The check scans the test
//! sources (`tests/` of every crate and of xtask) and fails on an assertion (`assert!`, `assert_eq!`,
//! `assert_ne!`, `debug_assert!`) whose compared arguments read a raw elapsed time: `.elapsed()`,
//! `duration_since(`, `Instant::now() -`, a `Took`'s `.wall`, or a name a `let` bound to one of those in the same file. An elapsed time
//! in the message arguments only is fine. A site that must bound raw wall time is a row of [`ALLOW`], with its reason.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Sites that bound raw wall time on purpose: (file, a text of the assertion, the reason).
pub const ALLOW: &[(&str, &str, &str)] = &[];

const MARKERS: [&str; 3] = [".elapsed()", "duration_since(", "Instant::now() -"];
const MACROS: [&str; 5] = ["debug_assert!(", "assert!(", "assert_eq!(", "assert_ne!(", "debug_assert_eq!("];

pub fn check(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    for base in ["crates", "xtask"] {
        let Ok(dirs) = fs::read_dir(root.join(base)) else { continue };
        for d in dirs.flatten() {
            collect(&d.path().join("tests"), &mut files);
        }
        collect(&root.join(base).join("tests"), &mut files);
    }
    files.sort();
    files.dedup();
    let (mut bad, mut used) = (Vec::new(), BTreeSet::new());
    for f in &files {
        let Ok(text) = fs::read_to_string(f) else { continue };
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().into_owned();
        for (line, site) in raw_bounds(&text) {
            match ALLOW.iter().position(|(file, needle, _)| *file == rel && site.contains(needle)) {
                Some(i) => {
                    used.insert(i);
                }
                None => bad.push(format!("{rel}:{line}: raw elapsed-time bound: {}", site.trim())),
            }
        }
    }
    for (i, (file, needle, _)) in ALLOW.iter().enumerate() {
        if !used.contains(&i) {
            bad.push(format!("time-bounds: allow-list row ({file}, {needle:?}) matches no raw bound: remove it"));
        }
    }
    if bad.is_empty() {
        println!("time-bounds: {} test files, no raw elapsed-time bound", files.len());
        return Ok(());
    }
    Err(format!(
        "{}\ntime-bounds: bound elapsed time with spectest::elapsed (assert_not_before: not too early, wall clock; \
         Span/Took::assert_within: not too late, CPU waits counted out), or add an ALLOW row with its reason",
        bad.join("\n")
    ))
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `text` with every string and char literal emptied, so that an operator or marker inside one is not seen.
fn code_only(text: &str) -> String {
    let b = text.as_bytes();
    let (mut out, mut i) = (String::new(), 0);
    while let Some(&c) = b.get(i) {
        if c == b'r' && matches!(b.get(i + 1), Some(b'"' | b'#')) && !b.get(i.wrapping_sub(1)).is_some_and(|p| p.is_ascii_alphanumeric() || *p == b'_') {
            let hashes = b[i + 1..].iter().take_while(|x| **x == b'#').count();
            if b.get(i + 1 + hashes) == Some(&b'"') {
                let close = format!("\"{}", "#".repeat(hashes));
                let from = i + 2 + hashes;
                let end = text[from..].find(&close).map_or(b.len(), |k| from + k + close.len());
                out.push_str("\"\"");
                i = end;
                continue;
            }
        }
        if c == b'"' {
            let mut j = i + 1;
            while let Some(&d) = b.get(j) {
                if d == b'\\' {
                    j += 2;
                    continue;
                }
                if d == b'"' {
                    break;
                }
                j += 1;
            }
            out.push_str("\"\"");
            i = j + 1;
            continue;
        }
        if c == b'\'' && b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'') {
            out.push_str("' '");
            i += 4;
            continue;
        }
        if c == b'\'' && b.get(i + 2) == Some(&b'\'') {
            out.push_str("' '");
            i += 3;
            continue;
        }
        out.push(char::from(c));
        i += 1;
    }
    out
}

/// The arguments of the macro call whose `(` is at `open` in `code`, split at top-level commas, and where the call
/// ends.
fn args(code: &str, open: usize) -> (Vec<&str>, usize) {
    let (mut depth, mut start, mut out) = (0i32, open + 1, Vec::new());
    for (k, c) in code[open..].char_indices() {
        let at = open + k;
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    out.push(&code[start..at]);
                    return (out, at);
                }
            }
            ',' if depth == 1 => {
                out.push(&code[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    out.push(&code[start..]);
    (out, code.len())
}

/// Whether `s` reads a raw elapsed time: a marker, or the wall time of a `spectest::elapsed::Took` (`.wall`).
fn raw_read(s: &str) -> bool {
    MARKERS.iter().any(|m| s.contains(m)) || (s.contains(".wall") && has_word(s, "wall"))
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn has_word(s: &str, w: &str) -> bool {
    s.match_indices(w).any(|(k, _)| !s[..k].chars().next_back().is_some_and(is_word) && !s[k + w.len()..].chars().next().is_some_and(is_word))
}

/// `code` without its wall-clock readings (`duration_since(UNIX_EPOCH)` is a time of day, not an elapsed time).
fn without_clock_readings(code: &str) -> String {
    code.replace("duration_since(std::time::UNIX_EPOCH", "since_epoch(").replace("duration_since(UNIX_EPOCH", "since_epoch(")
}

/// Names a `let` binds to a raw elapsed time (`let dt = t0.elapsed().as_secs_f64();`).
fn elapsed_names(code: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for stmt in code.split(';') {
        let Some(k) = stmt.find("let ") else { continue };
        let rest = stmt[k + 4..].trim_start().trim_start_matches("mut ");
        let name: String = rest.chars().take_while(|c| is_word(*c)).collect();
        let Some(eq) = rest.find('=') else { continue };
        let value = &rest[eq + 1..];
        if !name.is_empty() && raw_read(value) && !value.contains("==") && ![" < ", " > ", " <= ", " >= "].iter().any(|o| value.contains(o)) {
            names.insert(name);
        }
    }
    names
}

/// The raw elapsed-time bounds of one source text: (line number, the assertion's code).
fn raw_bounds(text: &str) -> Vec<(usize, String)> {
    let code = without_clock_readings(&code_only(text));
    let names = elapsed_names(&code);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some((at, mac)) = MACROS.iter().filter_map(|m| code[from..].find(m).map(|k| (from + k, *m))).min_by_key(|x| x.0) {
        let open = at + mac.len() - 1;
        let (a, end) = args(&code, open);
        let compared: &[&str] = if mac.contains("_eq") || mac.contains("_ne") { a.get(..2).unwrap_or(&a) } else { a.get(..1).unwrap_or(&a) };
        let raw = compared.iter().any(|arg| raw_read(arg) || names.iter().any(|n| has_word(arg, n)));
        let cmp = mac.contains("_eq") || mac.contains("_ne") || compared.iter().any(|arg| [" < ", " > ", " <= ", " >= ", ".contains("].iter().any(|o| arg.contains(o)));
        if raw && cmp {
            out.push((code[..at].matches('\n').count() + 1, code[at..=end.min(code.len() - 1)].to_string()));
        }
        from = end.max(at + 1);
    }
    out
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("time-bounds", check),
];

#[cfg(test)]
mod tests {
    // no spec clause (developer tooling): the raw elapsed-time bound check.
    use super::*;

    fn lines(text: &str) -> Vec<usize> {
        raw_bounds(text).into_iter().map(|(l, _)| l).collect()
    }

    #[test]
    fn a_raw_bound_is_found() {
        assert_eq!(lines("let t = Instant::now();\nwork();\nassert!(t.elapsed() < Duration::from_secs(5), \"took {:?}\", t.elapsed());\n"), [3]);
        assert_eq!(lines("assert!(\n    t0.elapsed()\n        >= Duration::from_millis(45)\n);\n"), [1], "over lines");
        assert_eq!(lines("let dt = t0.elapsed().as_secs_f64();\nassert!((0.9..2.5).contains(&dt), \"one timeout: {dt}\");\n"), [2], "through a name");
        assert_eq!(lines("let e = t.elapsed();\nassert!(e >= MIN && e < MAX);\n"), [2]);
        assert_eq!(lines("assert_eq!(t.elapsed().as_secs(), 1);\n"), [1]);
        assert_eq!(lines("let w = span.end().wall;\nassert!(w < D);\nassert!(t.took().wall <= D);\n"), [2, 3], "a Took's wall time");
        assert_eq!(lines("assert!(Instant::now() - t0 < LIMIT);\n"), [1]);
        assert_eq!(lines("let d = b.duration_since(a);\nassert!(d < LIMIT);\n"), [2]);
    }

    #[test]
    fn the_helper_and_messages_are_not_raw_bounds() {
        let ok = "let t = spectest::elapsed::Span::start();\nwork();\nt.end().assert_within(\"work\", D);\n\
                  spectest::elapsed::assert_not_before(\"sleep\", t0, D);\n\
                  assert!(r == -1, \"after {:?}\", t0.elapsed());\n\
                  assert!(b >= a + 3, \"ticks; {}\", expired(\"x\", 20, began.elapsed()));\n\
                  assert!(x < 3, \"a .elapsed() < 5 in a message\");\n\
                  let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();\nassert!(now - libc_now < 2);\n\
                  let quick = start.elapsed() < LIMIT;\nassert!(quick || other < 2);\n";
        assert_eq!(lines(ok), Vec::<usize>::new());
    }

    #[test]
    fn literals_are_emptied() {
        assert_eq!(code_only(r#"a("x < y", '"', r"t.elapsed()", b'\'')"#), r#"a("", ' ', "", b' ')"#);
    }
}
