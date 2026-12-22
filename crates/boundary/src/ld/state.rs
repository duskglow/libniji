//! The loader's shared start-time state: the interpreter's own base, the table of start-time
//! objects `link` records for `dlopen` (DL-16a; inline, then spilled to a mapping), and the bounds
//! the parts share.

use core::sync::atomic::{AtomicU64, AtomicUsize};
use core::sync::atomic::Ordering::Relaxed;
use super::table::{Kept, INLINE};
use niji_ld::arch::{Arch, Native};

/// The run-time address of the interpreter's own ELF header (its load bias: `ld.so` is linked at 0),
/// stored once its image is relocated.
pub(super) static OWN_BASE: AtomicUsize = AtomicUsize::new(0);

/// What `dlopen` needs to see the start-time objects again (DL-16a, D-27.34; nothing is allocated at
/// start for up to [`INLINE`] objects): per object, in load order, its run-time program header table
/// address and count, its bias and its file's (`st_dev`, `st_ino`) (the program's: none, `u64::MAX`).
/// Read through [`start_obj`].
pub(super) static START_OBJS: [[AtomicU64; 5]; INLINE] = [const { [const { AtomicU64::new(0) }; 5] }; INLINE];
/// The same records for a start of more than [`INLINE`] objects (DL-STARTUP-OBJECTS), all of them.
pub(super) static START_SPILL: Kept<[u64; 5]> = Kept::new();

/// Start-time object `k`'s record ([`START_OBJS`]); zeros past the last.
pub(super) fn start_obj(k: usize) -> [u64; 5] {
    let spill = START_SPILL.get();
    if spill.is_empty() {
        START_OBJS.get(k).map_or([0; 5], |s| [0, 1, 2, 3, 4].map(|j| s.get(j).map_or(0, |w| w.load(Relaxed))))
    } else {
        spill.get(k).copied().unwrap_or([0; 5])
    }
}
/// Start-time objects recorded in [`START_OBJS`] (0: `link` did not run).
pub(super) static START_N: AtomicUsize = AtomicUsize::new(0);
/// Index of `ld.so` itself among them (`usize::MAX`: not among them).
pub(super) static START_INTERP: AtomicUsize = AtomicUsize::new(usize::MAX);
/// The page size.
pub(super) static START_PAGE: AtomicU64 = AtomicU64::new(0);
/// The program's `$ORIGIN` as the start looked it up (address and length in the start's path
/// store; length 0: not looked up, or unknown), and the path it was run by under `ld.so PROGRAM`
/// (0: started by the kernel), for `dlopen`'s own look-up (DL-RUNPATH, `link::program_origin`).
pub(super) static START_ORIGIN: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
pub(super) static START_RUN_PATH: AtomicUsize = AtomicUsize::new(0);
/// The program's `argc`, `argv`, `envp` and auxiliary vector as `run_init` found them on the initial
/// stack, for `dlopen` (its constructors' arguments, its search's environment). Recorded, never
/// re-read from the stack: after `ld.so PROGRAM` the start's words are rearranged (argv[0] dropped).
pub(super) static START_ARGS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

/// `ld.so --library-path PATH` (address and length + 1 of PATH; 0: not given) and `--inhibit-cache`
/// (1), kept by program mode for `dlopen`, whose search uses them as the start's did (probed), and
/// for [`cache_inhibited`]; then where `--preload`'s names lie (address and length; 0: not given),
/// for the preload diagnostic's source ([`preload_option`]).
static PROGRAM_OPTIONS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];

/// Keep program mode's `--library-path` and `--inhibit-cache` for `dlopen` ([`program_options`]).
pub(super) fn keep_program_options(library_path: Option<&'static [u8]>, inhibit_cache: bool) {
    let [at, len, inhibit, ..] = &PROGRAM_OPTIONS;
    if let Some(p) = library_path {
        at.store(p.as_ptr().expose_provenance(), Relaxed);
        len.store(p.len().wrapping_add(1), Relaxed);
    }
    inhibit.store(usize::from(inhibit_cache), Relaxed);
}

/// Program mode's `--library-path` (`Some` when given) and whether `--inhibit-cache` was given.
pub(super) fn program_options() -> (Option<&'static [u8]>, bool) {
    let [at, len, inhibit, ..] = &PROGRAM_OPTIONS;
    let n = len.load(Relaxed);
    let path = n.checked_sub(1).map(|n| {
        // UNSAFE(slice): the `--library-path` value, one of the loader's own arguments.
        #[allow(unsafe_code)]
        // SAFETY: `keep_program_options` stored a NUL-terminated argument string of the initial
        // stack and its length; the stack's strings live for the process's lifetime.
        unsafe {
            crate::conv::bytes_at(at.load(Relaxed), n)
        }
    });
    (path, inhibit.load(Relaxed) != 0)
}

/// `ld.so --inhibit-rpath LIST` (address and length + 1 of LIST; 0: not given), then the
/// `glibc-hwcaps` subdirectory list program mode built for `--glibc-hwcaps-prepend` / `-mask`
/// (address and count + 1 of its names; 0: neither given): kept for every search of the process.
static PROGRAM_SEARCH: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

/// Keep program mode's `--inhibit-rpath` value for [`inhibit_rpath`].
pub(super) fn keep_inhibit_rpath(list: &'static [u8]) {
    let [at, len, ..] = &PROGRAM_SEARCH;
    at.store(list.as_ptr().expose_provenance(), Relaxed);
    len.store(list.len().wrapping_add(1), Relaxed);
}

/// Program mode's `--inhibit-rpath` value, if it was given.
pub(super) fn inhibit_rpath() -> Option<&'static [u8]> {
    let [at, len, ..] = &PROGRAM_SEARCH;
    let n = len.load(Relaxed).checked_sub(1)?;
    // UNSAFE(slice): the `--inhibit-rpath` value, one of the loader's own arguments.
    #[allow(unsafe_code)]
    // SAFETY: `keep_inhibit_rpath` stored a `'static` slice's address and length (an argument
    // string of the initial stack, which lives for the process's lifetime).
    Some(unsafe { crate::conv::bytes_at(at.load(Relaxed), n) })
}

/// Keep the `glibc-hwcaps` subdirectory list program mode built ([`program_hwcaps`]).
pub(super) fn keep_program_hwcaps(list: &'static [&'static [u8]]) {
    let [_, _, at, len] = &PROGRAM_SEARCH;
    at.store(list.as_ptr().expose_provenance(), Relaxed);
    len.store(list.len().wrapping_add(1), Relaxed);
}

/// The `glibc-hwcaps` subdirectories program mode's options chose, if either was given: `dlopen`
/// searches them as the start did.
pub(super) fn program_hwcaps() -> Option<&'static [&'static [u8]]> {
    let [_, _, at, len] = &PROGRAM_SEARCH;
    let n = len.load(Relaxed).checked_sub(1)?;
    // UNSAFE(slice): the list `keep_program_hwcaps` kept.
    #[allow(unsafe_code)]
    // SAFETY: `keep_program_hwcaps` stored a `'static` slice's address and length; the slice lives in
    // a private mapping that is never unmapped or written again.
    Some(unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<&'static [u8]>(at.load(Relaxed)), n) })
}

/// Words the loader copies of the auxiliary vector (128 pairs, `AT_NULL` included).
pub(super) const AUXV_WORDS_MAX: usize = 256;
/// Words per program header.
pub(super) const PHDR_WORDS: usize = niji_rt::start::PHDR_WORDS;

/// Whether `ld.so --inhibit-cache` was given: no search reads the loader cache (`image::read_cache`).
pub(super) fn cache_inhibited() -> bool {
    let [_, _, inhibit, ..] = &PROGRAM_OPTIONS;
    inhibit.load(Relaxed) != 0
}

/// Keep where `ld.so --preload`'s names lie (`value`, inside the `LD_PRELOAD` value program mode
/// folds them into), for [`preload_option`].
pub(super) fn keep_preload_option(value: &'static [u8]) {
    let [.., at, len] = &PROGRAM_OPTIONS;
    at.store(value.as_ptr().expose_provenance(), Relaxed);
    len.store(value.len(), Relaxed);
}

/// Whether `name` lies in `ld.so --preload`'s value ([`keep_preload_option`]): a name of the
/// option, not of `LD_PRELOAD`. Only the preload diagnostic asks.
pub(super) fn in_preload_option(name: &[u8]) -> bool {
    let [.., at, len] = &PROGRAM_OPTIONS;
    let (at, len) = (at.load(Relaxed), len.load(Relaxed));
    let p = name.as_ptr().addr();
    len != 0 && p >= at && p.wrapping_sub(at) < len
}

/// Whether the CPU is Intel's ([`Arch::intel`], one query each call): the vendor function of
/// [`niji_ld::search::PlatformRef::Of`], so only a path that expands `$PLATFORM` (or `--list-diagnostics`)
/// asks, and program start does not (D-27.111).
pub(super) fn intel() -> bool {
    Native::intel(&crate::sys::CSys)
}

/// What the trust verdicts need, kept at start (D-X.254, M2): `AT_SECURE` (until known, the strict
/// answer), the real user ID admitted (`AT_UID` when it equals `AT_EUID`, else 0 = root only), the
/// address of the loader file's path (0: `/proc/self/exe`, the loader run as a command), the
/// environment's address (for `LD_DEBUG`, read only when a report is made) and the program's name.
static TRUST: [AtomicUsize; 5] = [AtomicUsize::new(1), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)];
const T_SECURE: usize = 0;
const T_UID: usize = 1;
const T_LOADER: usize = 2;
const T_ENVP: usize = 3;
const T_NAME: usize = 4;

/// The slot `i` of [`TRUST`] (always in range: the indices are the `T_*` constants).
fn slot(i: usize) -> &'static AtomicUsize {
    static NONE: AtomicUsize = AtomicUsize::new(0);
    TRUST.get(i).unwrap_or(&NONE)
}

/// Keep the process's trust facts (once, from the auxiliary vector, before any system file is read).
pub(super) fn keep_trust(secure: bool, real_uid: u32, envp: usize) {
    slot(T_SECURE).store(usize::from(secure), Relaxed);
    slot(T_UID).store(usize::try_from(real_uid).unwrap_or(0), Relaxed);
    slot(T_ENVP).store(envp, Relaxed);
}

/// Keep the address of the NUL-terminated `PT_INTERP` path of the program the kernel started.
pub(super) fn keep_loader_path(addr: usize) {
    slot(T_LOADER).store(addr, Relaxed);
}

/// Keep the address of the program's name (for reports).
pub(super) fn keep_program_name(addr: usize) {
    slot(T_NAME).store(addr, Relaxed);
}

/// `(secure, real user, loader path address, environment address, program name address)`.
pub(super) fn trust_facts() -> (bool, u32, usize, usize, usize) {
    (slot(T_SECURE).load(Relaxed) != 0, u32::try_from(slot(T_UID).load(Relaxed)).unwrap_or(0), slot(T_LOADER).load(Relaxed), slot(T_ENVP).load(Relaxed), slot(T_NAME).load(Relaxed))
}

/// Startup binding flags read once from the environment: bit 0 is `LD_BIND_NOW` (honored in secure
/// mode too), bit 1 is `LD_BIND_NOT` (ignored in secure mode).
static BIND_MODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
const BIND_NOW_BIT: u8 = 1;
const BIND_NOT_BIT: u8 = 2;

/// Record startup `LD_BIND_NOW` and `LD_BIND_NOT` flags once.
pub(super) fn keep_bind_mode(bind_now: bool, bind_not: bool) {
    let mode = (if bind_now { BIND_NOW_BIT } else { 0 }) | (if bind_not { BIND_NOT_BIT } else { 0 });
    BIND_MODE.store(mode, Relaxed);
}

/// Whether `LD_BIND_NOW` was set to a non-empty value at startup.
pub(super) fn bind_now() -> bool {
    BIND_MODE.load(Relaxed) & BIND_NOW_BIT != 0
}

/// Whether `LD_BIND_NOT` was set to a non-empty value at startup outside secure mode.
pub(super) fn bind_not() -> bool {
    BIND_MODE.load(Relaxed) & BIND_NOT_BIT != 0
}
