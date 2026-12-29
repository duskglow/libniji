//! Typed locale item keys: outside the locale module, an item is read only through a [`Key`]
//! (D-7.26). A key is one of the named items below or the `nl_item` a C interface was given
//! ([`Key::nl_item`]); only this module turns one into a category and an index, so a read by
//! category and index number (`Locale::item`, `Tab::get`, `Category::item`) does not compile
//! anywhere else. A fact a hot path needs is a field of the record ([`super::facts`]), not a
//! key read per call.
//!
//! A raw read from outside does not compile:
//!
//! ```compile_fail,E0624
//! let _ = niji::locale::Locale::C.item(niji::locale::file::Cat::Numeric, 0);
//! ```
//!
//! ```compile_fail,E0624
//! let _ = niji::locale::Locale::C.string(niji::locale::file::Cat::Numeric, 0);
//! ```
//!
//! ```compile_fail,E0061
//! let _ = niji::locale::Locale::C.langinfo(niji::locale::file::Cat::Numeric, 0);
//! ```
//!
//! ```compile_fail,E0423
//! let _ = niji::locale::Locale::C.langinfo(niji::locale::key::Key(0x10000));
//! ```
//!
//! ```compile_fail,E0624
//! let _ = niji::locale::Locale::C.table(niji::locale::file::Cat::Numeric).unwrap().get(0);
//! ```
//!
//! ```compile_fail,E0624
//! use niji::locale::{file::Cat, Data};
//! let l = niji::locale::Locale::C;
//! if let Data::File(f) = l.data(Cat::Numeric) { let _ = f.item(0); }
//! ```
//!
//! ```compile_fail,E0061
//! let v = niji::locale::view::LocaleView::new(niji::locale::Locale::C, 1, &|_, _| None).unwrap();
//! let _ = v.entry(1, 0);
//! ```
//!
//! An `LC_TIME` key is made only here, and the one-category read takes no other category's key:
//!
//! ```compile_fail,E0423
//! let _ = niji::locale::Locale::C.langinfo_string_in(niji::locale::key::TimeKey(40));
//! ```
//!
//! ```compile_fail,E0308
//! let _ = niji::locale::Locale::C.langinfo_string_in(niji::locale::key::RADIXCHAR);
//! ```
//!
//! The same reads through a key compile (so the blocks above fail for the route, not a typo):
//!
//! ```
//! use niji::locale::{key, view::LocaleView, Item, Locale};
//! assert_eq!(Locale::C.langinfo_string(key::RADIXCHAR), b".");
//! assert_eq!(Locale::C.langinfo(key::Key::nl_item(0x10000)), Item::Bytes(b".\0"));
//! let v = LocaleView::new(Locale::C, 1, &|_, _| None).unwrap();
//! assert_eq!(v.entry(key::RADIXCHAR), Some(Item::Bytes(b".\0")));
//! assert_eq!(Locale::C.langinfo_string_in(key::D_T_FMT), b"%a %b %e %H:%M:%S %Y");
//! ```

use super::file::Cat;

/// One locale item: a category number above 16 bits and an index below, as an `nl_item`
/// packs them. Made only by this module (the named keys) or from a C interface's `nl_item`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(u32);

impl Key {
    /// The key a C interface (`nl_langinfo`, `nl_langinfo_l`) was given, its bits as they are:
    /// a negative item, an unknown category or an index past the table reads as no item.
    #[inline]
    pub const fn nl_item(item: i32) -> Key {
        Key(u32::from_ne_bytes(item.to_ne_bytes()))
    }

    /// The category whose locale name this key asks for (`_NL_LOCALE_NAME(category)`: index
    /// 0xffff), `None` for every other key.
    pub fn locale_name(self) -> Option<Cat> {
        if self.0 & 0xffff == 0xffff { self.cat() } else { None }
    }

    pub(super) const fn of(number: u32, index: u32) -> Key {
        Key((number << 16) | (index & 0xffff))
    }

    /// The category number (the bits above 16; `LC_ALL` and non-categories included).
    #[inline]
    pub(super) const fn number(self) -> u32 {
        self.0 >> 16
    }

    /// The item index within the category.
    #[inline]
    pub(super) fn index(self) -> usize {
        usize::try_from(self.0 & 0xffff).unwrap_or(usize::MAX)
    }

    /// The category, `None` for `LC_ALL` and a number that is no category.
    #[inline]
    pub(super) fn cat(self) -> Option<Cat> {
        Cat::from_number(i32::try_from(self.number()).ok()?)
    }
}

/// An `LC_TIME` item: its category is the type, so the strftime/strptime view reads it with no
/// category check ([`super::Locale::langinfo_in`]). Made only by this module (the named keys).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeKey(usize);

impl TimeKey {
    /// The item index within `LC_TIME`.
    #[inline]
    pub(super) const fn index(self) -> usize {
        self.0
    }
}

impl From<TimeKey> for Key {
    #[allow(clippy::as_conversions)] // the named `LC_TIME` indices are below 0xffff
    fn from(k: TimeKey) -> Key {
        Key::of(TIME, k.0 as u32)
    }
}

/// `N` consecutive `LC_TIME` items from `first`.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // a const fn: `i < N`, and `first + i` is a few hundred at most
const fn time_run<const N: usize>(first: usize) -> [TimeKey; N] {
    let mut out = [TimeKey(0); N];
    let mut i = 0;
    while i < N {
        out[i] = TimeKey(first + i);
        i += 1;
    }
    out
}

/// `n` consecutive items of category number `number` from `first`.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions)] // a const fn: `i < N`, and `first + i` is a few hundred at most
const fn run<const N: usize>(number: u32, first: u32) -> [Key; N] {
    let mut out = [Key(0); N];
    let mut i = 0;
    while i < N {
        out[i] = Key::of(number, first + i as u32);
        i += 1;
    }
    out
}

const NUMERIC: u32 = 1;
const TIME: u32 = 2;
const MONETARY: u32 = 4;
const MESSAGES: u32 = 5;

/// `RADIXCHAR` (`LC_NUMERIC` `decimal_point`).
pub const RADIXCHAR: Key = Key::of(NUMERIC, 0);
/// Numeric digit-group delimiter string key in `LC_NUMERIC`.
pub const THOUSEP: Key = Key::of(NUMERIC, 1);
/// Numeric digit-cluster widths key in `LC_NUMERIC`.
pub const GROUPING: Key = Key::of(NUMERIC, 2);

/// `LC_TIME`'s `ABDAY_1`..`ABDAY_7` (Sunday first).
pub const ABDAY: [TimeKey; 7] = time_run(0);
/// Full localized weekday name keys starting at Sunday.
pub const DAY: [TimeKey; 7] = time_run(7);
/// Abbreviated localized calendar month keys from January to December.
pub const ABMON: [TimeKey; 12] = time_run(14);
/// Full localized calendar month keys from January to December.
pub const MON: [TimeKey; 12] = time_run(26);
/// `AM_STR`.
pub const AM_STR: TimeKey = TimeKey(38);
/// `PM_STR`.
pub const PM_STR: TimeKey = TimeKey(39);
/// `D_T_FMT`.
pub const D_T_FMT: TimeKey = TimeKey(40);
/// `D_FMT`.
pub const D_FMT: TimeKey = TimeKey(41);
/// `T_FMT`.
pub const T_FMT: TimeKey = TimeKey(42);
/// Localized 12-hour clock format template key.
pub const T_FMT_AMPM: TimeKey = TimeKey(43);
/// `ERA`: the era entries, NUL-separated.
pub const ERA: TimeKey = TimeKey(44);
/// Alternative calendar date format template key.
pub const ERA_D_FMT: TimeKey = TimeKey(46);
/// `ALT_DIGITS`: the alternative digit symbols, NUL-separated.
pub const ALT_DIGITS: TimeKey = TimeKey(47);
/// Alternative calendar combined date-and-time template key.
pub const ERA_D_T_FMT: TimeKey = TimeKey(48);
/// Alternative calendar time-of-day format template key.
pub const ERA_T_FMT: TimeKey = TimeKey(49);
/// `_NL_TIME_ERA_NUM_ENTRIES`: the number of era entries (a word).
pub const ERA_NUM_ENTRIES: TimeKey = TimeKey(50);
/// `_NL_TIME_CODESET`: the encoding of the category's strings.
pub const TIME_CODESET: TimeKey = TimeKey(110);
/// `ALTMON_1`..`ALTMON_12` (nominative month names).
pub const ALTMON: [TimeKey; 12] = time_run(111);
/// Standalone abbreviated calendar month keys (`%Ob`).
pub const ABALTMON: [TimeKey; 12] = time_run(135);

/// Three-letter ISO 4217 code plus separator in `LC_MONETARY`.
pub const INT_CURR_SYMBOL: Key = Key::of(MONETARY, 0);
/// Local monetary unit glyph key in `LC_MONETARY`.
pub const CURRENCY_SYMBOL: Key = Key::of(MONETARY, 1);
/// Monetary fractional radix character key in `LC_MONETARY`.
pub const MON_DECIMAL_POINT: Key = Key::of(MONETARY, 2);
/// Monetary digit-group delimiter key in `LC_MONETARY`.
pub const MON_THOUSANDS_SEP: Key = Key::of(MONETARY, 3);
/// Monetary integer digit-cluster widths key in `LC_MONETARY`.
pub const MON_GROUPING: Key = Key::of(MONETARY, 4);
/// Sign string for non-negative currency amounts in `LC_MONETARY`.
pub const POSITIVE_SIGN: Key = Key::of(MONETARY, 5);
/// Sign string for negative currency amounts in `LC_MONETARY`.
pub const NEGATIVE_SIGN: Key = Key::of(MONETARY, 6);
/// Decimal places for international currency formatting.
pub const INT_FRAC_DIGITS: Key = Key::of(MONETARY, 7);
/// Decimal places for local currency formatting.
pub const FRAC_DIGITS: Key = Key::of(MONETARY, 8);
/// `P_CS_PRECEDES`, `P_SEP_BY_SPACE`, `P_SIGN_POSN`: a national positive amount's placement.
pub const P_PLACEMENT: [Key; 3] = [Key::of(MONETARY, 9), Key::of(MONETARY, 10), Key::of(MONETARY, 13)];
/// `N_CS_PRECEDES`, `N_SEP_BY_SPACE`, `N_SIGN_POSN`: national negative.
pub const N_PLACEMENT: [Key; 3] = [Key::of(MONETARY, 11), Key::of(MONETARY, 12), Key::of(MONETARY, 14)];
/// `INT_P_CS_PRECEDES`, `INT_P_SEP_BY_SPACE`, `INT_P_SIGN_POSN`: international positive.
pub const INT_P_PLACEMENT: [Key; 3] = [Key::of(MONETARY, 16), Key::of(MONETARY, 17), Key::of(MONETARY, 20)];
/// `INT_N_CS_PRECEDES`, `INT_N_SEP_BY_SPACE`, `INT_N_SIGN_POSN`: international negative.
pub const INT_N_PLACEMENT: [Key; 3] = [Key::of(MONETARY, 18), Key::of(MONETARY, 19), Key::of(MONETARY, 21)];
/// `struct lconv`'s 14 monetary chars, in member order (`int_frac_digits` .. `int_n_sign_posn`):
/// items 7..=14 and 16..=21.
pub const LCONV_CHARS: [Key; 14] = {
    let (a, b) = (run::<8>(MONETARY, 7), run::<6>(MONETARY, 16));
    [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], b[0], b[1], b[2], b[3], b[4], b[5]]
};

/// Extended regular expression matching affirmative responses.
pub const YESEXPR: Key = Key::of(MESSAGES, 0);
/// `NOEXPR`.
pub const NOEXPR: Key = Key::of(MESSAGES, 1);

#[cfg(test)]
mod tests {
    use super::*;

    /// D-7.10: a key from a C `nl_item` reads the category and index the bits name (category
    /// above 16 bits); `LC_ALL`, an unknown category and a negative item name no category; only
    /// index 0xffff of a category is its name item.
    #[test]
    fn nl_item_bits() {
        assert_eq!((Key::nl_item(0x2_0005).cat(), Key::nl_item(0x2_0005).index()), (Some(Cat::Time), 5));
        assert_eq!(Key::nl_item(0x7_0001).cat(), Some(Cat::Paper));
        for bad in [0x6_0000, 0xd_0000, -1, i32::MIN] {
            assert_eq!(Key::nl_item(bad).cat(), None, "{bad:#x}");
        }
        assert_eq!(Key::nl_item(0x4_ffff).locale_name(), Some(Cat::Monetary));
        assert_eq!(Key::nl_item(0x6_ffff).locale_name(), None);
        assert_eq!(Key::nl_item(0x4_fffe).locale_name(), None);
        let abmon12 = Key::from(ABMON[11]);
        assert_eq!((abmon12.cat(), abmon12.index(), ABMON[11].index()), (Some(Cat::Time), 25, 25));
        assert_eq!(LCONV_CHARS.map(Key::index), [7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 20, 21]);
    }
}
