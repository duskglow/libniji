//! The facts the hot paths need from a locale, derived once (EFFICIENT-BY-CONSTRUCTION pillar 3,
//! "derive once").
//!
//! Two records, by when they are needed:
//! - [`Numeric`]: `LC_NUMERIC`'s narrow strings, a [`Locale`] field that
//!   [`Locale::with`](super::Locale::with) sets (LV-1), as `printf` and `strtod` read them on every
//!   call straight from the locale.
//! - [`Facts`]: everything else, kept with the locale's item [`Tables`](super::Tables) ([`At`]):
//!   an interned locale's in a [`Cell`] beside its tables that the first reader fills, once per
//!   distinct locale (a racing second reader stores the same words); the built-in locales' are
//!   constants in their read-only tables (a test checks them against the derivation). It is
//!   first-use data: `setlocale` derives nothing, and the start-up `"C"` objects only point at it,
//!   so it adds nothing to the start-up text or written data.
//!
//! Readers outside the `niji` crate get these facts, never the raw items:
//! [`Locale::item`](super::Locale::item) and [`Locale::string`](super::Locale::string) are
//! private to it, and `cargo xtask static`'s `memo-sites` check lists the category views inside
//! it that still read items. A new fact a hot path needs is a field here, not a memo beside the
//! call.

use super::file::Cat;
use super::{Data, Item, Locale};
use crate::text::Encoding;
use crate::time::lctime::Time;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}};

/// `LC_NUMERIC`'s strings with their terminators stripped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Numeric {
    /// `RADIXCHAR` (`DECIMAL_POINT`).
    pub(super) radix: &'static [u8],
    /// `THOUSEP`.
    pub(super) thousands: &'static [u8],
    /// `GROUPING`.
    pub(super) grouping: &'static [u8],
}

/// The built-in locales' `LC_NUMERIC` strings (the same for `"C"` and `"C.UTF-8"`).
pub(super) const C_NUMERIC: Numeric = Numeric { radix: b".", thousands: b"", grouping: b"" };

impl Numeric {
    /// The strings of `l`'s `LC_NUMERIC`.
    pub(super) fn of(l: &Locale) -> Numeric {
        Numeric { radix: l.string(Cat::Numeric, 0), thousands: l.string(Cat::Numeric, 1), grouping: l.string(Cat::Numeric, 2) }
    }
}

/// `LC_TIME`'s facts that `strftime` and `strptime` read.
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

/// A locale's facts kept with its item tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Facts {
    /// `_NL_NUMERIC_DECIMAL_POINT_WC`'s word, `None` when the item is not a word.
    pub(super) wradix: Option<u32>,
    /// `_NL_NUMERIC_THOUSANDS_SEP_WC`'s word, 0 when the item is not one (or there is none).
    pub(super) wthousands: u32,
    /// The `LC_TIME` facts.
    pub(super) time: TimeFacts,
}

impl Facts {
    /// `"C"`: ASCII names, no eras or alternative digits, the radix word `.`.
    pub(super) const C: Facts = Facts { wradix: Some(0x2E), wthousands: 0, time: TimeFacts { encoding: Some(Encoding::Ascii), eras: false, alt_digits: false } };
    /// `"C.UTF-8"`: UTF-8 names, otherwise as `"C"`.
    pub(super) const C_UTF8: Facts = Facts { time: TimeFacts { encoding: Some(Encoding::Utf8), eras: false, alt_digits: false }, ..Facts::C };

    /// The facts of `l`: a built-in category's are the constants above, a compiled one's read
    /// from its items.
    pub(super) fn derive(l: &Locale) -> Facts {
        let (wradix, wthousands) = match l.data(Cat::Numeric) {
            Data::C | Data::CUtf8 => (Facts::C.wradix, Facts::C.wthousands),
            Data::File(_) => wide_words(l),
        };
        let time = match l.data(Cat::Time) {
            Data::C => Facts::C.time,
            Data::CUtf8 => Facts::C_UTF8.time,
            Data::File(_) => time_facts(l),
        };
        Facts { wradix, wthousands, time }
    }
}

/// The bits of [`Cell`]: 0-1 the `LC_TIME` strings' encoding (0 none, 1 ASCII, 2 UTF-8,
/// 3 Latin-1), then eras, alternative digits, the wide radix item is a word, and filled.
const ERAS: u32 = 1 << 2;
const ALT: u32 = 1 << 3;
const WRADIX_WORD: u32 = 1 << 4;
const FILLED: u32 = 1 << 5;

/// A locale's [`Facts`], filled at the first read: the two words, then the bits that say it is
/// filled (release; a reader acquires them before it reads the words).
#[derive(Debug)]
pub(crate) struct Cell {
    /// `wradix` (0 when not a word) in the low half, `wthousands` in the high half.
    words: AtomicU64,
    bits: AtomicU32,
}

impl Cell {
    /// A cell the first reader fills.
    pub(super) const fn new() -> Cell {
        Cell { words: AtomicU64::new(0), bits: AtomicU32::new(0) }
    }

    /// The facts of `l`, whose item tables hold this cell.
    #[inline]
    pub(super) fn get(&self, l: &Locale) -> Facts {
        let bits = self.bits.load(Acquire);
        if bits & FILLED != 0 { unpack(self.words.load(Relaxed), bits) } else { self.fill(l) }
    }

    #[cold]
    #[inline(never)]
    fn fill(&self, l: &Locale) -> Facts {
        let f = Facts::derive(l);
        let (words, bits) = pack(f);
        self.words.store(words, Relaxed);
        self.bits.store(bits, Release);
        f
    }
}

/// Where a locale's [`Facts`] are: packed constants (the built-in tables stay read-only, as
/// start-up reads them) or an interned locale's [`Cell`].
#[derive(Clone, Copy, Debug)]
pub(crate) enum At {
    /// The words and bits of [`Cell`], filled.
    Known(u64, u32),
    /// A cell the first reader fills.
    Cell(&'static Cell),
}

impl At {
    /// Constant facts.
    pub(super) const fn known(f: Facts) -> At {
        let (words, bits) = pack(f);
        At::Known(words, bits)
    }

    /// The facts of `l`, whose item tables hold this.
    #[inline]
    pub(super) fn get(self, l: &Locale) -> Facts {
        match self {
            At::Known(words, bits) => unpack(words, bits),
            At::Cell(c) => c.get(l),
        }
    }
}

const fn pack(f: Facts) -> (u64, u32) {
    let (wradix, word) = match f.wradix {
        Some(w) => (w, WRADIX_WORD),
        None => (0, 0),
    };
    let code = match f.time.encoding {
        Some(Encoding::Ascii) => 1,
        Some(Encoding::Utf8) => 2,
        Some(Encoding::Latin1) => 3,
        _ => 0,
    };
    let eras = if f.time.eras { ERAS } else { 0 };
    let alt = if f.time.alt_digits { ALT } else { 0 };
    let ([r0, r1, r2, r3], [t0, t1, t2, t3]) = (wradix.to_le_bytes(), f.wthousands.to_le_bytes());
    (u64::from_le_bytes([r0, r1, r2, r3, t0, t1, t2, t3]), code | eras | alt | word | FILLED)
}

fn unpack(words: u64, bits: u32) -> Facts {
    let encoding = match bits & 3 {
        1 => Some(Encoding::Ascii),
        2 => Some(Encoding::Utf8),
        3 => Some(Encoding::Latin1),
        _ => None,
    };
    let [w0, w1, w2, w3, t0, t1, t2, t3] = words.to_le_bytes();
    let wradix = (bits & WRADIX_WORD != 0).then_some(u32::from_le_bytes([w0, w1, w2, w3]));
    Facts { wradix, wthousands: u32::from_le_bytes([t0, t1, t2, t3]), time: TimeFacts { encoding, eras: bits & ERAS != 0, alt_digits: bits & ALT != 0 } }
}

/// `LC_NUMERIC`'s wide radix and thousands-separator words, from the items.
fn wide_words(l: &Locale) -> (Option<u32>, u32) {
    let wradix = match l.item(Cat::Numeric, 3) {
        Item::Word(w) => Some(w),
        Item::Bytes(_) => None,
    };
    let wthousands = match l.item(Cat::Numeric, 4) {
        Item::Word(w) => w,
        Item::Bytes(_) => 0,
    };
    (wradix, wthousands)
}

/// `LC_TIME`'s facts, from the items.
fn time_facts(l: &Locale) -> TimeFacts {
    let t = Time::of(l);
    // A charmap encoding is not a built-in one (`builtin_charset` never returns it).
    let encoding = t.encoding().filter(|e| !matches!(e, Encoding::Charmap(_)));
    TimeFacts { encoding, eras: t.has_eras(), alt_digits: t.alt_digits().next().is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No spec clause: the built-in locales' constant facts are the ones the derivation makes
    /// from their items, so neither the start nor interning them derives anything.
    #[test]
    fn builtin_facts_are_the_derived_ones() {
        for (l, facts) in [(Locale::C, Facts::C), (Locale::c_utf8(b"C.UTF-8"), Facts::C_UTF8)] {
            assert_eq!(l.numeric, C_NUMERIC);
            assert_eq!(l.facts(), facts);
            assert_eq!(Numeric::of(&l), C_NUMERIC);
            let (wradix, wthousands) = wide_words(&l);
            assert_eq!(Facts { wradix, wthousands, time: time_facts(&l) }, facts);
        }
    }

    /// No spec clause: a cell gives back every fact it was filled with, whole words included (a
    /// locale file's words are untrusted, any 32 bits), and an empty cell fills from its locale.
    #[test]
    fn cell_keeps_every_fact() {
        let time = |encoding, eras, alt_digits| TimeFacts { encoding, eras, alt_digits };
        for f in [
            Facts::C,
            Facts::C_UTF8,
            Facts { wradix: None, wthousands: u32::MAX, time: time(None, true, false) },
            Facts { wradix: Some(u32::MAX), wthousands: 0x202F, time: time(Some(Encoding::Latin1), false, true) },
            Facts { wradix: Some(0), wthousands: 0, time: time(Some(Encoding::Utf8), true, true) },
        ] {
            assert_eq!(At::known(f).get(&Locale::C), f);
        }
        let l = Locale::c_utf8(b"C.UTF-8");
        let cell = Cell::new();
        assert_eq!((cell.get(&l), cell.get(&l)), (Facts::C_UTF8, Facts::C_UTF8));
    }
}
