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

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). Every file of the key this binary carries, and every path the key
// asks to be watched, is declared to cargo by build.rs (read back from cargo's record of the script's output): an edit
// to any of them alone reruns the script, so the baked lines are never those of an older tree.
#[test]
fn baked_key_files_are_declared_to_cargo() {
    let record = Path::new(env!("OUT_DIR")).parent().unwrap().join("output");
    let text =
        fs::read_to_string(&record).unwrap_or_else(|e| panic!("{}: {e} (build.rs's record)", record.display()));
    let declared: Vec<String> = text
        .lines()
        .filter_map(|l| ["cargo:", "cargo::"].iter().find_map(|p| l.strip_prefix(&format!("{p}rerun-if-changed="))))
        .map(normal)
        .collect();
    let covered = |p: &str| {
        let p = normal(&format!("{}/{p}", xtask().display()));
        declared.iter().any(|d| p == *d || p.starts_with(&format!("{d}/")))
    };
    let k = key_lines(&xtask(), &scratch("declared")).unwrap();
    assert_eq!(k.closure.modules, set(crate::so_cache::built::BUILT_MODULES), "the baked key is of another tree");
    for w in &k.watch {
        assert!(covered(w), "build.rs does not declare {w} to cargo");
    }
    for l in crate::so_cache::built::KEY_LINES {
        let name = l.split(' ').nth(1).unwrap();
        if !name.starts_with("main.rs:") && name != "workspace-dep" {
            let why = "an edit to it alone leaves the baked key stale";
            assert!(covered(name), "key file {name} is not declared to cargo: {why}");
        }
    }
}

/// A copy of what the key reads: `xtask/{src,build.rs,Cargo.toml}`, the workspace manifest, and the files outside
/// `xtask/` the key takes.
fn copy_tree(tag: &str) -> PathBuf {
    let base = scratch(tag);
    let dst = base.join("xtask");
    fs::create_dir_all(&dst).unwrap();
    let st = std::process::Command::new("cp")
        .arg("-r")
        .arg(xtask().join("src"))
        .arg(xtask().join("build.rs"))
        .arg(xtask().join("Cargo.toml"))
        .arg(&dst)
        .status()
        .unwrap();
    assert!(st.success());
    let k = key_lines(&xtask(), &scratch(&format!("{tag}-real"))).unwrap();
    let names: Vec<String> = k.lines.iter().map(|l| l.split(' ').nth(1).unwrap().to_string()).collect();
    for f in names.iter().map(String::as_str).chain(["../Cargo.toml"]).filter(|f| f.starts_with("../")) {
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
    key_lines(x, &x.join(format!("../scratch-{tag}"))).unwrap().lines
}

fn append(p: &Path, text: &str) -> String {
    let old = fs::read_to_string(p).unwrap();
    fs::write(p, format!("{old}{text}")).unwrap();
    old
}

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). An edit to a module the product build never runs (a static
// check, the affected-test report, the `so` tests, another dispatch arm) or to the workspace manifest keeps the key;
// an edit to a product-build module, to the `so` arm, to build.rs, to a file it includes from outside `src/`, to
// xtask's manifest or to a crate xtask links (a file of its `src/` or its manifest, or a file added) changes it.
#[test]
fn key_moves_only_with_the_product_build() {
    let x = copy_tree("edits");
    let base = key(&x, "base");
    let edit = |f: &str| if f.ends_with(".toml") { "\n# edited\n" } else { "\nconst EDITED: u8 = 1;\n" };
    let keeps = [
        "src/policy.rs",
        "src/affected/output.rs",
        "src/so/tests.rs",
        "src/precheck.rs",
        "src/bench/counts.rs",
        "../Cargo.toml",
    ];
    for f in keeps {
        let old = append(&x.join(f), edit(f));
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
    let moves = [
        "src/so_cache.rs",
        "src/so/ld.rs",
        "src/layout.rs",
        "src/changed.rs",
        "build.rs",
        "Cargo.toml",
        "../crates/boundary/jcc_pad.rs",
        "../crates/ld/src/arch.rs",
        "../crates/spectest/src/lib.rs",
        "../crates/kernel/Cargo.toml",
    ];
    for f in moves {
        let old = append(&x.join(f), edit(f));
        assert_ne!(key(&x, "moves"), base, "an edit to {f} kept the product key");
        fs::write(x.join(f), old).unwrap();
    }
    let added = x.join("../crates/trust/src/added.rs");
    fs::write(&added, "").unwrap();
    assert_ne!(key(&x, "moves"), base, "a file added to a linked crate's src kept the product key");
    fs::remove_file(&added).unwrap();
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

// PRODUCT-CACHE-KEY-XTASK: no spec clause (tooling). The crates the key covers are xtask's path dependencies and
// theirs (a `workspace = true` entry resolved through the workspace manifest, dev-dependencies left out), with the
// files they include from outside `src/`; what the scan cannot follow fails: a dependency that is not a path, a
// target-specific dependency table, a dependency's build script, an include of no literal path in a dependency, in a
// taken module or in a `main.rs` part. A literal include of a `main.rs` part is taken.
#[test]
fn dependencies_and_includes() {
    let real = deps(&xtask()).unwrap();
    let linked = ["../crates/kernel", "../crates/ld", "../crates/rt", "../crates/spectest", "../crates/trust"];
    assert_eq!(real.crates, set(&linked), "the crates xtask links changed: review what the product key covers");
    let manifest = "[package]\nname = \"xtask\"\n\n[dev-dependencies]\nt = \"1\"\n\n\
                    [dependencies]\nw = { workspace = true }\np = { path = \"../crates/p\" }\n";
    let lib = "pub const X: &str = include_str!(\"../data/x.txt\");\n";
    let x = tree(
        "deps",
        &[
            ("../Cargo.toml", "[workspace.dependencies]\nw = { path = \"crates/w\", features = [\"a\", \"b\"] }\n"),
            ("Cargo.toml", manifest),
            ("../crates/w/Cargo.toml", "[lib]\nname = \"w\"\n\n[dependencies]\nq.workspace = true\n"),
            ("../crates/w/src/lib.rs", lib),
            ("../crates/w/data/x.txt", "x\n"),
            ("../crates/p/Cargo.toml", "[dependencies]\n"),
            ("../crates/p/src/lib.rs", ""),
        ],
    );
    let err = deps(&x).unwrap_err();
    assert!(err.contains("no [workspace.dependencies] entry q"), "{err}");
    append(&x.join("../Cargo.toml"), "q = { path = \"crates/p\" }\n");
    let d = deps(&x).unwrap();
    assert_eq!(d.crates, set(&["../crates/p", "../crates/w"]));
    assert_eq!(d.entries, set(&["q { path = \"crates/p\" }", "w { path = \"crates/w\", features = [\"a\", \"b\"] }"]));
    let files = [
        "../crates/p/Cargo.toml",
        "../crates/p/src/lib.rs",
        "../crates/w/Cargo.toml",
        "../crates/w/data/x.txt",
        "../crates/w/src/lib.rs",
    ];
    assert_eq!(d.files, set(&files), "the files of the linked crates");
    let fails = [
        ("Cargo.toml", "r = \"1\"\n", "not a path dependency"),
        ("Cargo.toml", "[target.'cfg(unix)'.dependencies]\np = { path = \"../crates/p\" }\n", "dependencies only from"),
        ("../crates/w/src/lib.rs", "pub const Y: &str = include_str!(concat!(\"a\", \"b\"));\n", "of no literal path"),
    ];
    for (f, text, want) in fails {
        let old = append(&x.join(f), text);
        let err = deps(&x).unwrap_err();
        assert!(err.contains(want), "{f} + {text:?}: {err}");
        fs::write(x.join(f), old).unwrap();
    }
    fs::write(x.join("../crates/p/build.rs"), "fn main() {}\n").unwrap();
    let err = deps(&x).unwrap_err();
    assert!(err.contains("build script"), "{err}");
    fs::remove_file(x.join("../crates/p/build.rs")).unwrap();
    assert_eq!(deps(&x).unwrap(), d);

    let main = MAIN.replace("    0\n", "    include_str!(\"root.txt\").len() as u8\n");
    let unfollowed =
        "pub(crate) fn run() {}\nconst X: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/x\"));\n";
    let x = tree(
        "includes",
        &[
            ("build.rs", "fn main() {}\n"),
            ("src/main.rs", &main),
            ("src/a.rs", "pub(crate) fn run() {}\n"),
            ("src/b.rs", ""),
            ("src/c.rs", ""),
            ("src/d.rs", unfollowed),
            ("src/e.rs", ""),
        ],
    );
    let want = set(&["build.rs", "src/a.rs", "src/root.txt"]);
    assert_eq!(closure(&x).unwrap().files, want, "a module the build never runs may include anything");
    fs::write(x.join("src/a.rs"), unfollowed).unwrap();
    let err = closure(&x).unwrap_err();
    assert!(err.starts_with("src/a.rs:2: an include of no literal path"), "{err}");
    fs::write(x.join("src/a.rs"), "pub(crate) fn run() {}\n").unwrap();
    let main = MAIN.replace("    0\n", "    include_str!(concat!(\"r\", \"t\")).len() as u8\n");
    fs::write(x.join("src/main.rs"), main).unwrap();
    let err = closure(&x).unwrap_err();
    assert!(err.contains("(root):2: an include of no literal path"), "{err}");
}

/// The include `src` starts with at its first `include*` token, if any.
fn first_include(src: &str) -> Option<Include> {
    let l = Lexed::of("t.rs", src).unwrap();
    (0..l.toks.len()).find_map(|i| include_at(&l, i))
}

// PRODUCT-KEY-QUALIFIED-INCLUDE: no spec clause (tooling). An include macro reads the same file whether it is named
// plain or by `std::`, `core::`, `::std::` or `::core::` (each of the three macros); any other path to a macro of that
// name is a form the scan cannot follow, never a silent skip; a name that is no macro call is no include.
#[test]
fn qualified_include_forms() {
    let path = |p: &str| Some(Include::Path(p.to_string()));
    for prefix in ["", "std::", "core::", "::std::", "::core::"] {
        for mac in ["include", "include_str", "include_bytes"] {
            let src = format!("const X: &[u8] = {prefix}{mac}!(\"d/x.bin\");\n");
            assert_eq!(first_include(&src), path("d/x.bin"), "{src}");
            let out = format!("const X: &str = {prefix}{mac}!(concat!(env!(\"OUT_DIR\"), \"/g.rs\"));\n");
            assert_eq!(first_include(&out), Some(Include::OutDir), "{out}");
        }
    }
    for src in [
        "const X: &str = crate::include_str!(\"x\");\n",
        "const X: &str = m::include_str!(\"x\");\n",
        "const X: &str = a::std::include_str!(\"x\");\n",
        "const X: &str = ::include_str!(\"x\");\n",
        "const X: &str = std::include_str!(concat!(\"a\", \"b\"));\n",
    ] {
        assert_eq!(first_include(src), Some(Include::Other), "{src}");
    }
    for src in ["fn include() {}\n", "let x = m.include_str;\n", "struct S {\n    a: u8,\n    include: u8,\n}\n"] {
        assert_eq!(first_include(src), None, "{src}");
    }

    // A taken module, a dependency crate and a `main.rs` part each take the file a path-qualified include names.
    let main = MAIN.replace("    0\n", "    ::core::include_bytes!(\"root.bin\").len() as u8\n");
    let x = tree(
        "qualified",
        &[
            ("build.rs", "fn main() {}\n"),
            ("src/main.rs", &main),
            ("src/a.rs", "pub(crate) fn run() {}\nconst Q: &str = std::include_str!(\"a/q.tsv\");\n"),
            ("src/b.rs", ""),
            ("src/c.rs", ""),
            ("src/d.rs", ""),
            ("src/e.rs", ""),
        ],
    );
    let want = set(&["build.rs", "src/a.rs", "src/a/q.tsv", "src/root.bin"]);
    assert_eq!(closure(&x).unwrap().files, want);
    fs::write(x.join("src/a.rs"), "pub(crate) fn run() {}\nconst Q: &str = crate::include_str!(\"a/q.tsv\");\n")
        .unwrap();
    let err = closure(&x).unwrap_err();
    assert!(err.starts_with("src/a.rs:2: an include of no literal path"), "{err}");
    let x = tree(
        "qualified-dep",
        &[
            ("Cargo.toml", "[package]\nname = \"xtask\"\n\n[dependencies]\np = { path = \"../crates/p\" }\n"),
            ("../Cargo.toml", "[workspace]\n"),
            ("../crates/p/Cargo.toml", "[dependencies]\n"),
            ("../crates/p/src/lib.rs", "pub const X: &str = ::std::include_str!(\"../data/x.txt\");\n"),
            ("../crates/p/data/x.txt", "x\n"),
        ],
    );
    let files = ["../crates/p/Cargo.toml", "../crates/p/data/x.txt", "../crates/p/src/lib.rs"];
    assert_eq!(deps(&x).unwrap().files, set(&files));
}

// No spec clause (tooling). A `use` that imports an include macro (any path, renamed by
// `as` or not, alone or in a `{ ... }` group, `pub` or not) fails closed: the calls under the new name are no include
// name the scan knows, so the file they read would never join the key. The build fails at the `use`, naming its line.
#[test]
fn imported_include_fails_closed() {
    for mac in ["include", "include_str", "include_bytes", "r#include_str"] {
        for form in [
            format!("use std::{mac} as inc;\n"),
            format!("use ::core::{mac} as inc;\n"),
            format!("use std::{mac};\n"),
            format!("use {mac} as inc;\n"),
            format!("pub(crate) use std::{{fs, {mac} as inc}};\n"),
            format!("use std::{{collections::{{BTreeMap, BTreeSet}}, {mac} as inc}};\n"),
            format!("use std::{{{mac} as _}};\n"),
        ] {
            assert_eq!(first_include(&form), Some(Include::Other), "{form}");
        }
    }
    for src in ["use std::fs;\nfn include() {}\n", "use std::fs as include_str_x;\n"] {
        assert_eq!(first_include(src), None, "{src}");
    }

    let renamed = "use std::include_str as inc;\npub(crate) fn run() {}\nconst Q: &str = inc!(\"a/q.tsv\");\n";
    let x = tree(
        "renamed",
        &[
            ("build.rs", "fn main() {}\n"),
            ("src/main.rs", MAIN),
            ("src/a.rs", renamed),
            ("src/b.rs", ""),
            ("src/c.rs", ""),
            ("src/d.rs", ""),
            ("src/e.rs", ""),
        ],
    );
    let err = closure(&x).unwrap_err();
    assert!(err.starts_with("src/a.rs:1: an include of no literal path"), "{err}");
    assert!(err.contains("a `use` of an include macro"), "{err}");
    let x = tree(
        "renamed-dep",
        &[
            ("Cargo.toml", "[package]\nname = \"xtask\"\n\n[dependencies]\np = { path = \"../crates/p\" }\n"),
            ("../Cargo.toml", "[workspace]\n"),
            ("../crates/p/Cargo.toml", "[dependencies]\n"),
            ("../crates/p/src/lib.rs", "use std::{include_bytes as inc};\n\npub const X: &[u8] = inc!(\"../data/x.txt\");\n"),
            ("../crates/p/data/x.txt", "x\n"),
        ],
    );
    let Err(err) = deps(&x) else { panic!("a renamed include in a dependency fails") };
    assert!(err.starts_with("../crates/p/src/lib.rs:1: an include of no literal path"), "{err}");
}
