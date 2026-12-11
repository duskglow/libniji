//! The facts the hot paths need from a locale, derived once where the locale is built
//! (EBC-DERIVE-ONCE; EFFICIENT-BY-CONSTRUCTION pillar 3, "derive once").
//!
//! [`Locale::with`](super::Locale::with) derives the facts of the category it sets ([`derive`]),
//! so `setlocale` and `newlocale` pay for them once per category they load; the built-in locales
//! hold constants ([`C_NUMERIC`], [`Bits::C`], [`Bits::C_UTF8`]; a test checks them against the
//! derivation), so the start builds nothing. Readers outside the `niji` crate get these facts,
//! never the raw items: [`Locale::item`](super::Locale::item) and
//! [`Locale::string`](super::Locale::string) are private to it, and `cargo xtask static`'s
//! `memo-sites` check lists the category views inside it that still read items. A new fact a hot
//! path needs is a field here, not a memo beside the call.
//!
//! Size: every `Locale` carries these (the start-up `"C"` objects too, a written start-up data
//! bin), so the `LC_TIME` facts and the wide radix's kind are one byte ([`Bits`]), which the
//! compiler places in `Locale`'s padding, and the wide words are two `u32`.

use super::file::Cat;
use super::{Item, Locale};
use crate::text::Encoding;
use crate::time::lctime::Time;

/// `LC_NUMERIC`'s facts: the strings with their terminators stripped, and the wide words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Numeric {
    /// `RADIXCHAR` (`DECIMAL_POINT`).
    pub(super) radix: &'static [u8],
    /// `THOUSEP`.
    pub(super) thousands: &'static [u8],
    /// `GROUPING`.
    pub(super) grouping: &'static [u8],
    /// `_NL_NUMERIC_DECIMAL_POINT_WC`'s word (0 when the item is not a word: [`Bits::wradix_word`]).
    pub(super) wradix: u32,
    /// `_NL_NUMERIC_THOUSANDS_SEP_WC`'s word, 0 when the item is not one (or there is none).
    pub(super) wthousands: u32,
}

/// The built-in locales' `LC_NUMERIC` facts (the same for `"C"` and `"C.UTF-8"`).
pub(super) const C_NUMERIC: Numeric = Numeric { radix: b".", thousands: b"", grouping: b"", wradix: 0x2E, wthousands: 0 };

/// `LC_TIME`'s facts that `strftime` and `strptime` used to derive on every call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeFacts {
    /// The encoding of the category's strings (`_NL_TIME_CODESET`), `None` when it is not a
    /// built-in one (the caller then uses `LC_CTYPE`'s).
    pub encoding: Option<Encoding>,
    /// Whether the locale has an era entry that parses.
    pub eras: bool,
    /// Whether the locale has an alternative digit symbol.
    pub alt_digits: bool,
}

/// The one-byte facts: bits 0-1 the `LC_TIME` strings' encoding (0 none, 1 ASCII, 2 UTF-8,
/// 3 Latin-1), bit 2 eras, bit 3 alternative digits, bit 4 the wide radix item is a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bits(u8);

const ERAS: u8 = 1 << 2;
const ALT: u8 = 1 << 3;
const WRADIX_WORD: u8 = 1 << 4;

impl Bits {
    /// `"C"`: ASCII names, no eras or alternative digits, the radix word `.`.
    pub(super) const C: Bits = Bits(1 | WRADIX_WORD);
    /// `"C.UTF-8"`: UTF-8 names, otherwise as `"C"`.
    pub(super) const C_UTF8: Bits = Bits(2 | WRADIX_WORD);

    /// The `LC_TIME` facts.
    pub(super) fn time(self) -> TimeFacts {
        let encoding = match self.0 & 3 {
            1 => Some(Encoding::Ascii),
            2 => Some(Encoding::Utf8),
            3 => Some(Encoding::Latin1),
            _ => None,
        };
        TimeFacts { encoding, eras: self.0 & ERAS != 0, alt_digits: self.0 & ALT != 0 }
    }

    /// Whether `_NL_NUMERIC_DECIMAL_POINT_WC` is a word.
    pub(super) fn wradix_word(self) -> bool {
        self.0 & WRADIX_WORD != 0
    }

    fn set(&mut self, bit: u8, on: bool) {
        self.0 = if on { self.0 | bit } else { self.0 & !bit };
    }
}

/// Derive the facts of category `cat` of `l` again, the others kept: what
/// [`Locale::with`](super::Locale::with) does after it sets `cat`.
pub(super) fn derive(l: &mut Locale, cat: Cat) {
    match cat {
        Cat::Numeric => {
            let (wradix, word) = match l.item(Cat::Numeric, 3) {
                Item::Word(w) => (w, true),
                Item::Bytes(_) => (0, false),
            };
            let wthousands = match l.item(Cat::Numeric, 4) {
                Item::Word(w) => w,
                Item::Bytes(_) => 0,
            };
            l.numeric = Numeric { radix: l.string(Cat::Numeric, 0), thousands: l.string(Cat::Numeric, 1), grouping: l.string(Cat::Numeric, 2), wradix, wthousands };
            l.bits.set(WRADIX_WORD, word);
        }
        Cat::Time => {
            let t = Time::of(l);
            let code = match t.encoding() {
                Some(Encoding::Ascii) => 1,
                Some(Encoding::Utf8) => 2,
                Some(Encoding::Latin1) => 3,
                // A charmap encoding is not a built-in one (`builtin_charset` never returns it).
                Some(Encoding::Charmap(_)) | None => 0,
            };
            let (eras, alt) = (t.has_eras(), t.alt_digits().next().is_some());
            l.bits.0 = (l.bits.0 & !3) | code;
            l.bits.set(ERAS, eras);
            l.bits.set(ALT, alt);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No spec clause: the built-in locales' constant facts are the ones the derivation makes,
    /// so the start needs no derivation (EBC-DERIVE-ONCE).
    #[test]
    fn builtin_facts_are_the_derived_ones() {
        for (l, bits) in [(Locale::C, Bits::C), (Locale::c_utf8(b"C.UTF-8"), Bits::C_UTF8)] {
            assert_eq!((l.numeric, l.bits), (C_NUMERIC, bits));
            let mut d = l;
            for &c in Cat::ALL.iter() {
                derive(&mut d, c);
            }
            assert_eq!((d.numeric, d.bits), (C_NUMERIC, bits));
        }
    }
}
