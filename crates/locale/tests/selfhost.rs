//! Self-hosted `localedef` (`niji_locale::compile_output`) tests for `LC_COLLATE` and `LC_CTYPE`
//! read directly by `niji::locale`: verifies weight-byte invariants, fast-path activation, sort
//! key compactness, and `Table3::runs_equal` without depending on an external host `localedef`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

use std::fmt::Write as _;
use std::path::Path;
use std::sync::OnceLock;

use niji::locale::collate::{self, Collate, Collation};
use niji::locale::ctype::CtypeFile;
use niji::locale::file::Category;
use niji::locale::table3::Table3;
use niji_locale::{Files, Kind, TryVec};

mod items;
use items::Items;

/// Maximum packed sort-key size across all Unicode scalar values (matching `collate_root.rs`).
const ORDER_KEY_BYTES: usize = 16 << 20;

fn utf8_charmap() -> &'static [u8] {
    static UTF8: OnceLock<Vec<u8>> = OnceLock::new();
    UTF8.get_or_init(|| {
        let &(name, codec) = niji_charmaps::CHARSETS.iter().find(|c| c.0 == "UTF-8").expect("UTF-8 charmap");
        niji_charmaps::charmap(name, codec).into_bytes()
    })
}

struct MemLocale(Vec<u8>);

impl Files for MemLocale {
    fn read(&mut self, kind: Kind, name: &[u8]) -> niji_locale::Result<TryVec<u8>> {
        match kind {
            Kind::Locale => TryVec::from_slice(&self.0).map_err(Into::into),
            Kind::Charmap if name == b"UTF-8" => TryVec::from_slice(utf8_charmap()).map_err(Into::into),
            Kind::Charmap => Err(niji_locale::Error::missing("no charmap")),
        }
    }
}

fn compile_root_collate() -> &'static [u8] {
    static ROOT: OnceLock<Vec<u8>> = OnceLock::new();
    ROOT.get_or_init(|| {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let src = niji_collate_root::source(&repo).expect("root collation source");
        let out = niji_locale::compile_output(b"root", b"UTF-8", &mut MemLocale(src.into_bytes())).expect("compiling root");
        assert!(out.errors.is_empty(), "root collation errors: {:?}", out.errors.first());
        out.files[3].as_ref().expect("LC_COLLATE").as_slice().to_vec()
    })
}

/// Every encoded weight byte in `WEIGHTMB` (item 3) must be `>= 2` (never `0x00` or `0x01`).
fn assert_no_forbidden_weight_bytes(cat: Category) {
    let nrules = cat.word(0) as usize;
    assert!(nrules > 0, "expected rules collation");
    let wmb = cat.item(3);
    let mut pos = 0usize;
    let mut records = 0usize;
    while pos < wmb.len() {
        // Item 4 (`EXTRAMB`) is 4-byte aligned, so `WEIGHTMB` ends with 0..=3 zero pad bytes.
        if wmb.len() - pos < nrules.min(4) && wmb[pos..].iter().all(|&b| b == 0) {
            break;
        }
        for level in 0..nrules {
            assert!(pos < wmb.len(), "truncated WEIGHTMB at level {level}");
            let len = usize::from(wmb[pos]);
            pos += 1;
            assert!(pos + len <= wmb.len(), "truncated WEIGHTMB payload at level {level}");
            let bytes = &wmb[pos..pos + len];
            pos += len;
            assert!(
                bytes.iter().all(|&b| b >= 2),
                "forbidden weight byte (0x00 or 0x01) in WEIGHTMB at level {level}: {bytes:02x?}"
            );
        }
        records += 1;
    }
    assert!(records > 0, "expected at least one WEIGHTMB record");
}

fn stream(s: &[u8]) -> impl FnMut() -> u8 + '_ {
    let mut i = 0;
    move || {
        let x = s.get(i).copied().unwrap_or(0);
        i += 1;
        x
    }
}

/// Clauses: s4_4_c_0, s4_3_g_0, s31_8_c_1 (D-31.20, D-4.37): libniji's compiled root collation
/// emits zero `0x00`/`0x01` weight bytes, activates `decide_first` and `compare_stream`, and
/// matches `collate::key` on file-name and digit pairs without mid-weight separator truncation.
#[test]
fn compiled_root_collation_has_no_separator_bytes_and_fast_paths_work() {
    let bytes = compile_root_collate();
    let cat = Category::parse(bytes).expect("valid LC_COLLATE");
    assert_no_forbidden_weight_bytes(cat);
    let Some(Collation::Rules(c)) = Collate::parse(cat) else { panic!("root has rules") };

    // Warm the ASCII slot via the general path.
    let order = |x: &[u8], y: &[u8]| collate::key(&c, x).cmp(collate::key(&c, y));
    assert_eq!(collate::compare(&c, b"some_file_name.h".as_slice(), b"some_file_name.c".as_slice()), order(b"some_file_name.h", b"some_file_name.c"));

    // Plain differing ASCII pairs must be decided directly by `decide_first` and `compare_stream`.
    for (x, y) in [
        (&b"some_file_name.h"[..], &b"some_file_name.c"[..]),
        (b"abc", b"abd"),
        (b"x1", b"x2"),
        (b"Makefile", b"README"),
    ] {
        let n = x.iter().zip(y).take_while(|(p, q)| p == q).count();
        let want = order(x, y);
        assert_eq!(collate::decide_first(&c, &x[..n], x[n], y[n]), Some(want), "decide_first {x:?} vs {y:?}");
        assert_eq!(collate::compare_stream(&c, &x[..n], stream(&x[n..]), stream(&y[n..])), Some(want), "compare_stream {x:?} vs {y:?}");
    }

    // Punctuation-ignored and `l`-contraction pairs must be decided by `compare_stream` and never
    // have their level-1 keys truncated by a `0x01` weight byte.
    for (x, y) in [
        (&b"data_2.csv"[..], &b"data10.csv"[..]),
        (b"ls", b"lexer.l"),
        (b"lla", b"llz"),
        (b"Lz", b"lya"),
    ] {
        let want = order(x, y);
        assert_eq!(collate::compare_stream(&c, b"", stream(x), stream(y)), Some(want), "compare_stream {x:?} vs {y:?}");
        let first = |s: &[u8]| collate::key(&c, s).take_while(|&u| u != 1).collect::<Vec<u32>>();
        assert_ne!(first(x), first(y), "level-1 key truncated for {x:?} vs {y:?}");
    }

    // Equal first levels (case or ignored punctuation) must defer to later levels.
    for (x, y) in [(&b"abc"[..], &b"ABC"[..]), (b"a-b", b"ab")] {
        let n = x.iter().zip(y).take_while(|(p, q)| p == q).count();
        assert_eq!(collate::decide_first(&c, &x[..n], x[n], y[n]), None, "tie {x:?} vs {y:?}");
        assert_eq!(collate::compare_stream(&c, b"", stream(x), stream(y)), None, "tie stream {x:?} vs {y:?}");
        assert_eq!(collate::compare(&c, x, y), order(x, y), "tie compare {x:?} vs {y:?}");
    }
}

/// no spec clause (D-31.32, D-31.20): packed `strxfrm` sort keys for all Unicode scalar values
/// under libniji's compiled root collation stay well under `ORDER_KEY_BYTES` (16 MiB).
#[test]
fn compiled_root_collation_packed_keys_stay_under_order_key_bytes() {
    let cat = Category::parse(compile_root_collate()).expect("valid LC_COLLATE");
    let Some(Collation::Rules(c)) = Collate::parse(cat) else { panic!("root has rules") };
    let mut total = 0usize;
    let (mut buf, mut utf8) = ([0u8; 256], [0u8; 4]);
    for cp in 1u32..0x11_0000 {
        let Some(ch) = char::from_u32(cp) else { continue };
        let n = collate::key_bytes(&c, ch.encode_utf8(&mut utf8).as_bytes(), &mut buf).expect("key_bytes");
        total += n;
        assert!(total <= ORDER_KEY_BYTES, "packed sort keys exceeded {ORDER_KEY_BYTES} bytes at {ch:?}");
    }
    let undef_len = collate::key_bytes(&c, '\u{E685C}'.encode_utf8(&mut utf8).as_bytes(), &mut buf).expect("key_bytes");
    assert!(undef_len <= 11, "unassigned U+E685C key bloated to {undef_len} bytes");
}

/// Clauses: s4_4_c_0, s4_3_g_0, s31_8_c_1 (D-31.20, D-4.37): a `forward,position` collation with
/// over 65,000 weights (entering the 3-byte code regime, like `en_US.UTF-8`) keeps `UNDEFINED`
/// and ASCII compact (11-byte key for unassigned 4-byte `U+E685C`, zero `0x01` weight bytes) and
/// activates `decide_first` and `compare_stream` for ASCII pairs.
#[test]
fn compiled_large_position_collation_stays_compact_and_decides_ascii() {
    let mut src = String::from("comment_char %\nescape_char /\nLC_COLLATE\n");
    src.push_str("collating-symbol <S-BASE>\ncollating-symbol <T-LOWER>\ncollating-symbol <T-UPPER>\n");
    src.push_str("order_start forward;forward;forward;forward,position\n");
    src.push_str("<S-BASE>\n<T-LOWER>\n<T-UPPER>\n");
    src.push_str("UNDEFINED IGNORE;IGNORE;IGNORE\n");
    // Controls and punctuation ignored at levels 1-3 (like en_US shifted weighting).
    for b in (1u8..0x80).filter(|b| !b.is_ascii_alphanumeric()) {
        let _ = writeln!(src, "<U{b:04X}> IGNORE;IGNORE;IGNORE;<U{b:04X}>");
    }
    for b in b'0'..=b'9' {
        let _ = writeln!(src, "<U{b:04X}> <U{b:04X}>;<S-BASE>;<T-LOWER>;<U{b:04X}>");
    }
    for b in b'a'..=b'z' {
        let up = b.to_ascii_uppercase();
        let _ = writeln!(src, "<U{b:04X}> <U{b:04X}>;<S-BASE>;<T-LOWER>;<U{b:04X}>");
        let _ = writeln!(src, "<U{up:04X}> <U{b:04X}>;<S-BASE>;<T-UPPER>;<U{up:04X}>");
    }
    // 66,048 extra distinct weights (> 254^2) so both level 1 and level 4 enter the 3-byte regime.
    src.push_str("<U0100> <U0100>;<S-BASE>;<T-LOWER>;<U0100>\n");
    src.push_str(".. ..;<S-BASE>;<T-LOWER>;..\n");
    src.push_str("<UD7FF> <UD7FF>;<S-BASE>;<T-LOWER>;<UD7FF>\n");
    src.push_str("<UE000> <UE000>;<S-BASE>;<T-LOWER>;<UE000>\n");
    src.push_str(".. ..;<S-BASE>;<T-LOWER>;..\n");
    src.push_str("<U00010AFF> <U00010AFF>;<S-BASE>;<T-LOWER>;<U00010AFF>\n");
    src.push_str("order_end\nEND LC_COLLATE\n");

    let out = niji_locale::compile_output(b"large_pos", b"UTF-8", &mut MemLocale(src.into_bytes())).expect("compiling large_pos");
    assert!(out.errors.is_empty(), "large_pos errors: {:?}", out.errors.first());
    let bytes: &'static [u8] = Box::leak(out.files[3].as_ref().expect("LC_COLLATE").as_slice().to_vec().into_boxed_slice());
    let cat = Category::parse(bytes).expect("valid LC_COLLATE");
    assert_no_forbidden_weight_bytes(cat);
    let Some(Collation::Rules(c)) = Collate::parse(cat) else { panic!("large_pos has rules") };

    // Unassigned 4-byte code point: 3 level seps + 4 * (1 position sep + 1-byte UNDEFINED weight) = 11 bytes.
    let (mut buf, mut utf8) = ([0u8; 64], [0u8; 4]);
    let undef_len = collate::key_bytes(&c, '\u{E685C}'.encode_utf8(&mut utf8).as_bytes(), &mut buf).expect("key_bytes");
    assert_eq!(undef_len, 11, "U+E685C key must stay 11 bytes, got {undef_len}");

    let order = |x: &[u8], y: &[u8]| collate::key(&c, x).cmp(collate::key(&c, y));
    assert_eq!(collate::compare(&c, b"abc".as_slice(), b"abd".as_slice()), order(b"abc", b"abd"));
    for (x, y) in [(&b"some_file_name.h"[..], &b"some_file_name.c"[..]), (b"abc", b"abd"), (b"x1", b"x2")] {
        let n = x.iter().zip(y).take_while(|(p, q)| p == q).count();
        let want = order(x, y);
        assert_eq!(collate::decide_first(&c, &x[..n], x[n], y[n]), Some(want), "decide_first {x:?} vs {y:?}");
        assert_eq!(collate::compare_stream(&c, &x[..n], stream(&x[n..]), stream(&y[n..])), Some(want), "compare_stream {x:?} vs {y:?}");
    }
    assert_eq!(collate::compare_stream(&c, b"", stream(b"data_2.csv"), stream(b"data10.csv")), Some(order(b"data_2.csv", b"data10.csv")));
    let first = |s: &[u8]| collate::key(&c, s).take_while(|&u| u != 1).collect::<Vec<u32>>();
    assert_ne!(first(b"data_2.csv"), first(b"data10.csv"));
}

fn ctype_source(turkish_i: bool) -> String {
    let mut s = String::from("comment_char %\nescape_char /\nLC_CTYPE\n");
    s.push_str("upper <U0041>..<U005A>;<U00C0>..<U00D6>\n");
    s.push_str("lower <U0061>..<U007A>;<U00E0>..<U00F6>\n");
    s.push_str("alpha <U0041>..<U005A>;<U0061>..<U007A>;<U00C0>..<U00D6>;<U00E0>..<U00F6>\n");
    s.push_str("digit <U0030>..<U0039>\n");
    s.push_str("space <U0009>..<U000D>;<U0020>\n");
    s.push_str("cntrl <U0000>..<U001F>;<U007F>\n");
    s.push_str("punct <U0021>..<U002F>;<U003A>..<U0040>;<U005B>..<U0060>;<U007B>..<U007E>\n");
    s.push_str("graph <U0021>..<U007E>;<U00C0>..<U00D6>;<U00E0>..<U00F6>\n");
    s.push_str("print <U0020>..<U007E>;<U00C0>..<U00D6>;<U00E0>..<U00F6>\n");
    s.push_str("xdigit <U0030>..<U0039>;<U0041>..<U0046>;<U0061>..<U0066>\n");
    s.push_str("blank <U0009>;<U0020>\n");
    let mut upper = Vec::new();
    let mut lower = Vec::new();
    for b in b'a'..=b'z' {
        let up = if turkish_i && b == b'i' { 0x0130u32 } else { u32::from(b.to_ascii_uppercase()) };
        upper.push(format!("(<U{b:04X}>,<U{up:04X}>)"));
    }
    for b in b'A'..=b'Z' {
        let lo = if turkish_i && b == b'I' { 0x0131u32 } else { u32::from(b.to_ascii_lowercase()) };
        lower.push(format!("(<U{b:04X}>,<U{lo:04X}>)"));
    }
    for cp in 0x00E0u32..=0x00F6 {
        upper.push(format!("(<U{cp:04X}>,<U{:04X}>)", cp - 0x20));
        lower.push(format!("(<U{:04X}>,<U{cp:04X}>)", cp - 0x20));
    }
    let _ = writeln!(s, "toupper {}", upper.join(";"));
    let _ = writeln!(s, "tolower {}", lower.join(";"));
    s.push_str("END LC_CTYPE\n");
    s
}

/// Clauses: s5_3_c_0, s4_3_c_1, s31_8_c_1: libniji-compiled `LC_CTYPE` (whose 64-entry level-3
/// blocks leave `0..64` absent for `toupper`/`tolower`) passes `Table3::runs_equal` for ASCII
/// case maps in `en_US`, rejects single-entry mutations across `0..128`, and fails for `tr_TR`.
#[test]
fn compiled_en_us_ctype_passes_ascii_case_runs_equal() {
    let words = |upper: bool| -> Vec<u8> {
        (0..128u8)
            .flat_map(|b| {
                let m = if upper { b.to_ascii_uppercase() } else { b.to_ascii_lowercase() };
                (i32::from(m) - i32::from(b)).to_le_bytes()
            })
            .collect()
    };
    for (name, turkish_i, expect) in [("en_US", false, true), ("tr_TR", true, false)] {
        let out = niji_locale::compile_output(name.as_bytes(), b"UTF-8", &mut MemLocale(ctype_source(turkish_i).into_bytes())).expect("compiling ctype");
        assert!(out.errors.is_empty(), "{name}: {:?}", out.errors.first());
        let bytes: &'static [u8] = Box::leak(out.files[0].as_ref().expect("LC_CTYPE").as_slice().to_vec().into_boxed_slice());
        let f = CtypeFile::parse(Category::parse(bytes).expect("valid LC_CTYPE")).expect("parsed CtypeFile");
        assert_eq!(f.ascii_case(), expect, "{name}: ascii_case()");
        for (k, upper) in [(0usize, true), (1, false)] {
            let t = Table3::parse(f.map_table(k)).expect("map Table3");
            let want = words(upper);
            assert_eq!(t.runs_equal(&want), expect, "{name}: map {k}");
            if expect {
                for at in 0..128 {
                    let mut bad = want.clone();
                    bad[4 * at] ^= 1;
                    assert!(!t.runs_equal(&bad), "{name}: map {k}: entry {at} not checked");
                }
            }
        }
    }
}
