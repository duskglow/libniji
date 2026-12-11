//! PLANTS-REBUILD-ONLY-NEEDED: whether the tests of one integration test target that libtest's name filters may
//! select can read the products, judged on the code they reach rather than on the target's whole text.
//!
//! The target's file and every module it declares (`mod x;`, with `#[path]`) are lexed (comments blanked; string,
//! char and raw literals kept whole, so a brace inside one counts for nothing). Their module-level free functions are
//! split out; everything else (constants, statics, impls, traits, macros, `use ... as` renames) is "item text", always
//! reached. The selected tests are reached, and every free function whose name occurs as an identifier in reached
//! text joins them, until nothing more joins: the tests read the products when reached text names them
//! ([`crate::affected::names_products`], the rule today's whole-target judgment uses). Anything the walk cannot be
//! sure of is an `Err` with the reason, and the caller keeps the whole-target verdict (a full product build).

use crate::affected::names_products;
use crate::rustlex::{close_of, lex, Kind, Tok};
use std::collections::BTreeSet;
use std::path::Path;

/// A file of the tree by its path relative to the root (`/`-separated); `None`: absent or unreadable.
pub type Reader<'a> = &'a dyn Fn(&str) -> Option<String>;

/// A module-level free function of one file.
#[derive(Debug)]
struct Func {
    name: String,
    /// `#[test]` directly on it.
    test: bool,
    /// Its text names the products.
    products: bool,
    /// The identifiers of its text (attributes, signature and body).
    idents: BTreeSet<String>,
}

/// One file's split ([`split`]).
#[derive(Debug, Default)]
struct Items {
    funcs: Vec<Func>,
    /// The item text (everything outside the free functions, `mod x;` declarations and `use` items without a rename):
    /// whether it names the products, and its identifiers.
    item_products: bool,
    item_idents: BTreeSet<String>,
    /// `mod x;` declarations: the name and its `#[path]` value.
    decls: Vec<(String, Option<String>)>,
    /// Every module name the file declares, inline or not (libtest's path of a test holds some of them).
    mod_names: Vec<String>,
}

/// An attribute's verdict: `#[test]`, another attribute that may make a test (its path's last segment holds `test`,
/// such as `tokio::test` or `rstest`, or a `cfg_attr` naming one), a `#[path = "..."]` value, or anything else.
#[derive(Debug, PartialEq, Eq)]
enum Attr {
    Test,
    TestLike,
    Path(String),
    Other,
}

fn attr_of(src: &str, toks: &[Tok]) -> Attr {
    let text = |t: &Tok| &src[t.start..t.end];
    let path: Vec<&str> = toks.iter().take_while(|t| t.kind == Kind::Ident || t.kind == Kind::Punct(b':')).filter(|t| t.kind == Kind::Ident).map(text).collect();
    match path.as_slice() {
        ["test"] if toks.len() == 1 => return Attr::Test,
        ["path"] => {
            if let [_, eq, lit] = toks {
                let v = text(lit);
                if eq.kind == Kind::Punct(b'=') && lit.kind == Kind::Lit && v.len() >= 2 && v.starts_with('"') && v.ends_with('"') && !v.contains('\\') {
                    return Attr::Path(v[1..v.len() - 1].to_string());
                }
            }
            return Attr::TestLike;
        }
        _ => {}
    }
    // A `cfg_attr` naming a test attribute may add one (`cfg_attr(unix, test)`); one whose condition is `test` is unsure too.
    let testish = |s: &str| s.contains("test");
    if path.last().is_some_and(|s| testish(s)) || (path == ["cfg_attr"] && toks.iter().any(|t| t.kind == Kind::Ident && testish(text(t)))) {
        return Attr::TestLike;
    }
    Attr::Other
}

/// Splits one file into its module-level free functions and its item text. `Err`: what the split cannot be sure of.
fn split(name: &str, src: &str) -> Result<Items, String> {
    let (blank, toks) = lex(src).ok_or_else(|| format!("{name}: cannot lex it (an unterminated comment or literal)"))?;
    let text = |t: &Tok| &blank[t.start..t.end];
    let is = |k: usize, s: &str| toks.get(k).is_some_and(|t| t.kind == Kind::Ident && text(t) == s);
    let punct = |k: usize, c: u8| toks.get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    // Every attribute in the file that is or may be a test's: each must end up as the `#[test]` of a free function.
    let mut testish = 0usize;
    for k in 0..toks.len() {
        if is(k, "include") && punct(k + 1, b'!') {
            return Err(format!("{name}: `include!` pulls in code the walk does not read"));
        }
        if punct(k, b'#') && (punct(k + 1, b'[') || (punct(k + 1, b'!') && punct(k + 2, b'['))) {
            let open = if punct(k + 1, b'[') { k + 1 } else { k + 2 };
            let end = close_of(&toks, open).ok_or_else(|| format!("{name}: an attribute is not closed"))?;
            if matches!(attr_of(&blank, &toks[open + 1..end - 1]), Attr::Test | Attr::TestLike) {
                testish += 1;
            }
        }
    }
    let mut items = Items::default();
    let mut outside: Vec<(usize, usize)> = Vec::new();
    // Each open brace: whether it is a `mod` block's (module level is inside those only).
    let mut stack: Vec<bool> = Vec::new();
    let mut attrs: Vec<Attr> = Vec::new();
    let mut attrs_from = 0usize;
    let mut k = 0usize;
    let mut tests = 0usize;
    const KEEP_ATTRS: &[&str] = &["pub", "crate", "self", "super", "in", "const", "async", "extern"];
    while k < toks.len() {
        let t = toks[k];
        let module_level = stack.iter().all(|m| *m);
        if punct(k, b'#') && (punct(k + 1, b'[') || (punct(k + 1, b'!') && punct(k + 2, b'['))) {
            let inner = punct(k + 1, b'!');
            let open = if inner { k + 2 } else { k + 1 };
            let end = close_of(&toks, open).ok_or_else(|| format!("{name}: an attribute is not closed"))?;
            if !inner && module_level {
                if attrs.is_empty() {
                    attrs_from = t.start;
                }
                attrs.push(attr_of(&blank, &toks[open + 1..end - 1]));
            }
            k = end;
            continue;
        }
        if module_level && t.kind == Kind::Ident && text(&t) == "fn" && toks.get(k + 1).is_some_and(|n| n.kind == Kind::Ident) {
            let fname = text(&toks[k + 1]).to_string();
            let mut j = k + 2;
            let body = loop {
                match toks.get(j).map(|t| t.kind) {
                    None => return Err(format!("{name}: fn {fname} has no body")),
                    Some(Kind::Punct(b'{')) => break j,
                    Some(Kind::Punct(b';')) => return Err(format!("{name}: fn {fname} has no body")),
                    Some(Kind::Punct(b'(' | b'[')) => j = close_of(&toks, j).ok_or_else(|| format!("{name}: fn {fname}: unbalanced"))?,
                    Some(_) => j += 1,
                }
            };
            let end = close_of(&toks, body).ok_or_else(|| format!("{name}: fn {fname}: unbalanced"))?;
            let from = if attrs.is_empty() { t.start } else { attrs_from };
            let to = toks[end - 1].end;
            let test = attrs.contains(&Attr::Test);
            tests += usize::from(test);
            let idents = toks[k..end].iter().filter(|t| t.kind == Kind::Ident).map(|t| text(t).to_string()).collect();
            items.funcs.push(Func { name: fname, test, products: names_products(&blank[from..to]), idents });
            outside.push((from, to));
            attrs.clear();
            k = end;
            continue;
        }
        if module_level && t.kind == Kind::Ident && text(&t) == "mod" && toks.get(k + 1).is_some_and(|n| n.kind == Kind::Ident) {
            let mname = text(&toks[k + 1]).to_string();
            items.mod_names.push(mname.clone());
            if punct(k + 2, b';') {
                let path = attrs.iter().find_map(|a| if let Attr::Path(p) = a { Some(p.clone()) } else { None });
                if stack.iter().any(|m| *m) {
                    return Err(format!("{name}: mod {mname}; is declared inside an inline module"));
                }
                items.decls.push((mname, path));
                outside.push((if attrs.is_empty() { t.start } else { attrs_from }, toks[k + 2].end));
                attrs.clear();
                k += 3;
                continue;
            }
            if punct(k + 2, b'{') {
                attrs.clear();
                stack.push(true);
                k += 3;
                continue;
            }
        }
        if module_level && t.kind == Kind::Ident && text(&t) == "use" {
            let mut j = k + 1;
            while j < toks.len() && !punct(j, b';') {
                j = if punct(j, b'{') { close_of(&toks, j).ok_or_else(|| format!("{name}: a use item is not closed"))? } else { j + 1 };
            }
            if j >= toks.len() {
                return Err(format!("{name}: a use item has no `;`"));
            }
            // A rename (`use a::b as c;`) makes another name reach `b`: kept as item text.
            if !(k..j).any(|x| is(x, "as")) {
                outside.push((t.start, toks[j].end));
            }
            attrs.clear();
            k = j + 1;
            continue;
        }
        if !(t.kind == Kind::Lit || punct(k, b'(') || punct(k, b')') || (t.kind == Kind::Ident && KEEP_ATTRS.contains(&text(&t)))) {
            if attrs.contains(&Attr::Test) {
                return Err(format!("{name}: a test attribute is not on a module-level fn"));
            }
            attrs.clear();
        }
        match t.kind {
            Kind::Punct(b'{') => stack.push(false),
            Kind::Punct(b'}') => {
                stack.pop().ok_or_else(|| format!("{name}: unbalanced braces"))?;
            }
            _ => {}
        }
        k += 1;
    }
    if !stack.is_empty() {
        return Err(format!("{name}: unbalanced braces"));
    }
    if tests != testish {
        return Err(format!("{name}: a test-making attribute other than the plain test one on a module-level fn"));
    }
    // The item text: what lies outside the functions and the dropped items.
    outside.sort_unstable();
    let mut at = 0usize;
    let mut item = String::new();
    for &(from, to) in &outside {
        item.push_str(&blank[at..from.max(at)]);
        item.push('\n');
        at = at.max(to);
    }
    item.push_str(&blank[at..]);
    items.item_products = names_products(&item);
    let in_item = |s: usize| !outside.iter().any(|&(f, t)| s >= f && s < t);
    items.item_idents = toks.iter().filter(|t| t.kind == Kind::Ident && in_item(t.start)).map(|t| text(t).to_string()).collect();
    Ok(items)
}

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
        let items = split(&file, &src)?;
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
        if i.item_products && found.is_none() {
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
                    if f.products && found.is_none() {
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
