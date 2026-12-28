//! Category *allocator*: the process heap and `unsafe impl GlobalAlloc`, delegating every
//! decision to the safe algorithm in `niji_rt::heap`.
//!
//! * [`HEAP`] is the one heap behind the exported `malloc` family and, in the products, Rust's
//!   global allocator (both allocation domains of D-3.1 meet here unless a C program
//!   interposes its own `malloc`).
//! * [`KernelPages`] supplies memory: `mmap` through `CSys` (never `brk`, D-3.7); unmapping,
//!   discarding and remapping the heap's own mappings by address through `crate::raw`; and
//!   the metadata views and the zeroing of a released secure block (`conv::secure_zero`,
//!   D-X.11), the two places this module converts addresses to references.
//! * The `c_*` functions are the C `malloc` family's way into the heap, through the
//!   debugging state [`DEBUG`] (`M_PERTURB`, `mcheck`, `mtrace`; D-3.5),
//!   whose block accesses ([`BlockMem`]) are this module's third kind of conversion.

use core::alloc::{GlobalAlloc, Layout};
use core::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering::Relaxed};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{MAP_ANONYMOUS, MAP_NORESERVE, MAP_PRIVATE, PROT_READ, PROT_WRITE};
use niji_legacy::malloc_compat::{self, Ctx};
use niji_legacy::malloc_debug::{self, Call, Debug, Mem};
use niji_rt::cap::Alloc;
use niji_rt::heap::{Fit, Heap, Held, Misuse, Pages, ALIGN, PAGE};

use crate::caller_alloc;
use crate::raw;
use crate::sys::CSys;

niji_kernel::phase! { startup(heap), zeroed;
    /// The process heap.
    pub static HEAP: Heap = Heap::new();
}

/// The heap's memory source, anchored to a rank-2 borrow scope so `&KernelPages` cannot
/// promote to `'static`.
#[derive(Debug)]
pub struct KernelPages<'id>(core::marker::PhantomData<fn(&'id ()) -> &'id ()>);

impl KernelPages<'_> {
    /// Run `f` with a scoped `KernelPages` witness that cannot escape or coerce to `'static`.
    #[inline(always)]
    pub fn with<R>(f: impl for<'id> FnOnce(&KernelPages<'id>) -> R) -> R {
        let pages = KernelPages(core::marker::PhantomData);
        f(&pages)
    }

    /// Run `f` with an owned zero-sized `KernelPages<'id>` witness (e.g. for a wrapping witness).
    #[inline(always)]
    pub(crate) fn with_owned<R>(f: impl for<'id> FnOnce(KernelPages<'id>) -> R) -> R {
        f(KernelPages(core::marker::PhantomData))
    }
}

impl Pages for KernelPages<'_> {
    type General = Self;
    #[inline(always)]
    fn general(&self) -> &Self {
        self
    }
    // Keep a fixed boundary for its start-up/fork hot-text key (off the hot paths: the call is free).
    #[inline(never)]
    fn map(&self, len: usize, align: usize, _node: Option<u32>) -> Option<usize> {
        // Over-map by the alignment and cut the ends off, so that the range is aligned.
        let slack = if align > PAGE { align } else { 0 };
        let total = len.checked_add(slack)?;
        // The `Region` is dropped, which leaks the mapping on purpose: the heap owns it by
        // address from here on and releases it through `raw`.
        let Some(base) = CSys.mmap(0, total, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, None, 0).map_or_else(|e| map_plain(e, 0, total, PROT_READ | PROT_WRITE, 0), |r| Some(r.addr())) else {
            // The over-mapping may not fit under an address-space limit (T14): an aligned range
            // without the slack, found from where the kernel would place `len` bytes.
            return if slack > 0 { map_aligned_exactly(0, len, align) } else { None };
        };
        let addr = base.checked_next_multiple_of(align.max(PAGE))?;
        let head = addr.saturating_sub(base);
        if head > 0 {
            let _ = raw::munmap(base, head);
        }
        let tail = total.saturating_sub(head).saturating_sub(len);
        if tail > 0 {
            let _ = raw::munmap(addr.saturating_add(len), tail);
        }
        Some(addr)
    }
    fn map_room(&self, head: usize, len: usize, room: usize, align: usize, _node: Option<u32>) -> Option<usize> {
        // Over-map by the room and the alignment (address space only, never touched), keep
        // `head + len` bytes with the aligned address after `head`, and cut the rest off: the
        // room above the kept part was free a moment ago, and the kernel places later mappings
        // at the top of that gap first, so the mapping can usually grow in place.
        let total = head.checked_add(room.max(len))?.checked_add(align)?;
        let Some(base) = CSys.mmap(0, total, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, None, 0).map_or_else(|e| map_plain(e, 0, total, PROT_READ | PROT_WRITE, 0), |r| Some(r.addr())) else {
            // Under an address-space limit the over-mapping may not fit (T14).
            return map_aligned_exactly(head, len, align);
        };
        let addr = base.checked_add(head)?.checked_next_multiple_of(align.max(PAGE))?;
        let start = addr.saturating_sub(head);
        if start > base {
            let _ = raw::munmap(base, start.saturating_sub(base));
        }
        let (end, top) = (addr.saturating_add(len), base.saturating_add(total));
        if top > end {
            let _ = raw::munmap(end, top.saturating_sub(end));
        }
        Some(addr)
    }
    fn grow(&self, addr: usize, len: usize, _node: Option<u32>) -> bool {
        use niji_kernel::uapi::MAP_FIXED_NOREPLACE;
        let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | MAP_FIXED_NOREPLACE;
        let Some(got) = CSys.mmap(addr, len, PROT_READ | PROT_WRITE, flags, None, 0).map_or_else(|e| map_plain(e, addr, len, PROT_READ | PROT_WRITE, MAP_FIXED_NOREPLACE), |r| Some(r.addr())) else { return false };
        if got != addr {
            // A kernel without MAP_FIXED_NOREPLACE (before 4.17) takes the address as a hint.
            let _ = raw::munmap(got, len);
            return false;
        }
        true
    }
    fn unmap(&self, addr: usize, len: usize) {
        let _ = raw::munmap(addr, len);
    }
    fn discard(&self, addr: usize, len: usize) {
        let _ = raw::madvise_dontneed(addr, len);
    }
    fn remap(&self, addr: usize, old_len: usize, new_len: usize) -> Option<usize> {
        raw::mremap(addr, old_len, new_len).ok()
    }
    fn wipe(&self, addr: usize, len: usize) {
        // The whole mapping of a secure block that `free` (or `realloc` moving it) has just
        // claimed (D-X.11): mapped read-write by `map`, owned by that call alone, unmapped
        // right after; nothing references it.
        // UNSAFE(slice): the secure block's mapping becomes the slice that is zeroed.
        #[allow(unsafe_code)]
        // SAFETY: see above.
        let block = unsafe { crate::conv::buf_mut(core::ptr::with_exposed_provenance_mut(addr), len) };
        if let Ok(b) = block {
            #[cfg(feature = "selftest")]
            let watched = crate::selftest::wipe_before(addr, b);
            crate::conv::secure_zero(b);
            #[cfg(feature = "selftest")]
            crate::selftest::wipe_after(watched, b);
        }
    }
    fn exclude_from_dumps(&self, addr: usize, len: usize) {
        let _ = raw::madvise_dontdump(addr, len);
    }
    fn no_huge(&self, addr: usize, len: usize) {
        // D-3.36: advice; `EINVAL` without transparent huge pages leaves the range as it was.
        let _ = raw::madvise(addr, len, i32::try_from(niji_kernel::uapi::MADV_NOHUGEPAGE).unwrap_or(0));
    }
    fn huge(&self, addr: usize, len: usize) {
        let _ = raw::madvise(addr, len, i32::try_from(niji_kernel::uapi::MADV_HUGEPAGE).unwrap_or(0));
    }
    // Out of line: the one entry every node read of the heap passes (`OwnPages`
    // calls it too); the hot-text tracer answers it from its virtual topology
    // (tools/hottext/trace_gdb.py), since the rseq area's `node_id` has no entry of its own.
    #[inline(never)]
    fn shard(&self) -> usize {
        node_hint()
    }
    fn allowed_nodes(&self) -> usize {
        // The answer read at start-up (D-3.27); asked here only in a process libniji's start
        // code did not start (the heap asks once per process, D-3.20).
        match NODES.load(Relaxed) {
            0 => ask_nodes(),
            n => n,
        }
    }
    fn cache_slot(&self) -> Option<&AtomicUsize> {
        crate::thread::heap_cache_slot_for_pages(self)
    }
    #[inline(always)]
    fn cache_word(&self) -> usize {
        // D-X.60: the block's word only in a process the runtime started; elsewhere 0x90 is
        // another library's word, and the registry's. One out-of-line call (the general paths
        // only: the fast paths take `OwnPages`, one `%fs`-relative load).
        crate::thread::heap_cache_word()
    }
    fn address_limit(&self) -> Option<usize> {
        // The answer read at start-up (D-3.27); asked here only in a process libniji's start
        // code did not start.
        let l = match AS_LIMIT.load(Relaxed) {
            0 => ask_address_limit(),
            l => l,
        };
        (l != usize::MAX).then_some(l)
    }
    fn words(&self, addr: usize, n: usize) -> &[AtomicU64] {
        // The heap passes only its metadata ranges (segment records, the large table): parts
        // of private anonymous read-write mappings it made with `map` and never unmaps or hands
        // out, 8-aligned, with `n` words inside; every access is atomic.
        // UNSAFE(allocator): the allocator's own metadata becomes atomic words.
        #[allow(unsafe_code)]
        // SAFETY: see above.
        unsafe {
            core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicU64>(addr), n)
        }
    }
}

/// D-X.60: [`KernelPages`] for the paths [`DEBUG`]'s word has already cleared: that word holds
/// [`malloc_debug::FOREIGN`] until the runtime takes the process (`thread::init_initial`), so
/// a path reached with the word clear runs in a process the runtime started, where 0x90 of the
/// calling thread's block is libniji's, and the cache word is read with no further test (the
/// heap fast paths pay nothing for the foreign case). Everything else is [`KernelPages`]'s,
/// including the heap's slow paths (`alloc_slow`, `free_slow`, `resize_held`) even with the word
/// clear: one copy of each, the one start-up already runs ([`Pages::General`] is
/// [`KernelPages`], so `Heap::alloc`/`free`/`resize` reached through the plain `c_*` paths call
/// the same slow paths). Their second copies for this type were about 6 KiB of text ahead of the
/// 32 KiB-aligned string kernels and, with the inlined `errno` test, moved those kernels and the
/// text after them by 32 KiB (the coreutils-shaped program 51 faults against 50, Skylake-SP).
pub struct OwnPages<'id>(KernelPages<'id>);

#[inline(always)]
fn with_own_pages<R>(f: impl for<'id> FnOnce(&OwnPages<'id>) -> R) -> R {
    let own = OwnPages(KernelPages(core::marker::PhantomData));
    f(&own)
}

/// `len` bytes at a multiple of `align` without mapping `len + align` first (T14): the kernel
/// picks where `len` bytes go; if that is not aligned, the aligned addresses just above and just
/// below are tried with `MAP_FIXED_NOREPLACE` (never replacing a mapping).
/// With `head`: `head + len` bytes whose address plus `head` is the multiple (the address
/// returned), as [`Pages::map_room`] places them.
/// The gap the kernel picks may hold `head + len` bytes but no aligned range (a gap just above
/// another segment, issue #21 under `ulimit -v`): both candidates are then taken. That gap is
/// blocked with one-page `PROT_NONE` mappings (never replacing one) so that no free piece of
/// it fits, and the kernel is asked again, at most [`EXACT_ROUNDS`] times; the blockers are
/// removed before returning. Off every hot path: reached only when the over-mapping is refused.
#[cold]
#[inline(never)]
fn map_aligned_exactly(head: usize, len: usize, align: usize) -> Option<usize> {
    use niji_kernel::uapi::PROT_NONE;
    let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE;
    let total = head.checked_add(len)?;
    // Blockers a page apart by at most `total` leave every free piece of the gap below `total`.
    let step = (total & !(PAGE - 1)).max(PAGE);
    let mut blockers = [0usize; EXACT_ROUNDS * EXACT_BLOCKERS];
    let mut held = 0usize;
    let mut found = None;
    for _ in 0..EXACT_ROUNDS {
        let Some(probe) = CSys.mmap(0, total, PROT_READ | PROT_WRITE, flags, None, 0).map_or_else(|e| map_plain(e, 0, total, PROT_READ | PROT_WRITE, 0), |r| Some(r.addr())) else { break };
        let Some(after_head) = probe.checked_add(head) else { break };
        if after_head.checked_rem(align) == Some(0) {
            found = Some(after_head);
            break;
        }
        let _ = raw::munmap(probe, total);
        let Some(up) = after_head.checked_next_multiple_of(align) else { break };
        let Some(down) = up.checked_sub(align) else { break };
        found = [up, down].into_iter().find_map(|a| map_fixed_noreplace(a.checked_sub(head)?, total, PROT_READ | PROT_WRITE).map(|_| a));
        if found.is_some() {
            break;
        }
        // Something is mapped in [down - head, probe) and in [probe + total, up + len) (the
        // probe's own range was free), so the probe's gap lies inside (down - head, up + len).
        let (Some(from), Some(to)) = (down.checked_sub(head), up.checked_add(len)) else { break };
        let from = from & !(PAGE - 1);
        if to.saturating_sub(from).div_ceil(step) > EXACT_BLOCKERS {
            break;
        }
        // `from` itself is at or below that lower mapped page, outside the gap: start a step up.
        let mut at = from.saturating_add(step);
        while at < to {
            if let Some(b) = map_fixed_noreplace(at, PAGE, PROT_NONE)
                && let Some(slot) = blockers.get_mut(held) {
                    *slot = b;
                    held = held.saturating_add(1);
                }
            at = at.saturating_add(step);
        }
    }
    for &b in blockers.get(..held).unwrap_or(&[]) {
        let _ = raw::munmap(b, PAGE);
    }
    found
}

/// Gaps [`map_aligned_exactly`] asks the kernel for before it gives up.
const EXACT_ROUNDS: usize = 8;
/// Bound on a round's blockers: `(align + head + len) / (head + len)` rounded up (one more than
/// it places): 2 for a whole segment, 5 for a first segment's [`Pages::map_room`], 9 for a later
/// segment's (metadata and 8 slabs, 2304 KiB); a gap needing more is not blocked. A bound of 8
/// leaves a later segment without an aligned range under an address-space limit, forcing
/// per-request mappings (D-3.25).
const EXACT_BLOCKERS: usize = 9;

/// `len` bytes mapped with `prot` at exactly `start`, never replacing a mapping.
fn map_fixed_noreplace(start: usize, len: usize, prot: u32) -> Option<usize> {
    use niji_kernel::uapi::MAP_FIXED_NOREPLACE;
    let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | MAP_FIXED_NOREPLACE;
    let got = CSys.mmap(start, len, prot, flags, None, 0).map_or_else(|e| map_plain(e, start, len, prot, MAP_FIXED_NOREPLACE), |r| Some(r.addr()))?;
    if got == start {
        Some(got)
    } else {
        // A kernel without MAP_FIXED_NOREPLACE (before 4.17) takes the address as a hint.
        let _ = raw::munmap(got, len);
        None
    }
}

/// A heap mapping refused with `err`: [`raw::map_plain`] (D-3.27). Off every hot path.
#[cold]
#[inline(never)]
fn map_plain(err: Errno, hint: usize, len: usize, prot: u32, extra: u32) -> Option<usize> {
    raw::map_plain(err, hint, len, i32::try_from(prot).unwrap_or(0), i32::try_from(extra).unwrap_or(0)).ok()
}

niji_kernel::phase! { startup(heap), zeroed;
    /// The process's address-space limit as the heap sees it (`RLIMIT_AS`, T14; D-3.27): 0 until read,
    /// `usize::MAX` for none, otherwise the limit in bytes. Read at start-up ([`read_at_start`]) and
    /// kept by libniji's own `setrlimit` and `prlimit` ([`note_address_limit`]), so that after
    /// start-up the heap asks the kernel nothing an allocator is not expected to ask: a program may
    /// put itself under a seccomp filter that kills `prlimit64` before its first allocation. A limit
    /// another process sets with `prlimit(1)` reaches the heap at the next start; until then the heap
    /// sizes its registries for the limit it knows, and a mapping the real limit refuses takes the
    /// paths it takes under any limit.
    static AS_LIMIT: AtomicUsize = AtomicUsize::new(0);
}

niji_kernel::phase! { startup(heap), zeroed;
    /// Whether the process may allocate on more than one NUMA node (D-3.20 as amended by D-3.27): 1
    /// for one, above 1 for several ([`raw::allowed_node_count`] stops at 2); 0 until read at
    /// start-up ([`read_at_start`]), for the reason [`AS_LIMIT`] gives (`get_mempolicy`).
    static NODES: AtomicUsize = AtomicUsize::new(0);
}

/// `RLIMIT_AS` (9) in [`AS_LIMIT`]'s form; a refusal is no limit, as `RLIM_INFINITY` is.
fn ask_address_limit() -> usize {
    CSys.prlimit(0, 9, None).map_or(usize::MAX, |l| limit_word(l.cur))
}

/// A `RLIMIT_AS` value in [`AS_LIMIT`]'s form (never 0, the unread mark).
fn limit_word(cur: u64) -> usize {
    if cur == u64::MAX { usize::MAX } else { usize::try_from(cur).unwrap_or(usize::MAX - 1).clamp(1, usize::MAX - 1) }
}

/// One system call (D-3.20). A mask too small for the machine's nodes means many; no NUMA
/// support (or any other refusal) means one.
fn ask_nodes() -> usize {
    match raw::allowed_node_count() {
        Ok(n) => usize::try_from(n).unwrap_or(usize::MAX).max(1),
        Err(Errno::EINVAL) => usize::MAX,
        Err(_) => 1,
    }
}

/// At process start (`crate::runtime`), before any code of the program runs and so before it can
/// install a filter: the two answers the heap needs from calls a sandbox does not expect of an
/// allocator (D-3.27).
pub(crate) fn read_at_start() {
    AS_LIMIT.store(ask_address_limit(), Relaxed);
    NODES.store(ask_nodes(), Relaxed);
}

/// The process set its own `RLIMIT_AS` soft limit to `cur` through libniji (`setrlimit`,
/// `prlimit` naming itself): the heap's copy follows (D-3.27). Left unread in a process libniji's
/// start code did not start: there the heap asks the kernel each time.
pub(crate) fn note_address_limit(cur: u64) {
    if AS_LIMIT.load(Relaxed) != 0 {
        AS_LIMIT.store(limit_word(cur), Relaxed);
    }
}

niji_kernel::phase! { startup(heap), zeroed;
    /// Whether the kernel fills the rseq area's `node_id` (D-3.21): asked of the auxiliary vector
    /// once (0: not yet, 1: no, 2: yes).
    static RSEQ_NODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
}

/// The calling thread's node from the rseq area libniji registered for it (D-3.21), `None` when
/// libniji does not own the thread's registration or the kernel does not fill `node_id` (its
/// `AT_RSEQ_FEATURE_SIZE` is absent or too small for the field). A plain load, no system call.
pub fn rseq_node() -> Option<usize> {
    crate::thread::with_own_rseq(|area| {
        let filled = match RSEQ_NODE.load(Relaxed) {
            0 => {
                let yes = niji_kernel::uapi::Rseq::node_id_filled(
                    crate::process::auxval(niji_kernel::uapi::AT_RSEQ_FEATURE_SIZE),
                    niji_rt::thread::RSEQ_SIZE,
                );
                RSEQ_NODE.store(if yes { 2 } else { 1 }, Relaxed);
                yes
            }
            v => v == 2,
        };
        filled.then(|| usize::try_from(area.node_id()).unwrap_or(0))
    })
    .flatten()
}

/// Whether libniji registered the calling thread's rseq area, so its `node_id` is libniji's to read
/// (D-3.21). A thread another C library registered (or none did) answers false.
pub fn rseq_owned() -> bool {
    crate::thread::with_own_rseq(|_| ()).is_some()
}

/// The calling thread's NUMA node (D-3.12), asked only when the heap chooses a cache or a
/// slab and only when more than one node is allowed (D-3.20): the rseq area's `node_id` when
/// libniji registered the thread's area and the kernel fills it (D-3.21), otherwise the vDSO
/// `getcpu` (no system call), remembered in the thread block as node + 1 for the next slow
/// path. A thread that migrates is noticed at its next slow path.
fn node_hint() -> usize {
    // D-X.60: the calling thread's words (0x98 is another library's in a block it made).
    crate::thread::with_words(|tb| {
        if let Some(n) = rseq_node() {
            tb.node.store(u32::try_from(n).unwrap_or(0).saturating_add(1), Relaxed);
            return n;
        }
        match CSys.getcpu() {
            Ok((_, node)) => {
                tb.node.store(node.saturating_add(1), Relaxed);
                usize::try_from(node).unwrap_or(0)
            }
            Err(_) => usize::try_from(tb.node.load(Relaxed).saturating_sub(1)).unwrap_or(0),
        }
    })
}

/// The token for the heap's block entries (`niji_rt::cap`, D-22.38), made here and only here
/// (`alloc-grant`). Every allocating function of this module that other code calls takes an
/// `Alloc` of its caller's; only the Rust global allocator ([`Niji`]) uses `A` without one.
const A: Alloc<'static> = Alloc::assume();

/// The right to allocate, for an exported entry whose C contract lets it allocate (D-22.38).
/// The `alloc-grant` static check allows a call only in an `export!` body, and not in an
/// async-signal-safe entry's, `fork`'s, `_Fork`'s or the loader's; the code below an entry gets
/// the token as a parameter, so code no entry handed one (a `fork` child's resets, a signal
/// handler's path) cannot reach the allocating functions.
#[inline(always)]
pub(crate) const fn grant() -> Alloc<'static> {
    A
}

/// A token for the crate's unit tests (absent from every other build).
#[cfg(test)]
pub(crate) const fn test_grant() -> Alloc<'static> {
    A
}

/// Scoped heap context for internal callers.
#[inline(always)]
fn with_ctx_internal<R>(f: impl for<'a, 'id> FnOnce(&Ctx<'a, CSys, KernelPages<'id>>) -> R) -> R {
    KernelPages::with(|pages| {
        let c = Ctx::new(&HEAP, &CSys, pages, A);
        f(&c)
    })
}

/// Scoped [`OwnPages`] heap context for the plain `c_*` paths reached with [`DEBUG`]'s word clear.
#[inline(always)]
fn with_own_ctx<R>(f: impl for<'a, 'id> FnOnce(&Ctx<'a, CSys, OwnPages<'id>>) -> R) -> R {
    with_own_pages(|own| {
        let c = Ctx::new(&HEAP, &CSys, own, A);
        f(&c)
    })
}

/// Run `f` with a scoped heap context for a caller holding the right to allocate.
#[inline(always)]
pub(crate) fn with_ctx<R>(_: Alloc<'_>, f: impl for<'a, 'id> FnOnce(&Ctx<'a, CSys, KernelPages<'id>>) -> R) -> R {
    with_ctx_internal(f)
}

/// Release a block from the heap (`malloc_compat::free`); releasing needs no token.
pub(crate) fn release(what: &str, addr: usize) {
    checked(what, with_ctx_internal(|c| malloc_compat::free(c, addr)));
}

/// A block of `32` bytes at 16 for `__cxa_thread_atexit_impl`'s record ([`crate::process`]).
pub(crate) fn thread_atexit_block(_: Alloc<'_>) -> Option<niji_rt::heap::Block> {
    KernelPages::with(|pages| HEAP.alloc(A, &CSys, pages, 32, 16))
}

/// The block-level misuse C leaves undefined: a diagnostic and abort (S4), in glibc's words.
pub fn misuse(what: &str, m: Misuse) -> ! {
    let msg: &[u8] = match m {
        Misuse::InvalidPointer => b"(): invalid pointer\n",
        Misuse::DoubleFree => b"(): double free detected\n",
    };
    let _ = CSys.write(Fd::STDERR, what.as_bytes());
    let _ = CSys.write(Fd::STDERR, msg);
    crate::ret::abort()
}

/// The value of a heap call, or [`misuse`].
pub fn checked<T>(what: &str, r: Result<T, Misuse>) -> T {
    match r {
        Ok(v) => v,
        Err(m) => misuse(what, m),
    }
}

/// Make room for `len` more bytes in the obstack's current object (`_obstack_newchunk`'s
/// growth: the object moves to a new chunk).
pub(crate) fn obstack_grow_room(_: Alloc<'_>, o: &mut niji_abi::layout::struct_obstack, len: usize) {
    // UNSAFE(slice): the obstack's chunks are memory its own functions handed to it.
    #[allow(unsafe_code)]
    // SAFETY: the obstack's chunk and object addresses are its own allocations (§3.4).
    unsafe {
        crate::conv::with_ctext_copy(|mem, copy| {
            niji_legacy::obstack::obstack_newchunk(o, len, mem, crate::conv::CCalls, copy, obstack_handler());
        });
    }
}

/// The current `obstack_alloc_failed_handler`.
pub fn obstack_handler() -> usize {
    crate::data::obstack_alloc_failed_handler.load(core::sync::atomic::Ordering::Relaxed).expose_provenance()
}

/// The default `obstack_alloc_failed_handler`: report and terminate with `obstack_exit_failure`.
pub extern "C" fn default_obstack_failure() {
    let _ = CSys.write(Fd::STDERR, niji_legacy::obstack::EXHAUSTED);
    CSys.exit_group(crate::data::obstack_exit_failure.load(core::sync::atomic::Ordering::Relaxed))
}

/// Rust's global allocator in the libresolv product: the caller allocator
/// (`malloc` through the symbol), so libresolv.so.2 holds no heap of its own. Blocks are at most
/// 16-aligned (`malloc`'s alignment); a larger alignment fails (null), which the fallible
/// containers report as `ENOMEM`.
#[cfg(feature = "libresolv")]
pub struct LibresolvAlloc;

#[cfg(feature = "libresolv")]
// UNSAFE(allocator): implementing `GlobalAlloc` for the libresolv product.
// SAFETY: blocks come from `malloc`/`calloc`/`realloc`, which never hand out overlapping live
// blocks and honour sizes up to the 16-byte alignment checked here; null on exhaustion.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for LibresolvAlloc {
    // UNSAFE(allocator): the trait's required method.
    #[allow(unsafe_code)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 { core::ptr::null_mut() } else { crate::caller_alloc::caller_malloc(layout.size().max(1)).cast() }
    }

    // UNSAFE(allocator): the trait's required method; `ptr` came from `alloc` (the trait's contract).
    #[allow(unsafe_code)]
    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        crate::caller_alloc::caller_free(ptr.cast());
    }

    // UNSAFE(allocator): the trait's provided method, overridden (one `calloc`).
    #[allow(unsafe_code)]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 { core::ptr::null_mut() } else { crate::caller_alloc::caller_calloc(layout.size().max(1), 1).cast() }
    }

    // UNSAFE(allocator): the trait's provided method, overridden (one `realloc`); `ptr` came from `alloc`.
    #[allow(unsafe_code)]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if layout.align() > 16 { core::ptr::null_mut() } else { crate::caller_alloc::caller_realloc(ptr.cast(), new_size.max(1)).cast() }
    }
}

/// Rust's global allocator in the products (`#[global_allocator]` is set by the product
/// crate): the same heap, with sizes and alignments from `Layout`.
pub struct Niji;

// UNSAFE(allocator): implementing `GlobalAlloc` is the allocator category itself.
// SAFETY: blocks come from `HEAP`, which never hands out overlapping live blocks, honours the
// layout's size and alignment, and returns null on exhaustion.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Niji {
    // UNSAFE(allocator): the trait's required method.
    #[allow(unsafe_code)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        core::ptr::with_exposed_provenance_mut(rust_alloc(A, layout.size(), layout.align()))
    }

    // UNSAFE(allocator): the trait's required method.
    #[allow(unsafe_code)]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // The alignment is a constant at nearly every call site, so the test folds away: an
        // over-aligned block is always the heap's own (D-X.156), the rest may be a replacement's.
        if layout.align() > ALIGN {
            rust_dealloc_private(ptr.expose_provenance(), layout.size());
        } else {
            rust_dealloc(ptr.expose_provenance(), layout.size());
        }
    }

    // UNSAFE(allocator): the trait's provided method, overridden.
    #[allow(unsafe_code)]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        core::ptr::with_exposed_provenance_mut(rust_alloc_zeroed(A, layout.size(), layout.align()))
    }

    // UNSAFE(allocator): the trait's provided method, overridden.
    #[allow(unsafe_code)]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        core::ptr::with_exposed_provenance_mut(rust_realloc(A, ptr.expose_provenance(), layout.size(), layout.align(), new_size))
    }
}

// ------------------------------------------------------------------------------ internal routing
//
// D-X.156: when a program, an `LD_PRELOAD` library or a tool replaces the malloc
// family, the library's own allocations at most `ALIGN`-aligned go through the replacement.
// The ordinary path makes no test of its own for it. One word,
// `RESERVE_LAST`, carries it, read only where the paths already made a test:
// * in the release and resize paths it is the reserve's bound: the largest offset from the
//   reserve's base sent to the reserve's branch. `usize::MAX` (routed) sends every block they
//   name there, where `release_cold` hands it to the replacement's `free` (the reserve's own
//   blocks stay the reserve's);
// * in the allocation paths it gates the fast path's read of the thread's heap cache word, in
//   place of the test of whose thread block it is (`thread::heap_cache_word`, D-X.60): at
//   `RESERVE_OPEN`, set once `open_own_fast` ran in a process the runtime started and nothing was
//   routed, the fast path reads the word directly (`OwnPages`, as `malloc`'s); at any other value
//   the cache word is withheld from the library's own allocations and they take
//   `rust_alloc_gated`, where the routing test is.
// Its three states: `RESERVE_OPEN + 1` (closed: before `thread::init_initial`, and for good in a
// process another library started), `RESERVE_OPEN` (open), at least `usize::MAX - 1` (routed).
// Both bounds below the routed state cover every block the reserve hands out (`reserve_alloc`
// starts each at a multiple of 8 from its page-aligned base, so at an offset of at most
// `RESERVE - 8`) and no byte past it. `route_internal` (in `early_init`) and `open_own_fast` (in
// `thread::init_initial`) are the only writers; both run at most once, on the initial thread,
// before any other thread exists.
// A static program's route is decided by its link (D-X.156, keyed on `realloc`):
// the word starts at `caller_alloc::REALLOC_OWN_ADDR`,
// with no arithmetic on it (rustc 1.99 drops an offset outside the symbol's object from a constant
// initialiser: `&SYM - 1` became `&SYM`, and LLVM may treat such an offset as poison). libc.a
// defines `realloc` only in a member of its own, a `jmp` to the library's `realloc` that also
// defines `REALLOC_OWN` as `RESERVE_OPEN + 1`, the closed state (`cargo xtask so`,
// `REALLOC_MEMBER`): a program that does not define `realloc` pulls that member and starts closed,
// as every dynamic start does (libc.so.6's link defines the same value); in one that defines it
// (every replacement of the family the GNU C Library manual describes provides `realloc`) the
// static anchor's weak all-ones definition stands (machine/entry.S) and the start is routed. No
// instruction runs for the decision; `open_own_fast` then subtracts one as in every start.

/// [`RESERVE_LAST`] with the allocation fast path open: the offset of the last 8-byte slot of the
/// reserve.
const RESERVE_OPEN: usize = RESERVE - 8;

/// [`REALLOC_OWN_ADDR`](crate::caller_alloc::REALLOC_OWN_ADDR) where libc.a's `realloc` member
/// or libc.so.6 defines it: the closed state. `cargo xtask so` gives the link this value
/// (`REALLOC_OWN_VALUE` in xtask so; an xtask so test reads this line).
#[cfg(feature = "runtime")]
const REALLOC_OWN_VALUE: usize = 0xfff9;
#[cfg(feature = "runtime")]
const _: () = assert!(REALLOC_OWN_VALUE == RESERVE_OPEN + 1);

/// [`RESERVE_LAST`]'s initial value: [`REALLOC_OWN_ADDR`](crate::caller_alloc::REALLOC_OWN_ADDR) (above).
#[cfg(feature = "runtime")]
const RESERVE_FIRST: *mut u8 = crate::caller_alloc::REALLOC_OWN_ADDR;
/// [`RESERVE_LAST`]'s initial value outside the libc product: closed.
#[cfg(not(feature = "runtime"))]
const RESERVE_FIRST: *mut u8 = core::ptr::without_provenance_mut(RESERVE_OPEN + 1);

niji_kernel::phase! { startup(heap);
    /// The largest offset from the reserve's base that the release path sends to the reserve's
    /// branch, and the allocation fast path's gate (the states above).
    static RESERVE_LAST: RouteWord = RouteWord(AtomicPtr::new(RESERVE_FIRST));
}

/// [`RESERVE_LAST`]'s type: a pointer only so that the link can give its initial value, used as
/// the integer it holds. Read through [`RouteWord::as_ptr`] as a `usize` (a pointer's bytes read
/// as an integer are its address, without provenance): an integer compare keeps the allocation
/// fast path laid out as before the word became a pointer (LLVM predicts a pointer equality
/// false and moved the fast path behind a taken branch).
#[repr(transparent)]
struct RouteWord(AtomicPtr<u8>);

impl RouteWord {
    /// The word's storage as an integer.
    #[inline(always)]
    const fn as_ptr(&self) -> *mut usize {
        self.0.as_ptr().cast()
    }
}

/// Route the library's own allocations through the replacing malloc family from here on
/// (`caller_alloc::decide_route`, once, in `early_init`, before any thread exists).
pub(crate) fn route_internal() {
    RESERVE_LAST.0.store(core::ptr::without_provenance_mut(usize::MAX), Relaxed);
}

/// Open the fast path of the library's own allocations unless they are routed:
/// `thread::init_initial`, once, when the runtime owns the initial thread's block. One
/// subtraction whatever the state: closed becomes [`RESERVE_OPEN`], routed stays above the
/// reserve (`usize::MAX - 1`). At most once per process (each `runtime::start` instance calls
/// `init_initial` once): a second call would close the fast path and cut the reserve's last slot
/// from the release bound.
#[inline(always)]
// The workspace's rust-version is 1.95 (D-X.185); clippy.toml's msrv (1.85) only limits suggestions.
#[allow(clippy::incompatible_msrv)]
pub(crate) fn open_own_fast() {
    RESERVE_LAST.0.fetch_byte_sub(1, Relaxed);
}

/// Whether the library's own allocations are routed ([`route_internal`] ran).
#[inline(always)]
pub(crate) fn routed() -> bool {
    reserve_last() > RESERVE
}

/// Whether the library's own allocations take the fast path through the thread block's cache
/// word ([`open_own_fast`] ran and nothing is routed).
#[inline(always)]
fn own_fast_open() -> bool {
    reserve_last() == RESERVE_OPEN
}

/// [`RESERVE_LAST`] as a plain read, not an atomic load, so the paths' tests take it as a memory
/// operand (D-X.156).
#[inline(always)]
fn reserve_last() -> usize {
    // UNSAFE(process-flag): a write-once routing bound and gate, read without an atomic.
    #[allow(unsafe_code)]
    // UNSAFE(process-flag) SAFETY: `route_internal` and `open_own_fast` are the only writers of
    // `RESERVE_LAST`; each runs at most once, on the initial thread (`early_init`,
    // `thread::init_initial`), before the runtime or the program creates any other thread; every
    // later thread starts after those stores (thread creation orders them) and a fork child copies
    // the settled word, so no store runs concurrently with this read (no data race). The pointer
    // is a static's (its initial value the link's), valid and aligned for a `usize` (RouteWord).
    unsafe {
        *RESERVE_LAST.as_ptr()
    }
}

/// A block for the library's own use from the replacing allocator: `malloc` or, zeroed,
/// `calloc` through the symbols. 0 when the replacement has none: the library's fallible
/// collections then report `ENOMEM`, so a replacement that fails a call makes the call that
/// needed it fail, as with the reference. The reserve is not used: it stands in for libniji's own
/// heap only. Out of line and cold: only a process with a replacement gets here.
#[cold]
#[inline(never)]
fn routed_alloc(size: usize, zero: bool) -> usize {
    let p = if zero { caller_alloc::calloc(size.max(1), 1) } else { caller_alloc::malloc(size.max(1)) };
    p.expose_provenance()
}

/// `size` bytes, 16-aligned, from the reserve once routed (0 when not routed or the reserve is
/// full): for the one record the library must make even when the replacing allocator refuses, a
/// standard stream's slot (D-12.17, T22: a program out of memory can still report). Without
/// routing the library's allocations reach the reserve by themselves. Such a block is never
/// released (a standard stream's slot stays), so it never reaches the replacement's `free`.
#[cold]
#[inline(never)]
pub(crate) fn routed_reserve(_: Alloc<'_>, size: usize) -> *mut core::ffi::c_void {
    let a = if routed() { reserve_alloc(size, 16) } else { 0 };
    core::ptr::with_exposed_provenance_mut(a)
}

/// The release path's reserve test with the routing bound ([`RESERVE_LAST`]): true for a block
/// of the reserve, and for every block once routed.
#[inline(always)]
fn reserve_or_routed(addr: usize) -> bool {
    addr.wrapping_sub(reserve_base()) <= reserve_last()
}

/// [`rust_dealloc`] for a block [`reserve_or_routed`] names: the reserve's own block back to the
/// reserve, any other (only once routed) to the replacement's `free`. Cold: the reserve serves
/// only when the heap is exhausted.
#[cold]
#[inline(never)]
fn release_cold(addr: usize, size: usize) {
    if !reserve_free(addr, size) {
        caller_alloc::free(core::ptr::with_exposed_provenance_mut(addr));
    }
}

/// [`libniji`]'s `alloc`: `size` bytes at `align` (a power of two) from [`HEAP`], else from the
/// reserve; 0 without memory. Once routed, a block at most [`ALIGN`]-aligned comes from the
/// replacement ([`routed_alloc`]).
pub fn rust_alloc(_: Alloc<'_>, size: usize, align: usize) -> usize {
    if own_fast_open() {
        if let Some(b) = with_own_pages(|own| Heap::alloc_fast(A, own, size, align)) {
            return b.addr;
        }
        return rust_alloc_slow(size, align);
    }
    rust_alloc_gated(size, align, false)
}

/// [`rust_alloc`] past its fast path: the heap's slow path, else the reserve. Out of line, so
/// that `rust_alloc` stays small (the callers that inline it keep their constant alignment).
#[inline(never)]
fn rust_alloc_slow(size: usize, align: usize) -> usize {
    KernelPages::with(|pages| HEAP.alloc_slow(A, &CSys, pages, size, align)).map_or_else(|| reserve_alloc(size, align), |b| b.addr)
}

/// [`libniji`]'s `alloc_zeroed`: as [`rust_alloc`], zeroed; a block the heap reports as already
/// zero (fresh pages) is not written again, as `calloc` does.
pub fn rust_alloc_zeroed(_: Alloc<'_>, size: usize, align: usize) -> usize {
    if own_fast_open() {
        if let Some(b) = with_own_pages(|own| Heap::alloc_fast(A, own, size, align)) {
            zero_fresh(b.addr, size);
            return b.addr;
        }
        return rust_alloc_zeroed_slow(size, align);
    }
    rust_alloc_gated(size, align, true)
}

/// [`rust_alloc_zeroed`] past its fast path, as [`rust_alloc_slow`].
#[inline(never)]
fn rust_alloc_zeroed_slow(size: usize, align: usize) -> usize {
    zeroed_or_reserve(KernelPages::with(|pages| HEAP.alloc_slow(A, &CSys, pages, size, align)), size, align)
}

/// [`rust_alloc`] and [`rust_alloc_zeroed`] while their fast path is closed: through the
/// replacement once routed (at most [`ALIGN`]-aligned), else the heap with the cache word read
/// as the general paths read it (whose thread block it is, D-X.60).
#[inline(never)]
fn rust_alloc_gated(size: usize, align: usize, zero: bool) -> usize {
    if align <= ALIGN && routed() {
        return routed_alloc(size, zero);
    }
    let b = KernelPages::with(|pages| HEAP.alloc(A, &CSys, pages, size, align));
    if zero {
        zeroed_or_reserve(b, size, align)
    } else {
        b.map_or_else(|| reserve_alloc(size, align), |b| b.addr)
    }
}

/// The zeroed block for [`rust_alloc_zeroed`] from the heap's answer `b`, else from the reserve.
#[inline(always)]
fn zeroed_or_reserve(b: Option<niji_rt::heap::Block>, size: usize, align: usize) -> usize {
    match b {
        Some(b) => {
            if !b.zeroed {
                zero_fresh(b.addr, size);
            }
            b.addr
        }
        None => {
            let a = reserve_alloc(size, align);
            if a != 0 {
                zero_fresh(a, size);
            }
            a
        }
    }
}

/// [`libniji`]'s `dealloc` of the block at `addr` that was allocated with `size` bytes at most
/// [`ALIGN`]-aligned (once routed, the replacement's block).
pub fn rust_dealloc(addr: usize, size: usize) {
    if reserve_or_routed(addr) {
        return release_cold(addr, size);
    }
    checked("free", KernelPages::with(|pages| HEAP.free(&CSys, pages, addr)));
}

/// [`libniji`]'s `dealloc` of a block allocated above [`ALIGN`]: always the heap's or the
/// reserve's, routed or not.
pub fn rust_dealloc_private(addr: usize, size: usize) {
    if !reserve_free(addr, size) {
        checked("free", KernelPages::with(|pages| HEAP.free(&CSys, pages, addr)));
    }
}

/// [`libniji`]'s `realloc`: the live block at `addr`, allocated with `size` bytes
/// at `align`, resized to `new_size` (> 0) bytes; its new address, or 0 without memory (the
/// block is then unchanged). A heap block at the heap's own alignment goes through
/// [`Heap::resize`], so a growth inside its size class stays in place and a large block moves by
/// `mremap`, instead of the trait's default allocate + copy + free. A block of the reserve, or
/// one with a larger alignment (`Heap::resize` moves at [`ALIGN`]), takes that default path;
/// so does a resize the heap has no memory for, so that the reserve still serves it. Once
/// routed, a block at most [`ALIGN`]-aligned takes the default path too, through the
/// replacement's `malloc` and `free`.
pub fn rust_realloc(_: Alloc<'_>, addr: usize, size: usize, align: usize, new_size: usize) -> usize {
    if align <= ALIGN && !reserve_or_routed(addr) {
        match KernelPages::with(|pages| HEAP.resize(A, &CSys, pages, addr, new_size, copy_blocks)) {
            Ok(Some(b)) => return b.addr,
            Ok(None) => {}
            Err(m) => misuse("realloc", m),
        }
    }
    let new = rust_alloc(A, new_size, align);
    if new != 0 {
        copy_blocks(addr, new, size.min(new_size));
        if align > ALIGN {
            rust_dealloc_private(addr, size);
        } else {
            rust_dealloc(addr, size);
        }
    }
    new
}

// ------------------------------------------------------------------------------ the reserve

/// Bytes of the reserve.
const RESERVE: usize = 64 << 10;

/// The library's own allocations when the heap is exhausted (T22): the short-lived vectors a
/// diagnostic needs (`printf`'s parsed format and arguments, `perror`'s line) come from here, so
/// that a program out of memory can still say so; so does a standard stream's slot when the
/// stream is first used then (`stdio`; kept for good, at most three). A stack: a block freed at
/// the top lowers it, and the whole reserve is free again when no block is live. Never used
/// while the heap serves. Static, never mapped at first use: it is there for the moment a
/// mapping fails (D-X.249).
/// Page-aligned: start-up code addresses its head, so it stays within one page regardless of
/// where preceding objects in `.lbss` end. The alignment costs at most 4 KiB of zero-filled
/// address space, no file bytes.
#[repr(C, align(4096))]
struct Reserve([AtomicU64; RESERVE / 8]);
static RESERVE_MEM: Reserve = Reserve([const { AtomicU64::new(0) }; RESERVE / 8]);
niji_kernel::phase! { startup(heap), zeroed;
    pub(crate) static RESERVE_LOCK: niji_rt::sync::RawMutex = niji_rt::sync::RawMutex::new();
}
niji_kernel::phase! { startup(heap), zeroed;
    /// The first free byte (an offset) and the number of live blocks.
    static RESERVE_TOP: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { startup(heap), zeroed;
    static RESERVE_LIVE: AtomicUsize = AtomicUsize::new(0);
}

fn reserve_base() -> usize {
    core::ptr::from_ref(&RESERVE_MEM.0).expose_provenance()
}

/// Whether `addr` is in the reserve.
fn in_reserve(addr: usize) -> bool {
    let base = reserve_base();
    addr >= base && addr < base.saturating_add(RESERVE)
}

/// `size` bytes at `align` from the reserve: their address, or 0.
fn reserve_alloc(size: usize, align: usize) -> usize {
    let _g = RESERVE_LOCK.lock(&CSys);
    let base = reserve_base();
    let top = RESERVE_TOP.load(Relaxed);
    let Some(start) = base.checked_add(top).and_then(|a| a.checked_next_multiple_of(align.max(8))) else { return 0 };
    let Some(end) = start.checked_add(size.max(1)) else { return 0 };
    if end > base.saturating_add(RESERVE) {
        return 0;
    }
    RESERVE_TOP.store(end.saturating_sub(base), Relaxed);
    RESERVE_LIVE.fetch_add(1, Relaxed);
    start
}

/// Free a block of the reserve (`false`: `addr` is not in it).
fn reserve_free(addr: usize, size: usize) -> bool {
    if !in_reserve(addr) {
        return false;
    }
    let base = reserve_base();
    let _g = RESERVE_LOCK.lock(&CSys);
    if RESERVE_LIVE.fetch_sub(1, Relaxed) == 1 {
        RESERVE_TOP.store(0, Relaxed);
    } else if addr.saturating_add(size.max(1)).saturating_sub(base) == RESERVE_TOP.load(Relaxed) {
        RESERVE_TOP.store(addr.saturating_sub(base), Relaxed);
    }
    true
}

// ------------------------------------------------------------------------------ the C family

niji_kernel::phase! { startup(heap);
    /// The C `malloc` family's debugging state (`niji_legacy::malloc_debug`; D-3.5):
    /// `M_PERTURB`, `mcheck`, `mtrace`. In the products (feature `export`) libniji's
    /// heap serves the process from its start, so the state starts as `VIRGIN` and `mcheck` can
    /// succeed before the first allocation; in a test build the host's allocator served the
    /// process first, so it is always too late there. A test build (`selftest` without `runtime`:
    /// the host started the process, so [`perturb_from_start`] never ran) starts with `ENVIRON`
    /// as well: its first call through the C family reads [`TEST_PERTURB`] ([`begin`]).
    /// Every build starts with [`malloc_debug::FOREIGN`] (D-X.60): until the runtime takes the
    /// process, the heap words of the thread blocks are not known to be libniji's, so every C entry
    /// takes its general path, whose pages ([`KernelPages`]) ask whose block it is.
    pub(crate) static DEBUG: Debug = Debug::new(
        malloc_debug::FOREIGN
            | (if cfg!(feature = "export") { malloc_debug::VIRGIN } else { 0 })
            | if cfg!(all(feature = "selftest", not(feature = "runtime"))) { malloc_debug::ENVIRON } else { 0 },
    );
}

/// The test builds' switch for `M_PERTURB`: decimal, as `MALLOC_PERTURB_`.
/// The test runner sets it so that every test poisons the blocks it frees and a read after
/// `free` sees the fill byte on every host, instead of whatever a reuse left there. Its own name,
/// not `MALLOC_PERTURB_`, so that the host's allocator (cargo, rustc) does not perturb too.
pub const TEST_PERTURB: &[u8] = b"NIJI_TEST_MALLOC_PERTURB";

/// [`Debug::begin`] for the debugging paths; in a test build the first one takes its settings
/// from the environment ([`malloc_debug::ENVIRON`]).
/// In the products (which never set `ENVIRON`) it is [`Debug::begin`] itself, so the
/// environment step is not compiled into them (`hot_text_products`).
#[inline(always)]
fn begin(allocating: bool) -> u32 {
    let f = DEBUG.begin(allocating);
    #[cfg(all(feature = "selftest", not(feature = "runtime")))]
    if f & malloc_debug::ENVIRON != 0 {
        return begin_environ(allocating);
    }
    f
}

/// [`begin`] the first time in a test build: [`TEST_PERTURB`] becomes `M_PERTURB`, then the
/// flags as they now are (`getenv` does not allocate; a call racing this one sees the flag
/// already taken and goes on with the settings as they are).
#[cfg(all(feature = "selftest", not(feature = "runtime")))]
#[cold]
#[inline(never)]
fn begin_environ(allocating: bool) -> u32 {
    if DEBUG.take_environ() {
        if let Some(v) = crate::process::getenv(TEST_PERTURB).and_then(|a| crate::strz::with_env_value(a, malloc_debug::perturb_value)) {
            DEBUG.set_perturb(i32::from(v));
        }
    }
    DEBUG.begin(allocating)
}

/// The memory [`DEBUG`] reads and writes: the guard, user and table bytes of heap blocks,
/// anchored to a rank-2 borrow scope so `&BlockMem` cannot promote to `'static`.
pub struct BlockMem<'id>(core::marker::PhantomData<fn(&'id ()) -> &'id ()>);

impl BlockMem<'_> {
    /// Run `f` with a scoped `BlockMem` witness that cannot escape or coerce to `'static`.
    #[inline(always)]
    pub fn with<R>(f: impl for<'id> FnOnce(&BlockMem<'id>) -> R) -> R {
        let mem = BlockMem(core::marker::PhantomData);
        f(&mem)
    }
}

impl Mem for BlockMem<'_> {
    fn words(&self, addr: usize, n: usize) -> &[AtomicUsize] {
        // The table: a heap block the debugging state allocated for itself and owns; or the
        // quarantine rings: an anonymous read-write mapping it made and never unmaps.
        crate::tb::words64_for_mem(self, addr, n)
    }
    fn read(&self, addr: usize, out: &mut [u8]) {
        // UNSAFE(slice): bytes of a heap block become a slice to read.
        #[allow(unsafe_code)]
        // SAFETY: `malloc_debug` reads only the guard and user bytes of a block its table
        // records as live, or of a block the calling operation owns; both are mapped heap
        // memory of that length.
        let b = unsafe { crate::conv::buf(core::ptr::with_exposed_provenance(addr), out.len()) };
        if let Ok(b) = b {
            niji::bytes::copy(out, b);
        }
    }
    fn write(&self, addr: usize, bytes: &[u8]) {
        // UNSAFE(slice): bytes of a heap block become a write-only slice to populate.
        #[allow(unsafe_code)]
        // SAFETY: as `read`: the guards of a block the calling operation just allocated.
        let b = unsafe { crate::conv::buf_uninit(core::ptr::with_exposed_provenance_mut(addr), bytes.len()) };
        if let Ok(b) = b {
            crate::conv::copy_to_uninit(b, bytes);
        }
    }
    fn fill(&self, addr: usize, len: usize, byte: u8) {
        // UNSAFE(slice): bytes of a heap block become a write-only slice to fill.
        #[allow(unsafe_code)]
        // SAFETY: as `write`: a block the calling operation allocated or is releasing.
        let b = unsafe { crate::conv::buf_uninit(core::ptr::with_exposed_provenance_mut(addr), len) };
        if let Ok(b) = b {
            crate::conv::fill_uninit(b, byte);
        }
    }
    fn copy(&self, from: usize, to: usize, len: usize) {
        copy_blocks(from, to, len);
    }
}

/// The largest `calloc` size zeroed by the inlined slice fill rather than the fill kernel.
const ZERO_INLINE: usize = 256;

fn zero_fresh(addr: usize, len: usize) {
    if len == 0 {
        return;
    }
    if len <= crate::hot::SMALL_MAX {
        // UNSAFE(slice): a fresh heap block of `1 <= len <= SMALL_MAX` bytes is zeroed.
        #[allow(unsafe_code)]
        // SAFETY: the heap hands a live block of at least `len` writable bytes (§3.1).
        unsafe {
            crate::hot::fill_small_raw(core::ptr::with_exposed_provenance_mut(addr), 0, len);
        }
        return;
    }
    if len <= ZERO_INLINE {
        // UNSAFE(slice): a fresh heap block is zeroed.
        #[allow(unsafe_code)]
        // SAFETY: the heap hands a fresh block to the zeroing callback (§3.1).
        unsafe {
            crate::conv::zero_at(addr, len);
        }
        return;
    }
    // Larger blocks use the `memset` fill kernel (the inlined slice fill takes roughly twice
    // the kernel's instructions at 4 KiB; below `ZERO_INLINE` the inlined fill is cheaper than
    // the kernel call).
    // UNSAFE(slice): a fresh heap block is zeroed.
    #[allow(unsafe_code)]
    // SAFETY: the heap hands a live block of at least `len` bytes at a nonzero address, which
    // nothing references yet, to the zeroing callback (§3.1): valid for writing `len` bytes.
    unsafe {
        crate::hot::set_bytes(core::ptr::with_exposed_provenance_mut(addr), 0, len);
    }
}

/// `realloc`'s move: uses the `memcpy` copy kernel rather than the generic slice copy, avoiding
/// byte-loop overhead on growing moves.
fn copy_blocks(from: usize, to: usize, len: usize) {
    // UNSAFE(slice): bytes move between two heap blocks.
    #[allow(unsafe_code)]
    // SAFETY: the heap (or `realloc` checking blocks) copies between its own live old and new
    // blocks (§3.1): both nonzero and valid for `len` bytes.
    unsafe {
        crate::hot::move_bytes(core::ptr::with_exposed_provenance_mut(to), core::ptr::with_exposed_provenance(from), len);
    }
}

/// `malloc`. Each `c_*` function is the one way its entry points reach the heap: one test of
/// [`DEBUG`]'s word, then the plain path (P6: the hot paths pay nothing else for debugging).
#[inline(always)]
#[cfg_attr(feature = "selftest", allow(dead_code))] // only `caller_alloc` without `selftest` calls it
pub(crate) fn c_malloc(_a: Alloc<'_>, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return debug_alloc(n, ALIGN, false);
    }
    with_own_ctx(|c| malloc_compat::malloc(c, n))
}

/// `malloc`'s entry point: the heap's fast path inline, everything else (the
/// debugging state, the slow path, `ENOMEM`) in [`malloc_general`], which the export tail-calls,
/// so the fast path keeps no stack frame (two of a warm `malloc`'s instructions; tar -c makes
/// about four `malloc` calls per file). The same result as `ret::null(c_malloc(n))`.
#[inline(always)]
pub(crate) fn malloc_entry(_a: Alloc<'_>, n: usize) -> *mut core::ffi::c_void {
    if !DEBUG.active()
        && let Some(b) = with_own_pages(|own| Heap::alloc_fast(A, own, n, ALIGN)) {
            return core::ptr::with_exposed_provenance_mut(b.addr);
        }
    malloc_general(n)
}

/// [`malloc_entry`] past the fast path: the debugging allocation, the lowest free block of the
/// current slab when its hint word was full (D-3.16; here, so the fast path stays frameless), or
/// the heap's slow path.
#[inline(never)]
fn malloc_general(n: usize) -> *mut core::ffi::c_void {
    if DEBUG.active() {
        return crate::ret::null(debug_alloc(n, ALIGN, false));
    }
    if let Some(b) = with_own_pages(|own| Heap::alloc_group(A, own, n)) {
        return core::ptr::with_exposed_provenance_mut(b.addr);
    }
    let cache = crate::tb::read::<crate::tb::HeapCache>();
    crate::ret::null(KernelPages::with(|pages| HEAP.alloc_slow_cached(A, &CSys, pages, n, ALIGN, cache)).map(|b| b.addr).ok_or(Errno::ENOMEM))
}

/// `free`'s entry point: `free(NULL)` and the heap's fast path inline, the rest in
/// [`free_general`], tail-called, so neither keeps a stack frame (tar -c: eleven `free(NULL)`
/// and four real frees per file). The same effect as `checked("free", c_free(p))`.
#[inline(always)]
pub(crate) fn free_entry(p: usize) {
    if p == 0 || (!DEBUG.active() && with_own_pages(|own| Heap::free_hint(own, p))) {
        return;
    }
    free_general(p);
}

/// [`free_entry`] past the slab-hint path: the debugging free, or the heap's segment fast path
/// and then its slow path; misuse aborts.
#[inline(never)]
fn free_general(p: usize) {
    let r = if DEBUG.active() {
        debug_free(p)
    } else if with_own_pages(|own| Heap::free_seg(own, p)) {
        return;
    } else {
        let cache = crate::tb::read::<crate::tb::HeapCache>();
        KernelPages::with(|pages| HEAP.free_slow_cached(&CSys, pages, p, cache))
    };
    checked("free", r);
}

/// `calloc`.
#[inline(always)]
pub(crate) fn c_calloc(_a: Alloc<'_>, k: usize, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return k.checked_mul(n).ok_or(Errno::ENOMEM).and_then(|t| debug_alloc(t, ALIGN, true));
    }
    with_own_ctx(|c| malloc_compat::calloc(c, k, n, zero_fresh))
}

/// `calloc`'s entry point: the heap's fast path inline with a tail call to the fill kernel for
/// `1..=SMALL_MAX`, keeping the export frameless; everything else (debugging, product overflow,
/// slow path, fresh-zeroed blocks, `ENOMEM`) goes to [`calloc_general`].
#[inline(always)]
pub(crate) fn calloc_entry(_a: Alloc<'_>, k: usize, n: usize) -> *mut core::ffi::c_void {
    if !DEBUG.active()
        && let Some(total) = k.checked_mul(n)
        && let Some(b) = with_own_pages(|own| Heap::alloc_fast(A, own, total, ALIGN))
    {
        let p = core::ptr::with_exposed_provenance_mut::<u8>(b.addr);
        if total.wrapping_sub(1) < crate::hot::SMALL_MAX {
            // UNSAFE(slice): a fresh heap block of `1 <= total <= SMALL_MAX` bytes is zeroed.
            #[allow(unsafe_code)]
            // SAFETY: `Heap::alloc_fast` returned a live block of at least `total` writable bytes.
            return unsafe { crate::hot::fill_small_raw(p, 0, total) }.cast();
        }
        return calloc_zero_rest(b.addr, total);
    }
    calloc_general(k, n)
}

/// Zero a warm [`calloc_entry`] block whose byte count is `0` or above [`crate::hot::SMALL_MAX`].
#[inline(never)]
fn calloc_zero_rest(addr: usize, len: usize) -> *mut core::ffi::c_void {
    if len != 0 {
        zero_fresh(addr, len);
    }
    core::ptr::with_exposed_provenance_mut(addr)
}

/// [`calloc_entry`] past its fast path: debugging, overflow, group/reuse lookup, or slow path.
#[inline(never)]
fn calloc_general(k: usize, n: usize) -> *mut core::ffi::c_void {
    if DEBUG.active() {
        return crate::ret::null(match k.checked_mul(n) {
            Some(t) => debug_alloc(t, ALIGN, true),
            None => Err(Errno::ENOMEM),
        });
    }
    let Some(total) = k.checked_mul(n) else {
        return crate::ret::null(Err(Errno::ENOMEM));
    };
    if let Some(b) = with_own_pages(|own| Heap::alloc_group(A, own, total)) {
        zero_fresh(b.addr, total);
        return core::ptr::with_exposed_provenance_mut(b.addr);
    }
    let cache = crate::tb::read::<crate::tb::HeapCache>();
    let b = KernelPages::with(|pages| HEAP.alloc_slow_cached(A, &CSys, pages, total, ALIGN, cache));
    crate::ret::null(
        b.map(|b| {
            if !b.zeroed {
                zero_fresh(b.addr, total);
            }
            b.addr
        })
        .ok_or(Errno::ENOMEM),
    )
}

/// `realloc`'s entry point: `realloc(NULL, n)` tail-calls [`realloc_null`] (`malloc_entry`),
/// in-place resize returns `p` without a frame, and moving or general cases tail-call
/// [`realloc_held`] or [`realloc_general`].
#[inline(always)]
pub(crate) fn realloc_entry(a: Alloc<'_>, p: *mut core::ffi::c_void, n: usize) -> *mut core::ffi::c_void {
    if p.is_null() {
        return realloc_null(a, n);
    }
    match c_realloc_fit(crate::conv::addr(p), n) {
        Fit::Same(_) => p,
        Fit::Held(h) => realloc_held(a, p, n, h),
        Fit::Other => realloc_general(a, p, n),
    }
}

/// `realloc(NULL, n)` is `malloc(n)` (s3_1_c_3_1): takes `malloc`'s frameless fast path without
/// entering [`realloc_general`]'s frame.
#[inline(never)]
fn realloc_null(a: Alloc<'_>, n: usize) -> *mut core::ffi::c_void {
    malloc_entry(a, n)
}

/// `realloc` of a block the in-place test found and that moves (not looked up again).
#[inline(never)]
fn realloc_held(al: Alloc<'_>, p: *mut core::ffi::c_void, n: usize, h: Held) -> *mut core::ffi::c_void {
    crate::ret::null(checked("realloc", c_realloc_held(al, crate::conv::addr(p), n, h)))
}

/// `realloc` past the in-place test: size 0, debugging, large blocks and misuse.
#[inline(never)]
fn realloc_general(al: Alloc<'_>, p: *mut core::ffi::c_void, n: usize) -> *mut core::ffi::c_void {
    crate::ret::null(checked("realloc", c_realloc(al, crate::conv::addr(p), n)))
}

/// `realloc`.
#[inline(always)]
pub(crate) fn c_realloc(_a: Alloc<'_>, p: usize, n: usize) -> Result<KResult<usize>, Misuse> {
    if DEBUG.active() {
        return debug_realloc(p, n);
    }
    // `realloc(NULL, n)` is `malloc(n)` (s3_1_c_3_1): taken here, before the resize path's
    // larger frame (about a fifth of real reallocs).
    if p == 0 {
        return Ok(with_own_ctx(|c| malloc_compat::malloc(c, n)));
    }
    with_own_ctx(|c| malloc_compat::realloc(c, p, n, copy_blocks))
}

/// The first test of the resize path for `realloc(p, n)`:
/// [`Fit::Same`] returns `p` itself (a live small block of the thread's current slab whose
/// class still fits `n`), [`Fit::Held`] goes to [`c_realloc_held`] with the block already
/// found. Inlined into the export, so that the in-place case returns before the frame the rest
/// needs. Not while debugging: [`Fit::Other`], the full path.
#[inline(always)]
fn c_realloc_fit(p: usize, n: usize) -> Fit {
    if p == 0 || DEBUG.active() {
        return Fit::Other;
    }
    with_own_pages(|own| Heap::fit(own, p, n))
}

/// `realloc(p, n)` of the block [`c_realloc_fit`] found as `h`: moved without a second lookup
/// (or by the general resize path on a miss; misuse is reported as `realloc` does). A held
/// block comes only from [`c_realloc_fit`] with [`DEBUG`]'s word clear ([`OwnPages`]).
#[inline(always)]
fn c_realloc_held(_a: Alloc<'_>, p: usize, n: usize, h: Held) -> Result<KResult<usize>, Misuse> {
    Ok(KernelPages::with(|pages| HEAP.resize_held(A, &CSys, pages, p, n, h, copy_blocks))?.map(|b| b.addr).ok_or(Errno::ENOMEM))
}

/// `reallocarray`.
#[inline(always)]
#[cfg_attr(feature = "export", allow(dead_code))] // only `caller_alloc` without `export` calls it
pub(crate) fn c_reallocarray(_a: Alloc<'_>, p: usize, k: usize, n: usize) -> Result<KResult<usize>, Misuse> {
    match k.checked_mul(n) {
        Some(t) => c_realloc(_a, p, t),
        None => Ok(Err(Errno::ENOMEM)),
    }
}

/// `free`.
#[inline(always)]
pub(crate) fn c_free(p: usize) -> Result<(), Misuse> {
    // `free(NULL)` does nothing in every debugging mode too (`debug_free` returns before any
    // check or trace), so it returns before the debugging word is read (about half of the
    // `free` calls of `ls -lR`).
    if p == 0 {
        return Ok(());
    }
    if DEBUG.active() {
        return debug_free(p);
    }
    with_own_ctx(|c| malloc_compat::free(c, p))
}

/// `aligned_alloc` (and the native interface's allocation).
#[inline(always)]
pub(crate) fn c_aligned_alloc(_a: Alloc<'_>, align: usize, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return malloc_compat::aligned_request(align).and_then(|a| debug_alloc(n, a, false));
    }
    with_own_ctx(|c| malloc_compat::aligned_alloc(c, align, n))
}

/// `aligned_alloc` with the block zeroed (the native interface).
#[inline(always)]
pub(crate) fn c_aligned_calloc(_a: Alloc<'_>, align: usize, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return malloc_compat::aligned_request(align).and_then(|a| debug_alloc(n, a, true));
    }
    with_own_ctx(|c| malloc_compat::aligned_calloc(c, align, n, zero_fresh))
}

/// `memalign`.
#[inline(always)]
pub(crate) fn c_memalign(_a: Alloc<'_>, align: usize, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return malloc_compat::memalign_request(align).and_then(|a| debug_alloc(n, a, false));
    }
    with_own_ctx(|c| malloc_compat::memalign(c, align, n))
}

/// `posix_memalign`.
#[inline(always)]
pub(crate) fn c_posix_memalign(_a: Alloc<'_>, mut out: impl niji_legacy::string_compat::Cursor, align: usize, n: usize) -> KResult<()> {
    if DEBUG.active() {
        let p = malloc_compat::posix_memalign_request(align).and_then(|a| debug_alloc(n, a, false))?;
        out.set(p);
        return Ok(());
    }
    with_own_ctx(|c| malloc_compat::posix_memalign(c, out, align, n))
}

/// `valloc`.
#[inline(always)]
pub(crate) fn c_valloc(_a: Alloc<'_>, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return debug_alloc(n, PAGE, false);
    }
    with_own_ctx(|c| malloc_compat::valloc(c, n))
}

/// `pvalloc`.
#[inline(always)]
pub(crate) fn c_pvalloc(_a: Alloc<'_>, n: usize) -> KResult<usize> {
    if DEBUG.active() {
        return malloc_compat::pvalloc_size(n).and_then(|s| debug_alloc(s, PAGE, false));
    }
    with_own_ctx(|c| malloc_compat::pvalloc(c, n))
}

/// `malloc_usable_size`: a checked block's requested size.
#[inline(always)]
pub(crate) fn c_usable_size(p: usize) -> Result<usize, Misuse> {
    if DEBUG.active() && p != 0 {
        return with_ctx_internal(|c| BlockMem::with(|mem| DEBUG.usable(c, mem, begin(false), p)));
    }
    with_ctx_internal(|c| malloc_compat::usable_size(c, p))
}

/// The text naming the caller in a trace line (`MALLOC_TRACE`), when tracing. Allocated only
/// when `TRACE` is set so foreign threads (`FOREIGN`) do not pay to zero and move a 256-byte
/// buffer on every non-tracing call.
struct Caller {
    buf: Option<[u8; 256]>,
    len: usize,
}

impl Caller {
    /// Keep the test inline so the capture and entry-point table stay out of start-up text.
    #[inline(always)]
    fn new(f: u32) -> Caller {
        if f & malloc_debug::TRACE == 0 {
            return Caller { buf: None, len: 0 };
        }
        Caller::capture()
    }
    #[cold]
    #[inline(never)]
    fn capture() -> Caller {
        let mut buf = [0; 256];
        let len = crate::backtrace::caller_text(&entry_points(), &mut buf);
        Caller { buf: Some(buf), len }
    }
    fn text(&self) -> &[u8] {
        self.buf.as_ref().and_then(|b| b.get(..self.len)).unwrap_or(&[])
    }
}

/// The functions that may stand between a C caller and the capture of its address: the entry
/// points of the C family and the debugging paths below them.
#[allow(clippy::as_conversions, clippy::fn_to_numeric_cast_any)] // a function's address is its pointer value
fn entry_points() -> [usize; 31] {
    use core::ffi::{c_int, c_void};

    use crate::native::heap as n;
    use crate::posix::s03_memory as m;
    type Size = extern "C" fn(usize) -> *mut c_void;
    type Two = extern "C" fn(usize, usize) -> *mut c_void;
    type Free = extern "C" fn(*mut c_void);
    type Resize = extern "C" fn(*mut c_void, usize) -> *mut c_void;
    let size: [Size; 6] = [m::malloc, m::__libc_malloc, m::valloc, m::__libc_valloc, m::pvalloc, m::__libc_pvalloc];
    let two: [Two; 7] = [m::calloc, m::__libc_calloc, m::aligned_alloc, m::memalign, m::__libc_memalign, n::niji_heap_alloc, n::niji_heap_alloc_zeroed];
    let free: [Free; 4] = [m::free, m::__libc_free, m::cfree, n::niji_heap_free];
    let resize: [Resize; 3] = [m::realloc, m::__libc_realloc, n::niji_heap_realloc];
    let array: extern "C" fn(*mut c_void, usize, usize) -> *mut c_void = m::reallocarray;
    let posix: extern "C" fn(Option<&mut *mut c_void>, usize, usize) -> c_int = m::posix_memalign;
    let alloc: fn(usize, usize, bool) -> KResult<usize> = debug_alloc;
    let release: fn(usize) -> Result<(), Misuse> = debug_free;
    let realloc: fn(usize, usize) -> Result<KResult<usize>, Misuse> = debug_realloc;
    let capture: fn() -> Caller = Caller::capture;
    let mgen: fn(usize) -> *mut c_void = malloc_general;
    let fgen: fn(usize) = free_general;
    let cgen: fn(usize, usize) -> *mut c_void = calloc_general;
    let rnull: fn(Alloc<'static>, usize) -> *mut c_void = realloc_null;
    let rgen: fn(Alloc<'static>, *mut c_void, usize) -> *mut c_void = realloc_general;
    let mut out = [0usize; 31];
    let all = size
        .iter()
        .map(|&f| f as usize)
        .chain(two.iter().map(|&f| f as usize))
        .chain(free.iter().map(|&f| f as usize))
        .chain(resize.iter().map(|&f| f as usize))
        .chain([
            array as usize,
            posix as usize,
            alloc as usize,
            release as usize,
            realloc as usize,
            capture as usize,
            mgen as usize,
            fgen as usize,
            cgen as usize,
            rnull as usize,
            rgen as usize,
        ]);
    for (slot, a) in out.iter_mut().zip(all) {
        *slot = a;
    }
    out
}

/// Report a problem [`DEBUG`] found (any status but `MCHECK_OK` and `MCHECK_DISABLED`) to the
/// program's `abortfn`, or print mcheck(3)'s message for it and abort (the default handler).
/// Never called with the debugging lock held, so `abortfn` may allocate.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn report(status: i32) {
    if status == malloc_debug::MCHECK_OK || status == malloc_debug::MCHECK_DISABLED {
        return;
    }
    match DEBUG.abortfn() {
        0 => {
            let _ = CSys.write(Fd::STDERR, malloc_debug::status_message(status));
            crate::ret::abort()
        }
        f => {
            let _ =
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { crate::ffi::niji_machine_call3(f, i64::from(status), 0, 0) };
        }
    }
}

/// `mcheck_pedantic`'s check before an operation.
fn pedantic(f: u32) {
    if f & malloc_debug::PEDANTIC != 0 {
        check_all();
    }
}

#[cold]
#[inline(never)]
fn debug_alloc(n: usize, align: usize, zero: bool) -> KResult<usize> {
    let f = begin(true);
    if f == malloc_debug::FOREIGN {
        return foreign_alloc(n, align, zero);
    }
    let caller = Caller::new(f);
    pedantic(f);
    with_ctx_internal(|c| BlockMem::with(|mem| DEBUG.alloc(c, mem, Call { flags: f, caller: caller.text() }, n, align, zero)))
}

#[cold]
#[inline(never)]
fn debug_free(p: usize) -> Result<(), Misuse> {
    let f = begin(false);
    if p == 0 {
        return Ok(());
    }
    if f == malloc_debug::FOREIGN {
        return foreign_free(p);
    }
    let caller = Caller::new(f);
    pedantic(f);
    let (r, status) = with_ctx_internal(|c| BlockMem::with(|mem| DEBUG.free(c, mem, Call { flags: f, caller: caller.text() }, p)));
    report(status);
    r
}

/// [`debug_alloc`] with no debugging on in a process the runtime did not start ([`DEBUG`]'s word
/// is [`malloc_debug::FOREIGN`] alone, D-X.60): what `Debug::alloc` does with those flags, the
/// heap's allocation (zeroed for `calloc`), with the calling thread's cache word found once
/// ([`foreign::ForeignPages`]) instead of at each read the heap makes (each a registry probe
/// through [`KernelPages`]), and without the steps of the debugging that is off. Out of line
/// and cold: `debug_alloc` runs at start-up (the first allocation clears `VIRGIN`), so inlining
/// this route would grow it past its start-up layout window (WINDOW-BIN-BYTES); `debug_alloc`
/// pays only the test and the call.
#[cold]
#[inline(never)]
fn foreign_alloc(n: usize, align: usize, zero: bool) -> KResult<usize> {
    let b = crate::conv::with_scope(|scope| {
        KernelPages::with_owned(|pages| match crate::thread::heap_cache_slot(scope) {
            Some(s) => HEAP.alloc(A, &CSys, &foreign::ForeignPages(s, pages), n, align),
            // No cache word (the registry had no room): `Heap::alloc`'s fast path finds no cache.
            None => HEAP.alloc_slow(A, &CSys, &pages, n, align),
        })
    });
    let b = b.ok_or(Errno::ENOMEM)?;
    if zero {
        zero_fresh(b.addr, n);
    }
    Ok(b.addr)
}

/// [`debug_free`] of `p` (not NULL) with the flags [`foreign_alloc`] serves: the heap's release,
/// with the cache word found once. Out of line and cold, as [`foreign_alloc`].
#[cold]
#[inline(never)]
fn foreign_free(p: usize) -> Result<(), Misuse> {
    crate::conv::with_scope(|scope| {
        KernelPages::with_owned(|pages| match crate::thread::heap_cache_slot(scope) {
            Some(s) => HEAP.free(&CSys, &foreign::ForeignPages(s, pages), p),
            // No cache word: `Heap::free`'s fast path finds no cache.
            None => HEAP.free_slow(&CSys, &pages, p),
        })
    })
}

#[cold]
#[inline(never)]
fn debug_realloc(p: usize, n: usize) -> Result<KResult<usize>, Misuse> {
    if p == 0 {
        return Ok(debug_alloc(n, ALIGN, false));
    }
    if n == 0 {
        return debug_free(p).map(|()| Ok(0));
    }
    let f = begin(true);
    let caller = Caller::new(f);
    pedantic(f);
    let (r, status) = with_ctx_internal(|c| BlockMem::with(|mem| DEBUG.realloc(c, mem, Call { flags: f, caller: caller.text() }, p, n, copy_blocks)));
    report(status);
    r
}

/// `mcheck(abortfn)` / `mcheck_pedantic(abortfn)`: 0 when checking is now on, -1 when it is too
/// late (a block was handed out) or it was on already.
pub fn mcheck(abortfn: Option<extern "C" fn(core::ffi::c_int)>, pedantic: bool) -> core::ffi::c_int {
    #[allow(clippy::as_conversions, clippy::fn_to_numeric_cast_any)] // a function's address
    let f = abortfn.map_or(0, |f| f as usize);
    if DEBUG.mcheck(&CSys, f, pedantic) { 0 } else { -1 }
}

/// `mcheck_check_all()`: every damaged live block reported.
pub fn check_all() {
    let mut from = 0;
    while let Some((next, status)) = BlockMem::with(|mem| DEBUG.check_from(&CSys, mem, from)) {
        report(status);
        from = next;
    }
}

/// `mprobe(p)`: the block's status, reported first when it is a problem.
pub fn mprobe(p: usize) -> core::ffi::c_int {
    let status = with_ctx_internal(|c| BlockMem::with(|mem| DEBUG.mprobe(c, mem, p)));
    report(status);
    status
}

/// `mtrace()`: `MALLOC_TRACE` through `secure_getenv`, so a secure process never creates or
/// appends to a file its caller's environment names.
pub fn mtrace() {
    crate::conv::with_scope(|scope| {
        let path = crate::process::secure_getenv(b"MALLOC_TRACE").map(|a| crate::strz::env_value(scope, a));
        DEBUG.mtrace(&CSys, path);
    });
}

/// `muntrace()`.
pub fn muntrace() {
    DEBUG.muntrace(&CSys);
}

/// Run `f` with a scoped heap context once perturbation's quarantine has given its blocks to
/// the heap ([`Debug::drain`]): for `malloc_trim`, the statistics and `mallopt`, so they see
/// every released block as free. One load when nothing is held.
pub(crate) fn with_drained<R>(_: Alloc<'_>, f: impl for<'a, 'id> FnOnce(&Ctx<'a, CSys, KernelPages<'id>>) -> R) -> R {
    with_ctx_internal(|c| {
        BlockMem::with(|mem| DEBUG.drain(c, mem));
        f(c)
    })
}

/// `mallinfo` / `__libc_mallinfo` (D-3.4).
pub(crate) fn c_mallinfo(_: Alloc<'_>) -> niji_abi::layout::struct_mallinfo {
    with_ctx_internal(|c| {
        BlockMem::with(|mem| DEBUG.drain(c, mem));
        malloc_compat::mallinfo(c)
    })
}

/// `mallinfo2` (D-3.4).
pub(crate) fn c_mallinfo2(_: Alloc<'_>) -> niji_abi::layout::struct_mallinfo2 {
    with_ctx_internal(|c| {
        BlockMem::with(|mem| DEBUG.drain(c, mem));
        malloc_compat::mallinfo2(c)
    })
}

/// `M_PERTURB` from the environment at start (`MALLOC_PERTURB_`, which the tunable
/// `glibc.malloc.perturb` overrides; both removed in a secure process). Inlined into both
/// instances of `runtime::start` (D-27.10: the non-PIE start costs what it did before the
/// static-PIE one).
#[inline(always)]
pub fn perturb_from_start(tunable: Option<u8>) {
    let env = crate::process::getenv(crate::startup_names::MALLOC_PERTURB)
        .and_then(|a| crate::strz::with_env_value(a, malloc_debug::perturb_value));
    if let Some(v) = tunable.or(env) {
        DEBUG.set_perturb(i32::from(v));
    }
}

/// The C heap's tunables at start-up, from the value of `GLIBC_TUNABLES` at `value` (an
/// environment entry's value address): sets the kept empty slabs per shard from
/// `niji.malloc.keep_empty_slabs` (D-3.33) and the kept large bytes from
/// `niji.malloc.keep_large_bytes` and `niji.malloc.handover_large_bytes` (D-3.13; a secure
/// process keeps the defaults) and answers
/// `glibc.malloc.perturb` for [`perturb_from_start`]. Cold and out of line, so a process
/// without `GLIBC_TUNABLES` pays one test for both instead of a second environment scan
/// inlined into `runtime::start`.
#[cold]
#[inline(never)]
pub fn tunables_from_start(value: usize, secure: bool) -> Option<u8> {
    crate::strz::with_env_value(value, |text| {
        if let Some(n) = niji::config::Tunables::malloc_keep_empty_slabs(text, secure) {
            HEAP.set_keep_empty(n);
        }
        if let Some(n) = niji::config::Tunables::malloc_handover_large_bytes(text, secure) {
            HEAP.set_handover_large(n);
        }
        if let Some(n) = niji::config::Tunables::malloc_keep_large_bytes(text, secure) {
            HEAP.set_keep_large(n);
        }
        niji::config::Tunables::malloc_perturb(text, secure)
    })
}

/// Text written to a stream a line at a time (`malloc_stats`, `malloc_info`), without
/// allocating; the first failure is kept.
struct StreamLines {
    fp: usize,
    buf: [u8; 160],
    len: usize,
    error: Option<Errno>,
}

impl StreamLines {
    fn new(fp: usize) -> StreamLines {
        StreamLines { fp, buf: [0; 160], len: 0, error: None }
    }
    fn flush(&mut self) {
        if self.len > 0 && self.error.is_none() {
            let line = self.buf.get(..self.len).unwrap_or(&[]);
            if let Err(e) = crate::stdio::fputs(Ok(line), self.fp, crate::stdio::Locking::Locked) {
                self.error = Some(e);
            }
        }
        self.len = 0;
    }
}

impl niji::num::format::Sink for StreamLines {
    fn put(&mut self, mut bytes: &[u8]) {
        // A run at a time: up to the next newline (which ends the line) or the buffer's end.
        while !bytes.is_empty() {
            if self.len >= self.buf.len() {
                self.flush();
            }
            let room = self.buf.len().saturating_sub(self.len);
            let take = bytes.iter().take(room).position(|&b| b == b'\n').map_or(room.min(bytes.len()), |i| i.saturating_add(1));
            let Some((run, rest)) = bytes.split_at_checked(take) else { return };
            if let Some(dst) = self.buf.get_mut(self.len..self.len.saturating_add(take)) {
                dst.copy_from_slice(run);
            }
            self.len = self.len.saturating_add(take);
            if run.last() == Some(&b'\n') {
                self.flush();
            }
            bytes = rest;
        }
    }
}

/// `malloc_stats()`: the statistics through the `stderr` stream, a line at a time; `errno` is
/// left alone (there is no error channel).
pub fn malloc_stats() {
    let saved = crate::errno::get();
    let mut out = StreamLines::new(crate::stdio::stderr());
    with_ctx_internal(|c| {
        BlockMem::with(|mem| DEBUG.drain(c, mem));
        malloc_compat::stats_text(&malloc_compat::stats(c), &mut out);
    });
    out.flush();
    crate::errno::set_raw(saved);
}

/// `malloc_info(options, fp)`: `EINVAL` for options other than 0 or a NULL stream; the
/// stream's error if a write fails.
pub fn malloc_info(options: core::ffi::c_int, fp: usize) -> KResult<()> {
    malloc_compat::info_options(options)?;
    if fp == 0 {
        return Err(Errno::EINVAL);
    }
    let mut out = StreamLines::new(fp);
    with_ctx_internal(|c| {
        BlockMem::with(|mem| DEBUG.drain(c, mem));
        malloc_compat::info_text(&malloc_compat::stats(c), &mut out);
    });
    out.flush();
    out.error.map_or(Ok(()), Err)
}

/// A heap block of `n` 8-byte words for an object the library hands to C (a `locale_t`):
/// its address, or `None` when memory is exhausted.
pub(crate) fn alloc_words(_a: Alloc<'_>, n: usize) -> Option<usize> {
    let bytes = n.checked_mul(8)?;
    with_ctx_internal(|c| niji_legacy::malloc_compat::malloc(c, bytes)).ok().filter(|a| *a != 0)
}

/// Release a block [`alloc_words`] returned.
pub(crate) fn free_words(addr: usize) {
    checked("freelocale", with_ctx_internal(|c| niji_legacy::malloc_compat::free(c, addr)));
}

// The last impl of the module on purpose: the mangled names of a module's impls number them in
// source order, and the hot-text list keys the functions of the impls above by those numbers.
impl<'id> Pages for OwnPages<'id> {
    type General = KernelPages<'id>;
    #[inline(always)]
    fn general(&self) -> &KernelPages<'id> {
        &self.0
    }
    #[inline(always)]
    fn map(&self, len: usize, align: usize, node: Option<u32>) -> Option<usize> {
        self.0.map(len, align, node)
    }
    #[inline(always)]
    fn unmap(&self, addr: usize, len: usize) {
        self.0.unmap(addr, len);
    }
    #[inline(always)]
    fn discard(&self, addr: usize, len: usize) {
        self.0.discard(addr, len);
    }
    #[inline(always)]
    fn remap(&self, addr: usize, old_len: usize, new_len: usize) -> Option<usize> {
        self.0.remap(addr, old_len, new_len)
    }
    fn map_room(&self, head: usize, len: usize, room: usize, align: usize, node: Option<u32>) -> Option<usize> {
        self.0.map_room(head, len, room, align, node)
    }
    fn grow(&self, addr: usize, len: usize, node: Option<u32>) -> bool {
        self.0.grow(addr, len, node)
    }
    #[inline(always)]
    fn wipe(&self, addr: usize, len: usize) {
        self.0.wipe(addr, len);
    }
    #[inline(always)]
    fn exclude_from_dumps(&self, addr: usize, len: usize) {
        self.0.exclude_from_dumps(addr, len);
    }
    fn no_huge(&self, addr: usize, len: usize) {
        self.0.no_huge(addr, len);
    }
    fn huge(&self, addr: usize, len: usize) {
        self.0.huge(addr, len);
    }
    #[inline(always)]
    fn shard(&self) -> usize {
        self.0.shard()
    }
    #[inline(always)]
    fn allowed_nodes(&self) -> usize {
        self.0.allowed_nodes()
    }
    #[inline(always)]
    fn cache_slot(&self) -> Option<&AtomicUsize> {
        self.0.cache_slot()
    }
    #[inline(always)]
    fn cache_word(&self) -> usize {
        // One `%fs`-relative load (thread-block field); the block is libniji's (see the type).
        crate::tb::read::<crate::tb::HeapCache>()
    }
    #[inline(always)]
    fn address_limit(&self) -> Option<usize> {
        self.0.address_limit()
    }
    #[inline(always)]
    fn words(&self, addr: usize, n: usize) -> &[AtomicU64] {
        self.0.words(addr, n)
    }
}

/// The pages of [`foreign_alloc`] and [`foreign_free`]. A module of its own, so that the impls of
/// this module keep their numbers (the hot-text list keys their functions by them, see above).
mod foreign {
    use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

    use niji_rt::heap::Pages;

    use super::KernelPages;

    /// [`KernelPages`] with the calling thread's heap cache word already found (the slot
    /// `thread::heap_cache_slot` gives, for one operation): the fast paths read it with one load
    /// instead of an out-of-line call and a registry probe per read. The same word
    /// [`KernelPages`] reads; everything else, the slow paths included ([`Pages::General`]), is
    /// [`KernelPages`]'s.
    pub(super) struct ForeignPages<'a, 'id>(pub(super) &'a AtomicUsize, pub(super) KernelPages<'id>);

    impl<'id> Pages for ForeignPages<'_, 'id> {
        type General = KernelPages<'id>;
        #[inline(always)]
        fn general(&self) -> &KernelPages<'id> {
            &self.1
        }
        #[inline(always)]
        fn map(&self, len: usize, align: usize, node: Option<u32>) -> Option<usize> {
            self.1.map(len, align, node)
        }
        #[inline(always)]
        fn unmap(&self, addr: usize, len: usize) {
            self.1.unmap(addr, len);
        }
        #[inline(always)]
        fn discard(&self, addr: usize, len: usize) {
            self.1.discard(addr, len);
        }
        #[inline(always)]
        fn remap(&self, addr: usize, old_len: usize, new_len: usize) -> Option<usize> {
            self.1.remap(addr, old_len, new_len)
        }
        fn map_room(&self, head: usize, len: usize, room: usize, align: usize, node: Option<u32>) -> Option<usize> {
            self.1.map_room(head, len, room, align, node)
        }
        fn grow(&self, addr: usize, len: usize, node: Option<u32>) -> bool {
            self.1.grow(addr, len, node)
        }
        #[inline(always)]
        fn wipe(&self, addr: usize, len: usize) {
            self.1.wipe(addr, len);
        }
        #[inline(always)]
        fn exclude_from_dumps(&self, addr: usize, len: usize) {
            self.1.exclude_from_dumps(addr, len);
        }
        fn no_huge(&self, addr: usize, len: usize) {
            self.1.no_huge(addr, len);
        }
        fn huge(&self, addr: usize, len: usize) {
            self.1.huge(addr, len);
        }
        #[inline(always)]
        fn shard(&self) -> usize {
            self.1.shard()
        }
        #[inline(always)]
        fn allowed_nodes(&self) -> usize {
            self.1.allowed_nodes()
        }
        #[inline(always)]
        fn cache_slot(&self) -> Option<&AtomicUsize> {
            Some(self.0)
        }
        #[inline(always)]
        fn cache_word(&self) -> usize {
            self.0.load(Relaxed)
        }
        #[inline(always)]
        fn address_limit(&self) -> Option<usize> {
            self.1.address_limit()
        }
        #[inline(always)]
        fn words(&self, addr: usize, n: usize) -> &[AtomicU64] {
            self.1.words(addr, n)
        }
    }
}
