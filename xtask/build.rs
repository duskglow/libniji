//! Writes two module lists into `$OUT_DIR`, so a module adds itself by adding its file: no shared list of modules
//! to edit, and two branches that each add one touch no common line.
//!
//! - `header_slices.rs`, for `headers.rs` (plan/headers.md section 4, "Adding a slice"): one `#[path] mod <slice>;`
//!   per `src/headers/slices/<slice>.rs` (sorted by name, not directory order) and `ALL`, each module's `SLICE` with
//!   its name.
//! - `xtask_modules.rs`, for `main.rs`: every module of the binary, one per `src/<m>.rs` and `src/<m>/mod.rs`
//!   (sorted by name), and `STATIC_CHECKS`, the `STATIC_CHECKS` list of each module that declares one (the checks
//!   of `cargo xtask static`).
//! - `xtask_commands.rs`, for `main.rs`: `COMMANDS`, every command its dispatch (`match cmd`) names, read from the
//!   string-literal patterns of the arms. The list and the dispatch are one source: an arm removed or renamed drops or
//!   renames its command here, and every table that names a command is checked against `COMMANDS`.
#![allow(clippy::disallowed_methods)] // a host tool: S8 governs the library crates only
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

// The product cache key's scan (D-X.1006), shared with the binary: `crate::rustlex` resolves here too.
#[allow(dead_code)]
#[path = "src/rustlex.rs"]
mod rustlex;
#[path = "src/product_key.rs"]
mod product_key;

/// The one form of a module's check list, at the start of a line of `src/<m>.rs` or `src/<m>/mod.rs`.
const CHECKS_DECL: &str = "pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[";

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    println!("cargo:rerun-if-changed=build.rs");
    header_slices(&manifest.join("src/headers/slices"), &out);
    modules(&manifest.join("src"), &out);
    commands(&manifest.join("src/main.rs"), &out);
    product_key_lines(&manifest, &out);
}

/// `product_key.rs`, for `so_cache.rs`: `KEY_LINES`, the product cache key's lines of the sources `cargo xtask so`
/// runs (`src/product_key.rs`), and `BUILT_MODULES`, the modules they cover. Taken from the files this build
/// compiles, so the key always matches the code that runs: every file of the key is declared to cargo (`watch`), so
/// an edit to any of them reruns this script. A source the scan cannot follow fails the build.
fn product_key_lines(manifest: &Path, out: &Path) {
    let key = product_key::key_lines(manifest, out).unwrap_or_else(|e| panic!("the product cache key (src/product_key.rs): {e}"));
    for w in &key.watch {
        println!("cargo:rerun-if-changed={}", manifest.join(w).display());
    }
    let mut text = String::from("// Written by xtask/build.rs from the sources `cargo xtask so` runs (src/product_key.rs).\n");
    text.push_str("/// The product cache key's lines of the product-build sources of xtask and the crates it links.\n");
    text.push_str("pub(crate) const KEY_LINES: &[&str] = &[\n");
    for l in &key.lines {
        text.push_str(&format!("    {l:?},\n"));
    }
    text.push_str("];\n/// The modules `KEY_LINES` covers.\npub(crate) const BUILT_MODULES: &[&str] = &[\n");
    for m in &key.closure.modules {
        text.push_str(&format!("    {m:?},\n"));
    }
    text.push_str("];\n");
    for (m, from) in &key.closure.why {
        text.push_str(&format!("// {m} <- {from}\n"));
    }
    write_if_changed(&out.join("product_key.rs"), &text);
}

/// The line that opens `main.rs`'s dispatch, and the one that closes it; its arms start one level in (8 spaces).
const DISPATCH_OPEN: &str = "    let result = match cmd {";
const DISPATCH_CLOSE: &str = "    };";
const ARM_INDENT: &str = "        ";

/// The command names of one dispatch arm line: `"a" =>`, `"a" if ...` or `"a" | "b" =>` give `a` (and `b`).
/// A line one level in that opens an arm in any other form panics: a command is never silently left out.
fn arm_commands(line: &str) -> Vec<String> {
    let form = "an arm names its commands as string literals: `\"c\" =>`, `\"c\" if ...` or `\"a\" | \"b\" =>`";
    let mut names = Vec::new();
    let mut rest = line;
    loop {
        let open = rest.strip_prefix('"').unwrap_or_else(|| panic!("src/main.rs dispatch: `{line}`: {form}"));
        let (name, after) = open.split_once('"').unwrap_or_else(|| panic!("src/main.rs dispatch: `{line}`: {form}"));
        assert!(!name.is_empty() && !name.contains(['\\', ' ', '\t']), "src/main.rs dispatch: `{line}`: a command is one word");
        names.push(name.to_string());
        if let Some(next) = after.strip_prefix(" | ") {
            rest = next;
        } else if after.starts_with(" =>") || after.starts_with(" if ") {
            return names;
        } else {
            panic!("src/main.rs dispatch: `{line}`: {form}");
        }
    }
}

/// `COMMANDS`: the commands `main.rs` dispatches (the string patterns of its `match cmd` arms), sorted and unique.
fn commands(main: &Path, out: &Path) {
    let text = fs::read_to_string(main).unwrap_or_else(|e| panic!("{}: {e}", main.display()));
    let lines: Vec<&str> = text.lines().collect();
    let opens: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| **l == DISPATCH_OPEN).map(|(i, _)| i).collect();
    assert!(opens.len() == 1, "src/main.rs: `{DISPATCH_OPEN}` opens the dispatch exactly once, found {}", opens.len());
    let mut names: Vec<String> = Vec::new();
    let mut closed = false;
    for l in &lines[opens[0] + 1..] {
        if *l == DISPATCH_CLOSE {
            closed = true;
            break;
        }
        let Some(arm) = l.strip_prefix(ARM_INDENT).filter(|a| !a.starts_with(' ')) else { continue };
        // Not an arm's start: the close of a multi-line arm's body, a comment, or `_` (no listed command reaches it).
        if arm.trim().is_empty() || arm.starts_with('}') || arm.starts_with("//") || arm.starts_with("_ ") {
            continue;
        }
        names.extend(arm_commands(arm));
    }
    assert!(closed, "src/main.rs: the dispatch opened by `{DISPATCH_OPEN}` closes with a line `{DISPATCH_CLOSE}`");
    assert!(!names.is_empty(), "src/main.rs: the dispatch names no command");
    names.sort();
    names.dedup();
    let mut s = String::from("// Written by xtask/build.rs from the arms of main.rs's dispatch (`match cmd`).\n");
    s.push_str("/// Every command `cargo xtask <c>` dispatches, sorted: read from the dispatch's own arms, so it names no command\n");
    s.push_str("/// without an arm. Every table that names a command is checked against it ([`is_command`]).\n");
    s.push_str("pub(crate) const COMMANDS: &[&str] = &[\n");
    for c in &names {
        s.push_str(&format!("    {c:?},\n"));
    }
    s.push_str("];\n");
    write_if_changed(&out.join("xtask_commands.rs"), &s);
}

fn is_ident(n: &str) -> bool {
    n.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn write_if_changed(dst: &Path, text: &str) {
    if fs::read_to_string(dst).ok().as_deref() != Some(text) {
        fs::write(dst, text).unwrap_or_else(|e| panic!("{}: {e}", dst.display()));
    }
}

fn read_dir(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

fn header_slices(dir: &Path, out: &Path) {
    // A directory: cargo reruns this script when any file below it is added, removed or changed.
    println!("cargo:rerun-if-changed={}", dir.display());
    let names: Vec<String> = read_dir(dir).iter().filter_map(|p| p.file_name()?.to_str()?.strip_suffix(".rs").map(String::from)).collect();
    let mut text = String::from("// Written by xtask/build.rs from the file names of xtask/src/headers/slices/.\n");
    for n in &names {
        assert!(is_ident(n), "xtask/src/headers/slices/{n}.rs: a slice module is named [a-z][a-z0-9_]*.rs");
        text.push_str(&format!("#[path = {:?}]\nmod {n};\n", dir.join(format!("{n}.rs"))));
    }
    text.push_str("/// Every slice module's additions to the generator, with the module's name, in name order.\n");
    text.push_str("pub(super) const ALL: &[(&str, &super::Slice)] = &[\n");
    for n in &names {
        text.push_str(&format!("    ({n:?}, &{n}::SLICE),\n"));
    }
    text.push_str("];\n");
    write_if_changed(&out.join("header_slices.rs"), &text);
}

/// The modules of `src` (a file `<m>.rs` other than `main.rs`, or a directory `<m>/` with `mod.rs`; a directory
/// beside `<m>.rs` holds that module's children) and, for each, whether it declares its static checks. Panics on a
/// declaration of `STATIC_CHECKS` in any other form or file, so a check list is never silently left out.
fn scan_modules(src: &Path) -> Vec<(String, bool)> {
    let mut mods = Vec::new();
    for p in read_dir(src) {
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(String::from) else { continue };
        let (m, file) = if p.is_dir() && p.join("mod.rs").is_file() {
            (name, p.join("mod.rs"))
        } else if let Some(m) = name.strip_suffix(".rs").filter(|m| *m != "main" && p.is_file()) {
            (m.to_string(), p.clone())
        } else {
            continue;
        };
        assert!(is_ident(&m), "{}: an xtask module is named [a-z][a-z0-9_]*", p.display());
        let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let decls = text.lines().filter(|l| *l == CHECKS_DECL).count();
        assert!(decls <= 1, "{}: `STATIC_CHECKS` declared {decls} times", file.display());
        mods.push((m, decls == 1));
    }
    let mut files = Vec::new();
    all_rs(src, &mut files);
    for f in files.iter().filter(|f| f.file_name().is_none_or(|n| n != "main.rs")) {
        let top = f.parent() == Some(src) || (f.parent().and_then(Path::parent) == Some(src) && f.file_name().is_some_and(|n| n == "mod.rs"));
        let text = fs::read_to_string(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        for l in text.lines().filter(|l| l.contains("const STATIC_CHECKS") || l.contains("static STATIC_CHECKS")) {
            assert!(top && l == CHECKS_DECL, "{}: `{}`: a module declares its static checks only as `{CHECKS_DECL}` at the start of a line of src/<m>.rs or src/<m>/mod.rs, where build.rs collects them", f.display(), l.trim());
        }
    }
    mods
}

fn all_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    for p in read_dir(dir) {
        if p.is_dir() {
            all_rs(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

fn modules(src: &Path, out: &Path) {
    // A directory: cargo reruns this script when any file below it is added, removed or changed.
    println!("cargo:rerun-if-changed={}", src.display());
    let mods = scan_modules(src);
    let mut text = String::from("// Written by xtask/build.rs from the module files of xtask/src/.\n");
    text.push_str("/// The modules of xtask, one per file.\n");
    text.push_str(&format!("#[path = {:?}]\nmod modules {{\n", src));
    for (m, _) in &mods {
        text.push_str(&format!("    pub(crate) mod {m};\n"));
    }
    text.push_str("}\n// Each module by its name at the root, as `crate::<m>`; some are named only by a sibling (`super::<m>`).\n#[allow(unused_imports)]\nuse modules::{\n");
    for (m, _) in &mods {
        text.push_str(&format!("    {m},\n"));
    }
    text.push_str("};\n/// Each module's `STATIC_CHECKS` (the checks of `cargo xtask static`), in module name order.\n");
    text.push_str("const STATIC_CHECKS: &[&[(&str, StaticCheck)]] = &[\n");
    let with: Vec<&str> = mods.iter().filter(|(_, c)| *c).map(|(m, _)| m.as_str()).collect();
    for m in &with {
        text.push_str(&format!("    {m}::STATIC_CHECKS,\n"));
    }
    text.push_str("];\n/// The modules `STATIC_CHECKS` collects, for the form test.\n#[cfg(test)]\nconst MODULES_WITH_CHECKS: &[&str] = &[\n");
    for m in &with {
        text.push_str(&format!("    {m:?},\n"));
    }
    text.push_str("];\n");
    write_if_changed(&out.join("xtask_modules.rs"), &text);
}
