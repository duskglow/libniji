//! `ld.so`'s `dlopen` (phase 14 DL-16a `DL-DLOPEN-LOAD`; plan/ph14/dl-16-dlopen.md §1, §3, §4;
//! D-27.34). The C library's `dlopen` reaches [`entry`] through `StartInfo::dlopen` with the name,
//! the mode and its caller's return address.
//!
//! * **State.** One [`Loader`] in a private anonymous mapping made at the first call (nothing at
//!   start: `link` only records a few words per object). It holds every object as the relocator
//!   sees it (the start-time objects read again from their memory images, as `link` read them),
//!   their lookup views, the link-map nodes (the public `struct link_map` prefix first), the global
//!   scope, and two arenas (paths, dependency lists) that grow by generations never moved
//!   ([`Arena`], DL-PROCESS-OBJECTS). A new set is linked in with one Release
//!   store; `dlclose` ([`close_entry`], DL-17) unlinks what it unloads.
//! * **Locks.** The writer lock [`CALL`], re-entrant for its owner (a constructor may call
//!   `dlopen`), held for the whole call; inside it [`STATE`] while the call changes the loader's
//!   state, which `fork` waits for (DL-16c). `STATE` is released before any IFUNC resolver or
//!   constructor runs. Readers take neither (`super::readers`); the lock order is written at [`CALL`].
//! * **A new set.** The name is found (the caller's object as requester), every object of the set
//!   is opened, checked ([`niji_ld::dlopen::check`]), identified by (`st_dev`, `st_ino`) and
//!   mapped; versions are checked; pass 1 of the relocation resolves every reference of the whole
//!   set without running foreign code; only then pass 2 runs the IFUNC resolvers (ruling #5125), the
//!   RELRO pages are protected, the set is published, and the constructors run in
//!   `init::init_order`. Any failure before publication unmaps every new object and leaves the
//!   loader as it was, with one dlerror text set.
//!
//! * **Unloading** (DL-17, design in handoff/DL-DLCLOSE.md; probe `== close`). `dlclose` drops one
//!   open; an object stays while it is initial, `nodelete`, open, pinned by a pending C++
//!   `thread_local` destructor ([`pin_entry`]), or reachable from such an object through its
//!   dependencies and its relocations' bindings ([`live_set`]). The others run their
//!   finalisers (the reverse of the constructor log; `DT_FINI_ARRAY` backwards, then `DT_FINI`)
//!   holding `CALL` only, still published; then they are unpublished under `STATE` and unmapped once
//!   every reader that may have seen them has left ([`reclaim`]); a slot is reused after that.
//!
//! * **Lazy binding** (start-time and `RTLD_LAZY`, D-27.121): eligible `JUMP_SLOT` entries wait for
//!   their first call ([`lazy`]); `LD_BIND_NOT` resolves on every call without updating the slot.

use super::{array_words, c_string, dyn_string, env_entries, image_view, ld_entries, own_object, read_auxv, read_cache, report_nonshared, LazyMode, ProcImage, SysMapper};
use super::table::{Arena, Gens, Grown, MemoMap, Records, Spill, Table, Wide, ZeroValid, INLINE};
use super::{AT_FDCWD, AUXV_WORDS_MAX, INITIAL_TAIL, MAP_ANONYMOUS_I32, MAP_PRIVATE_I32, START_INTERP, START_N, START_ARGS, START_ORIGIN, START_PAGE, START_RUN_PATH};
use crate::{conv, dlerr, raw, tb};
use core::cell::{Cell, UnsafeCell};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize};
use niji_kernel::auxv::Auxv;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY};
use niji_ld::arch::{Arch, Native};
use niji_ld::cache::Cache;
use niji_ld::dlopen::{self as dl, Mode, Refusal};
use niji_ld::elf::{dt, pt, STB_GNU_UNIQUE};
use niji_ld::reloc::{self, Obj, Objects, RelocError, VersionError};
use niji_ld::search::{self, Ctx, PathBuf, PlatformRef, Scope, Via};
use niji_ld::symbols::{self, Found as SymFound, LookupError, Object, Request, UniqueRegistry, Want};
use niji_ld::tls::{self as ltls, Module, Placed};
use niji_ld::{init, map, start};

/// The object tables' entries in place (their generation 0: the link-map nodes in `ld.so`'s data,
/// the object records, the readers' table, the lock-held lists and the stack scratch). Past it each
/// table grows by generations ([`OBJ_GENS`], DL-PROCESS-OBJECTS part 2, audit HL-3): memory is the
/// only bound on the objects a process holds. The start-time objects stay below it (the start
/// writes their nodes before any loader exists).
pub(super) const CAP: usize = 512;
/// Generations of the object tables past [`CAP`]: indices fit 32 bits (`CAP << OBJ_GENS` = 2^32,
/// past the mappings the kernel lets a process hold: every object takes two or more).
pub(super) const OBJ_GENS: usize = 23;
/// An object index as stored (dependency lists, the constructor log, roots); indices fit 32 bits.
fn ix32(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}
/// A stored index as an index.
fn ix(i: u32) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}
/// An index of a new object relative to its set's first, for `init::init_order`'s edges.
#[derive(Clone, Copy)]
struct Rel(u32);
impl From<Rel> for usize {
    fn from(r: Rel) -> usize {
        ix(r.0)
    }
}
/// One `dlopen` adds any number of new objects (DL-DLOPEN-NEW-OBJECTS): its per-object tables
/// ([`Binds`], [`Ctors`], the pass-2 marks, the dependency edges and the init walk, the new TLS
/// modules) hold their first [`INLINE`] entries in place and spill to a mapping beyond that,
/// reserved before anything is published; the only failure left is that mapping's,
/// `<file>: cannot allocate memory`.
const NO_MEMORY: &[u8] = b": cannot allocate memory";
/// [`Found::Full`]'s text when an arena cannot grow (DL-PROCESS-OBJECTS: memory is the only bound).
const NO_ROOM: &[u8] = b"cannot allocate memory";
/// Dependency edges between one call's new objects held in place (a set of a few dozen objects
/// has a few hundred).
const EDGES_INLINE: usize = 256;
/// The path arena's bytes in place (its generation 0, in the loader's mapping); later generations
/// double, each mapped at its first use and never moved: the paths of every object the process holds
/// (DL-PROCESS-OBJECTS, audit HL-5). `l_name`, `dlpi_name` and `dli_fname` point into it.
const NAMES: usize = 128 * 1024;
/// Generations of the path arena past the one in place (its offsets fit 32 bits: 4 GiB of paths,
/// past the mappings the kernel lets a process hold for that many objects).
const NAMES_GENS: usize = 15;
type Names = Arena<u8, NAMES, NAMES_GENS>;
/// The dependency-list arena's entries in place (generation 0), then generations as for the paths:
/// every object's dependencies and recorded bindings, however many.
const DEPS: usize = 16 * 1024;
const DEPS_GENS: usize = 18;
type Deps = Arena<u32, DEPS, DEPS_GENS>;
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
struct Unique {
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
    const fn new_for_test() -> Self {
        Self {
            entries: MapStack::new_for_test(),
            bytes: MapStack::new_for_test(),
            buckets: Wide::new(),
            bucket_cap: 0,
            live: 0,
        }
    }

    #[cfg(test)]
    fn release_for_test(&mut self) {
        self.entries.release_for_test();
        self.bytes.release_for_test();
        self.buckets.release();
        self.bucket_cap = 0;
        self.live = 0;
    }

    fn len(&self) -> usize {
        self.entries.items().len()
    }

    /// Ensure `buckets` holds at least `next_live` entries at load factor <= 0.5.
    fn ensure_buckets(&mut self, next_live: usize) -> bool {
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
    fn rebuild_buckets(&mut self) {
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

    fn truncate(&mut self, n: usize) {
        if let Some(e) = self.entries.items().get(n) {
            let at = e.at;
            self.entries.truncate(n);
            self.bytes.truncate(at);
            self.rebuild_buckets();
        }
    }

    fn find_where(&self, name: &[u8], version: &[u8], my_tag: u64, keep: impl Fn(&SymFound, bool) -> bool) -> Option<SymFound> {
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

    fn record(&mut self, name: &[u8], version: &[u8], found: SymFound, pending_tag: u64) -> Result<(), LookupError> {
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
    fn committed_owners(&self, from: usize) -> impl Iterator<Item = usize> + '_ {
        self.entries.items().get(from..).unwrap_or(&[]).iter().filter(|e| e.alive && e.pending_tag == 0).map(|e| e.found.obj)
    }

    /// Commit every alive entry recorded under `tag` and report each defining object.
    fn commit_tag(&mut self, tag: u64, mut on_owner: impl FnMut(usize)) {
        for e in self.entries.items_mut() {
            if e.alive && e.pending_tag == tag {
                e.pending_tag = 0;
                on_owner(e.found.obj);
            }
        }
    }

    /// Invalidate entries recorded under `tag` or defined by objects in `base..k`.
    fn purge_tag(&mut self, tag: u64, base: usize, k: usize) {
        let mut removed = false;
        for e in self.entries.items_mut() {
            if e.alive && ((tag != 0 && e.pending_tag == tag) || (base..k).contains(&e.found.obj)) {
                e.alive = false;
                removed = true;
            }
        }
        if removed {
            self.rebuild_buckets();
        }
    }

    /// Invalidate entries defined by object `obj`.
    fn purge_obj(&mut self, obj: usize) {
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
    fn purge_pending(&mut self) {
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
struct MapStack<T> {
    at: usize,
    len: usize,
    cap: usize,
    _t: core::marker::PhantomData<T>,
}

impl<T: Copy> MapStack<T> {
    #[cfg(test)]
    const fn new_for_test() -> Self {
        Self { at: 0, len: 0, cap: 0, _t: core::marker::PhantomData }
    }

    #[cfg(test)]
    fn release_for_test(&mut self) {
        if self.at != 0 {
            let size = size_of::<T>().max(1);
            let bytes = self.cap.saturating_mul(size).next_multiple_of(4096);
            let _ = raw::munmap(self.at, bytes);
            (self.at, self.len, self.cap) = (0, 0, 0);
        }
    }

    /// Room for `extra` more items; `false` when the mapping cannot be made or grown.
    fn reserve(&mut self, extra: usize) -> bool {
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

    fn items_mut(&mut self) -> &mut [T] {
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

    fn items(&self) -> &[T] {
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

    fn try_extend(&mut self, more: &[T]) -> bool {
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

    fn truncate(&mut self, n: usize) {
        self.len = self.len.min(n);
    }
}
/// `SHN_ABS` (ELF gABI): an absolute symbol, not moved by the load bias.
const SHN_ABS: u16 = 0xfff1;

/// The object records (`Obj` or `Object`) as two copies (DL-PROCESS-OBJECTS part 2): the published
/// ones in never-moved generations (generation 0 the array in place), which [`View`] reads without
/// a lock, and, once the process holds more than [`CAP`] objects, a contiguous lock-held copy of
/// every record, which the relocator and the lookups take as one slice. Within [`CAP`] the array in
/// place is both, as before. All-zero is the empty table.
#[repr(C)]
struct Recs<T: Copy> {
    published: Grown<MaybeUninit<T>, CAP, OBJ_GENS>,
    wide: UnsafeCell<Records<T>>,
}

impl<T: Copy> Recs<T> {
    /// Records `0..k`; every caller passes a `k` whose records are written (the loaded objects and
    /// the attempt's new ones, written before `k` is advanced). Empty when they are not.
    fn upto(&self, k: usize) -> &[T] {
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
    fn reserve(&self, len: usize, written: usize) -> bool {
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
    fn set(&self, i: usize, v: T) {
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
    fn addr_in(at: usize, i: usize) -> usize {
        Grown::<MaybeUninit<T>, CAP, OBJ_GENS>::addr_in(at.wrapping_add(core::mem::offset_of!(Recs<T>, published)), i)
    }
}

/// `objs[..k]` of the loader's object records (a field borrow, so another field may be borrowed
/// mutably beside it).
fn objs_of<'l>(objs: &'l Recs<Obj<'static>>, k: usize) -> &'l [Obj<'static>] {
    objs.upto(k)
}

/// `syms[..k]`, as [`objs_of`].
fn syms_of<'l>(syms: &'l Recs<Object<'static>>, k: usize) -> &'l [Object<'static>] {
    syms.upto(k)
}

/// The unique table as one lookup sees it: an entry recorded by this loader, or else the start's
/// binding, which is the first unique definition in the start's global scope (the start bound every
/// reference in that order); it is not recorded, so nothing is copied at the first `dl*` call.
struct Uniq<'a> {
    table: &'a mut Unique,
    syms: &'a [Object<'static>],
    start: &'a [usize],
    /// A `dlopen`'s record of its relocations' bindings (DL-17); `None` for a lookup (`dlsym`).
    binds: Option<&'a mut Binds>,
    /// The namespace whose entries count (DL-22), and the nodes that say which namespace a
    /// definer is in: each namespace has its own table (the entries of one table, filtered).
    space: u16,
    nodes: &'a Nodes,
    /// Pending `load_set` tag (`0` for committed `dlsym`/`lazy` lookups).
    tag: u64,
}

/// The bindings one `dlopen`'s relocations made (DL-17): per new object (index - `base`), a row of
/// `width` words with a bit per object it bound to (`CAP` bits while the set ends within [`CAP`]).
struct Binds {
    base: usize,
    width: usize,
    bits: Table<u64, { INLINE * CAP / 64 }>,
}

impl Binds {
    /// Word `obj / 64` of row `by`.
    fn word(&self, by: usize, obj: usize) -> Option<usize> {
        let row = by.checked_sub(self.base)?;
        let w = obj.checked_div(64).filter(|&w| w < self.width)?;
        row.checked_mul(self.width)?.checked_add(w)
    }

    fn has(&self, by: usize, obj: usize) -> bool {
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

const DT_SONAME: u64 = 14;
const DT_RPATH: u64 = 15;
const DT_RUNPATH: u64 = 29;
const S_IFMT: u32 = 0o170_000;
const S_IFDIR: u32 = 0o040_000;
const S_IFREG: u32 = 0o100_000;
const MAP_NORESERVE_I32: i32 = 0x4000;
const FUTEX_WAIT_PRIVATE: i64 = 128;
const FUTEX_WAKE_PRIVATE: i64 = 129;

/// One object's link map: `<link.h>`'s public `struct link_map` prefix, then libniji's own fields.
/// All-zero is a valid value (the loader's mapping starts zeroed).
#[repr(C)]
struct Node {
    /// `l_addr`: the load bias.
    l_addr: Cell<usize>,
    /// `l_name`: the NUL-terminated name (`""` for the program).
    l_name: Cell<usize>,
    /// `l_ld`: the run-time address of the dynamic section.
    l_ld: Cell<usize>,
    /// `l_next`: the next node, published with Release.
    l_next: AtomicUsize,
    /// `l_prev`.
    l_prev: AtomicUsize,
    /// The file's identity (start-time program: `u64::MAX`).
    dev: Cell<u64>,
    ino: Cell<u64>,
    /// The mapped range [`lo`, `hi`): which object a caller address is in.
    lo: Cell<usize>,
    hi: Cell<usize>,
    /// Direct `dlopen` calls holding it (saturating, DL-17 reads it).
    opens: Cell<u32>,
    /// Pending C++ `thread_local` destructors of any thread registered with an address in it
    /// ([`pin_entry`], spec s1_2_c_6): it stays loaded while any is left.
    pins: Cell<u32>,
    /// Never unloaded (initial, `RTLD_NODELETE`, `DF_1_NODELETE`, or `opens` or `pins` saturated).
    nodelete: Cell<bool>,
    /// In the global scope.
    global: Cell<bool>,
    /// Its link-map namespace (DL-22, D-27.110; 0 the base one): in the padding before `deps`.
    ns: Cell<u16>,
    /// Its dependencies (indices), a span of the dependency arena.
    deps: Cell<(u32, u32)>,
    /// Its path (a span of the path arena, NUL after it): `$ORIGIN` and messages.
    path: Cell<(u32, u32)>,
    /// Reserved capacity in the dependency arena for `binds` (fits in alignment padding before `fini`).
    binds_cap: Cell<u32>,
    /// Its finalisation words: `DT_FINI_ARRAY` address and length, `DT_FINI`.
    fini: Cell<[u64; 3]>,
    /// A `dlopen`ed object's read-only file mapping (address, length), which its `Obj` reads.
    file: Cell<(usize, usize)>,
    /// A `dlopen`ed object's reservation (base, span): what DL-17 (and a failed attempt) unmaps.
    reserve: Cell<(u64, u64)>,
    /// A `dlopen`ed object: the root of the call that loaded it, whose local scope it was relocated
    /// with (`RTLD_NEXT` and `RTLD_DEFAULT` from it search that scope, probe P-5); itself once that
    /// root is unloaded.
    root: Cell<u32>,
    /// The objects its relocations bound to outside itself (indices), a span of the dependency
    /// arena: they stay loaded while it does (DL-17, probe `== close` C-3).
    binds: Cell<(u32, u32)>,
    /// `dlclose` (or the exit) is running its finalisers (DL-17).
    finalising: Cell<bool>,
    /// Unloaded (DL-17): out of the chain, the scopes and the readers' table; its memory is
    /// unmapped and the slot reusable once `freed`.
    gone: Cell<bool>,
    freed: Cell<bool>,
    /// Reserved by an in-flight `dlopen` while Pass 2 IFUNC resolvers run outside `STATE`.
    loading: Cell<bool>,
}

/// The loader's state (module documentation). Every mutable field uses interior mutability so
/// writers hold `&Loader` (never `&mut Loader`), avoiding aliasing with lock-free readers.
#[repr(C)]
struct Loader {
    /// Objects loaded (`objs[..n]`, `syms[..n]` initialised).
    n: Cell<usize>,
    /// Entries of `global`.
    n_global: Cell<usize>,
    /// The start-time objects (`ld.so` included when it joined at adoption), and how many of them
    /// are global: the start's own global scope, `global[..n_start_global]`.
    n_start: Cell<usize>,
    n_start_global: Cell<usize>,
    /// The namespace's `STB_GNU_UNIQUE` table (plan §2): the first definition bound for a (name,
    /// version) is every later binding's.
    unique: UnsafeCell<Unique>,
    /// The namespace the `dlopen` or `dlmopen` in progress loads into (DL-22; 0 otherwise): the
    /// objects it matches by name or file are this namespace's and the shared ones ([`Loader::shared`]).
    space: Cell<u16>,
    /// `dlopen`ed objects whose constructors started, in that order (destructors run backwards).
    n_log: AtomicUsize,
    log: UnsafeCell<Spill<u32, CAP>>,
    global: UnsafeCell<Spill<usize, CAP>>,
    /// The link-map nodes: the first [`CAP`] in [`NODES`] (DL-23), then the directory of their
    /// later generations.
    nodes: Nodes,
    objs: Recs<Obj<'static>>,
    syms: Recs<Object<'static>>,
    /// The readers' table's generations past its static [`CAP`] entries (`super::readers`).
    readers: Gens<CAP, OBJ_GENS>,
    /// Objects every table and the scratch of `dlclose` and the exit have room for ([`grow_to`];
    /// below [`CAP`]: [`CAP`]).
    room: Cell<usize>,
    /// [`Scratch`]'s address once the count passed [`CAP`] (0: not made).
    scratch: Cell<usize>,
    /// Finalisers of a `dlclose` or the exit past a [`Finis`]'s [`CAP`] in place: entries
    /// `0..fin_top` belong to the calls in progress (nested by a destructor's `dlclose`, last in
    /// first out). Never moved: [`Finis::run`] reads them without the loader.
    fin: Grown<Fin, CAP, OBJ_GENS>,
    fin_top: Cell<usize>,
    /// The dependency lists (`Node::deps`, `Node::binds`) and the paths (`Node::path`): spans of
    /// arenas that grow by generations never moved ([`Arena`]); their tops are the attempt marks.
    deps: Deps,
    names: Names,
    /// The static surplus's places for `dlopen`ed modules (DL-16d).
    surplus: UnsafeCell<ltls::Surplus<super::Places>>,
    /// `__niji_thread_walk`'s address once looked up (0: not yet).
    thread_walk: Cell<usize>,
    /// The C library's object index once the first load into a namespace other than the base one
    /// looked it up (0: not yet, or none; index 0 is the program): [`Loader::shared`] (DL-22).
    libc: Cell<usize>,
    /// `__niji_owner_unload`'s address once looked up (0: not yet).
    owner_unload: Cell<usize>,
    /// The TLS module IDs of `dlopen`ed modules (DL-17: an unloaded module's ID is reused).
    ids: UnsafeCell<ltls::ModuleIds>,
    /// The free bits of module IDs past the ones `ids` holds (DL-PROCESS-OBJECTS part 3), grown by
    /// the `dlopen` that takes such an ID ([`tls_room_past`]).
    ids_more: UnsafeCell<Wide<u64>>,
    /// Unloaded objects still mapped: (index, whether the reader parity flipped since it was
    /// unpublished; [`reclaim`]).
    n_retired: Cell<usize>,
    retired: UnsafeCell<Spill<(u32, bool), CAP>>,
    /// Freed slots below `n` (unloaded, unmapped, their grace period over): a new set that fits in
    /// a run of them goes there instead of the top ([`settle`]).
    holes: Cell<usize>,
    /// Count of slots currently reserved in flight (`loading == true`) during Pass 2 IFUNC resolution.
    n_loading: Cell<usize>,
    /// A set went below the top at least once: index order is no longer load order, so the chain's
    /// tail is found by walking it ([`chain_tail`]).
    reordered: Cell<bool>,
    /// Monotonic counter incremented on every set publication (detects nested Pass 2 publications).
    publish_seq: Cell<u64>,
    /// Monotonic non-zero tag assigned to each `load_set` attempt's pending `STB_GNU_UNIQUE` rows.
    unique_tag: Cell<u64>,
    /// The program's `$ORIGIN` (DL-RUNPATH, [`program_origin`]): `origin[..origin_len]`, published
    /// once (`origin_len` 0: not known); `origin_tried` once looked up.
    origin_tried: Cell<bool>,
    origin_len: AtomicUsize,
    origin: UnsafeCell<[u8; search::PATH_MAX]>,
}

/// One finaliser entry of a [`Finis`] past its [`CAP`] in place.
#[derive(Clone, Copy)]
#[repr(C)]
struct Fin {
    call: [u64; 3],
    range: (usize, usize),
    idx: u32,
}
impl ZeroValid for Fin {}

/// The scratch of the calls that run past [`CAP`] objects (`dlclose`'s live set and unload list, the
/// exit's order, a new set's scope, `dlsym`'s scope), in a mapping of its own made by the `dlopen`
/// that first passes [`CAP`] and sized by every `dlopen` that grows the count ([`grow_to`]), so
/// `dlclose` and the exit never allocate. Within [`CAP`] the stack arrays serve, as before. Taken
/// only by the lock holder, non-recursively ([`with_scratch_mut`]).
struct Scratch {
    keep: Wide<bool>,
    stack: Wide<u32>,
    set: Wide<bool>,
    out: Wide<u32>,
    local: Wide<u32>,
    scope: Wide<usize>,
    seen: Wide<bool>,
    pos: Wide<u32>,
    unit: Wide<u32>,
    rank: Wide<u32>,
    logged: Wide<u32>,
    order: Wide<u32>,
    walk: Wide<init::ExitWalk>,
}

impl Scratch {
    fn reserve(&mut self, n: usize) -> bool {
        self.keep.reserve(n) && self.stack.reserve(n) && self.set.reserve(n) && self.out.reserve(n) && self.local.reserve(n) && self.scope.reserve(n) && self.seen.reserve(n) && self.pos.reserve(n) && self.unit.reserve(n) && self.rank.reserve(n) && self.logged.reserve(n) && self.order.reserve(n) && self.walk.reserve(n)
    }
}

/// Run `f` with the loader's [`Scratch`] (`None` while the count never passed [`CAP`]). The caller
/// holds `STATE` and calls this non-recursively, before any foreign code runs, so the borrow ends
/// when `f` returns.
fn with_scratch_mut<R>(l: &Loader, f: impl FnOnce(Option<&mut Scratch>) -> R) -> R {
    let at = l.scratch.get();
    if at == 0 {
        return f(None);
    }
    // UNSAFE(slice): the loader's scratch in its own mapping.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a private read-write mapping of `size_of::<Scratch>()` bytes, page
    // aligned, made by `grow_to` and never unmapped; all-zero is a valid `Scratch` (empty buffers).
    // Only the `STATE` lock holder calls this, non-recursively, and the borrow ends when `f` returns.
    let s = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<Scratch>(at) };
    f(Some(s))
}

/// Scope entries kept on the stack for `dlsym` and lazy binding before spilling to [`Scratch`].
const SMALL_SCOPE: usize = 32;

/// Ensure [`Scratch::scope`] and [`Scratch::local`] hold at least `n` entries when `n` exceeds
/// [`SMALL_SCOPE`]. Called under `STATE`.
#[cold]
#[inline(never)]
fn ensure_scope_scratch(l: &Loader, n: usize) -> bool {
    if n <= SMALL_SCOPE {
        return true;
    }
    if l.scratch.get() == 0 {
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
        let Ok(at) = raw::mmap(0, size_of::<Scratch>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0) else {
            return false;
        };
        l.scratch.set(at);
    }
    with_scratch_mut(l, |s| s.is_some_and(|s| s.scope.reserve(n) && s.local.reserve(n)))
}

/// `n` entries of scratch filled with `fill`: `inline` (the stack array within [`CAP`]) when it holds
/// them, else the loader's reserved buffer; empty when neither has the room (not reached: every
/// `dlopen` that grows the count reserves it first).
fn room<'a, T: ZeroValid>(inline: &'a mut [T], wide: Option<&'a mut Wide<T>>, n: usize, fill: T) -> &'a mut [T] {
    let s = if n <= inline.len() { inline.get_mut(..n) } else { wide.and_then(|w| w.slice_mut(n)) };
    let s = s.unwrap_or(&mut []);
    s.fill(fill);
    s
}

/// The loader's address (0: not made yet).
static LOADER: AtomicUsize = AtomicUsize::new(0);

/// Words of [`NODES`].
const NODE_WORDS: usize = CAP * size_of::<Node>() / 8;
const _: () = assert!(size_of::<Node>().is_multiple_of(8) && core::mem::align_of::<Node>() <= 64);

/// Entries of `ld.so`'s table of thread-local modules ([`thread_mods_head`]) held before the nodes.
pub(super) const MODS_HEAD: usize = 16;
const _: () = assert!((MODS_HEAD * 5 * 8).is_multiple_of(64));

/// The storage of every link-map node (DL-23): in `ld.so`'s own zero-filled data rather than in the
/// loader's mapping, so the start fills the start-time objects' public `struct link_map` prefix
/// ([`start_node`]) for the debugger rendezvous before any `dlopen`, and a node's address (an
/// object's handle and link map) is the same from the start to the exit. Only the pages the start
/// writes are touched (a node is under 200 bytes). The first [`MODS_HEAD`] entries of the
/// thread-local module table come first: the build places this table first in `ld.so`'s `.lbss`,
/// on the page the end of `.bss` already shares, so a start writes its first nodes and its first
/// thread-local modules there, not on new pages.
#[repr(C, align(64))]
struct NodeSpace {
    mods: [[AtomicU64; 5]; MODS_HEAD],
    nodes: [AtomicU64; NODE_WORDS],
}

static NODES: NodeSpace = NodeSpace { mods: [const { [const { AtomicU64::new(0) }; 5] }; MODS_HEAD], nodes: [const { AtomicU64::new(0) }; NODE_WORDS] };

/// Node 0's address (64-byte aligned); node `i` is `size_of::<Node>()` bytes further per index.
fn nodes_base() -> usize {
    core::ptr::from_ref(&NODES.nodes).expose_provenance()
}

/// The first [`MODS_HEAD`] entries of `ld.so`'s table of thread-local modules (`super::thread_mod`).
pub(super) fn thread_mods_head() -> &'static [[AtomicU64; 5]; MODS_HEAD] {
    &NODES.mods
}

// A node is 176 bytes, as before the tables grew: generation 0 is the same bytes.
const _: () = assert!(size_of::<Node>() == 176);

/// The nodes in [`NODES`] (generation 0), for [`Nodes`] and the start.
fn gen0_nodes() -> &'static [Node; CAP] {
    // UNSAFE(slice): the link-map nodes in `ld.so`'s data.
    #[allow(unsafe_code)]
    // SAFETY: NODES.nodes is a zero-filled, 64-byte aligned array of CAP Nodes (all-zero is a valid
    // Node; every field uses interior mutability `Cell`/`AtomicUsize`, so a shared reference never
    // aliases lock-free readers reading published fields).
    unsafe { &*core::ptr::with_exposed_provenance::<[Node; CAP]>(nodes_base()) }
}

/// The loader's view of the link-map nodes (DL-PROCESS-OBJECTS part 2): the first [`CAP`] in
/// [`NODES`], then generations never moved ([`Gens`]), so a node's address (a handle, a link map)
/// stays valid for the process. Accessed only via shared `&Node` references (interior mutability)
/// so writers under `STATE` never alias lock-free readers. All-zero is the view with no later
/// generation.
#[repr(C)]
struct Nodes {
    gens: Gens<CAP, OBJ_GENS>,
}

impl Nodes {
    /// Node `i`'s address, 0 when its generation is not mapped.
    fn addr(&self, i: usize) -> usize {
        self.gens.at(nodes_base(), size_of::<Node>(), i)
    }

    /// The index of the node at `addr`.
    fn index_of(&self, addr: usize) -> Option<usize> {
        self.gens.index(nodes_base(), size_of::<Node>(), addr)
    }

    /// Room for nodes `0..len`.
    fn reserve(&self, len: usize) -> bool {
        len <= CAP || self.gens.reserve(size_of::<Node>(), len)
    }

    fn get(&self, i: usize) -> Option<&Node> {
        if i < CAP {
            return gen0_nodes().get(i);
        }
        let at = self.addr(i);
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): one node of a mapped generation.
        #[allow(unsafe_code)]
        // SAFETY: `at` is node `i` of a generation `reserve` mapped (read-write, page aligned, never
        // unmapped; a node is 176 bytes, so every one is 8-byte aligned); all-zero is a valid Node;
        // every field uses interior mutability, so shared references never alias lock-free readers.
        Some(unsafe { &*core::ptr::with_exposed_provenance::<Node>(at) })
    }

    /// Nodes `0..n` in order (as far as they are mapped).
    fn upto(&self, n: usize) -> impl Iterator<Item = &Node> + '_ {
        (0..n).map_while(|i| self.get(i))
    }
}

impl core::ops::Index<usize> for Nodes {
    type Output = Node;
    // Past every mapped node: the array's bounds check, as when the nodes were one array.
    #[allow(clippy::indexing_slicing)]
    fn index(&self, i: usize) -> &Node {
        match self.get(i) {
            Some(n) => n,
            None => &gen0_nodes()[i],
        }
    }
}

/// The name the start gave start-time object `k`'s link map ([`start_node`]), 0 when it linked none.
pub(super) fn start_name(k: usize) -> usize {
    if k >= CAP {
        return 0;
    }
    let at = nodes_base().wrapping_add(k.wrapping_mul(size_of::<Node>())).wrapping_add(core::mem::offset_of!(Node, l_name));
    // UNSAFE(slice): one word of a start-time node in `ld.so`'s data.
    #[allow(unsafe_code)]
    // SAFETY: `k < CAP`: the word is inside NODES.nodes (aligned: a usize field of a Node). The start wrote
    // it before any reader or `dlopen` ran, and nothing writes it again (`adopt_start` keeps a
    // linked node's prefix; slots are reused only past the start-time objects).
    unsafe { core::ptr::with_exposed_provenance::<usize>(at).read() }
}

/// The start's link map of start-time object `k` (DL-23; [`super::link`], before any `dlopen`, one
/// thread): its public prefix, with `l_prev` = `prev` (the previous link map's address, 0 for the
/// program's) and no `l_next` yet ([`link_next`]). `name` is a NUL-terminated string kept for the
/// process's lifetime. The node's address, or 0 when `k` is past the nodes ([`CAP`]).
pub(super) fn start_node(k: usize, l_addr: usize, name: usize, l_ld: usize, prev: usize) -> usize {
    let Some(node) = gen0_nodes().get(k) else { return 0 };
    node.l_addr.set(l_addr);
    node.l_name.set(name);
    node.l_ld.set(l_ld);
    node.l_prev.store(prev, Relaxed);
    node.l_next.store(0, Relaxed);
    core::ptr::from_ref(node).expose_provenance()
}

/// Link `next` after start-time node `k` (DL-23, [`super::link`], one thread).
pub(super) fn link_next(k: usize, next: usize) {
    if let Some(p) = gen0_nodes().get(k) {
        p.l_next.store(next, Release);
    }
}

/// The permanent address of start-time node `k` (its handle and link map), or `0` when `k >= CAP`.
pub(super) fn start_node_address(k: usize) -> usize {
    gen0_nodes().get(k).map_or(0, |n| core::ptr::from_ref(n).expose_provenance())
}

/// The start-time object index of `handle` in generation 0 (`NODES`), or `None`.
pub(super) fn start_handle_index(handle: usize) -> Option<usize> {
    let base = nodes_base();
    let step = size_of::<Node>();
    let off = handle.checked_sub(base)?;
    if !off.is_multiple_of(step) {
        return None;
    }
    let i = off.checked_div(step)?;
    (i < CAP).then_some(i)
}

/// A futex mutex re-entrant for its owner: `word` 0 free, 1 held, 2 held with waiters; the
/// holder's thread pointer and depth are written by the holder only.
struct Reentrant {
    word: AtomicU32,
    owner: AtomicUsize,
    depth: AtomicUsize,
}

impl Reentrant {
    const fn new() -> Reentrant {
        Reentrant { word: AtomicU32::new(0), owner: AtomicUsize::new(0), depth: AtomicUsize::new(0) }
    }

    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn futex(&self, op: i64, val: u32) {
        let addr = self.word.as_ptr().cast::<c_void>();
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `futex(2)`.
            unsafe { crate::ffi_sys::niji_sys_futex(addr, op, i64::from(val), core::ptr::null(), core::ptr::null_mut(), 0) };
    }

    fn lock(&self) {
        let me = tb::tp();
        if self.owner.load(Relaxed) == me {
            self.depth.store(self.depth.load(Relaxed).saturating_add(1), Relaxed);
            return;
        }
        if let Err(mut c) = self.word.compare_exchange(0, 1, Acquire, Relaxed) {
            if c != 2 {
                c = self.word.swap(2, Acquire);
            }
            while c != 0 {
                self.futex(FUTEX_WAIT_PRIVATE, 2);
                c = self.word.swap(2, Acquire);
            }
        }
        self.owner.store(me, Relaxed);
        self.depth.store(1, Relaxed);
    }

    fn unlock(&self) {
        let d = self.depth.load(Relaxed).saturating_sub(1);
        self.depth.store(d, Relaxed);
        if d != 0 {
            return;
        }
        self.owner.store(0, Relaxed);
        if self.word.swap(0, Release) == 2 {
            self.futex(FUTEX_WAKE_PRIVATE, 1);
        }
    }

    /// Whether the calling thread holds the lock (at any depth).
    fn held_by_caller(&self) -> bool {
        self.owner.load(Relaxed) == tb::tp()
    }

    /// In a `fork` child, whose only thread is the caller: free the lock when another thread (one
    /// that does not exist here) held it; the caller's own hold stays.
    fn reset_in_child(&self) {
        if self.owner.load(Relaxed) != tb::tp() {
            self.owner.store(0, Relaxed);
            self.depth.store(0, Relaxed);
            self.word.store(0, Relaxed);
        }
    }
}

// Lock order (plan/ph14/dl-16-dlopen.md §4, one rule for every story): the loader's writer lock
// [`CALL`] -> its state lock [`STATE`] -> DL-15's thread-list lock (`thread::list_lock`) -> the
// loader arena's lock (DL-19's dynamic blocks; the dlerror records take none) -> the C library's
// internal locks (heap, stdio, ...). A constructor runs holding `CALL` only, so it may call
// `malloc`, stdio, `pthread_create` and the loader itself (both locks are re-entrant); `fork`'s
// prepare step takes `STATE` before every library lock (`crate::fork::lock_all`). Readers take no
// lock (`super::readers`). Checked by crates/ld/tests/dlopen_concurrent.rs (constructors that call
// into the library and the loader; `fork` during another thread's `dlopen`).

/// The writer lock: held for a whole `dlopen` call, constructors included, so `dlopen`s run one at
/// a time (probe P-8: a second thread's `dlopen` waits for the first's constructors).
static CALL: Reentrant = Reentrant::new();
/// The state lock: held (inside `CALL`) only while a call changes the loader's state, which runs
/// no foreign code but IFUNC resolvers. `fork` takes it, so a child never sees half a change, and
/// never waits for a constructor (probe P-9: `fork` returns while another thread's constructor
/// runs, and the child can `dlopen`).
static STATE: Reentrant = Reentrant::new();

pub(super) mod dladdr;
pub(super) mod dlsym;
pub(super) mod lazy;

/// One reader's view of the published objects (plan §4 `read_section`, D-27.1, D-27.30). It reads
/// only what publication made final: the chain (`l_next`, Acquire), and each published node's
/// range, names and path, object and symbol tables, all written before the Release store that
/// linked them and not written again until the slot is reused (a failed attempt rewrites only
/// unpublished indices). `dlclose` ([`unload`]) unlinks a node by storing its predecessor's
/// `l_next` and leaves the node's own `l_next`, range and path as they were, so a reader standing
/// on it walks on to the live chain; the slot is reused only after every reader counted before
/// the unlink has left ([`reclaim`]). It never forms a reference to the [`Loader`] or a [`Node`],
/// whose other fields (`opens`, `global`, `gone`) the writer may change under the lock.
pub(super) struct View {
    at: usize,
}

/// Run `f` over the published objects without the writer lock (D-27.1), counted as a reader in
/// [`readers::read_section`](super::readers::read_section) (DL-17): nothing it may reach is
/// unmapped or its slot reused before it leaves. `f` must not wait for another thread. The process's
/// first loader call builds the loader's state under [`STATE`] (the lock every state change holds;
/// taking it without [`CALL`] keeps the lock order, as `fork` does); `None` when it cannot be
/// built, or when the calling thread holds [`STATE`] (a signal handler that interrupted the first
/// `dlopen` while it builds the state), whose re-entrant hold must not build a second one.
pub(super) fn read_section<R>(f: impl FnOnce(&View) -> R) -> Option<R> {
    let mut at = LOADER.load(Acquire);
    if at == 0 {
        if STATE.owner.load(Relaxed) == tb::tp() {
            return None;
        }
        STATE.lock();
        let made = loader().is_some();
        STATE.unlock();
        at = LOADER.load(Acquire);
        if !made || at == 0 {
            return None;
        }
    }
    Some(super::readers::read_section(|_| f(&View { at })))
}

/// [`View::find`] for a caller already inside a read section (`dl_iterate_phdr` in chain order):
/// `None` also when no loader state exists (nothing went below the top then).
pub(super) fn chain_find(pred: impl FnMut(usize) -> bool) -> Option<usize> {
    let at = LOADER.load(Acquire);
    if at == 0 {
        return None;
    }
    View { at }.find(pred)
}

impl View {
    /// Node `i`'s address (the handle and link map of object `i`): below [`CAP`] in [`NODES`], else
    /// one directory load (0: not mapped).
    #[inline(always)]
    pub(super) fn node_addr(&self, i: usize) -> usize {
        Gens::<CAP, OBJ_GENS>::at_in(self.node_dir(), nodes_base(), size_of::<Node>(), i)
    }

    /// Node `i`'s address, `None` when its generation is not mapped (within [`CAP`], no test).
    #[inline(always)]
    fn node_of(&self, i: usize) -> Option<usize> {
        if i < CAP {
            return Some(nodes_base().wrapping_add(i.wrapping_mul(size_of::<Node>())));
        }
        Some(self.node_addr(i)).filter(|&a| a != 0)
    }

    /// The address of the nodes' directory of later generations.
    fn node_dir(&self) -> usize {
        self.at.wrapping_add(core::mem::offset_of!(Loader, nodes))
    }

    /// The index of the node at `addr` outside generation 0, by the directory.
    #[inline(never)]
    fn index_past(&self, addr: usize) -> Option<usize> {
        Gens::<CAP, OBJ_GENS>::index_in(self.node_dir(), nodes_base(), size_of::<Node>(), addr)
    }

    /// The program's `$ORIGIN` once published ([`look_up_origin`]), else `None`.
    pub(super) fn program_origin(&self) -> Option<&'static [u8]> {
        let len_at = self.at.wrapping_add(core::mem::offset_of!(Loader, origin_len));
        // UNSAFE(slice): the published origin length in the loader's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: `self.at` is the loader's mapping, never unmapped; the field is an aligned AtomicUsize.
        let len = unsafe { &*core::ptr::with_exposed_provenance::<AtomicUsize>(len_at) }.load(Acquire);
        if len == 0 {
            return None;
        }
        let at = self.at.wrapping_add(core::mem::offset_of!(Loader, origin));
        // UNSAFE(slice): the published origin bytes in the loader's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: the first `len` bytes were written before `origin_len` was stored (Release, read
        // above with Acquire) and are never written again; the mapping is never unmapped.
        Some(unsafe { conv::bytes_at(at, len) })
    }

    /// A published, final field of node `i` (`off` from [`core::mem::offset_of`]).
    fn field<T: Copy + Default>(&self, i: usize, off: usize) -> T {
        let Some(node) = self.node_of(i) else { return T::default() };
        let at = node.wrapping_add(off);
        // UNSAFE(slice): one field of a published node in the loader's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: `i` came from the published chain: the node is in `ld.so`'s data or a generation
        // mapped before its publication, never unmapped (0 is no node: refused); `off` is a field's offset (aligned for `T`); the field was written before
        // the node's publication and not again (`unload` keeps it) until `reclaim` reuses the slot
        // after this counted reader has left, so this read does not race with the writer.
        unsafe { core::ptr::with_exposed_provenance::<T>(at).read() }
    }

    /// The next published node after `i` (0: none); the vDSO's link map, which is no node, is
    /// stepped over.
    fn next(&self, i: usize) -> usize {
        let Some(node) = self.node_of(i) else { return 0 };
        let at = node.wrapping_add(core::mem::offset_of!(Node, l_next));
        // UNSAFE(slice): the atomic `l_next` word of a published node.
        #[allow(unsafe_code)]
        // SAFETY: as in `field`; an atomic may be read while the writer stores it.
        let next = unsafe { &*core::ptr::with_exposed_provenance::<AtomicUsize>(at) };
        super::debug::past_vdso(next.load(Acquire))
    }

    /// The first published object, in chain order, for which `pred` holds.
    pub(super) fn find(&self, mut pred: impl FnMut(usize) -> bool) -> Option<usize> {
        let found = self.find_base(&mut pred);
        if found.is_some() || super::debug::spaces_made() == 0 {
            return found;
        }
        self.find_spaces(&mut pred)
    }

    /// The chains of the namespaces past the base one (DL-22), in id order.
    #[cold]
    #[inline(never)]
    fn find_spaces(&self, pred: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        (1..=super::debug::spaces_made()).find_map(|k| {
            let head = super::debug::space(k).map_or(0, super::debug::Space::head);
            if head == 0 { None } else { self.find_past(head, pred) }
        })
    }

    /// [`View::find`] over the base namespace's chain.
    fn find_base(&self, pred: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        let first = nodes_base();
        let mut i = 0usize;
        // Generation 0 as before: the index is bounded by CAP where it is decoded, so the node reads
        // in `pred` and `next` need no test of their own; the first node past it continues in
        // `find_past`. Every published object once (a chain longer than the indices is no chain
        // of ours).
        for _ in 0..CAP {
            if pred(i) {
                return Some(i);
            }
            let next = self.next(i);
            if next == 0 {
                return None;
            }
            let k = next.wrapping_sub(first).checked_div(size_of::<Node>())?;
            if next < first || k >= CAP {
                return self.find_past(next, pred);
            }
            // `k < CAP` already; the mask (CAP is a power of two) is what lets the compiler drop
            // the node reads' own `i < CAP` tests (it folds the test above into one on the byte
            // offset and loses the index's bound): one `and` a step instead of a compare and a merge.
            const { assert!(CAP.is_power_of_two()) };
            i = k & CAP.wrapping_sub(1);
        }
        None
    }

    /// [`View::find`] from the node at `next` on, once the walk left generation 0.
    #[cold]
    #[inline(never)]
    fn find_past(&self, mut next: usize, pred: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        let first = nodes_base();
        // A chain of distinct nodes holds at most the nodes the mapped generations have: a longer
        // walk decoded a wrong node and ends here, not after 2^32 steps. A generation mapped during
        // the walk raises the bound before it ends (its nodes may be on the chain now).
        // Counted from here: `find` hands over at the first node outside generation 0, and the
        // chain may come back to generation 0 after it.
        let mut bound = Gens::<CAP, OBJ_GENS>::mapped_in(self.node_dir());
        let mut steps = 0usize;
        loop {
            if steps >= bound {
                let now = Gens::<CAP, OBJ_GENS>::mapped_in(self.node_dir());
                if now <= bound {
                    return None;
                }
                bound = now;
            }
            steps = steps.wrapping_add(1);
            let off = next.wrapping_sub(first);
            let i = if next >= first && off < CAP.wrapping_mul(size_of::<Node>()) {
                off.checked_div(size_of::<Node>())?
            } else {
                self.index_past(next)?
            };
            if pred(i) {
                return Some(i);
            }
            next = self.next(i);
            if next == 0 {
                return None;
            }
        }
    }

    /// Object `i`'s mapped range [lo, hi).
    /// Node `i`'s link-map namespace (DL-22, `dlinfo(RTLD_DI_LMID)`).
    pub(super) fn ns(&self, i: usize) -> u16 {
        self.field(i, core::mem::offset_of!(Node, ns))
    }

    pub(super) fn range(&self, i: usize) -> (usize, usize) {
        (self.field(i, core::mem::offset_of!(Node, lo)), self.field(i, core::mem::offset_of!(Node, hi)))
    }

    /// `l_name` of object `i`.
    pub(super) fn l_name(&self, i: usize) -> usize {
        self.field(i, core::mem::offset_of!(Node, l_name))
    }

    /// Object `i`'s path (NUL-terminated in the path arena) as an address and a length; (0, 0)
    /// when unknown.
    pub(super) fn path(&self, i: usize) -> (usize, usize) {
        let (a, b): (u32, u32) = self.field(i, core::mem::offset_of!(Node, path));
        if b == 0 {
            return (0, 0);
        }
        let names = self.at.wrapping_add(core::mem::offset_of!(Loader, names));
        let at = Names::addr_in(names, usize::try_from(a).unwrap_or(usize::MAX));
        if at == 0 {
            return (0, 0);
        }
        (at, usize::try_from(b).unwrap_or(0))
    }

    /// Object `i` as the relocator saw it.
    pub(super) fn obj(&self, i: usize) -> Option<&Obj<'static>> {
        let at = Recs::<Obj<'static>>::addr_in(self.at.wrapping_add(core::mem::offset_of!(Loader, objs)), i);
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): a published object record in the loader's mapping or a generation of it.
        #[allow(unsafe_code)]
        // SAFETY: `i` came from the published chain, so record `i` (in place below CAP, else in a
        // generation mapped before it was written, never moved or unmapped) was initialised before
        // the Release store that published it and is not written again until the slot is reused,
        // after this counted reader has left (`reclaim`), and the mapping outlives the view.
        Some(unsafe { &*core::ptr::with_exposed_provenance::<Obj<'static>>(at) })
    }

    /// Object `i`'s symbol tables.
    pub(super) fn syms(&self, i: usize) -> Option<&Object<'static>> {
        let at = Recs::<Object<'static>>::addr_in(self.at.wrapping_add(core::mem::offset_of!(Loader, syms)), i);
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): a published symbol-table record in the loader's mapping or a generation.
        #[allow(unsafe_code)]
        // SAFETY: as in `obj`.
        Some(unsafe { &*core::ptr::with_exposed_provenance::<Object<'static>>(at) })
    }
}

/// The address of [`entry`], for `StartInfo::dlopen`.
pub(super) fn entry_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (entry as *const ()).expose_provenance()
}

/// The address of [`fork_step`], for `StartInfo::dl_fork`.
pub(super) fn fork_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (fork_step as *const ()).expose_provenance()
}

/// `fork`'s loader step (`crate::fork::lock_all`/`unlock_all`, while other threads exist): 0 takes
/// [`STATE`] before the clone, 1 (parent) releases it, 2 (child) releases it and frees [`CALL`]
/// when a thread that is gone held it, and clears the gone threads' reader counts
/// (`readers::after_fork_child`). The child keeps every published object, those whose
/// constructors that thread was running included (probe P-9: listed, `RTLD_NOLOAD` finds them).
extern "C" fn fork_step(step: usize) -> usize {
    match step {
        0 => STATE.lock(),
        1 => STATE.unlock(),
        _ => {
            super::readers::after_fork_child();
            if !CALL.held_by_caller() && LOADER.load(Acquire) != 0 {
                cleanup_abandoned_loading();
            }
            STATE.unlock();
            CALL.reset_in_child();
        }
    }
    0
}

/// Unwind any in-flight Pass 2 `loading` slots owned by a thread that vanished across `fork` so
/// they cannot stay permanently pinned or return unusable handles in the child.
#[cold]
#[inline(never)]
fn cleanup_abandoned_loading() {
    let Some(l) = loader() else { return };
    let ln = l.n.get();
    let mut any = false;
    for i in l.n_start.get()..ln {
        if l.nodes.get(i).is_some_and(|nd| !nd.gone.get() && nd.loading.get()) {
            any = true;
            unwind_objects(l, i, i.saturating_add(1));
            l.with_unique_mut(|u| u.purge_obj(i));
            if let Some(nd) = l.nodes.get(i) {
                free_slot(nd);
            }
            l.holes.set(l.holes.get().saturating_add(1));
        }
    }
    l.n_loading.set(0);
    if any {
        l.with_unique_mut(|u| u.purge_pending());
        let ng = l.n_global.get();
        let w = l.with_global_mut(|global| {
            let mut w = 0usize;
            for r in 0..ng {
                let g = global.get(r).copied().unwrap_or(usize::MAX);
                if !l.gone(g) {
                    if let Some(slot) = global.get_mut(w) {
                        *slot = g;
                    }
                    w = w.saturating_add(1);
                }
            }
            w
        });
        l.n_global.set(w);
        l.space.set(0);
        reclaim(l);
    }
}

/// `dlopen(file, mode)` (`lmid` [`LMID_CALLER`]) or `dlmopen(lmid, file, mode)` called from
/// `caller` (a return address in the calling object): the handle, or 0 with the calling thread's
/// dlerror text set (none when `RTLD_NOLOAD` finds a file that is not loaded).
extern "C" fn entry(file: usize, mode: i32, caller: usize, lmid: i64) -> usize {
    room_wait();
    CALL.lock();
    STATE.lock();
    let (handle, ctors) = open_locked(file, mode, caller, lmid);
    STATE.unlock();
    // The loader borrow has ended: constructors may call back into the loader.
    ctors.run();
    CALL.unlock();
    handle
}

/// The address of node `i` (its link map) once the loader's state exists, else 0; no reference to
/// the state is made.
pub(super) fn node_address(i: usize) -> usize {
    let at = LOADER.load(Acquire);
    if at == 0 {
        return 0;
    }
    View { at }.node_addr(i)
}

/// Entry `i` of the readers' table past its static [`CAP`] (`super::readers`): its address in a
/// generation mapped (and in the loader's directory) before the entry was staged; 0 when there is
/// none. Read without a lock and without a reference to the loader.
pub(super) fn reader_entry(i: usize) -> usize {
    let at = LOADER.load(Acquire);
    if at == 0 || i < CAP {
        return 0;
    }
    Gens::<CAP, OBJ_GENS>::at_in(at.wrapping_add(core::mem::offset_of!(Loader, readers)), 0, super::readers::ENTRY_BYTES, i)
}

/// Initialise a freshly mapped [`Loader`] at `at` before it is published in [`LOADER`].
/// Any borrow of `at` ends before this returns so the caller can `munmap` on failure without a
/// dangling reference.
fn init_loader(at: usize) -> bool {
    // UNSAFE(slice): freshly mapped loader state, not yet published to any other thread.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a private read-write mapping of `size_of::<Loader>()` bytes, page-aligned,
    // just mapped by `loader()` and not yet published in `LOADER`; a zeroed `Loader` is valid.
    // The borrow ends before this function returns.
    let l: &Loader = unsafe { &*core::ptr::with_exposed_provenance::<Loader>(at) };
    if !adopt_start(l) {
        return false;
    }
    if origin_listed(l) {
        look_up_origin(l);
    }
    dladdr::keep_start_paths(l);
    // After the kept paths: a start-time object without `DT_SONAME` has its given name by now.
    adopt_deps(l, l.n_start.get())
}

/// The loader, made (with the start-time objects) at the first call. Returns `&'static Loader`
/// (never `&mut Loader`), with interior mutability for lock-held fields, so lock-free readers
/// never alias a `&mut` over concurrently read loader tables.
fn loader() -> Option<&'static Loader> {
    let mut at = LOADER.load(Acquire);
    if at == 0 {
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
        at = raw::mmap(0, size_of::<Loader>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0).ok()?;
        if !init_loader(at) {
            let _ = raw::munmap(at, size_of::<Loader>());
            return None;
        }
        LOADER.store(at, Release);
    }
    // UNSAFE(slice): the published loader state in its own mapping.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a private read-write mapping of `size_of::<Loader>()` bytes, page-aligned,
    // initialised before `LOADER` was published and never unmapped; every mutable field is wrapped
    // in `Cell`, `Atomic*`, or `UnsafeCell`.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<Loader>(at) })
}

impl Loader {
    fn node_addr(&self, i: usize) -> usize {
        self.nodes.addr(i)
    }

    /// Exclusively access the lock-held `STB_GNU_UNIQUE` table.
    pub(super) fn with_unique_mut<R>(&self, f: impl FnOnce(&mut Unique) -> R) -> R {
        // UNSAFE(slice): lock-held unique-symbol table.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no other borrow of `unique` is live.
        let table = unsafe { &mut *self.unique.get() };
        f(table)
    }

    /// Current entry count of the `STB_GNU_UNIQUE` table.
    pub(super) fn unique_len(&self) -> usize {
        // UNSAFE(slice): read length of the lock-held unique-symbol table.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no mutable borrow of `unique` is live.
        unsafe { (&*self.unique.get()).len() }
    }

    /// Allocate a non-zero tag for one `load_set` attempt's pending `STB_GNU_UNIQUE` rows.
    fn next_unique_tag(&self) -> u64 {
        let next = self.unique_tag.get().wrapping_add(1);
        let tag = if next == 0 { 1 } else { next };
        self.unique_tag.set(tag);
        tag
    }

    /// Exclusively access the lock-held global scope list.
    fn with_global_mut<R>(&self, f: impl FnOnce(&mut Spill<usize, CAP>) -> R) -> R {
        // UNSAFE(slice): lock-held global scope list.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no slice borrow of `global` is live.
        let global = unsafe { &mut *self.global.get() };
        f(global)
    }

    /// Exclusively access the lock-held constructor log list.
    fn with_log_mut<R>(&self, f: impl FnOnce(&mut Spill<u32, CAP>) -> R) -> R {
        // UNSAFE(slice): lock-held constructor log list.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no slice borrow of `log` is live.
        let log = unsafe { &mut *self.log.get() };
        f(log)
    }

    /// Exclusively access the lock-held retired objects list.
    fn with_retired_mut<R>(&self, f: impl FnOnce(&mut Spill<(u32, bool), CAP>) -> R) -> R {
        // UNSAFE(slice): lock-held retired objects list.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no other borrow of `retired` is live.
        let retired = unsafe { &mut *self.retired.get() };
        f(retired)
    }

    /// Exclusively access the lock-held static TLS surplus allocator.
    fn with_surplus_mut<R>(&self, f: impl FnOnce(&mut ltls::Surplus<super::Places>) -> R) -> R {
        // UNSAFE(slice): lock-held static TLS surplus allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no other borrow of `surplus` is live.
        let surplus = unsafe { &mut *self.surplus.get() };
        f(surplus)
    }

    /// Whether the static TLS surplus table is currently full.
    fn surplus_is_full(&self) -> bool {
        // UNSAFE(slice): query lock-held static TLS surplus allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no mutable borrow of `surplus` is live.
        unsafe { (&*self.surplus.get()).is_full() }
    }

    /// Exclusively access the lock-held TLS module ID allocator and its overflow bitmap.
    fn with_ids_mut<R>(&self, f: impl FnOnce(&mut ltls::ModuleIds, &mut Wide<u64>) -> R) -> R {
        // UNSAFE(slice): lock-held TLS module ID allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no other borrow of `ids` is live.
        let ids = unsafe { &mut *self.ids.get() };
        // UNSAFE(slice): lock-held overflow bitmap for TLS module IDs.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively; `ids_more` is disjoint from `ids` and no other
        // borrow of `ids_more` is live.
        let more = unsafe { &mut *self.ids_more.get() };
        f(ids, more)
    }

    /// Highest module ID currently tracked by the TLS module ID allocator.
    fn ids_top(&self, floor: u64) -> u64 {
        // UNSAFE(slice): query lock-held TLS module ID allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no mutable borrow of `ids` is live.
        unsafe { (&*self.ids.get()).top(floor) }
    }

    /// Published program `$ORIGIN` bytes (empty if unknown).
    fn origin_bytes(&self) -> &[u8] {
        let len = self.origin_len.load(Relaxed).min(search::PATH_MAX);
        if len == 0 {
            return &[];
        }
        // UNSAFE(slice): published prefix of the program `$ORIGIN` buffer.
        #[allow(unsafe_code)]
        // SAFETY: `origin[..len]` was written once before `origin_len` was stored with Release and
        // is never mutated again.
        unsafe { core::slice::from_raw_parts(self.origin.get().cast::<u8>(), len) }
    }

    /// Publish the program `$ORIGIN` bytes once (before `origin_len` becomes non-zero).
    fn set_origin(&self, dir: &[u8]) {
        if dir.is_empty() || dir.len() > search::PATH_MAX {
            return;
        }
        // UNSAFE(slice): write the program `$ORIGIN` buffer once before publishing `origin_len`.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively; `origin_len` is still 0, so no reader reads
        // `origin`; `dir.len() <= search::PATH_MAX` fits inside the buffer.
        unsafe {
            core::ptr::copy_nonoverlapping(dir.as_ptr(), self.origin.get().cast::<u8>(), dir.len());
        }
        self.origin_len.store(dir.len(), Release);
    }

    /// Room in every object table for objects `0..len` and, past [`CAP`], the scratch of the calls
    /// that must not allocate (DL-PROCESS-OBJECTS part 2): called before object `len - 1` is written
    /// (`written` records are). `false` when a mapping cannot be made (the call fails with
    /// `cannot allocate memory`; what was mapped stays, as every generation does).
    fn grow_to(&self, len: usize, written: usize) -> bool {
        if len <= self.room.get().max(CAP) {
            return true;
        }
        grow_cold(self, len, written)
    }

    /// Copy `s` and a NUL into the path arena: its span; `None` only when the arena cannot grow (no
    /// memory).
    fn keep(&self, s: &[u8]) -> Option<(u32, u32)> {
        let start = self.names.append(s, 0)?;
        Some((u32::try_from(start).ok()?, u32::try_from(s.len()).ok()?))
    }

    /// Copy `shown` (with NUL) and `given` (with NUL, reusing `shown` when equal) into the
    /// never-moved path arena so `Obj::name` never borrows a caller buffer or another object's
    /// mapped ELF file across `dlclose`.
    fn keep_names(&'static self, shown: &[u8], given: &[u8]) -> Option<((u32, u32), &'static [u8])> {
        if given.is_empty() || given == shown {
            let span = self.keep(shown)?;
            let name = if given.is_empty() {
                &b""[..]
            } else {
                self.names.get(usize::try_from(span.0).ok()?, shown.len())?
            };
            return Some((span, name));
        }
        let total = shown.len().checked_add(1)?.checked_add(given.len())?.checked_add(1)?;
        let start = self.names.open(total)?;
        for &b in shown {
            if !self.names.push(b) {
                return None;
            }
        }
        if !self.names.push(0) {
            return None;
        }
        let given_off = start.checked_add(shown.len())?.checked_add(1)?;
        for &b in given {
            if !self.names.push(b) {
                return None;
            }
        }
        if !self.names.push(0) {
            return None;
        }
        let span = (u32::try_from(start).ok()?, u32::try_from(shown.len()).ok()?);
        let name = self.names.get(given_off, given.len())?;
        Some((span, name))
    }

    /// Highest live byte offset in `names` across all unfreed objects `0..n`, covering both each
    /// node's `path` and any trailing `given` name stored immediately after its NUL.
    fn live_names_top(&self, n: usize) -> usize {
        let end = |(a, b): (u32, u32)| usize::try_from(a).unwrap_or(0).saturating_add(usize::try_from(b).unwrap_or(0));
        let objs = self.objs_upto(n);
        self.nodes
            .upto(n)
            .enumerate()
            .filter(|(_, nd)| !nd.freed.get() && nd.path.get().1 > 0)
            .map(|(j, nd)| {
                let path_end = end(nd.path.get()).saturating_add(1);
                let extra = objs.get(j).map_or(0, |o| {
                    if !o.name.is_empty() && o.name.as_ptr().expose_provenance() == self.names.addr(path_end) {
                        o.name.len().saturating_add(1)
                    } else {
                        0
                    }
                });
                path_end.saturating_add(extra)
            })
            .max()
            .unwrap_or(0)
    }

    /// The bytes of path span `(a, b)`, `None` when it is no written span.
    fn path_span(&self, (a, b): (u32, u32)) -> Option<&[u8]> {
        self.names.get(usize::try_from(a).ok()?, usize::try_from(b).ok()?)
    }

    fn path(&self, i: usize) -> &[u8] {
        let Some(nd) = self.nodes.get(i) else { return b"" };
        self.path_span(nd.path.get()).unwrap_or(b"")
    }

    /// The entries of dependency-arena span `(a, b)`.
    fn dep_span(&self, (a, b): (u32, u32)) -> &[u32] {
        usize::try_from(a).ok().zip(usize::try_from(b).ok()).and_then(|(a, b)| self.deps.get(a, b)).unwrap_or(&[])
    }

    fn deps_of(&self, i: usize) -> &[u32] {
        self.nodes.get(i).map_or(&[], |nd| self.dep_span(nd.deps.get()))
    }

    fn binds_of(&self, i: usize) -> &[u32] {
        self.nodes.get(i).map_or(&[], |nd| self.dep_span(nd.binds.get()))
    }

    /// Whether object `j` is unloaded (its memory may be gone: never read its `Obj`).
    fn gone(&self, j: usize) -> bool {
        self.nodes.get(j).is_none_or(|nd| nd.gone.get())
    }

    /// Whether object `j` is currently reserved by an in-flight Pass 2 `dlopen`.
    pub(super) fn loading(&self, j: usize) -> bool {
        self.nodes.get(j).is_some_and(|nd| nd.loading.get())
    }

    /// The index of the node at `addr`.
    fn index_of(&self, addr: usize) -> Option<usize> {
        self.nodes.index_of(addr)
    }

    /// The global scope.
    fn global(&self) -> &[usize] {
        // UNSAFE(slice): read lock-held global scope prefix.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and does not mutate `global` while the slice lives.
        let global = unsafe { &*self.global.get() };
        global.slice(self.n_global.get()).unwrap_or(&[])
    }

    /// The start-time global scope prefix (`global[..n_start_global]`).
    pub(super) fn start_global(&self) -> &[usize] {
        // UNSAFE(slice): read lock-held start-time global scope prefix.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and does not mutate `global` while the slice lives.
        let global = unsafe { &*self.global.get() };
        global.slice(self.n_start_global.get()).unwrap_or(&[])
    }

    /// The constructor log.
    fn log(&self) -> &[u32] {
        // UNSAFE(slice): read lock-held constructor log prefix.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and does not mutate `log` while the slice lives.
        let log = unsafe { &*self.log.get() };
        log.slice(self.n_log.load(Relaxed)).unwrap_or(&[])
    }

    /// The object whose `DT_SONAME` is `name`, among the first `k` (excluding in-flight Pass 2 slots).
    fn by_soname(&self, name: &[u8], k: usize) -> Option<usize> {
        let objs = self.objs_upto(k);
        objs.iter().enumerate().position(|(j, o)| self.nodes.get(j).is_some_and(|nd| !nd.gone.get() && !nd.loading.get()) && o.soname == Some(name) && self.in_space(j))
    }

    /// An object without `DT_SONAME` loaded by the bare name `name` (a `DT_NEEDED` entry or a
    /// `dlopen` name; probed: the reference matches that name too), excluding in-flight Pass 2 slots.
    fn by_given(&self, name: &[u8], k: usize) -> Option<usize> {
        let objs = self.objs_upto(k);
        objs.iter().enumerate().position(|(j, o)| self.nodes.get(j).is_some_and(|nd| !nd.gone.get() && !nd.loading.get()) && o.soname.is_none() && o.name == name && self.in_space(j))
    }

    /// Whether an in-flight Pass 2 object (`loading == true`) in the current namespace already claims
    /// bare name `name` (by `DT_SONAME` or given name).
    fn in_flight_name(&self, name: &[u8], k: usize) -> bool {
        let objs = self.objs_upto(k);
        objs.iter().enumerate().any(|(j, o)| {
            self.nodes.get(j).is_some_and(|nd| !nd.gone.get() && nd.loading.get())
                && self.in_space(j)
                && (o.soname == Some(name) || (o.soname.is_none() && o.name == name))
        })
    }

    /// `objs[..k]` (`k` may pass `n` by the objects of the attempt in progress).
    fn objs_upto(&self, k: usize) -> &[Obj<'static>] {
        objs_of(&self.objs, k)
    }

    /// Whether object `j` is one every namespace shares (D-27.110, design §11a item 1): `ld.so`, as
    /// in the reference, and the C library, whose state is the process's (its per-thread words are
    /// the thread block's, so a second copy would share them with the first; ruling #9393 decides
    /// whether this stays). The one place that decides it.
    ///
    /// The C library is the start object with the private start interface (`NIJI_PRIVATE`), not a
    /// name: [`libc_of`] records it before the first object enters another namespace.
    fn shared(&self, j: usize) -> bool {
        if j != 0 && j == self.libc.get() {
            return true;
        }
        let Some(o) = self.objs_upto(self.n.get().max(j.saturating_add(1))).get(j) else { return false };
        matches!(o.soname, Some(s) if s == Native::INTERP.as_bytes())
    }

    /// Whether object `j` can be matched by the call in progress: it is in [`Loader::space`], or
    /// shared.
    fn in_space(&self, j: usize) -> bool {
        let sp = self.space.get();
        self.nodes.get(j).is_some_and(|nd| nd.ns.get() == sp) || (sp != 0 && self.shared(j))
    }

    /// Namespace `ns`'s global scope into `out` (room for every object): its length. The base
    /// namespace's is the global list; another's (DL-22, probe N-2, N-7) is the local scope of the
    /// root of the first set loaded into it, then the shared objects of the base global scope.
    #[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // counts stay within the buffers
    fn global_of(&self, ns: u16, out: &mut [usize], local: &mut [u32]) -> Option<usize> {
        let g = self.global();
        if ns == 0 {
            let n = g.len();
            out.get_mut(..n)?.copy_from_slice(g);
            return Some(n);
        }
        let mut n = 0usize;
        if let Some(root) = super::debug::space(usize::from(ns)).and_then(super::debug::Space::root) {
            let llen = local_scope(self, root, local);
            // A full buffer may have cut the scope short: refused, never searched in part.
            if llen >= local.len() || llen > out.len() {
                return None;
            }
            for &o in &local[..llen] {
                out[n] = ix(o);
                n += 1;
            }
        }
        for &o in g {
            if self.shared(o) && !out[..n].contains(&o) {
                *out.get_mut(n)? = o;
                n += 1;
            }
        }
        Some(n)
    }

}


/// The mapped range of `o`: lowest and highest run-time address of its `PT_LOAD`s.
fn range(o: &Obj<'_>) -> (usize, usize) {
    let loads = || o.elf().program_headers().filter(|p| p.p_type == pt::LOAD);
    let lo = loads().map(|p| p.vaddr).min().unwrap_or(0);
    let hi = loads().map(|p| p.vaddr.saturating_add(p.memsz)).max().unwrap_or(0);
    let at = |v: u64| usize::try_from(o.bias.wrapping_add(v)).unwrap_or(0);
    (at(lo), at(hi))
}

/// Fill node `i` of `o`, not yet linked.
fn describe(l: &Loader, i: usize, o: &Obj<'static>, name: usize, id: (u64, u64), prefix: bool) {
    let (lo, hi) = range(o);
    let dynv = o.elf().find(pt::DYNAMIC).map_or(0, |p| p.vaddr);
    let prev = if i == 0 { 0 } else { l.node_addr(i.wrapping_sub(1)) };
    if let Some(node) = l.nodes.get(i) {
        // A start-time node the start linked (DL-23) keeps its public prefix: the chain a debugger
        // or a program may be walking is never cut.
        if prefix {
            node.l_addr.set(usize::try_from(o.bias).unwrap_or(0));
            node.l_name.set(name);
            node.l_ld.set(usize::try_from(o.bias.wrapping_add(dynv)).unwrap_or(0));
            node.l_next.store(0, Relaxed);
            node.l_prev.store(prev, Relaxed);
        }
        node.dev.set(id.0);
        node.ino.set(id.1);
        node.lo.set(lo);
        node.hi.set(hi);
    }
}

/// Start-time object `k` read again from its memory image ([`image_view`], as `link` did): its
/// reader and its symbol table; `interp` is `ld.so`'s index ([`adopt_start`]). The views are kept
/// for the process's lifetime, packed in the records arena: they are the loader's copies. `None` when the image has no
/// readable dynamic array.
fn start_object(k: usize, interp: usize) -> Option<(Obj<'static>, Object<'static>)> {
    let o = if k == interp {
        own_object(Native::INTERP.as_bytes())
    } else {
        let w = super::start_obj(k);
        let at = |v: u64| usize::try_from(v).unwrap_or(0);
        let prog = start::Program { phdr: at(w[0]), phnum: at(w[1]), entry: 0 };
        let elf = image_view(&prog, at(w[2]), b"", true);
        let Ok(Some(dynm)) = elf.dynamic() else { return None };
        // Its static block, so a `dlopen`ed object's TLS relocation against one of its
        // symbols finds the place (DL-16d).
        let tls = elf.find(pt::TLS).and_then(|ph| super::initial_place(w[2].wrapping_add(ph.vaddr)));
        let mut o = Obj::new(dynm, w[2], b"", tls);
        o.name = if k == 0 { b"" } else { o.soname.unwrap_or(b"") };
        o
    };
    let mut s = Object::new(o.dynm).ok()?;
    // The program's canonical PLT entries define their functions for later objects too.
    if k == 0 {
        s.mark_program();
    }
    Some((o, s))
}

/// Complete start-time object `k`'s record as `link` kept it (D-27.113), in place, with what
/// [`start_object`] gives an object read again: its name (`ld.so`'s own, the program's `""`, another
/// object's `DT_SONAME`) and its static TLS place.
fn adopt(k: usize, interp: usize, o: &mut Obj<'static>) {
    if k == interp {
        o.name = Native::INTERP.as_bytes();
        o.tls = None;
    } else {
        o.tls = o.elf().find(pt::TLS).and_then(|ph| super::initial_place(o.bias.wrapping_add(ph.vaddr)));
        o.name = if k == 0 { b"" } else { o.soname.unwrap_or(b"") };
    }
}

/// The start-time objects' records `link` kept (D-27.113), completed: a kept one [`adopt`]ed, a
/// missing one (a whole-file view at start, or `ld.so` joining last) read again ([`start_object`]).
/// `None` when the start kept none for `total` objects. The first `upto` only: `ld.so` joining last
/// is read only when a lookup reaches it ([`start_scope`]).
fn start_kept(total: usize, interp: usize, upto: usize) -> Option<(&'static [Obj<'static>], &'static [Object<'static>])> {
    super::image::start_records(total, upto, |k, o| adopt(k, interp, o), |k| start_object(k, interp))
}

/// The start-time objects' records as `dlsym` reads them before the loader's state exists
/// ([`start_scope`]): `0..total` in the start's global scope order, `ld.so` included as
/// [`adopt_start`] includes it. All-zero is the empty table.
struct StartScope {
    objs: Records<Obj<'static>>,
    syms: Records<Object<'static>>,
}

/// [`StartScope`]'s address (0: not made yet), in a page of its own.
static START_SCOPE: AtomicUsize = AtomicUsize::new(0);

/// The start's global scope for a `dlsym(RTLD_DEFAULT)` made before any `dlopen` (the legacy
/// ctype objects the first non-"C" `setlocale` looks up, LOCALE-ADDRESS-SPACE-2): the start-time
/// objects' readers and symbol tables, read once ([`start_object`]) and adopted by
/// [`adopt_start`] later, so the loader's state (528 KiB of address space for [`CAP`] objects)
/// is made only by the calls that need more than this lookup. `None` without start records, past
/// [`CAP`] objects, or without memory: the caller then takes the loader's state. Only the holder
/// of `STATE` calls this.
///
/// `all` false: without `ld.so` when it joins last and the start kept its objects' records, so a
/// lookup the start-time objects answer never reads `ld.so`'s image (its record is made when a
/// lookup reaches it: `all`).
pub(super) fn start_scope(all: bool) -> Option<(&'static [Obj<'static>], &'static [Object<'static>])> {
    let n = START_N.load(Acquire);
    if n == 0 || n >= CAP {
        return None;
    }
    let interp = START_INTERP.load(Relaxed).min(n);
    let total = if interp < n { n } else { n.saturating_add(1) };
    if let Some(kept) = start_kept(total, interp, if all { total } else { n }) {
        return Some(kept);
    }
    let sc = match start_scope_if_made() {
        Some(sc) => sc,
        None => {
            let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
            let at = raw::mmap(0, size_of::<StartScope>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0).ok()?;
            // UNSAFE(slice): the start scope's records in their own mapping.
            #[allow(unsafe_code)]
            // SAFETY: `at` is a private read-write mapping of size_of::<StartScope>() bytes, page-aligned, made
            // just above and never unmapped; a zeroed StartScope is valid (two empty `Records`: integers).
            // Only the `STATE` holder reaches here, and it publishes the address only once the records are
            // written, so this is the only reference.
            let sc = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<StartScope>(at) };
            if !sc.objs.reserve(total) || !sc.syms.reserve(total) {
                return None;
            }
            for k in 0..total {
                let (o, s) = start_object(k, interp)?;
                if !sc.objs.set(k, o) || !sc.syms.set(k, s) {
                    return None;
                }
            }
            START_SCOPE.store(at, Release);
            sc
        }
    };
    Some((sc.objs.slice(total)?, sc.syms.slice(total)?))
}

/// The [`StartScope`] [`start_scope`] made, if it did.
fn start_scope_if_made() -> Option<&'static StartScope> {
    let at = START_SCOPE.load(Acquire);
    if at == 0 {
        return None;
    }
    // UNSAFE(slice): the start scope's records in their own mapping.
    #[allow(unsafe_code)]
    // SAFETY: a nonzero START_SCOPE is a StartScope [`start_scope`] wrote whole before publishing it,
    // in a mapping never unmapped; it is never written again, so shared references are sound.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<StartScope>(at) })
}

/// Read the start-time objects again from their memory images ([`image_view`], as `link` did) and
/// make them the first nodes, all global, never unloaded. `ld.so` itself joins (global, last) when
/// no object named it at start. False when `link` did not run (no records).
// Indices stay below CAP (checked).
#[allow(clippy::indexing_slicing)]
fn adopt_start(l: &Loader) -> bool {
    let n = START_N.load(Acquire);
    if n == 0 || n >= CAP {
        return false;
    }
    // `ld.so` at its own index, or joining last (index `n`).
    let interp = START_INTERP.load(Relaxed).min(n);
    let total = if interp < n { n } else { n.saturating_add(1) };
    // The records the start kept (D-27.113), else those `dlsym` read before this state existed, when
    // it did ([`start_scope`]).
    let kept = start_kept(total, interp, total);
    let read = start_scope_if_made();
    for k in 0..total {
        let w = super::start_obj(k);
        let from_scope = || read.and_then(|sc| Some((*sc.objs.slice(total)?.get(k)?, *sc.syms.slice(total)?.get(k)?)));
        let made = kept.and_then(|(o, s)| Some((*o.get(k)?, *s.get(k)?))).or_else(from_scope);
        let Some((o, s)) = made.or_else(|| start_object(k, interp)) else { return false };
        l.objs.set(k, o);
        l.syms.set(k, s);
        // `l_name` when the start linked none: the program's is "", another object's its DT_SONAME (NUL-terminated in the
        // string table the view holds).
        // A node the start linked keeps its name (the path the start found the object by).
        let linked = l.nodes[k].l_ld.get() != 0;
        let name = if linked {
            l.nodes[k].l_name.get()
        } else if k == 0 {
            c"".as_ptr().expose_provenance()
        } else {
            o.name.as_ptr().expose_provenance()
        };
        let id = if k == interp { (u64::MAX, u64::MAX) } else { (w[3], w[4]) };
        describe(l, k, &o, name, id, !linked);
        l.nodes[k].nodelete.set(true);
        // At start every object was in the global scope. An `ld.so` that joins now joins it last,
        // where the C library naming it would put it (D-27.65), so `dlsym`'s
        // `RTLD_DEFAULT`/`RTLD_NEXT` find its exports (`_dl_get_tls_static_info`, `__tls_get_addr`).
        l.nodes[k].global.set(true);
        let ng = l.n_global.get();
        l.with_global_mut(|global| {
            if let Some(g) = global.get_mut(ng) {
                *g = k;
            }
        });
        l.n_global.set(ng.saturating_add(1));
        if k > 0 && !linked {
            let me = l.node_addr(k);
            l.nodes[k.wrapping_sub(1)].l_next.store(me, Relaxed);
        }
        l.n.set(k.saturating_add(1));
    }
    l.n_start.set(total);
    l.n_start_global.set(l.n_global.get());
    adopt_tls(l, n, interp)
}

/// The start's static TLS placement of each start-time object, computed again from the same
/// segments in the same order as `link` placed them (`ltls::layout` is deterministic), so `dlsym` of
/// an `STT_TLS` symbol finds the calling thread's block (plan §2).
#[allow(clippy::indexing_slicing)] // both tables hold n entries (reserved)
fn adopt_tls(l: &Loader, n: usize, interp: usize) -> bool {
    let mut mods: Table<Option<Module>, INLINE> = Table::new(None);
    let mut placed: Table<Option<Placed>, INLINE> = Table::new(None);
    if mods.reserve(n).is_err() || placed.reserve(n).is_err() {
        return false;
    }
    {
        let Some(objs) = l.objs_upto(n).get(..n) else { return false };
        for (k, o) in objs.iter().enumerate() {
            if k != interp {
                mods[k] = o.elf().find(pt::TLS).map(|ph| Module::of(&ph));
            }
        }
    }
    if ltls::layout::<Native>(&mods[..n], &mut placed[..n], INITIAL_TAIL, super::tls::surplus_bytes()).is_err() {
        return false;
    }
    for (k, p) in placed[..n].iter().enumerate() {
        let o = Obj { tls: *p, ..l.objs_upto(n)[k] };
        l.objs.set(k, o);
    }
    true
}

/// Each start-time object's dependencies (its `DT_NEEDED` entries in order), for its local scope (a
/// handle's `dlsym`, `RTLD_GLOBAL` promotion): a name matches a start-time object's `DT_SONAME`,
/// else the bare name a start-time object without `DT_SONAME` was found by (its given name, so
/// after `keep_start_paths`; D-27.108, probed), a name with a `/` the object at that path by
/// (`st_dev`, `st_ino`). False only when the dependency arena cannot grow (no memory).
#[allow(clippy::indexing_slicing)] // q < total < CAP
fn adopt_deps(l: &Loader, total: usize) -> bool {
    for q in 0..total {
        let o = l.objs_upto(total)[q];
        // Room for every entry first: one list is one span.
        let Some(start) = l.deps.open(o.dynm.needed().count()) else { return false };
        for needed in o.dynm.needed().map_while(Result::ok) {
            let j = l.by_soname(needed, total).or_else(|| l.by_given(needed, total)).or_else(|| {
                if !needed.contains(&b'/') {
                    return None;
                }
                let id = file_id(needed)?;
                l.nodes.upto(total).position(|nd| (nd.dev.get(), nd.ino.get()) == id)
            });
            let Some(j) = j else { continue };
            if !l.deps.push(ix32(j)) {
                return false;
            }
        }
        l.nodes[q].deps.set((u32::try_from(start).unwrap_or(0), u32::try_from(l.deps.top().saturating_sub(start)).unwrap_or(0)));
    }
    true
}

/// The (`st_dev`, `st_ino`) of the file at `path` (no NUL in it), or `None`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn file_id(path: &[u8]) -> Option<(u64, u64)> {
    let mut buf = PathBuf::default();
    if !buf.push(path) {
        return None;
    }
    let c = buf.c_str()?;
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, core::ptr::with_exposed_provenance(c.as_ptr().expose_provenance()), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    let _ = i32::try_from(fd).ok().filter(|&f| f >= 0)?;
    let mut st = niji_kernel::uapi::Stat::default();
    let ok =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } == 0;
    let _ =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
        unsafe { crate::ffi_sys::niji_sys_close(fd) };
    ok.then_some((st.dev, st.ino))
}

/// The start's `argc`, `argv`, `envp`, auxiliary vector (`i` = 0..4) as `run_init` recorded them.
fn start_arg(i: usize) -> usize {
    START_ARGS.get(i).map_or(0, |w| w.load(Relaxed))
}

/// The constructors of one call's new set, in order, run after the loader borrow ends.
struct Ctors {
    calls: Table<(u64, u64, u64), INLINE>,
}

impl Ctors {
    /// No constructors (nothing written, nothing mapped).
    #[inline(always)]
    fn none() -> Ctors {
        Ctors { calls: Table::new((0, 0, 0)) }
    }

    /// Run each object's `DT_INIT` then `DT_INIT_ARRAY` with the initial `(argc, argv, envp)`.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn run(&self) {
        let [a, b, c] = [0, 1, 2].map(|i| i64::from_ne_bytes(u64::try_from(start_arg(i)).unwrap_or(0).to_ne_bytes()));
        for &(f, addr, len) in self.calls.iter() {
            for f in init::init_calls(f, array_words(init::Array { addr, len })) {
                let _ =
                    // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                    unsafe { crate::ffi::niji_machine_call3(usize::try_from(f).unwrap_or(0), a, b, c) };
            }
        }
    }
}

/// Run the exit's finalisers once `dlopen` was used (from `fini_all`; false, nothing run, when it
/// never was): the start-time objects (`start`: each one's node and finalisation words, in
/// [`init::fini_order`], the program first) and the `dlopen`ed objects still loaded whose
/// constructors ran, as one sequence (DL-EXIT-ORDER-PROBE, [`init::exit_order`]): the earliest
/// loaded first, each object after every object that needs it (`DT_NEEDED`, or a binding its
/// relocation made), a dependency cycle as one group, the last initialised first. Each `dlopen`ed
/// object is marked finalising first, so a `dlclose` that a destructor or a later exit step makes
/// never runs it again.
pub(super) fn fini_exit(start: &[(usize, [u64; 3])]) -> bool {
    if LOADER.load(Acquire) == 0 {
        return false;
    }
    fini_exit_loaded(start)
}

/// [`fini_exit`] once a `dlopen` loader exists. Out of line (ICONV-CJK-STARTUP-2): its frame holds
/// [`Finis`] and [`exit_set`]'s tables (more than 24 KiB at [`CAP`] entries), and inlined into the
/// interpreter's `fini_all` the stack probes of that frame touched four more stack pages at every
/// exit, `dlopen` used or not (Zen 1 host, empty main: 4 of the 5 page faults start-up gained).
#[cold]
#[inline(never)]
fn fini_exit_loaded(start: &[(usize, [u64; 3])]) -> bool {
    let mut f = Finis::NONE;
    STATE.lock();
    let Some(l) = loader() else {
        STATE.unlock();
        return false;
    };
    exit_set(l, start, &mut f);
    STATE.unlock();
    f.run();
    true
}

/// Fill `f` with the exit's sequence ([`fini_exit`]). Units: `0..m` the start-time objects in
/// `start`'s order, chained (each before the next, so their own order holds); then the `dlopen`ed
/// objects in the constructor log, not unloaded or finalising, in load order (by index until a set
/// went below the top, then along the chain). A `dlopen`ed unit runs before each unit it needs or
/// bound to.
fn exit_set(l: &Loader, start: &[(usize, [u64; 3])], f: &mut Finis) {
    const NONE: u32 = u32::MAX;
    let as32 = ix32;
    let m = start.len().min(CAP);
    // Within CAP objects the stack arrays, else the scratch the growing `dlopen` reserved.
    with_scratch_mut(l, |s| {
        let (s_pos, s_unit, s_rank, s_logged, s_order, s_walk) = match s {
            Some(s) => (Some(&mut s.pos), Some(&mut s.unit), Some(&mut s.rank), Some(&mut s.logged), Some(&mut s.order), Some(&mut s.walk)),
            None => (None, None, None, None, None, None),
        };
        let ln = l.n.get();
        let total = ln.max(m);
        let (mut pos0, mut unit0, mut rank0, mut logged0, mut out0) = ([NONE; CAP], [NONE; CAP], [0u32; CAP], [NONE; CAP], [0u32; CAP]);
        let mut walk0 = [init::ExitWalk::default(); CAP];
        // `pos[node]`: its unit; `unit[u]`: a dlopen unit's node; `rank[u]`: higher = initialised later.
        let pos = room(&mut pos0, s_pos, total, NONE);
        let unit = room(&mut unit0, s_unit, total, NONE);
        let rank = room(&mut rank0, s_rank, total, 0);
        let logged = room(&mut logged0, s_logged, total, NONE);
        let out = room(&mut out0, s_order, total, 0);
        let walk = room(&mut walk0, s_walk, total, init::ExitWalk::default());
        for (u, &(i, _)) in start.iter().take(m).enumerate() {
            if let (Some(p), Some(r)) = (pos.get_mut(i), rank.get_mut(u)) {
                *p = as32(u);
                *r = as32(m.saturating_sub(u));
            }
        }
        let n_log = l.log().len();
        for (k, &i) in l.log().iter().enumerate() {
            if let Some(x) = logged.get_mut(ix(i)) {
                *x = as32(k);
            }
        }
        let mut n = m;
        // Load order: by index, or along the chain once a set went below the top ([`settle`]).
        let reordered = l.reordered.get();
        let mut cur = if reordered { chain_next(l, 0) } else { Some(l.n_start.get()).filter(|&i| i < ln) };
        for _ in 0..ln {
            let Some(i) = cur else { break };
            cur = if reordered { chain_next(l, i) } else { Some(i.wrapping_add(1)).filter(|&j| j < ln) };
            let k = logged.get(i).copied().unwrap_or(NONE);
            if k == NONE || l.nodes.get(i).is_none_or(|nd| nd.gone.get() || nd.finalising.get() || nd.loading.get()) {
                continue;
            }
            let (Some(p), Some(x), Some(r)) = (pos.get_mut(i), unit.get_mut(n), rank.get_mut(n)) else { break };
            *p = as32(n);
            *x = as32(i);
            *r = as32(m.saturating_add(1).saturating_add(ix(k)));
            n = n.saturating_add(1);
        }
        let lr: &Loader = l;
        let succ = |v: usize, e: usize| -> Option<usize> {
            if v < m {
                let w = v.saturating_add(1);
                return (e == 0 && w < m).then_some(w);
            }
            let i = ix(*unit.get(v)?);
            let targets = lr.deps_of(i).iter().chain(lr.binds_of(i)).map(|&j| pos.get(ix(j)).copied().unwrap_or(NONE));
            targets.filter(|&p| p != NONE && ix(p) != v).nth(e).map(ix)
        };
        let len = init::exit_order(n, succ, rank.get(..n).unwrap_or(&[]), out, walk).unwrap_or(0);
        let order = out.get(..len).unwrap_or(&[]);
        if order.is_empty() && n > 0 {
            // Not reached (the scratch has room for every unit, every edge is a unit): the `dlopen`ed
            // objects the last initialised first, then the start-time ones.
            for k in (0..n_log).rev() {
                let j = l.log().get(k).map_or(usize::MAX, |&i| ix(i));
                f.add(l, j);
            }
            start.iter().take(m).for_each(|&(i, w)| f.push(l, i, w));
            return;
        }
        for &u in order {
            let u = ix(u);
            match start.get(u) {
                Some(&(i, w)) if u < m => f.push(l, i, w),
                _ => f.add(l, unit.get(u).map_or(usize::MAX, |&i| ix(i))),
            }
        }
    });
}

/// The finalisers of the objects one `dlclose` (or the exit) unloads, in the order they run.
struct Finis {
    calls: [[u64; 3]; CAP],
    idx: [u32; CAP],
    len: usize,
    /// Entries past [`CAP`]: from `from` in the loader's never-moved `fin` store, at `store`.
    from: usize,
    store: usize,
    /// Each object's mapped range [lo, hi), for the C library's `__niji_owner_unload`.
    ranges: [(usize, usize); CAP],
    /// `__niji_owner_unload`'s address when this is a `dlclose` or a last-pin unload (0: at exit, or
    /// no C library has it).
    owner_unload: usize,
}

impl Finis {
    const NONE: Finis = Finis { calls: [[0; 3]; CAP], idx: [0; CAP], len: 0, from: 0, store: 0, ranges: [(0, 0); CAP], owner_unload: 0 };

    /// Add object `i` (loaded, not finalising yet) and mark it finalising.
    fn add(&mut self, l: &Loader, i: usize) {
        let Some(node) = l.nodes.get(i) else { return };
        if node.gone.get() || node.finalising.get() || node.loading.get() || i >= l.n.get() {
            return;
        }
        let e = Fin { call: node.fini.get(), range: (node.lo.get(), node.hi.get()), idx: ix32(i) };
        if self.put(l, e) {
            node.finalising.set(true);
        }
    }

    /// Add a start-time object's finalisation words (`i`: its node; never unloaded).
    fn push(&mut self, l: &Loader, i: usize, words: [u64; 3]) {
        let _ = self.put(l, Fin { call: words, range: (0, 0), idx: ix32(i) });
    }

    /// Append `e`: in place within [`CAP`], else in the loader's `fin` store (reserved for every
    /// object by the `dlopen` that grew the count, so this never allocates); `false` when neither
    /// has room (not reached).
    fn put(&mut self, l: &Loader, e: Fin) -> bool {
        if let (Some(c), Some(x), Some(r)) = (self.calls.get_mut(self.len), self.idx.get_mut(self.len), self.ranges.get_mut(self.len)) {
            (*c, *x, *r) = (e.call, e.idx, e.range);
        } else {
            if self.len == CAP {
                (self.from, self.store) = (l.fin_top.get(), core::ptr::from_ref(&l.fin).expose_provenance());
            }
            let at = self.from.saturating_add(self.len.saturating_sub(CAP));
            if !l.fin.write(at, e) {
                return false;
            }
            l.fin_top.set(at.saturating_add(1));
        }
        self.len = self.len.saturating_add(1);
        true
    }

    /// Entry `j` (below `len`): in place, else read from the `fin` store by address (no loader
    /// borrow: [`Finis::run`] holds none).
    fn entry(&self, j: usize) -> Option<Fin> {
        if j >= self.len {
            return None;
        }
        if let (Some(&call), Some(&idx), Some(&range)) = (self.calls.get(j), self.idx.get(j), self.ranges.get(j)) {
            return Some(Fin { call, range, idx });
        }
        let at = Grown::<Fin, CAP, OBJ_GENS>::addr_in(self.store, self.from.saturating_add(j.saturating_sub(CAP)));
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): one finaliser entry of this call's part of the loader's `fin` store.
        #[allow(unsafe_code)]
        // SAFETY: `put` wrote entry `from + (j - CAP)` of the store (in the loader's mapping or a
        // generation of it, never moved or unmapped) before `len` passed `j`; nothing writes it again
        // while this call is in progress (a nested call's entries lie above it), and it is read by
        // value.
        Some(unsafe { core::ptr::with_exposed_provenance::<Fin>(at).read() })
    }

    /// The objects in the set, in order.
    fn set(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.len).filter_map(|j| self.entry(j)).map(|e| ix(e.idx))
    }

    /// Give this call's part of the `fin` store back (its nested calls have ended).
    fn release(&self, l: &Loader) {
        if self.len > CAP {
            l.fin_top.set(l.fin_top.get().min(self.from));
        }
    }

    /// Each object's `DT_FINI_ARRAY` in reverse, then its `DT_FINI` (probe `== order`); then, for a
    /// `dlclose`, the C library's step for the opted-in registrations the object owns or whose
    /// handlers it holds (D-27.29), while its code is still mapped.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn run(&self) {
        let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
        for Fin { call: [addr, len, fini], range: (lo, hi), .. } in (0..self.len).filter_map(|j| self.entry(j)) {
            for f in init::fini_calls(fini, array_words(init::Array { addr, len })) {
                let _ =
                    // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                    unsafe { crate::ffi::niji_machine_call0(usize::try_from(f).unwrap_or(0)) };
            }
            if self.owner_unload != 0 {
                let _ =
                    // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                    unsafe { crate::ffi::niji_machine_call3(self.owner_unload, w(lo), w(hi), 0) };
            }
        }
    }
}

/// The address of [`close_entry`], for `StartInfo::dlclose`.
pub(super) fn close_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (close_entry as *const ()).expose_provenance()
}

/// `dlclose(handle)` (DL-17; module documentation): 0, or -1 with the text `dlclose: invalid
/// handle` for NULL, a pointer that is not a handle, or a handle with no open left (pending
/// D-27.32, ruling #5006). A success clears a pending text (probe `== close` C-2).
extern "C" fn close_entry(handle: usize) -> i64 {
    room_wait();
    CALL.lock();
    STATE.lock();
    let mut f = Finis::NONE;
    let r = close_begin(handle, &mut f);
    STATE.unlock();
    if r.is_ok() && f.len > 0 {
        // The loader borrow has ended: a destructor may call `dlopen` or `dlclose` (C-8).
        f.run();
        STATE.lock();
        close_end(&f);
        STATE.unlock();
    }
    CALL.unlock();
    match r {
        Ok(()) => {
            dlerr::clear();
            0
        }
        Err(Fail) => -1,
    }
}

/// The address of [`pin_entry`], for `StartInfo::dl_pin`.
pub(super) fn pin_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (pin_entry as *const ()).expose_provenance()
}

/// A C++ `thread_local` destructor's hold on its object (spec s1_2_c_6: `__cxa_thread_atexit_impl`
/// keeps `dso` loaded until the destructor has run; DL-TLS-DTOR-PIN). `(0, dso)`: the `dlopen`ed
/// object holding the address `dso` gains a pin, and the result is its token (its index plus one);
/// 0 when `dso` is in no such object (the program, an initial object, `ld.so` or no object need
/// none). `(1, token)`: the destructor has run; drop that pin, and when it was the object's last and
/// no open holds it, unload what is no longer live as `dlclose` does (its finalisers run now).
/// A pinned object's slot is never reused, so a token names its object until it is dropped.
extern "C" fn pin_entry(op: usize, arg: usize) -> usize {
    if op == 0 {
        return pin(arg);
    }
    unpin(arg);
    0
}

fn pin(dso: usize) -> usize {
    if dso == 0 || LOADER.load(Acquire) == 0 {
        return 0;
    }
    STATE.lock();
    let mut token = 0;
    if let Some(l) = loader() {
        // The object holding `dso` (its whole range and extent, as `dlsym` finds a caller).
        let at = dlsym::holder(l, dso);
        if let Some((i, nd)) = at.filter(|&i| i >= l.n_start.get()).and_then(|i| Some((i, l.nodes.get(i)?))) {
            let pins = nd.pins.get().saturating_add(1);
            nd.pins.set(pins);
            // A saturated count can no longer be dropped exactly: the object stays for good.
            if pins == u32::MAX {
                nd.nodelete.set(true);
            }
            token = i.saturating_add(1);
        }
    }
    STATE.unlock();
    token
}

fn unpin(token: usize) {
    let Some(i) = token.checked_sub(1) else { return };
    room_wait();
    CALL.lock();
    STATE.lock();
    let mut f = Finis::NONE;
    if let Some(l) = loader()
        && let Some(nd) = l.nodes.get(i).filter(|nd| !nd.gone.get() && nd.pins.get() > 0) {
            let pins = nd.pins.get().saturating_sub(1);
            nd.pins.set(pins);
            if pins == 0 && nd.opens.get() == 0 && !nd.nodelete.get() {
                collect(l, &mut f);
            }
        }
    STATE.unlock();
    if f.len > 0 {
        // As in `close_entry`: a destructor may call `dlopen` or `dlclose`.
        f.run();
        STATE.lock();
        close_end(&f);
        STATE.unlock();
    }
    CALL.unlock();
}

/// Drop one open of `handle`; fill `f` with what is to be unloaded (marked finalising).
fn close_begin(handle: usize, f: &mut Finis) -> Result<(), Fail> {
    let invalid = || fail_parts(&[b"dlclose: invalid handle"]);
    let Some(l) = loader() else { return Err(invalid()) };
    reclaim(l);
    if handle != 0 && handle == super::debug::vdso_map() {
        // The vDSO is never unloaded and its handle counts nothing (probed: 0, still loaded).
        return Ok(());
    }
    let Some(i) = dlsym::handle_index(l, handle) else { return Err(invalid()) };
    let start = i < l.n_start.get();
    let Some(node) = l.nodes.get(i) else { return Err(invalid()) };
    if start {
        // The program and its start-time objects are never unloaded (C-9: 0).
        node.opens.set(node.opens.get().saturating_sub(1));
        return Ok(());
    }
    if node.opens.get() == 0 {
        return Err(invalid());
    }
    let opens = node.opens.get().saturating_sub(1);
    node.opens.set(opens);
    if opens > 0 || node.nodelete.get() {
        return Ok(());
    }
    collect(l, f);
    Ok(())
}

/// Fill `f` with every object no longer live, in finalisation order (marked finalising).
fn collect(l: &Loader, f: &mut Finis) {
    let ln = l.n.get();
    with_scratch_mut(l, |s| {
        let (s_keep, s_stack) = match s {
            Some(s) => (Some(&mut s.keep), Some(&mut s.stack)),
            None => (None, None),
        };
        let (mut keep0, mut stack0) = ([false; CAP], [0u32; CAP]);
        let keep = room(&mut keep0, s_keep, ln, false);
        let stack = room(&mut stack0, s_stack, ln, 0);
        live_set(l, &[], keep, stack);
        let n = l.log().len();
        for k in (0..n).rev() {
            let j = l.log().get(k).map_or(usize::MAX, |&j| ix(j));
            if !keep.get(j).copied().unwrap_or(true) {
                f.add(l, j);
            }
        }
        // A published object the log could not hold: after the logged ones.
        for j in (0..ln).rev() {
            if !keep.get(j).copied().unwrap_or(true) {
                f.add(l, j);
            }
        }
        if f.len > 0 {
            f.owner_unload = owner_unload(l);
        }
    });
}

/// Which objects stay (plan §1): every object that is initial, `nodelete`, open, pinned, in-flight
/// (`loading`), or finalising in an outer call (`set`'s own excepted), and every object reachable
/// from one through its dependencies and its relocations' bindings.
/// `keep` and `stack` hold `l.n` entries (`keep` all false).
fn live_set(l: &Loader, set: &[bool], keep: &mut [bool], stack: &mut [u32]) {
    let mut sp = 0usize;
    let push = |keep: &mut [bool], stack: &mut [u32], sp: &mut usize, i: usize| {
        if let (Some(k), Some(s)) = (keep.get_mut(i), stack.get_mut(*sp))
            && !*k {
                *k = true;
                *s = ix32(i);
                *sp = sp.saturating_add(1);
            }
    };
    let n_start = l.n_start.get();
    for (i, nd) in l.nodes.upto(l.n.get()).enumerate() {
        let mine = set.get(i).copied().unwrap_or(false);
        if !nd.gone.get()
            && (i < n_start || nd.nodelete.get() || nd.opens.get() > 0 || nd.pins.get() > 0 || nd.loading.get() || (nd.finalising.get() && !mine))
        {
            push(keep, stack, &mut sp, i);
        }
    }
    while sp > 0 {
        sp = sp.saturating_sub(1);
        let i = stack.get(sp).map_or(0, |&i| ix(i));
        for &d in l.deps_of(i).iter().chain(l.binds_of(i)) {
            let d = ix(d);
            if !l.gone(d) {
                push(keep, stack, &mut sp, d);
            }
        }
    }
}

/// After the finalisers of `f` ran: unpublish and retire every object of the set that is still not
/// reachable (one a destructor opened again stays, its destructors run), then [`reclaim`].
fn close_end(f: &Finis) {
    let Some(l) = loader() else { return };
    f.release(l);
    let ln = l.n.get();
    let n_out = with_scratch_mut(l, |s| {
        let (s_set, s_keep, s_stack, s_out) = match s {
            Some(s) => (Some(&mut s.set), Some(&mut s.keep), Some(&mut s.stack), Some(&mut s.out)),
            None => (None, None, None, None),
        };
        let (mut set0, mut keep0, mut stack0, mut out0) = ([false; CAP], [false; CAP], [0u32; CAP], [0u32; CAP]);
        let set = room(&mut set0, s_set, ln, false);
        for j in f.set() {
            if let Some(b) = set.get_mut(j) {
                *b = true;
            }
        }
        let keep = room(&mut keep0, s_keep, ln, false);
        live_set(l, set, keep, room(&mut stack0, s_stack, ln, 0));
        let mut tls = super::NewTls::none();
        let mut generation = super::tls_generation();
        let out = room(&mut out0, s_out, ln, 0);
        let mut n_out = 0usize;
        for j in f.set() {
            if let Some(nd) = l.nodes.get(j) {
                nd.finalising.set(false);
            }
            if keep.get(j).copied().unwrap_or(true) {
                continue;
            }
            if n_out == 0 {
                super::debug::change(niji_ld::debug::State::Delete);
            }
            if let Some(id) = unload(l, j) {
                // Words other than the ID are not read for a release. A batch the table cannot grow
                // for is released at once, as a `dlclose` of its own would (the storage it filled is
                // kept, so the next push has room): any number of modules goes, with no memory.
                let m = [0, 0, 0, id, 0];
                if tls.mods.push(m).is_err() {
                    super::release_tls(thread_walk(l), &mut tls, generation);
                    tls.mods.clear();
                    let _ = tls.mods.push(m);
                }
                generation = l.with_ids_mut(|ids, more| ids.release(id, generation, more.all_mut()));
            }
            if let Some(o) = out.get_mut(n_out) {
                *o = ix32(j);
                n_out = n_out.saturating_add(1);
            }
        }
        if n_out == 0 {
            return 0;
        }
        super::debug::change(niji_ld::debug::State::Consistent);
        // A survivor relocated with an unloaded root's scope now searches its own (`dlsym`'s
        // `RTLD_DEFAULT`/`RTLD_NEXT`).
        for i in l.n_start.get()..ln {
            let r = l.nodes.get(i).map_or(0, |nd| ix(nd.root.get()));
            if !l.gone(i) && l.gone(r)
                && let Some(nd) = l.nodes.get(i) {
                    nd.root.set(ix32(i));
                }
        }
        if !tls.mods.is_empty() {
            super::release_tls(thread_walk(l), &mut tls, generation);
        }
        l.with_retired_mut(|retired| {
            let mut n_ret = l.n_retired.get();
            for &j in out.get(..n_out).unwrap_or(&[]) {
                // Never short: `grow_to` gave the list room for every object.
                if let Some(r) = retired.get_mut(n_ret) {
                    *r = (j, false);
                    n_ret = n_ret.saturating_add(1);
                }
            }
            l.n_retired.set(n_ret);
        });
        n_out
    });
    if n_out > 0 {
        reclaim(l);
    }
}

/// Unpublish object `j`: the readers' table (and `dlpi_subs`), the chain, the global scope, the
/// constructor log, its static TLS place; its TLS module ID when it had one.
fn unload(l: &Loader, j: usize) -> Option<u64> {
    super::readers::unpublish(j);
    let (prev, next) = l.nodes.get(j).map_or((0, 0), |nd| (nd.l_prev.load(Relaxed), nd.l_next.load(Relaxed)));
    if let Some(p) = l.index_of(prev).and_then(|p| l.nodes.get(p)) {
        p.l_next.store(next, Release);
    }
    if let Some(nx) = l.index_of(next).and_then(|x| l.nodes.get(x)) {
        nx.l_prev.store(prev, Release);
    }
    // The head of another namespace's chain (the base one's, the program, is never unloaded):
    // the namespace's `r_map` moves on (null once empty, N-9), and its scope root goes with it.
    let ns = l.nodes.get(j).map_or(0, |nd| nd.ns.get());
    if let Some(s) = (ns != 0).then(|| super::debug::space(usize::from(ns))).flatten() {
        // Its `next` is a node, or the shared objects' link maps (or none) after the last one.
        let node_next = l.index_of(next).is_some();
        if prev == 0 {
            s.set_head(if node_next { next } else { 0 });
        }
        if !node_next {
            s.shared_after(prev);
        }
        if s.root() == Some(j) {
            s.set_root(None);
        }
    }
    let ng = l.n_global.get();
    let w = l.with_global_mut(|global| {
        let mut w = 0usize;
        for r in 0..ng {
            let g = global.get(r).copied().unwrap_or(j);
            if g != j {
                if let Some(slot) = global.get_mut(w) {
                    *slot = g;
                }
                w = w.saturating_add(1);
            }
        }
        w
    });
    l.n_global.set(w);
    let n = l.n_log.load(Relaxed);
    let w = l.with_log_mut(|log| {
        let mut w = 0usize;
        for r in 0..n {
            let g = log.get(r).copied().unwrap_or(0);
            if ix(g) != j {
                if let Some(slot) = log.get_mut(w) {
                    *slot = g;
                }
                w = w.saturating_add(1);
            }
        }
        w
    });
    l.n_log.store(w, Release);
    l.with_unique_mut(|u| u.purge_obj(j));
    let tls = l.objs_upto(l.n.get()).get(j).and_then(|o| o.tls);
    // The node's own `l_next`, range and path stay as they were until the slot is reused: a
    // `dladdr` reader standing on it ([`View`]) walks on to the live chain. Lookups under the lock
    // skip it by `gone`.
    if let Some(nd) = l.nodes.get(j) {
        nd.gone.set(true);
        nd.global.set(false);
        nd.opens.set(0);
        nd.pins.set(0);
        nd.dev.set(u64::MAX);
        nd.ino.set(u64::MAX.wrapping_sub(1));
    }
    let p = tls?;
    if p.tp_offset == ltls::NO_STATIC {
        // On-demand blocks (DL-19): each thread's is freed by the release walk; the descriptor
        // records of the module go now.
        super::tls::desc_release(p.module);
    } else {
        l.with_surplus_mut(|s| {
            let _ = s.free(p.tp_offset);
        });
    }
    Some(p.module)
}

/// Unmap every retired object no reader can still see, then give the slots at the end of the table
/// back: `n` and the arenas shrink over freed slots. Never waits. Two steps per object: the parity
/// flips once the readers of the one before have left ([`readers::drained`](super::readers::drained)),
/// and the object is unmapped when the readers counted before that flip have left in turn. With no
/// reader inside, both steps happen at once; otherwise at a later `dlopen`/`dlclose`.
fn reclaim(l: &Loader) {
    for _ in 0..2 {
        if !super::readers::drained() {
            break;
        }
        let waiting = l.with_retired_mut(|retired| {
            let (mut w, mut waiting) = (0usize, false);
            let n_retired = l.n_retired.get();
            for r in 0..n_retired {
                let (j, flipped) = retired.get(r).copied().unwrap_or((0, false));
                if flipped {
                    if let Some(nd) = l.nodes.get(ix(j)) {
                        let (res_base, res_span) = nd.reserve.get();
                        let (file_at, file_len) = nd.file.get();
                        map::Mapper::unmap(&mut SysMapper { fd: -1 }, res_base, res_span);
                        let _ = raw::munmap(file_at, file_len);
                        nd.freed.set(true);
                        l.holes.set(l.holes.get().saturating_add(1));
                    }
                    continue;
                }
                if let Some(slot) = retired.get_mut(w) {
                    *slot = (j, true);
                }
                (w, waiting) = (w.saturating_add(1), true);
            }
            l.n_retired.set(w);
            waiting
        });
        if !waiting {
            break;
        }
        super::readers::flip();
    }
    let old_n = l.n.get();
    let n_start = l.n_start.get();
    let mut n = old_n;
    while n > n_start && l.nodes.get(n.wrapping_sub(1)).is_some_and(|nd| nd.gone.get() && nd.freed.get()) {
        n = n.wrapping_sub(1);
    }
    if n < old_n {
        l.holes.set(l.holes.get().saturating_sub(old_n.wrapping_sub(n)));
        l.n.set(n);
        let end = |(a, b): (u32, u32)| usize::try_from(a).unwrap_or(0).saturating_add(usize::try_from(b).unwrap_or(0));
        let binds_end = |nd: &Node| {
            let (a, b) = nd.binds.get();
            end((a, b.max(nd.binds_cap.get())))
        };
        let deps_top = l.nodes.upto(n).filter(|nd| !nd.gone.get()).map(|nd| end(nd.deps.get()).max(binds_end(nd))).max().unwrap_or(0);
        // A path (and any trailing `given` name stored after its NUL) stays until its slot is
        // freed: an unloaded object in its grace period may still be named to a reader (`l_name`,
        // `dlpi_name`, `dli_fname`), and live objects' `Obj::name` slices borrow this arena.
        let names_top = l.live_names_top(n);
        l.deps.set_top(deps_top);
        l.names.set_top(names_top);
    }
    RETIRED.store(l.n_retired.get(), Relaxed);
    TOP.store(l.n.get(), Relaxed);
}

/// Retired objects past which a `dlopen` or `dlclose` first waits for the readers to drain
/// (ruling #5651): a quarter of the tables in place, a count (DL-PROCESS-OBJECTS part 2: the
/// tables grow, so it bounds the memory that retired objects hold, not a table). A reader preempted
/// inside `dl_iterate_phdr` stalls every unmap, so without the wait a loop of opens and closes
/// would grow the tables without end.
const RETIRED_WAIT: usize = 128;
/// `Loader::n_retired` and `Loader::n` as [`reclaim`] last left them, read without the locks by
/// [`room_wait`].
static RETIRED: AtomicUsize = AtomicUsize::new(0);
static TOP: AtomicUsize = AtomicUsize::new(0);

/// Whether a `dlopen`/`dlclose` must make room first: more than [`RETIRED_WAIT`] objects retired,
/// or any retired while the table's top is past three quarters. The second case is readers that
/// are always inside some walk: each reclaim then frees only the objects retired before the
/// previous flip while the newest stay at the top, and the freed slots below become holes; a set
/// goes into the first run of them that holds it ([`settle`]), so the top climbs only when no run
/// does (sets larger than the holes), by every epoch's opens with few retired.
fn room_short() -> bool {
    let r = RETIRED.load(Relaxed);
    r > RETIRED_WAIT || (r > 0 && TOP.load(Relaxed) > CAP.saturating_sub(RETIRED_WAIT) && TOP.load(Relaxed) <= CAP)
}
/// The poll interval of [`room_wait`] (`CLOCK_MONOTONIC`, nanoseconds).
const ROOM_POLL_NS: i64 = 50_000;
const CLOCK_MONOTONIC: i64 = 1;

/// At the entry of `dlopen` and `dlclose`, holding no loader lock: while [`room_short`], reclaim,
/// and wait (poll) for the readers to drain when that was not enough. Never waits when the calling thread holds [`CALL`] (a constructor or
/// destructor: a reader may be blocked on that lock) or is inside a read section (it may be the
/// reader); the call then goes on and grows the tables past their first generation (failing
/// only when no memory is left for them). Each drain lets [`reclaim`] unmap what was flipped before it, so the loop
/// ends once the readers present now have left.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn room_wait() {
    while room_short() {
        if CALL.held_by_caller() || super::readers::inside() {
            return;
        }
        CALL.lock();
        STATE.lock();
        if let Some(l) = loader() {
            reclaim(l);
        }
        STATE.unlock();
        CALL.unlock();
        if !room_short() {
            return;
        }
        while !super::readers::drained() {
            let ts = [0i64, ROOM_POLL_NS];
            let _ =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `clock_nanosleep(2)`.
                unsafe { crate::ffi_sys::niji_sys_clock_nanosleep(CLOCK_MONOTONIC, 0, ts.as_ptr().cast::<c_void>(), core::ptr::null_mut()) };
        }
    }
}

/// Record, for each new object `base..k`, the objects its relocations bound to that its own
/// dependencies do not list (a start-time object never unloads: left out). When the arena cannot
/// grow (no memory) the definer becomes `nodelete` instead (it then stays, never unmapped under its
/// user), so this never fails the call.
/// Objects past `k` up to `end` are loaded ones above a set that went below the top.
fn record_binds(l: &Loader, base: usize, k: usize, end: usize, b: &Binds) {
    let n_start = l.n_start.get();
    for i in base..k {
        let wanted = |l: &Loader, j: usize| b.has(i, j) && !l.deps_of(i).contains(&ix32(j));
        // Room for the whole list first: one list is one span. Without it the list holds what the
        // rest of its generation takes.
        let most = (n_start..end).filter(|&j| wanted(l, j)).count();
        let start = l.deps.open(most).unwrap_or_else(|| l.deps.top());
        for j in n_start..end {
            if !wanted(l, j) {
                continue;
            }
            if !l.deps.push(ix32(j))
                && let Some(nd) = l.nodes.get(j) {
                    nd.nodelete.set(true);
                }
        }
        if let Some(nd) = l.nodes.get(i) {
            let len = u32::try_from(l.deps.top().saturating_sub(start)).unwrap_or(0);
            nd.binds.set((u32::try_from(start).unwrap_or(0), len));
            nd.binds_cap.set(len);
        }
    }
}

/// A failed call whose dlerror text is set (always before the attempt is unwound: the text's parts
/// may lie in the attempt's mappings and arena spans).
struct Fail;

/// What the search for one name found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    /// Not found.
    Missing,
    /// Under `RTLD_NOLOAD`: a file that is not loaded and has no header fault (NULL with no text).
    NotLoaded,
    /// From [`find`]: not found, reported as too long because the name or path exceeds the limits
    /// ([`dl::miss_too_long`], D-27.119). From [`candidate`]: this candidate's open was refused as
    /// too long, so [`find`] passes it over and keeps searching.
    TooLong,
    /// An object already in the loader (or earlier in this attempt).
    Loaded(usize),
    /// A new object, now at index `k` of the attempt.
    New(usize),
    /// A candidate refused: the reason and the path it was found at (a span of the path arena).
    Refused(Refusal, (u32, u32)),
    /// Out of room (objects, paths or dependency entries) or a mapping failure: libniji's own text.
    Full(&'static [u8]),
}

/// The search context of one call: the start's environment, auxiliary vector and the cache.
struct Env {
    secure: bool,
    library_path: Option<&'static [u8]>,
    origin_path: Option<&'static [u8]>,
    features: niji_rt::cpu::Features,
    cache: Option<(&'static [u8], Cache<'static>)>,
    /// The `LD_DEBUG=libs` writer, when asked for ([`super::io::libs_log`]).
    libs_log: Option<niji_ld::search::LibsLog>,
}

impl Env {
    fn read() -> Env {
        Env::read_with(true)
    }

    /// The environment without the cache (a caller that lists directories, never opens a name).
    fn read_paths() -> Env {
        Env::read_with(false)
    }

    fn read_with(with_cache: bool) -> Env {
        let (envp, auxv) = (start_arg(2), start_arg(3));
        let mut copy = [0u64; AUXV_WORDS_MAX];
        let words = if auxv == 0 { 0 } else { read_auxv(auxv, &mut copy).unwrap_or(0) };
        let aux = Auxv::from_words(copy.get(..words).unwrap_or(&[]));
        let secure = start::secure(&aux);
        // Only the `LD_` entries: the settings read here (`LD_LIBRARY_PATH`, `LD_ORIGIN_PATH`, `LD_DEBUG`) are
        // among them, and the others are never measured.
        let ld = start::ld_env(ld_entries(envp));
        let features = Native::features(&aux, &crate::sys::CSys);
        // `ld.so --library-path` replaces LD_LIBRARY_PATH and `--inhibit-cache` the cache, as at start.
        // (`read_cache` reads none after `--inhibit-cache`.)
        let (option_path, _) = super::state::program_options();
        let cache = if with_cache { read_cache() } else { None };
        Env { secure, library_path: option_path.or(ld.library_path), origin_path: ld.origin_path, features, cache, libs_log: super::io::libs_log(secure, ld.debug) }
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            secure: self.secure,
            library_path: if self.secure { None } else { self.library_path },
            origin_path: if self.secure { None } else { self.origin_path },
            platform: PlatformRef::Of(&self.features, super::state::intel),
            hwcaps: super::state::program_hwcaps().unwrap_or_else(|| Native::hwcaps(&self.features)),
            cache: self.cache.as_ref().map(|(_, c)| c).into(),
            libs_log: self.libs_log,
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        if let Some((f, _)) = self.cache {
            let _ = raw::munmap(f.as_ptr().expose_provenance(), f.len());
        }
    }
}

/// The search scope of object `i`: its `DT_RPATH`, `DT_RUNPATH` and `$ORIGIN` (the directory of
/// the path it was opened by; unknown for a start-time object without one).
fn scope_of(l: &Loader, i: usize) -> Scope<'static> {
    let Some(o) = l.objs_upto(l.n.get().max(i.saturating_add(1))).get(i).copied() else { return Scope::default() };
    let origin = if i == 0 {
        // The program's has no path of its own ([`look_up_origin`]).
        Some(l.origin_bytes()).filter(|d| !d.is_empty())
    } else {
        let path = l.path(i);
        path.iter().rposition(|&b| b == b'/').and_then(|p| path.get(..p.max(1)))
    };
    // UNSAFE(slice): a span of the loader's path arena, which rewinds only past freed objects, or
    // the program's published origin.
    #[allow(unsafe_code)]
    // SAFETY: the bytes stay in the loader's mapping for the process's lifetime and a written span
    // is never rewritten while it is in use: a failed attempt rewinds only past its own spans, and
    // `reclaim` only past the spans of objects already unmapped; the origin is written once.
    let origin: Option<&'static [u8]> = origin.map(|s| unsafe { conv::bytes_at(s.as_ptr().expose_provenance(), s.len()) });
    // The path `ld.so --inhibit-rpath` matches: the one the object was loaded by (the program's: empty).
    let loaded: &[u8] = if i == 0 { b"" } else { l.path(i) };
    let list = |tag| super::image::search_list(&o.dynm, tag, loaded);
    Scope { rpath: list(DT_RPATH), runpath: list(DT_RUNPATH), origin }
}

/// Whether a search can expand the program's `$ORIGIN`: a token in its `DT_RPATH` or `DT_RUNPATH`.
fn origin_listed(l: &Loader) -> bool {
    let Some(o) = l.objs_upto(l.n.get()).first() else { return false };
    [DT_RPATH, DT_RUNPATH].into_iter().any(|t| dyn_string(&o.dynm, t).is_some_and(|s| s.contains(&b'$')))
}

/// Look up the program's `$ORIGIN` once (DL-RUNPATH): the start's when it looked it up, else by
/// the start's rule now ([`super::link::program_origin`]), so `dlopen`, `RTLD_DI_SERINFO` and
/// `RTLD_DI_ORIGIN` expand it as the start did. Cold: only for a search that can expand it.
#[cold]
#[inline(never)]
fn look_up_origin(l: &Loader) {
    if l.origin_tried.get() {
        return;
    }
    l.origin_tried.set(true);
    let mut out = PathBuf::default();
    let len = START_ORIGIN[1].load(Acquire);
    if len != 0 {
        // UNSAFE(slice): the start's copy of the program's origin in its path store.
        #[allow(unsafe_code)]
        // SAFETY: the start kept the bytes in its path store, never released or rewritten, and
        // published their length (Release) after writing them.
        let kept = unsafe { conv::bytes_at(START_ORIGIN[0].load(Relaxed), len) };
        if !out.push(kept) {
            return;
        }
    } else if !super::link::program_origin(START_RUN_PATH.load(Relaxed), &mut out) {
        return;
    }
    l.set_origin(out.as_bytes());
}

/// [`candidate`] under `RTLD_NOLOAD`, given the file's [`dl::noload_fault`]: the file dropped, then
/// "not loaded" (NULL, no text), passed over in a search, or refused with its text.
fn noload_answer(l: &Loader, fault: Option<Refusal>, shown: &[u8], searched: bool, drop_file: impl FnOnce()) -> Option<Found> {
    drop_file();
    match fault {
        None => Some(Found::NotLoaded),
        Some(r) if r.skipped(searched) => None,
        Some(r) => Some(l.keep(shown).map_or(Found::Full(NO_ROOM), |s| Found::Refused(r, s))),
    }
}

/// Open the candidate `path` for the attempt whose next index is `k`; see [`Found`].
// The arena spans and indices are checked before use.
#[allow(clippy::indexing_slicing)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn candidate(l: &'static Loader, path: &[u8], bind: super::image::Bind<'_>, k: usize, searched: bool, noload: bool, page: u64) -> Option<Found> {
    let given = bind.name;
    let cpath = path.as_ptr().expose_provenance();
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, core::ptr::with_exposed_provenance(cpath), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    // A name the kernel refuses as too long: passed over like any unopened candidate, with its
    // cause kept for the text ([`find`]).
    if fd.checked_neg() == Some(i64::from(niji_kernel::Errno::ENAMETOOLONG.get())) {
        return Some(Found::TooLong);
    }
    let fd32 = i32::try_from(fd).ok().filter(|&f| f >= 0)?;
    let close = || {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
    };
    let shown = path.strip_suffix(b"\0").unwrap_or(path);
    let mut st = niji_kernel::uapi::Stat::default();
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } != 0 {
        close();
        return None;
    }
    // The binding guard (TRUSTED-FILES-DESIGN section 4), before an already-loaded match: a secure process takes no library that group or others can write from the cache or a default directory.
    if bind.refuses_mode(st.mode) {
        close();
        super::trusted::report_binding(&st, path, super::trusted::Reason::Writable);
        return None;
    }
    if let Some(j) = (0..k).find(|&j| l.nodes.get(j).is_some_and(|nd| !nd.gone.get() && (nd.dev.get(), nd.ino.get()) == (st.dev, st.ino)) && l.in_space(j)) {
        close();
        // A cache entry answers for its key only when the loaded object's own `DT_SONAME` agrees.
        if !bind.binds(|| l.objs_upto(k).get(j).and_then(|o| o.soname)) {
            super::trusted::report_binding(&st, path, super::trusted::Reason::Soname);
            return None;
        }
        if l.loading(j) {
            return Some(if noload { Found::NotLoaded } else { Found::Full(IN_FLIGHT_TEXT) });
        }
        return Some(Found::Loaded(j));
    }
    let refused = |l: &Loader, r: Refusal| Some(l.keep(shown).map_or(Found::Full(NO_ROOM), |s| Found::Refused(r, s)));
    let kind = st.mode & S_IFMT;
    if kind == S_IFDIR {
        close();
        return refused(l, Refusal::Directory);
    }
    if kind != S_IFREG {
        close();
        return Some(Found::Full(b"cannot read file data: not a regular file"));
    }
    let Some(len) = usize::try_from(st.size).ok().filter(|&s| s >= niji_ld::elf::EHDR_SIZE) else {
        close();
        return refused(l, Refusal::TooShort);
    };
    let Ok(at) = super::map_view(fd32, len) else {
        close();
        return Some(Found::Full(b"cannot read file data"));
    };
    // UNSAFE(slice): the candidate's file, mapped read-only above.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file. It is unmapped on
    // every path that drops the object (refusal, failed attempt) after the last use of the slice,
    // and otherwise kept for the process's lifetime (the loaded object's `Obj` reads it).
    let file: &'static [u8] = unsafe { conv::bytes_at(at, len) };
    let drop_file = || {
        let _ = raw::munmap(at, len);
        close();
    };
    // `RTLD_NOLOAD` reads the header stage only; load policy is never asked (D-27.120).
    if noload {
        return noload_answer(l, dl::noload_fault::<Native>(file), shown, searched, drop_file);
    }
    // COMPAT-19: an object asking for an executable stack, accepted under the start-time tunable.
    let mut exec_stack = false;
    let elf = match dl::check::<Native>(file, page) {
        Ok(e) => e,
        Err(Refusal::ExecutableStack) if exec_stack_accepted(fd32) => match dl::check_accepting_exec_stack::<Native>(file, page) {
            Ok(e) => {
                exec_stack = true;
                e
            }
            Err(r) => {
                drop_file();
                return refused(l, r);
            }
        },
        Err(r) if r.skipped(searched) => {
            drop_file();
            return None;
        }
        Err(r) => {
            drop_file();
            return refused(l, r);
        }
    };
    let Ok(Some(dynm)) = elf.dynamic() else {
        drop_file();
        return refused(l, Refusal::NoDynamic);
    };
    if init::checked_hooks(&dynm, 0, false).is_err() {
        drop_file();
        return refused(l, Refusal::Malformed);
    }
    // A cache entry whose object names another soname than the name looked up is not the name's library: skipped, the search goes on.
    if !bind.binds(|| dyn_string(&dynm, DT_SONAME)) {
        drop_file();
        super::trusted::report_binding(&st, path, super::trusted::Reason::Soname);
        return None;
    }
    // D-21.6: with the calling thread's shadow stack on, an object not marked for it.
    if crate::ffi::niji_machine_ssp() != 0 && !niji_ld::shstk::marked::<Native>(&elf) && !shstk_unmarked(l) {
        drop_file();
        return refused(l, Refusal::Shstk);
    }
    // `ld.so` by any path is the start-time `ld.so` (ruling #5126).
    if dyn_string(&dynm, DT_SONAME) == Some(Native::INTERP.as_bytes()) {
        drop_file();
        return Some(l.by_soname(Native::INTERP.as_bytes(), k).map_or(Found::Missing, Found::Loaded));
    }
    // Room in every object table for object `k` (DL-PROCESS-OBJECTS part 2: memory is the bound).
    if !l.grow_to(k.saturating_add(1), k) {
        drop_file();
        return Some(Found::Full(NO_ROOM));
    }
    let loaded = if exec_stack {
        map::load_accepting_exec_stack::<Native, _>(&mut SysMapper { fd: fd32 }, file, page)
    } else {
        map::load::<Native, _>(&mut SysMapper { fd: fd32 }, file, page)
    };
    close();
    let loaded = match loaded {
        Ok(x) => x,
        Err(e) => {
            let _ = raw::munmap(at, len);
            return refused(l, dl::of_map_error(e));
        }
    };
    if exec_stack {
        // Before the object's relocation and constructors, which may need the executable stack;
        // kept if the set later fails (the reference's stacks stay executable too).
        super::exec_main_stack(start_arg(3), START_PAGE.load(Relaxed));
        call_stack_exec(l);
    }
    let Ok(sym) = Object::new(dynm) else {
        loaded.unmap(&mut SysMapper { fd: -1 });
        let _ = raw::munmap(at, len);
        super::readers::count_unmapped(1);
        return refused(l, Refusal::Malformed);
    };
    let Some((span, kept_given)) = l.keep_names(shown, given) else {
        loaded.unmap(&mut SysMapper { fd: -1 });
        let _ = raw::munmap(at, len);
        super::readers::count_unmapped(1);
        return Some(Found::Full(NO_ROOM));
    };
    let o = Obj::new(dynm, loaded.bias, kept_given, None);
    report_nonshared(&elf, shown);
    l.objs.set(k, o);
    l.syms.set(k, sym);
    let name = l.names.addr(usize::try_from(span.0).unwrap_or(usize::MAX));
    describe(l, k, &o, name, (st.dev, st.ino), true);
    let node = &l.nodes[k];
    node.path.set(span);
    node.deps.set((0, 0));
    node.opens.set(0);
    node.pins.set(0);
    node.global.set(false);
    node.ns.set(l.space.get());
    node.nodelete.set(dynm.get(dl::DT_FLAGS_1).is_some_and(|f| f & dl::DF_1_NODELETE != 0));
    node.fini.set([0; 3]);
    node.file.set((at, len));
    node.reserve.set((loaded.base, loaded.span));
    node.binds.set((0, 0));
    node.binds_cap.set(0);
    node.finalising.set(false);
    node.gone.set(false);
    node.freed.set(false);
    node.loading.set(false);
    // Its reader entry, invisible until the set is published.
    super::readers::stage(k, node.l_addr.get(), name, usize::try_from(loaded.phdr).unwrap_or(0), usize::from(loaded.phnum));
    Some(Found::New(k))
}

const IN_FLIGHT_TEXT: &[u8] = b"cannot load object while its relocation is in progress";

/// Find `name` (needed by object `by`, or by the caller for the root) for the attempt whose next
/// index is `k`: a bare name first matches a loaded object's `DT_SONAME` (P-2), then the search runs
/// with `chain` as requesters.
fn find(l: &'static Loader, name: &[u8], chain: &[Scope<'_>], env: &Env, k: usize, noload: bool, page: u64) -> Found {
    let bare = dl::bare(name);
    if bare {
        if let Some(j) = l.by_soname(name, k).or_else(|| l.by_given(name, k)) {
            return Found::Loaded(j);
        }
        if l.in_flight_name(name, k) {
            return if noload { Found::NotLoaded } else { Found::Full(IN_FLIGHT_TEXT) };
        }
    } else if let Some(j) = l.by_soname(Native::INTERP.as_bytes(), k).filter(|&j| l.nodes.get(j).is_some_and(|nd| nd.l_name.get() != 0 && c_string(nd.l_name.get()) == name)) {
        // `ld.so` by the path its link map is named by (its `PT_INTERP` path), RTLD_NOLOAD included
        // (probed: another path to its file is not it).
        return Found::Loaded(j);
    }
    let ctx = env.ctx();
    let mut out = Found::Missing;
    // Which causes the candidates' opens failed with, for the miss's text (`dl::miss_too_long`).
    let (mut too_long, mut other) = (false, false);
    let found = search::search::<Native>(name, chain, &ctx, &mut |p: &mut PathBuf, via: Via| {
        let Some(c) = p.c_str() else { return false };
        match candidate(l, c, super::image::Bind { via, name }, k, bare, noload, page) {
            Some(Found::TooLong) => {
                too_long = true;
                false
            }
            Some(f) => {
                out = f;
                true
            }
            None => {
                other = true;
                false
            }
        }
    });
    if !found && dl::miss_too_long(name, too_long, other) {
        return Found::TooLong;
    }
    out
}

/// `dlopen`'s namespace argument to the loader's entry: the caller's namespace (probe N-11).
const LMID_CALLER: i64 = i64::MIN;
/// `<dlfcn.h>`'s `LM_ID_BASE` and `LM_ID_NEWLM`.
const LM_ID_BASE: i64 = 0;
const LM_ID_NEWLM: i64 = -1;
const EINVAL_TEXT: &[u8] = b": Invalid argument";

/// One `dlopen` or `dlmopen` under the lock: the handle (0 on failure) and the constructors to run.
/// The namespace (DL-22, D-27.110, the texts of probe N-6 and N-7): `dlopen` loads into its
/// caller's, `dlmopen` into `lmid`'s (an existing one, or a new one for `LM_ID_NEWLM`); an
/// `RTLD_GLOBAL` load into a namespace other than the base one is refused.
fn open_locked(file: usize, mode: i32, caller: usize, lmid: i64) -> (usize, Ctors) {
    let given: &[u8] = if file == 0 { b"" } else { c_string(file) };
    let m = match dl::mode(mode) {
        Ok(m) => m,
        Err(e) => {
            if e.prefixed() {
                dlerr::set(&[given, b": ", e.text()]);
            } else {
                dlerr::set(&[e.text()]);
            }
            return (0, Ctors::none());
        }
    };
    if lmid == LM_ID_NEWLM {
        if m.global {
            dlerr::set(&[b"invalid mode", EINVAL_TEXT]);
            return (0, Ctors::none());
        }
        if given.is_empty() {
            dlerr::set(&[b"invalid namespace", EINVAL_TEXT]);
            return (0, Ctors::none());
        }
        if m.noload {
            // Nothing can be loaded in a namespace not made yet: no text (N-6).
            dlerr::clear();
            return (0, Ctors::none());
        }
    }
    let Some(l) = loader() else {
        dlerr::set(&[given, b": cannot set up the dynamic loader's state"]);
        return (0, Ctors::none());
    };
    reclaim(l);
    let space = match lmid {
        LMID_CALLER => l.nodes.get(dlsym::caller_index(l, caller)).map_or(0, |nd| nd.ns.get()),
        LM_ID_BASE => 0,
        LM_ID_NEWLM => match super::debug::space_new().and_then(|k| u16::try_from(k).ok()) {
            Some(k) => k,
            None => {
                dlerr::set(&[given, b": no more namespaces available for dlmopen()", EINVAL_TEXT]);
                return (0, Ctors::none());
            }
        },
        k => match usize::try_from(k).ok().filter(|&k| super::debug::space(k).is_some_and(|s| s.head() != 0)).and_then(|k| u16::try_from(k).ok()) {
            Some(k) => k,
            None => {
                dlerr::set(&[given, b": invalid target namespace in dlmopen()", EINVAL_TEXT]);
                return (0, Ctors::none());
            }
        },
    };
    if space != 0 && m.global {
        dlerr::set(&[b"invalid mode", EINVAL_TEXT]);
        return (0, Ctors::none());
    }
    if space != 0 {
        libc_of(l);
    }
    if given.is_empty() {
        // The program's handle from any namespace (N-2).
        reopen(l, 0, m);
        dlerr::clear();
        return (l.node_addr(0), Ctors::none());
    }
    // The vDSO is in namespace 0 only: another namespace searches for a file of its name (N-12).
    if let Some(h) = (space == 0).then(|| vdso_handle(given)).flatten() {
        dlerr::clear();
        return (h, Ctors::none());
    }
    let prev_space = l.space.replace(space);
    let r = load_set(l, given, m, caller);
    l.space.set(prev_space);
    match r {
        // Also an `RTLD_NOLOAD` open of a file not loaded (handle 0): it clears the pending text.
        Ok((h, ctors)) => {
            dlerr::clear();
            (h, ctors)
        }
        Err(Fail) => (0, Ctors::none()),
    }
}

/// The vDSO's handle (its link map, which the start put after the program's) for `given` equal to
/// its link map's name `linux-vdso.so.1`, `RTLD_NOLOAD` or not; `None` for any other name or when
/// the process has no vDSO. A bare name matches a loaded object before any search, so a file of
/// that name is never opened (probed on the Zen 1 host: the same handle both ways, a path never
/// matches). `RTLD_GLOBAL` does not add it to the global scope (D-27.107). Out of line: a rare name.
#[cold]
#[inline(never)]
fn vdso_handle(given: &[u8]) -> Option<usize> {
    let map = super::debug::vdso_map();
    (map != 0 && given == b"linux-vdso.so.1").then_some(map)
}

/// One more `dlopen` of loaded object `i`: count, `RTLD_NODELETE`, `RTLD_GLOBAL` promotion.
fn reopen(l: &Loader, i: usize, m: Mode) {
    let promote = m.global && l.nodes.get(i).is_some_and(|n| !n.global.get());
    if let Some(node) = l.nodes.get(i) {
        let (opens, pin) = dl::reopen(node.opens.get());
        node.opens.set(opens);
        if pin || m.nodelete {
            node.nodelete.set(true);
        }
    }
    if promote {
        with_scratch_mut(l, |s| {
            let mut local0 = [0u32; CAP];
            let local = room(&mut local0, s.map(|s| &mut s.local), l.n.get(), 0);
            let len = local_scope(l, i, local);
            make_global(l, local.get(..len).unwrap_or(&[]));
        });
    }
}

/// The breadth-first local scope of `root` (itself first) into `out` (room for every object): its
/// length.
// `len` stays at most `out.len()`: every index is below `l.n` and appears once.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
fn local_scope(l: &Loader, root: usize, out: &mut [u32]) -> usize {
    let Ok(r) = u32::try_from(root) else { return 0 };
    let Some(first) = out.first_mut() else { return 0 };
    *first = r;
    let mut len = 1usize;
    let mut q = 0usize;
    while q < len {
        let deps = l.deps_of(ix(out[q]));
        for &d in deps {
            if len < out.len() && !out[..len].contains(&d) {
                out[len] = d;
                len += 1;
            }
        }
        q += 1;
    }
    len
}

/// Append `set`'s objects that are not global yet to the global scope (`RTLD_GLOBAL`).
fn make_global(l: &Loader, set: &[u32]) {
    l.with_global_mut(|global| {
        let mut ng = l.n_global.get();
        for &i in set {
            let i = ix(i);
            let Some(node) = l.nodes.get(i) else { continue };
            if node.gone.get() || node.loading.get() || node.global.get() {
                continue;
            }
            node.global.set(true);
            // Never short: `grow_to` gave the scope room for every object.
            if let Some(slot) = global.get_mut(ng) {
                *slot = i;
                ng = ng.saturating_add(1);
            }
        }
        l.n_global.set(ng);
    });
}

/// Unmap `base..k` and release their TLS placements and module IDs (shared by [`unwind`] and
/// [`unwind_reserved`]).
fn unwind_objects(l: &Loader, base: usize, k: usize) {
    // A failed first set of a namespace leaves it empty again (its id free, N-5).
    for i in base..k {
        let space = l.nodes.get(i).map_or(0, |nd| nd.ns.get());
        if let Some(s) = (space != 0).then(|| super::debug::space(usize::from(space))).flatten()
            && s.root() == Some(i) {
                s.set_root(None);
            }
    }
    for node in (base..k).filter_map(|i| l.nodes.get(i)) {
        let (res_base, res_span) = node.reserve.get();
        let (file_at, file_len) = node.file.get();
        map::Mapper::unmap(&mut SysMapper { fd: -1 }, res_base, res_span);
        let _ = raw::munmap(file_at, file_len);
    }
    super::readers::count_unmapped(k.saturating_sub(base));
    let cap = l.n.get().max(k);
    for i in (base..k).rev() {
        let tls = l.objs_upto(cap).get(i).and_then(|o| o.tls);
        if let Some(p) = tls {
            if p.tp_offset == ltls::NO_STATIC {
                super::tls::desc_release(p.module);
            } else {
                l.with_surplus_mut(|s| {
                    let _ = s.free(p.tp_offset);
                });
            }
            l.with_ids_mut(|ids, more| ids.put_back(p.module, more.all_mut()));
        }
    }
}

/// Unmap the objects `base..k` of a failed attempt before Pass 2 unlocked `STATE`, and rewind the
/// arenas and the unique table.
fn unwind(l: &Loader, base: usize, k: usize, names_top: usize, deps_top: usize, unique_mark: usize) {
    unwind_objects(l, base, k);
    l.names.set_top(names_top);
    l.deps.set_top(deps_top);
    l.with_unique_mut(|u| u.truncate(unique_mark));
    if base < l.n.get() {
        // A set [`settle`] moved below the top: its slots are freed slots again.
        for i in base..k {
            if let Some(nd) = l.nodes.get(i) {
                free_slot(nd);
            }
        }
        l.holes.set(l.holes.get().saturating_add(k.saturating_sub(base)));
    }
}

/// Unmap `base..k` after Pass 2 reserved them and released `STATE`: invalidates pending/owned
/// `STB_GNU_UNIQUE` rows, scrubs any global-scope references to `base..k`, frees only `base..k`,
/// and lets [`reclaim`] shrink `n` and the arenas without disturbing objects loaded by nested calls.
fn unwind_reserved(l: &Loader, base: usize, k: usize, unique_tag: u64) {
    unwind_objects(l, base, k);
    l.with_unique_mut(|u| u.purge_tag(unique_tag, base, k));
    let ng = l.n_global.get();
    let w = l.with_global_mut(|global| {
        let mut w = 0usize;
        for r in 0..ng {
            let g = global.get(r).copied().unwrap_or(base);
            if !(base..k).contains(&g) {
                if let Some(slot) = global.get_mut(w) {
                    *slot = g;
                }
                w = w.saturating_add(1);
            }
        }
        w
    });
    l.n_global.set(w);
    let mut cleared = 0usize;
    for i in base..k {
        if let Some(nd) = l.nodes.get(i) {
            if nd.loading.get() {
                cleared = cleared.saturating_add(1);
            }
            free_slot(nd);
        }
    }
    l.n_loading.set(l.n_loading.get().saturating_sub(cleared));
    l.holes.set(l.holes.get().saturating_add(k.saturating_sub(base)));
    reclaim(l);
}

/// Mark `nd` an unused slot: unloaded and freed, matching no file.
fn free_slot(nd: &Node) {
    nd.gone.set(true);
    nd.freed.set(true);
    nd.loading.set(false);
    nd.finalising.set(false);
    nd.opens.set(0);
    nd.pins.set(0);
    nd.global.set(false);
    nd.deps.set((0, 0));
    nd.binds.set((0, 0));
    nd.binds_cap.set(0);
    nd.dev.set(u64::MAX);
    nd.ino.set(u64::MAX.wrapping_sub(1));
}

/// Move the new set `t..k`, written at the top and not yet relocated or published, into the first
/// run of freed slots below the top that holds it: its base there, or `None` (nothing changed) when
/// no run does. Freed slots are past their grace period, so no reader can be on them, and the set's
/// nodes, records and reader entries are not visible yet. The set's paths stay where they are; its
/// dependency lists are renumbered. The top slots it leaves are unused again (at and past `n`).
#[cold]
#[inline(never)]
fn settle(l: &Loader, t: usize, k: usize) -> Option<usize> {
    let s = k.checked_sub(t).filter(|&s| s > 0)?;
    let mut run = 0usize;
    let mut h = None;
    for i in l.n_start.get()..t {
        run = if l.nodes.get(i).is_some_and(|nd| nd.gone.get() && nd.freed.get()) { run.saturating_add(1) } else { 0 };
        if run == s {
            h = Some(i.wrapping_add(1).wrapping_sub(s));
            break;
        }
    }
    let h = h?;
    // Everything the move reads is there before anything moves: it never stops half way.
    let whole = |i: usize| {
        let deps = l.nodes.get(i).map(|nd| nd.deps.get());
        l.objs_upto(k).get(i).is_some() && syms_of(&l.syms, k).get(i).is_some() && deps.is_some_and(|d| d.1 == 0 || l.dep_span(d).len() == ix(d.1))
    };
    if !(t..k).all(whole) || !(h..h.wrapping_add(s)).all(|i| l.nodes.get(i).is_some()) {
        return None;
    }
    let to = |j: u32| -> u32 {
        let j = ix(j);
        if (t..k).contains(&j) { ix32(j.wrapping_sub(t).wrapping_add(h)) } else { ix32(j) }
    };
    for m in 0..s {
        let (src, dst) = (t.wrapping_add(m), h.wrapping_add(m));
        let (Some(o), Some(sy)) = (l.objs_upto(k).get(src).copied(), syms_of(&l.syms, k).get(src).copied()) else { continue };
        let Some(nd) = l.nodes.get(src) else { continue };
        let w = (
            nd.l_addr.get(), nd.l_name.get(), nd.l_ld.get(), nd.dev.get(), nd.ino.get(),
            nd.lo.get(), nd.hi.get(), nd.nodelete.get(), nd.ns.get(), nd.deps.get(),
            nd.path.get(), nd.file.get(), nd.reserve.get(),
        );
        // Checked above: the span is inside one mapped generation.
        let _ = l.deps.rewrite(ix(w.9 .0), ix(w.9 .1), to);
        l.objs.set(dst, o);
        l.syms.set(dst, sy);
        let prev = l.node_addr(dst.wrapping_sub(1));
        let Some(d) = l.nodes.get(dst) else { continue };
        d.l_addr.set(w.0);
        d.l_name.set(w.1);
        d.l_ld.set(w.2);
        d.dev.set(w.3);
        d.ino.set(w.4);
        d.lo.set(w.5);
        d.hi.set(w.6);
        d.nodelete.set(w.7);
        d.ns.set(w.8);
        d.deps.set(w.9);
        d.path.set(w.10);
        d.file.set(w.11);
        d.reserve.set(w.12);
        d.l_next.store(0, Relaxed);
        d.l_prev.store(prev, Relaxed);
        d.opens.set(0);
        d.pins.set(0);
        d.global.set(false);
        d.fini.set([0; 3]);
        d.binds.set((0, 0));
        d.binds_cap.set(0);
        d.root.set(0);
        d.finalising.set(false);
        d.gone.set(false);
        d.freed.set(false);
        d.loading.set(false);
        super::readers::restage(src, dst);
        if let Some(nd) = l.nodes.get(src) {
            free_slot(nd);
        }
    }
    l.holes.set(l.holes.get().saturating_sub(s));
    l.reordered.set(true);
    super::readers::reorder();
    Some(h)
}

/// The chain's last node once sets went below the top ([`settle`]): the walk from the program
/// along `l_next` (the live objects, each once).
#[cold]
#[inline(never)]
fn chain_tail(l: &Loader) -> usize {
    let mut i = 0usize;
    for _ in 0..l.n.get() {
        match chain_next(l, i) {
            Some(j) => i = j,
            None => break,
        }
    }
    i
}

/// The node after node `i` in the chain (the vDSO's link map stepped over), under the lock.
fn chain_next(l: &Loader, i: usize) -> Option<usize> {
    let next = l.nodes.get(i).map_or(0, |nd| super::debug::past_vdso(nd.l_next.load(Relaxed)));
    if next == 0 { None } else { l.index_of(next) }
}

/// Link the new set `base..k` (its own `l_next`s written) at the end of its namespace's list
/// (DL-22): after the namespace's last node, else as its head, and before the shared objects' link
/// maps (N-9). One Release store publishes it, as in the base namespace.
#[cold]
#[inline(never)]
fn link_in_space(l: &Loader, base: usize, k: usize) {
    let Some(s) = super::debug::space(usize::from(l.space.get())) else { return };
    let last = k.saturating_sub(1);
    let head = s.head();
    let ln = l.n.get();
    let tail = l.index_of(head).map(|mut i| {
        for _ in 0..ln {
            match chain_next(l, i) {
                Some(j) => i = j,
                None => break,
            }
        }
        i
    });
    let prev = tail.map_or(0, |t| l.node_addr(t));
    // The shared objects' link maps go after the set: the C library, then `ld.so` (ruling #9393).
    let mut maps = [(0usize, 0usize, 0usize); 2];
    let libc = l.libc.get();
    for j in 0..l.n_start.get() {
        if !l.shared(j) {
            continue;
        }
        let at = usize::from(j != libc);
        if let (Some(m), Some(nd)) = (maps.get_mut(at), l.nodes.get(j)) {
            *m = (nd.l_addr.get(), nd.l_name.get(), nd.l_ld.get());
        }
    }
    let after = s.link_shared(maps, l.node_addr(last));
    if let Some(nd) = l.nodes.get(last) {
        nd.l_next.store(after, Relaxed);
    }
    if let Some(nd) = l.nodes.get(base) {
        nd.l_prev.store(prev, Relaxed);
    }
    let first = l.node_addr(base);
    match tail.and_then(|t| l.nodes.get(t)) {
        Some(t) => t.l_next.store(first, Release),
        None => s.set_head(first),
    }
}

/// Pin the definers of committed unique-table entries recorded since mark `from`: an object whose
/// `STB_GNU_UNIQUE` definition was bound is never unloaded (plan §1, design §5).
fn pin_unique(l: &Loader, from: usize) {
    l.with_unique_mut(|u| {
        for obj in u.committed_owners(from) {
            if let Some(node) = l.nodes.get(obj)
                && !node.gone.get() {
                    node.nodelete.set(true);
                }
        }
    });
}

/// Commit and pin every alive `STB_GNU_UNIQUE` entry recorded by `load_set` attempt `tag`.
fn pin_and_commit_unique(l: &Loader, tag: u64) {
    l.with_unique_mut(|u| {
        u.commit_tag(tag, |obj| {
            if let Some(node) = l.nodes.get(obj)
                && !node.gone.get() {
                    node.nodelete.set(true);
                }
        });
    });
}

/// Give each new object (`base..k`) with `PT_TLS` a module ID and a place in the static surplus
/// (DL-16d, plan/ph14/dl-16-dlopen.md §5), recorded in its `Obj` for relocation and in `new` for
/// [`super::publish_tls`]; `new.mods` stays empty for a set without TLS. Nothing is written to any
/// thread yet. A block that has no place fails with `<path>: cannot allocate memory in static TLS
/// block` (dynamic blocks are DL-19's), as does a C library without the thread walk.
fn place_tls(l: &Loader, base: usize, k: usize, new: &mut super::NewTls) -> Result<(), Fail> {
    let (lo, hi, tp_align) = super::surplus();
    for i in base..k {
        let Some(mut o) = l.objs_upto(k).get(i).copied() else { continue };
        let Some(ph) = o.elf().find(pt::TLS) else { continue };
        let m = Module::of(&ph);
        let refused = |l: &Loader| fail_parts(&[l_path_static(l, i), b": ", Refusal::StaticTls.text()]);
        if !ltls::image_in_load(o.elf(), &m) {
            return Err(fail_parts(&[l_path_static(l, i), b": ", Refusal::Malformed.text()]));
        }
        if thread_walk(l) == 0 {
            return Err(refused(l));
        }
        let floor = super::module_floor();
        if (l.surplus_is_full() || l.ids_top(floor) >= MODS_IN_PLACE) && !tls_room_past(l, floor) {
            return Err(fail_parts(&[l_path_static(l, i), NO_MEMORY]));
        }
        // Only an object marked `DF_STATIC_TLS` (initial-exec accesses) needs a place in every
        // thread's static area; any other gets its block per thread on demand (DL-19), so the
        // surplus stays for the objects that need it.
        let static_tls = o.dynm.get(dt::FLAGS).is_some_and(|f| f & dt::DF_STATIC_TLS != 0);
        let off = if static_tls {
            let Some(off) = l.with_surplus_mut(|s| s.place::<Native>(lo, hi, tp_align, &m)) else { return Err(refused(l)) };
            off
        } else {
            let align = m.align.max(1);
            if !align.is_power_of_two() || align >= ltls::DYNAMIC {
                return Err(fail_parts(&[l_path_static(l, i), b": ", Refusal::Malformed.text()]));
            }
            ltls::NO_STATIC
        };
        let free = |l: &Loader| {
            if static_tls {
                l.with_surplus_mut(|s| {
                    let _ = s.free(off);
                });
            }
        };
        let Some(id) = l.with_ids_mut(|ids, more| ids.take(floor, more.all_mut())) else {
            free(l);
            return Err(refused(l));
        };
        let word = if static_tls { u64::from_ne_bytes(off.to_ne_bytes()) } else { ltls::DYNAMIC | m.align.max(1) };
        if new.mods.push([o.bias.wrapping_add(m.vaddr), m.filesz, m.memsz, id, word]).is_err() {
            l.with_ids_mut(|ids, more| ids.put_back(id, more.all_mut()));
            free(l);
            return Err(fail_parts(&[l_path_static(l, i), NO_MEMORY]));
        }
        o.tls = Some(Placed { module: id, tp_offset: off });
        l.objs.set(i, o);
    }
    Ok(())
}

/// The module IDs whose free bits and table entries are in place.
#[allow(clippy::as_conversions)] // const context: `try_from` is not const; 512 fits
const MODS_IN_PLACE: u64 = ltls::MODULES_MAX as u64;

/// [`place_tls`] past the room in place (DL-PROCESS-OBJECTS part 3, rare): a larger store of
/// surplus places when it is full, then, for the next new module ID, the word of its free bit and
/// its entry of the module table every new thread copies. `false` when a mapping cannot be made
/// (the store and words grown so far stay, as every table's generations do).
#[cold]
#[inline(never)]
fn tls_room_past(l: &Loader, floor: u64) -> bool {
    if l.surplus_is_full() && !l.with_surplus_mut(|s| s.store_mut().grow()) {
        return false;
    }
    let next = l.ids_top(floor).saturating_add(1);
    l.with_ids_mut(|_, more| more.reserve(ltls::ModuleIds::words_for(next))) && super::reserve_thread_mods(next)
}

/// [`Loader::grow_to`] past the room the tables have (more than [`CAP`] objects, rare): every
/// table's generations, the lock-held lists, the records' contiguous copies, the readers' table,
/// the `fin` store and the [`Scratch`] (made now the first time), each for `len` objects. `room`
/// moves only when all of them have it.
#[cold]
#[inline(never)]
fn grow_cold(l: &Loader, len: usize, written: usize) -> bool {
    if len > Gens::<CAP, OBJ_GENS>::MOST {
        return false;
    }
    let tables = l.nodes.reserve(len)
        && l.objs.reserve(len, written)
        && l.syms.reserve(len, written)
        && l.readers.reserve(super::readers::ENTRY_BYTES, len)
        && l.fin.reserve(len)
        && l.with_global_mut(|g| g.reserve(len))
        && l.with_log_mut(|log| log.reserve(len))
        && l.with_retired_mut(|r| r.reserve(len));
    if !tables {
        return false;
    }
    if l.scratch.get() == 0 {
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
        let Ok(at) = raw::mmap(0, size_of::<Scratch>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0) else { return false };
        l.scratch.set(at);
    }
    if !with_scratch_mut(l, |s| s.is_some_and(|s| s.reserve(len))) {
        return false;
    }
    l.room.set(len);
    true
}

/// Records in [`Loader::libc`] the start object that defines `__niji_thread_walk` at `NIJI_PRIVATE`
/// (the C library, whatever its name), once: only a load into another namespace asks (DL-22), so
/// a program that never calls `dlmopen` never looks.
#[cold]
#[inline(never)]
fn libc_of(l: &Loader) {
    if l.libc.get() != 0 {
        return;
    }
    let req = Request::new(start::private::THREAD_WALK, Want::Version(start::private::NODE));
    let n = START_N.load(Acquire).min(l.n.get());
    l.libc.set(syms_of(&l.syms, n).iter().position(|s| s.lookup(&req).ok().flatten().is_some()).unwrap_or(0));
}

/// The C library's `__niji_thread_walk` (a start object's, at `NIJI_PRIVATE`), looked up once
/// by the first `dlopen` that loads TLS; 0 when no start object has it.
fn thread_walk(l: &Loader) -> usize {
    if l.thread_walk.get() == 0 {
        let req = Request::new(start::private::THREAD_WALK, Want::Version(start::private::NODE));
        let n = START_N.load(Acquire).min(l.n.get());
        let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
        l.thread_walk.set(found.and_then(|a| usize::try_from(a).ok()).unwrap_or(0));
    }
    l.thread_walk.get()
}

/// COMPAT-19: whether the start-time `GLIBC_TUNABLES` (the environment and auxiliary vector the
/// process started with, as the search reads them) set `niji.compat.execstack=1`; never in a
/// secure process. Reached only for an object asking for an executable stack.
#[cold]
#[inline(never)]
fn exec_stack_accepted(fd: i32) -> bool {
    let (envp, auxv) = (start_arg(2), start_arg(3));
    let mut copy = [0u64; AUXV_WORDS_MAX];
    let words = if auxv == 0 { 0 } else { read_auxv(auxv, &mut copy).unwrap_or(0) };
    let secure = start::secure(&Auxv::from_words(copy.get(..words).unwrap_or(&[])));
    start::ld_env(env_entries(envp)).tunables.is_some_and(|t| niji::config::Tunables::parse(t, secure).exec_stack == Some(true))
        || super::exec_stack::listed(super::exec_stack::Mapped::Fd(fd), secure)
}

/// D-21.6: whether an object not marked for the shadow stack loads while it is on, in the mode the
/// start's tunables asked for (none: the process turned it on itself; the default rule):
/// refused, loaded, or loaded after the C library's `__niji_shstk_off` turned it off in every thread
/// (`permissive`; without that function, in the calling thread).
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn shstk_unmarked(l: &Loader) -> bool {
    use niji_ld::shstk::{on_dlopen, OnDlopen, ShstkMode};
    let m = niji_ld::shstk::mode_of(super::entry::SHSTK_WANTED.load(Relaxed) & !super::entry::EXEC_STACK_LISTED).unwrap_or(ShstkMode::Default);
    match on_dlopen(m, false) {
        OnDlopen::Load => true,
        OnDlopen::Refuse => false,
        OnDlopen::Disable => {
            let req = Request::new(start::private::SHSTK_OFF, Want::Version(start::private::NODE));
            let n = START_N.load(Acquire).min(l.n.get());
            let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
            match found.and_then(|a| usize::try_from(a).ok()) {
                Some(f) => {
                    let _ =
                        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                        unsafe { crate::ffi::niji_machine_call3(f, 0, 0, 0) };
                }
                None => {
                    // ARCH(x86_64): arch_prctl(158) ARCH_SHSTK_DISABLE (0x5002) of ARCH_SHSTK_SHSTK (1).
                    let _ = raw::syscall(158, [0x5002, 1, 0, 0, 0, 0]);
                }
            }
            true
        }
    }
}

/// COMPAT-19: call the C library's `__niji_stack_exec` (a start object's, at `NIJI_PRIVATE`) once
/// an object asking for an executable stack is accepted; nothing when no start object has it.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn call_stack_exec(l: &Loader) {
    let req = Request::new(start::private::STACK_EXEC, Want::Version(start::private::NODE));
    let n = START_N.load(Acquire).min(l.n.get());
    let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
    if let Some(f) = found.and_then(|a| usize::try_from(a).ok()) {
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call3(f, 0, 0, 0) };
    }
}

/// COMPAT-19 at start without libniji's C library (`run_init`): the program or a start-up
/// dependency asking for an executable stack was accepted; before any constructor, the later thread
/// stacks of a start object defining `__niji_stack_exec` are made executable (the loader made the
/// main stack executable).
#[cold]
#[inline(never)]
pub(super) fn stacks_executable_at_start() {
    CALL.lock();
    STATE.lock();
    if let Some(l) = loader() {
        call_stack_exec(l);
    }
    STATE.unlock();
    CALL.unlock();
}

/// The C library's `__niji_owner_unload` (a start object's, at `NIJI_PRIVATE`; D-27.29),
/// looked up once by the first `dlclose` that unloads an object; 0 when no start object has it.
fn owner_unload(l: &Loader) -> usize {
    if l.owner_unload.get() == 0 {
        let req = Request::new(start::private::OWNER_UNLOAD, Want::Version(start::private::NODE));
        let n = START_N.load(Acquire).min(l.n.get());
        let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
        l.owner_unload.set(found.and_then(|a| usize::try_from(a).ok()).unwrap_or(0));
    }
    l.owner_unload.get()
}

/// The text of a failed attempt that found `f` for `name`.
fn found_text<'a>(l: &'a Loader, name: &'a [u8], f: Found, out: &'a mut [&'a [u8]; 3]) -> &'a [&'a [u8]] {
    match f {
        Found::Missing => *out = [name, b": ", dl::FILE_MISSING],
        Found::TooLong => *out = [name, b": ", dl::NAME_TOO_LONG],
        Found::Refused(r, span) => {
            let p = l.path_span(span).unwrap_or(name);
            *out = [p, b": ", r.text()];
        }
        Found::Full(t) => *out = [name, b": ", t],
        Found::Loaded(_) | Found::New(_) | Found::NotLoaded => return &[],
    }
    &out[..]
}

/// Pass 2 dry-run [`reloc::Image`]: collects each IFUNC `(resolver, store_addr, addend_base,
/// width)` under `STATE` without invoking user code or mutating the image.
struct CollectIfuncs {
    calls: Table<(u64, u64, u64, u8), INLINE>,
    pending: Option<u64>,
    has_narrow: bool,
    oom: bool,
    lazy: LazyMode,
}

impl CollectIfuncs {
    fn new(lazy: LazyMode) -> Self {
        Self { calls: Table::new((0, 0, 0, 0)), pending: None, has_narrow: false, oom: false, lazy }
    }
}

impl reloc::Image for CollectIfuncs {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        let Some(resolver) = self.pending.take() else { return };
        let w = u8::try_from(bytes.len()).unwrap_or(0);
        let base = if w == 8 {
            <[u8; 8]>::try_from(bytes).map_or(0, u64::from_le_bytes)
        } else {
            self.has_narrow = true;
            0
        };
        if self.calls.push((resolver, at, base, w)).is_err() {
            self.oom = true;
        }
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        reloc::Image::load(&mut ProcImage::eager(), at, out);
    }
    fn copy(&mut self, _to: u64, _from: u64, _len: u64) {}
    fn call(&mut self, resolver: u64) -> u64 {
        self.pending = Some(resolver);
        0
    }
    fn protect(&mut self, _at: u64, _len: u64, _prot: i32) -> Result<(), ()> {
        Ok(())
    }
    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        reloc::Image::lazy_words(&mut ProcImage::with_lazy(self.lazy), i)
    }
}

/// Pass 2 replay [`reloc::Image`] for rare non-8-byte IFUNC relocations: feeds pre-computed
/// resolver results without running user code under `STATE`.
struct ReplayIfuncs<'a> {
    vals: &'a [u64],
    cursor: usize,
    lazy: LazyMode,
}

impl reloc::Image for ReplayIfuncs<'_> {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        reloc::Image::store(&mut ProcImage::eager(), at, bytes);
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        reloc::Image::load(&mut ProcImage::eager(), at, out);
    }
    fn copy(&mut self, _to: u64, _from: u64, _len: u64) {}
    fn call(&mut self, _resolver: u64) -> u64 {
        let v = self.vals.get(self.cursor).copied().unwrap_or(0);
        self.cursor = self.cursor.saturating_add(1);
        v
    }
    fn protect(&mut self, _at: u64, _len: u64, _prot: i32) -> Result<(), ()> {
        Ok(())
    }
    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        reloc::Image::lazy_words(&mut ProcImage::with_lazy(self.lazy), i)
    }
}

/// Load `given` and the objects it needs as one new set, or re-open it (module documentation).
// Indices below CAP are checked before each store; the per-object tables hold `k - base` entries.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::too_many_lines)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn load_set(l: &'static Loader, given: &[u8], m: Mode, caller: usize) -> Result<(usize, Ctors), Fail> {
    let page = START_PAGE.load(Relaxed);
    let mut base = l.n.get();
    let (names_top, deps_top) = (l.names.top(), l.deps.top());
    let unique_mark = l.unique_len();
    let unique_tag = l.next_unique_tag();
    let who = dlsym::caller_index(l, caller);
    let env = Env::read();
    // The program's `$ORIGIN` for its own `$ORIGIN` name or an LD_LIBRARY_PATH token (its lists'
    // tokens looked it up when the loader was made).
    let token = |s: Option<&[u8]>| s.is_some_and(|s| s.contains(&b'$'));
    if !l.origin_tried.get() && ((who == 0 && token(Some(given))) || token(env.library_path)) {
        look_up_origin(l);
    }
    let chain = [scope_of(l, who), scope_of(l, 0)];
    let chain = if who == 0 { &chain[..1] } else { &chain[..] };
    let root = find(l, given, chain, &env, base, m.noload, page);
    let mut k = base;
    match root {
        Found::Loaded(i) => {
            reopen(l, i, m);
            return Ok((l.node_addr(i), Ctors::none()));
        }
        Found::NotLoaded => return Ok((0, Ctors::none())),
        Found::New(_) => k += 1,
        f => {
            let t = fail_text(l, given, f, who);
            unwind(l, base, base, names_top, deps_top, unique_mark);
            return Err(t);
        }
    }
    // Breadth-first over the new objects' DT_NEEDED (each the requester of its own).
    // Indices relative to `base`.
    let mut edges: Table<(Rel, Rel), EDGES_INLINE> = Table::new((Rel(0), Rel(0)));
    let mut q = base;
    while q < k {
        let o = l.objs_upto(k)[q];
        // Room for every entry first: one list is one span (the arena grows; only memory bounds it).
        let Some(dep_start) = l.deps.open(o.dynm.needed().count()) else {
            let t = fail_parts(&[given, NO_MEMORY]);
            unwind(l, base, k, names_top, deps_top, unique_mark);
            return Err(t);
        };
        for needed in o.dynm.needed() {
            let Ok(needed) = needed else {
                let t = fail_parts(&[l_path_static(l, q), b": ", Refusal::Malformed.text()]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            };
            let chain = [scope_of(l, q), scope_of(l, 0)];
            let f = if needed == Native::INTERP.as_bytes() {
                l.by_soname(needed, k).map_or_else(|| find(l, needed, &chain, &env, k, false, page), Found::Loaded)
            } else {
                find(l, needed, &chain, &env, k, false, page)
            };
            let j = match f {
                Found::Loaded(j) => j,
                Found::New(j) => {
                    k += 1;
                    j
                }
                Found::Missing => {
                    let t = fail_parts(&[needed, b": ", dl::FILE_MISSING]);
                    unwind(l, base, k, names_top, deps_top, unique_mark);
                    return Err(t);
                }
                f => {
                    let t = fail_text(l, needed, f, who);
                    unwind(l, base, k, names_top, deps_top, unique_mark);
                    return Err(t);
                }
            };
            let edge_full = j >= base && edges.push((Rel(ix32(q - base)), Rel(ix32(j - base)))).is_err();
            // The push stays in the room `open` found (one entry per `DT_NEEDED` entry at most).
            if edge_full || !l.deps.push(ix32(j)) {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            }
        }
        l.nodes[q].deps.set((u32::try_from(dep_start).unwrap_or(0), u32::try_from(l.deps.top() - dep_start).unwrap_or(0)));
        q += 1;
    }
    // The whole set is known: when freed slots below the top can hold it, it goes to the first run
    // that does (a process that closes objects out of order keeps its tables at what it holds).
    if l.holes.get() >= k - base
        && let Some(h) = settle(l, base, k) {
            (base, k) = (h, h + (k - base));
        }
    // Every loaded object and the set: `end` is `k` unless the set went below the top.
    let end = k.max(l.n.get());
    // The set's per-object tables, sized now, while the attempt can still be unwound: from here on
    // only a relocation, version or TLS failure can stop it.
    let Some(mut set_tables) = SetTables::new(base, k - base, end) else {
        let t = fail_parts(&[given, NO_MEMORY]);
        unwind(l, base, k, names_top, deps_top, unique_mark);
        return Err(t);
    };
    // Versions, then pass 1 over the whole set: no foreign code yet.
    // The new set's requirements only (D-27.113): every other object's were checked when it was loaded.
    if let Err(e) = reloc::check_versions_of(l.objs_upto(end), base..k, |j| !l.gone(j) && !l.loading(j)) {
        let t = version_text(l, end, e);
        unwind(l, base, k, names_top, deps_top, unique_mark);
        return Err(t);
    }
    // Static TLS places before relocation (its TPOFF / DTPMOD values need them, DL-16d).
    let mut new_tls = super::NewTls::none();
    if let Err(t) = place_tls(l, base, k, &mut new_tls) {
        unwind(l, base, k, names_top, deps_top, unique_mark);
        return Err(t);
    }
    for i in base..k {
        l.nodes[i].root.set(ix32(base));
    }
    let lazy_mode = if m.lazy && !m.deepbind && !super::state::bind_now() { LazyMode::Dlopen } else { LazyMode::Eager };
    // Pass 1 in its own scope so every `Scratch`, `objs`, `syms`, and `unique` borrow ends before
    // Pass 2 releases `STATE` to run user IFUNC resolvers.
    let mut local_saved: Table<u32, INLINE> = Table::new(0);
    let mut scope_saved: Table<usize, INLINE> = Table::new(0);
    let has_deferred = with_scratch_mut(l, |s| -> Result<bool, Fail> {
        let (s_local, s_scope, s_seen) = match s {
            Some(s) => (Some(&mut s.local), Some(&mut s.scope), Some(&mut s.seen)),
            None => (None, None, None),
        };
        let (mut local0, mut scope0, mut seen0) = ([0u32; CAP], [0usize; CAP], [false; CAP]);
        let local = room(&mut local0, s_local, end, 0);
        let llen = local_scope(l, base, local);
        // The new set's scope (plan §2): the global scope, then the root's local scope; with
        // `RTLD_DEEPBIND` the local scope first. Each object once.
        let scope = room(&mut scope0, s_scope, end, 0);
        let mut sn = 0usize;
        let seen = room(&mut seen0, s_seen, end, false);
        let cur_space = l.space.get();
        if cur_space == 0 {
            let global = l.global().iter().copied();
            let local_it = local[..llen].iter().map(|&i| ix(i));
            let mut push = |i: usize| {
                if i < seen.len() && !seen[i] && sn < scope.len() {
                    seen[i] = true;
                    scope[sn] = i;
                    sn += 1;
                }
            };
            if m.deepbind {
                local_it.chain(global).for_each(&mut push);
            } else {
                global.chain(local_it).for_each(&mut push);
            }
        } else {
            // Another namespace (DL-22): the first set into an empty one is its global scope (N-2).
            if let Some(s) = super::debug::space(usize::from(cur_space)).filter(|s| s.head() == 0 && s.root().is_none()) {
                s.set_root(Some(base));
            }
            match space_scope(l, &local[..llen], m.deepbind, scope, seen) {
                Some(n) => sn = n,
                None => {
                    let t = fail_parts(&[given, NO_MEMORY]);
                    unwind(l, base, k, names_top, deps_top, unique_mark);
                    return Err(t);
                }
            }
        }
        let start = l.start_global();
        let (objs, syms) = (objs_of(&l.objs, end), syms_of(&l.syms, end));
        let set = Objects { objs, syms, global: &scope[..sn] };
        let SetTables { binds, deferred, .. } = &mut set_tables;
        // One memo room for pass 1, mapped only if an object uses it (LD-SYMBOL-INDEX-MEMO).
        let mut room_memo = MemoMap::default();
        let mut memo = reloc::SymbolMemo::new(&mut room_memo);
        let mut img = ProcImage::with_lazy(lazy_mode);
        let pass1 = l.with_unique_mut(|table| {
            let mut unique = Uniq { table, syms, start, binds: Some(binds), space: cur_space, nodes: &l.nodes, tag: unique_tag };
            for i in (base..k).rev() {
                match reloc::relocate_first::<Native, _>(&set, i, &mut img, page, &mut unique, &mut memo) {
                    Ok(d) => deferred[i - base] = d,
                    Err(e) => return Err((i, e)),
                }
            }
            Ok(())
        });
        if let Err((i, e)) = pass1 {
            let t = reloc_text(l, i, e);
            unwind(l, base, k, names_top, deps_top, unique_mark);
            return Err(t);
        }
        let any_deferred = (0..(k - base)).any(|j| deferred[j]);
        if m.global {
            if local_saved.reserve(llen).is_err() {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            }
            local_saved[..llen].copy_from_slice(&local[..llen]);
        }
        if any_deferred {
            if scope_saved.reserve(sn).is_err() {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            }
            scope_saved[..sn].copy_from_slice(&scope[..sn]);
        }
        Ok(any_deferred)
    })?;
    // Record Pass 1 bindings before Pass 2 so any re-entrant `dlclose` inside an IFUNC resolver
    // keeps every definer bound by `base..k` alive.
    record_binds(l, base, k, end, &set_tables.binds);
    // Pass 2: run user IFUNC resolvers outside `STATE` with `base..k` reserved (`loading = true`)
    // so re-entrant `dlopen`/`dlsym`/`dlclose`/lazy-bind cannot alias borrows or overwrite slots.
    let mut reserved = false;
    let seq_before = l.publish_seq.get();
    if has_deferred {
        l.n.set(end);
        for i in base..k {
            l.nodes[i].loading.set(true);
        }
        l.n_loading.set(l.n_loading.get().saturating_add(k.saturating_sub(base)));
        reserved = true;
        let saved_space = l.space.get();
        let mut active_scope: Table<usize, INLINE> = Table::new(0);
        if active_scope.reserve(scope_saved.len()).is_err() {
            let t = fail_parts(&[given, NO_MEMORY]);
            unwind_reserved(l, base, k, unique_tag);
            return Err(t);
        }
        let mut room_memo = MemoMap::default();
        let mut memo = reloc::SymbolMemo::new(&mut room_memo);
        for i in (base..k).rev().filter(|&i| set_tables.deferred[i - base]) {
            let mut asn = 0usize;
            for &o in scope_saved.iter() {
                if !l.gone(o) {
                    active_scope[asn] = o;
                    asn += 1;
                }
            }
            let cur_n = l.n.get();
            let mut collect = CollectIfuncs::new(lazy_mode);
            l.space.set(saved_space);
            let dry = {
                let start = l.start_global();
                let (objs, syms) = (objs_of(&l.objs, cur_n), syms_of(&l.syms, cur_n));
                let set = Objects { objs, syms, global: &active_scope[..asn] };
                l.with_unique_mut(|table| {
                    let mut unique = Uniq { table, syms, start, binds: None, space: saved_space, nodes: &l.nodes, tag: unique_tag };
                    reloc::relocate_deferred::<Native, _>(&set, i, &mut collect, &mut unique, &mut memo)
                })
            };
            if let Err(e) = dry {
                let t = reloc_text(l, i, e);
                unwind_reserved(l, base, k, unique_tag);
                return Err(t);
            }
            if collect.oom {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind_reserved(l, base, k, unique_tag);
                return Err(t);
            }
            // All loader borrows ended; clear transient load state and unlock `STATE` before
            // invoking user IFUNC resolvers.
            l.space.set(0);
            STATE.unlock();
            let mut all_vals: Table<u64, INLINE> = Table::new(0);
            let mut vals_oom = false;
            let record_all = collect.has_narrow;
            for &(resolver, store_p, zero_val, width) in collect.calls.iter() {
                let s = u64::from_ne_bytes(
                    // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                    unsafe { crate::ffi::niji_machine_call0(usize::try_from(resolver).unwrap_or(0)) }.to_ne_bytes());
                if record_all {
                    if all_vals.push(s).is_err() {
                        vals_oom = true;
                    }
                } else if width == 8 {
                    reloc::Image::store(&mut ProcImage::eager(), store_p, &zero_val.wrapping_add(s).to_le_bytes());
                }
            }
            STATE.lock();
            l.space.set(saved_space);
            if vals_oom {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind_reserved(l, base, k, unique_tag);
                return Err(t);
            }
            if record_all {
                let mut asn = 0usize;
                for &o in scope_saved.iter() {
                    if !l.gone(o) {
                        active_scope[asn] = o;
                        asn += 1;
                    }
                }
                let cur_n = l.n.get();
                let mut replay = ReplayIfuncs { vals: &all_vals, cursor: 0, lazy: lazy_mode };
                let rep = {
                    let start = l.start_global();
                    let (objs, syms) = (objs_of(&l.objs, cur_n), syms_of(&l.syms, cur_n));
                    let set = Objects { objs, syms, global: &active_scope[..asn] };
                    l.with_unique_mut(|table| {
                        let mut unique = Uniq { table, syms, start, binds: None, space: saved_space, nodes: &l.nodes, tag: unique_tag };
                        reloc::relocate_deferred::<Native, _>(&set, i, &mut replay, &mut unique, &mut memo)
                    })
                };
                if let Err(e) = rep {
                    let t = reloc_text(l, i, e);
                    unwind_reserved(l, base, k, unique_tag);
                    return Err(t);
                }
            }
        }
        l.space.set(saved_space);
    }
    // Re-fetch `objs` at current `n`: a nested `dlopen` may have grown `wide`, and a nested
    // `dlclose` may have reclaimed freed tail slots above `k` (never resurrect `l.n..end`).
    let cur_n = l.n.get().max(k);
    {
        let objs = objs_of(&l.objs, cur_n);
        // Each new dynamic array's address entries as run-time addresses, before any reader or
        // constructor sees the object (DL-DYNAMIC-RELOC).
        for o in &objs[base..k] {
            reloc::publish_dynamic(o, &mut ProcImage::eager());
        }
        if let Err(i) = reloc::protect_relro(&objs[base..k], &mut ProcImage::eager(), page) {
            let t = fail_parts(&[l_path_static(l, base + i), b": cannot apply additional memory protection after relocation"]);
            if reserved {
                unwind_reserved(l, base, k, unique_tag);
            } else {
                unwind(l, base, k, names_top, deps_top, unique_mark);
            }
            return Err(t);
        }
    }
    // Every thread gets the new modules' blocks, and later threads the table, before any code
    // can reach them (DL-16d; nothing below fails).
    if !new_tls.mods.is_empty() {
        super::publish_tls(l.thread_walk.get(), &mut new_tls);
    }
    // Publication, after pass 2 and before the constructors (plan §4): one Release store links the
    // whole new set into the chain, one makes it visible to the readers (`dl_iterate_phdr`,
    // `_dl_find_object`) with `dlpi_adds`. The debugger rendezvous announces it around the change.
    if l.publish_seq.get() != seq_before {
        l.reordered.set(true);
        super::readers::reorder();
    }
    if reserved {
        let mut cleared = 0usize;
        for i in base..k {
            if l.nodes[i].loading.replace(false) {
                cleared = cleared.saturating_add(1);
            }
        }
        l.n_loading.set(l.n_loading.get().saturating_sub(cleared));
    }
    super::debug::change(niji_ld::debug::State::Add);
    for i in base..k {
        let next = if i + 1 < k { l.node_addr(i + 1) } else { 0 };
        l.nodes[i].l_next.store(next, Relaxed);
    }
    if l.space.get() == 0 {
        // The chain's tail, after which the set goes (the chain is in load order, probe P-12): the
        // last object of the base namespace below the set that is not unloaded (the program at
        // least), or, once a set went below the top or a nested load published, the chain's last node.
        let tail = if l.reordered.get() {
            chain_tail(l)
        } else {
            (0..base).rev().find(|&i| !l.nodes[i].gone.get() && !l.nodes[i].loading.get() && l.nodes[i].ns.get() == 0).unwrap_or(0)
        };
        l.n.set(cur_n);
        let first = l.node_addr(base);
        l.nodes[base].l_prev.store(l.node_addr(tail), Relaxed);
        l.nodes[tail].l_next.store(first, Release);
    } else {
        l.n.set(cur_n);
        link_in_space(l, base, k);
    }
    l.publish_seq.set(l.publish_seq.get().wrapping_add(1));
    super::readers::publish(base, k);
    super::debug::change(niji_ld::debug::State::Consistent);
    let (opens, pin) = dl::reopen(l.nodes[base].opens.get());
    l.nodes[base].opens.set(opens);
    if pin || m.nodelete {
        l.nodes[base].nodelete.set(true);
    }
    pin_and_commit_unique(l, unique_tag);
    if m.global {
        make_global(l, &local_saved);
    }
    // Constructors of the new set, dependencies first (D-27.19).
    let SetTables { order, work, ctors, .. } = &mut set_tables;
    let len = init::init_order(k - base, &edges, order, work).unwrap_or(0);
    for &j in &order[..len] {
        let i = base + j;
        let o = l.objs_upto(cur_n)[i];
        let h = init::checked_hooks(&o.dynm, o.bias, false).unwrap_or_default();
        l.nodes[i].fini.set([h.fini_array.addr, h.fini_array.len, h.fini]);
        // Never fails: `SetTables::new` gave the table room for every new object.
        let _ = ctors.calls.push((h.init, h.init_array.addr, h.init_array.len));
        let n = l.n_log.load(Relaxed);
        // Never short: `grow_to` gave the log room for every object.
        l.with_log_mut(|log| {
            if let Some(slot) = log.get_mut(n) {
                *slot = ix32(i);
                l.n_log.store(n + 1, Release);
            }
        });
    }
    Ok((l.node_addr(base), set_tables.ctors))
}

/// The scope of a new set loaded into another namespace (DL-22; `load_set`'s for the base one):
/// the namespace's global scope, then the root's local scope `local` (`RTLD_DEEPBIND`: the other
/// way round), each object once. `None` when the namespace's scope does not fit the buffers.
#[cold]
#[inline(never)]
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // `sn` stays below `scope.len()`
fn space_scope(l: &Loader, local: &[u32], deepbind: bool, scope: &mut [usize], seen: &mut [bool]) -> Option<usize> {
    let (mut g0, mut gl0) = ([0usize; CAP], [0u32; CAP]);
    let gn = l.global_of(l.space.get(), &mut g0, &mut gl0)?;
    let mut sn = 0usize;
    let mut push = |i: usize| {
        if i < seen.len() && !seen[i] && sn < scope.len() {
            seen[i] = true;
            scope[sn] = i;
            sn += 1;
        }
    };
    let global = g0[..gn].iter().copied();
    let local_it = local.iter().map(|&i| ix(i));
    if deepbind {
        local_it.chain(global).for_each(&mut push);
    } else {
        global.chain(local_it).for_each(&mut push);
    }
    Some(sn)
}

/// One `dlopen`'s tables with an entry per new object (index - `base`), all sized before the set
/// is relocated: the bindings its relocations make, its pass-2 marks, its init walk and its
/// constructors (filled in init order).
struct SetTables {
    binds: Binds,
    deferred: Table<bool, INLINE>,
    order: Table<usize, INLINE>,
    work: Table<init::Walk, INLINE>,
    ctors: Ctors,
}

impl SetTables {
    /// The tables for `n` new objects from index `base`; `None` when one cannot grow to `n`.
    fn new(base: usize, n: usize, end: usize) -> Option<Self> {
        // A bit per object up to `end` (every loaded object and the set), whole words (`CAP` bits
        // within `CAP` objects).
        let width = base.checked_add(n)?.max(end).max(CAP).div_ceil(64);
        let mut s = SetTables { binds: Binds { base, width, bits: Table::new(0) }, deferred: Table::new(false), order: Table::new(0), work: Table::new(init::Walk::default()), ctors: Ctors::none() };
        s.binds.bits.reserve(n.checked_mul(width)?).ok()?;
        s.deferred.reserve(n).ok()?;
        s.order.reserve(n).ok()?;
        s.work.reserve(n).ok()?;
        s.ctors.calls.reserve(n).ok()?;
        s.ctors.calls.clear();
        Some(s)
    }
}

/// Set the calling thread's dlerror text to `parts` (copied at once into its record).
fn fail_parts(parts: &[&[u8]]) -> Fail {
    dlerr::set(parts);
    Fail
}

/// The path of object `i` (its name when it has none) as a `'static` slice.
fn l_path_static(l: &Loader, i: usize) -> &'static [u8] {
    let p = l.path(i);
    let p = if p.is_empty() { l.objs_upto(l.n.get().max(i.saturating_add(1))).get(i).map_or(&b"?"[..], |o| o.name) } else { p };
    // UNSAFE(slice): bytes in the loader's mapping or an object's image, both kept for the process.
    #[allow(unsafe_code)]
    // SAFETY: the slice is copied into the dlerror record (`fail_parts`) before any arena rewind.
    unsafe {
        conv::bytes_at(p.as_ptr().expose_provenance(), p.len())
    }
}

fn fail_text(l: &Loader, name: &[u8], f: Found, who: usize) -> Fail {
    if let Found::Refused(Refusal::ExecutableStack, span) = f {
        // COMPAT-19 (ruling of 2026-11-20): the object, the `dlopen` caller and the ways in.
        let p = l.path_span(span).unwrap_or(name);
        // The program's own entry has an empty path: name it by `argv[0]`.
        let from = l_path_static(l, who);
        let argv0 = || Some(start_arg(1)).filter(|&v| v != 0).and_then(|v| usize::try_from(super::stack_word(v)).ok()).filter(|&a| a != 0).map_or(&b"the program"[..], c_string);
        let from = if from.is_empty() { argv0() } else { from };
        return fail_parts(&[p, b": ", Refusal::ExecutableStack.text(), b" (dlopen called from ", from, b"); ", dl::EXEC_STACK_WAYS]);
    }
    let mut out: [&[u8]; 3] = [b"", b"", b""];
    let parts = found_text(l, name, f, &mut out);
    fail_parts(parts)
}

fn version_text(l: &Loader, k: usize, e: VersionError<'_>) -> Fail {
    fn by_file<'a>(l: &'a Loader, k: usize, file: &'a [u8]) -> &'a [u8] {
        match l.objs_upto(k).iter().enumerate().position(|(j, o)| !l.gone(j) && (o.soname == Some(file) || o.name == file)) {
            Some(j) if !l.path(j).is_empty() => l.path(j),
            _ => file,
        }
    }
    match e {
        VersionError::NoVersions { by, file, version } | VersionError::Missing { by, file, version } => {
            fail_parts(&[by_file(l, k, file), b": version `", version, b"' not found (required by ", l_path_static(l, by), b")"])
        }
        VersionError::Elf(by, _) => fail_parts(&[l_path_static(l, by), b": ", Refusal::Malformed.text()]),
    }
}

fn reloc_text(l: &Loader, i: usize, e: RelocError<'_>) -> Fail {
    let who = l_path_static(l, i);
    match e {
        RelocError::Undefined(sym) => fail_parts(&[who, b": undefined symbol: ", sym]),
        RelocError::IndirectExternAccess(sym) => {
            let msg = e.message();
            fail_parts(&[who, b": ", msg, sym])
        }
        e => {
            let msg = e.message();
            fail_parts(&[who, b": ", msg.strip_suffix(b"\n").unwrap_or(msg)])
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

        u.purge_tag(9, 21, 22);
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
