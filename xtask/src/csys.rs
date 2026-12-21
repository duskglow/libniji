//! `cargo xtask csys-gen [--check]`: generate the C syscall layer's class-*sys* wrappers and
//! their Rust declarations from `csys/syscalls.tsv` (rule K5: header and declarations cannot
//! drift, because both come from one table).
//!
//! Generated files:
//! * `csys/include/niji_sysnr.h`  syscall numbers, copied from the Linux UAPI
//!   `asm/unistd_64.h` (normative reference, OD-2) for the calls in the table;
//! * `csys/include/niji_sys.h`    wrapper declarations;
//! * `csys/src/sys/<area>.c`        one single-statement wrapper per call;
//! * `crates/boundary/src/ffi_sys.rs`  the matching foreign declarations (`safe` only for pure queries).
//!
//! With `--check`, nothing is written; the command fails if any file would change.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::rustlex::{self, Kind, Tok};

mod veneer;

/// Pure, zero-precondition query syscalls declared `safe fn` in generated `ffi_sys*.rs`.
/// None takes a pointer, address, file descriptor, or state-mutating flag.
const SAFE_SYSCALLS: &[&str] = &[
    "getegid",
    "geteuid",
    "getgid",
    "getpgid",
    "getpgrp",
    "getpid",
    "getppid",
    "getpriority",
    "getsid",
    "gettid",
    "getuid",
    "sched_get_priority_max",
    "sched_get_priority_min",
    "sched_getscheduler",
    "sched_yield",
    "umask",
];

const UAPI: &str = "/usr/include/x86_64-linux-gnu/asm/unistd_64.h";
/// The kernel's generic table, which aarch64 uses (ARCH-SYSCALLS, ledger A-3).
const UAPI_GENERIC: &str = "/usr/include/asm-generic/unistd.h";
/// The switches arm64's UAPI `asm/unistd.h` defines before it includes the generic table
/// (kernel 6.8). Checked against `arch/arm64/include/uapi/asm/unistd.h` when a kernel header
/// tree is installed under /usr/src.
const AARCH64_WANT: &[&str] = &[
    "__ARCH_WANT_RENAMEAT", "__ARCH_WANT_NEW_STAT", "__ARCH_WANT_SET_GET_RLIMIT",
    "__ARCH_WANT_TIME32_SYSCALLS", "__ARCH_WANT_SYS_CLONE3", "__ARCH_WANT_MEMFD_SECRET",
];

/// The table's optional fifth column: how a call exists on aarch64.
#[derive(Debug, PartialEq)]
enum Generic {
    /// `=` (or no column): the same kernel name is in the generic table.
    Same,
    /// `=backwards`: present, with the CONFIG_CLONE_BACKWARDS argument order
    /// (flags, newsp, parent_tid, tls, child_tid); only `clone` uses it.
    Backwards,
    /// `none:<call>`: no number on aarch64; the wrapper is built on `<call>` (a call of the table).
    /// `none:-`: no number and no replacement (x86-only; its export follows the reference, RL-8).
    Absent(Option<String>),
}

struct Call {
    name: String,
    nr: String,
    area: String,
    args: Vec<char>,
    aarch64: Generic,
}

fn generic_column(f: Option<&str>) -> Option<Generic> {
    match f {
        None | Some("=") => Some(Generic::Same),
        Some("=backwards") => Some(Generic::Backwards),
        Some("none:-") => Some(Generic::Absent(None)),
        Some(s) => s.strip_prefix("none:").filter(|r| !r.is_empty()).map(|r| Generic::Absent(Some(r.to_string()))),
    }
}

fn table(root: &Path) -> Result<Vec<Call>, String> {
    let text = fs::read_to_string(root.join("csys/syscalls.tsv")).map_err(|e| format!("syscalls.tsv: {e}"))?;
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 && f.len() != 5 {
            return Err(format!("syscalls.tsv:{}: expected 4 or 5 columns", n + 1));
        }
        let aarch64 = generic_column(f.get(4).copied())
            .ok_or_else(|| format!("syscalls.tsv:{}: bad aarch64 column `{}` (=, =backwards, none:<call> or none:-)", n + 1, f[4]))?;
        let args: Vec<char> = if f[3] == "-" { Vec::new() } else { f[3].chars().collect() };
        // `*` as the kernel name: the call number is the first argument (`syscall()`, D-24.5).
        let max = if f[1] == "*" { 7 } else { 6 };
        if args.len() > max || args.iter().any(|c| !"icp".contains(*c)) || (f[1] == "*" && args.first() != Some(&'i')) {
            return Err(format!("syscalls.tsv:{}: bad argument kinds `{}`", n + 1, f[3]));
        }
        out.push(Call { name: f[0].into(), nr: f[1].into(), area: f[2].into(), args, aarch64 });
    }
    Ok(out)
}

fn c_type(k: char) -> &'static str {
    match k { 'c' => "const void *", 'p' => "void *", _ => "long" }
}

fn rust_type(k: char) -> &'static str {
    match k { 'c' => "*const c_void", 'p' => "*mut c_void", _ => "i64" }
}

fn c_params(c: &Call) -> String {
    if c.args.is_empty() {
        return "void".into();
    }
    c.args.iter().enumerate().map(|(i, k)| {
        let t = c_type(*k);
        if t.ends_with('*') { format!("{t}a{i}") } else { format!("{t} a{i}") }
    }).collect::<Vec<_>>().join(", ")
}

fn render(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let calls = table(root)?;
    let uapi = fs::read_to_string(UAPI).map_err(|e| format!("{UAPI}: {e} (install linux-libc-dev)"))?;
    let mut numbers = BTreeMap::new();
    for line in uapi.lines() {
        let mut w = line.split_whitespace();
        if let (Some("#define"), Some(name), Some(val)) = (w.next(), w.next(), w.next())
            && let Some(n) = name.strip_prefix("__NR_")
                && let Ok(v) = val.parse::<u32>() {
                    numbers.insert(n.to_string(), v);
                }
    }
    let mut files = BTreeMap::new();
    let banner = "/* @generated by `cargo xtask csys-gen` from csys/syscalls.tsv. Do not edit. */\n";

    let mut nr = format!("{banner}/* System-call numbers, x86_64 (Linux UAPI asm/unistd_64.h). */\n#ifndef NIJI_SYSNR_H\n#define NIJI_SYSNR_H\n\n");
    let mut seen = std::collections::BTreeSet::new();
    // The same numbers for Rust: the cancellation window (D-22.11) makes a system call by number.
    let mut rs = String::from("// @generated by `cargo xtask csys-gen` from csys/syscalls.tsv. Do not edit.\n//! System-call numbers, x86_64 (Linux UAPI asm/unistd_64.h), for the calls of the table.\n#![allow(dead_code, missing_docs)]\n\n");
    for c in calls.iter().filter(|c| c.nr != "*") {
        if seen.insert(c.nr.clone()) {
            let v = numbers.get(&c.nr).ok_or(format!("{} is not in {UAPI}", c.nr))?;
            let _ = writeln!(nr, "#define NIJI_NR_{} {v}", c.nr);
            let _ = writeln!(rs, "pub(crate) const {}: i64 = {v};", c.nr.to_uppercase());
        }
    }
    nr.push_str("\n#endif\n");
    files.insert("csys/include/niji_sysnr.h".to_string(), nr);
    files.insert("crates/boundary/src/nr.rs".to_string(), rs);

    let mut decl = format!("{banner}/* Class sys: one wrapper per system call; each returns the raw kernel result. */\n#ifndef NIJI_SYS_H\n#define NIJI_SYS_H\n\n");
    let mut by_area: BTreeMap<&str, Vec<&Call>> = BTreeMap::new();
    for c in &calls {
        by_area.entry(c.area.as_str()).or_default().push(c);
    }
    for (area, list) in &by_area {
        let _ = writeln!(decl, "/* {area} */");
        for c in list {
            let _ = writeln!(decl, "long niji_sys_{}({});", c.name, c_params(c));
        }
        decl.push('\n');
        let mut src = format!("{banner}/* Class sys, area `{area}` (spec Appendix A.1). */\n#include \"niji_csys.h\"\n#include \"niji_sysnr.h\"\n#include \"niji_raw.h\"\n");
        for c in list {
            let args: String = c.args.iter().enumerate().map(|(i, k)| if *k == 'i' { format!(", a{i}") } else { format!(", (long)a{i}") }).collect();
            if c.nr == "*" {
                // The number is a0; the remaining arguments follow it.
                let rest = args.strip_prefix(", a0").unwrap_or(&args);
                let _ = write!(src, "\nlong niji_sys_{}({})\n{{\n    return niji_raw{}(a0{rest});\n}}\n", c.name, c_params(c), c.args.len() - 1);
            } else {
                let _ = write!(src, "\nlong niji_sys_{}({})\n{{\n    return niji_raw{}(NIJI_NR_{}{args});\n}}\n", c.name, c_params(c), c.args.len(), c.nr);
            }
        }
        // The six veneer areas are written by `veneer` (COLD-REWRITE-W-far-08); the rest still by the loop above.
        let src = if veneer::AREAS.contains(area) { veneer::unit(area, list) } else { src };
        files.insert(format!("csys/src/sys/{area}.c"), src);
    }
    decl.push_str("#endif\n");
    files.insert("csys/include/niji_sys.h".to_string(), decl);

    let rs_header = |what: &str| {
        format!(
            "// @generated by `cargo xtask csys-gen` from csys/syscalls.tsv. Do not edit.\n\
//! Category *extern*: {what}\n\
//!\n\
//! Every item is `pub(crate)`. Only pure, zero-precondition query syscalls are declared\n\
//! `safe`; all other syscalls are `unsafe` and must be called inside audited `unsafe` blocks\n\
//! in `crate::sys::CSys` and `crate::raw`. Each returns the raw kernel result: a value, or `-errno`.\n\
//!\n\
//! A wrapper may go unused: the blocking calls that can be cancellation points are made by\n\
//! number (`crate::sys`, D-22.11), and the table lists every call the spec names.\n\n\
#![allow(dead_code)]\n\n\
use core::ffi::c_void;\n\n\
// UNSAFE(extern): Rust cannot call the C syscall layer without declaring its functions. The\n\
// signatures below are generated from the same table as the C definitions (rule K5).\n\
#[allow(unsafe_code)]\n\
unsafe extern \"C\" {{\n"
        )
    };
    let mut rs = rs_header("declarations of the C layer's class-*sys* wrappers.");
    let mut rs_a64 = rs_header("declarations of the C layer's class-*sys* wrappers, aarch64 (not built yet: ledger A-6).");
    for c in &calls {
        let params = c.args.iter().enumerate().map(|(i, k)| format!("a{i}: {}", rust_type(*k))).collect::<Vec<_>>().join(", ");
        let is_safe = SAFE_SYSCALLS.contains(&c.name.as_str());
        if is_safe && c.args.iter().any(|k| *k != 'i') {
            return Err(format!("SAFE_SYSCALLS entry `{}` takes a pointer argument", c.name));
        }
        let qual = if is_safe { "safe " } else { "" };
        let line = format!("    pub(crate) {qual}fn niji_sys_{}({params}) -> i64;\n", c.name);
        rs.push_str(&line);
        if c.aarch64 != Generic::Absent(None) {
            rs_a64.push_str(&line);
        }
    }
    rs.push_str("}\n");
    rs_a64.push_str("}\n");
    files.insert("crates/boundary/src/ffi_sys.rs".to_string(), rs);
    files.insert("crates/boundary/src/ffi_sys_aarch64.rs".to_string(), rs_a64);
    let generic = fs::read_to_string(UAPI_GENERIC).map_err(|e| format!("{UAPI_GENERIC}: {e} (install linux-libc-dev)"))?;
    let numbers = generic_numbers(&generic, AARCH64_WANT, 64)?;
    check_arm64_tree(&calls)?;
    aarch64_numbers(&calls, &numbers, &mut files)?;
    Ok(files)
}

/// `niji_sysnr.h` and `nr.rs` for aarch64. Every call of the table must have a number in the
/// generic table or be marked absent (`none:`), and a call marked absent must have no number.
fn aarch64_numbers(calls: &[Call], numbers: &BTreeMap<String, u32>, files: &mut BTreeMap<String, String>) -> Result<(), String> {
    let banner = "/* @generated by `cargo xtask csys-gen` from csys/syscalls.tsv. Do not edit. */\n";
    let what = "aarch64 (Linux UAPI asm-generic/unistd.h with arm64's __ARCH_WANT_* switches)";
    let mut nr = format!("{banner}/* System-call numbers, {what}. Not built yet (ledger A-6). */\n#ifndef NIJI_SYSNR_H\n#define NIJI_SYSNR_H\n\n");
    let mut rs = format!("// @generated by `cargo xtask csys-gen` from csys/syscalls.tsv. Do not edit.\n//! System-call numbers, {what}, for the calls of the table. Not built yet (ledger A-6).\n#![allow(dead_code, missing_docs)]\n\n");
    let mut absent = String::new();
    let mut problems = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let kernel: BTreeMap<&str, &Call> = calls.iter().map(|c| (c.nr.as_str(), c)).collect();
    for c in calls.iter().filter(|c| c.nr != "*") {
        match (&c.aarch64, numbers.get(&c.nr)) {
            (Generic::Absent(r), None) => {
                if let Some(r) = r
                    && (!kernel.contains_key(r.as_str()) || !numbers.contains_key(r)) {
                        problems.push(format!("{}: replacement `{r}` is not a call of the table with an aarch64 number", c.name));
                    }
                let how = r.as_ref().map_or("x86-only, no wrapper".to_string(), |r| format!("niji_sys_{} is built on {r}", c.name));
                let _ = writeln!(absent, "/* {}: absent ({how}). */", c.nr);
                let _ = writeln!(rs, "// {}: absent ({how}).", c.nr.to_uppercase());
            }
            (Generic::Absent(_), Some(v)) => problems.push(format!("{}: marked absent, but {UAPI_GENERIC} gives __NR_{} = {v}", c.name, c.nr)),
            (_, None) => problems.push(format!("{}: __NR_{} is not in {UAPI_GENERIC} for aarch64 (mark it none:<replacement> or none:-)", c.name, c.nr)),
            (_, Some(v)) => {
                if seen.insert(c.nr.clone()) {
                    let _ = writeln!(nr, "#define NIJI_NR_{} {v}", c.nr);
                    let _ = writeln!(rs, "pub(crate) const {}: i64 = {v};", c.nr.to_uppercase());
                }
            }
        }
        if c.aarch64 == Generic::Backwards && c.nr != "clone" {
            problems.push(format!("{}: =backwards is only for clone", c.name));
        }
    }
    if !problems.is_empty() {
        return Err(format!("syscalls.tsv aarch64 column:\n  {}", problems.join("\n  ")));
    }
    let backwards = calls.iter().any(|c| c.aarch64 == Generic::Backwards);
    nr.push('\n');
    nr.push_str(&absent);
    if backwards {
        nr.push_str("\n/* clone takes (flags, newsp, parent_tid, tls, child_tid) here (CONFIG_CLONE_BACKWARDS). */\n#define NIJI_CLONE_BACKWARDS 1\n");
        rs.push_str("/// clone takes (flags, newsp, parent_tid, tls, child_tid) here (CONFIG_CLONE_BACKWARDS).\npub(crate) const CLONE_BACKWARDS: bool = true;\n");
    }
    nr.push_str("\n#endif\n");
    files.insert("csys/include/aarch64/niji_sysnr.h".to_string(), nr);
    files.insert("crates/boundary/src/nr_aarch64.rs".to_string(), rs);
    Ok(())
}

/// With a kernel header tree under /usr/src (kernel source, allowed): arm64's `__ARCH_WANT_*`
/// switches must equal [`AARCH64_WANT`], and its Kconfig selects CLONE_BACKWARDS exactly when the
/// table marks clone `=backwards`. Without a tree the constants stand as written.
fn check_arm64_tree(calls: &[Call]) -> Result<(), String> {
    let Ok(rd) = fs::read_dir("/usr/src") else { return Ok(()) };
    let mut trees: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.join("arch/arm64/include/uapi/asm/unistd.h").is_file()).collect();
    trees.sort();
    let Some(tree) = trees.last() else { return Ok(()) };
    let uapi = fs::read_to_string(tree.join("arch/arm64/include/uapi/asm/unistd.h")).map_err(|e| e.to_string())?;
    let mut want: Vec<&str> = uapi.lines().filter_map(|l| l.strip_prefix("#define ")).map(str::trim).filter(|w| w.starts_with("__ARCH_WANT_")).collect();
    let mut expect = AARCH64_WANT.to_vec();
    want.sort_unstable();
    expect.sort_unstable();
    if want != expect {
        return Err(format!("{}: arm64 defines {want:?}, csys.rs AARCH64_WANT has {expect:?}", tree.display()));
    }
    let kconfig = fs::read_to_string(tree.join("arch/arm64/Kconfig")).map_err(|e| e.to_string())?;
    let selects = kconfig.lines().any(|l| l.trim() == "select CLONE_BACKWARDS");
    let marked = calls.iter().any(|c| c.nr == "clone" && c.aarch64 == Generic::Backwards);
    if selects != marked {
        return Err(format!("{}: arm64 Kconfig CLONE_BACKWARDS is {selects}, syscalls.tsv clone =backwards is {marked}", tree.display()));
    }
    Ok(())
}

/// The `__NR_<name>` numbers of the kernel's generic table as an architecture with the switches
/// `defined` and `__BITS_PER_LONG == bits` sees them. Values naming another macro
/// (`__NR3264_fcntl`) are resolved; a condition this reader does not understand is an error.
fn generic_numbers(text: &str, defined: &[&str], bits: u32) -> Result<BTreeMap<String, u32>, String> {
    struct Branch { taken: bool, now: bool }
    let mut stack: Vec<Branch> = Vec::new();
    let mut local = std::collections::BTreeSet::new();
    let mut raw: BTreeMap<String, String> = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let Some(d) = line.trim_start().strip_prefix('#') else { continue };
        let d = d.split("/*").next().unwrap_or("").trim();
        let (word, rest) = d.split_once(char::is_whitespace).map_or((d, ""), |(w, r)| (w, r.trim()));
        let active = stack.iter().all(|b| b.now);
        let is_def = |name: &str| defined.contains(&name) || local.contains(name);
        let at = |e: String| format!("{UAPI_GENERIC}:{}: {e}", n + 1);
        match word {
            "if" | "ifdef" | "ifndef" => {
                let v = match word {
                    "ifdef" => is_def(rest),
                    "ifndef" => !is_def(rest),
                    _ => condition(rest, &is_def, bits).map_err(at)?,
                };
                stack.push(Branch { taken: v, now: v });
            }
            "elif" => {
                let v = condition(rest, &is_def, bits).map_err(at)?;
                let b = stack.last_mut().ok_or_else(|| at("#elif without #if".into()))?;
                b.now = !b.taken && v;
                b.taken |= v;
            }
            "else" => {
                let b = stack.last_mut().ok_or_else(|| at("#else without #if".into()))?;
                b.now = !b.taken;
                b.taken = true;
            }
            "endif" => {
                stack.pop().ok_or_else(|| at("#endif without #if".into()))?;
            }
            "define" if active => {
                let mut w = rest.split_whitespace();
                if let Some(name) = w.next() {
                    let name = name.split('(').next().unwrap_or(name);
                    local.insert(name.to_string());
                    if name.starts_with("__NR") {
                        raw.insert(name.to_string(), w.next().unwrap_or("").to_string());
                    }
                }
            }
            "undef" if active => {
                local.remove(rest);
                raw.remove(rest);
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(format!("{UAPI_GENERIC}: unterminated #if"));
    }
    let mut out = BTreeMap::new();
    for (name, val) in &raw {
        let Some(call) = name.strip_prefix("__NR_") else { continue };
        let mut v = val.as_str();
        for _ in 0..4 {
            if let Ok(x) = v.parse::<u32>() {
                out.insert(call.to_string(), x);
                break;
            }
            match raw.get(v) { Some(next) => v = next, None => break }
        }
    }
    Ok(out)
}

/// One `#if`/`#elif` expression: `||` of `&&` of `defined(X)`, `defined X`, `!...` and
/// `__BITS_PER_LONG ==|!= N`. Parentheses beyond `defined(...)` are not supported.
fn condition(expr: &str, is_def: &dyn Fn(&str) -> bool, bits: u32) -> Result<bool, String> {
    fn atom(a: &str, is_def: &dyn Fn(&str) -> bool, bits: u32) -> Result<bool, String> {
        if let Some(r) = a.strip_prefix('!') {
            return atom(r.trim(), is_def, bits).map(|v| !v);
        }
        if let Some(r) = a.strip_prefix("defined") {
            let name = r.trim();
            let name = name.strip_prefix('(').and_then(|n| n.strip_suffix(')')).unwrap_or(name).trim();
            if name.is_empty() || name.contains(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                return Err(format!("unsupported condition `{a}`"));
            }
            return Ok(is_def(name));
        }
        match a.split_whitespace().collect::<Vec<_>>()[..] {
            ["__BITS_PER_LONG", op, n] => {
                let n: u32 = n.parse().map_err(|_| format!("unsupported condition `{a}`"))?;
                match op { "==" => Ok(bits == n), "!=" => Ok(bits != n), _ => Err(format!("unsupported condition `{a}`")) }
            }
            _ => Err(format!("unsupported condition `{a}`")),
        }
    }
    let mut any = false;
    for alt in expr.split("||") {
        let mut all = true;
        for a in alt.split("&&") {
            all &= atom(a.trim(), is_def, bits)?;
        }
        any |= all;
    }
    Ok(any)
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeClass {
    Void,
    Int(u8),
    Float(u8),
    Ptr,
    FnPtr,
    Struct,
}

impl std::fmt::Display for TypeClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TypeClass::Void => write!(f, "void"),
            TypeClass::Int(w) => write!(f, "int({w}B)"),
            TypeClass::Float(w) => write!(f, "float({w}B)"),
            TypeClass::Ptr => write!(f, "ptr"),
            TypeClass::FnPtr => write!(f, "fn_ptr"),
            TypeClass::Struct => write!(f, "struct"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FnSig {
    params: Vec<TypeClass>,
    ret: TypeClass,
}

const C_TYPE_KEYWORDS: &[&str] = &[
    "void", "char", "short", "int", "long", "signed", "unsigned", "float", "double", "const", "volatile",
    "restrict", "struct", "size_t", "ssize_t", "uintptr_t", "intptr_t", "uint8_t", "int8_t", "uint16_t",
    "int16_t", "uint32_t", "int32_t", "uint64_t", "int64_t",
];

fn strip_c_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                if b[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn c_type_class(raw: &str, is_param: bool) -> Result<TypeClass, String> {
    let s = raw.trim();
    if s.contains("(*") {
        return Ok(TypeClass::FnPtr);
    }
    if s.contains('*') || (is_param && s.contains('[')) {
        return Ok(TypeClass::Ptr);
    }
    let mut words: Vec<&str> = s
        .split_whitespace()
        .filter(|w| !matches!(*w, "const" | "volatile" | "restrict" | "extern" | "static" | "inline" | "_Noreturn"))
        .collect();
    if is_param && words.len() >= 2 && words.first() != Some(&"struct") && !C_TYPE_KEYWORDS.contains(words.last().unwrap_or(&"")) {
        words.pop();
    } else if is_param && words.len() >= 3 && words.first() == Some(&"struct") {
        words.pop();
    }
    if words.first() == Some(&"struct") {
        return Ok(TypeClass::Struct);
    }
    let norm = words.join(" ");
    match norm.as_str() {
        "void" => Ok(TypeClass::Void),
        "char" | "unsigned char" | "signed char" | "uint8_t" | "int8_t" => Ok(TypeClass::Int(1)),
        "short" | "unsigned short" | "short int" | "unsigned short int" | "signed short" | "uint16_t" | "int16_t" => Ok(TypeClass::Int(2)),
        "int" | "unsigned" | "unsigned int" | "signed" | "signed int" | "uint32_t" | "int32_t" => Ok(TypeClass::Int(4)),
        "long" | "unsigned long" | "long int" | "unsigned long int" | "signed long" | "long long" | "unsigned long long" | "size_t" | "ssize_t" | "uintptr_t" | "intptr_t" | "uint64_t" | "int64_t" => Ok(TypeClass::Int(8)),
        "float" => Ok(TypeClass::Float(4)),
        "double" => Ok(TypeClass::Float(8)),
        _ => Err(format!("unrecognized C type `{raw}`")),
    }
}

fn parse_c_header_decls(hdr_name: &str, src: &str, out: &mut BTreeMap<String, FnSig>) -> Result<(), String> {
    let cleaned = strip_c_comments(src);
    let mut flat = String::with_capacity(cleaned.len());
    for line in cleaned.lines() {
        if !line.trim_start().starts_with('#') {
            flat.push_str(line);
            flat.push(' ');
        }
    }
    let mut stmts = Vec::new();
    let mut cur = String::new();
    let mut brace_depth = 0usize;
    for ch in flat.chars() {
        match ch {
            '{' => {
                brace_depth += 1;
                cur.push(ch);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                cur.push(ch);
            }
            ';' if brace_depth == 0 => {
                stmts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    for raw_stmt in stmts {
        let stmt = raw_stmt.trim();
        if stmt.is_empty() || stmt.contains('{') || !stmt.ends_with(')') {
            continue;
        }
        // Match the final `)` backwards to its opening `(` to locate the parameter list.
        let bytes = stmt.as_bytes();
        let mut depth = 0usize;
        let mut open = None;
        for (i, &b) in bytes.iter().enumerate().rev() {
            match b {
                b')' => depth += 1,
                b'(' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        open = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(open_idx) = open else { continue };
        let head = stmt[..open_idx].trim();
        let params_str = stmt[open_idx + 1..stmt.len() - 1].trim();
        let name_start = head
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |k| k + 1);
        let name = &head[name_start..];
        let ret_str = head[..name_start].trim();
        if name.is_empty() || ret_str.is_empty() || !name.starts_with("niji_") {
            continue;
        }
        let ret = c_type_class(ret_str, false).map_err(|e| format!("{hdr_name}: {name} return: {e}"))?;
        let mut params = Vec::new();
        if !params_str.is_empty() && params_str != "void" {
            for p in split_top_level_commas(params_str) {
                params.push(c_type_class(p, true).map_err(|e| format!("{hdr_name}: {name} param `{p}`: {e}"))?);
            }
        }
        out.insert(name.to_string(), FnSig { params, ret });
    }
    Ok(())
}

struct RustExternDecl {
    sym: String,
    rust_name: String,
    is_safe: bool,
    has_raw_ptr_param: bool,
    sig: FnSig,
}

fn tok_text<'a>(src: &'a str, t: Tok) -> &'a str {
    &src[t.start..t.end]
}

fn rust_type_class(src: &str, toks: &[Tok], aliases: &BTreeMap<String, TypeClass>) -> Result<TypeClass, String> {
    if toks.is_empty() {
        return Ok(TypeClass::Void);
    }
    if toks.len() == 1 && toks[0].kind == Kind::Punct(b'!') {
        return Ok(TypeClass::Void);
    }
    if toks.len() == 2 && toks[0].kind == Kind::Punct(b'(') && toks[1].kind == Kind::Punct(b')') {
        return Ok(TypeClass::Void);
    }
    if matches!(toks[0].kind, Kind::Punct(b'*' | b'&')) {
        return Ok(TypeClass::Ptr);
    }
    if toks.windows(2).any(|w| w[0].kind == Kind::Ident && tok_text(src, w[0]) == "fn" && w[1].kind == Kind::Punct(b'(')) {
        return Ok(TypeClass::FnPtr);
    }
    let last_ident = toks
        .iter()
        .rev()
        .find(|t| t.kind == Kind::Ident)
        .map(|&t| tok_text(src, t))
        .unwrap_or("");
    if let Some(&cls) = aliases.get(last_ident) {
        return Ok(cls);
    }
    match last_ident {
        "u8" | "i8" | "c_char" | "c_schar" | "c_uchar" => Ok(TypeClass::Int(1)),
        "u16" | "i16" | "c_short" | "c_ushort" => Ok(TypeClass::Int(2)),
        "u32" | "i32" | "c_int" | "c_uint" => Ok(TypeClass::Int(4)),
        "u64" | "i64" | "usize" | "isize" | "c_long" | "c_ulong" | "c_longlong" | "c_ulonglong" => Ok(TypeClass::Int(8)),
        "f32" | "c_float" => Ok(TypeClass::Float(4)),
        "f64" | "c_double" => Ok(TypeClass::Float(8)),
        s if !s.is_empty() => Ok(TypeClass::Struct),
        _ => Err(format!("unrecognized Rust type `{}`", &src[toks[0].start..toks.last().map_or(toks[0].end, |t| t.end)])),
    }
}

fn param_has_raw_ptr(src: &str, toks: &[Tok]) -> bool {
    toks.windows(2).any(|w| {
        w[0].kind == Kind::Punct(b'*')
            && w[1].kind == Kind::Ident
            && matches!(tok_text(src, w[1]), "const" | "mut")
    })
}

fn extract_link_name(src: &str, attr_toks: &[Tok]) -> Option<String> {
    for k in 0..attr_toks.len().saturating_sub(2) {
        if attr_toks[k].kind == Kind::Ident
            && tok_text(src, attr_toks[k]) == "link_name"
            && attr_toks[k + 1].kind == Kind::Punct(b'=')
            && attr_toks[k + 2].kind == Kind::Lit
        {
            let lit = tok_text(src, attr_toks[k + 2]);
            if lit.len() >= 2 && lit.starts_with('"') && lit.ends_with('"') {
                return Some(lit[1..lit.len() - 1].to_string());
            }
        }
    }
    None
}

fn parse_rust_extern_decls(rel: &str, src: &str) -> Result<Vec<RustExternDecl>, String> {
    let (_, toks) = rustlex::lex(src).ok_or_else(|| format!("{rel}: could not lex Rust source"))?;
    let mut aliases = BTreeMap::new();
    let mut i = 0;
    while i + 3 < toks.len() {
        if toks[i].kind == Kind::Ident
            && tok_text(src, toks[i]) == "type"
            && toks[i + 1].kind == Kind::Ident
            && toks[i + 2].kind == Kind::Punct(b'=')
        {
            let name = tok_text(src, toks[i + 1]).to_string();
            let mut j = i + 3;
            while j < toks.len() && toks[j].kind != Kind::Punct(b';') {
                j += 1;
            }
            if toks[i + 3..j]
                .windows(2)
                .any(|w| w[0].kind == Kind::Ident && tok_text(src, w[0]) == "fn" && w[1].kind == Kind::Punct(b'('))
            {
                aliases.insert(name, TypeClass::FnPtr);
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }

    let mut out = Vec::new();
    i = 0;
    while i < toks.len() {
        let is_extern_blk = toks[i].kind == Kind::Ident
            && tok_text(src, toks[i]) == "unsafe"
            && toks.get(i + 1).is_some_and(|t| t.kind == Kind::Ident && tok_text(src, *t) == "extern");
        if !is_extern_blk {
            i += 1;
            continue;
        }
        let mut brace = i + 2;
        if toks.get(brace).is_some_and(|t| t.kind == Kind::Lit) {
            brace += 1;
        }
        if !toks.get(brace).is_some_and(|t| t.kind == Kind::Punct(b'{')) {
            i += 1;
            continue;
        }
        let Some(blk_end) = rustlex::close_of(&toks, brace) else {
            return Err(format!("{rel}: unclosed `unsafe extern` block"));
        };
        let mut k = brace + 1;
        let mut link_name: Option<String> = None;
        while k < blk_end - 1 {
            if toks[k].kind == Kind::Punct(b'#')
                && toks.get(k + 1).is_some_and(|t| t.kind == Kind::Punct(b'['))
                && let Some(attr_end) = rustlex::close_of(&toks, k + 1)
            {
                if let Some(ln) = extract_link_name(src, &toks[k + 2..attr_end - 1]) {
                    link_name = Some(ln);
                }
                k = attr_end;
                continue;
            }
            let mut semi = k;
            let mut depth = 0usize;
            while semi < blk_end - 1 {
                match toks[semi].kind {
                    Kind::Punct(b'(' | b'[' | b'{') => depth += 1,
                    Kind::Punct(b')' | b']' | b'}') => depth = depth.saturating_sub(1),
                    Kind::Punct(b';') if depth == 0 => break,
                    _ => {}
                }
                semi += 1;
            }
            let item = &toks[k..semi];
            let mut m = 0usize;
            // Skip visibility (`pub`, `pub(crate)`, etc.).
            if item.get(m).is_some_and(|t| t.kind == Kind::Ident && tok_text(src, *t) == "pub") {
                m += 1;
                if item.get(m).is_some_and(|t| t.kind == Kind::Punct(b'('))
                    && let Some(pe) = rustlex::close_of(item, m)
                {
                    m = pe;
                }
            }
            let mut is_safe = false;
            if item.get(m).is_some_and(|t| t.kind == Kind::Ident && tok_text(src, *t) == "safe") {
                is_safe = true;
                m += 1;
            } else if item.get(m).is_some_and(|t| t.kind == Kind::Ident && tok_text(src, *t) == "unsafe") {
                m += 1;
            }
            if item.get(m).is_some_and(|t| t.kind == Kind::Ident && tok_text(src, *t) == "fn")
                && let Some(&name_tok) = item.get(m + 1)
                && name_tok.kind == Kind::Ident
                && item.get(m + 2).is_some_and(|t| t.kind == Kind::Punct(b'('))
                && let Some(p_end) = rustlex::close_of(item, m + 2)
            {
                let rust_name = tok_text(src, name_tok).to_string();
                let sym = link_name.take().unwrap_or_else(|| rust_name.clone());
                let param_toks = &item[m + 3..p_end - 1];
                let mut params = Vec::new();
                let mut has_raw_ptr_param = false;
                let mut ps = 0usize;
                let mut pd = 0usize;
                for idx in 0..=param_toks.len() {
                    let at_sep = idx == param_toks.len()
                        || (pd == 0 && param_toks[idx].kind == Kind::Punct(b','));
                    if idx < param_toks.len() {
                        match param_toks[idx].kind {
                            Kind::Punct(b'(' | b'[' | b'{') => pd += 1,
                            Kind::Punct(b')' | b']' | b'}') => pd = pd.saturating_sub(1),
                            _ => {}
                        }
                    }
                    if at_sep {
                        let slice = &param_toks[ps..idx];
                        if !slice.is_empty() {
                            let mut cd = 0usize;
                            let mut colon = None;
                            for (ci, t) in slice.iter().enumerate() {
                                match t.kind {
                                    Kind::Punct(b'(' | b'[' | b'{') => cd += 1,
                                    Kind::Punct(b')' | b']' | b'}') => cd = cd.saturating_sub(1),
                                    Kind::Punct(b':') if cd == 0 => {
                                        colon = Some(ci);
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                            let ty_toks = colon.map_or(slice, |ci| &slice[ci + 1..]);
                            if param_has_raw_ptr(src, ty_toks) {
                                has_raw_ptr_param = true;
                            }
                            params.push(
                                rust_type_class(src, ty_toks, &aliases)
                                    .map_err(|e| format!("{rel}: {sym}: {e}"))?,
                            );
                        }
                        ps = idx + 1;
                    }
                }
                let tail = &item[p_end..];
                let ret = if tail.len() >= 2 && tail[0].kind == Kind::Punct(b'-') && tail[1].kind == Kind::Punct(b'>') {
                    rust_type_class(src, &tail[2..], &aliases).map_err(|e| format!("{rel}: {sym} return: {e}"))?
                } else {
                    TypeClass::Void
                };
                out.push(RustExternDecl { sym, rust_name, is_safe, has_raw_ptr_param, sig: FnSig { params, ret } });
            } else {
                link_name = None;
            }
            k = (semi + 1).min(blk_end - 1);
        }
        i = blk_end;
    }
    Ok(out)
}

fn check_k5(headers: &[(&str, &str)], rust_files: &[(&str, &str)]) -> Result<(), String> {
    let mut c_decls = BTreeMap::new();
    for &(hdr_name, hdr_src) in headers {
        parse_c_header_decls(hdr_name, hdr_src, &mut c_decls)?;
    }
    let mut problems = Vec::new();
    for &(rel, src) in rust_files {
        for d in parse_rust_extern_decls(rel, src)? {
            if d.is_safe && d.has_raw_ptr_param {
                problems.push(format!("{rel}: `safe fn {}` takes a raw pointer parameter; remove `safe`", d.rust_name));
            }
            if !d.sym.starts_with("niji_") {
                continue;
            }
            match c_decls.get(&d.sym) {
                None => problems.push(format!("{rel}: `{}` declared in Rust but not in C headers", d.sym)),
                Some(csig) => {
                    if d.sig.params.len() != csig.params.len() {
                        problems.push(format!(
                            "{rel}: `{}`: {} parameters in Rust, {} in C header",
                            d.sym,
                            d.sig.params.len(),
                            csig.params.len()
                        ));
                    } else {
                        for (idx, (rt, ct)) in d.sig.params.iter().zip(&csig.params).enumerate() {
                            if rt != ct {
                                problems.push(format!(
                                    "{rel}: `{}` param {idx}: Rust `{rt}` disagrees with C `{ct}`",
                                    d.sym
                                ));
                            }
                        }
                    }
                    if d.sig.ret != csig.ret {
                        problems.push(format!(
                            "{rel}: `{}` return: Rust `{}` disagrees with C `{}`",
                            d.sym, d.sig.ret, csig.ret
                        ));
                    }
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("FFI declarations and C headers disagree (K5):\n  {}", problems.join("\n  ")))
    }
}

/// Hand-written `unsafe extern` files in `crates/boundary/src/` verified by K5.
const K5_RUST_FILES: &[&str] = &[
    "crates/boundary/src/ffi.rs",
    "crates/boundary/src/caller_alloc.rs",
    "crates/boundary/src/arch/mod.rs",
];

/// K5 for the hand-written declarations: every `niji_*` function declared in `ffi.rs`,
/// `caller_alloc.rs`, and `arch/mod.rs` must match its declaration in `csys/include/niji_csys.h`
/// in parameter count, parameter type classes, and return type class; no `safe fn` may take a raw
/// pointer parameter.
pub fn machine_decls_match(root: &Path) -> Result<(), String> {
    let hdr_path = "csys/include/niji_csys.h";
    let hdr_src = fs::read_to_string(root.join(hdr_path)).map_err(|e| format!("{hdr_path}: {e}"))?;
    let mut loaded = Vec::new();
    for &rel in K5_RUST_FILES {
        let src = fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        loaded.push((rel, src));
    }
    let refs: Vec<(&str, &str)> = loaded.iter().map(|(r, s)| (*r, s.as_str())).collect();
    check_k5(&[(hdr_path, hdr_src.as_str())], &refs)
}

pub fn run(root: &Path, check: bool) -> Result<(), String> {
    machine_decls_match(root)?;
    let files = render(root)?;
    let mut stale = Vec::new();
    for (rel, content) in &files {
        let path = root.join(rel);
        let current = fs::read_to_string(&path).unwrap_or_default();
        if current != *content {
            if check {
                stale.push(rel.clone());
            } else {
                if let Some(d) = path.parent() {
                    fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                fs::write(&path, content).map_err(|e| format!("{rel}: {e}"))?;
            }
        }
    }
    if !stale.is_empty() {
        return Err(format!("generated files are stale (run `cargo xtask csys-gen`): {}", stale.join(", ")));
    }
    let calls = files.keys().filter(|k| k.starts_with("csys/src/sys/")).count();
    println!("csys-gen: {} ({calls} area files, table csys/syscalls.tsv)", if check { "up to date" } else { "written" });
    Ok(())
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("k5", machine_decls_match),
];

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "#ifndef __SYSCALL\n#define __SYSCALL(x, y)\n#endif\n\
#define __NR_io_setup 0\n\
#ifdef __ARCH_WANT_RENAMEAT\n#define __NR_renameat 38\n#endif /* __ARCH_WANT_RENAMEAT */\n\
#ifdef __ARCH_WANT_NOPE\n#define __NR_nope 1\n#else\n#define __NR_yes 2\n#endif\n\
#define __NR3264_fcntl 25\n\
#if defined(__ARCH_WANT_TIME32_SYSCALLS) || __BITS_PER_LONG != 32\n#define __NR_t32 3\n#endif\n\
#if __BITS_PER_LONG == 64 && !defined(__SYSCALL_COMPAT)\n#define __NR_fcntl __NR3264_fcntl\n#else\n#define __NR_fcntl64 __NR3264_fcntl\n#endif\n\
#if __BITS_PER_LONG == 32\n#define __NR_a 4\n#elif defined(__ARCH_WANT_RENAMEAT)\n#define __NR_b 5\n#else\n#define __NR_c 6\n#endif\n\
#define __NR_gone 7\n#undef __NR_gone\n";

    #[test]
    fn generic_reader_follows_conditions() {
        let m = generic_numbers(FIXTURE, &["__ARCH_WANT_RENAMEAT"], 64).unwrap();
        let got: Vec<(&str, u32)> = m.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        assert_eq!(got, [("b", 5), ("fcntl", 25), ("io_setup", 0), ("renameat", 38), ("t32", 3), ("yes", 2)]);
        let m32 = generic_numbers(FIXTURE, &[], 32).unwrap();
        assert!(m32.contains_key("fcntl64") && m32.contains_key("a") && !m32.contains_key("t32") && !m32.contains_key("renameat"));
    }

    #[test]
    fn generic_reader_rejects_unknown_conditions() {
        assert!(generic_numbers("#if FOO > 1\n#endif\n", &[], 64).is_err());
        assert!(generic_numbers("#if (defined(A) || defined(B))\n#endif\n", &[], 64).is_err());
        assert!(generic_numbers("#ifdef A\n", &[], 64).is_err());
    }

    #[test]
    fn every_call_has_an_aarch64_entry() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let calls = table(root).unwrap();
        let names: std::collections::BTreeSet<&str> = calls.iter().map(|c| c.nr.as_str()).collect();
        for c in &calls {
            if let Generic::Absent(Some(r)) = &c.aarch64 {
                assert!(names.contains(r.as_str()), "{}: replacement {r} is not in the table", c.name);
            }
        }
        // The calls the generic table lacks (ledger A-3); the header check in csys-gen proves the list.
        let mut absent: Vec<&str> = calls.iter().filter(|c| matches!(c.aarch64, Generic::Absent(_))).map(|c| c.nr.as_str()).collect();
        absent.sort_unstable();
        assert_eq!(
            absent,
            [
                "alarm",
                "arch_prctl",
                "create_module",
                "dup2",
                "get_kernel_syms",
                "getpgrp",
                "ioperm",
                "iopl",
                "modify_ldt",
                "pause",
                "query_module",
                "time",
                "uselib",
                "ustat",
            ]
        );
        assert_eq!(generic_column(Some("none:")), None);
        assert_eq!(generic_column(Some("same")), None);
    }

    // no spec clause: SAFE_SYSCALLS only permits pure integer/no-arg syscalls.
    #[test]
    fn safe_syscalls_allowlist_has_no_pointers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let calls = table(root).unwrap();
        let by_name: BTreeMap<&str, &Call> = calls.iter().map(|c| (c.name.as_str(), c)).collect();
        for &name in SAFE_SYSCALLS {
            let call = by_name.get(name).unwrap_or_else(|| panic!("SAFE_SYSCALLS entry `{name}` missing from syscalls.tsv"));
            assert!(call.args.iter().all(|k| *k == 'i'), "SAFE_SYSCALLS entry `{name}` has pointer args {:?}", call.args);
        }
    }

    // no spec clause: K5 checks multi-line unsafe/bare extern fns, link_name, arity, types, and rejects raw-ptr safe fn.
    #[test]
    fn k5_checks_multiline_types_arity_missing_and_raw_ptr_safe_fn() {
        let hdr = r#"
uint64_t niji_machine_clean_upper_call(
    int (*f)(const char *, const char *),
    const char *a,
    const char *b,
    int *out);
void *niji_caller_realloc(void *p, size_t n);
void niji_machine_ld_enter(uintptr_t sp, uintptr_t entry, uintptr_t fini);
uint32_t niji_machine_mxcsr_get(void);
"#;
        let ok_ffi = r#"
unsafe extern "C" {
    pub(crate) unsafe fn niji_machine_clean_upper_call(
        f: unsafe extern "C" fn(*const u8, *const u8) -> i32,
        a: *const u8,
        b: *const u8,
        out: &mut i32,
    ) -> u64;
    pub(crate) safe fn niji_machine_mxcsr_get() -> u32;
}
"#;
        let ok_alloc = r#"
unsafe extern "C" {
    #[link_name = "niji_caller_realloc"]
    fn c_realloc(p: *mut c_void, n: usize) -> *mut c_void;
}
"#;
        let ok_arch = r#"
unsafe extern "C" {
    pub(crate) fn niji_machine_ld_enter(sp: usize, entry: usize, fini: usize) -> !;
}
"#;
        check_k5(
            &[("niji_csys.h", hdr)],
            &[("ffi.rs", ok_ffi), ("caller_alloc.rs", ok_alloc), ("arch/mod.rs", ok_arch)],
        )
        .unwrap();

        // Arity mismatch.
        let bad_arity = r#"unsafe extern "C" {
    pub(crate) fn niji_machine_ld_enter(sp: usize, entry: usize) -> !;
}
"#;
        let err = check_k5(&[("niji_csys.h", hdr)], &[("arch/mod.rs", bad_arity)]).unwrap_err();
        assert!(err.contains("2 parameters in Rust, 3 in C header"), "{err}");

        // Parameter type class mismatch (integer vs pointer).
        let bad_param = r#"unsafe extern "C" {
    #[link_name = "niji_caller_realloc"]
    fn c_realloc(p: usize, n: usize) -> *mut c_void;
}
"#;
        let err = check_k5(&[("niji_csys.h", hdr)], &[("caller_alloc.rs", bad_param)]).unwrap_err();
        assert!(err.contains("param 0: Rust `int(8B)` disagrees with C `ptr`"), "{err}");

        // Parameter width mismatch (u32 vs size_t).
        let bad_width = r#"unsafe extern "C" {
    #[link_name = "niji_caller_realloc"]
    fn c_realloc(p: *mut c_void, n: u32) -> *mut c_void;
}
"#;
        let err = check_k5(&[("niji_csys.h", hdr)], &[("caller_alloc.rs", bad_width)]).unwrap_err();
        assert!(err.contains("param 1: Rust `int(4B)` disagrees with C `int(8B)`"), "{err}");

        // Return type mismatch.
        let bad_ret = r#"unsafe extern "C" {
    pub(crate) safe fn niji_machine_mxcsr_get() -> u64;
}
"#;
        let err = check_k5(&[("niji_csys.h", hdr)], &[("ffi.rs", bad_ret)]).unwrap_err();
        assert!(err.contains("return: Rust `int(8B)` disagrees with C `int(4B)`"), "{err}");

        // Missing C declaration.
        let missing = r#"unsafe extern "C" {
    pub(crate) fn niji_machine_missing(x: u32);
}
"#;
        let err = check_k5(&[("niji_csys.h", hdr)], &[("ffi.rs", missing)]).unwrap_err();
        assert!(err.contains("declared in Rust but not in C headers"), "{err}");

        // Raw-pointer `safe fn` rejection.
        let raw_ptr_safe = r#"unsafe extern "C" {
    #[link_name = "niji_caller_realloc"]
    safe fn c_realloc(p: *mut c_void, n: usize) -> *mut c_void;
}
"#;
        let err = check_k5(&[("niji_csys.h", hdr)], &[("caller_alloc.rs", raw_ptr_safe)]).unwrap_err();
        assert!(err.contains("takes a raw pointer parameter"), "{err}");
    }

    // no spec clause: K5 passes on the workspace tree across ffi.rs, caller_alloc.rs, and arch/mod.rs.
    #[test]
    fn k5_passes_on_workspace_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        machine_decls_match(root).unwrap();
    }
}
