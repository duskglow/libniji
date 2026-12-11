//! Comment signals, reported for a reviewer (not gated): comment lines narrating history (a date, an owner or
//! coordinator quote, a story id), a one-line comment restating the line below it, and a comment block longer than
//! the code it sits on (module docs `//!` excepted). Heuristics on the raw line text; each site lists the file.

use super::Report;
use super::scan::Text;

/// Upper-case tokens shaped like story ids that are names of standards, encodings and the like.
const NOT_STORY: &[&str] = &[
    "UTF", "ISO", "EUC", "KOI", "IBM", "GB", "BIG", "SHIFT", "JIS", "TIS", "ARMSCII", "GEORGIAN", "ANSI", "RFC",
    "IEEE", "CVE", "ECMA", "MS", "WINDOWS", "MAC", "ASCII", "LATIN", "HP", "DEC", "NATS", "CSN", "PT", "ES", "IT",
    "DIN", "EBCDIC", "NF", "BS", "CWI", "GOST", "INIS", "JUS", "KSC", "MSZ", "NC", "SEN", "US", "UCS", "X86", "AMD",
    "SSE", "AVX", "POSIX", "XSI", "LC_", "C-", "GNU", "TCP", "UDP", "IP", "IPV", "NUL", "EOF", "ABI", "API", "ELF",
    "DWARF", "TLS", "PIE", "PIC", "SIG", "S_", "O_", "AF", "SOCK", "MAP", "PROT", "CLOCK", "PATH", "LD", "GLIBC",
    "R_X86",
];

const STOP: &[&str] = &[
    "the", "and", "for", "with", "this", "that", "from", "into", "its", "are", "then", "else", "when", "all", "each",
    "not", "one", "via",
];

/// A story id (`ABC-DEF`, `PJ-17`, `CODE-HEALTH-TOOL-2`) starting at `s`: upper-case segments of 2+ characters (the
/// first 3+), joined by `-`; the length matched, 0 for none.
fn story_id_len(b: &[u8], s: usize) -> usize {
    let seg = |at: usize| b[at..].iter().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).count();
    let word = |at: usize| b.get(at).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    let first = seg(s);
    if first < 3 || word(s + first) {
        return 0;
    }
    let (mut end, mut parts) = (s + first, 1);
    while b.get(end) == Some(&b'-') {
        let n = seg(end + 1);
        let digits = b[end + 1..end + 1 + n].iter().all(u8::is_ascii_digit);
        if n == 0 || (n < 2 && !digits) || word(end + 1 + n) {
            break;
        }
        end += 1 + n;
        parts += 1;
    }
    if parts < 2 {
        return 0;
    }
    let id = &b[s..end];
    let cp = id.starts_with(b"CP") && id.get(2).is_some_and(u8::is_ascii_digit);
    let errno = id[0] == b'E'
        && id.iter().position(|&c| c == b'-').is_some_and(|d| id[1..d].iter().all(u8::is_ascii_uppercase));
    if cp || errno || NOT_STORY.iter().any(|p| id.starts_with(p.as_bytes())) { 0 } else { end - s }
}

/// `M-DD` at `s` (month 1-12, day 00-39), and its length.
fn month_day(b: &[u8], s: usize) -> usize {
    let d = |k: usize| b.get(k).is_some_and(u8::is_ascii_digit);
    let m = if d(s) && d(s + 1) {
        2
    } else if d(s) {
        1
    } else {
        return 0;
    };
    let month: u32 = String::from_utf8_lossy(&b[s..s + m]).parse().unwrap_or(0);
    let ok = (1..=12).contains(&month)
        && b.get(s + m) == Some(&b'-')
        && b.get(s + m + 1).is_some_and(|c| (b'0'..=b'3').contains(c))
        && d(s + m + 2)
        && !d(s + m + 3);
    if ok { m + 3 } else { 0 }
}

/// The line narrates history: a story id, an ISO date, `(owner `/`(coordinator `, `owner 12-10`, or a bare `12-10`
/// followed by `:`, `,`, `;`, `)` or a space.
pub(crate) fn history(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    if low.contains("(owner ")
        || low.contains("(owner,")
        || low.contains("(coordinator ")
        || low.contains("(coordinator,")
    {
        return true;
    }
    let b = line.as_bytes();
    let boundary = |k: usize| k == 0 || !(b[k - 1].is_ascii_alphanumeric() || b[k - 1] == b'_');
    for s in (0..b.len()).filter(|&s| boundary(s)) {
        if b[s].is_ascii_uppercase() && story_id_len(b, s) > 0 {
            return true;
        }
        if b[s..].starts_with(b"20")
            && b.len() >= s + 10
            && b[s + 4] == b'-'
            && b[s + 7] == b'-'
            && b[s..s + 10].iter().filter(|c| c.is_ascii_digit()).count() == 8
        {
            return true;
        }
        let md = month_day(b, s);
        if md == 0 {
            continue;
        }
        // `b[s]` is an ASCII digit, so `s` is a char boundary.
        let owner = low[..s].trim_end().trim_end_matches(',').ends_with("owner");
        let late = b[s] == b'1' && md == 5 && b.get(s + md).is_some_and(|c| b":,;) ".contains(c));
        if owner || late {
            return true;
        }
    }
    false
}

/// Lower-case words of 3+ letters, identifiers split at `_` and lower-to-upper case changes.
fn word_set(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in text.chars().chain(std::iter::once(' ')) {
        let split = !c.is_ascii_alphanumeric() || (prev_lower && c.is_ascii_uppercase());
        if split && !cur.is_empty() {
            if cur.len() >= 3 && !STOP.contains(&cur.as_str()) {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        if c.is_ascii_alphanumeric() {
            cur.push(c.to_ascii_lowercase());
        }
        prev_lower = c.is_ascii_lowercase();
    }
    out
}

/// A one-line comment that says no more than the code below it: 2 to 6 words, three quarters of them found
/// (as a prefix either way, or 5 shared leading letters) among the code line's identifier words.
pub(crate) fn restates(comment: &str, code: &str) -> bool {
    let c = word_set(comment.trim_start_matches(['/', '*', '!', ' ']));
    let k = word_set(code);
    let same = |a: &str, b: &str| {
        let (s, l) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        l.starts_with(s) || (s.len() >= 5 && l[..5] == s[..5])
    };
    let found = c.iter().filter(|w| k.iter().any(|x| same(w, x))).count();
    (2..=6).contains(&c.len()) && found * 4 >= c.len() * 3
}

/// Code lines (not blank) of the item or statement starting on line `k0`: to its body's closing brace, else its `;`.
fn described_lines(t: &Text, k0: usize) -> usize {
    let from = t.start_of(k0);
    let end = match t.body_open(from) {
        Some(open) => t.close_of(open).map_or(k0, |c| t.line_of(c)),
        None => t.bytes[from..].iter().position(|&c| c == b';').map_or(k0, |p| t.line_of(from + p)),
    };
    (k0..=end.min(t.code.len() - 1)).filter(|&k| !t.code[k].trim().is_empty()).count()
}

pub(crate) fn scan(t: &Text, path: &str, area: &str, rep: &mut Report) {
    let n = t.code.len();
    let hist: Vec<usize> =
        (0..n).filter(|&k| t.marks.get(k) == Some(&true) && !t.in_test(k) && history(t.raw[k])).collect();
    if let Some(&first) = hist.first() {
        rep.add(area, "history_comment_lines", hist.len());
        rep.site("history_comment_lines", area, path.to_string(), (path, first + 1), hist.len(), String::new());
    }
    let (mut restating, mut long) = (Vec::new(), Vec::new());
    let mut k = 0;
    while k < n {
        if !t.comment_only(k) || t.in_test(k) {
            k += 1;
            continue;
        }
        let a = k;
        while k < n && t.comment_only(k) {
            k += 1;
        }
        let module_doc = t.raw[a].trim_start().starts_with("//!") || t.raw[a].trim_start().starts_with("/*!");
        let mut next = k;
        while next < n && t.code[next].trim_start().starts_with("#[") {
            next += 1;
        }
        if module_doc || next >= n || t.code[next].trim().is_empty() {
            continue;
        }
        if k - a == 1 && next == k && restates(t.raw[a], t.code[k]) {
            restating.push(a);
        }
        let described = described_lines(t, next);
        if k - a > described {
            long.push((a, k - a, described));
        }
    }
    if let Some(&first) = restating.first() {
        rep.add(area, "restating_comments", restating.len());
        rep.site("restating_comments", area, path.to_string(), (path, first + 1), restating.len(), String::new());
    }
    if let Some(&(first, len, code)) = long.iter().max_by_key(|x| x.1 - x.2) {
        rep.add(area, "long_comment_blocks", long.len());
        rep.site(
            "long_comment_blocks",
            area,
            path.to_string(),
            (path, first + 1),
            long.len(),
            format!("largest: {len} comment lines on {code} code lines"),
        );
    }
}
