//! Signals that need every file's references: unreferenced and test-only functions (by name), shortcut pairs (a
//! helper `X` beside `X_n`/`fast_X`/... whose rare side has under a quarter of `X`'s call sites) and name twins (one
//! function name with bodies of 8 lines or more in two areas). Name matching, not resolution: reported lists.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::scan::{FileScan, words};
use super::{Report, Role};

const SUFFIXES: &[&str] = &[
    "_n",
    "_fast",
    "_short",
    "_quick",
    "_head",
    "_small",
    "_fastpath",
    "_slow",
    "_simple",
    "_lite",
    "_cached",
    "_memo",
    "_opt",
    "2",
    "_v2",
    "_alt",
    "_hot",
    "_cold",
    "_inline",
    "_once",
    "_raw",
];
const PREFIXES: &[&str] = &["fast_", "quick_", "short_", "small_", "cached_", "try_fast_"];
/// Names too common to judge by name (trait methods and constructors).
const COMMON: &[&str] = &["main", "new", "drop", "fmt", "default", "from", "next"];

#[derive(Default, Clone, Copy)]
struct Uses {
    all: usize,
    lib: usize,
    calls: usize,
}

/// Counts of each defined function name: identifier uses everywhere, in library (and generated) code, and as calls
/// (`name(` or `name::<..>(`, not `fn name(`) in library code.
fn uses(c: &Code, names: &BTreeSet<&str>) -> HashMap<String, Uses> {
    let mut out: HashMap<String, Uses> = names.iter().map(|n| (n.to_string(), Uses::default())).collect();
    for ((role, code), tests) in c.roles.iter().zip(c.stripped).zip(c.test_lines) {
        let lib_file = matches!(role, Role::Src | Role::Generated);
        let b = code.as_bytes();
        let mut prev: (usize, usize) = (0, 0);
        let mut line = 0;
        for (s, e) in words(b) {
            line += b[prev.1..s].iter().filter(|&&c| c == b'\n').count();
            let w = &code[s..e];
            let after_fn = &b[prev.0..prev.1] == b"fn" && prev.1 < s;
            prev = (s, e);
            let Some(u) = out.get_mut(w) else { continue };
            u.all += 1;
            if lib_file && !tests.get(line).copied().unwrap_or(false) {
                u.lib += 1;
                u.calls += usize::from(!after_fn && is_call(b, e));
            }
        }
    }
    out
}

fn is_call(b: &[u8], mut e: usize) -> bool {
    while e < b.len() && b[e] == b' ' {
        e += 1;
    }
    if b[e..].starts_with(b"::<") {
        let mut depth = 0;
        for (k, &c) in b.iter().enumerate().skip(e + 2) {
            depth += i32::from(c == b'<') - i32::from(c == b'>');
            if depth == 0 {
                e = k + 1;
                break;
            }
            if matches!(c, b';' | b'{' | b'}') {
                return false;
            }
        }
    }
    b.get(e) == Some(&b'(')
}

/// Every file's role, stripped text and test line ranges (0-based, inclusive), index-aligned.
pub(crate) struct Code<'a> {
    pub roles: &'a [Role],
    pub stripped: &'a [String],
    pub test_lines: &'a [Vec<bool>],
}

pub(crate) fn measure(code: &Code, scans: &[(String, &str, FileScan)], rep: &mut Report) {
    let mut defs_all: HashMap<&str, usize> = HashMap::new();
    let mut defs_lib: HashMap<&str, usize> = HashMap::new();
    for (_, _, s) in scans {
        for f in &s.funcs {
            *defs_all.entry(&f.name).or_default() += 1;
            *defs_lib.entry(&f.name).or_default() += usize::from(!f.test);
        }
    }
    let names: BTreeSet<&str> = defs_all.keys().copied().collect();
    let uses = uses(code, &names);
    for (area, path, s) in scans {
        for f in s.funcs.iter().filter(|f| !f.test && !f.export && !COMMON.contains(&f.name.as_str())) {
            let u = uses[&f.name];
            if u.all <= defs_all[f.name.as_str()] {
                rep.add(area, "unreferenced_fns", 1);
                rep.site("unreferenced_fns", area, f.fp.clone(), (path, f.line), f.lines, String::new());
            } else if u.lib <= defs_lib[f.name.as_str()] {
                rep.add(area, "test_only_fns", 1);
                rep.site("test_only_fns", area, f.fp.clone(), (path, f.line), f.lines, String::new());
            }
        }
    }
    shortcut_pairs(scans, &defs_lib, &uses, rep);
    name_twins(scans, rep);
}

fn shortcut_pairs(
    scans: &[(String, &str, FileScan)],
    defs: &HashMap<&str, usize>,
    uses: &HashMap<String, Uses>,
    rep: &mut Report,
) {
    let mut first_def: BTreeMap<&str, (&str, &str, usize)> = BTreeMap::new();
    for (area, path, s) in scans {
        for f in s.funcs.iter().filter(|f| !f.test) {
            first_def.entry(&f.name).or_insert((area, path, f.line));
        }
    }
    let rare = |base: &str, v: &str| {
        let ok =
            defs.get(v).is_some_and(|n| (1..=2).contains(n)) && defs.get(base).is_some_and(|n| (1..=2).contains(n));
        let (nb, nv) = (uses[base].calls, uses[v].calls);
        (ok && nb >= 10 && nv >= 1 && nv * 4 <= nb).then_some((nb, nv))
    };
    for (&v, &(area, path, line)) in &first_def {
        let bases = SUFFIXES
            .iter()
            .filter_map(|s| v.strip_suffix(s).filter(|b| v.len() > s.len() + 2 && !b.is_empty()))
            .chain(PREFIXES.iter().filter_map(|p| v.strip_prefix(p)));
        for base in bases.filter(|b| first_def.contains_key(b)) {
            if let Some((nb, nv)) = rare(base, v) {
                rep.add(area, "shortcut_pairs", 1);
                rep.site(
                    "shortcut_pairs",
                    area,
                    format!("{base}/{v}"),
                    (path, line),
                    nv,
                    format!("{base} {nb} call sites, {v} {nv}"),
                );
            }
        }
    }
}

fn name_twins(scans: &[(String, &str, FileScan)], rep: &mut Report) {
    let mut by_name: BTreeMap<&str, Vec<(&str, &str, usize, usize)>> = BTreeMap::new();
    for (area, path, s) in scans {
        for f in s.funcs.iter().filter(|f| !f.test && !f.export && f.name.len() > 5 && f.lines >= 8) {
            by_name.entry(&f.name).or_default().push((area, path, f.line, f.lines));
        }
    }
    for (name, defs) in by_name {
        let areas: BTreeSet<&str> = defs.iter().map(|d| d.0).collect();
        if areas.len() < 2 {
            continue;
        }
        let note = defs.iter().map(|(_, p, l, n)| format!("{p}:{l} ({n})")).collect::<Vec<_>>().join("; ");
        let total = defs.iter().map(|d| d.3).sum();
        rep.site("name_twins", defs[0].0, name.to_string(), (defs[0].1, defs[0].2), total, note);
    }
}
