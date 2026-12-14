//! Each `page_faults` mode's traced set against the merge base build's, after every product build (D-X.276).
//!
//! A mode's traced set is the keys whose signature names it, in the build's `hot-text.signatures` (static modes) and
//! `libc-so/hot-text.signatures` (libc.so.6's, which adds the `dyn-` modes). A key the build's set of a mode holds and
//! the base's does not is a new start-up or short-program cost of that mode, and is red unless a reason row names it:
//! `<mode> TAB <key> TAB <reason>` in a fragment of [`REASONS_DIR`] (one file per story). Keys gone are reported.
//! Warm-up modes (`<mode>.pre`) are left out: their keys are a prefix of their mode's.
//!
//! Every full build (or product-cache restore) writes [`ID_FILE`] beside its lists: the commit it was built from and
//! its profile. The base is `$`[`BASE_ENV`]`/<profile>/<merge base>/` for the profile being built (so one export
//! serves a job that builds both profiles): a copy of that build's [`ID_FILE`] and two signature files, laid out as
//! `target/product/<profile>` holds them. Its [`ID_FILE`] must name the tree's merge base and this build's profile,
//! or the check is red: a base of another build is never compared. No variable, no merge base, or no base of it in
//! the profile's directory: a NOT CHECKED line, and the check passes. It reads a few small text files and runs no
//! program, so it runs after every build, outside the layout verdict cache.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// The store root holding one base per profile and merge base: `<dir>/<profile>/<commit>/`.
pub const BASE_ENV: &str = "NIJI_TRACED_BASE";
/// The reason fragments, workspace-relative: `*.tsv`, rows `<mode> TAB <key> TAB <reason>`.
pub const REASONS_DIR: &str = "layout/traced-keys.d";
/// Beside the lists: `head <commit>` and `profile <profile> <layout>` of the build that wrote them.
pub const ID_FILE: &str = "traced-set.id";
/// The signature files under a lists directory: the static modes', then libc.so.6's.
const FILES: [&str; 2] = [crate::bins::SIGNATURES, "libc-so/hot-text.signatures"];

/// How the lists in `target/product/<profile>` came to be in this run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// A full build or a product-cache restore: every list is this build's.
    Full,
    /// A partial build: libc's lists are this build's; libc.so.6's only with `ld` in the set.
    Partial { ld: bool },
    /// An import: the products only, no list.
    Imported,
}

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

/// The verdict: report lines, and the red lines (empty = pass); the caller names the base on each.
pub fn verdict(
    base: &BTreeMap<String, BTreeSet<String>>,
    now: &BTreeMap<String, BTreeSet<String>>,
    reasons: &BTreeMap<(String, String), String>,
) -> (Vec<String>, Vec<String>) {
    let (mut report, mut red) = (Vec::new(), Vec::new());
    for (mode, keys) in now {
        let Some(was) = base.get(mode) else {
            report.push(format!("{mode}: {} keys, a mode the base did not trace (not compared)", keys.len()));
            continue;
        };
        let added: Vec<&String> = keys.difference(was).collect();
        let gone = was.difference(keys).count();
        let mut reasoned = 0;
        for k in &added {
            match reasons.get(&(mode.clone(), (*k).clone())) {
                Some(why) => {
                    reasoned += 1;
                    report.push(format!("{mode}: + {k} (reason: {why})"));
                }
                None => red.push(format!(
                    "mode {mode} now runs {k}, which the base's {mode} did not: a new start-up cost of every {mode} \
                     program. If intended, add `{mode}\\t{k}\\t<why>` to {REASONS_DIR}/<STORY-ID>.tsv"
                )),
            }
        }
        report.push(format!("{mode}: {} keys (base {}): {} new ({reasoned} with a reason), {gone} gone", keys.len(), was.len(), added.len()));
    }
    for mode in base.keys().filter(|m| !now.contains_key(*m)) {
        report.push(format!("{mode}: traced by the base, not by this build"));
    }
    (report, red)
}

/// The sets of the signature files `files` under `dir` that exist; `None` when `files[0]` does not.
fn read_sets(dir: &Path, files: &[&str], what: &str) -> Result<Option<BTreeMap<String, BTreeSet<String>>>, String> {
    if !dir.join(files[0]).is_file() {
        return Ok(None);
    }
    let mut texts = Vec::new();
    for f in files.iter().map(|f| dir.join(f)).filter(|p| p.is_file()) {
        texts.push(fs::read_to_string(&f).map_err(|e| format!("{what} {}: {e}", f.display()))?);
    }
    traced_sets(&texts.iter().map(String::as_str).collect::<Vec<_>>()).map(Some).map_err(|e| format!("{what} {}: {e}", dir.display()))
}

/// `(head, profile)` of an [`ID_FILE`] text.
fn parse_id(text: &str) -> (Option<&str>, Option<&str>) {
    let val = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::trim).filter(|v| !v.is_empty());
    (val("head "), val("profile "))
}

/// The tree's merge base: the role's `.synced`, else git's with `origin/next`.
fn merge_base(root: &Path) -> Option<String> {
    if let Some(mb) = crate::precheck::read_kv(&root.join(".synced")).remove("merge_base").filter(|s| !s.is_empty()) {
        return Some(mb);
    }
    if !root.join(".git").exists() {
        return None;
    }
    let o = std::process::Command::new("git").arg("-C").arg(root).args(["merge-base", "HEAD", "origin/next"]).stderr(std::process::Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| o.status.success() && !s.is_empty())
}

/// The check after a product build of `profile`: prints its lines; `Err` names every key added without a reason, or
/// a base that is not the merge base build of this profile.
pub fn check(root: &Path, profile: &str, made: Made) -> Result<(), String> {
    let started = std::time::Instant::now();
    // The id is the manifest's: the commit and the profile the finished set was built from.
    let built = match made {
        Made::Full => {
            let m = root.join("target/niji").join(crate::import::MANIFEST);
            let text = fs::read_to_string(&m).map_err(|e| format!("traced-set: {}: {e}", m.display()))?;
            let (h, _) = crate::import::parse_manifest(&text).map_err(|e| format!("traced-set: {}: {e}", m.display()))?;
            Some((h.head, h.profile))
        }
        _ => None,
    };
    let base = std::env::var_os(BASE_ENV).filter(|v| !v.is_empty());
    let (lines, r) = check_in(root, profile, made, built.as_ref().map(|(h, p)| (h.as_str(), p.as_str())), base.as_deref().map(Path::new));
    for l in &lines {
        println!("{l}");
    }
    println!("traced-set: {} ms", started.elapsed().as_millis());
    r
}

/// The NOT CHECKED line for a store without the merge base build. A root that holds `<mb>/` itself is a profile's
/// directory exported in the root's place: the line says so.
fn no_base_build(root: Option<&Path>, store: &Path, mb: &str) -> String {
    let hint = match root {
        Some(r) if r.join(mb).is_dir() => {
            format!(" ({BASE_ENV} holds {mb}/ itself: it names the store root, not a profile's directory)")
        }
        _ => String::new(),
    };
    format!("traced-set: NOT CHECKED: no base build of the merge base {mb} in {}{hint}", store.display())
}

/// [`check`] given a full build's manifest head and profile line (`built`) and the base store root (holding
/// `<profile>/<commit>/`): its lines and verdict.
fn check_in(root: &Path, profile: &str, made: Made, built: Option<(&str, &str)>, base: Option<&Path>) -> (Vec<String>, Result<(), String>) {
    let lists = root.join("target/product").join(profile);
    let id = lists.join(ID_FILE);
    // Only a full build's lists are all its own: only it may become a base.
    let _ = fs::remove_file(&id);
    let files: &[&str] = match (made, built) {
        (Made::Imported, _) => return (vec!["traced-set: NOT CHECKED: the products were imported, and an import brings no lists".into()], Ok(())),
        (Made::Full, Some((h, p))) => {
            if let Err(e) = fs::write(&id, format!("head {h}\nprofile {p}\n")) {
                return (vec![], Err(format!("traced-set: {}: {e}", id.display())));
            }
            &FILES
        }
        (Made::Partial { ld: false }, _) => &FILES[..1],
        _ => &FILES,
    };
    let mut lines = Vec::new();
    if files.len() < FILES.len() {
        lines.push(format!("traced-set: dyn- modes not compared: a partial build without ld keeps the full build's {}", FILES[1]));
    }
    let now = match read_sets(&lists, files, "this build's") {
        Err(e) => return (lines, Err(format!("traced-set: {e}"))),
        Ok(Some(s)) if !s.is_empty() => s,
        Ok(_) => {
            lines.push(format!("traced-set: NOT CHECKED: no traced mode in {} of {} (the layout is ungrouped, or the build wrote no lists)", FILES[0], lists.display()));
            return (lines, Ok(()));
        }
    };
    // The profile's own directory: a job that builds both profiles exports one root.
    let Some(store) = base.map(|b| b.join(profile)) else {
        lines.push(format!("traced-set: NOT CHECKED: no base ({BASE_ENV} unset; it names a store of merge base builds, <dir>/<profile>/<commit>/)"));
        return (lines, Ok(()));
    };
    let Some(mb) = merge_base(root) else {
        lines.push("traced-set: NOT CHECKED: this tree's merge base is unknown (no merge_base in .synced, no git)".into());
        return (lines, Ok(()));
    };
    let dir = store.join(&mb);
    if !dir.is_dir() {
        lines.push(no_base_build(base, &store, &mb));
        return (lines, Ok(()));
    }
    let tag = format!("[base {} {profile}]", &mb[..mb.len().min(12)]);
    let id_text = fs::read_to_string(dir.join(ID_FILE)).unwrap_or_default();
    let (base_head, base_profile) = parse_id(&id_text);
    if base_head != Some(mb.as_str()) || base_profile.and_then(|p| p.split(' ').next()) != Some(profile) {
        return (lines, Err(format!(
            "TRACED-SET {tag}: base refused: {} names head {} and profile {}, not this tree's merge base {mb} and profile `{profile}`",
            dir.join(ID_FILE).display(), base_head.unwrap_or("(none)"), base_profile.unwrap_or("(none)")
        )));
    }
    let base_sets = match read_sets(&dir, files, "the base's") {
        Err(e) => return (lines, Err(format!("TRACED-SET {tag}: {e}"))),
        Ok(Some(s)) if !s.is_empty() => s,
        Ok(_) => return (lines, Err(format!("TRACED-SET {tag}: base refused: no traced mode in {}", dir.join(FILES[0]).display()))),
    };
    for f in files.iter().filter(|f| lists.join(f).is_file() != dir.join(f).is_file()) {
        let side = if lists.join(f).is_file() { "this build" } else { "the base" };
        lines.push(format!("traced-set {tag}: {f} only in {side}: its modes are not compared"));
    }
    let mut frags = Vec::new();
    if let Ok(rd) = fs::read_dir(root.join(REASONS_DIR)) {
        for e in rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tsv")) {
            let name = format!("{REASONS_DIR}/{}", e.file_name().to_string_lossy());
            match fs::read_to_string(e.path()) {
                Ok(t) => frags.push((name, t)),
                Err(err) => return (lines, Err(format!("traced-set: {name}: {err}"))),
            }
        }
    }
    frags.sort();
    let reasons = match parse_reasons(&frags) {
        Ok(r) => r,
        Err(e) => return (lines, Err(format!("traced-set: {e}"))),
    };
    let (report, red) = verdict(&base_sets, &now, &reasons);
    lines.extend(report.iter().map(|l| format!("traced-set {tag}: {l}")));
    lines.extend(red.iter().map(|l| format!("TRACED-SET {tag}: {l}")));
    lines.push(format!("traced-set {tag}: {} modes against {}, {} red", now.len(), dir.display(), red.len()));
    let r = if red.is_empty() { Ok(()) } else { Err(lines.iter().filter(|l| l.starts_with("TRACED-SET")).cloned().collect::<Vec<_>>().join("\n")) };
    (lines, r)
}

#[cfg(test)]
mod tests {
    use super::{check_in, parse_reasons, traced_sets, verdict, Made, ID_FILE};
    use std::fs;
    use std::path::{Path, PathBuf};

    const BASE: &str = "# c\nk1\ttrue,dyn-true,locale.pre,locale\nk2\tdyn-true\nk3\t-\n";

    #[test]
    fn a_key_new_to_dyn_true_is_red_unless_a_reason_names_it() {
        // D-X.276 (no spec clause: build tooling): k3 joins dyn-true; k2 leaves it; warm-up modes are not compared.
        let base = traced_sets(&[BASE]).unwrap();
        assert!(!base.contains_key("locale.pre"));
        let now = traced_sets(&["k1\ttrue,dyn-true,locale\nk2\t-\n", "k3\tdyn-true,locale.pre\n"]).unwrap();
        let (report, red) = verdict(&base, &now, &Default::default());
        assert_eq!(red.len(), 1, "{red:?}");
        assert!(red[0].starts_with("mode dyn-true now runs k3,"), "{red:?}");
        assert!(report.contains(&"dyn-true: 2 keys (base 2): 1 new (0 with a reason), 1 gone".to_string()), "{report:?}");
        let reasons = parse_reasons(&[("f.tsv".into(), "# why\ndyn-true\tk3\tthe dynamic start now opens the cache\n".into())]).unwrap();
        let (report, red) = verdict(&base, &now, &reasons);
        assert!(red.is_empty(), "{red:?}");
        assert!(report.contains(&"dyn-true: + k3 (reason: the dynamic start now opens the cache)".to_string()), "{report:?}");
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
        assert!(report.iter().any(|l| l == "rebind: 1 keys, a mode the base did not trace (not compared)"), "{report:?}");
        assert!(report.iter().any(|l| l == "fork: traced by the base, not by this build"), "{report:?}");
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

    fn put(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// A role tree on merge base `mb` whose fast build traced `sigs` and `so_sigs`, and a base store beside it.
    fn tree(tag: &str, sigs: &str, so_sigs: &str) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("xtask-tracedset-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let root = d.join("tree");
        put(&root.join(".synced"), "head=1111\nmerge_base=abcd\n");
        put(&root.join("target/product/fast/hot-text.signatures"), sigs);
        put(&root.join("target/product/fast/libc-so/hot-text.signatures"), so_sigs);
        (root, d.join("store"))
    }

    /// The base of profile `p` on merge base `abcd` in the store.
    fn base_of(store: &Path, p: &str, id: &str, sigs: &str, so_sigs: Option<&str>) {
        let d = store.join(p).join("abcd");
        put(&d.join(ID_FILE), id);
        put(&d.join("hot-text.signatures"), sigs);
        let _ = fs::remove_file(d.join("libc-so/hot-text.signatures"));
        if let Some(s) = so_sigs {
            put(&d.join("libc-so/hot-text.signatures"), s);
        }
    }

    fn base(store: &Path, id: &str, sigs: &str, so_sigs: Option<&str>) {
        base_of(store, "fast", id, sigs, so_sigs);
    }

    #[test]
    fn one_store_root_serves_both_profiles_each_from_its_own_directory() {
        // D-X.280 (no spec clause: build tooling): one NIJI_TRACED_BASE for a job that builds fast and release.
        let (root, store) = tree("profiles", "k1\ttrue\n", "k1\ttrue,dyn-true\n");
        put(&root.join("target/product/release/hot-text.signatures"), "k1\ttrue\nk9\ttrue\n");
        put(&root.join("target/product/release/libc-so/hot-text.signatures"), "k1\ttrue,dyn-true\n");
        let run = |p: &str| check_in(&root, p, Made::Full, Some(("1111", &format!("{p} traced"))), Some(&store));
        // A base laid out at the root (no profile directory) is not read: each profile is NOT CHECKED.
        put(&store.join("abcd").join(ID_FILE), "head abcd\nprofile fast traced\n");
        put(&store.join("abcd/hot-text.signatures"), "k1\ttrue\n");
        for p in ["fast", "release"] {
            let (l, r) = run(p);
            assert!(r.is_ok() && l.iter().any(|l| l.contains(&format!("NOT CHECKED: no base build of the merge base abcd in {}", store.join(p).display()))), "{p}: {l:?}");
            let hint = "it names the store root, not a profile's directory";
            assert!(l.iter().any(|l| l.contains(hint)), "{p}: {l:?}");
        }
        // Each profile's base in its own directory: fast passes against fast's; release reds on k9 against release's.
        base_of(&store, "fast", "head abcd\nprofile fast traced\n", "k1\ttrue\n", Some("k1\ttrue,dyn-true\n"));
        base_of(&store, "release", "head abcd\nprofile release traced\n", "k1\ttrue\n", Some("k1\ttrue,dyn-true\n"));
        let (l, r) = run("fast");
        assert!(r.is_ok() && l.iter().any(|l| l.contains(&format!("against {}", store.join("fast/abcd").display()))), "{l:?}");
        let e = run("release").1.unwrap_err();
        assert!(e.starts_with("TRACED-SET [base abcd release]: mode true now runs k9,"), "{e}");
        // A missing profile directory is NOT CHECKED, never red; the other profile is still judged.
        fs::remove_dir_all(store.join("release")).unwrap();
        let (l, r) = run("release");
        assert!(r.is_ok() && l.iter().any(|l| l.contains("NOT CHECKED: no base build of the merge base abcd")), "{l:?}");
        assert!(run("fast").1.is_ok());
        // A mismatch inside a profile's directory is still refused: release's directory holding fast's build.
        base_of(&store, "release", "head abcd\nprofile fast traced\n", "k1\ttrue\nk9\ttrue\n", Some("k1\ttrue,dyn-true\n"));
        let e = run("release").1.unwrap_err();
        assert!(e.starts_with("TRACED-SET [base abcd release]: base refused"), "{e}");
        let _ = fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn the_check_compares_only_this_builds_lists_with_the_merge_base_build_of_its_profile() {
        // D-X.276 (no spec clause: build tooling): each path that must not judge, and each base that must be refused.
        let (root, store) = tree("check", "k1\ttrue\n", "k1\ttrue,dyn-true\nk2\tdyn-true\n");
        let id = root.join("target/product/fast").join(ID_FILE);
        let run = |made, base: Option<&Path>| check_in(&root, "fast", made, Some(("1111", "fast traced")), base);
        // An import's lists are another run's: not judged, and no id says otherwise.
        put(&id, "head stale\nprofile fast traced\n");
        let (l, r) = run(Made::Imported, Some(&store));
        assert!(r.is_ok() && l[0].contains("NOT CHECKED: the products were imported"), "{l:?}");
        assert!(!id.exists(), "an import leaves no id behind");
        // A full build without a base names itself, and passes.
        let (l, r) = run(Made::Full, None);
        assert!(r.is_ok() && l.iter().any(|l| l.contains("NOT CHECKED: no base")), "{l:?}");
        assert_eq!(fs::read_to_string(&id).unwrap(), "head 1111\nprofile fast traced\n");
        // A store without the merge base's build.
        let (l, r) = run(Made::Full, Some(&store));
        assert!(r.is_ok() && l.iter().any(|l| l.contains("NOT CHECKED: no base build of the merge base abcd")), "{l:?}");
        // A base of another profile, another commit or without an id is refused.
        for bad in ["head abcd\nprofile release traced\n", "head ffff\nprofile fast traced\n", ""] {
            base(&store, bad, "k1\ttrue\n", Some("k1\ttrue,dyn-true\n"));
            let e = run(Made::Full, Some(&store)).1.unwrap_err();
            assert!(e.starts_with("TRACED-SET [base abcd fast]: base refused"), "{bad:?}: {e}");
        }
        // The merge base build: k2 is new to dyn-true, and every line names the base.
        base(&store, "head abcd\nprofile fast traced\n", "k1\ttrue\n", Some("k1\ttrue,dyn-true\n"));
        let (l, r) = run(Made::Full, Some(&store));
        assert!(r.unwrap_err().starts_with("TRACED-SET [base abcd fast]: mode dyn-true now runs k2,"), "{l:?}");
        assert!(l.iter().all(|l| l.contains("[base abcd fast]")), "{l:?}");
        // A partial build without ld does not judge libc.so.6's lists, which an earlier build left.
        let (l, r) = run(Made::Partial { ld: false }, Some(&store));
        assert!(r.is_ok() && l[0].contains("dyn- modes not compared"), "{l:?}");
        assert!(!id.exists(), "a partial build is never a base");
        // A base without libc.so.6's lists: its modes are named, not compared.
        base(&store, "head abcd\nprofile fast traced\n", "k1\ttrue\n", None);
        let (l, r) = run(Made::Full, Some(&store));
        assert!(r.is_ok() && l.iter().any(|l| l.contains("libc-so/hot-text.signatures only in this build")), "{l:?}");
        // A malformed reason fragment on disk is an error naming it.
        put(&root.join("layout/traced-keys.d/X.tsv"), "dyn-true\tk2\n");
        let e = run(Made::Full, Some(&store)).1.unwrap_err();
        assert!(e.starts_with("traced-set: layout/traced-keys.d/X.tsv line 1:"), "{e}");
        let _ = fs::remove_dir_all(root.parent().unwrap());
    }
}
