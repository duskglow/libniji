//! The auxiliary vector (spec Appendix A.2 "Auxiliary vector entries", §1.5, ⚑ KERN).
//!
//! The kernel passes `(type, value)` pairs of 64-bit words, ended by `AT_NULL`. The same
//! encoding appears on the initial stack and in `/proc/self/auxv`. This module parses words
//! or bytes; where they come from is the caller's business.

use crate::uapi::AT_NULL;

/// A parsed auxiliary vector: the words up to (not including) the `AT_NULL` pair.
#[derive(Clone, Copy, Debug)]
pub struct Auxv<'a> {
    words: &'a [u64],
}

impl<'a> Auxv<'a> {
    /// Parse a word vector. Stops at the first `AT_NULL` type; an odd trailing word or a
    /// missing terminator is tolerated (everything up to the last whole pair is used).
    pub fn from_words(words: &'a [u64]) -> Auxv<'a> {
        let mut end = words.len() & !1;
        let mut i = 0;
        while let Some(&t) = words.get(i) {
            if t == AT_NULL {
                end = i;
                break;
            }
            i = i.saturating_add(2);
        }
        Auxv { words: words.get(..end).unwrap_or(&[]) }
    }

    /// The value for `key`, or `None` (spec D-1.5: absence is distinct from 0). If a key
    /// repeats, the first entry wins.
    pub fn get(&self, key: u64) -> Option<u64> {
        self.iter().find(|&(k, _)| k == key).map(|(_, v)| v)
    }

    /// All pairs in order.
    // `chunks_exact` kept (clippy msrv 1.95.0): `as_chunks::<2>` here cost about 97 user
    // instructions per static program start-up (cbench_startup startup_instr_c 2236 -> 2334).
    #[allow(clippy::chunks_exact_to_as_chunks)]
    pub fn iter(&self) -> impl Iterator<Item = (u64, u64)> + 'a {
        self.words.chunks_exact(2).filter_map(|p| match p {
            [k, v] => Some((*k, *v)),
            _ => None,
        })
    }

    /// Number of pairs.
    pub fn len(&self) -> usize {
        self.words.len() / 2
    }

    /// True if there are no pairs.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// Read access to an auxiliary vector by key: the value of the first entry with that key, or
/// `None` (spec D-1.5: absence is distinct from 0). [`Auxv`] scans for each key; [`AuxIndex`]
/// reads the vector once and answers each key below [`INDEXED_KEYS`] without a scan.
pub trait AuxRead {
    /// The value for `key`, or `None`; if a key repeats, the first entry wins.
    fn get(&self, key: u64) -> Option<u64>;
}

impl AuxRead for Auxv<'_> {
    fn get(&self, key: u64) -> Option<u64> {
        Auxv::get(self, key)
    }
}

/// The keys an [`AuxIndex`] answers without a scan: every type the kernel defines today is below
/// it (the largest, `AT_MINSIGSTKSZ`, is 51; ⚑ KERN, `include/uapi/linux/auxvec.h`). A larger key
/// is still answered, by a scan.
pub const INDEXED_KEYS: usize = 64;

/// An auxiliary vector read in one pass (for a reader that asks for many keys, such as the
/// loader's start): the pass finds the `AT_NULL` pair, as [`Auxv::from_words`] does, and notes
/// where each key below [`INDEXED_KEYS`] first appears. The answers are [`Auxv::get`]'s.
#[derive(Clone, Copy, Debug)]
pub struct AuxIndex<'a> {
    aux: Auxv<'a>,
    /// For each key below [`INDEXED_KEYS`], the 1-based number of its first pair, or 0 when the
    /// pass did not note it: absent, or (only when `scan_absent`) first seen past pair 255.
    at: [u8; INDEXED_KEYS],
    /// A key first appeared past the pairs `at` can number: a 0 there is answered by a scan.
    scan_absent: bool,
}

impl<'a> AuxIndex<'a> {
    /// Read a word vector once; the same vector as [`Auxv::from_words`] (the first `AT_NULL`
    /// type ends it; an odd trailing word or a missing terminator is tolerated).
    pub fn from_words(words: &'a [u64]) -> AuxIndex<'a> {
        let mut at = [0u8; INDEXED_KEYS];
        let mut scan_absent = false;
        let mut end = words.len() & !1;
        let mut i = 0usize;
        // The number the next pair gets in `at`; 0 once past pair 255.
        let mut pair = 1u8;
        while let (Some(&t), Some(_)) = (words.get(i), words.get(i | 1)) {
            if t == AT_NULL {
                end = i;
                break;
            }
            if let Some(slot) = usize::try_from(t).ok().and_then(|k| at.get_mut(k)).filter(|s| **s == 0) {
                if pair == 0 {
                    scan_absent = true;
                } else {
                    *slot = pair;
                }
            }
            if pair != 0 {
                pair = pair.checked_add(1).unwrap_or(0);
            }
            i = i.saturating_add(2);
        }
        AuxIndex { aux: Auxv { words: words.get(..end).unwrap_or(&[]) }, at, scan_absent }
    }

    /// The value for `key`, or `None` (spec D-1.5): [`Auxv::get`]'s answer.
    #[inline]
    pub fn get(&self, key: u64) -> Option<u64> {
        match usize::try_from(key).ok().and_then(|k| self.at.get(k)) {
            Some(&0) if !self.scan_absent => None,
            Some(&p) if p != 0 => self.aux.words.get(usize::from(p).wrapping_mul(2).wrapping_sub(1)).copied(),
            _ => self.aux.get(key),
        }
    }

    /// The vector itself, for a reader that takes an [`Auxv`].
    pub fn auxv(&self) -> Auxv<'a> {
        self.aux
    }
}

impl AuxRead for AuxIndex<'_> {
    #[inline]
    fn get(&self, key: u64) -> Option<u64> {
        AuxIndex::get(self, key)
    }
}

/// Decode native-endian bytes (as read from `/proc/self/auxv`) into `out`; returns the words
/// written. Trailing bytes that do not form a whole word are ignored.
pub fn words_from_bytes(bytes: &[u8], out: &mut [u64]) -> usize {
    let mut n = 0usize;
    for (slot, chunk) in out.iter_mut().zip(bytes.as_chunks::<8>().0.iter()) {
        *slot = u64::from_ne_bytes(*chunk);
        n = n.saturating_add(1);
    }
    n
}
