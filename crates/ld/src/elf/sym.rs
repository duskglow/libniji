//! Dynamic symbol table (`DT_SYMTAB`) and symbol version index table (`DT_VERSYM`).

use super::{ElfError, Rd, SYM_SIZE, VERSYM_HIDDEN};

/// A `versym` entry: a version index and the hidden bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionIndex {
    /// The index: 0 local, 1 global (base), otherwise a `vd_ndx` or `vna_other`.
    pub index: u16,
    /// The symbol's version is hidden (not the default version).
    pub hidden: bool,
}

/// The symbol version table.
#[derive(Clone, Copy, Debug)]
pub struct Versym<'a> {
    pub(super) b: &'a [u8],
    pub(super) be: bool,
    pub(super) count: Option<u32>,
    pub(super) max: u16,
}

impl<'a> Versym<'a> {
    /// The dynamic symbol count from the hash tables (see [`super::Dynamic::symbol_count`]), if known.
    #[must_use]
    pub fn count(&self) -> Option<u32> {
        self.count
    }

    /// The highest version index a definition or requirement gives (at least 1).
    #[must_use]
    pub fn max_index(&self) -> u16 {
        self.max
    }

    /// The entries' bytes from the table's start to the end of the mapped bytes, and whether they
    /// are big-endian (the validated walk reads them in place).
    #[must_use]
    #[inline]
    pub(crate) fn raw(&self) -> (&'a [u8], bool) {
        (self.b, self.be)
    }

    /// The version of symbol `sym`.
    ///
    /// # Errors
    ///
    /// [`ElfError::SymbolIndex`] for an entry past the mapped bytes, [`ElfError::VersionIndex`] for an
    /// index above [`Versym::max_index`].
    pub fn get(&self, sym: u32) -> Result<VersionIndex, ElfError> {
        let off = usize::try_from(sym).ok().and_then(|s| s.checked_mul(2));
        let raw = off.and_then(|o| Rd { b: self.b, be: self.be }.u16(o)).ok_or(ElfError::SymbolIndex(sym))?;
        let index = raw & !VERSYM_HIDDEN;
        if index > self.max {
            return Err(ElfError::VersionIndex(sym, raw));
        }
        Ok(VersionIndex { index, hidden: raw & VERSYM_HIDDEN != 0 })
    }
}

/// ELF symbol binding visible only within its defining object.
pub const STB_LOCAL: u8 = 0;
/// ELF symbol binding exported across dynamic objects with strong precedence.
pub const STB_GLOBAL: u8 = 1;
/// ELF symbol binding exported across objects with overridable precedence.
pub const STB_WEAK: u8 = 2;
/// `STB_GNU_UNIQUE`: one definition per namespace.
pub const STB_GNU_UNIQUE: u8 = 10;
/// ELF symbol kind for untyped labels and assembly markers.
pub const STT_NOTYPE: u8 = 0;
/// ELF symbol kind denoting a data variable or array.
pub const STT_OBJECT: u8 = 1;
/// ELF symbol kind denoting executable code.
pub const STT_FUNC: u8 = 2;
/// ELF symbol kind denoting an unallocated tentative definition.
pub const STT_COMMON: u8 = 5;
/// ELF symbol kind denoting a thread-local storage offset.
pub const STT_TLS: u8 = 6;
/// `STT_GNU_IFUNC`: the value is a resolver, called at bind time.
pub const STT_GNU_IFUNC: u8 = 10;
/// ELF visibility allowing normal dynamic preemption.
pub const STV_DEFAULT: u8 = 0;
/// Processor-reserved ELF visibility hiding a symbol from other objects.
pub const STV_INTERNAL: u8 = 1;
/// ELF visibility preventing dynamic export outside the defining DSO.
pub const STV_HIDDEN: u8 = 2;
/// ELF visibility exporting a symbol while forbidding external preemption.
pub const STV_PROTECTED: u8 = 3;
/// `SHN_UNDEF`: the symbol is not defined in this object.
pub const SHN_UNDEF: u16 = 0;

/// One dynamic symbol (`Elf64_Sym`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sym {
    /// `st_name`: offset of the name in the string table.
    pub name: u32,
    /// `st_info`: binding (high four bits) and type (low four bits).
    pub info: u8,
    /// `st_other`: the visibility in the low two bits.
    pub other: u8,
    /// `st_shndx`: [`SHN_UNDEF`] for an undefined symbol.
    pub shndx: u16,
    /// `st_value`.
    pub value: u64,
    /// `st_size`.
    pub size: u64,
}

impl Sym {
    /// The binding (`STB_*`).
    #[must_use]
    pub fn bind(&self) -> u8 {
        self.info >> 4
    }
    /// The type (`STT_*`).
    #[must_use]
    pub fn kind(&self) -> u8 {
        self.info & 0xf
    }
    /// The visibility (`STV_*`).
    #[must_use]
    pub fn visibility(&self) -> u8 {
        self.other & 3
    }
}

/// The dynamic symbol table.
#[derive(Clone, Copy, Debug)]
pub struct Symtab<'a> {
    pub(super) b: &'a [u8],
    pub(super) be: bool,
    /// The count, when `known` (an `Option<u32>` would make the view a word larger).
    pub(super) n: u32,
    pub(super) known: bool,
}

impl<'a> Symtab<'a> {
    /// The dynamic symbol count from the hash tables (see [`super::Dynamic::symbol_count`]), if known.
    #[must_use]
    pub fn count(&self) -> Option<u32> {
        self.known.then_some(self.n)
    }

    /// The entries' bytes from the table's start to the end of the mapped bytes, and whether they
    /// are big-endian (the validated walk reads them in place).
    #[must_use]
    #[inline]
    pub(crate) fn raw(&self) -> (&'a [u8], bool) {
        (self.b, self.be)
    }

    /// Symbol `i`.
    ///
    /// # Errors
    ///
    /// [`ElfError::SymbolIndex`] for an index at or past [`Symtab::count`] or an entry past the mapped bytes.
    pub fn get(&self, i: u32) -> Result<Sym, ElfError> {
        let bad = ElfError::SymbolIndex(i);
        if self.count().is_some_and(|c| i >= c) {
            return Err(bad);
        }
        // One bounds check for the whole entry, then fixed-offset fields (hot: read per hash
        // candidate and per relocation).
        let at = usize::try_from(i).ok().and_then(|n| n.checked_mul(SYM_SIZE)).ok_or(bad)?;
        let e = self.b.get(at..).and_then(<[u8]>::first_chunk::<SYM_SIZE>).ok_or(bad)?;
        Ok(Sym::decode(e, self.be))
    }

    /// The symbols, in index order, whose range in an object loaded at `bias` holds `addr`: `start =
    /// bias + st_value` (wrapping) with `start <= addr` and `addr - start < st_size`, or `addr ==
    /// start`. Each entry's value and size are read first and the whole symbol is decoded only when
    /// its range holds `addr` (`dladdr` scans every symbol of an object). The entries are those
    /// [`Symtab::get`] reads: below [`Symtab::count`] (none when it is unknown) and within the mapped
    /// bytes.
    pub fn holding(&self, bias: u64, addr: u64) -> impl Iterator<Item = (u32, Sym)> + '_ {
        let n = self.count().and_then(|c| usize::try_from(c).ok()).unwrap_or(0);
        let bytes = self.b.get(..n.saturating_mul(SYM_SIZE).min(self.b.len())).unwrap_or(&[]);
        let be = self.be;
        let w8 = move |a: [u8; 8]| if be { u64::from_be_bytes(a) } else { u64::from_le_bytes(a) };
        bytes.as_chunks::<SYM_SIZE>().0.iter().zip(0u32..).filter_map(move |(e, k)| {
            let e = e.first_chunk::<SYM_SIZE>()?;
            let (v, s) = e.split_at(8).1.split_at(8);
            let start = bias.wrapping_add(w8(*v.first_chunk::<8>()?));
            let off = addr.checked_sub(start)?;
            if off >= w8(*s.first_chunk::<8>()?) && off != 0 {
                return None;
            }
            Some((k, Sym::decode(e, be)))
        })
    }
}

impl Sym {
    /// The symbol in the 24 bytes of an `Elf64_Sym` in byte order `be`.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn decode(e: &[u8; SYM_SIZE], be: bool) -> Sym {
        let w4 = |a: [u8; 4]| if be { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let w8 = |a: [u8; 8]| if be { u64::from_be_bytes(a) } else { u64::from_le_bytes(a) };
        let shndx = if be { u16::from_be_bytes([e[6], e[7]]) } else { u16::from_le_bytes([e[6], e[7]]) };
        let (name, value, size) = (w4([e[0], e[1], e[2], e[3]]), w8([e[8], e[9], e[10], e[11], e[12], e[13], e[14], e[15]]), w8([e[16], e[17], e[18], e[19], e[20], e[21], e[22], e[23]]));
        Sym { name, info: e[4], other: e[5], shndx, value, size }
    }
}
