//! Lazy binding of `JUMP_SLOT` functions across startup and `dlopen` (`RTLD_LAZY`, dlopen(3);
//! D-27.121). Eligible `JUMP_SLOT` entries keep their PLT stubs (`niji_ld::reloc::Image::lazy_words`),
//! whose first call reaches `niji_machine_ld_lazy_bind` (csys/src/machine/lazy.S) with the object's
//! handle (GOT[1]) and the slot's `DT_JMPREL` index. That entry keeps every argument register and
//! calls [`resolve`].
//!
//! * **Scope.** For a start-time object before any `dlopen`, the start's global scope directly via
//!   [`super::start_scope`] without allocating the `dlopen` loader state. Once the loader exists, the
//!   object's `RTLD_DEFAULT` scope (`l.global()` for base-namespace start-time objects,
//!   [`dlsym::caller_scope`] otherwise), with the reference's version as at load.
//! * **Binding.** The slot gets the definition by one aligned atomic word store unless `LD_BIND_NOT`
//!   is active (outside `AT_SECURE`): threads racing the first call each store the same word and
//!   reach the same definition. The definer joins the object's bindings ([`add_bind`]), so `dlclose`
//!   keeps it while the object stays.
//! * **Lock.** `STATE` only (never `CALL`), preserving the `CALL -> STATE` lock order so a thread
//!   entering lazy resolution while another thread holds `CALL` in a `dlopen`/`dlclose` constructor,
//!   destructor, or Pass 2 IFUNC resolver never deadlocks. Non-IFUNC slots are stored before `STATE`
//!   is released; an IFUNC resolver runs after `STATE` is released, and its result is stored
//!   afterward unless `LD_BIND_NOT` is active. Not async-signal-safe.
//! * **Still undefined:** `<program>: symbol lookup error: <object>: undefined symbol: <name>`
//!   (`, version <v>` for a versioned reference) on standard error and status 127, the reference's
//!   text and status (black-box probe).

use super::{dlsym, ensure_scope_scratch, ix32, loader, objs_of, pin_unique, room, syms_of, with_scratch_mut, Loader, Uniq, SHN_ABS, SMALL_SCOPE, STATE};
use core::sync::atomic::Ordering::{Acquire, Release};
use core::sync::atomic::{AtomicU64, AtomicUsize};
use niji_ld::arch::Native;
use niji_ld::elf::{SHN_UNDEF, STB_GNU_UNIQUE, STB_LOCAL, STT_GNU_IFUNC, STT_TLS, STV_DEFAULT, STV_PROTECTED};
use niji_ld::reloc;
use niji_ld::search::PathBuf;
use niji_ld::symbols::{self, Request, Scope, Want};

/// Pointer to `link::relocate_start_deferred`'s `Objects` while start-time Pass 2 IFUNC resolvers
/// run (0 outside Pass 2), so a resolver calling a lazy PLT entry before `START_N` is published
/// resolves directly without constructing `Loader`.
static START_ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Publish or clear the active start-time Pass 2 object set (single-threaded startup only).
pub(in crate::ld) fn set_start_active(set: Option<&reloc::Objects<'_, 'static>>) {
    let addr = set.map_or(0, |s| core::ptr::from_ref(s).expose_provenance());
    START_ACTIVE.store(addr, Release);
}

/// Symbol metadata captured for `la_symbind64` when auditing is active.
struct LazyAudit {
    ref_obj: usize,
    def_obj: usize,
    def_sym_idx: u32,
    def_sym: niji_ld::elf::Sym,
    name_len: u8,
    name_buf: [u8; 128],
}

impl LazyAudit {
    #[cold]
    #[inline(never)]
    fn capture(ref_obj: usize, def_obj: usize, def_sym_idx: u32, def_sym: niji_ld::elf::Sym, name: &[u8]) -> Self {
        let mut name_buf = [0u8; 128];
        let n = name.len().min(name_buf.len());
        if let (Some(dst), Some(src)) = (name_buf.get_mut(..n), name.get(..n)) {
            dst.copy_from_slice(src);
        }
        Self { ref_obj, def_obj, def_sym_idx, def_sym, name_len: u8::try_from(n).unwrap_or(0), name_buf }
    }

    fn apply(&self, addr: usize) -> usize {
        let name = self.name_buf.get(..usize::from(self.name_len)).unwrap_or(&[]);
        let v = crate::ld::audit::symbind(
            self.ref_obj,
            self.def_obj,
            self.def_sym_idx,
            &self.def_sym,
            name,
            u64::try_from(addr).unwrap_or(0),
            0,
        );
        usize::try_from(v).unwrap_or(addr)
    }
}

/// What the slot is bound to.
enum Bound {
    /// This address.
    At(usize),
    /// The result of the IFUNC resolver at this address.
    Resolve(usize),
}

/// Compute the bound target for resolved symbol `st` in defining object `d`.
fn bound_of(d: &reloc::Obj<'_>, st: &niji_ld::elf::Sym) -> Bound {
    let at = |v: u64| usize::try_from(v).unwrap_or(0);
    match st.kind() {
        STT_GNU_IFUNC => Bound::Resolve(at(d.bias.wrapping_add(st.value))),
        _ if st.shndx == SHN_ABS => Bound::At(at(st.value)),
        _ => Bound::At(at(d.bias.wrapping_add(st.value))),
    }
}

/// The lazy binding entry's resolver (`ld::niji_ld_lazy_resolve`): binds `JUMP_SLOT` entry `index`
/// of the object whose node is `handle` and returns the definition's address (the entry jumps
/// there). A definition still missing ends the process (module documentation).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(in crate::ld) fn resolve(handle: usize, index: usize) -> usize {
    STATE.lock();
    let active = START_ACTIVE.load(Acquire);
    let (slot, bound, aud) = if active != 0 {
        bind_in_start_active(active, handle, index)
    } else if super::LOADER.load(Acquire) == 0
        && let Some(b) = bind_at_start(handle, index)
    {
        b
    } else {
        bind_in_state(handle, index)
    };
    match bound {
        Bound::At(a) => {
            if let Some(a_info) = aud {
                STATE.unlock();
                let target = a_info.apply(a);
                store_slot(slot, target);
                target
            } else {
                store_slot(slot, a);
                STATE.unlock();
                a
            }
        }
        Bound::Resolve(r) => {
            // The loader borrow has ended: a resolver may call back into the loader.
            STATE.unlock();
            let raw_at = usize::from_ne_bytes(
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { crate::ffi::niji_machine_call0(r) }.to_ne_bytes());
            let at = aud.map_or(raw_at, |a_info| a_info.apply(raw_at));
            store_slot(slot, at);
            at
        }
    }
}

/// Writes `at` to the slot at `slot`, unless `LD_BIND_NOT` is active.
fn store_slot(slot: usize, at: usize) {
    if crate::ld::state::bind_not() {
        return;
    }
    let p = core::ptr::with_exposed_provenance_mut::<u64>(slot);
    // UNSAFE(slice): a `JUMP_SLOT` word of a loaded object, written as one atomic word.
    #[allow(unsafe_code)]
    // SAFETY: `reloc::lazy_slot` checked the word is 8-aligned, inside a writable `PT_LOAD` of the
    // object and outside its `PT_GNU_RELRO` (so never protected read-only); the object is loaded (its
    // PLT called the entry). Every access to the word is an aligned 8-byte load or this store.
    let cell = unsafe { AtomicU64::from_ptr(p) };
    cell.store(u64::try_from(at).unwrap_or(0), Release);
}

/// Look up `req` under `ScopeOrder`, either in explicit `order` or across `0..syms.len()` via
/// [`dlsym::lookup_start_order`], optionally excluding object index `exclude`.
fn lookup_in_order(
    syms: &[symbols::Object<'_>],
    order: Option<&[usize]>,
    req: &Request<'_>,
    exclude: Option<usize>,
) -> Result<Option<symbols::Found>, symbols::LookupError> {
    match order {
        Some(order) => {
            let scope = match exclude {
                Some(ex) => Scope::global(order).excluding(ex),
                None => Scope::global(order),
            };
            symbols::lookup(syms, scope, req, &mut symbols::ScopeOrder)
        }
        None => dlsym::lookup_start_order(syms, 0, exclude, req),
    }
}

/// Resolve lazy `JUMP_SLOT` `index` of object `i` within `(objs, syms)` using `order` (`None`:
/// ascending start order `0..syms.len()`) and `ScopeOrder`. Returns `None` when the caller should
/// fall back to `bind_in_state` (invalid entry, undefined symbol, `STB_GNU_UNIQUE`, `STT_TLS`, or
/// a protected canonical PLT definition).
fn bind_in_slice(
    objs: &[reloc::Obj<'_>],
    syms: &[symbols::Object<'_>],
    order: Option<&[usize]>,
    i: usize,
    index: usize,
) -> Option<(usize, Bound, Option<LazyAudit>)> {
    let o = *objs.get(i)?;
    let me = syms.get(i)?;
    let (slot, sym) = reloc::lazy_slot::<Native>(&o, u64::try_from(index).ok()?)?;
    let st = me.symtab().get(sym).ok()?;
    let slot = usize::try_from(slot).unwrap_or(0);
    let audit_on = crate::ld::audit::active();
    if st.shndx != SHN_UNDEF && (st.bind() == STB_LOCAL || st.visibility() != STV_DEFAULT) {
        if st.kind() == STT_TLS {
            return None;
        }
        let aud = audit_on.then(|| {
            let name = me.dynamic().string(u64::from(st.name)).unwrap_or(&[]);
            LazyAudit::capture(i, i, sym, st, name)
        });
        return Some((slot, bound_of(&o, &st), aud));
    }
    let name = me.dynamic().string(u64::from(st.name)).ok()?;
    let want = me.reference_want(sym).ok()?;
    let req = Request::new(name, want);
    let mut exclude = None;
    let found = loop {
        match lookup_in_order(syms, order, &req, exclude) {
            Ok(Some(f)) if exclude.is_none() && f.def.st.shndx == SHN_UNDEF => {
                exclude = Some(f.obj);
            }
            Ok(f) => break f,
            Err(_) => return None,
        }
    }?;
    let dst = found.def.st;
    if dst.bind() == STB_GNU_UNIQUE || dst.kind() == STT_TLS {
        return None;
    }
    if found.obj != i && dst.visibility() == STV_PROTECTED && me.has_canonical_plt() && symbols::canonical_plt(&st) {
        return None;
    }
    let d = *objs.get(found.obj)?;
    let aud = audit_on.then(|| LazyAudit::capture(i, found.obj, found.def.sym, dst, name));
    Some((slot, bound_of(&d, &dst), aud))
}

/// Start-time fast path before any `dlopen` (`LOADER == 0`): resolves directly against the start's
/// kept records without allocating `Loader`.
fn bind_at_start(handle: usize, index: usize) -> Option<(usize, Bound, Option<LazyAudit>)> {
    let i = super::start_handle_index(handle)?;
    let (objs, syms) = super::start_scope(false)?;
    if let Some(res) = bind_in_slice(objs, syms, None, i, index) {
        return Some(res);
    }
    let (all_objs, all_syms) = super::start_scope(true)?;
    if all_syms.len() > syms.len() {
        return bind_in_slice(all_objs, all_syms, None, i, index);
    }
    None
}

/// Lazy binding triggered by a start-time Pass 2 IFUNC resolver before `START_N` is published.
#[cold]
#[inline(never)]
fn bind_in_start_active(active: usize, handle: usize, index: usize) -> (usize, Bound, Option<LazyAudit>) {
    // UNSAFE(slice): active start-time `Objects` during single-threaded Pass 2 IFUNC resolution.
    #[allow(unsafe_code)]
    // SAFETY: `START_ACTIVE` is set to `&set` by `link::relocate_start_deferred` before invoking
    // Pass 2 IFUNC resolvers and cleared before returning; startup is single-threaded here.
    let set = unsafe { &*core::ptr::with_exposed_provenance::<reloc::Objects<'_, 'static>>(active) };
    if let Some(i) = super::start_handle_index(handle)
        && let Some(bound) = bind_in_slice(set.objs, set.syms, Some(set.global), i, index)
    {
        return bound;
    }
    crate::ld::io::refuse(b"ld.so: lazy binding: cannot resolve symbol during relocation\n")
}

/// Resolve symbol `name` (wanted as `want`, raw symbol `st`) of object `i` in `order`, recording
/// `STB_GNU_UNIQUE` pins and `dlclose` bindings.
// Every index is below `l.n` (checked by caller).
#[allow(clippy::indexing_slicing)]
fn resolve_in_order(
    l: &Loader,
    i: usize,
    st: &niji_ld::elf::Sym,
    name: &[u8],
    want: Want<'_>,
    order: &[usize],
) -> (Bound, Option<LazyAudit>) {
    let n_objs = l.n.get();
    let mark = l.unique_len();
    let syms = syms_of(&l.syms, n_objs);
    let me = &syms[i];
    let start = l.start_global();
    let space = l.nodes[i].ns.get();
    let req = Request::new(name, want);
    let found = l.with_unique_mut(|table| {
        let mut uniq = Uniq { table, syms, start, binds: None, space, nodes: &l.nodes, tag: 0 };
        let mut scope = Scope::global(order);
        let mut again = false;
        loop {
            match symbols::lookup(syms, scope, &req, &mut uniq) {
                Ok(Some(f)) if !again && f.def.st.shndx == SHN_UNDEF => {
                    scope = scope.excluding(f.obj);
                    again = true;
                }
                r => break r,
            }
        }
    });
    let Ok(Some(f)) = found.map(|f| f.filter(|f| f.def.st.kind() != STT_TLS)) else {
        undefined(l, i, name, want);
    };
    if f.obj != i && f.def.st.visibility() == STV_PROTECTED && me.has_canonical_plt() && symbols::canonical_plt(st) {
        let d = objs_of(&l.objs, n_objs)[f.obj];
        if reloc::needs_indirect_extern_access::<Native>(d.elf()) {
            fatal_indirect(l, i, name);
        }
        warn_protected(l, i, f.obj, name);
    }
    if f.def.st.bind() == STB_GNU_UNIQUE {
        pin_unique(l, mark);
    }
    add_bind(l, i, f.obj);
    let d = objs_of(&l.objs, n_objs)[f.obj];
    let aud = crate::ld::audit::active().then(|| LazyAudit::capture(i, f.obj, f.def.sym, f.def.st, name));
    (bound_of(&d, &f.def.st), aud)
}

/// The slot of entry `index` of the object named by `handle` and its definition, under the locks;
/// ends the process when the entry is not a lazy one or no object defines the symbol.
// Every index is below `l.n` and every count at most `l.n` (the scope's room).
#[allow(clippy::indexing_slicing)]
fn bind_in_state(handle: usize, index: usize) -> (usize, Bound, Option<LazyAudit>) {
    let refuse = crate::ld::io::refuse;
    let Some(l) = loader() else { refuse(b"ld.so: lazy binding: cannot set up the dynamic loader's state\n") };
    // Permit in-flight Pass 2 objects (`loading == true`) so a `dlopen` IFUNC resolver can call
    // through its own object's lazy PLT slots before publication.
    let Some(i) = l.index_of(handle).filter(|&i| i < l.n.get() && !l.gone(i)) else {
        refuse(b"ld.so: lazy binding: invalid object handle\n")
    };
    let n_objs = l.n.get();
    let o = objs_of(&l.objs, n_objs)[i];
    let me = &syms_of(&l.syms, n_objs)[i];
    let entry = reloc::lazy_slot::<Native>(&o, u64::try_from(index).unwrap_or(u64::MAX));
    let sym = entry.and_then(|(_, sym)| {
        let st = me.symtab().get(sym).ok()?;
        let name = me.dynamic().string(u64::from(st.name)).ok()?;
        Some((st, name, me.reference_want(sym).ok()?))
    });
    let (Some((slot, sym_idx)), Some((st, name, want))) = (entry, sym) else {
        fatal_object(l, i, b": invalid lazy binding entry");
    };
    let slot = usize::try_from(slot).unwrap_or(0);
    if st.shndx != SHN_UNDEF && (st.bind() == STB_LOCAL || st.visibility() != STV_DEFAULT) {
        if st.kind() == STT_TLS {
            undefined(l, i, name, want);
        }
        let aud = crate::ld::audit::active().then(|| LazyAudit::capture(i, i, sym_idx, st, name));
        return (slot, bound_of(&o, &st), aud);
    }
    if i < l.n_start.get() && l.nodes[i].ns.get() == 0 {
        let (bound, aud) = resolve_in_order(l, i, &st, name, want, l.global());
        return (slot, bound, aud);
    }
    if !ensure_scope_scratch(l, n_objs) {
        fatal_object(l, i, b": cannot allocate memory");
    }
    let (bound, aud) = with_scratch_mut(l, |s| {
        let (s_buf, s_local) = match s {
            Some(s) => (Some(&mut s.scope), Some(&mut s.local)),
            None => (None, None),
        };
        let (mut buf0, mut local0) = ([0usize; SMALL_SCOPE], [0u32; SMALL_SCOPE]);
        let buf = room(&mut buf0, s_buf, n_objs, 0);
        let local = room(&mut local0, s_local, n_objs, 0);
        let Some(len) = dlsym::caller_scope(l, i, false, buf, local) else {
            fatal_object(l, i, b": cannot allocate memory");
        };
        resolve_in_order(l, i, &st, name, want, &buf[..len])
    });
    (slot, bound, aud)
}

/// Fatal lazy-binding error naming object `i`, out of line so `PathBuf` stays off the hot stack.
#[cold]
#[inline(never)]
fn fatal_object(l: &Loader, i: usize, msg: &[u8]) -> ! {
    let mut path = PathBuf::default();
    fatal(l, &[dlsym::object_name(l, i, &mut path), msg]);
}

/// Fatal refusal of a canonical PLT entry bound to a protected definition in an object marked
/// `GNU_PROPERTY_1_NEEDED_INDIRECT_EXTERN_ACCESS`.
#[cold]
#[inline(never)]
fn fatal_indirect(l: &Loader, i: usize, name: &[u8]) -> ! {
    let mut path = PathBuf::default();
    fatal(
        l,
        &[
            dlsym::object_name(l, i, &mut path),
            b": the program's PLT address of a protected function of an object that needs indirect extern access: ",
            name,
        ],
    );
}

/// Warning when the program's canonical PLT entry binds lazily to a protected definition in `def`.
#[cold]
#[inline(never)]
fn warn_protected(l: &Loader, i: usize, def: usize, name: &[u8]) {
    let mut prog_buf = PathBuf::default();
    let mut def_buf = PathBuf::default();
    let prog = dlsym::object_name(l, i, &mut prog_buf);
    let def_name = dlsym::object_name(l, def, &mut def_buf);
    let io = |b: &[u8]| crate::ld::io::write_all(2, b);
    io(prog);
    io(b": warning: the program's address of protected function `");
    io(name);
    io(b"' differs from its address in ");
    io(def_name);
    io(b"\n");
}

/// The end of a call whose symbol `name` (wanted as `want`) no object in object `i`'s scope defines.
#[cold]
#[inline(never)]
fn undefined(l: &Loader, i: usize, name: &[u8], want: Want<'_>) -> ! {
    let mut path = PathBuf::default();
    let obj = dlsym::object_name(l, i, &mut path);
    match want {
        Want::Reference(v) | Want::Version(v) => {
            fatal(l, &[obj, b": undefined symbol: ", name, b", version ", v]);
        }
        _ => fatal(l, &[obj, b": undefined symbol: ", name]),
    }
}

/// `<program>: symbol lookup error: ` and `parts` on standard error, then status 127.
#[cold]
#[inline(never)]
fn fatal(l: &Loader, parts: &[&[u8]]) -> ! {
    let mut prog = PathBuf::default();
    let argv0 = dlsym::object_name(l, 0, &mut prog);
    let io = |b: &[u8]| crate::ld::io::write_all(2, b);
    io(argv0);
    io(b": symbol lookup error: ");
    parts.iter().for_each(|p| io(p));
    io(b"\n");
    crate::ld::io::exit(niji_ld::program::FAILURE)
}

/// Minimum reserved slots when a lazy binding list first grows in the dependency arena.
const BIND_MIN_CAP: usize = 8;

/// Append `j` to a node's lazily bound span in `deps` using amortized O(1) geometric growth:
/// writes in place when reserved capacity remains, extends in place at the arena top when possible,
/// and otherwise allocates a doubled span (falling back to exact size on tight memory). Returns
/// `false` if the arena cannot grow or offsets overflow `u32`.
fn append_bind<const N: usize, const G: usize>(
    deps: &crate::ld::table::Arena<u32, N, G>,
    binds: &core::cell::Cell<(u32, u32)>,
    binds_cap: &core::cell::Cell<u32>,
    j: u32,
) -> bool {
    let old = binds.get();
    let start = usize::try_from(old.0).unwrap_or(0);
    let n = usize::try_from(old.1).unwrap_or(0);
    let cap = usize::try_from(binds_cap.get()).unwrap_or(0).max(n);
    let next = n.saturating_add(1);
    let Ok(next32) = u32::try_from(next) else {
        return false;
    };
    if n < cap && cap > 0 && deps.write_at(start.saturating_add(n), j) {
        binds.set((old.0, next32));
        return true;
    }
    let grow_cap = cap.saturating_mul(2).max(next).max(BIND_MIN_CAP);
    if cap > 0
        && let Ok(grow_cap32) = u32::try_from(grow_cap)
        && deps.extend_span_in_place(start, cap, grow_cap)
        && deps.write_at(start.saturating_add(n), j)
    {
        binds.set((old.0, next32));
        binds_cap.set(grow_cap32);
        return true;
    }
    let (alloc_cap, new_start) = match deps.alloc_span(grow_cap) {
        Some(s) => (grow_cap, Some(s)),
        None => (next, deps.alloc_span(next)),
    };
    let Some(s) = new_start else {
        return false;
    };
    let (Ok(s32), Ok(cap32)) = (u32::try_from(s), u32::try_from(alloc_cap)) else {
        return false;
    };
    for k in 0..n {
        let Some(&v) = deps.get(start, n).and_then(|span| span.get(k)) else {
            return false;
        };
        if !deps.write_at(s.saturating_add(k), v) {
            return false;
        }
    }
    if !deps.write_at(s.saturating_add(n), j) {
        return false;
    }
    binds.set((s32, next32));
    binds_cap.set(cap32);
    true
}

/// Object `j` joins the bindings of object `i` (a `JUMP_SLOT` the lazy binding entry bound), as
/// `super::record_binds` records a load's: `dlclose` keeps `j` while `i` stays. Uses geometric
/// arena growth via [`append_bind`]; on exhaustion `j` becomes `nodelete`.
fn add_bind(l: &Loader, i: usize, j: usize) {
    if i == j || j < l.n_start.get() || l.deps_of(i).contains(&ix32(j)) || l.binds_of(i).contains(&ix32(j)) {
        return;
    }
    let ok = l.nodes.get(i).is_some_and(|nd| append_bind(&l.deps, &nd.binds, &nd.binds_cap, ix32(j)));
    if !ok
        && let Some(target) = l.nodes.get(j)
    {
        target.nodelete.set(true);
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
    use super::{append_bind, lookup_in_order, BIND_MIN_CAP};
    use crate::ld::image::synthetic_dso_syms;
    use crate::ld::table::Arena;
    use core::cell::Cell;
    use niji_ld::symbols::{Request, Want};

    /// no spec clause (start-time lazy lookup past 64 objects, D-27.121): `lookup_in_order` resolves
    /// symbols past index 64 in start order without an explicit order slice and honors `exclude`.
    #[test]
    fn lazy_lookup_in_order_past_64_objects() {
        let empty = synthetic_dso_syms(None);
        let mut syms = std::vec![empty; 80];
        syms[70] = synthetic_dso_syms(Some((b"lazy_fn", 0x700)));
        syms[79] = synthetic_dso_syms(Some((b"lazy_fn", 0x790)));
        let req = Request::new(b"lazy_fn", Want::Default);
        assert_eq!(lookup_in_order(&syms, None, &req, None).unwrap().unwrap().obj, 70);
        assert_eq!(lookup_in_order(&syms, None, &req, Some(70)).unwrap().unwrap().obj, 79);
        assert_eq!(lookup_in_order(&syms, Some(&[79, 70]), &req, None).unwrap().unwrap().obj, 79);
    }

    /// no spec clause (internal lazy-bind arena scaling): growing a binding list across multiple
    /// doublings and arena generations stays O(K) in arena entries (both in-place at the arena top
    /// and when interleaved with other spans), preserves all prior bindings and foreign spans, and
    /// fails cleanly without corrupting state when the arena is exhausted.
    #[test]
    fn lazy_bind_arena_growth_is_amortized_linear_and_stable() {
        // Interleaved allocations prevent in-place extension, exercising geometric doubling across
        // generations (inline N = 16 -> gen 1 = 16 -> gen 2 = 32 -> ...).
        let arena: Arena<u32, 16, 8> = Arena::new_zeroed(0);
        let binds = Cell::new((0u32, 0u32));
        let cap = Cell::new(0u32);
        let mut anchors: std::vec::Vec<(usize, u32)> = std::vec::Vec::new();
        let count = 256u32;
        for k in 0..count {
            assert!(append_bind(&arena, &binds, &cap, 1000 + k), "append {k}");
            // Pin a 1-entry foreign span right after every bind so `extend_span_in_place` cannot fire.
            let a = arena.alloc_span(1).unwrap();
            assert!(arena.write_at(a, 0xdead_0000 + k));
            anchors.push((a, 0xdead_0000 + k));
        }
        let (start, len) = binds.get();
        assert_eq!(len, count);
        assert!(cap.get() >= count && cap.get() >= BIND_MIN_CAP as u32);
        // Linear O(K^2) growth would consume > 32,000 entries; geometric doubling stays well under 6*K.
        assert!(
            arena.top() <= (count as usize) * 6,
            "arena top {} exceeded linear bound for {} binds",
            arena.top(),
            count
        );
        let got = arena.get(start as usize, len as usize).unwrap();
        for (k, &v) in got.iter().enumerate() {
            assert_eq!(v, 1000 + k as u32, "binding {k}");
        }
        for (off, val) in anchors {
            assert_eq!(arena.get(off, 1), Some(&[val][..]), "foreign span at {off} must stay stable");
        }
        arena.release_gens();

        // Uninterrupted growth at the arena top extends in place within a generation.
        let arena2: Arena<u32, 64, 4> = Arena::new_zeroed(0);
        let binds2 = Cell::new((0u32, 0u32));
        let cap2 = Cell::new(0u32);
        for k in 0..48u32 {
            assert!(append_bind(&arena2, &binds2, &cap2, 200 + k));
        }
        let (s2, l2) = binds2.get();
        assert_eq!(s2, 0, "in-place extension keeps the initial offset within generation 0");
        assert_eq!(l2, 48);
        assert_eq!(cap2.get(), 64);
        assert_eq!(arena2.top(), 64);
        let got2 = arena2.get(0, 48).unwrap();
        for (k, &v) in got2.iter().enumerate() {
            assert_eq!(v, 200 + k as u32);
        }
        arena2.release_gens();

        // Exhaustion on a 2-generation arena (8 inline + 8 in gen 1) falls back to exact size and
        // then returns false without disturbing existing entries.
        let small: Arena<u32, 8, 1> = Arena::new_zeroed(0);
        let sb = Cell::new((0u32, 0u32));
        let sc = Cell::new(0u32);
        for k in 0..8u32 {
            assert!(append_bind(&small, &sb, &sc, k));
        }
        assert!(!append_bind(&small, &sb, &sc, 99), "past max generation capacity returns false");
        let (ss, sl) = sb.get();
        assert_eq!(small.get(ss as usize, sl as usize), Some(&[0, 1, 2, 3, 4, 5, 6, 7][..]));
        small.release_gens();
    }
}
