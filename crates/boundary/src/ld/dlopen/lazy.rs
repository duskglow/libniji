//! Lazy binding of a `dlopen`ed object's functions that no object defined at load (`RTLD_LAZY`,
//! dlopen(3); D-27.121). Every `JUMP_SLOT`
//! that resolves at load is still bound then; one that does not keeps its PLT entry
//! (`niji_ld::reloc::Image::lazy_words`), whose first call reaches `niji_machine_ld_lazy_bind`
//! (csys/src/machine/lazy.S) with the object's handle (GOT[1]) and the slot's `DT_JMPREL` index.
//! That entry keeps every argument register and calls [`niji_ld_lazy_resolve`].
//!
//! * **Scope.** The object's `RTLD_DEFAULT` scope ([`dlsym::caller_scope`]): the global scope as it
//!   is now (an object opened `RTLD_GLOBAL` since the load included), then its root's local scope,
//!   the order its relocations used. The reference's version, as at load.
//! * **Binding.** The slot gets the definition by one aligned word store: threads racing the first
//!   call each store the same word and reach the same definition. The definer joins the object's
//!   bindings ([`super::add_bind`]), so `dlclose` keeps it while the object stays.
//! * **Lock.** `CALL`, then `STATE`, as `dlsym`; an IFUNC resolver runs after `STATE` is released.
//!   As safe in a signal handler as `dlsym` is (neither is async-signal-safe).
//! * **Still undefined:** `<program>: symbol lookup error: <object>: undefined symbol: <name>`
//!   (`, version <v>` for a versioned reference) on standard error and status 127, the reference's
//!   text and status (black-box probe).

use super::{add_bind, dlsym, loader, objs_of, pin_unique, room, scratch, syms_of, Loader, Uniq, CALL, CAP, SHN_ABS, STATE};
use core::sync::atomic::{AtomicU64, Ordering::Release};
use niji_ld::arch::Native;
use niji_ld::elf::{STB_GNU_UNIQUE, STT_GNU_IFUNC, STT_TLS};
use niji_ld::reloc;
use niji_ld::search::PathBuf;
use niji_ld::symbols::{self, Request, Scope, Want};

/// The run-time address of the lazy binding entry, for GOT[2] (`super::lazy_words`).
pub(super) fn entry() -> Option<u64> {
    Some(crate::arch::lazy_bind()).filter(|&a| a != 0)
}

/// What the slot is bound to.
enum Bound {
    /// This address.
    At(usize),
    /// The result of the IFUNC resolver at this address.
    Resolve(usize),
}

/// The lazy binding entry's resolver: binds `JUMP_SLOT` entry `index` of the object whose node is
/// `handle` and returns the definition's address (the entry jumps there). A definition still
/// missing ends the process (module documentation).
// UNSAFE(export): the resolver `csys/src/machine/lazy.S` calls by name (ld.so product only).
#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn niji_ld_lazy_resolve(handle: usize, index: usize) -> usize {
    CALL.lock();
    STATE.lock();
    let (slot, bound) = bind_locked(handle, index);
    // The loader borrow has ended: a resolver may call back into the loader.
    STATE.unlock();
    let at = match bound {
        Bound::At(a) => a,
        Bound::Resolve(r) => usize::from_ne_bytes(crate::ffi::niji_machine_call0(r).to_ne_bytes()),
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
    let Some(l) = loader() else { super::super::io::refuse(b"ld.so: lazy binding: cannot set up the dynamic loader's state\n") };
    let Some(i) = dlsym::handle_index(l, handle) else { super::super::io::refuse(b"ld.so: lazy binding: invalid object handle\n") };
    let o = objs_of(&l.objs, l.n)[i];
    let me = &syms_of(&l.syms, l.n)[i];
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
    let (s_buf, s_local) = match scratch(l) {
        Some(s) => (Some(&mut s.scope), Some(&mut s.local)),
        None => (None, None),
    };
    let (mut buf0, mut local0) = ([0usize; CAP], [0u32; CAP]);
    let buf = room(&mut buf0, s_buf, l.n, 0);
    let local = room(&mut local0, s_local, l.n, 0);
    let Some(len) = dlsym::caller_scope(l, i, false, buf, local) else {
        let mut path = PathBuf::default();
        fatal(l, &[dlsym::object_name(l, i, &mut path), b": cannot allocate memory"]);
    };
    let mark = l.unique.len();
    let syms = syms_of(&l.syms, l.n);
    let start = l.global.slice(l.n_start_global).unwrap_or(&[]);
    let found = symbols::lookup(syms, Scope::global(&buf[..len]), &Request::new(name, want), &mut Uniq { table: &mut l.unique, syms, start, binds: None, space: l.nodes[i].ns, nodes: &l.nodes });
    let Ok(Some(f)) = found.map(|f| f.filter(|f| f.def.st.kind() != STT_TLS)) else { undefined(l, i, name, want) };
    if f.def.st.bind() == STB_GNU_UNIQUE {
        pin_unique(l, mark);
    }
    add_bind(l, i, f.obj);
    let d = objs_of(&l.objs, l.n)[f.obj];
    let st = f.def.st;
    let bound = match st.kind() {
        STT_GNU_IFUNC => Bound::Resolve(at(d.bias.wrapping_add(st.value))),
        _ if st.shndx == SHN_ABS => Bound::At(at(st.value)),
        _ => Bound::At(at(d.bias.wrapping_add(st.value))),
    };
    (at(slot), bound)
}

/// The end of a call whose symbol `name` (wanted as `want`) no object in object `i`'s scope defines.
#[cold]
fn undefined(l: &Loader, i: usize, name: &[u8], want: Want<'_>) -> ! {
    let mut path = PathBuf::default();
    let obj = dlsym::object_name(l, i, &mut path);
    match want {
        Want::Reference(v) | Want::Version(v) => fatal(l, &[obj, b": undefined symbol: ", name, b", version ", v]),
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
