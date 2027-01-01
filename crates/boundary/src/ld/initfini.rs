//! Constructors and exit finalisers of the start-time objects (D-27.19): `run_init`
//! runs the initialisation functions after relocation and records the termination hooks
//! that `fini_all` runs at exit.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize};
use core::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use niji_ld::{init, start};
use crate::conv;
use super::table::{Kept, Table, INLINE};
use super::{dlopen, readers};
use super::exec_stack::{EXEC_STACK, exec_stacks_at_start};
use super::io::{no_memory, refuse, stack_word};
use super::state::START_ARGS;
use super::tls::{THREAD_TLS_ALIGN, THREAD_TLS_SIZE, thread_tls_init, thread_tls_release};

/// The address of an `extern "C" fn()` (`_dl_debug_state`).
#[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
pub(super) fn fn_addr0(f: extern "C" fn()) -> usize {
    (f as *const ()).expose_provenance()
}

/// The address of one of the loader's `extern "C" fn(usize) -> usize` hooks.
#[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
fn fn_addr(f: extern "C" fn(usize) -> usize) -> usize {
    (f as *const ()).expose_provenance()
}

/// The words of a function array in a mapped, relocated object.
pub(super) fn array_words(a: init::Array) -> &'static [u64] {
    let (Ok(addr), Ok(len)) = (usize::try_from(a.addr), usize::try_from(a.len)) else { return &[] };
    let Some(bytes) = len.checked_mul(core::mem::size_of::<u64>()) else { return &[] };
    if len == 0 || addr == 0 || !addr.is_multiple_of(core::mem::align_of::<u64>()) || bytes > isize::MAX.unsigned_abs() || addr.checked_add(bytes).is_none() {
        return &[];
    }
    // UNSAFE(slice): an object's DT_PREINIT_ARRAY, DT_INIT_ARRAY or DT_FINI_ARRAY, read only.
    #[allow(unsafe_code)]
    // SAFETY: `addr` is 8-byte aligned, `len * 8 <= isize::MAX` with no address wrap, and
    // `init::checked_hooks` / `init::hooks` verified the range lies inside a loaded `PT_LOAD`
    // segment of an object that stays mapped across the init/fini call; relocation already ran.
    unsafe {
        conv::words_at(addr, len)
    }
}

/// The objects' termination hooks in finalisation order: `[DT_FINI_ARRAY address, entries,
/// DT_FINI]` per object, written once before the program is entered, read by [`fini_all`].
static FINI_HOOKS: [[AtomicU64; 3]; INLINE] = [const { [const { AtomicU64::new(0) }; 3] }; INLINE];
static FINI_LEN: AtomicUsize = AtomicUsize::new(0);
/// Each [`FINI_HOOKS`] slot's start-time object (its index in [`START_OBJS`], the `dlopen` loader's
/// node index), for the exit order with the `dlopen`ed objects. Every index
/// is below [`INLINE`]: a larger start keeps its whole sequence in [`FINI_SPILL`] instead.
static FINI_IDX: [AtomicU8; INLINE] = [const { AtomicU8::new(0) }; INLINE];
/// The finalisation sequence of a start of more than [`INLINE`] objects: (object, hooks) per entry.
static FINI_SPILL: Kept<(usize, [u64; 3])> = Kept::new();
static FINI_DONE: AtomicBool = AtomicBool::new(false);

/// Run the initialisation functions after relocation (design §9, D-27.19): the program's
/// `DT_PREINIT_ARRAY`, then each other object's `DT_INIT` and `DT_INIT_ARRAY` in
/// [`init::init_order`], each called with `(argc, argv, envp)` from the initial stack at `sp`. The
/// program's own `DT_INIT`/`DT_INIT_ARRAY` are its C library's start (probe: the reference loader
/// runs neither). Records the finalisation order for [`fini_all`] and returns its address, the
/// termination function the program gets in `%rdx`. First of all, `early` (the C library's
/// `__niji_libc_early_init`, design §14, D-27.22) gets the initial stack, so every constructor,
/// `.preinit_array` included, sees an initialised C library.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn run_init(hooks: &[init::Hooks], edges: &[(usize, usize)], sp: usize, early: Option<u64>, rseq_size: usize) -> usize {
    let n = hooks.len();
    let mut order: Table<usize, INLINE> = Table::new(0);
    let mut work: Table<init::Walk, INLINE> = Table::new(init::Walk::default());
    if order.reserve(n).is_err() || work.reserve(n).is_err() {
        no_memory(b"ld.so");
    }
    let Ok(len) = init::init_order(n, edges, &mut order, &mut work) else {
        refuse(b"ld.so: cannot order the objects' initialisation\n")
    };
    drop(work);
    // The finalisation order is the initialisation order reversed (`init::fini_order`).
    let fini_order = order.get(..len).unwrap_or(&[]).iter().rev();
    let argc = stack_word(sp);
    let argv = sp.wrapping_add(8);
    let envp = argv.wrapping_add(usize::try_from(argc).unwrap_or(0).wrapping_add(1).wrapping_mul(8));
    for (slot, v) in START_ARGS.iter().zip([usize::try_from(argc).unwrap_or(0), argv, envp]) {
        slot.store(v, Relaxed);
    }
    let args = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let (a, b, c) = (i64::from_ne_bytes(argc.to_ne_bytes()), args(argv), args(envp));
    let call = |f: u64| {
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call3(usize::try_from(f).unwrap_or(0), a, b, c) };
    };
    if let Some(f) = early {
        let mut auxv = envp;
        while stack_word(auxv) != 0 {
            auxv = auxv.wrapping_add(8);
        }
        START_ARGS[3].store(auxv.wrapping_add(8), Relaxed);
        // The program's own DT_INIT and DT_INIT_ARRAY go to its C library's start (design §14,
        // D-27.24): `__libc_start_main` runs them after every shared object's initialisation.
        let prog = hooks.first().copied().unwrap_or_default();
        let w = |v: u64| usize::try_from(v).unwrap_or(0);
        let info = start::private::StartInfo {
            argc: usize::try_from(argc).unwrap_or(0),
            argv,
            envp,
            auxv: auxv.wrapping_add(8),
            stack_end: sp,
            init: w(prog.init),
            init_array: w(prog.init_array.addr),
            init_array_len: w(prog.init_array.len),
            rseq_size,
            tls_size: usize::try_from(THREAD_TLS_SIZE.load(Relaxed)).unwrap_or(0),
            tls_align: usize::try_from(THREAD_TLS_ALIGN.load(Relaxed)).unwrap_or(0),
            tls_init: fn_addr(thread_tls_init),
            tls_release: fn_addr(thread_tls_release),
            dlopen: dlopen::entry_address(),
            dlsym: dlopen::dlsym::entry_address(),
            dl_iterate: readers::iterate_address(),
            dl_find_object: readers::find_object_address(),
            dl_fork: dlopen::fork_address(),
            dlclose: dlopen::close_address(),
            dladdr: dlopen::dladdr::dladdr_address(),
            dlinfo: dlopen::dladdr::dlinfo_address(),
            dl_pin: dlopen::pin_address(),
            ctype_copies: super::image::ctype_copies_address(),
        };
        let at = core::ptr::from_ref(&info).expose_provenance();
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call3(usize::try_from(f).unwrap_or(0), args(at), 0, 0) };
    } else if EXEC_STACK.load(Relaxed) {
        // COMPAT-19 without libniji's C library: an accepted object asked for an executable stack
        // (set only on that branch). With it, `f` above does this itself (D-27.66).
        exec_stacks_at_start(envp);
    }
    if super::audit::active() {
        super::audit::preinit(0);
    }
    // Only the program's preinit array is non-empty (`init::hooks` drops a shared object's).
    for h in hooks {
        init::init_calls(0, array_words(h.preinit)).for_each(call);
    }
    for &i in order.get(..len).unwrap_or(&[]) {
        let Some(h) = hooks.get(i).filter(|_| i != 0) else { continue };
        init::init_calls(h.init, array_words(h.init_array)).for_each(call);
    }
    let fini_of = |i: usize| hooks.get(i).map_or([0; 3], |h| [h.fini_array.addr, h.fini_array.len, h.fini]);
    if len <= INLINE {
        for ((slot, x), &i) in FINI_HOOKS.iter().zip(&FINI_IDX).zip(fini_order) {
            x.store(u8::try_from(i).unwrap_or(0), Relaxed);
            for (w, v) in slot.iter().zip(fini_of(i)) {
                w.store(v, Relaxed);
            }
        }
    } else {
        let mut seq: Table<(usize, [u64; 3]), 0> = Table::new((0, [0; 3]));
        seq.reserve(len).unwrap_or_else(|_| no_memory(b"ld.so"));
        for (e, &i) in seq.iter_mut().zip(fini_order) {
            *e = (i, fini_of(i));
        }
        FINI_SPILL.keep(seq, len).unwrap_or_else(|_| no_memory(b"ld.so"));
    }
    FINI_LEN.store(len, Release);
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (fini_all as *const ()).expose_provenance()
}

/// The termination function passed to the program (`rtld_fini`): each object's `DT_FINI_ARRAY` in
/// reverse, then its `DT_FINI`. Without `dlopen`, the objects in [`init::fini_order`], the program
/// first; with it, the start-time and `dlopen`ed objects as one sequence ([`dlopen::fini_exit`]).
/// Runs once.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
extern "C" fn fini_all() {
    if FINI_DONE.swap(true, AcqRel) {
        return;
    }
    let len = FINI_LEN.load(Acquire);
    let inline: [(usize, [u64; 3]); INLINE] = core::array::from_fn(|k| {
        let words = FINI_HOOKS.get(k).map_or([0; 3], |s| [0, 1, 2].map(|j| s.get(j).map_or(0, |w| w.load(Relaxed))));
        (FINI_IDX.get(k).map_or(0, |x| usize::from(x.load(Relaxed))), words)
    });
    let spill = FINI_SPILL.get();
    let start = if spill.is_empty() { inline.get(..len.min(INLINE)).unwrap_or(&[]) } else { spill };
    if !dlopen::fini_exit(start) {
        for &(_, [addr, len, fini]) in start {
            for f in init::fini_calls(fini, array_words(init::Array { addr, len })) {
                let _ =
                    // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                    unsafe { crate::ffi::niji_machine_call0(usize::try_from(f).unwrap_or(0)) };
            }
        }
    }
    if super::audit::active() {
        super::audit::fini_all();
    }
}
