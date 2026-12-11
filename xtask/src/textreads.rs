//! `text-reads` (a `cargo xtask static` check; TEXT-CURSOR, D-4.74): every whole-text read of C
//! text in the boundary carries a written reason.
//!
//! An engine that parses or searches C text takes a cursor (`strz::byte_text`, `strz::wide_text`),
//! which reads only what the answer needs. A whole-text read measures the text first (`strz`,
//! `strz_opt`, `strz_n`, `strz_mut`, `strz_mut_z`, `strz_mut_or_empty`, `wcsz`, `wcsz_n`,
//! `wcsz_mut`, `strz::len`): right only for a call that needs all of the text (a copy, a
//! duplicate, a length, a set, collation weights, a path handed on). `docs/text-reads.tsv` lists
//! each site: the calls of one reader in one function of one file, their count and the reason.
//! A site without a row, a count that no longer matches, or a row whose site is gone fails the
//! check, which names the row to add, fix or delete. Code after a `#[cfg(test)]` module is not
//! scanned.
//!
//! ```text
//! cargo xtask text-reads          the check (also part of `cargo xtask static`)
//! cargo xtask text-reads --list   the current sites as rows (listed reasons kept, new ones empty)
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The tree walkers main.rs hands in (`policy::rust_files`, `policy::strip`), so this module uses no audit module.
pub(crate) type Tools = (fn(&Path, &mut Vec<PathBuf>), fn(&str) -> String);

/// The allow-list.
pub(crate) const LIST: &str = "docs/text-reads.tsv";
const HEAD: &str = "file\tfunction\treader\tcount\treason";
/// The readers that measure C text whole (or up to a caller's bound) before any work.
const READERS: [&str; 9] = ["strz", "strz_opt", "strz_n", "strz_mut", "strz_mut_z", "strz_mut_or_empty", "wcsz", "wcsz_n", "wcsz_mut"];
/// Where the sites are looked for.
const SCOPE: &str = "crates/boundary/src";

/// A site: file (from the root), enclosing function, reader.
type Key = (String, String, String);

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The code before the first `#[cfg(test)]` module (tests may read text whole).
fn before_tests(code: &str) -> &str {
    let mut from = 0;
    while let Some(i) = code.get(from..).and_then(|c| c.find("#[cfg(test)]")) {
        let at = from + i;
        let mut rest = code.get(at + "#[cfg(test)]".len()..).unwrap_or("").trim_start();
        while rest.starts_with("#[") {
            rest = rest.find(']').and_then(|e| rest.get(e + 1..)).unwrap_or("").trim_start();
        }
        if rest.starts_with("mod ") || rest.starts_with("pub mod ") || rest.starts_with("pub(crate) mod ") {
            return code.get(..at).unwrap_or(code);
        }
        from = at + 1;
    }
    code
}

/// The functions defined in `code`: (offset of the name, name), in order.
fn functions(code: &str) -> Vec<(usize, String)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(k) = code.get(i..).and_then(|c| c.find("fn ")) {
        let at = i + k;
        i = at + 3;
        if at > 0 && b.get(at - 1).is_some_and(|&c| is_ident(c)) {
            continue;
        }
        let name: String = code.get(at + 3..).unwrap_or("").trim_start().bytes().take_while(|&c| is_ident(c)).map(char::from).collect();
        if !name.is_empty() {
            out.push((at, name));
        }
    }
    out
}

/// The reader calls in `code`: (offset, reader). A reader counts when its name is followed by
/// `(` (generic arguments allowed: `strz::<..>(` is not used) and is not a definition.
fn calls(code: &str) -> Vec<(usize, String)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !is_ident(b[i]) || (i > 0 && is_ident(b[i - 1])) {
            i += 1;
            continue;
        }
        let end = i + b[i..].iter().take_while(|&&c| is_ident(c)).count();
        let word = &code[i..end];
        let called = code[end..].trim_start().starts_with('(');
        let defined = code[..i].trim_end().ends_with("fn");
        let qualified = code[..i].ends_with("strz::");
        let method = code[..i].trim_end().ends_with('.');
        if called && !defined && !method {
            if READERS.contains(&word) {
                out.push((i, word.to_string()));
            } else if word == "len" && qualified {
                out.push((i, "strz::len".to_string()));
            }
        }
        i = end;
    }
    out
}

/// The whole-text read sites in the boundary, with their counts.
fn sites(root: &Path, (files_of, strip): Tools) -> Result<BTreeMap<Key, usize>, String> {
    let mut files = Vec::new();
    files_of(&root.join(SCOPE), &mut files);
    files.sort();
    let mut out = BTreeMap::new();
    for f in &files {
        let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().into_owned();
        let stripped = strip(&src);
        let code = before_tests(&stripped);
        let fns = functions(code);
        for (pos, reader) in calls(code) {
            let func = fns.iter().take_while(|(at, _)| *at < pos).last().map_or("-", |(_, n)| n.as_str());
            *out.entry((rel.clone(), func.to_string(), reader)).or_insert(0) += 1;
        }
    }
    Ok(out)
}

/// The allow-list: site -> (count, reason).
fn listed(root: &Path) -> Result<BTreeMap<Key, (usize, String)>, String> {
    let text = std::fs::read_to_string(root.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return Err(format!("{LIST}: the first line must be the header `{}`", HEAD.replace('\t', "\\t")));
    }
    let mut out = BTreeMap::new();
    for (n, line) in lines.enumerate() {
        let row = n + 2;
        let f: Vec<&str> = line.split('\t').collect();
        let [file, func, reader, count, reason] = f.as_slice() else {
            return Err(format!("{LIST}:{row}: {} fields, 5 wanted ({})", f.len(), HEAD.replace('\t', ", ")));
        };
        let count: usize = count.parse().map_err(|_| format!("{LIST}:{row}: count `{count}` is not a number"))?;
        if reason.trim().is_empty() {
            return Err(format!("{LIST}:{row}: no reason: say why the call needs all of the text, or read it through the cursor"));
        }
        let key = (file.to_string(), func.to_string(), reader.to_string());
        if out.insert(key, (count, reason.to_string())).is_some() {
            return Err(format!("{LIST}:{row}: {file} {func} {reader} is listed twice"));
        }
    }
    Ok(out)
}

/// The differences between the sites and the list, one message each.
fn mismatches(have: &BTreeMap<Key, usize>, list: &BTreeMap<Key, (usize, String)>) -> Vec<String> {
    let mut errs = Vec::new();
    for ((file, func, reader), n) in have {
        match list.get(&(file.clone(), func.clone(), reader.clone())) {
            None => errs.push(format!(
                "{file} fn {func}: {n} call(s) of {reader} read C text whole, and {LIST} has no row: read the text through the cursor (strz::byte_text / strz::wide_text and niji::cursor), or add the row `{file}\\t{func}\\t{reader}\\t{n}\\t<why this call needs all of the text>`"
            )),
            Some((m, _)) if m != n => errs.push(format!("{file} fn {func}: {n} call(s) of {reader}, {LIST} says {m}: set the count (and the reason) to match")),
            Some(_) => {}
        }
    }
    for ((file, func, reader), (m, _)) in list {
        if !have.contains_key(&(file.clone(), func.clone(), reader.clone())) {
            errs.push(format!("{LIST}: {file} fn {func} {reader} ({m}) is listed but no such call remains: delete the row"));
        }
    }
    errs
}

/// The check (part of `cargo xtask static`).
pub fn static_check(root: &Path, tools: Tools) -> Result<(), String> {
    let errs = mismatches(&sites(root, tools)?, &listed(root)?);
    if errs.is_empty() {
        return Ok(());
    }
    Err(format!("text-reads: {} whole-text read site(s) out of step with {LIST} (TEXT-CURSOR, D-4.74):\n  {}", errs.len(), errs.join("\n  ")))
}

/// `cargo xtask text-reads [--list]`.
pub fn run(root: &Path, args: &[String], tools: Tools) -> Result<(), String> {
    match args.first().map(String::as_str) {
        None | Some("--check") => static_check(root, tools),
        Some("--list") => {
            let list = listed(root).unwrap_or_default();
            println!("{HEAD}");
            for (key, n) in sites(root, tools)? {
                let reason = list.get(&key).map_or("", |(_, r)| r.as_str());
                println!("{}\t{}\t{}\t{n}\t{reason}", key.0, key.1, key.2);
            }
            Ok(())
        }
        Some(other) => Err(format!("text-reads: unknown argument {other} (use --check or --list)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyed(code: &str) -> Vec<(String, String)> {
        let code = before_tests(code);
        let fns = functions(code);
        calls(code).into_iter().map(|(pos, r)| (fns.iter().take_while(|(at, _)| *at < pos).last().map_or("-".to_string(), |(_, n)| n.clone()), r)).collect()
    }

    #[test]
    fn finds_reader_calls_by_function_and_skips_definitions_and_tests() {
        let code = "pub unsafe fn strz<'a>(p: *const i8) {}\nfn wcslen(s) { strz::wcsz(s).map(len) }\nfn two(a, b) { wcsz(a); strz::strz_n(b, 3); x.strz(q); strz::len(a) }\n#[cfg(test)]\n#[allow(x)]\nmod tests { fn t() { strz::strz(p) } }\n";
        assert_eq!(
            keyed(code),
            [("wcslen", "wcsz"), ("two", "wcsz"), ("two", "strz_n"), ("two", "strz::len")].map(|(f, r)| (f.to_string(), r.to_string())).to_vec()
        );
    }

    #[test]
    fn a_new_site_a_changed_count_and_a_stale_row_each_fail() {
        let key = |f: &str| ("a.rs".to_string(), f.to_string(), "wcsz".to_string());
        let have = BTreeMap::from([(key("f"), 1), (key("g"), 2)]);
        let list = BTreeMap::from([(key("g"), (1, "copies it".to_string())), (key("h"), (1, "gone".to_string()))]);
        let errs = mismatches(&have, &list);
        assert_eq!(errs.len(), 3, "{errs:?}");
        assert!(errs[0].contains("fn f: 1 call(s) of wcsz") && errs[0].contains("has no row"), "{errs:?}");
        assert!(errs[1].contains("fn g: 2 call(s) of wcsz, docs/text-reads.tsv says 1"), "{errs:?}");
        assert!(errs[2].contains("fn h wcsz (1) is listed but no such call remains"), "{errs:?}");
        let exact = BTreeMap::from([(key("f"), (1, "r".to_string())), (key("g"), (2, "r".to_string()))]);
        assert!(mismatches(&have, &exact).is_empty());
    }
}
