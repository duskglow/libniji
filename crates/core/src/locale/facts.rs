//! The facts the hot paths need from a locale, derived once (EFFICIENT-BY-CONSTRUCTION pillar 3,
//! "derive once").
//!
//! Two records, by when they are needed:
//! - [`Numeric`]: `LC_NUMERIC`'s narrow strings, a [`Locale`] field that
//!   [`Locale::with`](super::Locale::with) sets (LV-1), as `printf` and `strtod` read them on every
//!   call straight from the locale.
//! - [`Facts`]: everything else, kept with the locale's item [`Tables`](super::Tables): built when
//!   the locale is interned ([`super::view::LocaleView::new`]), once per distinct locale, in the
//!   memory the tables live in; the built-in locales' are constants (a test checks them against
//!   the derivation). It is first-use data: the start-up `"C"` objects only point at it, so it
//!   adds nothing to the written start-up data (D-X.138's data bins).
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

/// A locale's facts kept with its item tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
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
}
