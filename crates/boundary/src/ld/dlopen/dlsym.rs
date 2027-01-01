//! `ld.so`'s `dlsym` and `dlvsym` (spec/behaviour/dynlink.md "Symbol binding" and probes
//! P-3..P-6). The C library's entries reach
//! [`entry`] through `StartInfo::dlsym` with the handle, the name, the version (0 for `dlsym`) and
//! the caller's return address.
//!
//! * **Scopes.** `RTLD_DEFAULT` (the NULL handle): the global scope, then, for a caller loaded by
//!   `dlopen`, the local scope it was relocated with (probe P-5). `RTLD_NEXT`:
//!   the objects after the caller in the scope it was loaded with (the global scope for a start-time
//!   caller, its root's local scope for a `dlopen`ed one; P-5). A handle: its object's local scope
//!   (itself, then its dependencies breadth-first); the program's handle (`dlopen(NULL)`): the
//!   global scope (s27_1_c_1_3).
//! * **Answers.** `dlsym` accepts a base or default definition, `dlvsym` exactly the named version
//!   (`symbols::Want`); an `STB_GNU_UNIQUE` definition goes through the namespace's unique table and
//!   pins its definer; an IFUNC answers its resolver's result (the resolver runs after the loader's
//!   borrow ends); an `STT_TLS` symbol of a start-time object answers the calling thread's address.
//! * **Handles** are checked by one range test against the object records (D-27.32): anything else
//!   is refused with a text, never dereferenced.
//! * **Texts:** `<object>: undefined symbol: <name>[, version <v>]`, where the object is the
//!   handle's, or the caller's for the special handles (P-5); the program is named by `argv[0]`. A
//!   success clears the calling thread's pending text.
//! * **Lock.** The call takes the loader's re-entrant writer lock `CALL` and, inside it, its state
//!   lock `STATE` (a constructor may call `dlsym`): the first call builds the loader's state and a
//!   unique binding records an entry. `STATE` is released before an IFUNC resolver runs, as
//!   `dlopen` releases it before its constructors (lock order at `CALL`). Lock-free readers use
//!   `read_section`.

use super::{c_string, dlerr, ensure_scope_scratch, file_id, loader, objs_of, scope_of, start_arg, syms_of, Env, Loader, Uniq, CALL, SHN_ABS, SMALL_SCOPE, STATE};
use niji_ld::arch::Native;
use niji_ld::elf::{STB_GNU_UNIQUE, STT_GNU_IFUNC, STT_TLS};
use niji_ld::search::{self, PathBuf, Via};
use niji_ld::symbols::{self, LookupError, Request, Scope, Want};

/// `RTLD_DEFAULT` (`<dlfcn.h>`): the NULL handle.
const RTLD_DEFAULT: usize = 0;
/// `RTLD_NEXT` (`<dlfcn.h>`): `(void *) -1`.
const RTLD_NEXT: usize = usize::MAX;

/// The address of [`entry`], for `StartInfo::dlsym`.
pub(in crate::ld) fn entry_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (entry as *const ()).expose_provenance()
}

/// Symbol metadata captured for `la_symbind64(..., LA_SYMB_DLSYM)` when auditing is active.
struct DlsymAudit {
    ref_obj: usize,
    def_obj: usize,
    def_sym_idx: u32,
    def_sym: niji_ld::elf::Sym,
    sym_name: &'static [u8],
}

/// What a successful lookup answers.
enum Answer {
    /// This address.
    At(usize, Option<DlsymAudit>),
    /// The result of the IFUNC resolver at this address.
    Resolve(usize, Option<DlsymAudit>),
}

/// `dlsym(handle, name)` (`version` 0) or `dlvsym(handle, name, version)` called from `caller`: the
/// address, or 0 with the calling thread's dlerror text set.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
extern "C" fn entry(handle: usize, name: usize, version: usize, caller: usize) -> usize {
    CALL.lock();
    STATE.lock();
    let answer = find_locked(handle, name, version, caller);
    // The loader borrow has ended: a resolver may call back into the loader, and `fork` (which
    // takes `STATE` only) never waits for one.
    STATE.unlock();
    let at = match answer {
        Some(Answer::At(a, aud)) => {
            dlerr::clear();
            match aud {
                Some(au) => {
                    let v = crate::ld::audit::symbind(au.ref_obj, au.def_obj, au.def_sym_idx, &au.def_sym, au.sym_name, u64::try_from(a).unwrap_or(0), niji_ld::audit::LA_SYMB_DLSYM);
                    usize::try_from(v).unwrap_or(a)
                }
                None => a,
            }
        }
        Some(Answer::Resolve(r, aud)) => {
            dlerr::clear();
            let raw_at = usize::from_ne_bytes(
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { crate::ffi::niji_machine_call0(r) }.to_ne_bytes());
            match aud {
                Some(au) => {
                    let v = crate::ld::audit::symbind(au.ref_obj, au.def_obj, au.def_sym_idx, &au.def_sym, au.sym_name, u64::try_from(raw_at).unwrap_or(0), niji_ld::audit::LA_SYMB_DLSYM);
                    usize::try_from(v).unwrap_or(raw_at)
                }
                None => raw_at,
            }
        }
        None => 0,
    };
    CALL.unlock();
    at
}

/// The object record `handle` names, by one range test per generation (D-27.32; within the first
/// generation one), or `None`.
pub(super) fn handle_index(l: &Loader, handle: usize) -> Option<usize> {
    l.index_of(handle).filter(|&i| i < l.n.get() && !l.gone(i) && !l.loading(i))
}

/// The loaded object containing `caller` (the program when none does), for `dlsym` and `dlopen`.
/// An unloaded node keeps its range until its slot is reused (D-27.50 (3)) while a later object
/// may be mapped over that range, so `gone` ones are skipped. Within an object's whole range only
/// its extent holds it ([`holds`]).
pub(super) fn caller_index(l: &Loader, caller: usize) -> usize {
    holder(l, caller).unwrap_or(0)
}

/// Object count up to which [`holder_with`] scans linearly without building the address index.
const HOLDER_WALK: usize = 12;

/// Resolve the live object holding an address using the sorted address index for large tables,
/// falling back to a linear scan for small tables, overlapping extents, disabled index, or
/// in-flight Pass 2 objects (`n_loading > 0`).
fn holder_with(
    n: usize,
    n_loading: usize,
    lookup_index: impl FnOnce() -> crate::ld::index::Found,
    mut holds_fn: impl FnMut(usize) -> bool,
) -> Option<usize> {
    if n <= HOLDER_WALK {
        return (0..n).find(|&i| holds_fn(i));
    }
    if holds_fn(0) {
        return Some(0);
    }
    match lookup_index() {
        crate::ld::index::Found::Hit(h) if h.i < n && holds_fn(h.i) => Some(h.i),
        crate::ld::index::Found::Miss if n_loading == 0 => None,
        _ => (1..n).find(|&i| holds_fn(i)),
    }
}

/// The live object holding address `a`: inside its whole range and its extent
/// (`crate::ld::readers::extent`). The program the kernel started and the kernel-mapped `ld.so` hold
/// only their segment runs: the gaps between their segments are not reserved, so a later object can
/// be mapped there, inside their whole range (as `dladdr` tests).
pub(super) fn holder(l: &Loader, a: usize) -> Option<usize> {
    let n = l.n.get();
    holder_with(
        n,
        l.n_loading.get(),
        || crate::ld::index::find(a),
        |i| l.nodes.get(i).is_some_and(|nd| holds(i, nd.gone.get(), (nd.lo.get(), nd.hi.get()), a)),
    )
}

/// Whether live object `i` (`gone`: unloaded; whole range `[lo, hi)`) holds `a` ([`holder`]).
fn holds(i: usize, gone: bool, (lo, hi): (usize, usize), a: usize) -> bool {
    !gone && (lo..hi).contains(&a) && crate::ld::readers::extent_holds(i, a)
}

/// Chunk size of [`START_ORDER`]: lookups walk `START_ORDER`-sized slices so any start-time
/// object count uses the kept-records path without extra `.rodata` or allocations.
const START_ORDER_LEN: usize = 64;

/// Constant identity indices `0..START_ORDER_LEN` for walking start-time lookup slices in order.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // `k < START_ORDER_LEN` in a constant
static START_ORDER: [usize; START_ORDER_LEN] = {
    let mut order = [0usize; START_ORDER_LEN];
    let mut k = 0;
    while k < START_ORDER_LEN {
        order[k] = k;
        k += 1;
    }
    order
};

/// Look up `request` across `syms[from..]` in ascending index order under `ScopeOrder`, optionally
/// excluding object index `exclude`. Walks [`START_ORDER`]-sized slices so arbitrary start-time
/// object counts stay on the kept-records path without allocating loader state or an order buffer.
pub(super) fn lookup_start_order(
    syms: &[symbols::Object<'_>],
    from: usize,
    exclude: Option<usize>,
    request: &Request<'_>,
) -> Result<Option<symbols::Found>, LookupError> {
    let mut base = from;
    while base < syms.len() {
        let len = syms.len().wrapping_sub(base).min(START_ORDER_LEN);
        let Some(chunk) = syms.get(base..base.wrapping_add(len)) else { break };
        let Some(order) = START_ORDER.get(..len) else { break };
        let mut scope = Scope::global(order);
        if let Some(rel) = exclude.and_then(|ex| ex.checked_sub(base)).filter(|&r| r < len) {
            scope = scope.excluding(rel);
        }
        if let Some(mut found) = symbols::lookup(chunk, scope, request, &mut symbols::ScopeOrder)? {
            found.obj = found.obj.wrapping_add(base);
            return Ok(Some(found));
        }
        base = base.wrapping_add(len);
    }
    Ok(None)
}

/// `RTLD_DEFAULT` before the loader's state exists: nothing was loaded after the start, so every
/// caller is a start-time object and the scope is the start's global scope, in the start's order,
/// `ld.so` last when it joined ([`super::start_scope`]); the first definition is the answer the
/// loader's state would give. `None` when that scope is not at hand, the name is not defined
/// there, or the definition needs the loader's state (`STB_GNU_UNIQUE`: its pin; `STT_TLS`: the
/// thread's block): [`find_locked`] then answers.
fn find_at_start(name: usize, version: usize) -> Option<Answer> {
    let sym: &'static [u8] = if name == 0 { b"" } else { c_string(name) };
    let want = if version == 0 { Want::Default } else { Want::Version(c_string(version)) };
    let request = Request::new(sym, want);
    // The scope without `ld.so` joining last first ([`super::start_scope`]): the first definition in
    // scope order is the same answer; `ld.so` is read only on a miss.
    let (mut objs, syms) = super::start_scope(false)?;
    let mut found = lookup_start_order(syms, 0, None, &request).ok()?;
    if found.is_none() {
        let (all_objs, all_syms) = super::start_scope(true)?;
        if all_syms.len() > syms.len() {
            objs = all_objs;
            found = lookup_start_order(all_syms, syms.len(), None, &request).ok()?;
        }
    }
    let found = found?;
    let st = found.def.st;
    if st.bind() == STB_GNU_UNIQUE || st.kind() == STT_TLS {
        return None;
    }
    let o = objs.get(found.obj)?;
    let at = |v: u64| usize::try_from(v).unwrap_or(0);
    Some(match st.kind() {
        STT_GNU_IFUNC => Answer::Resolve(at(o.bias.wrapping_add(st.value)), None),
        _ if st.shndx == SHN_ABS => Answer::At(at(st.value), None),
        _ => Answer::At(at(o.bias.wrapping_add(st.value)), None),
    })
}

/// One lookup under the lock (module documentation); `None` after setting the text.
// Every index is below `l.n` and every count at most `l.n` (the scope's room).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
fn find_locked(handle: usize, name: usize, version: usize, caller: usize) -> Option<Answer> {
    if handle == RTLD_DEFAULT && !crate::ld::audit::active() && super::LOADER.load(core::sync::atomic::Ordering::Acquire) == 0
        && let Some(a) = find_at_start(name, version) {
            return Some(a);
        }
    find_in_state(handle, name, version, caller)
}

/// Format and record a `dlsym`/`dlvsym` lookup failure out of line so `PathBuf` stays off the hot stack.
#[cold]
#[inline(never)]
fn fail_lookup(l: &Loader, named: usize, sym: &[u8], ver: Option<&[u8]>, no_memory: bool) {
    let mut path = PathBuf::default();
    let obj = object_name(l, named, &mut path);
    if no_memory {
        let t = symbols::UNIQUE_NO_MEMORY;
        dlerr::set(&[obj, b": ", t.strip_suffix(b"\n").unwrap_or(t)]);
        return;
    }
    match ver {
        Some(v) => dlerr::set(&[obj, b": undefined symbol: ", sym, b", version ", v]),
        None => dlerr::set(&[obj, b": undefined symbol: ", sym]),
    }
}

/// Format and record a missing TLS block error out of line so `PathBuf` stays off the hot stack.
#[cold]
#[inline(never)]
fn fail_tls(l: &Loader, obj: usize, sym: &[u8]) {
    let mut path = PathBuf::default();
    dlerr::set(&[object_name(l, obj, &mut path), b": cannot find the thread-local block of symbol ", sym]);
}

/// Perform the symbol lookup in `scope` and convert the result into an [`Answer`].
// Every object index in `scope` is below `l.n`.
#[allow(clippy::indexing_slicing)]
#[allow(clippy::too_many_arguments, reason = "internal lookup helper carrying scope, caller ref_obj, and version")]
fn lookup_in_scope(l: &Loader, scope: &[usize], named: usize, ref_obj: usize, space: u16, sym: &'static [u8], ver: Option<&'static [u8]>) -> Option<Answer> {
    let n_objs = l.n.get();
    let want = ver.map_or(Want::Default, Want::Version);
    let req = Request::new(sym, want);
    let mark = l.unique_len();
    let syms = syms_of(&l.syms, n_objs);
    let start = l.start_global();
    let found = l.with_unique_mut(|table| {
        symbols::lookup(syms, Scope::global(scope), &req, &mut Uniq { table, syms, start, binds: None, space, nodes: &l.nodes, tag: 0 })
    });
    let Ok(Some(f)) = found else {
        fail_lookup(l, named, sym, ver, matches!(found, Err(LookupError::NoMemory)));
        return None;
    };
    if f.def.st.bind() == STB_GNU_UNIQUE {
        super::pin_unique(l, mark);
    }
    let o = objs_of(&l.objs, n_objs)[f.obj];
    let st = f.def.st;
    let at = |v: u64| usize::try_from(v).unwrap_or(0);
    let aud = crate::ld::audit::active().then_some(DlsymAudit {
        ref_obj,
        def_obj: f.obj,
        def_sym_idx: f.def.sym,
        def_sym: st,
        sym_name: sym,
    });
    match st.kind() {
        STT_TLS => {
            let Some(p) = o.tls else {
                fail_tls(l, f.obj, sym);
                return None;
            };
            Some(Answer::At(super::super::tls::thread_address(p, st.value, true), aud))
        }
        STT_GNU_IFUNC => Some(Answer::Resolve(at(o.bias.wrapping_add(st.value)), aud)),
        _ if st.shndx == SHN_ABS => Some(Answer::At(at(st.value), aud)),
        _ => Some(Answer::At(at(o.bias.wrapping_add(st.value)), aud)),
    }
}

/// [`find_locked`] in the loader's state: searches `l.global()` directly without copying for
/// program handles and start-time base-namespace callers, and uses compact [`SMALL_SCOPE`] stack
/// buffers (spilling to [`Loader::scratch`] beyond that) for local and non-base scopes.
// Every index is below `l.n` and every count at most `l.n` (the scope's room).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#[inline(never)]
fn find_in_state(handle: usize, name: usize, version: usize, caller: usize) -> Option<Answer> {
    let fname: &'static [u8] = if version == 0 { b"dlsym" } else { b"dlvsym" };
    let Some(l) = loader() else {
        dlerr::set(&[fname, b": cannot set up the dynamic loader's state"]);
        return None;
    };
    let sym: &'static [u8] = if name == 0 { b"" } else { c_string(name) };
    let ver: Option<&'static [u8]> = (version != 0).then(|| c_string(version));
    let n_objs = l.n.get();
    match handle {
        RTLD_DEFAULT | RTLD_NEXT => {
            let who = caller_index(l, caller);
            let space = l.nodes[who].ns.get();
            if space == 0 && who < l.n_start.get() {
                let g = l.global();
                let from = if handle == RTLD_NEXT { g.iter().position(|&o| o == who).map_or(g.len(), |p| p + 1) } else { 0 };
                return lookup_in_scope(l, &g[from..], who, who, 0, sym, ver);
            }
            if !ensure_scope_scratch(l, n_objs) {
                dlerr::set(&[fname, b": cannot allocate memory"]);
                return None;
            }
            super::with_scratch_mut(l, |s| {
                let (s_buf, s_local) = match s {
                    Some(s) => (Some(&mut s.scope), Some(&mut s.local)),
                    None => (None, None),
                };
                let (mut buf0, mut local0) = ([0usize; SMALL_SCOPE], [0u32; SMALL_SCOPE]);
                let buf = super::room(&mut buf0, s_buf, n_objs, 0);
                let local = super::room(&mut local0, s_local, n_objs, 0);
                let Some(len) = caller_scope(l, who, handle == RTLD_NEXT, buf, local) else {
                    dlerr::set(&[fname, b": cannot allocate memory"]);
                    return None;
                };
                lookup_in_scope(l, &buf[..len], who, who, space, sym, ver)
            })
        }
        h if h == crate::ld::debug::vdso_map() => vdso_find(sym, ver),
        h => {
            let Some(i) = handle_index(l, h) else {
                dlerr::set(&[fname, b": invalid handle"]);
                return None;
            };
            let ref_who = if crate::ld::audit::active() { caller_index(l, caller) } else { 0 };
            if i == 0 {
                return lookup_in_scope(l, l.global(), 0, ref_who, 0, sym, ver);
            }
            if !ensure_scope_scratch(l, n_objs) {
                dlerr::set(&[fname, b": cannot allocate memory"]);
                return None;
            }
            let space = l.nodes[i].ns.get();
            super::with_scratch_mut(l, |s| {
                let (s_buf, s_local) = match s {
                    Some(s) => (Some(&mut s.scope), Some(&mut s.local)),
                    None => (None, None),
                };
                let (mut buf0, mut local0) = ([0usize; SMALL_SCOPE], [0u32; SMALL_SCOPE]);
                let buf = super::room(&mut buf0, s_buf, n_objs, 0);
                let local = super::room(&mut local0, s_local, n_objs, 0);
                let llen = super::local_scope(l, i, local);
                for (b, &o) in buf.iter_mut().zip(&local[..llen]) {
                    *b = super::ix(o);
                }
                lookup_in_scope(l, &buf[..llen], i, ref_who, space, sym, ver)
            })
        }
    }
}

/// The scope `RTLD_DEFAULT` (`RTLD_NEXT` when `next`) searches for a caller in object `who`, written
/// to `buf` (`local` is room for a local scope): its length, `None` when another namespace's
/// global scope cannot be made. A `dlopen`ed object's is also the scope its relocations were
/// resolved in (without `RTLD_DEEPBIND`), so the lazy binding entry searches it too.
// Every index is below `l.n` and every count at most `l.n` (the scope's room).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
pub(super) fn caller_scope(l: &Loader, who: usize, next: bool, buf: &mut [usize], local: &mut [u32]) -> Option<usize> {
    let cap = buf.len();
    let start_time = who < l.n_start.get();
    let space = l.nodes[who].ns.get();
    let len = if space != 0 && !next {
        // A caller in another namespace (N-2): that namespace's global scope,
        // then the local scope it was loaded with.
        let root = super::ix(l.nodes[who].root.get());
        let n = l.global_of(space, buf, local)?;
        let llen = super::local_scope(l, root, local);
        let mut n = n;
        for &o in &local[..llen] {
            let o = super::ix(o);
            if n < cap && !buf[..n].contains(&o) {
                buf[n] = o;
                n += 1;
            }
        }
        n
    } else if start_time {
        // A start-time caller: the global scope (from the caller on, for RTLD_NEXT).
        let g = l.global();
        let from = if next { g.iter().position(|&o| o == who).map_or(g.len(), |p| p + 1) } else { 0 };
        let part = &g[from..];
        buf[..part.len()].copy_from_slice(part);
        part.len()
    } else {
        let root = super::ix(l.nodes[who].root.get());
        let llen = super::local_scope(l, root, local);
        let loc = local[..llen].iter().map(|&o| super::ix(o));
        if next {
            let mut n = 0usize;
            for o in loc.skip_while(|&o| o != who).skip(1) {
                buf[n] = o;
                n += 1;
            }
            n
        } else {
            let mut n = l.n_global.get();
            buf[..n].copy_from_slice(l.global());
            for o in loc {
                if !l.nodes[o].global.get() && n < cap {
                    buf[n] = o;
                    n += 1;
                }
            }
            n
        }
    };
    Some(len)
}

/// `dlsym`/`dlvsym` on the vDSO's handle (`dlopen("linux-vdso.so.1")`, D-27.107): its own dynamic
/// symbols only (it needs no object), read from the image the kernel mapped as `vdso_dladdr` reads it
/// (nothing allocated); a miss names `linux-vdso.so.1` (probed on the Zen 1 host). Out of line: rare.
#[cold]
#[inline(never)]
fn vdso_find(sym: &'static [u8], ver: Option<&'static [u8]>) -> Option<Answer> {
    use crate::posix::s27_dynlink::vdso_headers;
    use niji_kernel::vdso::{image_len, HEADER_LEN};
    let vd = crate::ld::readers::vdso();
    let def = (vd != 0).then(|| image_len(crate::conv::kernel_image(vd, HEADER_LEN))).flatten().and_then(|len| {
        let elf = niji_ld::elf::Elf::parse::<Native>(crate::conv::kernel_image(vd, len)).ok()?;
        let dynm = elf.dynamic().ok().flatten()?;
        let req = Request::new(sym, ver.map_or(Want::Default, Want::Version));
        symbols::Object::new(dynm).ok()?.lookup(&req).ok().flatten()
    });
    let Some(def) = def else {
        match ver {
            Some(v) => dlerr::set(&[b"linux-vdso.so.1: undefined symbol: ", sym, b", version ", v]),
            None => dlerr::set(&[b"linux-vdso.so.1: undefined symbol: ", sym]),
        }
        return None;
    };
    let at = |v: u64| usize::try_from(v).unwrap_or(0);
    let bias = u64::try_from(vdso_headers(vd).2).unwrap_or(0);
    Some(Answer::At(if def.st.shndx == SHN_ABS { at(def.st.value) } else { at(bias.wrapping_add(def.st.value)) }, None))
}

/// The name a failure text gives object `i`: the program's `argv[0]`; a `dlopen`ed object's path
/// as opened; a start-time object's path as the start's search found it (searched again here, only
/// for a text), else its `DT_SONAME`. Only the search's result goes through `out`; the other names
/// are given whole, whatever their length (an `argv[0]` may be longer than `PATH_MAX`).
pub(super) fn object_name<'a>(l: &'a Loader, i: usize, out: &'a mut PathBuf) -> &'a [u8] {
    if i == 0 {
        let argv = start_arg(1);
        let a0 = if argv == 0 { 0 } else { usize::try_from(super::super::stack_word(argv)).unwrap_or(0) };
        return if a0 == 0 { &b""[..] } else { c_string(a0) };
    }
    let p = l.path(i);
    if !p.is_empty() {
        return p;
    }
    if i < l.n_start.get() && start_path(l, i, out) {
        return out.as_bytes();
    }
    l.objs_upto(l.n.get()).get(i).map_or(&b""[..], |o| o.name)
}

/// The path at which the start found start-time object `i`: the first `DT_NEEDED` entry of a
/// start-time object that names it, as a path or searched again with that object as the requester,
/// matched by (`st_dev`, `st_ino`). False when none matches.
pub(super) fn start_path(l: &Loader, i: usize, out: &mut PathBuf) -> bool {
    let Some(node) = l.nodes.get(i) else { return false };
    let id = (node.dev.get(), node.ino.get());
    let n = l.n.get();
    let soname = l.objs_upto(n).get(i).and_then(|o| o.soname);
    let env = Env::read();
    let ctx = env.ctx();
    for q in 0..l.n_start.get() {
        let Some(o) = l.objs_upto(n).get(q).copied() else { continue };
        for needed in o.dynm.needed().map_while(Result::ok) {
            if needed.contains(&b'/') {
                if file_id(needed) == Some(id) {
                    out.clear();
                    return out.push(needed);
                }
                continue;
            }
            if soname != Some(needed) {
                continue;
            }
            let chain = [scope_of(l, q), scope_of(l, 0)];
            let mut hit = false;
            search::search::<Native>(needed, &chain, &ctx, &mut |p: &mut PathBuf, _: Via| {
                let found = p.as_bytes().strip_suffix(b"\0").unwrap_or(p.as_bytes());
                if file_id(found) == Some(id) {
                    out.clear();
                    hit = out.push(found);
                    return true;
                }
                false
            });
            if hit {
                return true;
            }
        }
    }
    false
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
    use super::{holder_with, lookup_start_order, HOLDER_WALK, SMALL_SCOPE};
    use crate::ld::image::synthetic_dso_syms;
    use crate::ld::index::{build_region_for_test, search_region, Found};
    use core::cell::Cell;
    use niji_ld::symbols::{Request, Want};

    /// s27_1_c_3 (`dlsym` global scope lookup): `lookup_start_order` walks scopes past 64 objects
    /// in ascending order, adjusts chunk-relative object indices, honors `from` and `exclude`, and
    /// returns `Ok(None)` on a miss.
    #[test]
    fn start_order_lookup_past_64_objects_and_exclude() {
        let empty = synthetic_dso_syms(None);
        let def_64 = synthetic_dso_syms(Some((b"sym_b", 0x640)));
        let def_70 = synthetic_dso_syms(Some((b"sym_a", 0x700)));
        let def_129 = synthetic_dso_syms(Some((b"sym_a", 0x1290)));
        let mut syms = std::vec![empty; 130];
        syms[64] = def_64;
        syms[70] = def_70;
        syms[129] = def_129;

        let req_b = Request::new(b"sym_b", Want::Default);
        let hit_b = lookup_start_order(&syms, 0, None, &req_b).unwrap().unwrap();
        assert_eq!(hit_b.obj, 64);
        assert_eq!(hit_b.def.st.value, 0x640);

        let req_a = Request::new(b"sym_a", Want::Default);
        let hit_a = lookup_start_order(&syms, 0, None, &req_a).unwrap().unwrap();
        assert_eq!(hit_a.obj, 70);
        assert_eq!(hit_a.def.st.value, 0x700);

        // Excluding object 70 skips it and resolves to the later definition at 129.
        let hit_ex = lookup_start_order(&syms, 0, Some(70), &req_a).unwrap().unwrap();
        assert_eq!(hit_ex.obj, 129);
        assert_eq!(hit_ex.def.st.value, 0x1290);

        // Searching from offset 128 finds the tail definition at 129 directly.
        let hit_tail = lookup_start_order(&syms, 128, None, &req_a).unwrap().unwrap();
        assert_eq!(hit_tail.obj, 129);

        let req_miss = Request::new(b"no_such_sym", Want::Default);
        assert!(lookup_start_order(&syms, 0, None, &req_miss).unwrap().is_none());
    }

    /// no spec clause (internal `dlsym` stack and `holder()` scaling): scope stack arrays remain
    /// compact (<= 512 bytes) and `holder_with` uses the sorted address index in O(log N) for
    /// N > HOLDER_WALK, handles boundaries/gaps/unloaded nodes, and falls back when Pass 2 objects
    /// are in flight (`n_loading > 0`) or extents overlap (`Found::Unknown`).
    #[test]
    fn dlsym_holder_binary_search_boundaries_unloaded_and_loading_fallback() {
        const { assert!(core::mem::size_of::<[usize; SMALL_SCOPE]>() + core::mem::size_of::<[u32; SMALL_SCOPE]>() <= 512) };

        let n = 64usize;
        let mut ranges: std::vec::Vec<(usize, usize, bool)> = std::vec::Vec::with_capacity(n);
        let mut segs = std::vec::Vec::new();
        for i in 0..n {
            let lo = 0x100_0000 + i * 0x4000;
            let hi = lo + 0x2000;
            ranges.push((lo, hi, false));
            segs.push([lo, hi, lo, hi, 0, i]);
        }
        // Mark object 20 as unloaded (gone) and omit it from the published index.
        ranges[20].2 = true;
        segs.retain(|e| e[5] != 20);
        // Mark object 63 as an in-flight Pass 2 loading object (not yet in the published index).
        segs.retain(|e| e[5] != 63);
        let region = build_region_for_test(&segs);

        let check = |a: usize, n_loading: usize, force_unknown: bool| -> (Option<usize>, usize) {
            let calls = Cell::new(0usize);
            let res = holder_with(
                n,
                n_loading,
                || if force_unknown { Found::Unknown } else { search_region(&region, a) },
                |i| {
                    calls.set(calls.get() + 1);
                    let (lo, hi, gone) = ranges[i];
                    !gone && (lo..hi).contains(&a)
                },
            );
            (res, calls.get())
        };

        // Node 0 fast path: 1 holds check.
        assert_eq!(check(0x100_0000, 0, false), (Some(0), 1));
        assert_eq!(check(0x100_1fff, 0, false), (Some(0), 1));

        // Published object #50 found via index binary search: only node 0 + h.i checked (<= 2 calls, not O(N)).
        let (hit, calls) = check(0x100_0000 + 50 * 0x4000 + 0x123, 0, false);
        assert_eq!(hit, Some(50));
        assert!(calls <= 2, "expected O(1) holds_fn checks via index, got {calls}");

        // Boundaries and gaps miss in 1 holds_fn check (node 0) + index Miss.
        assert_eq!(check(0x100_0000 + 50 * 0x4000 - 1, 0, false), (None, 1));
        assert_eq!(check(0x100_0000 + 50 * 0x4000 + 0x2000, 0, false), (None, 1));

        // Unloaded object #20 returns None.
        assert_eq!(check(0x100_0000 + 20 * 0x4000 + 0x10, 0, false).0, None);

        // In-flight Pass 2 object #63: missed when n_loading == 0, found via fallback when n_loading > 0.
        let addr63 = 0x100_0000 + 63 * 0x4000 + 0x40;
        assert_eq!(check(addr63, 0, false), (None, 1));
        assert_eq!(check(addr63, 1, false).0, Some(63));

        // Found::Unknown (NESTED / DISABLED) falls back to linear scan.
        assert_eq!(check(0x100_0000 + 35 * 0x4000 + 0x10, 0, true).0, Some(35));

        // Small tables (n <= HOLDER_WALK) scan linearly without invoking the index.
        let index_called = Cell::new(false);
        let small = holder_with(
            HOLDER_WALK,
            0,
            || {
                index_called.set(true);
                Found::Miss
            },
            |i| i == HOLDER_WALK - 1,
        );
        assert_eq!(small, Some(HOLDER_WALK - 1));
        assert!(!index_called.get(), "small tables must not build/query the index");
    }
}
