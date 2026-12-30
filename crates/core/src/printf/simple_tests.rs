#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::plan::{F_LEFT, NO_PREC, PLAN_CACHE_FMT, SIMPLE_MAX, same_short};
use super::render::float_text_general;
use crate::num::float::{Float, Format};
use crate::num::format::{self as nf, Case, Style};
use super::*;

extern crate std;
use std::vec::Vec;

/// Strings at "addresses" 1, 2, 3.
const TEXTS: [&[u8]; 3] = [b"", b"abc", b"a longer string"];

struct TestEnv;

impl Env for TestEnv {
    fn text(&self, addr: usize, max: Option<usize>) -> &[u8] {
        let t = TEXTS[addr - 1];
        &t[..max.unwrap_or(t.len()).min(t.len())]
    }
    fn wide(&self, _: usize, _: Option<usize>) -> &[i32] {
        &[]
    }
    fn store_count(&mut self, _: usize, _: Len, _: usize) {}
    fn error_text(&mut self, _: &mut ErrorText) -> Result<()> {
        Ok(())
    }
    fn radix(&self) -> &[u8] {
        b"."
    }
    fn thousands(&self) -> &[u8] {
        b""
    }
    fn grouping(&self) -> &[u8] {
        b""
    }
    fn digit(&self, _: u8) -> &[u8] {
        b"0"
    }
    fn encode(&self, wc: u32, out: &mut [u8; 16]) -> Option<usize> {
        out[0] = u8::try_from(wc).ok()?;
        Some(1)
    }
    fn decode(&self, text: &[u8]) -> Option<(u32, usize)> {
        text.first().map(|&b| (u32::from(b), 1))
    }
    fn rounding(&self) -> Rounding {
        Rounding::Nearest
    }
}

impl Out<u8> for Vec<u8> {
    fn put(&mut self, s: &[u8]) {
        self.extend_from_slice(s);
    }
}

struct TestVa<F, D>(F, D);

impl<F: FnMut() -> u64, D: FnMut() -> u64> VaArgs for TestVa<F, D> {
    fn int(&mut self) -> u64 {
        (self.0)()
    }
    fn double(&mut self) -> u64 {
        (self.1)()
    }
    fn long_double(&mut self) -> u128 {
        unreachable!()
    }
}

struct RoomBuf {
    buf: Vec<u8>,
    cap: usize,
}

impl Out<u8> for RoomBuf {
    fn put(&mut self, s: &[u8]) {
        let take = s.len().min(self.cap.saturating_sub(self.buf.len()));
        self.buf.extend_from_slice(&s[..take]);
    }
    fn room(&mut self, n: usize) -> Option<&mut [u8]> {
        let start = self.buf.len();
        if start.checked_add(n)? > self.cap {
            return None;
        }
        self.buf.resize(start + n, 0);
        Some(&mut self.buf[start..start + n])
    }
}

/// The direct `float_text` equals the general (scratch-buffer) one for every style, case,
/// precision, `#`/`+`/space/group/i18n flag and value class.
#[test]
fn direct_float_text_equals_the_general_one() {
    use crate::num::float::Format;
    let env = TestEnv;
    let mut vals: Vec<(u64, Format)> = Vec::new();
    for v in [0.0f64, -0.0, 1.0, -1.0, 0.1, 2.5, 3.14159e-7, 123456.789, 1e300, 5e-324, 1.7976931348623157e308, 9.9999995, 999999.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, -f64::NAN] {
        vals.push((v.to_bits(), Format::F64));
    }
    let mut n = 0usize;
    for (bits, fmt) in vals {
        let x = Float::unpack(u128::from(bits), fmt);
        for style in [Style::Exp, Style::Fixed, Style::General, Style::Hex] {
            for case in [Case::Lower, Case::Upper] {
                for precision in [None, Some(0), Some(1), Some(6), Some(17), Some(40), Some(300)] {
                    for alternate in [false, true] {
                        for bits in 0..8u8 {
                            let flags = Flags { plus: bits & 1 != 0, space: bits & 2 != 0, group: bits & 4 != 0, ..Flags::default() };
                            let spec = nf::Spec { style, case, precision, alternate };
                            let a = float_text(&env, x, fmt, spec, flags).unwrap();
                            let b = float_text_general(&env, x, fmt, spec, flags).unwrap();
                            assert_eq!((&a.text[..], a.prefix, a.finite), (&b.text[..], b.prefix, b.finite), "{bits:#x} {style:?} {precision:?} {flags:?}");
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(n > 5000);
}

/// Every format of up to three tokens from the simple subset (and a few outside it, which
/// [`simple`] must refuse) renders alike through both paths, for integers of every edge and
/// for NULL and non-NULL strings.
#[test]
fn simple_formats_render_as_the_general_path_does() {
    let toks: [&[u8]; 41] = [
        b"ab", b"%%", b"%d", b"%5d", b"%-5d", b"%05d", b"%-05d", b"%ld", b"%i", b"%u", b"%x", b"%X", b"%08x", b"%lx", b"%lu", b"%s", b"%10s", b"%-10s", b"%05s", b"%c", b"%3c",
        b"%0c", b"%lld", b"%hhd", b"%hu", b"%zu", b"%jd", b"%td", b"%8llx", b"%hx", b"%12345d", b"%.2d", b"%*d", b"%ls", b"%Lf", b"%*s", b"%-*s", b"%0*d", b"%*lu",
        b"%*5d", b"%.*s",
    ];
    // `*` widths: zero, small, negative (left), -1, wide, and garbage above the `int`.
    let widths: [u64; 6] = [0, 3, 0xFFFF_FFFD, 0xFFFF_FFFF, 20, 0x1_0000_0005];
    let values: [u64; 9] = [0, 1, u64::MAX, 0xFFFF_FFFF_8000_0000, 0x7FFF_FFFF, 0x8000_0000, 255, 65, 0x1234_5678_9ABC_DEF0];
    let mut checked = 0usize;
    let mut formats: Vec<Vec<u8>> = std::vec![Vec::new()];
    let mut level = formats.clone();
    for _ in 0..3 {
        let mut next = Vec::new();
        for f in &level {
            for t in toks {
                let mut g = f.clone();
                g.extend_from_slice(t);
                next.push(g);
            }
        }
        formats.extend(next.iter().cloned());
        level = next;
    }
    for fmt in &formats {
        let plan = simple(fmt);
        let s = plan.is_some();
        let outside = [&b"%12345d"[..], b"%.2d", b"%*5d", b"%.*s", b"%ls", b"%Lf"].iter().any(|t| fmt.windows(t.len()).any(|w| w == *t));
        assert_eq!(s, !outside, "{}", std::string::String::from_utf8_lossy(fmt));
        // A format planned through its bounded slice, as the boundary plans a short one, plans alike (D-4.75).
        if let Some(b) = crate::bytes::Bounded::new(fmt.as_slice()) {
            let mut short = SimpleFormat::new();
            assert_eq!(simple_into(b.get(), &mut short), s, "{}", std::string::String::from_utf8_lossy(fmt));
            if let Some(p) = &plan {
                assert_eq!(std::format!("{short:?}"), std::format!("{p:?}"), "{}", std::string::String::from_utf8_lossy(fmt));
            }
        }
        if !s {
            continue;
        }
        for (k, &v0) in values.iter().enumerate() {
            let mut parsed = Parsed::new();
            parse_into(fmt, &mut Plain, &mut parsed).unwrap();
            // The arguments: integers from the table; for a %s, an address 0..=3.
            let mut seq: Vec<u64> = Vec::new();
            let mut j = k;
            for p in parsed.pieces.iter() {
                if let Piece::Conv(c) = p {
                    j += 1;
                    if matches!(c.width, Count::Arg(_)) {
                        seq.push(widths[j % widths.len()]);
                    }
                    seq.push(if c.letter == u32::from(b's') { v0.wrapping_add(u64::try_from(j).unwrap()) % 4 } else { values[j % values.len()] });
                }
            }
            let args: Vec<Arg> = seq.iter().map(|&v| Arg::Int(v)).collect();
            let mut general = Vec::new();
            let n1 = render(fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();
            let mut quick = Vec::new();
            let mut it = seq.iter().copied();
            // The instance the boundary picks for this plan.
            let plan = plan.as_ref().unwrap();
            let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
            let n2 = if plan.has_star() {
                render_simple::<false, true, _, _, _>(fmt, plan, &mut va, &mut TestEnv, &mut quick)
            } else {
                render_simple::<false, false, _, _, _>(fmt, plan, &mut va, &mut TestEnv, &mut quick)
            }
            .unwrap();
            assert_eq!((n2, &quick), (n1, &general), "{} with {seq:x?}", std::string::String::from_utf8_lossy(fmt));
            checked += 1;
        }
    }
    assert!(checked > 100_000, "{checked}");
}

/// Floating conversions of the simple subset render alike through both paths: every letter,
/// flag, width and precision, alone and among integers and strings, for values of every
/// class (zero, negative zero, subnormal, huge, ties, carries, infinities, NaNs), and
/// formats the subset must refuse stay refused.
#[test]
fn simple_floating_formats_render_as_the_general_path_does() {
    let values: [f64; 14] = [0.0, -0.0, 1.0, -2.5, 3.14159e-7, 0.5, 9.9999995, 123456.789, 1e300, 5e-324, 999999.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    let mut fmts: Vec<Vec<u8>> = Vec::new();
    for flags in ["", "-", "0", "+", " ", "#", "+0", "-+", "#0", "- #", "+ "] {
        for width in ["", "1", "12", "30"] {
            for prec in ["", ".", ".0", ".1", ".6", ".17", ".40", ".99"] {
                for letter in ["e", "E", "f", "F", "g", "G"] {
                    fmts.push(std::format!("%{flags}{width}{prec}{letter}").into_bytes());
                }
            }
        }
    }
    for f in ["a%e|%d|%.3f", "%s %g %x %5.1f", "%d%d%d%d%d%d%e%f %.2e", "%%%e%%", "%c%G"] {
        fmts.push(f.as_bytes().to_vec());
    }
    // `%n` never: the fortified rule on where the format lies is checked on the general path only.
    let refused: [&[u8]; 15] = [b"%.100f", b"%+d", b"% d", b"%#x", b"%.3d", b"%Lf", b"%lf", b"%a", b"%*.100f", b"%.*d", b"%*.*s", b"%n", b"x%hhn", b"%d%ln", b"%1$d"];
    // A conversion longer than a plan entry records.
    assert!(simple(&[&b"%"[..], &[b'-'; 300], b"d"].concat()).is_none());
    for f in refused {
        assert!(simple(f).is_none(), "{}", std::string::String::from_utf8_lossy(f));
    }
    let mut checked = 0usize;
    for fmt in &fmts {
        let plan = simple(fmt).unwrap();
        assert!(plan.has_float());
        let mut parsed = Parsed::new();
        parse_into(fmt, &mut Plain, &mut parsed).unwrap();
        for k in 0..values.len() {
            let mut args: Vec<Arg> = Vec::new();
            let mut seq: Vec<(bool, u64)> = Vec::new();
            for (j, p) in parsed.pieces.iter().filter(|p| matches!(p, Piece::Conv(_))).enumerate() {
                let Piece::Conv(c) = p else { continue };
                let letter = u8::try_from(c.letter).unwrap();
                if matches!(letter, b'e' | b'E' | b'f' | b'F' | b'g' | b'G') {
                    let bits = values[(k + j) % values.len()].to_bits();
                    args.push(Arg::Double(bits));
                    seq.push((true, bits));
                } else {
                    let v = if letter == b's' { 2 } else { 77 + u64::try_from(j).unwrap() };
                    args.push(Arg::Int(v));
                    seq.push((false, v));
                }
            }
            let mut general = Vec::new();
            let n1 = render(fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();
            let mut quick = Vec::new();
            let it = core::cell::RefCell::new(seq.iter().copied());
            let take = |want_double: bool| {
                let (d, v) = it.borrow_mut().next().unwrap();
                assert_eq!(d, want_double);
                v
            };
            let mut va = TestVa(|| take(false), || take(true));
            let n2 = render_simple::<true, true, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
            assert_eq!((n2, &quick), (n1, &general), "{}", std::string::String::from_utf8_lossy(fmt));
            checked += 1;
        }
    }
    assert!(checked > 25_000, "{checked}");
}

/// Floating conversions with a `*` width and/or precision (gawk's `"%*.*f"`) take the simple
/// route and render as the general path does: negative widths left-justify, negative
/// precisions count as none, garbage above the `int` is ignored.
#[test]
fn simple_star_floats_render_as_the_general_path_does() {
    let fmts: [&[u8]; 12] = [b"%*.*f", b"%.*f", b"%*f", b"%*.3f", b"%8.*e", b"%-*.*g", b"%0*.*f", b"%+*.*E", b"% #*.*G", b"x%d %*.*f|%s", b"%*.*f%*.*f", b"%*d %.*f"];
    let ints: [u64; 7] = [0, 3, 12, 0xFFFF_FFFF, 0xFFFF_FFF6, 0x1_0000_0002, 30];
    let values: [f64; 7] = [0.0, -2.5, 10.0 / 7.0, 123456.789, 1e300, f64::NAN, f64::NEG_INFINITY];
    let mut checked = 0usize;
    for fmt in fmts {
        let plan = simple(fmt).unwrap_or_else(|| panic!("{}", std::string::String::from_utf8_lossy(fmt)));
        assert!(plan.has_star() && plan.has_float());
        let mut parsed = Parsed::new();
        parse_into(fmt, &mut Plain, &mut parsed).unwrap();
        for k in 0..ints.len() * values.len() {
            let mut args: Vec<Arg> = Vec::new();
            let mut seq: Vec<(bool, u64)> = Vec::new();
            let mut n = k;
            for p in parsed.pieces.iter() {
                let Piece::Conv(c) = p else { continue };
                let mut int = |args: &mut Vec<Arg>, seq: &mut Vec<(bool, u64)>| {
                    let v = ints[n % ints.len()];
                    n += 1;
                    args.push(Arg::Int(v));
                    seq.push((false, v));
                };
                if matches!(c.width, Count::Arg(_)) {
                    int(&mut args, &mut seq);
                }
                if matches!(c.prec, Count::Arg(_)) {
                    int(&mut args, &mut seq);
                }
                let letter = u8::try_from(c.letter).unwrap();
                if matches!(letter, b'e' | b'E' | b'f' | b'F' | b'g' | b'G') {
                    let bits = values[(k / ints.len() + n) % values.len()].to_bits();
                    args.push(Arg::Double(bits));
                    seq.push((true, bits));
                } else {
                    let v = if letter == b's' { 2 } else { 77 };
                    args.push(Arg::Int(v));
                    seq.push((false, v));
                }
            }
            let mut general = Vec::new();
            let n1 = render(fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();
            let mut quick = Vec::new();
            let it = core::cell::RefCell::new(seq.iter().copied());
            let take = |want_double: bool| {
                let (d, v) = it.borrow_mut().next().unwrap();
                assert_eq!(d, want_double);
                v
            };
            let mut va = TestVa(|| take(false), || take(true));
            let n2 = render_simple::<true, true, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
            assert_eq!((n2, &quick), (n1, &general), "{} with {seq:x?}", std::string::String::from_utf8_lossy(fmt));
            assert!(it.borrow_mut().next().is_none());
            checked += 1;
        }
    }
    assert_eq!(checked, 12 * 49);
}

/// A format with many conversions renders alike too.
#[test]
fn long_simple_formats_render_as_the_general_path_does() {
    let fmt: &[u8] = b"a%d %s|%05x%%%-3c %lu %hhd %2s %X %i %u end";
    let plan = simple(fmt).unwrap();
    assert_eq!(usize::from(plan.n), SIMPLE_MAX);
    let seq: [u64; 10] = [7, 2, 255, 65, u64::MAX, 0x1ff, 3, 0xabc, 0xFFFF_FFFF_FFFF_FFFB, 42];
    let mut parsed = Parsed::new();
    parse_into(fmt, &mut Plain, &mut parsed).unwrap();
    let args: Vec<Arg> = seq.iter().map(|&v| Arg::Int(v)).collect();
    let mut general = Vec::new();
    let n1 = render(fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();
    let mut quick = Vec::new();
    let mut it = seq.iter().copied();
    let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
    let n2 = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
    assert_eq!((n2, &quick), (n1, &general), "{}", std::string::String::from_utf8_lossy(&general));
}

/// Literal runs around the longest one a plan entry stores (254 bytes; 255 and more are
/// searched for again) render alike, before kept conversions and past a full plan.
#[test]
fn long_literal_runs_render_as_the_general_path_does() {
    for run in [0usize, 1, 253, 254, 255, 256, 300] {
        for convs in [1usize, SIMPLE_MAX, SIMPLE_MAX + 2] {
            let mut fmt = Vec::new();
            for k in 0..convs {
                fmt.extend(core::iter::repeat_n(b'a' + u8::try_from(k % 26).unwrap(), run));
                fmt.extend_from_slice(if k % 2 == 0 { b"%d" } else { b"%-3x" });
            }
            fmt.extend_from_slice(b"<tail>");
            let plan = simple(&fmt).unwrap();
            let seq: Vec<u64> = (0..convs).map(|k| u64::try_from(k).unwrap() * 37).collect();
            let mut parsed = Parsed::new();
            parse_into(&fmt, &mut Plain, &mut parsed).unwrap();
            let args: Vec<Arg> = seq.iter().map(|&v| Arg::Int(v)).collect();
            let mut general = Vec::new();
            let n1 = render(&fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();
            let mut quick = Vec::new();
            let mut it = seq.iter().copied();
            let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
            let n2 = render_simple::<false, false, _, _, _>(&fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
            assert_eq!((n2, &quick), (n1, &general), "run {run}, {convs} conversions");
        }
    }
}

/// What [`PlanCache::fill`] says about `fmt` against a fresh [`simple`] parse of the same bytes.
fn check_cached(cache: &mut PlanCache, fmt: &[u8]) {
    // The reference is `fill` on a copy; the cache itself goes on through `route`, which must
    // answer the same and lend the same plan.
    let mut p = SimpleFormat::new();
    let mut copy = *cache;
    let r = copy.fill(fmt, &mut p);
    let (r2, kept) = cache.route(fmt);
    let name = std::string::String::from_utf8_lossy(fmt).into_owned();
    assert_eq!(r2, r, "route {name}");
    assert_eq!(kept.map(|k| std::format!("{k:?}")), (r == Planned::Simple).then(|| std::format!("{p:?}")), "route {name}");
    if fmt.is_empty() || fmt.len() > PLAN_CACHE_FMT {
        assert_eq!(r, Planned::Unknown, "{name}");
        return;
    }
    match simple(fmt) {
        Some(q) => {
            assert_eq!(r, Planned::Simple, "{name}");
            assert_eq!(std::format!("{p:?}"), std::format!("{q:?}"), "{name}");
        }
        None => assert_eq!(r, Planned::General, "{name}"),
    }
}

/// The plan cache (D-12.21) answers exactly what a fresh parse of the same bytes does, for
/// misses and hits, formats that differ only in their bytes (same length), formats rewritten
/// in place, and the length limit; three formats in turn evict each other.
#[test]
fn plan_cache_answers_as_a_fresh_parse_of_the_same_bytes() {
    let fmts: [&[u8]; 14] = [
        b"%s %s/%s %*s %-*s",
        b" %s",
        b"%5d",
        b"%5s",
        b"%.5",
        b"%-*d|%*s",
        b"%ls",
        b"%s %d %x\n",
        b"%f %10.3e",
        b"",
        b"%%",
        b"0123456789012345678901234567890123456%d",
        b"0123456789012345678901234567890123456%dx",
        b"%d %d %d %d %d %d %d %d %d %d %s",
    ];
    let mut cache = PlanCache::new();
    for _ in 0..3 {
        for f in fmts {
            check_cached(&mut cache, f);
            check_cached(&mut cache, f);
        }
        // Three alternating formats, then pairs in both orders.
        for (a, b) in [(0, 1), (2, 3), (3, 2), (4, 6), (1, 0)] {
            for _ in 0..3 {
                check_cached(&mut cache, fmts[a]);
                check_cached(&mut cache, fmts[b]);
                check_cached(&mut cache, fmts[(a + b + 1) % fmts.len()]);
            }
        }
    }
    // One buffer rewritten between calls (a caller building its formats in place).
    let mut buf = *b"%-5d %s";
    check_cached(&mut cache, &buf);
    buf[1] = b'.';
    check_cached(&mut cache, &buf);
    buf[1] = b'*';
    check_cached(&mut cache, &buf);
    buf[6] = b'c';
    check_cached(&mut cache, &buf);
    buf[1] = b'-';
    check_cached(&mut cache, &buf);
}

/// `lone_s`: exactly the plans of text around one plain `%s`, and the text before,
/// the string and the text after are what `render_simple` writes for them.
/// `lone_int`: exactly the plans of text around one right-justified integer
/// of at most `INT_FIELD` bytes, and its pieces are what the general path writes.
#[test]
fn lone_int_pieces_are_what_the_general_path_writes() {
    let lone: [&[u8]; 12] = [b"%02x", b"%jd", b"%jx", b"%X", b"a%5d\n", b"%032u", b"%32hhd", b"%04X", b"%010ld|", b"%2i", b"%hx", b"%llu"];
    let not: [&[u8]; 9] = [b"%-5d", b"%33d", b"%d %d", b"%*d", b"%s", b"%c", b"%%%d", b"%d%%", b"%f"];
    let words: [u64; 10] = [0, 1, 9, 10, 0xab, 12345, u64::MAX, 1 << 63, 0x8000_0000, 0xffff_ff80];
    for fmt in lone {
        let name = std::string::String::from_utf8_lossy(fmt).into_owned();
        let Some(plan) = simple(fmt) else { continue };
        let li = plan.lone_int().unwrap_or_else(|| panic!("{name}"));
        for w in words {
            let mut general = Vec::new();
            let mut parsed = Parsed::new();
            parse_into(fmt, &mut Plain, &mut parsed).unwrap();
            render(fmt, &parsed, &[Arg::Int(w)], &mut TestEnv, &mut general).unwrap();
            let mut buf = [0u8; INT_FIELD];
            let mut lane = fmt[..li.at].to_vec();
            lane.extend_from_slice(li.field(w, &mut buf));
            lane.extend_from_slice(&fmt[li.after..]);
            assert_eq!(lane, general, "{name} {w:#x}");
        }
    }
    for fmt in not {
        if let Some(plan) = simple(fmt) {
            assert!(plan.lone_int().is_none(), "{}", std::string::String::from_utf8_lossy(fmt));
        }
    }
}

#[test]
fn lone_s_pieces_are_what_render_simple_writes() {
    let lone: [&[u8]; 5] = [b" %s", b"%s", b"%s\n", b"ab%scd", b"0123456789012345678901234567890123456789%s|"];
    let not: [&[u8]; 10] = [b"%5s", b"%-s", b"%-5s", b"%s %s", b" %s%%", b"%%%s", b"%d", b"%c", b"%*s", b"%ls"];
    for fmt in lone {
        let name = std::string::String::from_utf8_lossy(fmt).into_owned();
        let plan = simple(fmt).unwrap();
        let (at, after) = plan.lone_s().unwrap_or_else(|| panic!("{name}"));
        for arg in 1..=TEXTS.len() {
            let mut quick = Vec::new();
            let mut va = TestVa(|| u64::try_from(arg).unwrap(), || unreachable!());
            let n = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
            let mut lane = fmt[..at].to_vec();
            lane.extend_from_slice(TestEnv.text(arg, None));
            lane.extend_from_slice(&fmt[after..]);
            assert_eq!((n, &quick), (lane.len(), &lane), "{name}");
        }
    }
    for fmt in not {
        if let Some(plan) = simple(fmt) {
            assert_eq!(plan.lone_s(), None, "{}", std::string::String::from_utf8_lossy(fmt));
        }
    }
}

/// no spec clause: a pair plan's pieces and field are what render_simple writes.
#[test]
fn pair_s_pieces_are_what_render_simple_writes() {
    let pair: [&[u8]; 6] = [b"%s %*s ", b"%s%*s", b"%s|%-*s|", b"[%s] %6s.", b"%s %-4s", b"%s%s"];
    let not: [&[u8]; 24] = [
        b"%5s %s", b"%s %d", b"%-s %s", b"%s %c", b"%s %s %s", b"%s %*.*f", b"%s", b"%ls %s", b"%s %ls", b"%s %5ls", b"%S %s", b"%s %S", b"%s %.3s", b"%s %5.3s",
        b"%.2s %s", b"%s %+s", b"%s % s", b"%s %#s", b"%s %05s", b"%1$s %2$s", b"%s %2$s", b"%s %5c", b"%s %*.3s", b"%s %f",
    ];
    for fmt in pair {
        let name = std::string::String::from_utf8_lossy(fmt).into_owned();
        let plan = simple(fmt).unwrap();
        let p = plan.pair_s().unwrap_or_else(|| panic!("{name}"));
        for star in [0i32, 2, 5, 20, -3, -20] {
            let star_arg = u64::from(u32::from_ne_bytes(star.to_ne_bytes()));
            for (a0, a1) in [(1, 1), (1, TEXTS.len()), (TEXTS.len(), 1)] {
                let mut args = vec![u64::try_from(a0).unwrap()];
                if p.star {
                    args.push(star_arg);
                }
                args.push(u64::try_from(a1).unwrap());
                let mut it = args.into_iter();
                let mut quick = Vec::new();
                let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
                let n = render_simple::<false, true, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
                let (width, left) = p.field(star_arg);
                let env = TestEnv;
                let s1 = env.text(a1, None);
                let fill = vec![b' '; width.saturating_sub(s1.len())];
                let mut lane = fmt[..p.at0].to_vec();
                lane.extend_from_slice(env.text(a0, None));
                lane.extend_from_slice(&fmt[p.after0..p.at1]);
                if left {
                    lane.extend_from_slice(s1);
                    lane.extend_from_slice(&fill);
                } else {
                    lane.extend_from_slice(&fill);
                    lane.extend_from_slice(s1);
                }
                lane.extend_from_slice(&fmt[p.after1..]);
                assert_eq!((n, &quick), (lane.len(), &lane), "{name} star {star}");
            }
        }
    }
    for fmt in not {
        if let Some(plan) = simple(fmt) {
            assert!(plan.pair_s().is_none(), "{}", std::string::String::from_utf8_lossy(fmt));
        }
    }
}

#[test]
fn lone_c_pieces_are_what_render_simple_writes() {
    let lone: [&[u8]; 4] = [b"*.*%c", b"%c", b"%c\n", b"ab%ccd"];
    let not: [&[u8]; 8] = [b"%5c", b"%-c", b"%-5c", b"%c%c", b" %c%%", b"%s", b"%*c", b"%d"];
    for fmt in lone {
        let name = std::string::String::from_utf8_lossy(fmt).into_owned();
        let plan = simple(fmt).unwrap();
        assert!(plan.is_lone(), "{name}");
        let (at, after) = plan.lone_c().unwrap_or_else(|| panic!("{name}"));
        for arg in [u64::from(b'f'), 0x1_0000_0167, u64::from(b'%')] {
            let mut quick = Vec::new();
            let mut va = TestVa(|| arg, || unreachable!());
            let n = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut quick).unwrap();
            let mut lane = fmt[..at].to_vec();
            lane.push(u8::try_from(arg & 0xFF).unwrap());
            lane.extend_from_slice(&fmt[after..]);
            assert_eq!((n, &quick), (lane.len(), &lane), "{name}");
        }
    }
    for fmt in not {
        if let Some(plan) = simple(fmt) {
            assert_eq!(plan.lone_c(), None, "{}", std::string::String::from_utf8_lossy(fmt));
        }
    }
}

/// A `*` width right after the flags plans as the general parse reads it: the letter, the
/// `-` flag and the `*` width kept; a written width before the `*` is not simple.
#[test]
fn star_width_letters_plan_as_the_general_parse() {
    for (fmt, letter, left) in [(&b"%*s"[..], b's', false), (b"%-*s", b's', true), (b"%*d", b'd', false), (b"%*c", b'c', false), (b"%-*x", b'x', true)] {
        let plan = simple(fmt).unwrap();
        let name = std::string::String::from_utf8_lossy(fmt).into_owned();
        assert!(plan.has_star() && !plan.is_lone(), "{name}");
        let (c, len, _) = plan.convs[0];
        assert_eq!((c.letter, c.has(F_LEFT), c.bits, c.prec, usize::from(len)), (letter, left, 32, NO_PREC, fmt.len()), "{name}");
    }
    for fmt in [&b"%5*s"[..], b"%*.2s", b"%#*x", b"%+*d"] {
        assert!(simple(fmt).is_none(), "{}", std::string::String::from_utf8_lossy(fmt));
    }
}

/// The cache's byte compare sees a difference at every position of every length it is used
/// for, and equal bytes as equal.
#[test]
fn plan_cache_compare_sees_every_differing_byte() {
    let a: Vec<u8> = (0..PLAN_CACHE_FMT).map(|i| b'a' + u8::try_from(i % 26).unwrap()).collect();
    for n in 1..=PLAN_CACHE_FMT {
        assert!(same_short(&a[..n], &a[..n]), "{n}");
        for p in 0..n {
            let mut b = a[..n].to_vec();
            b[p] ^= 0x20;
            assert!(!same_short(&a[..n], &b), "{n} {p}");
        }
    }
}

/// The instance with no floating code refuses a plan that has a floating conversion
/// rather than formatting it as something else.
#[test]
fn integer_only_rendering_refuses_a_floating_conversion() {
    let fmt: &[u8] = b"a%d %5.2f";
    let plan = simple(fmt).unwrap();
    assert!(plan.has_float());
    let mut out = Vec::new();
    let mut va = TestVa(|| 1, || unreachable!());
    let r = render_simple::<false, true, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut out);
    assert_eq!(r.err(), Some(Errno::EINVAL));
}

/// s12_6_c_1: `SingleConv` matches `lone_s`, `lone_int`, and `lone_c` on single-conversion
/// plans and rejects multi-conversion or non-qualifying formats.
#[test]
fn single_conv_matches_lone_helpers() {
    let cases: [&[u8]; 12] = [
        b"%d\n", b"a%08x|", b"%s", b" %s\n", b"*.*%c", b"%c",
        b"%-5d", b"%33d", b"%lu\t%s\n", b"%*d", b"%5s", b"%f",
    ];
    for fmt in cases {
        let plan = simple(fmt).unwrap();
        match plan.single_conv() {
            Some(SingleConv::Str(a, b)) => assert_eq!(plan.lone_s(), Some((a, b))),
            Some(SingleConv::Int(li)) => {
                let want = plan.lone_int().unwrap();
                assert_eq!((li.at, li.after), (want.at, want.after));
            }
            Some(SingleConv::Char(a, b)) => assert_eq!(plan.lone_c(), Some((a, b))),
            None => {
                assert!(plan.lone_s().is_none());
                assert!(plan.lone_int().is_none());
                assert!(plan.lone_c().is_none());
            }
        }
    }
}

/// s12_6_c_1: `render_simple` with `Out::room` (full-fit and truncated), 1-byte literal
/// coalescing after ints and strings, signed/unsigned width edges, and `PlanCache::route`
/// short-length hits/misses all match the general renderer.
#[test]
fn render_simple_room_coalesce_and_edges() {
    let cases: [(&[u8], &[u64], &[u8]); 7] = [
        (
            b"%s %2lu %-8s %-8s %8lld %s %s",
            &[2, 1, 2, 3, u64::from_ne_bytes((-409900i64).to_ne_bytes()), 1, 0],
            b"abc  1 abc      a longer string  -409900  (null)",
        ),
        (b"%lu\t%s\n", &[1234567890, 3], b"1234567890\ta longer string\n"),
        (
            b"%s %8s %08d %hhd %ld\n",
            &[1, 2, u64::from_ne_bytes((-42i64).to_ne_bytes()), 0x80, u64::from_ne_bytes(i64::MIN.to_ne_bytes())],
            b"      abc -0000042 -128 -9223372036854775808\n",
        ),
        (
            b"%d %u %x %X",
            &[u64::from(u32::from_ne_bytes(i32::MIN.to_ne_bytes())), 0x1_0000_0005, 0xdead_beef, 0],
            b"-2147483648 5 deadbeef 0",
        ),
        (b"%s!", &[0], b"(null)!"),
        (b"%-4s %4s ", &[1, 2], b"      abc "),
        (b"%010d %d\n", &[u64::from_ne_bytes((-1i64).to_ne_bytes()), 99], b"-000000001 99\n"),
    ];
    for (fmt, seq, expected) in cases {
        let plan = simple(fmt).unwrap();
        let mut parsed = Parsed::new();
        parse_into(fmt, &mut Plain, &mut parsed).unwrap();
        let args: Vec<Arg> = seq.iter().map(|&v| Arg::Int(v)).collect();
        let mut general = Vec::new();
        let n1 = render(fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();
        assert_eq!(general.as_slice(), expected, "expected {}", std::string::String::from_utf8_lossy(fmt));

        // Non-room sink (stream-like).
        let mut stream_out = Vec::new();
        let mut it = seq.iter().copied();
        let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
        let n2 = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut stream_out).unwrap();
        assert_eq!((n2, &stream_out), (n1, &general), "stream {}", std::string::String::from_utf8_lossy(fmt));

        // Full-fit room sink (buffer-like).
        let mut room_out = RoomBuf { buf: Vec::new(), cap: 256 };
        let mut it = seq.iter().copied();
        let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
        let n3 = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut room_out).unwrap();
        assert_eq!((n3, &room_out.buf), (n1, &general), "room {}", std::string::String::from_utf8_lossy(fmt));

        // Truncating room sink: room declines midway, falling back to put/pad while keeping full length.
        let limit = general.len() / 2;
        let mut trunc_out = RoomBuf { buf: Vec::new(), cap: limit };
        let mut it = seq.iter().copied();
        let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
        let n4 = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut trunc_out).unwrap();
        assert_eq!(n4, n1, "trunc len {}", std::string::String::from_utf8_lossy(fmt));
        assert_eq!(trunc_out.buf, general[..limit], "trunc bytes {}", std::string::String::from_utf8_lossy(fmt));
    }

    // Short format lengths (1, 2, 3, 4, 7 bytes) hit both PlanCache slots and evict cleanly.
    let mut cache = PlanCache::new();
    for f in [&b"x"[..], b"%d", b"%d\n", b"%lu\t", b"%lu\t%s\n", b"%.2d"] {
        check_cached(&mut cache, f);
        check_cached(&mut cache, f);
    }
}

/// s12_6_c_1: `simple_into_with` produces the same plan and acceptance result as
/// `simple_into` when given an equivalent `%` searcher.
#[test]
fn simple_into_with_matches_simple_into() {
    let cases: [(&[u8], bool, u8); 6] = [
        (b"", true, 0),
        (b"%d", true, 1),
        (b"literal only without conversions at all", true, 0),
        (b"%d,lorem ipsum dolor sit amet consectetur adipiscing elit", true, 1),
        (b"prefix text %s middle text %08x suffix text %ld!", true, 3),
        (b"long format with unsupported precision %.3d tail", false, 0),
    ];
    for (fmt, expect_ok, expect_n) in cases {
        let mut want = SimpleFormat::new();
        let mut got = SimpleFormat::new();
        let ok_want = simple_into(fmt, &mut want);
        let ok_got = simple_into_with(fmt, &mut got, |s| s.iter().position(|&b| b == b'%'));
        assert_eq!(ok_got, expect_ok, "simple_into_with acceptance for {}", std::string::String::from_utf8_lossy(fmt));
        assert_eq!(ok_got, ok_want, "simple_into_with mismatch for {}", std::string::String::from_utf8_lossy(fmt));
        if expect_ok {
            assert_eq!(got.n, expect_n, "simple_into_with count for {}", std::string::String::from_utf8_lossy(fmt));
            assert_eq!(std::format!("{got:?}"), std::format!("{want:?}"), "simple_into_with plan mismatch for {}", std::string::String::from_utf8_lossy(fmt));
        }
    }
}

/// s12_6_c_1: `render_simple` exercises `Out::put_one`, 1- and 2-byte post-integer literal
/// coalescing (including `INT_FIELD + 2` width), inline 64-bit `%l*` decoding, and the
/// out-of-line fallback for left-justified and wide integers, matching `render` across full
/// and truncating sinks.
#[test]
fn render_simple_put_one_and_two_byte_coalesce() {
    struct OneTrackBuf {
        buf: Vec<u8>,
        cap: usize,
        one_calls: usize,
    }
    impl Out<u8> for OneTrackBuf {
        fn put(&mut self, s: &[u8]) {
            let take = s.len().min(self.cap.saturating_sub(self.buf.len()));
            self.buf.extend_from_slice(&s[..take]);
        }
        fn put_one(&mut self, s: &[u8]) {
            assert_eq!(s.len(), 1);
            self.one_calls += 1;
            if self.buf.len() < self.cap {
                self.buf.push(s[0]);
            }
        }
    }

    let cases: [(&[u8], &[u64], bool); 7] = [
        (b"%s:%d: %s", &[2, 123, 3], true),
        (b"%s %2lu %-8s %-8s %8lld %s %s", &[2, 3, 2, 3, u64::from_ne_bytes((-40990i64).to_ne_bytes()), 1, 0], true),
        (b"%ld:%lu:%lx:%lX\r\n", &[u64::from_ne_bytes((-1i64).to_ne_bytes()), 0x1_0000_0007, 0x1_dead_beef, 0x2_abcd], false),
        (b"%032d: %s", &[42, 2], false),
        (b"%-6d|%-8x|%40d|%040d!", &[u64::from_ne_bytes((-7i64).to_ne_bytes()), 0xab, 9, u64::from_ne_bytes((-9i64).to_ne_bytes())], true),
        (b"%% %c %-3c %3c\n", &[u64::from(b'A'), u64::from(b'B'), u64::from(b'C')], true),
        (b"%d %d %d %d %d %d %d %d %d %s", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 2], false),
    ];
    for (fmt, seq, expect_one) in cases {
        let plan = simple(fmt).unwrap();
        let mut parsed = Parsed::new();
        parse_into(fmt, &mut Plain, &mut parsed).unwrap();
        let args: Vec<Arg> = seq.iter().map(|&v| Arg::Int(v)).collect();
        let mut general = Vec::new();
        let n1 = render(fmt, &parsed, &args, &mut TestEnv, &mut general).unwrap();

        let mut full = OneTrackBuf { buf: Vec::new(), cap: 256, one_calls: 0 };
        let mut it = seq.iter().copied();
        let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
        let n2 = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut full).unwrap();
        assert_eq!((n2, &full.buf), (n1, &general), "full {}", std::string::String::from_utf8_lossy(fmt));
        if expect_one {
            assert!(full.one_calls > 0, "expected put_one for {}", std::string::String::from_utf8_lossy(fmt));
        }

        for cap in [0usize, 1, general.len() / 2, general.len().saturating_sub(1), general.len()] {
            let mut trunc = OneTrackBuf { buf: Vec::new(), cap, one_calls: 0 };
            let mut it = seq.iter().copied();
            let mut va = TestVa(|| it.next().unwrap(), || unreachable!());
            let n3 = render_simple::<false, false, _, _, _>(fmt, &plan, &mut va, &mut TestEnv, &mut trunc).unwrap();
            assert_eq!(n3, n1, "trunc len cap={cap} {}", std::string::String::from_utf8_lossy(fmt));
            assert_eq!(trunc.buf, general[..cap.min(general.len())], "trunc bytes cap={cap} {}", std::string::String::from_utf8_lossy(fmt));
        }
    }

    // Plain inline vs rejected trailing or non-simple specs.
    for bad in [&b"%"[..], b"%l", b"%ls", b"%lf", b"%lld%", b"%q"] {
        assert!(simple(bad).is_none(), "expected rejection for {}", std::string::String::from_utf8_lossy(bad));
    }
}
