//! `cargo xtask headers-gen [--check]`: libniji's C headers (plan/headers.md section 2.4, SL-HEADERS-S05).
//!
//! Inputs: the templates `headers/<path>.h.in` (structure, include guards, libniji-written function-like
//! macros), the feature levels `headers/levels.tsv` (what `features.h` computes in each probed
//! configuration of `spec/abi/ftm-configs.tsv`), the reserved-name policy `headers/reserved.tsv`, and the
//! `spec/abi` tables. Output: `libc-include/<path>`, committed, first line `@generated`. It is a root of
//! its own, not `include/`: tools and tests compile against the build host's headers with `-I include`
//! for `<niji/native.h>`, and libniji's libc headers there would shadow the host's (SL-HEADERS-S05-4).
//! `cargo xtask so` stages both trees into `target/niji/include`.
//!
//! Template markers (one per line unless noted; the decision record of SL-HEADERS-S05 holds the format):
//! * `@@generated`: the `@generated` banner.
//! * `@@emit`: every name `visibility.tsv` assigns to this header, from the tables, each under its
//!   condition, except names the template owns and reserved names `headers/reserved.tsv` omits.
//! * `@@if NAME`: `#if <condition>` with the condition of NAME in this header; the template owns NAME.
//! * `@@owns A B ...`: the template owns these names too (it defines them itself under an `@@if`).
//!   `KIND:NAME` owns only the row of that kind (`struct:statx`: the structure, not the function of that name).
//! * `@@owns-macro A B ...`: the template defines these macros itself; their function rows are still emitted.
//! * `@@value(NAME)` (inline): the C literal of NAME from `macros.tsv`.
//! * `@@addr(NAME)` (inline): the integer value of the pointer constant NAME, a bare literal for a cast (D-X.204).
//! * `@@when NAME [KIND]`: `#if` with the condition of NAME, which the template does not own (KIND: of its
//!   visibility.tsv row of that kind, e.g. `function`; default the first row).
//! * `@@enum TAG [plain]`: `enum TAG` from enumerators.tsv, its enumerators this header lists also self-naming macros
//!   (`plain`: no macros, where the reference's header defines none).
//! * `@@hidden-member MEMBER NAME...`: where an aggregate's member MEMBER is a structure whose tag this header shows
//!   in fewer configurations than the aggregate, the member is spelled, outside the tag's condition, as the scalar
//!   members of that structure named NAME... in order (same offsets and sizes): `struct stat`'s `st_atim` is
//!   `st_atime` and `__st_atimensec` where `struct timespec` belongs to the program (C 7.1.3).
//! * `@@place NAME` ... `@@end`: the lines between (markers included) define macro NAME, which the template writes
//!   itself; the generator moves them to NAME's place in the reference's order of definition (`spec/abi/
//!   macro-order.tsv`) among the macros `@@emit` writes, as `cc -E -dD` shows it (HEADERS-STAGE2-GAPS-S).
//! * `@@fragments` (at most once): the fragments `headers/<path>.h.d/*.frag`, in file-name order, their text in
//!   place of this line before any other marker is read, so a fragment holds markers too (`@@owns`, `@@if`, ...).
//!   A header family that stories add to is one fragment each: adding a family adds a file (HEADERS-FRAGMENTS).
//!   A `.d` directory needs the marker in its template, and holds only `.frag` files.
//!
//! Markers and inputs of one slice only (`@@intc`, `@@syscalls`, ...) live in that slice's module,
//! `headers/slices/<slice>.rs` (a [`Slice`]), which `xtask/build.rs` finds by listing the directory, and the headers
//! of each slice are listed in `headers/slices/<slice>.tsv`: a slice adds files and edits no list or function here
//! (SL-HEADERS-REGISTRY; plan/headers.md section 4, "Adding a slice").
//!
//! A condition is searched over the levels: the smallest disjunction of terms (a level test or the
//! conjunction of two) true in exactly the configurations `visibility.tsv` lists, ignoring the
//! configurations the header rejects and those where the name is already visible without any header.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

mod aggregates;
mod cond;
mod datamodel;
mod enums;
mod functions;
mod objects;
mod rows;
mod typedefs;
mod types;
mod values;
pub(crate) use cond::*;
use types::*;

mod tables;
mod emit;
mod files;
/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("reserved-decisions", reserved_decisions),
];

#[cfg(test)]
mod tests;

pub(crate) use self::tables::*;
use self::emit::*;
pub(crate) use self::files::*;

const TEMPLATES: &str = "headers";
const OUT: &str = "libc-include";
const LEVELS: &str = "headers/levels.tsv";
const RESERVED: &str = "headers/reserved.tsv";
/// Who provides a declared function libc does not export (rulings #6714, #6715).
const PROVIDERS: &str = "headers/providers.tsv";
/// One table per slice, `<slice>.tsv`: the headers the slice ships, one row each (columns `header`, `p1`, `uapi`;
/// spec/tools/header_check.py reads the other columns).
const SLICE_TABLES: &str = "headers/slices";
/// Function-pointer structure members: the spelling of the type layouts.tsv records only as `fn(...) *`.
const FNMEMBERS: &str = "headers/fnmembers.tsv";
/// Function parameters declared in the array form of an array typedef where prototypes.tsv spells the pointer.
const ARRAYPARAMS: &str = "headers/arrayparams.tsv";
/// A macro's value in one header where the reference's differs from the name's macros.tsv row.
pub(crate) const MACRO_VALUES: &str = "spec/abi/macro-values.tsv";
/// A macro's replacement text where the reference's spelling matters beyond its value (a kernel header's own text).
const MACRO_SPELLINGS: &str = "spec/abi/macro-spellings.tsv";
/// Integer macros spelled as a cast of their literal, which `#if` rejects as the reference's (D-X.204).
const MACRO_CASTS: &str = "spec/abi/macro-casts.tsv";
/// The ILP32 width of each `long` macro whose x86-64 value is wider than 32 bits (D-X.290).
const MACRO_MODELS: &str = "spec/abi/macro-models.tsv";
/// Macros a header defines together under one `#ifndef` of the first (HEADERS-LSEEK-AND-SYSCALL-NAMES).
const MACRO_GROUPS: &str = "headers/macro-groups.tsv";
/// Structure tags the reference defines inside another aggregate's definition.
const NESTED_TAGS: &str = "headers/nested-tags.tsv";
/// Structure tags a kernel UAPI header defines only while a macro is undefined (D-X.263).
const KERNEL_GUARDS: &str = "headers/kernel-guards.tsv";
/// The order in which the reference's header, alone, defines its macros (`cc -E -dD`; HEADERS-STAGE2-GAPS-S).
const MACRO_ORDER: &str = "spec/abi/macro-order.tsv";
const BANNER: &str = "/* @generated by `cargo xtask headers-gen` from headers/ and spec/abi. Do not edit. */";

type Rows = Vec<BTreeMap<String, String>>;

fn tsv(root: &Path, rel: &str) -> Result<Rows, String> {
    let text = fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
    let head: Vec<&str> = lines.next().ok_or(format!("{rel}: empty"))?.split('\t').collect();
    Ok(lines.map(|l| head.iter().zip(l.split('\t')).map(|(h, v)| (h.to_string(), v.to_string())).collect()).collect())
}

/// The slice modules (`headers/slices/*.rs`), listed by `xtask/build.rs`.
mod slices {
    include!(concat!(env!("OUT_DIR"), "/header_slices.rs"));
}

pub(crate) fn generate(root: &Path) -> Result<Generated, String> {
    let t = load(root)?;
    let mut inline = Vec::new();
    for (_, s) in slices::ALL {
        for i in s.inline {
            inline.push((i.token, (i.value)(root)?));
        }
    }
    let mut out = Vec::new();
    let names = templates(root)?;
    let mut errors = registry_problems();
    errors.extend(layout_order_problems(&t.layouts));
    errors.extend(slice_table_problems(root, &names)?);
    let mut texts = BTreeMap::new();
    for h in &names {
        texts.insert(h.clone(), template_text(root, h)?);
    }
    for (h, text) in &texts {
        errors.extend(cxx_linkage_problems(h, text));
    }
    errors.extend(orphan_fragment_dirs(root, &names)?);
    // `#include <x>` of another template, at any depth: x's names are not emitted again.
    // An include right after `@@when` or an `#if` line is conditional (its names stay emitted here, under this header's own conditions).
    let includes = |text: &str| unconditional_includes(text, |x| texts.contains_key(x));
    for h in names {
        let text = texts[&h].clone();
        let mut seen = BTreeSet::new();
        let mut stack = includes(&text);
        while let Some(x) = stack.pop() {
            if x != h && seen.insert(x.clone()) {
                stack.extend(includes(&texts[&x]));
            }
        }
        // A name is covered by the included headers only in the configurations where one of them shows it (and
        // `is_covered` asks only for the ones that matter for this header's own row): when this header shows it in
        // more (utmp.h has `fd_set` in strict ISO modes, <sys/types.h> only in the BSD set), the header declares
        // it itself.
        let mut covered: BTreeMap<(String, String), u64> = BTreeMap::new();
        for r in seen.iter().flat_map(|x| t.header_rows(x)) {
            *covered.entry((r["name"].clone(), r["kind"].clone())).or_insert(0) |= mask_of(&t.lv, &r["configs"]).unwrap_or(u64::MAX);
        }
        let mut owned = BTreeSet::new();
        let mut owned_macros = BTreeSet::new();
        let mut hidden_members = BTreeMap::new();
        for l in text.lines() {
            if let Some((m, names)) = l.strip_prefix("@@hidden-member ").and_then(|r| r.split_whitespace().collect::<Vec<_>>().split_first().map(|(m, n)| (m.to_string(), n.iter().map(|x| x.to_string()).collect::<Vec<_>>()))) {
                hidden_members.insert(m, names);
            }
            if let Some(rest) = l.strip_prefix("@@owns-macro ") {
                owned_macros.extend(rest.split_whitespace().map(String::from));
            }
            if let Some(rest) = l.strip_prefix("@@if ").or_else(|| l.strip_prefix("@@owns ")) {
                owned.extend(rest.split_whitespace().map(String::from));
            }
            if let Some(n) = l.trim_start().strip_prefix('#').map(str::trim_start).and_then(|l| l.strip_prefix("define ")).and_then(|l| l.split(|c: char| !(c.is_alphanumeric() || c == '_')).next()) {
                // A macro that names its own enumerator (enum-macros.tsv: `#define XATTR_CREATE XATTR_CREATE`) spells
                // no value.
                let names_itself = t.enum_macros.get(n).is_some_and(|(e, _)| e == n) && l.split_whitespace().last() == Some(n) && l.split_whitespace().filter(|w| *w == n).count() == 2;
                if t.macros.contains_key(n) && !l.contains("@@") && !names_itself {
                    errors.push(format!("headers/{h}.in defines {n}, which macros.tsv owns: use @@value({n})"));
                }
            }
        }
        let renamed = rename_targets(&text);
        let mut g = Gen { root, t: &t, header: h.clone(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered, owned_macros, hidden_members, renamed, marks: Vec::new(), blocks: Vec::new() };
        let guards = g.guards();
        owned.extend(guards.iter().map(|(n, _)| n.clone()));
        let mut guard_at = None;
        let mut place: Option<(String, usize)> = None;
        for l in text.lines() {
            let mut words = l.split_whitespace();
            if let Some(m) = words.next().and_then(slice_marker) {
                (m.run)(&mut g, &words.collect::<Vec<_>>());
                continue;
            }
            match l.split_whitespace().next() {
                Some("@@generated") => g.out.push(BANNER.into()),
                Some("@@emit") => g.emit(&owned),
                Some("@@owns") | Some("@@owns-macro") | Some("@@hidden-member") => {}
                // `@@place NAME` ... `@@end`: the lines between are NAME's definition, which [`Gen::place_blocks`] moves to
                // NAME's place in the reference's order among the macros `@@emit` writes (HEADERS-STAGE2-GAPS-S).
                Some("@@place") => match (&place, l.split_whitespace().nth(1)) {
                    (None, Some(n)) => place = Some((n.to_string(), g.out.len())),
                    _ => g.errors.push(format!("headers/{h}.in: {l}: a @@place needs one name and no open @@place")),
                },
                Some("@@end") => match place.take() {
                    Some((n, from)) => g.blocks.push((n, from, g.out.len())),
                    None => g.errors.push(format!("headers/{h}.in: @@end without @@place")),
                },
                Some("@@null") => {
                    // `@@null NAME`: the definition of a `null` macros.tsv row, spelled per language.
                    let n = l.split_whitespace().nth(1).unwrap_or("");
                    match g.t.macros.get(n) {
                        Some((ty, v)) if ty == "null" => match values::null_lines(n, v) {
                            Ok(lines) => g.out.extend(lines),
                            Err(e) => g.errors.push(format!("{}: {n}: {e}", g.header)),
                        },
                        _ => g.errors.push(format!("headers/{h}.in: @@null {n}: no macros.tsv row of type null")),
                    }
                }
                Some("@@enum") => g.enumeration(&l.split_whitespace().skip(1).collect::<Vec<_>>()),
                Some("@@if") | Some("@@when") => {
                    let n = l.split_whitespace().nth(1).unwrap_or("");
                    // An optional third word names the row's kind (`@@when fwrite_unlocked function`): the condition of
                    // that row, not of the first row of the name (a macro row only the -O2 probes show).
                    let c = g.cond(n, l.split_whitespace().nth(2));
                    g.out.push(format!("#if {c}"));
                }
                _ => {
                    let mut line = inline.iter().fold(l.to_string(), |s, (token, value)| s.replace(token, value)).replace(" /* @@computed */", "").replace(" /* @@ */", "");
                    while let Some(i) = line.find("@@attrs(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 8..end].to_string();
                        let v = t.attrs.get(&n).cloned().unwrap_or_else(|| {
                            errors.push(format!("headers/{h}.in: @@attrs({n}): no row in diagattrs.tsv"));
                            String::new()
                        });
                        line.replace_range(i..=end.min(line.len() - 1), v.trim_start());
                    }
                    while let Some(i) = line.find("@@value(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 8..end].to_string();
                        let v = g.value(&n);
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    // `@@spelling(NAME)`: NAME's macro-spellings.tsv text, for a template that writes NAME's definition.
                    while let Some(i) = line.find("@@spelling(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 11..end].to_string();
                        let v = t.spellings.get(&n).cloned().unwrap_or_else(|| {
                            errors.push(format!("headers/{h}.in: @@spelling({n}): no row in {MACRO_SPELLINGS}"));
                            String::new()
                        });
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    // `@@addr(NAME)`: the integer value of the pointer constant NAME as a bare literal (`-1`), for the
                    // template's own cast to a one-word typedef: `((locale_t) -1)` reads as arithmetic in `#if`, as the
                    // reference's form does (D-X.204); `@@value` spells the parenthesized `((T) (-1L))`, which `#if` rejects.
                    while let Some(i) = line.find("@@addr(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 7..end].to_string();
                        let v = match g.macro_row(&n).map(|(_, v)| v.clone()) {
                            Some(v) if v.parse::<i64>().is_ok() => v,
                            _ => {
                                g.errors.push(format!("@@addr({n}): no integer macros.tsv value"));
                                String::new()
                            }
                        };
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    // `@@init(NAME)`: the brace initializer of the initializers.tsv row NAME.
                    while let Some(i) = line.find("@@init(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 7..end].to_string();
                        let v = g.init(&n);
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    let own_guard = guard_at.is_none() && line.trim_start().strip_prefix('#').is_some_and(|d| d.trim_start().starts_with("define __NIJI_H_"));
                    g.out.push(line);
                    if own_guard {
                        guard_at = Some(g.out.len());
                    }
                }
            }
        }
        if let Some((n, _)) = place {
            g.errors.push(format!("headers/{h}.in: @@place {n} has no @@end"));
        }
        g.place_blocks();
        if !g.out.iter().any(|l| l == BANNER) {
            g.errors.push(format!("headers/{h}.in has no @@generated line"));
        }
        // The reference's include-guard names of this header, beside libniji's own guard (a template without one,
        // assert.h, after the banner).
        let at = guard_at.unwrap_or_else(|| g.out.iter().position(|l| l == BANNER).map_or(0, |i| i + 1));
        g.out.splice(at..at, guards.into_iter().map(|(_, l)| l));
        errors.extend(g.errors);
        out.push((h, values::floatn_guards(g.out).join("\n") + "\n"));
    }
    Ok((out, errors))
}

/// `--out DIR` writes the generated headers below DIR and nothing else (no `libc-include/`, no orphan removal, no
/// abi-gen): a test or a P2 run can probe the headers the templates make now without touching the tree.
pub fn run_args(root: &Path, args: &[String]) -> Result<(), String> {
    let check = args.iter().any(|a| a == "--check");
    if let Some(i) = args.iter().position(|a| a == "--rows") {
        let dir = args.get(i + 1).ok_or("headers-gen: --rows needs a directory")?;
        return rows::run(root, Path::new(dir));
    }
    match args.iter().position(|a| a == "--out") {
        None => run(root, check),
        Some(_) if check => Err("headers-gen: --out and --check do not go together".into()),
        Some(i) => {
            let dir = args.get(i + 1).ok_or("headers-gen: --out needs a directory")?;
            let files = generated(root)?;
            for (h, text) in &files {
                let p = Path::new(dir).join(h);
                fs::create_dir_all(p.parent().ok_or("no parent")?).map_err(|e| format!("{}: {e}", p.display()))?;
                fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            println!("headers-gen: wrote {} headers below {dir}", files.len());
            Ok(())
        }
    }
}

fn generated(root: &Path) -> Result<Vec<(String, String)>, String> {
    let (files, errors) = generate(root)?;
    if !errors.is_empty() {
        for e in &errors {
            eprintln!("headers-gen: {e}");
        }
        return Err(format!("headers-gen: {} problems", errors.len()));
    }
    Ok(files)
}

pub fn run(root: &Path, check: bool) -> Result<(), String> {
    let files = generated(root)?;
    let mut stale = Vec::new();
    for (h, text) in &files {
        let p = root.join(OUT).join(h);
        if check {
            if fs::read_to_string(&p).ok().as_deref() != Some(text.as_str()) {
                stale.push(h.clone());
            }
        } else {
            fs::create_dir_all(p.parent().ok_or("no parent")?).map_err(|e| e.to_string())?;
            fs::write(&p, text).map_err(|e| e.to_string())?;
        }
    }
    // A file under OUT that no template produces (a removed template's output, a hand-added header)
    // would still be staged and shadow nothing it should: --check refuses it, a write removes it.
    let made: BTreeSet<&str> = files.iter().map(|(h, _)| h.as_str()).collect();
    for orphan in files_below(&root.join(OUT))?.into_iter().filter(|f| !made.contains(f.as_str())) {
        if check {
            stale.push(format!("{orphan} (no template)"));
        } else {
            fs::remove_file(root.join(OUT).join(&orphan)).map_err(|e| format!("{OUT}/{orphan}: {e}"))?;
        }
    }
    if !stale.is_empty() {
        return Err(format!("headers-gen: stale under {OUT}/: {} (run `cargo xtask headers-gen`)", stale.join(" ")));
    }
    println!("headers-gen: {} {} headers", if check { "ok," } else { "wrote" }, files.len());
    if !check {
        // HEADERS-ABI-REGEN: spec/abi/layouts.tsv also feeds abi-gen (`niji_abi::layout` and the Appendix C layout
        // tests, whose `abi_*` names `cargo xtask stubs` checks). A struct row added for a header and written out
        // here alone left those stale, red only in the landing gate (four header slices on 11-17). One command now
        // leaves the headers, the layouts and their tests consistent; abi-gen writes only files whose text changed.
        // `--check` stays headers-only: `abi-gen --check` is its own gate step.
        crate::abi::run(root, false).map_err(|e| format!("headers-gen: abi-gen (spec/abi/layouts.tsv feeds both): {e}"))?;
    }
    Ok(())
}
