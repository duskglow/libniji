//! Loader state methods, start-time object adoption, and constructor queue.

use super::super::table::{INLINE, Records, Spill, Table, Wide};
use super::super::{
    AT_FDCWD, INITIAL_TAIL, MAP_ANONYMOUS_I32, MAP_PRIVATE_I32, START_ARGS, START_INTERP, START_N,
    array_words, image_view, own_object,
};
use super::load::grow_cold;
use super::open::local_scope;
use super::tables::{Unique, objs_of};
use super::{CAP, Loader, MAP_NORESERVE_I32, ix, ix32};
use crate::raw;
use core::ffi::c_void;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY};
use niji_ld::arch::{Arch, Native};
use niji_ld::elf::pt;
use niji_ld::reloc::Obj;
use niji_ld::symbols::Object;
use niji_ld::tls::{self as ltls, Module, Placed};
use niji_ld::search::{self, PathBuf};
use niji_ld::{init, map, start};

impl Loader {
    pub(super) fn node_addr(&self, i: usize) -> usize {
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
    pub(super) fn next_unique_tag(&self) -> u64 {
        let next = self.unique_tag.get().wrapping_add(1);
        let tag = if next == 0 { 1 } else { next };
        self.unique_tag.set(tag);
        tag
    }

    /// Exclusively access the lock-held global scope list.
    pub(super) fn with_global_mut<R>(&self, f: impl FnOnce(&mut Spill<usize, CAP>) -> R) -> R {
        // UNSAFE(slice): lock-held global scope list.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no slice borrow of `global` is live.
        let global = unsafe { &mut *self.global.get() };
        f(global)
    }

    /// Exclusively access the lock-held constructor log list.
    pub(super) fn with_log_mut<R>(&self, f: impl FnOnce(&mut Spill<u32, CAP>) -> R) -> R {
        // UNSAFE(slice): lock-held constructor log list.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no slice borrow of `log` is live.
        let log = unsafe { &mut *self.log.get() };
        f(log)
    }

    /// Exclusively access the lock-held retired objects list.
    pub(super) fn with_retired_mut<R>(&self, f: impl FnOnce(&mut Spill<(u32, bool), CAP>) -> R) -> R {
        // UNSAFE(slice): lock-held retired objects list.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no other borrow of `retired` is live.
        let retired = unsafe { &mut *self.retired.get() };
        f(retired)
    }

    /// Exclusively access the lock-held static TLS surplus allocator.
    pub(super) fn with_surplus_mut<R>(&self, f: impl FnOnce(&mut ltls::Surplus<super::super::Places>) -> R) -> R {
        // UNSAFE(slice): lock-held static TLS surplus allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no other borrow of `surplus` is live.
        let surplus = unsafe { &mut *self.surplus.get() };
        f(surplus)
    }

    /// Whether the static TLS surplus table is currently full.
    pub(super) fn surplus_is_full(&self) -> bool {
        // UNSAFE(slice): query lock-held static TLS surplus allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no mutable borrow of `surplus` is live.
        unsafe { (&*self.surplus.get()).is_full() }
    }

    /// Exclusively access the lock-held TLS module ID allocator and its overflow bitmap.
    pub(super) fn with_ids_mut<R>(&self, f: impl FnOnce(&mut ltls::ModuleIds, &mut Wide<u64>) -> R) -> R {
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
    pub(super) fn ids_top(&self, floor: u64) -> u64 {
        // UNSAFE(slice): query lock-held TLS module ID allocator.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and no mutable borrow of `ids` is live.
        unsafe { (&*self.ids.get()).top(floor) }
    }

    /// Published program `$ORIGIN` bytes (empty if unknown).
    pub(super) fn origin_bytes(&self) -> &[u8] {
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
    pub(super) fn set_origin(&self, dir: &[u8]) {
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
    /// that must not allocate: called before object `len - 1` is written
    /// (`written` records are). `false` when a mapping cannot be made (the call fails with
    /// `cannot allocate memory`; what was mapped stays, as every generation does).
    pub(super) fn grow_to(&self, len: usize, written: usize) -> bool {
        if len <= self.room.get().max(CAP) {
            return true;
        }
        grow_cold(self, len, written)
    }

    /// Copy `s` and a NUL into the path arena: its span; `None` only when the arena cannot grow (no
    /// memory).
    pub(super) fn keep(&self, s: &[u8]) -> Option<(u32, u32)> {
        let start = self.names.append(s, 0)?;
        Some((u32::try_from(start).ok()?, u32::try_from(s.len()).ok()?))
    }

    /// Copy `shown` (with NUL) and `given` (with NUL, reusing `shown` when equal) into the
    /// never-moved path arena so `Obj::name` never borrows a caller buffer or another object's
    /// mapped ELF file across `dlclose`.
    pub(super) fn keep_names(&'static self, shown: &[u8], given: &[u8]) -> Option<((u32, u32), &'static [u8])> {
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
    pub(super) fn live_names_top(&self, n: usize) -> usize {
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
    pub(super) fn path_span(&self, (a, b): (u32, u32)) -> Option<&[u8]> {
        self.names.get(usize::try_from(a).ok()?, usize::try_from(b).ok()?)
    }

    pub(super) fn path(&self, i: usize) -> &[u8] {
        let Some(nd) = self.nodes.get(i) else { return b"" };
        self.path_span(nd.path.get()).unwrap_or(b"")
    }

    /// The entries of dependency-arena span `(a, b)`.
    pub(super) fn dep_span(&self, (a, b): (u32, u32)) -> &[u32] {
        usize::try_from(a).ok().zip(usize::try_from(b).ok()).and_then(|(a, b)| self.deps.get(a, b)).unwrap_or(&[])
    }

    pub(super) fn deps_of(&self, i: usize) -> &[u32] {
        self.nodes.get(i).map_or(&[], |nd| self.dep_span(nd.deps.get()))
    }

    pub(super) fn binds_of(&self, i: usize) -> &[u32] {
        self.nodes.get(i).map_or(&[], |nd| self.dep_span(nd.binds.get()))
    }

    /// Whether object `j` is unloaded (its memory may be gone: never read its `Obj`).
    pub(super) fn gone(&self, j: usize) -> bool {
        self.nodes.get(j).is_none_or(|nd| nd.gone.get())
    }

    /// Whether object `j` is currently reserved by an in-flight Pass 2 `dlopen`.
    pub(super) fn loading(&self, j: usize) -> bool {
        self.nodes.get(j).is_some_and(|nd| nd.loading.get())
    }

    /// The index of the node at `addr`.
    pub(super) fn index_of(&self, addr: usize) -> Option<usize> {
        self.nodes.index_of(addr)
    }

    /// The global scope.
    pub(super) fn global(&self) -> &[usize] {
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
    pub(super) fn log(&self) -> &[u32] {
        // UNSAFE(slice): read lock-held constructor log prefix.
        #[allow(unsafe_code)]
        // SAFETY: caller holds `STATE` exclusively and does not mutate `log` while the slice lives.
        let log = unsafe { &*self.log.get() };
        log.slice(self.n_log.load(Relaxed)).unwrap_or(&[])
    }

    /// The object whose `DT_SONAME` is `name`, among the first `k` (excluding in-flight slots).
    pub(super) fn by_soname(&self, name: &[u8], k: usize) -> Option<usize> {
        self.by_soname_in(name, k, &[])
    }

    /// The object whose `DT_SONAME` is `name`, among the first `k` (excluding foreign in-flight
    /// slots while admitting slots in `own`).
    pub(super) fn by_soname_in(&self, name: &[u8], k: usize, own: &[usize]) -> Option<usize> {
        let objs = self.objs_upto(k);
        objs.iter().enumerate().position(|(j, o)| {
            self.nodes.get(j).is_some_and(|nd| !nd.gone.get() && (!nd.loading.get() || own.contains(&j)))
                && o.soname == Some(name)
                && self.in_space(j)
        })
    }

    /// An object without `DT_SONAME` loaded by the bare name `name` (a `DT_NEEDED` entry or a
    /// `dlopen` name; probed: the reference matches that name too), excluding in-flight slots.
    pub(super) fn by_given(&self, name: &[u8], k: usize) -> Option<usize> {
        self.by_given_in(name, k, &[])
    }

    /// An object without `DT_SONAME` loaded by the bare name `name`, excluding foreign in-flight
    /// slots while admitting slots in `own`.
    pub(super) fn by_given_in(&self, name: &[u8], k: usize, own: &[usize]) -> Option<usize> {
        let objs = self.objs_upto(k);
        objs.iter().enumerate().position(|(j, o)| {
            self.nodes.get(j).is_some_and(|nd| !nd.gone.get() && (!nd.loading.get() || own.contains(&j)))
                && o.soname.is_none()
                && o.name == name
                && self.in_space(j)
        })
    }

    /// Whether an in-flight Pass 2 object (`loading == true`) in the current namespace already claims
    /// bare name `name` (by `DT_SONAME` or given name).
    pub(super) fn in_flight_name(&self, name: &[u8], k: usize) -> bool {
        let objs = self.objs_upto(k);
        objs.iter().enumerate().any(|(j, o)| {
            self.nodes.get(j).is_some_and(|nd| !nd.gone.get() && nd.loading.get())
                && self.in_space(j)
                && (o.soname == Some(name) || (o.soname.is_none() && o.name == name))
        })
    }

    /// `objs[..k]` (`k` may pass `n` by the objects of the attempt in progress).
    pub(super) fn objs_upto(&self, k: usize) -> &[Obj<'static>] {
        objs_of(&self.objs, k)
    }

    /// Whether object `j` is one every namespace shares (D-27.110): `ld.so`, as in the reference,
    /// and the C library, whose state is the process's (its per-thread words live in the thread
    /// block, so a second copy would share them with the first). The one place that decides it.
    ///
    /// The C library is the start object with the private start interface (`NIJI_PRIVATE`), not a
    /// name: [`libc_of`] records it before the first object enters another namespace.
    pub(super) fn shared(&self, j: usize) -> bool {
        if j != 0 && j == self.libc.get() {
            return true;
        }
        let Some(o) = self.objs_upto(self.n.get().max(j.saturating_add(1))).get(j) else { return false };
        matches!(o.soname, Some(s) if s == Native::INTERP.as_bytes())
    }

    /// Whether object `j` can be matched by the call in progress: it is in [`Loader::space`], or
    /// shared.
    pub(super) fn in_space(&self, j: usize) -> bool {
        let sp = self.space.get();
        self.nodes.get(j).is_some_and(|nd| nd.ns.get() == sp) || (sp != 0 && self.shared(j))
    }

    /// Namespace `ns`'s global scope into `out` (room for every object): its length. The base
    /// namespace's is the global list; another's (probe N-2, N-7) is the local scope of the
    /// root of the first set loaded into it, then the shared objects of the base global scope.
    #[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // counts stay within the buffers
    pub(super) fn global_of(&self, ns: u16, out: &mut [usize], local: &mut [u32]) -> Option<usize> {
        let g = self.global();
        if ns == 0 {
            let n = g.len();
            out.get_mut(..n)?.copy_from_slice(g);
            return Some(n);
        }
        let mut n = 0usize;
        if let Some(root) = super::super::debug::space(usize::from(ns)).and_then(super::super::debug::Space::root) {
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
pub(super) fn describe(l: &Loader, i: usize, o: &Obj<'static>, name: usize, id: (u64, u64), prefix: bool) {
    let (lo, hi) = range(o);
    let dynv = o.elf().find(pt::DYNAMIC).map_or(0, |p| p.vaddr);
    let prev = if i == 0 { 0 } else { l.node_addr(i.wrapping_sub(1)) };
    if let Some(node) = l.nodes.get(i) {
        // A start-time node the start linked keeps its public prefix: the chain a debugger
        // or a program may be walking is never cut.
        if prefix {
            node.l_addr.set(usize::try_from(o.bias).unwrap_or(0));
            node.l_name.set(name);
            node.l_ld.set(usize::try_from(o.bias.wrapping_add(dynv)).unwrap_or(0));
            node.l_next.store(0, Relaxed);
            node.l_prev.store(prev, Relaxed);
            node.tls_modid.store(0, Relaxed);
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
        let w = super::super::start_obj(k);
        let at = |v: u64| usize::try_from(v).unwrap_or(0);
        let prog = start::Program { phdr: at(w[0]), phnum: at(w[1]), entry: 0 };
        let elf = image_view(&prog, at(w[2]), b"", true);
        let Ok(Some(dynm)) = elf.dynamic() else { return None };
        // Its static block, so a `dlopen`ed object's TLS relocation against one of its
        // symbols finds the place (DL-16d).
        let tls = elf.find(pt::TLS).and_then(|ph| super::super::initial_place(w[2].wrapping_add(ph.vaddr)));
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
        o.tls = o.elf().find(pt::TLS).and_then(|ph| super::super::initial_place(o.bias.wrapping_add(ph.vaddr)));
        o.name = if k == 0 { b"" } else { o.soname.unwrap_or(b"") };
    }
}

/// The start-time objects' records `link` kept (D-27.113), completed: a kept one [`adopt`]ed, a
/// missing one (a whole-file view at start, or `ld.so` joining last) read again ([`start_object`]).
/// `None` when the start kept none for `total` objects. The first `upto` only: `ld.so` joining last
/// is read only when a lookup reaches it ([`start_scope`]).
fn start_kept(total: usize, interp: usize, upto: usize) -> Option<(&'static [Obj<'static>], &'static [Object<'static>])> {
    super::super::image::start_records(total, upto, |k, o| adopt(k, interp, o), |k| start_object(k, interp))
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
/// ctype objects the first non-"C" `setlocale` looks up): the start-time
/// objects' readers and symbol tables, read once ([`start_object`]) and adopted by
/// [`adopt_start`] later, so the loader's state (528 KiB of address space for [`CAP`] objects)
/// is made only by the calls that need more than this lookup. `None` without start records, past
/// [`CAP`] objects, or without memory: the caller then takes the loader's state. Only the holder
/// of `STATE` calls this.
///
/// `all` false: without `ld.so` when it joins last and the start kept its objects' records, so a
/// lookup the start-time objects answer never reads `ld.so`'s image (its record is made when a
/// lookup reaches it: `all`).
pub(in crate::ld) fn start_scope(all: bool) -> Option<(&'static [Obj<'static>], &'static [Object<'static>])> {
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
pub(super) fn adopt_start(l: &Loader) -> bool {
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
        let w = super::super::start_obj(k);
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
    if ltls::layout::<Native>(&mods[..n], &mut placed[..n], INITIAL_TAIL, super::super::tls::surplus_bytes()).is_err() {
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
pub(super) fn adopt_deps(l: &Loader, total: usize) -> bool {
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
pub(super) fn file_id(path: &[u8]) -> Option<(u64, u64)> {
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
pub(super) fn start_arg(i: usize) -> usize {
    START_ARGS.get(i).map_or(0, |w| w.load(Relaxed))
}

/// The constructors of one call's new set, in order, run after the loader borrow ends.
pub(super) struct Ctors {
    pub(super) calls: Table<(u64, u64, u64), INLINE>,
}

impl Ctors {
    /// No constructors (nothing written, nothing mapped).
    #[inline(always)]
    pub(super) fn none() -> Ctors {
        Ctors { calls: Table::new((0, 0, 0)) }
    }

    /// Run each object's `DT_INIT` then `DT_INIT_ARRAY` with the initial `(argc, argv, envp)`.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn run(&self) {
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
