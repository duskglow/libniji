//! The process-global locale of `setlocale`, the interned locale values, and the mapped locale
//! files (spec §7.1–7.3; D-7.1, D-7.7, D-7.8).
//!
//! **Interned locales.** Every locale the process selects or creates is kept, deduplicated, for
//! the rest of the process: a handle (index + 1; 0 is `"C"`) names it, so a thread that read a
//! handle never sees its locale freed, and `setlocale` stays safe while other threads use the
//! global locale (D-7.1). Distinct locales are few (one per combination of categories a
//! process uses), but there is no limit on them but memory: the static table holds the common
//! case ([`INLINE`] entries) and further entries spill to allocated chunks that are never moved
//! ([`SPILL`]). Names are interned the same way. A table of a few dozen entries is searched by a
//! scan; past [`INDEXED_AT`] entries, through a hash index that grows with it ([`INDEX`]), so a
//! lookup costs about the same with a thousand locales loaded as with one.
//!
//! **Files.** Locale files are mapped once, by path, and never unmapped (D-7.7). Charmaps
//! (D-6.8) are read from `/usr/share/i18n/charmaps`, parsed once, and kept.
//!
//! **Invalidation** (D-X.13). [`invalidate`] advances a generation. The next use of a mapped file
//! in a new generation compares the file's identity (`stat`) with the one recorded when it was
//! mapped: unchanged, the mapping is used again; changed, the file is mapped again (the old
//! mapping stays, for the locales that point into it) unless its bytes are the ones mapped
//! already (a reinstall, a regenerated locale), when the new mapping is released and the old one
//! kept, so repeated updates that change nothing grow nothing; gone, it is missing. A charmap is
//! parsed again only when its file was mapped again. Then the global locale is loaded again by
//! its names. The only failure besides a missing file is memory exhaustion (`ENOMEM`).
//!
//! The values live at addresses this module leaked; the POSIX layer turns an address back into
//! a reference ([`Objects`]) and maps files ([`Mapper`]).

use core::sync::atomic::{fence, AtomicU64, AtomicUsize, Ordering::AcqRel, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use niji::charmap::{self, inflate, Charmap};
use niji::iconv::{self, Codec};
use niji::text::CharmapRef;
use niji::error::{Errno, KResult};
use niji::locale::file::Cat;
use niji::locale::view::LocaleView;
use niji::locale::{self, name, Data, Locale, Source};
use niji::mem::{Permanent, TryBox, TryVec};
use niji_kernel::sys::Sys;
use niji_rt::sync::RawMutex;

/// Entries in the static table: interned locales, interned names and mapped files each count
/// their own entries in it (a process that loads one locale uses a few dozen). Entries past it
/// spill to allocated chunks, made at first use (D-7.20, D-X.249): 36 records are one page of
/// the start-up data cluster, where 1024 were 112 KiB of `.bss` that only a process with hundreds
/// of locales, names or files ever touched.
pub const INLINE: usize = 36;
/// The entries of the first spill chunk; chunk `k` holds `SPILL << k`, from entry
/// `INLINE + SPILL * (2^k - 1)` on. A chunk is allocated (fallibly, under [`LOCK`]) when its first
/// entry is about to be written, and its address published before that entry's count, so a
/// reader that holds an index finds its entry without the lock; chunks are never moved or freed.
pub const SPILL: usize = 64;
/// Spill chunk addresses (0: not allocated). Chunk 40 alone would hold `64 << 40` entries,
/// more than an address space: an index past the last chunk is memory exhaustion.
static SPILL_AT: [AtomicUsize; 40] = [const { AtomicUsize::new(0) }; 40];
niji_kernel::phase! { first_use(setlocale), zeroed;
    /// The mappings made in all (each distinct file once, and a file replaced by different bytes and
    /// mapped again after an invalidation once more): [`mappings`].
    static MAPS: AtomicUsize = AtomicUsize::new(0);
}
/// Whether the last failed `setlocale` failed for want of memory rather than for a missing locale
/// ([`last_failure`]). Written under [`LOCK`].
static FAILED_NOMEM: AtomicUsize = AtomicUsize::new(0);

/// Entry `i` of the three tables: the `i`th interned locale, the `i`th interned name and the
/// `i`th mapped file (each table counts on its own). The tables are interleaved, one record per
/// index, so a process that loads one locale touches one page of them, not one per column
/// (separate 8 KiB columns cost one page fault each; task PAGEFAULTS). Every field is atomic and
/// all-zero words are a valid value of each (the POSIX layer reads a spill chunk through
/// [`Objects::slots_at`]).
pub struct Slot {
    interned: AtomicUsize,
    name_addr: AtomicUsize,
    name_len: AtomicUsize,
    file_name: AtomicUsize,
    file_addr: AtomicUsize,
    file_len: AtomicUsize,
    /// The generation the file was last checked in.
    file_gen: AtomicUsize,
    /// The file's identity ([`Identity`]).
    file_id: [AtomicU64; 7],
}
impl Slot {
    const fn new() -> Slot {
        Slot {
            interned: AtomicUsize::new(0),
            name_addr: AtomicUsize::new(0),
            name_len: AtomicUsize::new(0),
            file_name: AtomicUsize::new(0),
            file_addr: AtomicUsize::new(0),
            file_len: AtomicUsize::new(0),
            file_gen: AtomicUsize::new(0),
            file_id: [const { AtomicU64::new(0) }; 7],
        }
    }
}
/// The table, page-aligned (STARTUP-DATA-PAGE-ALIGN-3): start-up writes its first records, whose page
/// then stays the same wherever the objects ahead of it end (unaligned, the head straddled
/// two pages). The alignment costs at most 4 KiB of zero-filled address space, no file bytes.
#[repr(C, align(4096))]
struct Slots([Slot; INLINE]);
niji_kernel::phase! { first_use(gettext), zeroed;
    /// The inline locale records (D-X.249): one page, page-aligned, so last in its tag, behind
    /// the first-call cluster's small words.
    static SLOTS: Slots = Slots([const { Slot::new() }; INLINE]);
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    static COUNT: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    static NAME_COUNT: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    static FILE_COUNT: AtomicUsize = AtomicUsize::new(0);
}
/// The loaded charmaps (D-6.8): a table of [`CHARMAP_WORDS`]-word records at `CHARMAP_TABLE` with
/// room for `CHARMAP_ROOM` of them, `CHARMAP_COUNT` in use. A record holds the charmap's address
/// ([`CM_ADDR`]), its file (the interned path's slot, [`CM_PATH`]), the address of the mapping it
/// was parsed from ([`CM_SRC`]) and the generation it was last checked in ([`CM_GEN`]). The table
/// has no fixed size: it doubles by fallible allocation when full (the old table stays leaked, so
/// all of them together hold at most twice the records in use), and a growth that cannot be
/// allocated fails that one load with `ENOMEM`, leaving every loaded charmap as it was. Read and
/// written only under [`LOCK`]. (Before SYS-ICONV-COVERAGE-2 a fixed table of 32, then 256,
/// failed the next distinct charset with `EINVAL`.)
static CHARMAP_TABLE: AtomicUsize = AtomicUsize::new(0);
static CHARMAP_ROOM: AtomicUsize = AtomicUsize::new(0);
static CHARMAP_COUNT: AtomicUsize = AtomicUsize::new(0);
const CHARMAP_WORDS: usize = 4;
const CM_ADDR: usize = 0;
const CM_PATH: usize = 1;
const CM_SRC: usize = 2;
const CM_GEN: usize = 3;
/// The first table's room, in records (a process that loads charmaps at all usually loads few).
const CHARMAP_FIRST: usize = 16;
niji_kernel::phase! { first_use(setlocale), zeroed;
    /// The invalidation generation (D-X.13).
    static GENERATION: AtomicUsize = AtomicUsize::new(0);
}

/// A file's identity: device, inode, size, modification and change times (seconds and
/// nanoseconds).
pub type Identity = [u64; 7];
/// The installed charmaps (D-6.8).
const CHARMAP_DIR: &[u8] = b"/usr/share/i18n/charmaps/";
/// The largest charmap text inflated (the largest installed is a few MiB).
const CHARMAP_LIMIT: usize = 32 << 20;
niji_kernel::phase! { startup(locale), zeroed;
    static GLOBAL: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { startup(locale), zeroed;
    /// Serializes interning, mapping and `setlocale`/`newlocale` (loading may read files).
    pub static LOCK: RawMutex = RawMutex::new();
}

/// Address-to-reference conversions for values this module leaked (the POSIX layer), and where
/// an interned locale's view, item tables and name are kept ([`Permanent`]).
pub trait Objects: Permanent {
    /// The locale view at `addr`, an address [`intern`] recorded (D-7.13).
    fn view_at(&self, addr: usize) -> &'static LocaleView;
    /// The `len` bytes at `addr`: a name this module recorded, or a mapping [`Mapper::map`]
    /// returned.
    fn bytes_at(&self, addr: usize, len: usize) -> &'static [u8];
    /// The charmap at `addr`, an address [`charmap`] recorded.
    fn charmap_at(&self, addr: usize) -> &'static Charmap;
    /// The `len` table entries at `addr`: a spill chunk this module leaked and recorded.
    fn slots_at(&self, addr: usize, len: usize) -> &'static [Slot];
    /// The `n` words at `addr`, a table this module leaked and recorded (a lookup index chunk,
    /// the charmap table; none when `n` is 0).
    fn words_at(&self, addr: usize, n: usize) -> &'static [AtomicUsize];
}

/// The file system access locale loading needs (the POSIX layer).
pub trait Mapper: Objects {
    /// Map the file at `path` read-only, for the rest of the process: its address, length and
    /// identity, or the error (`ENOMEM` when the mapping did not fit; anything else is a file
    /// that cannot be read).
    ///
    /// `locale`: the file is an archive or category file the load acts on, so the mapper judges
    /// whether it may be trusted (a file it refuses is as an absent one, `ENOENT`); a charmap or
    /// the alias table is mapped as it is.
    fn map(&self, path: &[u8], locale: bool) -> KResult<(usize, usize, Identity)>;
    /// Unmap a mapping [`Mapper::map`] just returned and nothing has used (it could not be
    /// recorded, or it holds the bytes of the mapping already in use).
    fn unmap(&self, addr: usize, len: usize);
    /// The identity of the file at `path` now (`None`: it cannot be examined).
    fn identity(&self, path: &[u8]) -> Option<Identity>;
    /// `LOCPATH`, unless unset or in secure mode.
    fn locpath(&self) -> Option<&[u8]>;
    /// Read the first bytes of the file at `path` into `buf` (without mapping it): the count.
    fn read_prefix(&self, path: &[u8], buf: &mut [u8]) -> Option<usize>;
    /// Call `f` with the name of each entry of the directory `path`.
    fn list_dir(&self, path: &[u8], f: &mut dyn FnMut(&[u8]));
    /// The file at `path`, which [`Mapper::map`] returned as version `id`, is not a locale file:
    /// the load goes on as if it were absent (the POSIX layer reports it).
    fn rejected(&self, _path: &[u8], _id: &Identity) {}
    /// The mapping of `path` [`Mapper::map`] returned (`locale` as given to it) is recorded and
    /// kept for the rest of the process: nothing unmaps, remaps or reprotects it from here on
    /// (D-7.7; a changed file is mapped again beside it). The mapper may seal it (D-X.254, G2).
    /// `unfiltered` is the call's own: set once this call (one thread, one selection) found no
    /// seccomp filter, so a call that maps many files asks once.
    fn kept(&self, _path: &[u8], _addr: usize, _len: usize, _locale: bool, _unfiltered: &core::cell::Cell<bool>) {}
}

fn addr_of<T: ?Sized>(r: &'static T) -> usize {
    core::ptr::from_ref(r).cast::<u8>().expose_provenance()
}

fn load(a: &[AtomicUsize], i: usize) -> usize {
    a.get(i).map_or(0, |x| x.load(Acquire))
}

/// Entry `i` (`None`: in a spill chunk not allocated, so never published). The static table
/// answers inline; the spill chunks are out of line, so the common case pays no more than the
/// static table's bounds check.
#[inline(always)]
fn slot(objs: &impl Objects, i: usize) -> Option<&'static Slot> {
    match SLOTS.0.get(i) {
        Some(s) => Some(s),
        None => spilled(objs, i),
    }
}

/// Spill chunk `k` and entry `i`'s place in it (`i` at least [`INLINE`]).
fn spill_place(i: usize) -> Option<(usize, usize)> {
    let j = i.checked_sub(INLINE)?.checked_add(SPILL)?;
    let k = usize::try_from(j.ilog2().checked_sub(SPILL.ilog2())?).ok()?;
    Some((k, j.checked_sub(SPILL.checked_shl(u32::try_from(k).ok()?)?)?))
}

/// The length of spill chunk `k`.
fn spill_len(k: usize) -> Option<usize> {
    SPILL.checked_mul(1usize.checked_shl(u32::try_from(k).ok()?)?)
}

/// [`slot`] past the static table.
#[cold]
#[inline(never)]
fn spilled(objs: &impl Objects, i: usize) -> Option<&'static Slot> {
    let (k, off) = spill_place(i)?;
    let addr = load(&SPILL_AT, k);
    if addr == 0 {
        return None;
    }
    objs.slots_at(addr, spill_len(k)?).get(off)
}

/// Entry `i`, about to be written and then published by its table's count: its spill chunk is
/// allocated first if it has none. `ENOMEM` when it cannot be. The caller holds [`LOCK`]. The
/// static table answers inline, so start-up (a few dozen entries) runs no spill code.
#[inline(always)]
fn slot_for_write(objs: &impl Objects, i: usize) -> KResult<&'static Slot> {
    match SLOTS.0.get(i) {
        Some(s) => Ok(s),
        None => spill_for_write(objs, i),
    }
}

/// [`slot_for_write`] past the static table.
#[cold]
#[inline(never)]
fn spill_for_write(objs: &impl Objects, i: usize) -> KResult<&'static Slot> {
    if let Some(s) = spilled(objs, i) {
        return Ok(s);
    }
    let (k, off) = spill_place(i).ok_or(Errno::ENOMEM)?;
    let at = SPILL_AT.get(k).ok_or(Errno::ENOMEM)?;
    let len = spill_len(k).ok_or(Errno::ENOMEM)?;
    let mut v = TryVec::with_capacity(len)?;
    for _ in 0..len {
        v.push(Slot::new())?;
    }
    let chunk: &'static [Slot] = v.leak();
    at.store(addr_of(chunk), Release);
    chunk.get(off).ok_or(Errno::ENOMEM)
}

/// Field `f` of slot `i` (0 for an entry never published).
fn field(objs: &impl Objects, f: fn(&'static Slot) -> &'static AtomicUsize, i: usize) -> usize {
    slot(objs, i).map_or(0, |s| f(s).load(Acquire))
}

/// Interned name `i` (empty for an entry never published).
fn name_bytes(objs: &impl Objects, i: usize) -> &'static [u8] {
    let (addr, len) = slot(objs, i).map_or((0, 0), |s| (s.name_addr.load(Acquire), s.name_len.load(Acquire)));
    objs.bytes_at(addr, len)
}

/// [`name_bytes`] for the query cache's lock-free answers: one lookup reads both name fields, and
/// a name past the static table is read by a tail call to a cold function, so the answer from the
/// static table sets up no frame and runs no spill code (ruling #6981: two [`field`] lookups,
/// each with its spill fallback, cost ~20 instructions per `setlocale` call).
#[inline(always)]
fn cached_name(objs: &impl Objects, i: usize) -> Option<&'static [u8]> {
    match SLOTS.0.get(i) {
        Some(s) => Some(objs.bytes_at(s.name_addr.load(Acquire), s.name_len.load(Acquire))),
        None => spilled_name(objs, i),
    }
}

/// [`cached_name`] past the static table.
#[cold]
#[inline(never)]
fn spilled_name(objs: &impl Objects, i: usize) -> Option<&'static [u8]> {
    Some(name_bytes(objs, i))
}

/// The interned locale of entry `i`.
fn interned(objs: &impl Objects, i: usize) -> &'static Locale {
    objs.view_at(field(objs, |s| &s.interned, i)).locale()
}

// The lookup indexes. A table is searched by a scan while it has fewer than [`INDEXED_AT`]
// entries: the common case (a process that loads a locale or two uses a few dozen entries) keeps
// its instructions and touches no index memory. From that size on, a lookup goes through the
// table's hash index, so loading or selecting a locale costs the same with a thousand locales
// loaded as with a few (audit HL-10: a scan made 1100 locales quadratic).
//
// An index is split into chunks over the entries: chunk 0 indexes entries `0..INDEXED_AT`, and
// chunk `c` from 1 on the `INDEXED_AT << (c - 1)` entries from `INDEXED_AT << (c - 1)` on. A
// chunk's words are allocated (fallibly) before its first entry is written, and never moved or
// freed: the index grows with its table and nothing is rebuilt. A lookup probes every chunk
// (their number grows with the logarithm of the entries). Each chunk is an open-addressed table
// with linear probing, a word per key: the top bits of the key's hash, then the entry's offset
// in the chunk + 1 ([`OFFSET`]; 0: empty); a chunk has at least 4/3 of its keys' words, so a
// probe meets an empty word. Used with [`LOCK`] held.

/// The interned locales, by their names.
const LOCALES: usize = 0;
/// The interned names, by their bytes.
const NAMES: usize = 1;
/// The mapped files, by their paths.
const FILES: usize = 2;
/// The interned locales again, by each category's file data (the address of the mapping), for
/// the view tables a new locale's view takes from an earlier one (LV-3).
const TABS: usize = 3;
/// The entries from which a table is searched through its index; chunk 0's entries.
const INDEXED_AT: usize = 64;
/// Index chunks per table: the first 42 index `64 << 41` entries, each needing an entry of the
/// table (over 100 bytes), more than an address space holds, so an entry past them is memory
/// exhaustion. A chunk's offsets (below `64 << 40`) fit a word's [`OFFSET`] bits.
const INDEX_CHUNKS: usize = 42;
/// A word's offset bits; the bits above them keep the top bits of the key's hash, to skip most
/// entries that are not the key.
const OFFSET: usize = 0x0000_ffff_ffff_ffff;
/// The shift that takes a hash's top bits to a word's tag bits.
const TAG_SHIFT: u32 = 48;
/// Each index's chunk addresses (0: not allocated).
static INDEX: [[AtomicUsize; INDEX_CHUNKS]; 4] = [const { [const { AtomicUsize::new(0) }; INDEX_CHUNKS] }; 4];

/// Index words per entry of index `t`, a power of two: two per key for one key per entry, 16
/// for [`TABS`]' one key per category (12).
fn words_per_entry(t: usize) -> usize {
    if t == TABS { 16 } else { 2 }
}

/// The index chunk of entry `i` and `i`'s offset in it.
fn ix_chunk(i: usize) -> Option<(usize, usize)> {
    let j = i.checked_div(INDEXED_AT)?;
    if j == 0 {
        return Some((0, i));
    }
    let c = usize::try_from(j.ilog2()).ok()?.checked_add(1)?;
    Some((c, i.checked_sub(ix_span(c)?.0)?))
}

/// Index chunk `c`'s first entry and entries.
fn ix_span(c: usize) -> Option<(usize, usize)> {
    match c.checked_sub(1) {
        None => Some((0, INDEXED_AT)),
        Some(k) => {
            let len = INDEXED_AT.checked_shl(u32::try_from(k).ok()?)?;
            (len.leading_zeros() > 0).then_some((len, len))
        }
    }
}

// The keys below are computed only past [`INDEXED_AT`] entries: out of line and cold, so that
// the scanning callers (start-up's few entries) carry no hashing code.

/// FNV-1a (64 bits) over `bytes`, from `h`.
fn hash_more(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// `bytes`' hash, mixed so that its low bits (a probe's start) and its top bits (the tag) both
/// depend on every byte.
#[cold]
#[inline(never)]
fn hash(bytes: &[u8]) -> u64 {
    let h = hash_more(0xcbf2_9ce4_8422_2325, bytes);
    h ^ h.rotate_right(29)
}

/// A locale's key: its categories' names (equal locales have equal names).
#[cold]
#[inline(never)]
fn locale_hash(l: &Locale) -> u64 {
    let h = l.names().iter().fold(0xcbf2_9ce4_8422_2325, |h, n| hash_more(hash_more(h, n), &[0]));
    h ^ h.rotate_right(29)
}

/// The [`TABS`] key of category `cat`'s file data at `addr`.
#[cold]
#[inline(never)]
fn tab_hash(cat: Cat, addr: usize) -> u64 {
    hash(&addr.wrapping_add(cat.index()).to_le_bytes())
}

/// Call `put` with each key of entry `i` of index `t` (its fields written).
fn index_keys(objs: &impl Objects, t: usize, i: usize, put: &mut impl FnMut(u64)) {
    match t {
        LOCALES => put(locale_hash(interned(objs, i))),
        NAMES => put(hash(name_bytes(objs, i))),
        FILES => put(hash(name_bytes(objs, field(objs, |s| &s.file_name, i)))),
        _ => {
            let l = interned(objs, i);
            for cat in Cat::ALL {
                if let (Data::File(f), Some(_)) = (l.data(cat), l.table(cat)) {
                    put(tab_hash(cat, addr_of(f.bytes())));
                }
            }
        }
    }
}

/// The words of index `t`'s chunk `c` (`None`: not allocated) and the chunk's first entry.
fn ix_words(objs: &impl Objects, t: usize, c: usize) -> Option<(&'static [AtomicUsize], usize)> {
    let addr = load(INDEX.get(t)?, c);
    let (base, len) = ix_span(c)?;
    if addr == 0 {
        return None;
    }
    Some((objs.words_at(addr, len.checked_mul(words_per_entry(t))?), base))
}

/// The probe start and the tag of a key hashed to `h` in a chunk of `words` words.
fn ix_start(h: u64, words: usize) -> (usize, usize) {
    let mask = words.wrapping_sub(1);
    let start = usize::try_from(h & u64::try_from(mask).unwrap_or(0)).unwrap_or(0);
    let tag = usize::try_from(h.wrapping_shr(TAG_SHIFT)).unwrap_or(0).wrapping_shl(TAG_SHIFT);
    (start, tag)
}

/// The first of the `n` entries of index `t` whose key hashes to `h` and for which `is` holds.
#[cold]
#[inline(never)]
fn index_find(objs: &impl Objects, t: usize, n: usize, h: u64, is: impl Fn(usize) -> bool) -> Option<usize> {
    let (last, _) = ix_chunk(n.checked_sub(1)?)?;
    for c in 0..=last {
        let Some((words, base)) = ix_words(objs, t, c) else { continue };
        let mask = words.len().wrapping_sub(1);
        let (mut p, tag) = ix_start(h, words.len());
        for _ in 0..words.len() {
            let v = words.get(p)?.load(Relaxed);
            if v == 0 {
                break;
            }
            if v & !OFFSET == tag {
                let i = base.checked_add((v & OFFSET).wrapping_sub(1))?;
                if i < n && is(i) {
                    return Some(i);
                }
            }
            p = p.wrapping_add(1) & mask;
        }
    }
    None
}

/// Make sure index `t` has its words for entry `n` (allocated if new), before the entry is
/// written: `ENOMEM` when they cannot be. Nothing below [`INDEXED_AT`]` - 1`. The caller holds
/// [`LOCK`].
fn index_reserve(t: usize, n: usize) -> KResult<()> {
    if n.saturating_add(1) < INDEXED_AT {
        return Ok(());
    }
    index_grow(t, n)
}

#[cold]
#[inline(never)]
fn index_grow(t: usize, n: usize) -> KResult<()> {
    let (c, _) = ix_chunk(n).ok_or(Errno::ENOMEM)?;
    let at = INDEX.get(t).and_then(|x| x.get(c)).ok_or(Errno::ENOMEM)?;
    if at.load(Acquire) != 0 {
        return Ok(());
    }
    let len = ix_span(c).ok_or(Errno::ENOMEM)?.1.checked_mul(words_per_entry(t)).ok_or(Errno::ENOMEM)?;
    let mut v = TryVec::with_capacity(len)?;
    for _ in 0..len {
        v.push(AtomicUsize::new(0))?;
    }
    let words: &'static [AtomicUsize] = v.leak();
    at.store(addr_of(words), Release);
    Ok(())
}

/// Add entry `n` of index `t` (written, words reserved by [`index_reserve`]) before it is
/// published; the entry that brings the table to [`INDEXED_AT`] adds the earlier ones too. The
/// caller holds [`LOCK`].
fn index_add(objs: &impl Objects, t: usize, n: usize) {
    if n.saturating_add(1) < INDEXED_AT {
        return;
    }
    index_add_cold(objs, t, n);
}

#[cold]
#[inline(never)]
fn index_add_cold(objs: &impl Objects, t: usize, n: usize) {
    let first = if n.saturating_add(1) == INDEXED_AT { 0 } else { n };
    for i in first..=n {
        let Some((c, off)) = ix_chunk(i) else { return };
        let Some((words, _)) = ix_words(objs, t, c) else { return };
        let mask = words.len().wrapping_sub(1);
        index_keys(objs, t, i, &mut |h| {
            let (mut p, tag) = ix_start(h, words.len());
            for _ in 0..words.len() {
                let Some(w) = words.get(p) else { return };
                if w.load(Relaxed) == 0 {
                    w.store(tag | off.wrapping_add(1), Relaxed);
                    return;
                }
                p = p.wrapping_add(1) & mask;
            }
        });
    }
}

/// The mappings made so far (each distinct file once; a file replaced by other bytes, once
/// more after the invalidation that finds it).
pub fn mappings() -> usize {
    MAPS.load(Acquire)
}

/// The names interned so far (each distinct name once).
pub fn names_interned() -> usize {
    NAME_COUNT.load(Acquire)
}

/// The locales interned so far (each distinct locale once).
pub fn locales_interned() -> usize {
    COUNT.load(Acquire)
}

/// The cause of the last failed `setlocale`: `ENOMEM` when memory ran out, else `ENOENT` (a
/// locale's data is not available).
pub fn last_failure() -> Errno {
    if FAILED_NOMEM.load(Acquire) != 0 { Errno::ENOMEM } else { Errno::ENOENT }
}

niji_kernel::phase! { startup(locale);
    /// The view of the `"C"` locale, as a static for [`view`].
    static C: LocaleView = LocaleView::c();
}

/// The interned locale named by `handle` (0: `"C"`).
pub fn get(objs: &impl Objects, handle: usize) -> &'static Locale {
    view(objs, handle).locale()
}

/// The view of the interned locale named by `handle` (0, and a value that names none: `"C"`'s;
/// D-7.13).
pub fn view(objs: &impl Objects, handle: usize) -> &'static LocaleView {
    let addr = handle.checked_sub(1).map_or(0, |i| field(objs, |s| &s.interned, i));
    if addr == 0 { &C } else { objs.view_at(addr) }
}

/// The handle of `l`, interning it if new: its view is built here, once, before the handle is
/// published (D-7.13). The caller holds [`LOCK`].
fn intern_locked(objs: &impl Objects, l: Locale) -> KResult<usize> {
    if l == Locale::C {
        return Ok(0);
    }
    let n = COUNT.load(Acquire);
    let found = if n < INDEXED_AT {
        (0..n).find(|&i| *interned(objs, i) == l)
    } else {
        index_find(objs, LOCALES, n, locale_hash(&l), |i| *interned(objs, i) == l)
    };
    if let Some(i) = found {
        return Ok(i.saturating_add(1));
    }
    let slot = &slot_for_write(objs, n)?.interned;
    if n.saturating_add(1) >= INDEXED_AT {
        index_grow(LOCALES, n)?;
        index_grow(TABS, n)?;
    }
    // A category file an earlier view already tabulated is not tabulated again (LV-3).
    let reuse = |cat: Cat, d: &Data| {
        if n >= INDEXED_AT {
            return tabulated(objs, n, cat, d);
        }
        (0..n).find_map(|i| {
            let earlier = interned(objs, i);
            if earlier.data(cat).same(d) { earlier.table(cat) } else { None }
        })
    };
    let leaked: &'static LocaleView = objs.value(LocaleView::new_in(l, n.saturating_add(1), &reuse, objs)?)?;
    slot.store(addr_of(leaked), Release);
    if n.saturating_add(1) >= INDEXED_AT {
        index_add_cold(objs, LOCALES, n);
        index_add_cold(objs, TABS, n);
    }
    COUNT.store(n.saturating_add(1), Release);
    Ok(n.saturating_add(1))
}

/// The table of category `cat` an earlier interned locale (of the first `n`) made of the file
/// data `d`, through the [`TABS`] index (`n` at least [`INDEXED_AT`]).
#[cold]
#[inline(never)]
fn tabulated(objs: &impl Objects, n: usize, cat: Cat, d: &Data) -> Option<locale::ItemTable> {
    let Data::File(f) = d else { return None };
    let tabulates = |i: usize| {
        let earlier = interned(objs, i);
        earlier.data(cat).same(d) && earlier.table(cat).is_some()
    };
    let i = index_find(objs, TABS, n, tab_hash(cat, addr_of(f.bytes())), tabulates)?;
    interned(objs, i).table(cat)
}

/// The handle of `l`, interning it if new.
pub fn intern<S: Sys>(sys: &S, objs: &impl Objects, l: Locale) -> KResult<usize> {
    let _g = LOCK.lock(sys);
    intern_locked(objs, l)
}

/// The interned copy of `name` (deduplicated), `'static` and followed by a NUL, and its slot.
/// The caller holds [`LOCK`].
fn intern_name_locked(objs: &impl Objects, name: &[u8]) -> KResult<(usize, &'static [u8])> {
    let n = NAME_COUNT.load(Acquire);
    let found = if n < INDEXED_AT {
        (0..n).find(|&i| name_bytes(objs, i) == name)
    } else {
        index_find(objs, NAMES, n, hash(name), |i| name_bytes(objs, i) == name)
    };
    if let Some(i) = found {
        return Ok((i, name_bytes(objs, i)));
    }
    let e = slot_for_write(objs, n)?;
    index_reserve(NAMES, n)?;
    let (addr, len) = (&e.name_addr, &e.name_len);
    // The built-in locale's name is a literal with its NUL: a query of the default locale never
    // allocates, so it cannot fail when the program's allocator (which serves the library's own
    // allocations once it replaces malloc, ruling #7583) refuses every call.
    let leaked: &'static [u8] = if name == b"C" {
        b"C\0"
    } else {
        let kept = objs.slice(name.len().saturating_add(1), 0u8)?;
        if let Some(to) = kept.get_mut(..name.len()) {
            to.copy_from_slice(name);
        }
        kept
    };
    addr.store(addr_of(leaked), Release);
    len.store(name.len(), Release);
    index_add(objs, NAMES, n);
    NAME_COUNT.store(n.saturating_add(1), Release);
    Ok((n, leaked.get(..name.len()).unwrap_or(&[])))
}

/// `name` interned, followed by a NUL in memory (for `_NL_LOCALE_NAME`, whose result is a C
/// string).
pub fn name_z<S: Sys>(sys: &S, objs: &impl Objects, name: &[u8]) -> KResult<&'static [u8]> {
    let _g = LOCK.lock(sys);
    intern_name_locked(objs, name).map(|(_, s)| s)
}

/// The global locale's handle.
pub fn global_handle() -> usize {
    GLOBAL.load(Acquire)
}

/// The global locale.
pub fn global(objs: &impl Objects) -> &'static Locale {
    get(objs, global_handle())
}

/// A locale [`Source`] over the mapper, through the file cache. Used with [`LOCK`] held.
struct Files<'a, M: Mapper> {
    m: &'a M,
    /// `m.locpath()`, read at the first need and kept for the selection (SETLOCALE-3: read
    /// once per category before). `None` until then. A plain `Cell`, not a `OnceCell`
    /// (HOTTEXT-TIME-CLUSTER-STABLE-2): `OnceCell::get_or_init` runs its first fill in an
    /// out-of-line cold generic with no hot-text key, which `setlocale(LC_ALL, "")` touches in cold
    /// text, where its distance from other cold code (and so its page-fault count) followed the
    /// codegen-unit partition of unrelated code.
    locpath: core::cell::Cell<Option<Option<&'a [u8]>>>,
    /// Whether a file could not be mapped or recorded for want of memory: a load that then
    /// finds nothing fails with `ENOMEM`, not as a missing locale.
    nomem: core::cell::Cell<bool>,
    /// [`Mapper::kept`]'s note for this call: no seccomp filter was found on this thread.
    unfiltered: core::cell::Cell<bool>,
}

impl<'a, M: Mapper> Files<'a, M> {
    fn new(m: &'a M) -> Self {
        Files {
            m,
            locpath: core::cell::Cell::new(None),
            nomem: core::cell::Cell::new(false),
            unfiltered: core::cell::Cell::new(false),
        }
    }

    /// `r`'s value; an error is noted when it is `ENOMEM`.
    #[inline(always)]
    fn recorded<T>(&self, r: KResult<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                note_failure(&self.nomem, e);
                None
            }
        }
    }

    /// The file at `path` mapped ([`Mapper::map`]); a failure for want of memory is noted.
    fn mapped(&self, path: &[u8], locale: bool) -> Option<(usize, usize, Identity)> {
        self.recorded(self.m.map(path, locale))
    }

    /// The error a load that found nothing reports: `ENOMEM` when memory ran out on the way,
    /// else `ENOENT`.
    fn missing(&self) -> Errno {
        if self.nomem.get() { Errno::ENOMEM } else { Errno::ENOENT }
    }

    /// [`Source::file`] for file slot `i` (the file at `path`, mapped at `old`), checked in an
    /// earlier generation: the first use since an invalidation. The same file is used again, a
    /// changed one mapped again (the old mapping stays for the locales that point into it). Out
    /// of line: a process that never invalidates never runs it.
    #[cold]
    #[inline(never)]
    fn revisit(&self, path: &[u8], locale: bool, i: usize, old: (usize, usize), generation: usize) -> Option<&'static [u8]> {
        let current = self.m.bytes_at(old.0, old.1);
        if self.m.identity(path) == Some(file_id(self.m, i)) {
            if let Some(g) = slot(self.m, i).map(|e| &e.file_gen) {
                g.store(generation, Release);
            }
            return Some(current);
        }
        let (addr, len, id) = self.mapped(path, locale)?;
        if self.m.bytes_at(addr, len) == current {
            // Replaced by the same bytes: the mapping in use stays and the new one goes, so an
            // update that changes nothing grows nothing (and the locale built on the file stays
            // the same interned locale).
            if len != 0 {
                self.m.unmap(addr, len);
            }
            record_file(self.m, i, old.0, old.1, &id, generation);
            return Some(current);
        }
        MAPS.fetch_add(1, Release);
        self.m.kept(path, addr, len, locale, &self.unfiltered);
        record_file(self.m, i, addr, len, &id, generation);
        Some(self.m.bytes_at(addr, len))
    }
}

/// Note a failed step of a load in `nomem` when it ran out of memory ([`Files::recorded`]).
#[cold]
#[inline(never)]
fn note_failure(nomem: &core::cell::Cell<bool>, e: Errno) {
    if e == Errno::ENOMEM {
        nomem.set(true);
    }
}

/// Record file slot `i`: the mapping, its identity, checked in `generation`. The caller holds
/// [`LOCK`].
fn record_file(objs: &impl Objects, i: usize, addr: usize, len: usize, id: &Identity, generation: usize) {
    if let Some(e) = slot(objs, i) {
        let (a, l, w, g) = (&e.file_addr, &e.file_len, &e.file_id, &e.file_gen);
        a.store(addr, Release);
        l.store(len, Release);
        for (slot, v) in w.iter().zip(id) {
            slot.store(*v, Release);
        }
        g.store(generation, Release);
    }
}

fn file_id(objs: &impl Objects, i: usize) -> Identity {
    let mut id = [0u64; 7];
    if let Some(w) = slot(objs, i).map(|e| &e.file_id) {
        for (v, slot) in id.iter_mut().zip(w) {
            *v = slot.load(Acquire);
        }
    }
    id
}

/// `niji_locale_invalidate`'s first half (D-X.13): every mapped file and parsed charmap is
/// checked against its file before its next use. The new generation.
pub fn invalidate() -> usize {
    GENERATION.fetch_add(1, Release).wrapping_add(1)
}

impl<M: Mapper> Source for Files<'_, M> {
    #[cold]
    #[inline(never)]
    fn rejected(&self, path: &[u8]) {
        let n = FILE_COUNT.load(Acquire);
        if let Some(i) = self.find_file(path, n) {
            self.m.rejected(path, &file_id(self.m, i));
        }
    }

    fn file(&self, path: &[u8]) -> Option<&'static [u8]> {
        self.file_as(path, true)
    }

    fn alias_file(&self, path: &[u8]) -> Option<&'static [u8]> {
        self.file_as(path, false)
    }

    fn charmap(&self, name: &[u8]) -> Option<&'static Charmap> {
        self.recorded(self.load_charmap(name, name::same_codeset, no_alias)).flatten()
    }

    fn locpath(&self) -> Option<&[u8]> {
        if let Some(p) = self.locpath.get() {
            return p;
        }
        let p = self.m.locpath();
        self.locpath.set(Some(p));
        p
    }
}

impl<M: Mapper> Files<'_, M> {
    /// The recorded slot of the file at `path`, of the `n` recorded.
    #[inline(always)]
    fn find_file(&self, path: &[u8], n: usize) -> Option<usize> {
        let path_is = |i: usize| name_bytes(self.m, field(self.m, |s| &s.file_name, i)) == path;
        if n < INDEXED_AT { (0..n).find(|&i| path_is(i)) } else { index_find(self.m, FILES, n, hash(path), path_is) }
    }

    /// [`Source::file`] (`locale`: an archive or category file, judged by the mapper) or
    /// [`Source::alias_file`].
    fn file_as(&self, path: &[u8], locale: bool) -> Option<&'static [u8]> {
        let generation = GENERATION.load(Acquire);
        let n = FILE_COUNT.load(Acquire);
        if let Some(i) = self.find_file(path, n) {
            let (addr, len, checked) =
                slot(self.m, i).map_or((0, 0, 0), |e| (e.file_addr.load(Acquire), e.file_len.load(Acquire), e.file_gen.load(Acquire)));
            let current = self.m.bytes_at(addr, len);
            if checked == generation {
                return Some(current);
            }
            return self.revisit(path, locale, i, (addr, len), generation);
        }
        // A new file: only when it can be recorded (a load that cannot record it fails, for want
        // of memory, instead of mapping again at every call).
        let fname = &self.recorded(slot_for_write(self.m, n))?.file_name;
        self.recorded(index_reserve(FILES, n))?;
        let (addr, len, id) = self.mapped(path, locale)?;
        let Some((slot, _)) = self.recorded(intern_name_locked(self.m, path)) else {
            if len != 0 {
                self.m.unmap(addr, len);
            }
            return None;
        };
        MAPS.fetch_add(1, Release);
        self.m.kept(path, addr, len, locale, &self.unfiltered);
        fname.store(slot, Release);
        record_file(self.m, n, addr, len, &id, generation);
        index_add(self.m, FILES, n);
        FILE_COUNT.store(n.saturating_add(1), Release);
        Some(self.m.bytes_at(addr, len))
    }

    /// [`Source::file`], with `Err(ENOMEM)` when memory for the file (its mapping, its recorded
    /// name) cannot be had; `Ok(None)`: no such file, or one that cannot be used.
    ///
    /// [`Source::file`] notes a step that ran out of memory in `nomem`, which stays set for the
    /// whole load; so the file is looked up through a `Files` of its own, whose note is this
    /// call's alone (an `Err` reaches the load through `?`, and [`Source::charmap`] notes it).
    /// Out of line, so [`Source::file`], which `setlocale` runs at start-up, is not reshaped.
    #[inline(never)]
    fn file_or_error(&self, path: &[u8]) -> KResult<Option<&'static [u8]>> {
        let call = Files::new(self.m);
        let found = call.file_as(path, false);
        if found.is_none() && call.nomem.get() { Err(Errno::ENOMEM) } else { Ok(found) }
    }

    /// The charmap table's words (all records with room, [`CHARMAP_TABLE`]).
    fn charmap_table(&self) -> &'static [AtomicUsize] {
        self.m.words_at(CHARMAP_TABLE.load(Acquire), CHARMAP_ROOM.load(Acquire).saturating_mul(CHARMAP_WORDS))
    }

    /// Word `w` of charmap record `i` (0 past the end).
    fn cm_word(&self, i: usize, w: usize) -> usize {
        let k = i.saturating_mul(CHARMAP_WORDS).saturating_add(w);
        self.charmap_table().get(k).map_or(0, |x| x.load(Acquire))
    }

    /// Record `i`: the charmap at `addr`, parsed from the file of interned slot `path` mapped at
    /// `src`, checked in the current generation. The caller holds [`LOCK`] and made the room.
    fn record_charmap(&self, i: usize, addr: usize, path: usize, src: usize) {
        let table = self.charmap_table();
        let base = i.saturating_mul(CHARMAP_WORDS);
        for (w, v) in [(CM_ADDR, addr), (CM_PATH, path), (CM_SRC, src), (CM_GEN, GENERATION.load(Acquire))] {
            if let Some(x) = table.get(base.saturating_add(w)) {
                x.store(v, Release);
            }
        }
    }

    /// Room in the table for record `n`: the table doubles (copied into a new allocation) when it
    /// is full. `ENOMEM` when the larger table cannot be allocated; the table is then unchanged.
    fn charmap_room(&self, n: usize) -> KResult<()> {
        let room = CHARMAP_ROOM.load(Acquire);
        if n < room {
            return Ok(());
        }
        let grown = if room == 0 { CHARMAP_FIRST } else { room.checked_mul(2).ok_or(Errno::ENOMEM)? };
        let words = grown.checked_mul(CHARMAP_WORDS).ok_or(Errno::ENOMEM)?;
        let old = self.charmap_table();
        let mut table: TryVec<AtomicUsize> = TryVec::with_capacity(words)?;
        for k in 0..words {
            table.push(AtomicUsize::new(old.get(k).map_or(0, |x| x.load(Acquire))))?;
        }
        let table: &'static [AtomicUsize] = table.leak();
        CHARMAP_TABLE.store(addr_of(table), Release);
        CHARMAP_ROOM.store(grown, Release);
        Ok(())
    }

    /// [`Source::charmap`], with its errors: `Ok(None)` when no installed charmap names `name`,
    /// `Err(ENOMEM)` when memory for it (the file's mapping, the parsed charmap, a larger table)
    /// cannot be had. Either way the charmaps already loaded stay as they are. A name no loaded
    /// charmap carries is first looked up in `alias` (the charmap it stands for), before any file.
    fn load_charmap(&self, name: &[u8], same: Same, alias: Alias) -> KResult<Option<&'static Charmap>> {
        let n = CHARMAP_COUNT.load(Acquire);
        if let Some(i) = (0..n).find(|&i| names(self.m.charmap_at(self.cm_word(i, CM_ADDR)), name, same)) {
            return self.current_charmap(i);
        }
        if let Some(target) = alias(name) {
            return self.load_charmap(target, same, no_alias);
        }
        let parsed = match self.read_charmap(name)? {
            Some(cm) => cm,
            None => match self.find_charmap(name, same) {
                Some(stem) => match self.read_charmap(&stem)? {
                    Some(cm) => cm,
                    None => return Ok(None),
                },
                None => return Ok(None),
            },
        };
        // The file found for an alias may be one already loaded under its own name.
        if let Some(i) = (0..n).find(|&i| self.m.charmap_at(self.cm_word(i, CM_ADDR)).name() == parsed.0.name()) {
            return self.current_charmap(i);
        }
        self.charmap_room(n)?;
        let cm = TryBox::new(parsed.0)?.leak();
        self.record_charmap(n, addr_of(cm), parsed.1, parsed.2);
        CHARMAP_COUNT.store(n.saturating_add(1), Release);
        Ok(Some(cm))
    }
}

/// How a charmap's name or alias (first) is compared with the name asked for (second): like
/// codeset names for locales ([`name::same_codeset`]: case and punctuation aside, `eucjp` is
/// `EUC-JP`), as `iconv_open` matches names for conversions ([`iconv::names_charset`]).
type Same = fn(&[u8], &[u8]) -> bool;

/// The charmap a name stands for when no charmap carries it ([`iconv::charmap_alias`] for
/// `iconv_open`; locales have none).
type Alias = fn(&[u8]) -> Option<&'static [u8]>;

/// No aliases: locale codesets are matched by [`name::same_codeset`] alone.
fn no_alias(_: &[u8]) -> Option<&'static [u8]> {
    None
}

/// Whether `name` names `cm`: its name or an alias, compared by `same`.
fn names(cm: &Charmap, name: &[u8], same: Same) -> bool {
    core::iter::once(cm.name()).chain(cm.aliases()).any(|n| same(n, name))
}

/// A charmap file name (without `.gz`).
#[derive(Clone, Copy)]
struct Stem([u8; 128], usize);

impl core::ops::Deref for Stem {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.0.get(..self.1).unwrap_or(&[])
    }
}

impl<M: Mapper> Files<'_, M> {
    /// The charmap file whose name or header names `name`, by a scan of the directory: first a
    /// file name that matches, then the header names (`<code_set_name>`, aliases).
    fn find_charmap(&self, name: &[u8], same: Same) -> Option<Stem> {
        let mut entries: TryVec<Stem> = TryVec::new();
        self.m.list_dir(CHARMAP_DIR.strip_suffix(b"/").unwrap_or(CHARMAP_DIR), &mut |e| {
            let stem = e.strip_suffix(b".gz").unwrap_or(e);
            if stem.first() == Some(&b'.') || stem.is_empty() {
                return;
            }
            let mut s = Stem([0; 128], stem.len());
            if let Some(dst) = s.0.get_mut(..stem.len()) {
                dst.copy_from_slice(stem);
                let _ = entries.push(s);
            }
        });
        if let Some(i) = entries.iter().position(|s| same(s, name)) {
            return entries.get(i).copied();
        }
        let mut raw = [0u8; 4096];
        let mut path = [0u8; 256];
        for &s in entries.iter() {
            let mut found = false;
            for ext in [&b".gz"[..], b""] {
                let total = CHARMAP_DIR.len().saturating_add(s.len());
                let Some(p) = path.get_mut(..total.saturating_add(ext.len())) else { continue };
                let (dir, rest) = p.split_at_mut(CHARMAP_DIR.len());
                dir.copy_from_slice(CHARMAP_DIR);
                let (stem, tail) = rest.split_at_mut(s.len());
                stem.copy_from_slice(&s);
                tail.copy_from_slice(ext);
                let Some(n) = self.m.read_prefix(p, &mut raw) else { continue };
                let data = raw.get(..n).unwrap_or(&[]);
                let mut check = |t: &[u8]| charmap::header_names(t, &mut |h| found |= same(h, name));
                if ext.is_empty() {
                    check(data);
                } else if let Ok(t) = inflate::gunzip_prefix(data, 8192) {
                    check(&t);
                }
                break;
            }
            if found {
                return Some(s);
            }
        }
        None
    }

    /// Parse the charmap file for `name` (`<name>.gz`, else `<name>`): the charmap, its path's
    /// interned slot, and the address of the mapping it was parsed from. A name holding `/`, or
    /// `.` or `..`, is not a file name.
    fn read_charmap(&self, name: &[u8]) -> KResult<Option<(Charmap, usize, usize)>> {
        let mut buf = [0u8; 256];
        let Some(total) = charmap_path(&mut buf, name) else { return Ok(None) };
        for len in [total.saturating_add(3), total] {
            let Some(path) = buf.get(..len) else { continue };
            if let Some(raw) = self.file_or_error(path)? {
                let Some(cm) = parse_charmap(path, raw)? else { return Ok(None) };
                let (slot, _) = intern_name_locked(self.m, path)?;
                return Ok(Some((cm, slot, raw.as_ptr().expose_provenance())));
            }
        }
        Ok(None)
    }

    /// Charmap record `i`, checked against its file in the current generation: parsed again (in
    /// the same record; the old charmap stays for its users) only when the file was mapped again.
    fn current_charmap(&self, i: usize) -> KResult<Option<&'static Charmap>> {
        let cm = self.m.charmap_at(self.cm_word(i, CM_ADDR));
        let generation = GENERATION.load(Acquire);
        if self.cm_word(i, CM_GEN) == generation {
            return Ok(Some(cm));
        }
        let slot = self.cm_word(i, CM_PATH);
        let path = name_bytes(self.m, slot);
        let Some(raw) = self.file_or_error(path)? else { return Ok(None) };
        let src = raw.as_ptr().expose_provenance();
        if src != self.cm_word(i, CM_SRC) {
            let Some(parsed) = parse_charmap(path, raw)? else { return Ok(None) };
            let fresh: &'static Charmap = TryBox::new(parsed)?.leak();
            self.record_charmap(i, addr_of(fresh), slot, src);
            return Ok(Some(fresh));
        }
        self.record_charmap(i, addr_of(cm), slot, src);
        Ok(Some(cm))
    }
}

/// `CHARMAP_DIR` + `name` + `.gz` in `buf`: the length without `.gz`. `None` when `name` is not
/// a file name (it holds `/`, or is `.` or `..`) or the path does not fit.
fn charmap_path(buf: &mut [u8; 256], name: &[u8]) -> Option<usize> {
    if !name::component(name) {
        return None;
    }
    let total = CHARMAP_DIR.len().checked_add(name.len())?;
    buf.get_mut(..CHARMAP_DIR.len())?.copy_from_slice(CHARMAP_DIR);
    buf.get_mut(CHARMAP_DIR.len()..total)?.copy_from_slice(name);
    buf.get_mut(total..total.checked_add(3)?)?.copy_from_slice(b".gz");
    Some(total)
}

/// Parse the charmap text `raw` read from `path` (inflated first for a `.gz` file): `Ok(None)`
/// for text that is not a charmap, `Err(ENOMEM)` when memory for it cannot be had.
fn parse_charmap(path: &[u8], raw: &[u8]) -> KResult<Option<Charmap>> {
    let parsed = if path.ends_with(b".gz") { inflate::gunzip(raw, CHARMAP_LIMIT).and_then(|text| Charmap::parse(&text)) } else { Charmap::parse(raw) };
    match parsed {
        Ok(cm) => Ok(Some(cm)),
        Err(e) if e == Errno::ENOMEM => Err(e),
        Err(_) => Ok(None),
    }
}

/// The codec `name` denotes for `iconv_open`: built in (compared in place), else an installed
/// charmap found by its name or an alias (D-6.8, D-6.9; matched by [`iconv::names_charset`],
/// not as locale codesets are), or by a listed name that stands for it
/// ([`iconv::charmap_alias`]); only this second step writes out the matching form
/// ([`iconv::Name::form`]). `EINVAL` when nothing names it (a matching form longer than
/// [`iconv::NAME_MAX`] names nothing), `ENOMEM` when its charmap cannot be loaded for want of
/// memory.
pub fn codec<S: Sys, M: Mapper>(sys: &S, m: &M, name: iconv::Name<'_>) -> KResult<Codec> {
    if let Some(c) = iconv::builtin(name) {
        return Ok(c);
    }
    charmap_codec(sys, m, name)
}

/// [`codec`] for a name that is not built in: the charmap lookup.
#[cold]
#[inline(never)]
fn charmap_codec<S: Sys, M: Mapper>(sys: &S, m: &M, name: iconv::Name<'_>) -> KResult<Codec> {
    let mut buf = [0u8; iconv::NAME_MAX];
    let name = name.form(&mut buf).ok_or(Errno::EINVAL)?;
    let _g = LOCK.lock(sys);
    match Files::new(m).load_charmap(name, iconv::names_charset, iconv::charmap_alias)? {
        Some(c) => Ok(Codec::Charmap(CharmapRef(c))),
        None => Err(Errno::EINVAL),
    }
}

/// The name `setlocale(cat, "")` takes for `cat`: `LC_ALL`, then `LC_<cat>`, then `LANG`
/// (empty values ignored), else `"C"`.
pub fn env_name<'e>(cat: Cat, getenv: &dyn Fn(&[u8]) -> Option<&'e [u8]>) -> &'e [u8] {
    let nonempty = |k: &[u8]| getenv(k).filter(|v| !v.is_empty());
    nonempty(b"LC_ALL").or_else(|| nonempty(cat.name())).or_else(|| nonempty(b"LANG")).unwrap_or(b"C")
}

/// The variables `setlocale(cat, "")` reads, by number: [`ENV_LC_ALL`], [`env_key`] of a
/// category, [`ENV_LANG`] (`LC_ALL`, the categories in [`Cat::ALL`] order, `LANG`). The caller's
/// lookup is then an index, not a name compare: by name it cost ~150 instructions per variable,
/// fourteen per `setlocale(LC_ALL, "")` (SETLOCALE-CTYPE-ENV-2).
pub const ENV_LC_ALL: usize = 0;
/// `LANG`'s number (see [`ENV_LC_ALL`]).
pub const ENV_LANG: usize = 13;

/// `LC_<cat>`'s number (see [`ENV_LC_ALL`]).
#[inline]
pub const fn env_key(c: Cat) -> usize {
    c.index().saturating_add(1)
}

/// What `setlocale` is asked.
pub enum Request<'a> {
    /// Query the current name.
    Query,
    /// Take each category's name from the environment (values live while the call runs): the
    /// value of variable number `k` (see [`ENV_LC_ALL`]).
    Environment(&'a dyn Fn(usize) -> Option<&'static [u8]>),
    /// Use this name: for `LC_ALL`, a single name or a composite name.
    Name(&'a [u8]),
}

/// `base` with the categories in `cats` replaced by the locales `names` gives them (indexed
/// like [`Cat::ALL`]), read through `src`: `None` when it cannot be, and then `src.missing()`
/// says why (`ENOENT`: a locale is not available; `ENOMEM`: memory ran out). An `Option`, not
/// a `KResult`: the error conversions inside changed this start-up function's inlining (+1.2 KB
/// of start-up text). The caller holds [`LOCK`].
fn replace<M: Mapper>(src: &Files<'_, M>, base: Locale, cats: &[Cat], names: &[&[u8]; 12]) -> Option<Locale> {
    let m = src.m;
    let mut l = base;
    // The alias and the archive search are shared by the categories of one name.
    let mut cache = locale::FindCache::default();
    for &c in cats {
        let (_, stored) = src.recorded(intern_name_locked(m, names.get(c.index()).copied()?))?;
        let data = locale::find_cached(src, c, stored, &mut cache)?;
        let reported = locale::builtin(stored).map_or(stored, |(_, r)| r);
        l = l.with(c, reported, data)?;
    }
    locale::attach_charmap(src, l)
}

/// [`replace`] for `setlocale` (§7.2, s7_2_c_4): a category whose current name is the name
/// asked for keeps its data, without a lookup (no file is read, `LOCPATH` is not consulted
/// again), as the reference does (SETLOCALE-4 probe). `current` itself when every category asked
/// keeps its name. The caller holds [`LOCK`]. `current` by reference: one copy of the locale
/// fewer on the first `setlocale` of a process (SETLOCALE-4 trace).
fn replace_changed<M: Mapper>(src: &Files<'_, M>, current: &Locale, cats: &[Cat], names: &[&[u8]; 12]) -> Option<Locale> {
    let mut changed = [Cat::Ctype; 12];
    let mut n = 0;
    for &c in cats {
        if names.get(c.index()).copied()? != current.name(c) {
            *changed.get_mut(n)? = c;
            n = n.saturating_add(1);
        }
    }
    if n == cats.len() {
        // Nothing kept (the common first call): the caller's list as it is.
        return replace(src, *current, cats, names);
    }
    match changed.get(..n)? {
        [] => Some(*current),
        some => replace(src, *current, some, names),
    }
}

/// Note why a `setlocale` failed ([`last_failure`]): `None`. The caller holds [`LOCK`].
#[cold]
#[inline(never)]
fn failed<T>(e: Errno) -> Option<T> {
    FAILED_NOMEM.store(usize::from(e == Errno::ENOMEM), Release);
    None
}

niji_kernel::phase! { first_use(setlocale), zeroed;
    /// The query cache (WL-HOT-LS): for the global locale `QUERY_HANDLE`, each category's answer
    /// to `setlocale(cat, NULL)` (index 12: `LC_ALL`'s composite name) as its interned name's
    /// slot + 1 (0: not cached yet). Programs query once per output line (`ls -l`: gnulib's
    /// `hard_locale (LC_TIME)`), and the locked path costs ~1,200 instructions against ~100.
    /// Written only with [`LOCK`] held; a handle change runs between two `QUERY_SEQ` increments
    /// (odd while it runs), so a lock-free reader that sees the same even sequence number before
    /// and after its reads saw one handle's slots. A name for a handle never changes (the handle
    /// names one interned locale) and name slots are never reused, so a hit is always right.
    static QUERY_SEQ: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    static QUERY_HANDLE: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    static QUERY_SLOT: [AtomicUsize; 13] = [const { AtomicUsize::new(0) }; 13];
}

/// The query cache's index for `cat` (`None`: `LC_ALL`).
fn query_index(cat: Option<Cat>) -> usize {
    cat.map_or(12, Cat::index)
}

/// The name slot of the cached answer to `setlocale(cat, NULL)` for the current global locale,
/// without the lock.
#[inline(always)]
fn query_slot(cat: Option<Cat>) -> Option<usize> {
    let seq = QUERY_SEQ.load(Acquire);
    if seq & 1 != 0 {
        return None;
    }
    let handle = QUERY_HANDLE.load(Acquire);
    let slot = load(&QUERY_SLOT, query_index(cat)).checked_sub(1)?;
    fence(Acquire);
    if QUERY_SEQ.load(Relaxed) != seq || handle != GLOBAL.load(Acquire) {
        return None;
    }
    Some(slot)
}

/// The cached answer to `setlocale(cat, NULL)` for the current global locale, without the lock.
fn query_cached(objs: &impl Objects, cat: Option<Cat>) -> Option<&'static [u8]> {
    cached_name(objs, query_slot(cat)?)
}

/// [`query_cached`] for the global locale `handle` only: `None` once the global locale is another.
fn query_cached_for(objs: &impl Objects, cat: Option<Cat>, handle: usize) -> Option<&'static [u8]> {
    let seq = QUERY_SEQ.load(Acquire);
    if seq & 1 != 0 || QUERY_HANDLE.load(Acquire) != handle {
        return None;
    }
    let slot = load(&QUERY_SLOT, query_index(cat)).checked_sub(1)?;
    fence(Acquire);
    if QUERY_SEQ.load(Relaxed) != seq || handle != GLOBAL.load(Acquire) {
        return None;
    }
    // The static table only (see `setlocale_env_kept`).
    let s = SLOTS.0.get(slot)?;
    Some(objs.bytes_at(s.name_addr.load(Acquire), s.name_len.load(Acquire)))
}

/// `setlocale(cat, "")` when every category asked already has the name the environment selects
/// for it (§7.2, s7_2_c_4: such a category keeps its data, nothing is looked up): the answer
/// from the query cache, without the lock and without copying or comparing whole locales. The
/// environment is read on every call (`getenv`; it may have changed since the last one); only
/// the selection is skipped. `None`: a name differs, or the cache has no answer for this global
/// locale; [`setlocale_locked`] then decides (SETLOCALE-CTYPE-ENV).
///
/// Only entries of the static table are read here: a global locale or a name past it (a process
/// with over a thousand locale entries) is also left to [`setlocale_locked`], which gives the same
/// answer. A call into the spill code here, even never taken, cost every call 4 to 6
/// instructions in register moves (ruling #6981).
pub fn setlocale_env_kept(objs: &impl Objects, cat: Option<Cat>, getenv: &dyn Fn(usize) -> Option<&'static [u8]>) -> Option<&'static [u8]> {
    let handle = GLOBAL.load(Acquire);
    // Interned locales never change, so their names may be read without the lock.
    let current = match handle.checked_sub(1) {
        None => C.locale(),
        Some(i) => match SLOTS.0.get(i)?.interned.load(Acquire) {
            0 => C.locale(),
            addr => objs.view_at(addr).locale(),
        },
    };
    let one = [cat.unwrap_or(Cat::Ctype)];
    let cats: &[Cat] = if cat.is_some() { &one } else { &Cat::ALL };
    // The selection of `setlocale_locked`: `LC_ALL`, then `LC_<cat>`, then `LANG`, else "C".
    let nonempty = |k: usize| getenv(k).filter(|v| !v.is_empty());
    let all = nonempty(ENV_LC_ALL);
    let mut lang: Option<&'static [u8]> = None;
    for &c in cats {
        let n = match all.or_else(|| nonempty(env_key(c))) {
            Some(n) => n,
            None => *lang.get_or_insert_with(|| nonempty(ENV_LANG).unwrap_or(b"C")),
        };
        let s = current.name(c);
        // "POSIX" selects the built-in locale that reports itself as "C" (D-X.80).
        if !(same_name(s, n) || same_name(s, locale::reported(n))) {
            return None;
        }
    }
    query_cached_for(objs, cat, handle)
}

/// Record `slot` (an interned name's) as the answer for `cat` in the global locale `handle`.
/// The caller holds [`LOCK`].
fn query_record(handle: usize, cat: Option<Cat>, slot: usize) {
    if QUERY_HANDLE.load(Acquire) != handle {
        QUERY_SEQ.fetch_add(1, AcqRel);
        for s in &QUERY_SLOT {
            s.store(0, Release);
        }
        QUERY_HANDLE.store(handle, Release);
        QUERY_SEQ.fetch_add(1, AcqRel);
    }
    if let Some(s) = QUERY_SLOT.get(query_index(cat)) {
        s.store(slot.saturating_add(1), Release);
    }
}

/// `a == b` for two locale names, compared here eight bytes at a time rather than through a
/// library call: names are short, and the call made the fast path of [`setlocale`] save and
/// restore six registers and keep a frame, so its miss could not jump straight to
/// [`setlocale_locked`] (SETLOCALE-C-ROWS).
#[inline(always)]
fn same_name(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ((a8, a_rest), (b8, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in a8.iter().zip(b8) {
        if u64::from_ne_bytes(*x) != u64::from_ne_bytes(*y) {
            return false;
        }
    }
    a_rest.iter().zip(b_rest).all(|(x, y)| x == y)
}

/// `setlocale(cat, …)` (`cat` `None` is `LC_ALL`). Returns the category's name or the
/// composite name (`'static`, followed by a NUL), or `None` if a name is unknown, in which
/// case nothing changes. A query is answered from the query cache when it can be.
///
/// Only the lock-free answers are here; the rest is [`setlocale_locked`], kept out of line so
/// that a call answered here does not set up that function's frame (several kilobytes of stack
/// buffers, six saved registers): SETLOCALE-C-ROWS.
///
/// The answer's name is read here only from the static table. A name in a spill chunk goes to
/// [`setlocale_spilled`] by a tail call: a call here that returned would make every call set up
/// a frame and save registers (+8 to +9 instructions per call; ruling #6981).
pub fn global_setlocale_request<S: Sys, M: Mapper>(sys: &S, m: &M, cat: Option<Cat>, req: Request<'_>) -> Option<&'static [u8]> {
    if !matches!(req, Request::Environment(_))
        && let Some(i) = query_slot(cat)
    {
        let Some(s) = SLOTS.0.get(i) else { return setlocale_spilled(sys, m, cat, &req) };
        let name = m.bytes_at(s.name_addr.load(Acquire), s.name_len.load(Acquire));
        match req {
            Request::Query => return Some(name),
            // The name the query would answer (for `LC_ALL`: the single or composite name) names
            // every category asked as it is: nothing to look up (s7_2_c_4), no lock. `"POSIX"` is
            // compared as the `"C"` it reports: otherwise every repeated setlocale(cat, "POSIX")
            // missed here and rebuilt, compared and copied whole locales under the lock (~2,300
            // instructions, partly memmove whose count follows stack alignment). The name as
            // given first: "C" and every file name match there at no extra cost.
            Request::Name(n) if same_name(name, n) || same_name(name, locale::reported(n)) => return Some(name),
            _ => {}
        }
    }
    setlocale_locked(sys, m, cat, &req)
}

/// [`setlocale`] when the query cache's answer is a name past the static table.
#[cold]
#[inline(never)]
fn setlocale_spilled<S: Sys, M: Mapper>(sys: &S, m: &M, cat: Option<Cat>, req: &Request<'_>) -> Option<&'static [u8]> {
    match *req {
        Request::Query => {
            if let Some(s) = query_cached(m, cat) {
                return Some(s);
            }
        }
        // As in [`setlocale`].
        Request::Name(n) => {
            if let Some(s) = query_cached(m, cat).filter(|&s| same_name(s, n) || same_name(s, locale::reported(n))) {
                return Some(s);
            }
        }
        Request::Environment(_) => {}
    }
    setlocale_locked(sys, m, cat, req)
}

/// [`setlocale`] when the query cache did not answer, under [`LOCK`]; also called directly for a
/// [`Request::Environment`], which the cache never answers. A caller that calls this itself puts
/// its stack buffers right below its own frame, where they were when this was part of
/// `setlocale`: `setlocale(cat, "")` copies whole locales there and its memmove count follows
/// their alignment (+6 to +8 per call when reached through [`setlocale`]; SETLOCALE-C-ROWS).
#[inline(never)]
pub fn setlocale_locked<S: Sys, M: Mapper>(sys: &S, m: &M, cat: Option<Cat>, req: &Request<'_>) -> Option<&'static [u8]> {
    let _g = LOCK.lock(sys);
    match select_locked(m, cat, req) {
        Ok(s) => Some(s),
        Err(e) => failed(e),
    }
}

/// [`setlocale_locked`]'s work, with the cause of a failure: `ENOENT` (a locale is not
/// available) or `ENOMEM`. The caller holds [`LOCK`].
#[inline(always)]
fn select_locked<M: Mapper>(m: &M, cat: Option<Cat>, req: &Request<'_>) -> KResult<&'static [u8]> {
    let current = *global(m);
    let one = [cat.unwrap_or(Cat::Ctype)];
    let cats: &[Cat] = if cat.is_some() { &one } else { &Cat::ALL };
    let src = Files::new(m);
    let next = match *req {
        Request::Query => current,
        Request::Name(n) => {
            let names = match (cat, name::parse_composite(n)) {
                (None, Some(all)) => all,
                _ => [n; 12],
            };
            let Some(l) = replace_changed(&src, &current, cats, &names) else { return Err(src.missing()) };
            l
        }
        Request::Environment(getenv) => {
            // `env_name` for the categories asked, with `LC_ALL` and `LANG` each looked up once
            // (SETLOCALE-START: three environment scans per category before).
            let nonempty = |k: usize| getenv(k).filter(|v| !v.is_empty());
            let all = nonempty(ENV_LC_ALL);
            let mut lang: Option<Option<&'static [u8]>> = None;
            let mut names: [&[u8]; 12] = [b"C"; 12];
            for &c in cats {
                let n = match all.or_else(|| nonempty(env_key(c))) {
                    Some(n) => n,
                    None => lang.get_or_insert_with(|| nonempty(ENV_LANG)).unwrap_or(b"C"),
                };
                *names.get_mut(c.index()).ok_or(Errno::ENOENT)? = n;
            }
            let Some(l) = replace_changed(&src, &current, cats, &names) else { return Err(src.missing()) };
            l
        }
    };
    if next != current {
        GLOBAL.store(intern_locked(m, next)?, Release);
    } else if let Some(s) = query_cached(m, cat) {
        return Ok(s);
    }
    let (slot, s) = match cat {
        // Interned for its NUL: built-in names are plain literals.
        Some(c) => intern_name_locked(m, next.name(c))?,
        None => {
            let mut buf = [0u8; 12 * (name::MAX_NAME + 20)];
            let len = name::composite(next.names(), &mut buf).ok_or(Errno::ENOENT)?;
            intern_name_locked(m, buf.get(..len).ok_or(Errno::ENOENT)?)?
        }
    };
    query_record(GLOBAL.load(Acquire), cat, slot);
    Ok(s)
}

/// `niji_locale_invalidate` (D-X.13): advance the generation, then load the global locale
/// again by its names (the files are checked, and read again where they changed). `ENOENT` when
/// a name no longer resolves, `ENOMEM` when memory ran out; the global locale is then unchanged.
pub fn invalidate_and_reload<S: Sys, M: Mapper>(sys: &S, m: &M) -> KResult<()> {
    let _g = LOCK.lock(sys);
    invalidate();
    let current = *global(m);
    let mut names: [&[u8]; 12] = [b"C"; 12];
    for c in Cat::ALL {
        *names.get_mut(c.index()).ok_or(Errno::EINVAL)? = current.name(c);
    }
    let src = Files::new(m);
    let next = replace(&src, Locale::C, &Cat::ALL, &names).ok_or_else(|| src.missing())?;
    if next != current {
        GLOBAL.store(intern_locked(m, next)?, Release);
    }
    Ok(())
}

/// `newlocale`: `base` with the categories `cats` taken from the locale `name` (a composite
/// name when `cats` is every category). The new locale's handle, or `ENOENT` (not available) or
/// `ENOMEM`.
pub fn newlocale<S: Sys, M: Mapper>(sys: &S, m: &M, cats: &[Cat], name: &[u8], base: Locale) -> KResult<usize> {
    let _g = LOCK.lock(sys);
    let names = match name::parse_composite(name) {
        Some(all) if cats.len() == Cat::ALL.len() => all,
        _ => [name; 12],
    };
    let src = Files::new(m);
    let l = replace(&src, base, cats, &names).ok_or_else(|| src.missing())?;
    intern_locked(m, l)
}

/// `newlocale(mask, "", base)`: `base` with each category in `cats` taken from the locale the
/// environment names for it ([`env_name`], as `setlocale(cat, "")` reads it). The new locale's
/// handle, or `ENOENT` when a name does not resolve, `ENOMEM` when memory ran out.
pub fn newlocale_env<S: Sys, M: Mapper>(sys: &S, m: &M, cats: &[Cat], getenv: &dyn Fn(&[u8]) -> Option<&'static [u8]>, base: Locale) -> KResult<usize> {
    let mut names: [&[u8]; 12] = [b"C"; 12];
    for &c in cats {
        *names.get_mut(c.index()).ok_or(Errno::EINVAL)? = env_name(c, getenv);
    }
    let _g = LOCK.lock(sys);
    let src = Files::new(m);
    let l = replace(&src, base, cats, &names).ok_or_else(|| src.missing())?;
    intern_locked(m, l)
}
