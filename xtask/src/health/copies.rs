//! Copied code: windows of consecutive significant lines found at two places or more. Exact copies compare the
//! whitespace-collapsed lines ([`EXACT_WINDOW`] lines); renamed copies compare them with identifiers and numbers
//! abstracted ([`RENAMED_WINDOW`] lines), skipping a window with fewer than half distinct lines (a table, not logic).
//! A file's count is the number of its significant lines inside some shared window.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};

use super::scan::FileScan;
use super::{EXACT_WINDOW, RENAMED_WINDOW, Report};

/// Keywords kept by the renamed-copy abstraction (a line's shape).
const KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in",
    "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
    "trait", "true", "type", "unsafe", "use", "where", "while", "dyn", "Some", "None", "Ok", "Err",
];

/// A line worth comparing: 12 characters or more, not an import, attribute or lone punctuation.
pub(crate) fn significant(norm: &str) -> bool {
    let skip = ["use ", "#[", "#![", "pub use ", "mod ", "pub mod ", "extern crate", "#include", "#define"];
    norm.len() >= 12 && !skip.iter().any(|p| norm.starts_with(p)) && !norm.bytes().all(|c| b" {}()[];,".contains(&c))
}

/// The line with identifiers and numbers abstracted to one token (`I`): a named constant and a literal are both
/// constants, so `first_chunk::<SIZE>` and `first_chunk::<16>` match.
pub(crate) fn abstracted(norm: &str) -> String {
    let b = norm.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphanumeric() || c == b'_' {
            let s = i;
            let num = c.is_ascii_digit();
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || (num && b[i] == b'.')) {
                i += 1;
            }
            let w = &norm[s..i];
            out.push_str(if num {
                "I"
            } else if KEYWORDS.contains(&w) {
                w
            } else {
                "I"
            });
        } else {
            out.push(c as char);
            i += 1;
        }
    }
    out
}

fn hash_of<T: Hash>(x: &T) -> u64 {
    let mut h = DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

/// Window key (the line hashes of `w` lines) -> starts (file, first line index).
type Windows = HashMap<u64, Vec<(u32, u32)>, BuildHasherDefault<IdHasher>>;

/// The keys are already hashes: pass them through.
#[derive(Default)]
struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) ^ u64::from(b);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

/// Covered significant lines per file, and per file its main partner (the file it shares most windows with).
fn covered(lines: &[Vec<u64>], w: usize, distinct: bool) -> (Vec<usize>, Vec<Option<(u32, usize)>>) {
    let mut wins = Windows::default();
    let mut seen = Vec::with_capacity(w);
    for (f, l) in lines.iter().enumerate() {
        for i in 0..l.len().saturating_sub(w - 1) {
            let win = &l[i..i + w];
            if distinct {
                seen.clear();
                seen.extend_from_slice(win);
                seen.sort_unstable();
                seen.dedup();
                if seen.len() < w / 2 {
                    continue;
                }
            }
            wins.entry(hash_of(&win)).or_default().push((f as u32, i as u32));
        }
    }
    let mut cover: Vec<Vec<bool>> = lines.iter().map(|l| vec![false; l.len()]).collect();
    let mut partners: Vec<HashMap<u32, usize>> = vec![HashMap::new(); lines.len()];
    for locs in wins.values().filter(|l| l.len() >= 2) {
        for &(f, i) in locs {
            cover[f as usize][i as usize..i as usize + w].iter_mut().for_each(|c| *c = true);
            for &(g, _) in locs.iter().filter(|(g, _)| *g != f) {
                *partners[f as usize].entry(g).or_default() += 1;
            }
        }
    }
    let counts = cover.iter().map(|c| c.iter().filter(|x| **x).count()).collect();
    let top = partners
        .iter()
        .map(|p| p.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, n)| (*g, *n)))
        .collect();
    (counts, top)
}

pub(crate) fn measure(scans: &[(String, &str, FileScan)], rep: &mut Report) {
    let exact: Vec<Vec<u64>> = scans.iter().map(|(_, _, s)| s.sig.iter().map(|(_, l)| hash_of(l)).collect()).collect();
    let renamed: Vec<Vec<u64>> =
        scans.iter().map(|(_, _, s)| s.sig.iter().map(|(_, l)| hash_of(&abstracted(l))).collect()).collect();
    for (signal, lines, w, distinct) in
        [("exact_copy_lines", &exact, EXACT_WINDOW, false), ("renamed_copy_lines", &renamed, RENAMED_WINDOW, true)]
    {
        let (counts, top) = covered(lines, w, distinct);
        for (k, (area, path, s)) in scans.iter().enumerate().filter(|(k, _)| counts[*k] > 0) {
            rep.add(area, signal, counts[k]);
            let note = match top[k] {
                Some((g, n)) => format!("most with {} ({n} windows)", scans[g as usize].1),
                None => "within the file".to_string(),
            };
            let line = s.sig.first().map_or(1, |x| x.0);
            rep.site(signal, area, path.to_string(), (path, line), counts[k], note);
        }
    }
}
