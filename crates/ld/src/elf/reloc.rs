//! ELF64 relocation table iterators (`DT_RELA`, `DT_JMPREL`, `DT_RELR`).

use core::marker::PhantomData;

use crate::arch::{Arch, RelocKind};

use super::{ElfError, RELA_SIZE, RELR_SIZE, Rd};

/// One RELA relocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rela {
    /// `r_offset`: the address of the field to relocate.
    pub offset: u64,
    /// The symbol index (`r_info >> 32`).
    pub sym: u32,
    /// The raw type (`r_info & 0xffff_ffff`), for diagnostics only: code matches on `kind`.
    pub r_type: u32,
    /// The type as the architecture classifies it (an unknown type is `Unsupported`).
    pub kind: RelocKind,
    /// `r_addend`.
    pub addend: i64,
}

/// The entries of a RELA table, in order. The table was range-checked when made, so items cannot fail.
#[derive(Debug)]
pub struct Relas<'a, A: Arch> {
    pub(super) rd: Rd<'a>,
    pub(super) off: usize,
    pub(super) arch: PhantomData<A>,
}

// By hand: the derive would ask `A: Clone` of the architecture marker, which only `PhantomData` holds.
impl<A: Arch> Clone for Relas<'_, A> {
    fn clone(&self) -> Self {
        Self { rd: self.rd, off: self.off, arch: PhantomData }
    }
}

impl<'a, A: Arch> Relas<'a, A> {
    /// The number of entries in the table.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.rd.b.len().checked_div(RELA_SIZE).unwrap_or(0)
    }

    /// Calls `f(r_offset, r_addend)` for the leading run of `RELATIVE` entries (as `A` classifies
    /// them), at most `n` of them (a table's `DT_RELACOUNT` prefix), and leaves the iterator after
    /// the run: an entry of another type ends it there, and the iterator then yields that entry as
    /// usual, so a wrong count changes no result. The byte order is chosen once for the run, not per
    /// field, to keep the hot `RELATIVE` loop tight.
    ///
    /// # Errors
    ///
    /// The first error of `f`; the iterator then stands on the entry `f` failed for.
    // Inlined into the pass that owns `f`: one call per table.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn relative_prefix<E>(&mut self, n: usize, f: impl FnMut(u64, i64) -> Result<(), E>) -> Result<(), E> {
        if self.rd.be { self.relative_run::<true, E>(n, f) } else { self.relative_run::<false, E>(n, f) }
    }

    #[allow(clippy::inline_always, reason = "the relocation loop: the closure inlines into it")]
    #[inline(always)]
    fn relative_run<const BE: bool, E>(&mut self, n: usize, mut f: impl FnMut(u64, i64) -> Result<(), E>) -> Result<(), E> {
        let word = |b: &[u8; 8]| if BE { u64::from_be_bytes(*b) } else { u64::from_le_bytes(*b) };
        let rest = self.rd.b.get(self.off..).unwrap_or(&[]);
        // Count accepted entries and advance `self.off` once at the end to avoid a saturating
        // update on every iteration.
        let mut done = 0usize;
        let mut out = Ok(());
        for e in rest.as_chunks::<RELA_SIZE>().0.iter().take(n) {
            let Some((offset, e)) = e.split_first_chunk::<8>() else { break };
            let Some((info, e)) = e.split_first_chunk::<8>() else { break };
            let Some((addend, _)) = e.split_first_chunk::<8>() else { break };
            let r_type = u32::try_from(word(info) & 0xffff_ffff).unwrap_or(u32::MAX);
            if A::classify(r_type) != RelocKind::Relative {
                break;
            }
            if let Err(x) = f(word(offset), i64::from_ne_bytes(word(addend).to_ne_bytes())) {
                out = Err(x);
                break;
            }
            done = done.wrapping_add(1);
        }
        // `done` entries of `RELA_SIZE` bytes lie inside the table: no overflow.
        self.off = self.off.saturating_add(done.saturating_mul(RELA_SIZE));
        out
    }
}

impl<A: Arch> Iterator for Relas<'_, A> {
    type Item = Rela;
    // Inlined into each pass (one call per relocation otherwise; the start-up pass is the hot one).
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn next(&mut self) -> Option<Rela> {
        let at = self.off;
        let offset = self.rd.u64(at)?;
        let info = self.rd.u64(at.checked_add(8)?)?;
        let addend = i64::from_ne_bytes(self.rd.u64(at.checked_add(16)?)?.to_ne_bytes());
        self.off = at.checked_add(RELA_SIZE)?;
        let r_type = u32::try_from(info & 0xffff_ffff).ok()?;
        let sym = u32::try_from(info.checked_shr(32)?).ok()?;
        Some(Rela { offset, sym, r_type, kind: A::classify(r_type), addend })
    }

    /// The entry `n` places on, without decoding the ones before it (a pass that wants only a
    /// table's tail, after its `DT_RELACOUNT` prefix, starts there).
    fn nth(&mut self, n: usize) -> Option<Rela> {
        self.off = n.checked_mul(RELA_SIZE).and_then(|b| self.off.checked_add(b)).unwrap_or(usize::MAX);
        self.next()
    }
}

impl<A: Arch> Relas<'_, A> {
    /// The entry [`Iterator::next`] last returned (`None` before the first): the one a walk
    /// stopped on, decoded again off its hot path.
    #[must_use]
    pub fn just_read(&self) -> Option<Rela> {
        let mut at = Relas::<A> { rd: self.rd, off: self.off.checked_sub(RELA_SIZE)?, arch: PhantomData };
        at.next()
    }
}

/// The bytes one RELR bitmap covers: 63 words of 8 bytes; the next bitmap starts after them.
const RELR_BITMAP_SPAN: u64 = 504;

/// The addresses a RELR table names, in order: an even entry is an address, an odd entry a bitmap of
/// the 63 words after the previous address or bitmap. Yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Relrs<'a> {
    pub(super) rd: Rd<'a>,
    pub(super) idx: usize,
    /// Where the next bitmap's first bit points (`None`: no address entry yet; `Err`: past the address space).
    pub(super) base: Option<Result<u64, ElfError>>,
    /// The current bitmap's remaining bits (bit 0 = `bit_base`).
    pub(super) bits: u64,
    pub(super) bit_base: u64,
    /// Entry index of the current bitmap (for errors).
    pub(super) bit_idx: usize,
    pub(super) done: bool,
}

impl Relrs<'_> {
    fn step(&mut self) -> Option<Result<u64, ElfError>> {
        loop {
            if self.bits != 0 {
                let k = self.bits.trailing_zeros();
                self.bits &= self.bits.wrapping_sub(1);
                let addr = u64::from(k).checked_mul(8).and_then(|d| self.bit_base.checked_add(d));
                return Some(addr.ok_or(ElfError::RelrOverflow(self.bit_idx)));
            }
            let i = self.idx;
            let e = self.rd.u64(i.checked_mul(RELR_SIZE)?)?;
            self.idx = i.checked_add(1)?;
            if e & 1 == 0 {
                self.base = Some(e.checked_add(8).ok_or(ElfError::RelrOverflow(i)));
                return Some(Ok(e));
            }
            let base = match self.base {
                None => return Some(Err(ElfError::RelrNoBase(i))),
                Some(Err(_)) => return Some(Err(ElfError::RelrOverflow(i))),
                Some(Ok(b)) => b,
            };
            self.bits = e.checked_shr(1).unwrap_or(0);
            self.bit_base = base;
            self.bit_idx = i;
            self.base = Some(base.checked_add(RELR_BITMAP_SPAN).ok_or(ElfError::RelrOverflow(i)));
        }
    }
}

impl Relrs<'_> {
    /// Yield each RELR entry as `f(base, bits)` where bit `k` marks `base + 8 * k` without overflow;
    /// propagates the first error from `f` or `err` (`RelrNoBase` / `RelrOverflow`).
    // Inlined into the pass that owns `f`: one call per table.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn runs<E>(self, f: impl FnMut(u64, u64) -> Result<(), E>, err: impl FnOnce(ElfError) -> E) -> Result<(), E> {
        if self.rd.be { self.runs_in::<true, E>(f, err) } else { self.runs_in::<false, E>(f, err) }
    }

    #[allow(clippy::inline_always, reason = "the relocation loop: the closure inlines into it")]
    #[inline(always)]
    fn runs_in<const BE: bool, E>(self, mut f: impl FnMut(u64, u64) -> Result<(), E>, err: impl FnOnce(ElfError) -> E) -> Result<(), E> {
        if self.done {
            return Ok(());
        }
        // The rest of a bitmap the iterator stopped inside.
        if self.bits != 0 {
            match relr_fitting(self.bit_base, self.bits) {
                Ok(()) => f(self.bit_base, self.bits)?,
                Err(fit) => return relr_overflow(&mut f, self.bit_base, fit, self.bit_idx, err),
            }
        }
        let start = self.idx.saturating_mul(RELR_SIZE);
        let mut base = self.base;
        for (n, e) in self.rd.b.get(start..).unwrap_or(&[]).as_chunks::<RELR_SIZE>().0.iter().enumerate() {
            let Some(e) = e.first_chunk::<8>() else { break };
            let e = if BE { u64::from_be_bytes(*e) } else { u64::from_le_bytes(*e) };
            if e & 1 == 0 {
                f(e, 1)?;
                base = Some(e.checked_add(8).ok_or(ElfError::RelrOverflow(self.idx.wrapping_add(n))));
                continue;
            }
            let i = self.idx.wrapping_add(n);
            let b = match base {
                Some(Ok(b)) => b,
                None => return Err(err(ElfError::RelrNoBase(i))),
                Some(Err(_)) => return Err(err(ElfError::RelrOverflow(i))),
            };
            let bits = e.wrapping_shr(1);
            match relr_fitting(b, bits) {
                Ok(()) if bits != 0 => f(b, bits)?,
                Ok(()) => {}
                Err(fit) => return relr_overflow(&mut f, b, fit, i, err),
            }
            base = Some(b.checked_add(RELR_BITMAP_SPAN).ok_or(ElfError::RelrOverflow(i)));
        }
        Ok(())
    }
}

/// Whether every address of a RELR entry (`bits` after `base`, as [`Relrs::runs`] passes them) is
/// representable; `Err(the bits that are)` otherwise.
#[allow(clippy::inline_always)]
#[inline(always)]
fn relr_fitting(base: u64, bits: u64) -> Result<(), u64> {
    // The highest address the entry names is `base + 8 * top` (`top` <= 63), past the end only for a
    // base in the last 504 bytes of the address space.
    let top = 63u32.wrapping_sub(bits.leading_zeros());
    if bits == 0 || base.checked_add(u64::from(top).wrapping_mul(8)).is_some() {
        return Ok(());
    }
    // The words below the end: `k <= (MAX - base) / 8`, fewer than 63 here.
    let room = u32::try_from(u64::MAX.wrapping_sub(base) / 8).unwrap_or(63);
    Err(bits & 1u64.checked_shl(room.wrapping_add(1)).map_or(u64::MAX, |m| m.wrapping_sub(1)))
}

/// The end of a RELR table whose entry `i` runs past the address space: the addresses that fit,
/// then the error.
#[cold]
#[inline(never)]
fn relr_overflow<E>(f: &mut impl FnMut(u64, u64) -> Result<(), E>, base: u64, fit: u64, i: usize, err: impl FnOnce(ElfError) -> E) -> Result<(), E> {
    if fit != 0 {
        f(base, fit)?;
    }
    Err(err(ElfError::RelrOverflow(i)))
}

impl Iterator for Relrs<'_> {
    type Item = Result<u64, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let r = self.step()?;
        self.done = r.is_err();
        Some(r)
    }
}
