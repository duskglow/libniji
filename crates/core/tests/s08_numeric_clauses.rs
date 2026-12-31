// Specified from glibc-functional-spec.md §8. Generated stubs were replaced by real tests of the
// SAME NAME (see crates/spectest); `cargo xtask stubs` now only checks coverage.

//! Clause tests for spec §8 (44 clauses).
//!
//! The parsers and formatters are tested in `niji::num` and their C shapes in
//! `niji_legacy::num_compat`; §8.8 (the byte-order functions, §15 exports) through the exports.

#![no_builtins] // calls to libc names (labs, strlen, ...) reach libniji's export, not LLVM's folding
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, clippy::float_cmp, missing_docs)]

use niji::num::format::{format_float, Bounded, Case, Spec, Style};
use niji::num::parse::{parse_float, parse_float_bits, parse_float_head, parse_i64_short, Dialect, FloatRange, Status};
use niji::bytes::Unit;
use niji::text::Known;
use niji::num::parse::{ParsedInt, ParsedUnsigned};

/// The engines take a cursor (D-4.74); these tests hand them slices through its
/// explicit adapter.
fn parse_i64<T: Unit>(s: &[T], base: u32, d: Dialect) -> ParsedInt<i64> {
    niji::num::parse::parse_i64(&mut Known::new(s), base, d)
}

/// As `parse_i64`.
fn parse_u64<T: Unit>(s: &[T], base: u32, d: Dialect) -> ParsedUnsigned {
    niji::num::parse::parse_u64(&mut Known::new(s), base, d)
}
use niji::num::{self, Float, Format, Rounding, StdBit};
use niji_kernel::Errno;
use niji_legacy::mb_compat::Local;
use niji_boundary::sys::CSys;

/// `num_compat`'s parse glue takes a cursor (D-4.74); these tests hand it slices
/// through the cursor's explicit adapter.
mod nc {
    pub(crate) use niji_legacy::num_compat::*;
    use niji::bytes::Unit;
    use niji::text::Known;
    use niji::num::parse::Dialect;
    use niji_kernel::machine::Machine;
    use niji_kernel::Errno;
    use niji_legacy::string_compat::Cursor;

    pub(crate) fn strtol<T: Unit>(s: &[T], addr: usize, end: Option<impl Cursor>, base: i32, d: Dialect) -> (i64, Option<Errno>) {
        niji_legacy::num_compat::strtol(&mut Known::new(s), addr, end, base, d)
    }

    pub(crate) fn strtoul<T: Unit>(s: &[T], addr: usize, end: Option<impl Cursor>, base: i32, d: Dialect) -> (u64, Option<Errno>) {
        niji_legacy::num_compat::strtoul(&mut Known::new(s), addr, end, base, d)
    }

    pub(crate) fn strtod<T: Unit>(s: &[T], addr: usize, end: Option<impl Cursor>, m: &impl Machine, radix: &[T]) -> (f64, Option<Errno>) {
        niji_legacy::num_compat::strtod(&mut Known::new(s), addr, end, m, radix)
    }

    pub(crate) fn atoi<T: Unit>(s: &[T]) -> i32 {
        niji_legacy::num_compat::atoi(&mut Known::new(s))
    }
}

const N: Rounding = Rounding::Nearest;

fn d(s: &str) -> f64 {
    f64::from_bits(parse_float(s.as_bytes(), b".", Format::F64, N, Dialect::C99).value.pack(Format::F64) as u64)
}

fn fmt(x: f64, style: Style, precision: Option<usize>) -> String {
    let mut buf = [0u8; 64];
    let mut b = Bounded::new(&mut buf);
    format_float(&mut b, nc::from_f64(x), Format::F64, Spec { style, case: Case::Lower, precision, alternate: false }, b".", N);
    let n = b.stored();
    String::from_utf8(buf[..n].to_vec()).unwrap()
}

#[test]
fn s8_n_1() {
    // Pure: no Sys anywhere in the conversions.
    assert_eq!(parse_i64(b"42", 10, Dialect::C99).value, 42);
    assert_eq!(fmt(0.5, Style::Fixed, Some(1)), "0.5");
}

#[test]
fn s8_n_2() {
    let comma = parse_float(b"1,5", b",", Format::F64, N, Dialect::C99);
    assert_eq!((comma.used, f64::from_bits(comma.value.pack(Format::F64) as u64)), (3, 1.5), "the radix is a parameter");
    let mut buf = [0u8; 8];
    let mut b = Bounded::new(&mut buf);
    format_float(&mut b, nc::from_f64(1.5), Format::F64, Spec { style: Style::Fixed, case: Case::Lower, precision: Some(1), alternate: false }, b",", N);
    assert_eq!(&buf[..3], b"1,5");
}

#[test]
fn s8_1_c_0() {
    short_path_agrees();
    let p = parse_i64(b"123abc", 10, Dialect::C99);
    assert_eq!((p.value, p.used, p.status), (123, 3, Status::Ok), "the longest initial integer, and where it stopped");
    // A prefix with no digit of its base after it is not part of the subject sequence: the
    // number is the `0` (the shared integer machine takes the `x`/`b`; D-12.37).
    for (s, base, d) in [(&b"0xg"[..], 16, Dialect::C99), (b"0x", 0, Dialect::C99), (b"-0X", 16, Dialect::C99), (b"0b2", 0, Dialect::C23), (b"0b1", 2, Dialect::C99)] {
        let p = parse_i64(s, base, d);
        assert_eq!((p.value, p.used), (0, s.iter().position(|&c| c == b'0').unwrap() + 1), "{s:?} base {base}");
    }
    assert_eq!(parse_i64(b"0b11", 0, Dialect::C23).value, 3, "C23 binary prefix");
    assert_eq!(parse_i64(b"0b11", 16, Dialect::C23).value, 0xb11, "b is a hexadecimal digit");
}

#[test]
fn s8_1_i_1() {
    assert_eq!(parse_i64(b" \t\n-17", 10, Dialect::C99).value, -17, "white space, then a sign");
    assert_eq!(parse_i64(b"+17", 10, Dialect::C99).value, 17);
    assert_eq!(parse_i64(b"- 1", 10, Dialect::C99).status, Status::NoDigits, "nothing between the sign and the digits");
}

#[test]
fn s8_1_i_2() {
    assert_eq!(parse_i64(b"zz", 36, Dialect::C99).value, 35 * 36 + 35);
    assert_eq!(parse_i64(b"11", 2, Dialect::C99).value, 3);
    assert_eq!(parse_i64(b"1", 1, Dialect::C99).status, Status::InvalidBase);
    assert_eq!(parse_i64(b"1", 37, Dialect::C99).status, Status::InvalidBase);
}

#[test]
fn s8_1_i_2_1() {
    assert_eq!(parse_i64(b"0x1F", 0, Dialect::C99).value, 31);
    assert_eq!(parse_i64(b"0X1f", 16, Dialect::C99).value, 31, "the prefix is also accepted with base 16");
}

#[test]
fn s8_1_i_2_2() {
    assert_eq!(parse_i64(b"017", 0, Dialect::C99).value, 15);
    assert_eq!(parse_i64(b"019", 0, Dialect::C99).value, 1, "an octal number stops at 9");
}

#[test]
fn s8_1_i_2_3() {
    assert_eq!(parse_i64(b"0b101", 0, Dialect::C23).value, 5);
    assert_eq!(parse_i64(b"0B11", 2, Dialect::C23).value, 3);
    assert_eq!(parse_i64(b"0b101", 0, Dialect::C99).value, 0, "not before C23");
}

#[test]
fn s8_1_i_2_4() {
    assert_eq!(parse_i64(b"0099", 10, Dialect::C99).value, 99);
    assert_eq!(parse_i64(b"99", 0, Dialect::C99).value, 99);
}

#[test]
fn s8_1_i_3() {
    let text = b"  12xyz";
    let mut end = Local(0);
    let (v, e) = nc::strtol(text, 1000, Some(&mut end), 10, Dialect::C99);
    assert_eq!((v, e, end.0), (12, None, 1004), "the address after the last consumed unit");
    let (v, _) = nc::strtol(text, 1000, None::<&mut Local>, 10, Dialect::C99);
    assert_eq!(v, 12, "the end pointer is optional");
    let wide: Vec<i32> = "7z".chars().map(|c| c as i32).collect();
    let mut end = Local(0);
    nc::strtol(&wide[..], 2000, Some(&mut end), 10, Dialect::C99);
    assert_eq!(end.0, 2004, "wide units are 4 bytes");
}

#[test]
fn s8_1_g_1() {
    let mut end = Local(0);
    assert_eq!(nc::strtol(b"-9223372036854775808", 0, Some(&mut end), 10, Dialect::C99), (i64::MIN, None));
    assert_eq!(end.0, 20);
}

#[test]
fn s8_1_g_2() {
    let mut end = Local(7);
    assert_eq!(nc::strtol(b"  x", 100, Some(&mut end), 10, Dialect::C99), (0, None));
    assert_eq!(end.0, 100, "no digits: the end is the input");
}

#[test]
fn s8_1_g_3() {
    assert_eq!(nc::strtol(b"9223372036854775808", 0, None::<&mut Local>, 10, Dialect::C99), (i64::MAX, Some(Errno::ERANGE)));
    assert_eq!(nc::strtol(b"-9223372036854775809", 0, None::<&mut Local>, 10, Dialect::C99), (i64::MIN, Some(Errno::ERANGE)));
    assert_eq!(nc::strtoul(b"18446744073709551616", 0, None::<&mut Local>, 10, Dialect::C99), (u64::MAX, Some(Errno::ERANGE)));
    assert_eq!(nc::strtoul(b"-18446744073709551616", 0, None::<&mut Local>, 10, Dialect::C99), (u64::MAX, Some(Errno::ERANGE)), "overflow stays ULONG_MAX whatever the sign");
}

#[test]
fn s8_1_g_4() {
    assert_eq!(nc::strtoul(b"-1", 0, None::<&mut Local>, 10, Dialect::C99), (u64::MAX, None));
    assert_eq!(nc::strtoul(b"-2", 0, None::<&mut Local>, 10, Dialect::C99).0, u64::MAX - 1);
    assert!(parse_u64(b"-1", 10, Dialect::C99).negated);
}

#[test]
fn s8_1_f_0() {
    let mut end = Local(55);
    assert_eq!(nc::strtol(b"12", 0, Some(&mut end), 1, Dialect::C99), (0, Some(Errno::EINVAL)));
    assert_eq!(end.0, 55, "the end pointer is not touched");
    assert_eq!(nc::strtol(b"12", 0, None::<&mut Local>, -3, Dialect::C99).1, Some(Errno::EINVAL));
    assert_eq!(nc::atoi(b"99999999999"), 99_999_999_999i64 as i32, "atoi: no error reporting");
}

#[test]
fn s8_2_c_0() {
    head_parse_agrees();
    assert_eq!(d("0.1"), 0.1);
    assert_eq!(d("2.2250738585072011e-308"), f64::from_bits(0x000F_FFFF_FFFF_FFFF), "correctly rounded near the subnormal boundary");
    let up = parse_float(b"0.1", b".", Format::F64, Rounding::Up, Dialect::C99).value.pack(Format::F64) as u64;
    let down = parse_float(b"0.1", b".", Format::F64, Rounding::Down, Dialect::C99).value.pack(Format::F64) as u64;
    assert_eq!(up, down + 1, "in the current rounding mode");
}

#[test]
fn s8_2_c_1() {
    assert_eq!(d("1.5e3"), 1500.0);
    assert_eq!(d("1.5E-3"), 0.0015);
    assert_eq!(d(".5"), 0.5);
    assert_eq!(d("5."), 5.0);
}

#[test]
fn s8_2_c_2() {
    assert_eq!(d("0x1.8p1"), 3.0);
    assert_eq!(d("0X.8P0"), 0.5);
    assert_eq!(d("0x1p-1074"), f64::from_bits(1));
    let p = parse_float(b"0x", b".", Format::F64, N, Dialect::C99);
    assert_eq!(p.used, 1, "\"0x\" alone is the number 0");
}

#[test]
fn s8_2_c_3() {
    assert_eq!(d("INF"), f64::INFINITY);
    assert_eq!(d("-infinity"), f64::NEG_INFINITY);
    let p = parse_float(b"infinit", b".", Format::F64, N, Dialect::C99);
    assert_eq!(p.used, 3, "the longest form that matches");
}

#[test]
fn s8_2_c_4() {
    assert!(d("nan").is_nan());
    let bits = d("nan(0x5)").to_bits();
    assert_eq!(bits & 0xF_FFFF_FFFF_FFFF, 0x8_0000_0000_0005, "the payload sets the mantissa bits (quiet)");
    let p = parse_float(b"nan(abc_9)", b".", Format::F64, N, Dialect::C99);
    assert_eq!(p.used, 10);
}

#[test]
fn s8_2_g_0() {
    let long = format!("0.{}1", "0".repeat(5000));
    assert_eq!(d(&long), 0.0, "any length");
    let half = "1.00000000000000011102230246251565404236316680908203125";
    assert_eq!(d(half), 1.0, "an exact midpoint rounds to even");
    let above = format!("{half}{}1", "0".repeat(400));
    assert_eq!(d(&above), 1.0000000000000002, "a digit far beyond breaks the tie");
}

#[test]
fn s8_2_f_1() {
    let p = parse_float(b"1e400", b".", Format::F64, N, Dialect::C99);
    assert_eq!((p.range, f64::from_bits(p.value.pack(Format::F64) as u64)), (FloatRange::Overflow, f64::INFINITY));
    assert_eq!(nc::strtod(b"-1e400", 0, None::<&mut Local>, &CSys, b"."), (f64::NEG_INFINITY, Some(Errno::ERANGE)));
}

#[test]
fn s8_2_f_2() {
    let (v, e) = nc::strtod(b"4e-320", 0, None::<&mut Local>, &CSys, b".");
    assert_eq!((v.to_bits(), e), (8096, Some(Errno::ERANGE)), "a subnormal result");
    assert_eq!(nc::strtod(b"1e-400", 0, None::<&mut Local>, &CSys, b"."), (0.0, Some(Errno::ERANGE)));
}

#[test]
fn s8_2_f_3() {
    let mut end = Local(9);
    assert_eq!(nc::strtod(b"abc", 300, Some(&mut end), &CSys, b"."), (0.0, None));
    assert_eq!(end.0, 300);
}

#[test]
fn s8_3_c_0() {
    let wide: Vec<i32> = " -0x10".chars().map(|c| c as i32).collect();
    assert_eq!(nc::strtol(&wide[..], 0, None::<&mut Local>, 0, Dialect::C99), (-16, None));
    let wf: Vec<i32> = "2.5".chars().map(|c| c as i32).collect();
    assert_eq!(nc::strtod(&wf[..], 0, None::<&mut Local>, &CSys, &[0x2E]), (2.5, None));
    let bad: Vec<i32> = vec![0x661, 0x662];
    assert_eq!(nc::strtol(&bad[..], 0, None::<&mut Local>, 10, Dialect::C99).0, 0, "only ASCII digits");
}

#[test]
fn s8_4_c_1() {
    let mut b = [0u8; 8];
    assert_eq!(nc::strfrom(&mut b, b"%.2e", nc::from_f64(1234.5), Format::F64, N), Ok(8));
    assert_eq!(&b[..7], b"1.23e+0", "at most n bytes, terminated");
    assert_eq!(b[7], 0);
    assert!(nc::strfrom_spec(b"%10f").is_none(), "no width");
    assert!(nc::strfrom_spec(b"%#g").is_none(), "no flags");
    assert!(nc::strfrom_spec(b"%Lf").is_none(), "no length modifier");
    assert!(nc::strfrom_spec(b"%.f").is_some(), "an empty precision is 0");
}

#[test]
fn s8_4_c_2() {
    let mut out = [0u8; 16];
    let c = nc::ecvt_digits(nc::from_f64(-0.0123), 3, N, &mut out);
    assert_eq!((&out[..3], c.decpt, c.neg), (&b"123"[..], -1, true), "digits only; point and sign apart");
    let c = nc::fcvt_digits(nc::from_f64(2.675), 2, N, &mut out);
    assert_eq!((&out[..3], c.decpt), (&b"267"[..], 1), "ndigit digits after the point, from the exact binary value");
    // ndigit is reduced (by the C entry points) to the limit the precision gives: 17 for double,
    // 21 for long double
    // (ecvt(3) and the reference agree; the digits stay exact).
    let mut big = [0u8; 64];
    let (mut dp, mut sg) = (0, 0);
    assert_eq!(nc::cvt_r(nc::from_f64(1.0 / 3.0), 30.min(nc::DOUBLE_DIGITS), N, &mut dp, &mut sg, &mut big, false), 0);
    assert_eq!(&big[..18], b"33333333333333331\0", "17 digits, correctly rounded");
    assert_eq!(nc::cvt_r(nc::from_f64(1.0 / 3.0), 30.min(nc::DOUBLE_DIGITS), N, &mut dp, &mut sg, &mut big, true), 0);
    assert_eq!((big.iter().position(|&b| b == 0), dp), (Some(17), 0), "fcvt: 17 places");
    let third = Float::unpack(0x3FFD_AAAA_AAAA_AAAA_AAAB, Format::F80);
    assert_eq!(nc::cvt_r(third, 30.min(nc::LONG_DOUBLE_DIGITS), N, &mut dp, &mut sg, &mut big, false), 0);
    assert_eq!(big.iter().position(|&b| b == 0), Some(21), "long double: 21");
    assert_eq!((nc::DOUBLE_DIGITS, nc::LONG_DOUBLE_DIGITS), (17, 21));
}

#[test]
fn s8_4_c_3() {
    let mut out = [0u8; 32];
    nc::gcvt_into(&mut out[..], nc::from_f64(123456.0), Format::F64, 3, N).unwrap();
    assert_eq!(&out[..9], b"1.23e+05\0");
    assert_eq!(fmt(123456.0, Style::General, Some(3)), "1.23e+05", "the same as %.*g");
}

/// The `#` flag of `%g` after a rounding carry (clause s12_6_c_4, flags; COMPAT-8, differences row "`%#g` after a rounding carry").
/// libniji follows C: the precision P counts significant digits, so `%#.2g` of 99.5 rounds up to `1.0e+02` with the
/// P-1 digits after the point kept. glibc 2.39 prints `1.e+02` there (the point with no digits after it); that is
/// the recorded difference. Pinned here so a change to either shape is deliberate.
#[test]
fn hash_g_carry_keeps_c_digits() {
    // Trace: s12_6_c_4 (the `#` flag), s8_4_c_1 (the same digit core); COMPAT-8, D-8.11 (3).
    let alt = |x: f64, p: usize, case: Case| {
        let mut buf = [0u8; 64];
        let mut b = Bounded::new(&mut buf);
        format_float(&mut b, nc::from_f64(x), Format::F64, Spec { style: Style::General, case, precision: Some(p), alternate: true }, b".", N);
        let n = b.stored();
        String::from_utf8(buf[..n].to_vec()).unwrap()
    };
    assert_eq!(alt(99.5, 2, Case::Lower), "1.0e+02", "C: P-1 digits after the point; glibc prints 1.e+02");
    assert_eq!(alt(99.5, 2, Case::Upper), "1.0E+02", "C; glibc prints 1.E+02");
    assert_eq!(alt(999.5, 3, Case::Lower), "1.00e+03", "C; glibc prints 1.e+03");
    assert_eq!(alt(9.5, 1, Case::Lower), "1.e+01", "P = 1: no digit after the point in either library");
    // No carry: the `#` flag keeps trailing zeros in both libraries.
    assert_eq!(alt(100.0, 3, Case::Lower), "100.", "no carry: the same in glibc");
    assert_eq!(alt(1.0, 4, Case::Lower), "1.000", "no carry: the same in glibc");
}

#[test]
fn s8_4_c_4() {
    let x = Float::unpack(0x3FFF_C000_0000_0000_0000, Format::F80);
    let mut out = [0u8; 8];
    let c = nc::ecvt_digits(x, 2, N, &mut out);
    assert_eq!((&out[..2], c.decpt), (&b"15"[..], 1), "long double: 1.5");
}

#[test]
fn s8_4_c_5() {
    let mut caller = [0u8; 4];
    let (mut dp, mut sg) = (0, 0);
    assert_eq!(nc::cvt_r(nc::from_f64(7.0), 2, N, &mut dp, &mut sg, &mut caller, false), 0);
    assert_eq!(&caller[..3], b"70\0", "the caller's buffer");
}

#[test]
fn s8_4_g_0() {
    assert_eq!(fmt(0.1, Style::Fixed, Some(20)), "0.10000000000000000555", "the exact binary value");
    assert_eq!(fmt(2.5, Style::Fixed, Some(0)), "2", "correctly rounded (ties to even)");
    assert_eq!(fmt(f64::from_bits(1), Style::Exp, Some(16)), "4.9406564584124654e-324");
}

#[test]
fn s8_6_c_1() {
    assert_eq!((nc::abs32(-3), nc::abs64(-3), nc::abs32(i32::MIN)), (3, 3, i32::MIN));
}

#[test]
fn s8_6_c_2() {
    assert_eq!(nc::div32(7, -2), Ok((-3, 1)));
    assert_eq!(nc::div32(-7, 2), Ok((-3, -1)));
    assert!(nc::div32(1, 0).is_err() && nc::div32(i32::MIN, -1).is_err(), "undefined in C: refused");
    assert!(nc::div64(i64::MIN, -1).is_err());
}

#[test]
fn s8_7_c_0() {
    assert_eq!((<u8 as StdBit>::WIDTH, <u16 as StdBit>::WIDTH, <u32 as StdBit>::WIDTH, <u64 as StdBit>::WIDTH), (8, 16, 32, 64));
}

#[test]
fn s8_7_c_1() {
    assert_eq!(0u16.leading_zeros_(), 16, "W for 0");
    assert_eq!(0u32.trailing_zeros_(), 32);
    assert_eq!(0xF0u8.leading_ones_(), 4);
    assert_eq!(0x0Fu8.trailing_ones_(), 4);
}

#[test]
fn s8_7_c_2() {
    assert_eq!((num::first_leading_one(0x10u8), num::first_leading_one(0u8)), (4, 0));
    assert_eq!((num::first_trailing_one(0x10u8), num::first_trailing_zero(0xFFu8)), (5, 0));
    assert_eq!(num::first_leading_zero(0xC0u8), 3);
}

#[test]
fn s8_7_c_3() {
    assert_eq!((num::count_zeros(0x0Fu8), 0xF0F0u16.count_ones_()), (4, 8));
}

#[test]
fn s8_7_c_4() {
    assert!(num::has_single_bit(64u32) && !num::has_single_bit(0u32) && !num::has_single_bit(6u32));
}

#[test]
fn s8_7_c_5() {
    assert_eq!((num::bit_width(0u64), num::bit_width(1u64), num::bit_width(255u8)), (0, 1, 8));
}

#[test]
fn s8_7_c_6() {
    assert_eq!((0u8.bit_floor_(), 1u8.bit_floor_(), 100u8.bit_floor_()), (0, 1, 64));
}

#[test]
fn s8_7_c_7() {
    assert_eq!((0u8.bit_ceil_(), 3u8.bit_ceil_(), 128u8.bit_ceil_()), (1, 4, 128));
    assert_eq!(129u8.bit_ceil_(), 0, "not representable: 0");
}

/// §8.8: on x86_64 `hton*`/`ntoh*` are byte swaps, each its own inverse; only `htonl`, `htons`,
/// `ntohl` and `ntohs` are exported functions (the `htobe*`/`be*toh`/`htole*`/`le*toh` forms are
/// `<endian.h>` macros): the reference's symbol list (Appendix B) and the products agree.
#[test]
fn s8_8_c_0() {
    use niji_boundary::posix::s15_sockets as so;
    assert_eq!(so::htonl(0x0102_0304), 0x0403_0201);
    assert_eq!(so::htons(0x0102), 0x0201);
    assert_eq!(so::ntohl(0x0403_0201), 0x0102_0304);
    assert_eq!(so::ntohs(0x0201), 0x0102);
    for v in [0u32, 1, 0x8000_0000, 0xdead_beef, u32::MAX] {
        assert_eq!(so::ntohl(so::htonl(v)), v);
        assert_eq!(so::htonl(v).to_ne_bytes(), v.to_be_bytes(), "network order is big-endian");
        let h = v as u16;
        assert_eq!(so::ntohs(so::htons(h)), h);
        assert_eq!(so::htons(h).to_ne_bytes(), h.to_be_bytes());
    }
    // The exported names: in the reference's list, exactly the four.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let versions = std::fs::read_to_string(root.join("spec/abi/versions.tsv")).unwrap();
    let order = |n: &str| (n.starts_with("hto") || n.starts_with("ntoh") || ((n.starts_with("be") || n.starts_with("le")) && n.contains("toh"))) && n.bytes().all(|b| b.is_ascii_alphanumeric());
    let mut names: Vec<&str> = versions.lines().filter_map(|l| l.split('\t').nth(1)).filter(|n| order(n)).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names, ["htonl", "htons", "ntohl", "ntohs"]);
    // And in the products (when built): the same four, no macro form defined as a symbol.
    let lib = root.join("target/niji/libc.a");
    if let Ok(o) = std::process::Command::new("nm").args(["-g", "--defined-only"]).arg(&lib).output()
        && o.status.success() {
            let text = String::from_utf8_lossy(&o.stdout);
            let mut ours: Vec<&str> = text.lines().filter_map(|l| l.split_whitespace().nth(2)).filter(|n| order(n)).collect();
            ours.sort_unstable();
            ours.dedup();
            assert_eq!(ours, ["htonl", "htons", "ntohl", "ntohs"], "libc.a");
        }
}

#[test]
fn s8_9_c_0() {
    assert_eq!((nc::ffs32(0), nc::ffs32(8), nc::ffs32(-1), nc::ffs64(1 << 62)), (0, 4, 1, 63));
}

#[test]
fn s8_10_c_0() {
    let mut out = [0u8; 6];
    let n = num::l64a(0x3F | (2 << 6), &mut out);
    assert_eq!(&out[..n], b"z0", "least significant digit first");
    assert_eq!(num::a64l(&mut Known::new(b"z0")), 0x3F | (2 << 6));
    // Each byte's value is its index in the alphabet (out of it: no digit, 0).
    let alphabet = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    for b in 0..=255u8 {
        let want = alphabet.iter().position(|&x| x == b).map_or(0, |d| d as i64);
        assert_eq!(num::a64l(&mut Known::new(&[b, b'!'])), want, "byte {b:#x}");
    }
    assert_eq!(num::a64l(&mut Known::new(b"zzzzzzzz")), -1, "six digits at most, sign-extended");
    assert_eq!(num::l64a(0x1_0000_0000, &mut out), 0, "only the low 32 bits");
}

/// Part of s8_1_c_0 (STRTOIMAX fast path).
fn short_path_agrees() {
    // STRTOIMAX: the one-pass shapes give parse_i64's value and end, from any head of the text.
    let texts: [&[u8]; 24] = [b"12345", b"0", b"7", b"-42x", b"+9 ", b"abc", b"", b" 12", b"-", b"+", b"- 5", b"0x1f", b"012",
        b"999999999999999999", b"9999999999999999999", b"-9223372036854775808", b"123456789012345678z", b"1.5", b"	-3", b"x12",
        b"00000000000000000000001", b"-0", b"5
", b"0b11"];
    for s in texts {
        for base in [0u32, 10, 16, 2] {
            for d in [Dialect::C99, Dialect::C23] {
                let full = parse_i64(s, base, d);
                for cut in 0..=s.len() {
                    let Some((v, used)) = parse_i64_short(&s[..cut], base, cut == s.len()) else { continue };
                    assert!(full.status == Status::Ok || full.status == Status::NoDigits, "{s:?} {base}");
                    assert_eq!((v, used), (full.value, full.used), "{s:?} base {base} cut {cut}");
                }
            }
        }
    }
    assert_eq!(parse_i64_short(b"12345", 10, true), Some((12345, 5)));
    assert_eq!(parse_i64_short(b"-12x", 0, true), Some((-12, 3)));
    assert_eq!(parse_i64_short(b"name", 10, true), Some((0, 0)));
    assert_eq!(parse_i64_short(b"1234567890123456789", 10, true), None);
}

/// Part of s8_2_c_0 (strtod's bounded head, D-12.37).
fn head_parse_agrees() {
    // A head that decides the parse gives the whole text's value, end and range, at every cut: a rule that
    // trusts a head whose number (or its lookahead: "inity", an exponent, a hex prefix, a NaN's payload) runs
    // past the cut would stop the longest initial substring short.
    let bodies: [&[u8]; 30] = [b"2.5", b"3.14159265358979", b"1e300", b"1e", b"1e+", b"1e+5", b"1e-x", b"inf", b"infinit",
        b"INFINITYx", b"nan", b"nan(123)", b"nan(12", b"-nan(a_b)", b"0x", b"0x1p", b"0x1p+3", b"0x.8", b"0x.", b".5", b".",
        b"0x1.8p-2", b"  -12.5e+3x", b"12345 ", b"0.000000000000000000000000000000000000000000000000000000000001",
        b"123456789012345678901234567890123456789012345678901234567890e-40", b"                                                                    7",
        b"1\xd9\xab5", b"1e400", b"x"];
    let tails: [&[u8]; 6] = [b"", b" tail", b"e", b"e+", b"(", b"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"];
    let mut decided = 0;
    for radix in [&b"."[..], b"\xd9\xab"] {
        for body in bodies {
            for tail in tails {
                let s = [body, tail].concat();
                let full = parse_float_bits(&s, radix, Format::F64, Rounding::Nearest, Dialect::C99);
                for cut in 0..=s.len() {
                    let Some(p) = parse_float_head(&s[..cut], cut == s.len(), radix, Format::F64, Rounding::Nearest, Dialect::C99) else { continue };
                    assert_eq!((p.bits, p.used, p.range), (full.bits, full.used, full.range), "{s:?} cut {cut}");
                    decided += 1;
                }
            }
        }
    }
    assert!(decided > 1000, "the head decides the common shapes: {decided}");
    let long = [&b"12345 "[..], &[b'x'; 58]].concat();
    assert_eq!(parse_float_head(&long, false, b".", Format::F64, Rounding::Nearest, Dialect::C99).map(|p| p.used), Some(5));
    let nan = [&b"nan("[..], &[b'a'; 60]].concat();
    assert_eq!(parse_float_head(&nan, false, b".", Format::F64, Rounding::Nearest, Dialect::C99), None, "a payload may close past the head");
}

#[test]
fn strfrom_huge_precision_bounded_and_fast() {
    // Clauses: s8_4_c_1, s8_4_g_0 (strfrom* precision limit and O(1) bounded output counting).
    assert_eq!(nc::strfrom_spec(b"%.2147483647f").and_then(|s| s.precision), Some(i32::MAX as usize));
    assert!(nc::strfrom_spec(b"%.2147483648f").is_none(), "above INT_MAX");
    assert!(nc::strfrom_spec(b"%.9223372036854775807f").is_none(), "i64::MAX rejected");
    assert!(nc::strfrom_spec(b"%.18446744073709551615f").is_none(), "u64::MAX rejected");
    assert_eq!(nc::strfrom_spec(b"%.1000000000f").and_then(|s| s.precision), Some(1_000_000_000));

    let mut buf = [0xAAu8; 32];
    assert_eq!(nc::strfrom(&mut buf, b"%.1000000000f", nc::from_f64(1.0), Format::F64, N), Ok(1_000_000_002));
    assert_eq!(&buf[..31], b"1.00000000000000000000000000000");
    assert_eq!(buf[31], 0);

    assert_eq!(nc::strfrom(&mut buf, b"%.1000000000e", nc::from_f64(1.0), Format::F64, N), Ok(1_000_000_006));
    assert_eq!(&buf[..31], b"1.00000000000000000000000000000");
    assert_eq!(buf[31], 0);

    assert_eq!(nc::strfrom(&mut buf, b"%.1000000000a", nc::from_f64(1.0), Format::F64, N), Ok(1_000_000_007));
    assert_eq!(&buf[..31], b"0x1.000000000000000000000000000");
    assert_eq!(buf[31], 0);

    assert_eq!(nc::strfrom(&mut buf, b"%.2147483647g", nc::from_f64(1.0), Format::F64, N), Ok(1));
    assert_eq!(&buf[..2], b"1\0");

    assert_eq!(nc::strfrom(&mut buf, b"%.2147483647f", nc::from_f64(1.0), Format::F64, N), Ok(2_147_483_649));
    assert_eq!(nc::strfrom(&mut buf, b"%.9223372036854775807f", nc::from_f64(1.0), Format::F64, N), Err(Errno::EINVAL));
    assert_eq!(nc::strfrom(&mut buf, b"%.18446744073709551615f", nc::from_f64(1.0), Format::F64, N), Err(Errno::EINVAL));
    assert_eq!(nc::strfrom(&mut buf, b"%.2147483648f", nc::from_f64(1.0), Format::F64, N), Err(Errno::EINVAL));
}

#[test]
fn head_parse_split_no_inexact() {
    // Clauses: s8_2_c_0, s8_2_g_0 (an incomplete head must not raise FE_INEXACT speculatively).
    use core::ffi::c_char;
    use niji_boundary::posix::s08_numeric::{strtod, strtof};
    use niji_boundary::posix::s10_math::{feclearexcept, fetestexcept};

    const FE_INEXACT: i32 = 0x20;
    const FE_ALL: i32 = 0x3f;

    for fmt in [Format::F64, Format::F32] {
        for tail in [&b"1.1"[..], b"1.1e", b"1.1e+", b".1", b"0.1", b"0.12"] {
            let head = [&[b' '; 61][..], tail].concat();
            feclearexcept(FE_ALL);
            let got = parse_float_head(core::hint::black_box(head.as_slice()), false, b".", fmt, N, Dialect::C99);
            assert_eq!(core::hint::black_box(got), None, "{tail:?} {fmt:?}");
            assert_eq!(fetestexcept(FE_INEXACT), 0, "incomplete head raised FE_INEXACT for {tail:?} {fmt:?}");
        }
    }
    // End-to-end strtod/strtof on exact inputs split across the 64-byte head boundary.
    for spaces in 59..=65 {
        let mut raw = vec![b' ' as c_char; spaces];
        raw.extend(b"1.1e1\0".iter().map(|&b| b as c_char));
        feclearexcept(FE_ALL);
        assert_eq!(strtod(raw.as_ptr(), None).to_bits(), 11.0f64.to_bits(), "strtod {spaces}+1.1e1");
        assert_eq!(fetestexcept(FE_INEXACT), 0, "strtod raised FE_INEXACT for exact {spaces}+1.1e1");
        feclearexcept(FE_ALL);
        assert_eq!(strtof(raw.as_ptr(), None).to_bits(), 11.0f32.to_bits(), "strtof {spaces}+1.1e1");
        assert_eq!(fetestexcept(FE_INEXACT), 0, "strtof raised FE_INEXACT for exact {spaces}+1.1e1");
    }
    // A complete short inexact token inside a long head still takes the fast path and signals FE_INEXACT.
    let complete = [&b"1.1 "[..], &[b'x'; 60]].concat();
    for (fmt, want_bits) in [(Format::F64, u128::from(1.1f64.to_bits())), (Format::F32, u128::from(1.1f32.to_bits()))] {
        feclearexcept(FE_ALL);
        let p = parse_float_head(core::hint::black_box(complete.as_slice()), false, b".", fmt, N, Dialect::C99).unwrap();
        assert_eq!((core::hint::black_box(p.bits), p.used), (want_bits, 3));
        assert_eq!(fetestexcept(FE_INEXACT), FE_INEXACT, "complete inexact head must raise FE_INEXACT ({fmt:?})");
    }
}

/// §8.12's macros are header text: these tests compile C against the committed `libc-include/` (kept fresh by
/// `cargo xtask headers-gen --check` in `cargo xtask static`) with the build host's compiler, linked with the host
/// C library for `printf` only. `None` (the test prints why and returns) where gcc is absent.
mod sys_param {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;

    pub(crate) fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn cc(lang: &str, flags: &[&str], text: &str, tag: &str, link: bool) -> Result<PathBuf, String> {
        let gcc = if lang == "c++" { "g++" } else { "gcc" };
        let dir = std::env::temp_dir().join(format!("niji-sys-param.{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let src = dir.join(format!("{tag}.{}", if lang == "c++" { "cc" } else { "c" }));
        std::fs::write(&src, text).map_err(|e| e.to_string())?;
        let gccinc = Command::new("gcc").arg("-print-file-name=include").output().map_err(|e| e.to_string())?;
        let exe = dir.join(tag);
        let mut c = Command::new(gcc);
        c.args(flags).args(["-nostdinc", "-isystem"]).arg(root().join("libc-include"));
        c.args(["-isystem", String::from_utf8_lossy(&gccinc.stdout).trim(), "-isystem", "/usr/include/x86_64-linux-gnu", "-isystem", "/usr/include"]);
        if link {
            c.arg("-o").arg(&exe).arg(&src).arg("-lm");
        } else {
            c.arg("-fsyntax-only").arg(&src);
        }
        let out = c.output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(exe) } else { Err(String::from_utf8_lossy(&out.stderr).lines().take(4).collect::<Vec<_>>().join(" | ")) }
    }

    /// Whether the compilers are here; prints why not.
    pub(crate) fn have_gcc() -> bool {
        let ok = ["gcc", "g++"].iter().all(|t| Command::new(t).arg("--version").output().is_ok_and(|o| o.status.success()));
        if !ok {
            eprintln!("skipped: needs gcc and g++ (the macros are compiled, not called)");
        }
        ok
    }

    /// The oracle probe built with libniji's headers and run: (its output, the recorded reference output).
    pub(crate) fn probe() -> &'static (String, String) {
        static P: OnceLock<(String, String)> = OnceLock::new();
        P.get_or_init(|| {
            let src = std::fs::read_to_string(root().join("crates/core/tests/oracle/sys_param_diff.c")).unwrap();
            let built = cc("c", &["-std=gnu17", "-O1"], &src, "probe", true);
            assert!(built.is_ok(), "sys_param_diff.c with libniji's headers: {built:?}");
            let out = Command::new(built.unwrap()).env_clear().output().unwrap();
            assert!(out.status.success(), "probe: {:?}", out.status);
            let reference = std::fs::read_to_string(root().join("spec/behaviour/sys-param.glibc.txt")).unwrap();
            (String::from_utf8(out.stdout).unwrap(), reference)
        })
    }

    /// The probe's lines whose item starts with one of `prefixes`, libniji's beside the reference's.
    pub(crate) fn same(prefixes: &[&str]) {
        let (ours, reference) = probe();
        let pick = |t: &str| t.lines().filter(|l| prefixes.iter().any(|p| l.starts_with(p))).map(String::from).collect::<Vec<_>>();
        let (o, r) = (pick(ours), pick(reference));
        assert!(!r.is_empty(), "no reference line for {prefixes:?}");
        let diff: Vec<String> = r.iter().zip(o.iter().chain(std::iter::repeat(&String::new()))).filter(|(a, b)| a != b).map(|(a, b)| format!("reference `{a}`, libniji `{b}`")).collect();
        assert!(diff.is_empty() && o.len() == r.len(), "sys/param.h {prefixes:?}: {diff:#?} ({} lines, reference {})", o.len(), r.len());
    }

    /// Compiles `text` with `-Wall -Wextra -Werror`; the error lines when it does not.
    pub(crate) fn compiles(lang: &str, flags: &[&str], text: &str, tag: &str) -> Result<(), String> {
        let mut f = vec!["-Wall", "-Wextra", "-Werror"];
        f.extend_from_slice(flags);
        cc(lang, &f, text, tag, false).map(|_| ())
    }
}

/// §8.12 Contract: the nine macros are defined in each accepted feature-test configuration (strict C89 and C99, POSIX,
/// XSI, GNU, C++98 and C++17), the arithmetic ones are integer constant expressions (C `enum`, C++ `constexpr`), the
/// probe's constant-expression lines match the reference's, a program's own `MIN` defined first is replaced and its
/// own `howmany` kept, and a mixed-sign `MIN` is silent under `-Wall -Wextra -Werror`.
#[test]
fn s8_12_c_0() {
    if !sys_param::have_gcc() {
        return;
    }
    let names = ["MIN", "MAX", "howmany", "roundup", "powerof2", "setbit", "clrbit", "isset", "isclr"];
    let shown: String = names.iter().map(|n| format!("#ifndef {n}\n#error \"{n} is not defined\"\n#endif\n")).collect();
    let unit = format!("#include <sys/param.h>\n{shown}enum {{ e = MIN (1, 2) + MAX (1, 2) + howmany (9, 4) + roundup (9, 4) + roundup (9, 3) + powerof2 (8) }};\n");
    let configs: [(&str, &[&str]); 7] = [("c", &["-std=c89"]), ("c", &["-std=c99"]), ("c", &["-std=c99", "-D_POSIX_C_SOURCE=200809L"]), ("c", &["-std=c11", "-D_XOPEN_SOURCE=700"]), ("c", &["-std=gnu17", "-D_GNU_SOURCE"]), ("c++", &["-std=c++98"]), ("c++", &["-std=c++17"])];
    for (i, (lang, flags)) in configs.iter().enumerate() {
        let r = sys_param::compiles(lang, flags, &unit, &format!("vis{i}"));
        assert!(r.is_ok(), "{lang} {flags:?}: {r:?}");
    }
    let cxx = "#include <sys/param.h>\nconstexpr int m = MIN (3, 4) + MAX (1, 2) + howmany (9, 4) + roundup (9, 4) + roundup (9, 3) + powerof2 (8);\nstatic_assert (m == 3 + 2 + 3 + 12 + 9 + 1, \"constexpr\");\n";
    sys_param::compiles("c++", &["-std=c++17"], cxx, "constexpr").unwrap();
    let own = "#define MIN(a, b) 42\n#define howmany(a, b) 43\n#include <sys/param.h>\n_Static_assert (MIN (1, 2) == 1 && howmany (1, 2) == 43, \"own\");\nint f (int a, unsigned b) { return (int) MIN (a, b); }\n";
    sys_param::compiles("c", &["-std=gnu17"], own, "own").unwrap();
    sys_param::same(&["C_", "sizeof c_array"]);
}

/// §8.12 `MIN`, `MAX`: values and result types over int, unsigned, mixed sign, narrow, 64-bit, `size_t`, pointers,
/// floating point with NaN and signed zeros, and how often each operand is evaluated: the probe beside the reference.
#[test]
fn s8_12_c_1() {
    if sys_param::have_gcc() {
        sys_param::same(&["MIN", "MAX"]);
    }
}

/// §8.12 `howmany`: values and types (zero, exact, one over, unsigned, long, mixed, below zero, a negative step,
/// wrap-around) and evaluation counts.
#[test]
fn s8_12_c_2() {
    if sys_param::have_gcc() {
        sys_param::same(&["howmany"]);
    }
}

/// §8.12 `roundup`: values and types with run-time and compile-time steps (power of two, 0, other), below zero,
/// wrap-around, evaluation counts; and the mask of a compile-time power-of-two step is in the type of `x + y`.
#[test]
fn s8_12_c_3() {
    if !sys_param::have_gcc() {
        return;
    }
    sys_param::same(&["roundup"]);
    let wide = "#include <sys/param.h>\n_Static_assert (roundup (0x100000001ul, 8u) == 0x100000008ul, \"64-bit x, 32-bit step\");\n_Static_assert (roundup (0x100000001ull, (unsigned short) 8) == 0x100000008ull, \"narrow step\");\nunsigned long f (unsigned long x) { return roundup (x, 4096u); }\n";
    sys_param::compiles("c", &["-std=gnu17"], wide, "wide").unwrap();
}

/// §8.12 `powerof2`: 0, powers, non-powers, negative, 64-bit, unsigned, narrow; `int` 1 or 0; `x` evaluated twice.
#[test]
fn s8_12_c_4() {
    if sys_param::have_gcc() {
        sys_param::same(&["powerof2"]);
    }
}

/// §8.12 `setbit`, `clrbit`, `isset`, `isclr`: bits of unsigned char, int and signed char arrays, index types,
/// the values and types of all four, evaluation counts.
#[test]
fn s8_12_c_5() {
    if sys_param::have_gcc() {
        sys_param::same(&["NBBY", "bits[", "ia[", "sc[", "setbit", "clrbit", "isset", "isclr"]);
    }
}
