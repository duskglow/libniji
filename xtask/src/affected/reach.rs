//! How a non-crate source reaches tests: examples, test support, headers, machine exports and the csys map.

use super::*;

pub(super) fn classify_path(repo: &Repo, f: &str, sel: &mut Selection) {
    // A dynamic-link helper source or a file its helper flags name (a version script): the programs
    // that use it are found by directive, not by name (every conformance program is the safe
    // selection).
    if f.starts_with("conformance/c/helpers/") {
        sel.all_conf(repo, &format!("{f}: a dynamic-link helper file (every conformance program)"));
        return;
    }
    if let Some(name) = f.strip_prefix("conformance/c/") {
        let stem = name.strip_suffix(".c").unwrap_or(name);
        if f.ends_with(".c") {
            add(&mut sel.conf, stem.to_string(), &format!("{f} changed"));
            for t in repo.targets.iter().filter(|t| t.text.contains(stem)) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the program"));
            }
        } else if f.ends_with(".h") && !name.contains('/') {
            // A shared header: the programs that include it (none found: every program).
            let users: Vec<&Conf> = repo.conf.iter().filter(|c| c.includes.contains(name)).collect();
            if users.is_empty() {
                sel.all_conf(repo, &format!("{f}: a header no program includes by name (every conformance program)"));
            }
            for c in users {
                add(&mut sel.conf, c.name.clone(), &format!("{f}: the program includes it"));
            }
            for t in repo.targets.iter().filter(|t| t.text.contains(name)) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the header"));
            }
        } else {
            sel.full.push(format!("{f}: unknown conformance file"));
        }
        return;
    }
    if f.starts_with("csys/src/") {
        return csys_map(repo, f, sel);
    }
    let Some(c) = repo.crate_of(f) else {
        sel.full.push(format!("{f}: not a path the selection knows (run everything)"));
        return;
    };
    let (cname, rest) = (c.name.clone(), &f[c.dir.len() + 1..]);
    if let Some(inner) = rest.strip_prefix("src/") {
        if !inner.ends_with(".rs") {
            sel.full.push(format!("{f}: non-Rust file under src (a generator input or data table)"));
            return;
        }
        let parts: Vec<&str> = inner.split('/').collect();
        let name = if cname == "niji-boundary" && parts.len() >= 2 && parts[0] == "posix" {
            parts[1].trim_end_matches(".rs").to_string()
        } else {
            parts[0].trim_end_matches(".rs").to_string()
        };
        let root = parts.len() == 1 && (name == "lib" || name == "main");
        if sel.direct && !root {
            match repo.entry_change(f) {
                Some(entries) => sel.narrow_entries(repo, &cname, &name, f, &entries),
                None => sel.narrow_direct(repo, &cname, &name, f),
            }
        } else if !NARROW.contains(&cname.as_str()) || root {
            let why = if root { format!("{f}: crate root file (wide)") } else { format!("{f}: `{cname}` is shared infrastructure (wide)") };
            sel.wide(repo, &cname, &why);
        } else {
            sel.narrow(repo, &cname, &name, f);
        }
        return;
    }
    if let Some(inner) = rest.strip_prefix("tests/") {
        add(&mut sel.clippy, cname.clone(), &format!("{f} changed"));
        let parts: Vec<&str> = inner.split('/').collect();
        // A module file of an area binary is its own test set; the area's `main.rs` is all of them.
        let area = (cname == crate::products_area::PACKAGE && parts.len() == 2).then_some(parts[0]);
        let own = match area {
            Some(a) if parts[1] == "main.rs" => a,
            Some(_) => parts[1].trim_end_matches(".rs"),
            None if parts.len() == 1 => parts[0].trim_end_matches(".rs"),
            None => parts[0],
        };
        let users = support_users(repo, &cname, &parts, f);
        let namers = support_namers(repo, &c.dir, &cname, &parts, f).or_else(|| users.clone());
        let mut found = false;
        for t in repo.targets.iter().filter(|t| t.krate == cname) {
            if t.name == own {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f} changed"));
                found = true;
            }
            if parts.get(1) == Some(&"main.rs") && area.is_some_and(|a| crate::products_area::area_of(&t.name) == Some(a)) {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the area binary's root declares the module"));
                found = true;
            }
            if parts.len() > 1 && t.support.contains(parts[0]) {
                if let Some(n) = &namers {
                    if n.contains(&t.name) && users.is_some() {
                        let how = if t.uses.is_some() { "compiles the file (through `#[path]`, `mod` or `include!`)" } else { "names the directory and its includes cannot be followed" };
                        add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test {how}"));
                    } else if n.contains(&t.name) {
                        add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test names the file (or a file of `{}` that names it)", parts[0]));
                    }
                } else {
                    add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test names the directory `{}`", parts[0]));
                }
                found = true;
            }
            // Another target that includes the file (`#[path = "x.rs"] mod`, `include!`, `include_str!`).
            if parts.len() == 1 && t.name != own && t.text.lines().any(|l| l.contains(parts[0]) && ["#[path", "include!(", "include_str!(", "include_bytes!("].iter().any(|k| l.contains(k))) {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test names the file"));
            }
        }
        // A target of another crate that includes the file by a path through this crate's
        // directory (`#[path = "../../core/tests/support/verdict.rs"]` in niji-math's tests).
        let through = format!("{}/{rest}", c.dir.rsplit('/').next().unwrap_or(&c.dir));
        for t in repo.targets.iter().filter(|t| t.krate != cname) {
            if t.text.lines().any(|l| l.contains(&through) && ["#[path", "include!(", "include_str!(", "include_bytes!("].iter().any(|k| l.contains(k))) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test of `{}` includes the file by path", t.krate));
            } else if !f.ends_with(".rs") && names_path(&t.text[..t.own], f) {
                // An oracle program or script another crate's test runs by its path
                // (`build_pair("crates/core/tests/oracle/getopt_diff.c")` in niji-products).
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test of `{}` names the file by its path", t.krate));
            }
        }
        if !found {
            // A deleted or unknown test file: its crate's whole test set.
            for t in repo.targets.iter().filter(|t| t.krate == cname) {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: cannot place the file (all tests of the crate)"));
            }
        }
        return;
    }
    if rest.starts_with("examples/") || rest.starts_with("benches/") || rest.ends_with(".md") {
        add(&mut sel.clippy, cname.clone(), &format!("{f} changed"));
        if rest.starts_with("examples/") {
            match example_steps(repo, &c.dir, f) {
                Err(why) => sel.full.push(format!("{f}: {why}")),
                Ok(steps) => {
                    for (cmd, why) in steps {
                        sel.example_steps = true;
                        sel.xtask_cmds.insert(cmd.clone());
                        sel.notes.push(format!("{f}: {why} (`cargo xtask {cmd}` on fresh products)"));
                    }
                }
            }
        }
        return;
    }
    sel.full.push(format!("{f}: unknown file of crate `{cname}`"));
}

/// The gate steps that build and run the crate example a changed file `f` under
/// `<dir>/examples/` belongs to, read from what uses the file rather than from a list:
/// 1. the examples: `examples/<n>.rs` itself; for a file of a module directory `examples/<d>/`, every example that
///    declares `mod <d>;`; for another top-level file, every example that names it;
/// 2. the xtask sources (this command's own excepted) that name such an example: `"<n>"` (`cargo rustc --example
///    <n>`) or its path `examples/<n>.rs`;
/// 3. for each, the step `cargo xtask test` runs from that module (`t.time("<step>", || <module>::<fn>(...))` in
///    `xtask/src/main.rs`) and the command arm that runs the same function alone (`"<cmd>" => <module>::<fn>(`).
///
/// Returns (command, why) per step. Empty: no gate step uses the file (`cargo xtask bench` builds the bench examples
/// off the gate), and its crate's clippy covers it. `Err` (FULL): the file belongs to no example, or a gate step uses
/// it with no command that runs that step alone.
pub(super) fn example_steps(repo: &Repo, dir: &str, f: &str) -> Result<BTreeMap<String, String>, String> {
    let top = format!("{dir}/examples/");
    let rest = f.strip_prefix(&top).ok_or_else(|| format!("not under `{top}`"))?;
    let stem = |p: &str| p.rsplit('/').next().unwrap_or(p).trim_end_matches(".rs").to_string();
    let examples: Vec<String> = match rest.split_once('/') {
        None if rest.ends_with(".rs") => vec![stem(rest)],
        found => {
            let names = |t: &str| match found {
                Some((d, _)) => t.lines().map(str::trim).any(|l| l == format!("mod {d};") || l == format!("pub mod {d};")),
                None => t.contains(rest),
            };
            let users: Vec<String> = repo.examples.iter().filter(|(p, t)| p.starts_with(&top) && names(t)).map(|(p, _)| stem(p)).collect();
            if users.is_empty() {
                return Err(format!("no example of `{dir}` uses the file (cannot place it)"));
            }
            users
        }
    };
    let main = repo.xtask_texts.iter().find(|(p, _)| p == "xtask/src/main.rs").map_or("", |(_, t)| t.as_str());
    let mut steps = BTreeMap::new();
    for (p, text) in repo.xtask_texts.iter().filter(|(p, _)| xtask_module(p) != Some("affected")) {
        let Some(m) = xtask_module(p) else { continue };
        let Some(n) = examples.iter().find(|n| text.contains(&format!("\"{n}\"")) || text.contains(&format!("examples/{n}.rs"))) else { continue };
        for line in main.lines().filter(|l| l.contains("t.time(")) {
            let Some(call) = line.split(&format!("|| {m}::")).nth(1) else { continue };
            let func = call.split('(').next().unwrap_or_default();
            let step = line.split('"').nth(1).unwrap_or_default();
            let arm = format!("=> {m}::{func}(");
            let Some(cmd) = main.lines().find(|l| l.contains(&arm)).and_then(|l| l.trim().strip_prefix('"')).and_then(|l| l.split('"').next()) else {
                return Err(format!("the `{step}` step of `cargo xtask test` builds example `{n}` ({p}), but no `cargo xtask` command runs `{m}::{func}` alone"));
            };
            steps.insert(cmd.to_string(), format!("example `{n}` is built and run by the `{step}` step ({p})"));
        }
    }
    Ok(steps)
}

/// The targets of `krate` whose own source names a non-Rust file `parts` of a `tests/` support directory
/// (`oracle/aio_diff.c`), by file stem, or names a non-Rust file of that directory that names it (`aio_run.sh`).
/// `None` (every target naming the directory, as before) for a Rust file (reached through `mod`), a file a Rust file
/// of the directory names, or a file no target's own source names.
pub(super) fn support_namers(repo: &Repo, dir: &str, krate: &str, parts: &[&str], f: &str) -> Option<BTreeSet<String>> {
    if parts.len() < 2 || f.ends_with(".rs") {
        return None;
    }
    let stem = |p: &str| -> String {
        let file = p.rsplit('/').next().unwrap_or(p);
        file.split('.').next().unwrap_or(file).to_string()
    };
    let prefix = format!("{dir}/tests/{}/", parts[0]);
    let mut stems = BTreeSet::from([stem(f)]);
    let mut files = vec![f];
    for (p, t) in repo.support_texts.range(prefix.clone()..).take_while(|(p, _)| p.starts_with(&prefix)) {
        if p != f && t.contains(&stem(f)) {
            if p.ends_with(".rs") {
                return None;
            }
            stems.insert(stem(p));
            files.push(p.as_str());
        }
    }
    let namers: BTreeSet<String> = repo.targets.iter().filter(|t| t.krate == krate && t.support.contains(parts[0]) && stems.iter().any(|s| t.text[..t.own].contains(s.as_str()))).map(|t| t.name.clone()).collect();
    // A file (or a file naming it) that a target of another crate names by its full path (an area module of
    // niji-products, selected by the cross-crate rule) is placed: no in-crate namer then means no reader in this
    // crate, not "every target naming the directory".
    let elsewhere = || repo.targets.iter().any(|t| t.krate != krate && files.iter().any(|p| names_path(&t.text[..t.own], p)));
    (!namers.is_empty() || elsewhere()).then_some(namers)
}

/// The files of `cands` (the Rust files of a target's support directories, relative
/// paths) that a Rust source `text` brings into its test target, read per line outside `//` comments:
/// * a line that names a candidate's file name (`#[path = "support/oracle.rs"]`, `include!("x.rs")`, a path in a
///   string): that candidate;
/// * a module declaration without a path (`mod common;`, `pub mod kernel;`): every candidate named `<m>.rs` or
///   `<m>/mod.rs`, whichever directory it is in.
///
/// Both over-approximate (another directory's file of the same name, a name in a string read at run time): more
/// targets, never fewer. `None` when a line includes a file (`#[path`, `include!`, `include_str!`, `include_bytes!`)
/// without a string literal (a path this reading cannot see), or a module declaration names a support directory that
/// holds no `mod.rs`.
pub(super) fn support_edges<'c>(text: &str, cands: &[&'c str]) -> Option<Vec<&'c str>> {
    let mut out = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
        if ["#[path", "include!(", "include_str!(", "include_bytes!("].iter().any(|k| l.contains(k)) && !l.contains('"') {
            return None;
        }
        if l.contains(".rs") {
            out.extend(cands.iter().filter(|c| l.contains(c.rsplit('/').next().unwrap_or(c))));
        }
        let decl = ["pub(crate) mod ", "pub(super) mod ", "pub mod ", "mod "].iter().find_map(|k| l.strip_prefix(k));
        if let Some(m) = decl.and_then(|m| m.strip_suffix(';')).map(str::trim).filter(|m| is_ident(m)) {
            let (file, dir, sub) = (format!("/{m}.rs"), format!("/{m}/mod.rs"), format!("/{m}/"));
            let before = out.len();
            out.extend(cands.iter().filter(|c| c.ends_with(&file) || c.ends_with(&dir)));
            // A module named as a support directory that holds no `mod.rs`: what it brings in cannot be told.
            if out.len() == before && cands.iter().any(|c| c.contains(&sub)) {
                return None;
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

/// The targets of `krate` that compile a Rust file `f` of a `tests/` support directory
/// `parts[0]` (`Target::uses` holds it), with every target naming the directory whose `uses` cannot be told. `None`
/// (every target naming the directory) for a non-Rust file, or a file not in the tree that no target is
/// known to compile (deleted or renamed: a target may still include it by its old path).
///
/// A file in the tree (`Repo::support_rust`) that no target compiles selects only the targets whose `uses` cannot be
/// told (often none), so a helper like core's `support/verdict.rs` (included only by niji-math's tests via path)
/// does not pull in unrelated core targets. `uses` is read from the tree at selection time, so a target that starts
/// compiling the file is selected immediately.
pub(super) fn support_users(repo: &Repo, krate: &str, parts: &[&str], f: &str) -> Option<BTreeSet<String>> {
    if parts.len() < 2 || !f.ends_with(".rs") {
        return None;
    }
    let naming = || repo.targets.iter().filter(|t| t.krate == krate && t.support.contains(parts[0]));
    if !repo.support_rust.contains(f) && !naming().any(|t| t.uses.as_ref().is_some_and(|u| u.contains(f))) {
        return None;
    }
    Some(naming().filter(|t| t.uses.as_ref().is_none_or(|u| u.contains(f))).map(|t| t.name.clone()).collect())
}

/// The C entry points through which an oracle program prints the output its test compares.
pub(super) const ORACLE_OUTPUT: &[&str] = &["printf", "fprintf", "vprintf", "vfprintf", "dprintf", "puts", "fputs", "putchar", "fputc", "putc", "fwrite", "fflush"];

/// The first non-Rust file of `t`'s support directories that its own source names by stem, or of any
/// crate's that it names by full path (`"crates/core/tests/oracle/aio_diff.c"`: a niji-products area module), and that
/// calls one of `syms` (`name(`) (path, symbol).
pub(super) fn support_c_call<'a>(repo: &'a Repo, t: &Target, syms: &BTreeSet<&'a str>) -> Option<(&'a str, &'a str)> {
    let dir = &repo.crates.iter().find(|c| c.name == t.krate)?.dir;
    let own = &t.text[..t.own];
    let calls = |text: &str| syms.iter().find(|w| text.match_indices(&format!("{w}(")).any(|(i, _)| !text[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))).copied();
    for s in &t.support {
        let prefix = format!("{dir}/tests/{s}/");
        for (p, text) in repo.support_texts.range(prefix.clone()..).take_while(|(p, _)| p.starts_with(&prefix)) {
            let file = p.rsplit('/').next().unwrap_or(p);
            let stem = file.split('.').next().unwrap_or(file);
            if p.ends_with(".rs") || stem.is_empty() || !own.contains(stem) {
                continue;
            }
            if let Some(sym) = calls(text) {
                return Some((p.as_str(), sym));
            }
        }
    }
    for (i, _) in own.match_indices("\"crates/") {
        let named = own[i + 1..].split('"').next().unwrap_or_default();
        if let Some((p, text)) = repo.support_texts.get_key_value(named).filter(|(p, _)| !p.ends_with(".rs"))
            && let Some(sym) = calls(text)
        {
            return Some((p.as_str(), sym));
        }
    }
    None
}

/// The crate whose build script compiles `csys/` and links it (checked by a unit test).
pub(super) const CSYS_CRATE: &str = "niji-boundary";

/// An assembly source of csys: its symbols are followed to the Rust files (and conformance
/// programs) that use them, and each user is selected as if it had changed. FULL whenever the
/// file cannot be mapped: new or deleted, generated, a macro or include that can define symbols,
/// a symbol that may be part of the exported C ABI (not `niji_`), a symbol used by another
/// csys source, a link list, xtask, or a C header other than as a prototype, or no user at all.
/// Strip `/* ... */` and `// ...` comments from a C header diff line.
/// Returns `Some("")` for blank or pure-comment lines, `Some(code)` for code with comments removed,
/// or `None` when a partial multi-line comment is mixed with code on the same line.
fn strip_header_comments(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.starts_with("//") {
        return Some(String::new());
    }
    if let Some(after) = t.strip_prefix("*/") {
        return if after.trim().is_empty() { Some(String::new()) } else { None };
    }
    if t.starts_with('*') {
        return match t.find("*/") {
            Some(end) if !t[end + 2..].trim().is_empty() => None,
            _ => Some(String::new()),
        };
    }
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while !rest.is_empty() {
        let block = rest.find("/*");
        let line_c = rest.find("//");
        match (block, line_c) {
            (Some(b), Some(l)) if l < b => {
                out.push_str(&rest[..l]);
                break;
            }
            (None, Some(l)) => {
                out.push_str(&rest[..l]);
                break;
            }
            (Some(b), _) => {
                out.push_str(&rest[..b]);
                let after = &rest[b + 2..];
                match after.find("*/") {
                    Some(end) => {
                        out.push(' ');
                        rest = &after[end + 2..];
                    }
                    None => return if out.trim().is_empty() { Some(String::new()) } else { None },
                }
            }
            (None, None) => {
                out.push_str(rest);
                break;
            }
        }
    }
    let trimmed = out.trim();
    if trimmed.contains("*/") {
        return None;
    }
    Some(trimmed.to_string())
}

/// The `niji_*` function names whose one-line declarations are all that the diff changes in `file`. `None` when
/// any changed line is something else (a struct, a macro, a multi-line declaration, a type) or nothing is found:
/// a structural header change cannot be mapped to symbols.
pub(super) fn header_symbols(diff: &str, file: &str) -> Option<Vec<String>> {
    let mut inside = false;
    let mut out: BTreeSet<String> = BTreeSet::new();
    for l in diff.lines() {
        if l.starts_with("diff --git ") {
            inside = l.ends_with(&format!(" b/{file}"));
        } else if inside && !l.starts_with("+++") && !l.starts_with("---") && (l.starts_with('+') || l.starts_with('-')) {
            let cleaned = strip_header_comments(&l[1..])?;
            let t = cleaned.as_str();
            if t.is_empty() {
                continue;
            }
            let (head, _) = t.split_once('(')?;
            let name = head.trim_end().rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next()?;
            if !t.ends_with(';') || !name.starts_with("niji_") || t.contains('{') || head.starts_with('#') {
                return None;
            }
            out.insert(name.to_string());
        }
    }
    if out.is_empty() { None } else { Some(out.into_iter().collect()) }
}

/// A changed `csys/include/*.h` whose diff only adds, removes or edits one-line declarations of symbols
/// that csys assembly sources define is selected like those sources' symbols (their Rust and conformance users, the
/// tests naming the header), not FULL. `false` (the caller escalates) for anything it cannot map.
pub(super) fn header_map(repo: &Repo, f: &str, sel: &mut Selection) -> bool {
    let Some(symbols) = repo.hdr_diff.as_deref().and_then(|d| header_symbols(d, f)) else { return false };
    let mut users: BTreeSet<&str> = BTreeSet::new();
    for s in &symbols {
        let Some(refs) = repo.csys_refs.get(s) else { return false };
        for r in refs.iter().filter(|r| r.file != f) {
            if r.decl && (r.file.ends_with(".rs") || r.file.starts_with("csys/include/") || r.file.starts_with("include/")) {
                continue;
            }
            let rust = r.file.starts_with("crates/") && r.file.ends_with(".rs");
            let program = r.file.starts_with("conformance/c/") && r.file.ends_with(".c");
            if !(rust || program || r.file.starts_with("csys/src/") && r.file.ends_with(".S")) {
                return false;
            }
            if rust || program {
                users.insert(&r.file);
            }
        }
    }
    if users.is_empty() {
        return false;
    }
    sel.notes.push(format!("{f}: only declarations of {} changed; used by {}; each is selected as if it changed, plus K5", symbols.join(", "), users.iter().copied().collect::<Vec<_>>().join(", ")));
    add(&mut sel.clippy, CSYS_CRATE.to_string(), &format!("{f} changed (compiled by its build script)"));
    let file = f.rsplit('/').next().unwrap_or(f);
    for t in repo.targets.iter().filter(|t| t.text.contains(file)) {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the header"));
    }
    for u in users {
        csys_user(repo, f, u, &symbols, sel);
    }
    true
}

/// Direct tier only: the exported C-ABI symbols defined in `csys/src/machine/` whose
/// behaviour the machine tests pin, each with the test targets (crate `niji-boundary`) that call it. In the direct
/// tier a listed symbol selects these targets plus the conformance programs that name it instead of escalating to FULL
/// (rule 6); any other non-`niji_` symbol stays FULL, and `--tier full` / the wide tier are unchanged.
pub(super) const MACHINE_EXPORTS: &[(&str, &str, &[&str])] = &[
    ("once.S", "pthread_once", &["s22_threads_symbols"]),
    ("once.S", "__pthread_once", &["s22_threads_symbols"]),
    ("once.S", "call_once", &["s22_threads_symbols"]),
    ("vfork.S", "vfork", &["s18_processes_symbols"]),
    ("vfork.S", "__vfork", &["s18_processes_symbols"]),
    ("fold.S", "memmove", &["machine_scanners", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "memcpy", &["machine_scanners", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "mempcpy", &["small_copy", "s04_strings_symbols"]),
    ("fold.S", "__mempcpy", &["s04_strings_symbols"]),
    ("fold.S", "memset", &["machine_scanners", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "memcmp", &["machine_scanners", "scanner_races", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "bcmp", &["machine_scanners", "s04_strings_symbols"]),
    ("fold.S", "__memcmpeq", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "memchr", &["machine_scanners", "scanner_races", "s04_strings_symbols"]),
    ("scan.S", "strcmp", &["machine_scanners", "scanner_races", "s04_strings_symbols"]),
    ("scan.S", "rawmemchr", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strchr", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "index", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strchrnul", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strncmp", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strstr", &["strstr_find", "s04_strings_symbols"]),
    ("scan.S", "__rawmemchr", &["s04_strings_symbols"]),
    ("scan.S", "memrchr", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strcpy", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "__strcpy_chk", &["s04_strings_symbols"]),
    ("scan.S", "stpcpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpcpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpcpy_chk", &["s04_strings_symbols"]),
    ("scan.S", "strncpy", &["s04_strings_symbols"]),
    ("scan.S", "__strncpy_chk", &["s04_strings_symbols"]),
    ("scan.S", "stpncpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpncpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpncpy_chk", &["s04_strings_symbols"]),
];

/// Static check `machine-exports` (`cargo xtask static`): every exported (non-`niji_`) symbol that a file named in
/// `MACHINE_EXPORTS` defines must be listed there, mapped to existing `niji-boundary` targets that name it. One-sided on
/// purpose: an entry whose symbol the file does not define (yet) is allowed, so the map can land before or after the
/// branch that adds the export; the developer adding an export to a listed file gets this message in the same commit.
/// Files not in the list (setjmp.S, context.S, entry.S, ...) are not checked: their exports stay FULL by design.
fn load_support_dir(root: &Path, dp: &Path) -> Vec<(String, String)> {
    let mut all = Vec::new();
    crate::repo_cache::walk_ext(dp, &["rs", "c", "h"], &mut all);
    all.iter()
        .map(|f| {
            let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
            let t = crate::repo_cache::read_to_string(f).map(|s| s.to_string()).unwrap_or_default();
            (rel, t)
        })
        .collect()
}

fn boundary_support_uses(
    text: &str,
    support: &BTreeSet<String>,
    cache: &BTreeMap<String, Vec<(String, String)>>,
) -> Option<BTreeSet<String>> {
    let rust: Vec<&str> = support
        .iter()
        .flat_map(|d| cache[d].iter())
        .map(|(rel, _)| rel.as_str())
        .filter(|r| r.ends_with(".rs"))
        .collect();
    if rust.is_empty() {
        return None;
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut stack = support_edges(text, &rust)?;
    while let Some(next) = stack.pop() {
        if seen.insert(next) {
            let body = cache.values().flatten().find(|(rel, _)| rel == next).map_or("", |f| f.1.as_str());
            stack.extend(support_edges(body, &rust)?);
        }
    }
    Some(seen.into_iter().map(String::from).collect())
}

fn boundary_target_text(
    root: &Path,
    p: &Path,
    is_dir: bool,
    subdirs: &[(String, PathBuf)],
    support_cache: &mut BTreeMap<String, Vec<(String, String)>>,
) -> String {
    let mut text = if is_dir {
        let mut all = Vec::new();
        crate::repo_cache::walk_ext(p, &["rs", "c", "h"], &mut all);
        all.iter()
            .map(|f| crate::repo_cache::read_to_string(f).map(|s| s.to_string()).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        crate::repo_cache::read_to_string(p).map(|s| s.to_string()).unwrap_or_default()
    };
    let mut support = BTreeSet::new();
    let mut named = text.clone();
    for (d, dp) in subdirs {
        if *dp != *p && named.contains(d.as_str()) {
            support.insert(d.clone());
            let files = support_cache.entry(d.clone()).or_insert_with(|| load_support_dir(root, dp));
            for (_, t) in files.iter() {
                named.push('\n');
                named.push_str(t);
            }
        }
    }
    let uses = boundary_support_uses(&text, &support, support_cache);
    for d in &support {
        for (rel, t) in support_cache[d].iter() {
            if !rel.ends_with(".rs") || uses.as_ref().is_none_or(|u| u.contains(rel)) {
                text.push('\n');
                text.push_str(t);
            }
        }
    }
    text
}

fn boundary_target_idents(root: &Path, needed: &BTreeSet<&str>) -> BTreeMap<String, HashSet<String>> {
    let tdir = root.join("crates/boundary/tests");
    let Some(entries) = crate::repo_cache::read_dir_entries(&tdir) else {
        return BTreeMap::new();
    };
    let subdirs: Vec<(String, PathBuf)> = entries
        .iter()
        .filter(|(_, is_dir)| *is_dir)
        .map(|(p, _)| (p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.clone()))
        .collect();
    let mut support_cache: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (p, is_dir) in entries.iter() {
        let name = if *is_dir {
            if !p.join("main.rs").exists() {
                continue;
            }
            p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string()
        } else if p.extension().is_some_and(|e| e == "rs") {
            p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string()
        } else {
            continue;
        };
        if !needed.contains(name.as_str()) {
            continue;
        }
        let text = boundary_target_text(root, p, *is_dir, &subdirs, &mut support_cache);
        out.insert(name, ident_words(&text));
    }
    out
}

pub fn machine_exports_check(root: &Path) -> Result<(), String> {
    let files: BTreeSet<&str> = MACHINE_EXPORTS.iter().map(|(f, _, _)| *f).collect();
    let needed_targets: BTreeSet<&str> = MACHINE_EXPORTS.iter().flat_map(|(_, _, ts)| ts.iter().copied()).collect();
    let targets = boundary_target_idents(root, &needed_targets);
    let mut out = Vec::new();
    for file in files {
        let path = format!("csys/src/machine/{file}");
        let Ok(text) = crate::repo_cache::read_to_string(&root.join(&path)) else { continue };
        let Some(symbols) = csys_symbols(&path, &text) else {
            out.push(format!("{path}: its symbols cannot be read (see csys_symbols); MACHINE_EXPORTS cannot map it"));
            continue;
        };
        for s in symbols.iter().filter(|s| !s.starts_with("niji_")) {
            match MACHINE_EXPORTS.iter().find(|(f, x, _)| *f == file && x == s) {
                None => out.push(format!("{path} defines exported `{s}`, which MACHINE_EXPORTS (xtask/src/affected/reach.rs) lacks: add (\"{file}\", \"{s}\", &[<niji-boundary test targets that call it>]) in the same commit")),
                Some((_, _, [])) => out.push(format!("{path}: MACHINE_EXPORTS maps `{s}` to no test target")),
                Some((_, _, tgts)) => {
                    for t in tgts.iter() {
                        if !targets.get(*t).is_some_and(|ids| ids.contains(s.as_str())) {
                            out.push(format!("{path}: MACHINE_EXPORTS maps `{s}` to {t}, which does not exist in {CSYS_CRATE} or does not name `{s}`"));
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() { Ok(()) } else { Err(out.join("\n")) }
}

#[cfg(test)]
pub(super) fn machine_exports_problems(repo: &Repo) -> Option<Vec<String>> {
    let files: BTreeSet<&str> = MACHINE_EXPORTS.iter().map(|(f, _, _)| *f).collect();
    let mut out = Vec::new();
    for file in files {
        let path = format!("csys/src/machine/{file}");
        let Some(c) = repo.csys.get(&path) else { continue };
        let Some(symbols) = c.symbols.as_ref() else {
            out.push(format!("{path}: its symbols cannot be read (see csys_symbols); MACHINE_EXPORTS cannot map it"));
            continue;
        };
        for s in symbols.iter().filter(|s| !s.starts_with("niji_")) {
            match MACHINE_EXPORTS.iter().find(|(f, x, _)| *f == file && x == s) {
                None => out.push(format!("{path} defines exported `{s}`, which MACHINE_EXPORTS (xtask/src/affected/reach.rs) lacks: add (\"{file}\", \"{s}\", &[<niji-boundary test targets that call it>]) in the same commit")),
                Some((_, _, [])) => out.push(format!("{path}: MACHINE_EXPORTS maps `{s}` to no test target")),
                Some((_, _, targets)) => {
                    for t in targets.iter() {
                        let tgt = repo.targets.iter().find(|x| x.krate == CSYS_CRATE && x.name == *t);
                        if !tgt.is_some_and(|x| x.names_ident(s)) {
                            out.push(format!("{path}: MACHINE_EXPORTS maps `{s}` to {t}, which does not exist in {CSYS_CRATE} or does not name `{s}`"));
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// `cargo xtask machine-exports --list [<tree>]`: every exported (non-`niji_`) symbol any `csys/src/machine/*.S`
/// of the tree defines that `MACHINE_EXPORTS` does not map, one line each, `file symbol (listed file|unlisted file: FULL by design)`.
/// Same symbol reading and same map lookup as the `machine-exports` static check; informational (exit 0), runnable on any tree.
pub fn machine_exports_list(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    crate::repo_cache::walk_ext(&root.join("csys/src/machine"), &["S"], &mut files);
    let mut n = 0;
    for p in files {
        let path = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        let file = path.trim_start_matches("csys/src/machine/");
        let text = crate::repo_cache::read_to_string(&p).unwrap_or_default();
        let Some(symbols) = csys_symbols(&path, &text) else {
            println!("{file} (symbols unreadable statically: macro/include/.set; every export stays FULL)");
            continue;
        };
        let listed = MACHINE_EXPORTS.iter().any(|(f, _, _)| *f == file);
        for s in symbols.iter().filter(|s| !s.starts_with("niji_") && !MACHINE_EXPORTS.iter().any(|(f, x, _)| *f == file && x == s)) {
            n += 1;
            println!("{file} {s} ({} file)", if listed { "listed" } else { "unlisted" });
        }
    }
    println!("{n} exported symbol(s) not in MACHINE_EXPORTS");
    Ok(())
}

/// The fixed test targets of exported symbol `s` defined in `f` (`MACHINE_EXPORTS`); `None`: not listed (FULL).
pub(super) fn machine_export(f: &str, s: &str) -> Option<&'static [&'static str]> {
    let file = f.strip_prefix("csys/src/machine/")?;
    MACHINE_EXPORTS.iter().find(|(x, y, t)| *x == file && *y == s && !t.is_empty()).map(|(_, _, t)| *t)
}

/// xtask steps that name a csys symbol to find it in what they build and run
/// (`cargo xtask <command>`); a symbol named there selects the command (with the products), not FULL.
pub(super) const XTASK_ASM_STEPS: &[(&str, &str)] = &[("xtask/src/native_examples.rs", "native")];

/// The loader's test targets, (crate, name prefix): what reaches code linked into
/// ld.so only (`ld_names.S`) or used only by the loader (`tool.S`, through `crates/boundary/src/ld/`).
pub(super) const LOADER_TARGETS: &[(&str, &str)] = &[("niji-boundary", "dl_"), ("niji-boundary", "ld"), ("niji-ld", "dl"), ("niji-ld", "ld")];

/// An exported C symbol of `f` that `MACHINE_EXPORTS` does not list (direct tier):
/// the test targets that name it, the conformance programs that call it, and, when `spec/symbols.tsv` lists it, the
/// targets and programs of its spec section (the products tests reach an entry through its section, as
/// `narrow_direct` selects them for a Rust entry). `Err(symbol)` when nothing reaches one of them (the caller
/// escalates).
pub(super) fn abi_reach<'a>(repo: &Repo, f: &str, abi: &[&'a str], sel: &mut Selection) -> Result<(), &'a str> {
    for &s in abi {
        let sec = repo.abi_sections.get(s).copied();
        let mut n = 0;
        for t in &repo.targets {
            let why = if t.names_ident(s) {
                format!("{f}: the test names exported `{s}`")
            } else if let Some(x) = sec.filter(|x| t.sections.contains(x)) {
                format!("{f}: exported `{s}` is of spec section {x} (spec/symbols.tsv), which the test carries")
            } else {
                continue;
            };
            n += 1;
            add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &why);
        }
        let callers: BTreeSet<&str> = repo.csys_refs.get(s).into_iter().flatten().filter(|r| !r.decl && r.file.starts_with("conformance/c/") && r.file.ends_with(".c")).map(|r| r.file["conformance/c/".len()..].trim_end_matches(".c")).collect();
        for c in &repo.conf {
            let why = if callers.contains(c.name.as_str()) {
                format!("{f}: the program calls exported `{s}`")
            } else if let Some(x) = sec.filter(|x| c.sections.contains(x)) {
                format!("{f}: exported `{s}` is of spec section {x} (spec/symbols.tsv), which the program carries")
            } else {
                continue;
            };
            n += 1;
            add(&mut sel.conf, c.name.clone(), &why);
        }
        if n == 0 {
            return Err(s);
        }
    }
    sel.notes.push(format!("{f}: exported {} (not in MACHINE_EXPORTS): the tests and programs that name them or carry their spec section", abi.join(", ")));
    Ok(())
}

/// The test targets whose source names assembly file `f` (its file name) or one of
/// `names`.
pub(super) fn asm_namers(repo: &Repo, f: &str, names: &[String], sel: &mut Selection) {
    let file = f.rsplit('/').next().unwrap_or(f);
    for t in &repo.targets {
        let why = if t.text.contains(file) {
            format!("{f}: the test names the file")
        } else if let Some(w) = names.iter().find(|w| t.names_ident(w)) {
            format!("{f}: the test names `{w}`")
        } else {
            continue;
        };
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &why);
    }
}

/// Direct tier: a start object source (`csys/start/*.S`) or the owner shims
/// (`csys/owner/owner.S`): the test targets that name the file or its stem (`crti`, `gcrt1`: the products tests that
/// link them) and clippy of the crate whose build compiles csys; for the owner shims (linked into libc.so.6, which
/// the dynamic-link programs load) also every conformance program. A conformance program links `niji-crt1.o` or
/// `niji-rcrt1.o` alone (`conformance/run.sh`, `-nostdlib`; both from `machine/entry.S`), never a `csys/start`
/// object, so a start object is not selected for them; one no test names stays FULL. The wide and full tiers still
/// escalate.
pub(super) fn crt_map(repo: &Repo, f: &str, sel: &mut Selection) {
    if !sel.direct {
        return sel.full.push(format!("{f}: csys/ (the C layer under everything; only its assembly sources are mapped)"));
    }
    let file = f.rsplit('/').next().unwrap_or(f);
    let before = sel.tests.len();
    asm_namers(repo, f, &[file.trim_end_matches(".S").to_string()], sel);
    add(&mut sel.clippy, CSYS_CRATE.to_string(), &format!("{f} changed"));
    if f == crate::so::OWNER_SHIMS {
        sel.all_conf(repo, &format!("{f}: linked into libc.so.6, which the dynamic-link programs load"));
        sel.notes.push(format!("{f}: linked into libc.so.6 (owner shims): every conformance program and the tests naming it"));
    } else if sel.tests.len() == before {
        sel.full.push(format!("{f}: a start object no test names"));
    } else {
        sel.notes.push(format!("{f}: a start object, linked only by the tests naming it (conformance programs link niji-crt1.o or niji-rcrt1.o alone)"));
    }
}

pub(super) fn csys_map(repo: &Repo, f: &str, sel: &mut Selection) {
    csys_map_in(repo, f, sel, &mut BTreeSet::new());
}

/// `csys_map` for `f`; `seen` holds the machine files already mapped (a sibling `.S` naming `f`'s symbols is mapped as
/// if it changed, direct tier only).
pub(super) fn csys_map_in(repo: &Repo, f: &str, sel: &mut Selection, seen: &mut BTreeSet<String>) {
    seen.insert(f.to_string());
    let direct = sel.direct;
    let mut siblings: BTreeSet<&str> = BTreeSet::new();
    let full = |sel: &mut Selection, why: String| sel.full.push(format!("{f}: {why}"));
    let Some(cf) = repo.csys.get(f) else {
        return full(sel, "a csys file not in the tree (new or deleted): cannot map its symbols".into());
    };
    if cf.generated {
        return full(sel, "generated by `cargo xtask csys-gen` (its check runs in the full gate)".into());
    }
    let Some(symbols) = cf.symbols.as_ref().filter(|s| !s.is_empty()) else {
        // FULL stays (the train's), and the direct tier also selects the tests that name the
        // file or one of its `niji_` names, which the bounded set alone does not run.
        if direct {
            asm_namers(repo, f, &cf.labels, sel);
        }
        return full(sel, "a csys source whose symbols cannot be read statically (C, or a macro/include/.set)".into());
    };
    let mut users: BTreeSet<&str> = BTreeSet::new();
    let mut exported: Vec<(&str, &[&str])> = Vec::new();
    let mut abi: Vec<&str> = Vec::new();
    let mut steps: BTreeSet<&str> = BTreeSet::new();
    let mut layout: BTreeSet<&str> = BTreeSet::new();
    for s in symbols {
        if !s.starts_with("niji_") {
            match machine_export(f, s).filter(|_| sel.direct) {
                Some(t) => {
                    exported.push((s, t));
                    continue;
                }
                // An exported symbol `MACHINE_EXPORTS` does not list is reached
                // through the C ABI, by the tests and programs that name it and those of its spec section
                // (`abi_reach`); its word occurrences elsewhere (`read`, `close`) are not callers of this definition.
                None if direct => {
                    abi.push(s);
                    continue;
                }
                None => return full(sel, format!("defines `{s}`, which may be part of the exported C ABI")),
            }
        }
        for r in repo.csys_refs.get(s).into_iter().flatten().filter(|r| r.file != f) {
            let header = r.file.starts_with("csys/include/") || r.file.starts_with("include/");
            if r.decl && (r.file.ends_with(".rs") || header) {
                continue;
            }
            let rust = r.file.starts_with("crates/") && r.file.ends_with(".rs");
            let program = r.file.starts_with("conformance/c/") && r.file.ends_with(".c");
            let sibling = r.file.starts_with("csys/src/machine/") && r.file.ends_with(".S");
            // A static checker of the csys source names its symbols to find them; it runs in `cargo xtask static`
            // and `so`, which every gate runs, so it selects nothing more (D-X.34).
            if STATIC_CHECKERS.iter().any(|c| in_xtask_file(c, &r.file)) {
                continue;
            }
            if LAYOUT_CONSUMERS.contains(&r.file.as_str()) {
                layout.insert(&r.file);
                continue;
            }
            if sibling && direct && f.starts_with("csys/src/machine/") {
                siblings.insert(&r.file);
                continue;
            }
            // An xtask step that names the symbol (`native_examples.rs` finds
            // `niji_machine_barrier` in the built examples) is selected with its products; its Rust users still count.
            if let Some((_, cmd)) = XTASK_ASM_STEPS.iter().find(|(p, _)| *p == r.file).filter(|_| direct) {
                steps.insert(cmd);
                continue;
            }
            if !(rust || program) {
                return full(sel, format!("`{s}` is named by `{}` (not a Rust or conformance source)", r.file));
            }
            users.insert(&r.file);
        }
    }
    // A file the product build links into ld.so (xtask so names it) whose symbols no
    // source uses (`ld_names.S`: ld.so's own `strcmp`), or whose Rust users are all loader code
    // (`crates/boundary/src/ld/`, `tool.S`), is reached through the loader: its targets run (`LOADER_TARGETS`).
    let linked_into_ld = repo.xtask_texts.iter().any(|(p, t)| xtask_module(p) == Some("so") && t.contains(&format!("\"{f}\"")));
    let loader = direct && f.starts_with("csys/src/machine/") && ((users.is_empty() && linked_into_ld) || (!users.is_empty() && users.iter().all(|u| u.starts_with("crates/boundary/src/ld/"))));
    if users.is_empty() && exported.is_empty() && siblings.is_empty() && abi.is_empty() && steps.is_empty() && !loader {
        return full(sel, "no Rust or conformance source uses its symbols".into());
    }
    if !abi.is_empty()
        && let Err(s) = abi_reach(repo, f, &abi, sel) {
            return full(sel, format!("defines `{s}`, which may be part of the exported C ABI, and no test or conformance program names it nor carries its spec section"));
        }
    for cmd in &steps {
        sel.xtask_cmds.insert(cmd.to_string());
        sel.example_steps = true;
        sel.notes.push(format!("{f}: its symbols are named by the xtask step `cargo xtask {cmd}`, selected with the products it links against"));
    }
    if loader {
        for t in repo.targets.iter().filter(|t| LOADER_TARGETS.iter().any(|(k, p)| t.krate == *k && t.name.starts_with(p))) {
            add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: linked into ld.so; reached through the loader (LOADER_TARGETS)"));
        }
        sel.notes.push(format!("{f}: loader code (linked into ld.so by `cargo xtask so`, used by no source or only by crates/boundary/src/ld/): the loader targets"));
    }
    for (s, targets) in &exported {
        for t in targets.iter() {
            add(&mut sel.tests, (CSYS_CRATE.to_string(), t.to_string()), &format!("{f}: `{s}` is a listed machine export (TOOLS-21)"));
        }
        for r in repo.csys_refs.get(*s).into_iter().flatten().filter(|r| !r.decl && r.file.starts_with("conformance/c/") && r.file.ends_with(".c")) {
            let stem = r.file["conformance/c/".len()..].trim_end_matches(".c");
            add(&mut sel.conf, stem.to_string(), &format!("{f}: the program calls the listed machine export `{s}`"));
        }
    }
    if !exported.is_empty() {
        sel.notes.push(format!("{f}: listed machine exports ({}) select their fixed machine tests and calling conformance programs", exported.iter().map(|(s, _)| *s).collect::<Vec<_>>().join(", ")));
    }
    if !layout.is_empty() {
        sel.xtask_cmds.insert(LAYOUT_CHECK.to_string());
        sel.notes.push(format!("{f}: its symbols are named by the layout contracts ({}): `cargo xtask {LAYOUT_CHECK}` on the products (D-X.48)", layout.into_iter().collect::<Vec<_>>().join(", ")));
    }
    sel.notes.push(format!("{f}: its symbols ({}) are used by {}; each is selected as if it changed", symbols.join(", "), users.iter().copied().collect::<Vec<_>>().join(", ")));
    add(&mut sel.clippy, CSYS_CRATE.to_string(), &format!("{f} changed (compiled by its build script)"));
    let file = f.rsplit('/').next().unwrap_or(f);
    for t in repo.targets.iter().filter(|t| t.text.contains(file)) {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the file"));
    }
    for u in users {
        csys_user(repo, f, u, symbols, sel);
    }
    for s in siblings {
        if !seen.contains(s) {
            sel.notes.push(format!("{f}: its symbols are named by the machine file {s}, mapped as if it changed (TOOLS-21)"));
            csys_map_in(repo, s, sel, seen);
        }
    }
}

/// Whether a definition of function `w` in rustfmt-formatted `text` sits in a trait or a trait
/// impl block (an enclosing, less indented line starting `impl ... for` or `trait`).
pub(super) fn in_trait(text: &str, w: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    lines.iter().enumerate().filter(|(_, l)| l.contains(&format!("fn {w}(")) || l.contains(&format!("fn {w}<"))).any(|(i, l)| {
        let mut ind = indent(l);
        for m in lines[..i].iter().rev().filter(|m| !m.trim().is_empty()) {
            if indent(m) < ind {
                ind = indent(m);
                let t = m.trim_start().trim_start_matches("pub ").trim_start_matches("unsafe ");
                if (t.starts_with("impl") && t.contains(" for ")) || t.starts_with("trait ") {
                    return true;
                }
            }
        }
        false
    })
}

pub(super) fn is_word(text: &str, w: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|x| x == w)
}

/// A function span of a rustfmt-formatted source: name, first and last line, C entry point.
pub(super) type Span = (String, usize, usize, bool);

/// The functions of a rustfmt-formatted `text` that name one of `words`, closed over the other
/// functions of the same text that name those (a helper calling the user is affected too).
/// Spans follow indentation: a `fn` line to the first `}` line at its indentation. `None` when
/// unsure: an occurrence outside every function, a span that does not close, or an affected
/// function that is a C entry point (`extern "C"`, `no_mangle`, `export_name`, `export!`),
/// which C reaches without a Rust caller.
pub(super) fn affected_fns(text: &str, words: &[String]) -> Option<BTreeSet<String>> {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let fn_name = |l: &str| -> Option<String> {
        let t = l.trim_start();
        let i = t.find("fn ")?;
        if !t[..i].split_whitespace().all(|w| matches!(w, "pub" | "pub(crate)" | "pub(super)" | "const" | "unsafe" | "safe" | "async" | "extern" | "\"C\"" | "\"C-unwind\"")) {
            return None;
        }
        let name: String = t[i + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        (!name.is_empty()).then_some(name)
    };
    let mut spans: Vec<Span> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(name) = fn_name(l) else { continue };
        if l.trim_end().ends_with(';') {
            continue;
        }
        let ind = indent(l);
        let mut end = None;
        if l.trim_end().ends_with('}') && l.contains('{') {
            end = Some(i);
        } else {
            for (k, m) in lines.iter().enumerate().skip(i + 1) {
                if m.trim().is_empty() {
                    continue;
                }
                if indent(m) < ind {
                    return None;
                }
                if indent(m) == ind && m.trim_start().starts_with('}') {
                    end = Some(k);
                    break;
                }
            }
        }
        let end = end?;
        let attrs = lines[..i].iter().rev().take_while(|a| a.trim_start().starts_with("#[") || a.trim_start().starts_with("///")).any(|a| a.contains("no_mangle") || a.contains("export_name"));
        spans.push((name, i, end, attrs || l.contains("extern \"C") || l.contains("export!")));
    }
    let mut affected: BTreeSet<String> = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        if l.trim_start().starts_with("//") || !words.iter().any(|w| is_word(l, w)) {
            continue;
        }
        let around: Vec<&Span> = spans.iter().filter(|s| s.1 <= i && i <= s.2).collect();
        if around.is_empty() {
            return None;
        }
        affected.extend(around.iter().map(|s| s.0.clone()));
    }
    loop {
        let before = affected.len();
        for s in &spans {
            if !affected.contains(&s.0) && lines[s.1..=s.2].iter().any(|l| !l.trim_start().starts_with("//") && affected.iter().any(|w| is_word(l, w))) {
                affected.insert(s.0.clone());
            }
        }
        if affected.len() == before {
            break;
        }
    }
    if spans.iter().any(|s| s.3 && affected.contains(&s.0)) || affected.iter().any(|w| text.lines().any(|l| l.contains("export!") && is_word(l, w))) {
        return None;
    }
    Some(affected)
}

/// A Rust user `u` of the csys symbols of `f`. In a helper module (no spec section) of a
/// narrowed crate the users are followed at function granularity: the functions that call the
/// symbols (closed within the module), then every module and test that names one of those
/// functions, each module selected as if it changed. Anything else, or when unsure: `u` as if
/// it changed (rules 4 and 5).
pub(super) fn csys_user(repo: &Repo, f: &str, u: &str, symbols: &[String], sel: &mut Selection) {
    let fallback = |sel: &mut Selection, why: &str| {
        sel.notes.push(format!("{f}: {u} followed as a changed file ({why})"));
        sel.product_tests(repo, u);
        classify_path(repo, u, sel);
    };
    let Some(c) = repo.crate_of(u) else { return fallback(sel, "not in a crate") };
    let Some(inner) = u[c.dir.len() + 1..].strip_prefix("src/") else { return fallback(sel, "not under src") };
    let name = inner.split('/').next().unwrap_or(inner).trim_end_matches(".rs");
    if !NARROW.contains(&c.name.as_str()) || (c.name == "niji-boundary" && name == "posix") {
        return fallback(sel, "not a helper module of a narrowed crate");
    }
    let Some(node) = repo.nodes.iter().find(|n| n.krate == c.name && n.name == name && !n.root && n.section.is_none()) else {
        return fallback(sel, "a crate root or not a module");
    };
    let Some(fns) = affected_fns(&node.text, symbols) else { return fallback(sel, "its functions could not be delimited, or one is a C entry point") };
    let fn_list: Vec<String> = fns.into_iter().collect();
    // A trait method (`impl T for X`, or a default body in `trait T`) is called through the
    // trait without naming this module, which neither the module graph nor a name search sees.
    if let Some(w) = fn_list.iter().find(|w| in_trait(&node.text, w)) {
        // Direct tier: map the module as if it changed, matching the selection an edit of
        // the method's own body gets (`sys.rs` for `Machine::cpuid`); the wide tier still escalates.
        if sel.direct {
            return fallback(sel, &format!("`{w}` uses its symbols and is a trait method, reached through the trait: the selection an edit of its body gets"));
        }
        sel.full.push(format!("{f}: {u}: `{w}` uses its symbols and is a trait method (reached through the trait, not by name)"));
        return;
    }
    for root in repo.nodes.iter().filter(|r| r.root && r.krate == node.krate) {
        if root.reexports.iter().any(|st| st.contains(&node.name) || fn_list.iter().any(|w| st.contains(w))) {
            return fallback(sel, "re-exported at its crate root");
        }
    }
    // Another crate can call only a `pub` function (not `pub(crate)` or private); a macro body
    // (`macro_rules!`) expands in its users' crates, so one in the module counts as public.
    let public = node.text.contains("macro_rules!") || node.text.lines().map(str::trim_start).any(|l| l.starts_with("pub ") && fn_list.iter().any(|w| l.contains(&format!("fn {w}(")) || l.contains(&format!("fn {w}<"))));
    // A caller names the module (as the module graph sees it: `sys::`, or a word of a `use`)
    // and one of the functions.
    let names_module = |x: &Node| x.refs.contains(&(Some(node.krate.clone()), node.name.clone())) || (x.krate == node.krate && x.refs.contains(&(None, node.name.clone())));
    let callers: Vec<&Node> = repo.nodes.iter().filter(|x| !(x.krate == node.krate && x.name == node.name) && (x.krate == node.krate || (public && repo.may_use(&x.krate, &node.krate))) && names_module(x) && fn_list.iter().any(|w| x.names_ident(w))).collect();
    let tests: Vec<&Target> = repo.targets.iter().filter(|t| repo.may_use(&t.krate, &node.krate) && fn_list.iter().any(|w| t.names_ident(w))).collect();
    if fn_list.is_empty() || (callers.is_empty() && tests.is_empty()) {
        return fallback(sel, "no module names its affected functions");
    }
    sel.notes.push(format!("{f}: in {u} the functions {} use its symbols; followed into {}", fn_list.join(", "), callers.iter().map(|x| format!("{}::{}", x.krate, x.name)).collect::<Vec<_>>().join(", ")));
    add(&mut sel.libs, node.krate.clone(), &format!("{f}: unit tests of {u}"));
    for t in tests {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names a function of {u} that uses it"));
    }
    for x in callers {
        let why = format!("{f} (via {}::{})", node.name, x.name);
        if x.root || !NARROW.contains(&x.krate.as_str()) {
            sel.wide(repo, &x.krate, &why);
        } else {
            sel.narrow(repo, &x.krate, &x.name, &why);
        }
    }
}
