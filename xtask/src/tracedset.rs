//! TRACED-SET-PER-STORY (D-X.276): each `page_faults` mode's traced set against a base's, after every product build.
//!
//! A mode's traced set is the keys whose signature names it, in the build's `hot-text.signatures` (static modes) and
//! `libc-so/hot-text.signatures` (libc.so.6's, which adds the `dyn-` modes). A key the build's set of a mode holds and
//! the base's does not is a new start-up or short-program cost of that mode, and is red unless a reason row names it:
//! `<mode> TAB <key> TAB <reason>` in a fragment of [`REASONS_DIR`] (one file per story). Keys gone are reported.
//! Warm-up modes (`<mode>.pre`) are left out: their keys are a prefix of their mode's.
//!
//! The base is [`BASE_ENV`]: a directory holding another build's two signature files laid out as
//! `target/product/<profile>` holds them, built with the same profile. Unset, the check prints a NOT CHECKED line and
//! passes. It reads three small text files and runs no program, so it runs after every build, outside the layout
//! verdict cache.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// The directory of the base's signature files.
pub const BASE_ENV: &str = "NIJI_TRACED_BASE";
/// The reason fragments, workspace-relative: `*.tsv`, rows `<mode> TAB <key> TAB <reason>`.
pub const REASONS_DIR: &str = "layout/traced-keys.d";
/// The signature files under a lists directory: the static modes', then libc.so.6's (absent from an ungrouped build).
const FILES: [&str; 2] = [crate::bins::SIGNATURES, "libc-so/hot-text.signatures"];

/// Mode -> traced keys, from signature files' texts (warm-up modes left out).
pub fn traced_sets(texts: &[&str]) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for t in texts {
        for (key, modes) in crate::bins::parse_signatures(t)? {
            for m in modes.into_iter().filter(|m| !m.ends_with(crate::bins::WARM_UP)) {
                out.entry(m).or_default().insert(key.clone());
            }
        }
    }
    Ok(out)
}

/// (mode, key) -> reason, from the fragments `(name, text)`. A row that is not three tab-separated non-empty fields,
/// or names a pair twice, is an error naming its file and line.
pub fn parse_reasons(files: &[(String, String)]) -> Result<BTreeMap<(String, String), String>, String> {
    let mut out = BTreeMap::new();
    for (name, text) in files {
        for (n, l) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
            let f: Vec<&str> = l.split('\t').collect();
            let [m, k, why] = f[..] else {
                return Err(format!("{name} line {}: want <mode>\\t<key>\\t<reason>: {l:?}", n + 1));
            };
            if m.is_empty() || k.is_empty() || why.trim().is_empty() {
                return Err(format!("{name} line {}: an empty mode, key or reason: {l:?}", n + 1));
            }
            if out.insert((m.to_string(), k.to_string()), why.trim().to_string()).is_some() {
                return Err(format!("{name} line {}: {m} {k} has a reason already", n + 1));
            }
        }
    }
    Ok(out)
}

/// The verdict: report lines, and the red lines (empty = pass).
pub fn verdict(
    base: &BTreeMap<String, BTreeSet<String>>,
    now: &BTreeMap<String, BTreeSet<String>>,
    reasons: &BTreeMap<(String, String), String>,
) -> (Vec<String>, Vec<String>) {
    let (mut report, mut red) = (Vec::new(), Vec::new());
    for (mode, keys) in now {
        let Some(was) = base.get(mode) else {
            report.push(format!("traced-set: {mode}: {} keys, a mode the base did not trace (not compared)", keys.len()));
            continue;
        };
        let added: Vec<&String> = keys.difference(was).collect();
        let gone = was.difference(keys).count();
        let mut reasoned = 0;
        for k in &added {
            match reasons.get(&(mode.clone(), (*k).clone())) {
                Some(why) => {
                    reasoned += 1;
                    report.push(format!("traced-set: {mode}: + {k} (reason: {why})"));
                }
                None => red.push(format!(
                    "TRACED-SET: mode {mode} now runs {k}, which the base's {mode} did not: a new start-up cost of every \
                     {mode} program. If intended, add `{mode}\\t{k}\\t<why>` to {REASONS_DIR}/<STORY-ID>.tsv"
                )),
            }
        }
        report.push(format!("traced-set: {mode}: {} keys (base {}): {} new ({reasoned} with a reason), {gone} gone", keys.len(), was.len(), added.len()));
    }
    for mode in base.keys().filter(|m| !now.contains_key(*m)) {
        report.push(format!("traced-set: {mode}: traced by the base, not by this build"));
    }
    (report, red)
}

fn read_sets(dir: &Path, what: &str) -> Result<Option<BTreeMap<String, BTreeSet<String>>>, String> {
    if !dir.join(FILES[0]).is_file() {
        return Ok(None);
    }
    let mut texts = Vec::new();
    for f in FILES.iter().map(|f| dir.join(f)).filter(|p| p.is_file()) {
        texts.push(fs::read_to_string(&f).map_err(|e| format!("traced-set: {what} {}: {e}", f.display()))?);
    }
    // An ungrouped build writes signatures that name no mode: no set to compare.
    let sets = traced_sets(&texts.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e| format!("traced-set: {what} {}: {e}", dir.display()))?;
    Ok(Some(sets).filter(|s| !s.is_empty()))
}

/// The check after a product build of `profile`: `Err` names every key added without a reason.
pub fn check(root: &Path, profile: &str) -> Result<(), String> {
    let started = std::time::Instant::now();
    let lists = root.join("target/product").join(profile);
    let Some(now) = read_sets(&lists, "this build's")? else {
        println!("traced-set: NOT CHECKED: no traced mode in {} of {} (an ungrouped build traces no set)", FILES[0], lists.display());
        return Ok(());
    };
    let Some(base_dir) = std::env::var_os(BASE_ENV) else {
        println!("traced-set: NOT CHECKED: no base (set {BASE_ENV} to a directory holding the base's {} and {}, same profile `{profile}`)", FILES[0], FILES[1]);
        return Ok(());
    };
    let base_dir = Path::new(&base_dir);
    let base = read_sets(base_dir, "the base's")?.ok_or_else(|| format!("traced-set: {BASE_ENV}={}: no traced mode in {} there", base_dir.display(), FILES[0]))?;
    let mut frags = Vec::new();
    if let Ok(rd) = fs::read_dir(root.join(REASONS_DIR)) {
        for e in rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tsv")) {
            let name = format!("{REASONS_DIR}/{}", e.file_name().to_string_lossy());
            frags.push((name.clone(), fs::read_to_string(e.path()).map_err(|err| format!("traced-set: {name}: {err}"))?));
        }
    }
    frags.sort();
    let reasons = parse_reasons(&frags).map_err(|e| format!("traced-set: {e}"))?;
    let (report, red) = verdict(&base, &now, &reasons);
    for l in report.iter().chain(&red) {
        println!("{l}");
    }
    println!("traced-set: {} modes against {}, {} red, {} ms", now.len(), base_dir.display(), red.len(), started.elapsed().as_millis());
    if red.is_empty() { Ok(()) } else { Err(red.join("\n")) }
}

#[cfg(test)]
mod tests {
    use super::{parse_reasons, traced_sets, verdict};

    const BASE: &str = "# c\nk1\ttrue,dyn-true,locale.pre,locale\nk2\tdyn-true\nk3\t-\n";

    #[test]
    fn a_key_new_to_dyn_true_is_red_unless_a_reason_names_it() {
        // D-X.276 (no spec clause: build tooling): k3 joins dyn-true; k2 leaves it; warm-up modes are not compared.
        let base = traced_sets(&[BASE]).unwrap();
        assert!(!base.contains_key("locale.pre"));
        let now = traced_sets(&["k1\ttrue,dyn-true,locale\nk2\t-\n", "k3\tdyn-true,locale.pre\n"]).unwrap();
        let (report, red) = verdict(&base, &now, &Default::default());
        assert_eq!(red.len(), 1, "{red:?}");
        assert!(red[0].starts_with("TRACED-SET: mode dyn-true now runs k3,"), "{red:?}");
        assert!(report.contains(&"traced-set: dyn-true: 2 keys (base 2): 1 new (0 with a reason), 1 gone".to_string()), "{report:?}");
        let reasons = parse_reasons(&[("f.tsv".into(), "# why\ndyn-true\tk3\tthe dynamic start now opens the cache\n".into())]).unwrap();
        let (report, red) = verdict(&base, &now, &reasons);
        assert!(red.is_empty(), "{red:?}");
        assert!(report.contains(&"traced-set: dyn-true: + k3 (reason: the dynamic start now opens the cache)".to_string()), "{report:?}");
        // A reason for another mode does not cover it.
        let other = parse_reasons(&[("f.tsv".into(), "true\tk3\tx\n".into())]).unwrap();
        assert_eq!(verdict(&base, &now, &other).1.len(), 1);
    }

    #[test]
    fn new_and_vanished_modes_are_reported_not_red() {
        // D-X.276 (no spec clause: build tooling): a mode the base did not trace has no base set to grow from.
        let base = traced_sets(&["k1\ttrue,fork\n"]).unwrap();
        let now = traced_sets(&["k1\ttrue,rebind\n"]).unwrap();
        let (report, red) = verdict(&base, &now, &Default::default());
        assert!(red.is_empty(), "{red:?}");
        assert!(report.iter().any(|l| l == "traced-set: rebind: 1 keys, a mode the base did not trace (not compared)"), "{report:?}");
        assert!(report.iter().any(|l| l == "traced-set: fork: traced by the base, not by this build"), "{report:?}");
    }

    #[test]
    fn malformed_or_duplicate_reasons_are_refused() {
        // D-X.276 (no spec clause: build tooling): every row names a mode, a key and a reason, once.
        for bad in ["dyn-true\tk3\n", "dyn-true\tk3\t \n", "\tk3\twhy\n", "dyn-true\tk3\twhy\nx\n"] {
            let e = parse_reasons(&[("f.tsv".into(), bad.into())]).unwrap_err();
            assert!(e.starts_with("f.tsv line "), "{bad:?}: {e}");
        }
        let e = parse_reasons(&[("a.tsv".into(), "m\tk\tx\n".into()), ("b.tsv".into(), "m\tk\ty\n".into())]).unwrap_err();
        assert_eq!(e, "b.tsv line 1: m k has a reason already");
    }
}
