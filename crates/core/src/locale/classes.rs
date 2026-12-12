//! The class-word table of an `LC_CTYPE` (D-5.9, D-5.10): stage 1 by block (`c >> 8`), a
//! 256-word leaf by `c & 255`, every word the `Class` (`_IS*`) bits of one code point.
//!
//! One type serves every locale, so that the wide class tests read one shape (D-5.11: a thread
//! block holds the active table's address). Every table starts at 0 (unresolved) in every block,
//! so that it is all zero bytes in `.bss` and start-up neither reads nor writes it ([`Mode`]). A
//! built-in locale's block is resolved at its first miss by one store from its generated stage 1
//! (the `cargo xtask unicode-gen` tables, D-5.9). A compiled locale's: the first [`RESOLVE_AFTER`] tests in a block walk the file's
//! table of the class asked, and the next one works out the block's 256 words from the file's
//! class tables and publishes its leaf, one of the built-in leaves when they are equal (every
//! block of `en_US.UTF-8`), else a leaf of the shared [`POOL`]. Building every block when a
//! locale is loaded cost 160-270 ms per locale (WCTYPE-RETHINK), and building one at its first
//! test about 158,000 instructions (WCTYPE-TRIE-FILE-8), so nothing is built before a block is
//! used often.

use super::ctype::Wide;
use crate::ctype::{Class, STANDARD_MASKS, is_w_file, w_classes_file};
use crate::mem::Permanent;
use crate::unicode::class_words::{self, LEAVES, STAGE1_LEN};
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

/// A stage-1 value: 0 = not resolved yet; `1..=LEAVES.len()`: built-in leaf `v - 1`;
/// `POOL_BASE + k`: [`POOL`] leaf `k`; [`WALK`]: no leaf (every test walks the file's tables).
/// The values fit in 16 bits; a stage-1 cell is 32 bits wide because a 16-bit atomic load
/// left the compiler a separate zero extension before the leaf index on every test (one
/// instruction per call), where a 32-bit load extends for free (WCTYPE-TRIE-FILE-2).
const POOL_BASE: u32 = 0x8000;

/// The stage-1 value of a block whose leaf did not fit in [`POOL`].
const WALK: u32 = 0xffff;

/// Stage-1 values from `COUNT_BASE` on: a compiled locale's block not resolved yet that has
/// missed `v - COUNT_BASE` times (0 is the same with no miss). Like 0 they name no leaf (past
/// [`LEAVES`] and past [`POOL`]), so [`ClassTable::hit`] reads them as a miss with no extra test.
const COUNT_BASE: u32 = 0x1_0000;

/// The miss of a compiled locale's block that resolves it; the misses before walk the file's
/// tables for the one class asked. Resolving a block works out its 256 words from the file's
/// tables, which costs as much as several thousand single-class walks
/// (WCTYPE-TRIE-FILE-8), so a short program that asks a handful of wide class questions never
/// pays it, and a long one pays it once per block it keeps using.
const RESOLVE_AFTER: u32 = 64;

/// How many leaves the shared pool holds (128 KiB of `.bss`, touched only by a process that
/// resolves a block no built-in leaf matches). Static, not made at first use: untouched `.bss`
/// costs address space only, and a shared pool made later would need an address-to-reference
/// primitive outside this crate (D-X.249).
const POOL_LEAVES: usize = 256;

/// How many compiled `LC_CTYPE` views get a table (later ones walk the file's tables).
const FILE_SLOTS: usize = 16;

/// What a missing block does, worked out on the miss from the table's address
/// ([`ClassTable::mode`]), never stored: every static table is all zero bytes, so all of them
/// (the built-in locales' and the walking table, 17 KiB each) stay in `.bss` and
/// nothing reads or writes them at start-up. A table with a non-zero byte goes to `.data`
/// whole: the slots with a stored mode (278 KiB) gave a static program one more loadable
/// segment and its start-up one more program header to walk, and the built-in tables'
/// complete stage 1 (52 KiB with the walking table's mode) kept that segment and put the
/// `"C"` table's head on two written start-up data pages (WCTYPE-TRIE-FILE-9, -10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A compiled locale: a block is resolved at its miss number `after` + 1 (earlier misses
    /// walk the file's tables), to an equal built-in leaf when `share` and there is one.
    File { share: bool, after: u32 },
    /// A built-in locale: a block is resolved at its first miss, from its generated stage 1
    /// (one store; the leaves are the generated [`LEAVES`]).
    Builtin(&'static [u8; STAGE1_LEN]),
    /// A compiled locale left without a table: never written, every test walks.
    Walk,
}

/// A two-stage class-word table (see the module documentation).
#[derive(Debug)]
pub struct ClassTable {
    stage1: [AtomicU32; STAGE1_LEN],
    /// Tests: a mode in place of the one the address gives (a table outside the statics).
    #[cfg(test)]
    test_mode: Option<Mode>,
}

/// The leaves shared by every compiled locale's table: a leaf is a pure function of its 256
/// words, so two locales with the same block use one leaf. A leaf is written whole before its
/// `ready` flag (Release) and before any stage 1 names it (Release).
#[derive(Debug)]
struct Pool {
    leaves: [[AtomicU16; 256]; POOL_LEAVES],
    ready: [AtomicBool; POOL_LEAVES],
    next: AtomicUsize,
}

static POOL: Pool = Pool {
    leaves: [const { [const { AtomicU16::new(0) }; 256] }; POOL_LEAVES],
    ready: [const { AtomicBool::new(false) }; POOL_LEAVES],
    next: AtomicUsize::new(0),
};

/// The `"C"` locale's table (filled a block at a time on first use, [`Mode::Builtin`]).
pub static C_TABLE: ClassTable = ClassTable::new();

/// The built-in `C.UTF-8` locale's table (as [`C_TABLE`]).
pub static C_UTF8_TABLE: ClassTable = ClassTable::new();

/// How many compiled views have taken a table ([`ClassTable::for_file`]); past [`FILE_SLOTS`]
/// a view walks. A compiled view's table is made when the view is built, in the permanent
/// memory the view's own tables live in (BSS-BY-FIRST-USE): the 16 tables were 272 KiB of
/// `.bss` in every process, static or dynamic, used only by a process that loads compiled
/// locales.
static FILE_NEXT: AtomicUsize = AtomicUsize::new(0);

/// The table of a compiled view that found no free slot.
static WALK_TABLE: ClassTable = ClassTable::new();

impl ClassTable {
    const fn new() -> ClassTable {
        ClassTable {
            stage1: [const { AtomicU32::new(0) }; STAGE1_LEN],
            #[cfg(test)]
            test_mode: None,
        }
    }

    /// What this table's missing blocks do (see [`Mode`]): the built-in tables and the walking
    /// table by their address, every other table (the slots) a compiled locale's, sharing
    /// built-in leaves and resolving at miss [`RESOLVE_AFTER`] + 1. Read on a miss only.
    #[inline(always)]
    fn mode(&self) -> Mode {
        #[cfg(test)]
        if let Some(m) = self.test_mode {
            return m;
        }
        if core::ptr::eq(self, &C_TABLE) {
            Mode::Builtin(&class_words::C_STAGE1)
        } else if core::ptr::eq(self, &C_UTF8_TABLE) {
            Mode::Builtin(&class_words::C_UTF8_STAGE1)
        } else if core::ptr::eq(self, &WALK_TABLE) {
            Mode::Walk
        } else {
            Mode::File { share: true, after: RESOLVE_AFTER }
        }
    }

    /// A table outside the statics with the mode `m` (tests).
    #[cfg(test)]
    fn with_mode_for_test(m: Mode) -> ClassTable {
        let mut t = ClassTable::new();
        t.test_mode = Some(m);
        t
    }

    /// A built-in table outside the statics, filled at first use as [`C_TABLE`] (tests: `utf8`
    /// picks `C.UTF-8`'s stage 1).
    #[cfg(test)]
    pub(crate) fn builtin_for_test(utf8: bool) -> ClassTable {
        ClassTable::with_mode_for_test(Mode::Builtin(if utf8 { &class_words::C_UTF8_STAGE1 } else { &class_words::C_STAGE1 }))
    }

    /// The miss of a built-in table: `c`'s block is resolved now, from the generated stage 1
    /// (leaf `i` stored as `i + 1`), and `c`'s word answered. Every thread that misses the block
    /// stores the same value and the leaves are immutable statics, so the store publishes
    /// nothing (Relaxed). Above U+10FFFF nothing has a class.
    #[cold]
    fn resolve_builtin(&self, c: u32, s1: &[u8; STAGE1_LEN]) -> u16 {
        let block = usize::try_from(c >> 8).unwrap_or(usize::MAX);
        let (Some(slot), Some(&i)) = (self.stage1.get(block), s1.get(block)) else { return 0 };
        slot.store(u32::from(i).wrapping_add(1), Relaxed);
        LEAVES.get(usize::from(i)).and_then(|l| l.get(usize::try_from(c & 0xff).unwrap_or(0))).copied().unwrap_or(0)
    }

    /// A table for a newly built compiled view, kept in `perm` for the rest of the process: one
    /// of the first [`FILE_SLOTS`] views gets a fresh table (every block unresolved), a later
    /// view or one whose table cannot be allocated gets the walking table (every test walks the
    /// file's tables: slower, never wrong).
    pub fn for_file(perm: &impl Permanent) -> &'static ClassTable {
        // A view without a slot never comes back here, so the counter grows by one per view.
        ClassTable::for_view(FILE_NEXT.fetch_add(1, Relaxed), perm)
    }

    /// The table of the `k`th compiled view (see [`ClassTable::for_file`]).
    fn for_view(k: usize, perm: &impl Permanent) -> &'static ClassTable {
        if k >= FILE_SLOTS {
            return &WALK_TABLE;
        }
        ClassTable::make_view_table(perm)
    }

    /// A fresh compiled-view table in permanent memory, else the walking table. Out of line and
    /// cold: the table is built by value (about 17 KiB), so only a view that gets one enters
    /// this frame and its stack probe; a process that makes no compiled view never touches it.
    #[cold]
    #[inline(never)]
    fn make_view_table(perm: &impl Permanent) -> &'static ClassTable {
        match perm.value(ClassTable::new()) {
            Ok(t) => t,
            Err(_) => &WALK_TABLE,
        }
    }

    /// [`ClassTable::for_view`] (tests).
    #[cfg(test)]
    pub(crate) fn for_view_for_test(k: usize, perm: &impl Permanent) -> &'static ClassTable {
        ClassTable::for_view(k, perm)
    }

    /// The compiled-view table count past which views walk (tests).
    #[cfg(test)]
    pub(crate) const FILE_SLOTS_FOR_TEST: usize = FILE_SLOTS;

    /// Whether this is the walking table (tests).
    #[cfg(test)]
    pub(crate) fn is_walk_for_test(&self) -> bool {
        core::ptr::eq(self, &WALK_TABLE)
    }

    /// Whether this table resolves blocks as a compiled locale's (tests).
    #[cfg(test)]
    pub(crate) fn is_file_for_test(&self) -> bool {
        matches!(self.mode(), Mode::File { share: true, after: RESOLVE_AFTER })
    }

    /// A fresh compiled-locale table outside the slots that resolves a block at its first miss
    /// (tests: `share` false sends every block to the pool).
    #[cfg(test)]
    pub(crate) fn file_for_test(share: bool) -> ClassTable {
        ClassTable::with_mode_for_test(Mode::File { share, after: 0 })
    }

    /// A fresh compiled-locale table outside the slots that resolves a block at its miss
    /// number `after` + 1, as the slots' tables do at [`RESOLVE_AFTER`] (tests).
    #[cfg(test)]
    pub(crate) fn file_after_for_test(after: u32) -> ClassTable {
        ClassTable::with_mode_for_test(Mode::File { share: true, after })
    }

    /// The miss count after which the slots' tables resolve a block (tests).
    #[cfg(test)]
    pub(crate) const RESOLVE_AFTER_FOR_TEST: u32 = RESOLVE_AFTER;

    /// The class word of `c` when its block is resolved: one stage-1 load and one leaf load.
    /// `None`: not resolved yet, no leaf ([`WALK`]), or `c` above U+10FFFF; [`ClassTable::word`]
    /// then answers.
    #[inline(always)]
    pub fn hit(&self, c: u32) -> Option<u16> {
        let (v, low) = self.stage1_of(c)?;
        match LEAVES.get(leaf_index(v)) {
            Some(l) => l.get(low).copied(),
            None => pool_word(v, low),
        }
    }

    /// Whether `c`'s class word has a bit of `mask`, as the C `int`, when its block is
    /// resolved: [`ClassTable::hit`] with the mask test.
    ///
    /// The test is made in each leaf's arm, not on a merged word: on a word merged from the two
    /// arms the compiler zero-extended again before a test of bit 15 (`iswgraph`, one
    /// instruction per call; WCTYPE-TRIE-FILE-2).
    #[inline(always)]
    pub fn test(&self, c: u32, mask: u16) -> Option<i32> {
        let (v, low) = self.stage1_of(c)?;
        match LEAVES.get(leaf_index(v)) {
            Some(l) => l.get(low).map(|w| i32::from(w & mask != 0)),
            None => pool_word(v, low).map(|w| i32::from(w & mask != 0)),
        }
    }

    /// `c`'s stage-1 value and its index in the leaf; `None` above U+10FFFF.
    #[inline(always)]
    fn stage1_of(&self, c: u32) -> Option<(u32, usize)> {
        let block = usize::try_from(c >> 8).unwrap_or(usize::MAX);
        // Acquire: a pool leaf named here was written before the name (`resolve`, Release).
        let v = self.stage1.get(block)?.load(Acquire);
        Some((v, usize::try_from(c & 0xff).unwrap_or(0)))
    }

    /// The class word of `c` (the standard classes only), `w` being this table's locale's wide
    /// tables (unused by a built-in table): [`ClassTable::hit`], else the block is resolved
    /// now, or the file's tables are walked.
    #[inline(never)]
    pub fn word(&self, c: u32, w: Option<&Wide>) -> u16 {
        if let Some(v) = self.hit(c) {
            return v;
        }
        match (self.mode(), w) {
            (Mode::File { share, after }, Some(w)) if self.due(c, after) => self.resolve(c, w, share),
            (Mode::Builtin(s1), _) => self.resolve_builtin(c, s1),
            (_, Some(w)) => w_classes_file(c, w).0,
            (_, None) => 0,
        }
    }

    /// Whether `c` has a class of `mask`, as the C `int`, after [`ClassTable::test`] missed:
    /// the block's resolution when this miss is due to resolve it, else one walk of the file's
    /// table for each class asked (one for every `isw*`), as a locale without a table answers.
    #[inline(never)]
    pub fn test_miss(&self, c: u32, mask: Class, w: Option<&Wide>) -> i32 {
        match (self.mode(), w) {
            (Mode::File { share, after }, Some(w)) if self.due(c, after) => i32::from(self.resolve(c, w, share) & mask.0 != 0),
            (Mode::Builtin(s1), _) => i32::from(self.resolve_builtin(c, s1) & mask.0 != 0),
            (_, Some(w)) => i32::from(is_w_file(c, mask, w)),
            (_, None) => 0,
        }
    }

    /// Whether this miss in `c`'s block resolves it: an unresolved block's miss number
    /// `after` + 1 does; an earlier miss is counted in the block's stage-1 value instead. A
    /// resolved block (another thread's resolution, or [`WALK`]) and `c` above U+10FFFF never
    /// resolve here.
    #[inline]
    fn due(&self, c: u32, after: u32) -> bool {
        let Some(slot) = self.stage1.get(usize::try_from(c >> 8).unwrap_or(usize::MAX)) else { return false };
        let v = slot.load(Relaxed);
        let Some(n) = misses(v) else { return false };
        if n >= after {
            return true;
        }
        // Relaxed: the count only paces the resolution and publishes nothing. A count lost to a
        // racing miss costs one more walk; the exchange never replaces a resolved value.
        let _ = slot.compare_exchange(v, COUNT_BASE.wrapping_add(n).wrapping_add(1), Relaxed, Relaxed);
        false
    }

    /// The miss of a compiled locale's table that is due ([`ClassTable::due`]): resolve `c`'s
    /// block (or walk when it has none).
    #[cold]
    fn resolve(&self, c: u32, w: &Wide, share: bool) -> u16 {
        let block = usize::try_from(c >> 8).unwrap_or(usize::MAX);
        let Some(slot) = self.stage1.get(block) else { return w_classes_file(c, w).0 };
        let mut seen = slot.load(Acquire);
        if misses(seen).is_none() {
            // Resolved without a leaf (WALK); a block another thread just published is a hit.
            return self.hit(c).unwrap_or_else(|| w_classes_file(c, w).0);
        }
        let words = block_words(c & !0xff, w);
        let builtin = if share { LEAVES.iter().position(|l| *l == words) } else { None };
        let v = match builtin {
            Some(i) => u32::try_from(i).map_or(WALK, |i| i.wrapping_add(1)),
            None => pool_add(&words),
        };
        // Release: the pool leaf's words are seen by every thread that reads `v` (Acquire).
        // A miss counted meanwhile changes the value: publish over it. A thread that lost the
        // race to another resolution keeps the winner's value: the same words either way.
        while misses(seen).is_some() {
            match slot.compare_exchange(seen, v, Release, Relaxed) {
                Ok(_) => break,
                Err(now) => seen = now,
            }
        }
        words.get(usize::try_from(c & 0xff).unwrap_or(0)).copied().unwrap_or(0)
    }

    /// A table as a compiled view without a slot has it (tests).
    #[cfg(test)]
    pub(crate) fn walk_for_test() -> ClassTable {
        ClassTable::with_mode_for_test(Mode::Walk)
    }

    /// The resolution of a miss in `c`'s block that was due, run after another thread resolved
    /// the block first: [`ClassTable::resolve`] on a block already resolved (tests; the race
    /// between [`ClassTable::due`] and the resolution, made deterministic).
    #[cfg(test)]
    pub(crate) fn resolve_late_for_test(&self, c: u32, w: &Wide, share: bool) -> u16 {
        self.resolve(c, w, share)
    }

    /// Marks `block` resolved without a leaf, as a full pool leaves it (tests).
    #[cfg(test)]
    pub(crate) fn mark_walk_for_test(&self, block: usize) {
        if let Some(s) = self.stage1.get(block) {
            s.store(WALK, Release);
        }
    }

    /// The number of blocks resolved to a built-in leaf, to a pool leaf, and to none (tests).
    #[cfg(test)]
    pub(crate) fn census(&self) -> [usize; 4] {
        let mut n = [0usize; 4];
        for s in &self.stage1 {
            let v = s.load(Acquire);
            let k = match v {
                v if misses(v).is_some() => 0,
                WALK => 3,
                v if v >= POOL_BASE => 2,
                _ => 1,
            };
            if let Some(x) = n.get_mut(k) {
                *x = x.saturating_add(1);
            }
        }
        n
    }
}

/// The word `low` of the pool leaf a stage-1 value `v` names; `None` for 0, [`WALK`] and a
/// leaf not in the pool.
#[inline(always)]
fn pool_word(v: u32, low: usize) -> Option<u16> {
    let l = POOL.leaves.get(usize::try_from(v.wrapping_sub(POOL_BASE)).unwrap_or(usize::MAX))?;
    Some(l.get(low)?.load(Relaxed))
}

/// The class words of the 256 characters from `first` (a multiple of 256) on, as
/// [`w_classes_file`] gives each: every standard class's table read 32 characters at a time
/// ([`Wide::class_bits32`]), its mask added to the word of each member. 160,000 instructions per
/// block as a walk per class and character (WCTYPE-TRIE-FILE-8).
fn block_words(first: u32, w: &Wide) -> [u16; 256] {
    let mut words = [0u16; 256];
    for &m in &STANDARD_MASKS {
        for (g, chunk) in (0u32..).step_by(32).zip(words.as_chunks_mut::<32>().0.iter_mut()) {
            let mut bits = w.class_bits32(m.trailing_zeros(), first | g);
            while bits != 0 {
                if let Some(x) = chunk.get_mut(usize::try_from(bits.trailing_zeros()).unwrap_or(32)) {
                    *x |= m;
                }
                bits &= bits.wrapping_sub(1);
            }
        }
    }
    words
}

/// The misses of a block not resolved yet whose stage-1 value is `v`; `None` for a resolved
/// block (a leaf, or [`WALK`]).
#[inline(always)]
fn misses(v: u32) -> Option<u32> {
    match v {
        0 => Some(0),
        v if v >= COUNT_BASE => Some(v.wrapping_sub(COUNT_BASE)),
        _ => None,
    }
}

/// The [`LEAVES`] index a stage-1 value `v` names (past the end for 0, a pool leaf and [`WALK`]).
#[inline(always)]
fn leaf_index(v: u32) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX).wrapping_sub(1)
}

/// The pool leaf equal to `words` (an existing one, else a new one): its stage-1 value, or
/// [`WALK`] when the pool is full.
fn pool_add(words: &[u16; 256]) -> u32 {
    let same = |k: usize| {
        POOL.ready.get(k).is_some_and(|r| r.load(Acquire))
            && POOL.leaves.get(k).is_some_and(|l| l.iter().zip(words).all(|(a, b)| a.load(Relaxed) == *b))
    };
    let named = |k: usize| u32::try_from(k).map_or(WALK, |k| POOL_BASE.wrapping_add(k));
    let filled = POOL.next.load(Acquire).min(POOL_LEAVES);
    if let Some(k) = (0..filled).find(|&k| same(k)) {
        return named(k);
    }
    // A racing thread with the same words may add a second copy: both are correct.
    let k = POOL.next.fetch_add(1, Relaxed);
    let Some(leaf) = POOL.leaves.get(k) else {
        POOL.next.store(POOL_LEAVES, Relaxed);
        return WALK;
    };
    for (a, b) in leaf.iter().zip(words) {
        a.store(*b, Relaxed);
    }
    if let Some(r) = POOL.ready.get(k) {
        r.store(true, Release);
    }
    named(k)
}
