//! Threads: creation, the start and exit sequences, joining and detaching, and the thread list
//! (spec §22.1, §22.2, §22.6, §22.9; D-22.9, D-22.10). The decisions (layout, join and
//! cancellation states, keys) are `niji_rt::thread`'s; this module maps memory, starts the
//! thread through the C layer and keeps the process-wide lists.
//!
//! **Reclaiming a thread's mapping.** A mapping may be reused or unmapped only once the kernel
//! has cleared the thread's TID word (`CLONE_CHILD_CLEARTID`): until then the thread may still
//! be running on its stack. Exactly one party reclaims (the descriptor's token): the joiner;
//! for a detached thread, the thread itself as it exits (it queues the mapping on the dead
//! list, swept at the next creation); or a detacher that finds the thread already exited. A
//! *kept* thread ([`create_kept`]) is detached for the application, but its creator holds the
//! token and reclaims it ([`release_kept`]), so the creator can tell when the thread has left
//! its stack (a `SIGEV_THREAD` notification on a caller-supplied stack, `crate::stacks`).

#![allow(clippy::arithmetic_side_effects)] // offsets inside one mapping (Layout checked them)

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{
    CloneArgs, SigSet, Timespec, CLONE_CHILD_CLEARTID, CLONE_FILES, CLONE_FS, CLONE_PARENT_SETTID, CLONE_SETTLS, CLONE_SIGHAND, CLONE_SYSVSEM, CLONE_THREAD,
    CLONE_VM, MADV_NOHUGEPAGE, MAP_ANONYMOUS, MAP_NORESERVE, MAP_PRIVATE, MAP_STACK, PROT_EXEC, PROT_NONE, PROT_READ, PROT_WRITE, RLIMIT_STACK, RSEQ_SIG, SIG_SETMASK,
};
use niji_rt::futex::{self, Clock, Scope};
use niji_rt::sync::RawMutex;
use niji_rt::thread::{
    self as rt, KeyTable, Layout, Specific, Thread, DESC_ADOPTED, DESC_C11, DESC_CREATED, DESC_EXITED, DESC_POLICY_KNOWN,
    DESC_PRIO_KNOWN, DESC_RSEQ, DESC_SCHED_EXPLICIT, DESC_USER_STACK, JOINABLE, KEY_AREA, PAGE, SLOTS, SLOT_AREA, SLOT_SIZE,
};
use niji_rt::tls::{TlsImage, FLAG_OWN};

use crate::sys::CSys;
use crate::{conv, ffi, fork, raw, tb};

/// The process-wide key table (§22.6).
pub(crate) static KEYS: KeyTable = KeyTable::new();

/// `__libc_single_threaded` (§22.1): non-zero until the first thread is created (P5).
use crate::data::__libc_single_threaded as SINGLE_THREADED;

niji_kernel::phase! { startup(thread), zeroed;
    pub(crate) static LIST: RawMutex = RawMutex::new();
}
niji_kernel::phase! { startup(thread), zeroed;
    /// The newest listed descriptor (linked through `next`/`prev`).
    pub(crate) static HEAD: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { startup(thread), zeroed;
    /// Threads running. In a process libniji started the initial thread counts, and the last one to
    /// exit ends the process with status 0 (§22.1).
    pub(crate) static LIVE: AtomicUsize = AtomicUsize::new(0);
}
/// Whether the runtime started this process: a byte the cancellation-point entries read too
/// (machine/points.S, D-X.58).
use crate::ffi::niji_machine_owned as OWNED;
niji_kernel::phase! { startup(thread), zeroed;
    /// [`OWNED`] as Rust reads it ([`owned_mask`]): a crate-private word, all ones when the runtime
    /// started the process, else 0. A hot path ANDs it into the `%fs` word it loads anyway, so the
    /// gate costs no instruction there (the AND sets the flags its zero test used); the assembler's
    /// symbol would cost a GOT load first. Both are stored together in `init_initial`, the only
    /// writer, before any other thread exists; a fork child inherits both.
    static OWNED_HERE: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { startup(thread), zeroed;
    /// Thread creation is unavailable (a dynamically linked program under another `ld.so`,
    /// D-22.10).
    static FORBIDDEN: AtomicBool = AtomicBool::new(false);
}
niji_kernel::phase! { startup(thread), zeroed;
    /// libniji owns the threads' rseq registration (D-22.7).
    pub(crate) static RSEQ_OWNED: AtomicBool = AtomicBool::new(false);
}
niji_kernel::phase! { startup(thread), zeroed;
    /// Set by [`set_loader_rseq`]: the loader registered the initial thread's rseq area.
    static LOADER_RSEQ: AtomicBool = AtomicBool::new(false);
}
niji_kernel::phase! { startup(thread), zeroed;
    /// The thread pointer of the initial thread whose rseq area libniji's loader registered (0: none;
    /// D-3.21).
    static LOADER_RSEQ_TP: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { startup(thread), zeroed;
    /// The executable's TLS segment: address, file size, memory size, alignment (all 0: none).
    pub(crate) static TLS_IMAGE: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
}
niji_kernel::phase! { startup(thread), zeroed;
    /// Process-wide defaults (`pthread_setattr_default_np`): 0 means "not decided yet".
    pub(crate) static DEFAULT_STACK: AtomicUsize = AtomicUsize::new(0);
}
/// The default guard size.
pub(crate) static DEFAULT_GUARD: AtomicUsize = AtomicUsize::new(PAGE);

niji_kernel::phase! { startup(fork), zeroed;
    pub(crate) static RECYCLE: RawMutex = RawMutex::new();
}
/// Mappings kept for reuse (descriptor addresses, linked through `next`), and their bytes.
// MEMO(stack size, guard under RECYCLE): freelist of reusable thread stack mappings (D-22.9).
static CACHE: AtomicUsize = AtomicUsize::new(0);
// MEMO(CACHE entries under RECYCLE): total bytes held in the thread stack reuse list (D-22.9).
static CACHE_BYTES: AtomicUsize = AtomicUsize::new(0);
/// Exited detached threads whose TID word may not be clear yet.
static DEAD: AtomicUsize = AtomicUsize::new(0);
/// The stack cache's limit (glibc's figure, D-22.9).
const CACHE_MAX: usize = 40 << 20;
/// The top of a cached stack that keeps its pages: the next thread on the mapping touches it at
/// once, so giving it back would cost a fault per create (D-22.9).
const STACK_KEEP: usize = PAGE;

const CLONE_FLAGS: u64 =
    CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND | CLONE_THREAD | CLONE_SYSVSEM | CLONE_SETTLS | CLONE_PARENT_SETTID | CLONE_CHILD_CLEARTID;

pub use niji_rt::thread::Attr;

// ------------------------------------------------------------------------------ process state

/// Record the executable's TLS segment (the products' startup).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn set_tls_image(img: Option<TlsImage>) {
    let w = img.map_or([0; 4], |t| [t.addr, t.filesz, t.memsz, t.align]);
    for (slot, v) in TLS_IMAGE.iter().zip(w) {
        slot.store(v, Release);
    }
}

/// The TLS block a new thread gets (`None`: none). Its size is read first: a program without TLS
/// reads one word. Address 0 is the area of libniji's `ld.so` ([`set_loader_tls`]).
fn tls_image() -> Option<TlsImage> {
    let word = |i: usize| TLS_IMAGE.get(i).map_or(0, |a| a.load(Acquire));
    let memsz = word(2);
    if memsz == 0 {
        return None;
    }
    Some(TlsImage { addr: word(0), filesz: word(1), memsz, align: word(3) })
}

/// libniji's `ld.so` owns the modules' TLS (design §7): its `tls_init` and
/// `tls_release` (`StartInfo`); 0 otherwise. The area itself is [`TLS_IMAGE`] with address 0.
static LOADER_INIT: AtomicUsize = AtomicUsize::new(0);
static LOADER_RELEASE: AtomicUsize = AtomicUsize::new(0);

/// The loader's per-thread TLS interface (`__niji_libc_early_init`): the bytes a new thread's
/// static area needs below its thread pointer, their alignment and the two hooks. Kept only when
/// usable: an area size, an alignment that is a power of two no larger than a page (a mapping's
/// base is only page-aligned), and both hooks; otherwise nothing is kept and threads stay refused.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn set_loader_tls(size: usize, align: usize, init: usize, release: usize) {
    if size == 0 || !align.is_power_of_two() || align > PAGE || init == 0 || release == 0 {
        return;
    }
    set_tls_image(Some(TlsImage { addr: 0, filesz: 0, memsz: size, align }));
    LOADER_RELEASE.store(release, Release);
    LOADER_INIT.store(init, Release);
}

/// Whether libniji's `ld.so` gave its per-thread TLS interface, so threads can be created.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn loader_tls_ready() -> bool {
    LOADER_INIT.load(Acquire) != 0
}

/// A dynamically linked program under another `ld.so`: no thread creation (D-22.10).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn forbid() {
    FORBIDDEN.store(true, Release);
}

/// Thread creations refused by [`forbid`] (`selftest` only: a test waits for them).
#[cfg(feature = "selftest")]
static REFUSED: AtomicUsize = AtomicUsize::new(0);

/// While set, a creation [`forbid`] refuses waits, after counting the refusal, until it is
/// cleared (`selftest` only): a test can then act while the creating thread is inside the
/// refused attempt (for a timer's helper: with the expiry read and the lock held).
#[cfg(feature = "selftest")]
static HOLD: AtomicBool = AtomicBool::new(false);

/// Hold refused creations ([`HOLD`]) or let them return (`selftest` only).
#[cfg(feature = "selftest")]
pub(crate) fn hold_refusals(on: bool) {
    HOLD.store(on, Release);
}

/// Thread creation works again after [`forbid`] (`selftest` only: an injected, temporary
/// failure to create a thread).
#[cfg(feature = "selftest")]
pub(crate) fn allow() {
    FORBIDDEN.store(false, Release);
}

/// The thread creations [`forbid`] has refused so far (`selftest` only).
#[cfg(feature = "selftest")]
pub(crate) fn refused() -> usize {
    REFUSED.load(Acquire)
}

/// Whether [`forbid`] has been called in this process.
#[cfg_attr(not(feature = "selftest"), allow(dead_code))]
pub(crate) fn forbidden() -> bool {
    FORBIDDEN.load(Acquire)
}

/// The default stack size (§22.2, D-22.9): the `RLIMIT_STACK` soft limit the start code read
/// ([`read_at_start`]), or the one `pthread_setattr_default_np` set. Only in a process libniji's
/// start code did not start is it read here, on first use.
pub(crate) fn default_stack() -> usize {
    match DEFAULT_STACK.load(Acquire) {
        0 => ask_default_stack(),
        v => v,
    }
}

/// `RLIMIT_STACK` (one `prlimit64`) as the default stack size, kept.
fn ask_default_stack() -> usize {
    let v = rt::default_stack(CSys.prlimit(0, RLIMIT_STACK, None).ok().map(|r| r.cur));
    DEFAULT_STACK.store(v, Release);
    v
}

/// At process start (`crate::runtime`), before any code of the program runs and so before it can
/// install a seccomp filter: the default stack size from `RLIMIT_STACK` (D-22.31). After start-up,
/// `pthread_create` and the attribute calls make no rlimit call, and a later `setrlimit` leaves
/// the default for new threads as it was.
pub(crate) fn read_at_start() {
    ask_default_stack();
}

/// The initial thread of a process libniji started: its descriptor, the thread list, the
/// robust list and the rseq area (the products' startup). Inlined into both instances of
/// `runtime::start` (D-27.10: the non-PIE start costs what it did before the static-PIE one).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
#[inline(always)]
pub(crate) fn init_initial(static_program: bool) {
    conv::with_scope(|scope| {
        let d = if static_program {
            // The area startup mapped holds the descriptor and keys after the block (zeroed).
            let tp = tb::tp();
            let daddr = tp + niji_rt::tls::BLOCK_SIZE;
            let d = tb::desc_at(scope, daddr);
            d.init_robust(addr_of(&d.robust));
            d.keys.store(daddr + rt::DESC_SIZE, Relaxed);
            d.slots.store(daddr + rt::DESC_SIZE + KEY_AREA, Relaxed);
            d.tp.store(tp, Relaxed);
            tb::current_in(scope).thread.store(daddr, Release);
            d
        } else {
            // libniji's `ld.so` ran the program's `.preinit_array` and every shared object's
            // initialisation before this, in a process not yet the runtime's: the words they gave
            // this thread are in its registry entry. They move to its own block first (D-22.20).
            carry_initial_words();
            let b = tb::current_in(scope);
            let d = match b.thread.load(Acquire) {
                0 => {
                    let Ok(d) = adopt_into(scope, b) else { return };
                    d
                }
                a => tb::desc_at(scope, a),
            };
            d.flags.fetch_and(!DESC_ADOPTED, AcqRel);
            if LOADER_RSEQ.load(Acquire) {
                // libniji's loader registered this thread's area at tp + RSEQ_OFFSET (D-3.21).
                LOADER_RSEQ_TP.store(tb::tp(), Release);
            }
            d
        };
        // Joinable like any other (§22.1); its mapping is not the runtime's (no base), and the TID
        // word startup gave `set_tid_address` wakes its joiners.
        d.flags.fetch_or(DESC_CREATED, AcqRel);
        d.tp.store(tb::tp(), Relaxed);
        OWNED.store(true, Release);
        OWNED_HERE.store(usize::MAX, Release);
        // D-X.60: the heap's C entries take their plain paths (no further test of whose block), and
        // so do the library's own allocations unless they are routed.
        crate::heap::DEBUG.clear_foreign();
        crate::heap::open_own_fast();
        // The thread mode starts alone here, where the runtime takes the initial thread (it then
        // creates every thread), unless one was created already (D-22.38).
        niji_rt::thread::mode::start();
        LIVE.store(1, Release);
        register_kernel_areas(d, RSEQ_OWNED.load(Acquire));
        list_insert(d);
    });
}

/// A dynamically linked program under libniji's `ld.so`, which registered the initial thread's rseq
/// area: the threads created here register theirs (D-27.26).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn set_loader_rseq(on: bool) {
    LOADER_RSEQ.store(on, Release);
}

fn register_kernel_areas(d: &Thread, rseq: bool) {
    let _ = raw::set_robust_list(addr_of(&d.robust), 24);
    if rseq && raw::rseq(addr_of(&d.rseq), 0, RSEQ_SIG).is_ok() {
        d.flags.fetch_or(DESC_RSEQ, AcqRel);
        // Published once registration works (§22.9); 0 means "none" to applications.
        crate::data::__rseq_offset.store(isize::try_from(niji_rt::tls::RSEQ_OFFSET).unwrap_or(0), Release);
        crate::data::__rseq_size.store(niji_rt::thread::RSEQ_SIZE, Release);
    }
}

/// The calling thread's rseq area when libniji registered it (D-3.21), bounded to `scope`.
pub(crate) fn own_rseq<'a>(scope: &'a conv::Scope<'_>) -> Option<&'a niji_kernel::uapi::Rseq> {
    if let Some(d) = current(scope)
        && d.flags.load(Acquire) & DESC_RSEQ != 0 {
            return Some(&d.rseq);
        }
    let tp = tb::tp();
    (tp != 0 && LOADER_RSEQ_TP.load(Acquire) == tp).then(|| tb::rseq_at(scope, tp.wrapping_add(niji_rt::tls::RSEQ_OFFSET)))
}

/// Run `f` with the calling thread's registered rseq area, if libniji owns it.
#[inline(always)]
pub(crate) fn with_own_rseq<R>(f: impl FnOnce(&niji_kernel::uapi::Rseq) -> R) -> Option<R> {
    conv::with_scope(|scope| own_rseq(scope).map(f))
}

fn addr_of<T>(r: &T) -> usize {
    core::ptr::from_ref(r).expose_provenance()
}

// ------------------------------------------------------------------------------ descriptors

/// Called when a program is about to start a task that shares our memory and runs beside the
/// caller (`clone(3)` with `CLONE_VM`, not suspended by `CLONE_VFORK`): from here on the mutex
/// fast paths use atomics, for good. Called before the system call (a failed clone leaves the
/// byte cleared, which only costs speed). `__libc_single_threaded` stays as it is (the
/// probes show glibc leaves it set there).
pub(crate) fn leave_lock_alone() {
    niji_rt::thread::mode::leave();
}

/// Whether the runtime started this process (so every thread it runs library code in is
/// listed: the initial thread at startup, every other at creation).
///
/// One `cmpq $0, X(%rip)` on a gated path ([`owned_mask`]).
#[inline(always)]
pub(crate) fn owned() -> bool {
    owned_mask() != 0
}

/// All ones when the runtime started this process, else 0. A word libniji keeps in the calling
/// thread's block is read as `tb::read::<F>() & owned_mask()`: one `and` with a memory operand
/// in place of the `test` the word's zero check already costs, so the hot path pays nothing for
/// the gate, and in a process another library started the value is 0 whatever the block holds
/// (never used as a pointer or a decision), which sends the caller to its slow path (D-X.58).
/// A plain read, not an atomic load, so the compiler folds it into that `and` (or a `cmpq`).
#[inline(always)]
pub(crate) fn owned_mask() -> usize {
    // UNSAFE(process-flag): the write-once ownership word, read without an atomic.
    #[allow(unsafe_code)]
    // UNSAFE(process-flag) SAFETY: `init_initial` is the only writer of `OWNED_HERE`, and it
    // stores the word once, on the initial thread, before the runtime or the program creates any
    // other thread; every thread made later starts after that store (thread creation orders it),
    // and a fork child copies the settled word. So no store can run concurrently with this read
    // (no data race), and the pointer is a static's, always valid and aligned for a `usize`.
    unsafe {
        *OWNED_HERE.as_ptr()
    }
}

// ------------------------------------------------------------------------------ whose block (D-X.58)
//
// The words at 0x9c-0x187 of a thread block (flags, descriptor, locale, ctype words, lconv,
// h_errno, resolver state, view, cache line) are libniji's only in a block the runtime made. A
// block another C library's loader made (a test process's threads, a program under another
// `ld.so`, D-22.10) uses those offsets for its own data, so nothing there is read as a pointer or
// a decision, and nothing is written there. The test is [`owned`], a process-level fact: when the
// runtime started the process every thread that runs library code has a block it made (it
// creates every thread). It is never a word in the block: a foreign block's bit 0 of 0x9c (the
// old `FLAG_OWN` test) is the other library's data. Elsewhere [`words`] gives the calling thread
// a block-shaped area of its own: an entry in a registry keyed by thread pointer and kernel TID,
// or the thread's own block when `create` made it (`claim_own`, from `entry` to `finish`).

/// Registry entries per chunk.
const SHADOWS: usize = 64;

/// A registry entry: one thread's words outside its block.
#[repr(C, align(64))]
pub(crate) struct Shadow {
    /// The thread pointer of the entry's thread; 0 while free. Never cleared once claimed (the
    /// probe sequences stay valid); only the thread running at this pointer writes the rest.
    key: AtomicUsize,
    /// The kernel TID of the thread the words belong to: another TID at the same pointer is a
    /// new thread on a reused block, which starts with empty words.
    tid: AtomicU32,
    /// Set while the thread at `key` is one `create` made (its own block holds its words).
    own: AtomicBool,
    /// The words of a thread whose block is not the runtime's.
    block: niji_rt::tls::ThreadBlock,
}

/// A chunk of the registry (an anonymous mapping, zero-filled), linked through `next`.
#[repr(C, align(64))]
pub(crate) struct ShadowChunk {
    next: AtomicUsize,
    slots: [Shadow; SHADOWS],
}

/// The registry's first chunk (0 until a foreign thread first needs one).
static SHADOW_HEAD: AtomicUsize = AtomicUsize::new(0);

/// The words every foreign thread shares when no chunk can be mapped (`ENOMEM`): all atomics,
/// so sharing them is sound; per-thread state is then the process's.
#[repr(C, align(64))]
pub(crate) struct Spare(pub(crate) [AtomicUsize; niji_rt::tls::BLOCK_SIZE / 8]);
static SPARE: Spare = Spare([const { AtomicUsize::new(0) }; niji_rt::tls::BLOCK_SIZE / 8]);

/// The block holding the calling thread's words at 0x9c-0x187, bounded to `scope`: its own block
/// in a process the runtime started (one test of a private byte), else [`foreign_words`].
#[inline]
pub(crate) fn words<'a>(scope: &'a conv::Scope<'_>) -> &'a niji_rt::tls::ThreadBlock {
    if owned() { tb::current_in(scope) } else { foreign_words(scope) }
}

/// Run `f` with the block holding the calling thread's words.
#[inline(always)]
pub(crate) fn with_words<R>(f: impl FnOnce(&niji_rt::tls::ThreadBlock) -> R) -> R {
    conv::with_scope(|scope| f(words(scope)))
}

/// [`words`] in a process the runtime did not start, bounded to `scope`.
#[cold]
#[inline(never)]
pub(crate) fn foreign_words<'a>(scope: &'a conv::Scope<'_>) -> &'a niji_rt::tls::ThreadBlock {
    let tid = u32::try_from(CSys.gettid()).unwrap_or(0);
    let Some(s) = shadow_entry(tb::tp()) else { return tb::spare_at(&SPARE) };
    if s.tid.load(Acquire) != tid {
        if i32::try_from(tid).unwrap_or(0) != CSys.getpid() {
            s.own.store(false, Release);
            clear_words(&s.block);
        }
        s.tid.store(tid, Release);
    }
    if s.own.load(Acquire) { tb::current_in(scope) } else { &s.block }
}

/// Run `f` with the calling thread's foreign words block.
#[inline(always)]
pub(crate) fn with_foreign_words<R>(f: impl FnOnce(&niji_rt::tls::ThreadBlock) -> R) -> R {
    conv::with_scope(|scope| f(foreign_words(scope)))
}

/// Whether `b` is the shared [`SPARE`] words (whose resolver state is never freed).
pub(crate) fn is_spare(b: &niji_rt::tls::ThreadBlock) -> bool {
    addr_of(b) == addr_of(&SPARE)
}

/// D-X.60: `__errno_location` in a process the runtime did not start: the thread's registry
/// word (0x80 of a block another library made is that library's).
#[cold]
#[inline(never)]
pub(crate) fn foreign_errno() -> *mut core::ffi::c_int {
    with_foreign_words(|b| b.errno.as_ptr())
}

/// D-X.60: the heap's cache word of the calling thread, bounded to `scope`.
#[inline(never)]
pub(crate) fn heap_cache_slot<'a>(scope: &'a conv::Scope<'_>) -> Option<&'a AtomicUsize> {
    if owned() { Some(&tb::current_in(scope).heap_cache) } else { foreign_heap_cache_slot(scope) }
}

/// [`heap_cache_slot`] scoped to [`crate::heap::KernelPages`] (`Pages::cache_slot`).
#[inline(never)]
pub(crate) fn heap_cache_slot_for_pages<'a>(pages: &'a crate::heap::KernelPages<'_>) -> Option<&'a AtomicUsize> {
    if owned() { Some(&tb::current_for_pages(pages).heap_cache) } else { foreign_heap_cache_slot_for_pages(pages) }
}

/// D-X.60: [`heap_cache_slot`]'s value (0: none), the cache word as the heap's general paths read it.
#[inline(never)]
pub(crate) fn heap_cache_word() -> usize {
    if owned() { tb::read::<tb::HeapCache>() } else { foreign_heap_cache() }
}

/// [`heap_cache_slot`] in a process the runtime did not start, bounded to `scope`.
#[cold]
#[inline(never)]
fn foreign_heap_cache_slot<'a>(scope: &'a conv::Scope<'_>) -> Option<&'a AtomicUsize> {
    let s = shadow_entry(tb::tp())?;
    Some(if s.own.load(Acquire) { &tb::current_in(scope).heap_cache } else { &s.block.heap_cache })
}

/// [`heap_cache_slot_for_pages`] in a process the runtime did not start.
#[cold]
#[inline(never)]
fn foreign_heap_cache_slot_for_pages<'a>(pages: &'a crate::heap::KernelPages<'_>) -> Option<&'a AtomicUsize> {
    let s = shadow_entry(tb::tp())?;
    Some(if s.own.load(Acquire) { &tb::current_for_pages(pages).heap_cache } else { &s.block.heap_cache })
}

/// [`heap_cache_slot`]'s value (0: none) in a process the runtime did not start.
#[cold]
#[inline(never)]
pub(crate) fn foreign_heap_cache() -> usize {
    conv::with_scope(|scope| foreign_heap_cache_slot(scope).map_or(0, |s| s.load(Relaxed)))
}

/// Empty words (a new thread's). The heap cache word is kept: the cache of the block's dead
/// thread passes to the new one (it has one owner at a time, and is not lost); its `errno`,
/// destructor list (never run on another thread) and node hint start empty. Every other word at
/// 0x80-0x187 is cleared, `wclass` with `view` (D-X.203): neither is stored for a foreign thread
/// today ([`crate::locale`]'s writer stores them only in a process the runtime started), but
/// [`carry_initial_words`] moves each non-zero word into the initial thread's block, where the
/// class tests read `wclass` with no further check.
fn clear_words(b: &niji_rt::tls::ThreadBlock) {
    let words = [&b.thread, &b.locale, &b.ctype_b, &b.ctype_toupper, &b.ctype_tolower, &b.res, &b.view, &b.wclass, &b.tls_dtors];
    for w in words.into_iter().chain(&b.lconv).chain(&b.cache) {
        w.store(0, Relaxed);
    }
    b.flags.store(0, Relaxed);
    b.h_errno.store(0, Relaxed);
    b.errno.store(0, Relaxed);
    b.node.store(0, Relaxed);
}

/// `selftest` only: while set, [`shadow_entry`] answers as when no chunk can be mapped,
/// so the calling thread gets [`SPARE`]; a test sets it in a forked child only.
#[cfg(feature = "selftest")]
static NO_ROOM: AtomicBool = AtomicBool::new(false);

/// Set or clear [`NO_ROOM`] (`selftest` only).
#[cfg(feature = "selftest")]
pub(crate) fn starve_registry(on: bool) {
    NO_ROOM.store(on, Release);
}

/// A hash of a thread pointer: a chunk index to start probing at.
fn shadow_hash(tp: usize) -> usize {
    ((tp >> 12) ^ (tp >> 21)) % SHADOWS
}

/// The registry entry of the thread at `tp` (the caller's), claimed if it has none; `None` when
/// no chunk can be mapped. Linear probing in each chunk, the next chunk only once one is full.
fn shadow_entry(tp: usize) -> Option<&'static Shadow> {
    #[cfg(feature = "selftest")]
    if NO_ROOM.load(Acquire) {
        return None;
    }
    let start = shadow_hash(tp);
    let mut link = &SHADOW_HEAD;
    loop {
        let mut c = link.load(Acquire);
        if c == 0 {
            let len = size_of::<ShadowChunk>().next_multiple_of(PAGE);
            let m = raw::mmap(0, len, prot_rw(), i32::try_from(MAP_PRIVATE | MAP_ANONYMOUS).unwrap_or(0), -1, 0).ok()?;
            c = match link.compare_exchange(0, m, AcqRel, Acquire) {
                Ok(_) => m,
                Err(other) => {
                    let _ = raw::munmap(m, len);
                    other
                }
            };
        }
        let chunk = tb::shadow_chunk_at(c);
        for k in 0..SHADOWS {
            let s = chunk.slots.get((start + k) % SHADOWS)?;
            match s.key.load(Acquire) {
                key if key == tp => return Some(s),
                0 => match s.key.compare_exchange(0, tp, AcqRel, Acquire) {
                    Ok(_) => return Some(s),
                    Err(key) if key == tp => return Some(s),
                    Err(_) => {}
                },
                _ => {}
            }
        }
        link = &chunk.next;
    }
}

/// The initial thread's words, from its registry entry into its own block, before the runtime
/// takes the process (`init_initial` under libniji's `ld.so`, D-22.20). A `.preinit_array`
/// function or a shared object's initialisation ran before then and kept the thread's words in
/// the registry (`errno`, the descriptor with its keys and values, the `uselocale` choice and its
/// views, the C++ `thread_local` destructor list, the heap cache, ...): `main` and the thread's
/// exit see them as they left them, and a sanitizer runtime finds the thread record it stored
/// with `pthread_setspecific` from `.preinit_array`. Each non-zero word moves (the entry's copy
/// becomes 0); a word the entry never set keeps the block's value (the loader's `flags`). Words
/// the library keeps in the block in every process (`dlerror`) were never in the entry. Cold: no
/// registry exists unless something used it before `main` (no chunk mapped: nothing to look up).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
#[cold]
#[inline(never)]
fn carry_initial_words() {
    let mut c = SHADOW_HEAD.load(Acquire);
    let tp = tb::tp();
    let s = loop {
        if c == 0 {
            return;
        }
        let chunk = tb::shadow_chunk_at(c);
        if let Some(s) = chunk.slots.iter().find(|s| s.key.load(Acquire) == tp) {
            break s;
        }
        c = chunk.next.load(Acquire);
    };
    tb::with_current(|to| {
        let from = &s.block;
        let move_word = |f: &AtomicUsize, t: &AtomicUsize| match f.swap(0, AcqRel) {
            0 => {}
            v => t.store(v, Release),
        };
        fn block_words(b: &niji_rt::tls::ThreadBlock) -> impl Iterator<Item = &AtomicUsize> {
            [&b.tls_dtors, &b.heap_cache, &b.thread, &b.locale, &b.ctype_b, &b.ctype_toupper, &b.ctype_tolower, &b.res, &b.view, &b.wclass]
                .into_iter()
                .chain(&b.lconv)
                .chain(&b.cache)
        }
        block_words(from).zip(block_words(to)).for_each(|(f, t)| move_word(f, t));
        for (f, t) in [(&from.errno, &to.errno), (&from.h_errno, &to.h_errno)] {
            match f.swap(0, AcqRel) {
                0 => {}
                v => t.store(v, Release),
            }
        }
        match from.node.swap(0, AcqRel) {
            0 => {}
            v => to.node.store(v, Release),
        }
    });
}

/// In a process the runtime did not start: the calling thread, which `create` made, keeps its
/// words in its own block until [`release_own`] (the start of `entry`).
fn claim_own() {
    if owned() {
        return;
    }
    let tid = u32::try_from(CSys.gettid()).unwrap_or(0);
    if let Some(s) = shadow_entry(tb::tp()) {
        s.own.store(false, Release);
        s.tid.store(tid, Release);
        s.own.store(true, Release);
    }
}

/// [`claim_own`]'s end, before the thread's last instructions (its block may be unmapped or
/// reused afterwards, by another library too).
fn release_own() {
    if owned() {
        return;
    }
    if let Some(s) = shadow_entry(tb::tp()) {
        s.own.store(false, Release);
        s.tid.store(0, Release);
    }
}

/// The calling thread's descriptor, if it has one, bounded to `scope`.
pub(crate) fn current<'a>(scope: &'a conv::Scope<'_>) -> Option<&'a Thread> {
    match words(scope).thread.load(Acquire) {
        0 => None,
        a => Some(tb::desc_at(scope, a)),
    }
}

/// Run `f` with the calling thread's descriptor, if it has one.
#[inline(always)]
pub(crate) fn with_current_desc<R>(f: impl FnOnce(&Thread) -> R) -> Option<R> {
    conv::with_scope(|scope| current(scope).map(f))
}

/// The calling thread's descriptor, made on first need for a thread the runtime did not
/// create (D-22.10), bounded to `scope`.
pub(crate) fn desc<'a>(scope: &'a conv::Scope<'_>) -> KResult<&'a Thread> {
    match current(scope) {
        Some(d) => Ok(d),
        None => adopt(scope),
    }
}

/// Run `f` with the calling thread's descriptor (adopting the thread on first need).
#[inline(always)]
pub(crate) fn with_desc<R>(f: impl FnOnce(&Thread) -> R) -> KResult<R> {
    conv::with_scope(|scope| Ok(f(desc(scope)?)))
}

/// The calling thread's descriptor, scoped to [`crate::sync::ThreadCtx`] (`Ctx::robust`).
pub(crate) fn desc_for_sync<'a>(ctx: &'a crate::sync::ThreadCtx<'_>) -> KResult<&'a Thread> {
    let a = conv::with_scope(|scope| Ok(addr_of(desc(scope)?)))?;
    Ok(tb::desc_for_sync(ctx, a))
}

fn adopt<'a>(scope: &'a conv::Scope<'_>) -> KResult<&'a Thread> {
    adopt_into(scope, words(scope))
}

/// [`adopt`] with the words `b` as the thread's: a descriptor of its own, stored in `b`.
fn adopt_into<'a>(scope: &'a conv::Scope<'_>, b: &niji_rt::tls::ThreadBlock) -> KResult<&'a Thread> {
    let len = (rt::DESC_SIZE + KEY_AREA + SLOT_AREA).next_multiple_of(PAGE);
    let base = map_thread(len, 0)?;
    let d = tb::desc_at(scope, base);
    d.init_robust(base);
    d.flags.store(DESC_ADOPTED, Release);
    d.keys.store(base + rt::DESC_SIZE, Relaxed);
    d.slots.store(base + rt::DESC_SIZE + KEY_AREA, Relaxed);
    d.tp.store(tb::tp(), Relaxed);
    b.thread.store(base, Release);
    Ok(d)
}

fn result_slot_in<'a>(scope: &'a conv::Scope<'_>, i: usize) -> Option<&'a niji_legacy::result_slots::Buf<SLOT_SIZE>> {
    if i >= SLOTS {
        return None;
    }
    desc(scope).ok().and_then(|d| match d.slots.load(Acquire) {
        0 => None,
        a => Some(tb::slot_at(scope, a + i * SLOT_SIZE)),
    })
}

/// Run `f` with the calling thread's result slot `i` (`None` if no descriptor can be made).
#[inline(always)]
pub(crate) fn with_result_slot<R>(i: usize, f: impl FnOnce(Option<&niji_legacy::result_slots::Buf<SLOT_SIZE>>) -> R) -> R {
    conv::with_scope(|scope| f(result_slot_in(scope, i)))
}

fn result_area_in<'a, const N: usize>(scope: &'a conv::Scope<'_>, i: usize) -> Option<&'a niji_legacy::result_slots::Buf<N>> {
    i.checked_mul(SLOT_SIZE).and_then(|o| o.checked_add(N)).filter(|&end| end <= SLOT_AREA).and_then(|_| {
        match desc(scope).ok()?.slots.load(Acquire) {
            0 => None,
            a => Some(tb::area_at::<N>(scope, a + i * SLOT_SIZE)),
        }
    })
}

/// Run `f` with the calling thread's result slots from `i` on, as one buffer of `N` bytes.
#[inline(always)]
pub(crate) fn with_result_area<const N: usize, R>(i: usize, f: impl FnOnce(Option<&niji_legacy::result_slots::Buf<N>>) -> R) -> R {
    conv::with_scope(|scope| f(result_area_in::<N>(scope, i)))
}

/// The address of the calling thread's `SLOT_RECORDS` slot (`None` if no descriptor can be made).
pub(crate) fn records_slot_addr() -> Option<usize> {
    const { assert!(rt::SLOT_RECORDS * SLOT_SIZE + size_of::<tb::RecordsSlot>() <= SLOT_AREA) };
    conv::with_scope(|scope| {
        let a = desc(scope).ok()?.slots.load(Acquire);
        (a != 0).then_some(a + rt::SLOT_RECORDS * SLOT_SIZE)
    })
}

fn prot_rw() -> i32 {
    i32::try_from(PROT_READ | PROT_WRITE).unwrap_or(3)
}

fn map_flags() -> i32 {
    i32::try_from(MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | MAP_STACK).unwrap_or(0)
}

/// Whether thread mappings are marked `MADV_NOHUGEPAGE` (D-22.9): 0 until decided, then 1
/// (yes, a kernel before 6.7) or 2 (no).
static NO_HUGE: AtomicU8 = AtomicU8::new(0);

fn no_huge_pages() -> bool {
    match NO_HUGE.load(Relaxed) {
        0 => {
            let yes = CSys.uname().map_or(true, |u| {
                let r = u.release.split(|&b| b == 0).next().unwrap_or(&[]);
                rt::stack_needs_nohugepage(r)
            });
            NO_HUGE.store(if yes { 1 } else { 2 }, Relaxed);
            yes
        }
        v => v == 1,
    }
}

/// Map a thread's memory: `len` bytes, the lowest `guard` of them inaccessible. Before 6.7 the
/// mapping is made inaccessible, marked `MADV_NOHUGEPAGE`, then opened: marked before it is
/// usable, it never merges with a usable neighbour into a range a huge page could back
/// (D-22.9). The advice fails harmlessly (`EINVAL`) without transparent huge pages.
fn map_thread(len: usize, guard: usize) -> KResult<usize> {
    let none = i32::try_from(PROT_NONE).unwrap_or(0);
    let (base, protected) = if no_huge_pages() {
        let base = raw::mmap(0, len, none, map_flags(), -1, 0).or_else(|e| map_plain(e, len, none))?;
        let _ = raw::madvise(base, len, i32::try_from(MADV_NOHUGEPAGE).unwrap_or(0));
        (base, raw::mprotect(base + guard, len - guard, prot_rw()))
    } else {
        let base = raw::mmap(0, len, prot_rw(), map_flags(), -1, 0).or_else(|e| map_plain(e, len, prot_rw()))?;
        (base, if guard > 0 { raw::mprotect(base, guard, none) } else { Ok(()) })
    };
    if protected.is_err() {
        let _ = raw::munmap(base, len);
        return Err(Errno::EAGAIN);
    }
    Ok(base)
}

/// A thread mapping refused for `MAP_NORESERVE | MAP_STACK` with `EINVAL`, made without them
/// (D-3.27: a seccomp filter that allows `mmap` only with listed flags, as OpenSSH's preauth
/// sandbox does); `err` stands for any other refusal.
#[cold]
#[inline(never)]
fn map_plain(err: Errno, len: usize, prot: i32) -> KResult<usize> {
    raw::map_plain(err, 0, len, prot, 0)
}

// ------------------------------------------------------------------------------ the thread list

fn list_insert(d: &Thread) {
    let _g = LIST.lock(&CSys);
    link_locked(d);
}

/// [`list_insert`]'s body, the thread-list lock held by the caller.
#[inline(always)]
fn link_locked(d: &Thread) {
    let me = addr_of(d);
    let head = HEAD.load(Relaxed);
    d.next.store(head, Relaxed);
    d.prev.store(0, Relaxed);
    if head != 0 {
        tb::with_desc_at(head, |h| h.prev.store(me, Relaxed));
    }
    HEAD.store(me, Release);
    // Its ctype words, under the lock that `setlocale`'s update takes (D-5.5).
    tb::with_listed(d.tp.load(Relaxed), crate::locale::refresh_words);
}

fn list_remove(d: &Thread) {
    let _g = LIST.lock(&CSys);
    unlink_locked(d);
}

/// [`list_remove`]'s body, the thread-list lock held by the caller.
fn unlink_locked(d: &Thread) {
    let (next, prev) = (d.next.load(Relaxed), d.prev.load(Relaxed));
    if prev == 0 {
        if HEAD.load(Relaxed) == addr_of(d) {
            HEAD.store(next, Release);
        }
    } else {
        tb::with_desc_at(prev, |p| p.next.store(next, Relaxed));
    }
    if next != 0 {
        tb::with_desc_at(next, |n| n.prev.store(prev, Relaxed));
    }
    d.next.store(0, Relaxed);
    d.prev.store(0, Relaxed);
}

/// Find the listed descriptor of thread `tp` while `LIST` is held.
fn find_listed_locked<'a>(scope: &'a conv::Scope<'_>, tp: usize) -> Option<&'a Thread> {
    let mut a = HEAD.load(Acquire);
    while a != 0 {
        let d = tb::desc_at(scope, a);
        if d.tp.load(Relaxed) == tp {
            return Some(d);
        }
        a = d.next.load(Relaxed);
    }
    None
}

/// Run `f` with the listed descriptor of thread `tp` (holding `LIST` while `f` runs so `tp`
/// cannot be unlinked or unmapped concurrently), or with the calling thread's own descriptor.
#[inline(always)]
pub(crate) fn with_find<R>(tp: usize, f: impl FnOnce(&Thread) -> R) -> Option<R> {
    conv::with_scope(|scope| {
        if tp == tb::tp() {
            return desc(scope).ok().map(f);
        }
        let _g = LIST.lock(&CSys);
        find_listed_locked(scope, tp).map(f)
    })
}

/// Run `f` with the listed descriptor and live kernel TID of thread `tp` under `LIST`
/// (`ESRCH` if `tp` is unlisted or has already exited).
pub(crate) fn with_find_live<R>(tp: usize, f: impl FnOnce(&Thread, i32) -> R) -> KResult<R> {
    conv::with_scope(|scope| {
        if tp == tb::tp() {
            let d = desc(scope).map_err(|_| Errno::ESRCH)?;
            return Ok(f(d, own_tid()));
        }
        let _g = LIST.lock(&CSys);
        let d = find_listed_locked(scope, tp).ok_or(Errno::ESRCH)?;
        let tid = match tb::listed(scope, tp).tid.load(Acquire) {
            0 => return Err(Errno::ESRCH),
            t => i32::try_from(t).map_err(|_| Errno::ESRCH)?,
        };
        Ok(f(d, tid))
    })
}

/// `__niji_thread_walk(cb, ctx)` (`NIJI_PRIVATE`): libniji's `ld.so` gives a
/// `dlopen`ed module's TLS block to every thread. Under the thread-list lock, which a thread's
/// creation holds while its loader `tls_init` runs and it is listed: `cb(ctx, tp)` for each listed
/// thread (and the caller, if it is not listed), then `cb(ctx, 0)` before the lock is released, so
/// the loader publishes its table for later creations within the same critical section. A thread
/// is visited while its mapping lives (it leaves the list before that is released). Returns 0.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) extern "C" fn walk_threads(cb: usize, ctx: usize) -> usize {
    if cb == 0 {
        return 0;
    }
    let call = |tp: usize| {
        let w = |v: usize| i64::from_ne_bytes(v.to_ne_bytes());
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { ffi::niji_machine_call3(cb, w(ctx), w(tp), 0) };
    };
    let me = tb::tp();
    let _g = LIST.lock(&CSys);
    let mut listed = false;
    let mut a = HEAD.load(Acquire);
    while a != 0 {
        let (next, tp) = tb::with_desc_at(a, |d| (d.next.load(Relaxed), d.tp.load(Relaxed)));
        a = next;
        listed |= tp == me;
        call(tp);
    }
    if !listed {
        call(me);
    }
    call(0);
    0
}

/// COMPAT-19: thread stacks the C library maps are executable (set once by [`stacks_executable`],
/// under the thread-list lock; never cleared).
static STACKS_EXEC: AtomicBool = AtomicBool::new(false);

/// Make the memory of a thread mapped at `base` (`len` bytes, the lowest `guard` inaccessible)
/// readable, writable and executable (COMPAT-19). Its stack and the areas above it are one
/// mapping, so the whole usable part changes, as one protection call on one mapping. A failure
/// leaves the stack as it was (not executable): the change cannot split the mapping, so only a
/// kernel out of memory can refuse it.
#[cold]
#[inline(never)]
fn exec_stack(base: usize, len: usize, guard: usize) {
    if len > guard {
        let _ = raw::mprotect(base + guard, len - guard, i32::try_from(PROT_READ | PROT_WRITE | PROT_EXEC).unwrap_or(7));
    }
}

/// `PROT_GROWSDOWN` (kernel UAPI `asm-generic/mman-common.h`): the change reaches down to the start
/// of a mapping that grows down (mprotect(2)).
const PROT_GROWSDOWN: i32 = 0x0100_0000;

/// Make the initial thread's stack executable (COMPAT-19): `top` is an address in the last page of
/// its mapping (the end of the `AT_EXECFN` string, which the kernel puts at the top of the initial
/// stack), `page` the page size. One protection change on that page with `PROT_GROWSDOWN` reaches
/// the whole mapping, and the stack's later growth keeps it. Used by the loader (no libniji C
/// library, or `dlopen`) and by the C library's start (D-27.66).
#[cfg_attr(not(any(feature = "runtime", feature = "ld")), allow(dead_code))]
#[cold]
#[inline(never)]
pub(crate) fn exec_main_stack(top: usize, page: usize) {
    let page = if page.is_power_of_two() { page } else { 4096 };
    if top != 0 {
        let rwx = i32::try_from(PROT_READ | PROT_WRITE | PROT_EXEC).unwrap_or(7);
        let _ = raw::mprotect(top & !page.wrapping_sub(1), page, rwx | PROT_GROWSDOWN);
    }
}

/// `__niji_stack_exec()` (`NIJI_PRIVATE`, COMPAT-19): libniji's `ld.so` accepted an object whose
/// `PT_GNU_STACK` asks for an executable stack. Every listed thread whose stack the C library
/// mapped gets an executable stack, and so does every thread made afterwards; a stack the caller
/// supplied (`pthread_attr_setstack`) is left as it is, and the initial thread's stack is the
/// caller's to change (the loader's `dlopen`, or this library's start; black-box probe of the reference, `tools/probe/execstack/es2.c`).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
#[cold]
#[inline(never)]
pub(crate) fn stacks_executable() {
    let _g = LIST.lock(&CSys);
    STACKS_EXEC.store(true, Relaxed);
    let mut a = HEAD.load(Acquire);
    conv::with_scope(|scope| {
        while a != 0 {
            let d = tb::desc_at(scope, a);
            a = d.next.load(Relaxed);
            let base = d.map_base.load(Relaxed);
            if base != 0 && !d.has(DESC_USER_STACK) {
                exec_stack(base, d.map_len.load(Relaxed), d.guard.load(Relaxed));
            }
        }
    });
}

/// Visit every listed thread (the thread-list lock held): for the setxid broadcast, `fork`'s
/// child and `pthread_getattr_np`.
pub(crate) fn each(mut f: impl FnMut(&Thread)) {
    let _g = LIST.lock(&CSys);
    let mut a = HEAD.load(Acquire);
    conv::with_scope(|scope| {
        while a != 0 {
            let d = tb::desc_at(scope, a);
            a = d.next.load(Relaxed);
            f(d);
        }
    });
}

/// `f` with the thread-list lock held, so that it does not interleave with [`each_block`]; in a
/// process that certainly has one thread, without the lock. The locale's per-thread ctype words
/// (D-5.5).
pub(crate) fn serialized<T>(f: impl FnOnce() -> T) -> T {
    if let niji_rt::thread::mode::Now::Alone(_) = niji_rt::thread::mode::now() {
        return f();
    }
    let _g = LIST.lock(&CSys);
    f()
}

/// Visit the thread block of every listed thread, and the calling thread's if it is not listed,
/// with the thread-list lock held (in a process that certainly has one thread, only the calling
/// thread's, without the lock): `setlocale` storing the global locale's ctype words (D-5.5).
/// Out of line: its `publish_global` instance is a hot-text key.
#[inline(never)]
pub(crate) fn each_block(mut f: impl FnMut(&niji_rt::tls::ThreadBlock)) {
    if let niji_rt::thread::mode::Now::Alone(_) = niji_rt::thread::mode::now() {
        return with_words(f);
    }
    let _g = LIST.lock(&CSys);
    let me = tb::tp();
    let mut listed = false;
    let mut a = HEAD.load(Acquire);
    conv::with_scope(|scope| {
        while a != 0 {
            let d = tb::desc_at(scope, a);
            a = d.next.load(Relaxed);
            let tp = d.tp.load(Relaxed);
            listed |= tp == me;
            f(tb::listed(scope, tp));
        }
        if !listed {
            f(words(scope));
        }
    });
}

/// The thread-list lock, for `fork` (D-18.6).
pub(crate) fn list_lock() -> &'static RawMutex {
    &LIST
}

/// The stack cache's lock, for `fork` (D-18.6).
pub(crate) fn recycle_lock() -> &'static RawMutex {
    &RECYCLE
}

/// `fork`'s child: only the calling thread exists (D-18.6). Never inlined: a fork-tier hot-text
/// key (crates/libc-so/hot-text.list), so the child's path stays in the hot group whatever LLVM
/// decides for `fork::child_reset`; one call per fork.
#[inline(never)]
pub(crate) fn after_fork_child() {
    // The list lock is free: `fork` took it before the fork, `fork::free_gone_holders` frees it after `_Fork`.
    // Only the words that change are written (D-18.8).
    let mut head = 0;
    with_current_desc(|d| {
        fork::set_if_differs!(d.next, 0);
        fork::set_if_differs!(d.prev, 0);
        fork::set_if_differs!(d.robust[0], addr_of(&d.robust));
        fork::set_if_differs!(d.robust[2], 0);
        let _ = raw::set_robust_list(addr_of(&d.robust), 24);
        if owned() || d.has(DESC_CREATED) {
            head = addr_of(d);
        }
    });
    fork::set_if_differs!(HEAD, head);
    fork::set_if_differs!(LIVE, usize::from(OWNED.load(Acquire)));
}

// ------------------------------------------------------------------------------ creation

/// Map (or reuse) the memory for a thread with `lay`'s layout: its base. `loaders`: the static
/// TLS area below the thread pointer is libniji's `ld.so`'s (its `tls_init` writes every byte
/// anything reads there: each block in full and the dtv), so a reused mapping leaves it as it is.
fn take_mapping(lay: &Layout, loaders: bool) -> KResult<usize> {
    {
        let _g = RECYCLE.lock(&CSys);
        sweep_locked();
        // A cached mapping of the same size and guard.
        let found = conv::with_scope(|scope| {
            let mut prev: Option<&Thread> = None;
            let mut a = CACHE.load(Relaxed);
            while a != 0 {
                let d = tb::desc_at(scope, a);
                let next = d.next.load(Relaxed);
                if d.map_len.load(Relaxed) == lay.len && d.guard.load(Relaxed) == lay.guard {
                    match prev {
                        Some(p) => p.next.store(next, Relaxed),
                        None => CACHE.store(next, Relaxed),
                    }
                    CACHE_BYTES.fetch_sub(lay.len, Relaxed);
                    return Some(d.map_base.load(Relaxed));
                }
                prev = Some(d);
                a = next;
            }
            None
        });
        if let Some(base) = found {
            // The parts above the stack start clean; the stack itself need not. Under
            // libniji's `ld.so` the area below the thread pointer is its own: its `tls_init`
            // clears the dtv and writes each block (image and zeros); the free surplus (64 KiB)
            // is written by the `dlopen` that places a block there, before any read.
            let span = KEYS.span();
            let from = if loaders { lay.tp } else { lay.tls };
            conv::zero_mapped(base + from, lay.keys - from);
            conv::zero_mapped(base + lay.keys, (span * 16).min(KEY_AREA));
            return Ok(base);
        }
    }
    map_thread(lay.len, lay.guard)
}

/// Return a reclaimed thread's mapping (its TID word clear) to the cache, or return
/// `Some((base, len))` for the caller to unmap after the borrow of `d` ends.
fn release_mapping_deferred(d: &Thread) -> Option<(usize, usize)> {
    let (base, len) = (d.map_base.load(Relaxed), d.map_len.load(Relaxed));
    if base == 0 {
        return None;
    }
    if !d.has(DESC_USER_STACK) && CACHE_BYTES.load(Relaxed) + len <= CACHE_MAX {
        if CACHE.load(Relaxed) != 0 {
            drop_stack_pages(d);
        }
        let _g = RECYCLE.lock(&CSys);
        d.next.store(CACHE.load(Relaxed), Relaxed);
        CACHE.store(addr_of(d), Relaxed);
        CACHE_BYTES.fetch_add(len, Relaxed);
        return None;
    }
    Some((base, len))
}

/// Give back the pages a cached mapping's stack used (D-22.9): from the guard's top to
/// [`STACK_KEEP`] below the stack's top, never the TLS block, descriptor or key area above it.
/// Called for a mapping that joins a non-empty cache: the cache's first mapping keeps its pages,
/// so a create+exit loop (which reuses that one at once) makes no call, and after a burst all
/// but one stack keep at most a page dirty. Reuse needs no stack contents.
fn drop_stack_pages(d: &Thread) {
    let lo = d.map_base.load(Relaxed) + d.guard.load(Relaxed);
    let top = (d.stack_lo.load(Relaxed) + d.stack_size.load(Relaxed)).saturating_sub(STACK_KEEP);
    if top > lo {
        let _ = raw::madvise_dontneed(lo, top - lo);
    }
}

/// Reclaim the exited detached threads whose TID word the kernel has cleared (RECYCLE held).
fn sweep_locked() {
    let mut prev_addr = 0usize;
    let mut a = DEAD.load(Relaxed);
    while a != 0 {
        let (next, unmap) = conv::with_scope(|scope| {
            let d = tb::desc_at(scope, a);
            let next = d.next.load(Relaxed);
            if tb::listed(scope, d.tp.load(Relaxed)).tid.load(Acquire) == 0 {
                if prev_addr != 0 {
                    tb::desc_at(scope, prev_addr).next.store(next, Relaxed);
                } else {
                    DEAD.store(next, Relaxed);
                }
                let (base, len) = (d.map_base.load(Relaxed), d.map_len.load(Relaxed));
                if !d.has(DESC_USER_STACK) && CACHE_BYTES.load(Relaxed) + len <= CACHE_MAX {
                    if CACHE.load(Relaxed) != 0 {
                        drop_stack_pages(d);
                    }
                    d.next.store(CACHE.load(Relaxed), Relaxed);
                    CACHE.store(a, Relaxed);
                    CACHE_BYTES.fetch_add(len, Relaxed);
                    (next, None)
                } else {
                    (next, Some((base, len)))
                }
            } else {
                prev_addr = a;
                (next, None)
            }
        });
        if let Some((base, len)) = unmap {
            let _ = raw::munmap(base, len);
        }
        a = next;
    }
}

/// `pthread_create`/`thrd_create`: start `start(arg)` on a new thread; returns its
/// `pthread_t` (the thread pointer).
pub(crate) fn create(a: &Attr, start: usize, arg: usize, c11: bool) -> KResult<usize> {
    // §22.1: thread or memory limits are EAGAIN.
    create_inner(a, start, arg, c11, false).map_err(|e| if e == Errno::ENOMEM { Errno::EAGAIN } else { e })
}

/// [`create`] for a detached thread whose creator keeps the reclaim token: the thread is
/// detached for the application (no join, no detach), and it stays listed after it exits until
/// the creator calls [`release_kept`] with the returned `pthread_t`, exactly once.
pub(crate) fn create_kept(a: &Attr, start: usize, arg: usize) -> KResult<usize> {
    let a = Attr { detached: true, ..*a };
    create_inner(&a, start, arg, false, true).map_err(|e| if e == Errno::ENOMEM { Errno::EAGAIN } else { e })
}

/// Reclaim a thread made by [`create_kept`] once the kernel has cleared its TID word (it no
/// longer runs on its stack): waiting for that when `wait`, else only if it has happened. True
/// when reclaimed (`tp` is then gone); false (`wait` unset) while the thread still runs.
pub(crate) fn release_kept(tp: usize, wait: bool) -> bool {
    let unmap = conv::with_scope(|scope| {
        let b = tb::listed(scope, tp);
        if wait {
            let _ = wait_tid(b, None, false);
        } else if b.tid.load(Acquire) != 0 {
            return Err(());
        }
        let d = tb::desc_at(scope, b.thread.load(Acquire));
        list_remove(d);
        Ok(release_mapping_deferred(d))
    });
    match unmap {
        Ok(Some((base, len))) => {
            let _ = raw::munmap(base, len);
            true
        }
        Ok(None) => true,
        Err(()) => false,
    }
}

/// [`create`] for a thread of the library's own that never exits (the `SIGEV_THREAD` timers'
/// helper, D-23.3): it is listed like any thread (setxid reaches it, `fork` drops it), but it
/// does not count as running, so the process still ends when the last application thread
/// exits (§22.1). The caller is running, so the count cannot reach 0 here.
pub(crate) fn create_service(a: &Attr, start: usize, arg: usize) -> KResult<usize> {
    let tp = create(a, start, arg, false)?;
    LIVE.fetch_sub(1, AcqRel);
    Ok(tp)
}

fn create_inner(a: &Attr, start: usize, arg: usize, c11: bool, kept: bool) -> KResult<usize> {
    if FORBIDDEN.load(Acquire) {
        #[cfg(feature = "selftest")]
        {
            REFUSED.fetch_add(1, AcqRel);
            while HOLD.load(Acquire) {
                CSys.sched_yield();
            }
        }
        return Err(Errno::EAGAIN);
    }
    // Under libniji's `ld.so` the static area below TP is the loader's (every initially loaded
    // module's block, the surplus and the dtv; address 0): reserved here, filled by its `tls_init`.
    let img = tls_image();
    let stack_size = if a.stack_size == 0 { default_stack() } else { a.stack_size };
    let guard = a.guard.unwrap_or_else(|| DEFAULT_GUARD.load(Relaxed));
    let (lay, base, sp) = match a.stack {
        None => {
            let lay = Layout::new(stack_size, guard, img.as_ref()).ok_or(Errno::EINVAL)?;
            let loaders = img.as_ref().is_some_and(|t| t.addr == 0) && LOADER_INIT.load(Acquire) != 0;
            let base = take_mapping(&lay, loaders)?;
            (lay, base, base + lay.sp)
        }
        Some((lo, size)) => {
            let (lay, sp) = Layout::for_user_stack(lo, size, img.as_ref()).ok_or(Errno::EINVAL)?;
            let base = map_thread(lay.len, 0)?;
            (lay, base, sp)
        }
    };
    let tp = base + lay.tp;
    // The TLS block: the image, then zeros (fresh or cleared memory). The loader's area (address
    // 0) is filled under the thread-list lock below.
    if let Some(t) = img
        && t.addr != 0 {
            conv::copy_mapped(t.addr, base + lay.tls, t.filesz);
        }
    let daddr = base + lay.desc;
    let outcome: Result<usize, (Errno, Option<(usize, usize)>)> = conv::with_scope(|scope| {
        let me = tb::current_in(scope);
        let b = tb::fresh(scope, tp);
        b.tcb.store(tp, Relaxed);
        b.self_ptr.store(tp, Relaxed);
        b.stack_guard.store(me.stack_guard.load(Relaxed), Relaxed);
        b.pointer_guard.store(me.pointer_guard.load(Relaxed), Relaxed);
        b.multiple_threads.store(1, Relaxed);
        b.flags.store(FLAG_OWN, Relaxed);
        b.tid.store(0, Relaxed);
        // A new thread uses the global locale, whatever its creator uses (D-5.5 probes); its ctype
        // words are stored when it is listed.
        b.locale.store(0, Relaxed);
        b.thread.store(daddr, Release);
        let d = tb::desc_at(scope, daddr);
        d.init_robust(addr_of(&d.robust));
        let mut flags = DESC_CREATED;
        if c11 {
            flags |= DESC_C11;
        }
        if a.stack.is_some() {
            flags |= DESC_USER_STACK;
        }
        // The scheduling record `pthread_getattr_np` reports (D-22.35): the attribute's, or a copy
        // of the creator's (known or not, as the kernel copies the creator's actual scheduling).
        let known = DESC_POLICY_KNOWN | DESC_PRIO_KNOWN;
        let (policy, prio) = match a.sched {
            Some(s) => {
                flags |= DESC_SCHED_EXPLICIT | known;
                s
            }
            None => current(scope).map_or((0, 0), |c| {
                flags |= c.flags.load(Acquire) & known;
                (c.sched_policy.load(Relaxed), c.sched_prio.load(Relaxed))
            }),
        };
        d.sched_policy.store(policy, Relaxed);
        d.sched_prio.store(prio, Relaxed);
        d.flags.store(flags, Relaxed);
        d.join.store(if a.detached { rt::DETACHED } else { JOINABLE }, Relaxed);
        // A kept thread's token is its creator's from the start ([`create_kept`]).
        d.reclaim.store(u32::from(kept), Relaxed);
        d.start.store(start, Relaxed);
        d.arg.store(arg, Relaxed);
        d.map_base.store(base, Relaxed);
        d.map_len.store(lay.len, Relaxed);
        // The stack `pthread_getattr_np` reports (D-22.32): the caller's own, or the part of the
        // mapping's stack the layout reports (no guard, no TLS block).
        let (lo, size) = a.stack.unwrap_or((base + lay.stack_lo, lay.stack_size));
        d.stack_lo.store(lo, Relaxed);
        d.stack_size.store(size, Relaxed);
        d.guard.store(if a.stack.is_some() { 0 } else { lay.guard }, Relaxed);
        d.keys.store(base + lay.keys, Relaxed);
        d.slots.store(base + lay.keys + KEY_AREA, Relaxed);
        d.tp.store(tp, Relaxed);
        let handshake = a.sched.is_some() || a.affinity.is_some();
        if let Some((mask, len)) = a.affinity {
            d.affinity.store(mask, Relaxed);
            d.affinity_len.store(len, Relaxed);
        }
        // The two words the C layer pops in the new thread: the entry and its argument.
        conv::store_words(sp, [entry_addr(), daddr]);

        // The internal signal's handler (D-20.1, installed lazily): before the first thread
        // the library could send it to exists. Only a process the products started owns signal 32.
        #[cfg(feature = "runtime")]
        crate::cancel::install();
        me.multiple_threads.store(1, Relaxed);
        SINGLE_THREADED.store(0, Release);
        // Before the clone: from here on every mutex operation uses atomics (the new thread reads
        // the cleared byte, written before the clone system call).
        niji_rt::thread::mode::leave();
        let r = clone_listed(a, d, b, &lay, base, sp);
        if r < 0 {
            let unmap = if a.stack.is_some() {
                Some((base, lay.len))
            } else {
                release_mapping_deferred(d)
            };
            let err = Errno::decode(r).err().map_or(Errno::EAGAIN, |e| if e == Errno::ENOMEM { Errno::EAGAIN } else { e });
            return Err((err, unmap));
        }
        if handshake {
            while d.started.load(Acquire) == 0 {
                let _ = futex::wait(&CSys, &d.started, 0, Scope::Private);
            }
            let e = d.start_error.load(Acquire);
            if e != 0 {
                // The thread ended without running `start`: wait for the kernel, then reclaim.
                wait_tid(b, None, false).ok();
                list_remove(d);
                let unmap = if kept || d.take_reclaim() {
                    release_mapping_deferred(d)
                } else {
                    None
                };
                let err = i32::try_from(e).ok().and_then(Errno::new).unwrap_or(Errno::EINVAL);
                return Err((err, unmap));
            }
        }
        Ok(tp)
    });
    match outcome {
        Ok(tp) => Ok(tp),
        Err((err, unmap)) => {
            if let Some((ubase, ulen)) = unmap {
                let _ = raw::munmap(ubase, ulen);
            }
            Err(err)
        }
    }
}

/// Link `d` into the thread list, then serialize the kernel `clone` against `setxid` broadcasts
/// without nesting `setxid::SERIAL` and `LIST` (so concurrent `fork` cannot AB-BA deadlock
/// regardless of `LIST`/`SERIAL` lock order). Signals are blocked only after `SERIAL` is held so
/// a concurrent broadcast can still deliver `SIG_INTERNAL` to the creator before it clones, and
/// once `clone` returns under `SERIAL` the listed child already has its real TID.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn clone_listed(
    a: &Attr,
    d: &Thread,
    b: &niji_rt::tls::ThreadBlock,
    lay: &Layout,
    base: usize,
    sp: usize,
) -> i64 {
    let tp = d.tp.load(Relaxed);
    let lo = d.stack_lo.load(Relaxed);
    {
        let _g = LIST.lock(&CSys);
        // The loader's area (its hook is set when the image address is 0, at start-up): its
        // `tls_init` writes every module's block, the dtv and the block's dtv word under the list
        // lock so a concurrent `dlopen` walk sees either the table or this thread.
        let init = LOADER_INIT.load(Acquire);
        if init != 0 {
            let _ =
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { ffi::niji_machine_call3(init, i64::from_ne_bytes(tp.to_ne_bytes()), 0, 0) };
        }
        // Checked under the list lock that `stacks_executable` sets the flag under, so this thread
        // is either listed for its walk or sees the flag (a reused mapping included).
        if STACKS_EXEC.load(Relaxed) && a.stack.is_none() {
            exec_stack(base, lay.len, lay.guard);
        }
        link_locked(d);
    }
    LIVE.fetch_add(1, AcqRel);
    let r = {
        let _xid = crate::setxid::lock().lock(&CSys);
        // The new thread starts with every signal blocked and sets its own mask: the creator
        // blocks them here until the clone is made, and the call's old mask is what the thread
        // inherits unless the attribute names one.
        let blocked = CSys.sigprocmask(SIG_SETMASK, Some(&SigSet(!0)));
        let creator_mask = blocked.as_ref().map_or(0, |m| m.0);
        d.sigmask.store(a.sigmask.unwrap_or(creator_mask), Relaxed);
        d.setxid.store(crate::setxid::current_generation(), Release);
        let r = if ffi::niji_machine_ssp() == 0 {
            // UNSAFE(extern) SAFETY: child stack, TLS block, and clone arguments are initialized and outlive the clone transition.
            unsafe { ffi::niji_machine_clone_thread(CLONE_FLAGS, sp, &b.tid, &b.tid, tp) }
        } else {
            clone3_thread(sp, lo, &b.tid, tp)
        };
        // Restore the creator's mask before releasing SERIAL so a subsequent broadcast reaches it.
        if let Ok(old) = blocked {
            let _ = CSys.sigprocmask(SIG_SETMASK, Some(&old));
        }
        r
    };
    if r < 0 {
        list_remove(d);
        LIVE.fetch_sub(1, AcqRel);
    }
    r
}

/// The thread's `clone` while the creator's shadow stack is on (D-22.29): `clone3` with the stack
/// as `lo` and `sp - lo`, so the kernel gives the new thread a shadow stack the size of its stack
/// rather than of RLIMIT_STACK (the size `clone` without a size gets). Where `clone3` is refused
/// (`ENOSYS`), the plain `clone`.
#[cold]
#[inline(never)]
#[allow(clippy::as_conversions)] // addresses and sizes into the kernel's u64 fields (x86-64: lossless)
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn clone3_thread(sp: usize, lo: usize, tid: &AtomicU32, tp: usize) -> i64 {
    let word = core::ptr::from_ref(tid).expose_provenance() as u64;
    let args = CloneArgs {
        flags: CLONE_FLAGS,
        parent_tid: word,
        child_tid: word,
        stack: lo as u64,
        stack_size: sp.saturating_sub(lo) as u64,
        tls: tp as u64,
        ..CloneArgs::default()
    };
    let r =
        // UNSAFE(extern) SAFETY: child stack, TLS block, and clone arguments are initialized and outlive the clone transition.
        unsafe { ffi::niji_machine_clone3_thread(core::ptr::from_ref(&args).cast(), size_of::<CloneArgs>() as i64) };
    if matches!(Errno::decode(r), Err(Errno::ENOSYS)) {
        return
            // UNSAFE(extern) SAFETY: child stack, TLS block, and clone arguments are initialized and outlive the clone transition.
            unsafe { ffi::niji_machine_clone_thread(CLONE_FLAGS, sp, tid, tid, tp) };
    }
    r
}

/// The address of [`entry`].
#[allow(clippy::as_conversions)] // a function pointer's address: the only spelling Rust has
fn entry_addr() -> usize {
    entry as extern "C" fn(usize) -> i32 as usize
}

/// The new thread's first Rust frame (called by the C layer on its stack).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
extern "C" fn entry(daddr: usize) -> i32 {
    claim_own();
    let (f, a) = tb::with_desc_at(daddr, |d| {
        register_kernel_areas(d, RSEQ_OWNED.load(Acquire) || LOADER_RSEQ.load(Acquire));
        if d.started.load(Relaxed) == 0 && (d.has(DESC_SCHED_EXPLICIT) || d.affinity.load(Relaxed) != 0) {
            let verdict = apply_start_attrs(d).err().map_or(0, |e| u32::try_from(e.get()).unwrap_or(22));
            d.start_error.store(verdict, Release);
            d.started.store(1, Release);
            let _ = futex::wake(&CSys, &d.started, 1, Scope::Private);
            if verdict != 0 {
                // Signals are still blocked here; mark exited under LIST and release any in-flight
                // setxid claim before exit_thread discards pending signals.
                {
                    let _g = LIST.lock(&CSys);
                    d.flags.fetch_or(DESC_EXITED, AcqRel);
                }
                crate::setxid::thread_exiting(d);
                LIVE.fetch_sub(1, AcqRel);
                release_own();
                raw::exit_thread(0);
            }
        }
        // Never leave the internal signal blocked when unmasking for user code.
        let internal_bit = 1u64 << (crate::cancel::SIG_INTERNAL - 1);
        let _ = CSys.sigprocmask(SIG_SETMASK, Some(&SigSet(d.sigmask.load(Relaxed) & !internal_bit)));
        (d.start.load(Relaxed), d.arg.load(Relaxed))
    });
    let r =
        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
        unsafe { ffi::niji_machine_call3(f, i64::from_ne_bytes(a.to_ne_bytes()), 0, 0) };
    finish(usize::from_ne_bytes(r.to_ne_bytes()))
}

fn apply_start_attrs(d: &Thread) -> KResult<()> {
    let tid = CSys.gettid();
    if d.has(DESC_SCHED_EXPLICIT) {
        let param = niji_kernel::uapi::SchedParam { priority: d.sched_prio.load(Relaxed) };
        let policy = d.sched_policy.load(Relaxed);
        CSys.sched_setscheduler(tid, u32::try_from(policy).map_err(|_| Errno::EINVAL)?, &param)?;
    }
    let (mask, len) = (d.affinity.load(Relaxed), d.affinity_len.load(Relaxed));
    if mask != 0 {
        conv::with_mapped_bytes(mask, len, |b| CSys.sched_setaffinity(tid, b))?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------ exit

/// The calling thread's exit sequence (§22.1): its result, `thread_local` destructors, key
/// destructors, the heap cache, then the thread-only `exit` (or `exit(0)` for the last thread
/// of a process libniji started). Cleanup buffers have already run (`crate::cancel`).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn finish(result: usize) -> ! {
    conv::with_scope(|scope| {
        let d = desc(scope).ok();
        if let Some(d) = d {
            d.result.store(result, Release);
            d.cancel.fetch_or(rt::CANCEL_ACTING, AcqRel);
        }
        crate::process::run_thread_dtors();
        if let Some(d) = d {
            run_key_destructors(d);
            // A `SIGEV_THREAD` notification ends here however its function left (D-23.3).
            crate::timer::thread_ending(d.start.load(Relaxed), d.arg.load(Relaxed));
        }
        // After every destructor: one calling getpw*/netdb functions allocates the thread's
        // result table or resolver state again, which only these release.
        crate::users::thread_ending();
        crate::resolv::thread_ending();
        crate::dlerr::thread_ending();
        // The loader's last word on this thread (its static area goes with the mapping).
        let release = LOADER_RELEASE.load(Acquire);
        if release != 0 {
            let _ =
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { ffi::niji_machine_call3(release, i64::from_ne_bytes(tb::tp().to_ne_bytes()), 0, 0) };
        }
        crate::heap::KernelPages::with(|pages| crate::heap::HEAP.park(&CSys, pages));
        if LIVE.fetch_sub(1, AcqRel) == 1 && OWNED.load(Acquire) {
            crate::process::exit(0);
        }
        if let Some(d) = d.filter(|d| d.has(DESC_CREATED)) {
            // Block signals before marking exited under LIST so a concurrent setxid broadcast
            // either skips this thread or has already claimed it for `thread_exiting`.
            let _ = CSys.sigprocmask(SIG_SETMASK, Some(&SigSet(!0)));
            let detached_reclaim = {
                let _g = LIST.lock(&CSys);
                d.flags.fetch_or(DESC_EXITED, AcqRel);
                if d.join.load(Acquire) == rt::DETACHED && d.take_reclaim() {
                    unlink_locked(d);
                    true
                } else {
                    false
                }
            };
            crate::setxid::thread_exiting(d);
            if detached_reclaim {
                let _g = RECYCLE.lock(&CSys);
                d.next.store(DEAD.load(Relaxed), Relaxed);
                DEAD.store(addr_of(d), Relaxed);
            }
            // A notification on a caller-supplied stack is leaving it (D-23.3, D-25.5, D-11.11).
            if d.has(DESC_USER_STACK) {
                crate::stacks::thread_ending(d.tp.load(Relaxed));
            }
        }
        release_own();
        raw::exit_thread(0)
    })
}

/// The key destructors of the calling thread (§22.6), up to four rounds.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn run_key_destructors(d: &Thread) {
    let keys = d.keys.load(Acquire);
    if keys == 0 {
        return;
    }
    tb::with_keys_at(keys, |k| {
        let sp = Specific::new(k);
        sp.run_destructors(&KEYS, |f, v| {
            let _ =
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { ffi::niji_machine_call3(f, i64::from_ne_bytes(v.to_ne_bytes()), 0, 0) };
        });
    });
}

/// Run `f` on the calling thread's key area.
#[inline(always)]
pub(crate) fn with_specific<R>(f: impl FnOnce(Specific<'_>) -> R) -> KResult<R> {
    conv::with_scope(|scope| {
        let d = desc(scope)?;
        Ok(f(Specific::new(tb::keys_at(scope, d.keys.load(Acquire)))))
    })
}

// ------------------------------------------------------------------------------ join, detach

/// Wait until the kernel has cleared `b`'s TID word (the thread has exited), until `deadline`
/// if given.
fn wait_tid(b: &niji_rt::tls::ThreadBlock, deadline: Option<(Clock, &Timespec)>, cancellable: bool) -> KResult<()> {
    use niji_rt::pthread_sync::Ctx;
    loop {
        let t = b.tid.load(Acquire);
        if t == 0 {
            return Ok(());
        }
        // The kernel's wake at exit is not process-private. `pthread_join` is a cancellation
        // point (§22.3).
        // ETIMEDOUT, ECANCELED or a kernel rejection ends the wait; a wake-up looks again.
        niji_rt::futex::woken(crate::sync::ThreadCtx::with(|ctx| ctx.wait(&b.tid, t, Scope::Shared, deadline, cancellable)))?;
    }
}

/// How `join` waits.
#[derive(Clone, Copy)]
pub enum JoinWait<'a> {
    /// Until the thread exits.
    Block,
    /// Not at all (`pthread_tryjoin_np`: `EBUSY` if it runs).
    Try,
    /// Until an absolute deadline.
    Until(Clock, &'a Timespec),
}

/// `pthread_join` and its `_np` forms: the thread's result.
pub(crate) fn join(tp: usize, how: JoinWait<'_>) -> KResult<usize> {
    let (result, unmap) = conv::with_scope(|scope| {
        let me = desc(scope)?;
        if tp == tb::tp() {
            return Err(Errno::EDEADLK);
        }
        let (d, done) = {
            let _g = LIST.lock(&CSys);
            let d = find_listed_locked(scope, tp).ok_or(Errno::ESRCH)?;
            if !d.has(DESC_CREATED) {
                return Err(Errno::EINVAL);
            }
            if d.joining.load(Acquire) == addr_of(me) {
                return Err(Errno::EDEADLK);
            }
            if !rt::claim_join(&d.join) {
                return Err(Errno::EINVAL);
            }
            let b = tb::listed(scope, tp);
            if b.tid.load(Acquire) == 0 {
                // Already exited: reclaim under LIST, preserving D-22.26 (invalid tv_nsec ignored).
                let result = d.result.load(Acquire);
                unlink_locked(d);
                (d, Some((result, d.take_reclaim())))
            } else {
                me.joining.store(addr_of(d), Release);
                (d, None)
            }
        };
        if let Some((result, reclaim)) = done {
            let unmap = if reclaim { release_mapping_deferred(d) } else { None };
            return Ok((result, unmap));
        }
        let b = tb::listed(scope, tp);
        let waited = match how {
            JoinWait::Block => wait_tid(b, None, true),
            JoinWait::Try => {
                if b.tid.load(Acquire) == 0 { Ok(()) } else { Err(Errno::EBUSY) }
            }
            // A thread that has ended is joined whatever the deadline; one that still runs makes
            // an invalid tv_nsec EINVAL, whatever tv_sec (§22.1; D-22.26).
            JoinWait::Until(c, t) => {
                if b.tid.load(Acquire) == 0 {
                    Ok(())
                } else if !(0..1_000_000_000).contains(&t.nsec) {
                    Err(Errno::EINVAL)
                } else {
                    wait_tid(b, Some((c, t)), true)
                }
            }
        };
        if let Err(e) = waited {
            {
                let _g = LIST.lock(&CSys);
                me.joining.store(0, Release);
                // Still joinable (a cancelled join leaves the target as it was).
                d.join.store(JOINABLE, Release);
            }
            if e == Errno::ECANCELED {
                crate::cancel::unwind(usize::MAX);
            }
            return Err(e);
        }
        let (result, reclaim) = {
            let _g = LIST.lock(&CSys);
            me.joining.store(0, Release);
            let result = d.result.load(Acquire);
            unlink_locked(d);
            (result, d.take_reclaim())
        };
        let unmap = if reclaim { release_mapping_deferred(d) } else { None };
        Ok((result, unmap))
    })?;
    if let Some((base, len)) = unmap {
        let _ = raw::munmap(base, len);
    }
    Ok(result)
}

/// `pthread_detach`.
pub(crate) fn detach(tp: usize) -> KResult<()> {
    let unmap = conv::with_scope(|scope| {
        let (d, exited_reclaim) = {
            let _g = LIST.lock(&CSys);
            let d = match find_listed_locked(scope, tp) {
                Some(d) => d,
                None if tp == tb::tp() => return Err(Errno::EINVAL),
                None => return Err(Errno::ESRCH),
            };
            if !d.has(DESC_CREATED) {
                return Err(Errno::EINVAL);
            }
            let exited = rt::detach(&d.join, d.has(DESC_EXITED)).ok_or(Errno::EINVAL)?;
            let reclaim = if exited && d.take_reclaim() {
                unlink_locked(d);
                true
            } else {
                false
            };
            (d, reclaim)
        };
        if exited_reclaim {
            let b = tb::listed(scope, tp);
            if b.tid.load(Acquire) == 0 {
                return Ok(release_mapping_deferred(d));
            }
            let _g = RECYCLE.lock(&CSys);
            d.next.store(DEAD.load(Relaxed), Relaxed);
            DEAD.store(addr_of(d), Relaxed);
        }
        Ok(None)
    })?;
    if let Some((base, len)) = unmap {
        let _ = raw::munmap(base, len);
    }
    Ok(())
}

/// The kernel TID of thread `tp` (a listed or the calling thread), for `pthread_kill`,
/// naming, scheduling and affinity; `ESRCH` once it has exited.
pub(crate) fn tid_of(tp: usize) -> KResult<i32> {
    if tp == tb::tp() {
        return Ok(own_tid());
    }
    conv::with_scope(|scope| {
        let _g = LIST.lock(&CSys);
        let _ = find_listed_locked(scope, tp).ok_or(Errno::ESRCH)?;
        match tb::listed(scope, tp).tid.load(Acquire) {
            0 => Err(Errno::ESRCH),
            t => i32::try_from(t).map_err(|_| Errno::ESRCH),
        }
    })
}

/// The calling thread's TID when the block's word holds it (a thread libniji runs and
/// the word set, as [`own_tid`] reads it), from two `%fs`-relative loads; `None`: ask [`own_tid`].
#[inline]
// TIER(thread::own_tid): %fs-relative TID load avoiding gettid syscall on owned threads (D-X.58).
pub(crate) fn fast_tid() -> Option<u32> {
    let t = tb::read32::<tb::Tid>();
    // One signed test (`try_from` + `> 0` compiles to two branches on one flag set).
    // D-X.58: the TID word is trusted only in a process the runtime started.
    (owned() && i32::from_ne_bytes(t.to_ne_bytes()) > 0).then_some(t)
}

/// [`own_tid`] without its system-call fallback: the TID the thread block holds, `None` when it
/// holds none (a thread the library did not set up, or not yet). The stream-lock fast
/// paths take it with no call, so they need no stack frame; `None` sends them to the full path.
#[inline(always)]
// TIER(thread::own_tid): inline frameless %fs-relative TID load for stream-lock fast paths.
pub(crate) fn own_tid_fast() -> Option<u32> {
    if !owned() {
        return None;
    }
    let t = tb::read32::<tb::Tid>();
    // The same value as `own_tid` (through `i32`): only a positive TID counts. One signed test
    // (`try_from` + `> 0` compiles to two branches).
    (i32::from_ne_bytes(t.to_ne_bytes()) > 0).then_some(t)
}

/// The calling thread's TID: the thread block's word in a thread libniji runs (`gettid` is that
/// load, D-22.9); the kernel's answer elsewhere, where the word may be stale (D-22.10).
#[inline]
pub(crate) fn own_tid() -> i32 {
    // Two independent `%fs`-relative loads instead of `%fs:0` and two loads after it
    // (the mutex fast paths store the owner's TID).
    if owned() {
        match tb::read32::<tb::Tid>() {
            0 => CSys.gettid(),
            t => i32::try_from(t).unwrap_or(0),
        }
    } else {
        CSys.gettid()
    }
}


/// Serialise in-process unit tests that create libniji threads, touch `DEFAULT_ATTR_LOCK`, or
/// fork, so concurrent `thread::create` cannot recycle a stack-cache `pthread_t` across a
/// `join`/`detach` race or collide with another module's lock-contention test.
#[cfg(test)]
pub(crate) static TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// D-X.58, D-X.203 (no spec clause: a libniji design rule): a new thread on a reused block in
    /// a process the runtime did not start (this test process) finds its registry entry keyed by
    /// the block's thread pointer under a dead thread's TID, and gets empty words: every word at
    /// 0x80-0x187 is 0 except the heap cache, which passes to it (the class-word table `wclass`
    /// included, which `carry_initial_words` would otherwise move into a block the class tests
    /// read). The test claims this thread's entry, fills its words, makes the entry's TID another
    /// thread's (the TID the kernel gave the dead thread), asks for the words, restores the entry,
    /// then asserts.
    #[test]
    #[allow(clippy::unwrap_used)] // a test: a panic in the thread is the failure
    fn a_new_thread_on_a_reused_block_gets_empty_registry_words() {
        std::thread::spawn(|| {
            if owned() {
                println!("skipped: the runtime started this process, so it keeps no registry");
                return;
            }
            conv::with_scope(|scope| {
                let b = foreign_words(scope);
                let Some(s) = shadow_entry(tb::tp()) else {
                    println!("skipped: no registry chunk could be mapped (ENOMEM): the shared spare words have no reuse");
                    return;
                };
                assert!(core::ptr::eq(b, &s.block), "the thread's words are its registry entry's");
                fn full(b: &niji_rt::tls::ThreadBlock) -> Vec<&AtomicUsize> {
                    [&b.tls_dtors, &b.heap_cache, &b.thread, &b.locale, &b.ctype_b, &b.ctype_toupper, &b.ctype_tolower, &b.res, &b.view, &b.wclass]
                        .into_iter()
                        .chain(&b.lconv)
                        .chain(&b.cache)
                        .collect()
                }
                fn small(b: &niji_rt::tls::ThreadBlock) -> [&AtomicU32; 2] {
                    [&b.flags, &b.node]
                }
                let saved: Vec<usize> = full(b).iter().map(|w| w.load(Relaxed)).collect();
                let (errno, h_errno) = (b.errno.load(Relaxed), b.h_errno.load(Relaxed));
                let heap = b.heap_cache.load(Relaxed);
                // Decoys: a dead thread's values (never dereferenced: only `foreign_words` runs).
                for (k, w) in full(b).into_iter().enumerate() {
                    if !core::ptr::eq(w, &b.heap_cache) {
                        w.store(0xdead_0000_0000_1000usize.wrapping_add(k.wrapping_mul(8)), Relaxed);
                    }
                }
                b.errno.store(5, Relaxed);
                b.h_errno.store(3, Relaxed);
                small(b)[0].store(1, Relaxed);
                small(b)[1].store(2, Relaxed);
                let tid = s.tid.load(Acquire);
                s.tid.store(tid.wrapping_add(1), Release);
                let again = foreign_words(scope);
                let named = ["tls_dtors", "heap_cache", "thread", "locale", "ctype_b", "ctype_toupper", "ctype_tolower", "res", "view", "wclass"];
                let after: Vec<usize> = full(b).iter().map(|w| w.load(Relaxed)).collect();
                let rest = [b.errno.load(Relaxed), b.h_errno.load(Relaxed)];
                let (flags, node, tid_after) = (small(b)[0].load(Relaxed), small(b)[1].load(Relaxed), s.tid.load(Acquire));
                for (w, v) in full(b).into_iter().zip(&saved) {
                    w.store(*v, Relaxed);
                }
                b.errno.store(errno, Relaxed);
                b.h_errno.store(h_errno, Relaxed);
                assert!(core::ptr::eq(again, b), "the same entry answers for the new thread");
                assert_eq!(tid_after, tid, "the entry now carries the calling thread's TID");
                for (k, v) in after.iter().enumerate() {
                    let name = named.get(k).copied().unwrap_or(if k < named.len() + 12 { "lconv" } else { "cache" });
                    let want = if k == 1 { heap } else { 0 };
                    assert_eq!(*v, want, "word {k} ({name}) of a reused entry");
                }
                assert_eq!(rest, [0, 0], "errno and h_errno of a reused entry");
                assert_eq!((flags, node), (0, 0), "flags and node of a reused entry");
            });
        })
        .join()
        .unwrap();
    }

    static HOLD_ENTERED: AtomicU32 = AtomicU32::new(0);
    static HOLD_GO: AtomicU32 = AtomicU32::new(0);
    static HOLD_LEFT: AtomicU32 = AtomicU32::new(0);

    extern "C" fn hold_until_go(arg: usize) -> usize {
        HOLD_ENTERED.store(1, Release);
        while HOLD_GO.load(Acquire) == 0 {
            let _ = futex::wait(&CSys, &HOLD_GO, 0, Scope::Private);
        }
        HOLD_LEFT.store(1, Release);
        arg
    }

    extern "C" fn return_arg(arg: usize) -> usize {
        arg
    }

    #[allow(clippy::as_conversions)]
    fn hold_until_go_addr() -> usize {
        hold_until_go as extern "C" fn(usize) -> usize as usize
    }

    #[allow(clippy::as_conversions)]
    fn return_arg_addr() -> usize {
        return_arg as extern "C" fn(usize) -> usize as usize
    }

    /// Clauses: s22_1_c_1 (no spec clause for internal LIST locking): `with_find` and
    /// `with_find_live` keep `LIST` locked across the caller's closure, and `detach` checks
    /// `DESC_EXITED`, transitions `join`, takes reclaim, and unlinks atomically under `LIST`
    /// so racing `detach` and `finish` never leak a zombie node.
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn with_find_holds_list_lock_and_detach_reclaims_exited_under_list() {
        use std::time::{Duration, Instant};

        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();

        // 1. Deterministic checks on a live thread: `with_find` / `with_find_live` hold `LIST`,
        // and `detach` observes `DESC_EXITED` set under `LIST` before transitioning `join`.
        HOLD_ENTERED.store(0, Release);
        HOLD_GO.store(0, Release);
        HOLD_LEFT.store(0, Release);
        let tp = create(&Attr::default(), hold_until_go_addr(), 0x1234, false).expect("create");
        let start = Instant::now();
        while HOLD_ENTERED.load(Acquire) == 0 {
            assert!(start.elapsed() < Duration::from_secs(3), "child did not start");
            std::thread::yield_now();
        }
        assert_eq!(with_find(tp, |_| LIST.is_locked()), Some(true), "with_find must hold LIST during closure");
        assert_eq!(
            with_find_live(tp, |_, tid| (LIST.is_locked(), tid > 0)),
            Ok((true, true)),
            "with_find_live must hold LIST and return a live TID"
        );

        let (tx, rx) = std::sync::mpsc::channel();
        LIST.lock_raw(&CSys, Scope::Private);
        let detacher = std::thread::spawn(move || {
            let _ = tx.send(detach(tp));
        });
        let wait_contend = Instant::now();
        while !LIST.is_contended() {
            assert!(wait_contend.elapsed() < Duration::from_secs(3), "detach did not contend on LIST");
            std::thread::yield_now();
        }
        assert!(rx.try_recv().is_err(), "detach completed while LIST was held");
        conv::with_scope(|scope| {
            let d = find_listed_locked(scope, tp).expect("still listed");
            assert_eq!(d.join.load(Acquire), JOINABLE, "detach mutated join state outside LIST");
            d.flags.fetch_or(DESC_EXITED, AcqRel);
        });
        LIST.unlock(&CSys, Scope::Private);

        assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(Ok(())), "detach failed");
        detacher.join().unwrap();
        assert!(
            with_find(tp, |_| ()).is_none(),
            "detach must observe DESC_EXITED and unlink the descriptor atomically under LIST"
        );

        HOLD_GO.store(1, Release);
        let _ = futex::wake_all(&CSys, &HOLD_GO, Scope::Private);
        let wait_left = Instant::now();
        while HOLD_LEFT.load(Acquire) == 0 {
            assert!(wait_left.elapsed() < Duration::from_secs(3), "detached child did not leave gate");
            std::thread::yield_now();
        }
        // Trigger a sweep on the next creation once the detached thread exits.
        let dummy = create(&Attr::default(), return_arg_addr(), 0, false).expect("create dummy");
        assert_eq!(join(dummy, JoinWait::Block), Ok(0));

        // 2. Concurrent `detach` vs `finish` race: every detached thread must disappear from LIST.
        let mut tps = Vec::with_capacity(200);
        for i in 0..200usize {
            let t = create(&Attr::default(), return_arg_addr(), i, false).expect("create race");
            assert_eq!(detach(t), Ok(()), "round {i}: detach failed");
            tps.push(t);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let remaining = tps.iter().filter(|&&t| with_find(t, |_| ()).is_some()).count();
            if remaining == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "{remaining} detached threads leaked on LIST");
            std::thread::yield_now();
        }
        let sweep = create(&Attr::default(), return_arg_addr(), 0, false).expect("create sweep");
        assert_eq!(join(sweep, JoinWait::Block), Ok(0));
    }

    /// Clauses: s22_1_c_1 (D-22.26): timed join of an already-exited thread ignores invalid
    /// `tv_nsec` and reclaims under `LIST`, while a running thread returns `EINVAL`/`EBUSY` and
    /// stays joinable; concurrent `join` vs `detach` succeeds for exactly one caller.
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn join_preserves_d22_26_and_serializes_against_concurrent_detach() {
        use std::time::{Duration, Instant};

        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();

        let bad = Timespec { sec: -1, nsec: 2_000_000_000 };

        // 1. D-22.26: already-exited thread ignores invalid tv_nsec and returns its result.
        let tp = create(&Attr::default(), return_arg_addr(), 0x5678, false).expect("create exited");
        let start = Instant::now();
        while tid_of(tp) != Err(Errno::ESRCH) {
            assert!(start.elapsed() < Duration::from_secs(3), "exited thread did not clear TID");
            std::thread::yield_now();
        }
        assert_eq!(join(tp, JoinWait::Until(Clock::Realtime, &bad)), Ok(0x5678));
        assert!(with_find(tp, |_| ()).is_none(), "joined thread must be unlinked");

        // 2. Running thread: Try -> EBUSY, invalid tv_nsec -> EINVAL, still joinable afterwards.
        HOLD_ENTERED.store(0, Release);
        HOLD_GO.store(0, Release);
        let tp = create(&Attr::default(), hold_until_go_addr(), 0x9abc, false).expect("create held");
        let start = Instant::now();
        while HOLD_ENTERED.load(Acquire) == 0 {
            assert!(start.elapsed() < Duration::from_secs(3), "held child did not start");
            std::thread::yield_now();
        }
        assert_eq!(join(tp, JoinWait::Try), Err(Errno::EBUSY));
        assert_eq!(join(tp, JoinWait::Until(Clock::Realtime, &bad)), Err(Errno::EINVAL));
        HOLD_GO.store(1, Release);
        let _ = futex::wake_all(&CSys, &HOLD_GO, Scope::Private);
        assert_eq!(join(tp, JoinWait::Block), Ok(0x9abc));
        assert!(with_find(tp, |_| ()).is_none(), "joined thread must be unlinked");

        // 3. Concurrent `join` vs `detach` on exiting threads: exactly one wins, zero leaks.
        let mut tps = Vec::with_capacity(100);
        for i in 0..100usize {
            let t = create(&Attr::default(), return_arg_addr(), i, false).expect("create race");
            let d_handle = std::thread::spawn(move || detach(t));
            let j_res = join(t, JoinWait::Block);
            let d_res = d_handle.join().unwrap();
            let valid = matches!((j_res, d_res), (Ok(v), Err(Errno::EINVAL | Errno::ESRCH)) if v == i)
                || matches!((j_res, d_res), (Err(Errno::EINVAL | Errno::ESRCH), Ok(())));
            assert!(valid, "round {i}: unexpected (join, detach) = ({j_res:?}, {d_res:?})");
            tps.push(t);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let remaining = tps.iter().filter(|&&t| with_find(t, |_| ()).is_some()).count();
            if remaining == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "{remaining} join/detach threads leaked on LIST");
            std::thread::yield_now();
        }
    }
}
