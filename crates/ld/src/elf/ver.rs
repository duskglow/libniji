//! Symbol version definitions (`DT_VERDEF`) and requirements (`DT_VERNEED`).

use super::{
    Dynamic, ElfError, Rd, Table, VERDAUX_SIZE, VERDEF_SIZE, VERNAUX_SIZE, VERNEED_SIZE,
    VER_CURRENT,
};

/// Minimum forward byte step between consecutive non-overlapping version records.
pub(super) const VERDEF_STEP: u32 = 20;
pub(super) const VERDAUX_STEP: u32 = 8;
pub(super) const VERNEED_STEP: u32 = 16;
pub(super) const VERNAUX_STEP: u32 = 16;

/// `off + rel` as a new offset in a version table, checked (`None` on overflow).
pub(super) fn advance(off: usize, rel: u32) -> Option<usize> {
    off.checked_add(usize::try_from(rel).ok()?)
}

/// One version definition (`Elf64_Verdef`).
#[derive(Clone, Copy, Debug)]
pub struct Verdef<'a> {
    /// Offset of the entry in the table.
    pub offset: usize,
    /// `vd_flags` (`VER_FLG_BASE` 1, `VER_FLG_WEAK` 2).
    pub flags: u16,
    /// `vd_ndx`: the version index `versym` entries use.
    pub ndx: u16,
    /// `vd_cnt`: the number of names (the version, then its parents).
    pub cnt: u16,
    /// `vd_hash`.
    pub hash: u32,
    aux: u32,
    dynm: Dynamic<'a>,
    rd: Rd<'a>,
}

impl<'a> Verdef<'a> {
    /// The names (`Elf64_Verdaux`): the version's own name, then its parents. Yields one error and stops.
    #[must_use]
    pub fn names(&self) -> Verdauxes<'a> {
        Verdauxes { dynm: self.dynm, rd: self.rd, at: self.offset, off: advance(self.offset, self.aux), left: self.cnt, done: false }
    }
}

/// The definitions a [`DefHashes`] holds at most.
pub const DEF_HASHES: usize = 64;

/// [`Verdefs::hashes`]: the hash and offset of each named definition a [`Verdefs::has_hashed`] walk
/// would reach, in order. `whole`: the list holds every one (the walk ends, or stops at an entry it
/// cannot read, after them); otherwise a hash not found in it is looked for by that walk.
#[derive(Clone, Copy, Debug)]
pub struct DefHashes {
    n: usize,
    whole: bool,
    e: [(u32, u32); DEF_HASHES],
}

/// The version definitions; yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Verdefs<'a> {
    dynm: Dynamic<'a>,
    rd: Rd<'a>,
    off: usize,
    left: u64,
    budget: usize,
    done: bool,
}

impl<'a> Verdefs<'a> {
    #[inline]
    pub(super) fn new(dynm: Dynamic<'a>, b: &'a [u8], be: bool, left: u64) -> Self {
        Self { dynm, rd: Rd { b, be }, off: 0, left, budget: b.len(), done: false }
    }

    fn step(&mut self) -> Result<Verdef<'a>, ElfError> {
        let at = self.off;
        let bad = ElfError::VersionTruncated(Table::Verdef, at);
        let f16 = |o: usize| self.rd.u16(at.checked_add(o)?);
        let f32 = |o: usize| self.rd.u32(at.checked_add(o)?);
        let version = f16(0).ok_or(bad)?;
        let (flags, ndx, cnt) = (f16(2).ok_or(bad)?, f16(4).ok_or(bad)?, f16(6).ok_or(bad)?);
        let (hash, aux, next) = (f32(8).ok_or(bad)?, f32(12).ok_or(bad)?, f32(16).ok_or(bad)?);
        if version != VER_CURRENT {
            return Err(ElfError::BadVersionRevision(Table::Verdef, version));
        }
        let cost = VERDEF_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERDAUX_SIZE));
        self.budget = self.budget.checked_sub(cost).ok_or(ElfError::VersionCount(Table::Verdef, at))?;
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            if next < VERDEF_STEP {
                return Err(ElfError::VersionCount(Table::Verdef, at));
            }
            self.off = advance(at, next).ok_or(bad)?;
        }
        Ok(Verdef { offset: at, flags, ndx, cnt, hash, aux, dynm: self.dynm, rd: self.rd })
    }
}

impl Verdefs<'_> {
    /// Whether a walk of these definitions from the start meets no error before it reaches one
    /// whose `vd_hash` is `hash` and whose first name is `name`: true only when walking them
    /// ([`Iterator::next`], [`Verdef::names`]) would find a definition named `name` with no error
    /// first. False tells nothing (no such entry, or a malformed one ahead of it): the caller walks.
    /// The hash is compared first, so the names of non-matching definitions are never read.
    #[must_use]
    pub fn has_hashed(&self, hash: u32, name: &[u8]) -> bool {
        if self.rd.be { self.has_hashed_be(hash, name) } else { self.has_hashed_endian::<false>(hash, name) }
    }

    #[cold]
    #[inline(never)]
    fn has_hashed_be(&self, hash: u32, name: &[u8]) -> bool {
        self.has_hashed_endian::<true>(hash, name)
    }

    fn has_hashed_endian<const BE: bool>(&self, hash: u32, name: &[u8]) -> bool {
        let u16_at = |a: [u8; 2]| if BE { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) };
        let u32_at = |a: [u8; 4]| if BE { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let b = self.rd.b;
        let (mut at, mut left, mut budget) = (self.off, self.left, self.budget);
        while left != 0 {
            let Some(e) = b.get(at..).and_then(<[u8]>::first_chunk::<VERDEF_SIZE>) else { return false };
            if u16_at([e[0], e[1]]) != VER_CURRENT {
                return false;
            }
            let cnt = u16_at([e[6], e[7]]);
            let cost = VERDEF_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERDAUX_SIZE));
            let Some(rem) = budget.checked_sub(cost) else { return false };
            budget = rem;
            left = left.wrapping_sub(1);
            let def = at;
            if left != 0 {
                let next = u32_at([e[16], e[17], e[18], e[19]]);
                let Some(n) = advance(def, next).filter(|_| next >= VERDEF_STEP) else { return false };
                at = n;
            }
            if u32_at([e[8], e[9], e[10], e[11]]) == hash
                && cnt != 0
                && self.first_name_is_in::<BE>(def, e, name)
            {
                return true;
            }
        }
        false
    }

    /// The definitions [`Verdefs::has_hashed`] would test, collected once so each required version
    /// need not re-walk the provider's definitions from the start: in order, the
    /// `vd_hash` and offset of each one with a name, up to the first entry that ends that walk or
    /// [`DEF_HASHES`] of them.
    #[must_use]
    pub fn hashes(&self) -> DefHashes {
        if self.rd.be { self.hashes_be() } else { self.hashes_in::<false>() }
    }

    #[cold]
    #[inline(never)]
    fn hashes_be(&self) -> DefHashes {
        self.hashes_in::<true>()
    }

    fn hashes_in<const BE: bool>(&self) -> DefHashes {
        let u16_at = |a: [u8; 2]| if BE { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) };
        let u32_at = |a: [u8; 4]| if BE { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let b = self.rd.b;
        let mut h = DefHashes { n: 0, whole: true, e: [(0, 0); DEF_HASHES] };
        let (mut at, mut left, mut budget) = (self.off, self.left, self.budget);
        while left != 0 {
            let Some(e) = b.get(at..).and_then(<[u8]>::first_chunk::<VERDEF_SIZE>) else { return h };
            if u16_at([e[0], e[1]]) != VER_CURRENT {
                return h;
            }
            let cnt = u16_at([e[6], e[7]]);
            let cost = VERDEF_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERDAUX_SIZE));
            let Some(rem) = budget.checked_sub(cost) else { return h };
            budget = rem;
            left = left.wrapping_sub(1);
            let def = at;
            if left != 0 {
                let next = u32_at([e[16], e[17], e[18], e[19]]);
                let Some(n) = advance(def, next).filter(|_| next >= VERDEF_STEP) else { return h };
                at = n;
            }
            if cnt != 0 {
                match (h.e.get_mut(h.n), u32::try_from(def)) {
                    (Some(slot), Ok(off)) => {
                        *slot = (u32_at([e[8], e[9], e[10], e[11]]), off);
                        h.n = h.n.wrapping_add(1);
                    }
                    _ => {
                        h.whole = false;
                        return h;
                    }
                }
            }
        }
        h
    }

    /// [`Verdefs::has_hashed`] over `h`, these definitions' [`Verdefs::hashes`]: the same answer,
    /// with one integer compare per definition until a hash matches.
    #[must_use]
    pub fn has_hashed_in(&self, h: &DefHashes, hash: u32, name: &[u8]) -> bool {
        for &(x, def) in h.e.get(..h.n).unwrap_or(&[]) {
            if x != hash {
                continue;
            }
            let Some(at) = usize::try_from(def).ok() else { continue };
            if let Some(e) = self.rd.b.get(at..).and_then(<[u8]>::first_chunk::<VERDEF_SIZE>)
                && self.first_name_is(at, e, name) {
                    return true;
                }
        }
        !h.whole && self.has_hashed(hash, name)
    }

    /// Whether the first name of the definition at `def` (entry `e`) reads without error and is
    /// `name` ([`Verdauxes`]' first step).
    fn first_name_is(&self, def: usize, e: &[u8; VERDEF_SIZE], name: &[u8]) -> bool {
        if self.rd.be { self.first_name_is_be(def, e, name) } else { self.first_name_is_in::<false>(def, e, name) }
    }

    #[cold]
    #[inline(never)]
    fn first_name_is_be(&self, def: usize, e: &[u8; VERDEF_SIZE], name: &[u8]) -> bool {
        self.first_name_is_in::<true>(def, e, name)
    }

    fn first_name_is_in<const BE: bool>(&self, def: usize, e: &[u8; VERDEF_SIZE], name: &[u8]) -> bool {
        let u16_at = |a: [u8; 2]| if BE { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) };
        let u32_at = |a: [u8; 4]| if BE { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
        let Some(a) = advance(def, u32_at([e[12], e[13], e[14], e[15]])) else { return false };
        let Some(x) = self.rd.b.get(a..).and_then(<[u8]>::first_chunk::<VERDAUX_SIZE>) else { return false };
        let vda_next = u32_at([x[4], x[5], x[6], x[7]]);
        if u16_at([e[6], e[7]]) > 1 && (vda_next < VERDAUX_STEP || advance(a, vda_next).is_none()) {
            return false;
        }
        self.dynm.string(u64::from(u32_at([x[0], x[1], x[2], x[3]]))).is_ok_and(|s| s == name)
    }
}

impl<'a> Iterator for Verdefs<'a> {
    type Item = Result<Verdef<'a>, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.left == 0 {
            return None;
        }
        let r = self.step();
        self.done = r.is_err();
        Some(r)
    }
}

/// One name of a version definition (`Elf64_Verdaux`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdaux<'a> {
    /// Offset of the entry in the table.
    pub offset: usize,
    /// The name.
    pub name: &'a [u8],
}

/// The names of one version definition; yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Verdauxes<'a> {
    dynm: Dynamic<'a>,
    rd: Rd<'a>,
    /// Offset of the owning definition (for errors).
    at: usize,
    off: Option<usize>,
    left: u16,
    done: bool,
}

impl<'a> Verdauxes<'a> {
    fn step(&mut self) -> Result<Verdaux<'a>, ElfError> {
        let at = self.off.ok_or(ElfError::VersionTruncated(Table::Verdef, self.at))?;
        let bad = ElfError::VersionTruncated(Table::Verdef, at);
        let name = self.rd.u32(at).ok_or(bad)?;
        let next = self.rd.u32(at.checked_add(4).ok_or(bad)?).ok_or(bad)?;
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            if next < VERDAUX_STEP {
                return Err(ElfError::VersionCount(Table::Verdef, self.at));
            }
            self.off = Some(advance(at, next).ok_or(bad)?);
        }
        Ok(Verdaux { offset: at, name: self.dynm.string(u64::from(name))? })
    }
}

impl<'a> Iterator for Verdauxes<'a> {
    type Item = Result<Verdaux<'a>, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.left == 0 {
            return None;
        }
        let r = self.step();
        self.done = r.is_err();
        Some(r)
    }
}

/// One version requirement (`Elf64_Verneed`): a needed file and the versions required of it.
#[derive(Clone, Copy, Debug)]
pub struct Verneed<'a> {
    /// Offset of the entry in the table.
    pub offset: usize,
    /// `vn_cnt`: the number of required versions.
    pub cnt: u16,
    /// The file name (`vn_file`).
    pub file: &'a [u8],
    aux: u32,
    dynm: Dynamic<'a>,
    rd: Rd<'a>,
}

impl<'a> Verneed<'a> {
    /// The required versions (`Elf64_Vernaux`). Yields one error and stops.
    #[must_use]
    pub fn auxes(&self) -> Vernauxes<'a> {
        Vernauxes { dynm: self.dynm, rd: self.rd, at: self.offset, off: advance(self.offset, self.aux), left: self.cnt, done: false }
    }
}

/// The version requirements; yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Verneeds<'a> {
    dynm: Dynamic<'a>,
    rd: Rd<'a>,
    off: usize,
    left: u64,
    budget: usize,
    done: bool,
}

impl<'a> Verneeds<'a> {
    #[inline]
    pub(super) fn new(dynm: Dynamic<'a>, b: &'a [u8], be: bool, left: u64) -> Self {
        Self { dynm, rd: Rd { b, be }, off: 0, left, budget: b.len(), done: false }
    }

    fn step(&mut self) -> Result<Verneed<'a>, ElfError> {
        let at = self.off;
        let bad = ElfError::VersionTruncated(Table::Verneed, at);
        let f32 = |o: usize| self.rd.u32(at.checked_add(o)?);
        let version = self.rd.u16(at).ok_or(bad)?;
        let cnt = self.rd.u16(at.checked_add(2).ok_or(bad)?).ok_or(bad)?;
        let (file, aux, next) = (f32(4).ok_or(bad)?, f32(8).ok_or(bad)?, f32(12).ok_or(bad)?);
        if version != VER_CURRENT {
            return Err(ElfError::BadVersionRevision(Table::Verneed, version));
        }
        let cost = VERNEED_SIZE.wrapping_add(usize::from(cnt).wrapping_mul(VERNAUX_SIZE));
        self.budget = self.budget.checked_sub(cost).ok_or(ElfError::VersionCount(Table::Verneed, at))?;
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            if next < VERNEED_STEP {
                return Err(ElfError::VersionCount(Table::Verneed, at));
            }
            self.off = advance(at, next).ok_or(bad)?;
        }
        Ok(Verneed { offset: at, cnt, file: self.dynm.string(u64::from(file))?, aux, dynm: self.dynm, rd: self.rd })
    }
}

impl<'a> Iterator for Verneeds<'a> {
    type Item = Result<Verneed<'a>, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.left == 0 {
            return None;
        }
        let r = self.step();
        self.done = r.is_err();
        Some(r)
    }
}

/// One required version (`Elf64_Vernaux`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vernaux<'a> {
    /// Offset of the entry in the table.
    pub offset: usize,
    /// `vna_hash`.
    pub hash: u32,
    /// `vna_flags` (`VER_FLG_WEAK` 2).
    pub flags: u16,
    /// `vna_other`: the version index `versym` entries use.
    pub other: u16,
    /// The version name.
    pub name: &'a [u8],
}

/// The required versions of one file; yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Vernauxes<'a> {
    dynm: Dynamic<'a>,
    rd: Rd<'a>,
    at: usize,
    off: Option<usize>,
    left: u16,
    done: bool,
}

impl<'a> Vernauxes<'a> {
    fn step(&mut self) -> Result<Vernaux<'a>, ElfError> {
        let at = self.off.ok_or(ElfError::VersionTruncated(Table::Verneed, self.at))?;
        let bad = ElfError::VersionTruncated(Table::Verneed, at);
        let f32 = |o: usize| self.rd.u32(at.checked_add(o)?);
        let hash = self.rd.u32(at).ok_or(bad)?;
        let flags = self.rd.u16(at.checked_add(4).ok_or(bad)?).ok_or(bad)?;
        let other = self.rd.u16(at.checked_add(6).ok_or(bad)?).ok_or(bad)?;
        let (name, next) = (f32(8).ok_or(bad)?, f32(12).ok_or(bad)?);
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            if next < VERNAUX_STEP {
                return Err(ElfError::VersionCount(Table::Verneed, self.at));
            }
            self.off = Some(advance(at, next).ok_or(bad)?);
        }
        Ok(Vernaux { offset: at, hash, flags, other, name: self.dynm.string(u64::from(name))? })
    }
}

impl<'a> Iterator for Vernauxes<'a> {
    type Item = Result<Vernaux<'a>, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.left == 0 {
            return None;
        }
        let r = self.step();
        self.done = r.is_err();
        Some(r)
    }
}
