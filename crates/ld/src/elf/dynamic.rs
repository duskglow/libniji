//! ELF64 dynamic section (`PT_DYNAMIC`), string table lookups, and table accessors.

use core::marker::PhantomData;

use crate::arch::Arch;

use super::hash::{GnuHash, SysvHash};
use super::reloc::{Relas, Relrs};
use super::sym::{Symtab, Versym};
use super::ver::{
    VERDAUX_STEP, VERDEF_STEP, VERNAUX_STEP, VERNEED_STEP, Verdefs, Verneeds, advance,
};
use super::{
    DYN_SIZE, Elf, ElfError, RELA_SIZE, RELR_SIZE, Rd, SYM_SIZE, Table, VERDAUX_SIZE, VERDEF_SIZE,
    VERNAUX_SIZE, VERNEED_SIZE, VERSYM_HIDDEN, VER_CURRENT, dt, pt, word,
};

impl<'a> Elf<'a> {
    /// The dynamic section, if the object has `PT_DYNAMIC`.
    ///
    /// # Errors
    ///
    /// [`ElfError::OutOfRange`], [`ElfError::DynamicSize`], [`ElfError::DynamicUnterminated`],
    /// [`ElfError::DuplicateDynamic`], [`ElfError::MissingStrtab`], [`ElfError::MissingStrsz`], or
    /// the [`Elf::bytes_at`] errors for the string table.
    pub fn dynamic(&self) -> Result<Option<Dynamic<'a>>, ElfError> {
        let Some(ph) = self.find(pt::DYNAMIC) else { return Ok(None) };
        let all = self.segment_bytes(&ph)?;
        if all.len().checked_rem(DYN_SIZE) != Some(0) {
            return Err(ElfError::DynamicSize);
        }
        let be = self.rd.be;
        let (mut strtab, mut strsz, mut wants_strings) = (None, None, false);
        let mut slots = [0u8; SLOT_TAGS.len()];
        let mut seen = 0u8;
        let mut count = 0usize;
        let mut ended = false;
        for e in all.as_chunks::<DYN_SIZE>().0.iter() {
            let (Some(t), Some(v)) = (e.first_chunk::<8>(), e.last_chunk::<8>()) else { break };
            let (tag, val) = (word(t, be), word(v, be));
            count = count.wrapping_add(1);
            // Where each tag the loader reads is, noted in this one pass, with one
            // lookup per entry ([`note_of`]).
            let n = note_of(tag);
            if n & NOTE_SEEN != 0 {
                seen |= n & !NOTE_SEEN;
            } else if let Some(s) = usize::from(n).checked_sub(1).and_then(|i| slots.get_mut(i)) {
                if *s == 0 {
                    *s = u8::try_from(count).ok().filter(|&p| p < SLOT_WALK).unwrap_or(SLOT_WALK);
                } else {
                    *s |= SLOT_DUP;
                }
            }
            match tag {
                dt::NULL => {
                    ended = true;
                    break;
                }
                dt::STRTAB | dt::STRSZ => {
                    let slot = if tag == dt::STRTAB { &mut strtab } else { &mut strsz };
                    if slot.replace(val).is_some() {
                        return Err(ElfError::DuplicateDynamic(tag));
                    }
                }
                dt::NEEDED | dt::SONAME | dt::RPATH | dt::RUNPATH => wants_strings = true,
                dt::AUDIT | dt::DEPAUDIT => {
                    wants_strings = true;
                    seen |= SEEN_AUDIT;
                }
                _ => {}
            }
        }
        if !ended {
            return Err(ElfError::DynamicUnterminated);
        }
        let strtab = match (strtab, strsz) {
            (Some(addr), Some(size)) => Some(self.bytes_at(addr, size)?),
            (Some(_), None) => return Err(ElfError::MissingStrsz),
            (None, Some(_)) => return Err(ElfError::MissingStrtab),
            (None, None) if wants_strings => return Err(ElfError::MissingStrtab),
            (None, None) => None,
        };
        let used = all.get(..count.checked_mul(DYN_SIZE).ok_or(ElfError::DynamicUnterminated)?).ok_or(ElfError::DynamicUnterminated)?;
        Ok(Some(Dynamic { b: used, be, slots, seen, strtab, elf: *self }))
    }
}

/// One dynamic entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynEntry {
    /// `d_tag`.
    pub tag: u64,
    /// `d_val` / `d_ptr`.
    pub val: u64,
}

/// The dynamic section: its entries up to and including the first `DT_NULL`, and the string table
/// (`DT_STRTAB`, `DT_STRSZ`) resolved through the `PT_LOAD` segments.
#[derive(Clone, Copy, Debug)]
pub struct Dynamic<'a> {
    /// The entries' bytes and their byte order (a reader, [`Dynamic::rd`]), kept as two fields so
    /// `slots` fit beside them in the reader's padding.
    b: &'a [u8],
    be: bool,
    /// Where each of the [`SLOT_TAGS`] is, noted by the pass that checks the section, so reading a
    /// tag walks no entries (D-27.113): 0 no entry; else the first entry's index plus one, or
    /// [`SLOT_WALK`] for an index too large to note (then found by walking); [`SLOT_DUP`] set when
    /// a second entry has the tag.
    slots: [u8; SLOT_TAGS.len()],
    /// Which groups of the start's other tags ([`seen_bit`]: the initialization and finalization
    /// hooks, `DT_RPATH`, `DT_RUNPATH`) have an entry, noted by the same pass: a clear bit answers
    /// "absent" without walking (the byte fits in the padding beside `slots`).
    seen: u8,
    strtab: Option<&'a [u8]>,
    pub(crate) elf: Elf<'a>,
}

/// `33^k` modulo 2^32, `k` from 0 to 8: the GNU hash's multiplier over `k` bytes.
const POW33: [u32; 9] = [pow33(0), pow33(1), pow33(2), pow33(3), pow33(4), pow33(5), pow33(6), pow33(7), pow33(8)];

/// `33^k` modulo 2^32.
const fn pow33(k: u32) -> u32 {
    let (mut p, mut i) = (1u32, 0);
    while i < k {
        p = p.wrapping_mul(33);
        i = i.wrapping_add(1);
    }
    p
}

/// The GNU hash's contribution of the eight bytes of `x` (lowest first, as in memory):
/// `sum c_i * 33^(7-i)` modulo 2^32. Pairs in 16-bit lanes (`c0 * 33 + c1` is at most 8,670), then
/// pairs of pairs in 32-bit lanes (at most 9,450,300), then the two halves: no lane carries into the
/// next, so each multiply is one instruction for all lanes. Zero bytes at the bottom of `x` add
/// nothing: `x` shifted up by `8 * (8 - n)` gives the sum over its first `n` bytes.
#[allow(clippy::inline_always)]
#[inline(always)]
fn word_poly(x: u64) -> u32 {
    const LO8: u64 = 0x00FF_00FF_00FF_00FF;
    const LO16: u64 = 0x0000_FFFF_0000_FFFF;
    let pairs = (x & LO8).wrapping_mul(33).wrapping_add(x.wrapping_shr(8) & LO8);
    let quads = (pairs & LO16).wrapping_mul(1089).wrapping_add(pairs.wrapping_shr(16) & LO16);
    let (lo, hi) = (u32::try_from(quads & 0xFFFF_FFFF).unwrap_or(0), u32::try_from(quads.wrapping_shr(32)).unwrap_or(0));
    lo.wrapping_mul(1_185_921).wrapping_add(hi)
}

/// The length of the NUL-terminated string at the start of `rest` and its GNU hash
/// (`symbols::gnu_hash`), in one pass; `None` without a NUL. Eight bytes at a time:
/// the lowest set bit of `(w - 0x0101..01) & !w & 0x8080..80` marks the
/// word's first zero byte (a borrow only sets bits above a zero byte). The `n` bytes before it, moved
/// to the word's top, hash in one step ([`word_poly`]): `h * 33^n + poly`. Byte by byte only where
/// fewer than eight bytes are left.
#[allow(clippy::inline_always)]
#[inline(always)]
fn name_hash(rest: &[u8]) -> Option<(usize, u32)> {
    let mut h = 5381u32;
    let mut done = 0usize;
    while let Some(w) = rest.get(done..).and_then(<[u8]>::first_chunk::<8>) {
        let x = u64::from_le_bytes(*w);
        let zero = x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080;
        if zero == 0 {
            h = h.wrapping_mul(POW33[8]).wrapping_add(word_poly(x));
            done = done.wrapping_add(8);
            continue;
        }
        let n = zero.trailing_zeros().wrapping_shr(3);
        let k = usize::try_from(n).unwrap_or(0);
        if let Some(&p) = POW33.get(k).filter(|_| k != 0) {
            h = h.wrapping_mul(p).wrapping_add(word_poly(x.wrapping_shl(64u32.wrapping_sub(n.wrapping_mul(8)))));
        }
        return Some((done.wrapping_add(k), h));
    }
    for (n, &c) in rest.get(done..).unwrap_or(&[]).iter().enumerate() {
        if c == 0 {
            return Some((done.wrapping_add(n), h));
        }
        h = h.wrapping_mul(33).wrapping_add(u32::from(c));
    }
    None
}

#[cfg(test)]
mod name_hash_tests {
    /// Covers no spec clause (GNU hash section format: `h = h * 33 + c` from 5381): the word-at-a-time
    /// hash and length equal the byte fold for every length from 0 to 24, bytes from the whole range
    /// (above 0x7f too, which the lane bounds must hold), the string followed by eight or more bytes
    /// (the word path) or by fewer (the byte tail), and bytes after the NUL that must not count.
    #[test]
    fn name_hash_matches_the_byte_fold() {
        let fold = |s: &[u8]| s.iter().fold(5381u32, |h, &c| h.wrapping_mul(33).wrapping_add(u32::from(c)));
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for len in 0..=24usize {
            for round in 0..64 {
                let name: Vec<u8> = (0..len)
                    .map(|i| {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        let b = u8::try_from(seed & 0xff).unwrap_or(1);
                        match (round, i % 3) {
                            (0, _) => 0xff,
                            (1, _) => 0x80,
                            (2, 0) => 0x01,
                            _ => b.max(1),
                        }
                    })
                    .collect();
                for after in [0usize, 3, 7, 8, 15] {
                    let mut t = name.clone();
                    t.push(0);
                    t.extend((0..after).map(|j| u8::try_from(0xa5 ^ j).unwrap_or(1)));
                    assert_eq!(super::name_hash(&t), Some((len, fold(&name))), "len {len} round {round} after {after}");
                }
                assert_eq!(super::name_hash(&name), None, "no NUL: len {len}");
            }
        }
    }
}

impl<'a> Dynamic<'a> {
    /// The number of entries, the terminating `DT_NULL` included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.b.len().checked_div(DYN_SIZE).unwrap_or(0)
    }

    /// Never true: a checked dynamic section holds at least its `DT_NULL`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The entries in order, the terminating `DT_NULL` included.
    pub fn entries(&self) -> impl Iterator<Item = DynEntry> + 'a {
        let rd = self.rd();
        (0..self.len()).filter_map(move |i| {
            let off = i.checked_mul(DYN_SIZE)?;
            Some(DynEntry { tag: rd.u64(off)?, val: rd.u64(off.checked_add(8)?)? })
        })
    }

    /// The value of the first entry with tag `tag` (one of the [`SLOT_TAGS`]: read where the checking
    /// pass noted it).
    #[must_use]
    #[inline]
    pub fn get(&self, tag: u64) -> Option<u64> {
        match self.slot(tag).map(|s| s & !SLOT_DUP) {
            Some(0) => None,
            Some(s) if s != SLOT_WALK => self.value_at(s).or_else(|| self.walk_get(tag)),
            Some(_) => self.walk_get(tag),
            None if seen_bit(tag).is_some_and(|b| self.seen & b == 0) => None,
            None => self.walk_get(tag),
        }
    }

    /// The entries with tag `tag`, in order, by walking: the tag is compared in the section's byte
    /// order, and only a matching entry's value is decoded.
    fn walk(&self, tag: u64) -> impl Iterator<Item = u64> + 'a {
        let be = self.be;
        let want = if be { tag.to_be_bytes() } else { tag.to_le_bytes() };
        self.b.as_chunks::<DYN_SIZE>().0.iter().filter(move |e| e.first_chunk::<8>() == Some(&want)).filter_map(move |e| e.last_chunk::<8>().map(|v| word(v, be)))
    }

    /// [`Dynamic::get`] by walking the entries.
    fn walk_get(&self, tag: u64) -> Option<u64> {
        self.walk(tag).next()
    }

    /// The slot noted for `tag` (`None` for a tag not in [`SLOT_TAGS`]). Inlined, so a reader's
    /// constant tag picks its slot at compile time.
    #[inline(always)]
    fn slot(&self, tag: u64) -> Option<u8> {
        slot_index(tag).and_then(|i| self.slots.get(usize::from(i)).copied())
    }

    /// The value of the entry a slot `s` (an index plus one) names.
    #[inline]
    fn value_at(&self, s: u8) -> Option<u64> {
        let off = usize::from(s).checked_sub(1)?.checked_mul(DYN_SIZE)?.checked_add(8)?;
        self.rd().u64(off)
    }

    /// The first `DT_SONAME` value, as `get(dt::SONAME)` answers, without walking the entries.
    #[must_use]
    pub fn soname(&self) -> Option<u64> {
        self.get(dt::SONAME)
    }

    /// The reader of the object whose dynamic section this is (the one [`Elf::dynamic`] read it from):
    /// a record that keeps the section keeps its object's reader (D-27.113).
    #[must_use]
    pub fn elf(&self) -> Elf<'a> {
        self.elf
    }

    /// A reader of the entries' bytes.
    fn rd(&self) -> Rd<'a> {
        Rd { b: self.b, be: self.be }
    }

    /// The string table (`None` when the object has no `DT_STRTAB`).
    #[must_use]
    pub fn strtab(&self) -> Option<&'a [u8]> {
        self.strtab
    }

    /// Whether the object's words are big-endian.
    #[must_use]
    pub(crate) fn big_endian(&self) -> bool {
        self.be
    }

    /// The NUL-terminated string at offset `off` of the string table, without its NUL.
    ///
    /// # Errors
    ///
    /// [`ElfError::MissingStrtab`], [`ElfError::StringOutOfRange`] (offset at or past `DT_STRSZ`),
    /// [`ElfError::StringUnterminated`] (no NUL before the end of the table).
    pub fn string(&self, off: u64) -> Result<&'a [u8], ElfError> {
        let tab = self.strtab.ok_or(ElfError::MissingStrtab)?;
        let start = usize::try_from(off).ok().filter(|&o| o < tab.len()).ok_or(ElfError::StringOutOfRange(off))?;
        let rest = tab.get(start..).ok_or(ElfError::StringOutOfRange(off))?;
        let n = rest.iter().position(|&c| c == 0).ok_or(ElfError::StringUnterminated(off))?;
        rest.get(..n).ok_or(ElfError::StringUnterminated(off))
    }

    /// [`Dynamic::string`] at `off` and the GNU hash of it (`symbols::gnu_hash`), found in one pass
    /// over its bytes, avoiding separate length-scan and hash passes.
    ///
    /// # Errors
    ///
    /// As [`Dynamic::string`].
    pub fn hashed_string(&self, off: u32) -> Result<(&'a [u8], u32), ElfError> {
        let off = u64::from(off);
        let tab = self.strtab.ok_or(ElfError::MissingStrtab)?;
        let rest = usize::try_from(off).ok().and_then(|o| tab.get(o..)).filter(|r| !r.is_empty()).ok_or(ElfError::StringOutOfRange(off))?;
        let (len, h) = name_hash(rest).ok_or(ElfError::StringUnterminated(off))?;
        rest.get(..len).map(|s| (s, h)).ok_or(ElfError::StringUnterminated(off))
    }

    /// Whether [`Dynamic::string`] at `off` is `name`, which holds no NUL (the caller's promise), with
    /// the same errors. A string table that ends in a NUL (as every linker writes one) terminates every
    /// string in range, so the bytes are compared in place, without a scan for the end first.
    ///
    /// # Errors
    ///
    /// As [`Dynamic::string`].
    #[inline]
    pub fn string_is(&self, off: u32, name: &[u8]) -> Result<bool, ElfError> {
        let tab = self.strtab.ok_or(ElfError::MissingStrtab)?;
        let start = usize::try_from(off).ok().filter(|&o| o < tab.len()).ok_or(ElfError::StringOutOfRange(u64::from(off)))?;
        if tab.last() != Some(&0) {
            return Ok(self.string(u64::from(off))? == name);
        }
        let n = name.len();
        Ok(start.checked_add(n).and_then(|end| tab.get(start..=end)).is_some_and(|s| s.last() == Some(&0) && s.get(..n) == Some(name)))
    }

    /// The `DT_NEEDED` names in order.
    pub fn needed(&self) -> impl Iterator<Item = Result<&'a [u8], ElfError>> + 'a {
        let d = *self;
        self.entries().filter(|e| e.tag == dt::NEEDED).map(move |e| d.string(e.val))
    }

    /// Whether the dynamic section contains any `DT_AUDIT` or `DT_DEPAUDIT` entry.
    #[must_use]
    #[inline]
    pub fn has_audit(&self) -> bool {
        self.seen & SEEN_AUDIT != 0
    }

    /// The `DT_AUDIT` and `DT_DEPAUDIT` string values in dynamic-array order.
    pub fn audit_entries(&self) -> impl Iterator<Item = Result<&'a [u8], ElfError>> + 'a {
        let d = *self;
        self.entries().filter(|e| e.tag == dt::AUDIT || e.tag == dt::DEPAUDIT).map(move |e| d.string(e.val))
    }
}

/// `n * size` as a `u64` byte count, checked.
fn bytes_for(n: u64, size: usize) -> Option<u64> {
    n.checked_mul(u64::try_from(size).ok()?)
}

/// The dynamic tags whose place [`Elf::dynamic`]'s checking pass notes in [`Dynamic::slots`], so a
/// reader of the record finds each without re-walking the dynamic entries. Every tag the loader
/// reads with [`Dynamic::once`] or [`Dynamic::get`] at start, `dlopen` and relocation.
const SLOT_TAGS: [u64; 22] = [
    dt::HASH,
    dt::GNU_HASH,
    dt::SYMTAB,
    dt::SYMENT,
    dt::VERSYM,
    dt::VERDEF,
    dt::VERDEFNUM,
    dt::VERNEED,
    dt::VERNEEDNUM,
    dt::RELA,
    dt::RELASZ,
    dt::RELAENT,
    dt::JMPREL,
    dt::PLTRELSZ,
    dt::PLTREL,
    dt::RELR,
    dt::RELRSZ,
    dt::RELRENT,
    dt::RELACOUNT,
    dt::FLAGS,
    dt::TEXTREL,
    dt::SONAME,
];

/// A slot whose tag's first entry lies past the indices a slot can hold: found by walking.
const SLOT_WALK: u8 = 0x7f;
/// Set in a slot when a second entry has its tag.
const SLOT_DUP: u8 = 0x80;

/// The bit of [`Dynamic::seen`] that notes an entry with tag `tag` (`None` for a tag not noted
/// there): a tag pair the loader reads together (an array and its size) shares a bit.
#[inline]
const fn seen_bit(tag: u64) -> Option<u8> {
    Some(match tag {
        dt::PREINIT_ARRAY | dt::PREINIT_ARRAYSZ => 1,
        dt::INIT => 2,
        dt::FINI => 4,
        dt::INIT_ARRAY | dt::INIT_ARRAYSZ => 8,
        dt::FINI_ARRAY | dt::FINI_ARRAYSZ => 0x10,
        dt::RPATH => 0x20,
        dt::RUNPATH => 0x40,
        _ => return None,
    })
}

/// Set directly in [`Dynamic::seen`] when `DT_AUDIT` or `DT_DEPAUDIT` is present (never emitted
/// via [`note_of`], so it does not collide with [`NOTE_SEEN`]).
const SEEN_AUDIT: u8 = 0x80;

/// Set in a [`note_of`] value that holds a [`seen_bit`] (the other bits); clear, the value is a
/// [`slot_index`] plus one, or 0 for a tag noted nowhere.
const NOTE_SEEN: u8 = 0x80;

/// What [`Elf::dynamic`]'s pass notes for `tag`, from [`slot_index`] and [`seen_bit`] (a const fn,
/// so the tables below are built from the same two matches the readers use).
// TIER(Elf::dynamic): const-time builder for the DT_* dispatch lookup tables.
const fn note_slow(tag: u64) -> u8 {
    match (slot_index(tag), seen_bit(tag)) {
        (Some(i), _) => i.wrapping_add(1),
        (None, Some(b)) => NOTE_SEEN | b,
        (None, None) => 0,
    }
}

/// [`note_slow`] for `first + i`, `i < N`.
const fn note_table<const N: usize>(first: u64) -> [u8; N] {
    let mut t = [0u8; N];
    let mut rest: &mut [u8] = &mut t;
    let mut tag = first;
    while let [v, more @ ..] = rest {
        *v = note_slow(tag);
        tag = tag.wrapping_add(1);
        rest = more;
    }
    t
}

/// [`note_slow`] of the tags 0 to 37 (`DT_RELRENT`, the last generic tag the loader notes).
const NOTE_LOW: [u8; 38] = note_table(0);
/// [`note_slow`] of the tags from `DT_VERSYM` to `DT_VERNEEDNUM`.
const NOTE_HIGH: [u8; 16] = note_table(dt::VERSYM);

/// [`note_slow`] by table: one load for a generic tag, where a pass would otherwise try the
/// [`slot_index`] and then the [`seen_bit`] match on every entry.
#[inline]
fn note_of(tag: u64) -> u8 {
    let at = |t: &[u8], k: u64| usize::try_from(k).ok().and_then(|k| t.get(k).copied());
    match at(&NOTE_LOW, tag).or_else(|| at(&NOTE_HIGH, tag.wrapping_sub(dt::VERSYM))) {
        Some(n) => n,
        None if tag == dt::GNU_HASH => note_slow(dt::GNU_HASH),
        None => 0,
    }
}

/// The index of `tag` in [`SLOT_TAGS`].
#[inline]
const fn slot_index(tag: u64) -> Option<u8> {
    Some(match tag {
        dt::HASH => 0,
        dt::GNU_HASH => 1,
        dt::SYMTAB => 2,
        dt::SYMENT => 3,
        dt::VERSYM => 4,
        dt::VERDEF => 5,
        dt::VERDEFNUM => 6,
        dt::VERNEED => 7,
        dt::VERNEEDNUM => 8,
        dt::RELA => 9,
        dt::RELASZ => 10,
        dt::RELAENT => 11,
        dt::JMPREL => 12,
        dt::PLTRELSZ => 13,
        dt::PLTREL => 14,
        dt::RELR => 15,
        dt::RELRSZ => 16,
        dt::RELRENT => 17,
        dt::RELACOUNT => 18,
        dt::FLAGS => 19,
        dt::TEXTREL => 20,
        dt::SONAME => 21,
        _ => return None,
    })
}

/// An object's hash tables, each read once: [`Dynamic::sysv_hash`] and [`Dynamic::gnu_hash`] as
/// they answered (errors included), for the requests that read them again.
#[derive(Clone, Copy, Debug)]
pub struct Hashes<'a> {
    pub(crate) sysv: Result<Option<SysvHash<'a>>, ElfError>,
    pub(crate) gnu: Result<Option<GnuHash<'a>>, ElfError>,
}

impl<'a> Hashes<'a> {
    /// [`Dynamic::symbol_count`] from these tables.
    pub(crate) fn symbol_count(&self) -> Result<Option<u32>, ElfError> {
        if let Some(h) = self.sysv? {
            return Ok(Some(h.nchain()));
        }
        self.gnu?.map(|g| g.symbol_count()).transpose()
    }
}
impl<'a> Dynamic<'a> {
    /// The value of tag `tag`, which may occur at most once: read where the checking pass noted it
    /// ([`Dynamic::slots`]); a tag not noted there is found by walking the entries.
    #[inline]
    fn once(&self, tag: u64) -> Result<Option<u64>, ElfError> {
        match self.slot(tag) {
            Some(s) if s & SLOT_DUP != 0 => Err(ElfError::DuplicateDynamic(tag)),
            Some(0) => Ok(None),
            Some(s) if s != SLOT_WALK => self.value_at(s).map_or_else(|| self.walk_once(tag), |v| Ok(Some(v))),
            _ => self.walk_once(tag),
        }
    }

    /// [`Dynamic::once`] by walking the entries.
    fn walk_once(&self, tag: u64) -> Result<Option<u64>, ElfError> {
        let mut it = self.walk(tag);
        let first = it.next();
        if it.next().is_some() {
            return Err(ElfError::DuplicateDynamic(tag));
        }
        Ok(first)
    }

    /// Both hash tables, each read once. Public, as `symbols::Object::build`: a crate-local function
    /// called from another code unit is emitted with a `.llvm.<hash>` suffix that changes with
    /// unrelated code (the installation prefix), and the names in the interpreter's hot-text trace
    /// must not.
    #[must_use]
    pub fn hashes(&self) -> Hashes<'a> {
        Hashes { sysv: self.sysv_hash(), gnu: self.gnu_hash() }
    }

    /// An (address, size or count) pair of tags: both or neither.
    fn pair(&self, addr: u64, size: u64) -> Result<Option<(u64, u64)>, ElfError> {
        both(addr, size, self.once(addr)?, self.once(size)?)
    }
}
/// The values `a` and `s` of the tags `addr` and `size` as a pair ([`Dynamic::pair`]).
fn both(addr: u64, size: u64, a: Option<u64>, s: Option<u64>) -> Result<Option<(u64, u64)>, ElfError> {
    match (a, s) {
        (Some(a), Some(s)) => Ok(Some((a, s))),
        (None, None) => Ok(None),
        (Some(_), None) => Err(ElfError::MissingDynamic(size)),
        (None, Some(_)) => Err(ElfError::MissingDynamic(addr)),
    }
}

impl<'a> Dynamic<'a> {
    /// The SysV hash table (`DT_HASH`): `nbucket`, `nchain`, then the buckets and chains (32-bit words).
    ///
    /// # Errors
    ///
    /// [`ElfError::DuplicateDynamic`], or the [`Elf::bytes_at`] errors when the header or the
    /// `nbucket + nchain` words are not wholly mapped.
    pub fn sysv_hash(&self) -> Result<Option<SysvHash<'a>>, ElfError> {
        self.sysv_hash_at(self.once(dt::HASH)?)
    }

    /// [`Dynamic::sysv_hash`] given its `DT_HASH` value.
    fn sysv_hash_at(&self, addr: Option<u64>) -> Result<Option<SysvHash<'a>>, ElfError> {
        let Some(addr) = addr else { return Ok(None) };
        let be = self.be;
        let head = Rd { b: self.elf.bytes_at(addr, 8)?, be };
        let (Some(nbucket), Some(nchain)) = (head.u32(0), head.u32(4)) else { return Err(ElfError::AddressNotMapped(addr)) };
        let len = bytes_for(u64::from(nbucket).saturating_add(u64::from(nchain)), 4)
            .and_then(|n| n.checked_add(8))
            .ok_or(ElfError::AddressNotMapped(addr))?;
        let all = self.elf.bytes_at(addr, len)?;
        Ok(Some(SysvHash { rd: Rd { b: all, be }, nbucket, nchain, mark: 0 }))
    }

    /// The GNU hash table (`DT_GNU_HASH`): `nbuckets`, `symoffset`, `bloom_size`, `bloom_shift`, the
    /// 64-bit Bloom words, the buckets, then the chain, which runs to the end of the mapped bytes.
    ///
    /// # Errors
    ///
    /// [`ElfError::DuplicateDynamic`], [`ElfError::BadHashHeader`] (no Bloom words, or a shift of 64
    /// or more), or the [`Elf::bytes_at`] errors when the header, Bloom words or buckets are not mapped.
    pub fn gnu_hash(&self) -> Result<Option<GnuHash<'a>>, ElfError> {
        self.gnu_hash_at(self.once(dt::GNU_HASH)?)
    }

    /// [`Dynamic::gnu_hash`] given its `DT_GNU_HASH` value.
    fn gnu_hash_at(&self, addr: Option<u64>) -> Result<Option<GnuHash<'a>>, ElfError> {
        let Some(addr) = addr else { return Ok(None) };
        let be = self.be;
        let head = Rd { b: self.elf.bytes_at(addr, 16)?, be };
        let field = |o| head.u32(o).ok_or(ElfError::AddressNotMapped(addr));
        let (nbuckets, symoffset, bloom_size, bloom_shift) = (field(0)?, field(4)?, field(8)?, field(12)?);
        if bloom_size == 0 || bloom_shift >= 64 {
            return Err(ElfError::BadHashHeader(Table::GnuHash));
        }
        let unmapped = ElfError::AddressNotMapped(addr);
        let bloom_len = bytes_for(u64::from(bloom_size), 8).ok_or(unmapped)?;
        let bucket_len = bytes_for(u64::from(nbuckets), 4).ok_or(unmapped)?;
        let fixed = bloom_len.checked_add(bucket_len).and_then(|n| n.checked_add(16)).ok_or(unmapped)?;
        let all = self.elf.bytes_at(addr, fixed)?;
        let chain = self.elf.bytes_from(addr.checked_add(fixed).ok_or(unmapped)?)?;
        // One slice from the first Bloom word to the end of the chain's bytes, so the table (and
        // every lookup view holding one) is a third of the size of three slices. The chain is the
        // rest of the segment holding the buckets, so the three parts are contiguous; a table whose
        // chain lies elsewhere (overlapping or unsorted `PT_LOAD`s) is refused.
        let whole = self.elf.bytes_from(addr)?;
        let rest = whole.get(usize::try_from(fixed).map_err(|_| unmapped)?..).ok_or(unmapped)?;
        if rest.as_ptr() != chain.as_ptr() || rest.len() != chain.len() || whole.as_ptr() != all.as_ptr() {
            return Err(ElfError::BadHashHeader(Table::GnuHash));
        }
        let tab = whole.get(16..).ok_or(unmapped)?;
        let chain_at = u32::try_from(bloom_len.checked_add(bucket_len).ok_or(unmapped)?).map_err(|_| unmapped)?;
        Ok(Some(GnuHash { tab, be, bloom_size, chain_at, nbuckets, symoffset, bloom_shift, mark: 0, quick: 0 }))
    }

    /// The number of dynamic symbols: the SysV table's `nchain` when there is one (exact), else the
    /// symbols the GNU table covers (exact when the hashed symbols come last, as linkers place them; an
    /// object whose buckets are all empty gives `symoffset`, a lower bound); `None` without either.
    ///
    /// # Errors
    ///
    /// The errors of [`Dynamic::sysv_hash`], [`Dynamic::gnu_hash`] and [`GnuHash::symbol_count`].
    pub fn symbol_count(&self) -> Result<Option<u32>, ElfError> {
        self.hashes().symbol_count()
    }

    /// The dynamic symbol table (`DT_SYMTAB`; `DT_SYMENT`, when present, must be 24). Its length is not
    /// recorded, so an entry is read wherever it lies in the mapped bytes, and an index at or past the
    /// [`Dynamic::symbol_count`] hint is refused.
    ///
    /// # Errors
    ///
    /// [`ElfError::DuplicateDynamic`], [`ElfError::BadDynamicValue`]`(DT_SYMENT)`, the [`Elf::bytes_from`]
    /// errors for the address and the [`Dynamic::symbol_count`] errors.
    pub fn symtab(&self) -> Result<Option<Symtab<'a>>, ElfError> {
        let h = self.hashes();
        self.symtab_with(&h, h.symbol_count())
    }

    /// [`Dynamic::symtab`] from the tags `t` and hash tables `h`, given the [`Dynamic::symbol_count`]
    /// result its caller already has (a lookup view reads the symbol and version tables together and
    /// counts once: the count reads every bucket). The count's error is met where
    /// [`Dynamic::symtab`] meets it, after the tags.
    pub(crate) fn symtab_with(&self, h: &Hashes<'a>, count: Result<Option<u32>, ElfError>) -> Result<Option<Symtab<'a>>, ElfError> {
        let Some(addr) = self.once(dt::SYMTAB)? else { return Ok(None) };
        if let Some(e) = self.once(dt::SYMENT)?
            && usize::try_from(e).ok() != Some(SYM_SIZE) {
                return Err(ElfError::BadDynamicValue(dt::SYMENT));
            }
        let count = self.symtab_count(h, count?)?;
        let b = self.elf.bytes_from(addr)?;
        Ok(Some(Symtab { b, be: self.be, n: count.unwrap_or(0), known: count.is_some() }))
    }

    /// The count [`Dynamic::symtab`] checks an index against: [`Dynamic::symbol_count`], except when
    /// that is only a lower bound (no SysV table and a GNU table whose buckets are all empty: the object
    /// hashes no symbol, and its unhashed symbols need not end at `symoffset`, as linkers emit for a
    /// program that exports nothing). Then it is raised to cover every symbol a RELA or `JMPREL` entry
    /// names, the only indices read past the hashed ones. Objects that hash a symbol pay nothing.
    fn symtab_count(&self, h: &Hashes<'a>, count: Option<u32>) -> Result<Option<u32>, ElfError> {
        let lower_bound = h.sysv?.is_none() && h.gnu?.is_some_and(|g| (0..g.nbuckets()).all(|i| g.bucket(i) == Some(0)));
        let Some(mut count) = count.filter(|_| lower_bound) else { return Ok(count) };
        for (addr, size) in [(dt::RELA, dt::RELASZ), (dt::JMPREL, dt::PLTRELSZ)] {
            let Some((at, len)) = self.pair(addr, size)? else { continue };
            let rd = Rd { b: self.elf.bytes_at(at, len)?, be: self.be };
            // r_info is the second word of each entry; its high half is the symbol index.
            let mut off = 8usize;
            while let Some(info) = rd.u64(off) {
                count = count.max(u32::try_from(info >> 32).unwrap_or(u32::MAX).saturating_add(1));
                off = off.saturating_add(RELA_SIZE);
            }
        }
        Ok(Some(count))
    }

    /// The symbol version table (`DT_VERSYM`): one 16-bit entry per dynamic symbol. The table's length is
    /// not recorded, so an entry is read wherever it lies in the mapped bytes; [`Versym::count`] is the
    /// [`Dynamic::symbol_count`] hint. Every entry is checked against the highest version index the
    /// definitions and requirements give (walked here, names included).
    ///
    /// # Errors
    ///
    /// The [`Elf::bytes_from`] errors for the address, the [`Dynamic::symbol_count`] errors, and the
    /// errors of the version walks.
    pub fn versym(&self) -> Result<Option<Versym<'a>>, ElfError> {
        self.versym_with(self.hashes().symbol_count())
    }

    /// [`Dynamic::versym`] from the tags `t`, given the [`Dynamic::symbol_count`] result (see
    /// [`Dynamic::symtab_with`]).
    pub(crate) fn versym_with(&self, count: Result<Option<u32>, ElfError>) -> Result<Option<Versym<'a>>, ElfError> {
        let Some(addr) = self.once(dt::VERSYM)? else { return Ok(None) };
        let count = count?;
        let tab = self.elf.bytes_from(addr)?;
        Ok(self.versym_versions(tab, count)?.map(|(v, _)| v))
    }

    /// [`Dynamic::versym`] from the tags `t` and the table's bytes `tab`, and the object's
    /// [`Dynamic::versions`] (`None` when a count does not fit 32 bits), read in a single walk
    /// so the lookup view does not traverse the tables twice.
    pub(crate) fn versym_versions(&self, tab: &'a [u8], count: Option<u32>) -> Result<Option<(Versym<'a>, Option<Versions<'a>>)>, ElfError> {
        let mut v = Some(Versions { def: &[], need: &[], ndef: 0, nneed: 0 });
        let mut max = 1u16;
        if let Some((addr, num)) = self.pair(dt::VERDEF, dt::VERDEFNUM)? {
            let b = self.elf.bytes_from(addr)?;
            max = max.max(self.check_verdefs(b, num)?);
            v = v.zip(u32::try_from(num).ok()).map(|(v, n)| Versions { def: b, ndef: n, ..v });
        }
        if let Some((addr, num)) = self.pair(dt::VERNEED, dt::VERNEEDNUM)? {
            let b = self.elf.bytes_from(addr)?;
            max = max.max(self.check_verneeds(b, num)?);
            v = v.zip(u32::try_from(num).ok()).map(|(v, n)| Versions { need: b, nneed: n, ..v });
        }
        Ok(Some((Versym { b: tab, be: self.be, count, max }, v)))
    }

    /// [`Dynamic::versym_versions`] for the tags `t` and the count `count`; `None` without `DT_VERSYM`.
    ///
    /// # Errors
    ///
    /// As [`Dynamic::versym`].
    pub(crate) fn versym_with_versions(&self, count: Result<Option<u32>, ElfError>) -> Result<Option<(Versym<'a>, Option<Versions<'a>>)>, ElfError> {
        let Some(addr) = self.once(dt::VERSYM)? else { return Ok(None) };
        let count = count?;
        let tab = self.elf.bytes_from(addr)?;
        self.versym_versions(tab, count)
    }

    /// Every check a walk of [`Verdefs`] and each definition's [`super::Verdef::names`] makes over `num`
    /// definitions in `b`, in the same order with the same errors, without making the entries; the
    /// highest index (hidden bit cleared) the definitions give, at least 1.
    fn check_verdefs(&self, b: &'a [u8], num: u64) -> Result<u16, ElfError> {
        if self.be { self.check_verdefs_be(b, num) } else { self.check_verdefs_in::<false>(b, num) }
    }

    #[cold]
    #[inline(never)]
    fn check_verdefs_be(&self, b: &'a [u8], num: u64) -> Result<u16, ElfError> {
        self.check_verdefs_in::<true>(b, num)
    }

    fn check_verdefs_in<const BE: bool>(&self, b: &'a [u8], num: u64) -> Result<u16, ElfError> {
        let str_len = self.strtab.filter(|t| t.last() == Some(&0)).map_or(0, <[u8]>::len);
        let u16_at = |a: [u8; 2]| if BE { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) };
        let u32_at = |a: [u8; 4]| if BE { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let (mut at, mut left, mut max, mut budget) = (0usize, num, 1u16, b.len());
        while left != 0 {
            let bad = ElfError::VersionTruncated(Table::Verdef, at);
            let e = b.get(at..).and_then(<[u8]>::first_chunk::<VERDEF_SIZE>).ok_or(bad)?;
            let version = u16_at([e[0], e[1]]);
            if version != VER_CURRENT {
                return Err(ElfError::BadVersionRevision(Table::Verdef, version));
            }
            let (ndx, cnt) = (u16_at([e[4], e[5]]), u16_at([e[6], e[7]]));
            let def = at;
            let cost = VERDEF_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERDAUX_SIZE));
            budget = budget.checked_sub(cost).ok_or(ElfError::VersionCount(Table::Verdef, def))?;
            left = left.wrapping_sub(1);
            if left != 0 {
                let next = u32_at([e[16], e[17], e[18], e[19]]);
                if next < VERDEF_STEP {
                    return Err(ElfError::VersionCount(Table::Verdef, def));
                }
                at = advance(def, next).ok_or(bad)?;
            }
            let mut k = cnt;
            if k != 0 {
                let aux = u32_at([e[12], e[13], e[14], e[15]]);
                let mut n = advance(def, aux).ok_or(ElfError::VersionTruncated(Table::Verdef, def))?;
                loop {
                    let bad = ElfError::VersionTruncated(Table::Verdef, n);
                    let x = b.get(n..).and_then(<[u8]>::first_chunk::<VERDAUX_SIZE>).ok_or(bad)?;
                    let name = u32_at([x[0], x[1], x[2], x[3]]);
                    k = k.wrapping_sub(1);
                    let next_n = if k != 0 {
                        let vda_next = u32_at([x[4], x[5], x[6], x[7]]);
                        if vda_next < VERDAUX_STEP {
                            return Err(ElfError::VersionCount(Table::Verdef, def));
                        }
                        advance(n, vda_next).ok_or(bad)?
                    } else {
                        0
                    };
                    if !usize::try_from(name).is_ok_and(|o| o < str_len) {
                        self.check_string(name)?;
                    }
                    if k == 0 {
                        break;
                    }
                    n = next_n;
                }
            }
            max = max.max(ndx & !VERSYM_HIDDEN);
        }
        Ok(max)
    }

    /// [`Dynamic::check_verdefs`] for [`Verneeds`] and each requirement's [`super::Verneed::auxes`]: the
    /// highest `vna_other` (hidden bit cleared), at least 1.
    fn check_verneeds(&self, b: &'a [u8], num: u64) -> Result<u16, ElfError> {
        if self.be { self.check_verneeds_be(b, num) } else { self.check_verneeds_in::<false>(b, num) }
    }

    #[cold]
    #[inline(never)]
    fn check_verneeds_be(&self, b: &'a [u8], num: u64) -> Result<u16, ElfError> {
        self.check_verneeds_in::<true>(b, num)
    }

    fn check_verneeds_in<const BE: bool>(&self, b: &'a [u8], num: u64) -> Result<u16, ElfError> {
        let str_len = self.strtab.filter(|t| t.last() == Some(&0)).map_or(0, <[u8]>::len);
        let u16_at = |a: [u8; 2]| if BE { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) };
        let u32_at = |a: [u8; 4]| if BE { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let (mut at, mut left, mut max, mut budget) = (0usize, num, 1u16, b.len());
        while left != 0 {
            let bad = ElfError::VersionTruncated(Table::Verneed, at);
            let e = b.get(at..).and_then(<[u8]>::first_chunk::<VERNEED_SIZE>).ok_or(bad)?;
            let version = u16_at([e[0], e[1]]);
            if version != VER_CURRENT {
                return Err(ElfError::BadVersionRevision(Table::Verneed, version));
            }
            let cnt = u16_at([e[2], e[3]]);
            let file = u32_at([e[4], e[5], e[6], e[7]]);
            let need = at;
            let cost = VERNEED_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERNAUX_SIZE));
            budget = budget.checked_sub(cost).ok_or(ElfError::VersionCount(Table::Verneed, need))?;
            left = left.wrapping_sub(1);
            if left != 0 {
                let next = u32_at([e[12], e[13], e[14], e[15]]);
                if next < VERNEED_STEP {
                    return Err(ElfError::VersionCount(Table::Verneed, need));
                }
                at = advance(need, next).ok_or(bad)?;
            }
            if !usize::try_from(file).is_ok_and(|o| o < str_len) {
                self.check_string(file)?;
            }
            let mut k = cnt;
            if k != 0 {
                let aux = u32_at([e[8], e[9], e[10], e[11]]);
                let mut n = advance(need, aux).ok_or(ElfError::VersionTruncated(Table::Verneed, need))?;
                loop {
                    let bad = ElfError::VersionTruncated(Table::Verneed, n);
                    let x = b.get(n..).and_then(<[u8]>::first_chunk::<VERNAUX_SIZE>).ok_or(bad)?;
                    let name = u32_at([x[8], x[9], x[10], x[11]]);
                    let other = u16_at([x[6], x[7]]) & !VERSYM_HIDDEN;
                    k = k.wrapping_sub(1);
                    let next_n = if k != 0 {
                        let vna_next = u32_at([x[12], x[13], x[14], x[15]]);
                        if vna_next < VERNAUX_STEP {
                            return Err(ElfError::VersionCount(Table::Verneed, need));
                        }
                        advance(n, vna_next).ok_or(bad)?
                    } else {
                        0
                    };
                    if !usize::try_from(name).is_ok_and(|o| o < str_len) {
                        self.check_string(name)?;
                    }
                    max = max.max(other);
                    if k == 0 {
                        break;
                    }
                    n = next_n;
                }
            }
        }
        Ok(max)
    }

    /// Out-of-line string check when the string table is absent, lacks a final NUL, or `off` is
    /// out of range.
    #[cold]
    #[inline(never)]
    fn check_string(&self, off: u32) -> Result<(), ElfError> {
        self.string(u64::from(off)).map(|_| ())
    }

    /// The version definitions (`DT_VERDEF`, `DT_VERDEFNUM` entries).
    ///
    /// # Errors
    ///
    /// [`ElfError::MissingDynamic`] unless both tags are present, the [`Elf::bytes_from`] errors for
    /// the address; each entry's own errors come from the iterator.
    pub fn verdef(&self) -> Result<Option<Verdefs<'a>>, ElfError> {
        let Some((addr, num)) = self.pair(dt::VERDEF, dt::VERDEFNUM)? else { return Ok(None) };
        let b = self.elf.bytes_from(addr)?;
        Ok(Some(Verdefs::new(*self, b, self.be, num)))
    }

    /// The version requirements (`DT_VERNEED`, `DT_VERNEEDNUM` entries).
    ///
    /// # Errors
    ///
    /// As [`Dynamic::verdef`].
    pub fn verneed(&self) -> Result<Option<Verneeds<'a>>, ElfError> {
        let Some((addr, num)) = self.pair(dt::VERNEED, dt::VERNEEDNUM)? else { return Ok(None) };
        let b = self.elf.bytes_from(addr)?;
        Ok(Some(Verneeds::new(*self, b, self.be, num)))
    }

    /// The version tables found once, for an object whose [`Dynamic::versym`] succeeded (that walk
    /// read every definition, requirement and name), so a lookup by index needs neither the dynamic
    /// entries nor the program headers again. `None` when a count does not fit 32 bits.
    ///
    /// # Errors
    ///
    /// As [`Dynamic::verdef`] and [`Dynamic::verneed`] (none after a successful `versym`).
    pub fn versions(&self) -> Result<Option<Versions<'a>>, ElfError> {
        let mut v = Versions { def: &[], need: &[], ndef: 0, nneed: 0 };
        if let Some((addr, num)) = self.pair(dt::VERDEF, dt::VERDEFNUM)? {
            let Ok(n) = u32::try_from(num) else { return Ok(None) };
            (v.def, v.ndef) = (self.elf.bytes_from(addr)?, n);
        }
        if let Some((addr, num)) = self.pair(dt::VERNEED, dt::VERNEEDNUM)? {
            let Ok(n) = u32::try_from(num) else { return Ok(None) };
            (v.need, v.nneed) = (self.elf.bytes_from(addr)?, n);
        }
        Ok(Some(v))
    }
}

/// An object's version definitions and requirements ([`Dynamic::versions`]), read by index with the
/// same answers as walking [`Verdefs`] and [`Verneeds`]: the first entry with the index wins.
#[derive(Clone, Copy, Debug)]
pub struct Versions<'a> {
    def: &'a [u8],
    need: &'a [u8],
    ndef: u32,
    nneed: u32,
}

impl<'a> Versions<'a> {
    /// The first name of the first definition whose `vd_ndx` (hidden bit cleared) is `index`
    /// (`None` when none has it, or when it has no names), from `dynm`'s string table.
    ///
    /// # Errors
    ///
    /// The string table's errors, or [`ElfError::VersionTruncated`] for an entry past the bytes.
    pub fn def_name(&self, dynm: &Dynamic<'a>, index: u16) -> Result<Option<&'a [u8]>, ElfError> {
        let name = if dynm.be { self.def_entry_be(index) } else { self.def_entry::<false>(index) };
        match name {
            Some(Some(off)) => dynm.string(u64::from(off)).map(Some),
            Some(None) => Ok(None),
            None => self.def_name_from(dynm, index),
        }
    }

    /// The first name offset of the first definition with index `index` (`Some(None)`: no
    /// definition has it, or it has no names), each entry read as one 20-byte record in the byte
    /// order `BE`. `None` when an entry is not whole or a link is invalid: [`Versions::def_name_from`]
    /// then walks from the start and gives the exact error.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn def_entry<const BE: bool>(&self, index: u16) -> Option<Option<u32>> {
        let u16_at = |a: [u8; 2]| if BE { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) };
        let u32_at = |a: [u8; 4]| if BE { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let mut left = self.ndef;
        if left == 0 {
            return Some(None);
        }
        let mut at = 0usize;
        loop {
            let e = self.def.get(at..)?.first_chunk::<VERDEF_SIZE>()?;
            if u16_at([e[4], e[5]]) & !VERSYM_HIDDEN == index {
                if u16_at([e[6], e[7]]) == 0 {
                    return Some(None);
                }
                let aux = advance(at, u32_at([e[12], e[13], e[14], e[15]]))?;
                let x = self.def.get(aux..)?.first_chunk::<4>()?;
                return Some(Some(u32_at(*x)));
            }
            left = left.wrapping_sub(1);
            if left == 0 {
                return Some(None);
            }
            let next = u32_at([e[16], e[17], e[18], e[19]]);
            if next < VERDEF_STEP {
                return None;
            }
            at = advance(at, next)?;
        }
    }

    #[cold]
    #[inline(never)]
    fn def_entry_be(&self, index: u16) -> Option<Option<u32>> {
        self.def_entry::<true>(index)
    }

    /// [`Versions::def_name`] walking the definitions field by field for error reporting.
    #[cold]
    #[inline(never)]
    fn def_name_from(&self, dynm: &Dynamic<'a>, index: u16) -> Result<Option<&'a [u8]>, ElfError> {
        let rd = Rd { b: self.def, be: dynm.be };
        let mut at = 0usize;
        for k in 0..self.ndef {
            let bad = ElfError::VersionTruncated(Table::Verdef, at);
            let f16 = |o: usize| at.checked_add(o).and_then(|x| rd.u16(x)).ok_or(bad);
            if f16(4)? & !VERSYM_HIDDEN == index {
                if f16(6)? == 0 {
                    return Ok(None);
                }
                let aux = advance(at, rd.u32(at.checked_add(12).ok_or(bad)?).ok_or(bad)?).ok_or(bad)?;
                let bad = ElfError::VersionTruncated(Table::Verdef, aux);
                return dynm.string(u64::from(rd.u32(aux).ok_or(bad)?)).map(Some);
            }
            if k.saturating_add(1) < self.ndef {
                let next = rd.u32(at.checked_add(16).ok_or(bad)?).ok_or(bad)?;
                if next < VERDEF_STEP {
                    return Err(ElfError::VersionCount(Table::Verdef, at));
                }
                at = advance(at, next).ok_or(bad)?;
            }
        }
        Ok(None)
    }

    /// The name of the first requirement whose `vna_other` (hidden bit cleared) is `index`
    /// (`None` when none has it), from `dynm`'s string table.
    ///
    /// # Errors
    ///
    /// The string table's errors, [`ElfError::VersionCount`] for a broken or overflowing chain,
    /// or [`ElfError::VersionTruncated`] for an entry past the bytes.
    pub fn need_name(&self, dynm: &Dynamic<'a>, index: u16) -> Result<Option<&'a [u8]>, ElfError> {
        let rd = Rd { b: self.need, be: dynm.be };
        let mut at = 0usize;
        let mut budget = self.need.len();
        for k in 0..self.nneed {
            let bad = ElfError::VersionTruncated(Table::Verneed, at);
            let cnt = rd.u16(at.checked_add(2).ok_or(bad)?).ok_or(bad)?;
            let aux = rd.u32(at.checked_add(8).ok_or(bad)?).ok_or(bad)?;
            let vn_next = rd.u32(at.checked_add(12).ok_or(bad)?).ok_or(bad)?;
            let cost = VERNEED_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERNAUX_SIZE));
            budget = budget.checked_sub(cost).ok_or(ElfError::VersionCount(Table::Verneed, at))?;
            let mut a = advance(at, aux).ok_or(bad)?;
            for j in 0..cnt {
                let bad = ElfError::VersionTruncated(Table::Verneed, a);
                if rd.u16(a.checked_add(6).ok_or(bad)?).ok_or(bad)? & !VERSYM_HIDDEN == index {
                    return dynm.string(u64::from(rd.u32(a.checked_add(8).ok_or(bad)?).ok_or(bad)?)).map(Some);
                }
                if j.saturating_add(1) < cnt {
                    let next = rd.u32(a.checked_add(12).ok_or(bad)?).ok_or(bad)?;
                    if next < VERNAUX_STEP {
                        return Err(ElfError::VersionCount(Table::Verneed, at));
                    }
                    a = advance(a, next).ok_or(bad)?;
                }
            }
            if k.saturating_add(1) < self.nneed {
                if vn_next < VERNEED_STEP {
                    return Err(ElfError::VersionCount(Table::Verneed, at));
                }
                at = advance(at, vn_next).ok_or(bad)?;
            }
        }
        Ok(None)
    }

    /// Every version name a walk of `dynm`'s [`Verneeds`] (each requirement's [`super::Verneed::auxes`])
    /// and then its [`Verdefs`] (each definition's first [`super::Verdef::names`] entry) gives, in that
    /// order, as `f(index, def, name)`: the `vna_other` or `vd_ndx` with the hidden bit cleared,
    /// whether it is a definition, and the name (`None` for a definition without names). Each entry
    /// is read as one little-endian record rather than field by field.
    /// `None` (`f` may have seen a prefix) unless that walk meets no error:
    /// a big-endian object, a record past the bytes, a revision other than 1, a zero, overlapping,
    /// or overflowing link where another entry follows, or a name or file offset
    /// [`Dynamic::check_string`] would not accept at once (a string table without a final NUL
    /// included); the caller then walks.
    pub(crate) fn each_name(&self, dynm: &Dynamic<'a>, mut f: impl FnMut(u16, bool, Option<&'a [u8]>)) -> Option<()> {
        let tab = dynm.strtab.filter(|t| t.last() == Some(&0) && !dynm.be)?;
        // In range of a table ending in a NUL: the string is terminated, as `Dynamic::string` reads it.
        let string = |off: u32| -> Option<&'a [u8]> {
            let rest = tab.get(usize::try_from(off).ok()?..).filter(|r| !r.is_empty())?;
            rest.get(..nul_at(rest)?)
        };
        let mut at = 0usize;
        let mut left = self.nneed;
        while left != 0 {
            let e = self.need.get(at..)?.first_chunk::<VERNEED_SIZE>()?;
            let cnt = u16::from_le_bytes([e[2], e[3]]);
            let file = u32::from_le_bytes([e[4], e[5], e[6], e[7]]);
            if u16::from_le_bytes([e[0], e[1]]) != VER_CURRENT || !usize::try_from(file).is_ok_and(|o| o < tab.len()) {
                return None;
            }
            left = left.wrapping_sub(1);
            let next = if left != 0 {
                let rel = u32::from_le_bytes([e[12], e[13], e[14], e[15]]);
                advance(at, rel).filter(|_| rel >= VERNEED_STEP)?
            } else {
                at
            };
            let mut j = cnt;
            if j != 0 {
                let mut a = advance(at, u32::from_le_bytes([e[8], e[9], e[10], e[11]]))?;
                loop {
                    let x = self.need.get(a..)?.first_chunk::<VERNAUX_SIZE>()?;
                    let other = u16::from_le_bytes([x[6], x[7]]) & !VERSYM_HIDDEN;
                    let name = string(u32::from_le_bytes([x[8], x[9], x[10], x[11]]))?;
                    f(other, false, Some(name));
                    j = j.wrapping_sub(1);
                    if j == 0 {
                        break;
                    }
                    let rel = u32::from_le_bytes([x[12], x[13], x[14], x[15]]);
                    a = advance(a, rel).filter(|_| rel >= VERNAUX_STEP)?;
                }
            }
            at = next;
        }
        at = 0;
        let mut left = self.ndef;
        while left != 0 {
            let e = self.def.get(at..)?.first_chunk::<VERDEF_SIZE>()?;
            let (ndx, cnt) = (u16::from_le_bytes([e[4], e[5]]) & !VERSYM_HIDDEN, u16::from_le_bytes([e[6], e[7]]));
            if u16::from_le_bytes([e[0], e[1]]) != VER_CURRENT {
                return None;
            }
            left = left.wrapping_sub(1);
            let next = if left != 0 {
                let rel = u32::from_le_bytes([e[16], e[17], e[18], e[19]]);
                advance(at, rel).filter(|_| rel >= VERDEF_STEP)?
            } else {
                at
            };
            if cnt == 0 {
                f(ndx, true, None);
            } else {
                let a = advance(at, u32::from_le_bytes([e[12], e[13], e[14], e[15]]))?;
                let x = self.def.get(a..)?.first_chunk::<VERDAUX_SIZE>()?;
                if cnt > 1 {
                    let rel = u32::from_le_bytes([x[4], x[5], x[6], x[7]]);
                    advance(a, rel).filter(|_| rel >= VERDAUX_STEP)?;
                }
                f(ndx, true, Some(string(u32::from_le_bytes([x[0], x[1], x[2], x[3]]))?));
            }
            at = next;
        }
        Some(())
    }
}

/// The index of the first NUL in `b`, eight bytes at a time while none of them is one (a word holds
/// a zero byte exactly when `(w - 0x0101..01) & !w & 0x8080..80` is not zero).
fn nul_at(b: &[u8]) -> Option<usize> {
    let mut done = 0usize;
    while let Some(c) = b.get(done..).and_then(<[u8]>::first_chunk::<8>) {
        let x = u64::from_le_bytes(*c);
        let zero = x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080;
        if zero != 0 {
            let n = usize::try_from(zero.trailing_zeros().wrapping_shr(3)).unwrap_or(0);
            return Some(done.wrapping_add(n));
        }
        done = done.wrapping_add(8);
    }
    b.get(done..)?.iter().position(|&c| c == 0).map(|n| done.wrapping_add(n))
}

impl<'a> Dynamic<'a> {

    /// A RELA table at `addr` of `size` bytes (entry size already checked).
    fn rela_table<A: Arch>(&self, table: Table, addr: u64, size: u64) -> Result<Relas<'a, A>, ElfError> {
        let ent = u64::try_from(RELA_SIZE).map_err(|_| ElfError::TableSize(table))?;
        if size.checked_rem(ent) != Some(0) {
            return Err(ElfError::TableSize(table));
        }
        Ok(Relas { rd: Rd { b: self.elf.bytes_at(addr, size)?, be: self.be }, off: 0, arch: PhantomData })
    }

    /// The RELA relocations (`DT_RELA`, `DT_RELASZ`, `DT_RELAENT` = 24). The whole table is checked here,
    /// so the iterator cannot fail; each entry's type is classified by `A`.
    ///
    /// # Errors
    ///
    /// [`ElfError::MissingDynamic`], [`ElfError::BadDynamicValue`]`(DT_RELAENT)`, [`ElfError::TableSize`],
    /// or the [`Elf::bytes_at`] errors.
    pub fn rela<A: Arch>(&self) -> Result<Option<Relas<'a, A>>, ElfError> {
        let Some((addr, size)) = self.pair(dt::RELA, dt::RELASZ)? else { return Ok(None) };
        match self.once(dt::RELAENT)? {
            None => return Err(ElfError::MissingDynamic(dt::RELAENT)),
            Some(e) if usize::try_from(e).ok() != Some(RELA_SIZE) => return Err(ElfError::BadDynamicValue(dt::RELAENT)),
            Some(_) => {}
        }
        self.rela_table(Table::Rela, addr, size).map(Some)
    }

    /// The PLT relocations (`DT_JMPREL`, `DT_PLTRELSZ`; `DT_PLTREL` must be `DT_RELA`).
    ///
    /// # Errors
    ///
    /// [`ElfError::MissingDynamic`], [`ElfError::BadDynamicValue`]`(DT_PLTREL)`, [`ElfError::TableSize`],
    /// or the [`Elf::bytes_at`] errors.
    pub fn jmprel<A: Arch>(&self) -> Result<Option<Relas<'a, A>>, ElfError> {
        let Some((addr, size)) = self.pair(dt::JMPREL, dt::PLTRELSZ)? else { return Ok(None) };
        match self.once(dt::PLTREL)? {
            None => return Err(ElfError::MissingDynamic(dt::PLTREL)),
            Some(dt::RELA) => {}
            Some(_) => return Err(ElfError::BadDynamicValue(dt::PLTREL)),
        }
        self.rela_table(Table::Jmprel, addr, size).map(Some)
    }

    /// The RELR relocations (`DT_RELR`, `DT_RELRSZ`, `DT_RELRENT` = 8), decoded into the addresses they
    /// name.
    ///
    /// # Errors
    ///
    /// [`ElfError::MissingDynamic`], [`ElfError::BadDynamicValue`]`(DT_RELRENT)`, [`ElfError::TableSize`],
    /// or the [`Elf::bytes_at`] errors; each entry's own errors come from the iterator.
    pub fn relr(&self) -> Result<Option<Relrs<'a>>, ElfError> {
        let Some((addr, size)) = self.pair(dt::RELR, dt::RELRSZ)? else { return Ok(None) };
        match self.once(dt::RELRENT)? {
            None => return Err(ElfError::MissingDynamic(dt::RELRENT)),
            Some(e) if usize::try_from(e).ok() != Some(RELR_SIZE) => return Err(ElfError::BadDynamicValue(dt::RELRENT)),
            Some(_) => {}
        }
        let ent = u64::try_from(RELR_SIZE).map_err(|_| ElfError::TableSize(Table::Relr))?;
        if size.checked_rem(ent) != Some(0) {
            return Err(ElfError::TableSize(Table::Relr));
        }
        let b = self.elf.bytes_at(addr, size)?;
        Ok(Some(Relrs { rd: Rd { b, be: self.be }, idx: 0, base: None, bits: 0, bit_base: 0, bit_idx: 0, done: false }))
    }
}
