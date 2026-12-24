//! Tokenizer-based Comment Rule linter (`cargo xtask comment-lint`) and mechanical comment-only diff verifier
//! (`cargo xtask comment-only`).
//!
//! Comments describe the code as it is today: no story/phase/plan IDs, internal `#NNNN` ruling numbers, calendar
//! dates, or process-actor / AI mentions. Public header templates (`headers/*.h.in`, `headers/*.h.d/*.frag`) also
//! exclude internal `D-*` record IDs and `*.tsv` repo filenames.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::health;
use crate::rustlex::{self, CommentSpan};

const DEFAULT_BASE: &str = "origin/next";
const DEFAULT_DIRS: &[&str] = &["crates", "xtask", "csys", "tools", "headers"];

const DIRECTIVES: &[&str] = &["LAYOUT", "UNSAFE", "ARCH", "TIER", "MEMO"];
const DATE_CONTEXT_WORDS: &[&str] = &["owner", "coordinator", "ruling", "audit", "on", "to"];
const AI_NAMES: &[&str] = &["claude", "opus", "sonnet", "gemini", "codex", "subagent", "subagents"];
const OWNER_PROCESS_WORDS: &[&str] = &[
    "ruling", "rulings", "item", "items", "decision", "decisions", "approval", "approved", "waiver", "guidance",
    "directive", "review", "escalation", "override", "confirmed", "standing", "policy", "condition", "question",
    "signoff", "sign-off", "note",
];
const TECH_OWNER_NEXT: &[&str] = &[
    "tid", "thread", "pid", "uid", "gid", "lock", "field", "slab", "arena", "ptr", "pointer", "state", "process",
    "of", "id", "bits", "bit", "tag", "group", "user", "fd", "file", "dir", "socket", "mutex", "rwlock",
];
const SHORT_PLAN_PREFIXES: &[&str] = &[
    "DL", "OD", "IP", "PJ", "LG", "LV", "LT", "RL", "HL", "SL", "TB", "MKT", "R14", "R15", "L14", "FL", "RX",
];
const TECH_PREFIXES: &[&str] = &[
    "UTF-", "UCS-", "ISO-", "EUC-", "KOI8-", "IBM-", "BIG5-", "SHIFT-", "TIS-", "ASCII-", "LATIN-", "WINDOWS-",
    "MAC-", "EBCDIC-", "RFC-", "IEEE-", "POSIX-", "SUS-", "XSI-", "CVE-", "CWE-", "GNU-", "GLIBC-", "SSE-", "AVX-",
    "SHA-", "CRC-",
];
/// Policy markers (`LAB-ONLY`, `FS-ORDER` for `xtask/src/fs_order.rs`) and technical hyphenated terms.
const TECH_EXACT: &[&str] = &[
    "LAB-ONLY", "FS-ORDER",
    "US-ASCII", "ELF-32", "ELF-64", "X86-64", "X86-64-V2", "X86-64-V3", "X86-64-V4", "AMD-64", "C-ABI",
    "C-LOCALE", "C-STRING", "C-STRINGS", "NON-NULL", "NON-ZERO", "NON-EMPTY", "NON-BLOCKING", "NON-LOCAL",
    "NON-FATAL", "NON-NEGATIVE", "NON-FINITE", "NON-ASCII", "NON-STANDARD", "NON-POSIX", "NON-ATOMIC",
    "NON-REENTRANT", "READ-ONLY", "WRITE-ONLY", "READ-WRITE", "COPY-ON-WRITE", "NO-OP", "NO-OPS", "IN-PLACE",
    "OUT-OF-PLACE", "OUT-OF-LINE", "OUT-OF-BAND", "OUT-OF-RANGE", "OUT-OF-BOUNDS", "OUT-OF-ORDER", "IN-BAND",
    "IN-FLIGHT", "IN-MEMORY", "IN-PROCESS", "IN-TREE", "OUT-OF-TREE", "LOCK-FREE", "WAIT-FREE", "THREAD-SAFE",
    "SIGNAL-SAFE", "ASYNC-SIGNAL-SAFE", "FORK-SAFE", "CANCEL-SAFE", "MT-SAFE", "MT-UNSAFE", "AS-SAFE", "AS-UNSAFE",
    "AC-SAFE", "AC-UNSAFE", "BIG-ENDIAN", "LITTLE-ENDIAN", "HOST-ENDIAN", "NET-ENDIAN", "NULL-TERMINATED",
    "NUL-TERMINATED", "ZERO-TERMINATED", "ZERO-FILLED", "ZERO-EXTENDED", "SIGN-EXTENDED", "ONE-BASED", "ZERO-BASED",
    "BYTE-ALIGNED", "PAGE-ALIGNED", "CACHE-LINE", "WORD-ALIGNED", "FAST-PATH", "SLOW-PATH", "HOT-PATH", "COLD-PATH",
    "START-UP", "CLEAN-ROOM", "BLACK-BOX", "HALF-OPEN", "FIXED-SIZE", "VARIABLE-SIZE", "SINGLE-THREADED",
    "MULTI-THREADED", "USER-SPACE", "KERNEL-SPACE", "CROSS-COMPILE", "SELF-CONTAINED", "ROUND-TRIP", "SHORT-CIRCUIT",
    "TAIL-CALL", "TWO-WAY", "THREE-WAY", "ONE-WAY", "ONE-SHOT", "FALL-THROUGH", "WRAP-AROUND", "ROUND-TO-NEAREST",
    "ROUND-TO-ZERO", "SUB-NORMAL", "DOUBLE-DOUBLE", "LONG-DOUBLE", "FLOATING-POINT", "FIXED-POINT", "BIT-EXACT",
    "ULP-EXACT", "END-OF-FILE", "END-OF-LINE", "END-OF-STRING", "END-OF-INPUT", "START-OF-LINE", "LINE-BUFFERED",
    "FULLY-BUFFERED", "UN-BUFFERED", "ON-DEMAND", "ON-DISK", "BY-VALUE", "BY-REFERENCE", "AT-EXIT", "UP-TO-DATE",
    "PRE-ALLOCATED", "RE-ENTRANT", "DE-DUPLICATE", "POST-CONDITION", "PRE-CONDITION", "X-OPEN", "A-Z", "AA-ZZ",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    Rust,
    C,
}

/// One Comment Rule violation on a specific 1-based line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Violation {
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) rule: &'static str,
    pub(crate) detail: String,
}

impl Violation {
    fn format(&self) -> String {
        format!("{}:{}: {}: {}", self.path, self.line, self.rule, self.detail)
    }
}

/// Verdict returned to `precheck`.
pub struct Gate {
    pub findings: Vec<String>,
    pub notes: Vec<String>,
    pub files_checked: usize,
}

fn lang_of(path: &str) -> Option<Lang> {
    if path.ends_with(".rs") {
        Some(Lang::Rust)
    } else if [".c", ".cc", ".h", ".S", ".inc", ".h.in", ".frag"].iter().any(|&e| path.ends_with(e)) {
        Some(Lang::C)
    } else {
        None
    }
}

fn is_header_template(path: &str) -> bool {
    path.starts_with("headers/") && (path.ends_with(".h.in") || path.ends_with(".frag"))
}

fn is_self_exempt(path: &str) -> bool {
    path == "xtask/src/comment_lint.rs"
        || path.starts_with("xtask/src/comment_lint/")
        || path == "xtask/src/health/comments.rs"
}

fn is_word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Load layout contract IDs from `layout/contracts.tsv` (first column of each data row).
pub(crate) fn load_layout_contracts(root: &Path) -> BTreeSet<String> {
    let Ok(text) = fs::read_to_string(root.join("layout/contracts.tsv")) else {
        return BTreeSet::new();
    };
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split('\t').next().map(str::trim))
        .filter(|id| !id.is_empty() && *id != "id")
        .map(str::to_string)
        .collect()
}

// --- C / asm / header-template comment lexer -------------------------------------------------------------------------

/// Scan a `//` comment with `\\\n` / `\\\r\n` continuations; returns (end offset, newline count).
fn scan_c_line_comment(b: &[u8], mut i: usize) -> (usize, usize) {
    let mut nls = 0usize;
    while i < b.len() {
        if b[i] == b'\n' {
            let prev = if i >= 2 && b[i - 1] == b'\r' {
                Some(b[i - 2])
            } else if i >= 1 {
                Some(b[i - 1])
            } else {
                None
            };
            if prev == Some(b'\\') {
                nls += 1;
                i += 1;
                continue;
            }
            break;
        }
        i += 1;
    }
    (i, nls)
}

/// Scan a C string (`"..."`) or char (`'...'`) literal with backslash escapes; char literals stop at `\n`.
fn scan_c_quoted(b: &[u8], start: usize, quote: u8) -> Result<(usize, usize), String> {
    let mut i = start + 1;
    let mut nls = 0usize;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            if b[i + 1] == b'\n' {
                nls += 1;
                i += 2;
            } else if b[i + 1] == b'\r' && b.get(i + 2) == Some(&b'\n') {
                nls += 1;
                i += 3;
            } else {
                i += 2;
            }
            continue;
        }
        if b[i] == quote {
            return Ok((i + 1, nls));
        }
        if b[i] == b'\n' {
            if quote == b'\'' {
                // In preprocessed assembly, an apostrophe outside a comment is not a multi-line char literal.
                return Ok((start + 1, 0));
            }
            nls += 1;
        }
        i += 1;
    }
    if quote == b'\'' { Ok((start + 1, 0)) } else { Err("unterminated string literal".into()) }
}

/// Lex a C, C++, assembly, or header-template file: replaces each comment with a single space plus its newlines
/// (so preprocessor directives and assembly statements never merge or token-paste) and returns all comment spans.
pub(crate) fn c_lex(src: &str) -> Result<(String, Vec<CommentSpan>), String> {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut spans = Vec::new();
    let (mut i, mut line) = (0usize, 1usize);
    while i < b.len() {
        if b[i..].starts_with(b"//") {
            let start = i;
            let (end, nls) = scan_c_line_comment(b, i + 2);
            spans.push(CommentSpan { start_line: line, end_line: line + nls, text: src[start..end].to_string() });
            out.push(b' ');
            out.extend(std::iter::repeat_n(b'\n', nls));
            line += nls;
            i = end;
        } else if b[i..].starts_with(b"/*") {
            let start = i;
            let rel = b[i + 2..].windows(2).position(|w| w == b"*/").ok_or("unterminated block comment")?;
            let end = i + 2 + rel + 2;
            let nls = b[start..end].iter().filter(|&&c| c == b'\n').count();
            spans.push(CommentSpan { start_line: line, end_line: line + nls, text: src[start..end].to_string() });
            out.push(b' ');
            out.extend(std::iter::repeat_n(b'\n', nls));
            line += nls;
            i = end;
        } else if b[i] == b'"' || b[i] == b'\'' {
            let (end, nls) = scan_c_quoted(b, i, b[i])?;
            out.extend_from_slice(&b[i..end]);
            line += nls;
            i = end;
        } else {
            if b[i] == b'\n' {
                line += 1;
            }
            out.push(b[i]);
            i += 1;
        }
    }
    let stripped = String::from_utf8(out).map_err(|e| format!("invalid UTF-8 after comment strip: {e}"))?;
    Ok((stripped, spans))
}

// --- Comment Rule checks ---------------------------------------------------------------------------------------------

fn parse_2digits(b: &[u8]) -> Option<u8> {
    if b.len() >= 2 && b[0].is_ascii_digit() && b[1].is_ascii_digit() {
        Some((b[0] - b'0') * 10 + (b[1] - b'0'))
    } else {
        None
    }
}

fn check_iso_date(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for s in 0..b.len().saturating_sub(9) {
        if (s > 0 && is_word_byte(b[s - 1])) || !b[s..].starts_with(b"202") || !b[s + 3].is_ascii_digit() {
            continue;
        }
        if b[s + 4] != b'-' || b[s + 7] != b'-' || b.get(s + 10).is_some_and(|&c| is_word_byte(c)) {
            continue;
        }
        let m = parse_2digits(&b[s + 5..s + 7]);
        let d = parse_2digits(&b[s + 8..s + 10]);
        if m.is_some_and(|m| (1..=12).contains(&m)) && d.is_some_and(|d| (1..=31).contains(&d)) {
            return Some(format!("calendar date `{}`", &line[s..s + 10]));
        }
    }
    None
}

fn check_short_date(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for s in 0..b.len().saturating_sub(4) {
        if b[s + 2] != b'-' {
            continue;
        }
        let before_bad = s > 0 && (is_word_byte(b[s - 1]) || b[s - 1] == b'-');
        let after_bad = b.get(s + 5).is_some_and(|&c| is_word_byte(c) || c == b'-');
        if before_bad || after_bad {
            continue;
        }
        let m = parse_2digits(&b[s..s + 2]);
        let d = parse_2digits(&b[s + 3..s + 5]);
        if !(m.is_some_and(|m| (1..=12).contains(&m)) && d.is_some_and(|d| (1..=31).contains(&d))) {
            continue;
        }
        let left = line[..s].trim_end();
        if left.ends_with('(') {
            return Some(format!("short date `{}`", &line[s..s + 5]));
        }
        let trimmed = left.trim_end_matches([',', ':']).trim_end();
        let word = trimmed.rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
        if DATE_CONTEXT_WORDS.iter().any(|&w| word.eq_ignore_ascii_case(w)) {
            return Some(format!("short date `{}`", &line[s..s + 5]));
        }
    }
    None
}

fn check_ruling_ref(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c != b'#' || (i > 0 && is_word_byte(b[i - 1])) {
            continue;
        }
        let d = b[i + 1..].iter().take_while(|x| x.is_ascii_digit()).count();
        if (3..=6).contains(&d) && b.get(i + 1 + d).is_none_or(|&x| !is_word_byte(x)) {
            return Some(format!("internal ruling/finding reference `{}`", &line[i..i + 1 + d]));
        }
    }
    None
}

fn owner_in_parens(low: &str, start: usize, end: usize) -> Option<String> {
    if !low[..start].trim_end().ends_with('(') {
        return None;
    }
    let after = low[end..].trim_start();
    let first = after.as_bytes().first().copied();
    if matches!(first, None | Some(b')' | b',' | b';' | b':' | b'#')) || first.is_some_and(|c| c.is_ascii_digit()) {
        return Some("process actor `(owner ...)`".into());
    }
    let next_w = after.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).next().unwrap_or("");
    if !next_w.is_empty() && !TECH_OWNER_NEXT.contains(&next_w) {
        return Some(format!("process actor `(owner {next_w})`"));
    }
    None
}

fn check_process_actors(line: &str) -> Option<String> {
    let low = line.to_ascii_lowercase();
    let b = low.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && is_word_byte(b[i]) {
            i += 1;
        }
        let w = &low[start..i];
        if AI_NAMES.contains(&w) {
            return Some(format!("AI/agent mention `{w}`"));
        }
        if w == "coordinator" {
            return Some("process actor `coordinator`".into());
        }
        if w == "owner" {
            if let Some(hit) = owner_in_parens(&low, start, i) {
                return Some(hit);
            }
            let after = low[i..].trim_start_matches([' ', '\t', '-']);
            if after.starts_with('#') && after.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
                return Some("process actor `owner #...`".into());
            }
            let next_w =
                after.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).next().unwrap_or("");
            if OWNER_PROCESS_WORDS.contains(&next_w) {
                return Some(format!("process actor `owner {next_w}`"));
            }
        }
    }
    None
}

/// Blank allowlisted directive payloads (`LAYOUT(...)`, `UNSAFE(...)`, `ARCH(...)`, `TIER(...)`, `MEMO(...)`).
fn strip_directives(line: &str) -> String {
    let b = line.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        let hit = DIRECTIVES.iter().copied().find(|&d| {
            b[i..].starts_with(d.as_bytes())
                && (i == 0 || !is_word_byte(b[i - 1]))
                && b.get(i + d.len()) == Some(&b'(')
        });
        let Some(dir) = hit else {
            i += 1;
            continue;
        };
        let mut j = i + dir.len();
        let mut depth = 0usize;
        while j < b.len() {
            match b[j] {
                b'(' => depth += 1,
                b')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        j += 1;
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        out[i..j].fill(b' ');
        i = j;
    }
    String::from_utf8(out).unwrap_or_else(|_| line.to_string())
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

fn is_record_id(tok: &str) -> bool {
    if let Some(r) = tok.strip_prefix("D-") {
        return is_digits(r)
            || matches!(r, "X" | "T" | "C0")
            || r.strip_prefix('H').is_some_and(is_digits);
    }
    tok.strip_prefix("COMPAT-").is_some_and(is_digits) || tok.strip_prefix("SR-").is_some_and(is_digits)
}

fn is_proof_range(tok: &str) -> bool {
    let Some((a, b)) = tok.split_once('-') else { return false };
    let one = |s: &str| s.len() >= 2 && s.as_bytes()[0].is_ascii_uppercase() && is_digits(&s[1..]);
    one(a) && one(b)
}

fn is_allowlisted_token(tok: &str, contracts: &BTreeSet<String>) -> bool {
    if is_record_id(tok) || contracts.contains(tok) || is_proof_range(tok) || TECH_EXACT.contains(&tok) {
        return true;
    }
    if tok.strip_prefix("P-").is_some_and(is_digits) || tok.strip_prefix("A-").is_some_and(is_digits) {
        return true;
    }
    if let Some(rest) = tok.strip_prefix("CP")
        && rest.split_once('-').is_some_and(|(n, _)| is_digits(n))
    {
        return true;
    }
    TECH_PREFIXES.iter().any(|&p| tok.starts_with(p))
}

fn is_story_or_plan_id(tok: &str, contracts: &BTreeSet<String>) -> bool {
    if is_allowlisted_token(tok, contracts) {
        return false;
    }
    if tok.strip_prefix("R-H").is_some_and(|r| r.as_bytes().first().is_some_and(u8::is_ascii_digit)) {
        return true;
    }
    let parts: Vec<&str> = tok.split('-').collect();
    let (seg0, seg1) = (parts[0], parts[1]);
    if SHORT_PLAN_PREFIXES.contains(&seg0) {
        return true;
    }
    if seg0.len() == 1 {
        return false;
    }
    if seg0.len() == 2 {
        let two_letters = seg0.bytes().all(|c| c.is_ascii_uppercase());
        let word_letters = seg1.bytes().filter(u8::is_ascii_uppercase).count();
        return two_letters && seg1.len() >= 3 && word_letters >= 3;
    }
    if matches!(seg0, "X86" | "X87") {
        return parts.len() >= 3;
    }
    seg0.bytes().filter(u8::is_ascii_uppercase).count() >= 2
}

fn check_story_ids(line: &str, contracts: &BTreeSet<String>) -> Option<String> {
    let scrubbed = strip_directives(line);
    let b = scrubbed.as_bytes();
    let seg_len = |at: usize| b[at..].iter().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).count();
    let mut s = 0;
    while s < b.len() {
        let prev_bad = s > 0 && (is_word_byte(b[s - 1]) || b[s - 1] == b'-');
        if prev_bad || !b[s].is_ascii_uppercase() {
            s += 1;
            continue;
        }
        let first = seg_len(s);
        let (mut end, mut parts) = (s + first, 1usize);
        while b.get(end) == Some(&b'-') {
            let n = seg_len(end + 1);
            if n == 0 {
                break;
            }
            end += 1 + n;
            parts += 1;
        }
        let next_bad = b.get(end).is_some_and(|&c| is_word_byte(c));
        if parts >= 2 && !next_bad && is_story_or_plan_id(&scrubbed[s..end], contracts) {
            return Some(format!("story/plan ID `{}`", &scrubbed[s..end]));
        }
        s = end.max(s + 1);
    }
    None
}

fn check_header_internal(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for s in 0..b.len() {
        if s > 0 && (is_word_byte(b[s - 1]) || b[s - 1] == b'-') {
            continue;
        }
        if b[s..].starts_with(b"D-") {
            let mut end = s + 2;
            while end < b.len() && (b[end].is_ascii_alphanumeric() || b[end] == b'.') {
                end += 1;
            }
            let tok = line[s..end].trim_end_matches('.');
            let head = tok.split('.').next().unwrap_or("");
            if is_record_id(head) {
                return Some(format!("internal record ID `{tok}` in public header template"));
            }
        }
    }
    let mut pos = 0;
    while let Some(rel) = line[pos..].find(".tsv") {
        let at = pos + rel;
        let end = at + 4;
        if b.get(end).is_none_or(|&c| !is_word_byte(c)) {
            let mut start = at;
            while start > 0 && (is_word_byte(b[start - 1]) || matches!(b[start - 1], b'/' | b'-' | b'.')) {
                start -= 1;
            }
            if start < at && b[start..at].iter().any(u8::is_ascii_alphanumeric) {
                return Some(format!("repo table filename `{}` in public header template", &line[start..end]));
            }
        }
        pos = end;
    }
    None
}

fn check_used_to_note(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let b = low.as_bytes();
    let mut pos = 0;
    while let Some(rel) = low[pos..].find("used to") {
        let at = pos + rel;
        let end = at + 7;
        let left_ok = at == 0 || !is_word_byte(b[at - 1]);
        let right_ok = b.get(end).is_none_or(|&c| !is_word_byte(c));
        if left_ok && right_ok {
            return true;
        }
        pos = end;
    }
    false
}

fn clean_comment_line(raw: &str, is_block: bool, is_first: bool, is_last: bool) -> &str {
    let mut s = raw.trim_end_matches('\r');
    if is_block {
        if is_first {
            s = s.trim_start().strip_prefix("/*").unwrap_or(s);
        } else {
            s = s.trim_start().trim_start_matches('*');
        }
        if is_last {
            s = s.trim_end().strip_suffix("*/").unwrap_or(s);
        }
    } else if is_first {
        let t = s.trim_start();
        s = t.strip_prefix("//!").or_else(|| t.strip_prefix("///")).or_else(|| t.strip_prefix("//")).unwrap_or(t);
    }
    s
}

/// Lint a single source string (`path` uses `/`-separators). If `changed_lines` is `Some`, only 1-based line numbers
/// in that set are checked. Returns `(violations, advisory_notes)`.
pub(crate) fn lint_source(
    path: &str,
    src: &str,
    changed_lines: Option<&BTreeSet<usize>>,
    contracts: &BTreeSet<String>,
) -> Result<(Vec<Violation>, Vec<String>), String> {
    let header_tpl = is_header_template(path);
    if is_self_exempt(path) || (!header_tpl && health::is_generated(src)) {
        return Ok((Vec::new(), Vec::new()));
    }
    let Some(lang) = lang_of(path) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let spans = match lang {
        Lang::Rust => rustlex::comments(src).ok_or_else(|| format!("{path}: could not lex Rust source"))?,
        Lang::C => c_lex(src).map_err(|e| format!("{path}: {e}"))?.1,
    };
    let mut violations = Vec::new();
    let mut notes = Vec::new();
    for span in &spans {
        if changed_lines.is_some_and(|set| set.range(span.start_line..=span.end_line).next().is_none()) {
            continue;
        }
        let is_block = span.text.starts_with("/*");
        let lines: Vec<&str> = span.text.split('\n').collect();
        for (idx, raw) in lines.iter().enumerate() {
            let line_no = span.start_line + idx;
            if changed_lines.is_some_and(|set| !set.contains(&line_no)) {
                continue;
            }
            let text = clean_comment_line(raw, is_block, idx == 0, idx + 1 == lines.len());
            let checks: [(&'static str, Option<String>); 5] = [
                ("date", check_iso_date(text).or_else(|| check_short_date(text))),
                ("ruling-ref", check_ruling_ref(text)),
                ("process-actor", check_process_actors(text)),
                ("story-id", check_story_ids(text, contracts)),
                ("header-internal", if header_tpl { check_header_internal(text) } else { None }),
            ];
            for (rule, hit) in checks {
                if let Some(detail) = hit {
                    violations.push(Violation { path: path.to_string(), line: line_no, rule, detail });
                }
            }
            if check_used_to_note(text) {
                notes.push(format!("{path}:{line_no}: past-tense `used to` (verify this is not changelog narration)"));
            }
        }
    }
    Ok((violations, notes))
}

// --- Diff and file collection ----------------------------------------------------------------------------------------

fn git_out(root: &Path, args: &[&str]) -> Result<String, String> {
    let o = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("git: {e}"))?;
    if !o.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn parse_hunk_range(token: &str) -> Option<(usize, usize)> {
    let (s, c) = token.split_once(',').unwrap_or((token, "1"));
    Some((s.parse().ok()?, c.parse().ok()?))
}

/// Parse `git diff -U0` into per-file sets of 1-based added/changed line numbers.
pub(crate) fn parse_diff_added_lines(diff: &str) -> BTreeMap<String, BTreeSet<usize>> {
    let mut out: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut cur: Option<String> = None;
    let (mut old_rem, mut new_rem) = (0usize, 0usize);
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            cur = None;
            old_rem = 0;
            new_rem = 0;
            continue;
        }
        if old_rem > 0 || new_rem > 0 {
            if line.starts_with('+') {
                new_rem = new_rem.saturating_sub(1);
            } else if line.starts_with('-') {
                old_rem = old_rem.saturating_sub(1);
            } else if line.starts_with(' ') {
                old_rem = old_rem.saturating_sub(1);
                new_rem = new_rem.saturating_sub(1);
            }
            continue;
        }
        if let Some(f) = line.strip_prefix("+++ ") {
            let f = f.trim_matches('"');
            cur = if f == "/dev/null" { None } else { Some(f.strip_prefix("b/").unwrap_or(f).to_string()) };
        } else if let Some(hunk) = line.strip_prefix("@@ ")
            && let Some(path) = cur.as_deref()
        {
            let mut parts = hunk.split_whitespace();
            let old = parts.next().and_then(|w| w.strip_prefix('-')).and_then(parse_hunk_range);
            let new = parts.next().and_then(|w| w.strip_prefix('+')).and_then(parse_hunk_range);
            if let (Some((_, oc)), Some((start, nc))) = (old, new) {
                old_rem = oc;
                new_rem = nc;
                if nc > 0 {
                    out.entry(path.to_string()).or_default().extend(start..start + nc);
                }
            }
        }
    }
    out
}

/// Changed files with their added/changed 1-based lines (`None` = whole file added) from git against `mb`.
fn git_changed_lines(root: &Path, mb: &str) -> Result<BTreeMap<String, Option<BTreeSet<usize>>>, String> {
    let diff = git_out(root, &["diff", "-U0", "--no-color", "--no-ext-diff", mb])?;
    let mut map: BTreeMap<String, Option<BTreeSet<usize>>> =
        parse_diff_added_lines(&diff).into_iter().map(|(k, v)| (k, Some(v))).collect();
    let untracked = git_out(root, &["ls-files", "-o", "--exclude-standard"])?;
    for f in untracked.lines().map(str::trim).filter(|l| !l.is_empty()) {
        map.insert(f.to_string(), None);
    }
    Ok(map)
}

/// Resolve the primed merge-base source directory (`$HOME/wl/src/<merge_base>`) for a synced role tree.
fn synced_base_dir(root: &Path) -> Option<PathBuf> {
    let mb = crate::changed::read_kv(&root.join(".synced")).remove("merge_base")?;
    if mb.is_empty() {
        return None;
    }
    let dir = std::env::var_os("HOME").map(PathBuf::from)?.join("wl/src").join(mb);
    dir.is_dir().then_some(dir)
}

/// Changed files with added/changed 1-based lines in a synced role tree (`.changed` against primed `base_dir`).
pub(crate) fn role_changed_lines(root: &Path, base_dir: &Path) -> Result<Entries, String> {
    let list = fs::read_to_string(root.join(".changed")).map_err(|e| format!("no .git and no .changed ({e})"))?;
    let mut out = BTreeMap::new();
    for f in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Ok(new_bytes) = fs::read(root.join(f)) else { continue };
        let new = String::from_utf8_lossy(&new_bytes);
        let Ok(old_bytes) = fs::read(base_dir.join(f)) else {
            out.insert(f.to_string(), None);
            continue;
        };
        let old = String::from_utf8_lossy(&old_bytes);
        if old == new {
            continue;
        }
        let mut old_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for l in old.lines() {
            *old_counts.entry(l.trim_end_matches('\r')).or_default() += 1;
        }
        let mut added = BTreeSet::new();
        for (idx, l) in new.lines().enumerate() {
            let key = l.trim_end_matches('\r');
            match old_counts.get_mut(key) {
                Some(n) if *n > 0 => *n -= 1,
                _ => {
                    added.insert(idx + 1);
                }
            }
        }
        if !added.is_empty() {
            out.insert(f.to_string(), Some(added));
        }
    }
    Ok(out)
}

fn walk_supported(root: &Path, p: &Path, out: &mut Vec<String>) {
    if p.is_file() {
        if let Ok(rel) = p.strip_prefix(root)
            && let Some(s) = rel.to_str()
        {
            let rel = s.replace('\\', "/");
            if lang_of(&rel).is_some() {
                out.push(rel);
            }
        }
        return;
    }
    let Ok(rd) = fs::read_dir(p) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for e in entries {
        if e.file_name().is_some_and(|n| n == "target" || n == ".git") {
            continue;
        }
        walk_supported(root, &e, out);
    }
}

fn lint_entries(
    root: &Path,
    entries: &BTreeMap<String, Option<BTreeSet<usize>>>,
    contracts: &BTreeSet<String>,
) -> Result<(Vec<Violation>, Vec<String>, usize), String> {
    let mut violations = Vec::new();
    let mut notes = Vec::new();
    let mut checked = 0usize;
    for (rel, lines) in entries {
        if lang_of(rel).is_none() || is_self_exempt(rel) {
            continue;
        }
        let Ok(bytes) = fs::read(root.join(rel)) else { continue };
        let src = String::from_utf8_lossy(&bytes);
        if !is_header_template(rel) && health::is_generated(&src) {
            continue;
        }
        checked += 1;
        let (v, n) = lint_source(rel, &src, lines.as_ref(), contracts)?;
        violations.extend(v);
        notes.extend(n);
    }
    Ok((violations, notes, checked))
}

/// Precheck's `comment-lint` gate on added/changed comment lines against the merge base.
pub fn gate(root: &Path, base_ref: Option<&str>, base_dir: Option<&Path>) -> Result<Gate, String> {
    let contracts = load_layout_contracts(root);
    let entries = match base_ref {
        Some(mb) => git_changed_lines(root, mb)?,
        None => {
            if !root.join(".changed").exists() {
                return Ok(Gate {
                    findings: Vec::new(),
                    notes: vec!["no .git and no .changed: comment-lint skipped".into()],
                    files_checked: 0,
                });
            }
            let Some(dir) = base_dir.filter(|d| d.is_dir()) else {
                return Ok(Gate {
                    findings: Vec::new(),
                    notes: vec!["no merge-base source (sync with --base or pass --base-src): skipped".into()],
                    files_checked: 0,
                });
            };
            role_changed_lines(root, dir)?
        }
    };
    let (violations, notes, files_checked) = lint_entries(root, &entries, &contracts)?;
    let findings = violations.iter().map(Violation::format).collect();
    Ok(Gate { findings, notes, files_checked })
}

fn matches_filter(rel: &str, filters: &[String]) -> bool {
    if filters.is_empty() {
        return true;
    }
    filters.iter().any(|f| {
        let f = f.trim_end_matches('/');
        rel == f || rel.starts_with(&format!("{f}/"))
    })
}

fn walk_paths(root: &Path, paths: &[String]) -> BTreeMap<String, Option<BTreeSet<usize>>> {
    let mut files = Vec::new();
    if paths.is_empty() {
        for d in DEFAULT_DIRS {
            walk_supported(root, &root.join(d), &mut files);
        }
    } else {
        for p in paths {
            walk_supported(root, &root.join(p), &mut files);
        }
    }
    files.into_iter().map(|f| (f, None)).collect()
}

type Entries = BTreeMap<String, Option<BTreeSet<usize>>>;

fn collect_lint_entries(root: &Path, base: &str, all: bool, paths: &[String]) -> Result<Option<Entries>, String> {
    if all {
        return Ok(Some(walk_paths(root, paths)));
    }
    if root.join(".git").exists() {
        return match git_out(root, &["merge-base", "HEAD", base]) {
            Ok(mb) => {
                let m = git_changed_lines(root, mb.trim())?
                    .into_iter()
                    .filter(|(rel, _)| matches_filter(rel, paths))
                    .collect();
                Ok(Some(m))
            }
            Err(why) => {
                println!("comment-lint: note: no merge base with {base} ({why}); pass --all or --base <ref>");
                Ok(None)
            }
        };
    }
    if root.join(".changed").exists() {
        let Some(base_dir) = synced_base_dir(root) else {
            println!("comment-lint: note: no merge-base source for synced role; pass --all to scan full files");
            return Ok(None);
        };
        let m =
            role_changed_lines(root, &base_dir)?.into_iter().filter(|(rel, _)| matches_filter(rel, paths)).collect();
        return Ok(Some(m));
    }
    if !paths.is_empty() {
        return Ok(Some(walk_paths(root, paths)));
    }
    println!("comment-lint: note: no git history and no .changed; pass --all or <path>...");
    Ok(None)
}

/// `cargo xtask comment-lint [--base <ref>] [--all] [<path>...]`.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (mut base, mut all, mut paths) = (DEFAULT_BASE.to_string(), false, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--all" => all = true,
            "--base" => base = it.next().ok_or("comment-lint: --base needs a value")?.clone(),
            x if x.starts_with('-') => {
                let u = "usage: cargo xtask comment-lint [--base <ref>] [--all] [<path>...]";
                return Err(format!("comment-lint: unknown option `{x}` ({u})"));
            }
            p => paths.push(p.replace('\\', "/")),
        }
    }
    let Some(entries) = collect_lint_entries(root, &base, all, &paths)? else {
        return Ok(());
    };
    let contracts = load_layout_contracts(root);
    let (violations, notes, checked) = lint_entries(root, &entries, &contracts)?;
    for n in &notes {
        println!("comment-lint: note: {n}");
    }
    for v in &violations {
        eprintln!("{}", v.format());
    }
    if !violations.is_empty() {
        return Err(format!("{} violation(s) (see CONTRIBUTING.md \"Comments\")", violations.len()));
    }
    println!("comment-lint: ok ({checked} file(s) checked)");
    Ok(())
}

// --- Mechanical `comment-only` diff verifier -------------------------------------------------------------------------

fn line_number(src: &str, byte_offset: usize) -> usize {
    src.as_bytes()[..byte_offset.min(src.len())].iter().filter(|&&c| c == b'\n').count() + 1
}

/// Compare two `(tag, text, 1-based line)` token streams and report the first difference.
fn compare_tokens(path: &str, old: &[(u8, &str, usize)], new: &[(u8, &str, usize)]) -> Result<(), String> {
    for (k, (&(ak, at, al), &(bk, bt, bl))) in old.iter().zip(new).enumerate() {
        if ak != bk || at != bt {
            return Err(format!("{path}: code differs at token {k} (base line {al}: `{at}`, head line {bl}: `{bt}`)"));
        }
    }
    if old.len() != new.len() {
        let k = old.len().min(new.len());
        return if let Some(&(_, at, al)) = old.get(k) {
            Err(format!("{path}: code token removed at token {k} (base line {al}: `{at}`)"))
        } else {
            let &(_, bt, bl) = &new[k];
            Err(format!("{path}: code token added at token {k} (head line {bl}: `{bt}`)"))
        };
    }
    Ok(())
}

fn rust_kind_tag(k: rustlex::Kind) -> u8 {
    match k {
        rustlex::Kind::Ident => 0,
        rustlex::Kind::Lit => 1,
        rustlex::Kind::Life => 2,
        rustlex::Kind::Punct(_) => 3,
    }
}

/// Assert exact equality of `rustlex::lex` non-comment token streams `(kind, text)`.
pub(crate) fn verify_rust_comment_only(path: &str, old: &str, new: &str) -> Result<(), String> {
    let (old_s, old_t) = rustlex::lex(old).ok_or_else(|| format!("{path}: base does not lex"))?;
    let (new_s, new_t) = rustlex::lex(new).ok_or_else(|| format!("{path}: working tree does not lex"))?;
    let a: Vec<(u8, &str, usize)> =
        old_t.iter().map(|t| (rust_kind_tag(t.kind), &old_s[t.start..t.end], line_number(&old_s, t.start))).collect();
    let b: Vec<(u8, &str, usize)> =
        new_t.iter().map(|t| (rust_kind_tag(t.kind), &new_s[t.start..t.end], line_number(&new_s, t.start))).collect();
    compare_tokens(path, &a, &b)
}

const C_MULTI_OPS: &[&[u8]] = &[
    b"<<=", b">>=", b"...", b"==", b"!=", b"<=", b">=", b"&&", b"||", b"<<", b">>", b"++", b"--", b"->", b"##",
    b"+=", b"-=", b"*=", b"/=", b"%=", b"&=", b"|=", b"^=",
];

/// Tokenize one comment-stripped C/asm line, preserving literals verbatim and `#define NAME(` adjacency.
fn tokenize_c_line(line: &str, line_no: usize, out: &mut Vec<(String, usize)>) {
    let b = line.as_bytes();
    let start_len = out.len();
    let mut i = 0;
    while i < b.len() {
        if matches!(b[i], b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }
        let had_space = i > 0 && matches!(b[i - 1], b' ' | b'\t');
        if b[i] == b'"' || b[i] == b'\'' {
            let end = scan_c_quoted(b, i, b[i]).map_or(i + 1, |(e, _)| e);
            out.push((line[i..end].to_string(), line_no));
            i = end;
        } else if is_word_byte(b[i]) {
            let s = i;
            while i < b.len() && is_word_byte(b[i]) {
                i += 1;
            }
            out.push((line[s..i].to_string(), line_no));
        } else if let Some(op) = C_MULTI_OPS.iter().copied().find(|&op| b[i..].starts_with(op)) {
            out.push((line[i..i + op.len()].to_string(), line_no));
            i += op.len();
        } else {
            let define_fn = b[i] == b'('
                && !had_space
                && out.len() == start_len + 3
                && out[start_len].0 == "#"
                && out[start_len + 1].0 == "define";
            let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
            let tok = if define_fn { "(-fnmacro)".into() } else { line[i..i + ch_len].to_string() };
            out.push((tok, line_no));
            i += ch_len;
        }
    }
    if out.len() > start_len {
        out.push(("<newline>".into(), line_no));
    }
}

/// Tokenize comment-stripped C/asm text into `(token, 1-based line)` entries, collapsing comment-only blank lines.
fn c_tokens(stripped: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (idx, line) in stripped.split('\n').enumerate() {
        tokenize_c_line(line, idx + 1, &mut out);
    }
    out
}

/// Assert exact token equality after stripping comments and normalizing horizontal whitespace.
pub(crate) fn verify_c_comment_only(path: &str, old: &str, new: &str) -> Result<(), String> {
    let (old_s, _) = c_lex(old).map_err(|e| format!("{path}: base: {e}"))?;
    let (new_s, _) = c_lex(new).map_err(|e| format!("{path}: working tree: {e}"))?;
    let (old_t, new_t) = (c_tokens(&old_s), c_tokens(&new_s));
    let a: Vec<(u8, &str, usize)> = old_t.iter().map(|(t, l)| (0, t.as_str(), *l)).collect();
    let b: Vec<(u8, &str, usize)> = new_t.iter().map(|(t, l)| (0, t.as_str(), *l)).collect();
    compare_tokens(path, &a, &b)
}

/// Verify that `old` -> `new` for `path` changes only comments.
pub(crate) fn verify_comment_only_pair(path: &str, old: &str, new: &str) -> Result<(), String> {
    match lang_of(path) {
        Some(Lang::Rust) => verify_rust_comment_only(path, old, new),
        Some(Lang::C) => verify_c_comment_only(path, old, new),
        None => Ok(()),
    }
}

fn is_synced_role(root: &Path) -> bool {
    !root.join(".git").exists() && root.join(".changed").exists()
}

fn is_regular_file(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
}

fn finish_comment_only(checked: usize, errs: &[String], base: &str) -> Result<(), String> {
    for e in errs {
        eprintln!("comment-only: {e}");
    }
    if !errs.is_empty() {
        return Err(format!("{} file(s) have non-comment changes", errs.len()));
    }
    println!("comment-only: ok ({checked} file(s) verified against {base})");
    Ok(())
}

/// Verify comment-only changes in a `.git`-less synced role tree against its primed merge-base directory.
fn run_only_synced(root: &Path, base_dir: Option<&Path>, base: &str) -> Result<(), String> {
    let Some(base_dir) = base_dir.filter(|d| d.is_dir()) else {
        return Err("comment-only: no primed merge-base source directory for synced role (sync with --base)".into());
    };
    let list = fs::read_to_string(root.join(".changed"))
        .map_err(|e| format!("comment-only: cannot read .changed ({e})"))?;
    let mut files: BTreeSet<String> =
        list.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    let synced = crate::changed::read_kv(&root.join(".synced"));
    let deleted: BTreeSet<String> = synced.get("deleted").map_or_else(BTreeSet::new, |v| {
        v.split('\t').map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect()
    });
    files.extend(deleted.iter().cloned());

    let mut checked = 0usize;
    let mut errs = Vec::new();
    for rel in files.iter().filter(|f| lang_of(f.as_str()).is_some()) {
        checked += 1;
        if deleted.contains(rel) {
            errs.push(format!("{rel}: deleted file is not a comment-only change"));
            continue;
        }
        let base_path = base_dir.join(rel);
        let head_path = root.join(rel);
        if !is_regular_file(&base_path) {
            errs.push(format!("{rel}: missing in merge base (added or non-regular file)"));
            continue;
        }
        if !is_regular_file(&head_path) {
            errs.push(format!("{rel}: missing in working tree (deleted or non-regular file)"));
            continue;
        }
        let old = match fs::read(&base_path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                errs.push(format!("{rel}: cannot read merge-base file ({e})"));
                continue;
            }
        };
        let new = match fs::read(&head_path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                errs.push(format!("{rel}: cannot read working-tree file ({e})"));
                continue;
            }
        };
        if let Err(msg) = verify_comment_only_pair(rel, &old, &new) {
            errs.push(msg);
        }
    }
    finish_comment_only(checked, &errs, base)
}

fn run_only_with_base(root: &Path, args: &[String], synced_base: Option<&Path>) -> Result<(), String> {
    let mut base = DEFAULT_BASE.to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--base" => base = it.next().ok_or("comment-only: --base needs a value")?.clone(),
            other => {
                let u = "usage: cargo xtask comment-only [--base <ref>]";
                return Err(format!("comment-only: unexpected argument `{other}` ({u})"));
            }
        }
    }
    if is_synced_role(root) {
        return run_only_synced(root, synced_base, &base);
    }
    let mb = git_out(root, &["merge-base", "HEAD", &base])?.trim().to_string();
    let mut files: BTreeSet<String> = git_out(root, &["diff", "--name-only", &mb])?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    let untracked = git_out(root, &["ls-files", "-o", "--exclude-standard"])?;
    for f in untracked.lines().map(str::trim).filter(|l| !l.is_empty()) {
        files.insert(f.to_string());
    }
    let mut checked = 0usize;
    let mut errs = Vec::new();
    for rel in files.iter().filter(|f| lang_of(f.as_str()).is_some()) {
        checked += 1;
        let spec = format!("{mb}:{rel}");
        let old = Command::new("git")
            .current_dir(root)
            .args(["show", &spec])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let new = fs::read(root.join(rel)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        if let Err(e) = verify_comment_only_pair(rel, &old, &new) {
            errs.push(e);
        }
    }
    finish_comment_only(checked, &errs, &base)
}

/// `cargo xtask comment-only [--base <ref>]`.
pub fn run_only(root: &Path, args: &[String]) -> Result<(), String> {
    let base_dir = synced_base_dir(root);
    run_only_with_base(root, args, base_dir.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contracts() -> BTreeSet<String> {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let loaded = load_layout_contracts(repo);
        assert!(loaded.contains("FN-ALIGN-EXPORTS") && loaded.contains("RAWMEMCHR-LOOP-32"), "{loaded:?}");
        loaded
    }

    fn lint_rs(src: &str) -> (Vec<Violation>, Vec<String>) {
        lint_source("crates/core/src/demo.rs", src, None, &contracts()).unwrap()
    }

    fn rules(v: &[Violation]) -> Vec<&'static str> {
        v.iter().map(|x| x.rule).collect()
    }

    // no spec clause: date checks catch ISO and contextual short dates while sparing bit/section ranges
    #[test]
    fn dates_flag_iso_and_contextual_short_dates_only() {
        for bad in [
            "// Decided on 2026-11-04.\n",
            "// Added 2025-01-15.\n",
            "// Window (11-14 to 11-18).\n",
            "// Note (11-18): kept.\n",
            "// owner 12-15: keep.\n",
            "// coordinator 10-11: keep.\n",
            "// ruling 11-07: keep.\n",
            "// audit 12-23: keep.\n",
        ] {
            let (v, _) = lint_rs(bad);
            assert!(rules(&v).contains(&"date"), "expected date hit for {bad:?}, got {v:?}");
        }
        for ok in [
            "// Unix epoch 1970-01-01 and C99 1999-01-01.\n",
            "// Invalid month 2026-13-01 or day 2026-11-32.\n",
            "// Check bits 10-11 and 0-3,8,10-11.\n",
            "// Hacker's Delight §10-17.\n",
        ] {
            let (v, _) = lint_rs(ok);
            assert!(v.is_empty(), "false positive on {ok:?}: {v:?}");
        }
    }

    // no spec clause: #NNN..#NNNNNN flags internal citations while allowing 1-2 digit GitHub refs and attributes
    #[test]
    fn ruling_refs_flag_3_to_6_digits_and_skip_short_and_syntax() {
        for bad in ["// See #269.\n", "// Ruling #4888.\n", "// Finding #11893.\n", "// Ticket #123456.\n"] {
            let (v, _) = lint_rs(bad);
            assert_eq!(rules(&v), ["ruling-ref"], "{bad:?}: {v:?}");
        }
        for ok in [
            "// GitHub #46 and GitHub #27.\n",
            "// #[allow(dead_code)] and #define FOO 1.\n",
            "// foo#1234 is part of an identifier, #123abc is hex, #1234567 is 7 digits.\n",
        ] {
            let (v, _) = lint_rs(ok);
            assert!(v.is_empty(), "false positive on {ok:?}: {v:?}");
        }
    }

    // no spec clause: process actors and AI mentions are flagged without tripping technical ownership terms
    #[test]
    fn process_actors_and_ai_mentions_avoid_technical_owner() {
        for bad in [
            "// Kept (owner ruling).\n",
            "// Kept (owner, keep it).\n",
            "// Kept (owner condition: zero cost).\n",
            "// Kept per owner decision.\n",
            "// Kept per owner item 3.\n",
            "// Decided by coordinator.\n",
            "// Written by claude / opus / sonnet / gemini / codex / subagent.\n",
        ] {
            let (v, _) = lint_rs(bad);
            assert!(rules(&v).contains(&"process-actor"), "expected process-actor for {bad:?}, got {v:?}");
        }
        for ok in [
            "// Under the owner's lock, wake the slab owner and mutex owner.\n",
            "// Wait for (owner tid) or (owner thread) to release.\n",
            "// ELF note owner \"GNU\" with ABI version.\n",
        ] {
            let (v, _) = lint_rs(ok);
            assert!(v.is_empty(), "false positive on {ok:?}: {v:?}");
        }
    }

    // no spec clause: story/plan IDs catch named slugs and short plan IDs while honoring the full allowlist
    #[test]
    fn story_ids_and_allowlist_rules() {
        for bad in [
            "// OPAQUE-AUDIT: keep no_builtins.\n",
            "// EFFICIENT-BY-CONSTRUCTION: zero copy.\n",
            "// ERROR-H-NORETURN: exit path.\n",
            "// SSE2-MID: fast loop.\n",
            "// SO-MUTANT-PRODUCTS: partial rebuild.\n",
            "// DL-17 and OD-6 and IP-27 and R-H7 and R15-1 and L14-1.\n",
            "// LAYOUT(RAWMEMCHR-LOOP-32): added by MY-STORY-1.\n",
        ] {
            let (v, _) = lint_rs(bad);
            assert!(rules(&v).contains(&"story-id"), "expected story-id for {bad:?}, got {v:?}");
        }
        for ok in [
            "// UTF-8, UCS-2, ISO-8859-1, EUC-JP, KOI8-R, IBM-1047, CP1252-EXT, BIG5-HKSCS, SHIFT-JIS, TIS-620.\n",
            "// Convert US-ASCII, ASCII-7, LATIN-1, WINDOWS-1252, MAC-ROMAN, EBCDIC-US.\n",
            "// Per RFC-3629, IEEE-754, POSIX-2024, SUS-V4, XSI-EXT, CVE-2024, CWE-125, GNU-EXT, GLIBC-2.\n",
            "// Uses SSE-2, AVX-512, SHA-256, CRC-32, ELF-32, ELF-64, X86-64, AMD-64, C-ABI.\n",
            "// Committed records: D-27.94, D-4.21, D-X.289, D-T.1, D-C0.2, D-H3, COMPAT-12, SR-7.\n",
            "// Layout contracts and directives: FN-ALIGN-EXPORTS, LAB-ONLY, P-1, A-2, R-5, R-6.\n",
            "// FS-ORDER: keep mount order.\n",
            "// LAYOUT(RAWMEMCHR-LOOP-32) UNSAFE(EXPORT) ARCH(X86-64) TIER(FAST-SCAN) MEMO(LOCALE-KEY).\n",
            "// Proof steps L1-L4 and X1-X6: NON-NULL, READ-ONLY, NO-OP, IN-PLACE, LOCK-FREE, BIG-ENDIAN.\n",
            "// The re-read was reached before returning.\n",
        ] {
            let (v, _) = lint_rs(ok);
            assert!(v.is_empty(), "false positive on {ok:?}: {v:?}");
        }
    }

    // no spec clause: string literals and raw/C strings never trigger comment-lint; `used to` is advisory only
    #[test]
    fn literals_are_ignored_and_used_to_is_note_only() {
        let src = concat!(
            "fn demo() {\n",
            "    let a = \"// 2026-11-04 OPAQUE-AUDIT #4888 (owner ruling)\";\n",
            "    let b = r#\"/* DL-17 coordinator 2026-10-11 */\"#;\n",
            "    let c = cr#\"// claude #7791\"#;\n",
            "}\n",
            "// This table is used to fold case.\n",
        );
        let (v, notes) = lint_rs(src);
        assert!(v.is_empty(), "literals or `used to` should not fail: {v:?}");
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("used to"), "{notes:?}");
    }

    // no spec clause: public header templates also reject D-* record IDs and *.tsv repo filenames
    #[test]
    fn header_templates_reject_internal_records_and_tsv_names() {
        let c = contracts();
        let tpl = "/* Per D-X.173 and headers/levels.tsv (layouts.tsv). */\n#define FOO 1\n";
        let (v, _) = lint_source("headers/sys/mount.h.in", tpl, None, &c).unwrap();
        assert_eq!(rules(&v), ["header-internal"], "{v:?}");
        let frag = "/* Table values come from visibility.tsv. */\n";
        let (v_tsv, _) = lint_source("headers/stdio.h.d/io.frag", frag, None, &c).unwrap();
        assert_eq!(rules(&v_tsv), ["header-internal"], "{v_tsv:?}");
        // Outside headers/, D-X.173 and *.tsv are allowed.
        let (v_ok, _) = lint_source("crates/core/src/demo.rs", "// Per D-X.173 and layouts.tsv.\n", None, &c).unwrap();
        assert!(v_ok.is_empty(), "{v_ok:?}");
        // Generated libc-include headers and self-exempt files are skipped.
        let gen_h = "/* @generated by `cargo xtask headers-gen`. Do not edit. */\n/* OPAQUE-AUDIT #4888 */\n";
        assert!(lint_source("libc-include/stdio.h", gen_h, None, &c).unwrap().0.is_empty());
        let bad_cmt = "// OPAQUE-AUDIT 2026-11-04 #4888\n";
        assert!(lint_source("xtask/src/comment_lint.rs", bad_cmt, None, &c).unwrap().0.is_empty());
        assert!(lint_source("xtask/src/health/comments.rs", bad_cmt, None, &c).unwrap().0.is_empty());
    }

    // no spec clause: base-relative line filtering checks only added/changed comment lines
    #[test]
    fn changed_lines_filter_checks_only_edited_comment_lines() {
        let src = "/* OLD-STORY on line 1\n * clean line 2\n * NEW-STORY on line 3\n */\nfn f() {}\n";
        let c = contracts();
        let line2: BTreeSet<usize> = [2].into();
        assert!(lint_source("crates/core/src/demo.rs", src, Some(&line2), &c).unwrap().0.is_empty());
        let line3: BTreeSet<usize> = [3].into();
        let (v, _) = lint_source("crates/core/src/demo.rs", src, Some(&line3), &c).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].line, v[0].rule), (3, "story-id"));
        let diff = concat!(
            "diff --git a/crates/core/src/demo.rs b/crates/core/src/demo.rs\n",
            "--- a/crates/core/src/demo.rs\n",
            "+++ b/crates/core/src/demo.rs\n",
            "@@ -1,0 +3,2 @@\n",
            "+++ x;\n",
            "+b\n",
            "@@ -10,2 +12,0 @@\n",
            "-old1\n",
            "-old2\n",
            "@@ -20,1 +20,1 @@\n",
            "-prev\n",
            "+// Added 2026-11-04.\n",
        );
        let parsed = parse_diff_added_lines(diff);
        assert_eq!(parsed.keys().collect::<Vec<_>>(), ["crates/core/src/demo.rs"], "{parsed:?}");
        assert_eq!(parsed["crates/core/src/demo.rs"], BTreeSet::from([3, 4, 20]));
    }

    // no spec clause: synced role trees diff only added lines against base_dir and skip cleanly without base_dir
    #[test]
    fn role_changed_lines_checks_only_added_lines_against_base_dir() {
        let tmp = std::env::temp_dir().join(format!("xtask-comment-lint-role-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let (role, base) = (tmp.join("role"), tmp.join("base"));
        fs::create_dir_all(role.join("crates/core/src")).unwrap();
        fs::create_dir_all(base.join("crates/core/src")).unwrap();
        fs::write(base.join("crates/core/src/a.rs"), "// OLD-STORY-1\npub fn f() {}\n").unwrap();
        fs::write(role.join("crates/core/src/a.rs"), "// OLD-STORY-1\n// Clean note.\npub fn f() {}\n").unwrap();
        fs::write(role.join(".changed"), "crates/core/src/a.rs\n").unwrap();

        let lines = role_changed_lines(&role, &base).unwrap();
        assert_eq!(lines["crates/core/src/a.rs"], Some(BTreeSet::from([2])));
        let ok = gate(&role, None, Some(&base)).unwrap();
        assert!(ok.findings.is_empty(), "untouched legacy line must not fail: {:?}", ok.findings);

        // Adding a violating comment line fails only on the new line.
        fs::write(role.join("crates/core/src/a.rs"), "// OLD-STORY-1\n// Added 2026-11-04.\npub fn f() {}\n")
            .unwrap();
        let bad = gate(&role, None, Some(&base)).unwrap();
        assert_eq!(bad.findings.len(), 1, "{:?}", bad.findings);
        assert!(bad.findings[0].contains("crates/core/src/a.rs:2: date:"), "{:?}", bad.findings);

        // A genuinely new file absent from base_dir has all its lines checked.
        fs::write(role.join("crates/core/src/new.rs"), "// Added 2026-11-04.\npub fn g() {}\n").unwrap();
        fs::write(role.join(".changed"), "crates/core/src/a.rs\ncrates/core/src/new.rs\n").unwrap();
        let lines2 = role_changed_lines(&role, &base).unwrap();
        assert_eq!(lines2["crates/core/src/new.rs"], None);

        // Without base_dir, gate skips cleanly with a note instead of flagging untouched legacy comments.
        let skipped = gate(&role, None, None).unwrap();
        assert!(skipped.findings.is_empty() && !skipped.notes.is_empty(), "{:?} {:?}", skipped.findings, skipped.notes);
        let _ = fs::remove_dir_all(&tmp);
    }

    // no spec clause: C/asm lexer handles // with \\\n continuations, block comments, and quoted literals
    #[test]
    fn c_lexer_handles_continuations_and_prevents_token_pasting() {
        let src = concat!(
            "int/*c*/x = 1; // line 1 \\\n",
            "  line 2 with 2026-11-04\n",
            "const char *s = \"// 2026-11-04\";\n",
            "char q = '\"'; /* ok */\n",
        );
        let (stripped, spans) = c_lex(src).unwrap();
        assert!(stripped.contains("int x = 1;"), "comment replaced with space: {stripped:?}");
        assert_eq!(spans.len(), 3, "{spans:?}");
        assert_eq!((spans[1].start_line, spans[1].end_line), (1, 2));
        let (v, _) = lint_source("csys/src/demo.c", src, None, &contracts()).unwrap();
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!((v[0].line, v[0].rule), (2, "date"));
    }

    // no spec clause: comment-only verifier passes pure comment edits and rejects any 1-token code change
    #[test]
    fn comment_only_passes_comment_edits_and_refuses_code_changes() {
        let rs_old = "//! Old header\n/// Doc\nfn add(a: i32, b: i32) -> i32 {\n    /* nested /* c */ */ a + b\n}\n";
        let rs_new = "/// Updated doc\nfn add(a: i32, b: i32) -> i32 {\n    a + b // sum\n}\n";
        assert!(verify_comment_only_pair("crates/core/src/a.rs", rs_old, rs_new).is_ok());
        let rs_bad = "/// Updated doc\nfn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n";
        let err = verify_comment_only_pair("crates/core/src/a.rs", rs_old, rs_bad).unwrap_err();
        assert!(err.contains("crates/core/src/a.rs") && err.contains("`+`") && err.contains("`-`"), "{err}");

        let c_old = "/* header\n * line 2\n */\n#define A 1 /* val */\nint/*c*/foo(int x) {\n    return x + A;\n}\n";
        let c_new = "#define A 1\nint foo(int x) {\n    return x + A;\n}\n";
        assert!(verify_comment_only_pair("csys/src/a.c", c_old, c_new).is_ok());
        let c_bad = "#define A 2\nint foo(int x) {\n    return x + A;\n}\n";
        let err = verify_comment_only_pair("csys/src/a.c", c_old, c_bad).unwrap_err();
        assert!(err.contains("csys/src/a.c") && err.contains("`1`") && err.contains("`2`"), "{err}");
        let c_merge = "#define A 1 int foo(int x) {\n    return x + A;\n}\n";
        assert!(verify_comment_only_pair("csys/src/a.c", c_old, c_merge).is_err());
        let c_paste = "#define A 1\nintfoo(int x) {\n    return x + A;\n}\n";
        assert!(verify_comment_only_pair("csys/src/a.c", c_old, c_paste).is_err());
        assert!(verify_comment_only_pair("headers/a.h.in", "#define F(x) (x)\n", "#define F (x) (x)\n").is_err());

        let s_old = "/* entry */\n\tmov %rax, %rbx /* save */\n\tret\n";
        let s_new = "\tmov %rax, %rbx\n\tret\n";
        let s_bad = "\tmov %rax, %rcx\n\tret\n";
        assert!(verify_comment_only_pair("csys/src/machine/a.S", s_old, s_new).is_ok());
        assert!(verify_comment_only_pair("csys/src/machine/a.S", s_old, s_bad).is_err());
    }

    // no spec clause: end-to-end git ratchet and comment-only verification on a scratch repository
    #[test]
    fn git_gate_and_comment_only_work_end_to_end() {
        let tmp = std::env::temp_dir().join(format!("xtask-comment-lint-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("crates/core/src")).unwrap();
        let git = |args: &[&str]| {
            let o = Command::new("git")
                .current_dir(&tmp)
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        fs::write(tmp.join("crates/core/src/a.rs"), "// OLD-STORY-1\npub fn f() -> u32 { 1 }\n").unwrap();
        git(&["add", "crates/core/src/a.rs"]);
        git(&["commit", "-q", "-m", "base"]);
        let base = git(&["rev-parse", "HEAD"]);
        // Edit only line 2 comment cleanly: pre-existing OLD-STORY-1 on line 1 stays untouched and unflagged.
        let file = tmp.join("crates/core/src/a.rs");
        fs::write(&file, "// OLD-STORY-1\n// Returns one.\npub fn f() -> u32 { 1 }\n").unwrap();
        let g = gate(&tmp, Some(&base), None).unwrap();
        assert!(g.findings.is_empty(), "{:?}", g.findings);
        assert!(run_only(&tmp, &["--base".into(), base.clone()]).is_ok());
        // Adding a violating comment line triggers the base-relative gate.
        fs::write(&file, "// OLD-STORY-1\n// Added 2026-11-04.\npub fn f() -> u32 { 1 }\n").unwrap();
        let g = gate(&tmp, Some(&base), None).unwrap();
        assert_eq!(g.findings.len(), 1, "{:?}", g.findings);
        assert!(g.findings[0].contains("crates/core/src/a.rs:2: date:"), "{:?}", g.findings);
        // Changing 1 code token makes `comment-only` fail.
        fs::write(tmp.join("crates/core/src/a.rs"), "// OLD-STORY-1\npub fn f() -> u32 { 2 }\n").unwrap();
        assert!(run_only(&tmp, &["--base".into(), base]).is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    // no spec clause: synced role comment-only verifies comment edits and fails closed on code/add/delete/missing base
    #[test]
    fn synced_role_comment_only_verifies_and_fails_closed() {
        let tmp = std::env::temp_dir().join(format!("xtask-comment-only-synced-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let (role, base) = (tmp.join("role"), tmp.join("base"));
        fs::create_dir_all(role.join("crates/core/src")).unwrap();
        fs::create_dir_all(role.join("csys/src")).unwrap();
        fs::create_dir_all(role.join("handoff")).unwrap();
        fs::create_dir_all(base.join("crates/core/src")).unwrap();
        fs::create_dir_all(base.join("csys/src")).unwrap();

        fs::write(base.join("crates/core/src/a.rs"), "// old\npub fn f() -> u32 { 1 }\n").unwrap();
        fs::write(role.join("crates/core/src/a.rs"), "// updated\npub fn f() -> u32 { 1 }\n").unwrap();
        fs::write(base.join("csys/src/b.c"), "/* old */\nint g(void) { return 0; }\n").unwrap();
        fs::write(role.join("csys/src/b.c"), "/* new */\nint g(void) { return 0; }\n").unwrap();
        fs::write(role.join("handoff/note.md"), "non-source file\n").unwrap();
        let clean_changed = "crates/core/src/a.rs\ncsys/src/b.c\nhandoff/note.md\n";
        fs::write(role.join(".changed"), clean_changed).unwrap();
        fs::write(role.join(".synced"), "merge_base=deadbeef0000\n").unwrap();

        // Comment-only changes in Rust and C pass (non-source files ignored).
        let args = ["--base".to_string(), "origin/next".to_string()];
        assert!(run_only_with_base(&role, &args, Some(&base)).is_ok());

        // Executable token change fails.
        fs::write(role.join("crates/core/src/a.rs"), "// updated\npub fn f() -> u32 { 2 }\n").unwrap();
        let err = run_only_with_base(&role, &[], Some(&base)).unwrap_err();
        assert!(err.contains("non-comment changes"), "expected token diff failure, got {err}");
        fs::write(role.join("crates/core/src/a.rs"), "// updated\npub fn f() -> u32 { 1 }\n").unwrap();

        // Newly added source file (absent in merge base) fails even when comment-only.
        fs::write(role.join("crates/core/src/added.rs"), "// comment only\n").unwrap();
        fs::write(role.join(".changed"), format!("{clean_changed}crates/core/src/added.rs\n")).unwrap();
        assert!(run_only_with_base(&role, &[], Some(&base)).is_err(), "newly added file must fail");
        let _ = fs::remove_file(role.join("crates/core/src/added.rs"));
        fs::write(role.join(".changed"), clean_changed).unwrap();

        // Deleted file listed in `.synced` `deleted=` fails even when omitted from `.changed`.
        fs::write(role.join(".synced"), "merge_base=deadbeef0000\ndeleted=crates/core/src/gone.rs\n").unwrap();
        assert!(run_only_with_base(&role, &[], Some(&base)).is_err(), "deleted= entry must fail");
        fs::write(role.join(".synced"), "merge_base=deadbeef0000\n").unwrap();

        // File present in merge base and `.changed` but missing in working tree fails.
        fs::write(base.join("crates/core/src/removed.rs"), "pub fn r() {}\n").unwrap();
        fs::write(role.join(".changed"), format!("{clean_changed}crates/core/src/removed.rs\n")).unwrap();
        assert!(run_only_with_base(&role, &[], Some(&base)).is_err(), "missing working-tree file must fail");
        fs::write(role.join(".changed"), clean_changed).unwrap();

        // Missing merge-base directory fails closed both via helper and top-level `run_only`.
        let err_none = run_only_with_base(&role, &[], None).unwrap_err();
        assert!(err_none.contains("merge-base"), "{err_none}");
        let err_missing = run_only_with_base(&role, &[], Some(&tmp.join("no-such-base"))).unwrap_err();
        assert!(err_missing.contains("merge-base"), "{err_missing}");
        fs::write(role.join(".synced"), "merge_base=0000000000000000000000000000000000000000-absent\n").unwrap();
        let err_top = run_only(&role, &[]).unwrap_err();
        assert!(err_top.contains("merge-base"), "{err_top}");

        let _ = fs::remove_dir_all(&tmp);
    }
}
