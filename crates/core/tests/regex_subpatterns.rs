//! Subexpressions after other subpatterns (spec §14.9; POSIX XBD 9.1, the owner's ruling for this
//! engine, D-14.4): "each subpattern, from left to right, shall match the longest possible
//! string", subpatterns that are not subexpressions included. Validation finding T5: coreutils'
//! test harness runs `expr 'a/b/c' : '.*/\(.*\)'` and needs `c`; the engine, which weighed only
//! the subexpressions, gave `b/c`. The expected values were checked against glibc 2.39 (a
//! black-box probe on Haswell-EP host); where glibc's alternation priority departs from XBD 9.1 the line
//! says so and the POSIX value is expected.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, clippy::type_complexity, clippy::arithmetic_side_effects, missing_docs)]

use niji::locale::Locale;
use niji::pattern::regex::{self, cflags, Options, Window};

/// The match and the subexpressions of `pat` (`cflags`) on `subject`, as `(so, eo)`.
fn groups(pat: &str, cf: i32, subject: &str) -> Option<Vec<(i64, i64)>> {
    let loc = Locale::C;
    let prog = regex::compile(pat.as_bytes(), regex::regcomp_syntax(cf), &loc).unwrap();
    let s = subject.as_bytes();
    let m = regex::exec(&prog, &loc, s, Window { first: 0, last: s.len(), backward: false }, &Options { budget: 1 << 30, ..Options::default() }, true).unwrap()?;
    let mut v = vec![(m.start as i64, m.end as i64)];
    v.extend(m.groups.iter().copied());
    Some(v)
}

#[test]
fn a_subpattern_before_a_subexpression_takes_the_longest_string() {
    // Clauses: s14_9_g_0, s14_9_c_1_2 (D-14.4; validation T5).
    let cases: &[(&str, i32, &str, &[(i64, i64)])] = &[
        (r".*/\(.*\)", 0, "a/b/c", &[(0, 5), (4, 5)]),
        (r".*/\(.*\)$", 0, "././tests/misc/arch.sh", &[(0, 22), (15, 22)]),
        (r"a*\(a*\)", 0, "aaa", &[(0, 3), (3, 3)]),
        (r"\(a*\)\(a*\)", 0, "aaa", &[(0, 3), (0, 3), (3, 3)]),
        (r"[0-9]*\.\([0-9]*\)", 0, "12.345", &[(0, 6), (3, 6)]),
        (r".*\(b\)\(.*\)\1", 0, "abcbab", &[(0, 6), (3, 4), (4, 5)]),
        (r"^\([^=]*\)=\(.*\)$", 0, "key=val=x", &[(0, 9), (0, 3), (4, 9)]),
        (r"[a-z]*\(..\)", 0, "abcde", &[(0, 5), (3, 5)]),
        (r".*|\([KIO]\)\([^|]*\).*|?[KIO]", 0, "11.0.0.1|I|ABC|?K", &[(0, 17), (9, 10), (10, 10)]),
        ("x*(a|b)*(b*)", cflags::EXTENDED, "xxabb", &[(0, 5), (4, 5), (5, 5)]),
        // glibc gives (1,2) (2,4): its alternation priority; XBD 9.1 takes the longer alternative.
        (r"x*\(x\|xy\)\(y*\)", 0, "xxyy", &[(0, 4), (1, 3), (3, 4)]),
    ];
    for &(pat, cf, subject, want) in cases {
        assert_eq!(groups(pat, cf, subject).as_deref(), Some(want), "{pat} on {subject}");
    }
}

#[test]
fn alternatives_are_weighed_by_their_subexpressions() {
    // Clauses: s14_9_g_0, s14_9_c_1_2 (D-14.4).
    // Parts of an alternative are not compared on their own: `()` matching the empty string in
    // the second alternative beats the first alternative's empty `a*` (a null string is longer
    // than no match), as before.
    assert_eq!(groups("a*|()", cflags::EXTENDED, "b").as_deref(), Some(&[(0, 0), (0, 0)][..]));
}

/// The matcher's work on one `groups` call (FUZZ-REGEX-TIMEOUTS-5, same counter as regex_stacked.rs):
/// the least `Options::budget` (the back-reference work budget; `Accel::cap` is not read on this path) under which the call does not answer `REG_ESPACE` (accelerators off; the
/// unit is one thread insertion or hop). A count, not a clock: the same on an idle host and under a
/// loaded gate. `Err` when the call needs more than `bound`.
fn work(pat: &str, subject: &str, bound: u64) -> Result<u64, String> {
    let loc = Locale::C;
    let prog = regex::compile(pat.as_bytes(), regex::regcomp_syntax(0), &loc).unwrap();
    let s = subject.as_bytes();
    let call = |budget: u64| {
        let o = Options { budget, accel: regex::Accel::OFF, ..Options::default() };
        regex::exec(&prog, &loc, s, Window { first: 0, last: s.len(), backward: false }, &o, true).map(|_| ())
    };
    match call(bound) {
        Ok(()) => {}
        Err(regex::ReError::ESpace) => return Err(format!("more than {bound} units")),
        Err(e) => return Err(format!("{e:?}")),
    }
    let (mut lo, mut hi) = (0u64, bound);
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if call(mid).is_ok() {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(hi)
}

/// Work bounds for the three calls of the unary-string test: the measured counts (4,419,381 / 1,516,850 /
/// 56,071,800, printed by the test) plus ~25%. The old cubic behaviour needs orders of magnitude more.
const WORK_TENTH_277: u64 = 5_500_000;
const WORK_HALF_277: u64 = 1_900_000;
const WORK_TENTH_1000: u64 = 70_000_000;

/// Validation finding T6: sed's binary.sed converts numbers through unary strings with patterns
/// like these, and never finished. Their threads (one per start and group length) were found by
/// walking every bucket of a state and every waiting thread at every position; the work is now
/// proportional to the threads. The results were checked against glibc 2.39 (Haswell-EP host); the work
/// bounds (counted, REGEX-WALLCLOCK-TESTS; they were wall-clock bounds) only catch the old cubic
/// behaviour (seconds in a release build at 302 bytes, minutes at 1,025 in this test build).
#[test]
fn back_references_over_unary_strings_finish() {
    // Clauses: s14_9_g_0 (D-14.4; validation T6).
    let tenth = r"\(a*\)\1\1\1\1\1\1\1\1\1\(a\{0,9\}\)\(;\2.\{9\}\(.\)[^!]*!\)";
    let half = r"\(a*\)\1\(a\{0,1\}\)\(;\2.\(.\)[^!]*!\)";
    let s = format!("{};aaaaaaaaa0123456789!rest", "a".repeat(277));
    eprintln!("work tenth_277 {:?}", work(tenth, &s, WORK_TENTH_277));
    assert!(work(tenth, &s, WORK_TENTH_277).is_ok(), "work of tenth over 277 a: not bounded by {WORK_TENTH_277}");
    assert_eq!(groups(tenth, 0, &s).as_deref(), Some(&[(0, 298), (0, 27), (270, 277), (277, 298), (294, 295)][..]));
    let s = format!("{};a01!rest", "a".repeat(277));
    eprintln!("work half_277 {:?}", work(half, &s, WORK_HALF_277));
    assert!(work(half, &s, WORK_HALF_277).is_ok(), "work of half over 277 a: not bounded by {WORK_HALF_277}");
    assert_eq!(groups(half, 0, &s).as_deref(), Some(&[(0, 282), (0, 138), (276, 277), (277, 282), (280, 281)][..]));
    let s = format!("{};aaaaaaaaa0123456789!rest", "a".repeat(1000));
    eprintln!("work tenth_1000 {:?}", work(tenth, &s, WORK_TENTH_1000));
    assert!(work(tenth, &s, WORK_TENTH_1000).is_ok(), "work of tenth over 1000 a: not bounded by {WORK_TENTH_1000}");
    assert_eq!(groups(tenth, 0, &s).as_deref(), Some(&[(0, 1021), (0, 100), (1000, 1000), (1000, 1021), (1010, 1011)][..]));
}

mod deep_nesting {
    //! Deeply nested regular expressions (REGCOMP-DEEP-NESTING, AQOURS-SMOKE F2): the parser, the
    //! tree passes and the compiler keep their work on heap stacks, so nesting depth is bounded by
    //! memory (the process's limits; regcomp has no program-size cap of its own, D-14.8 as amended),
    //! never by the native stack. The expected results
    //! are glibc 2.39's, probed on the main thread (ERE, C locale) for depths 255 to 10,000; 100,000
    //! shows that memory is the only bound and is checked on libniji alone.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic, missing_docs)]

    use niji::locale::Locale;
    use niji::pattern::regex::{self, cflags, Match, Options, Program, ReError, Window};

    const DEPTHS: [usize; 5] = [255, 256, 1000, 10_000, 100_000];

    fn nested(open: &str, mid: &str, close: &str, n: usize) -> Vec<u8> {
        format!("{}{mid}{}", open.repeat(n), close.repeat(n)).into_bytes()
    }

    fn comp(pat: &[u8], cf: i32) -> Result<Program, ReError> {
        regex::compile(pat, regex::regcomp_syntax(cf), &Locale::C)
    }

    fn search(prog: &Program, subject: &str, subexpressions: bool) -> Option<Match> {
        let s = subject.as_bytes();
        let w = Window { first: 0, last: s.len(), backward: false };
        regex::exec(prog, &Locale::C, s, w, &Options { budget: 1 << 30, ..Options::default() }, subexpressions).unwrap()
    }

    /// `n` nested groups around `a` (ERE and BRE) and `n` nested alternations around `b`: each
    /// compiles, and the match and every subexpression are the character's span. Subexpressions are
    /// asked for up to 1,000 levels: the search's work grows with groups times states, which is the
    /// matcher's cost and not what this file proves (several seconds at 10,000 groups).
    fn groups_and_alternations(n: usize) {
        let subs = n <= 1000;
        for (pat, cf, subject) in [
            (nested("(", "a", ")", n), cflags::EXTENDED, "xay"),
            (nested(r"\(", "a", r"\)", n), 0, "xay"),
            (nested("(a|", "b", ")", n), cflags::EXTENDED, "xby"),
        ] {
            let prog = comp(&pat, cf).unwrap_or_else(|e| panic!("depth {n} cflags {cf}: {e:?}"));
            assert_eq!(prog.nsub(), n, "depth {n}");
            let m = search(&prog, subject, subs).unwrap_or_else(|| panic!("depth {n}: no match"));
            assert_eq!((m.start, m.end), (1, 2), "depth {n}");
            if subs {
                assert_eq!(m.groups.len(), n, "depth {n}");
                assert!(m.groups.iter().all(|&g| g == (1, 2)), "depth {n}");
            }
        }
        // A nested concatenation that never matches.
        let prog = comp(&nested("(x", "a", ")", n), cflags::EXTENDED).unwrap();
        assert!(search(&prog, "zzxxxxxxxxa", false).is_none(), "depth {n}");
    }

    #[test]
    fn deep_groups_and_alternations_compile_and_match() {
        // Clauses: s14_9_c_1_1, s14_9_c_1_2 (AQOURS-SMOKE F2 reproducer depths, then 10x and 100x).
        for n in DEPTHS {
            groups_and_alternations(n);
        }
    }

    /// Nested repetitions `((a)*)*...`: each one deepens the repetition scopes, so the program grows
    /// with the square of the depth. There is no size cap: memory is the bound (`REG_ESPACE` when
    /// it cannot be had), and a program whose matcher states cannot be numbered in 32 bits is
    /// `REG_ESPACE` as well (found while it is built), never a failure of the stack.
    fn nested_repetitions(n: usize) -> Result<(), ReError> {
        let prog = comp(&nested("(", "a", ")*", n), cflags::EXTENDED)?;
        let m = search(&prog, "xay", false).unwrap();
        assert_eq!((m.start, m.end), (0, 0), "depth {n}");
        Ok(())
    }

    /// The depth sweep (REGCOMP-FALLIBLE-ALLOC, spec/behaviour/regex-nesting-depth.md): `((a)*)*`
    /// and `((a*)*)*` of n levels (n^2 + 3n + 2 and n^2 + 4n + 3 matcher states) compile at 1446 and
    /// 1447 (the last depth inside, and the first past, the 2^21-state cap regcomp had) and at 3000
    /// (which glibc 2.39 compiles; about 9 million states): no pattern is refused for its size alone.
    #[test]
    fn nested_repetitions_compile_without_a_size_cap() {
        // Trace: s14_9_c_1_1, s14_9_c_1_2 (regcomp's REG_ESPACE only when memory runs out), D-14.8
        // as amended (no fixed program-size cap; the process's limits are the bound).
        for mid in ["a", "a*"] {
            for n in [1446, 1447] {
                let r = comp(&nested("(", mid, ")*", n), cflags::EXTENDED);
                assert!(r.is_ok(), "(({mid})*)* depth {n}: {:?}", r.err());
            }
        }
        // The reference's depths, compiled and searched: the empty match at the start.
        assert_eq!(nested_repetitions(1000), Ok(()));
        assert_eq!(nested_repetitions(3000), Ok(()));
    }

    #[test]
    fn deep_nesting_runs_on_a_small_stack() {
        // Trace: no spec clause (resource bound of the implementation: nesting depth costs heap, not
        // native stack; REGCOMP-DEEP-NESTING).
        let t = std::thread::Builder::new().stack_size(64 << 10).spawn(|| {
            groups_and_alternations(100_000);
            assert_eq!(nested_repetitions(256), Ok(()));
            // About 10^10 states: more than 32-bit node ids can number, so REG_ESPACE, found while
            // the instructions are emitted (about 65,000 levels in), before the tables are built.
            assert_eq!(nested_repetitions(100_000), Err(ReError::ESpace));
        });
        t.unwrap().join().unwrap();
    }

    #[test]
    fn nullable_facts_follow_the_leaves() {
        // Trace: no spec clause (the arena's facts: whether a node can match the empty string is
        // computed as the parser adds it, from its children's; the pattern's `can_be_null` is the
        // root's). Empty alternatives, assertions and back-references can match the empty string;
        // the cases have no hidden groups, so the facts are the parser's, never recomputed.
        for (pat, cf, want) in [
            ("a|", cflags::EXTENDED, true),
            ("|a", cflags::EXTENDED, true),
            ("a||b", cflags::EXTENDED, true),
            ("^$", cflags::EXTENDED, true),
            ("\\<\\>", cflags::EXTENDED, true),
            ("x*", cflags::EXTENDED, true),
            (r"\(a*\)\1", 0, true),
            ("a", cflags::EXTENDED, false),
            ("ab|cd", cflags::EXTENDED, false),
            ("a|b^", cflags::EXTENDED, false),
            (r"\(a\)\1", 0, false),
        ] {
            assert_eq!(comp(pat.as_bytes(), cf).unwrap().can_be_null(), want, "{pat}");
        }
    }
}
