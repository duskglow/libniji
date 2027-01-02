/// No spec clause: the generator's own rule that a macro definition is read for the macro
/// names it uses, so the emitter can place it after them: identifiers outside literals, not a number's suffix.
#[test]
fn identifiers_skip_literals_and_number_suffixes() {
    let got: Vec<&str> = super::identifiers(r#"(PF_INET | 0x10UL | 1.5e3f) "AF_X\"Q" 'Y' __A_1"#).collect();
    assert_eq!(got, ["PF_INET", "__A_1"]);
}

/// No spec clause beyond C++'s linkage rules (one C function per name; a template has no C linkage): the
/// generator's rule that a template's C++-only declarations are in `extern "C++"`, never
/// after a `}` that ends the header's own C block. Defect: <math.h>'s issignaling overloads, which the program's
/// own `extern "C"` around the include gave C linkage (jemalloc's src/jemalloc_cpp.cpp).
#[test]
fn cxx_declarations_need_an_extern_cxx_block() {
    let ok = "/* template inline extern \"C\" { } */\n#define __X extern \"C\" {\n#if A\nstruct s {\n#else\nstruct t {\n#endif\n  int a; };\n\
                  extern \"C++\" {\ntemplate <class T> inline int f (T x)\n{\n  return x == 0;\n}\ninline int g (int) { return 0; }\n} /* extern \"C++\" */\nint h (void);\n";
    assert_eq!(super::cxx_linkage_problems("ok.h", ok), Vec::<String>::new());
    let reopen = "#if __NIJI_CXX\n} /* extern \"C\" */\ninline int g (int) { return 0; }\ninline int g (double) { return 0; }\nextern \"C\" {\n#endif\n";
    let got = super::cxx_linkage_problems("m.h", reopen);
    assert_eq!(got.len(), 4, "{got:?}");
    assert!(got[0].contains("line 2: closes a block") && got[1].contains("line 3: a C++ declaration (`inline`)"), "{got:?}");
    assert!(got[3].contains("line 5: opens an extern \"C\" block"), "{got:?}");
    let bare = "template <class T> struct u;\n";
    assert_eq!(super::cxx_linkage_problems("t.h", bare).len(), 1);
    // Each `#if` branch opens one brace; the `}` after the one `};` closes the header's C block.
    let branches = "#if A\nstruct s {\n#else\nstruct t {\n#endif\n  int a; };\n}\n";
    let got = super::cxx_linkage_problems("b.h", branches);
    assert!(got.len() == 1 && got[0].contains("line 7: closes a block"), "{got:?}");
}

use super::values::literal;
use super::*;

fn layout_rows(rows: &[(&str, &str)]) -> BTreeMap<String, Rows> {
    let made: Rows = rows
        .iter()
        .map(|(m, o)| ["member", "offset_or_size", "bitfield"].iter().zip([*m, *o, if m.starts_with("bf") { "bits 4@0" } else { "" }]).map(|(k, v)| (k.to_string(), v.to_string())).collect())
        .collect();
    BTreeMap::from([("struct niji_test_order".to_string(), made)])
}

/// No spec clause: the generator's own rule that layouts.tsv offsets agree with the row (declaration) order.
#[test]
fn layout_offsets_follow_the_row_order() {
    // In order, a union's members at one offset, a member's part at its own offset, an anonymous group's members.
    let ok = layout_rows(&[("a", "0"), ("a.x", "0"), ("b", "4"), ("b.x", "4"), ("u", "8"), ("v", "8"), ("c", "16")]);
    assert!(layout_order_problems(&ok).is_empty(), "{:?}", layout_order_problems(&ok));
    // Two members whose offsets are swapped against their rows (struct ip_mreq_source's, as a plant breaks it).
    let swapped = layout_rows(&[("a", "0"), ("b", "8"), ("b.x", "8"), ("c", "4"), ("c.x", "4")]);
    let got = layout_order_problems(&swapped);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("member `c` is at offset 4, below `b` at 8"), "{got:?}");
    // A bit-field's storage unit may start before the member before it; an anonymous group restarts at its own offset.
    let special = layout_rows(&[("a", "0"), ("b", "2"), ("bf", "0"), ("<anon>", "0"), ("x", "0"), ("y", "2"), ("<anon>", "0"), ("z", "0")]);
    assert!(layout_order_problems(&special).is_empty(), "{:?}", layout_order_problems(&special));
    // A part below its member.
    let part = layout_rows(&[("a", "4"), ("a.x", "0")]);
    assert!(layout_order_problems(&part).iter().any(|p| p.contains("below its enclosing member `a`")));
}

// no spec clause: the visibility.tsv index matches a full row scan: the row of the kind asked for
// (not the name's first row), a header's rows in table order, and the configurations that do not
// decide a name joined from the header's include-error rows and the name's header-less rows of that kind only
// (taking the first of two rows of one kind, and the union of a header's two include-error rows).
/// No spec clause: the generator's own rule that an include after `@@when` or an `#if` line is conditional.
#[test]
fn an_include_after_a_condition_is_conditional() {
    let text = "#include <a.h>\n@@when n\n#include <b.h>\n#if X\n# include <c.h>\n#endif\n  #if Y\n#include <d.h>\n#include <e.h>\n#include <unknown.h>\n";
    let got = unconditional_includes(text, |x| x != "unknown.h");
    assert_eq!(got, ["a.h", "e.h"], "b.h follows @@when, c.h and d.h follow an #if line");
}

#[test]
fn vis_index_answers_as_the_row_scan() {
    let lv = cond::levels(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
    let (a, b, c, d) = (lv.ids[0].as_str(), lv.ids[1].as_str(), lv.ids[2].as_str(), lv.ids[3].as_str());
    let row = |h: &str, n: &str, k: &str, cf: &str| [("header", h), ("name", n), ("kind", k), ("configs", cf)].iter().map(|(x, y)| (x.to_string(), y.to_string())).collect::<BTreeMap<_, _>>();
    let vis: Rows = vec![row("h.h", "n", "macro", a), row("h.h", "n", "function", b), row("h.h", "h.h", "include-error", c), row("-", "n", "function", a), row("-", "n", "macro", b), row("g.h", "x", "include-error", b), row("h.h", "m", "macro", "*"), row("h.h", "n", "function", d), row("h.h", "h.h", "include-error", d)];
    let ix = VisIndex::new(&lv, &vis);
    assert_eq!(ix.row(&vis, "h.h", "n", "function").map(|r| r["configs"].as_str()), Some(b), "the first function row");
    assert_eq!(ix.row(&vis, "h.h", "n", "enum"), None);
    let order: Vec<(&str, &str)> = ix.header_rows(&vis, "h.h").map(|r| (r["name"].as_str(), r["kind"].as_str())).collect();
    assert_eq!(order, [("n", "macro"), ("n", "function"), ("h.h", "include-error"), ("m", "macro"), ("n", "function"), ("h.h", "include-error")]);
    let m = |cf: &str| cond::mask_of(&lv, cf).unwrap();
    assert_eq!(ix.dont_care("h.h", "n", "function"), m(c) | m(d) | m(a), "both of h.h's include-error rows");
    assert_eq!(ix.dont_care("h.h", "m", "macro"), m(c) | m(d));
    assert_eq!(ix.dont_care("k.h", "n", "macro"), m(b));
}

fn lv() -> Levels {
    // c89, gnu17, posix200809, gnu, cxx17, time64only (rejected)
    // One value per LEVEL_COLS column, in its order.
    let rows: [[i64; 12]; 6] = [
        [1990, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2017, 200809, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
        [2017, 200809, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2023, 200809, 700, 1, 1, 1, 1, 0, 0, 1, 0, 0],
        [2023, 200809, 700, 1, 1, 1, 1, 0, 0, 1, 0, 2],
        [2017, 200809, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0],
    ];
    assert_eq!(rows[0].len(), LEVEL_COLS.len(), "lv(): one value per LEVEL_COLS column");
    Levels { ids: ["c89", "gnu17", "posix200809", "gnu", "cxx17", "time64only"].map(String::from).to_vec(), values: rows.iter().map(|r| r.to_vec()).collect(), reject: 1 << 5 }
}

// no spec clause: feature_test_macros(7) levels; records/decisions/D-X (a condition tests the `__USE_*` name of a level
// threshold, so features.h must define that name under that level: the `#if` that governs its `# define` tests it).
#[test]
fn use_names_follow_features_levels() {
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../headers/features.h.in")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    for (col, thr, name) in USE_NAMES {
        let level = LEVEL_COLS.iter().find(|c| c.0 == *col).unwrap().1;
        let want = if *thr == 0 { format!("#if {level}") } else { format!("#if {level} >= {thr}") };
        let at = lines.iter().position(|l| *l == format!("# define {name} 1")).unwrap_or_else(|| panic!("features.h.in defines no {name}"));
        // The directive governing the define: an `#if` right above it, not an `#elif`/`#else` branch or a nested one.
        let gate = lines[..at].iter().rev().find(|l| l.starts_with('#') && !l.starts_with("# ")).unwrap();
        let rest = gate.strip_prefix(want.as_str()).unwrap_or_else(|| panic!("{name}: governed by {gate:?}, not {want}"));
        let Some(extra) = rest.strip_prefix(" || ") else {
            assert!(rest.is_empty(), "{name}: {gate:?} is not {want}");
            continue;
        };
        // Any further disjunct must imply the level: an earlier raise `#if ...<extra>... <level> < R`, then
        // `# define <level> R'` with R' >= the threshold (features.h's _REENTRANT and MISC raises).
        let raised = (0..at).any(|i| {
            let l = lines[i];
            l.starts_with("#if") && l.contains(extra) && l.contains(&format!("{level} < "))
                && lines[i + 1..(i + 4).min(at)].iter().any(|d| d.strip_prefix(&format!("# define {level} ")).and_then(|v| v.parse::<i64>().ok()).is_some_and(|v| v >= *thr))
        });
        assert!(raised, "{name}: {gate:?}: no earlier raise makes {extra:?} imply {want}");
    }
    // Every cross-column implication must hold across all non-rejected configurations of headers/levels.tsv.
    let lv = cond::levels(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
    let col_ix = |name: &str| LEVEL_COLS.iter().position(|c| c.0 == name).unwrap();
    let mask_of_lit = |c: &str, t: i64| {
        let ci = col_ix(c);
        lv.values.iter().enumerate().filter(|(i, v)| lv.reject >> i & 1 == 0 && if t == 0 { v[ci] != 0 } else { v[ci] >= t }).fold(0u64, |m, (i, _)| m | 1 << i)
    };
    for &(col, thr, icol, ithr) in CROSS_IMPLIES {
        let (have, want) = (mask_of_lit(icol, ithr), mask_of_lit(col, thr));
        assert_eq!(have & !want, 0, "CROSS_IMPLIES ({icol} >= {ithr} => {col} >= {thr}) violated in levels.tsv");
    }
    // Rendering: a mapped literal tests its name, higher same-column names, and any cross-column impliers.
    let xsi = col_ix("xsi");
    let isoc = col_ix("isoc");
    let posix = col_ix("posix");
    let lfs = col_ix("lfs");
    assert_eq!(Lit { col: xsi, thr: 700, neg: false }.render(), "defined __USE_XOPEN2K8XSI");
    assert_eq!(Lit { col: xsi, thr: 500, neg: true }.render(), "!(defined __USE_UNIX98 || defined __USE_XOPEN2KXSI || defined __USE_XOPEN2K8XSI)");
    assert_eq!(
        Lit { col: posix, thr: 199309, neg: false }.render(),
        "(defined __USE_POSIX199309 || defined __USE_POSIX199506 || defined __USE_XOPEN2K || defined __USE_XOPEN2K8 || defined __USE_UNIX98 || defined __USE_XOPEN2KXSI || defined __USE_XOPEN2K8XSI)"
    );
    assert_eq!(Lit { col: isoc, thr: 2023, neg: false }.render(), "(__NIJI_ISOC >= 2023 || defined __USE_GNU)");
    assert_eq!(Lit { col: isoc, thr: 2023, neg: true }.render(), "!(__NIJI_ISOC >= 2023 || defined __USE_GNU)");
    assert_eq!(Lit { col: lfs, thr: 0, neg: false }.render(), "(defined __USE_LARGEFILE || defined __USE_UNIX98 || defined __USE_XOPEN2KXSI || defined __USE_XOPEN2K8XSI)");
}

// no spec clause: plan/headers.md 2.3 (conditions are exact over the probed configurations).
#[test]
fn condition_is_exact() {
    let l = lv();
    let care = 0b011111;
    assert_eq!(condition(&l, 0b011111, care).unwrap(), "1");
    // gnu and cxx17 only: several single literals select them; one of them is chosen.
    // A single literal: no `&&`, and a `||` only inside the one group a `__USE_*` family renders as.
    let single = |s: &str| !s.contains("&&") && (!s.contains("||") || (s.trim_start_matches('!').starts_with('(') && s.ends_with(')') && s.matches('(').count() == 1));
    let one = condition(&l, 0b011000, care).unwrap();
    assert!(single(&one), "{one}");
    let one = condition(&l, 0b011110, care).unwrap();
    assert!(single(&one), "{one}");
    // Nothing over the levels separates two configurations with equal levels: no condition.
    let same = Levels { ids: vec!["a".into(), "b".into()], values: vec![vec![0; LEVEL_COLS.len()]; 2], reject: 0 };
    assert!(condition(&same, 0b01, 0b11).is_none());
    // gnu17 and gnu, not posix200809 nor c89 nor cxx17: needs a conjunction.
    let c = condition(&l, 0b001010, care).unwrap();
    assert!(c.contains("&&") && c.contains("__NIJI_CXX"), "{c}");
}

// no spec clause: plan/headers.md 2.4 (constant types survive as literal suffixes).
#[test]
fn literals_keep_type() {
    assert_eq!(literal("int", "-2147483648").unwrap(), "(-2147483647-1)");
    assert_eq!(literal("long", "-9223372036854775808").unwrap(), "(-9223372036854775807L-1)");
    assert_eq!(literal("unsigned long", "18446744073709551615").unwrap(), "18446744073709551615UL");
    assert_eq!(literal("int", "-128").unwrap(), "(-128)");
    assert!(literal("double", "1.0").is_err());
}

// No spec clause (TS 18661-3 types by compiler support): a _Float128 line is kept only
// under __NIJI_FLOAT128; a _Float32/64/32x/64x declaration has a C-only fallback in the base types; a constant
// with such a suffix or builtin has the base type's; casts alone, other lines and look-alike words are untouched.
#[test]
fn floatn_lines_are_guarded_by_compiler_support() {
    let g = |l: &str| values::floatn_guards(vec![l.to_string()]);
    assert_eq!(g("extern _Float128 sinf128 (_Float128);"), ["#  if __NIJI_FLOAT128", "extern _Float128 sinf128 (_Float128);", "#  endif"]);
    assert_eq!(
        g("extern _Complex _Float32x cexpf32x (_Complex _Float64x) __asm__ (\"cexpf32x\");"),
        ["#  if __NIJI_FLOATN", "extern _Complex _Float32x cexpf32x (_Complex _Float64x) __asm__ (\"cexpf32x\");", "#  elif !defined __cplusplus", "extern _Complex double cexpf32x (_Complex long double) __asm__ (\"cexpf32x\");", "#  endif"]
    );
    assert_eq!(g("#  define M_PIf64x (3.14e+0f64x)"), ["#  if __NIJI_FLOATN", "#  define M_PIf64x (3.14e+0f64x)", "#  else", "#  define M_PIf64x (3.14e+0L)", "#  endif"]);
    assert_eq!(g("# define SNANF32 (__builtin_nansf32 (\"\"))")[3], "# define SNANF32 (__builtin_nansf (\"\"))");
    assert_eq!(g("# define HUGE_VALF128 (__builtin_inff128 ())")[0], "# if __NIJI_FLOAT128");
    for same in ["# define CMPLXF32(x, y) __builtin_complex ((_Float32) (x), (_Float32) (y))", "# define X 0x1f32", "extern int f32 (int);", "/* _Float128 */"] {
        assert_eq!(g(same), [same]);
    }
}

// C11 5.2.4.2.2 (*_DECIMAL_DIG), C99 6.4.4.2 and C++17 [lex.fcon]: a floating value is spelled in decimal, which
// every language mode lexes, rounded half to even to the digits that carry the type's values exactly. Expected
// strings from an independent exact-decimal computation (Python's decimal module), not from this code.
#[test]
fn floating_literals_are_decimal_and_exact() {
    for (hex, n, want) in [
        ("0x1.921fb54442d18p+1", 17, "3.1415926535897931e+0"),
        ("0x1p-126", 9, "1.17549435e-38"),
        ("0x1.fffffffffffffp+1023", 17, "1.7976931348623157e+308"),
        ("0x1.fffffep+127", 9, "3.40282347e+38"),
        ("0x1.921fb54442d1846ap+1", 21, "3.14159265358979323851e+0"),
        ("0x1.921fb54442d18469898cc51701b8p+1", 36, "3.1415926535897932384626433832795028e+0"),
        ("0x1.8p+0", 1, "2.0e+0"),
        ("0x1.4p+1", 1, "2.0e+0"),
        ("0x1.3ep+3", 1, "1.0e+1"),
        ("0x1.3ep+3", 2, "9.9e+0"),
        ("-0x1.8p-3", 5, "-1.875e-1"),
        ("0x1p-1022", 17, "2.2250738585072014e-308"),
    ] {
        assert_eq!(super::values::decimal(hex, n).unwrap(), want, "{hex} to {n} digits");
    }
    assert_eq!(literal("float", "0x1.fffffep+127").unwrap(), "(3.40282347e+38f)");
    assert_eq!(literal("_Float128", "0x1.921fb54442d18469898cc51701b8p+1").unwrap(), "(3.1415926535897932384626433832795028e+0f128)");
    assert_eq!(literal("_Float32x", "0x1p-1022").unwrap(), "(2.2250738585072014e-308f32x)");
    assert!(literal("_Float64", "1.5").is_err());
}

// no spec clause: reserved-name policy (reserved names stay out unless listed).
#[test]
fn stage_tree_copies_and_refuses_a_path_from_two_trees() {
    // no spec clause: plan/headers.md 2.4 staging (both header roots merge into one include tree).
    let base = std::env::temp_dir().join(format!("headers-stage-test.{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("a/sys")).unwrap();
    fs::write(base.join("a/sys/x.h"), "x").unwrap();
    fs::write(base.join("a/y.h"), "y").unwrap();
    let dst = base.join("out/include");
    fs::create_dir_all(dst.join("old")).unwrap();
    fs::write(dst.join("old/stale.h"), "stale").unwrap();
    let files = vec![(base.join("a/sys/x.h"), "sys/x.h".to_string()), (base.join("a/y.h"), "y.h".to_string())];
    assert_eq!(stage_tree(&dst, &files), Ok(2));
    assert_eq!(files_below(&dst).unwrap(), ["sys/x.h", "y.h"], "the old tree is replaced, not merged into");
    assert_eq!(fs::read_to_string(dst.join("sys/x.h")).unwrap(), "x");
    let twice = vec![files[1].clone(), (base.join("a/sys/x.h"), "y.h".to_string())];
    let e = stage_tree(&dst, &twice).unwrap_err();
    assert!(e.contains("y.h comes from two trees"), "{e}");
    assert_eq!(fs::read_to_string(dst.join("y.h")).unwrap(), "y", "a refused stage leaves the last tree in place");
    // A failed rename into `dst` restores `dst` from its backup instead of leaving `dst` deleted.
    let backup = base.join("out/.include.bak");
    let missing_tmp = base.join("out/.include.missing");
    assert!(swap_dir(&missing_tmp, &dst, &backup).is_err(), "rename of missing staging dir fails");
    assert_eq!(fs::read_to_string(dst.join("y.h")).unwrap(), "y", "previous tree restored after failed swap");
    assert!(!backup.exists(), "backup was moved back into place");
    // Staging an empty file set replaces `dst` cleanly with an empty directory and leaves no backup behind.
    assert_eq!(stage_tree(&dst, &[]), Ok(0));
    assert!(files_below(&dst).unwrap().is_empty());
    let leftovers: Vec<String> = fs::read_dir(base.join("out")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(leftovers, ["include"]);
    fs::remove_dir_all(&base).unwrap();
}

/// no spec clause (tooling): 64 configurations fit in a `u64` mask without shifting by 64 (`all_mask(64) == u64::MAX`).
#[test]
fn sixty_four_configurations_fit_in_masks() {
    assert_eq!(all_mask(0), 0);
    assert_eq!(all_mask(1), 1);
    assert_eq!(all_mask(63), (1u64 << 63) - 1);
    assert_eq!(all_mask(64), u64::MAX);
    let ids: Vec<String> = (0..64).map(|i| format!("c{i}")).collect();
    let mut values = vec![vec![0i64; LEVEL_COLS.len()]; 64];
    let gnu_col = LEVEL_COLS.iter().position(|c| c.0 == "gnu").unwrap();
    values[63][gnu_col] = 1;
    let lv = Levels { ids, values, reject: 0 };
    assert_eq!(mask_of(&lv, "*").unwrap(), u64::MAX);
    assert_eq!(mask_of(&lv, "c0,c63").unwrap(), 1u64 | (1u64 << 63));
    assert_eq!(mask_of(&lv, "!c63").unwrap(), u64::MAX ^ (1u64 << 63));
    assert_eq!(condition(&lv, 1u64 << 63, u64::MAX).as_deref(), Some("defined __USE_GNU"));
}

/// no spec clause (tooling): inline `@@...(` directives expand every closed call and return an error on an unclosed call.
#[test]
fn unclosed_inline_directives_fail() {
    let mut line = String::from("#define X (@@value(A) + @@value(B))");
    expand_inline(&mut line, "x.h", "@@value(", |n| format!("val_{n}")).unwrap();
    assert_eq!(line, "#define X (val_A + val_B)");
    for tag in ["@@attrs(", "@@value(", "@@spelling(", "@@addr(", "@@init("] {
        let mut bad = format!("#define X {tag}NAME");
        let err = expand_inline(&mut bad, "x.h", tag, |_| "42".into()).unwrap_err();
        assert!(err.contains("unclosed") && err.contains(tag), "{tag}: {err}");
    }
}

// no spec clause: decision D-X.107 (`__NIJI__` is always defined). Each header that defines it
// does so alone, through
// the compiler, against the committed headers only. features.h includes <stdc-predef.h> first,
// so its own definition is checked with an empty stdc-predef.h ahead in the search path (the
// case it exists for: another stdc-predef.h found first).
#[test]
fn niji_macro_always_defined() {
    use std::io::Write;
    let include = Path::new(env!("CARGO_MANIFEST_DIR")).join("../libc-include");
    let shadow = std::env::temp_dir().join(format!("niji-macro-test.{}", std::process::id()));
    fs::create_dir_all(&shadow).unwrap();
    fs::write(shadow.join("stdc-predef.h"), "/* another stdc-predef.h, first in the search path */\n").unwrap();
    for (h, first) in [("features.h", Some(&shadow)), ("stdc-predef.h", None)] {
        let mut args = vec!["-E".into(), "-nostdinc".into()];
        if let Some(d) = first {
            args.extend(["-I".into(), d.as_os_str().to_owned()]);
        }
        args.extend(["-I".into(), include.as_os_str().to_owned()]);
        let mut cc = std::process::Command::new("cc")
            .args(&args)
            .args(["-x", "c", "-o", "/dev/null", "-"])
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("cc");
        let src = format!("#include <{h}>\n#if !defined __NIJI__ || __NIJI__ != 1\n#error __NIJI__ is not 1\n#endif\n");
        cc.stdin.take().expect("stdin").write_all(src.as_bytes()).expect("write");
        let out = cc.wait_with_output().expect("cc");
        assert!(out.status.success(), "<{h}> alone does not define __NIJI__ as 1: {}", String::from_utf8_lossy(&out.stderr));
    }
    fs::remove_dir_all(&shadow).unwrap();
}

#[test]
fn reserved_policy() {
    let r: BTreeMap<String, String> = [("__pid_t".to_string(), "emit".to_string()), ("_SIGSET_NWORDS".to_string(), "omit".to_string())].into();
    assert!(!omitted(&r, "__pid_t") && omitted(&r, "__off64_t") && omitted(&r, "_STDINT_H"));
    assert!(omitted(&r, "_SIGSET_NWORDS") && !omitted(&r, "_POSIX_ARG_MAX") && !omitted(&r, "INT8_MAX"));
}

// no spec clause: tooling. A reserved.tsv row whose tab between policy and reason is
// missing reads as policy `emitlibc.so.6 ...`, which omitted() treats as omit: the load refuses it.
#[test]
fn reserved_policy_text_is_checked() {
    let ok: BTreeMap<String, String> = [("__environ".to_string(), "emit".to_string()), ("__x".to_string(), "emit-once".to_string()), ("_Y".to_string(), "omit".to_string())].into();
    assert!(check_reserved(&ok).is_ok());
    let bad: BTreeMap<String, String> = [("__environ".to_string(), "emitlibc.so.6 exports __environ".to_string())].into();
    assert!(check_reserved(&bad).unwrap_err().contains("__environ"));
}

// no spec clause: tooling (D-X.204). An omit row whose reason names no decision id of the register is reported
// (a reason naming only a ruling or a story does not count); the repository's own table passes.
#[test]
fn reserved_omit_rows_name_their_decision() {
    let ids: BTreeSet<String> = ["D-X.117".to_string()].into();
    let row = |n: &str, p: &str, r: &str| -> BTreeMap<String, String> { [("name".to_string(), n.to_string()), ("policy".to_string(), p.to_string()), ("reason".to_string(), r.to_string())].into() };
    let rows = [row("a", "omit", "D-X.117: x"), row("b", "omit", "ruling #6468 (slice 7)"), row("c", "emit", "no decision"), row("d", "omit", "D-X.999 unknown")];
    let bad = omit_rows_without_decision(&rows, &ids);
    assert!(bad.len() == 2 && bad[0].contains("omit row b ") && bad[1].contains("omit row d "), "{bad:?}");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    reserved_decisions(root).unwrap();
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for e in fs::read_dir(src).unwrap().flatten() {
        let to = dst.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to);
        } else {
            fs::copy(e.path(), &to).unwrap();
        }
    }
}

// no spec clause: tooling. A struct row added to spec/abi/layouts.tsv (as a header slice adds one)
// and written out with `headers-gen` alone leaves abi-gen's outputs current and every Appendix C layout stub
// id present in the layout tests (checked by `cargo xtask stubs`).
#[test]
fn headers_gen_regenerates_the_abi_layouts() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root");
    let root = std::env::temp_dir().join(format!("xtask-headers-abi-regen-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for d in ["headers", "spec/abi", "spec/unicode", OUT] {
        copy_dir(&src.join(d), &root.join(d));
    }
    for f in ["crates/abi/src/layout.rs", "crates/abi/src/layout_aarch64.rs", "crates/abi/tests/appendix_c_layouts.rs", "crates/abi/tests/appendix_c_layouts_aarch64.rs"] {
        fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
        fs::copy(src.join(f), root.join(f)).unwrap();
    }
    let mut problems = Vec::new();
    crate::spec::abi_stubs(&root, false, &mut problems).unwrap();
    assert!(problems.is_empty(), "the copied tree starts consistent: {problems:?}");
    let table = root.join("spec/abi/layouts.tsv");
    let mut text = fs::read_to_string(&table).unwrap();
    assert!(!text.contains("struct niji_regen_probe\t"));
    text.push_str("struct niji_regen_probe\t\t16\t8\t\t\nstruct niji_regen_probe\ta\t0\t\tlong int\t\nstruct niji_regen_probe\tb\t8\t\tint\t\n");
    fs::write(&table, text).unwrap();

    run(&root, false).expect("headers-gen");
    let fresh = crate::abi::run(&root, true);
    crate::spec::abi_stubs(&root, false, &mut problems).unwrap();
    let tests = fs::read_to_string(root.join("crates/abi/tests/appendix_c_layouts.rs")).unwrap();
    let _ = fs::remove_dir_all(&root);
    assert!(fresh.is_ok(), "abi-gen --check after headers-gen alone: {fresh:?}");
    assert!(problems.is_empty(), "stubs after headers-gen alone: {problems:?}");
    assert!(tests.contains("fn abi_struct_niji_regen_probe()"), "the new row has its layout test");
}

// no spec clause: plan/headers.md section 4 ("Adding a slice"): the slice modules build.rs
// lists are all registered, and no two define one marker.
#[test]
fn slice_modules_are_listed_and_markers_unique() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut want: Vec<String> = files_below(&root.join("src/headers/slices")).unwrap().into_iter().filter_map(|f| f.strip_suffix(".rs").map(String::from)).collect();
    want.sort();
    assert_eq!(slices::ALL.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>(), want);
    assert!(slice_marker("@@syscalls").is_some() && slice_marker("@@emit").is_none());
    assert_eq!(registry_problems(), Vec::<String>::new());
}

// no spec clause: tooling: a slice table row naming a header without a template, a header in two
// rows and a template in no row each give a problem that names the row or the template.
#[test]
fn slice_table_problems_name_the_row() {
    let base = std::env::temp_dir().join(format!("headers-slices-test.{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join(SLICE_TABLES)).unwrap();
    fs::write(base.join(SLICE_TABLES).join("s01.tsv"), "# note\nheader\tp1\tuapi\na.h\t1\t-\nsys/none.h\t0\t-\n").unwrap();
    fs::write(base.join(SLICE_TABLES).join("s02.tsv"), "header\tp1\tuapi\nb.h\t0\t-\na.h\t0\t-\n").unwrap();
    let templates = ["a.h", "b.h", "c.h"].map(String::from);
    let p = slice_table_problems(&base, &templates).unwrap();
    let _ = fs::remove_dir_all(&base);
    assert_eq!(
        p,
        [
            "headers/slices/s01.tsv:4: sys/none.h: no template headers/sys/none.h.in",
            "headers/slices/s02.tsv:3: a.h is also in headers/slices/s01.tsv:3",
            "headers/c.h.in: c.h is in no headers/slices/*.tsv row",
        ]
    );
}

// no spec clause: plan/headers.md 2.4 "Generated tests". Every table row, emitted in no
// header placement, matches the tables in C and C++ (rows.rs: sizes, offsets, types, values, bit-fields,
// initializers, call-site symbols). Needs gcc, g++ and nm.
#[test]
fn every_table_row_is_emitted_and_matches_the_tables() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if std::process::Command::new("g++").arg("--version").output().is_err() {
        eprintln!("skip: no g++ on this host, the rows test compiles C and C++");
        return;
    }
    let dir = std::env::temp_dir().join(format!("niji-rows-{}", std::process::id()));
    let r = rows::run(&root, &dir);
    let _ = fs::remove_dir_all(&dir);
    if let Err(e) = r {
        panic!("{e}");
    }
}

// no spec clause: headers/providers.tsv exempts a function from the
// export check, so a row that names an unknown provider, no declared function, or a function libc exports at a
// default version (a stale row that would hide a missing export) is refused.
#[test]
fn a_provider_row_is_refused_unless_it_is_needed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    assert_eq!(t.providers.get("la_version").map(String::as_str), Some("program"));
    let dir = std::env::temp_dir().join(format!("niji-providers-{}", std::process::id()));
    fs::create_dir_all(dir.join("headers")).unwrap();
    assert_eq!(t.providers.get("iszero").map(String::as_str), Some("generic"));
    let rows = "name\tprovider\tsource\nla_version\tlinker\tx\nniji_no_such_function\tnone\tx\nmalloc\tnone\tx\ngetumask\tnone\tx\nsin\tgeneric\tx\nEOF\tgeneric\tx\niszero\tgeneric\tx\n";
    fs::write(dir.join(PROVIDERS), rows).unwrap();
    let r = load_providers(&dir, &t.vis, &t.protos, &t.typedefs, &t.exported);
    let _ = fs::remove_dir_all(&dir);
    let e = r.expect_err("five bad rows");
    assert!(e.contains("la_version: provider `linker`"), "{e}");
    assert!(e.contains("niji_no_such_function: no prototypes.tsv"), "{e}");
    assert!(e.contains("malloc: exported at a default version"), "{e}");
    // `generic`: a declared function (sin) or a name no header shows as both a function and a macro (EOF: a
    // macro in many headers, a function in none).
    assert!(e.contains("sin: generic, but a prototypes.tsv"), "{e}");
    assert!(e.contains("EOF: generic, but no header"), "{e}");
    assert!(!e.contains("getumask") && !e.contains("iszero"), "{e}");
}

// no spec clause: plan/headers.md 2.4 "Generated tests". An `<anon>` row's `rows K`
// counts its member rows at its own level only: a member with rows below it (an array of structures) does not use
// up K, and the aggregate's next member stays outside the anonymous union. The tables' one such `<anon>`
// (Dl_serinfo's) is the aggregate's last member, where a miscount changes nothing: synthetic rows.
#[test]
fn an_anonymous_member_counts_only_its_own_level() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut t = load(&root).unwrap();
    let rows = [
        ("", "32", "8", "", ""),
        ("a", "0", "", "int", ""),
        ("<anon>", "8", "", "union <anon>", "size 16 rows 2"),
        ("p", "8", "", "Dl_serpath[1]", ""),
        ("p.dls_name", "8", "", "char *", ""),
        ("p.dls_flags", "16", "", "unsigned int", ""),
        ("q", "8", "", "long int", ""),
        ("z", "24", "", "long int", ""),
    ];
    let key = "struct niji_test_anon";
    let cols = ["member", "offset_or_size", "align", "member_type", "bitfield"];
    let made: Rows = rows.iter().map(|r| cols.iter().zip([r.0, r.1, r.2, r.3, r.4]).map(|(k, v)| (k.to_string(), v.to_string())).chain([("type".to_string(), key.to_string())]).collect()).collect();
    t.layouts.insert(key.into(), made);
    let g = Gen { root: &root, t: &t, header: "rows".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
    let a = g.aggregate(key).expect("the synthetic rows make an aggregate");
    let lines: Vec<&str> = a.lines.iter().map(|l| l.trim()).collect();
    assert_eq!(lines.last(), Some(&"long z;"), "{lines:#?}");
    assert_eq!(lines.iter().filter(|l| **l == "long z;").count(), 1, "{lines:#?}");
    assert_eq!(lines[lines.len() - 2], "};", "z follows the anonymous union: {lines:#?}");
}

// no spec clause: plan/headers.md 2.4 (a GNU-only function the call probes saw bound to its 64-bit twin only under
// _FILE_OFFSET_BITS=64 is redirected there; one the branch already excludes from it, or one that binds elsewhere, is not).
// Synthetic names: the rule is data driven, no table row of next needs it.
#[test]
fn a_gnu_only_function_is_redirected_to_its_64_bit_twin() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut t = load(&root).unwrap();
    t.lfs.insert("niji_test_f".into(), "niji_test_f64".into());
    t.exported.insert("niji_test_f64".into());
    t.lfs.insert("niji_test_g".into(), "niji_test_g64".into());
    let g = Gen { root: &root, t: &t, header: "rows".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
    let d = "int niji_test_f (int)";
    let l = g.extern_lines("niji_test_f", d, "", "niji_test_f", "#  ", false, None);
    assert_eq!(l, ["#  if __NIJI_FOB64", "extern int niji_test_f (int) __asm__ (\"niji_test_f64\");", "#  else", "extern int niji_test_f (int);", "#  endif"]);
    assert_eq!(g.extern_lines("niji_test_f", d, "", "niji_test_f", "#  ", true, None), ["extern int niji_test_f (int);"], "the branch excludes _FILE_OFFSET_BITS=64");
    assert_eq!(g.extern_lines("niji_test_f", d, "", "niji_test_other", "#  ", false, None), ["extern int niji_test_f (int) __asm__ (\"niji_test_other\");"], "it binds elsewhere");
    assert_eq!(g.extern_lines("niji_test_g", "int niji_test_g (int)", "", "niji_test_g", "#  ", false, None), ["extern int niji_test_g (int);"], "the twin is not exported");
}

// no spec clause: D-X.272 (a declaration spells the typedef names prototypes.tsv records where the header shows them
// with the function; else the reserved twin of the same type, whose typedef it writes; else the base type).
#[test]
fn a_declaration_spells_the_typedef_names_its_header_shows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut t = load(&root).unwrap();
    fn mk<'a>(root: &'a Path, t: &'a Tables) -> Gen<'a> {
        Gen { root, t, header: "unistd.h".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() }
    }
    let mut g = mk(&root, &t);
    assert_eq!(g.declaration("read").as_deref(), Some("ssize_t read (int, void *, size_t)"));
    assert_eq!(g.declaration("getpid").as_deref(), Some("__pid_t getpid (void)"), "a reserved name is spelled as recorded");
    // unistd.h showing ssize_t in fewer configurations than read, and no size_t: ssize_t has the reserved twin
    // __ssize_t, size_t none.
    let td = |r: &BTreeMap<String, String>, n: &str| r["header"] == "unistd.h" && r["kind"] == "typedef" && r["name"] == n;
    for r in t.vis.iter_mut().filter(|r| td(r, "ssize_t")) {
        r.insert("configs".into(), "gnu".into());
    }
    t.vis.retain(|r| !td(r, "size_t"));
    t.vis_index = VisIndex::new(&t.lv, &t.vis);
    let mut g = mk(&root, &t);
    assert_eq!(g.declaration("read").as_deref(), Some("__ssize_t read (int, void *, unsigned long)"));
    assert!(g.out.iter().any(|l| l == "# ifndef __NIJI_D___ssize_t"), "the twin's typedef is written: {:#?}", g.out);
}

// no spec clause: D-X.272 (a call bound to the large-file twin spells the twin's typedef names when only those differ;
// building that declaration writes nothing, and a twin of another type leaves no trace in the header).
#[test]
fn a_large_file_twin_declaration_writes_only_what_it_uses() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mk = |h: &str| Gen { root: &root, t: &t, header: h.into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
    let g = mk("unistd.h");
    assert_eq!(g.twin_declaration("lseek", "lseek64").map(|d| d.text).as_deref(), Some("__off64_t lseek (int, __off64_t, int)"));
    assert!(g.twin_declaration("readdir", "readdir64").is_none(), "struct dirent64 is another type than struct dirent");
    assert!(g.out.is_empty() && g.errors.is_empty(), "{:#?} {:#?}", g.out, g.errors);
    let mut g = mk("dirent.h");
    g.function("readdir");
    assert!(!g.out.iter().any(|l| l.contains("dirent64")), "a rejected twin's tag is not declared: {:#?}", g.out);
    // Each branch of getrlimit (bound to getrlimit, or to getrlimit64 under _FILE_OFFSET_BITS=64) uses its own
    // declaration (struct rlimit64 is another type): its typedef once, no tag of the twin.
    let mut g = mk("sys/resource.h");
    g.function("getrlimit");
    assert_eq!(g.out.iter().filter(|l| *l == "# ifndef __NIJI_D___rlimit_resource_t").count(), 1, "{:#?}", g.out);
    assert!(!g.out.iter().any(|l| l.contains("rlimit64;")), "{:#?}", g.out);
}

// no spec clause: plan/headers.md 2.4 (a structure of bytes only, alignment 1 from its members, is not marked packed).
#[test]
fn a_structure_of_bytes_is_not_packed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut t = load(&root).unwrap();
    let cols = ["member", "offset_or_size", "align", "member_type", "bitfield"];
    for (key, rows) in [("struct niji_test_bytes", vec![("", "16", "1", "", ""), ("a", "0", "", "char[16]", "")]), ("struct niji_test_pk", vec![("", "5", "1", "", ""), ("a", "0", "", "char", ""), ("b", "1", "", "int", "")])] {
        let made: Rows = rows.iter().map(|r| cols.iter().zip([r.0, r.1, r.2, r.3, r.4]).map(|(k, v)| (k.to_string(), v.to_string())).chain([("type".to_string(), key.to_string())]).collect()).collect();
        t.layouts.insert(key.into(), made);
    }
    let g = Gen { root: &root, t: &t, header: "rows".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
    assert_eq!(g.aggregate("struct niji_test_bytes").expect("aggregate").attrs, "");
    assert!(g.aggregate("struct niji_test_pk").expect("aggregate").attrs.contains("__packed__"), "a misaligned int member keeps the mark");
}

// no spec clause: plan/headers.md 2.4 "Generated tests". A vector typedef (typedefs.tsv
// spells it as the demangler does, `float __vector(4)`) is emitted as GCC's vector type, not as a structure of
// its size and alignment, which a size check cannot tell apart and the psABI passes in other registers (the
// construct of plant s16c-vector-newtype). next's tables have no vector type yet: synthetic rows through the
// rows test. Needs gcc and g++.
#[test]
fn a_vector_typedef_is_emitted_as_a_vector() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if std::process::Command::new("g++").arg("--version").output().is_err() {
        eprintln!("skip: no g++ on this host, the rows test compiles C and C++");
        return;
    }
    let mut t = load(&root).unwrap();
    let mut only = BTreeSet::new();
    // niji_test_v8sf is an aligned vector (like La_x86_64_ymm): 32 bytes aligned to 16.
    for (name, cxx, size, align) in [("niji_test_v4sf", "float __vector(4)", "16", "16"), ("niji_test_v2di", "long long __vector(2)", "16", "16"), ("niji_test_v8sf", "float __vector(8)", "32", "16")] {
        let row = [("kind", "typedef"), ("name", name), ("header", "link.h"), ("size", size), ("align", align), ("cxx", cxx)];
        t.typedefs.insert(("typedef".into(), name.into()), row.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        only.insert(name.to_string());
    }
    let dir = std::env::temp_dir().join(format!("niji-rows-vector-{}", std::process::id()));
    let r = rows::check(&root, &t, &dir, Some(&only));
    let _ = fs::remove_dir_all(&dir);
    let summary = r.unwrap_or_else(|e| panic!("{e}"));
    assert!(summary.contains("typedefs 3 rows, 0 failed"), "{summary}");
}

/// C11 7.20.2 and 7.8.1 (the limits and formats match their type), GCC manual "Common Predefined Macros": the ILP32
/// definition of a data-model macro (D-X.290). Defects: a 64-bit format left "l", a pointer format given a modifier, an
/// LP64 limit kept under ILP32, an unsigned long mask truncated to the wrong value, a 64-bit constant (macro-models.tsv
/// `64`) cut to the word, a wide value without a macro-models.tsv row let through.
#[test]
fn ilp32_values_follow_the_compiler_model() {
    use super::datamodel::{compiler_type, ilp32_intc, ilp32_value};
    let v = |n: &str, t: &str, x: &str| ilp32_value(n, t, x, Some("long"));
    assert_eq!(v("PRId64", "", "\"ld\""), Ok(Some("\"lld\"".into())));
    assert_eq!(v("SCNuMAX", "", "\"lu\""), Ok(Some("\"llu\"".into())));
    assert_eq!(v("PRIxPTR", "", "\"lx\""), Ok(Some("\"x\"".into())));
    assert_eq!(v("PRId32", "", "\"d\""), Ok(None));
    assert!(v("PRId64", "", "\"lld\"").is_err());
    assert_eq!(v("SIZE_MAX", "unsigned long", "18446744073709551615"), Ok(Some("__SIZE_MAX__".into())));
    assert_eq!(v("LONG_MAX", "long", "9223372036854775807"), Ok(Some("__LONG_MAX__".into())));
    assert_eq!(v("LONG_MIN", "long", "-9223372036854775808"), Ok(Some("(-__LONG_MAX__ - 1L)".into())));
    assert_eq!(v("ULONG_MAX", "unsigned long", "18446744073709551615"), Ok(Some("(__LONG_MAX__ * 2UL + 1UL)".into())));
    assert_eq!(v("PAGE_MASK", "unsigned long", "18446744073709547520"), Ok(Some("4294963200UL".into())));
    assert_eq!(v("X_SMALL", "long", "4096"), Ok(None));
    assert!(v("X_WIDE", "long", "4294967296").is_err());
    assert!(v("X_WIDE", "unsigned long", "4294967296").is_err());
    let w = |t: &str, x: &str, width| ilp32_value("X", t, x, width);
    assert_eq!(w("unsigned long", "18446744073709551615", Some("64")), Ok(Some("18446744073709551615ULL".into())));
    assert_eq!(w("long", "-9223372036854775808", Some("64")), Ok(Some("(-9223372036854775807LL - 1)".into())));
    assert_eq!(w("long", "4294967296", Some("64")), Ok(Some("4294967296LL".into())));
    assert!(w("unsigned long", "18446744073709551615", None).is_err());
    assert!(w("long", "9223372036854775807", None).is_err());
    assert!(w("unsigned long", "18446744073709551615", Some("32")).is_err());
    assert_eq!(w("unsigned long", "4096", None), Ok(None));
    assert_eq!(ilp32_intc("INT64_C"), Some("c ## LL"));
    assert_eq!(ilp32_intc("INT32_C"), None);
    assert_eq!(compiler_type("u_int64_t").as_deref(), Some("__UINT64_TYPE__"));
    assert_eq!(compiler_type("__quad_t").as_deref(), Some("__INT64_TYPE__"));
    assert_eq!(compiler_type("__off64_t").as_deref(), Some("__INT64_TYPE__"));
    assert_eq!(compiler_type("uint_least16_t").as_deref(), Some("__UINT_LEAST16_TYPE__"));
    assert_eq!(compiler_type("register_t"), None);
    assert_eq!(compiler_type("int_fast32_t"), None);
}

/// D-X.290 (4) (no spec clause beyond it): every `long` or `unsigned long` macro whose x86-64 value is outside 32 bits
/// has an ILP32 definition in the header, whichever macro_def path emits it (a macro-spellings.tsv text, a
/// conditional alias's other branch, a value), unless the header spells it as another name everywhere (that name
/// carries the ILP32 form). Defect: a path that returns before the data-model rule runs (RLIM_INFINITY left
/// `18446744073709551615UL`, `unsigned long long` under -m32 while rlim_t is a 32-bit `unsigned long`).
#[test]
fn no_macro_path_bypasses_the_data_model_rule() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mk = |h: &str| Gen { root: &root, t: &t, header: h.into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
    let wide = |ty: &str, v: &str| match ty {
        "long" => v.parse::<i64>().is_ok_and(|v| i32::try_from(v).is_err()),
        "unsigned long" => v.parse::<u64>().is_ok_and(|v| u32::try_from(v).is_err()),
        _ => false,
    };
    let ident = |s: &str| !s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c == '_' || c.is_ascii_alphanumeric());
    let (mut checked, mut spelled, mut bad) = (0, 0, Vec::new());
    for r in t.vis.iter().filter(|r| r["kind"] == "macro") {
        let (h, n) = (r["header"].as_str(), r["name"].as_str());
        let mut g = mk(h);
        let Some((ty, v)) = g.macro_row(n).cloned() else { continue };
        if !wide(&ty, &v) {
            continue;
        }
        let spelling = t.spellings.get(n);
        let elsewhere = match spelling {
            Some(s) => ident(s),
            None => g.enum_macro(n).is_some() || matches!(g.macro_alias(n), Some((_, None))),
        };
        if elsewhere {
            continue;
        }
        g.macro_def(n);
        checked += 1;
        spelled += usize::from(spelling.is_some());
        if !g.out.iter().any(|l| l.contains("defined __ILP32__")) || !g.errors.is_empty() {
            bad.push(format!("{h} {n}: {:?} {:?}", g.out, g.errors));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    // The tables reach both paths: the value path and a macro-spellings.tsv text (RLIM_INFINITY).
    assert!(checked > spelled && spelled > 0, "{checked} wide macros, {spelled} spelled");
}

// no spec clause: XSH <wchar.h> legacy wide-character classification guard (`__USE_XOPEN` without `__USE_MISC`).
#[test]
fn wchar_xopen_wctype_guard_excludes_misc() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mut g = Gen {
        root: &root,
        t: &t,
        header: "wchar.h".into(),
        out: Vec::new(),
        errors: Vec::new(),
        emitted: BTreeSet::new(),
        covered: BTreeMap::new(),
        owned_macros: BTreeSet::new(),
        hidden_members: BTreeMap::new(),
        renamed: BTreeSet::new(),
        marks: Vec::new(),
        blocks: Vec::new(),
    };
    let isw = g.cond("iswspace", Some("function"));
    assert!(isw.contains("defined __USE_XOPEN") && isw.contains("!defined __USE_MISC"), "{isw}");
    assert!(!isw.contains("__NIJI_ISOC < 2023"), "{isw}");
    assert_eq!(g.cond("wctype_t", Some("typedef")), isw);
    let wcw = g.cond("wcwidth", Some("function"));
    assert!(wcw.contains("defined __USE_XOPEN") && !wcw.contains("__USE_MISC"), "{wcw}");
    assert!(g.errors.is_empty(), "{:?}", g.errors);
}

// no spec clause: feature_test_macros(7); spec/abi/use-macro-effects.tsv (tie-break between `!defined __USE_MISC`
// and `__NIJI_ISOC < 2023` on pure X/Open sets prefers the `__USE_*` literal across fnmatch.h and signal.h).
#[test]
fn xopen_tiebreak_prefers_use_misc_over_isoc23() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mk = |h: &str| Gen {
        root: &root,
        t: &t,
        header: h.into(),
        out: Vec::new(),
        errors: Vec::new(),
        emitted: BTreeSet::new(),
        covered: BTreeMap::new(),
        owned_macros: BTreeSet::new(),
        hidden_members: BTreeMap::new(),
        renamed: BTreeSet::new(),
        marks: Vec::new(),
        blocks: Vec::new(),
    };
    let mut g = mk("fnmatch.h");
    let fnm = g.cond("FNM_NOSYS", Some("macro"));
    assert!(fnm.contains("defined __USE_XOPEN") && fnm.contains("!defined __USE_MISC"), "{fnm}");
    assert!(!fnm.contains("__NIJI_ISOC"), "{fnm}");
    assert!(g.errors.is_empty(), "{:?}", g.errors);

    let mut g = mk("signal.h");
    let uc = g.cond("ucontext_t", Some("typedef"));
    assert!(uc.contains("defined __USE_XOPEN_EXTENDED") && uc.contains("!(defined __USE_XOPEN2K8"), "{uc}");
    assert!(!uc.contains("__NIJI_ISOC"), "{uc}");
    assert!(g.errors.is_empty(), "{:?}", g.errors);
}

// no spec clause: spec/abi/use-macro-effects.tsv (a function's guard conjoins the guard of any public typedef its
// prototype spells when that typedef's guard is not syntactically implied, preventing standalone `#define __USE_*`
// include errors without altering any normal feature-test configuration).
#[test]
fn function_cond_conjoins_unsatisfied_typedef_guards() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mk = |h: &str| Gen {
        root: &root,
        t: &t,
        header: h.into(),
        out: Vec::new(),
        errors: Vec::new(),
        emitted: BTreeSet::new(),
        covered: BTreeMap::new(),
        owned_macros: BTreeSet::new(),
        hidden_members: BTreeMap::new(),
        renamed: BTreeSet::new(),
        marks: Vec::new(),
        blocks: Vec::new(),
    };
    let mut g = mk("string.h");
    let sc_l = g.fn_cond("strcasecmp_l");
    assert!(sc_l.contains("defined __USE_MISC") && sc_l.contains("defined __USE_XOPEN2K8"), "{sc_l}");
    assert_eq!(g.fn_cond("strcasecmp"), "defined __USE_MISC");
    assert!(g.errors.is_empty(), "{:?}", g.errors);
    g.emit(&BTreeSet::new());
    let idx = g.out.iter().position(|l| l.contains("strcasecmp_l (")).expect("strcasecmp_l emitted");
    let guard = g.out[..idx].iter().rev().find(|l| l.starts_with("#if ")).expect("enclosing #if");
    assert!(guard.contains("defined __USE_MISC") && guard.contains("defined __USE_XOPEN2K8"), "{guard}");

    let mut g = mk("signal.h");
    let cfr = g.fn_cond("copy_file_range");
    assert!(cfr.contains("defined __USE_GNU") && cfr.contains("__NIJI_DYNSTACK"), "{cfr}");
    let sas = g.fn_cond("sigandset");
    assert!(sas.contains("defined __USE_GNU") && sas.contains("defined __USE_POSIX"), "{sas}");
    let psq = g.fn_cond("pthread_sigqueue");
    assert!(psq.contains("defined __USE_GNU") && psq.contains("defined __USE_POSIX199506"), "{psq}");
    assert_eq!(g.fn_cond("tgkill"), "defined __USE_GNU");
    assert!(g.errors.is_empty(), "{:?}", g.errors);

    // C++ keyword typedef (`wchar_t`): its typedef visibility excludes C++, so it is never conjoined onto functions.
    let mut g = mk("wchar.h");
    let fw = g.fn_cond("fwprintf");
    assert!(!fw.contains("__NIJI_CXX"), "{fw}");
    assert!(g.errors.is_empty(), "{:?}", g.errors);

    // Syntactically implied typedef condition is not duplicated.
    let mut g = mk("fcntl.h");
    let fa = g.fn_cond("posix_fadvise64");
    assert_eq!(fa.matches("defined __USE_LARGEFILE64").count(), 1, "{fa}");
    assert!(implies_syntactically("(defined __USE_XOPEN2K || defined __USE_XOPEN2K8)", "(defined __USE_POSIX199309 || defined __USE_XOPEN2K || defined __USE_XOPEN2K8)"));
    assert!(!implies_syntactically("defined __USE_MISC", "defined __USE_XOPEN2K8"));
}

// no spec clause: spec/tools/header_checks/dup.py and spec/abi/use-macro-effects.tsv (<netinet/if_ether.h> gets
// the unconditional ETH_* frame size macros from <linux/if_ether.h> without duplicating <net/ethernet.h>, and
// <sched.h> suppresses its legacy <time.h> include when __USE_XOPEN2K is defined standalone).
#[test]
fn if_ether_owns_kernel_eth_macros_and_sched_guards_time_include() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let if_ether = &files.iter().find(|(h, _)| h == "netinet/if_ether.h").expect("netinet/if_ether.h").1;
    assert!(if_ether.contains("#include <linux/if_ether.h>"));
    assert!(if_ether.contains("#if defined __USE_MISC\n# include <net/ethernet.h>\n#endif"));
    for name in ["ETH_ALEN", "ETH_DATA_LEN", "ETH_FCS_LEN", "ETH_FRAME_LEN", "ETH_HLEN", "ETH_MIN_MTU", "ETH_TLEN", "ETH_ZLEN"] {
        assert!(!if_ether.contains(&format!("define {name} ")), "netinet/if_ether.h duplicated {name}");
    }
    let sched = &files.iter().find(|(h, _)| h == "sched.h").expect("sched.h").1;
    assert!(sched.contains("#if !__NIJI_MISC && __NIJI_POSIX < 200112 && !defined __USE_XOPEN2K\n# include <time.h>"));
}

// POSIX.1-2008 <limits.h> (`_XOPEN_IOV_MAX` expands to a valid integer constant expression even under combined
// feature-test macros such as `_XOPEN_SOURCE=700` + `_DEFAULT_SOURCE`): a conditional macro alias solves the target's
// visibility over the full configuration domain so the alias branch never holds when the target is undefined.
#[test]
fn macro_alias_uses_target_visibility_guard() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mk = |h: &str| Gen {
        root: &root,
        t: &t,
        header: h.into(),
        out: Vec::new(),
        errors: Vec::new(),
        emitted: BTreeSet::new(),
        covered: BTreeMap::new(),
        owned_macros: BTreeSet::new(),
        hidden_members: BTreeMap::new(),
        renamed: BTreeSet::new(),
        marks: Vec::new(),
        blocks: Vec::new(),
    };
    let mut g = mk("limits.h");
    let (target, cond) = g.macro_alias("_XOPEN_IOV_MAX").expect("_XOPEN_IOV_MAX alias");
    assert_eq!(target, "_POSIX_UIO_MAXIOV");
    let alias_cond = cond.expect("_XOPEN_IOV_MAX alias must be conditional");
    assert!(!alias_cond.contains("__USE_MISC"), "_XOPEN_IOV_MAX alias guard must not test __USE_MISC: {alias_cond}");
    assert!(alias_cond.contains("defined __USE_GNU"), "{alias_cond}");
    let target_cond = g.cond("_POSIX_UIO_MAXIOV", Some("macro"));
    assert_eq!(alias_cond, target_cond);
    g.macro_def("_XOPEN_IOV_MAX");
    assert_eq!(g.out[0], format!("# if {target_cond}"));
    assert_eq!(g.out[1], "#  define _XOPEN_IOV_MAX _POSIX_UIO_MAXIOV");
    assert_eq!(g.out[3], "#  define _XOPEN_IOV_MAX 16");
    assert!(g.errors.is_empty(), "{:?}", g.errors);

    // Every conditional macro alias across all headers matches its target's own visibility guard.
    let mut checked = 0usize;
    for (h, name) in t.macro_aliases.keys() {
        let mut g = mk(h);
        let Some((a, Some(c))) = g.macro_alias(name) else { continue };
        let akind = if t.vis_row(h, &a, "macro").is_some() { "macro" } else { "enumerator" };
        let want = g.cond(&a, Some(akind));
        assert_eq!(c, want, "{h}: {name} -> {a}");
        assert!(g.errors.is_empty(), "{h}: {name}: {:?}", g.errors);
        checked += 1;
    }
    assert!(checked > 0);
}

// POSIX XSH <fnmatch.h>, fnmatch(3), feature_test_macros(7): <fnmatch.h> stays standalone (no <features.h> include)
// and guards its GNU flag extensions directly on _POSIX_C_SOURCE / _GNU_SOURCE / _DEFAULT_SOURCE / _XOPEN_SOURCE /
// __NIJI_POSIX_RT_BELOW2 so -std=c11 -pthread does not hide FNM_CASEFOLD, while preserving macro-order.tsv order.
#[test]
fn fnmatch_h_is_standalone_and_guards_gnu_flags_by_posix_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let fnmatch = &files.iter().find(|(h, _)| h == "fnmatch.h").expect("fnmatch.h").1;
    assert!(!fnmatch.contains("#include <features.h>"), "fnmatch.h must not include <features.h>:\n{fnmatch}");
    assert!(!fnmatch.contains("push_macro"), "fnmatch.h must not use push_macro:\n{fnmatch}");
    assert!(!fnmatch.contains("__USE_POSIX"), "fnmatch.h must not test __USE_POSIX*:\n{fnmatch}");
    assert!(!fnmatch.contains("__USE_XOPEN"), "fnmatch.h must not test __USE_XOPEN*:\n{fnmatch}");
    assert!(
        fnmatch.contains("#if !defined _POSIX_C_SOURCE || (_POSIX_C_SOURCE - 0) < 2 || defined _GNU_SOURCE || defined _DEFAULT_SOURCE || defined _XOPEN_SOURCE || (defined __NIJI_POSIX_RT_BELOW2 && __NIJI_POSIX_RT_BELOW2)"),
        "fnmatch.h missing direct GNU-flag guard:\n{fnmatch}"
    );
    assert!(fnmatch.contains("#if defined _XOPEN_SOURCE\n/* XSI: the value of the \"not supported\" return. */\n# define FNM_NOSYS (-1)"), "fnmatch.h missing direct FNM_NOSYS guard:\n{fnmatch}");
    let pos_file_name = fnmatch.find("# define FNM_FILE_NAME FNM_PATHNAME").expect("FNM_FILE_NAME");
    let pos_casefold = fnmatch.find("# define FNM_CASEFOLD 16").expect("FNM_CASEFOLD");
    let pos_nomatch = fnmatch.find("# define FNM_NOMATCH 1").expect("FNM_NOMATCH");
    assert!(pos_file_name < pos_casefold && pos_casefold < pos_nomatch, "fnmatch.h macro order broken:\n{fnmatch}");

    let features = &files.iter().find(|(h, _)| h == "features.h").expect("features.h").1;
    assert!(features.contains("# define __NIJI_POSIX_RT_BELOW2 1"), "features.h missing __NIJI_POSIX_RT_BELOW2");
}

// ELF gABI Dynamic Linking (_DYNAMIC); no POSIX clause: <link.h> declares `extern ElfW(Dyn) _DYNAMIC[];` with C
// linkage after ElfW is defined.
#[test]
fn link_h_declares_dynamic_array() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let link = &files.iter().find(|(h, _)| h == "link.h").expect("link.h").1;
    let pos_begin = link.find("__NIJI_BEGIN_C").expect("__NIJI_BEGIN_C");
    let pos_elfw = link.find("# define ElfW(type) Elf64_##type").expect("ElfW");
    let pos_dyn = link.find("extern ElfW(Dyn) _DYNAMIC[];").expect("_DYNAMIC");
    let pos_end = link.find("__NIJI_END_C").expect("__NIJI_END_C");
    assert!(pos_begin < pos_elfw && pos_elfw < pos_dyn && pos_dyn < pos_end, "link.h _DYNAMIC ordering broken:\n{link}");
}

// XSH <regex.h>, GNU C Library manual (no spec clause for the _REGEX_H include guard): <regex.h> skips all
// declarations when _REGEX_H is already defined before inclusion, still defines _REGEX_H 1 on normal inclusion,
// and preserves <re_comp.h> inclusion and balanced preprocessor directives.
#[test]
fn regex_h_honors_predefined_regex_h_guard() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let regex = &files.iter().find(|(h, _)| h == "regex.h").expect("regex.h").1;
    let pos_outer = regex.find("#if !defined __NIJI_H_regex_h && !defined _REGEX_H").expect("outer _REGEX_H guard");
    let pos_niji = regex.find("#define __NIJI_H_regex_h 1").expect("__NIJI_H_regex_h");
    let pos_def = regex.find("# define _REGEX_H 1").expect("_REGEX_H define");
    let pos_feat = regex.find("#include <features.h>").expect("<features.h>");
    let pos_struct = regex.find("struct re_pattern_buffer {").expect("struct re_pattern_buffer");
    let pos_regcomp = regex.find("extern int regcomp (").expect("regcomp");
    assert!(
        pos_outer < pos_niji && pos_niji < pos_def && pos_def < pos_feat && pos_feat < pos_struct && pos_struct < pos_regcomp,
        "regex.h guard ordering broken:\n{regex}"
    );
    let depth: i32 = regex
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start))
        .map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif")))
        .sum();
    assert_eq!(depth, 0, "regex.h unbalanced #if/#endif directives (depth {depth})");

    let re_comp = &files.iter().find(|(h, _)| h == "re_comp.h").expect("re_comp.h").1;
    assert!(re_comp.contains("#define _RE_COMP_H 1"));
    assert!(re_comp.contains("#include <regex.h>"));
}

// Spec s14_9_c_3 (re_comp(3)): <regex.h> declares re_comp and re_exec gated on _REGEX_RE_COMP inside
// __NIJI_BEGIN_C .. __NIJI_END_C and the outer _REGEX_H guard, while <re_comp.h> does not pre-define _REGEX_RE_COMP.
#[test]
fn regex_h_declares_re_comp_under_regex_re_comp() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let regex = &files.iter().find(|(h, _)| h == "regex.h").expect("regex.h").1;
    let pos_begin = regex.find("__NIJI_BEGIN_C").expect("__NIJI_BEGIN_C");
    let pos_guard = regex.find("#ifdef _REGEX_RE_COMP").expect("_REGEX_RE_COMP guard");
    let pos_re_comp = regex.find("extern char *re_comp (const char *);").expect("re_comp prototype");
    let pos_re_exec = regex.find("extern int re_exec (const char *);").expect("re_exec prototype");
    let pos_end = regex.find("__NIJI_END_C").expect("__NIJI_END_C");
    assert!(
        pos_begin < pos_guard && pos_guard < pos_re_comp && pos_re_comp < pos_re_exec && pos_re_exec < pos_end,
        "regex.h re_comp/re_exec ordering broken:\n{regex}"
    );
    let re_comp = &files.iter().find(|(h, _)| h == "re_comp.h").expect("re_comp.h").1;
    assert!(!re_comp.contains("_REGEX_RE_COMP"), "re_comp.h must not define _REGEX_RE_COMP:\n{re_comp}");
}

// C11 7.22.4.3, C11 7.22.4.7, ISO C++11 [support.start.term]: <stdlib.h> exposes at_quick_exit and quick_exit under
// `defined __USE_ISOC11 || defined __USE_ISOCXX11` so C++11+ units that undefine _GNU_SOURCE still compile <cstdlib>,
// while aligned_alloc (C11 / C++17) stays gated on `defined __USE_ISOC11`.
#[test]
fn stdlib_h_exposes_quick_exit_under_isocxx11() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let t = load(&root).unwrap();
    let mut g = Gen {
        root: &root,
        t: &t,
        header: "stdlib.h".into(),
        out: Vec::new(),
        errors: Vec::new(),
        emitted: BTreeSet::new(),
        covered: BTreeMap::new(),
        owned_macros: BTreeSet::new(),
        hidden_members: BTreeMap::new(),
        renamed: BTreeSet::new(),
        marks: Vec::new(),
        blocks: Vec::new(),
    };
    assert_eq!(g.cond("at_quick_exit", Some("function")), "defined __USE_ISOC11 || defined __USE_ISOCXX11");
    assert_eq!(g.cond("quick_exit", Some("function")), "defined __USE_ISOC11 || defined __USE_ISOCXX11");
    assert_eq!(g.fn_cond("at_quick_exit"), "defined __USE_ISOC11 || defined __USE_ISOCXX11");
    assert_eq!(g.fn_cond("quick_exit"), "defined __USE_ISOC11 || defined __USE_ISOCXX11");
    assert_eq!(g.cond("aligned_alloc", Some("function")), "defined __USE_ISOC11");
    assert!(g.errors.is_empty(), "{:?}", g.errors);

    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let stdlib = &files.iter().find(|(h, _)| h == "stdlib.h").expect("stdlib.h").1;
    let lines: Vec<&str> = stdlib.lines().collect();
    for name in ["at_quick_exit (", "quick_exit ("] {
        let idx = lines.iter().position(|l| l.contains(name)).unwrap_or_else(|| panic!("{name} not emitted"));
        let guard = lines[..idx].iter().rev().find(|l| l.starts_with("#if ")).expect("enclosing #if");
        assert_eq!(*guard, "#if defined __USE_ISOC11 || defined __USE_ISOCXX11", "{name}: {guard}");
    }
    let aa_idx = lines.iter().position(|l| l.contains("aligned_alloc (")).expect("aligned_alloc not emitted");
    let aa_guard = lines[..aa_idx].iter().rev().find(|l| l.starts_with("#if ")).expect("enclosing #if");
    assert_eq!(*aa_guard, "#if defined __USE_ISOC11", "aligned_alloc: {aa_guard}");
}

// ISO C++17 [cstdlib.syn], ISO C++17 [ctime.syn], C11 7.22.3.1, C11 7.27.2.5, feature_test_macros(7): generated
// features.h sets __NIJI_ISOC to 2011 for __cplusplus >= 201703L so C++17+ exposes __USE_ISOC11 even when
// _GNU_SOURCE is undefined, while keeping C++98/11/14 without __USE_ISOC11 and not promoting C++17+ to 2023.
#[test]
fn features_h_enables_isoc11_for_cxx17() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let features = &files.iter().find(|(h, _)| h == "features.h").expect("features.h").1;
    let lines: Vec<&str> = features.lines().collect();

    let idx2011 = lines
        .iter()
        .position(|l| *l == "# define __NIJI_ISOC 2011")
        .expect("__NIJI_ISOC 2011 define");
    let gate2011 = lines[..idx2011]
        .iter()
        .rev()
        .find(|l| l.starts_with('#') && !l.starts_with("# "))
        .expect("directive governing __NIJI_ISOC 2011");
    assert!(
        gate2011.contains("defined __cplusplus && __cplusplus >= 201703L"),
        "features.h missing C++17 __cplusplus >= 201703L guard for __NIJI_ISOC 2011: {gate2011}"
    );

    let idx2023 = lines
        .iter()
        .position(|l| *l == "# define __NIJI_ISOC 2023")
        .expect("__NIJI_ISOC 2023 define");
    let gate2023 = lines[..idx2023]
        .iter()
        .rev()
        .find(|l| l.starts_with('#') && !l.starts_with("# "))
        .expect("directive governing __NIJI_ISOC 2023");
    assert!(!gate2023.contains("__cplusplus"), "__NIJI_ISOC 2023 must not match __cplusplus: {gate2023}");

    let idx_use = lines
        .iter()
        .position(|l| *l == "# define __USE_ISOC11 1")
        .expect("__USE_ISOC11 define");
    assert_eq!(lines[idx_use - 1], "#if __NIJI_ISOC >= 2011");

    if std::process::Command::new("g++").arg("--version").output().is_err() {
        return;
    }
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("niji-features-cxx17-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for name in ["features.h", "stdc-predef.h", "sys/cdefs.h", "bits/wordsize.h", "gnu/stubs.h"] {
        let text = &files.iter().find(|(h, _)| h == name).unwrap_or_else(|| panic!("missing {name}")).1;
        let dst = dir.join(name);
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::write(&dst, text).unwrap();
    }
    for (std_flag, want_isoc11) in [
        ("-std=c++98", false),
        ("-std=c++11", false),
        ("-std=c++14", false),
        ("-std=c++17", true),
        ("-std=c++20", true),
        ("-std=c++23", true),
    ] {
        let check = if want_isoc11 {
            "#if __NIJI_ISOC != 2011 || !defined __USE_ISOC11\n#error expected __USE_ISOC11\n#endif\n"
        } else {
            "#if __NIJI_ISOC != 1999 || defined __USE_ISOC11\n#error unexpected __USE_ISOC11\n#endif\n"
        };
        let src = format!("#define _POSIX_C_SOURCE 200809L\n#undef _GNU_SOURCE\n#include <features.h>\n{check}");
        let mut cc = std::process::Command::new("g++")
            .args([std_flag, "-E", "-nostdinc", "-I"])
            .arg(&dir)
            .args(["-x", "c++", "-o", "/dev/null", "-"])
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("g++");
        cc.stdin.take().expect("stdin").write_all(src.as_bytes()).expect("write");
        let out = cc.wait_with_output().expect("g++");
        assert!(out.status.success(), "{std_flag}: {}", String::from_utf8_lossy(&out.stderr));
    }
    let _ = fs::remove_dir_all(&dir);
}

// No spec clause (POSIX XSH <termios.h> defines B* baud constants; __MAX_BAUD is a glibc/Linux extension):
// generated <termios.h> defines __MAX_BAUD as B4000000 unconditionally after B4000000 (guarded by #ifndef
// __MAX_BAUD so caller overrides are preserved), and <sys/termios.h>, <termio.h>, and <pty.h> include <termios.h>.
#[test]
fn termios_h_defines_max_baud_as_b4000000() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let termios = &files.iter().find(|(h, _)| h == "termios.h").expect("termios.h").1;
    let lines: Vec<&str> = termios.lines().collect();

    let pos_b4m = lines
        .iter()
        .position(|l| l.trim() == "#  define B4000000 4111" || l.trim() == "# define B4000000 4111")
        .expect("B4000000 define in termios.h");
    let pos_ifndef = lines
        .iter()
        .position(|l| l.trim() == "#ifndef __MAX_BAUD")
        .expect("#ifndef __MAX_BAUD guard in termios.h");
    let pos_def = lines
        .iter()
        .position(|l| l.trim() == "# define __MAX_BAUD B4000000")
        .expect("# define __MAX_BAUD B4000000 in termios.h");
    let pos_end = lines
        .iter()
        .position(|l| l.trim() == "__NIJI_END_C")
        .expect("__NIJI_END_C in termios.h");

    assert!(pos_b4m < pos_ifndef && pos_ifndef + 1 == pos_def && pos_def < pos_end, "termios.h __MAX_BAUD ordering broken");
    assert_eq!(lines[pos_def + 1].trim(), "#endif", "expected #endif closing #ifndef __MAX_BAUD");

    let depth_at_ifndef: i32 = lines[..pos_ifndef]
        .iter()
        .filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start))
        .map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif")))
        .sum();
    assert_eq!(depth_at_ifndef, 1, "expected only the outer header include guard around __MAX_BAUD (depth {depth_at_ifndef})");

    for h in ["sys/termios.h", "termio.h", "pty.h"] {
        let text = &files.iter().find(|(name, _)| name == h).unwrap_or_else(|| panic!("missing {h}")).1;
        assert!(text.contains("#include <termios.h>"), "{h} must include <termios.h>");
    }
}

// No spec clause (Linux x86-64 XSAVE signal frame ABI extension): generated <signal.h> defines
// struct _fpx_sw_bytes, struct _xsave_hdr, struct _ymmh_state, and struct _xstate under __USE_MISC
// after struct _fpstate, each with its emit-once guard, and <sys/signal.h>, <sys/param.h>, and
// <sys/wait.h> include <signal.h>.
#[test]
fn signal_h_defines_xstate_structs_under_use_misc() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let sig = &files.iter().find(|(h, _)| h == "signal.h").expect("signal.h").1;
    let lines: Vec<&str> = sig.lines().collect();

    let pos_fp = lines.iter().position(|l| l.trim() == "struct _fpstate {").expect("struct _fpstate");
    let pos_sw = lines.iter().position(|l| l.trim() == "struct _fpx_sw_bytes {").expect("struct _fpx_sw_bytes");
    let pos_hdr = lines.iter().position(|l| l.trim() == "struct _xsave_hdr {").expect("struct _xsave_hdr");
    let pos_ymm = lines.iter().position(|l| l.trim() == "struct _ymmh_state {").expect("struct _ymmh_state");
    let pos_xs = lines.iter().position(|l| l.trim() == "struct _xstate {").expect("struct _xstate");
    let pos_end = lines.iter().position(|l| l.trim() == "__NIJI_END_C").expect("__NIJI_END_C");
    assert!(pos_fp < pos_sw && pos_sw < pos_hdr && pos_hdr < pos_ymm && pos_ymm < pos_xs && pos_xs < pos_end);

    for (pos, guard) in [
        (pos_sw, "__NIJI_D_struct__fpx_sw_bytes"),
        (pos_hdr, "__NIJI_D_struct__xsave_hdr"),
        (pos_ymm, "__NIJI_D_struct__ymmh_state"),
        (pos_xs, "__NIJI_D_struct__xstate"),
    ] {
        assert_eq!(lines[pos - 2], format!("# ifndef {guard}"), "missing guard {guard}");
        assert_eq!(lines[pos - 1], format!("#  define {guard} 1"), "missing guard define {guard}");
    }

    let gate = lines[..pos_sw].iter().rev().find(|l| l.starts_with("#if")).expect("xstate #if gate");
    assert_eq!(*gate, "#if defined __USE_MISC", "xstate structs must be gated by __USE_MISC");

    let depth: i32 = lines[..pos_xs]
        .iter()
        .filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start))
        .map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif")))
        .sum();
    assert_eq!(depth, 3, "expected include guard + __USE_MISC + emit-once guard (depth {depth})");

    for member in [
        "__uint32_t magic1;",
        "__uint32_t extended_size;",
        "__uint64_t xstate_bv;",
        "__uint32_t xstate_size;",
        "__uint32_t __glibc_reserved1[7];",
        "__uint64_t __glibc_reserved1[2];",
        "__uint64_t __glibc_reserved2[5];",
        "__uint32_t ymmh_space[64];",
        "struct _fpstate fpstate;",
        "struct _xsave_hdr xstate_hdr;",
        "struct _ymmh_state ymmh;",
    ] {
        assert!(
            lines[pos_sw..pos_end].iter().any(|l| l.trim() == member),
            "signal.h missing xstate member `{member}`"
        );
    }

    for h in ["sys/signal.h", "sys/param.h", "sys/wait.h"] {
        let text = &files.iter().find(|(name, _)| name == h).unwrap_or_else(|| panic!("missing {h}")).1;
        assert!(text.contains("include <signal.h>"), "{h} must include <signal.h>");
    }
}

// No spec clause (POSIX XSH <sched.h>; __CPU_SETSIZE is a GNU/Linux extension alongside CPU_SETSIZE):
// generated <sched.h> defines __CPU_SETSIZE as 1024 unconditionally (at outer include-guard depth, guarded
// by #ifndef __CPU_SETSIZE), keeps CPU_SETSIZE under _GNU_SOURCE, and <pthread.h> and <spawn.h> include
// <sched.h>.
#[test]
fn sched_h_defines_cpu_setsize_unconditionally() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let sched = &files.iter().find(|(h, _)| h == "sched.h").expect("sched.h").1;
    let lines: Vec<&str> = sched.lines().collect();

    let pos_ifndef = lines
        .iter()
        .position(|l| l.trim() == "#ifndef __CPU_SETSIZE")
        .expect("#ifndef __CPU_SETSIZE in sched.h");
    let pos_def = lines
        .iter()
        .position(|l| l.trim() == "# define __CPU_SETSIZE 1024")
        .expect("# define __CPU_SETSIZE 1024 in sched.h");
    let pos_cpu = lines
        .iter()
        .position(|l| l.trim() == "# define CPU_SETSIZE 1024")
        .expect("# define CPU_SETSIZE 1024 in sched.h");
    let pos_end = lines
        .iter()
        .position(|l| l.trim() == "__NIJI_END_C")
        .expect("__NIJI_END_C in sched.h");

    assert!(pos_ifndef + 1 == pos_def && pos_def < pos_end, "sched.h __CPU_SETSIZE ordering broken");
    assert_eq!(lines[pos_def + 1].trim(), "#endif", "expected #endif closing #ifndef __CPU_SETSIZE");

    let depth_at_ifndef: i32 = lines[..pos_ifndef]
        .iter()
        .filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start))
        .map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif")))
        .sum();
    assert_eq!(depth_at_ifndef, 1, "expected only the outer include guard around __CPU_SETSIZE (depth {depth_at_ifndef})");

    let cpu_gate = lines[..pos_cpu].iter().rev().find(|l| l.starts_with("#if")).expect("CPU_SETSIZE #if gate");
    assert_eq!(*cpu_gate, "#if defined __USE_GNU", "CPU_SETSIZE must remain gated by __USE_GNU");

    let total_depth: i32 = lines
        .iter()
        .filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start))
        .map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif")))
        .sum();
    assert_eq!(total_depth, 0, "sched.h unbalanced #if/#endif directives (depth {total_depth})");

    for h in ["pthread.h", "spawn.h"] {
        let text = &files.iter().find(|(name, _)| name == h).unwrap_or_else(|| panic!("missing {h}")).1;
        assert!(text.contains("#include <sched.h>"), "{h} must include <sched.h>");
    }
}

// No spec clause (POSIX XSH <sys/select.h> defines fd_set and FD_SET; __FDS_BITS is a GNU/Linux accessor macro):
// generated <sys/select.h> and every sibling header emitting the FD_SET macro block define
// `#  define __FDS_BITS(set) ((set)->fds_bits)` inside `# ifndef __NIJI_FD_BITS`, preserving __USE_MISC gating
// on <sys/types.h> and <stdlib.h> and unconditional exposure on the other five headers.
#[test]
fn fd_set_headers_define_fds_bits_macro() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");

    for (hdr, want_gate) in [
        ("sys/select.h", "#if 1"),
        ("sys/types.h", "#if defined __USE_MISC"),
        ("sys/time.h", "#if 1"),
        ("stdlib.h", "#if defined __USE_MISC"),
        ("sys/procfs.h", "#if 1"),
        ("utmp.h", "#if 1"),
        ("utmpx.h", "#if 1"),
    ] {
        let text = &files.iter().find(|(name, _)| name == hdr).unwrap_or_else(|| panic!("missing {hdr}")).1;
        let lines: Vec<&str> = text.lines().collect();

        let pos_guard = lines
            .iter()
            .position(|l| *l == "# ifndef __NIJI_FD_BITS")
            .unwrap_or_else(|| panic!("{hdr}: missing # ifndef __NIJI_FD_BITS"));
        let pos_bits = lines
            .iter()
            .position(|l| *l == "#  define __NIJI_FD_BITS(s) (8 * (int) sizeof (*(s)->fds_bits))")
            .unwrap_or_else(|| panic!("{hdr}: missing __NIJI_FD_BITS"));
        let pos_fds = lines
            .iter()
            .position(|l| *l == "#  define __FDS_BITS(set) ((set)->fds_bits)")
            .unwrap_or_else(|| panic!("{hdr}: missing __FDS_BITS"));
        let pos_fd_set = lines
            .iter()
            .position(|l| l.starts_with("#  define FD_SET(fd, s)"))
            .unwrap_or_else(|| panic!("{hdr}: missing FD_SET"));

        assert!(
            pos_guard < pos_bits && pos_bits + 1 == pos_fds && pos_fds + 1 == pos_fd_set,
            "{hdr}: __FDS_BITS must sit inside __NIJI_FD_BITS right before FD_SET"
        );
        assert_eq!(lines[pos_guard - 1], want_gate, "{hdr}: unexpected FD_SET visibility gate");

        let total_depth: i32 = lines
            .iter()
            .filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start))
            .map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif")))
            .sum();
        assert_eq!(total_depth, 0, "{hdr}: unbalanced #if/#endif directives (depth {total_depth})");
    }
}

// No spec clause (POSIX XSH <sys/uio.h> defines struct iovec; <bits/types/struct_iovec.h> is a glibc ABI
// compatibility header): generated <bits/types/struct_iovec.h> provides size_t standalone via <stddef.h>,
// defines __iovec_defined and struct iovec under the shared __NIJI_D_struct_iovec emit-once guard used by
// <sys/uio.h> and <sys/socket.h>, and is wired into inventory, slice 5, and Debian packaging manifest.
#[test]
fn bits_types_struct_iovec_h_generated_and_packaged() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (files, errors) = generate(&root).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let iovec = &files
        .iter()
        .find(|(h, _)| h == "bits/types/struct_iovec.h")
        .expect("bits/types/struct_iovec.h")
        .1;
    let lines: Vec<&str> = iovec.lines().collect();

    assert!(lines.contains(&"#ifndef __NIJI_H_bits_types_struct_iovec_h"), "missing header include guard");
    assert!(lines.contains(&"#define __NIJI_H_bits_types_struct_iovec_h 1"), "missing header include guard define");

    let pos_sz_guard = lines.iter().position(|l| *l == "#ifndef __NIJI_D_size_t").expect("missing __NIJI_D_size_t guard");
    let pos_need = lines.iter().position(|l| *l == "#  define __need_size_t").expect("missing __need_size_t");
    let pos_stddef = lines.iter().position(|l| *l == "#  include <stddef.h>").expect("missing <stddef.h> include");
    assert!(pos_sz_guard < pos_need && pos_need + 1 == pos_stddef, "standalone size_t block ordering broken");

    let pos_def = lines.iter().position(|l| *l == "# define __iovec_defined 1").expect("missing __iovec_defined");
    let pos_guard = lines.iter().position(|l| *l == "# ifndef __NIJI_D_struct_iovec").expect("missing __NIJI_D_struct_iovec guard");
    let pos_struct = lines.iter().position(|l| *l == "struct iovec {").expect("missing struct iovec");
    assert!(pos_stddef < pos_def && pos_def < pos_guard && pos_guard + 2 == pos_struct);
    assert_eq!(lines[pos_guard + 1], "#  define __NIJI_D_struct_iovec 1");
    assert_eq!(lines[pos_struct + 1], "  void *iov_base;");
    assert_eq!(lines[pos_struct + 2], "  size_t iov_len;");
    assert_eq!(lines[pos_struct + 3], "};");

    for h in ["sys/uio.h", "sys/socket.h"] {
        let text = &files.iter().find(|(name, _)| name == h).unwrap_or_else(|| panic!("missing {h}")).1;
        assert!(text.contains("# ifndef __NIJI_D_struct_iovec"), "{h} must share __NIJI_D_struct_iovec guard");
    }

    let inv = fs::read_to_string(root.join("plan/headers-inventory.tsv")).unwrap();
    assert!(
        inv.lines().any(|l| l.starts_with("bits/types/struct_iovec.h\tmultiarch\tboth\tpublic\t")),
        "plan/headers-inventory.tsv missing public row for bits/types/struct_iovec.h"
    );
    let s05 = fs::read_to_string(root.join("headers/slices/s05.tsv")).unwrap();
    assert!(
        s05.lines().any(|l| l == "bits/types/struct_iovec.h\t0\t-"),
        "headers/slices/s05.tsv missing bits/types/struct_iovec.h"
    );
    let manifest = fs::read_to_string(root.join("tools/deb/manifest.tsv")).unwrap();
    assert!(
        manifest.lines().any(|l| {
            l == "both\tlibc6-dev\tusr/include/x86_64-linux-gnu/bits/types/struct_iovec.h\tfile\tinclude/bits/types/struct_iovec.h\t0644\tnone\t-"
        }),
        "tools/deb/manifest.tsv missing multiarch packaging row for bits/types/struct_iovec.h"
    );
}
