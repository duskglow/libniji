//! Lazy binding of a `dlopen`ed object's functions that no object defined at load (`RTLD_LAZY`,
//! dlopen(3); D-27.121). Every `JUMP_SLOT`
//! that resolves at load is still bound then; one that does not keeps its PLT entry
//! (`niji_ld::reloc::Image::lazy_words`), whose first call reaches `niji_machine_ld_lazy_bind`
//! (csys/src/machine/lazy.S) with the object's handle (GOT[1]) and the slot's `DT_JMPREL` index.
//! That entry keeps every argument register and calls [`resolve`].
//!
//! * **Scope.** The object's `RTLD_DEFAULT` scope ([`dlsym::caller_scope`]): the global scope as it
//!   is now (an object opened `RTLD_GLOBAL` since the load included), then its root's local scope,
//!   the order its relocations used. The reference's version, as at load.
//! * **Binding.** The slot gets the definition by one aligned word store: threads racing the first
//!   call each store the same word and reach the same definition. The definer joins the object's
//!   bindings ([`add_bind`]), so `dlclose` keeps it while the object stays.
//! * **Lock.** `CALL`, then `STATE`, as `dlsym`; an IFUNC resolver runs after `STATE` is released.
//!   As safe in a signal handler as `dlsym` is (neither is async-signal-safe).
//! * **Still undefined:** `<program>: symbol lookup error: <object>: undefined symbol: <name>`
//!   (`, version <v>` for a versioned reference) on standard error and status 127, the reference's
//!   text and status (black-box probe).

use super::{dlsym, ix32, loader, objs_of, pin_unique, room, syms_of, with_scratch_mut, Loader, Uniq, CALL, CAP, SHN_ABS, STATE};
use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering::Relaxed;
use core::sync::atomic::{AtomicU64, Ordering::Release};
use niji_ld::arch::Native;
use niji_ld::elf::{STB_GNU_UNIQUE, STT_GNU_IFUNC, STT_TLS};
use niji_ld::reloc;
use niji_ld::search::PathBuf;
use niji_ld::symbols::{self, Request, Scope, Want};

/// Whether the set `dlopen` is loading binds lazily (`RTLD_LAZY` without `RTLD_DEEPBIND`): written
/// under `CALL` around each set's load ([`during_load`], [`after_load`]); the start's relocation,
/// before any `dlopen`, reads it false.
static LAZY_SET: AtomicBool = AtomicBool::new(false);

/// A set opened with mode `m` is being loaded.
pub(super) fn during_load(m: niji_ld::dlopen::Mode) {
    LAZY_SET.store(m.lazy && !m.deepbind, Relaxed);
}

/// The set's load has ended.
pub(super) fn after_load() {
    LAZY_SET.store(false, Relaxed);
}

/// Whether lazy loading is active for the load in progress.
pub(super) fn active() -> bool {
    LAZY_SET.load(Relaxed)
}

/// Restore the lazy-load flag around a Pass 2 `STATE` release.
pub(super) fn restore(v: bool) {
    LAZY_SET.store(v, Relaxed);
}

/// [`niji_ld::reloc::Image::lazy_words`] for object `i` of the set being relocated: its node (the
/// handle) and the lazy binding entry, when the set binds lazily and `LD_BIND_NOW` is not set to a
/// non-empty string (read here, on the rare unresolved slot only).
pub(in crate::ld) fn lazy_words(i: usize) -> Option<[u64; 2]> {
    let bind_now = || niji_ld::start::ld_env(crate::ld::ld_entries(super::start_arg(2))).bind_now;
    if !LAZY_SET.load(Relaxed) || bind_now() {
        return None;
    }
    let node = u64::try_from(super::node_address(i)).ok().filter(|&n| n != 0)?;
    Some([node, crate::arch::lazy_bind()]).filter(|w| w[1] != 0)
}

/// What the slot is bound to.
enum Bound {
    /// This address.
    At(usize),
    /// The result of the IFUNC resolver at this address.
    Resolve(usize),
}

/// The lazy binding entry's resolver (`ld::niji_ld_lazy_resolve`): binds `JUMP_SLOT` entry `index`
/// of the object whose node is `handle` and returns the definition's address (the entry jumps
/// there). A definition still missing ends the process (module documentation).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(in crate::ld) fn resolve(handle: usize, index: usize) -> usize {
    CALL.lock();
    STATE.lock();
    let (slot, bound) = bind_locked(handle, index);
    // The loader borrow has ended: a resolver may call back into the loader.
    STATE.unlock();
    let at = match bound {
        Bound::At(a) => a,
        Bound::Resolve(r) => usize::from_ne_bytes(
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call0(r) }.to_ne_bytes()),
    };
    store_slot(slot, at);
    CALL.unlock();
    at
}

/// Writes `at` to the slot at `slot`.
fn store_slot(slot: usize, at: usize) {
    let p = core::ptr::with_exposed_provenance_mut::<u64>(slot);
    // UNSAFE(slice): a `JUMP_SLOT` word of a loaded object, written as one atomic word.
    #[allow(unsafe_code)]
    // SAFETY: `reloc::lazy_slot` checked the word is 8-aligned, inside a writable `PT_LOAD` of the
    // object and outside its `PT_GNU_RELRO` (so never protected read-only); the object is loaded (its
    // PLT called the entry). Every access to the word is an aligned 8-byte load or this store.
    let cell = unsafe { AtomicU64::from_ptr(p) };
    cell.store(u64::try_from(at).unwrap_or(0), Release);
}

/// The slot of entry `index` of the object named by `handle` and its definition, under the locks;
/// ends the process when the entry is not a lazy one or no object defines the symbol.
// Every index is below `l.n` and every count at most `l.n` (the scope's room).
#[allow(clippy::indexing_slicing)]
fn bind_locked(handle: usize, index: usize) -> (usize, Bound) {
    let refuse = crate::ld::io::refuse;
    let Some(l) = loader() else { refuse(b"ld.so: lazy binding: cannot set up the dynamic loader's state\n") };
    let Some(i) = dlsym::handle_index(l, handle) else { refuse(b"ld.so: lazy binding: invalid object handle\n") };
    let n_objs = l.n.get();
    let o = objs_of(&l.objs, n_objs)[i];
    let me = &syms_of(&l.syms, n_objs)[i];
    let at = |v: u64| usize::try_from(v).unwrap_or(0);
    let entry = reloc::lazy_slot::<Native>(&o, u64::try_from(index).unwrap_or(u64::MAX));
    let sym = entry.and_then(|(_, sym)| {
        let st = me.symtab().get(sym).ok()?;
        let name = me.dynamic().string(u64::from(st.name)).ok()?;
        Some((name, me.reference_want(sym).ok()?))
    });
    let (Some((slot, _)), Some((name, want))) = (entry, sym) else {
        let mut path = PathBuf::default();
        fatal(l, &[dlsym::object_name(l, i, &mut path), b": invalid lazy binding entry"]);
    };
    with_scratch_mut(l, |s| {
        let (s_buf, s_local) = match s {
            Some(s) => (Some(&mut s.scope), Some(&mut s.local)),
            None => (None, None),
        };
        let (mut buf0, mut local0) = ([0usize; CAP], [0u32; CAP]);
        let buf = room(&mut buf0, s_buf, n_objs, 0);
        let local = room(&mut local0, s_local, n_objs, 0);
        let Some(len) = dlsym::caller_scope(l, i, false, buf, local) else {
            let mut path = PathBuf::default();
            fatal(l, &[dlsym::object_name(l, i, &mut path), b": cannot allocate memory"]);
        };
        let mark = l.unique_len();
        let syms = syms_of(&l.syms, n_objs);
        let start = l.start_global();
        let space = l.nodes[i].ns.get();
        let found = l.with_unique_mut(|table| {
            let mut uniq = Uniq { table, syms, start, binds: None, space, nodes: &l.nodes, tag: 0 };
            symbols::lookup(syms, Scope::global(&buf[..len]), &Request::new(name, want), &mut uniq)
        });
        let Ok(Some(f)) = found.map(|f| f.filter(|f| f.def.st.kind() != STT_TLS)) else { undefined(l, i, name, want) };
        if f.def.st.bind() == STB_GNU_UNIQUE {
            pin_unique(l, mark);
        }
        add_bind(l, i, f.obj);
        let d = objs_of(&l.objs, n_objs)[f.obj];
        let st = f.def.st;
        let bound = match st.kind() {
            STT_GNU_IFUNC => Bound::Resolve(at(d.bias.wrapping_add(st.value))),
            _ if st.shndx == SHN_ABS => Bound::At(at(st.value)),
            _ => Bound::At(at(d.bias.wrapping_add(st.value))),
        };
        (at(slot), bound)
    })
}

/// The end of a call whose symbol `name` (wanted as `want`) no object in object `i`'s scope defines.
#[cold]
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

/// Object `j` joins the bindings of object `i` (a `JUMP_SLOT` the lazy binding entry bound), as
/// `super::record_binds` records a load's: `dlclose` keeps `j` while `i` stays. A new span of the
/// old list and `j` (the old span is reclaimed with the arena's top); when it cannot be made, `j` is
/// never unloaded instead, as there.
fn add_bind(l: &Loader, i: usize, j: usize) {
    if i == j || j < l.n_start.get() || l.deps_of(i).contains(&ix32(j)) || l.binds_of(i).contains(&ix32(j)) {
        return;
    }
    let old = l.nodes.get(i).map_or((0, 0), |nd| nd.binds.get());
    let n = usize::try_from(old.1).unwrap_or(0);
    let made = l.deps.open(n.saturating_add(1)).and_then(|start| {
        for k in 0..n {
            let v = l.dep_span(old).get(k).copied()?;
            l.deps.push(v).then_some(())?;
        }
        l.deps.push(ix32(j)).then_some(start)
    });
    match (made, l.nodes.get(i)) {
        (Some(start), Some(nd)) => {
            nd.binds.set((u32::try_from(start).unwrap_or(0), u32::try_from(n.saturating_add(1)).unwrap_or(0)));
        }
        _ => {
            if let Some(nd) = l.nodes.get(j) {
                nd.nodelete.set(true);
            }
        }
    }
}
