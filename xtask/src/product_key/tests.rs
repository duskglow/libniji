use super::*;
use std::path::PathBuf;

fn xtask() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A new empty directory under the workspace target for one test.
fn scratch(tag: &str) -> PathBuf {
    let d = xtask().join("../target/xtask-product-key-test").join(tag);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). The closure of the product build is the reviewed `MODULES`:
// a new path from the product build into a module, or one dropped, fails here until `MODULES` is reviewed.
#[test]
fn closure_is_the_reviewed_module_list() {
    let c = closure(&xtask()).unwrap();
    let want = set(MODULES);
    let added: Vec<_> =
        c.modules.difference(&want).map(|m| format!("{m} <- {}", c.why.get(m).map_or("?", String::as_str))).collect();
    let dropped: Vec<_> = want.difference(&c.modules).collect();
    assert!(
        added.is_empty() && dropped.is_empty(),
        "product-build modules not in MODULES: {added:?}; in MODULES, not reached: {dropped:?}"
    );
}

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). The key this binary carries covers exactly `MODULES`, each with a
// line per file, plus build.rs and the so arm: a module on the product-build path the key does not cover fails here.
#[test]
fn baked_key_covers_every_module() {
    use crate::so_cache::built::{BUILT_MODULES, KEY_LINES};
    assert_eq!(set(BUILT_MODULES), set(MODULES), "the key build.rs baked in covers other modules than MODULES");
    let names: Vec<&str> = KEY_LINES.iter().map(|l| l.split(' ').nth(1).unwrap()).collect();
    for m in MODULES {
        let (file, dir) = (format!("src/{m}.rs"), format!("src/{m}/"));
        assert!(names.iter().any(|n| *n == file || n.starts_with(&dir)), "module {m}: no key line");
    }
    for part in ["build.rs", "main.rs:so-arm", "main.rs:root"] {
        assert!(names.contains(&part), "no key line for {part}");
    }
}

/// A copy of what the key reads: `xtask/{src,build.rs}` and the files outside `xtask/` the closure takes.
fn copy_tree(tag: &str) -> PathBuf {
    let base = scratch(tag);
    let dst = base.join("xtask");
    fs::create_dir_all(&dst).unwrap();
    let st = std::process::Command::new("cp")
        .arg("-r")
        .arg(xtask().join("src"))
        .arg(xtask().join("build.rs"))
        .arg(&dst)
        .status()
        .unwrap();
    assert!(st.success());
    for f in closure(&xtask()).unwrap().files.iter().filter(|f| f.starts_with("../")) {
        let to = normal_under(&dst, f);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(xtask().join(f), &to).unwrap();
    }
    dst
}

fn normal_under(xtask: &Path, rel: &str) -> PathBuf {
    let mut p = xtask.to_path_buf();
    for c in rel.split('/') {
        if c == ".." {
            p.pop();
        } else {
            p.push(c);
        }
    }
    p
}

fn key(x: &Path, tag: &str) -> Vec<String> {
    key_lines(x, &x.join(format!("../scratch-{tag}"))).unwrap().1
}

fn append(p: &Path, text: &str) -> String {
    let old = fs::read_to_string(p).unwrap();
    fs::write(p, format!("{old}{text}")).unwrap();
    old
}

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). An edit to a module the product build never runs (a static
// check, the affected-test report, the `so` tests, another dispatch arm) keeps the key; an edit to a product-build
// module, to the `so` arm or to build.rs changes it.
#[test]
fn key_moves_only_with_the_product_build() {
    let x = copy_tree("edits");
    let base = key(&x, "base");
    let keeps =
        ["src/policy.rs", "src/affected/output.rs", "src/so/tests.rs", "src/precheck.rs", "src/bench/counts.rs"];
    for f in keeps {
        let old = append(&x.join(f), "\nconst EDITED: u8 = 1;\n");
        assert_eq!(key(&x, "keep"), base, "an edit to {f} changed the product key");
        fs::write(x.join(f), old).unwrap();
    }
    let main = x.join("src/main.rs");
    let old_main = fs::read_to_string(&main).unwrap();
    let other_arm = old_main.replacen("        \"plants\" =>", "        \"plants\" if true =>", 1);
    assert_ne!(other_arm, old_main);
    fs::write(&main, other_arm).unwrap();
    assert_eq!(key(&x, "keep"), base, "an edit to another dispatch arm changed the product key");
    fs::write(&main, &old_main).unwrap();
    for f in ["src/so_cache.rs", "src/so/ld.rs", "src/layout.rs", "src/changed.rs", "build.rs"] {
        let old = append(&x.join(f), "\nconst EDITED: u8 = 1;\n");
        assert_ne!(key(&x, "moves"), base, "an edit to {f} kept the product key");
        fs::write(x.join(f), old).unwrap();
    }
    let so_arm = old_main.replacen(
        "            (None, _, _) => so::run_so(&root),",
        "            (None, _, _) => so::run_so(&root).map(|v| v),",
        1,
    );
    assert_ne!(so_arm, old_main);
    fs::write(&main, so_arm).unwrap();
    assert_ne!(key(&x, "moves"), base, "an edit to the so arm kept the product key");
    fs::write(&main, &old_main).unwrap();
    assert_eq!(key(&x, "back"), base);
}

fn tree(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let x = scratch(tag).join("xtask");
    for (f, text) in files {
        let p = x.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    x
}

const MAIN: &str = "mod a;\nmod b;\nmod c;\nmod d;\nmod e;\n\nfn root() -> u8 {\n    0\n}\n\nfn main() {\n    let cmd = \"\";\n    let result = match cmd {\n        \"so\" => a::run(),\n        \"other\" => d::run(),\n    };\n}\n";

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). A module that implements a trait for a type of a taken module is
// taken (its impl changes what the taken code does); a module only test-only items name (a `#[cfg(test)]` module
// file, a `#[cfg(test)] fn`) is not, nor is the test file itself; another dispatch arm's module is not.
#[test]
fn impl_joins_and_test_only_paths() {
    let x = tree(
        "synthetic",
        &[
            ("build.rs", "fn main() {}\n"),
            ("src/main.rs", MAIN),
            (
                "src/a.rs",
                "pub(crate) struct T;\npub(crate) fn run() {}\n#[cfg(test)]\nfn helper() {\n    crate::e::f();\n}\n#[cfg(test)]\nmod tests;\n",
            ),
            ("src/a/tests.rs", "use crate::c::x;\n"),
            (
                "src/b.rs",
                "use crate::a::T;\nimpl std::fmt::Display for T {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {\n        write!(f, \"t\")\n    }\n}\n",
            ),
            ("src/c.rs", "pub(crate) fn x() {}\n"),
            ("src/d.rs", "pub(crate) fn run() {}\n"),
            ("src/e.rs", "pub(crate) fn f() {}\n"),
        ],
    );
    let c = closure(&x).unwrap();
    assert_eq!(c.modules, set(&["a", "b"]), "why: {:?}", c.why);
    assert_eq!(c.why.get("b").map(String::as_str), Some("impl"));
    assert!(!c.files.contains("src/a/tests.rs"), "files: {:?}", c.files);
    assert_eq!(c.files, set(&["build.rs", "src/a.rs", "src/b.rs"]));
}
