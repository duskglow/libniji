//! `trust-open` (static): a system file libniji acts on unasked is mapped only through
//! `open_judged`/`open_trusted` (D-X.254).
//!
//! In every `crates/*/src` source (comments and string literals stripped) the whole-file openers are
//! [`TOKENS`]: `open_whole` (the loader's open-and-map of a path) and `impl Mapper for` (the locale
//! loader's file mapper). The helper's own files ([`HELPERS`]) may use them. Any
//! other use must have a row in `trust_open.tsv` (`path`, `token`, `count`, `why`): a reader that has
//! not moved yet (the row names the story that moves it), or a file the caller named itself rather than
//! a constant system path. A use beyond its row's count fails; a row that matches fewer uses than its
//! count fails too, so the list shrinks as the readers move.

use crate::policy::{report, rust_files, strip, strip_marked_cached};
use std::collections::BTreeMap;
use std::path::Path;

/// The allow-list rows.
const ROWS: &str = include_str!("trust_open.tsv");

/// The whole-file openers.
const TOKENS: &[&str] = &["open_whole", "impl Mapper for"];

/// The helper's own file.
const HELPERS: &[&str] = &["crates/boundary/src/trusted.rs", "crates/boundary/src/ld/trusted.rs"];

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The uses of each token in the stripped source `code`: whole-word matches that are not the
/// definition (`fn open_whole`) nor an import (a line starting `use `).
fn uses(code: &str) -> BTreeMap<&'static str, usize> {
    let mut found = BTreeMap::new();
    for line in code.lines() {
        let t = line.trim_start();
        if t.starts_with("use ") || t.starts_with("pub use ") {
            continue;
        }
        for &tok in TOKENS {
            for (at, _) in line.match_indices(tok) {
                let b = line.as_bytes();
                let before = at.checked_sub(1).and_then(|i| b.get(i)).copied();
                let after = b.get(at + tok.len()).copied();
                if before.is_some_and(ident) || after.is_some_and(ident) {
                    continue;
                }
                if line[..at].trim_end().ends_with("fn") {
                    continue;
                }
                *found.entry(tok).or_insert(0) += 1;
            }
        }
    }
    found
}

/// The rows: (path, token) -> allowed count.
fn rows(text: &str) -> Result<BTreeMap<(String, String), usize>, String> {
    let mut m = BTreeMap::new();
    for (i, l) in text.lines().enumerate().filter(|(_, l)| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        let [path, token, count, why] = f[..] else { return Err(format!("trust_open.tsv:{}: want path, token, count, why", i + 1)) };
        let n: usize = count.parse().map_err(|_| format!("trust_open.tsv:{}: count `{count}`", i + 1))?;
        if why.trim().is_empty() || !TOKENS.contains(&token) {
            return Err(format!("trust_open.tsv:{}: token `{token}` or empty reason", i + 1));
        }
        if m.insert((path.to_string(), token.to_string()), n).is_some() {
            return Err(format!("trust_open.tsv:{}: duplicate row", i + 1));
        }
    }
    Ok(m)
}

/// The errors for `sources` (path, text) against the rows `text`.
fn check_with<S: AsRef<str>>(root: Option<&Path>, sources: &[(String, S)], text: &str) -> Vec<String> {
    let allowed = match rows(text) {
        Ok(a) => a,
        Err(e) => return vec![e],
    };
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut errors = Vec::new();
    for (path, src) in sources.iter().filter(|(p, _)| !HELPERS.contains(&p.as_str())) {
        let src = src.as_ref();
        if !src.contains("open_whole") && !src.contains("Mapper") {
            continue;
        }
        let stripped = match root {
            Some(r) => strip_marked_cached(&r.join(path), src).0.clone(),
            None => strip(src),
        };
        for (tok, n) in uses(&stripped) {
            let key = (path.clone(), tok.to_string());
            match allowed.get(&key) {
                None => errors.push(format!("{path}: `{tok}` ({n}x) outside `open_trusted` with no row in xtask/src/trust_open.tsv - map a system file through `open_judged` (crates/boundary/src/trusted.rs)")),
                Some(&a) if n > a => errors.push(format!("{path}: `{tok}` used {n}x, its row allows {a}")),
                Some(_) => {}
            }
            seen.insert(key, n);
        }
    }
    for (key, &a) in &allowed {
        let n = seen.get(key).copied().unwrap_or(0);
        if n < a {
            errors.push(format!("trust_open.tsv: row `{}` `{}` allows {a}, the source has {n} - lower or remove the row", key.0, key.1));
        }
    }
    errors
}

#[cfg(test)]
fn check(sources: &[(String, String)], text: &str) -> Vec<String> {
    check_with(None, sources, text)
}

pub fn trust_open(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let Some(dirs) = crate::repo_cache::read_dir_entries(&root.join("crates")) else {
        return Err("no crates directory".into());
    };
    for (p, _) in dirs.iter() {
        rust_files(&p.join("src"), &mut files);
    }
    files.sort();
    let sources: Vec<(String, std::sync::Arc<str>)> = files
        .iter()
        .filter_map(|f| Some((f.strip_prefix(root).unwrap_or(f).display().to_string(), crate::repo_cache::read_to_string(f).ok()?)))
        .collect();
    report("trust-open", sources.len(), check_with(Some(root), &sources, ROWS))
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("trust-open", trust_open),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn src(path: &str, text: &str) -> Vec<(String, String)> {
        vec![(path.to_string(), text.to_string())]
    }

    #[test]
    fn a_use_without_a_row_fails() {
        let e = check(&src("crates/a/src/x.rs", "fn f() { open_whole(p); }\n"), "");
        assert!(e.len() == 1 && e[0].contains("no row"), "{e:?}");
        let e = check(&src("crates/a/src/x.rs", "impl Mapper for Glue {}\n"), "");
        assert!(e.len() == 1 && e[0].contains("impl Mapper for"), "{e:?}");
    }

    #[test]
    fn rows_comments_definitions_imports_and_the_helper_pass() {
        let row = "crates/a/src/x.rs\topen_whole\t1\tTF-3\n";
        let ok = "use super::open_whole;\n/// open_whole is not used here\nfn open_whole(p: &[u8]) {}\nfn f() { open_whole(p); let s = \"open_whole\"; my_open_whole(p); }\n";
        assert!(check(&src("crates/a/src/x.rs", ok), row).is_empty());
        assert!(check(&src(HELPERS[0], "fn f() { open_whole(p); }\n"), "").is_empty());
    }

    #[test]
    fn a_second_use_and_a_stale_row_fail() {
        let row = "crates/a/src/x.rs\topen_whole\t1\tTF-3\n";
        let e = check(&src("crates/a/src/x.rs", "fn f() { open_whole(p); open_whole(q); }\n"), row);
        assert!(e.len() == 1 && e[0].contains("allows 1"), "{e:?}");
        let e = check(&src("crates/a/src/x.rs", "fn f() {}\n"), row);
        assert!(e.len() == 1 && e[0].contains("lower or remove"), "{e:?}");
    }

    #[test]
    fn a_malformed_row_fails() {
        assert_eq!(check(&[], "a\tb\n").len(), 1);
        assert_eq!(check(&[], "a\topen_whole\tx\twhy\n").len(), 1);
    }
}
