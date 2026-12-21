//! `ld.so`'s `dlsym` and `dlvsym` (phase 14 DL-16b `DL-DLSYM`; plan/ph14/dl-16-dlopen.md §2;
//! spec/behaviour/dynlink.md "Symbol binding" and probes P-3..P-6). The C library's entries reach
//! [`entry`] through `StartInfo::dlsym` with the handle, the name, the version (0 for `dlsym`) and
//! the caller's return address.
//!
//! * **Scopes.** `RTLD_DEFAULT` (the NULL handle): the global scope, then, for a caller loaded by
//!   `dlopen`, the local scope it was relocated with (owner ruling #5127, probe P-5). `RTLD_NEXT`:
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
//!   success clears the calling thread's pending text (#5127).
//! * **Lock.** The call takes the loader's re-entrant writer lock `CALL` and, inside it, its state
//!   lock `STATE` (a constructor may call `dlsym`): the first call builds the loader's state and a
//!   unique binding records an entry. `STATE` is released before an IFUNC resolver runs, as
//!   `dlopen` releases it before its constructors (lock order at `CALL`). Lock-free readers are
//!   DL-16c's (plan §4, `read_section`).

use super::{c_string, dlerr, file_id, loader, objs_of, scope_of, start_arg, syms_of, Env, Loader, Uniq, CALL, CAP, SHN_ABS, STATE};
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

/// What a successful lookup answers.
enum Answer {
    /// This address.
    At(usize),
    /// The result of the IFUNC resolver at this address.
    Resolve(usize),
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
        Some(Answer::At(a)) => {
            dlerr::clear();
            a
        }
        Some(Answer::Resolve(r)) => {
            dlerr::clear();
            usize::from_ne_bytes(
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { crate::ffi::niji_machine_call0(r) }.to_ne_bytes())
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

/// The live object holding address `a`: inside its whole range and its extent
/// (`crate::ld::readers::extent`). The program the kernel started and the kernel-mapped `ld.so` hold
/// only their segment runs: the gaps between their segments are not reserved, so a later object can
/// be mapped there, inside their whole range (as `dladdr` tests).
pub(super) fn holder(l: &Loader, a: usize) -> Option<usize> {
    l.nodes.upto(l.n.get()).enumerate().position(|(i, nd)| holds(i, nd.gone.get(), (nd.lo.get(), nd.hi.get()), a))
}

/// Whether live object `i` (`gone`: unloaded; whole range `[lo, hi)`) holds `a` ([`holder`]).
fn holds(i: usize, gone: bool, (lo, hi): (usize, usize), a: usize) -> bool {
    !gone && (lo..hi).contains(&a) && crate::ld::readers::extent_holds(i, a)
}

/// The objects [`START_ORDER`] orders: as many as the start keeps records for
/// (`super::super::image::records_open`); a larger start scope fills its order in [`lookup_long`].
const START_ORDER_LEN: usize = 64;

/// The start's global scope order before the loader's state exists: its records in record order
/// (`0..n`), as a constant, so a lookup fills no order of its own. 64 words, not `CAP`: ld.so's
/// read-only data stays a page smaller (LOADER-OBJECT-RECORD-2, D-27.113).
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

/// [`find_at_start`]'s lookup in a start scope of more than [`START_ORDER_LEN`] objects (below
/// `CAP`): the order `0..n` filled here, in a frame only such a start sets up.
#[cold]
#[inline(never)]
fn lookup_long(syms: &[symbols::Object<'static>], request: &Request<'_>) -> Option<Option<symbols::Found>> {
    let mut buf = [0usize; CAP];
    let order = buf.get_mut(..syms.len())?;
    for (k, o) in order.iter_mut().enumerate() {
        *o = k;
    }
    symbols::lookup(syms, Scope::global(order), request, &mut symbols::ScopeOrder).ok()
}

/// `RTLD_DEFAULT` before the loader's state exists (LOCALE-ADDRESS-SPACE-2): nothing was loaded
/// after the start, so every caller is a start-time object and the scope is the start's global
/// scope, in the start's order, `ld.so` last when it joined ([`super::start_scope`]); the first
/// definition is the answer the loader's state would give. `None` when that scope is not at hand,
/// the name is not defined there, or the definition needs the loader's state (`STB_GNU_UNIQUE`:
/// its pin; `STT_TLS`: the thread's block): [`find_locked`] then answers, texts included.
fn find_at_start(name: usize, version: usize) -> Option<Answer> {
    let sym: &'static [u8] = if name == 0 { b"" } else { c_string(name) };
    let want = if version == 0 { Want::Default } else { Want::Version(c_string(version)) };
    let request = Request::new(sym, want);
    let lookup = |syms: &[symbols::Object<'static>]| match START_ORDER.get(..syms.len()) {
        Some(order) => symbols::lookup(syms, Scope::global(order), &request, &mut symbols::ScopeOrder).ok(),
        None => lookup_long(syms, &request),
    };
    // The scope without `ld.so` joining last first ([`super::start_scope`]): the first definition in
    // scope order is the same answer; `ld.so` is read only on a miss.
    let (mut objs, syms) = super::start_scope(false)?;
    let mut found = lookup(syms)?;
    if found.is_none() {
        let (all_objs, all_syms) = super::start_scope(true)?;
        if all_syms.len() > syms.len() {
            objs = all_objs;
            found = lookup(all_syms)?;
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
        STT_GNU_IFUNC => Answer::Resolve(at(o.bias.wrapping_add(st.value))),
        _ if st.shndx == SHN_ABS => Answer::At(at(st.value)),
        _ => Answer::At(at(o.bias.wrapping_add(st.value))),
    })
}

/// One lookup under the lock (module documentation); `None` after setting the text.
// Every index is below `l.n` and every count at most `l.n` (the scope's room).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
fn find_locked(handle: usize, name: usize, version: usize, caller: usize) -> Option<Answer> {
    if handle == RTLD_DEFAULT && super::LOADER.load(core::sync::atomic::Ordering::Acquire) == 0
        && let Some(a) = find_at_start(name, version) {
            return Some(a);
        }
    find_in_state(handle, name, version, caller)
}

/// [`find_locked`] in the loader's state: its own frame, so a lookup the start's records answer
/// never sets up this one's scope arrays (CAP words each).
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
    // The scope, and the object a failure names.
    // Within CAP objects the stack arrays, else the scratch the growing `dlopen` reserved.
    super::with_scratch_mut(l, |s| {
        let (s_buf, s_local) = match s {
            Some(s) => (Some(&mut s.scope), Some(&mut s.local)),
            None => (None, None),
        };
        let n_objs = l.n.get();
        let (mut buf0, mut local0) = ([0usize; CAP], [0u32; CAP]);
        let buf = super::room(&mut buf0, s_buf, n_objs, 0);
        let local = super::room(&mut local0, s_local, n_objs, 0);
        let (len, named, space) = match handle {
            RTLD_DEFAULT | RTLD_NEXT => {
                let who = caller_index(l, caller);
                let Some(len) = caller_scope(l, who, handle == RTLD_NEXT, buf, local) else {
                    dlerr::set(&[fname, b": cannot allocate memory"]);
                    return None;
                };
                (len, who, l.nodes[who].ns.get())
            }
            h if h == crate::ld::debug::vdso_map() => return vdso_find(sym, ver),
            h => {
                let Some(i) = handle_index(l, h) else {
                    dlerr::set(&[fname, b": invalid handle"]);
                    return None;
                };
                if i == 0 {
                    let ng = l.n_global.get();
                    buf[..ng].copy_from_slice(l.global());
                    (ng, 0, 0)
                } else {
                    let llen = super::local_scope(l, i, local);
                    for (b, &o) in buf.iter_mut().zip(&local[..llen]) {
                        *b = super::ix(o);
                    }
                    (llen, i, l.nodes[i].ns.get())
                }
            }
        };
        let want = ver.map_or(Want::Default, Want::Version);
        let req = Request::new(sym, want);
        let mark = l.unique_len();
        let syms = syms_of(&l.syms, n_objs);
        let start = l.start_global();
        let found = l.with_unique_mut(|table| {
            symbols::lookup(syms, Scope::global(&buf[..len]), &req, &mut Uniq { table, syms, start, binds: None, space, nodes: &l.nodes, tag: 0 })
        });
        let Ok(Some(f)) = found else {
            let mut path = PathBuf::default();
            let obj = object_name(l, named, &mut path);
            if matches!(found, Err(LookupError::NoMemory)) {
                let t = symbols::UNIQUE_NO_MEMORY;
                dlerr::set(&[obj, b": ", t.strip_suffix(b"\n").unwrap_or(t)]);
                return None;
            }
            match ver {
                Some(v) => dlerr::set(&[obj, b": undefined symbol: ", sym, b", version ", v]),
                None => dlerr::set(&[obj, b": undefined symbol: ", sym]),
            }
            return None;
        };
        if f.def.st.bind() == STB_GNU_UNIQUE {
            super::pin_unique(l, mark);
        }
        let o = objs_of(&l.objs, n_objs)[f.obj];
        let st = f.def.st;
        let at = |v: u64| usize::try_from(v).unwrap_or(0);
        match st.kind() {
            STT_TLS => {
                let Some(p) = o.tls else {
                    let mut path = PathBuf::default();
                    dlerr::set(&[object_name(l, f.obj, &mut path), b": cannot find the thread-local block of symbol ", sym]);
                    return None;
                };
                // An on-demand block (DL-19) is made for the calling thread now, as an access would.
                Some(Answer::At(super::super::tls::thread_address(p, st.value, true)))
            }
            STT_GNU_IFUNC => Some(Answer::Resolve(at(o.bias.wrapping_add(st.value)))),
            _ if st.shndx == SHN_ABS => Some(Answer::At(at(st.value))),
            _ => Some(Answer::At(at(o.bias.wrapping_add(st.value)))),
        }
    })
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
        // A caller in another namespace (DL-22, N-2): that namespace's global scope,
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
    Some(Answer::At(if def.st.shndx == SHN_ABS { at(def.st.value) } else { at(bias.wrapping_add(def.st.value)) }))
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
