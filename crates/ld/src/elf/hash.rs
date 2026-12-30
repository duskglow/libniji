//! SysV (`DT_HASH`) and GNU (`DT_GNU_HASH`) symbol hash tables.

use super::{ElfError, Rd, Table};

/// The SysV hash table: `nbucket` buckets and `nchain` chain words, one per dynamic symbol.
#[derive(Clone, Copy, Debug)]
pub struct SysvHash<'a> {
    pub(super) rd: Rd<'a>,
    pub(super) nbucket: u32,
    pub(super) nchain: u32,
    /// [`GnuHash`]'s `mark`, for a SysV table (a `u8` for the same reason).
    pub(super) mark: u8,
}

impl<'a> SysvHash<'a> {
    /// Sets the mark to `on` ([`GnuHash::set_mark`]).
    pub(crate) fn set_mark(&mut self, on: bool) {
        self.mark = u8::from(on);
    }

    /// The mark ([`GnuHash::mark`]).
    #[must_use]
    pub(crate) fn mark(&self) -> bool {
        self.mark != 0
    }

    /// The number of buckets.
    #[must_use]
    pub fn nbucket(&self) -> u32 {
        self.nbucket
    }

    /// The number of chain words, which is the number of dynamic symbols.
    #[must_use]
    pub fn nchain(&self) -> u32 {
        self.nchain
    }

    fn word(&self, i: u64) -> Option<u32> {
        self.rd.u32(usize::try_from(i.checked_mul(4)?.checked_add(8)?).ok()?)
    }

    /// Bucket `i` (`None` past `nbucket`).
    #[must_use]
    pub fn bucket(&self, i: u32) -> Option<u32> {
        if i < self.nbucket { self.word(u64::from(i)) } else { None }
    }

    /// The symbol indices of the chain for hash value `hash` (bucket `hash % nbucket`), in chain order.
    /// The iterator yields one error and then stops; a table without buckets yields nothing.
    #[must_use]
    pub fn chain(&self, hash: u32) -> SysvChain<'a> {
        let start = hash.checked_rem(self.nbucket).and_then(|b| self.bucket(b)).unwrap_or(0);
        SysvChain { h: *self, next: start, steps: 0, done: false }
    }
}

/// The symbol indices of one SysV hash chain.
#[derive(Clone, Debug)]
pub struct SysvChain<'a> {
    h: SysvHash<'a>,
    next: u32,
    steps: u32,
    done: bool,
}

impl Iterator for SysvChain<'_> {
    type Item = Result<u32, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.next == 0 {
            return None;
        }
        let i = self.next;
        let r = if i >= self.h.nchain {
            Err(ElfError::HashIndex(Table::SysvHash, i))
        } else if self.steps >= self.h.nchain {
            Err(ElfError::HashChainLoop(i))
        } else {
            self.steps = self.steps.saturating_add(1);
            match self.h.word(u64::from(self.h.nbucket).saturating_add(u64::from(i))) {
                Some(n) => {
                    self.next = n;
                    Ok(i)
                }
                None => Err(ElfError::HashIndex(Table::SysvHash, i)),
            }
        };
        self.done = r.is_err();
        Some(r)
    }
}

/// The GNU hash table. Symbols below `symoffset` are not hashed; the chain word of symbol `i`
/// (`i >= symoffset`) is its hash with bit 0 replaced by "last in chain".
#[derive(Clone, Copy, Debug)]
pub struct GnuHash<'a> {
    /// The Bloom words, the buckets, then the chain words to the end of the mapped bytes. The slice
    /// and its byte order are kept apart (not an `Rd`), so they pack with the counts below and the
    /// lookup view keeps its size with its version tables ([`super::Versions`]).
    pub(super) tab: &'a [u8],
    pub(super) be: bool,
    /// The number of Bloom words (at least 1).
    pub(super) bloom_size: u32,
    /// Byte offset of the chain in `tab` (past the Bloom words and the buckets).
    pub(super) chain_at: u32,
    pub(super) nbuckets: u32,
    pub(super) symoffset: u32,
    pub(super) bloom_shift: u32,
    /// One bit the user of the table keeps with it (the lookup view's "the program has canonical
    /// PLT entries", `symbols::Object::mark_program`); false as read. It sits in the struct's tail
    /// padding, so the table and every view that holds one keep their size. A `u8` (0 or 1), not a
    /// `bool`: a `bool` has invalid values the compiler would take for the discriminant of an enum
    /// holding the table (`symbols::Hash`), moving it off the byte it uses without the mark and
    /// changing the symbol walk's code.
    pub(super) mark: u8,
    /// Set (1) once `symbols::Object::build` has validated every table its quick walk reads
    /// at map time; 0 as read. Also in the tail padding: no view grows.
    pub(super) quick: u8,
}

/// One entry of a GNU hash chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnuEntry {
    /// The symbol index.
    pub sym: u32,
    /// The chain word: the symbol's hash, bit 0 set on the chain's last entry.
    pub hash: u32,
}

impl<'a> GnuHash<'a> {
    pub(crate) fn set_mark(&mut self, on: bool) {
        self.mark = u8::from(on);
    }

    /// The mark: false as read, else what [`GnuHash::set_mark`] set.
    #[must_use]
    pub(crate) fn mark(&self) -> bool {
        self.mark != 0
    }

    /// Records whether the tables of the view holding this table passed `symbols::Object::build`'s
    /// validation for the quick walk.
    // TIER(symbols::Object::quick_lookup): records whether GNU hash tables passed validation.
    pub(crate) fn set_quick(&mut self, on: bool) {
        self.quick = u8::from(on);
    }

    /// Whether [`GnuHash::set_quick`] recorded a validated view.
    #[must_use]
    #[inline]
    // TIER(symbols::Object::quick_lookup): reports whether GNU hash tables passed validation.
    pub(crate) fn quick(&self) -> bool {
        self.quick != 0
    }

    /// The table's bytes from the first Bloom word (the Bloom words, the buckets, then the chain words
    /// to the end of the mapped bytes) and the chain's byte offset in them, for the validated walk.
    #[must_use]
    #[inline]
    pub(crate) fn raw(&self) -> (&'a [u8], u32) {
        (self.tab, self.chain_at)
    }

    /// Whether the table's words are big-endian.
    #[must_use]
    pub(crate) fn big_endian(&self) -> bool {
        self.be
    }

    /// The number of buckets.
    #[must_use]
    pub fn nbuckets(&self) -> u32 {
        self.nbuckets
    }

    /// The index of the first hashed symbol.
    #[must_use]
    pub fn symoffset(&self) -> u32 {
        self.symoffset
    }

    /// The number of 64-bit Bloom words (at least 1).
    #[must_use]
    pub fn bloom_size(&self) -> usize {
        usize::try_from(self.bloom_size).unwrap_or(0)
    }

    /// The second Bloom shift (below 64).
    #[must_use]
    pub fn bloom_shift(&self) -> u32 {
        self.bloom_shift
    }

    /// Bloom word `i` (`None` past the last).
    #[must_use]
    pub fn bloom_word(&self, i: usize) -> Option<u64> {
        if i >= self.bloom_size() {
            return None;
        }
        self.rd().u64(i.checked_mul(8)?)
    }

    fn rd(&self) -> Rd<'a> {
        Rd { b: self.tab, be: self.be }
    }

    /// Bucket `i`: the first symbol of its chain, 0 for an empty bucket (`None` past `nbuckets`).
    #[must_use]
    pub fn bucket(&self, i: u32) -> Option<u32> {
        if i >= self.nbuckets {
            return None;
        }
        let at = usize::try_from(i).ok()?.checked_mul(4)?.checked_add(self.bloom_size().checked_mul(8)?)?;
        self.rd().u32(at)
    }

    fn chain_word(&self, sym: u32) -> Result<u32, ElfError> {
        let bad = ElfError::HashIndex(Table::GnuHash, sym);
        let rel = sym.checked_sub(self.symoffset).ok_or(bad)?;
        let at = usize::try_from(rel).map_err(|_| bad)?.checked_mul(4).and_then(|r| r.checked_add(usize::try_from(self.chain_at).ok()?)).ok_or(bad)?;
        self.rd().u32(at).ok_or(bad)
    }

    /// The chain for hash value `hash` (bucket `hash % nbuckets`), in order. The iterator yields one
    /// error and then stops; an empty bucket or a table without buckets yields nothing.
    #[must_use]
    pub fn chain(&self, hash: u32) -> GnuChain<'a> {
        let start = hash.checked_rem(self.nbuckets).and_then(|b| self.bucket(b)).unwrap_or(0);
        GnuChain { h: *self, next: start, done: start == 0 }
    }

    /// The Bloom test of a lookup of the name hashing to `hash` ([`GnuHash::bloom`]), with its error.
    /// A lookup in a GNU table looks at nothing when the Bloom word rejects the hash, else at each
    /// entry of its chain whose hash matches (bit 0 aside), in order ([`GnuHash::chain_candidates`]:
    /// the entries of [`GnuHash::chain`] filtered by hash). Keeping the two halves separate lets the
    /// scope walk test the Bloom word before entering an object (avoiding a call on rejection) while
    /// keeping a single chain-walk implementation.
    ///
    /// # Errors
    ///
    /// [`ElfError::BadHashHeader`] for a Bloom word past the table.
    #[inline(always)]
    pub(crate) fn bloom_checked(&self, hash: u32) -> Result<bool, ElfError> {
        self.bloom(hash).ok_or(ElfError::BadHashHeader(Table::GnuHash))
    }

    /// The Bloom test of a lookup of the name hashing to `hash`: `Some(false)` when the Bloom word
    /// rejects the hash (no symbol of the table has it), `Some(true)` when it passes, `None` when the
    /// word cannot be read (a header past the table: [`GnuHash::bloom_checked`]'s error).
    #[inline(always)]
    #[must_use]
    pub(crate) fn bloom(&self, hash: u32) -> Option<bool> {
        let wi = usize::try_from(hash.wrapping_shr(6)).ok().and_then(|w| w.checked_rem(self.bloom_size())).unwrap_or(0);
        let word = self.bloom_word(wi)?;
        let second = u64::from(hash).checked_shr(self.bloom_shift).unwrap_or(0) & 63;
        let mask = 1u64.wrapping_shl(hash & 63) | 1u64.wrapping_shl(u32::try_from(second).unwrap_or(0));
        Some(word & mask == mask)
    }

    /// The chain walk after a [`GnuHash::bloom`] test that passed: the chain's entries whose hash
    /// matches, in order, given to `f` until it answers true. One loop over the chain's bytes,
    /// without iterator state overhead.
    ///
    /// # Errors
    ///
    /// A chain word past the mapped bytes ([`ElfError::HashIndex`]), and the first error of `f`.
    #[inline]
    pub(crate) fn chain_candidates<E: From<ElfError>>(&self, hash: u32, mut f: impl FnMut(u32) -> Result<bool, E>) -> Result<(), E> {
        let mut sym = hash.checked_rem(self.nbuckets).and_then(|b| self.bucket(b)).unwrap_or(0);
        if sym == 0 {
            return Ok(());
        }
        let chain = usize::try_from(self.chain_at).ok().and_then(|c| self.tab.get(c..)).unwrap_or(&[]);
        let Some(rel) = sym.checked_sub(self.symoffset) else { return Err(ElfError::HashIndex(Table::GnuHash, sym).into()) };
        let mut at = usize::try_from(rel).ok().and_then(|r| r.checked_mul(4)).ok_or(ElfError::HashIndex(Table::GnuHash, sym))?;
        loop {
            let Some(w) = chain.get(at..).and_then(<[u8]>::first_chunk::<4>) else { return Err(ElfError::HashIndex(Table::GnuHash, sym).into()) };
            let word = if self.be { u32::from_be_bytes(*w) } else { u32::from_le_bytes(*w) };
            let last = word & 1 == 1;
            if !last && sym == u32::MAX {
                return Err(ElfError::HashIndex(Table::GnuHash, sym).into());
            }
            if (word | 1) == (hash | 1) && f(sym)? {
                return Ok(());
            }
            if last {
                return Ok(());
            }
            sym = sym.wrapping_add(1);
            at = at.checked_add(4).ok_or(ElfError::HashIndex(Table::GnuHash, sym))?;
        }
    }

    /// The number of dynamic symbols the table covers: one past the end of the chain that starts at
    /// the highest bucket, or `symoffset` when every bucket is empty.
    ///
    /// # Errors
    ///
    /// [`ElfError::HashIndex`] for a bucket below `symoffset` or a chain that runs past the mapped bytes.
    pub fn symbol_count(&self) -> Result<u32, ElfError> {
        if let Some(n) = self.symbol_count_last_bucket() {
            return Ok(n);
        }
        self.symbol_count_scan()
    }

    /// [`GnuHash::symbol_count`] when the last non-empty bucket is the highest, as linkers lay the
    /// chains out in bucket order (avoiding a full min/max bucket scan). Its chain is
    /// walked first; then one branch-free pass checks every bucket is empty or inside
    /// [`symoffset`, count): then no bucket is higher than the candidate's chain end, so the highest
    /// bucket's chain ends at the same word and the answer is the scan's. `None` for anything else
    /// (big-endian, a candidate below `symoffset`, a chain error, a bucket outside the range): the scan
    /// answers, errors included, as before.
    fn symbol_count_last_bucket(&self) -> Option<u32> {
        let b = self.bucket_bytes().filter(|_| !self.be)?;
        let top = b.rchunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap_or_default())).find(|&v| v != 0);
        let Some(top) = top else { return Some(self.symoffset) };
        if top < self.symoffset {
            return None;
        }
        let mut last = top;
        for e in (GnuChain { h: *self, next: top, done: false }) {
            last = e.ok()?.sym;
        }
        let count = last.checked_add(1)?;
        buckets_inside(b, self.symoffset, count).then_some(count)
    }

    /// [`GnuHash::symbol_count`] by the highest bucket over all of them.
    fn symbol_count_scan(&self) -> Result<u32, ElfError> {
        // The buckets as one slice, scanned in one branch-free pass for the highest bucket and the
        // lowest non-empty one (avoiding per-bucket range checks). A bucket below
        // `symoffset` is found again by the checked walk, which names the first one in order.
        let top = match self.bucket_bytes() {
            Some(b) if self.be => bucket_range::<true>(b, self.symoffset),
            Some(b) => bucket_range::<false>(b, self.symoffset),
            None => None,
        };
        let top = match top {
            Some(top) => top,
            None => self.bucket_top_checked()?,
        };
        if top == 0 {
            return Ok(self.symoffset);
        }
        let mut last = top;
        for e in (GnuChain { h: *self, next: top, done: false }) {
            last = e?.sym;
        }
        last.checked_add(1).ok_or(ElfError::HashIndex(Table::GnuHash, last))
    }

    /// The bucket words' bytes (`nbuckets` 4-byte words past the Bloom words); `None` when they do
    /// not fit `tab` (never for a table [`super::Dynamic::gnu_hash`] made).
    fn bucket_bytes(&self) -> Option<&'a [u8]> {
        let start = self.bloom_size().checked_mul(8)?;
        let len = usize::try_from(self.nbuckets).ok()?.checked_mul(4)?;
        self.tab.get(start..start.checked_add(len)?)
    }

    /// The highest bucket, bucket by bucket: the first bucket below `symoffset` (not empty) is
    /// [`ElfError::HashIndex`].
    #[cold]
    #[inline(never)]
    fn bucket_top_checked(&self) -> Result<u32, ElfError> {
        let mut top = 0u32;
        for i in 0..self.nbuckets {
            let b = self.bucket(i).ok_or(ElfError::HashIndex(Table::GnuHash, i))?;
            if b != 0 && b < self.symoffset {
                return Err(ElfError::HashIndex(Table::GnuHash, b));
            }
            top = top.max(b);
        }
        Ok(top)
    }
}

/// Whether every little-endian bucket word in `b` is 0 (empty) or inside [`symoffset`, `count`)
/// (`count` above `symoffset`). No branch per bucket: two compares OR-ed into one flag.
fn buckets_inside(b: &[u8], symoffset: u32, count: u32) -> bool {
    let span = count.wrapping_sub(symoffset);
    let mut out = 0u32;
    for w in b.as_chunks::<4>().0.iter() {
        let v = u32::from_le_bytes(*w);
        out |= u32::from(v != 0) & u32::from(v.wrapping_sub(symoffset) >= span);
    }
    out == 0
}

/// The highest of the bucket words in `b` (byte order `BE`), or `None` when a non-empty bucket lies
/// below `symoffset` (the caller's checked walk then names it). One pass with no branch per bucket:
/// the highest word, and the lowest non-empty one (an empty bucket, 0, wraps to the largest value
/// when one is subtracted, so it never is the lowest).
fn bucket_range<const BE: bool>(b: &[u8], symoffset: u32) -> Option<u32> {
    let (mut top, mut low) = (0u32, u32::MAX);
    for w in b.as_chunks::<4>().0.iter() {
        let w: [u8; 4] = *w;
        let v = if BE { u32::from_be_bytes(w) } else { u32::from_le_bytes(w) };
        top = top.max(v);
        low = low.min(v.wrapping_sub(1));
    }
    // `low` is (lowest non-empty bucket) - 1, or u32::MAX when every bucket is empty; a non-empty
    // bucket below `symoffset` is one with `low < symoffset - 1`.
    (low >= symoffset.saturating_sub(1)).then_some(top)
}

/// The entries of one GNU hash chain.
#[derive(Clone, Debug)]
pub struct GnuChain<'a> {
    h: GnuHash<'a>,
    next: u32,
    done: bool,
}

impl Iterator for GnuChain<'_> {
    type Item = Result<GnuEntry, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let sym = self.next;
        let r = self.h.chain_word(sym).and_then(|hash| {
            if hash & 1 == 1 {
                self.done = true;
            } else {
                self.next = sym.checked_add(1).ok_or(ElfError::HashIndex(Table::GnuHash, sym))?;
            }
            Ok(GnuEntry { sym, hash })
        });
        if r.is_err() {
            self.done = true;
        }
        Some(r)
    }
}
