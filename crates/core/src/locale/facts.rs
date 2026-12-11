//! The facts the hot paths need from a locale, derived once where the locale is built
//! (EBC-DERIVE-ONCE; EFFICIENT-BY-CONSTRUCTION pillar 3, "derive once").
//!
//! [`Locale::with`](super::Locale::with) derives the facts of the category it sets, so
//! `setlocale` and `newlocale` pay for them once per category they load; [`Facts::C`] and
//! [`Facts::C_UTF8`] are constants (a test checks them against the derivation), so the start
//! builds nothing. Readers outside the locale module get these fields, never the raw items:
//! [`Locale::item`](super::Locale::item) and [`Locale::string`](super::Locale::string) are
//! private to the `niji` crate, and `cargo xtask static`'s `memo-sites` check lists the category
//! views inside it that still read items (the `LC_TIME` names, `LC_MONETARY`'s conventions).
//! A new fact a hot path needs is a field here, not a memo beside the call.

use super::file::Cat;
use super::{Item, Locale};
use crate::text::Encoding;
use crate::time::lctime::Time;

/// `LC_NUMERIC`'s facts: the strings with their terminators stripped, and the wide items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Numeric {
    /// `RADIXCHAR` (`DECIMAL_POINT`).
    pub(super) radix: &'static [u8],
    /// `THOUSEP`.
    pub(super) thousands: &'static [u8],
    /// `GROUPING`.
    pub(super) grouping: &'static [u8],
    /// `_NL_NUMERIC_DECIMAL_POINT_WC`: the word, `None` when the item is not one.
    pub(super) wradix: Option<u32>,
    /// `_NL_NUMERIC_THOUSANDS_SEP_WC`: the word, 0 when the item is not one (or none).
    pub(super) wthousands: u32,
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

/// The derived facts of a locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    pub(super) numeric: Numeric,
    pub(super) time: TimeFacts,
}

/// The built-in locales' `LC_NUMERIC` facts (the same for `"C"` and `"C.UTF-8"`).
const C_NUMERIC: Numeric = Numeric { radix: b".", thousands: b"", grouping: b"", wradix: Some(0x2E), wthousands: 0 };

impl Facts {
    /// The `"C"` locale's facts.
    pub(super) const C: Facts = Facts { numeric: C_NUMERIC, time: TimeFacts { encoding: Some(Encoding::Ascii), eras: false, alt_digits: false } };

    /// The `"C.UTF-8"` locale's facts.
    pub(super) const C_UTF8: Facts = Facts { numeric: C_NUMERIC, time: TimeFacts { encoding: Some(Encoding::Utf8), eras: false, alt_digits: false } };

    /// The facts of category `cat` of `l` derived again, the others kept: what
    /// [`Locale::with`](super::Locale::with) stores after it sets `cat`.
    pub(super) fn derive(mut self, l: &Locale, cat: Cat) -> Facts {
        match cat {
            Cat::Numeric => self.numeric = numeric(l),
            Cat::Time => self.time = time(l),
            _ => {}
        }
        self
    }
}

fn numeric(l: &Locale) -> Numeric {
    Numeric {
        radix: l.string(Cat::Numeric, 0),
        thousands: l.string(Cat::Numeric, 1),
        grouping: l.string(Cat::Numeric, 2),
        wradix: match l.item(Cat::Numeric, 3) {
            Item::Word(w) => Some(w),
            Item::Bytes(_) => None,
        },
        wthousands: match l.item(Cat::Numeric, 4) {
            Item::Word(w) => w,
            Item::Bytes(_) => 0,
        },
    }
}

fn time(l: &Locale) -> TimeFacts {
    let t = Time::of(l);
    TimeFacts { encoding: t.encoding(), eras: t.has_eras(), alt_digits: t.alt_digits().next().is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No spec clause: the built-in locales' constant facts are the ones the derivation makes,
    /// so the start needs no derivation (EBC-DERIVE-ONCE).
    #[test]
    fn builtin_facts_are_the_derived_ones() {
        let all = |l: &Locale| Cat::ALL.iter().fold(Facts::C, |f, &c| f.derive(l, c));
        assert_eq!(all(&Locale::C), Facts::C);
        assert_eq!(Locale::C.facts, Facts::C);
        let u = Locale::c_utf8(b"C.UTF-8");
        assert_eq!(all(&u), Facts::C_UTF8);
        assert_eq!(u.facts, Facts::C_UTF8);
    }
}
