//! The built-in multi-byte codecs over their whole code space (spec §6.4; issue #6: they work
//! with libniji's packages alone): `tests/oracle/iconv_codespace.c` built against the host C
//! library and statically against libniji's products; the outputs must be identical line by line.
//! The program decodes every byte sequence (growing it while the input is incomplete), decodes
//! each invalid one again with `//IGNORE`, and encodes every code point plainly, with
//! `//TRANSLIT` and with `//IGNORE`. Needs the products (`cargo xtask so`) and a C compiler; a
//! host whose C library cannot open a charset is said so and that charset is skipped.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]
#[path = "support/skip_note.rs"]
mod skip_note;

#[path = "support/oracle.rs"]
mod oracle;
use oracle::root;

use std::path::Path;
use std::process::Command;

/// The built-in multi-byte codecs (`crates/core/src/iconv/jis.rs`, `cjk.rs`).
const CHARSETS: [&str; 7] = ["EUC-JP", "BIG5", "EUC-KR", "CP949", "CP932", "CP936", "GB18030"];

/// Charsets whose sequences longer than two bytes are compared as one hash per two-byte prefix
/// (the oracle's `-c`): GB18030's four-byte area is 165 million lines.
const COMPACT: [&str; 1] = ["GB18030"];

/// Blocks of 256 code points whose `//TRANSLIT` hash (`BT`) differs by decision, per charset:
/// the built-in `C` locale's transliteration is derived from the UCD, not the reference library's
/// table (D-6.9; e.g. U+00AD, U+00B2, U+00B5, U+2014). A `BT` difference in any other block fails;
/// a listed block that stops differing is only noted (the transliteration may improve).
const TRANSLIT_BLOCKS: [(&str, &[u32]); 6] = [
    (
        "CP949",
        &[
            0x0, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA6, 0xA7, 0xFB, 0xFE, 0xFF, 0x107, 0x1D4,
            0x1D6, 0x1D7, 0x1E0, 0x1F1, 0x1F2, 0x1FB,
        ],
    ),
    (
        "EUC-JP",
        &[
            0x0, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA6, 0xA7, 0xFB, 0xFE, 0xFF,
            0x107, 0x1D4, 0x1D6, 0x1D7, 0x1E0, 0x1F1, 0x1F2, 0x1FB,
        ],
    ),
    (
        "BIG5",
        &[
            0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA7, 0xFB, 0xFE, 0xFF, 0x107, 0x1D4, 0x1D6, 0x1D7,
            0x1F1, 0x1F2, 0x1FB,
        ],
    ),
    (
        "EUC-KR",
        &[
            0x0, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA6, 0xA7, 0xFB, 0xFE, 0xFF, 0x107, 0x1D4,
            0x1D6, 0x1D7, 0x1E0, 0x1F1, 0x1F2, 0x1FB,
        ],
    ),
    (
        "CP932",
        &[
            0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA6, 0xA7, 0xFB, 0xFE, 0xFF, 0x107, 0x1D4,
            0x1D6, 0x1D7, 0x1E0, 0x1F1, 0x1F2, 0x1FB,
        ],
    ),
    (
        "CP936",
        &[
            0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA6, 0xA7, 0xFB, 0xFE, 0xFF, 0x107, 0x1D4,
            0x1D6, 0x1D7, 0x1E0, 0x1F1, 0x1F2, 0x1FB,
        ],
    ),
];

/// Whether line `w` is a `//TRANSLIT` block hash of `cs` that may differ (D-6.9).
/// Sequences whose result libniji's own unit test fixes instead of this comparison (charset, the
/// sequence's hex): CP949's A2E8 is a pair CP949.TXT does not assign, invalid with nothing consumed
/// (`crates/core/src/iconv/cjk.rs`, `cp949_cells_and_unassigned_pair`).
const OWN_TEST: [(&str, &str); 1] = [("CP949", "A2E8")];

/// Whether the reference line `w` is an I or G line of an [`OWN_TEST`] sequence.
fn own_test(cs: &str, w: &str) -> bool {
    let mut f = w.split(' ');
    matches!(f.next(), Some("I" | "G")) && f.next().is_some_and(|seq| OWN_TEST.contains(&(cs, seq)))
}

fn recorded(cs: &str, w: &str) -> bool {
    let Some(block) = w.strip_prefix("BT ").and_then(|r| r.split(' ').next()).and_then(|b| u32::from_str_radix(b, 16).ok()) else { return false };
    TRANSLIT_BLOCKS.iter().any(|(c, blocks)| *c == cs && blocks.contains(&block))
}

fn build(out: &Path, niji: bool) -> bool {
    oracle::build_pair("crates/core/tests/oracle/iconv_codespace.c").build(out, niji)
}

/// The shards of [`CHARSETS`], one test each: shard `i` compares `CHARSETS[SHARDS[i]]` (NEXTEST-TAIL-SHARD: the
/// whole list in one test set the nextest run's wall).
const SHARDS: [std::ops::Range<usize>; 7] = [0..1, 1..2, 2..3, 3..4, 4..5, 5..6, 6..7];

/// Asserts that `shards` cut `0..len` into non-empty ranges, each following the one before: every
/// item of the list is in exactly one shard, and the union of the shards is the whole list.
fn assert_cover(shards: &[std::ops::Range<usize>], len: usize) {
    let joined = shards.windows(2).all(|w| w[0].end == w[1].start) && shards.iter().all(|r| r.start < r.end);
    assert!(
        joined && shards.first().is_some_and(|r| r.start == 0) && shards.last().is_some_and(|r| r.end == len),
        "the shards {shards:?} do not cover the list 0..{len} exactly once"
    );
}

/// Shard `shard` of [`SHARDS`]: its charsets over their whole code space.
fn codespace(shard: usize, of: usize) {
    assert_eq!(of, SHARDS.len(), "one test per shard of SHARDS");
    assert_cover(&SHARDS, CHARSETS.len());
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler");
        return;
    }
    let dir = r.join("target/test-oracles");
    std::fs::create_dir_all(&dir).unwrap();
    let (host, ours) = (dir.join("iconv_codespace_host"), dir.join("iconv_codespace_niji"));
    assert!(build(&host, false), "iconv_codespace.c does not build against the host C library");
    assert!(build(&ours, true), "iconv_codespace.c does not link against the products");
    let mut compared = 0;
    for &cs in &CHARSETS[SHARDS[shard].clone()] {
        let run = |exe: &Path| -> String {
            let o = Command::new(exe).args(COMPACT.contains(&cs).then_some("-c")).arg(cs).env_clear().output().unwrap();
            assert!(o.status.success(), "{} {cs} failed: {:?}", exe.display(), o.status);
            String::from_utf8_lossy(&o.stdout).into_owned()
        };
        let want = run(&host);
        if want.starts_with(&format!("charset {cs}: cannot open")) {
            skip_note::skipped(&format!("skipped {cs}: the host C library cannot open it"));
            continue;
        }
        let got = run(&ours);
        let (mut diffs, mut same) = (0, 0);
        for (k, (w, g)) in want.lines().zip(got.lines()).enumerate() {
            if own_test(cs, w) {
                continue;
            }
            if recorded(cs, w) {
                same += usize::from(w == g);
                continue;
            }
            if w != g {
                diffs += 1;
                if diffs <= 40 {
                    eprintln!("{cs} line {}:\n  reference {w}\n  niji      {g}", k + 1);
                }
            }
        }
        assert_eq!(want.lines().count(), got.lines().count(), "{cs}: line counts differ");
        assert_eq!(diffs, 0, "{cs}: lines that differ from the reference");
        if same > 0 {
            eprintln!("{cs}: {same} recorded //TRANSLIT blocks no longer differ (D-6.9); the list can shrink");
        }
        compared += 1;
    }
    eprintln!("{compared} of {} charsets of shard {shard} compared over their whole code space", SHARDS[shard].len());
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_0() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(0, 7);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_1() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(1, 7);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_2() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(2, 7);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_3() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(3, 7);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_4() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(4, 7);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_5() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(5, 7);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_6() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(6, 7);
}
