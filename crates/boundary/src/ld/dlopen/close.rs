//! `dlclose`, finaliser execution, pinning, unloading, and slot reclamation.

use super::super::table::{Grown, Table};
use super::super::{SysMapper, array_words};
use super::load::{fail_parts, owner_unload, thread_walk};
use super::open::{Fail, chain_next};
use super::tables::Binds;
use super::dlsym;
use super::{
    CALL, CAP, Fin, LOADER, Loader, Node, OBJ_GENS, STATE, ix, ix32, loader, room,
    with_scratch_mut,
};
use crate::{dlerr, raw};
use core::ffi::c_void;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use niji_ld::tls as ltls;
use niji_ld::{init, map};

/// Run the exit's finalisers once `dlopen` was used (from `fini_all`; false, nothing run, when it
/// never was): the start-time objects (`start`: each one's node and finalisation words, in
/// [`init::fini_order`], the program first) and the `dlopen`ed objects still loaded whose
/// constructors ran, as one sequence ([`init::exit_order`]): the earliest
/// loaded first, each object after every object that needs it (`DT_NEEDED`, or a binding its
/// relocation made), a dependency cycle as one group, the last initialised first. Each `dlopen`ed
/// object is marked finalising first, so a `dlclose` that a destructor or a later exit step makes
/// never runs it again.
pub(in crate::ld) fn fini_exit(start: &[(usize, [u64; 3])]) -> bool {
    if LOADER.load(Acquire) == 0 {
        return false;
    }
    fini_exit_loaded(start)
}

/// [`fini_exit`] once a `dlopen` loader exists. Out of line: its frame holds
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
pub(in crate::ld) fn close_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (close_entry as *const ()).expose_provenance()
}

/// `dlclose(handle)` (module documentation): 0, or -1 with the text `dlclose: invalid
/// handle` for NULL, a pointer that is not a handle, or a handle with no open left (D-27.32).
/// A success clears a pending text (probe `== close` C-2).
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
pub(in crate::ld) fn pin_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (pin_entry as *const ()).expose_provenance()
}

/// A C++ `thread_local` destructor's hold on its object (spec s1_2_c_6: `__cxa_thread_atexit_impl`
/// keeps `dso` loaded until the destructor has run). `(0, dso)`: the `dlopen`ed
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
    if handle != 0 && handle == super::super::debug::vdso_map() {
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

/// Append unloaded object indices to `l`'s retired list for grace-period reclamation.
fn retire_closed(l: &Loader, closed: &[u32]) {
    if closed.is_empty() {
        return;
    }
    l.with_retired_mut(|retired| {
        let mut n_ret = l.n_retired.get();
        for &j in closed {
            // Never short: `grow_to` gave the list room for every object.
            if let Some(r) = retired.get_mut(n_ret) {
                *r = (j, false);
                n_ret = n_ret.saturating_add(1);
            }
        }
        l.n_retired.set(n_ret);
    });
}

/// After the finalisers of `f` ran: unpublish and retire every object of the set that is still not
/// reachable (one a destructor opened again stays, its destructors run), then [`reclaim`].
fn close_end(f: &Finis) {
    let Some(l) = loader() else { return };
    f.release(l);
    let ln = l.n.get();
    let audit_on = super::super::audit::active();
    let mut audit_closed: Table<u32, 0> = Table::new(0);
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
        let mut tls = super::super::NewTls::none();
        let mut generation = super::super::tls_generation();
        let out = room(&mut out0, s_out, ln, 0);
        let mut n_out = 0usize;
        for j in f.set() {
            if let Some(nd) = l.nodes.get(j) {
                nd.finalising.set(false);
            }
            if keep.get(j).copied().unwrap_or(true) {
                continue;
            }
            if n_out == 0 && audit_closed.is_empty() {
                super::super::debug::change(niji_ld::debug::State::Delete);
            }
            if let Some(id) = unload(l, j) {
                // Words other than the ID are not read for a release. A batch the table cannot grow
                // for is released at once, as a `dlclose` of its own would (the storage it filled is
                // kept, so the next push has room): any number of modules goes, with no memory.
                let m = [0, 0, 0, id, 0];
                if tls.mods.push(m).is_err() {
                    super::super::release_tls(thread_walk(l), &mut tls, generation);
                    tls.mods.clear();
                    let _ = tls.mods.push(m);
                }
                generation = l.with_ids_mut(|ids, more| ids.release(id, generation, more.all_mut()));
            }
            if audit_on && audit_closed.push(ix32(j)).is_ok() {
                continue;
            }
            if let Some(o) = out.get_mut(n_out) {
                *o = ix32(j);
                n_out = n_out.saturating_add(1);
            }
        }
        if n_out == 0 && audit_closed.is_empty() {
            return 0;
        }
        super::super::debug::change(niji_ld::debug::State::Consistent);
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
            super::super::release_tls(thread_walk(l), &mut tls, generation);
        }
        retire_closed(l, out.get(..n_out).unwrap_or(&[]));
        n_out.saturating_add(audit_closed.len())
    });
    if !audit_closed.is_empty() {
        STATE.unlock();
        super::super::audit::notify_close_batch(&audit_closed);
        STATE.lock();
        retire_closed(l, &audit_closed);
    }
    if n_out > 0 {
        reclaim(l);
    }
}

/// Unpublish object `j`: the readers' table (and `dlpi_subs`), the chain, the global scope, the
/// constructor log, its static TLS place; its TLS module ID when it had one.
fn unload(l: &Loader, j: usize) -> Option<u64> {
    super::super::readers::unpublish(j);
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
    if let Some(s) = (ns != 0).then(|| super::super::debug::space(usize::from(ns))).flatten() {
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
        // On-demand blocks: each thread's is freed by the release walk; the descriptor
        // records of the module go now.
        super::super::tls::desc_release(p.module);
    } else {
        l.with_surplus_mut(|s| {
            let _ = s.free(p.tp_offset);
        });
    }
    Some(p.module)
}

/// Unmap every retired object no reader can still see, then give the slots at the end of the table
/// back: `n` and the arenas shrink over freed slots. Never waits. Two steps per object: the parity
/// flips once the readers of the one before have left ([`readers::drained`](super::super::readers::drained)),
/// and the object is unmapped when the readers counted before that flip have left in turn. With no
/// reader inside, both steps happen at once; otherwise at a later `dlopen`/`dlclose`.
pub(super) fn reclaim(l: &Loader) {
    for _ in 0..2 {
        if !super::super::readers::drained() {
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
        super::super::readers::flip();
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

/// Retired objects past which a `dlopen` or `dlclose` first waits for the readers to drain:
/// a quarter of the tables in place (the tables grow, so this bounds the memory that retired
/// objects hold, not a table). A reader preempted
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
// TIER(none; threshold predicate): reports whether retired dlopen slots need reclamation before growth.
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
pub(super) fn room_wait() {
    while room_short() {
        if CALL.held_by_caller() || super::super::readers::inside() {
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
        while !super::super::readers::drained() {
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
pub(super) fn record_binds(l: &Loader, base: usize, k: usize, end: usize, b: &Binds) {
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
