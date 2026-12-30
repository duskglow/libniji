//! The built-in multi-byte codecs over their whole code space (spec §6.4; issue #6: they work
//! with libniji's packages alone): `tests/oracle/iconv_codespace.c` built against the host C
//! library and statically against libniji's products; the outputs must be identical line by line.
//! The program decodes every byte sequence (growing it while the input is incomplete), decodes
//! each invalid one again with `//IGNORE`, and encodes every code point plainly, with
//! `//TRANSLIT` and with `//IGNORE`. Needs the products (`cargo xtask so`) and a C compiler; a
//! host whose C library cannot open a charset is said so and that charset is skipped.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]
#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;

#[path = "../../../core/tests/support/oracle.rs"]
mod oracle;
use oracle::root;

use std::path::Path;
use std::process::Command;

/// The built-in multi-byte codecs (`crates/core/src/iconv/jis.rs`, `cjk.rs`).
const CHARSETS: [&str; 8] = ["EUC-JP", "SHIFT_JIS", "BIG5", "EUC-KR", "CP949", "CP932", "CP936", "GB18030"];

/// Charsets whose sequences longer than two bytes are compared as one hash per two-byte prefix
/// (the oracle's `-c`): GB18030's four-byte area is 165 million lines.
const COMPACT: [&str; 1] = ["GB18030"];

/// Blocks of 256 code points whose `//TRANSLIT` hash (`BT`) differs by decision, per charset:
/// the built-in `C` locale's transliteration is derived from the UCD, not the reference library's
/// table (D-6.9; e.g. U+00AD, U+00B2, U+00B5, U+2014). A `BT` difference in any other block fails;
/// a listed block that stops differing is only noted (the transliteration may improve).
const TRANSLIT_BLOCKS: [(&str, &[u32]); 7] = [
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
        "SHIFT_JIS",
        &[
            0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x1D, 0x20, 0x21, 0x22, 0x24, 0x25, 0x2A, 0x2C, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0xA6, 0xA7, 0xFB, 0xFE, 0xFF, 0x107, 0x1D4,
            0x1D6, 0x1D7, 0x1E0, 0x1F1, 0x1F2, 0x1FB,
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

/// The shards, one test each (sharding keeps the nextest run's wall time bounded): each a list
/// of (charset, part, parts), the oracle's `-s part/parts` (the sequences whose first byte is `part` modulo `parts`
/// and the blocks of 256 code points likewise). GB18030 takes nearly all the time (its four-byte area), so its parts
/// are the shards; the other seven together take about a second.
const SHARDS: [&[(&str, u32, u32)]; 5] = [
    &[("EUC-JP", 0, 1), ("SHIFT_JIS", 0, 1), ("BIG5", 0, 1), ("EUC-KR", 0, 1), ("CP949", 0, 1), ("CP932", 0, 1), ("CP936", 0, 1)],
    &[("GB18030", 0, 4)],
    &[("GB18030", 1, 4)],
    &[("GB18030", 2, 4)],
    &[("GB18030", 3, 4)],
];

/// Asserts that the shards hold every charset of [`CHARSETS`], each as parts `0..K` of one `K`, each part once, and
/// nothing else: the union of the shards is the whole list.
fn assert_cover() {
    let units: Vec<(&str, u32, u32)> = SHARDS.concat();
    for cs in CHARSETS {
        let mut parts: Vec<(u32, u32)> = units.iter().filter(|u| u.0 == cs).map(|u| (u.1, u.2)).collect();
        parts.sort_unstable();
        let k = parts.first().map_or(0, |p| p.1);
        assert!(k > 0 && parts == (0..k).map(|i| (i, k)).collect::<Vec<_>>(), "{cs}: the shards hold the parts {parts:?}, not 0..K of one K");
    }
    assert!(units.iter().all(|u| CHARSETS.contains(&u.0)), "a shard names a charset outside CHARSETS: {units:?}");
}

/// Asserts that the oracle's output `text` for part `part` of `parts` covers exactly that part: the first bytes of its
/// sequence lines (D, I, T, P, G, H) are the bytes equal to `part` modulo `parts`, every one of them, and its BT lines
/// the blocks likewise. Over the parts the first bytes and the blocks are then each covered once.
fn assert_part(cs: &str, text: &str, part: u32, parts: u32) {
    let (mut leads, mut blocks) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for l in text.lines() {
        let mut f = l.split(' ');
        match (f.next(), f.next()) {
            (Some("D" | "I" | "T" | "P" | "G" | "H"), Some(seq)) => {
                leads.insert(u32::from_str_radix(&seq[..2], 16).unwrap());
            }
            (Some("BT"), Some(block)) => {
                blocks.insert(u32::from_str_radix(block, 16).unwrap());
            }
            _ => {}
        }
    }
    let mine = |n: u32| (0..n).filter(|v| v % parts == part).collect::<std::collections::BTreeSet<u32>>();
    assert!(leads == mine(0x100) && blocks == mine(0x1100), "{cs} part {part}/{parts}: the output covers {} first bytes and {} blocks, not its part", leads.len(), blocks.len());
}

/// Shard `shard` of [`SHARDS`]: its charsets (or parts of one) over their whole code space.
fn codespace(shard: usize, of: usize) {
    assert_eq!(of, SHARDS.len(), "one test per shard of SHARDS");
    assert_cover();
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
    for &(cs, part, parts) in SHARDS[shard] {
        let run = |exe: &Path| -> String {
            let split = (parts > 1).then(|| ["-s".to_string(), format!("{part}/{parts}")]);
            let o = Command::new(exe).args(COMPACT.contains(&cs).then_some("-c")).args(split.iter().flatten()).arg(cs).env_clear().output().unwrap();
            assert!(o.status.success(), "{} {cs} failed: {:?}", exe.display(), o.status);
            String::from_utf8_lossy(&o.stdout).into_owned()
        };
        let want = run(&host);
        if want.starts_with(&format!("charset {cs}: cannot open")) {
            skip_note::skipped(&format!("skipped {cs}: the host C library cannot open it"));
            continue;
        }
        assert_part(cs, &want, part, parts);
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
    eprintln!("{compared} of {} charsets (or parts) of shard {shard} compared over their code space", SHARDS[shard].len());
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_0() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(0, 5);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_1() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(1, 5);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_2() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(2, 5);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_3() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(3, 5);
}

#[test]
fn builtin_codecs_equal_the_reference_over_their_code_space_shard_4() {
    // Clauses: s6_4_c_1, s6_4_c_1_1, s6_4_c_1_2, s6_4_c_2, s6_4_f_2_2, s6_4_f_2_3, s6_4_f_3.
    codespace(4, 5);
}
