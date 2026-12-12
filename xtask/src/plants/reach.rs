//! PLANTS-REBUILD-ONLY-NEEDED: whether the tests of one integration test target that libtest's name filters may
//! select can read the products, judged on the code they reach rather than on the target's whole text.
//!
//! The target's file and every module it declares (`mod x;`, with `#[path]`) are lexed (comments blanked; string,
//! char and raw literals kept whole, so a brace inside one counts for nothing). Their module-level free functions are
//! split out ([`crate::rustitems::split`]); everything else (constants, statics, impls, traits, macros, `use ... as` renames) is "item text", always
//! reached. The selected tests are reached, and every free function whose name occurs as an identifier in reached
//! text joins them, until nothing more joins: the tests read the products when reached text names them
//! ([`crate::affected::names_products`], the rule today's whole-target judgment uses). Anything the walk cannot be
//! sure of is an `Err` with the reason, and the caller keeps the whole-target verdict (a full product build).

use crate::affected::names_products;
use crate::rustitems::{split, Func, Items};
use std::collections::BTreeSet;
use std::path::Path;

/// A file of the tree by its path relative to the root (`/`-separated); `None`: absent or unreadable.
pub type Reader<'a> = &'a dyn Fn(&str) -> Option<String>;

/// `dir/rel` with `.` and `..` resolved, `/`-separated; `None` when it leaves the root or `rel` is absolute.
fn joined(dir: &str, rel: &str) -> Option<String> {
    if rel.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

fn parent(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(d, _)| d)
}

/// [`split`], or `Err` when the file holds a test the split cannot name: the walk must see every test.
fn split_every_test(file: &str, src: &str) -> Result<Items, String> {
    let items = split(file, src)?;
    if items.unread_tests > 0 {
        return Err(format!("{file}: a test-making attribute other than the plain test one on a module-level fn"));
    }
    Ok(items)
}

/// Whether the selected tests of test target `name` of the package in `crate_dir` (relative to the root) may read
/// the products: `Ok(Some(where))` they may (`where` names the reached text that names them), `Ok(None)` they cannot,
/// `Err(why)` unsure. `support`: the `tests/` support directories the target names (their `.c` and `.h` files are
/// compiled or read by tests the walk does not follow: one naming the products is unsure). `filters`/`exact` are
/// libtest's (none: every test); a test is selected when a filter may select it
/// ([`crate::affected::filter_may_select`] over every module name the files declare).
pub fn selected_tests_read(root: &Path, read: Reader, crate_dir: &str, name: &str, support: &[String], filters: &[String], exact: bool) -> Result<Option<String>, String> {
    let tests = joined(crate_dir, "tests").ok_or("the crate directory leaves the tree")?;
    let first = format!("{tests}/{name}.rs");
    let mut queue = vec![(first.clone(), true)];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut files: Vec<(String, Items)> = Vec::new();
    while let Some((file, mod_rs)) = queue.pop() {
        if !seen.insert(file.clone()) {
            continue;
        }
        let src = read(&file).ok_or_else(|| format!("{file}: not a file (a directory target, or a module not found)"))?;
        let items = split_every_test(&file, &src)?;
        let dir = parent(&file);
        let stem = file.rsplit('/').next().unwrap_or(&file).trim_end_matches(".rs");
        for (m, path) in &items.decls {
            if let Some(p) = path {
                queue.push((joined(dir, p).ok_or_else(|| format!("{file}: #[path = {p:?}] leaves the tree"))?, true));
                continue;
            }
            // Where `mod m;` lives depends on whether the declaring file is a mod-rs file; every candidate that exists
            // is read (reading one too many only adds code).
            let mut cands = vec![format!("{dir}/{m}.rs"), format!("{dir}/{m}/mod.rs")];
            if !mod_rs && stem != "mod" {
                cands.extend([format!("{dir}/{stem}/{m}.rs"), format!("{dir}/{stem}/{m}/mod.rs")]);
            }
            let found: Vec<String> = cands.into_iter().filter(|c| read(c).is_some()).collect();
            if found.is_empty() {
                return Err(format!("{file}: mod {m}; not found"));
            }
            queue.extend(found.into_iter().map(|f| (f, false)));
        }
        files.push((file, items));
    }
    for d in support {
        let dir = joined(&tests, d).ok_or("a support directory leaves the tree")?;
        let mut all = Vec::new();
        crate::affected::files_under(&root.join(&dir), &["c", "h"], &mut all);
        for f in all {
            let rel = f.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            if read(&rel).is_some_and(|t| names_products(&t)) {
                return Err(format!("{rel} (support the target names) names the products"));
            }
        }
    }
    let segs: Vec<String> = files.iter().flat_map(|(_, i)| i.mod_names.iter().cloned()).collect();
    let selected = |f: &Func| f.test && (filters.is_empty() || filters.iter().any(|x| crate::affected::filter_may_select(x, &segs, &f.name, exact)));
    if !files.iter().any(|(_, i)| i.funcs.iter().any(selected)) {
        return Err(format!("the filters select no test function of {first}"));
    }
    let mut idents: BTreeSet<String> = BTreeSet::new();
    let mut reached: Vec<Vec<bool>> = files.iter().map(|(_, i)| vec![false; i.funcs.len()]).collect();
    let mut found: Option<String> = None;
    for (file, i) in &files {
        idents.extend(i.item_idents.iter().cloned());
        if found.is_none() && names_products(&i.item) {
            found = Some(format!("item text of {file}"));
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (fi, (file, items)) in files.iter().enumerate() {
            for (k, f) in items.funcs.iter().enumerate() {
                if !reached[fi][k] && (selected(f) || idents.contains(&f.name)) {
                    reached[fi][k] = true;
                    changed = true;
                    idents.extend(f.idents.iter().cloned());
                    if found.is_none() && names_products(&items.blank[f.from..f.to]) {
                        found = Some(format!("fn {} in {file}", f.name));
                    }
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn judge(files: &[(&str, &str)], filters: &[&str], exact: bool) -> Result<Option<String>, String> {
        let map: BTreeMap<String, String> = files.iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
        let read = |p: &str| map.get(p).cloned();
        let filters: Vec<String> = filters.iter().map(|s| s.to_string()).collect();
        selected_tests_read(Path::new("/nonexistent-root"), &read, "crates/k", "t", &[], &filters, exact)
    }

    const TARGET: &str = r##"
#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use std::path::PathBuf;
const NOTE: &str = "a { brace in a string";
fn product() -> PathBuf { PathBuf::from("target/niji/ld.so") }
fn root() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")) }
fn model(x: char) -> bool { x == '{' || x == '\'' } // a { in a comment
/* a block /* nested */ { */
#[test]
fn quick_model() { assert!(model('a')); let _ = scratch::Scratch::new(); }
#[test]
#[ignore = "needs the products"]
fn on_product() { assert!(product().exists()); }
mod inner {
    #[test]
    fn quick_inner<'a>() { let _s: &'a str = r#"raw } string"#; super::model('b'); }
}
"##;
    const SCRATCH: &str = "pub struct Scratch;\nimpl Scratch { pub fn new() -> Scratch { Scratch } }\n";

    fn target(t: &str) -> Vec<(&'static str, String)> {
        vec![("crates/k/tests/t.rs", t.to_string()), ("crates/core/tests/support/scratch.rs", SCRATCH.to_string())]
    }

    fn run(files: &[(&'static str, String)], filters: &[&str], exact: bool) -> Result<Option<String>, String> {
        let v: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
        judge(&v, filters, exact)
    }

    // no spec clause (PLANTS-REBUILD-ONLY-NEEDED): the selected tests read the products only through the helpers they
    // reach; a filter that may select a test which reaches a helper naming them, or none, reads them
    #[test]
    fn selected_tests_read_by_the_helpers_they_reach() {
        let f = target(TARGET);
        assert_eq!(run(&f, &["quick"], false), Ok(None));
        assert_eq!(run(&f, &["quick_model"], true), Ok(None));
        assert_eq!(run(&f, &["inner::quick_inner"], true), Ok(None));
        assert_eq!(run(&f, &["on_product"], false), Ok(Some("fn product in crates/k/tests/t.rs".into())));
        assert_eq!(run(&f, &[], false), Ok(Some("fn product in crates/k/tests/t.rs".into())));
        assert_eq!(run(&f, &["quick", "on_"], false).map(|w| w.is_some()), Ok(true));
        assert!(run(&f, &["absent"], false).is_err(), "no test selected");
        // A helper reached through another helper, and through item text (a const naming a fn).
        let chained = TARGET.replace("x == '{' || x == '\\''", "product().exists()");
        assert_eq!(run(&target(&chained), &["quick_model"], true).map(|w| w.is_some()), Ok(true));
        let via_item = format!("{TARGET}\nstatic HOOK: fn() -> PathBuf = product;\n");
        assert_eq!(run(&target(&via_item), &["quick_model"], true).map(|w| w.is_some()), Ok(true));
        let renamed = format!("{TARGET}\nuse self::product as p;\n");
        assert_eq!(run(&target(&renamed), &["quick_model"], true).map(|w| w.is_some()), Ok(true));
        // Item text naming them reads them whatever is selected; so does a declared module's helper.
        let item = format!("{TARGET}\nconst DIR: &str = \"target/niji\";\n");
        assert_eq!(run(&target(&item), &["quick_model"], true), Ok(Some("item text of crates/k/tests/t.rs".into())));
        let mut helper = target(TARGET);
        helper[1].1 = SCRATCH.replace("Scratch }", "{ let _ = \"target/niji\"; Scratch } }");
        assert_eq!(run(&helper, &["quick_model"], true).map(|w| w.is_some()), Ok(true));
    }

    // no spec clause (PLANTS-REBUILD-ONLY-NEEDED): each thing the walk cannot follow makes it unsure (the caller keeps
    // the whole-target verdict)
    #[test]
    fn what_the_walk_cannot_follow_is_unsure() {
        for (why, text) in [
            ("macro test", format!("{TARGET}\nmacro_rules! t {{ () => {{ #[test] fn gen() {{}} }} }}\nt!();\n")),
            ("tokio test", format!("{TARGET}\n#[tokio::test]\nasync fn quick_async() {{}}\n")),
            ("rstest", format!("{TARGET}\n#[rstest]\nfn quick_case() {{}}\n")),
            ("cfg_attr test", format!("{TARGET}\n#[cfg_attr(unix, test)]\nfn quick_cfg() {{}}\n")),
            ("test in impl", format!("{TARGET}\nstruct S;\nimpl S {{ #[test] fn quick_m() {{}} }}\n")),
            ("include", format!("{TARGET}\ninclude!(\"more.rs\");\n")),
            ("unbalanced", format!("{TARGET}\nfn quick_open() {{\n")),
            ("unterminated", format!("{TARGET}\n/* open\n")),
            ("missing module", format!("{TARGET}\nmod absent;\n")),
            ("path escapes", TARGET.replace("../../core", "../../../../../core")),
            ("nested decl", format!("{TARGET}\nmod outer {{ mod deep; }}\n")),
        ] {
            assert!(run(&target(&text), &["quick"], false).is_err(), "{why}");
        }
        assert!(run(&[("crates/k/tests/t/main.rs", TARGET.to_string())], &["quick"], false).is_err(), "directory target");
    }

    // no spec clause (PLANTS-REBUILD-ONLY-NEEDED): a `#[path]` resolves within the tree; one leaving it is unsure
    #[test]
    fn paths_join_within_the_tree() {
        assert_eq!(joined("crates/ld/tests", "../../core/tests/support/x.rs").as_deref(), Some("crates/core/tests/support/x.rs"));
        assert_eq!(joined("crates/ld/tests", "../../../../x.rs"), None);
        assert_eq!(joined("a", "/etc/x"), None);
    }
}
