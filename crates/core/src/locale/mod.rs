//! Locale objects (spec §7). Every locale-sensitive function takes a `&Locale` (D-7.1).
//!
//! A [`Locale`] is twelve categories, each the built-in `"C"`, the built-in `"C.UTF-8"`, or a
//! compiled category file (D-7.2, Appendix D.1), with its name. Locale data is never unmapped
//! (D-7.7), so a `Locale` is a small `Copy` value over `'static` data; the process-wide and
//! per-thread selections live in `niji-legacy` (D-7.8). Loading reaches the file system only
//! through a [`Source`], which the POSIX layer implements with read-only mappings.

pub mod archive;
pub mod classes;
mod builtin_items;
pub mod collate;
pub mod ctype;
pub mod facts;
pub mod file;
pub mod key;
pub mod name;
pub mod table3;
pub mod view;

use collate::{Collate, Collation};
use crate::text::{self as source, Held};
use ctype::CtypeFile;
use file::{Cat, Category};
use key::{Key, TimeKey};

/// One `nl_langinfo` item: a word (returned as a value) or bytes (returned by address).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A word item (Appendix D.1.5).
    Word(u32),
    /// The item's data.
    Bytes(&'static [u8]),
}

/// A category's item table as code outside this module holds it: compared and handed back to a
/// view ([`view::LocaleView::new`]'s `reuse`), never read (its items are read through a [`Key`]).
#[derive(Clone, Copy, Debug)]
pub struct ItemTable(Tab);

impl ItemTable {
    /// Whether both are the very same table.
    pub fn same(self, o: ItemTable) -> bool {
        self.0.same(o.0)
    }
}

/// One category's item table: the built-in locales' pointer-free records (no dynamic relocations,
/// LOCALE-ITEMS-RELOC), or `Item`s built from a compiled category. Private to this module:
/// outside it a table is an [`ItemTable`].
#[derive(Clone, Copy, Debug)]
enum Tab {
    /// The generated records of "C" / "C.UTF-8".
    Packed(&'static [builtin_items::R]),
    /// Decoded items.
    Items(&'static [Item]),
}

impl Tab {
    /// No items.
    const EMPTY: Tab = Tab::Items(&[]);

    /// Item `i`, `None` past the end.
    #[inline]
    fn get(self, i: usize) -> Option<Item> {
        match self {
            Tab::Items(t) => t.get(i).copied(),
            Tab::Packed(t) => t.get(i).map(|r| r.item()),
        }
    }

    /// The number of items.
    #[inline]
    fn len(self) -> usize {
        match self {
            Tab::Items(t) => t.len(),
            Tab::Packed(t) => t.len(),
        }
    }

    /// Whether both are the very same table.
    fn same(self, o: Tab) -> bool {
        match (self, o) {
            (Tab::Items(a), Tab::Items(b)) => core::ptr::eq(a, b),
            (Tab::Packed(a), Tab::Packed(b)) => core::ptr::eq(a, b),
            _ => false,
        }
    }
}

/// One category's data.
#[derive(Clone, Copy, Debug)]
pub enum Data {
    /// The built-in `"C"` (and `"POSIX"`).
    C,
    /// The built-in `"C.UTF-8"`.
    CUtf8,
    /// A compiled category.
    File(Category),
}

impl Data {
    /// Whether both name the same category data (the same built-in, or the same mapped file).
    pub fn same(&self, other: &Data) -> bool {
        match (self, other) {
            (Data::C, Data::C) | (Data::CUtf8, Data::CUtf8) => true,
            (Data::File(x), Data::File(y)) => core::ptr::eq(x.bytes(), y.bytes()),
            _ => false,
        }
    }
}

/// The `LC_CTYPE` of a locale.
#[derive(Clone, Copy, Debug)]
pub enum Ctype {
    /// ASCII (D-6.7).
    C,
    /// The built-in Unicode tables (D-5.4).
    CUtf8,
    /// A compiled `LC_CTYPE`.
    File(CtypeFile),
}

/// The name `"C"`, followed by a NUL in memory like every name a [`Locale`] holds (the others
/// are interned with one), so that the C interface can return it as a string.
pub const C_NAME: &[u8] = b"C\0".split_at(1).0;

/// A locale.
#[derive(Clone, Copy, Debug)]
pub struct Locale {
    names: [&'static [u8]; 12],
    data: [Data; 12],
    ctype: Ctype,
    collation: Collation,
    /// The `LC_CTYPE` codeset's charmap, when it is not a built-in encoding (D-6.8).
    charmap: Option<&'static crate::charmap::Charmap>,
    /// Decoded once when the locale is built (LV-1), so the hot paths read fields: the
    /// `LC_CTYPE` encoding (with its charmap attached) and `MB_CUR_MAX`.
    encoding: crate::text::Encoding,
    mb_cur_max: u8,
    /// `LC_NUMERIC`'s radix, thousands separator and grouping (NUL stripped), decoded when the
    /// category is set (LV-1); the other derived facts are in `tables` ([`facts`]).
    numeric: facts::Numeric,
    /// The item tables of this locale's categories (LV-3, D-7.13): set for the built-in locales
    /// and when the locale is interned ([`view::LocaleView::new`]); until then `None` and the
    /// reads parse the category files per call.
    tables: Option<&'static Tables>,
}

/// A locale's item tables and the facts derived from them.
#[derive(Debug)]
pub struct Tables {
    /// The item tables, by [`Cat::index`].
    cats: [Tab; 12],
    /// The facts derived from them.
    facts: facts::At,
}

/// The built-in `"C"` locale's item tables.
const C_CATS: [Tab; 12] = [
    Tab::Packed(&builtin_items::C_0), Tab::Packed(&builtin_items::C_1), Tab::Packed(&builtin_items::C_2), Tab::Packed(&builtin_items::C_3),
    Tab::Packed(&builtin_items::C_4), Tab::Packed(&builtin_items::C_5), Tab::Packed(&builtin_items::C_7), Tab::Packed(&builtin_items::C_8),
    Tab::Packed(&builtin_items::C_9), Tab::Packed(&builtin_items::C_10), Tab::Packed(&builtin_items::C_11), Tab::Packed(&builtin_items::C_12),
];

/// The built-in `"C.UTF-8"` locale's item tables.
const C_UTF8_CATS: [Tab; 12] = [
    Tab::Packed(&builtin_items::C_UTF8_0), Tab::Packed(&builtin_items::C_UTF8_1), Tab::Packed(&builtin_items::C_UTF8_2), Tab::Packed(&builtin_items::C_UTF8_3),
    Tab::Packed(&builtin_items::C_UTF8_4), Tab::Packed(&builtin_items::C_UTF8_5), Tab::Packed(&builtin_items::C_UTF8_7), Tab::Packed(&builtin_items::C_UTF8_8),
    Tab::Packed(&builtin_items::C_UTF8_9), Tab::Packed(&builtin_items::C_UTF8_10), Tab::Packed(&builtin_items::C_UTF8_11), Tab::Packed(&builtin_items::C_UTF8_12),
];

static C_SET: Tables = Tables { cats: C_CATS, facts: facts::At::known(facts::Facts::C) };
static C_UTF8_SET: Tables = Tables { cats: C_UTF8_CATS, facts: facts::At::known(facts::Facts::C_UTF8) };

/// The index of the first NUL in `b` (`b.len()` if none): eight bytes at a time, as the names
/// of `strftime` are a handful of bytes each (LV-4). The lowest flagged byte of the word test is
/// exact (a borrow can only flag bytes above a real zero byte).
#[inline]
pub(crate) fn nul_at(b: &[u8]) -> usize {
    const LOW: u64 = 0x0101_0101_0101_0101;
    let mut i = 0usize;
    while let Some(chunk) = b.get(i..).and_then(<[u8]>::first_chunk::<8>) {
        let w = u64::from_le_bytes(*chunk);
        let zero = w.wrapping_sub(LOW) & !w & (LOW << 7);
        if zero != 0 {
            return i.saturating_add(usize::try_from(zero.trailing_zeros() / 8).unwrap_or(0));
        }
        i = i.saturating_add(8);
    }
    let rest = b.get(i..).unwrap_or(&[]);
    i.saturating_add(rest.iter().position(|&x| x == 0).unwrap_or(rest.len()))
}

impl PartialEq for Locale {
    /// Locales are equal when every category has the same name and the same data.
    fn eq(&self, other: &Locale) -> bool {
        self.names == other.names && self.data.iter().zip(other.data.iter()).all(|(a, b)| a.same(b))
    }
}

impl Eq for Locale {}

impl Locale {
    /// The `"C"` (and `"POSIX"`) locale.
    pub const C: Locale = Locale { names: [C_NAME; 12], data: [Data::C; 12], ctype: Ctype::C, collation: Collation::CodePoint, charmap: None, encoding: crate::text::Encoding::Ascii, mb_cur_max: 1, numeric: facts::C_NUMERIC, tables: Some(&C_SET) };

    /// The built-in `"C.UTF-8"` locale, named as given (`C.UTF-8` or `C.utf8`).
    pub const fn c_utf8(name: &'static [u8]) -> Locale {
        Locale { names: [name; 12], data: [Data::CUtf8; 12], ctype: Ctype::CUtf8, collation: Collation::CodePoint, charmap: None, encoding: crate::text::Encoding::Utf8, mb_cur_max: 6, numeric: facts::C_NUMERIC, tables: Some(&C_UTF8_SET) }
    }

    /// The name of category `cat`.
    pub fn name(&self, cat: Cat) -> &'static [u8] {
        self.names.get(cat.index()).copied().unwrap_or(C_NAME)
    }

    /// The names of all categories, in [`Cat::ALL`] order.
    pub fn names(&self) -> &[&'static [u8]; 12] {
        &self.names
    }

    /// The data of category `cat`.
    pub fn data(&self, cat: Cat) -> Data {
        self.data.get(cat.index()).copied().unwrap_or(Data::C)
    }

    /// This locale with category `cat` replaced. `None` if the data does not suit the
    /// category (a malformed `LC_CTYPE` or `LC_COLLATE`).
    pub fn with(&self, cat: Cat, name: &'static [u8], data: Data) -> Option<Locale> {
        let mut l = *self;
        match cat {
            Cat::Ctype => {
                l.ctype = match data {
                    Data::C => Ctype::C,
                    Data::CUtf8 => Ctype::CUtf8,
                    Data::File(f) => Ctype::File(CtypeFile::parse(f)?),
                };
                l.charmap = None;
            }
            Cat::Collate => {
                l.collation = match data {
                    Data::C | Data::CUtf8 => Collation::CodePoint,
                    Data::File(f) => Collate::parse(f)?,
                };
            }
            _ => {}
        }
        *l.names.get_mut(cat.index())? = name;
        *l.data.get_mut(cat.index())? = data;
        l.tables = None;
        match cat {
            Cat::Ctype => {
                l.encoding = crate::text::Encoding::derive(&l);
                l.mb_cur_max = u8::try_from(l.slow_mb_cur_max()).unwrap_or(u8::MAX);
            }
            Cat::Numeric => l.numeric = facts::Numeric::of(&l),
            _ => {}
        }
        Some(l)
    }

    /// The `LC_CTYPE`.
    pub fn ctype(&self) -> Ctype {
        self.ctype
    }

    /// The charmap of the `LC_CTYPE` codeset, if it is not a built-in encoding.
    pub fn charmap(&self) -> Option<&'static crate::charmap::Charmap> {
        self.charmap
    }

    /// This locale with the charmap of its `LC_CTYPE` codeset attached (loading does this).
    pub fn with_charmap(&self, cm: &'static crate::charmap::Charmap) -> Locale {
        let mut l = Locale { charmap: Some(cm), ..*self };
        l.encoding = crate::text::Encoding::derive(&l);
        l
    }

    /// The `LC_CTYPE` encoding, decoded when the locale was built (what `Encoding::of` returns).
    pub fn encoding(&self) -> crate::text::Encoding {
        self.encoding
    }

    /// The `LC_NUMERIC` grouping (`GROUPING`), decoded when the locale was built.
    pub fn grouping(&self) -> &'static [u8] {
        self.numeric.grouping
    }

    /// Whether the `LC_CTYPE` codeset needs a charmap (it is not UTF-8, ASCII or ISO-8859-1).
    pub fn needs_charmap(&self) -> bool {
        match self.ctype {
            Ctype::File(f) => crate::text::builtin_charset(f.codeset()).is_none(),
            _ => false,
        }
    }

    /// The `LC_COLLATE` rules.
    pub fn collation(&self) -> Collation {
        self.collation
    }

    /// `nl_langinfo` item `index` of category `cat` (D-7.10); an unknown item is `""`. Reads the
    /// category's item table when it has one (LV-3), else [`Locale::item_parsed`].
    /// Private to the locale module: a fact a hot path needs is a [`facts`] field; other code
    /// reads an item through a [`Key`] ([`Locale::langinfo`]).
    #[inline]
    fn item(&self, cat: Cat, index: usize) -> Item {
        match self.tab(cat) {
            Some(t) => t.get(index).unwrap_or(Item::Bytes(b"\0")),
            None => self.item_parsed(cat, index),
        }
    }

    /// The category's item table, if the locale has them (built-in, or after [`view::LocaleView::new`]).
    #[inline]
    fn tab(&self, cat: Cat) -> Option<Tab> {
        self.tables?.cats.get(cat.index()).copied()
    }

    /// [`Locale::tab`] as code outside this module holds it: to compare, or to hand back to a view.
    pub fn table(&self, cat: Cat) -> Option<ItemTable> {
        self.tab(cat).map(ItemTable)
    }

    /// [`Locale::item`] read from the category itself, per call: what the item tables are
    /// built from, and the oracle that tests them.
    fn item_parsed(&self, cat: Cat, index: usize) -> Item {
        let empty = Item::Bytes(b"\0");
        match self.data(cat) {
            Data::C => builtin_items::items(false, cat.number()).get(index).unwrap_or(empty),
            Data::CUtf8 => builtin_items::items(true, cat.number()).get(index).unwrap_or(empty),
            Data::File(f) if index >= f.len() => empty,
            Data::File(f) if is_word_item(cat, index) => Item::Word(f.word(index)),
            Data::File(f) => Item::Bytes(f.item(index)),
        }
    }

    /// A string item without its terminator (empty for words and unknown items).
    fn string(&self, cat: Cat, index: usize) -> &'static [u8] {
        match self.item(cat, index) {
            Item::Bytes(b) => b.get(..nul_at(b)).unwrap_or(&[]),
            Item::Word(_) => &[],
        }
    }

    /// The codeset of the multibyte encoding (`CODESET`).
    pub fn codeset(&self) -> &'static [u8] {
        self.string(Cat::Ctype, 14)
    }

    /// The item `key` names, as the C interfaces return it (`nl_langinfo`, `localeconv`,
    /// `rpmatch`'s expressions) and the category views read it (`LC_TIME`, `LC_MONETARY`); a key
    /// that names no category is empty bytes. Not for a derivation: `cargo xtask static`'s
    /// `memo-sites` check allows its calls only in the files listed there.
    #[inline]
    pub fn langinfo(&self, key: Key) -> Item {
        match key.cat() {
            Some(cat) => self.item(cat, key.index()),
            None => Item::Bytes(&[]),
        }
    }

    /// [`Locale::langinfo`] of a string item, without its terminator (empty for a word).
    #[inline]
    pub fn langinfo_string(&self, key: Key) -> &'static [u8] {
        match key.cat() {
            Some(cat) => self.string(cat, key.index()),
            None => &[],
        }
    }

    /// [`Locale::langinfo`] of an `LC_TIME` key (the strftime/strptime view): the category is the
    /// key's type, so the read has no category check.
    #[inline]
    pub fn langinfo_in(&self, key: TimeKey) -> Item {
        self.item(Cat::Time, key.index())
    }

    /// [`Locale::langinfo_in`] of a string item, without its terminator (empty for a word).
    #[inline]
    pub fn langinfo_string_in(&self, key: TimeKey) -> &'static [u8] {
        self.string(Cat::Time, key.index())
    }

    /// `LC_CTYPE`'s output digit `d` (`outdigit0`..`outdigit9`, the `I` flag of `printf`), empty
    /// when the locale has none.
    pub fn outdigit(&self, d: u8) -> &'static [u8] {
        self.string(Cat::Ctype, 41 + usize::from(d.min(9)))
    }

    /// The radix character (`RADIXCHAR`, `LC_NUMERIC`), as a string.
    pub fn decimal_point(&self) -> &'static [u8] {
        self.numeric.radix
    }

    /// The facts derived from this locale's items: kept with its item tables (interned and
    /// built-in locales; filled at the first read), derived here when it has none yet.
    #[inline]
    fn facts(&self) -> facts::Facts {
        match self.tables {
            Some(t) => t.facts.get(self),
            None => facts::Facts::derive(self),
        }
    }

    /// The wide radix character (`_NL_NUMERIC_DECIMAL_POINT_WC`), for the `wcstod` family.
    pub fn wradix(&self) -> i32 {
        self.facts().wradix.map_or(0x2E, |w| i32::try_from(w).unwrap_or(0x2E))
    }

    /// The wide thousands separator (`_NL_NUMERIC_THOUSANDS_SEP_WC`), `None` when there is none.
    pub fn wthousands(&self) -> Option<i32> {
        match self.facts().wthousands {
            0 => None,
            w => Some(i32::try_from(w).unwrap_or(0)),
        }
    }

    /// The wide radix and thousands-separator words as stored (0 where the item is not a word),
    /// for `scanf`'s wide input.
    pub fn wide_numeric_words(&self) -> (u32, u32) {
        let f = self.facts();
        (f.wradix.unwrap_or(0), f.wthousands)
    }

    /// `LC_TIME`'s derived facts (the strings' encoding, eras, alternative digits).
    pub fn time_facts(&self) -> facts::TimeFacts {
        self.facts().time
    }

    /// The radix character's first byte (the common single-byte case).
    pub fn radix(&self) -> u8 {
        self.numeric.radix.first().copied().unwrap_or(b'.')
    }

    /// The thousands separator (`THOUSEP`).
    pub fn thousands_sep(&self) -> &'static [u8] {
        self.numeric.thousands
    }

    /// The largest number of bytes one character takes in this locale's multibyte encoding
    /// (`MB_CUR_MAX`).
    pub fn mb_cur_max(&self) -> usize {
        usize::from(self.mb_cur_max)
    }

    /// `MB_CUR_MAX` read from the `LC_CTYPE` (computed once, at build).
    fn slow_mb_cur_max(&self) -> usize {
        match self.ctype {
            Ctype::C => 1,
            Ctype::CUtf8 => 6,
            Ctype::File(f) => f.mb_cur_max(),
        }
    }
}

impl Locale {
    /// Whether strings collate in code-point order here (no `LC_COLLATE` rules): `strcoll`
    /// is then a byte comparison.
    pub fn code_point_order(&self) -> bool {
        matches!(self.collation, Collation::CodePoint)
    }

    /// `strcoll`'s single pass over two C strings that share `prefix` (no terminator in it), the
    /// rest read byte by byte (D-4.37; see
    /// [`collate::compare_stream`]): `None` where [`Self::compare_bytes`] must decide.
    #[inline]
    pub fn compare_stream(&self, prefix: &[u8], a: impl FnMut() -> u8, b: impl FnMut() -> u8) -> Option<core::cmp::Ordering> {
        match &self.collation {
            Collation::CodePoint => None,
            Collation::Rules(c) => collate::compare_stream(c, prefix, a, b),
        }
    }

    /// `strcoll`'s decision at the first bytes `x` and `y` after a shared `prefix` where two C
    /// strings differ (or both end), when that settles it (STRCOLL-3; see
    /// [`collate::decide_first`]): `None` where [`Self::compare_stream`] must go on.
    #[inline]
    pub fn decide_first(&self, prefix: &[u8], x: u8, y: u8) -> Option<core::cmp::Ordering> {
        match &self.collation {
            Collation::CodePoint => None,
            Collation::Rules(c) => collate::decide_first(c, prefix, x, y),
        }
    }

    /// [`Self::decide_first`] with the prefix's test made by the caller (STRCOLL-4; see
    /// [`collate::decide_first_flag`]): `high` is whether a shared byte or `x` is non-ASCII.
    #[inline]
    pub fn decide_first_flag(&self, high: bool, x: u8, y: u8) -> Option<core::cmp::Ordering> {
        match &self.collation {
            Collation::CodePoint => None,
            Collation::Rules(c) => collate::decide_first_flag(c, high, x, y),
        }
    }

    /// Whether `strcoll` here is a plain byte comparison (the C and C.UTF-8 locales).
    pub fn collates_by_bytes(&self) -> bool {
        matches!(self.collation, Collation::CodePoint)
    }

    /// Compare byte strings as `strcoll` does in this locale (D-4.18).
    pub fn compare_bytes(&self, a: &[u8], b: &[u8]) -> core::cmp::Ordering {
        match &self.collation {
            Collation::CodePoint => a.cmp(b),
            Collation::Rules(c) => collate::compare(c, a, b),
        }
    }

    /// Compare `wchar_t` strings as `wcscoll` does in this locale.
    ///
    /// By code point the texts are read only up to the first difference (slice order: a proper
    /// prefix first; TEXT-CURSOR); collation rules weigh the whole texts, so they are read to
    /// their ends first. Inline, so the code-point compare runs in the caller's frame.
    #[inline]
    pub fn compare_wide(&self, a: &mut impl Held<Unit = i32>, b: &mut impl Held<Unit = i32>) -> core::cmp::Ordering {
        match &self.collation {
            Collation::CodePoint => source::compare(a, b, source::End::First, |u| u),
            Collation::Rules(c) => collate::compare(c, a.rest(), b.rest()),
        }
    }

    /// The `strxfrm` key of `s`, byte by byte (cloneable: measured, then written).
    pub fn xfrm_bytes<'a>(&'a self, s: &'a [u8]) -> XfrmKey<'a, &'a [u8]> {
        match &self.collation {
            Collation::CodePoint => XfrmKey::Identity(s, 0),
            Collation::Rules(c) => XfrmKey::Rules(collate::key(c, s)),
        }
    }

    /// The `strxfrm` key of `s` in one pass (STRXFRM-EN): its leading bytes into `out`, as many
    /// as fit (perhaps one byte more, past the length); returns the key's length, or `None`
    /// (nothing written) when the one-pass engine cannot run - then use [`Self::xfrm_bytes`].
    pub fn xfrm_bytes_into(&self, s: &[u8], out: &mut [u8]) -> Option<usize> {
        match &self.collation {
            Collation::CodePoint => {
                let k = s.len().min(out.len());
                out.get_mut(..k)?.copy_from_slice(s.get(..k)?);
                Some(s.len())
            }
            Collation::Rules(c) => collate::key_bytes(c, s, out),
        }
    }

    /// The `wcsxfrm` key of `s` in one pass, as [`Self::xfrm_bytes_into`].
    pub fn xfrm_wide_into(&self, s: &[i32], out: &mut [i32]) -> Option<usize> {
        match &self.collation {
            Collation::CodePoint => {
                let k = s.len().min(out.len());
                out.get_mut(..k)?.copy_from_slice(s.get(..k)?);
                Some(s.len())
            }
            Collation::Rules(c) => collate::key_each(c, s, |i, u| {
                if let Some(o) = out.get_mut(i) {
                    *o = i32::from_ne_bytes(u.to_ne_bytes());
                }
            }),
        }
    }

    /// The `wcsxfrm` key of `s`, unit by unit.
    pub fn xfrm_wide<'a>(&'a self, s: &'a [i32]) -> XfrmKey<'a, &'a [i32]> {
        match &self.collation {
            Collation::CodePoint => XfrmKey::Identity(s, 0),
            Collation::Rules(c) => XfrmKey::Rules(collate::key(c, s)),
        }
    }
}

/// A collation key: the string itself (no rules) or the lazily built key.
#[derive(Clone)]
pub enum XfrmKey<'a, T: collate::Text> {
    /// Code-point order: the units themselves, from a position.
    Identity(T, usize),
    /// The key of the rules.
    Rules(collate::Key<'a, T>),
}

impl<'a> Iterator for XfrmKey<'a, &'a [u8]> {
    type Item = u8;
    fn next(&mut self) -> Option<u8> {
        match self {
            XfrmKey::Identity(s, pos) => {
                let b = s.get(*pos).copied()?;
                *pos = pos.saturating_add(1);
                Some(b)
            }
            XfrmKey::Rules(k) => k.next().map(|u| u8::try_from(u).unwrap_or(u8::MAX)),
        }
    }
}

impl<'a> Iterator for XfrmKey<'a, &'a [i32]> {
    type Item = i32;
    fn next(&mut self) -> Option<i32> {
        match self {
            XfrmKey::Identity(s, pos) => {
                let w = s.get(*pos).copied()?;
                *pos = pos.saturating_add(1);
                Some(w)
            }
            XfrmKey::Rules(k) => k.next().map(|u| i32::from_ne_bytes(u.to_ne_bytes())),
        }
    }
}

/// The word items (Appendix D.1.5).
const fn is_word_item(cat: Cat, index: usize) -> bool {
    match cat {
        Cat::Ctype => matches!(index, 13 | 17 | 18 | 19 | 30 | 51..=61 | 66 | 68 | 70 | 71),
        Cat::Numeric => matches!(index, 3 | 4),
        Cat::Time => matches!(index, 50 | 102),
        Cat::Collate => matches!(index, 0 | 13),
        Cat::Monetary => matches!(index, 38..=41 | 43 | 44),
        Cat::Paper => matches!(index, 0 | 1),
        Cat::Address => index == 6,
        _ => false,
    }
}

/// Where locale data is found (implemented by the POSIX layer over the file system).
pub trait Source {
    /// The bytes of the file at `path` (no terminator), mapped or read once and kept for the
    /// life of the process; `None` if it cannot be read.
    fn file(&self, path: &[u8]) -> Option<&'static [u8]>;
    /// The alias table at `path`: a file the load reads but does not act on as locale data.
    fn alias_file(&self, path: &[u8]) -> Option<&'static [u8]> {
        self.file(path)
    }
    /// `LOCPATH`, unless unset or in secure mode.
    fn locpath(&self) -> Option<&[u8]>;
    /// The charmap of the charset named `name` (D-6.8), loaded once.
    fn charmap(&self, name: &[u8]) -> Option<&'static crate::charmap::Charmap>;
    /// The file at `path`, which `file` returned, is not a locale file (bad magic, offsets
    /// outside it): the loader goes on as if it were absent, and a source may report it.
    fn rejected(&self, _path: &[u8]) {}
}

/// The default directory of compiled locales and the archive.
pub const LOCALE_DIR: &[u8] = b"/usr/lib/locale";
/// The locale archive.
pub const ARCHIVE: &[u8] = b"/usr/lib/locale/locale-archive";
/// The locale alias file.
pub const ALIAS_FILE: &[u8] = b"/usr/share/locale/locale.alias";

/// The built-in locale named `name` and the name it reports, if it is one.
// LAYOUT-HOTKEY-INLINE-STABLE-4: always inlined into its callers, so it has no hot-text key a libm growth
// could kill; a fixed boundary cost about 25 instructions per setlocale(LC_CTYPE, "POSIX") (wl_percall).
#[inline(always)]
pub fn builtin(name: &'static [u8]) -> Option<(Data, &'static [u8])> {
    match name {
        b"C" | b"POSIX" => Some((Data::C, C_NAME)),
        b"C.UTF-8" | b"C.utf8" => Some((Data::CUtf8, name)),
        _ => None,
    }
}

/// The name a category selected by `name` reports: `"POSIX"` reports `"C"` (the same built-in
/// locale, [`builtin`]); every other name reports itself. `setlocale` compares this, not the name
/// as given, with the current name, so asking again for the locale a category already has is a
/// no-op whichever of the two built-in names is used (s7_2_c_4; SETLOCALE-POSIX-ATTR).
#[inline(always)]
pub fn reported(name: &[u8]) -> &[u8] {
    if name == b"POSIX" { C_NAME } else { name }
}

/// `dir/name/file` in a fixed buffer.
fn path<'b>(buf: &'b mut [u8; 3 * name::MAX_NAME], parts: &[&[u8]]) -> Option<&'b [u8]> {
    let mut n = 0usize;
    for p in parts {
        buf.get_mut(n..n.checked_add(p.len())?)?.copy_from_slice(p);
        n = n.checked_add(p.len())?;
    }
    buf.get(..n)
}

/// Whether a candidate's `LC_CTYPE` names the requested codeset (Appendix D.1).
fn codeset_matches(ctype: Option<&'static [u8]>, codeset: Option<&[u8]>) -> bool {
    let Some(cs) = codeset else { return true };
    let Some(f) = ctype.and_then(Category::parse).and_then(CtypeFile::parse) else { return false };
    name::same_codeset(f.codeset(), cs)
}

/// What [`find_cached`] keeps between the categories of one selection (`setlocale` or
/// `newlocale` asks for every category of the same name): the parsed archive, the archive's
/// record for the name, and, once a category was not found under the name, the name's alias and
/// the archive's record for it. The alias file is scanned and the archive searched once per name
/// instead of once per category. It lives on the caller's stack for one selection: nothing is
/// kept across calls.
#[derive(Default)]
pub struct FindCache {
    /// The name the rest belongs to.
    name: Option<&'static [u8]>,
    archive: Option<Option<archive::Archive>>,
    /// The archive's answer for the name.
    named: Looked,
    /// The alias's value, once looked up (`Some(None)`: the name has none, or its value is the
    /// name itself), and the archive's answer for the value.
    alias: Option<Option<&'static [u8]>>,
    aliased: Looked,
}

/// The archive's answer for one name (part of [`FindCache`]): once looked up, the record of the
/// name's archive form, and whether its `LC_CTYPE` names the requested codeset (worked out at the
/// first category that needs it).
#[derive(Default)]
struct Looked {
    record: Option<(Option<archive::Record>, Option<bool>)>,
}

impl Looked {
    /// Whether the archive holds the name with the requested codeset.
    fn held(&self) -> bool {
        matches!(self.record, Some((Some(_), Some(true))))
    }

    /// Category `cat` straight from the record once [`Looked::held`]: the answer [`find_named`]
    /// gives then (the archive is consulted first and its record decides a category it holds), without
    /// parsing the name and walking the search again for each of the twelve categories
    /// (LOCALE-ARCHIVE-LOAD-COST). `None`: not settled, or the record does not hold a usable `cat`
    /// (the caller then takes the full search).
    fn settled_category(&self, cat: Cat) -> Option<Data> {
        let Some((Some(record), Some(true))) = self.record else { return None };
        Category::parse(record.category(cat)?).map(Data::File)
    }
}

impl FindCache {
    /// Whether the archive's record answers the name's categories (for the tests).
    #[doc(hidden)]
    pub fn settled(&self) -> bool {
        self.named.held() || self.aliased.held()
    }

    /// Whether the alias file was consulted for the current name (for the tests).
    #[doc(hidden)]
    pub fn alias_consulted(&self) -> bool {
        self.alias.is_some()
    }
}

/// Find category `cat` of the locale named `requested` (Appendix D.1, D-7.7, D-7.21): built-ins,
/// then, when `LOCPATH` is unset, the archive under the name's archive form; then the name's
/// candidates, most specific first, each in every `LOCPATH` directory and then the default
/// directory. The first place that holds the category decides: its codeset must be the requested
/// one, or the category is not found. Only when the name is not found is it looked up in the
/// alias file, and its value searched the same way (owner ruling 2026-10-11: as the reference
/// does).
pub fn find(src: &impl Source, cat: Cat, requested: &'static [u8]) -> Option<Data> {
    find_cached(src, cat, requested, &mut FindCache::default())
}

/// [`find`], keeping in `cache` what does not depend on the category (the answers are
/// [`find`]'s).
pub fn find_cached(src: &impl Source, cat: Cat, requested: &'static [u8], cache: &mut FindCache) -> Option<Data> {
    if let Some((data, _)) = builtin(requested) {
        return Some(data);
    }
    // A name is checked once per selection: `cache.name` only ever holds an acceptable one.
    if cache.name != Some(requested) {
        if !name::acceptable(requested) {
            return None;
        }
        *cache = FindCache::default();
        cache.name = Some(requested);
    }
    if let Some(found) = cache.named.settled_category(cat) {
        return Some(found);
    }
    if let Some(found) = find_named(src, cat, requested, &mut cache.archive, &mut cache.named) {
        return Some(found);
    }
    let alias = *cache.alias.get_or_insert_with(|| {
        src.alias_file(ALIAS_FILE)
            .and_then(|t| name::lookup_alias(t, requested))
            .filter(|&v| v != requested && name::acceptable(v))
    });
    find_named(src, cat, alias?, &mut cache.archive, &mut cache.aliased)
}

/// Category `cat` of the locale named `target` (no alias), with the archive's answer for `target`
/// kept in `looked`. `target` is [`name::acceptable`] (the caller checks it once per selection,
/// SETLOCALE-5).
fn find_named(
    src: &impl Source,
    cat: Cat,
    target: &'static [u8],
    archive_slot: &mut Option<Option<archive::Archive>>,
    looked: &mut Looked,
) -> Option<Data> {
    let parts = name::parse(target);
    let locpath = src.locpath();
    if locpath.is_none()
        && let Some(answer) = in_archive(src, cat, &parts, archive_slot, looked) {
            return answer;
        }
    // Candidate by candidate, each in every directory (D-7.21): a more specific name in a later
    // directory comes before a less specific one in an earlier directory.
    let dirs = || locpath.into_iter().flat_map(|lp| lp.split(|&b| b == b':')).filter(|d| !d.is_empty()).chain(core::iter::once(LOCALE_DIR));
    name::candidates(&parts, |cand| dirs().find_map(|dir| in_dir(src, cat, dir, cand, parts.codeset))).flatten()
}

/// The archive's answer for category `cat` of the name `parts`: `None` when the archive does not
/// hold the category under the name's archive form (the directories are searched next);
/// otherwise the answer, which is no locale when the record's codeset is not the requested one.
fn in_archive(
    src: &impl Source,
    cat: Cat,
    parts: &name::Parts<'_>,
    archive_slot: &mut Option<Option<archive::Archive>>,
    looked: &mut Looked,
) -> Option<Option<Data>> {
    let archive = (*archive_slot.get_or_insert_with(|| {
        let bytes = src.file(ARCHIVE)?;
        let parsed = archive::Archive::parse(bytes);
        if parsed.is_none() {
            src.rejected(ARCHIVE);
        }
        parsed
    }))?;
    let (record, matches) = looked.record.get_or_insert_with(|| (archive.lookup(name::archive_form(parts).as_bytes()), None));
    let record = (*record)?;
    let image = record.category(cat)?;
    let Some(f) = Category::parse(image) else {
        src.rejected(ARCHIVE);
        return None;
    };
    let matches = *matches.get_or_insert_with(|| codeset_matches(record.category(Cat::Ctype), parts.codeset));
    Some(matches.then_some(Data::File(f)))
}

/// Category `cat` of candidate `cand` in directory `dir`: `None` when the directory holds no
/// usable file for it (the search goes on); otherwise the answer, which is no locale when the
/// candidate's codeset is not the requested one.
fn in_dir(src: &impl Source, cat: Cat, dir: &[u8], cand: &[u8], codeset: Option<&[u8]>) -> Option<Option<Data>> {
    let mut buf = [0u8; 3 * name::MAX_NAME];
    let file = path(&mut buf, &[dir, b"/", cand, b"/", cat.file_name()])?;
    let data = src.file(file)?;
    let Some(f) = Category::parse(data) else {
        src.rejected(file);
        return None;
    };
    let ctype = if cat == Cat::Ctype { Some(data) } else { src.file(path(&mut buf, &[dir, b"/", cand, b"/LC_CTYPE"])?) };
    Some(codeset_matches(ctype, codeset).then_some(Data::File(f)))
}

/// `l` with its `LC_CTYPE` charmap attached when the codeset needs one; `None` when that
/// charmap is not installed (the category cannot be used, D-6.8).
pub fn attach_charmap(src: &impl Source, l: Locale) -> Option<Locale> {
    if !l.needs_charmap() || l.charmap.is_some() {
        return Some(l);
    }
    let Ctype::File(f) = l.ctype else { return Some(l) };
    src.charmap(f.codeset()).map(|cm| l.with_charmap(cm))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::as_conversions)]
mod tests {
    use super::file::{Cat, Category};
    use super::*;
    use crate::text::Encoding;

    /// Compile `name` with `localedef` (once, into this test's own directory) and leak the
    /// bytes of one category file.
    fn category(name: &str, file: &str) -> Category {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-locales-lv1");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        if !path.join(file).exists() {
            // Built in a directory of this process's own and renamed into place: under nextest every test is a
            // process, and two tests compiling into the same directory at once failed in the 5.10 guest
            // (2026-10-08). The thread id is in the name too: under plain `cargo test` two tests of one process compile the
            // same locale at once and shared a pid-only directory ("cannot write output files ... File exists", 2026-10-21).
            // A rename that loses the race leaves the winner's identical locale.
            let (lang, charset) = name.split_once('.').unwrap();
            let tmp = dir.join(format!("{name}.tmp.{}.{:?}", std::process::id(), std::thread::current().id()));
            let _ = std::fs::remove_dir_all(&tmp);
            let st = std::process::Command::new("localedef").args(["-i", lang, "-f", charset]).arg(&tmp).status();
            // localedef reports warnings with status 1 and still writes the locale.
            assert!(st.is_ok_and(|s| s.code().is_some_and(|c| c <= 1)), "localedef {name}");
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_dir_all(&tmp);
            }
        }
        let bytes: &'static [u8] = Box::leak(std::fs::read(path.join(file)).unwrap().into_boxed_slice());
        Category::parse(bytes).unwrap_or_else(|| panic!("{name} {file} parses"))
    }

    /// The old, per-call reads: the oracle for the fields decoded at build (LV-1).
    fn check(l: &Locale, what: &str) {
        assert_eq!(l.encoding(), Encoding::derive(l), "{what}: encoding");
        assert_eq!(l.mb_cur_max(), l.slow_mb_cur_max(), "{what}: MB_CUR_MAX");
        assert_eq!(l.decimal_point(), l.string(Cat::Numeric, 0), "{what}: radix");
        assert_eq!(l.thousands_sep(), l.string(Cat::Numeric, 1), "{what}: thousands");
        assert_eq!(l.grouping(), l.string(Cat::Numeric, 2), "{what}: grouping");
        assert_eq!(l.radix(), l.string(Cat::Numeric, 0).first().copied().unwrap_or(b'.'), "{what}: radix byte");
    }

    #[test]
    fn decoded_fields_equal_the_per_call_reads() {
        check(&Locale::C, "C");
        check(&Locale::c_utf8(b"C.UTF-8"), "C.UTF-8");
        // (ctype, numeric) pairs: a UTF-8, a Latin-1 and an unattached non-built-in codeset, with
        // radix/grouping that differ from "C" (de_DE: ',' and '.' grouped by 3).
        let mut seen_comma = false;
        let mut seen_group = false;
        for (ct, nu, enc) in [
            ("en_US.UTF-8", "en_US.UTF-8", Some(Encoding::Utf8)),
            ("de_DE.UTF-8", "de_DE.UTF-8", Some(Encoding::Utf8)),
            ("de_DE.ISO-8859-1", "de_DE.ISO-8859-1", Some(Encoding::Latin1)),
            ("de_DE.UTF-8", "en_US.UTF-8", Some(Encoding::Utf8)),
            ("ja_JP.EUC-JP", "ja_JP.EUC-JP", None),
        ] {
            // Both orders of building: numeric before ctype and after it.
            let a = Locale::C.with(Cat::Ctype, ct.as_bytes(), Data::File(category(ct, "LC_CTYPE"))).unwrap();
            let a = a.with(Cat::Numeric, nu.as_bytes(), Data::File(category(nu, "LC_NUMERIC"))).unwrap();
            let b = Locale::C.with(Cat::Numeric, nu.as_bytes(), Data::File(category(nu, "LC_NUMERIC"))).unwrap();
            let b = b.with(Cat::Ctype, ct.as_bytes(), Data::File(category(ct, "LC_CTYPE"))).unwrap();
            for (l, order) in [(a, "ctype,numeric"), (b, "numeric,ctype")] {
                check(&l, &format!("{ct}+{nu} {order}"));
                if let Some(e) = enc {
                    assert_eq!(l.encoding(), e, "{ct}");
                } else {
                    assert_eq!(l.encoding(), Encoding::Ascii, "{ct}: no charmap attached");
                }
                seen_comma |= l.decimal_point() == b",";
                seen_group |= !l.grouping().is_empty();
            }
            // Replacing the ctype again re-decodes it, and the numeric fields survive.
            let c = a.with(Cat::Ctype, b"C", Data::C).unwrap();
            check(&c, "ctype replaced by C");
            assert_eq!(c.encoding(), Encoding::Ascii);
            assert_eq!(c.mb_cur_max(), 1);
        }
        assert!(seen_comma && seen_group, "the oracle saw a non-C radix and a grouping");
    }

    /// LV-3: every item of every category, read through the item tables a view builds, equals the
    /// read from the category file (`item_parsed`, the oracle), in C, C.UTF-8 and compiled UTF-8,
    /// Latin-1 and EUC-JP locales with all twelve categories from files.
    /// `nul_at` is the first-NUL position for every length, NUL position and trailing content.
    #[test]
    fn nul_at_is_the_first_nul() {
        for n in 0..40usize {
            for z in 0..=n {
                for fill in [1u8, 0x80, 0xff, 0x01] {
                    let mut b = vec![fill; n];
                    if z < n {
                        b[z] = 0;
                        // Later NULs and bytes that mimic a borrow (0x01 above a zero) change nothing.
                        for later in b.iter_mut().skip(z + 1).step_by(3) {
                            *later = 0;
                        }
                    }
                    assert_eq!(nul_at(&b), b.iter().position(|&x| x == 0).unwrap_or(n), "{b:?}");
                }
            }
        }
    }

    /// The built-in `"C"` and `"C.UTF-8"` item tables equal the repository spec's rows
    /// (`spec/abi/langinfo.tsv`, D-7.10): every recorded row byte for byte (words by value),
    /// the table lengths per category, and what an unrecorded in-range item answers
    /// (COLD-TABLE-LOCALE-ITEMS: the equivalence oracle for the table redesign).
    #[test]
    fn builtin_items_equal_the_spec_rows() {
        const TSV: &str = include_str!("../../../../spec/abi/langinfo.tsv");
        // Table lengths by Cat::index (the same in both locales).
        const LENS: [usize; 12] = [72, 6, 159, 19, 46, 5, 3, 7, 13, 5, 2, 16];
        let hex = |h: &str| -> Vec<u8> { (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect() };
        let locales = [(Locale::C, 4usize, "C"), (Locale::c_utf8(b"C.UTF-8"), 5, "C.UTF-8")];
        for (l, col, what) in locales {
            let mut recorded = std::collections::HashSet::new();
            let mut mismatches = Vec::new();
            for row in TSV.lines().skip(1) {
                let f: Vec<&str> = row.split('\t').collect();
                let cat = Cat::from_number(f[0].parse().unwrap()).unwrap();
                let i: usize = f[1].parse().unwrap();
                assert!(recorded.insert((cat.index(), i)), "{what}: duplicate row {row}");
                let want = match f[3] {
                    "W" => Item::Word(f[col].parse().unwrap()),
                    "P" => {
                        // A one-byte value (the spec records `ff`, `04`) is stored with a NUL after
                        // it, so a reader that scans a C string stays inside the item.
                        let mut b = hex(f[col]);
                        if b.last().is_some_and(|&x| x != 0) {
                            b.push(0);
                        }
                        Item::Bytes(Box::leak(b.into_boxed_slice()))
                    }
                    k => panic!("kind {k}"),
                };
                if l.item(cat, i) != want {
                    mismatches.push(format!("{what}: {} ({cat:?} {i}): table {:?}, spec {want:?}", f[2], l.item(cat, i)));
                }
            }
            assert!(mismatches.is_empty(), "{mismatches:#?}");
            let mut unrecorded = std::collections::BTreeMap::new();
            for cat in Cat::ALL {
                assert_eq!(l.tab(cat).unwrap().len(), LENS[cat.index()], "{what}: {cat:?} length");
                // Past the table: the empty string.
                for i in LENS[cat.index()]..LENS[cat.index()] + 4 {
                    assert_eq!(l.item(cat, i), Item::Bytes(b"\0"), "{what}: {cat:?} past the end");
                }
                for i in 0..LENS[cat.index()] {
                    if !recorded.contains(&(cat.index(), i)) {
                        *unrecorded.entry(format!("{:?}", l.item(cat, i))).or_insert(0usize) += 1;
                    }
                }
            }
            // The 37 items the spec does not record (glibc's own class and collation tables):
            // no data, the empty slice (not the NUL string).
            assert_eq!(format!("{unrecorded:?}"), r#"{"Bytes([])": 37}"#, "{what}: unrecorded");
        }
    }

    /// no spec clause (D-7.26: an `LC_TIME` key's read takes the category from the key's type):
    /// every named `LC_TIME` key reads, without a category check, the item its `nl_item` names.
    #[test]
    fn time_keys_read_their_items() {
        // The `nl_item` numbers are the ABI's (spec/abi/langinfo.tsv: `D_T_FMT` is 2/40).
        assert_eq!(Key::from(key::D_T_FMT), Key::nl_item(0x2_0028));
        assert_eq!(Key::from(key::ABALTMON[11]), Key::nl_item(0x2_0092));
        let arrays = key::ABDAY.iter().chain(&key::DAY).chain(&key::ABMON).chain(&key::MON).chain(&key::ALTMON).chain(&key::ABALTMON);
        let scalars = [key::AM_STR, key::PM_STR, key::D_T_FMT, key::D_FMT, key::T_FMT, key::T_FMT_AMPM, key::ERA, key::ERA_D_FMT];
        let scalars = scalars.into_iter().chain([key::ALT_DIGITS, key::ERA_D_T_FMT, key::ERA_T_FMT, key::ERA_NUM_ENTRIES, key::TIME_CODESET]);
        for l in [Locale::C, Locale::c_utf8(b"C.UTF-8")] {
            let mut nonempty = 0;
            for k in arrays.clone().copied().chain(scalars.clone()) {
                assert_eq!(l.langinfo_in(k), l.langinfo(k.into()), "{k:?}");
                assert_eq!(l.langinfo_string_in(k), l.langinfo_string(k.into()), "{k:?}");
                nonempty += usize::from(!l.langinfo_string_in(k).is_empty());
            }
            // Not vacuous: the names and formats are there (eras, alt digits and T_FMT_AMPM may be empty).
            assert!(nonempty >= 7 + 7 + 12 * 4 + 2 + 3, "{nonempty}");
        }
    }

    #[test]
    fn item_tables_equal_the_parsed_reads() {
        use view::LocaleView;
        let mut locales = vec![(Locale::C, "C".to_string()), (Locale::c_utf8(b"C.UTF-8"), "C.UTF-8".to_string())];
        for name in ["en_US.UTF-8", "de_DE.ISO-8859-1", "ja_JP.EUC-JP"] {
            let mut l = Locale::C;
            for cat in Cat::ALL {
                let file = String::from_utf8(cat.file_name().to_vec()).unwrap();
                l = l.with(cat, name.as_bytes(), Data::File(category(name, &file))).unwrap();
            }
            locales.push((l, name.to_string()));
        }
        let (mut words, mut strings, mut shared) = (0usize, 0usize, 0usize);
        for (l, what) in &locales {
            // Before the view: compiled categories have no table yet.
            assert_eq!(l.table(Cat::Time).is_some(), what.starts_with('C'), "{what}: tables before the view");
            let v = LocaleView::new(*l, 1, &|_, _| None).unwrap();
            // A second view reuses the first one's tables for the same files.
            let v2 = LocaleView::new(*l, 2, &|c, d| if v.locale().data(c).same(d) { v.locale().table(c) } else { None }).unwrap();
            let vl = v.locale();
            for cat in Cat::ALL {
                let t = vl.table(cat).unwrap_or_else(|| panic!("{what}: {cat:?} has a table"));
                assert!(t.same(v2.locale().table(cat).unwrap()), "{what}: {cat:?} table shared");
                shared += 1;
                let number = u32::try_from(cat.number()).unwrap();
                // The name item's index has no entry (`nl_langinfo` relies on it to take its slow path).
                assert!(v.entry(Key::of(number, 0xffff)).is_none() && t.0.len() < 0xffff, "{what}: {cat:?} name item");
                for i in 0..t.0.len() + 6 {
                    let index = u32::try_from(i).unwrap();
                    // The hot lookup (`nl_langinfo`): the same entry; none past the table.
                    match (v.entry(Key::of(number, index)), t.0.get(i)) {
                        (Some(e), Some(w)) => assert_eq!(e, w, "{what}: {cat:?} entry {i} by number"),
                        (None, None) => {}
                        (e, w) => panic!("{what}: {cat:?} entry {i}: {e:?} vs {w:?}"),
                    }
                    assert!([6u32, 13, 0x7fff, 0xffff].iter().all(|&n| v.entry(Key::of(n, index)).is_none()), "{what}: bad category numbers (entry)");
                    let want = l.item_parsed(cat, i);
                    assert_eq!(vl.item(cat, i), want, "{what}: {cat:?} item {i}");
                    assert_eq!(vl.string(cat, i), l.string(cat, i), "{what}: {cat:?} string {i}");
                    match want {
                        Item::Word(_) => words += 1,
                        Item::Bytes(b) => strings += usize::from(!b.is_empty()),
                    }
                }
            }
        }
        // Not vacuous: word and string items both occur in plenty.
        assert!(words > 100 && strings > 1000 && shared == 5 * 12, "{words} {strings} {shared}");
    }

    /// The compiled `LC_CTYPE`s the class-table tests read: `en_US.UTF-8` (compiled here) and the
    /// system's `C.utf8` file when it is installed.
    fn file_ctypes() -> Vec<(Locale, String)> {
        let mut out = Vec::new();
        let en = "en_US.UTF-8";
        out.push((Locale::C.with(Cat::Ctype, en.as_bytes(), Data::File(category(en, "LC_CTYPE"))).unwrap(), en.to_string()));
        match std::fs::read("/usr/lib/locale/C.utf8/LC_CTYPE") {
            Ok(b) => {
                let bytes: &'static [u8] = Box::leak(b.into_boxed_slice());
                let cat = Category::parse(bytes).expect("the system C.utf8 LC_CTYPE parses");
                out.push((Locale::C.with(Cat::Ctype, b"C.utf8", Data::File(cat)).unwrap(), "system C.utf8".to_string()));
            }
            Err(e) => println!("SKIPPED: the system C.utf8 locale: /usr/lib/locale/C.utf8/LC_CTYPE is not installed ({e})"),
        }
        out
    }

    /// The wide tables of a compiled `LC_CTYPE`.
    fn wide_of(l: &Locale) -> ctype::Wide {
        match l.ctype() {
            Ctype::File(f) => f.wide(),
            _ => panic!("a compiled LC_CTYPE"),
        }
    }

    /// Spec §5.2 (s5_2_g_0: the classes follow the locale's definition; s5_2_c_0: `isw*` and
    /// `iswctype` classify by them), D-5.10: a compiled `LC_CTYPE`'s lazily resolved class-word
    /// table equals the walk of the file's class tables (`w_classes_file`; `is_w_file` per
    /// class) for every code point through U+10FFFF, 0x110000 and the edge values, as a whole
    /// word and for each of the 12 standard classes through the view, in `en_US.UTF-8` and the
    /// system `C.utf8` file. Each table starts unresolved and ends with every block resolved,
    /// once sharing the built-in leaves and once with every leaf in the pool (or walked when the
    /// pool is full), so the three stage-1 kinds are all read.
    #[test]
    fn file_class_tables_equal_the_file_walk() {
        use crate::ctype::{self as cls, Class, STANDARD_MASKS};
        use classes::ClassTable;
        let edges = [0x11_0000u32, 0x11_00ff, 0x7fff_ffff, 0xffff_fffe, 0xffff_ffff];
        for (l, what) in file_ctypes() {
            let w = wide_of(&l);
            for share in [true, false] {
                let t: &'static ClassTable = Box::leak(Box::new(ClassTable::file_for_test(share)));
                assert_eq!(t.census(), [classes_len(), 0, 0, 0], "{what}: a new table is unresolved");
                for c in (0..=0x10_ffffu32).chain(edges) {
                    let want = cls::w_classes_file(c, &w).0;
                    assert_eq!(t.word(c, Some(&w)), want, "{what} share {share}: word {c:#x}");
                    if c <= 0x10_ffff && t.hit(c).is_some() {
                        assert_eq!(t.hit(c), Some(want), "{what} share {share}: resolved word {c:#x}");
                        // The mask test of each leaf kind (`isw*`'s inline path), one class per
                        // code point in turn.
                        let m = STANDARD_MASKS.get(usize::try_from(c).unwrap() % STANDARD_MASKS.len()).copied().unwrap();
                        assert_eq!(t.test(c, m), Some(i32::from(want & m != 0)), "{what} share {share}: test {c:#x} mask {m:#x}");
                    }
                }
                let [unresolved, builtin, pool, walk] = t.census();
                println!("{what} share {share}: {builtin} built-in leaves, {pool} pool leaves, {walk} walked blocks");
                assert_eq!(unresolved, 0, "{what} share {share}: every block resolved");
                if share {
                    assert!(builtin > 0, "{what}: built-in leaves are shared");
                } else {
                    assert!(builtin == 0 && pool > 0, "{what}: without sharing the pool holds the leaves ({pool}, {walk})");
                }
            }
            let v = view::LocaleView::new(l, 9, &|_, _| None).unwrap();
            let mut members = [0usize; 12];
            for c in (0..=0x10_ffffu32).chain(edges) {
                assert_eq!(v.class_word(c), cls::w_classes_file(c, &w).0, "{what}: view word {c:#x}");
                for (k, &m) in STANDARD_MASKS.iter().enumerate() {
                    let has = cls::is_w_file(c, Class(m), &w);
                    assert_eq!(v.isw(c, Class(m)), has, "{what}: isw {c:#x} class {k}");
                    if let Some(n) = members.get_mut(k) {
                        *n += usize::from(has);
                    }
                }
            }
            // Not vacuous: every class has members, alphabetic ones far beyond ASCII.
            assert!(members.iter().all(|&n| n > 0) && members.get(2).is_some_and(|&n| n > 10_000), "{what}: {members:?}");
        }
    }

    /// no spec clause (D-5.10: the paths without a leaf): a block marked as having no leaf (a
    /// full pool) and a compiled view's table without a slot answer by the file walk, and
    /// neither is ever written.
    #[test]
    fn walking_class_tables_equal_the_file_walk() {
        use classes::ClassTable;
        let (l, what) = file_ctypes().into_iter().next().unwrap();
        let w = wide_of(&l);
        let marked = ClassTable::file_for_test(true);
        for block in [0usize, 3, 0x4e] {
            marked.mark_walk_for_test(block);
        }
        let none = ClassTable::walk_for_test();
        let mut members = 0usize;
        for c in (0..0x400u32).chain(0x4e00..0x4f00) {
            let want = crate::ctype::w_classes_file(c, &w).0;
            assert_eq!(marked.word(c, Some(&w)), want, "{what}: marked block {c:#x}");
            if [0u32, 3, 0x4e].contains(&(c >> 8)) {
                assert_eq!(marked.hit(c), None, "{what}: no leaf for {c:#x}");
            }
            assert_eq!(none.word(c, Some(&w)), want, "{what}: no slot {c:#x}");
            members += usize::from(want != 0);
        }
        let [unresolved, builtin, pool, walk] = marked.census();
        assert_eq!((unresolved, builtin + pool, walk), (classes_len() - 5, 2, 3), "{what}: the marked blocks stay marked");
        assert_eq!(none.census(), [classes_len(), 0, 0, 0], "{what}: a table without a slot is never written");
        assert!(members > 500, "{what}: {members}");
    }

    /// no spec clause (D-5.10: a block is resolved once; a thread whose miss was due and that
    /// lost the race keeps the winner's result): the resolution of a block another thread
    /// already resolved answers every character by the file walk, whether the winner found no
    /// room for a leaf (a full pool: the block walks from then on) or published a leaf, and it
    /// writes nothing; in `en_US.UTF-8` and the system `C.utf8` file, with shared and pool leaves.
    #[test]
    fn late_block_resolution_answers_by_the_winner() {
        use classes::ClassTable;
        for (l, what) in file_ctypes() {
            let w = wide_of(&l);
            let mut members = 0usize;
            for share in [true, false] {
                for block in [0u32, 3, 0x1f, 0x4e] {
                    let first = block << 8;
                    let want: Vec<u16> = (first..first + 256).map(|c| crate::ctype::w_classes_file(c, &w).0).collect();
                    members += want.iter().filter(|&&v| v != 0).count();
                    // The winner found the pool full.
                    let walked = ClassTable::file_for_test(share);
                    walked.mark_walk_for_test(block as usize);
                    // The winner published a leaf (`after` 0: the first miss resolves).
                    let leafed = ClassTable::file_for_test(share);
                    assert_eq!(leafed.word(first, Some(&w)), want[0], "{what} share {share}: winner {first:#x}");
                    let won = leafed.census();
                    assert_eq!(won[0], classes_len() - 1, "{what} share {share}: the winner resolved the block");
                    for (c, &v) in (first..).zip(&want) {
                        assert_eq!(walked.resolve_late_for_test(c, &w, share), v, "{what} share {share}: late resolution of a walking block {c:#x}");
                        assert_eq!(leafed.resolve_late_for_test(c, &w, share), v, "{what} share {share}: late resolution of a leaf block {c:#x}");
                    }
                    let [unresolved, builtin, pool, walk] = walked.census();
                    assert_eq!((unresolved, builtin + pool, walk), (classes_len() - 1, 0, 1), "{what} share {share}: the walking block stays as the winner left it");
                    assert_eq!(leafed.census(), won, "{what} share {share}: the leaf block stays as the winner left it");
                }
            }
            // Not vacuous: the blocks hold characters with classes (a zero answer is wrong).
            assert!(members > 1000, "{what}: {members}");
        }
    }

    /// no spec clause (D-5.10 as amended by WCTYPE-TRIE-FILE-8: a compiled locale's block is
    /// resolved at a set miss, the misses before walk): a block answers by the walk, as a whole
    /// word and per class, and stays unresolved for exactly `after` misses; the next miss
    /// resolves it, and from then on it is a hit. The slots' tables wait for more than the
    /// handful of questions a short program asks.
    #[test]
    fn class_table_resolves_at_its_miss_threshold() {
        use crate::ctype::{self as cls, Class};
        use classes::ClassTable;
        let (l, what) = file_ctypes().into_iter().next().unwrap();
        let w = wide_of(&l);
        let after = 3u32;
        // A member and two characters with classes other than the one asked (the answer must be
        // the asked class's, not any class's).
        for (c, m) in [(0xe9u32, Class::UPPER), (0x3a9, Class::DIGIT), (0x4e00, Class::ALPHA)] {
            let want = cls::w_classes_file(c, &w).0;
            assert_eq!(want & m.0 != 0, c == 0x4e00, "{what} {c:#x}: the case is not vacuous");
            for word in [true, false] {
                let t = ClassTable::file_after_for_test(after);
                for k in 0..=after {
                    assert_eq!(t.hit(c), None, "{what} {c:#x}: unresolved before miss {}", k + 1);
                    if word {
                        assert_eq!(t.word(c, Some(&w)), want, "{what} {c:#x}: word at miss {}", k + 1);
                    } else {
                        assert_eq!(t.test_miss(c, m, Some(&w)), i32::from(cls::is_w_file(c, m, &w)), "{what} {c:#x}: test at miss {}", k + 1);
                    }
                    let resolved = classes_len() - t.census()[0];
                    assert_eq!(resolved, usize::from(k == after), "{what} {c:#x}: resolved blocks after miss {}", k + 1);
                }
                assert_eq!(t.hit(c), Some(want), "{what} {c:#x}: a hit once resolved");
                assert_eq!(t.test(c, m.0), Some(i32::from(want & m.0 != 0)), "{what} {c:#x}: resolved test");
            }
        }
        // The slots' count: 16 questions in one block (a short program's handful) resolve nothing.
        let t = ClassTable::file_after_for_test(ClassTable::RESOLVE_AFTER_FOR_TEST);
        for _ in 0..16 {
            assert_eq!(t.word(0xe9, Some(&w)), cls::w_classes_file(0xe9, &w).0, "{what}: slot count word");
        }
        assert_eq!(t.census()[0], classes_len(), "{what}: a short program's few questions resolve no block");
    }

    /// The number of stage-1 entries (blocks of 256 code points through U+10FFFF).
    fn classes_len() -> usize {
        0x11_0000 >> 8
    }

    /// no spec clause (D-5.10, WCTYPE-TRIE-FILE-10: a built-in table is all zero bytes, so it
    /// stays in `.bss` and start-up never touches it): a built-in table starts with every block
    /// unresolved and resolves a block at its first miss, through `word` and through
    /// `test_miss` (the `isw*` path), to its generated leaf. Every character of the blocks
    /// asked equals the generated word, the first one misses and the rest hit, and no other
    /// block is written; above U+10FFFF nothing has a class and nothing is written.
    #[test]
    fn builtin_class_tables_resolve_a_block_at_its_first_miss() {
        use crate::ctype::{Class, STANDARD_MASKS};
        use crate::unicode::{self, class_words};
        use classes::ClassTable;
        for (utf8, s1, what) in [(false, &class_words::C_STAGE1, "C"), (true, &class_words::C_UTF8_STAGE1, "C.UTF-8")] {
            let by_word = ClassTable::builtin_for_test(utf8);
            let by_test = ClassTable::builtin_for_test(utf8);
            assert_eq!(by_word.census(), [classes_len(), 0, 0, 0], "{what}: unresolved at first");
            for (n, block) in [0u32, 0x03, 0x4e, 0x10ff].into_iter().enumerate() {
                let first = block << 8;
                assert_eq!(by_word.hit(first), None, "{what} {first:#x}: unresolved before its first miss");
                assert_eq!(by_test.test(first, Class::ALPHA.0), None, "{what} {first:#x}: test misses first");
                let mut members = 0usize;
                for c in first..first + 256 {
                    let want = unicode::class_word(s1, c);
                    let m = STANDARD_MASKS.get(usize::try_from(c % 12).unwrap_or(0)).copied().unwrap_or(0);
                    assert_eq!(by_word.word(c, None), want, "{what}: word {c:#x}");
                    assert_eq!(by_word.hit(c), Some(want), "{what}: a hit once resolved {c:#x}");
                    let got = by_test.test(c, m).unwrap_or_else(|| by_test.test_miss(c, Class(m), None));
                    assert_eq!(got, i32::from(want & m != 0), "{what}: test {c:#x} mask {m:#x}");
                    members += usize::from(want != 0);
                }
                // Not vacuous: ASCII has classes in both, U+0300 and U+4E00 blocks in C.UTF-8.
                assert!(members > 0 || block == 0x10ff || (!utf8 && block != 0), "{what} block {block:#x}: not vacuous");
                assert_eq!(by_word.census(), [classes_len() - n - 1, n + 1, 0, 0], "{what}: only the blocks asked");
                assert_eq!(by_test.census(), [classes_len() - n - 1, n + 1, 0, 0], "{what}: only the blocks asked (test)");
            }
            assert_eq!(by_word.word(0x11_0000, None), 0, "{what}: above U+10FFFF");
            assert_eq!(by_test.test_miss(0xffff_ffff, Class::ALPHA, None), 0, "{what}: above U+10FFFF (test)");
            assert_eq!(by_word.census()[1], 4, "{what}: nothing written above U+10FFFF");
        }
    }

    /// no spec clause (D-5.10: a block is resolved once and published whole): many threads
    /// touching one unresolved block at once all get the file walk's words, and the block ends
    /// resolved; with a built-in leaf and with a pool leaf.
    #[test]
    fn class_table_first_touch_race() {
        use classes::ClassTable;
        use std::sync::{Arc, Barrier};
        let (l, what) = file_ctypes().into_iter().next().unwrap();
        let w = wide_of(&l);
        for (share, first) in [(true, 0x4e00u32), (false, 0x0300), (true, 0x0000), (false, 0x1f00)] {
            let t: &'static ClassTable = Box::leak(Box::new(ClassTable::file_for_test(share)));
            let want: Vec<u16> = (first..first + 256).map(|c| crate::ctype::w_classes_file(c, &w).0).collect();
            let n = 16;
            let bar = Arc::new(Barrier::new(n));
            let threads: Vec<_> = (0..n)
                .map(|k| {
                    let bar = Arc::clone(&bar);
                    std::thread::spawn(move || {
                        bar.wait();
                        // Each thread starts at a different character of the block.
                        (0..256u32).map(|i| first + (i + 16 * k as u32) % 256).map(|c| (c, t.word(c, Some(&w)))).collect::<Vec<_>>()
                    })
                })
                .collect();
            for h in threads {
                for (c, got) in h.join().unwrap() {
                    assert_eq!(got, want[(c - first) as usize], "{what} share {share}: {c:#x}");
                }
            }
            let [unresolved, builtin, pool, walk] = t.census();
            assert_eq!((unresolved, builtin + pool + walk), (classes_len() - 1, 1), "{what} share {share}: one block resolved");
            for c in first..first + 256 {
                assert!(t.hit(c).is_none_or(|v| v == want[(c - first) as usize]), "{what} share {share}: hit {c:#x}");
            }
        }
    }

    /// D-7.13: a locale view's wide class tests, case maps and widths equal the per-call reads
    /// (`wclasses`, `wtrans`, `display_width`: the oracle), and so does the masked `is_w`, for
    /// every code point through U+10FFFF (and 0x110000) and the edge values (PERF-WCTYPE-ENUS: the
    /// inline hit paths of `isw` and `wtrans`), in C, C.UTF-8 and compiled UTF-8,
    /// Latin-1 and EUC-JP locales. This covers the view's U+0000..U+00FF table (WCTYPE-LOCALE)
    /// against the table walk for all 256 entries, every one-bit mask and mixed masks.
    #[test]
    fn view_equals_the_per_call_reads() {
        use crate::ctype::{self, Class, Trans};
        use view::LocaleView;
        let mut locales = vec![(Locale::C, "C".to_string()), (Locale::c_utf8(b"C.UTF-8"), "C.UTF-8".to_string())];
        for name in ["en_US.UTF-8", "de_DE.ISO-8859-1", "ja_JP.EUC-JP"] {
            let l = Locale::C.with(Cat::Ctype, name.as_bytes(), Data::File(category(name, "LC_CTYPE"))).unwrap();
            locales.push((l, name.to_string()));
        }
        let masks: Vec<Class> = (0..16).map(|b| Class(1 << b)).chain([Class::ALNUM, Class(Class::ALPHA.0 | Class::DIGIT.0), Class(0xffff), Class(0)]).collect();
        let (mut members, mut mapped, mut wide) = (0usize, 0usize, 0usize);
        for (l, what) in &locales {
            let v = LocaleView::new(*l, 7, &|_, _| None).unwrap();
            assert_eq!(v.handle(), 7);
            assert!(*v.locale() == *l, "{what}: locale");
            for c in (0..=0x11_0000u32).chain([0x7fff_ffff, 0xffff_ffff]) {
                let all = ctype::wclasses(c, l);
                for &m in &masks {
                    let want = all.intersects(m);
                    assert_eq!(v.isw(c, m), want, "{what}: isw {c:#x} {m:?}");
                    assert_eq!(ctype::is_w(c, m, l), want, "{what}: is_w {c:#x} {m:?}");
                    members += usize::from(want);
                }
                for (upper, t) in [(true, Trans::Upper), (false, Trans::Lower)] {
                    let want = ctype::wtrans(c, t, l);
                    // Twice: the first call fills the Latin-1 cache, the second reads it (WL-REGRESS-2).
                    assert_eq!(v.wtrans(c, upper), want, "{what}: wtrans {c:#x} {upper}");
                    assert_eq!(v.wtrans(c, upper), want, "{what}: wtrans {c:#x} {upper} (cached)");
                    mapped += usize::from(want != c);
                }
                let want = crate::text::display_width(c, l);
                assert_eq!(v.width(c), want, "{what}: width {c:#x}");
                assert_eq!(v.width(c), want, "{what}: width {c:#x} (cached)");
                wide += usize::from(want == 2);
            }
        }
        // The oracle is not vacuous: classes, case maps and double-width characters all occur.
        assert!(members > 100_000 && mapped > 1000 && wide > 1000, "{members} {mapped} {wide}");
        // The "C" view the global module keeps as a static.
        assert!(*LocaleView::c().locale() == Locale::C && LocaleView::c().handle() == 0);
    }
}
