//! Which tests read a changed docs, records or tool path: the xtask source scan for path readers.

use super::*;

/// XTASK-AFFECTED-DOCS-PATHS (D-X.35): a documentation file (rule 2) selects no tests by itself, only the always-run
/// checks and `cargo xtask static` (lab names, decision and compat ids, the register, trace). A file that code names
/// as a path (`names_path`) selects what reads it: the test target, the owning crate's unit tests (a crate source),
/// or the xtask unit tests (an xtask source). Known limit: a path assembled at run time (`format!("docs/{x}")`) is
/// not seen; the readers found that way today are static checks, which run anyway.
pub(super) fn docs_readers(repo: &Repo, f: &str, sel: &mut Selection) {
    sel.xtask_cmds.insert("static".to_string());
    let mut readers = path_readers(repo, f, sel);
    // XTASK-AFFECTED-TOOL-TESTS: an operator tool that a test reaches without naming it selects the readers of the
    // path the test does name.
    for (_, _, via, why) in TOOL_REACH.iter().filter(|(dir, ext, _, _)| tool_reached(f, dir, ext)) {
        readers.extend(readers_of(repo, &format!("tools/{via}"), &format!("{f}: reached through tools/{via} ({why})"), sel));
    }
    // WEBSITE-LIBNIJI-ORG (D-X.187): a file of the site's sources selects the site's own check (the whole build and
    // its link check), and no test: the generator's suite is reached by that command, not named by a test.
    if f.starts_with(WEBSITE_DIR) {
        sel.xtask_cmds.insert("website".to_string());
        readers.push("`cargo xtask website`".to_string());
    }
    readers.sort();
    readers.dedup();
    if readers.is_empty() {
        sel.notes.push(format!("{f}: docs only (stubs, policy checks, `cargo xtask static`; no tests)"));
    } else {
        sel.notes.push(format!("{f}: docs read by code (stubs, policy checks, `cargo xtask static`, and its readers: {})", readers.join(", ")));
    }
}

/// The code that names `f` as a path (`names_path`), selected: a test target, the owning crate's unit tests (a crate
/// source), the xtask unit tests (an xtask source). Returns the readers' names for the note.
///
/// XTASK-DOC-READERS (D-X.219): when only xtask code names `f` (no test target, no crate source), the xtask tests
/// that read it ([`file_readers`], a scan at selection time) instead of the whole xtask suite; a scan that finds no
/// test keeps the whole suite. A file another rule gives the whole suite to (`xtask_tests`) still gets it, and the
/// FULL train runs it.
pub(super) fn path_readers(repo: &Repo, f: &str, sel: &mut Selection) -> Vec<String> {
    let crate_reads = repo.targets.iter().any(|t| names_file(&t.text, f)) || repo.nodes.iter().any(|n| names_file(&n.text, f));
    let named: Vec<&str> = repo.xtask_texts.iter().filter(|(_, t)| names_file(t, f)).map(|(p, _)| p.as_str()).collect();
    if !crate_reads && !named.is_empty() {
        let r = file_readers(&repo.xtask_texts, f);
        if !r.units.is_empty() || !r.itests.is_empty() {
            let note = format!("the xtask tests that read it ({} unit-test filters, {} integration targets; named in {}), not the whole xtask suite", r.units.len(), r.itests.len(), named.join(", "));
            sel.xtask_readers.merge(r);
            return vec![note];
        }
    }
    readers_of(repo, f, &format!("{f}: the source names the file"), sel)
}

/// WEBSITE-LIBNIJI-ORG (D-X.187): the libniji.org site's sources. A change under it is docs (`docs_readers`) and
/// selects `cargo xtask website`.
pub(super) const WEBSITE_DIR: &str = "website/";

/// XTASK-AFFECTED-TOOL-TESTS: operator tools under `tools/` (rule 2) that a test reaches at run time without naming
/// the file, so `names_path` cannot see them: `(directory or file, extension, the path the test names, why)`, the
/// paths relative to `tools/` (written in full, this module's own text would name them and read as their reader). A
/// changed file under the directory (direct children only) with that extension (`""`: any), or the file itself,
/// selects the readers of the named path. The tools a test names directly (`tools/probe/probe` in
/// `xtask/tests/probe_client.rs`, the `tools/deb` steps, `tools/hottext/runner.sh`, ...) need no row.
pub(super) const TOOL_REACH: [(&str, &str, &str, &str); 6] = [
    ("hottext/",".sh", "hottext", "a test lists the directory and reads every script; runner.sh's test runs canon_host.sh"),
    ("deb/copyright", "", "deb/system.sh", "system.sh stages it in the symbols-only run"),
    ("deb/system/", "", "deb/system.sh", "system.sh stages its configuration files in the symbols-only run"),
    // AFFECTED-PACKAGING-LD: the packages' `libc.so`/`libm.so` linker scripts (manifest.tsv text rows) are packaging
    // data, not a link input of the products.
    ("deb/coexist/", "", "deb/check.sh", "manifest.py lint requires each text row's file; build.sh installs it in niji6-dev and check.sh compares the package's copy"),
    ("deb/system/", ".ld", "deb/check-system.sh", "manifest.py lint requires each text row's file; check-system.sh compares libc6-dev's copy"),
    ("sandbox/profiles/", "", "sandbox/seccomp_run.c", "the sandbox tier hands each profile and its expected calls to the launcher"),
];

/// Whether changed file `f` is reached through a `TOOL_REACH` row `(dir, ext)`: `tools/<dir>` itself, or a direct
/// child of the directory `tools/<dir>` (`dir` ending in `/`) whose name ends in `ext`.
pub(super) fn tool_reached(f: &str, dir: &str, ext: &str) -> bool {
    let Some(f) = f.strip_prefix("tools/") else { return false };
    f == dir || (dir.ends_with('/') && f.strip_prefix(dir).is_some_and(|rest| !rest.contains('/') && rest.ends_with(ext)))
}

/// The code that names `f` as a path, selected with the reason `why` (see `path_readers`). The xtask sources include
/// the xtask integration tests (`xtask/tests/`), which `cargo test -p xtask` runs with the unit tests.
pub(super) fn readers_of(repo: &Repo, f: &str, why: &str, sel: &mut Selection) -> Vec<String> {
    let mut readers = Vec::new();
    for t in repo.targets.iter().filter(|t| names_file(&t.text, f)) {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), why);
        readers.push(format!("{}::{}", t.krate, t.name));
    }
    for n in repo.nodes.iter().filter(|n| names_file(&n.text, f)) {
        add(&mut sel.libs, n.krate.clone(), why);
        readers.push(format!("lib:{}", n.krate));
    }
    if let Some((x, _)) = repo.xtask_texts.iter().find(|(_, t)| names_file(t, f)) {
        sel.xtask_tests = true;
        readers.push(format!("xtask ({x})"));
    }
    readers
}

/// Whether `text` names file `f` as a path ([`names_path`]), or, for a file of a split xtask module
/// (`xtask/src/<m>/...`), the module's root `xtask/src/<m>.rs`: a reader of the root's text reads the module.
pub(super) fn names_file(text: &str, f: &str) -> bool {
    names_path(text, f) || module_root(f).is_some_and(|r| names_path(text, &r))
}

/// The root file `xtask/src/<m>.rs` of a source `f` under `xtask/src/<m>/`; `None` for any other path.
pub(super) fn module_root(f: &str) -> Option<String> {
    let (m, _) = f.strip_prefix("xtask/src/")?.split_once('/')?;
    f.ends_with(".rs").then(|| format!("xtask/src/{m}.rs"))
}

/// Whether `text` names `path` as a path in code: on a line that is not a comment, right after a quote or a `/`
/// (`"spec/behaviour/x.txt"`, `"/../../spec/behaviour/x.txt"`, `root.join("docs/x.tsv")`). A path cited in a comment
/// or a doc comment is a reference for the reader, not a read. A top-level file (`README.md`) has no directory to tell
/// a path from a bare file name (`"README.md"` in a list of names to skip), so it needs a `/` before it or `join("`.
pub(super) fn names_path(text: &str, path: &str) -> bool {
    let at = |pre: &str| pre.ends_with('/') || (pre.ends_with('"') && (path.contains('/') || pre.ends_with("join(\"")));
    // One search of the whole text first: most texts never name the path, and a search per line costs far more.
    if !text.contains(path) {
        return false;
    }
    text.lines().filter(|l| !matches!(l.trim_start().get(..2), Some("//" | "/*" | "* "))).any(|l| l.match_indices(path).any(|(i, _)| at(&l[..i])))
}

/// XTASK-RECORD-READERS (D-X.209): the xtask tests a change under `records/` can reach, found by a scan of the xtask
/// sources ([`Repo::xtask_texts`]: `xtask/src` without this file's own tests, and `xtask/tests`) at selection time,
/// never from a kept list, so a new reader is selected the day it is added.
///
/// What the scan reads (comment lines dropped): an ITEM is a `fn`, `const` or `static` starting a line indented at
/// most 4 spaces (top level, an `impl`, `mod tests`); its text runs to the next item. An item READS records when its
/// text names a records path ([`names_records`]), or names an item that reads: by its bare name in the same file or a
/// file its glob `use`s reach ([`glob_scopes`]: a split module's parts), or, from another file, by a name that file
/// reaches as `<module>::<name>` (a call or a `use <module>::{..}`; `crate::` for `main.rs`, `super::` from a child
/// module; `<module>` may be an ancestor that glob-imports the item's file). So a helper's callers count as readers,
/// to any depth.
///
/// Selected: (1) the whole unit-test module (`<path>::`) of every source whose code names records directly (the
/// reader modules: records, compat_ids, trace, layout, ...; `register` only compares paths, so not; for a split
/// module's part, its parent's); (2) every other unit test (`#[test]`) whose text reads (directly or through a helper
/// anywhere in xtask); (3) every integration-test target whose text names records or a command whose `main.rs` arm
/// (`"<cmd>" =>`) reads.
///
/// What it cannot see: a records path assembled at run time from strings that do not spell it, a read through a
/// trait object or a function pointer stored outside the reading item's text, a macro body, and a name reached only
/// through a glob `use crate::<module>::*`. `cargo xtask static`, which runs on every record change,
/// checks the real tree through every one of those, and the FULL train gate runs the whole suite.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct XtaskReaders {
    /// libtest name filters for `cargo test -p xtask --bins -- <filters>` -> why.
    pub units: BTreeMap<String, String>,
    /// Integration-test targets (`cargo test -p xtask --test <name>`) -> why.
    pub itests: BTreeMap<String, String>,
}

impl XtaskReaders {
    /// XTASK-DOC-READERS (D-X.219): add `other`'s tests (a union; a test selected twice keeps its first why).
    pub(super) fn merge(&mut self, other: XtaskReaders) {
        for (k, why) in other.units {
            self.units.entry(k).or_insert(why);
        }
        for (k, why) in other.itests {
            self.itests.entry(k).or_insert(why);
        }
    }
}

/// The records directory's name, spelled so that this file's own scan code ([`names_records`]) does not read as a
/// reader of it.
pub(super) const RECORDS_NAME: &str = concat!("rec", "ords");

/// Whether code `text` (comment lines are skipped) reads records: on one line, a records path (`"records/…"`, `/records/…`)
/// that is not the operand of a comparison (`starts_with(`, `strip_prefix(`, `contains(`, `==`, ...: a path
/// classifier, not a read), or the directory as a string (`"records"`) bound (`= "records"`), joined
/// (`join("records")`) or in a list (`[.., "records", ..]`); a tuple's label (`("records", "why")`) or a match arm
/// (`"records" =>`, a command name) is not a read.
pub(super) fn names_records(text: &str) -> bool {
    const COMPARE: [&str; 10] = ["starts_with(", "strip_prefix(", "ends_with(", "strip_suffix(", "contains(", "find(", "==", "!=", "matches(", "trim_start_matches("];
    let path = format!("{RECORDS_NAME}/");
    let dir = format!("\"{RECORDS_NAME}\"");
    text.lines().filter(|l| !matches!(l.trim_start().get(..2), Some("//" | "/*" | "* "))).any(|l| {
        let path_read = l.match_indices(&path).any(|(i, _)| {
            let pre = &l[..i];
            pre.ends_with('/') || (pre.ends_with('\u{22}') && !COMPARE.iter().any(|c| pre[..pre.len() - 1].trim_end().ends_with(c)))
        });
        path_read
            || l.match_indices(&dir).any(|(i, _)| {
                let pre = l[..i].trim_end();
                let open = pre.chars().rev().scan(0i32, |depth, c| {
                    *depth += match c { ')' | ']' => 1, '(' | '[' => -1, _ => 0 };
                    Some((*depth, c))
                }).find(|&(d, _)| d < 0).map(|(_, c)| c);
                (pre.ends_with('=') && !pre.ends_with("==") && !pre.ends_with("!=")) || pre.ends_with("join(") || open == Some('[')
            })
    })
}

/// One item of [`record_readers`]'s scan.
pub(super) struct ScanItem {
    pub(super) name: String,
    pub(super) test: bool,
    /// The inline module it sits in (`tests`), empty at the file's top level.
    pub(super) inline: String,
    pub(super) text: String,
    pub(super) idents: HashSet<String>,
    /// Its text with string contents blanked ([`blank_strings`]).
    pub(super) bare: String,
    /// The `(module, name)` pairs its text names ([`qualified_names`]).
    pub(super) reach: HashSet<(String, String)>,
}

pub(super) fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `text` uses the name `n` unqualified (a whole word not right after `::`): a call of the same file's item,
/// not `other::n`.
pub(super) fn names_unqualified(text: &str, n: &str) -> bool {
    text.match_indices(n).any(|(i, _)| {
        let (pre, post) = (&text[..i], &text[i + n.len()..]);
        !pre.ends_with(is_ident_char) && !post.starts_with(is_ident_char) && !pre.ends_with("::")
    })
}

pub(super) fn ident_set(s: &str) -> HashSet<String> {
    s.split(|c: char| !is_ident_char(c)).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// The `(module, name)` pairs `code` reaches as `module::name` or `module::{a, b}`.
pub(super) fn qualified_names(code: &str) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    for (i, _) in code.match_indices("::") {
        let before = &code[..i];
        let m = &before[before.trim_end_matches(is_ident_char).len()..];
        if m.is_empty() {
            continue;
        }
        let after = code[i + 2..].trim_start();
        if let Some(group) = after.strip_prefix('{') {
            out.extend(ident_set(group.split('}').next().unwrap_or_default()).into_iter().map(|n| (m.to_string(), n)));
        } else {
            let n: String = after.chars().take_while(|&c| is_ident_char(c)).collect();
            if !n.is_empty() {
                out.insert((m.to_string(), n));
            }
        }
    }
    out
}

/// The double quote as a byte: a quote byte literal reads as the start of a string to the unsafe audit's `strip`.
pub(super) const QUOTE: u8 = 0x22;

/// `code` with the contents of its string and character literals (`"…"`, `r#"…"#`, `b"…"`, `'x'`) blanked to spaces,
/// newlines kept, so byte offsets agree: a name or a `fn` inside a string (a test's source fixture) is not code.
pub(super) fn blank_strings(code: &str) -> String {
    let b = code.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| out[from..to].iter_mut().filter(|c| **c != b'\n').for_each(|c| *c = b' ');
    while i < b.len() {
        let raw = (b[i] == b'r' || (b[i] == b'b' && b.get(i + 1) == Some(&b'r'))) && (i == 0 || !is_ident_char(b[i - 1] as char));
        if raw {
            let at = i + if b[i] == b'b' { 2 } else { 1 };
            let hashes = b[at..].iter().take_while(|&&c| c == b'#').count();
            if b.get(at + hashes) == Some(&QUOTE) {
                let close: Vec<u8> = std::iter::once(QUOTE).chain(std::iter::repeat_n(b'#', hashes)).collect();
                let start = at + hashes + 1;
                let end = b[start..].windows(close.len()).position(|w| w == close.as_slice()).map_or(b.len(), |p| start + p);
                blank(&mut out, start, end);
                i = end + close.len();
                continue;
            }
        }
        match b[i] {
            QUOTE => {
                let mut j = i + 1;
                while j < b.len() && b[j] != QUOTE {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let j = j.min(b.len());
                blank(&mut out, i + 1, j);
                i = j + 1;
            }
            b'\'' if b.get(i + 2) == Some(&b'\'') && b[i + 1] != b'\\' => i += 3,
            b'\'' if b.get(i + 1) == Some(&b'\\') => {
                let end = b[i + 2..].iter().position(|&c| c == b'\'').map_or(b.len(), |p| i + 2 + p);
                blank(&mut out, i + 1, end);
                i = end + 1;
            }
            _ => i += 1,
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| code.to_string())
}

/// The items of `code` (comment lines already dropped), see [`record_readers`].
pub(super) fn scan_items(code: &str) -> Vec<ScanItem> {
    let ident = |s: &str| -> String { s.chars().take_while(|&c| is_ident_char(c)).collect() };
    let mut starts: Vec<(usize, String, bool, String)> = Vec::new();
    let (mut inline, mut test, mut off) = (String::new(), false, 0);
    let blank = blank_strings(code);
    for line in blank.split_inclusive('\n') {
        let t = line.trim();
        if line.len() - line.trim_start_matches(' ').len() <= 4 && !t.is_empty() {
            if t.starts_with("#[") {
                test |= t.starts_with("#[test]");
            } else {
                let mut r = t;
                if let Some(v) = r.strip_prefix("pub") {
                    r = if v.starts_with('(') { v.split_once(") ").map_or("", |x| x.1) } else { v.trim_start() };
                }
                let r = r.trim_start_matches("async ").trim_start_matches("unsafe ").trim_start_matches("const fn ");
                if let Some(m) = r.strip_prefix("mod ") {
                    inline = ident(m);
                } else if t == "}" && line.starts_with('}') {
                    inline.clear();
                }
                let name = if t.starts_with("const fn ") || t.contains(" const fn ") { Some(ident(r)) } else { r.strip_prefix("fn ").or_else(|| r.strip_prefix("const ")).or_else(|| r.strip_prefix("static ").map(|s| s.trim_start_matches("mut "))).map(ident) };
                if let Some(n) = name.filter(|n| !n.is_empty()) {
                    starts.push((off, n, test, inline.clone()));
                }
                test = false;
            }
        }
        off += line.len();
    }
    let ends: Vec<usize> = starts.iter().skip(1).map(|s| s.0).chain(std::iter::once(code.len())).collect();
    starts
        .into_iter()
        .zip(ends)
        .map(|((at, name, test, inline), end)| {
            let (text, bare) = (code[at..end].to_string(), &blank[at..end]);
            ScanItem { name, test, inline, idents: ident_set(bare), reach: qualified_names(bare), bare: bare.to_string(), text }
        })
        .collect()
}

/// XTASK-RECORD-READERS: the scan (see [`XtaskReaders`]) over `texts`, `(path from the root, text)` of the xtask
/// sources.
pub(crate) fn record_readers(texts: &[(String, String)]) -> XtaskReaders {
    reader_scan(texts, &names_records, "records/")
}

/// XTASK-DOC-READERS (D-X.219): the same scan for one file `path` (a doc or data file only xtask code names): an item
/// reads it when its code names the path ([`names_path`]), so the reader modules, the tests that reach a reader through
/// a helper and the integration targets that name the path or run a reading command are selected, as for records/.
pub(crate) fn file_readers(texts: &[(String, String)], path: &str) -> XtaskReaders {
    reader_scan(texts, &|t: &str| names_file(t, path), path)
}

/// The modules `code`'s top-level glob imports name: `super` (`use super::*;`) or a child `c` (`use self::c::*;`,
/// `use c::*;`), with any visibility. Other globs (`use crate::x::*`) are the scan's known limit.
pub(super) fn glob_uses(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in code.lines().filter(|l| !l.starts_with(char::is_whitespace)) {
        let l = l.strip_prefix("pub").map_or(l, |v| if v.starts_with('(') { v.split_once(") ").map_or("", |x| x.1) } else { v.trim_start() });
        let Some(m) = l.strip_prefix("use ").and_then(|r| r.trim_end().strip_suffix("::*;")) else { continue };
        let m = m.strip_prefix("self::").unwrap_or(m);
        if !m.is_empty() && m.chars().all(is_ident_char) {
            out.push(m.to_string());
        }
    }
    out
}

/// For files `(module path, glob imports)` (path `None`: an integration test), each file's SCOPE (the files whose
/// items it names bare: itself and, to any depth, what its globs import, so a split module's parts and its
/// `<m>/tests.rs` see each other through `use super::*` and the parent's `use self::<c>::*`) and each file's HOMES (its
/// own module path and every ancestor that glob-imports it, under which other modules name its items).
pub(super) fn glob_scopes(files: &[(Option<Vec<String>>, Vec<String>)]) -> (Vec<HashSet<usize>>, Vec<Vec<Vec<String>>>) {
    let at: std::collections::HashMap<&[String], usize> = files.iter().enumerate().filter_map(|(i, (s, _))| s.as_deref().map(|s| (s, i))).collect();
    let edges: Vec<Vec<usize>> = files
        .iter()
        .map(|(s, globs)| {
            let Some(s) = s else { return Vec::new() };
            globs.iter().filter_map(|g| if g == "super" { s.split_last().and_then(|(_, p)| at.get(p)) } else { at.get([s.as_slice(), std::slice::from_ref(g)].concat().as_slice()) }).copied().collect()
        })
        .collect();
    let scope = (0..files.len())
        .map(|k| {
            let (mut seen, mut todo) = (HashSet::from([k]), vec![k]);
            while let Some(i) = todo.pop() {
                todo.extend(edges[i].iter().filter(|&&j| seen.insert(j)));
            }
            seen
        })
        .collect();
    let homes = (0..files.len())
        .map(|g| {
            let mut out: Vec<Vec<String>> = files[g].0.iter().cloned().collect();
            let mut cur = g;
            while let Some(p) = files[cur].0.as_ref().and_then(|s| s.split_last()).and_then(|(_, p)| at.get(p)).copied().filter(|&p| edges[p].contains(&cur)) {
                out.extend(files[p].0.clone());
                cur = p;
            }
            out
        })
        .collect();
    (scope, homes)
}

/// The scan of [`XtaskReaders`] over `texts`: `read_by(code)` says whether code names what is read (`what`, for the
/// notes).
pub(super) fn reader_scan(texts: &[(String, String)], read_by: &dyn Fn(&str) -> bool, what: &str) -> XtaskReaders {
    struct File {
        rel: String,
        /// Module path under `xtask/src` (`records`, `check`), `None` for an integration-test file.
        segs: Option<Vec<String>>,
        code: String,
        /// The `(module, name)` pairs its `use` lines import.
        uses: HashSet<(String, String)>,
        /// The modules its top-level glob `use`s import: `super`, or a child's name (`use self::<c>::*`).
        globs: Vec<String>,
        items: Vec<ScanItem>,
    }
    let files: Vec<File> = texts
        .iter()
        .map(|(rel, text)| {
            let code: String = text.lines().filter(|l| !matches!(l.trim_start().get(..2), Some("//" | "/*" | "* "))).map(|l| format!("{l}\n")).collect();
            let segs = rel.strip_prefix("xtask/src/").and_then(|p| p.strip_suffix(".rs")).map(|p| {
                let mut s: Vec<String> = p.split('/').map(String::from).collect();
                if s.last().is_some_and(|l| ["main", "lib", "mod"].contains(&l.as_str())) {
                    s.pop();
                }
                s
            });
            let uses = qualified_names(&blank_strings(&code).lines().filter(|l| l.trim_start().starts_with("use ") || l.trim_start().starts_with("pub use ")).collect::<Vec<_>>().join("\n"));
            File { rel: rel.clone(), segs, uses, globs: glob_uses(&code), items: scan_items(&code), code }
        })
        .collect();
    let (scope, homes) = glob_scopes(&files.iter().map(|f| (f.segs.clone(), f.globs.clone())).collect::<Vec<_>>());
    // How file `f` names an item of file `g` (or of a module that glob-imports it, `homes`): `<last segment>::`,
    // `crate::` (main.rs), `super::` (a child module).
    let reaches = |f: &File, item: &ScanItem, g: usize, n: &str| -> bool {
        let pair = |m: &str| { let p = (m.to_string(), n.to_string()); item.reach.contains(&p) || f.uses.contains(&p) };
        homes[g].iter().any(|gs| pair(gs.last().map_or("crate", String::as_str)) || f.segs.as_ref().is_some_and(|fs| fs.len() == gs.len() + 1 && fs.starts_with(gs) && pair("super")))
    };
    let mut via: Vec<Vec<Option<String>>> = files.iter().map(|f| f.items.iter().map(|i| read_by(&i.text).then(|| format!("names {what}"))).collect()).collect();
    loop {
        let mut readers: Vec<(usize, &str)> = Vec::new();
        for (g, f) in files.iter().enumerate() {
            readers.extend(f.items.iter().zip(&via[g]).filter(|(i, v)| !i.test && v.is_some()).map(|(i, _)| (g, i.name.as_str())));
        }
        let mut changed = false;
        for (k, f) in files.iter().enumerate() {
            for (j, item) in f.items.iter().enumerate() {
                if via[k][j].is_some() {
                    continue;
                }
                if let Some((g, n)) = readers.iter().find(|&&(g, n)| item.idents.contains(n) && ((scope[k].contains(&g) && names_unqualified(&item.bare, n)) || reaches(f, item, g, n))) {
                    via[k][j] = Some(format!("through {}", if *g == k { n.to_string() } else { format!("{}::{n}", files[*g].segs.as_ref().map_or("crate".to_string(), |s| if s.is_empty() { "crate".to_string() } else { s.join("::") })) }));
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = XtaskReaders::default();
    for (k, f) in files.iter().enumerate() {
        let Some(segs) = &f.segs else { continue };
        if !segs.is_empty() && read_by(&f.code) {
            // A split module's part (a child that glob-imports its parent, and is its `tests` file or has no tests of
            // its own): the parent's unit tests, which test it, as when the part was the parent's own code.
            let parents = segs.last().is_some_and(|l| l == "tests") || !f.items.iter().any(|i| i.test);
            let part = segs.len() > 1 && parents && f.globs.iter().any(|g| g == "super");
            let at = if part { &segs[..segs.len() - 1] } else { &segs[..] };
            out.units.entry(format!("{}::", at.join("::"))).or_insert_with(|| format!("{}: a reader module (its code names {what}; its unit tests)", f.rel));
            continue;
        }
        for (j, item) in f.items.iter().enumerate().filter(|(_, i)| i.test) {
            if let Some(how) = &via[k][j] {
                let path: Vec<&str> = segs.iter().map(String::as_str).chain([item.inline.as_str(), item.name.as_str()]).filter(|s| !s.is_empty()).collect();
                out.units.insert(path.join("::"), format!("{}: test {} reads {what} ({how})", f.rel, item.name));
            }
        }
    }
    // The `main.rs` commands whose arm reads: `"<cmd>" =>` (or `"<cmd>" if ... =>`) to the next arm.
    let mut commands = BTreeSet::new();
    if let Some((m, main)) = files.iter().enumerate().find(|(_, f)| f.rel == "xtask/src/main.rs") {
        let lines: Vec<&str> = main.code.lines().collect();
        let arm = |l: &str| l.trim_start().strip_prefix('\u{22}').and_then(|r| r.split_once('\u{22}')).filter(|(c, rest)| !c.is_empty() && (rest.trim_start().starts_with("=>") || rest.trim_start().starts_with("if ") || rest.trim_start().starts_with('|'))).map(|(c, _)| c.to_string());
        let arms: Vec<usize> = (0..lines.len()).filter(|&i| arm(lines[i]).is_some()).collect();
        for (a, &i) in arms.iter().enumerate() {
            let text = lines[i..arms.get(a + 1).copied().unwrap_or(lines.len()).min(i + 12)].join("\n");
            let (ids, reach) = (ident_set(&text), qualified_names(&text));
            let reads = files.iter().enumerate().any(|(g, f)| f.items.iter().enumerate().any(|(j, it)| !it.test && via[g][j].is_some() && ids.contains(&it.name) && ((scope[m].contains(&g) && names_unqualified(&text, &it.name)) || homes[g].iter().any(|s| reach.contains(&(s.last().cloned().unwrap_or_else(|| "crate".into()), it.name.clone()))))));
            if reads || read_by(&text) {
                commands.extend(arm(lines[i]));
            }
        }
    }
    let target = |rel: &str| -> Option<String> {
        let rest = rel.strip_prefix("xtask/tests/")?;
        match rest.split_once('/') {
            None => rest.strip_suffix(".rs").map(String::from),
            Some((dir, _)) => texts.iter().any(|(p, _)| *p == format!("xtask/tests/{dir}/main.rs")).then(|| dir.to_string()),
        }
    };
    for f in files.iter().filter(|f| f.segs.is_none()) {
        let Some(t) = target(&f.rel) else { continue };
        let cmd = commands.iter().find(|c| f.code.contains(&format!("\"{c}\"")));
        if read_by(&f.code) || cmd.is_some() {
            let how = cmd.map_or(format!("names {what}"), |c| format!("runs `cargo xtask {c}`, which reads {what}"));
            out.itests.entry(t).or_insert_with(|| format!("{}: {how}", f.rel));
        }
    }
    out
}

/// `--only a,b,...`: the named binaries for a red/green run, NOT a gate. A name is a test
/// target (`name`, or `crate::name` when two crates have one), `conformance:<program>`,
/// `lib:<crate>` (its unit tests) or `xtask` (the xtask unit tests). An unknown or ambiguous
/// name is an error, never a guess.
pub fn select_only(repo: &Repo, list: &str) -> Result<Selection, String> {
    let mut sel = Selection { only: true, ..Selection::default() };
    for n in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if let Some(p) = n.strip_prefix("conformance:") {
            repo.conf.iter().find(|c| c.name == p).ok_or(format!("--only: no conformance program `{p}`"))?;
            add(&mut sel.conf, p.to_string(), "named (--only)");
        } else if let Some(c) = n.strip_prefix("lib:") {
            repo.crates.iter().find(|x| x.name == c).ok_or(format!("--only: no crate `{c}`"))?;
            add(&mut sel.libs, c.to_string(), "named (--only)");
        } else if n == "xtask" {
            sel.xtask_tests = true;
        } else {
            let (krate, name) = n.split_once("::").map_or((None, n), |(c, t)| (Some(c), t));
            let hits: Vec<&Target> = repo.targets.iter().filter(|t| t.name == name && krate.is_none_or(|c| t.krate == c)).collect();
            match hits.as_slice() {
                [t] => add(&mut sel.tests, (t.krate.clone(), t.name.clone()), "named (--only)"),
                [] => return Err(format!("--only: no test target `{n}`")),
                _ => return Err(format!("--only: `{n}` is a target of several crates ({}); name it as crate::target", hits.iter().map(|t| t.krate.as_str()).collect::<Vec<_>>().join(", "))),
            }
        }
    }
    if sel.tests.is_empty() && sel.conf.is_empty() && sel.libs.is_empty() && !sel.xtask_tests {
        return Err("--only: nothing named".into());
    }
    Ok(sel)
}
