//! Configuration conditions (plan/headers.md 2.3): the feature levels of each probed configuration, the smallest
//! condition over them that selects a set of configurations, and the condition of a name in the header that
//! shows it (visibility.tsv), ignoring the configurations that do not decide it.
use super::*;

/// Names whose visibility follows the compiler's language version, which the feature levels do not model: the
/// condition over the compiler's own language macros (`max_align_t` is the compiler's from C11 and C++11 on).
/// The generated configurations' probe (P2) is the check of each.
const LANGUAGE_MODE: &[(&str, &str)] = &[("max_align_t", "(defined __STDC_VERSION__ && __STDC_VERSION__ >= 201112L) || (defined __cplusplus && __cplusplus >= 201103L)")];

/// Functions (header, name) that C and C++98/03 declare and C++11 on does not: the C++ library's own `<cmath>`
/// declares `bool isinf (double)` there, which a C `int isinf (double)` contradicts. visibility.tsv cannot show this
/// (its C++ probe reads the name through the C++ library's `<math.h>`, which has it either way); a black-box probe of
/// the reference's own math.h under -nostdinc settles it (declared in C++98 and C++03, absent in C++11 to C++23, with
/// and without _GNU_SOURCE, _DEFAULT_SOURCE, _XOPEN_SOURCE=700). P4 part 1 (validation/headers_p4.py) is the check.
const NOT_CXX11: &[(&str, &str)] = &[("math.h", "isinf"), ("math.h", "isnan")];

/// Functions (header, name) that C++11 and later declare even when `_GNU_SOURCE` is undefined (ISO C++11
/// [support.start.term]): `visibility.tsv` cannot separate `defined __USE_ISOC11` from
/// `defined __USE_ISOC11 || defined __USE_ISOCXX11` because every C++ probe in `ftm-configs.tsv` has g++'s
/// predefined `_GNU_SOURCE` (`isoc == 2023`). Disjoining `defined __USE_ISOCXX11` preserves every probed
/// configuration while keeping them visible to libstdc++ `<cstdlib>` when a C++11+ unit undefines `_GNU_SOURCE`.
const ALSO_CXX11: &[(&str, &str)] = &[("stdlib.h", "at_quick_exit"), ("stdlib.h", "quick_exit")];

/// The level columns of `headers/levels.tsv`, their C names in `features.h` and the thresholds the
/// condition search may test (an empty list: a 0/1 flag).
pub(crate) const LEVEL_COLS: &[(&str, &str, &[i64])] = &[
    ("isoc", "__NIJI_ISOC", &[1999, 2011, 2023]),
    ("posix", "__NIJI_POSIX", &[1, 2, 199309, 199506, 200112, 200809]),
    ("xsi", "__NIJI_XSI", &[400, 450, 500, 600, 700]),
    // The two flag levels other software also tests by their reference names (features.h defines `__USE_MISC` and
    // `__USE_GNU` exactly when `__NIJI_MISC` and `__NIJI_GNU` are 1): a header tests the name when it is included, so
    // a program that defines `__USE_GNU` itself after a first libc header (less's pattern.h, before <regex.h>) sees
    // the GNU declarations of later headers, as with the reference (black-box probe).
    ("misc", "defined __USE_MISC", &[]),
    ("gnu", "defined __USE_GNU", &[]),
    ("lfs", "__NIJI_LFS", &[]),
    ("lfs64", "__NIJI_LFS64", &[]),
    ("fob64", "__NIJI_FOB64", &[]),
    ("time64", "__NIJI_TIME64", &[]),
    ("dynstack", "__NIJI_DYNSTACK", &[]),
    ("fortify", "__NIJI_FORTIFY", &[1, 2, 3]),
    ("cxx", "__NIJI_CXX", &[1, 2, 3]),
];

/// The reference's `__USE_*` name of a level threshold (column, threshold; 0 for a flag). features.h defines each
/// exactly when the level reaches the threshold (a unit test checks its text), so a condition tests the name instead
/// of the level: the same in every configuration, and a program that defines the name itself after a first libc
/// header gets what it gates in later headers, as with the reference (black-box probe, spec/abi/use-macro-effects.tsv;
/// records/decisions/D-X). ISO C 2023 has no such name; `fob64` stays a level (it selects redirections, which the
/// probe does not see).
pub(crate) const USE_NAMES: &[(&str, i64, &str)] = &[
    ("isoc", 1999, "__USE_ISOC99"),
    ("isoc", 2011, "__USE_ISOC11"),
    ("posix", 1, "__USE_POSIX"),
    ("posix", 2, "__USE_POSIX2"),
    ("posix", 199309, "__USE_POSIX199309"),
    ("posix", 199506, "__USE_POSIX199506"),
    ("posix", 200112, "__USE_XOPEN2K"),
    ("posix", 200809, "__USE_XOPEN2K8"),
    ("xsi", 400, "__USE_XOPEN"),
    ("xsi", 450, "__USE_XOPEN_EXTENDED"),
    ("xsi", 500, "__USE_UNIX98"),
    ("xsi", 600, "__USE_XOPEN2KXSI"),
    ("xsi", 700, "__USE_XOPEN2K8XSI"),
    ("lfs", 0, "__USE_LARGEFILE"),
    ("lfs64", 0, "__USE_LARGEFILE64"),
];

/// Cross-column `__USE_*` implications guaranteed by `features.h`: each `(col, thr)` threshold is also satisfied
/// whenever `(icol, ithr)` holds, so rendering `(col, thr)` includes the implying `__USE_*` family.
pub(crate) const CROSS_IMPLIES: &[(&str, i64, &str, i64)] = &[
    ("isoc", 2023, "gnu", 0),
    ("posix", 1, "xsi", 500),
    ("posix", 2, "xsi", 500),
    ("posix", 199309, "xsi", 500),
    ("posix", 199506, "xsi", 500),
    ("posix", 200112, "xsi", 600),
    ("posix", 200809, "xsi", 700),
    ("lfs", 0, "xsi", 500),
];

pub(crate) struct Levels {
    pub ids: Vec<String>,
    pub values: Vec<Vec<i64>>,
    pub reject: u64,
}

pub(crate) fn levels(root: &Path) -> Result<Levels, String> {
    let configs = tsv(root, "spec/abi/ftm-configs.tsv")?;
    let rows = tsv(root, LEVELS)?;
    let ids: Vec<String> = configs.iter().map(|r| r["id"].clone()).collect();
    if ids.len() > 64 {
        return Err("more than 64 configurations".into());
    }
    let got: Vec<&String> = rows.iter().map(|r| &r["id"]).collect();
    if got != ids.iter().collect::<Vec<_>>() {
        return Err(format!("{LEVELS}: ids differ from spec/abi/ftm-configs.tsv (same ids, same order)"));
    }
    let mut values = Vec::new();
    let mut reject = 0u64;
    for (i, r) in rows.iter().enumerate() {
        let mut v = Vec::new();
        for (col, _, _) in LEVEL_COLS {
            let s = r.get(*col).ok_or(format!("{LEVELS}: no column {col}"))?;
            v.push(s.parse::<i64>().map_err(|_| format!("{LEVELS}: {} {col} = {s:?}", r["id"]))?);
        }
        if r.get("reject").map(|s| s == "1").unwrap_or(false) {
            reject |= 1 << i;
        }
        values.push(v);
    }
    Ok(Levels { ids, values, reject })
}

/// A literal: level column `col` compared with `thr` (flags: `thr` 0 means "is set"), maybe negated.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Lit {
    pub(crate) col: usize,
    pub(crate) thr: i64,
    pub(crate) neg: bool,
}

/// Bitmask of the lowest `n` configurations (`0..=64`); `n == 64` is `u64::MAX`.
pub(crate) fn all_mask(n: usize) -> u64 {
    assert!(n <= 64, "more than 64 configurations ({n})");
    if n == 64 { u64::MAX } else { (1u64 << n) - 1 }
}

impl Lit {
    fn mask(&self, lv: &Levels) -> u64 {
        let all = all_mask(lv.ids.len());
        let m = lv.values.iter().enumerate().filter(|(_, v)| if self.thr == 0 { v[self.col] != 0 } else { v[self.col] >= self.thr }).fold(0u64, |m, (i, _)| m | 1 << i);
        if self.neg { !m & all } else { m }
    }
    /// Whether this literal renders purely in terms of `__USE_*` macros rather than an internal `__NIJI_*` level.
    fn is_use_name(&self) -> bool {
        let col = LEVEL_COLS[self.col].0;
        matches!(col, "misc" | "gnu") || USE_NAMES.iter().any(|(c, t, _)| *c == col && *t == self.thr)
    }
    pub(crate) fn render(&self) -> String {
        let col = LEVEL_COLS[self.col].0;
        let mut names: Vec<String> = Vec::new();
        if USE_NAMES.iter().any(|(c, t, _)| *c == col && *t == self.thr) {
            // The levels of a column nest, and the condition search relies on it: a name stands for its threshold or
            // any higher one, so a program's own higher name (`__USE_XOPEN2K`) also brings what the lower ones gate.
            names.extend(USE_NAMES.iter().filter(|(c, t, _)| *c == col && *t >= self.thr).map(|(_, _, u)| format!("defined {u}")));
        } else if CROSS_IMPLIES.iter().any(|(c, t, _, _)| *c == col && *t == self.thr) {
            let name = LEVEL_COLS[self.col].1;
            names.push(if self.thr == 0 { name.to_string() } else { format!("{name} >= {}", self.thr) });
        }
        if !names.is_empty() {
            for &(c, t, icol, ithr) in CROSS_IMPLIES {
                if c != col || t != self.thr {
                    continue;
                }
                if USE_NAMES.iter().any(|(uc, ut, _)| *uc == icol && *ut == ithr) {
                    for (_, _, u) in USE_NAMES.iter().filter(|(uc, ut, _)| *uc == icol && *ut >= ithr) {
                        let d = format!("defined {u}");
                        if !names.contains(&d) {
                            names.push(d);
                        }
                    }
                } else if let Some((_, iname, _)) = LEVEL_COLS.iter().find(|lc| lc.0 == icol) {
                    let d = if ithr == 0 { (*iname).to_string() } else { format!("{iname} >= {ithr}") };
                    if !names.contains(&d) {
                        names.push(d);
                    }
                }
            }
            let any = if names.len() == 1 { names[0].clone() } else { format!("({})", names.join(" || ")) };
            return format!("{}{any}", if self.neg { "!" } else { "" });
        }
        let name = LEVEL_COLS[self.col].1;
        match (self.thr, self.neg) {
            (0, false) => name.to_string(),
            (0, true) => format!("!{name}"),
            (t, false) => format!("{name} >= {t}"),
            (t, true) => format!("{name} < {t}"),
        }
    }
}

/// Top-level split of `s` on `op` (`"&&"` or `"||"`), ignoring operators inside parentheses.
fn split_top<'a>(s: &'a str, op: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let bytes = s.as_bytes();
    let opb = op.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ if depth == 0 && bytes[i..].starts_with(opb) => {
                out.push(s[start..i].trim());
                i += opb.len();
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(s[start..].trim());
    out
}

/// Strip outer parentheses that enclose the entire expression.
fn strip_parens(mut s: &str) -> &str {
    loop {
        let t = s.trim();
        if !(t.starts_with('(') && t.ends_with(')')) {
            return t;
        }
        let mut depth = 0i32;
        let mut wraps = true;
        for (i, b) in t.bytes().enumerate() {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
                if depth == 0 && i + 1 < t.len() {
                    wraps = false;
                    break;
                }
            }
        }
        if wraps {
            s = &t[1..t.len() - 1];
        } else {
            return t;
        }
    }
}

/// Whether rendered condition `a` syntactically implies `b` without relying on cross-column level implications
/// that a program's standalone `#define __USE_*` can break.
pub(crate) fn implies_syntactically(a: &str, b: &str) -> bool {
    let (a, b) = (strip_parens(a), strip_parens(b));
    if b == "1" || a == b {
        return true;
    }
    let a_and = split_top(a, "&&");
    if a_and.len() > 1 {
        return a_and.iter().any(|part| implies_syntactically(part, b));
    }
    let b_and = split_top(b, "&&");
    if b_and.len() > 1 {
        return b_and.iter().all(|part| implies_syntactically(a, part));
    }
    let a_or = split_top(a, "||");
    let b_or = split_top(b, "||");
    if a_or.len() > 1 || b_or.len() > 1 {
        return a_or.iter().all(|ap| b_or.iter().any(|bp| strip_parens(ap) == strip_parens(bp)));
    }
    false
}

/// Conjoin two rendered preprocessor conditions, parenthesizing any top-level disjunction.
pub(crate) fn conjoin(a: &str, b: &str) -> String {
    let wrap = |s: &str| if split_top(s, "||").len() > 1 { format!("({s})") } else { s.to_string() };
    format!("{} && {}", wrap(a), wrap(b))
}

/// The C condition true in exactly the configurations of `target` among `care` (see the module text).
pub(crate) fn condition(lv: &Levels, target: u64, care: u64) -> Option<String> {
    let t = target & care;
    if t == care {
        return Some("1".into());
    }
    if t == 0 {
        return Some("0".into());
    }
    let mut lits = Vec::new();
    for (c, (_, _, thr)) in LEVEL_COLS.iter().enumerate() {
        let ts: Vec<i64> = if thr.is_empty() { vec![0] } else { thr.to_vec() };
        for th in ts {
            lits.push(Lit { col: c, thr: th, neg: false });
            lits.push(Lit { col: c, thr: th, neg: true });
        }
    }
    let mut terms: Vec<(Vec<Lit>, u64)> = lits.iter().map(|l| (vec![*l], l.mask(lv))).collect();
    for (i, a) in lits.iter().enumerate() {
        for b in &lits[i + 1..] {
            // Two columns, or a range of one column (`>= lo && < hi`, e.g. POSIX 1 up to 199506).
            if a.col != b.col || (a.thr < b.thr && !a.neg && b.neg) {
                terms.push((vec![*a, *b], a.mask(lv) & b.mask(lv)));
            }
        }
    }
    terms.retain(|(_, m)| m & t != 0 && m & care & !t == 0);
    let mut left = t;
    let mut chosen: Vec<&Vec<Lit>> = Vec::new();
    let non_use = |ls: &[Lit]| ls.iter().filter(|l| !l.is_use_name()).count();
    while left != 0 {
        // Ties go to fewer literals, then fewer non-`__USE_*` literals (so `!defined __USE_MISC` beats
        // `__NIJI_ISOC < 2023` on pure X/Open sets), then the first term (level columns in table order): stable output.
        let best = terms.iter().rev().max_by(|a, b| {
            (a.1 & left)
                .count_ones()
                .cmp(&(b.1 & left).count_ones())
                .then(b.0.len().cmp(&a.0.len()))
                .then(non_use(&b.0).cmp(&non_use(&a.0)))
        })?;
        if best.1 & left == 0 {
            return None;
        }
        left &= !best.1;
        chosen.push(&best.0);
    }
    let parts: Vec<String> = chosen.iter().map(|ls| ls.iter().map(|l| l.render()).collect::<Vec<_>>().join(" && ")).collect();
    Some(if parts.len() == 1 { parts[0].clone() } else { parts.iter().map(|p| if p.contains("&&") { format!("({p})") } else { p.clone() }).collect::<Vec<_>>().join(" || ") })
}

/// `configs` of visibility.tsv (`*`, ids, or `!` and the ids it is not visible in) as a mask.
pub(crate) fn mask_of(lv: &Levels, configs: &str) -> Result<u64, String> {
    let all = all_mask(lv.ids.len());
    let (neg, list) = match configs.strip_prefix('!') {
        Some(rest) => (true, rest),
        None if configs == "*" => return Ok(all),
        None => (false, configs),
    };
    let mut m = 0u64;
    for id in list.split(',') {
        let i = lv.ids.iter().position(|x| x == id).ok_or(format!("unknown configuration {id:?}"))?;
        m |= 1 << i;
    }
    Ok(if neg { !m & all } else { m })
}

impl Gen<'_> {
    /// Whether the included headers supply (name, kind) in every configuration this header's row asks for and
    /// that matters (the ones `dont_care` leaves): otherwise this header emits it too, under its own condition.
    pub(super) fn is_covered(&self, name: &str, kind: &str) -> bool {
        let Some(&have) = self.covered.get(&(name.to_string(), kind.to_string())) else { return false };
        // The union tag of C++ has no row of its own in any header: always declared here, behind the shared guard.
        if kind == "typedef" && self.union_tag(name) {
            return false;
        }
        let Some(r) = self.t.vis_row(&self.header, name, kind) else { return true };
        let all = all_mask(self.t.lv.ids.len());
        let want = mask_of(&self.t.lv, &r["configs"]).unwrap_or(0) & all & !self.dont_care(name, kind);
        want & !have == 0
    }

    /// Whether a structure or union tag a member needs ([`Gen::emit_nested`]) comes from the included headers in
    /// every configuration that matters: this header's own row of the tag, as [`Gen::is_covered`], or without one,
    /// every configuration. An included header may define it with no libniji guard (`<net/ppp_defs.h>` shows the
    /// kernel's `struct ppp_comp_stats` that `<net/if_ppp.h>`'s `struct ifpppcstatsreq` holds), so the tag is
    /// not defined here again.
    pub(super) fn nested_tag_covered(&self, name: &str, kind: &str) -> bool {
        let Some(&have) = self.covered.get(&(name.to_string(), kind.to_string())) else { return false };
        if self.t.vis_row(&self.header, name, kind).is_some() {
            return self.is_covered(name, kind);
        }
        let all = all_mask(self.t.lv.ids.len());
        all & !self.dont_care(name, kind) & !have == 0
    }

    /// The configurations of the C++ language (every level column `cxx` above 0, none rejected).
    fn cxx_mask(&self) -> u64 {
        let col = LEVEL_COLS.iter().position(|c| c.0 == "cxx").unwrap_or(0);
        self.t.lv.values.iter().enumerate().filter(|(i, v)| v[col] > 0 && self.t.lv.reject >> i & 1 == 0).fold(0u64, |m, (i, _)| m | 1 << i)
    }

    /// The configurations of C++11 and later (level column `cxx` 2 or more).
    fn cxx11_mask(&self) -> u64 {
        let col = LEVEL_COLS.iter().position(|c| c.0 == "cxx").unwrap_or(0);
        self.t.lv.values.iter().enumerate().filter(|(_, v)| v[col] >= 2).fold(0u64, |m, (i, _)| m | 1 << i)
    }

    /// A typedef of a union that typedefs.tsv gives no C++ spelling (`pthread_attr_t`): C++ declares the tag itself.
    /// Not a transparent union (`__SOCKADDR_ARG`): C++ has no such union, the name is the pointer macro there
    /// (`pointer_form`), so a C++ socket call takes a `struct sockaddr *` and a null pointer.
    /// Not a typedef that visibility.tsv shows as a typedef in C++ too (`La_x86_64_vector`): there the reference's
    /// C++ `union N *` does not compile, so the union is unnamed and the typedef names it for linkage.
    pub(super) fn union_tag(&self, name: &str) -> bool {
        let td = self.t.typedefs.get(&("typedef".to_string(), name.to_string()));
        let cxx_typedef = td.and_then(|r| self.t.vis_row(&r["header"], name, "typedef")).is_some_and(|v| mask_of(&self.t.lv, &v["configs"]).unwrap_or(0) & self.cxx_mask() != 0);
        td.is_some_and(|r| r["cxx"].is_empty())
            && !cxx_typedef
            && !self.t.typedefs.contains_key(&("struct".to_string(), name.to_string()))
            && !aggregates::transparent_union(self.t.layouts.get(name).and_then(|rows| rows.iter().find(|r| r["member"].is_empty())))
            && self.aggregate(name).is_some_and(|a| a.kw == "union")
    }

    pub(super) fn rows(&self, name: &str) -> Vec<&BTreeMap<String, String>> {
        self.t.vis_rows(&self.header, name).collect()
    }

    /// The configurations that do not decide a condition: rejected ones, those where the header
    /// itself does not compile, and those where (name, kind) is visible without any header.
    pub(super) fn dont_care(&self, name: &str, kind: &str) -> u64 {
        self.t.lv.reject | self.t.vis_dont_care(&self.header, name, kind)
    }

    pub(super) fn cond(&mut self, name: &str, kind: Option<&str>) -> String {
        let rows = self.rows(name);
        let Some(r) = rows.iter().find(|r| kind.map(|k| r["kind"] == k).unwrap_or(true)) else {
            self.errors.push(format!("{}: {name} has no visibility.tsv row", self.header));
            return "0".into();
        };
        let all = all_mask(self.t.lv.ids.len());
        let care = all & !self.dont_care(name, &r["kind"]);
        let target = match mask_of(&self.t.lv, &r["configs"]) {
            Ok(m) => m,
            Err(e) => {
                self.errors.push(format!("{}: {name}: {e}", self.header));
                return "0".into();
            }
        };
        // A union typedef without a C++ spelling is a union tag in C++, which the visibility probe does not classify as
        // a typedef: it is declared in every C++ configuration where the C typedef is.
        let target = if r["kind"] == "typedef" && self.union_tag(name) { target | self.cxx_mask() } else { target };
        let target = if r["kind"] == "function" && NOT_CXX11.contains(&(self.header.as_str(), name)) { target & !self.cxx11_mask() } else { target };
        let configs = r["configs"].clone();
        // The _FORTIFY_SOURCE configurations (-O2 probes) belong to slice 18 (fortify): when no condition over the
        // levels separates a name there, they stop deciding it, and the generated tests keep the C probe's other rows.
        let fortify = self.fortify_mask();
        let c = match condition(&self.t.lv, target, care).or_else(|| condition(&self.t.lv, target & !fortify, care & !fortify)) {
            Some(c) => c,
            None => match LANGUAGE_MODE.iter().find(|(n, _)| *n == name) {
                Some((_, c)) => (*c).to_string(),
                None => {
                    self.errors.push(format!("{}: {name}: no condition over the levels selects {configs}", self.header));
                    return "0".into();
                }
            },
        };
        if r["kind"] == "function" && ALSO_CXX11.contains(&(self.header.as_str(), name)) && !implies_syntactically("defined __USE_ISOCXX11", &c) {
            format!("{c} || defined __USE_ISOCXX11")
        } else {
            c
        }
    }

    /// The condition of the tag `inner_kind inner` (a structure or union) in this header when the header shows it in
    /// fewer of the configurations that matter than `outer_kind outer` (an aggregate with a member of that type, or a
    /// typedef named for linkage through the tag), else None.
    pub(super) fn narrower_tag(&self, (outer_kind, outer): (&str, &str), (inner_kind, inner): (&str, &str)) -> Option<String> {
        let row = |k: &str, n: &str| self.t.vis_row(&self.header, n, k);
        let (o, i) = (row(outer_kind, outer)?, row(inner_kind, inner)?);
        let all = all_mask(self.t.lv.ids.len());
        let care = all & !self.dont_care(inner, inner_kind);
        let (om, im) = (mask_of(&self.t.lv, &o["configs"]).ok()?, mask_of(&self.t.lv, &i["configs"]).ok()?);
        if om & care & !im == 0 {
            return None;
        }
        let fortify = self.fortify_mask();
        condition(&self.t.lv, im, care).or_else(|| condition(&self.t.lv, im & !fortify, care & !fortify))
    }

    pub(super) fn fortify_mask(&self) -> u64 {
        let col = LEVEL_COLS.iter().position(|c| c.0 == "fortify").unwrap_or(0);
        self.t.lv.values.iter().enumerate().filter(|(_, v)| v[col] > 0).fold(0u64, |m, (i, _)| m | 1 << i)
    }
}
