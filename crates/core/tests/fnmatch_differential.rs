//! `niji::pattern::fnmatch` against the reference's `fnmatch`, in process (MUTATION-CAMPAIGN-1B):
//! every pattern of a corpus against every string, under all 64 flag combinations, in the C and
//! C.UTF-8 locales. The corpus aims at what the in-process clause tests left open (cargo-mutants
//! survivors): FNM_PERIOD after a slash, FNM_PATHNAME in wildcards and brackets, bracket
//! expressions with classes, equivalence classes and collating symbols (empty, unknown and
//! unterminated ones), escapes, FNM_LEADING_DIR, FNM_CASEFOLD and the FNM_EXTMATCH groups.
//! The reference program is `oracle/fnmatch_ref.c`, built with the host compiler.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]
#[path = "support/skip_note.rs"]
mod skip_note;

#[path = "support/oracle.rs"]
mod oracle;

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use niji::locale::Locale;
use niji::pattern::fnmatch as fm;

const PATTERNS: &[&[u8]] = &[
    b"", b"*", b"?", b"a", b"a*", b"*a", b"a?c", b"*.c", b".*", b"?a", b"[.]a", b"*/*", b"a/*", b"a/?b", b"a/[.]b", b"a/.*",
    b"a*b", b"a?b", b"a[/]b", b"[/]", b"*/b", b"a/b", b"a\\/b", b"\\*", b"\\", b"a\\", b"\\a", b"[\\]]", b"[a\\-z]", b"[\\!a]",
    b"[]a]", b"[!]a]", b"[^a]", b"[a-]", b"[]-a]", b"[a-c]", b"[c-a]", b"[!a-c]x", b"[A-Z]", b"[[:alpha:]]", b"[[:upper:]]*",
    b"[[:lower:][:digit:]]", b"[![:space:]]", b"[[:foo:]]", b"[[::]]", b"[[:]", b"[[:alpha:]", b"[[:alpha:", b"[[=a=]]",
    b"[[=a=]b]", b"[[==]]", b"[[=a]", b"[[.a.]]", b"[[.-.]]", b"[[..]]", b"[[.a]", b"[[.a.]-c]", b"[[=a=]-c]", b"[a-[=c=]]", b"[a-\\z]", b"[a-[.c.]]", b"[[]", b"[",
    b"[a", b"[!", b"a[", b"[]]", b"[!]]", b"[*]", b"[?]x", b"[[]x]", b"[x-]]", b"[%-/]",
    b"+(a|b)", b"*(ab)", b"?(a)b", b"@(a|b)c", b"!(a)", b"!(*.c)", b"+(a|+(b|c))", b"@(a", b"*(a|b", b"!(.*)", b"+(a/b)",
    b"*(a)", b"@()", b"a@(|b)", b"!(a|b)*", b"*(*/)b", b"?(.)a", b"@(\\|)", b"+([ab])c", b"x+(a)", b"*([!a])", b"!(a/*)",
    b"!(b)", b"!(a)/*", b"*([ab])c", b"+(a|b)c", b"+([ab])/c",
    // A bracket whose first member is `]` inside a group: the `)` / `|` it holds neither closes the
    // group nor splits it (MUTATION-CAMPAIGN-1B-4: group_close / alternatives bracket start `j + 1`).
    b"@([])]|a)", b"@([]|]|a)",
    b"\xc3\xa9", b"?\xc3\xa9", b"[\xc3\xa9]", b"[\xc3\xa0-\xc3\xbf]", b"*\xc3", b"[[:alpha:]]?",
];

const STRINGS: &[&[u8]] = &[
    b"", b"a", b"b", b"c", b"x", b"A", b"B", b".", b".a", b"a.c", b".c", b"ab", b"abc", b"ac", b"aab", b"abab", b"a/b",
    b"a/.b", b"a/xb", b"a/b/c", b"/", b"/a", b"a/", b"*", b"\\", b"\\a", b"a\\", b"]", b"!", b"-", b"^", b"[", b"=", b":",
    b"z", b"Z", b"5", b" ", b"bc", b"aac", b"ba", b"xa", b"a.c/d", b"ab/c", b"x.c", b"\xc3\xa9", b"a\xc3\xa9", b"\xc3",
    b"\xc3\xa0\xc3\xa0", b".x", b"%", b"/x", b"b/c", b"|",
];

/// Patterns of the corpus where libniji keeps a documented difference (see the loop below).
const KEPT_DIFFERENCE: &[&[u8]] = &[b"[[:]", b"[[=a]"];

/// The (pattern, string) pairs where libniji's FNM_EXTMATCH|FNM_LEADING_DIR answer is a kept
/// difference: the 16 KNOWN rows of patterns_products.rs (const EXTMATCH_LEADING_DIR) and two more
/// of the same kind, with libniji's fnmatch return ("0" = match). Every pattern and string here is
/// in the corpus.
const EXTMATCH_LEADING_DIR: &[(&[u8], &[u8], &str)] = &[
    (b"!(a)", b"a/b", "0"),
    (b"!(a)", b"a/", "0"),
    (b"!(a)", b"a/b/c", "0"),
    (b"!(b)", b"b/c", "0"),
    (b"!(*.c)", b"a.c/d", "0"),
    (b"!(a)/*", b"a/b/c", "0"),
    (b"+([ab])c", b"ab/c", "1"),
    (b"+([ab])c", b"a/b/c", "1"),
    (b"+([ab])c", b"b/c", "1"),
    (b"*([ab])c", b"ab/c", "1"),
    (b"*([ab])c", b"a/b/c", "1"),
    (b"*([ab])c", b"b/c", "1"),
    (b"+(a|b)c", b"ab/c", "1"),
    (b"+(a|b)c", b"a/b/c", "1"),
    (b"+(a|b)c", b"b/c", "1"),
    (b"+([ab])/c", b"a/b/c", "1"),
    // Not among the 16 pins, same kept difference (`!(a)` matches the whole string, which is not
    // `a`; the reference answers no match with LEADING_DIR). Found by this corpus (MUTATION-CAMPAIGN-1B-2);
    // RULING NEEDED in handoff/mutation-campaign-1b.md on pinning them in patterns_products.rs too.
    (b"!(a)", b"a/.b", "0"),
    (b"!(a)", b"a/xb", "0"),
];

fn hex(s: &[u8]) -> String {
    if s.is_empty() {
        return "-".into();
    }
    s.iter().fold(String::new(), |mut o, b| {
        let _ = write!(o, "{b:02x}");
        o
    })
}

#[test]
fn fnmatch_agrees_with_the_reference_on_the_corpus() {
    // Clauses: s14_7_c_0 (fnmatch's result for every flag combination, black-box against the reference).
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let prog = root.join("target/test-oracles/fnmatch_ref");
    let mut cc = Command::new("cc");
    cc.args(["-std=gnu17", "-O1"]).arg(root.join("crates/core/tests/oracle/fnmatch_ref.c"));
    if !oracle::build_quiet(cc, &prog) {
        skip_note::skipped("skipped: no host C compiler for fnmatch_ref.c");
        return;
    }
    let locales = [Locale::C, Locale::c_utf8(b"C.UTF-8")];
    let mut cases = Vec::new();
    let mut input = String::new();
    for (l, _) in locales.iter().enumerate() {
        for flags in 0..64 {
            for p in PATTERNS {
                for s in STRINGS {
                    cases.push((l, flags, *p, *s));
                    let _ = writeln!(input, "{l} {flags} {} {}", hex(p), hex(s));
                }
            }
        }
    }
    let mut child = Command::new(&prog).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let feed = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output().unwrap();
    feed.join().unwrap().unwrap();
    assert!(out.status.success(), "fnmatch_ref: {:?}", out.status);
    let want: Vec<&str> = std::str::from_utf8(&out.stdout).unwrap().lines().collect();
    assert_eq!(want.len(), cases.len(), "one reference result per case");
    let mut bad = Vec::new();
    for ((l, flags, p, s), w) in cases.iter().zip(want) {
        // A kept difference (docs/differences-from-glibc.md, the `fnmatch` row for a `[` that does
        // not begin a valid bracket expression; s14_7_c_1): libniji reads these as a literal `[`,
        // the reference as a set. Its own clause test covers libniji's side.
        if KEPT_DIFFERENCE.contains(p) {
            continue;
        }
        let got = match fm::fnmatch(p, s, *flags, &locales[*l]) {
            Ok(true) => "0",
            Ok(false) => "1",
            Err(_) => "-1",
        };
        // A kept difference (docs/differences-from-glibc.md, the FNM_EXTMATCH with FNM_LEADING_DIR
        // row; compat flag COMPAT-18; patterns_products.rs pins the same 16 pairs as KNOWN): with
        // both flags, libniji answers these pairs by the documented definition. libniji's answer is
        // still checked here; only the reference's differing answer is accepted.
        let both = flags & (fm::EXTMATCH | fm::LEADING_DIR) == fm::EXTMATCH | fm::LEADING_DIR;
        if both {
            if let Some((_, _, niji)) = EXTMATCH_LEADING_DIR.iter().find(|(kp, ks, _)| kp == p && ks == s) {
                if got != *niji {
                    bad.push(format!("loc {l} flags {flags:#04x} pattern {:?} string {:?}: niji {got}, documented {niji} (EXTMATCH|LEADING_DIR)", String::from_utf8_lossy(p), String::from_utf8_lossy(s)));
                }
                continue;
            }
        }
        if got != w {
            bad.push(format!("loc {l} flags {flags:#04x} pattern {:?} string {:?}: niji {got}, reference {w}", String::from_utf8_lossy(p), String::from_utf8_lossy(s)));
        }
    }
    assert!(bad.is_empty(), "{} of {} cases differ; first:\n{}", bad.len(), cases.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn a_class_name_runs_to_its_colon_bracket_not_to_the_first_bracket() {
    // Clauses: s14_7_c_1 (a `[` that does not begin a valid bracket expression). `[[:alphax]]` has
    // no `:]`, so it holds no class: it must not read as `[[:alpha:]]` closed by the `x]`
    // (MUTATION-CAMPAIGN-1B-2: item_close's `&&` -> `||` survivor). The byte-level fast path reads
    // `[:name:]` itself, so the cases that reach the compiled matcher's item_close are the
    // FNM_EXTMATCH ones and the `[.x.]` / `[=x=]` items (MUTATION-CAMPAIGN-1B-3: flags 0 alone
    // never reached it, which is why plant P3 survived).
    for flags in [0, fm::EXTMATCH] {
        for s in [&b"a"[..], b"x", b"l"] {
            assert_eq!(fm::fnmatch(b"[[:alphax]]", s, flags, &Locale::C), Ok(false), "flags {flags} {:?}", String::from_utf8_lossy(s));
        }
        assert_eq!(fm::fnmatch(b"[[:alpha:]]", b"a", flags, &Locale::C), Ok(true), "flags {flags}");
        // `[.a.x]` has no `.]`: the first `[` is an ordinary character and `[.a.x]` is the set
        // {., a, x}; it is not the symbol `a` closed early by the `.` before `x`.
        assert_eq!(fm::fnmatch(b"[[.a.x]", b"a", flags, &Locale::C), Ok(false), "flags {flags}");
        assert_eq!(fm::fnmatch(b"[[.a.x]", b"[a", flags, &Locale::C), Ok(true), "flags {flags}");
    }
}

#[test]
fn extended_groups_nest_past_the_old_limit_in_every_alternative() {
    // Clauses: s14_7_c_2_6 (groups nest as deep as the pattern allows; HL-13 removed the old limit
    // of 64 levels). A group nested in a first alternative is matched as one in the last.
    let nest = |n: usize, alt: &str| "@(".repeat(n) + "a" + &format!("{alt})").repeat(n);
    for n in [64, 65, 100] {
        assert_eq!(fm::fnmatch(nest(n, "").as_bytes(), b"a", fm::EXTMATCH, &Locale::C), Ok(true), "{n} levels");
        assert_eq!(fm::fnmatch(nest(n, "|z").as_bytes(), b"a", fm::EXTMATCH, &Locale::C), Ok(true), "{n} levels, first alternatives");
        assert_eq!(fm::fnmatch(nest(n, "|z").as_bytes(), b"z", fm::EXTMATCH, &Locale::C), Ok(true), "{n} levels, the other alternatives");
        assert_eq!(fm::fnmatch(nest(n, "|z").as_bytes(), b"az", fm::EXTMATCH, &Locale::C), Ok(false), "{n} levels, one alternative only");
    }
}

#[test]
fn the_general_matcher_tracks_every_position_of_a_long_string() {
    // Clauses: s14_7_c_2_6 (FNM_EXTMATCH repetition). Strings of 192..=255 characters fill exactly
    // the matcher's inline position words (MUTATION-CAMPAIGN-1B-3: Bits::w / w_mut `>` -> `>=`
    // survivors read the empty heap there); the lengths around the edges are checked too.
    for n in [63usize, 64, 191, 192, 200, 255, 256, 300] {
        let s = "a".repeat(n);
        assert_eq!(fm::fnmatch(b"*(a)", s.as_bytes(), fm::EXTMATCH, &Locale::C), Ok(true), "*(a) against {n} a's");
        assert_eq!(fm::fnmatch(b"+(a)b", (s.clone() + "b").as_bytes(), fm::EXTMATCH, &Locale::C), Ok(true), "+(a)b against {n} a's and b");
        assert_eq!(fm::fnmatch(b"*(a)", (s + "b").as_bytes(), fm::EXTMATCH, &Locale::C), Ok(false), "*(a) against {n} a's and b");
    }
}

mod deep_nesting {
    //! Deeply nested extended patterns (`FNM_EXTMATCH`; HL-13, PATTERN-NESTING): the compiler and the
    //! matcher keep their work on heap stacks, so groups nest as deep as the pattern's length allows
    //! (memory, the process's limits, is the only bound) and never use the thread stack for it; a
    //! group nested in another is evaluated at most once per start position, so the work stays
    //! polynomial whatever the nesting. The reference matches 1,000 nested `@(a)` against `a`
    //! (probed; the PATTERN-NESTING handoff). Running out of memory is `ENOMEM`, never a crash.
    #![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic, missing_docs)]

    use niji::error::Errno;
    use niji::locale::Locale;
    use niji::pattern::fnmatch::{self as fm, Pattern};
    use niji_boundary::selftest::failinject::{self, FailAlloc};

    #[global_allocator]
    static ALLOC: FailAlloc = FailAlloc;

    const X: i32 = fm::EXTMATCH;

    /// Work counts (`Pattern::work`) of `!(*` nested `d` deep around `b` over 24 `a`s: exact counts
    /// of today's matcher; a bound one step lower fails.
    const COMPLEMENTS_4: u64 = 1804;
    const COMPLEMENTS_8: u64 = 4604;

    fn nested(open: &str, mid: &str, close: &str, n: usize) -> Vec<u8> {
        format!("{}{mid}{}", open.repeat(n), close.repeat(n)).into_bytes()
    }

    /// The pattern compiled once (compiling scans a group's text once per group around it).
    fn pat(p: &[u8]) -> Pattern {
        Pattern::new(p, X, &Locale::C).unwrap()
    }

    fn m(p: &Pattern, s: &str) -> bool {
        p.matches(s.as_bytes(), &Locale::C).unwrap()
    }

    /// `n` nested groups of each kind, past the old limit (64) and the reference's probed depth.
    fn every_kind(n: usize) {
        let nested = |o, i, c, n| pat(&nested(o, i, c, n));
        let one = nested("@(", "a", ")", n);
        assert!(m(&one, "a") && !m(&one, "b") && !m(&one, "aa") && !m(&one, ""), "{n} nested @(...) around a");
        // An alternative at every level: `@(x|@(x|...@(x|a)...))` is `x` or `a`.
        let alt = nested("@(x|", "a", ")", n);
        assert!(m(&alt, "a") && m(&alt, "x") && !m(&alt, "xa") && !m(&alt, "b"), "{n} nested @(x|...)");
        // Two complements are the pattern itself: an even number of `!(...)` around `a` is `a`, an odd number
        // anything else.
        let even = nested("!(", "a", ")", n & !1);
        assert!(m(&even, "a") && !m(&even, "b") && !m(&even, ""), "{} nested !(...)", n & !1);
        let odd = nested("!(", "a", ")", n | 1);
        assert!(!m(&odd, "a") && m(&odd, "b") && m(&odd, "") && m(&odd, "aa"), "{} nested !(...)", n | 1);
        // Repetitions of repetitions: any number of `ab`; `+(...)` at least one.
        let many = nested("*(", "ab", ")", n);
        assert!(m(&many, "") && m(&many, "ababab") && !m(&many, "aba"), "{n} nested *(...)");
        let some = nested("+(", "ab", ")", n);
        assert!(!m(&some, "") && m(&some, "abab") && !m(&some, "b"), "{n} nested +(...)");
        let opt = nested("?(", "ab", ")", n);
        assert!(m(&opt, "") && m(&opt, "ab") && !m(&opt, "abab"), "{n} nested ?(...)");
    }

    #[test]
    fn groups_nest_past_the_old_depth() {
        // Trace: s14_7_c_2_6 (`FNM_EXTMATCH`: a group's alternatives are patterns, so groups nest); HL-13.
        for n in [65, 1000] {
            every_kind(n);
        }
        // A deep group among the pattern's own items, in a multibyte locale (the characters path).
        let u = Locale::c_utf8(b"C.UTF-8");
        let p = [b"x*".as_slice(), &nested("@(\u{e9}|", "a", ")", 1000), b"!(z)"].concat();
        assert!(fm::fnmatch(&p, "x\u{e9}y".as_bytes(), X, &u).unwrap() && !fm::fnmatch(&p, "x\u{e9}z".as_bytes(), X, &u).unwrap());
    }

    #[test]
    fn nested_complements_take_polynomial_work() {
        // Trace: no spec clause (an implementation bound: a nested group is evaluated at most once
        // per start position, so the work is polynomial in the pattern and the string; HL-13).
        // `!(*!(*...!(*b)...))` over `a`s: every group is tried from every position the `*` before
        // it reaches. With no `b`, one level matches everything, two nothing, and so on.
        let s = "a".repeat(24);
        let run = |d: usize| {
            let p = Pattern::new(&nested("!(*", "b", ")", d), X, &Locale::C).unwrap();
            let r = p.matches(s.as_bytes(), &Locale::C).unwrap();
            assert_eq!(r, d % 2 == 1, "{d} nested !(*...)");
            p.work()
        };
        let w4 = run(4);
        eprintln!("WORK nested complements 4: {w4}");
        assert!(w4 <= COMPLEMENTS_4, "4 nested complements: {w4} units, over {COMPLEMENTS_4}");
        let w8 = run(8);
        eprintln!("WORK nested complements 8: {w8}");
        assert!(w8 <= COMPLEMENTS_8, "8 nested complements: {w8} units, over {COMPLEMENTS_8}");
        // Linear in the depth here (each level's entries once), not a power of the string's length.
        assert!(w8 <= 3 * w4, "doubling the depth: {w4} -> {w8} units");
    }

    #[test]
    fn deep_patterns_run_on_a_small_stack() {
        // Trace: no spec clause (resource bound of the implementation: nesting depth costs heap, not
        // thread stack; HL-13).
        let t = std::thread::Builder::new().stack_size(64 << 10).spawn(|| {
            every_kind(1000);
            // Compiled, matched and dropped on this stack.
            let p = pat(&nested("*(@(x|", "a", "))", 3000));
            assert!(p.matches(b"xaax", &Locale::C).unwrap() && !p.matches(b"xb", &Locale::C).unwrap());
            drop(p);
        });
        t.unwrap().join().unwrap();
    }

    #[test]
    fn deep_patterns_out_of_memory_are_enomem() {
        // Trace: s14_7_f_0 (`fnmatch` fails only for lack of memory); ruling #5594 (running out is a
        // clean error from a fallible allocation); HL-13.
        let p = nested("!(x|", "*(a)", ")", 200);
        for n in 1..100_000u64 {
            let hit = failinject::injected();
            failinject::fail_nth(n);
            let r = fm::fnmatch(&p, b"aaaa", X, &Locale::C);
            failinject::off();
            if failinject::injected() == hit {
                assert_eq!(r, Ok(true), "without an injected failure (allocation {n} not reached)");
                assert!(n > 1, "no allocation was failed");
                return;
            }
            assert_eq!(r, Err(Errno::ENOMEM), "allocation {n} failed");
        }
        panic!("over 100,000 allocations");
    }
}
