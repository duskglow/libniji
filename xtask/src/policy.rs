//! Mechanical enforcement of the architectural rules (implementation-plan.md §2.1, §2.5, §8.2).
//!
//! These are token-level checks, deliberately strict and simple: they are a tripwire, not a
//! proof. Code review remains the primary control.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::rustlex::{self, Kind, Tok};

fn line_starts(src: &str) -> Vec<usize> {
    std::iter::once(0).chain(src.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

fn byte_line(starts: &[usize], pos: usize) -> usize {
    starts.partition_point(|&s| s <= pos)
}

fn tok_str(src: &str, t: Tok) -> &str {
    &src[t.start..t.end]
}

fn is_ident(src: &str, t: Tok, name: &str) -> bool {
    t.kind == Kind::Ident && tok_str(src, t) == name
}

pub(crate) fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    source_files(dir, &["rs"], out);
}

/// Remove comments, string and char literals, keeping line structure.
pub(crate) fn strip(src: &str) -> String {
    strip_marked(src).0
}

/// [`strip`], and for each line whether it holds a comment (code-health's comment and reason checks read it).
/// A string becomes `""`, a char or byte literal `''` (so `'"'` and `'{'` neither open a string nor count as a
/// brace); a lifetime (`'a`) is kept. Block comments do not nest.
pub(crate) fn strip_marked(src: &str) -> (String, Vec<bool>) {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut marks = vec![false; src.matches('\n').count() + 1];
    let mut line = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            marks[line] = true;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            marks[line] = true;
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                if b[i] == b'\n' {
                    out.push('\n');
                    line += 1;
                    marks[line] = true;
                }
                i += 1;
            }
            i += 2;
        } else if c == b'r' && matches!(b.get(i + 1), Some(b'#' | b'"')) && raw_string_start(b, i) {
            let (j, lines) = skip_raw_string(b, i);
            if j == i {
                out.push('r');
                i += 1;
                continue;
            }
            push_lines(&mut out, &mut line, lines);
            out.push_str("\"\"");
            i = j;
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                if b.get(i) == Some(&b'\n') {
                    out.push('\n');
                    line += 1;
                }
                i += 1;
            }
            i += 1;
            out.push_str("\"\"");
        } else if c == b'\'' && let Some(end) = char_literal_end(b, i) {
            out.push_str("''");
            i = end;
        } else {
            if c == b'\n' {
                line += 1;
            }
            out.push(c as char);
            i += 1;
        }
    }
    (out, marks)
}

/// `r` at `i` starts a raw string: not the tail of an identifier (`b` or `c` prefix allowed).
fn raw_string_start(b: &[u8], i: usize) -> bool {
    let word = |k: usize| b[k].is_ascii_alphanumeric() || b[k] == b'_';
    i == 0 || !word(i - 1) || (matches!(b[i - 1], b'b' | b'c') && (i < 2 || !word(i - 2)))
}

/// The end of the raw string starting at `b[i] == b'r'` and the newlines it holds; `(i, 0)` when no `"` follows the
/// hashes (an identifier like `r#type`).
fn skip_raw_string(b: &[u8], i: usize) -> (usize, usize) {
    let mut j = i + 1;
    let mut hashes = 0;
    while b.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if b.get(j) != Some(&b'"') {
        return (i, 0);
    }
    j += 1;
    let mut lines = 0;
    while j < b.len() {
        if b[j] == b'"' && b[j + 1..].iter().take(hashes).filter(|&&h| h == b'#').count() == hashes {
            return (j + 1 + hashes, lines);
        }
        lines += usize::from(b[j] == b'\n');
        j += 1;
    }
    (j, lines)
}

fn push_lines(out: &mut String, line: &mut usize, n: usize) {
    for _ in 0..n {
        out.push('\n');
    }
    *line += n;
}

/// The index after the char literal opening at `b[i] == b'\''` (`'x'`, `'é'`, `'\n'`, `'\u{1F600}'`), or `None`
/// for a lifetime or label.
fn char_literal_end(b: &[u8], i: usize) -> Option<usize> {
    let next = *b.get(i + 1)?;
    if next == b'\\' {
        let close = (i + 3..b.len().min(i + 14)).find(|&k| b[k] == b'\'')?;
        return (!b[i + 2..close].contains(&b'\n')).then_some(close + 1);
    }
    let width = match next {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    };
    (next != b'\n' && b.get(i + 1 + width) == Some(&b'\'')).then_some(i + 2 + width)
}

/// [`strip_marked`], cached per path during `cargo xtask static`.
pub(crate) fn strip_marked_cached(path: &Path, src: &str) -> Arc<(String, Vec<bool>)> {
    crate::repo_cache::get_or_init_derived(path, "strip_marked", || strip_marked(src))
}

/// [`rustlex::lex`], cached per path during `cargo xtask static`.
pub(crate) fn lex_cached(path: &Path, src: &str) -> Option<Arc<(String, Vec<Tok>)>> {
    let hit = crate::repo_cache::get_or_init_derived(path, "rustlex", || rustlex::lex(src).map(Arc::new));
    hit.as_ref().as_ref().map(Arc::clone)
}

/// Every file under `dir` (recursively) with one of `exts` as its extension.
pub(crate) fn source_files(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    crate::repo_cache::walk_ext(dir, exts, out);
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
}

/// The files where the `allocator` category (`unsafe impl GlobalAlloc` and its host calls) may appear.
const ALLOCATOR_FILES: &[&str] = &["src/heap.rs", "src/selftest/failalloc.rs", "src/ld.rs", "src/ldconfig.rs"];
const CATEGORIES: [&str; 8] = ["extern", "export", "slice", "allocator", "tb-field", "hot-kernel", "machine-register", "process-flag"];

/// Category *process-flag* (D-X.58, D-X.156): a non-atomic read of a word written only before the
/// first thread starts. Exactly these (crate-relative file, block body with whitespace removed) pairs and
/// nothing else, so the category cannot grow into other reads, other files or any write: the
/// ownership word in thread.rs, and heap.rs's internal-routing word (written at most twice, both
/// before any other thread exists).
const PROCESS_FLAG_READS: [(&str, &str); 2] = [
    ("src/thread.rs", "*OWNED_HERE.as_ptr()"),
    ("src/heap.rs", "*RESERVE_LAST.as_ptr()"),
];
/// The files of [`PROCESS_FLAG_READS`].
const PROCESS_FLAG_FILES: [&str; 2] = ["src/thread.rs", "src/heap.rs"];

/// The body of the (stripped) `unsafe {` block at `lines[n]`, whitespace removed, up to its first
/// `}`: the category's one permitted read needs no nested braces.
fn block_body(lines: &[&str], n: usize) -> String {
    let mut text: String = lines.iter().skip(n).take(4).copied().collect::<Vec<_>>().join(" ");
    if let Some(i) = text.find("unsafe {") {
        text = text[i + 8..].to_string();
    }
    let end = text.find('}').unwrap_or(text.len());
    text[..end].chars().filter(|c| !c.is_whitespace()).collect()
}

/// Category *machine-register* (D-X.44): the libm envelope's inline MXCSR and x87 control-word
/// reads and empty `xmm` barrier, in this one file of niji-boundary and nowhere else.
const MACHINE_REGISTER_FILE: &str = "crates/boundary/src/hot/fpregs.rs";
/// The MXCSR store into the entry's local, exactly once in [`MACHINE_REGISTER_FILE`].
const MXCSR_TEMPLATE: &str = "stmxcsr dword ptr [{p}]";
/// The x87 control-word store into the entry's local, at most once in [`MACHINE_REGISTER_FILE`].
const FNSTCW_TEMPLATE: &str = "fnstcw word ptr [{p}]";
/// The barrier's template: an assembler comment naming its one operand, no instruction (rustc
/// refuses a template that does not use an operand, so a truly empty one cannot name the register).
const BARRIER_TEMPLATE: &str = "/* {x} */";
/// The widening's template (D-10.79): one `cvtss2sd` whose destination is
/// its source, so the merge waits only for the operand (D-10.67).
const WIDEN_TEMPLATE: &str = "cvtss2sd xmm0, xmm0";
/// The widening's operands: the one register named for input and late output (`inout` needs one
/// type, and `float` and `double` differ in size).
const WIDEN_OPERANDS: [&str; 2] = ["in(\u{22}xmm0\u{22})", "lateout(\u{22}xmm0\u{22})"];

/// Per-file counts of the single-use machine-register store templates in [`MACHINE_REGISTER_FILE`].
#[derive(Default)]
struct MachineRegisterCounts {
    mxcsr: usize,
    fnstcw: usize,
}

fn asm_macro_name(s: &str) -> Option<&'static str> {
    match s {
        "asm" => Some("asm"),
        "global_asm" => Some("global_asm"),
        "naked_asm" => Some("naked_asm"),
        _ => None,
    }
}

/// `(1-based line, macro name)` for every inline-assembly macro invocation regardless of delimiter
/// (`(`, `{`, `[`) or whitespace before `!`, from an already-lexed token stream.
fn asm_lines_in(src: &str, toks: &[Tok], starts: &[usize]) -> Vec<(usize, &'static str)> {
    let mut out = Vec::new();
    for i in 0..toks.len().saturating_sub(2) {
        if toks[i].kind == Kind::Ident
            && let Some(name) = asm_macro_name(tok_str(src, toks[i]))
            && toks[i + 1].kind == Kind::Punct(b'!')
            && matches!(toks[i + 2].kind, Kind::Punct(b'(' | b'{' | b'['))
        {
            out.push((byte_line(starts, toks[i].start), name));
        }
    }
    out
}

fn is_string_lit(s: &str) -> bool {
    s.starts_with('"')
        || s.starts_with("r\"")
        || s.starts_with("r#")
        || s.starts_with("b\"")
        || s.starts_with("br\"")
        || s.starts_with("br#")
        || s.starts_with("c\"")
        || s.starts_with("cr\"")
        || s.starts_with("cr#")
}

fn reg_operand(src: &str, inner: &[Tok], k: usize) -> Option<&'static str> {
    if k < 2 || inner[k - 1].kind != Kind::Punct(b'(') || inner[k - 2].kind != Kind::Ident {
        return None;
    }
    match tok_str(src, inner[k - 2]) {
        "in" => Some("in"),
        "out" => Some("out"),
        "lateout" => Some("lateout"),
        "inout" => Some("inout"),
        "inlateout" => Some("inlateout"),
        _ => None,
    }
}

fn asm_options<'a>(src: &'a str, inner: &[Tok]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut k = 0;
    while k + 1 < inner.len() {
        if is_ident(src, inner[k], "options")
            && inner[k + 1].kind == Kind::Punct(b'(')
            && let Some(pe) = rustlex::close_of(inner, k + 1)
        {
            for &t in &inner[k + 2..pe - 1] {
                if t.kind == Kind::Ident {
                    out.push(tok_str(src, t));
                }
            }
            k = pe;
            continue;
        }
        k += 1;
    }
    out
}

fn check_machine_register_inv(
    rel: &str,
    src: &str,
    line: usize,
    name: &str,
    inner: &[Tok],
    counts: &mut MachineRegisterCounts,
    errors: &mut Vec<String>,
) {
    if name != "asm" {
        errors.push(format!("{rel}:{line}: `{name}!` outside the machine-register list (D-X.44)"));
        return;
    }
    let mut templates = Vec::new();
    let mut named_regs = Vec::new();
    let mut bad_template = inner.windows(2).any(|w| w[0].kind == Kind::Ident && w[1].kind == Kind::Punct(b'!'));
    for (k, &t) in inner.iter().enumerate() {
        if t.kind != Kind::Lit {
            continue;
        }
        let lit = tok_str(src, t);
        if !is_string_lit(lit) {
            continue;
        }
        if let Some(op) = reg_operand(src, inner, k) {
            named_regs.push((op, lit));
        } else if lit.starts_with('"') && lit.ends_with('"') && lit.len() >= 2 && !lit.contains('\\') {
            templates.push(&lit[1..lit.len() - 1]);
        } else {
            bad_template = true;
        }
    }
    if !named_regs.is_empty() && !templates.contains(&WIDEN_TEMPLATE) {
        errors.push(format!("{rel}:{line}: machine-register invocation names a register outside the widening"));
    }
    if bad_template || templates.is_empty() {
        errors.push(format!("{rel}:{line}: machine-register template not a plain string literal"));
    }
    let opts = asm_options(src, inner);
    check_machine_register_list(rel, line, &templates, &named_regs, &opts, counts, errors);
}

fn check_machine_register_list(
    rel: &str,
    line: usize,
    templates: &[&str],
    named_regs: &[(&str, &str)],
    opts: &[&str],
    counts: &mut MachineRegisterCounts,
    errors: &mut Vec<String>,
) {
    for &t in templates {
        if t == MXCSR_TEMPLATE {
            counts.mxcsr += 1;
        } else if t == FNSTCW_TEMPLATE {
            counts.fnstcw += 1;
        } else if t == BARRIER_TEMPLATE {
            if !(opts.contains(&"pure") && opts.contains(&"nomem")) {
                errors.push(format!("{rel}:{line}: machine-register barrier must be `pure, nomem`"));
            }
        } else if t == WIDEN_TEMPLATE {
            let ok = opts.contains(&"nomem")
                && named_regs.len() == 2
                && named_regs.contains(&("in", "\"xmm0\""))
                && named_regs.contains(&("lateout", "\"xmm0\""));
            if !ok {
                errors.push(format!(
                    "{rel}:{line}: machine-register widening must be `nomem` on exactly `{}`, `{}`",
                    WIDEN_OPERANDS[0], WIDEN_OPERANDS[1]
                ));
            }
        } else {
            errors.push(format!(
                "{rel}:{line}: instruction `{t}` outside the machine-register list \
                 (D-X.44: `{MXCSR_TEMPLATE}` once, `{FNSTCW_TEMPLATE}` at most once, \
                 barrier `{BARRIER_TEMPLATE}`; D-10.79: `{WIDEN_TEMPLATE}`)"
            ));
        }
    }
}

/// The *machine-register* file's inline-assembly templates (`src` unstripped): every string
/// literal of every invocation outside a comment (other than an explicit register's name, the
/// literal of an `in(`/`out(` operand) must be [`BARRIER_TEMPLATE`], [`WIDEN_TEMPLATE`],
/// [`MXCSR_TEMPLATE`] or [`FNSTCW_TEMPLATE`]; the MXCSR store must occur exactly once, the x87
/// control-word store at most once, a barrier must be `pure, nomem` (no memory effect) and a
/// widening `nomem` on [`WIDEN_OPERANDS`]; no other invocation names a register.
/// One message per violation.
fn machine_register_templates(rel: &str, src: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let Some((_, toks)) = rustlex::lex(src) else {
        errors.push(format!("{rel}: could not lex source for machine-register check"));
        return errors;
    };
    let starts = line_starts(src);
    let mut counts = MachineRegisterCounts::default();
    let mut i = 0;
    while i + 2 < toks.len() {
        if toks[i].kind == Kind::Ident
            && let Some(name) = asm_macro_name(tok_str(src, toks[i]))
            && toks[i + 1].kind == Kind::Punct(b'!')
            && matches!(toks[i + 2].kind, Kind::Punct(b'(' | b'{' | b'['))
        {
            let line = byte_line(&starts, toks[i].start);
            let Some(end) = rustlex::close_of(&toks, i + 2) else {
                errors.push(format!("{rel}:{line}: unclosed `{name}!` invocation"));
                break;
            };
            check_machine_register_inv(rel, src, line, name, &toks[i + 3..end - 1], &mut counts, &mut errors);
            i = end;
            continue;
        }
        i += 1;
    }
    if counts.mxcsr != 1 {
        errors.push(format!(
            "{rel}: {} MXCSR stores: category machine-register permits exactly one (D-X.44)",
            counts.mxcsr
        ));
    }
    if counts.fnstcw > 1 {
        errors.push(format!(
            "{rel}: {} x87 control-word stores: category machine-register permits at most one (D-X.44)",
            counts.fnstcw
        ));
    }
    errors
}

/// Whether the `unsafe {` block at 0-based line `n` is an inline-assembly block: an invocation
/// on that line or within the next two.
fn is_asm_block(asm: &[(usize, &'static str)], n: usize) -> bool {
    asm.iter().any(|&(ln, _)| ln > n && ln <= n + 3)
}

/// The native Rust facade's one category (D-X.10): its declarations of the native C ABI (and
/// the calls, made safe by `safe fn`), its `GlobalAlloc` over the native heap (with the one
/// copy a move of an over-aligned block needs), the two byte views of the secure heap block
/// its `SecureBlock` owns (D-X.11), the `entry!` macro's unmangled `main`, and
/// for the Rust dylib the unmangled `NIJI_RUST_ABI` and the one named section
/// [`NATIVE_SECTION`] (its ABI note). It is permitted only in this file of `crates/native`,
/// which is not part of the C library: the facade is a library for programs.
/// Category `export` is permitted outside export.rs/data.rs for exactly these unmangled helpers,
/// which csys/src/machine/once.S calls (`niji_once_begin`, `niji_once_end`) or names in its
/// call-frame information (`niji_once_personality`). The category is not widened anywhere else.
const ONCE_HELPER_FILE: &str = "src/posix/s22_threads.rs";
const ONCE_HELPERS: [&str; 3] = ["niji_once_begin", "niji_once_end", "niji_once_personality"];

/// The name of the first `fn` declared within six lines after line `n` (attributes and doc
/// comments may sit between an attribute and its item).
fn next_fn_name<'a>(lines: &[&'a str], n: usize) -> Option<&'a str> {
    lines.iter().skip(n).take(7).find_map(|l| {
        let rest = l.split_once("fn ")?.1;
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
        Some(&rest[..end])
    })
}

const NATIVE_CATEGORY: &str = "native";
const NATIVE_FILE: &str = "src/ffi.rs";
/// The only `#[unsafe(link_section = ...)]` category *native* permits, exactly as written: the
/// Rust dylib's ABI note (D-X.10, spec/abi/rust-abi.toml). Any other section is rejected.
const NATIVE_SECTION: &str = "#[unsafe(link_section = \".note.niji.rustabi\")]";

/// D-X.243: the only `link_section` outside native's ABI note: the phase macro's two section forms.
const PLACEMENT_CATEGORY: &str = "placement";
const PLACEMENT_FILE: &str = "src/phase.rs";
const PLACEMENT_FORM: &str = "#[unsafe(link_section = concat!(";

/// A `link_section` on the comment- and string-stripped line `l` of `rel` in the crate `dir` that is not
/// the phase macro's (crates/kernel/src/phase.rs), as an error; native's is its own category's to check.
fn raw_link_section(dir: &Path, rel: &str, l: &str, is_native: bool) -> Option<String> {
    let placement = dir.ends_with("kernel") && rel == PLACEMENT_FILE && l.starts_with(PLACEMENT_FORM);
    (l.contains("link_section") && !is_native && !placement)
        .then(|| "a raw `#[link_section]`: place a static by phase with `niji_kernel::phase!` (crates/kernel/src/phase.rs, D-X.243)".to_string())
}

/// The `UNSAFE(<category>)` tag documenting a site, searched in the `window` source lines
/// above `line` (inclusive).
fn tag_above(src_lines: &[&str], line: usize, window: usize) -> Option<String> {
    if src_lines.is_empty() {
        return None;
    }
    let hi = line.min(src_lines.len() - 1);
    let lo = hi.saturating_sub(window);
    for l in src_lines[lo..=hi].iter().rev() {
        if let Some(i) = l.find("UNSAFE(") {
            let rest = &l[i + 7..];
            if let Some(j) = rest.find(')') {
                return Some(rest[..j].to_string());
            }
        }
    }
    None
}

const PURITY_ACCEPTED: &str = "validation/purity-accepted.tsv";
const PURITY_KEYWORDS: &[&str] = &[
    "if", "else", "match", "loop", "while", "for", "let", "return", "break", "continue",
    "static", "struct", "enum", "impl", "trait", "const", "mut", "as", "unreachable",
];
const PURITY_NON_OPERAND_KWS: &[&str] = &[
    "in", "unsafe", "pub", "ref", "move", "where", "type", "fn", "use", "mod",
];
const PURITY_ALWAYS_OPS_2: &[&str] = &["==", "!=", "+=", "-=", "*=", "/=", "<=", ">="];
const PURITY_BINARY_OPS_2: &[&str] = &["&&", "||"];

#[derive(Debug)]
struct PurityHit {
    file: String,
    func: String,
    kind: String,
    line: usize,
    msg: String,
}

struct PurityCtx<'a> {
    rel: &'a str,
    src: &'a str,
    src_lines: &'a [&'a str],
    starts: &'a [usize],
    toks: &'a [Tok],
}

fn is_purity_operand(src: &str, t: Tok) -> bool {
    match t.kind {
        Kind::Lit => true,
        Kind::Ident => {
            let w = tok_str(src, t);
            !PURITY_KEYWORDS.contains(&w) && !PURITY_NON_OPERAND_KWS.contains(&w)
        }
        Kind::Punct(b')' | b']') => true,
        _ => false,
    }
}

fn is_single_conv_or_strz(src: &str, body: &[Tok]) -> bool {
    if body.is_empty() {
        return true;
    }
    let is_mod = |t: Tok| is_ident(src, t, "conv") || is_ident(src, t, "strz");
    let is_sep = |a: Tok, b: Tok| a.kind == Kind::Punct(b':') && b.kind == Kind::Punct(b':');
    let ok_head = (body.len() >= 3 && is_mod(body[0]) && is_sep(body[1], body[2]))
        || (body.len() >= 6
            && is_ident(src, body[0], "crate")
            && is_sep(body[1], body[2])
            && is_mod(body[3])
            && is_sep(body[4], body[5]));
    if !ok_head {
        return false;
    }
    let mut depth = 0usize;
    for t in body {
        match t.kind {
            Kind::Punct(b'(' | b'[' | b'{') => depth += 1,
            Kind::Punct(b')' | b']' | b'}') => depth = depth.saturating_sub(1),
            Kind::Punct(b';') if depth == 0 => return false,
            _ => {}
        }
    }
    true
}

fn two_char_punct(toks: &[Tok], t: usize, end: usize) -> Option<[u8; 2]> {
    if t + 1 < end
        && let Kind::Punct(a) = toks[t].kind
        && let Kind::Punct(b) = toks[t + 1].kind
        && toks[t + 1].start == toks[t].end
    {
        return Some([a, b]);
    }
    None
}

fn skip_attr(toks: &[Tok], t: usize, end: usize) -> Option<usize> {
    if toks[t].kind != Kind::Punct(b'#') {
        return None;
    }
    let mut br = t + 1;
    if br < end && toks[br].kind == Kind::Punct(b'!') {
        br += 1;
    }
    if br < end && toks[br].kind == Kind::Punct(b'[') {
        return rustlex::close_of(toks, br);
    }
    None
}

fn purity_check_ident(ctx: &PurityCtx<'_>, func: &str, t: usize, end: usize, hits: &mut Vec<PurityHit>) {
    let w = tok_str(ctx.src, ctx.toks[t]);
    let line = byte_line(ctx.starts, ctx.toks[t].start);
    if PURITY_KEYWORDS.contains(&w) {
        hits.push(PurityHit {
            file: ctx.rel.into(),
            func: func.into(),
            kind: format!("kw:{w}"),
            line,
            msg: format!("`{w}` is logic; move it into niji/niji-legacy/niji-abi"),
        });
    } else if w == "unsafe" && t + 1 < end && ctx.toks[t + 1].kind == Kind::Punct(b'{') {
        if let Some(u_end) = rustlex::close_of(ctx.toks, t + 1)
            && !is_single_conv_or_strz(ctx.src, &ctx.toks[t + 2..u_end - 1])
        {
            hits.push(PurityHit {
                file: ctx.rel.into(),
                func: func.into(),
                kind: "unsafe:body".into(),
                line,
                msg: "`unsafe` block must wrap a single conv::/strz:: conversion".into(),
            });
        }
        if tag_above(ctx.src_lines, line - 1, 6).as_deref() != Some("slice") {
            hits.push(PurityHit {
                file: ctx.rel.into(),
                func: func.into(),
                kind: "unsafe:tag".into(),
                line,
                msg: "pointer conversion lacks its `// UNSAFE(slice) SAFETY: ...` comment".into(),
            });
        }
    }
}

fn purity_scan_body(ctx: &PurityCtx<'_>, func: &str, start: usize, end: usize, hits: &mut Vec<PurityHit>) {
    let push = |hits: &mut Vec<PurityHit>, kind: String, pos: usize, msg: String| {
        hits.push(PurityHit {
            file: ctx.rel.into(),
            func: func.into(),
            kind,
            line: byte_line(ctx.starts, pos),
            msg,
        });
    };
    let mut t = start;
    while t < end {
        if let Some(next) = skip_attr(ctx.toks, t, end) {
            t = next;
            continue;
        }
        if is_ident(ctx.src, ctx.toks[t], "use") {
            while t < end && ctx.toks[t].kind != Kind::Punct(b';') {
                t += 1;
            }
            t += 1;
            continue;
        }
        if ctx.toks[t].kind == Kind::Ident {
            purity_check_ident(ctx, func, t, end, hits);
            t += 1;
            continue;
        }
        if let Some(pair) = two_char_punct(ctx.toks, t, end) {
            let pair_str = std::str::from_utf8(&pair).unwrap_or("");
            if PURITY_ALWAYS_OPS_2.contains(&pair_str) {
                push(hits, format!("op:{pair_str}"), ctx.toks[t].start, format!("operator `{pair_str}` is logic"));
                t += 2;
                continue;
            }
            if PURITY_BINARY_OPS_2.contains(&pair_str) {
                if t > start && is_purity_operand(ctx.src, ctx.toks[t - 1]) {
                    push(hits, format!("op:{pair_str}"), ctx.toks[t].start, format!("operator `{pair_str}` is logic"));
                }
                t += 2;
                continue;
            }
            if pair == *b"->" {
                t += 2;
                continue;
            }
        }
        match ctx.toks[t].kind {
            Kind::Punct(b'?') => push(hits, "op:?".into(), ctx.toks[t].start, "operator `?` is logic".into()),
            Kind::Punct(ch @ (b'+' | b'-' | b'/' | b'%')) if t > start && is_purity_operand(ctx.src, ctx.toks[t - 1]) => {
                push(hits, format!("op:{}", ch as char), ctx.toks[t].start, format!("operator `{}` is logic", ch as char));
            }
            _ => {}
        }
        t += 1;
    }
}

/// Match `pub [unsafe] extern ["C"|"C-unwind"] fn <ident|$ident>` starting at `toks[i]`, returning
/// `(func name, token index after name)`.
fn match_export_head(src: &str, toks: &[Tok], i: usize) -> Option<(String, usize)> {
    if !is_ident(src, toks[i], "pub") {
        return None;
    }
    let mut j = i + 1;
    if toks.get(j).is_some_and(|&t| is_ident(src, t, "unsafe")) {
        j += 1;
    }
    if !toks.get(j).is_some_and(|&t| is_ident(src, t, "extern")) {
        return None;
    }
    j += 1;
    if let Some(&t) = toks.get(j)
        && t.kind == Kind::Lit
    {
        if !matches!(tok_str(src, t), "\"C\"" | "\"C-unwind\"") {
            return None;
        }
        j += 1;
    }
    if !toks.get(j).is_some_and(|&t| is_ident(src, t, "fn")) {
        return None;
    }
    let k = j + 1;
    if toks.get(k).is_some_and(|t| t.kind == Kind::Punct(b'$'))
        && let Some(&name) = toks.get(k + 1)
        && name.kind == Kind::Ident
    {
        return Some((format!("${}", tok_str(src, name)), k + 2));
    }
    let &name = toks.get(k)?;
    (name.kind == Kind::Ident).then(|| (tok_str(src, name).to_string(), k + 1))
}

fn find_body_open(toks: &[Tok], mut p: usize) -> Option<usize> {
    let mut depth = 0usize;
    while p < toks.len() {
        match toks[p].kind {
            Kind::Punct(b'(' | b'[') => depth += 1,
            Kind::Punct(b')' | b']') => depth = depth.saturating_sub(1),
            Kind::Punct(b'{') if depth == 0 => return Some(p),
            Kind::Punct(b';') if depth == 0 => return None,
            _ => {}
        }
        p += 1;
    }
    None
}

fn purity_scan_toks(rel: &str, src: &str, toks: &[Tok]) -> (usize, Vec<PurityHit>) {
    let src_lines: Vec<&str> = src.lines().collect();
    let starts = line_starts(src);
    let ctx = PurityCtx { rel, src, src_lines: &src_lines, starts: &starts, toks };
    let mut exports = 0usize;
    let mut hits = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if let Some((func, after_name)) = match_export_head(src, toks, i)
            && let Some(body_open) = find_body_open(toks, after_name)
            && let Some(body_end) = rustlex::close_of(toks, body_open)
        {
            exports += 1;
            purity_scan_body(&ctx, &func, body_open + 1, body_end - 1, &mut hits);
            i = body_end;
            continue;
        }
        i += 1;
    }
    (exports, hits)
}

/// Scan one boundary source file for purity violations in exported `extern "C"` functions.
/// Returns `(exports_checked, hits)`.
#[cfg(test)]
fn purity_scan_file(rel: &str, src: &str) -> Result<(usize, Vec<PurityHit>), String> {
    let (_, toks) = rustlex::lex(src).ok_or_else(|| format!("{rel}: could not lex source for purity check"))?;
    Ok(purity_scan_toks(rel, src, &toks))
}

fn parse_purity_accepted(text: &str) -> Result<BTreeMap<(String, String, String), usize>, String> {
    let mut out = BTreeMap::new();
    let mut prev: Option<(String, String, String)> = None;
    for (k, raw) in text.lines().enumerate() {
        let l = raw.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("file\t") {
            continue;
        }
        let fields: Vec<&str> = l.split('\t').collect();
        if fields.len() != 4 || fields.iter().any(|x| x.trim().is_empty()) {
            return Err(format!("{PURITY_ACCEPTED}:{}: want 4 tab-separated fields: file, func, kind, count", k + 1));
        }
        let count: usize = fields[3]
            .parse()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("{PURITY_ACCEPTED}:{}: count must be a positive integer", k + 1))?;
        let key = (fields[0].to_string(), fields[1].to_string(), fields[2].to_string());
        if let Some(p) = &prev
            && key <= *p
        {
            return Err(format!("{PURITY_ACCEPTED}:{}: rows must be strictly sorted and unique by (file, func, kind)", k + 1));
        }
        prev = Some(key.clone());
        out.insert(key, count);
    }
    Ok(out)
}

fn purity_judge(hits: &[PurityHit], accepted: &BTreeMap<(String, String, String), usize>) -> Vec<String> {
    let mut grouped: BTreeMap<(String, String, String), Vec<&PurityHit>> = BTreeMap::new();
    for h in hits {
        grouped.entry((h.file.clone(), h.func.clone(), h.kind.clone())).or_default().push(h);
    }
    let mut errors = Vec::new();
    for (key, group) in &grouped {
        let allow = accepted.get(key).copied().unwrap_or(0);
        for h in group.iter().skip(allow) {
            errors.push(format!("{}:{}: {} (in `{}`)", h.file, h.line, h.msg, h.func));
        }
    }
    for (key, &allow) in accepted {
        let found = grouped.get(key).map_or(0, Vec::len);
        if found < allow {
            if found == 0 {
                errors.push(format!("{PURITY_ACCEPTED}: stale row `{}\t{}\t{}\t{allow}` (no longer violates; remove it)", key.0, key.1, key.2));
            } else {
                errors.push(format!("{PURITY_ACCEPTED}: stale row `{}\t{}\t{}\t{allow}` (only {found} remaining; lower count to {found})", key.0, key.1, key.2));
            }
        }
    }
    errors
}

/// Translation-layer purity: conversions and one call only (implementation-plan.md §8.2).
pub fn purity(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    rust_files(&root.join("crates/boundary/src/posix"), &mut files);
    // The native C ABI's exports follow the same discipline (D-X.10); its helpers (`abi.rs`,
    // `types.rs`) hold no exports, so only export bodies are checked there too.
    rust_files(&root.join("crates/boundary/src/native"), &mut files);
    files.sort();
    let mut total_exports = 0usize;
    let mut hits = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let src = crate::repo_cache::read_to_string(f)?;
        let lexed = lex_cached(f, &src).ok_or_else(|| format!("{rel}: could not lex source for purity check"))?;
        let (n, file_hits) = purity_scan_toks(&rel, &src, &lexed.1);
        total_exports += n;
        hits.extend(file_hits);
    }
    let mut errors = Vec::new();
    if total_exports == 0 {
        errors.push("purity: 0 exported functions scanned".into());
    }
    let accepted_text = crate::repo_cache::read_to_string(&root.join(PURITY_ACCEPTED))
        .map_err(|e| format!("{PURITY_ACCEPTED}: {e}"))?;
    let accepted = parse_purity_accepted(&accepted_text)?;
    errors.extend(purity_judge(&hits, &accepted));
    // One engine per grammar: no loop over C text in a boundary function, no unlisted tier-named function.
    errors.extend(crate::engine_lint::check(root)?);
    if errors.is_empty() {
        println!("purity: ok ({} files, {total_exports} exports, {} legacy rows)", files.len(), accepted.len());
        Ok(())
    } else {
        report("purity", files.len(), errors)
    }
}

fn strip_lint_attrs(mut s: &str) -> &str {
    loop {
        let t = s.trim_start();
        if (t.starts_with("#[allow(") || t.starts_with("#[expect("))
            && let Some(end) = t.find(']')
        {
            s = &t[end + 1..];
            continue;
        }
        return t;
    }
}

/// Identifiers forbidden inside an `UNSAFE(extern)` call block: slice creation, transmutation,
/// raw memory operations, unchecked constructors, and inline assembly belong in their own audited
/// categories, never under `extern`.
const EXTERN_FORBIDDEN_IDENTS: &[&str] = &[
    "from_raw_parts",
    "from_raw_parts_mut",
    "transmute",
    "transmute_copy",
    "copy_nonoverlapping",
    "write_bytes",
    "read_volatile",
    "write_volatile",
    "read_unaligned",
    "write_unaligned",
    "drop_in_place",
    "unreachable_unchecked",
    "assume_init",
    "assume_init_read",
    "assume_init_ref",
    "assume_init_mut",
    "assume_init_drop",
    "from_utf8_unchecked",
    "from_utf8_unchecked_mut",
    "get_unchecked",
    "get_unchecked_mut",
    "new_unchecked",
    "asm",
    "global_asm",
    "naked_asm",
];

const EXTERN_FORBIDDEN_PTR_METHODS: &[&str] = &[
    "read",
    "write",
    "offset",
    "byte_offset",
    "byte_add",
    "byte_sub",
    "copy_to",
    "copy_from",
    "copy_to_nonoverlapping",
    "copy_from_nonoverlapping",
];

/// Whether `toks[i]` (`unsafe`) starts a safe function-pointer type (`unsafe fn(` or
/// `unsafe extern ["..."] fn(`) rather than an unsafe block, item, or extern block.
fn is_fn_ptr_type_unsafe(src: &str, toks: &[Tok], i: usize) -> bool {
    if !is_ident(src, toks[i], "unsafe") {
        return false;
    }
    let mut j = i + 1;
    if toks.get(j).is_some_and(|&t| is_ident(src, t, "extern")) {
        j += 1;
        if toks.get(j).is_some_and(|t| t.kind == Kind::Lit) {
            j += 1;
        }
    }
    toks.get(j).is_some_and(|&t| is_ident(src, t, "fn"))
        && toks.get(j + 1).is_some_and(|t| t.kind == Kind::Punct(b'('))
}

/// 1-based line ranges `(start_line, end_line)` of all `unsafe extern ... { ... }` blocks.
fn extern_block_line_spans(src: &str, toks: &[Tok], starts: &[usize]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if is_ident(src, toks[i], "unsafe") && toks.get(i + 1).is_some_and(|&t| is_ident(src, t, "extern")) {
            let mut b = i + 2;
            if toks.get(b).is_some_and(|t| t.kind == Kind::Lit) {
                b += 1;
            }
            if toks.get(b).is_some_and(|t| t.kind == Kind::Punct(b'{'))
                && let Some(end) = rustlex::close_of(toks, b)
            {
                spans.push((byte_line(starts, toks[i].start), byte_line(starts, toks[end - 1].end)));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    spans
}

/// Reject any `safe fn` inside an `unsafe extern` block whose parameter list contains `*const` or `*mut`.
fn safe_extern_raw_ptr_errors(rel: &str, src: &str, toks: &[Tok], starts: &[usize]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if is_ident(src, toks[i], "unsafe") && toks.get(i + 1).is_some_and(|&t| is_ident(src, t, "extern")) {
            let mut b = i + 2;
            if toks.get(b).is_some_and(|t| t.kind == Kind::Lit) {
                b += 1;
            }
            if toks.get(b).is_some_and(|t| t.kind == Kind::Punct(b'{'))
                && let Some(end) = rustlex::close_of(toks, b)
            {
                let mut k = b + 1;
                while k + 3 < end - 1 {
                    if is_ident(src, toks[k], "safe")
                        && is_ident(src, toks[k + 1], "fn")
                        && toks[k + 2].kind == Kind::Ident
                        && toks[k + 3].kind == Kind::Punct(b'(')
                        && let Some(pe) = rustlex::close_of(toks, k + 3)
                    {
                        let has_raw = toks[k + 4..pe - 1].windows(2).any(|w| {
                            w[0].kind == Kind::Punct(b'*')
                                && w[1].kind == Kind::Ident
                                && matches!(tok_str(src, w[1]), "const" | "mut")
                        });
                        if has_raw {
                            let ln = byte_line(starts, toks[k].start);
                            errors.push(format!(
                                "{rel}:{ln}: `safe fn {}` in `unsafe extern` takes a raw pointer parameter; remove `safe`",
                                tok_str(src, toks[k + 2])
                            ));
                        }
                        k = pe;
                        continue;
                    }
                    k += 1;
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    errors
}

/// Validate an `UNSAFE(extern)` `unsafe { ... }` block on 0-based line `line0`: it must call an
/// FFI function and must not contain slice/transmute/pointer-deref/unchecked operations.
fn check_extern_call_block(src: &str, toks: &[Tok], starts: &[usize], line0: usize) -> Result<(), String> {
    let target_ln = line0 + 1;
    let mut found = false;
    for i in 0..toks.len().saturating_sub(1) {
        if !is_ident(src, toks[i], "unsafe")
            || toks[i + 1].kind != Kind::Punct(b'{')
            || byte_line(starts, toks[i].start) != target_ln
        {
            continue;
        }
        found = true;
        let Some(end) = rustlex::close_of(toks, i + 1) else {
            return Err("unclosed `extern` unsafe block".to_string());
        };
        let inner = &toks[i + 2..end - 1];
        let mut has_ffi_call = false;
        for (k, &t) in inner.iter().enumerate() {
            if t.kind == Kind::Punct(b'*') {
                let is_raw_ty = inner
                    .get(k + 1)
                    .is_some_and(|&n| n.kind == Kind::Ident && matches!(tok_str(src, n), "const" | "mut"));
                let is_mul = k > 0 && is_purity_operand(src, inner[k - 1]);
                if !is_raw_ty && !is_mul {
                    return Err("pointer dereference `*` is not permitted in an `extern` unsafe block".to_string());
                }
                continue;
            }
            if t.kind != Kind::Ident {
                continue;
            }
            let w = tok_str(src, t);
            if w == "unsafe" && !is_fn_ptr_type_unsafe(src, inner, k) {
                return Err("nested `unsafe` is not permitted in an `extern` unsafe block".to_string());
            }
            if EXTERN_FORBIDDEN_IDENTS.contains(&w) {
                return Err(format!("`{w}` is not permitted in an `extern` unsafe block"));
            }
            if k >= 1
                && inner[k - 1].kind == Kind::Punct(b'.')
                && inner.get(k + 1).is_some_and(|n| n.kind == Kind::Punct(b'('))
                && EXTERN_FORBIDDEN_PTR_METHODS.contains(&w)
            {
                return Err(format!("pointer method `.{w}()` is not permitted in an `extern` unsafe block"));
            }
            if k >= 3
                && inner[k - 1].kind == Kind::Punct(b':')
                && inner[k - 2].kind == Kind::Punct(b':')
                && is_ident(src, inner[k - 3], "ptr")
                && matches!(w, "read" | "write" | "copy" | "replace" | "swap" | "offset" | "add" | "sub")
            {
                return Err(format!("`ptr::{w}` is not permitted in an `extern` unsafe block"));
            }
            if inner.get(k + 1).is_some_and(|n| n.kind == Kind::Punct(b'('))
                && (k == 0 || (inner[k - 1].kind != Kind::Punct(b'.') && !is_ident(src, inner[k - 1], "fn")))
            {
                let prev_mod = (k >= 3
                    && inner[k - 1].kind == Kind::Punct(b':')
                    && inner[k - 2].kind == Kind::Punct(b':')
                    && inner[k - 3].kind == Kind::Ident)
                    .then(|| tok_str(src, inner[k - 3]));
                let is_ffi = matches!(prev_mod, Some("ffi" | "ffi_sys"))
                    || (prev_mod == Some("caller_alloc") && matches!(w, "fwrite" | "strlen" | "strnlen"))
                    || (prev_mod == Some("arch") && w.starts_with("niji_"))
                    || w.starts_with("niji_")
                    || matches!(w, "c_malloc" | "c_calloc" | "c_realloc" | "c_free" | "compat_ctype_store" | "fwrite" | "strlen" | "strnlen");
                if is_ffi {
                    has_ffi_call = true;
                }
            }
        }
        if !has_ffi_call {
            return Err("an `extern` unsafe block must call an FFI function".to_string());
        }
    }
    if !found {
        return Err("could not locate `extern` unsafe block".to_string());
    }
    Ok(())
}

/// `(1-based line, "allow" | "expect")` for every attribute enabling `unsafe_code`.
fn unsafe_code_attrs_in(src: &str, toks: &[Tok], starts: &[usize]) -> Vec<(usize, &'static str)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let Some(end) = skip_attr(toks, i, toks.len()) else {
            i += 1;
            continue;
        };
        let mut br = i + 1;
        if toks.get(br).is_some_and(|t| t.kind == Kind::Punct(b'!')) {
            br += 1;
        }
        let mut k = br + 1;
        while k + 1 < end - 1 {
            if toks[k].kind == Kind::Ident
                && matches!(tok_str(src, toks[k]), "allow" | "expect")
                && toks[k + 1].kind == Kind::Punct(b'(')
                && let Some(pe) = rustlex::close_of(toks, k + 1)
            {
                let attr = if tok_str(src, toks[k]) == "expect" { "expect" } else { "allow" };
                if toks[k + 2..pe - 1].iter().any(|&t| is_ident(src, t, "unsafe_code")) {
                    out.push((byte_line(starts, toks[i].start), attr));
                }
                k = pe;
                continue;
            }
            k += 1;
        }
        i = end;
    }
    out
}

struct UnsafeFileCtx<'a> {
    dir: &'a Path,
    f: &'a Path,
    rel: &'a str,
    rel_root: &'a str,
    is_boundary: bool,
    is_native: bool,
    src: &'a str,
    src_lines: &'a [&'a str],
    code_lines: &'a [&'a str],
    toks: &'a [Tok],
    starts: &'a [usize],
    asm: &'a [(usize, &'static str)],
}

fn audit_native_site(ctx: &UnsafeFileCtx<'_>, n: usize, line: &str, counts: &mut BTreeMap<String, usize>, errors: &mut Vec<String>) {
    let l = strip_lint_attrs(line);
    let section = l == "#[unsafe(link_section = \"\")]" && ctx.src_lines.get(n).is_some_and(|s| strip_lint_attrs(s) == NATIVE_SECTION);
    let form = section || ["unsafe extern \"\"", "unsafe impl GlobalAlloc", "unsafe fn ", "unsafe {", "#[unsafe(no_mangle)]"].iter().any(|p| l.starts_with(p));
    if ctx.rel != NATIVE_FILE {
        errors.push(format!("{}:{}: niji-native permits `unsafe` only in {NATIVE_FILE}", ctx.f.display(), n + 1));
    } else if !form {
        errors.push(format!("{}:{}: `unsafe` form not in category `{NATIVE_CATEGORY}`", ctx.f.display(), n + 1));
    } else {
        match tag_above(ctx.src_lines, n, 6) {
            Some(t) if t == NATIVE_CATEGORY => *counts.entry(t).or_default() += 1,
            Some(t) => errors.push(format!("{}:{}: site is `{NATIVE_CATEGORY}` but documented as UNSAFE({t})", ctx.f.display(), n + 1)),
            None => errors.push(format!("{}:{}: undocumented unsafe site (needs `// UNSAFE({NATIVE_CATEGORY}): why`)", ctx.f.display(), n + 1)),
        }
    }
}

fn classify_boundary_site(ctx: &UnsafeFileCtx<'_>, n: usize, line: &str, extern_spans: &[(usize, usize)], errors: &mut Vec<String>) -> Option<(&'static str, &'static [&'static str])> {
    let ln = n + 1;
    let l = line.trim();
    if extern_spans.iter().any(|&(s, e)| ln > s && ln < e) && l.contains("unsafe fn ") && !l.contains("unsafe {") {
        return None;
    }
    let is_extern_header = extern_spans.iter().any(|&(s, _)| s == ln);
    let is_unsafe_fn = l.contains("unsafe fn ") || (l.contains("unsafe extern") && l.contains(" fn "));
    if is_extern_header {
        Some(("extern", &["src/ffi.rs", "src/ffi_sys.rs", "src/ffi_sys_aarch64.rs", "src/caller_alloc.rs", "src/arch/"]))
    } else if l.contains("unsafe(no_mangle)") || l.contains("unsafe(export_name") {
        Some(("export", &["src/export.rs", "src/data.rs", "src/ld.rs", "src/ld/entry.rs", "src/ld/tls.rs", "src/ldconfig.rs", "src/localedef.rs"]))
    } else if l.contains("unsafe impl") {
        Some(("allocator", ALLOCATOR_FILES))
    } else if l.contains("unsafe {") && is_asm_block(ctx.asm, n) && ctx.rel == "src/hot/fpregs.rs" {
        Some(("machine-register", &["src/hot/fpregs.rs"]))
    } else if l.contains("unsafe {") && is_asm_block(ctx.asm, n) {
        Some(("tb-field", &["src/tb.rs"]))
    } else if l.contains("unsafe {") && tag_above(ctx.src_lines, n, 6).as_deref() == Some("process-flag") {
        let body = block_body(ctx.code_lines, n);
        if !PROCESS_FLAG_READS.iter().any(|&(file, read)| file == ctx.rel && read == body) {
            let allowed: Vec<String> = PROCESS_FLAG_READS.iter().map(|(file, read)| format!("`{read}` in {file}")).collect();
            errors.push(format!("{}:{}: a `process-flag` block may only be one of {} (D-X.58, D-X.156)", ctx.f.display(), n + 1, allowed.join(", ")));
        }
        Some(("process-flag", &PROCESS_FLAG_FILES))
    } else if (is_unsafe_fn || l.contains("unsafe {")) && ctx.rel.starts_with("src/hot/") {
        Some(("hot-kernel", &["src/hot/"]))
    } else if l.contains("unsafe {") && tag_above(ctx.src_lines, n, 6).as_deref() == Some("extern") {
        if let Err(msg) = check_extern_call_block(ctx.src, ctx.toks, ctx.starts, n) {
            errors.push(format!("{}:{}: {msg}", ctx.f.display(), n + 1));
        }
        Some(("extern", &["src/"]))
    } else if is_unsafe_fn || l.contains("unsafe {") {
        Some(("slice", &["src/conv.rs", "src/strz.rs", "src/heap.rs", "src/tb.rs", "src/runtime.rs", "src/bootstrap.rs", "src/ld.rs", "src/ldconfig.rs", "src/ld/", "src/trusted.rs", "src/dlerr.rs", "src/posix/", "src/native/", "src/selftest/failalloc.rs"]))
    } else {
        errors.push(format!("{}:{}: `unsafe` form not in any permitted category", ctx.f.display(), n + 1));
        None
    }
}

fn audit_unsafe_attrs(ctx: &UnsafeFileCtx<'_>, errors: &mut Vec<String>) {
    for (ln, attr) in unsafe_code_attrs_in(ctx.src, ctx.toks, ctx.starts) {
        let n = ln - 1;
        if ctx.is_native {
            if ctx.rel != NATIVE_FILE {
                errors.push(format!("{}:{ln}: #[{attr}(unsafe_code)] outside {NATIVE_FILE}", ctx.f.display()));
            } else if tag_above(ctx.src_lines, n, 4).as_deref() != Some(NATIVE_CATEGORY) {
                errors.push(format!("{}:{ln}: #[{attr}(unsafe_code)] without an UNSAFE({NATIVE_CATEGORY}) comment", ctx.f.display()));
            }
            continue;
        }
        if !ctx.is_boundary {
            errors.push(format!("{}:{ln}: #[{attr}(unsafe_code)] outside niji-boundary", ctx.f.display()));
            continue;
        }
        if !tag_above(ctx.src_lines, n, 4).is_some_and(|t| CATEGORIES.contains(&t.as_str())) {
            errors.push(format!("{}:{ln}: #[{attr}(unsafe_code)] without an UNSAFE(<category>) comment", ctx.f.display()));
        }
    }
}

fn audit_unsafe_file(ctx: &UnsafeFileCtx<'_>, counts: &mut BTreeMap<String, usize>, errors: &mut Vec<String>) {
    if !ctx.dir.ends_with("xtask") {
        errors.extend(safe_extern_raw_ptr_errors(ctx.rel_root, ctx.src, ctx.toks, ctx.starts));
    }
    let extern_spans = extern_block_line_spans(ctx.src, ctx.toks, ctx.starts);
    for (n, line) in ctx.code_lines.iter().enumerate() {
        if !words(line).any(|w| w == "unsafe") {
            continue;
        }
        let ln = n + 1;
        let has_non_fnptr_unsafe = ctx.toks.iter().enumerate().any(|(ti, &t)| {
            is_ident(ctx.src, t, "unsafe") && byte_line(ctx.starts, t.start) == ln && !is_fn_ptr_type_unsafe(ctx.src, ctx.toks, ti)
        });
        if !has_non_fnptr_unsafe {
            continue;
        }
        if let Some(e) = raw_link_section(ctx.dir, ctx.rel, line.trim(), ctx.is_native) {
            errors.push(format!("{}:{}: {e}", ctx.f.display(), ln));
            continue;
        }
        if line.contains("link_section") && !ctx.is_native {
            *counts.entry(PLACEMENT_CATEGORY.to_string()).or_default() += 1;
            continue;
        }
        if ctx.is_native {
            audit_native_site(ctx, n, line, counts, errors);
            continue;
        }
        if !ctx.is_boundary {
            errors.push(format!("{}:{}: `unsafe` outside niji-boundary is forbidden", ctx.f.display(), ln));
            continue;
        }
        if ctx.rel.starts_with("tests/") {
            errors.push(format!("{}:{}: tests may not use `unsafe`", ctx.f.display(), ln));
            continue;
        }
        let Some((cat, allowed_in)) = classify_boundary_site(ctx, n, line, &extern_spans, errors) else { continue };
        if ctx.rel == "src/hot/fpregs.rs" && cat != "machine-register" {
            errors.push(format!("{}:{}: only category `machine-register` is permitted in {} (D-X.44)", ctx.f.display(), ln, ctx.rel));
        }
        let once_helper = cat == "export" && ctx.rel == ONCE_HELPER_FILE && next_fn_name(ctx.code_lines, n).is_some_and(|f| ONCE_HELPERS.contains(&f));
        if !once_helper && !allowed_in.iter().any(|a| ctx.rel.starts_with(a)) {
            errors.push(format!("{}:{}: category `{cat}` is not permitted in {}", ctx.f.display(), ln, ctx.rel));
        }
        match tag_above(ctx.src_lines, n, 6) {
            Some(t) if CATEGORIES.contains(&t.as_str()) => {
                if t != cat && !(cat == "slice" && t == "allocator" && ALLOCATOR_FILES.contains(&ctx.rel)) {
                    errors.push(format!("{}:{}: site is `{cat}` but documented as UNSAFE({t})", ctx.f.display(), ln));
                }
                *counts.entry(t).or_default() += 1;
            }
            Some(t) => errors.push(format!("{}:{}: unknown unsafe category `{t}`", ctx.f.display(), ln)),
            None => errors.push(format!("{}:{}: undocumented unsafe site (needs `// UNSAFE(<category>): why`)", ctx.f.display(), ln)),
        }
    }
    audit_unsafe_attrs(ctx, errors);
}

/// The unsafe policy (implementation-plan.md §2.1):
/// * every crate except niji-boundary and niji-native (and xtask) declares
///   `#![forbid(unsafe_code)]` and contains no `unsafe`;
/// * niji-boundary declares `#![deny(unsafe_code)]`; each `unsafe` site belongs to one of the
///   five categories (*tb-field*: the one inline `%fs` load), sits in a
///   file where that category is permitted, and carries an
///   `// UNSAFE(<category>)` comment (plus clippy's `SAFETY:` text for blocks);
/// * niji-native (D-X.10) declares `#![deny(unsafe_code)]` at its root and
///   `#![forbid(unsafe_code)]` in every other file (modules and examples) except `src/ffi.rs`,
///   the only file with `unsafe`, each site documented as `// UNSAFE(native)`.
/// * no Rust file contains inline assembly except that *tb-field* block in boundary/src/tb.rs.
pub fn unsafe_audit(root: &Path) -> Result<(), String> {
    const SEALED: &[&str] = &["__from_kernel", "__kernel_update", "__set_len"];
    const SEALED_OK: &[&str] = &["crates/kernel/src/", "crates/kernel/tests/", "crates/boundary/src/sys.rs"];
    let mut errors = Vec::new();
    let mut checked = 0;
    let mut asm_sites = 0usize;
    let mut counts = BTreeMap::<String, usize>::new();
    let crates_dir = root.join("crates");
    let crate_entries = crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?;
    let mut dirs: Vec<PathBuf> = crate_entries
        .iter()
        .filter(|(_, is_dir)| *is_dir)
        .map(|(p, _)| p.clone())
        .collect();
    dirs.push(root.join("xtask"));
    dirs.sort();
    for dir in &dirs {
        let is_boundary = dir.ends_with("boundary");
        let is_native = dir.ends_with("native");
        let lib = if dir.ends_with("xtask") { dir.join("src/main.rs") } else { dir.join("src/lib.rs") };
        if let Ok(text) = crate::repo_cache::read_to_string(&lib) {
            let want = if is_boundary || is_native { "#![deny(unsafe_code)]" } else { "#![forbid(unsafe_code)]" };
            if !text.contains(want) {
                errors.push(format!("{}: missing {want}", lib.display()));
            }
        }
        let mut files = Vec::new();
        rust_files(dir, &mut files);
        let build_path = dir.join("build.rs");
        if let Ok(build) = crate::repo_cache::read_to_string(&build_path)
            && build.contains("unsafe")
            && words(&strip_marked_cached(&build_path, &build).0).any(|w| w == "unsafe")
        {
            errors.push(format!("{}: `unsafe` in a build script", build_path.display()));
        }
        for f in &files {
            checked += 1;
            let src = crate::repo_cache::read_to_string(f)?;
            let rel = f.strip_prefix(dir).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let rel_root = f.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let has_unsafe = src.contains("unsafe");
            let has_asm = src.contains("asm");
            let check_sealed = !SEALED_OK.iter().any(|ok| rel_root.starts_with(ok));
            let has_sealed = check_sealed && SEALED.iter().any(|name| src.contains(name));
            let needs_native_forbid = is_native && rel != "src/lib.rs" && rel != NATIVE_FILE && rel != "build.rs";
            if !has_unsafe && !has_asm && !has_sealed && !needs_native_forbid && rel_root != MACHINE_REGISTER_FILE {
                continue;
            }
            let stripped = strip_marked_cached(f, &src);
            let code = stripped.0.as_str();
            let code_lines: Vec<&str> = code.lines().collect();
            let lexed = if has_unsafe || has_asm {
                Some(lex_cached(f, &src).ok_or_else(|| format!("{}: could not lex source", f.display()))?)
            } else {
                None
            };
            let starts = if lexed.is_some() { line_starts(&src) } else { Vec::new() };
            let asm = if has_asm {
                let toks = &lexed.as_ref().expect("lexed").1;
                asm_lines_in(&src, toks, &starts)
            } else {
                Vec::new()
            };
            if rel != "build.rs" {
                if needs_native_forbid && !code.lines().any(|l| l.trim() == "#![forbid(unsafe_code)]") {
                    errors.push(format!("{}: missing #![forbid(unsafe_code)] (niji-native allows unsafe code only in {NATIVE_FILE})", f.display()));
                }
                if has_unsafe {
                    let toks = &lexed.as_ref().expect("lexed").1;
                    let src_lines: Vec<&str> = src.lines().collect();
                    let ctx = UnsafeFileCtx { dir, f, rel: &rel, rel_root: &rel_root, is_boundary, is_native, src: &src, src_lines: &src_lines, code_lines: &code_lines, toks, starts: &starts, asm: &asm };
                    audit_unsafe_file(&ctx, &mut counts, &mut errors);
                }
            }
            for &(ln, name) in &asm {
                let n = ln - 1;
                let in_unsafe = (n.saturating_sub(2)..=n).any(|k| code_lines.get(k).is_some_and(|l| l.contains("unsafe {")));
                if name == "asm" && rel_root == "crates/boundary/src/tb.rs" && in_unsafe {
                    asm_sites += 1;
                } else if name == "asm" && rel_root == MACHINE_REGISTER_FILE && in_unsafe {
                    // Counted by the category audit above; the templates are checked below.
                } else {
                    errors.push(format!("{rel_root}:{ln}: inline assembly outside the tb-field and machine-register sites (plan S2/S3, D-X.44: machine code belongs in csys/)"));
                }
            }
            if rel_root == MACHINE_REGISTER_FILE {
                errors.extend(machine_register_templates(&rel_root, &src));
            }
            if has_sealed {
                for (n, line) in code_lines.iter().enumerate() {
                    for name in SEALED {
                        if words(line).any(|w| w == *name) {
                            errors.push(format!("{rel_root}:{}: sealed constructor `{name}` used outside the Sys implementation (D-X.9)", n + 1));
                        }
                    }
                }
            }
        }
    }
    if asm_sites > 1 || counts.get("tb-field").copied().unwrap_or(0) > 1 {
        errors.push(format!("{asm_sites} inline-assembly sites: category tb-field permits exactly one (crates/boundary/src/tb.rs `read`)"));
    }
    if errors.is_empty() {
        let summary: Vec<String> = counts.iter().map(|(k, v)| format!("{k}={v}")).collect();
        println!("unsafe-audit: ok ({checked} files; unsafe sites by category: {})", if summary.is_empty() { "none".into() } else { summary.join(", ") });
        Ok(())
    } else {
        report("unsafe-audit", checked, errors)
    }
}

/// The C syscall layer's rules (csys/README.md, implementation-plan.md §2.5).
pub fn csys_audit(root: &Path) -> Result<(), String> {
    const FORBIDDEN: &[&str] = &["if", "else", "switch", "for", "while", "do", "goto", "errno", "case", "default"];
    const INCLUDES: &[&str] = &["\"niji_csys.h\"", "\"niji_sys.h\"", "\"niji_sysnr.h\"", "\"niji_raw.h\"", "<stddef.h>", "<stdint.h>", "<stdarg.h>"];
    let mut files = Vec::new();
    crate::repo_cache::walk_all(&root.join("csys/src"), &mut files);
    crate::repo_cache::walk_all(&root.join("csys/include"), &mut files);
    files.sort();
    let mut errors = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        match f.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "S" => {
                if !rel.starts_with("csys/src/machine/") {
                    errors.push(format!("{rel}: assembly is permitted only under csys/src/machine/"));
                }
                continue;
            }
            "c" | "h" => {}
            _ => {
                errors.push(format!("{rel}: unexpected file type in the C layer"));
                continue;
            }
        }
        let raw = crate::repo_cache::read_to_string(f)?;
        for (n, l) in raw.lines().enumerate() {
            if let Some(inc) = l.trim().strip_prefix("#include")
                && !INCLUDES.contains(&inc.trim()) {
                    errors.push(format!("{rel}:{}: include {} not permitted (freestanding layer)", n + 1, inc.trim()));
                }
        }
        let stripped = strip_marked_cached(f, &raw);
        let code = stripped.0.as_str();
        let adapter = rel.starts_with("csys/src/adapter/");
        let mut depth = 0usize;
        let mut statements = 0usize;
        for (n, line) in code.lines().enumerate() {
            let l = line.trim();
            if l.starts_with('#') {
                continue;
            }
            for w in words(l) {
                if FORBIDDEN.contains(&w) {
                    errors.push(format!("{rel}:{}: `{w}` is logic; the C layer holds single-statement wrappers only", n + 1));
                }
            }
            if l.contains('?') {
                errors.push(format!("{rel}:{}: `?:` is logic", n + 1));
            }
            for ch in l.chars() {
                match ch {
                    '{' => {
                        depth += 1;
                        if depth == 1 {
                            statements = 0;
                        }
                    }
                    '}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 && statements > 1 && !adapter {
                            errors.push(format!("{rel}:{}: function body has {statements} statements; wrappers are one statement", n + 1));
                        }
                    }
                    ';' if depth == 1 => statements += 1,
                    _ => {}
                }
            }
        }
    }
    report("csys-audit", files.len(), errors)
}

/// Names that write the process environment through the library (or its `environ`).
const ENV_WRITERS: &[&str] = &["setenv", "putenv", "unsetenv", "clearenv"];

/// Calls that run their closure in a child process of its own (a re-executed test or a fork).
fn is_child_runner(name: &str) -> bool {
    name.starts_with("in_child") || name.starts_with("alone")
}

/// `(name, byte offset)` of each `name(` call on a stripped line; `fn name(` definitions and
/// `environ::name(` calls (the legacy functions on a caller-owned `EnvState`, never on the
/// process's `environ`) are left out.
fn call_names(line: &str) -> Vec<(&str, usize)> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let before = line[..s].trim_end();
            if b.get(i) == Some(&b'(') && !before.ends_with("fn") && !before.ends_with("environ::") {
                out.push((&line[s..i], s));
            }
        } else {
            i += 1;
        }
    }
    out
}

/// In-process environment writes in test binaries that also start processes (the
/// library's `environ` IS the process's, so a `setenv` racing a `cc` spawn from another test
/// thread tears the array the child is started with). A write must run inside an `in_child(..)` /
/// `alone(..)` closure (a process of its own), or carry `// env-ok: <why it cannot race>` on its
/// line or the line above. A helper whose body writes is itself a writer: its callers are checked.
pub fn env_audit(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let crates_dir = root.join("crates");
    for (p, _) in crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?
        .iter()
    {
        rust_files(&p.join("tests"), &mut files);
    }
    files.sort();
    const SPAWN_KEYS: &[&str] = &["Command::new", "current_exe", "posix_spawn", "fork(", "in_child(", "alone("];
    let mut errors = Vec::new();
    let mut scanned = 0;
    for f in &files {
        let Ok(src) = crate::repo_cache::read_to_string(f) else { continue };
        if !SPAWN_KEYS.iter().any(|k| src.contains(k)) {
            continue;
        }
        let stripped_arc = strip_marked_cached(f, &src);
        let stripped = stripped_arc.0.as_str();
        let spawns = SPAWN_KEYS.iter().any(|k| stripped.contains(k));
        if !spawns {
            continue;
        }
        scanned += 1;
        let orig: Vec<&str> = src.lines().collect();
        let lines: Vec<&str> = stripped.lines().collect();
        // Function spans (name, first line, last line), by brace depth.
        let mut spans: Vec<(String, usize, usize)> = Vec::new();
        {
            let mut depth = 0i32;
            let mut open: Vec<(String, usize, i32)> = Vec::new();
            let mut pending: Option<(String, usize)> = None;
            for (n, l) in lines.iter().enumerate() {
                if let Some(p) = l.find("fn ") {
                    let name: String = l[p + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    if !name.is_empty() && (p == 0 || !l.as_bytes()[p - 1].is_ascii_alphanumeric()) {
                        pending = Some((name, n));
                    }
                }
                for c in l.chars() {
                    match c {
                        '{' => {
                            if let Some((nm, st)) = pending.take() {
                                open.push((nm, st, depth));
                            }
                            depth += 1;
                        }
                        '}' => {
                            depth -= 1;
                            if let Some((nm, st, _)) = open.pop_if(|o| o.2 == depth) {
                                spans.push((nm, st, n));
                            }
                        }
                        ';' if !l.contains('{') => pending = None, // `fn x();` has no body
                        _ => {}
                    }
                }
            }
        }
        // Writers: the base names plus every function whose body calls one (to a fixpoint).
        // The innermost function around a line decides which body a call belongs to.
        let innermost = |n: usize| spans.iter().filter(|s| s.1 <= n && n <= s.2).min_by_key(|s| s.2 - s.1);
        let is_test = |s: &(String, usize, usize)| (s.1.saturating_sub(3)..=s.1).any(|k| orig[k].contains("#[test]"));
        // Child runners: `in_child*`/`alone*`, and any helper that re-executes this binary.
        let runners: Vec<String> = spans.iter().filter(|s| !is_test(s) && (s.1..=s.2).any(|n| lines[n].contains("current_exe"))).map(|s| s.0.clone()).collect();
        let is_runner = |c: &str| is_child_runner(c) || runners.iter().any(|r| r == c);
        // Lines whose environment write lands in a child: inside a runner's closure (or its
        // arguments), or excused by `// env-ok:`.
        let protected: Vec<bool> = {
            let (mut depth, mut open, mut pend, mut par) = (0i32, Vec::<i32>::new(), false, 0i32);
            lines.iter().enumerate().map(|(n, l)| {
                // A runner call, or the branch only the re-executed child takes (`if .. probe() {`).
                let mut start = call_names(l).into_iter().find(|(c, _)| is_runner(c)).map(|(_, p)| p);
                let probe_branch = start.is_none() && l.contains("if ") && l.contains("probe()");
                if probe_branch {
                    start = l.find("if ");
                }
                // A held `env_lock()` guard serialises the whole function against every spawn.
                let locked = innermost(n).is_some_and(|s| (s.1..n).any(|m| call_names(lines[m]).iter().any(|(c, _)| c.starts_with("env_lock"))));
                let inside = locked || !open.is_empty() || pend || start.is_some() || orig[n].contains("env-ok:") || (n > 0 && orig[n - 1].contains("env-ok:"));
                for (k, c) in l.char_indices() {
                    if start == Some(k) {
                        pend = true;
                        par = i32::from(probe_branch);
                    }
                    match c {
                        '(' if pend => par += 1,
                        ')' if pend => {
                            par -= 1;
                            if par <= 0 {
                                pend = false;
                            }
                        }
                        '{' => {
                            if pend {
                                open.push(depth);
                                pend = false;
                            }
                            depth += 1;
                        }
                        '}' => {
                            depth -= 1;
                            if open.last() == Some(&depth) {
                                open.pop();
                            }
                        }
                        _ => {}
                    }
                }
                inside
            }).collect()
        };
        let mut writers: Vec<String> = ENV_WRITERS.iter().map(|s| s.to_string()).collect();
        loop {
            let before = writers.len();
            for n in 0..lines.len() {
                let hit = call_names(lines[n]).iter().any(|(c, _)| writers.iter().any(|w| w == c)) || lines[n].contains("environ.store(");
                if hit && !protected[n] && let Some(s) = innermost(n) && !is_test(s) && !writers.contains(&s.0) && n > s.1 {
                    writers.push(s.0.clone());
                }
            }
            if writers.len() == before {
                break;
            }
        }
        let rel = f.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        for (n, l) in lines.iter().enumerate() {
            // The body of a helper that is itself a writer is not checked (its callers are).
            let in_writer_helper = innermost(n).is_some_and(|s| n > s.1 && !is_test(s) && writers.contains(&s.0));
            let writes = call_names(l).iter().any(|(c, _)| writers.iter().any(|w| w == c)) || l.contains("environ.store(") || l.contains("env::set_var(") || l.contains("env::remove_var(");
            if writes && !protected[n] && !in_writer_helper {
                errors.push(format!("{rel}:{}: in-process environment write in a test binary that spawns processes (run it in in_child/alone, or add `// env-ok: <why>`): {}", n + 1, orig[n].trim()));
            }
        }
    }
    report("env-audit", scanned, errors)
}

pub(crate) fn report(what: &str, files: usize, errors: Vec<String>) -> Result<(), String> {
    if errors.is_empty() {
        println!("{what}: ok ({files} files)");
        Ok(())
    } else {
        for e in &errors {
            eprintln!("{e}");
        }
        Err(format!("{} violations", errors.len()))
    }
}

/// Signals whose default action dumps core (signal(7)): a test that expects one of these must not start the core
/// handler for it.
const CORE_SIGNALS: [&str; 21] = [
    "SIGQUIT", "SIGILL", "SIGTRAP", "SIGABRT", "SIGIOT", "SIGBUS", "SIGFPE", "SIGSEGV", "SIGXCPU", "SIGXFSZ", "SIGSYS", "3", "4", "5", "6", "7", "8", "11", "24", "25", "31",
];
/// Signals whose default action ends the process without a core dump.
const PLAIN_SIGNALS: [&str; 18] =
    ["SIGKILL", "SIGTERM", "SIGINT", "SIGHUP", "SIGUSR1", "SIGUSR2", "SIGALRM", "SIGPIPE", "SIGVTALRM", "_", "1", "2", "9", "10", "12", "13", "14", "15"];

/// The argument text after each `pat` up to the closing parenthesis, trimmed.
fn args_after<'a>(text: &'a str, pat: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = text[from..].find(pat) {
        let at = from + p + pat.len();
        let end = text[at..].find(')').map_or(text.len(), |e| at + e);
        out.push(text[at..end].trim());
        from = at;
    }
    out
}

/// (expected-crash sites, expect_crash helper calls) in one test source. Rust: a `.signal(), Some(<core signal>)`
/// assertion or a `Signaled(<x>)` with x not a plain (non-dumping) signal, against `expect_crash()` and
/// `in_child_quiet(` calls. C: expected-signal markers (`<core signal>`) or `WTERMSIG(..) == <core signal>`, against
/// `expect_crash();` calls.
fn crash_counts(path: &Path, src: &str, c: bool) -> (usize, usize) {
    if c {
        let mut sites = src.lines().filter_map(|l| l.split_once("EXPECT-SIGNAL:")).filter(|(_, r)| CORE_SIGNALS.contains(&r.trim().trim_end_matches("*/").trim())).count();
        for l in src.lines().filter(|l| l.contains("WTERMSIG(")) {
            // One site per line: `WTERMSIG(st) == SIGSEGV ? "SIGSEGV" : WTERMSIG(st) == SIGABRT ? ...` names one child.
            sites += usize::from(l.split("== ").skip(1).any(|t| CORE_SIGNALS.iter().any(|s| t.starts_with(s) && !t[s.len()..].starts_with(|ch: char| ch.is_ascii_alphanumeric()))));
        }
        (sites, src.matches("expect_crash();").count())
    } else {
        if !src.contains(".signal(), Some(") && !src.contains("Signaled(") {
            return (0, 0);
        }
        let stripped = strip_marked_cached(path, src);
        let text = stripped.0.as_str();
        let signal = args_after(text, ".signal(), Some(").iter().filter(|a| CORE_SIGNALS.contains(a)).count();
        let signaled = args_after(text, "Signaled(").iter().filter(|a| !PLAIN_SIGNALS.contains(a)).count();
        (signal + signaled, text.matches("expect_crash()").count() + text.matches("in_child_quiet(").count())
    }
}

/// Every test that expects a child to die of a core-dumping signal must make that child non-dumpable
/// first, through `niji_boundary::selftest::expect_crash` / `in_child_quiet` (Rust) or
/// `conformance/c/expect_crash.h` (C). With a pipe `core_pattern`, the kernel invokes the core helper
/// on every dumpable crash even under `RLIMIT_CORE` 0, which can overwhelm a test VM. Per file, the
/// helper calls must be at least the expected-crash sites (a removed
/// call is flagged where the counts were equal; a file whose sites share one helper call, or that probes crashes it
/// does not assert, says why in a `dump-ok: <why>` comment). Scans `crates/*/tests` (Rust and `oracle/*.c`) and
/// `conformance/c`.
pub fn crash_audit(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let c_in = |dir: &Path, out: &mut Vec<PathBuf>| {
        if let Some(entries) = crate::repo_cache::read_dir_entries(dir) {
            out.extend(entries.iter().filter(|(p, is_dir)| !*is_dir && p.extension().is_some_and(|x| x == "c")).map(|(p, _)| p.clone()));
        }
    };
    let crates_dir = root.join("crates");
    for (p, _) in crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?
        .iter()
    {
        rust_files(&p.join("tests"), &mut files);
        c_in(&p.join("tests/oracle"), &mut files);
    }
    c_in(&root.join("conformance/c"), &mut files);
    files.sort();
    let (mut errors, mut total) = (Vec::new(), 0);
    for f in &files {
        let Ok(src) = crate::repo_cache::read_to_string(f) else { continue };
        if src.contains("dump-ok:") {
            continue;
        }
        let (sites, helpers) = crash_counts(f, &src, f.extension().is_some_and(|x| x == "c"));
        total += sites;
        if helpers < sites {
            errors.push(format!(
                "{}: {sites} expected-crash site(s), {helpers} expect_crash call(s): call the helper in the child right before each deliberate crash (or `dump-ok: <why>`)",
                f.strip_prefix(root).unwrap_or(f).display()
            ));
        }
    }
    if errors.is_empty() {
        println!("crash-audit: ok ({total} expected-crash sites in {} files)", files.len());
        Ok(())
    } else {
        for e in &errors {
            eprintln!("{e}");
        }
        Err(format!("crash-audit: {} file(s) without the expect_crash helper", errors.len()))
    }
}

const OPAQUE_ALLOC_NAMES: [&str; 8] = [
    "malloc", "calloc", "realloc", "free", "aligned_alloc", "posix_memalign", "__memcpy_chk", "__memset_chk",
];
const OPAQUE_ALLOC_NOT_OURS: [&str; 5] = ["opaque", "libc", "glibc", "sys", "c"];
const OPAQUE_BUILTIN_NOT_OURS: [&str; 19] = [
    "opaque", "libc", "glibc", "sys", "c",
    "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize",
];

/// Whether `src` carries a real `// opaque-ok: <reason>` comment (not inside a string literal and
/// with a non-empty explanation).
fn has_opaque_ok(src: &str, blank: &str) -> bool {
    const MARK: &str = "// opaque-ok:";
    for (raw, bl) in src.lines().zip(blank.lines()) {
        let mut from = 0;
        while let Some(p) = raw[from..].find(MARK) {
            let at = from + p;
            let end = at + MARK.len();
            let is_comment = bl.as_bytes().get(at..end).is_some_and(|b| b.iter().all(|&c| c == b' '));
            if is_comment && !raw[end..].trim().is_empty() {
                return true;
            }
            from = end;
        }
    }
    false
}

/// Whether `toks` contains the `#![no_builtins]` inner attribute as real tokens.
fn has_no_builtins(src: &str, toks: &[Tok]) -> bool {
    toks.windows(5).any(|w| {
        w[0].kind == Kind::Punct(b'#')
            && w[1].kind == Kind::Punct(b'!')
            && w[2].kind == Kind::Punct(b'[')
            && is_ident(src, w[3], "no_builtins")
            && w[4].kind == Kind::Punct(b']')
    })
}

struct UseImport {
    local: String,
    parent_seg: String,
    orig: String,
    full_parent: String,
}

fn push_use_leaf(segs: &[String], out: &mut Vec<UseImport>) {
    let Some(last) = segs.last() else { return };
    if last == "self" {
        if segs.len() >= 2 {
            let parent = &segs[..segs.len() - 2];
            let parent_seg = parent.last().cloned().unwrap_or_default();
            let name = segs[segs.len() - 2].clone();
            out.push(UseImport { local: name.clone(), parent_seg, orig: name, full_parent: parent.join("::") });
        }
    } else {
        let parent = &segs[..segs.len() - 1];
        let parent_seg = parent.last().cloned().unwrap_or_default();
        out.push(UseImport { local: last.clone(), parent_seg, orig: last.clone(), full_parent: parent.join("::") });
    }
}

fn push_use_alias(segs: &[String], alias: String, out: &mut Vec<UseImport>) {
    if let Some(orig) = segs.last() {
        let parent = &segs[..segs.len() - 1];
        let parent_seg = parent.last().cloned().unwrap_or_default();
        out.push(UseImport { local: alias, parent_seg, orig: orig.clone(), full_parent: parent.join("::") });
    }
}

fn parse_use_group(src: &str, toks: &[Tok], open: usize, end: usize, segs: &[String], out: &mut Vec<UseImport>) -> usize {
    let Some(c) = rustlex::close_of(toks, open) else { return end };
    let mut inner = open + 1;
    while inner < c - 1 {
        inner = parse_use_tree(src, toks, inner, c - 1, segs, out);
        if inner < c - 1 && toks[inner].kind == Kind::Punct(b',') {
            inner += 1;
        }
    }
    c
}

fn parse_use_tree(src: &str, toks: &[Tok], mut i: usize, end: usize, prefix: &[String], out: &mut Vec<UseImport>) -> usize {
    let mut segs = prefix.to_vec();
    while i < end {
        match toks[i].kind {
            Kind::Punct(b'{') => return parse_use_group(src, toks, i, end, &segs, out),
            Kind::Punct(b'*') => {
                let parent_seg = segs.last().cloned().unwrap_or_default();
                out.push(UseImport { local: "*".into(), parent_seg, orig: "*".into(), full_parent: segs.join("::") });
                return i + 1;
            }
            Kind::Ident if tok_str(src, toks[i]) == "as" => {
                if i + 1 < end && toks[i + 1].kind == Kind::Ident {
                    push_use_alias(&segs, tok_str(src, toks[i + 1]).to_string(), out);
                    return i + 2;
                }
                return i + 1;
            }
            Kind::Punct(b',' | b';' | b'}') => {
                push_use_leaf(&segs, out);
                return i;
            }
            Kind::Ident => {
                segs.push(tok_str(src, toks[i]).to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    push_use_leaf(&segs, out);
    i
}

/// All `use` imports in `toks`.
fn use_imports(src: &str, toks: &[Tok]) -> Vec<UseImport> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if is_ident(src, toks[i], "use") && toks.get(i + 1).is_some_and(|t| t.kind != Kind::Punct(b'<')) {
            let mut j = i + 1;
            while j < toks.len() && toks[j].kind != Kind::Punct(b';') {
                j += 1;
            }
            parse_use_tree(src, toks, i + 1, j, &[], &mut out);
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

struct OpaqueImports {
    alloc: BTreeMap<String, String>,
    builtin: BTreeMap<String, String>,
    glob_posix: bool,
}

fn collect_opaque_imports(src: &str, toks: &[Tok]) -> OpaqueImports {
    let mut out = OpaqueImports { alloc: BTreeMap::new(), builtin: BTreeMap::new(), glob_posix: false };
    for u in use_imports(src, toks) {
        if u.orig == "*" {
            if u.full_parent.split("::").any(|s| s == "posix") && !OPAQUE_BUILTIN_NOT_OURS.contains(&u.parent_seg.as_str()) {
                out.glob_posix = true;
            }
            continue;
        }
        if OPAQUE_ALLOC_NAMES.contains(&u.orig.as_str()) && !OPAQUE_ALLOC_NOT_OURS.contains(&u.parent_seg.as_str()) {
            out.alloc.insert(u.local.clone(), u.orig.clone());
        }
        if LLVM_BUILTINS.contains(&u.orig.as_str()) && !OPAQUE_BUILTIN_NOT_OURS.contains(&u.parent_seg.as_str()) {
            out.builtin.insert(u.local, u.orig);
        }
    }
    out
}

fn check_opaque_unqual(
    rel: &str,
    line: usize,
    name: &str,
    check_builtins: bool,
    imp: &OpaqueImports,
    errors: &mut Vec<String>,
    builtin_hits: &mut Vec<String>,
) {
    let alloc_hit = imp.alloc.get(name).map(String::as_str).or_else(|| (imp.glob_posix && OPAQUE_ALLOC_NAMES.contains(&name)).then_some(name));
    if let Some(orig) = alloc_hit {
        errors.push(format!("{rel}:{line}: direct call to imported `{orig}` (use selftest::opaque::{orig}, or `// opaque-ok: <why>` in the file)"));
    }
    if check_builtins {
        let b_hit = imp.builtin.get(name).map(String::as_str).or_else(|| (imp.glob_posix && LLVM_BUILTINS.contains(&name)).then_some(name));
        if let Some(orig) = b_hit {
            builtin_hits.push(format!("{line}:{orig}"));
        }
    }
}

fn opaque_findings_with(rel: &str, src: &str, blank: &str, toks: &[Tok]) -> Vec<String> {
    if has_opaque_ok(src, blank) {
        return Vec::new();
    }
    let check_builtins = toks.iter().any(|&t| is_ident(src, t, "niji_boundary")) && !has_no_builtins(src, toks);
    let imp = collect_opaque_imports(src, toks);
    let starts = line_starts(src);
    let mut errors = Vec::new();
    let mut builtin_hits = Vec::new();
    for (idx, &t) in toks.iter().enumerate() {
        if t.kind != Kind::Ident || !toks.get(idx + 1).is_some_and(|n| n.kind == Kind::Punct(b'(')) {
            continue;
        }
        if idx > 0 && (is_ident(src, toks[idx - 1], "fn") || toks[idx - 1].kind == Kind::Punct(b'.')) {
            continue;
        }
        let name = tok_str(src, t);
        let line = byte_line(&starts, t.start);
        let is_qual = idx >= 2 && toks[idx - 1].kind == Kind::Punct(b':') && toks[idx - 2].kind == Kind::Punct(b':');
        if is_qual {
            let seg = if idx >= 3 && toks[idx - 3].kind == Kind::Ident { tok_str(src, toks[idx - 3]) } else { "" };
            if OPAQUE_ALLOC_NAMES.contains(&name) && !OPAQUE_ALLOC_NOT_OURS.contains(&seg) {
                errors.push(format!("{rel}:{line}: direct call to exported `{name}` (use selftest::opaque::{name}, or `// opaque-ok: <why>` in the file)"));
            }
            if check_builtins && LLVM_BUILTINS.contains(&name) && !OPAQUE_BUILTIN_NOT_OURS.contains(&seg) {
                builtin_hits.push(format!("{line}:{name}"));
            }
        } else {
            check_opaque_unqual(rel, line, name, check_builtins, &imp, &mut errors, &mut builtin_hits);
        }
    }
    if !builtin_hits.is_empty() {
        let shown: Vec<&str> = builtin_hits.iter().take(5).map(String::as_str).collect();
        errors.push(format!(
            "{rel}: {} direct call(s) to LLVM-builtin libc names ({}{}) - add `#![no_builtins]` to the file (or call selftest::opaque, or `// opaque-ok: <why>`)",
            builtin_hits.len(),
            shown.join(", "),
            if builtin_hits.len() > 5 { ", ..." } else { "" }
        ));
    }
    errors
}

/// Direct allocator and LLVM-builtin calls (both qualified and unqualified imported) in one test file.
#[cfg(test)]
fn opaque_findings(rel: &str, src: &str) -> Result<Vec<String>, String> {
    let (blank, toks) = rustlex::lex(src).ok_or_else(|| format!("{rel}: could not lex source for opaque-audit"))?;
    Ok(opaque_findings_with(rel, src, &blank, &toks))
}

/// Checks `crates/*/tests` for direct calls (qualified or unqualified imported) to exported
/// allocator-family functions and LLVM-builtin libc names. Tests must route calls through
/// `niji_boundary::selftest::opaque`, set `#![no_builtins]`, or carry a real `// opaque-ok: <why>`
/// comment with a non-empty reason.
pub fn opaque_audit(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let crates_dir = root.join("crates");
    for (p, _) in crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?
        .iter()
    {
        rust_files(&p.join("tests"), &mut files);
    }
    files.sort();
    let mut errors = Vec::new();
    for f in &files {
        let Ok(src) = crate::repo_cache::read_to_string(f) else { continue };
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let lexed = lex_cached(f, &src).ok_or_else(|| format!("{rel}: could not lex source for opaque-audit"))?;
        errors.extend(opaque_findings_with(&rel, &src, &lexed.0, &lexed.1));
    }
    if errors.is_empty() {
        println!("opaque-audit: ok ({} test files)", files.len());
        Ok(())
    } else {
        for e in &errors {
            eprintln!("{e}");
        }
        Err(format!("opaque-audit: {} direct call(s)", errors.len()))
    }
}

/// The C library names LLVM's `TargetLibraryInfo` knows (LLVM `TargetLibraryInfo.def`, plus the math names its constant
/// folder evaluates). With feature `export` the boundary crate defines these under their C names, so a test calling one
/// with known arguments may get LLVM's answer instead of libniji's: `labs(-5)` is folded to 5 and a planted bug in `labs`
/// survives.
pub const LLVM_BUILTINS: &[&str] = &[
    // integers, bits, ctype
    "abs", "labs", "llabs", "imaxabs", "ffs", "ffsl", "ffsll", "fls", "flsl", "flsll", "isdigit", "isascii", "toascii",
    // strings and memory
    "strlen", "strnlen", "strcmp", "strncmp", "strcasecmp", "strncasecmp", "strcoll", "strxfrm", "strchr", "strrchr",
    "strstr", "strpbrk", "strspn", "strcspn", "strcpy", "strncpy", "stpcpy", "stpncpy", "strcat", "strncat", "strlcpy",
    "strlcat", "strdup", "strndup", "strtok", "strtok_r", "memchr", "memrchr", "memcmp", "bcmp", "bcopy", "bzero",
    "memcpy", "mempcpy", "memmove", "memset", "memccpy", "wcslen", "wmemchr", "wcschr",
    "__strcpy_chk", "__stpcpy_chk", "__strncpy_chk", "__stpncpy_chk", "__strcat_chk", "__strncat_chk", "__strlcpy_chk",
    "__strlcat_chk", "__strlen_chk", "__memmove_chk", "__mempcpy_chk", "__memccpy_chk", "__snprintf_chk",
    "__sprintf_chk", "__vsnprintf_chk", "__vsprintf_chk",
    // conversions
    "atoi", "atol", "atoll", "atof", "strtol", "strtoul", "strtoll", "strtoull", "strtod", "strtof", "strtold",
    // stdio (printf -> puts/putchar/fwrite style rewrites)
    "printf", "sprintf", "snprintf", "fprintf", "vprintf", "vsprintf", "vsnprintf", "vfprintf", "puts", "putchar",
    "putc", "fputc", "fputs", "fwrite", "fputc_unlocked", "fputs_unlocked", "fwrite_unlocked", "putc_unlocked",
    "putchar_unlocked", "fiprintf", "siprintf",
    // math (each with its f and l forms)
    "fabs", "fabsf", "fabsl", "sqrt", "sqrtf", "sqrtl", "floor", "floorf", "floorl", "ceil", "ceilf", "ceill", "trunc",
    "truncf", "truncl", "round", "roundf", "roundl", "roundeven", "roundevenf", "roundevenl", "rint", "rintf", "rintl",
    "nearbyint", "nearbyintf", "nearbyintl", "lround", "lroundf", "lroundl", "llround", "llroundf", "llroundl", "lrint",
    "lrintf", "lrintl", "llrint", "llrintf", "llrintl", "fmin", "fminf", "fminl", "fmax", "fmaxf", "fmaxl", "copysign",
    "copysignf", "copysignl", "fmod", "fmodf", "fmodl", "remainder", "remainderf", "remainderl", "ldexp", "ldexpf",
    "ldexpl", "frexp", "frexpf", "frexpl", "modf", "modff", "modfl", "logb", "logbf", "logbl", "ilogb", "ilogbf",
    "ilogbl", "scalbn", "scalbnf", "scalbnl", "scalbln", "scalblnf", "scalblnl", "nextafter", "nextafterf",
    "nextafterl", "nexttoward", "nexttowardf", "nexttowardl", "exp", "expf", "expl", "exp2", "exp2f", "exp2l", "exp10",
    "exp10f", "exp10l", "expm1", "expm1f", "expm1l", "log", "logf", "logl", "log2", "log2f", "log2l", "log10", "log10f",
    "log10l", "log1p", "log1pf", "log1pl", "pow", "powf", "powl", "cbrt", "cbrtf", "cbrtl", "hypot", "hypotf", "hypotl",
    "sin", "sinf", "sinl", "cos", "cosf", "cosl", "tan", "tanf", "tanl", "sincos", "sincosf", "sincosl", "asin", "asinf",
    "asinl", "acos", "acosf", "acosl", "atan", "atanf", "atanl", "atan2", "atan2f", "atan2l", "sinh", "sinhf", "sinhl",
    "cosh", "coshf", "coshl", "tanh", "tanhf", "tanhl", "asinh", "asinhf", "asinhl", "acosh", "acoshf", "acoshl", "atanh",
    "atanhf", "atanhl", "erf", "erff", "erfl", "fdim", "fdimf", "fdiml", "fma", "fmaf", "fmal", "cabs", "cabsf", "cabsl",
];


/// Findings for one test source: each re-execution of the test binary that names a test
/// (`current_exe()` with `"--exact"` in the same statement) must (1) pass `--include-ignored` (or
/// `--ignored`) so an `#[ignore]`d case still runs, and (2) have its function assert
/// `running 1 test` in the child's output, so a child in which libtest ran nothing fails instead
/// of passing empty (preventing silent empty passes from hiding failures). A reviewed
/// exception carries `// reexec-guard: allow(<why>)` on the call, within three lines above it, or in its statement.
fn reexec_findings(src: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.trim_start().starts_with("//") || !l.contains("current_exe()") {
            continue;
        }
        let stmt_end = (i..lines.len().min(i + 12)).find(|&j| lines[j].trim_end().ends_with(';')).unwrap_or(i);
        let stmt = &lines[i..=stmt_end];
        if !stmt.iter().any(|s| s.contains("\"--exact\"")) {
            continue;
        }
        let from = i.saturating_sub(3);
        if lines[from..=stmt_end].iter().any(|s| s.contains("reexec-guard: allow(")) {
            continue;
        }
        let fn_end = (i..lines.len()).find(|&j| lines[j] == "}").unwrap_or(lines.len() - 1);
        if !stmt.iter().any(|s| s.contains("--include-ignored") || s.contains("\"--ignored\"")) {
            out.push((i + 1, "re-executes a named test without --include-ignored: an #[ignore]d case runs nothing and the child exits 0".to_string()));
        }
        if !lines[i..=fn_end].iter().any(|s| !s.trim_start().starts_with("//") && s.contains("running 1 test")) {
            out.push((i + 1, "never asserts the child ran one test (\"running 1 test\" in its output): an empty child run would pass".to_string()));
        }
    }
    out
}

/// Every test that re-executes its own binary runs the named case and checks it ran (see
/// [`reexec_findings`]).
pub fn reexec_audit(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let crates_dir = root.join("crates");
    for (p, _) in crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?
        .iter()
    {
        rust_files(&p.join("tests"), &mut files);
    }
    files.sort();
    let mut errors = Vec::new();
    for f in &files {
        let Ok(src) = crate::repo_cache::read_to_string(f) else { continue };
        if !src.contains("current_exe()") {
            continue;
        }
        for (n, why) in reexec_findings(&src) {
            errors.push(format!("{}:{n}: {why} (or `// reexec-guard: allow(<why>)`)", f.strip_prefix(root).unwrap_or(f).display()));
        }
    }
    if errors.is_empty() {
        println!("reexec-audit: ok ({} test files)", files.len());
        Ok(())
    } else {
        Err(format!("reexec-audit: {} problem(s):\n{}", errors.len(), errors.join("\n")))
    }
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("crash-audit", crash_audit),
    ("csys-audit", csys_audit),
    ("env-audit", env_audit),
    ("opaque-audit", opaque_audit),
    ("purity", purity),
    ("reexec-audit", reexec_audit),
    ("unsafe-audit", unsafe_audit),
];

#[cfg(test)]
mod reexec_tests {
    use super::reexec_findings;

    const GOOD: &str = "fn run(n: &str) {\n    let o = Command::new(std::env::current_exe().unwrap())\n        .args([n, \"--exact\", \"--include-ignored\"])\n        .output()\n        .unwrap();\n    assert!(String::from_utf8_lossy(&o.stdout).contains(\"running 1 test\"));\n}\n";

    #[test]
    fn a_guarded_reexec_passes() {
        assert!(reexec_findings(GOOD).is_empty());
    }

    #[test]
    fn a_reexec_without_include_ignored_is_flagged() {
        let src = GOOD.replace(", \"--include-ignored\"", "");
        let f = reexec_findings(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].1.contains("--include-ignored"));
    }

    #[test]
    fn a_reexec_that_never_checks_the_child_ran_is_flagged() {
        let src = GOOD.replace("    assert!(String::from_utf8_lossy(&o.stdout).contains(\"running 1 test\"));\n", "");
        let f = reexec_findings(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].1.contains("running 1 test"));
    }

    #[test]
    fn an_unguarded_reexec_with_an_allow_comment_passes() {
        let src = GOOD.replace("assert!(String::from_utf8_lossy(&o.stdout).contains(\"running 1 test\"));", "").replace("    let o", "    // reexec-guard: allow(reviewed)\n    let o").replace(", \"--include-ignored\"", "");
        assert!(reexec_findings(&src).is_empty());
    }
}

#[cfg(test)]
mod machine_register_tests {
    //! no spec clause: the machine-register template list (D-X.44, D-10.79) on synthetic sources.
    use super::machine_register_templates;

    const STORE: &str = "asm!(\"stmxcsr dword ptr [{p}]\", p = in(reg) &raw mut v, options(nostack));\n";

    #[test]
    fn the_in_place_widening_passes() {
        let src = format!("{STORE}asm!(\"cvtss2sd xmm0, xmm0\", in(\"xmm0\") x, lateout(\"xmm0\") y, options(nomem, nostack));\n");
        let f = machine_register_templates("f.rs", &src);
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn a_widening_into_another_register_is_refused() {
        let src = format!("{STORE}asm!(\"cvtss2sd xmm1, xmm0\", in(\"xmm0\") x, lateout(\"xmm1\") y, options(nomem, nostack));\n");
        let f = machine_register_templates("f.rs", &src);
        assert!(f.iter().any(|e| e.contains("outside the machine-register list")), "{f:?}");
    }

    #[test]
    fn a_widening_that_may_touch_memory_is_refused() {
        let src = format!("{STORE}asm!(\"cvtss2sd xmm0, xmm0\", in(\"xmm0\") x, lateout(\"xmm0\") y, options(nostack));\n");
        let f = machine_register_templates("f.rs", &src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("widening must be `nomem`"), "{f:?}");
    }

    const FNSTCW: &str =
        "asm!(\"fnstcw word ptr [{p}]\", p = in(reg) &raw mut v, options(nostack, preserves_flags));\n";

    #[test]
    fn the_x87_cw_store_passes_once() {
        let src = format!("{STORE}{FNSTCW}");
        let f = machine_register_templates("f.rs", &src);
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn a_duplicate_x87_cw_store_is_refused() {
        let src = format!("{STORE}{FNSTCW}{FNSTCW}");
        let f = machine_register_templates("f.rs", &src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("x87 control-word stores"), "{f:?}");
    }

    #[test]
    fn an_altered_x87_cw_store_is_refused() {
        for bad in [
            "asm!(\"fldcw word ptr [{p}]\", p = in(reg) &raw const v, options(nostack));\n",
            "asm!(\"fnstcw dword ptr [{p}]\", p = in(reg) &raw mut v, options(nostack));\n",
        ] {
            let src = format!("{STORE}{bad}");
            let f = machine_register_templates("f.rs", &src);
            assert!(f.iter().any(|e| e.contains("outside the machine-register list")), "{bad}: {f:?}");
        }
        let named = format!(
            "{STORE}asm!(\"fnstcw word ptr [{{p}}]\", p = in(\"rax\") &raw mut v, options(nostack));\n"
        );
        let f = machine_register_templates("f.rs", &named);
        assert!(f.iter().any(|e| e.contains("names a register outside the widening")), "{f:?}");
    }
}


#[cfg(test)]
mod policy_audit_tests {
    //! no spec clause: static-audit checks for purity, unsafe-audit, inline assembly, and opaque-audit.
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{
        machine_register_templates, opaque_findings, parse_purity_accepted, purity, purity_judge, purity_scan_file,
        strip, unsafe_audit,
    };

    fn tmp_tree(tag: &str) -> PathBuf {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("niji-policy-test-{}-{tag}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_rel(root: &std::path::Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    // no spec clause: purity scans `pub [unsafe] extern "C" fn` bodies and catches logic and bad unsafe blocks.
    #[test]
    fn purity_catches_export_logic_and_ratchets_legacy_rows() {
        let src = r#"
pub extern "C" fn clean_fn(p: *const u8, n: usize) -> i32 {
    // UNSAFE(slice) SAFETY: valid buffer.
    ret::int(core_fn(unsafe { conv::buf(p, n) }, || helper(-1)))
}
pub extern "C" fn bad_logic(x: i32) -> i32 {
    if x > 0 { x + 1 } else { 0 }
}
pub unsafe extern "C" fn bad_unsafe(p: *const u8) -> usize {
    unsafe { other::read(p) }
}
"#;
        let (exports, hits) = purity_scan_file("crates/boundary/src/posix/t.rs", src).unwrap();
        assert_eq!(exports, 3);
        let kinds: Vec<(&str, &str)> = hits.iter().map(|h| (h.func.as_str(), h.kind.as_str())).collect();
        assert!(kinds.contains(&("bad_logic", "kw:if")), "{kinds:?}");
        assert!(kinds.contains(&("bad_logic", "kw:else")), "{kinds:?}");
        assert!(kinds.contains(&("bad_logic", "op:+")), "{kinds:?}");
        assert!(kinds.contains(&("bad_unsafe", "unsafe:body")), "{kinds:?}");
        assert!(kinds.contains(&("bad_unsafe", "unsafe:tag")), "{kinds:?}");
        assert!(!kinds.iter().any(|&(f, _)| f == "clean_fn"), "{kinds:?}");

        let tsv = concat!(
            "file\tfunc\tkind\tcount\n",
            "crates/boundary/src/posix/t.rs\tbad_logic\tkw:else\t1\n",
            "crates/boundary/src/posix/t.rs\tbad_logic\tkw:if\t1\n",
            "crates/boundary/src/posix/t.rs\tbad_logic\top:+\t1\n",
            "crates/boundary/src/posix/t.rs\tbad_unsafe\tunsafe:body\t1\n",
            "crates/boundary/src/posix/t.rs\tbad_unsafe\tunsafe:tag\t1\n",
        );
        let accepted = parse_purity_accepted(tsv).unwrap();
        assert!(purity_judge(&hits, &accepted).is_empty());

        // Stale row (higher count than actual) fails so the baseline can only shrink.
        let stale = parse_purity_accepted(&tsv.replace("kw:if\t1", "kw:if\t2")).unwrap();
        let e = purity_judge(&hits, &stale);
        assert!(e.iter().any(|m| m.contains("stale row")), "{e:?}");

        // Unsorted rows are refused.
        let unsorted = "file\tfunc\tkind\tcount\nb.rs\tf\tkw:if\t1\na.rs\tf\tkw:if\t1\n";
        assert!(parse_purity_accepted(unsorted).is_err());
    }

    // no spec clause: `purity` passes on the real tree and actually scans all boundary exports.
    #[test]
    fn purity_passes_on_workspace_tree() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        purity(&root).unwrap();
        let mut files = Vec::new();
        super::rust_files(&root.join("crates/boundary/src/posix"), &mut files);
        super::rust_files(&root.join("crates/boundary/src/native"), &mut files);
        let mut total = 0usize;
        for f in &files {
            let src = fs::read_to_string(f).unwrap();
            total += purity_scan_file("f.rs", &src).unwrap().0;
        }
        assert!(total >= 3000, "expected >= 3000 boundary exports scanned, got {total}");
    }

    // no spec clause: Rust 2024 raw C-strings (`cr#"\"#`, `cr"\"`) do not swallow subsequent code.
    #[test]
    fn strip_handles_raw_c_strings_without_swallowing_code() {
        let src = r##"let a = cr#"\"#;
unsafe { bad(); }
let b = cr"\";
asm!("nop");
"##;
        let stripped = strip(src);
        assert!(stripped.contains("unsafe { bad(); }"), "{stripped}");
        assert!(stripped.contains("asm!(\"\");"), "{stripped}");

        let root = tmp_tree("raw-cstr");
        write_rel(
            &root,
            "crates/core/src/lib.rs",
            r##"#![forbid(unsafe_code)]
fn f() {
    let _ = cr#"\"#;
    unsafe { let _ = 1; }
}
"##,
        );
        let err = unsafe_audit(&root).unwrap_err();
        assert!(err.contains("violations"), "{err}");
        let _ = fs::remove_dir_all(&root);
    }

    // no spec clause: `#[expect(unsafe_code)]` and same-line `#[allow/expect(unsafe_code)] unsafe { ... }` are audited.
    #[test]
    fn unsafe_audit_catches_expect_and_sameline_unsafe() {
        let root = tmp_tree("expect-sameline");
        write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
        write_rel(
            &root,
            "crates/boundary/src/conv.rs",
            concat!(
                "fn a() {\n",
                "    #[expect(unsafe_code)]\n",
                "    unsafe { let _ = 1; }\n",
                "}\n",
                "fn b() {\n",
                "    #[allow(unsafe_code)] unsafe { let _ = 2; }\n",
                "}\n",
                "fn c() {\n",
                "    #[expect(unsafe_code, reason = \"test\")] unsafe { let _ = 3; }\n",
                "}\n",
            ),
        );
        let err = unsafe_audit(&root).unwrap_err();
        assert!(err.contains("6 violations"), "expected 3 undocumented sites + 3 undocumented attrs, got {err}");
        let _ = fs::remove_dir_all(&root);
    }

    // no spec clause: inline assembly with `{}` / `[]` delimiters or whitespace before `!` is caught everywhere.
    #[test]
    fn asm_variants_are_caught_by_unsafe_audit_and_machine_register() {
        const STORE: &str = "asm!(\"stmxcsr dword ptr [{p}]\", p = in(reg) &raw mut v, options(nostack));\n";
        for bad in [
            "asm!{ \"ud2\" };\n",
            "asm![\"ud2\"];\n",
            "asm ! (\"ud2\");\n",
            "global_asm!(\"nop\");\n",
            "naked_asm!(\"nop\");\n",
        ] {
            let f = machine_register_templates("f.rs", &format!("{STORE}{bad}"));
            assert!(f.iter().any(|e| e.contains("outside the machine-register list")), "{bad}: {f:?}");

            let root = tmp_tree("asm-var");
            write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
            write_rel(
                &root,
                "crates/boundary/src/conv.rs",
                &format!("fn f() {{\n    // UNSAFE(slice): test\n    #[allow(unsafe_code)]\n    unsafe {{ {bad} }}\n}}\n"),
            );
            assert!(unsafe_audit(&root).is_err(), "{bad} escaped unsafe_audit");
            let _ = fs::remove_dir_all(&root);
        }
    }

    // no spec clause: opaque-audit catches unqualified calls to imported libc/allocator names and rejects fake waivers.
    #[test]
    fn opaque_audit_catches_unqualified_imports_and_tightens_waivers() {
        let imported_memcpy = "use niji_boundary::posix::s04_strings::memcpy;\nfn f() { memcpy(a, b, 1); }\n";
        let e = opaque_findings("t.rs", imported_memcpy).unwrap();
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("memcpy"), "{e:?}");

        let aliased = "use niji_boundary::posix::s03_memory::{malloc as m};\nfn f() { m(8); }\n";
        let e = opaque_findings("t.rs", aliased).unwrap();
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("malloc"), "{e:?}");

        let glob = "use niji_boundary::posix::s04_strings::*;\nfn f() { strlen(p); }\n";
        let e = opaque_findings("t.rs", glob).unwrap();
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("strlen"), "{e:?}");

        // Fake string waiver, empty waiver, and commented `#![no_builtins]` do not bypass.
        let fake_waiver = concat!(
            "const S: &str = \"// opaque-ok: fake\";\n",
            "// opaque-ok:\n",
            "// #![no_builtins]\n",
            "use niji_boundary::posix::s04_strings::memcpy;\n",
            "fn f() { memcpy(a, b, 1); }\n",
        );
        assert!(!opaque_findings("t.rs", fake_waiver).unwrap().is_empty());

        // Real opaque wrapper, `#![no_builtins]`, and real `// opaque-ok: <why>` comment pass.
        let ok_opaque = "use niji_boundary::selftest::opaque;\nfn f() { opaque::memcpy(a, b, 1); }\n";
        assert!(opaque_findings("t.rs", ok_opaque).unwrap().is_empty());
        let ok_nb = "#![no_builtins]\nuse niji_boundary::posix::s04_strings::memcpy;\nfn f() { memcpy(a, b, 1); }\n";
        assert!(opaque_findings("t.rs", ok_nb).unwrap().is_empty());
        let ok_waiver = "// opaque-ok: direct call needed here\nuse niji_boundary::posix::s03_memory::malloc;\nfn f() { malloc(8); }\n";
        assert!(opaque_findings("t.rs", ok_waiver).unwrap().is_empty());
    }

    // no spec clause: `UNSAFE(extern)` permits FFI call blocks in boundary/src while rejecting non-FFI or slice/deref/transmute blocks and raw-pointer `safe fn` decls.
    #[test]
    fn unsafe_audit_enforces_extern_call_blocks_and_no_raw_ptr_safe_fn() {
        // 1. Valid UNSAFE(extern) call block outside the `slice` file allowlist passes.
        let root = tmp_tree("extern-ok");
        write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
        write_rel(
            &root,
            "crates/boundary/src/sys.rs",
            concat!(
                "// UNSAFE(extern): calls the C syscall wrapper.\n",
                "#[allow(unsafe_code)]\n",
                "fn f(p: *const u8, n: usize) -> i64 {\n",
                "    // UNSAFE(extern) SAFETY: valid buffer.\n",
                "    unsafe { ffi_sys::niji_test_write(1, p.cast(), n as i64) }\n",
                "}\n",
                "fn fp() -> usize { ffi::niji_test_restorer as unsafe extern \"C\" fn() as usize }\n",
            ),
        );
        unsafe_audit(&root).unwrap();
        let _ = fs::remove_dir_all(&root);

        // 2. UNSAFE(extern) block without an FFI call is rejected.
        let root = tmp_tree("extern-no-ffi");
        write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
        write_rel(
            &root,
            "crates/boundary/src/sys.rs",
            concat!(
                "// UNSAFE(extern): bad.\n",
                "#[allow(unsafe_code)]\n",
                "fn f() -> i32 {\n",
                "    // UNSAFE(extern) SAFETY: none.\n",
                "    unsafe { helper() }\n",
                "}\n",
            ),
        );
        assert!(unsafe_audit(&root).is_err(), "non-FFI UNSAFE(extern) block escaped");
        let _ = fs::remove_dir_all(&root);

        // 3. UNSAFE(extern) block smuggling `from_raw_parts`, `transmute`, or pointer deref `*p` is rejected.
        for bad_body in [
            "ffi_sys::niji_test_read(0, core::slice::from_raw_parts_mut(p, 1).as_mut_ptr().cast(), 1)",
            "ffi::niji_test_call0(core::mem::transmute(p))",
            "ffi_sys::niji_test_close(*p)",
        ] {
            let root = tmp_tree("extern-smuggle");
            write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
            write_rel(
                &root,
                "crates/boundary/src/sys.rs",
                &format!(
                    "// UNSAFE(extern): smuggle.\n#[allow(unsafe_code)]\nfn f(p: *mut u8) -> i64 {{\n    // UNSAFE(extern) SAFETY: test.\n    unsafe {{ {bad_body} }}\n}}\n"
                ),
            );
            assert!(unsafe_audit(&root).is_err(), "{bad_body} escaped UNSAFE(extern)");
            let _ = fs::remove_dir_all(&root);
        }

        // 4. `UNSAFE(slice)` outside the slice allowlist is still rejected.
        let root = tmp_tree("slice-blocked");
        write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
        write_rel(
            &root,
            "crates/boundary/src/sys.rs",
            concat!(
                "// UNSAFE(slice): not allowed here.\n",
                "#[allow(unsafe_code)]\n",
                "fn f(p: *const u8) -> u8 {\n",
                "    // UNSAFE(slice) SAFETY: test.\n",
                "    unsafe { *p }\n",
                "}\n",
            ),
        );
        assert!(unsafe_audit(&root).is_err(), "slice outside allowlist escaped");
        let _ = fs::remove_dir_all(&root);

        // 5. `safe fn` with raw pointer parameter inside `unsafe extern` is rejected across crates/,
        //    while returning a raw pointer or taking `&mut [u32; 4]` passes.
        let root = tmp_tree("safe-raw-ptr");
        write_rel(&root, "crates/boundary/src/lib.rs", "#![deny(unsafe_code)]\n");
        write_rel(
            &root,
            "crates/boundary/src/ffi.rs",
            concat!(
                "// UNSAFE(extern): test.\n",
                "#[allow(unsafe_code)]\n",
                "unsafe extern \"C\" {\n",
                "    pub(crate) safe fn niji_bad(p: *const u8) -> usize;\n",
                "}\n",
            ),
        );
        assert!(unsafe_audit(&root).is_err(), "raw-pointer safe fn escaped unsafe_audit");
        write_rel(
            &root,
            "crates/boundary/src/ffi.rs",
            concat!(
                "// UNSAFE(extern): test.\n",
                "#[allow(unsafe_code)]\n",
                "unsafe extern \"C\" {\n",
                "    pub(crate) safe fn niji_ok(out: &mut [u32; 4]) -> *mut i32;\n",
                "}\n",
            ),
        );
        unsafe_audit(&root).unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
