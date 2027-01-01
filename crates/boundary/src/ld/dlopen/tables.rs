//! Dynamic loader tables: `STB_GNU_UNIQUE` hash table, mapped stacks, object records, and binding matrix.

use super::super::table::{Grown, INLINE, Records, Table, Wide};
use super::super::{MAP_ANONYMOUS_I32, MAP_PRIVATE_I32};
use super::{CAP, Nodes, OBJ_GENS};
use crate::raw;
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use niji_ld::map;
use niji_ld::reloc::{self, Obj};
use niji_ld::elf::STB_GNU_UNIQUE;
use niji_ld::symbols::{self, Found as SymFound, LookupError, Object, Request, UniqueRegistry, Want};

/// One `STB_GNU_UNIQUE` binding entry: key offset/lengths in [`Unique::bytes`], bound definition,
/// pending `load_set` attempt tag (`0` once committed), and `alive` flag (cleared on unwind/unload
/// so reused object slots can never match stale definitions).
#[derive(Clone, Copy)]
struct UniqueRow {
    hash: u32,
    at: usize,
    name_len: usize,
    version_len: usize,
    found: SymFound,
    pending_tag: u64,
    alive: bool,
}

/// Minimum power-of-two bucket count for a non-empty [`Unique`] hash index.
const UNIQUE_MIN_BUCKETS: usize = 16;

/// Insert `slot_val` (1-based entry index) into a power-of-two linear-probing bucket slice.
fn insert_unique_bucket(buckets: &mut [u32], hash: u32, slot_val: u32) {
    let cap = buckets.len();
    if cap == 0 {
        return;
    }
    let mask = cap.wrapping_sub(1);
    let mut pos = usize::try_from(hash).unwrap_or(0) & mask;
    for _ in 0..cap {
        let Some(cell) = buckets.get_mut(pos) else { break };
        if *cell == 0 {
            *cell = slot_val;
            return;
        }
        pos = pos.wrapping_add(1) & mask;
    }
}

/// The unique-symbol table: (name, version) keys and the bytes of their strings, indexed by a
/// power-of-two open-addressed hash table, each in its own mapping that grows as needed. Only a
/// failed mapping makes the binding that needed the entry fail, with a text that says memory ran
/// out. All-zero is the empty table.
#[repr(C)]
pub(super) struct Unique {
    entries: MapStack<UniqueRow>,
    bytes: MapStack<u8>,
    /// Open-addressed hash index: `0` is empty, `k` names entry `k - 1`.
    buckets: Wide<u32>,
    /// Active power-of-two bucket count (`0` when empty; `<= buckets.cap()`).
    bucket_cap: usize,
    /// Number of alive entries currently indexed in `buckets`.
    live: usize,
}

impl Unique {
    #[cfg(test)]
    pub(super) const fn new_for_test() -> Self {
        Self {
            entries: MapStack::new_for_test(),
            bytes: MapStack::new_for_test(),
            buckets: Wide::new(),
            bucket_cap: 0,
            live: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn release_for_test(&mut self) {
        self.entries.release_for_test();
        self.bytes.release_for_test();
        self.buckets.release();
        self.bucket_cap = 0;
        self.live = 0;
    }

    pub(super) fn len(&self) -> usize {
        self.entries.items().len()
    }

    /// Ensure `buckets` holds at least `next_live` entries at load factor <= 0.5.
    pub(super) fn ensure_buckets(&mut self, next_live: usize) -> bool {
        let Some(min_need) = next_live.checked_mul(2) else { return false };
        if self.bucket_cap >= min_need {
            return true;
        }
        let Some(new_cap) = min_need.max(UNIQUE_MIN_BUCKETS).checked_next_power_of_two() else { return false };
        if !self.buckets.reserve(new_cap) {
            return false;
        }
        self.bucket_cap = new_cap;
        self.rebuild_buckets();
        true
    }

    /// Rebuild `buckets` in place from all alive entries in ascending index order.
    pub(super) fn rebuild_buckets(&mut self) {
        let cap = self.bucket_cap;
        if cap == 0 {
            self.live = 0;
            return;
        }
        let Some(buckets) = self.buckets.slice_mut(cap) else {
            self.live = 0;
            return;
        };
        buckets.fill(0);
        let mut live = 0usize;
        for (i, e) in self.entries.items().iter().enumerate() {
            if !e.alive {
                continue;
            }
            if let Ok(slot_val) = u32::try_from(i.wrapping_add(1)) {
                insert_unique_bucket(buckets, e.hash, slot_val);
                live = live.wrapping_add(1);
            }
        }
        self.live = live;
    }

    pub(super) fn truncate(&mut self, n: usize) {
        if let Some(e) = self.entries.items().get(n) {
            let at = e.at;
            self.entries.truncate(n);
            self.bytes.truncate(at);
            self.rebuild_buckets();
        }
    }

    pub(super) fn find_where(
        &self,
        name: &[u8],
        version: &[u8],
        my_tag: u64,
        keep: impl Fn(&SymFound, bool) -> bool,
    ) -> Option<SymFound> {
        let cap = self.bucket_cap;
        if cap == 0 {
            return None;
        }
        let buckets = self.buckets.all().get(..cap)?;
        let hash = reloc::unique_key_hash(name, version);
        let entries = self.entries.items();
        let bytes = self.bytes.items();
        let mask = cap.wrapping_sub(1);
        let mut pos = usize::try_from(hash).unwrap_or(0) & mask;
        for _ in 0..cap {
            let slot = buckets.get(pos).copied().unwrap_or(0);
            if slot == 0 {
                return None;
            }
            let idx = usize::try_from(slot.wrapping_sub(1)).unwrap_or(usize::MAX);
            if let Some(e) = entries.get(idx)
                && e.alive
                && (e.pending_tag == 0 || e.pending_tag == my_tag)
                && e.hash == hash
                && e.name_len == name.len()
                && e.version_len == version.len()
                && keep(&e.found, e.pending_tag != 0)
                && let Some(mid) = e.at.checked_add(e.name_len)
                && let Some(end) = mid.checked_add(e.version_len)
                && bytes.get(e.at..mid) == Some(name)
                && bytes.get(mid..end) == Some(version)
            {
                return Some(e.found);
            }
            pos = pos.wrapping_add(1) & mask;
        }
        None
    }

    pub(super) fn record(
        &mut self,
        name: &[u8],
        version: &[u8],
        found: SymFound,
        pending_tag: u64,
    ) -> Result<(), LookupError> {
        let idx = self.entries.items().len();
        let slot_val = u32::try_from(idx.checked_add(1).ok_or(LookupError::NoMemory)?).map_err(|_| LookupError::NoMemory)?;
        let next_live = self.live.checked_add(1).ok_or(LookupError::NoMemory)?;
        if !self.ensure_buckets(next_live) {
            return Err(LookupError::NoMemory);
        }
        let at = self.bytes.items().len();
        if !self.bytes.try_extend(name) || !self.bytes.try_extend(version) {
            self.bytes.truncate(at);
            return Err(LookupError::NoMemory);
        }
        let hash = reloc::unique_key_hash(name, version);
        let row = UniqueRow { hash, at, name_len: name.len(), version_len: version.len(), found, pending_tag, alive: true };
        if !self.entries.try_extend(&[row]) {
            self.bytes.truncate(at);
            return Err(LookupError::NoMemory);
        }
        if let Some(buckets) = self.buckets.slice_mut(self.bucket_cap) {
            insert_unique_bucket(buckets, hash, slot_val);
            self.live = next_live;
        }
        Ok(())
    }

    /// Committed, alive defining objects recorded from index `from`.
    pub(super) fn committed_owners(&self, from: usize) -> impl Iterator<Item = usize> + '_ {
        self.entries.items().get(from..).unwrap_or(&[]).iter().filter(|e| e.alive && e.pending_tag == 0).map(|e| e.found.obj)
    }

    /// Commit every alive entry recorded under `tag` and report each defining object.
    pub(super) fn commit_tag(&mut self, tag: u64, mut on_owner: impl FnMut(usize)) {
        for e in self.entries.items_mut() {
            if e.alive && e.pending_tag == tag {
                e.pending_tag = 0;
                on_owner(e.found.obj);
            }
        }
    }

    /// Invalidate entries recorded under `tag` or defined by any object in `objs`.
    pub(super) fn purge_tag_set(&mut self, tag: u64, objs: &[usize]) {
        let mut removed = false;
        for e in self.entries.items_mut() {
            if e.alive && ((tag != 0 && e.pending_tag == tag) || objs.contains(&e.found.obj)) {
                e.alive = false;
                removed = true;
            }
        }
        if removed {
            self.rebuild_buckets();
        }
    }

    /// Invalidate entries defined by object `obj`.
    pub(super) fn purge_obj(&mut self, obj: usize) {
        let mut removed = false;
        for e in self.entries.items_mut() {
            if e.alive && e.found.obj == obj {
                e.alive = false;
                removed = true;
            }
        }
        if removed {
            self.rebuild_buckets();
        }
    }

    /// Invalidate every uncommitted entry (e.g. after `fork` abandons another thread's Pass 2 load).
    pub(super) fn purge_pending(&mut self) {
        let mut removed = false;
        for e in self.entries.items_mut() {
            if e.alive && e.pending_tag != 0 {
                e.alive = false;
                removed = true;
            }
        }
        if removed {
            self.rebuild_buckets();
        }
    }
}

/// A growable stack in an anonymous private mapping of its own, moved and grown by `mremap` (the
/// loader runs under its lock and calls no allocator). All zero is the empty stack, as the zeroed
/// `Loader` holds it. The mapping is never released: a namespace's table lives as long as it.
#[derive(Debug)]
pub(super) struct MapStack<T> {
    at: usize,
    len: usize,
    cap: usize,
    _t: core::marker::PhantomData<T>,
}

impl<T: Copy> MapStack<T> {
    #[cfg(test)]
    pub(super) const fn new_for_test() -> Self {
        Self { at: 0, len: 0, cap: 0, _t: core::marker::PhantomData }
    }

    #[cfg(test)]
    pub(super) fn release_for_test(&mut self) {
        if self.at != 0 {
            let size = size_of::<T>().max(1);
            let bytes = self.cap.saturating_mul(size).next_multiple_of(4096);
            let _ = raw::munmap(self.at, bytes);
            (self.at, self.len, self.cap) = (0, 0, 0);
        }
    }

    /// Room for `extra` more items; `false` when the mapping cannot be made or grown.
    pub(super) fn reserve(&mut self, extra: usize) -> bool {
        let size = size_of::<T>().max(1);
        let Some(need) = self.len.checked_add(extra) else { return false };
        if need <= self.cap {
            return true;
        }
        let want = need.max(self.cap.saturating_mul(2));
        let Some(bytes) = want.checked_mul(size).and_then(|b| b.checked_next_multiple_of(4096)) else { return false };
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32;
        let at = if self.at == 0 {
            raw::mmap(0, bytes, map::PROT_READ | map::PROT_WRITE, flags, -1, 0)
        } else {
            // The old range is referenced by nothing: `items` borrows end before `&mut self` here.
            raw::mremap(self.at, self.cap.wrapping_mul(size), bytes)
        };
        let Ok(at) = at else { return false };
        self.at = at;
        self.cap = bytes.checked_div(size).unwrap_or(0);
        true
    }

    pub(super) fn items_mut(&mut self) -> &mut [T] {
        if self.at == 0 {
            return &mut [];
        }
        // UNSAFE(slice): the written prefix of the stack's own mapping, borrowed uniquely.
        #[allow(unsafe_code)]
        // SAFETY: as for `items`; `&mut self` guarantees exclusive access to the `len <= cap` written items.
        unsafe {
            core::slice::from_raw_parts_mut(core::ptr::with_exposed_provenance_mut::<T>(self.at), self.len)
        }
    }

    pub(super) fn items(&self) -> &[T] {
        if self.at == 0 {
            return &[];
        }
        // UNSAFE(slice): the written prefix of the stack's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: `at` is a private read-write mapping of `cap * size_of::<T>()` bytes or more, page
        // aligned (so aligned for T), made by `reserve` and released by nothing; its first `len <= cap`
        // items were written by `try_extend` as valid `T`s; the borrow of `self` keeps `reserve` (the
        // only mover) from running while the slice lives.
        unsafe {
            core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<T>(self.at), self.len)
        }
    }

    pub(super) fn try_extend(&mut self, more: &[T]) -> bool {
        if more.is_empty() {
            return true;
        }
        if !self.reserve(more.len()) {
            return false;
        }
        let end = self.len.wrapping_add(more.len());
        let dst = core::ptr::with_exposed_provenance_mut::<T>(self.at).wrapping_add(self.len);
        // UNSAFE(slice): the reserved tail of the stack's own mapping, written once.
        #[allow(unsafe_code)]
        // SAFETY: `reserve` made room for `cap >= end` items at the page-aligned `at`, so `dst` is
        // aligned and `more.len()` items from it are inside the mapping; they are past every slice
        // `items` handed out (none is live: this borrows `&mut self`) and `more` is not in it. A
        // plain copy of `Copy` items, so the old bytes need not be valid `T`s.
        unsafe {
            core::ptr::copy_nonoverlapping(more.as_ptr(), dst, more.len());
        }
        self.len = end;
        true
    }

    pub(super) fn truncate(&mut self, n: usize) {
        self.len = self.len.min(n);
    }
}
/// `SHN_ABS` (ELF gABI): an absolute symbol, not moved by the load bias.
pub(super) const SHN_ABS: u16 = 0xfff1;

/// The object records (`Obj` or `Object`) as two copies: the published
/// ones in never-moved generations (generation 0 the array in place), which [`View`] reads without
/// a lock, and, once the process holds more than [`CAP`] objects, a contiguous lock-held copy of
/// every record, which the relocator and the lookups take as one slice. Within [`CAP`] the array in
/// place is both, as before. All-zero is the empty table.
#[repr(C)]
pub(super) struct Recs<T: Copy> {
    published: Grown<MaybeUninit<T>, CAP, OBJ_GENS>,
    wide: UnsafeCell<Records<T>>,
}

impl<T: Copy> Recs<T> {
    /// Records `0..k`; every caller passes a `k` whose records are written (the loaded objects and
    /// the attempt's new ones, written before `k` is advanced). Empty when they are not.
    pub(super) fn upto(&self, k: usize) -> &[T] {
        if k > CAP {
            // UNSAFE(slice): the lock-held contiguous copy of the records past generation 0.
            #[allow(unsafe_code)]
            // SAFETY: caller holds `STATE` exclusively and does not mutate `wide` while the
            // returned slice lives.
            let wide = unsafe { &*self.wide.get() };
            return wide.slice(k).unwrap_or(&[]);
        }
        let k = k.min(CAP);
        // UNSAFE(slice): the initialised prefix of generation 0's MaybeUninit array.
        #[allow(unsafe_code)]
        // SAFETY: `k <= CAP` records of generation 0 are initialised; only shared reads occur on
        // `0..k` while this borrow lives.
        unsafe {
            core::slice::from_raw_parts(self.published.inline_ptr().cast::<T>(), k)
        }
    }

    /// Room for records `0..len`: the published generations, and past [`CAP`] the lock-held copy
    /// (filled with the `written` records the first time); `false` when a mapping cannot be made.
    pub(super) fn reserve(&self, len: usize, written: usize) -> bool {
        if len <= CAP {
            return true;
        }
        if !self.published.reserve(len) {
            return false;
        }
        let wide_len = {
            // UNSAFE(slice): grow the lock-held contiguous copy under `STATE`.
            #[allow(unsafe_code)]
            // SAFETY: caller holds `STATE` exclusively and no `upto` slice into `wide` is live.
            let wide = unsafe { &mut *self.wide.get() };
            if !wide.reserve(len) {
                return false;
            }
            wide.len()
        };
        let init_cap = written.min(CAP);
        for i in wide_len..init_cap {
            let Some(&r) = self.upto(init_cap).get(i) else { return false };
            // UNSAFE(slice): mirror generation 0 record `i` into the lock-held wide buffer.
            #[allow(unsafe_code)]
            // SAFETY: caller holds `STATE` exclusively; the `upto(init_cap)` borrow was over
            // `published` (not `wide`) and has ended before this mutable borrow of `wide`.
            let ok = unsafe { (&mut *self.wide.get()).set(i, r) };
            if !ok {
                return false;
            }
        }
        true
    }

    /// Write record `i` in both copies (the room reserved).
    pub(super) fn set(&self, i: usize, v: T) {
        let _ = self.published.write(i, MaybeUninit::new(v));
        // UNSAFE(slice): mirror record `i` in the lock-held wide buffer once allocated.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no `upto` slice into `wide` is live.
        let wide = unsafe { &mut *self.wide.get() };
        if i >= CAP || wide.len() > 0 {
            let _ = wide.set(i, v);
        }
    }

    /// The published record `i`'s address in the table at `at`, read without a lock.
    #[inline(always)]
    pub(super) fn addr_in(at: usize, i: usize) -> usize {
        Grown::<MaybeUninit<T>, CAP, OBJ_GENS>::addr_in(at.wrapping_add(core::mem::offset_of!(Recs<T>, published)), i)
    }
}

/// `objs[..k]` of the loader's object records (a field borrow, so another field may be borrowed
/// mutably beside it).
pub(super) fn objs_of<'l>(objs: &'l Recs<Obj<'static>>, k: usize) -> &'l [Obj<'static>] {
    objs.upto(k)
}

/// `syms[..k]`, as [`objs_of`].
pub(super) fn syms_of<'l>(syms: &'l Recs<Object<'static>>, k: usize) -> &'l [Object<'static>] {
    syms.upto(k)
}

/// The unique table as one lookup sees it: an entry recorded by this loader, or else the start's
/// binding, which is the first unique definition in the start's global scope (the start bound every
/// reference in that order); it is not recorded, so nothing is copied at the first `dl*` call.
pub(super) struct Uniq<'a> {
    pub(super) table: &'a mut Unique,
    pub(super) syms: &'a [Object<'static>],
    pub(super) start: &'a [usize],
    /// A `dlopen`'s record of its relocations' bindings; `None` for a lookup (`dlsym`).
    pub(super) binds: Option<&'a mut Binds>,
    /// The namespace whose entries count, and the nodes that say which namespace a
    /// definer is in: each namespace has its own table (the entries of one table, filtered).
    pub(super) space: u16,
    pub(super) nodes: &'a Nodes,
    /// Pending `load_set` tag (`0` for committed `dlsym`/`lazy` lookups).
    pub(super) tag: u64,
}

/// The bindings one `dlopen`'s relocations made: per new object, a row of `width` words with a bit
/// per object it bound to (`CAP` bits while the set ends within [`CAP`]).
pub(super) struct Binds {
    pub(super) base: usize,
    pub(super) count: usize,
    pub(super) contiguous: bool,
    pub(super) objs: Table<usize, 0>,
    pub(super) width: usize,
    pub(super) bits: Table<u64, { INLINE * CAP / 64 }>,
}

impl Binds {
    fn row(&self, by: usize) -> Option<usize> {
        if self.contiguous {
            let r = by.checked_sub(self.base)?;
            (r < self.count).then_some(r)
        } else {
            self.objs.iter().position(|&x| x == by)
        }
    }

    /// Word `obj / 64` of row `by`.
    pub(super) fn word(&self, by: usize, obj: usize) -> Option<usize> {
        let row = self.row(by)?;
        let w = obj.checked_div(64).filter(|&w| w < self.width)?;
        row.checked_mul(self.width)?.checked_add(w)
    }

    pub(super) fn has(&self, by: usize, obj: usize) -> bool {
        let Some(&w) = self.word(by, obj).and_then(|at| self.bits.get(at)) else { return false };
        w & (1u64 << (obj % 64)) != 0
    }
}

impl UniqueRegistry for Uniq<'_> {
    fn find(&self, name: &[u8], version: &[u8]) -> Option<SymFound> {
        let space = self.space;
        let mine = |f: &SymFound, own_pending: bool| self.nodes.get(f.obj).is_some_and(|nd| !nd.gone.get() && (own_pending || !nd.loading.get()) && nd.ns.get() == space);
        if space != 0 {
            // No start-time binding outside the base namespace: a miss is looked up in the scope.
            return self.table.find_where(name, version, self.tag, mine);
        }
        self.table.find_where(name, version, self.tag, mine).or_else(|| {
            let want = if version.is_empty() { Want::Default } else { Want::Version(version) };
            let f = symbols::lookup(self.syms, symbols::Scope::global(self.start), &Request::new(name, want), &mut symbols::ScopeOrder).ok()??;
            (f.def.st.bind() == STB_GNU_UNIQUE).then_some(f)
        })
    }
    fn record(&mut self, name: &[u8], version: &[u8], found: SymFound) -> Result<(), LookupError> {
        self.table.record(name, version, found, self.tag)
    }
    fn bound(&mut self, by: usize, found: &SymFound) {
        let Some(b) = self.binds.as_deref_mut() else { return };
        if found.obj != by
            && let Some(w) = b.word(by, found.obj).and_then(|at| b.bits.get_mut(at)) {
                *w |= 1u64 << (found.obj % 64);
            }
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::as_conversions
)]
mod tests {
    use super::{SymFound, Unique};
    use niji_ld::elf::Sym;
    use niji_ld::symbols::Def;

    fn sym_found(obj: usize, val: u64) -> SymFound {
        let st = Sym { name: 0, info: 0x1a, other: 0, shndx: 1, value: val, size: 4 };
        SymFound { obj, def: Def { sym: val as u32, st, version: 1, hidden: false } }
    }

    /// s27_1_g_0: loader `Unique` open-addressed hash table scales across thousands of symbols,
    /// isolates pending Pass 2 tags, preserves duplicate-key namespace filtering order, and
    /// cleanly rebuilds buckets on `truncate`, `purge_tag`, `purge_obj`, and `purge_pending`.
    #[test]
    fn s27_1_g_0_loader_unique_hash_pending_commit_and_purge() {
        let mut u = Unique::new_for_test();
        let names: std::vec::Vec<std::vec::Vec<u8>> = (0..1200).map(|k| std::format!("_ZN6loader6unique{k}E").into_bytes()).collect();
        for (k, n) in names.iter().enumerate() {
            let ver: &[u8] = if k % 3 == 0 { b"V1" } else { b"" };
            u.record(n, ver, sym_found(k % 5, k as u64), 0).unwrap();
        }
        assert_eq!(u.live, 1200);
        assert!(u.bucket_cap.is_power_of_two() && u.bucket_cap >= u.live * 2);

        // Duplicate key in a second namespace (obj 10 vs obj 0): keep filter picks each accurately.
        u.record(&names[0], b"V1", sym_found(10, 9999), 0).unwrap();
        assert_eq!(u.find_where(&names[0], b"V1", 0, |f, _| f.obj < 5), Some(sym_found(0, 0)));
        assert_eq!(u.find_where(&names[0], b"V1", 0, |f, _| f.obj == 10), Some(sym_found(10, 9999)));

        // Pending Pass 2 tags: tag 7 visible only to tag 7 until committed; tag 9 purged on unwind.
        let mark = u.len();
        for k in 0..200usize {
            let name = std::format!("_ZN4pend7sym{k}E").into_bytes();
            let tag = if k < 120 { 7 } else { 9 };
            let obj = if k < 120 { 20 } else { 21 };
            u.record(&name, b"", sym_found(obj, k as u64), tag).unwrap();
        }
        assert_eq!(u.find_where(b"_ZN4pend7sym10E", b"", 0, |_, _| true), None);
        assert_eq!(u.find_where(b"_ZN4pend7sym10E", b"", 7, |_, _| true), Some(sym_found(20, 10)));
        assert_eq!(u.find_where(b"_ZN4pend7sym150E", b"", 7, |_, _| true), None);
        assert_eq!(u.find_where(b"_ZN4pend7sym150E", b"", 9, |_, _| true), Some(sym_found(21, 150)));

        let mut owners = std::vec::Vec::new();
        u.commit_tag(7, |obj| owners.push(obj));
        assert_eq!(owners.len(), 120);
        assert_eq!(u.find_where(b"_ZN4pend7sym10E", b"", 0, |_, _| true), Some(sym_found(20, 10)));

        u.purge_tag_set(9, &[21]);
        assert_eq!(u.find_where(b"_ZN4pend7sym150E", b"", 9, |_, _| true), None);
        assert_eq!(u.find_where(b"_ZN4pend7sym10E", b"", 0, |_, _| true), Some(sym_found(20, 10)));

        // Purge by object invalidates obj 20 while keeping all 0..1200 committed rows reachable.
        u.purge_obj(20);
        assert_eq!(u.find_where(b"_ZN4pend7sym10E", b"", 0, |_, _| true), None);
        for (k, n) in names.iter().enumerate() {
            let ver: &[u8] = if k % 3 == 0 { b"V1" } else { b"" };
            assert_eq!(u.find_where(n, ver, 0, |f, _| f.obj < 5), Some(sym_found(k % 5, k as u64)), "row {k}");
        }

        // Pending entry purged by purge_pending (fork abandonment).
        u.record(b"_ZN4fork4pendE", b"", sym_found(30, 1), 42).unwrap();
        u.purge_pending();
        assert_eq!(u.find_where(b"_ZN4fork4pendE", b"", 42, |_, _| true), None);

        // Truncate rolls back to mark and leaves earlier entries searchable.
        u.truncate(mark);
        assert_eq!(u.len(), mark);
        assert_eq!(u.find_where(&names[1199], b"", 0, |_, _| true), Some(sym_found(1199 % 5, 1199)));
        u.release_for_test();
    }
}
