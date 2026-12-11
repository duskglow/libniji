//! Fixture sources per signal (no spec clause: tooling). Each threshold is pinned on both sides.

use super::{Report, SrcFile, comments, measure, report};

fn run(files: &[(&str, &str)]) -> Report {
    let files: Vec<SrcFile> = files.iter().map(|(p, t)| SrcFile { path: p.to_string(), text: t.to_string() }).collect();
    measure(&files, crate::health_tools().strip)
}

fn one(text: &str) -> Report {
    run(&[("crates/demo/src/lib.rs", text)])
}

fn sites<'a>(r: &'a Report, signal: &str) -> Vec<&'a str> {
    r.sites.iter().filter(|s| s.signal == signal).map(|s| s.fp.as_str()).collect()
}

/// `fn name() { ... }` with `n` body lines made by `line(i)`.
fn func(name: &str, n: usize, line: impl Fn(usize) -> String) -> String {
    let body: String = (0..n).map(|i| format!("    {}\n", line(i))).collect();
    format!("pub fn {name}() {{\n{body}}}\n")
}

#[test]
fn long_function_is_over_80_code_lines() {
    let src = func("long", 81, |i| format!("let v{i} = {i};")) + &func("short", 80, |i| format!("let w{i} = {i};"));
    let r = one(&src);
    assert_eq!(sites(&r, "long_fns"), ["crates/demo/src/lib.rs::long"]);
    assert_eq!(r.get("demo", "functions"), 2);
}

#[test]
fn branchy_function_is_over_25_decisions() {
    let src =
        func("many", 26, |i| format!("if x{i} {{ y(); }}")) + &func("some", 25, |i| format!("if x{i} {{ y(); }}"));
    assert_eq!(sites(&one(&src), "branchy_fns"), ["crates/demo/src/lib.rs::many"]);
}

#[test]
fn deep_function_nests_6_braces() {
    let nest = |n: usize| "if a {".repeat(n) + &"}".repeat(n);
    let src = func("deep", 1, |_| nest(6)) + &func("shallow", 1, |_| nest(5));
    assert_eq!(sites(&one(&src), "deep_fns"), ["crates/demo/src/lib.rs::deep"]);
}

#[test]
fn long_line_is_over_120_characters() {
    let src = format!("// {}\n// {}\n", "x".repeat(118), "y".repeat(117));
    assert_eq!(one(&src).get("demo", "long_lines"), 1);
}

#[test]
fn huge_file_is_over_2000_code_lines() {
    let lines = |n: usize| (0..n).map(|i| format!("pub const C{i}: u32 = {i};\n")).collect::<String>();
    let r = run(&[("crates/demo/src/a.rs", &lines(2001)), ("crates/demo/src/b.rs", &lines(2000))]);
    assert_eq!(sites(&r, "huge_files"), ["crates/demo/src/a.rs"]);
}

#[test]
fn renamed_copy_is_12_shared_lines_and_a_repeated_table_row_is_not() {
    // Line shapes differ (calls of 1 to n arguments), so the window is logic, not a table. The fn line is shared too.
    // One copy uses a named constant where the other has a literal: both are constants.
    let shape = |a: &str, b: &str, c: &str, n: usize| {
        func(a, n, move |i| format!("let {b}_{i} = compute::<{c}>({});", vec![b; i + 1].join(", ")))
    };
    let pair = |n: usize| {
        let (a, b) = (shape("first", "alpha", "SIZE", n), shape("second", "beta", "16", n));
        run(&[("crates/demo/src/a.rs", &a), ("crates/demo/src/b.rs", &b)])
    };
    let r = pair(11);
    assert_eq!(r.get("demo", "renamed_copy_lines"), 24, "11 lines and the fn line in each file");
    assert_eq!(r.get("demo", "exact_copy_lines"), 0);
    assert_eq!(pair(10).get("demo", "renamed_copy_lines"), 0, "11 shared lines are under the window");
    let table = |name: &str| func(name, 14, |i| format!("row(table, {i}, {}, {});", i * 2, i * 3));
    let r = run(&[("crates/demo/src/a.rs", &table("t1")), ("crates/demo/src/b.rs", &table("t2"))]);
    assert_eq!(r.get("demo", "renamed_copy_lines"), 0);
}

#[test]
fn exact_copy_is_8_shared_lines() {
    let body = |name: &str, n: usize| func(name, n, |i| format!("let value_{i} = input.read({i});"));
    let r = run(&[("crates/demo/src/a.rs", &body("fa", 8)), ("crates/demo/src/b.rs", &body("fb", 8))]);
    assert_eq!(r.get("demo", "exact_copy_lines"), 16);
    let r = run(&[("crates/demo/src/a.rs", &body("fa", 7)), ("crates/demo/src/b.rs", &body("fb", 7))]);
    assert_eq!(r.get("demo", "exact_copy_lines"), 0);
}

#[test]
fn allow_reason_is_reason_key_or_comment_above() {
    let src = "#[allow(dead_code, reason = \"kept for x\")]\nfn a() {}\n// Kept: y.\n#[allow(unused)]\nfn b() {}\n\n\
               fn gap() {}\n\n#[allow(\n    clippy::too_many_arguments,\n)]\nfn c() {}\n";
    let r = one(src);
    assert_eq!(r.get("demo", "allows"), 3);
    assert_eq!(sites(&r, "allows_no_reason"), ["crates/demo/src/lib.rs#clippy::too_many_arguments"]);
}

#[test]
fn cfg_test_module_with_attributes_is_test_code() {
    let src = "pub fn lib() {}\n#[cfg(test)]\n#[allow(clippy::unwrap_used)]\nmod tests {\n\
               \x20   fn helper_fast() {}\n    #[allow(dead_code)]\n    fn t() {}\n}\n";
    let r = one(src);
    assert_eq!(r.get("demo", "functions"), 1);
    assert_eq!(r.get("demo", "allows"), 0);
    assert_eq!(r.get("demo", "tier_fns"), 0);
    let r =
        run(&[("crates/demo/src/lib.rs", "#[cfg(test)]\nmod checks;\n"), ("crates/demo/src/checks.rs", "fn t() {}\n")]);
    assert_eq!(r.get("demo", "functions"), 0);
    let decl = "#[cfg(test)]\n#[path = \"lib_tests.rs\"]\nmod tests;\n";
    let r = run(&[("crates/demo/src/lib.rs", decl), ("crates/demo/src/lib_tests.rs", "fn t() {}\n")]);
    assert_eq!(r.get("demo", "functions"), 0, "#[path] names the test file");
}

#[test]
fn cfg_all_test_is_test_code_and_cfg_not_or_any_test_is_not() {
    let src = "pub fn lib() {}\n#[cfg(all(test, feature = \"x\"))]\nmod tests {\n    fn helper() {}\n}\n\
               #[cfg(not(test))]\nfn real() {}\n#[cfg(any(test, unix))]\nfn either() {}\n";
    assert_eq!(one(src).get("demo", "functions"), 3, "lib, real and either");
    let decl = "#[cfg(all(unix, test))]\nmod checks;\n";
    let r = run(&[("crates/demo/src/lib.rs", decl), ("crates/demo/src/checks.rs", "fn t() {}\n")]);
    assert_eq!(r.get("demo", "functions"), 0, "a declared module under all(.., test)");
    let r = run(&[("crates/demo/src/lib.rs", "#![cfg(all(test, unix))]\nfn t() {}\n")]);
    assert_eq!(r.get("demo", "functions"), 0, "an inner attribute on the file");
}

#[test]
fn cfg_test_on_a_field_marks_no_item() {
    // A test-only field and struct-literal field, each followed by library items.
    let src = "pub struct Table {\n    rows: u8,\n    #[cfg(test)]\n    test_mode: Option<u8>,\n}\n\
               pub struct Pool {\n    a: u8,\n}\nimpl Table {\n    pub fn new() -> Self {\n        Table {\n\
               \x20           rows: 0,\n            #[cfg(test)]\n            test_mode: None,\n        }\n    }\n\
               \x20   pub fn mode(&self) -> u8 {\n        helper()\n    }\n}\nfn helper() -> u8 {\n    1\n}\n";
    let r = one(src);
    assert_eq!(r.get("demo", "code_lines"), src.lines().count(), "every line is library code");
    assert_eq!(r.get("demo", "functions"), 3, "new, mode and helper");
    assert!(sites(&r, "test_only_fns").is_empty(), "mode's call of helper is a library use");
}

#[test]
fn c_functions_with_const_or_struct_return_types_are_measured() {
    let src = "static const int table[] = { 1, 2 };\nstruct pair { int a; };\n\
               const char *name(void) {\n    return 0;\n}\n\
               struct pair *make(int n) {\n    return 0;\n}\ntypedef struct { int x; } point;\n";
    let r = run(&[("csys/src/demo.c", src)]);
    assert_eq!(r.get("csys", "functions"), 2, "name and make; the table, struct and typedef are data");
}

#[test]
fn list_and_check_refuse_the_outputs_they_would_skip() {
    let root = std::path::Path::new("/nonexistent");
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for bad in [&["--list", "long_fns", "--json", "x"][..], &["--tsv", "t", "--check", "--base", "HEAD"]] {
        let r = super::run(root, &args(bad), &crate::health_tools());
        assert!(r.as_ref().is_err_and(|e| e.contains("takes no other option")), "{bad:?}: {r:?}");
    }
}

#[test]
fn generated_callers_count_as_references() {
    let lib = "fn helper() {}\nfn orphan() {}\n";
    let gen_file = "// @generated by cargo xtask demo-gen\npub fn entry() { helper(); }\n";
    let r = run(&[("crates/demo/src/lib.rs", lib), ("crates/demo/src/gen.rs", gen_file)]);
    assert_eq!(sites(&r, "unreferenced_fns"), ["crates/demo/src/lib.rs::orphan"]);
    assert!(sites(&r, "test_only_fns").is_empty(), "the generated caller is a library use");
    assert_eq!(r.get("demo", "generated_files"), 1);
    assert_eq!(r.get("demo", "functions"), 2, "a generated file is not measured");
    let r = run(&[("crates/demo/src/lib.rs", lib), ("crates/demo/tests/t.rs", "fn t() { orphan(); }\n")]);
    assert_eq!(sites(&r, "test_only_fns"), ["crates/demo/src/lib.rs::orphan"]);
}

#[test]
fn tier_and_memo_tags() {
    let src = "// TIER(parse): the common case.\nfn parse_fast() {}\nfn parse_short() {}\n\
               /// MEMO(name): the last answer.\nstatic LAST_NAME: u8 = 0;\nstatic mut HINT: u8 = 0;\n";
    let r = one(src);
    assert_eq!((r.get("demo", "tier_fns"), r.get("demo", "memo_statics")), (2, 2));
    assert_eq!(sites(&r, "tier_fns_untagged"), ["crates/demo/src/lib.rs::parse_short"]);
    assert_eq!(sites(&r, "memo_statics_untagged"), ["crates/demo/src/lib.rs::HINT"]);
}

#[test]
fn fingerprint_names_the_impl_and_survives_moves() {
    let body = func("run", 81, |i| format!("let v{i} = {i};")).replace("pub fn", "    fn");
    let a = format!("struct S;\nimpl<T> Show for S<T> where T: Copy {{\n{body}}}\n");
    let b = format!("\n\n\n{a}");
    let (ra, rb) = (one(&a), one(&b));
    assert_eq!(sites(&ra, "long_fns"), ["crates/demo/src/lib.rs::<S as Show>::run"]);
    assert_eq!(sites(&ra, "long_fns"), sites(&rb, "long_fns"));
}

#[test]
fn char_literals_neither_open_strings_nor_count_as_braces() {
    let src = "fn a(c: u8) -> bool { c == b'{' || c == b'\"' }\nfn b<'x>(s: &'x str) -> char { '}' }\nfn c() {}\n";
    let r = one(src);
    assert_eq!(r.get("demo", "functions"), 3);
}

#[test]
fn comment_signals() {
    assert!(comments::history("// Owner 12-10: keep it."));
    assert!(comments::history("// Added by CODE-HEALTH-TOOL."));
    assert!(!comments::history("// Decode UTF-8 per RFC 3629 (D-4.2)."));
    assert!(comments::restates("// Read the header", "let header = read_header(f);"));
    assert!(!comments::restates("// The header's length bounds the copy", "let n = header.len();"));
    let src = "// One.\n// Two.\n// Three.\nconst A: u8 = 1;\n// Says why the loop stops.\nfn f() {\n    g();\n}\n";
    assert_eq!(one(src).get("demo", "long_comment_blocks"), 1);
}

#[test]
fn shortcut_pair_counts_call_sites() {
    let calls =
        |name: &str, n: usize| (0..n).map(|i| format!("fn c_{name}_{i}() {{ {name}(); }}\n")).collect::<String>();
    let src = format!("fn strz() {{}}\nfn strz_n() {{}}\n{}{}", calls("strz", 12), calls("strz_n", 2));
    assert_eq!(sites(&one(&src), "shortcut_pairs"), ["strz/strz_n"]);
}

#[test]
fn base_diff_names_grown_functions_and_tsv_keeps_order() {
    let base = one(&func("work", 81, |i| format!("let v{i} = {i};")));
    let head = one(&func("work", 90, |i| format!("let v{i} = {i};")));
    let d = report::diff(&base, &head, "base");
    assert!(d.contains("grown long_fns") && d.contains("lib.rs::work (81 -> 90)"), "{d}");
    let tsv = report::tsv(&head);
    assert!(tsv.starts_with("area\tfiles\tcode_lines\tfunctions\tlong_fns\t"));
    assert!(tsv.lines().last().unwrap().starts_with("LIBRARY\t"));
}
