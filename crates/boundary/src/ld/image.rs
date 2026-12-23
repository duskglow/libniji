//! Reading and mapping objects: opening files and identifying them, the views of mapped images
//! the relocator reads, the program's own image, the system-call `Mapper` and relocation
//! `Image`, the cache file, and the candidates of a search.

use core::ffi::c_void;
use core::sync::atomic::Ordering::Relaxed;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY};
use niji_ld::arch::{Arch, Native};
use niji_ld::program;
use niji_ld::cache::Cache;
use niji_ld::dlopen::{Checked, Refusal};
use niji_ld::search::{self, PathBuf, Via};
use niji_ld::{boot, elf, map, start};
use crate::{conv, raw};
use super::debug;
use super::entry::List;
use super::exec_stack::{exec_stack_candidate, program_accepted, refuse_exec_stack_program};
use super::io::{c_string, exit, fail_loading, fail_with, write_all};
use super::state::OWN_BASE;
use super::table::PathStore;

/// The identity of an open file, (`st_dev`, `st_ino`): one object reached by two paths (a symlink, a
/// hard link) is the same object (L14-4).
pub(super) type FileId = (u64, u64);

/// The `st_mode` of the open descriptor `fd` (0 when `fstat` fails: no bit set, never admitted).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn file_mode(fd: i32) -> u32 {
    let mut st = niji_kernel::uapi::Stat::default();
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(i64::from(fd), core::ptr::from_mut(&mut st).cast::<c_void>()) } != 0 {
        return 0;
    }
    st.mode
}

/// Open and map read-only the regular file at the NUL-terminated path `path`: (descriptor,
/// mapping, bytes, identity). Non-blocking so a FIFO never stalls the loader.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn open_file(path: usize) -> Option<(i32, usize, &'static [u8], FileId)> {
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, core::ptr::with_exposed_provenance(path), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    let fd32 = i32::try_from(fd).ok().filter(|&f| f >= 0)?;
    let mut st = niji_kernel::uapi::Stat::default();
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } != 0
        || st.mode & niji_kernel::uapi::S_IFMT != niji_kernel::uapi::S_IFREG
    {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        return None;
    }
    let Some(len) = usize::try_from(st.size).ok().filter(|&n| n >= niji_ld::elf::EHDR_SIZE) else {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        return None;
    };
    let Ok(at) = map_view(fd32, len) else {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        return None;
    };
    // UNSAFE(slice): an object file, mapped read-only above.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file, unmapped only after
    // the last use of the slice (the end of `link`, or `load`).
    Some((fd32, at, unsafe { conv::bytes_at(at, len) }, (st.dev, st.ino)))
}

/// Bytes of the scratch arena ([`scratch`]): the start's image views (each object's header table,
/// span list and dynamic array: about 1.4 KiB for a typical object) and each start dependency's
/// headers as read from its file ([`open_start`], about 0.8 KiB), then the start-time objects'
/// records ([`records_open`], about 0.6 KiB each). Eight pages, untouched (so costing nothing)
/// past what a start uses: room for the views and records of about a dozen objects before the
/// views go on in the records arena ([`Chunks`]) and the lookup views to a table of their own.
const ARENA_LEN: usize = 32768;

/// The scratch arena: zero-filled loader data, page-aligned so it costs at most one page. Atomic
/// words, so the bytes may be written through the address ([`scratch`] hands each range out once).
#[repr(C, align(4096))]
struct Arena([core::sync::atomic::AtomicU64; ARENA_LEN / 8]);

static ARENA: Arena = Arena([const { core::sync::atomic::AtomicU64::new(0) }; ARENA_LEN / 8]);

/// Bytes of [`ARENA`] handed out: grows, except that [`arena_give_back`] returns the unused end of
/// the last range, zeroed; so no range in use is handed out twice, and every byte not handed out
/// is zero.
static ARENA_USED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Give back `tail`, the last bytes of the range [`arena_take`] handed out last (zeroed here first,
/// so the bytes not handed out stay zero), when nothing was taken after that range; otherwise it
/// stays handed out, unused.
fn arena_give_back(tail: &'static mut [u8]) {
    tail.fill(0);
    let base = ARENA.0.as_ptr().expose_provenance();
    let addr = tail.as_ptr().expose_provenance();
    if !(base..base.wrapping_add(ARENA_LEN)).contains(&addr) {
        chunk_give_back(addr, tail.len());
        return;
    }
    let from = addr.wrapping_sub(base);
    let end = from.wrapping_add(tail.len());
    // `arena_take` ends every range on a 16-byte boundary; bytes before `from`'s are still in use.
    if let (Some(keep), Some(end)) = (from.checked_next_multiple_of(16), end.checked_next_multiple_of(16))
        && keep <= end {
            let _ = ARENA_USED.compare_exchange(end, keep, Relaxed, Relaxed);
        }
}

/// The start-time objects' records (D-27.113): each object's lookup view (`Object`) as `link`
/// derived it, kept for the process with its load bias, so the first `dlsym` or `dlopen` adopts
/// them instead of re-reading the images and walking the tables again.
///
/// Layout of `len` records at `at`: `[u64; len]` (biases), `[Object; len]` (lookup views),
/// `[AtomicU64; extra]` (kept bits for indices `>= 64`), `[Obj; len]` (readers), and
/// `[AtomicU64; extra]` (ready bits for indices `>= 64`), where `extra = len.saturating_sub(64)
/// .div_ceil(64)`. Indices `0..64` use the inline `kept`/`ready` words so small starts (`len <= 64`
/// fitting in [`ARENA`]) add no extra bytes or syscalls. The start writes biases, views, and kept
/// bits only; readers and ready bits lie at the end and remain untouched until adoption.
struct RecsTable {
    at: core::sync::atomic::AtomicUsize,
    len: core::sync::atomic::AtomicUsize,
    /// Bit `k` (`k < 64`): record `k` holds `link`'s view and bias.
    kept: core::sync::atomic::AtomicU64,
    /// Bit `k` (`k < 64`): record `k` is complete ([`start_records`]); never written again.
    ready: core::sync::atomic::AtomicU64,
}

impl RecsTable {
    const fn new() -> Self {
        Self {
            at: core::sync::atomic::AtomicUsize::new(0),
            len: core::sync::atomic::AtomicUsize::new(0),
            kept: core::sync::atomic::AtomicU64::new(0),
            ready: core::sync::atomic::AtomicU64::new(0),
        }
    }

    fn open(&self, len: usize, use_arena: bool) -> bool {
        let Some(layout) = rec_layout(len) else { return false };
        let at = use_arena
            .then(|| arena_take(layout.total))
            .flatten()
            .or_else(|| map_records(layout.total));
        let Some(at) = at else { return false };
        self.len.store(len, Relaxed);
        self.at.store(at, Relaxed);
        true
    }

    fn write_syms(&self, k: usize, s: RecSyms) {
        let (at, len) = (self.at.load(Relaxed), self.len.load(Relaxed));
        if at != 0 && k < len && let Some(layout) = rec_layout(len) {
            rec_write(rec_slot::<RecSyms>(at.wrapping_add(layout.views), k), s);
        }
    }

    fn syms(&self, n: usize) -> Option<&'static [RecSyms]> {
        let (at, len) = (self.at.load(Relaxed), self.len.load(Relaxed));
        if at == 0 || n > len {
            return None;
        }
        let layout = rec_layout(len)?;
        Some(rec_slice(at.wrapping_add(layout.views), n))
    }

    fn keep(&self, k: usize, bias: u64) {
        let (at, len) = (self.at.load(Relaxed), self.len.load(Relaxed));
        if at == 0 || k >= len {
            return;
        }
        let Some(layout) = rec_layout(len) else { return };
        rec_write(rec_slot::<u64>(at.wrapping_add(layout.biases), k), bias);
        if let Some((word, bit)) = rec_bit(&self.kept, at.wrapping_add(layout.kept_hi), layout.extra_words, k) {
            word.fetch_or(bit, Relaxed);
        }
    }

    fn adopt(
        &self,
        len: usize,
        upto: usize,
        mut adopt_fn: impl FnMut(usize, &mut RecObj),
        mut make: impl FnMut(usize) -> Option<(RecObj, RecSyms)>,
    ) -> Option<(&'static [RecObj], &'static [RecSyms])> {
        let at = self.at.load(Relaxed);
        if at == 0 || self.len.load(Relaxed) != len || upto > len {
            return None;
        }
        let layout = rec_layout(len)?;
        let biases_at = at.wrapping_add(layout.biases);
        let syms_at = at.wrapping_add(layout.views);
        let kept_hi_at = at.wrapping_add(layout.kept_hi);
        let objs_at = at.wrapping_add(layout.readers);
        let ready_hi_at = at.wrapping_add(layout.ready_hi);
        for k in 0..upto {
            let (ready_word, bit) = rec_bit(&self.ready, ready_hi_at, layout.extra_words, k)?;
            if ready_word.load(Relaxed) & bit != 0 {
                continue;
            }
            let (kept_word, kept_bit) = rec_bit(&self.kept, kept_hi_at, layout.extra_words, k)?;
            let po = rec_slot::<RecObj>(objs_at, k);
            let ps = rec_slot::<RecSyms>(syms_at, k);
            if kept_word.load(Relaxed) & kept_bit != 0 {
                let dynm = rec_slice::<RecSyms>(ps.expose_provenance(), 1).first()?.dynamic();
                let bias_addr = rec_slot::<u64>(biases_at, k).expose_provenance();
                let bias = rec_slice::<u64>(bias_addr, 1).first().copied()?;
                let mut o = niji_ld::reloc::Obj::new(dynm, bias, b"", None);
                adopt_fn(k, &mut o);
                rec_write(po, o);
            } else {
                let (o, s) = make(k)?;
                rec_write(po, o);
                rec_write(ps, s);
            }
            ready_word.fetch_or(bit, Relaxed);
        }
        Some((rec_slice(objs_at, upto), rec_slice(syms_at, upto)))
    }

    #[cfg(test)]
    fn release(&self) {
        let at = self.at.swap(0, Relaxed);
        let len = self.len.swap(0, Relaxed);
        self.kept.store(0, Relaxed);
        self.ready.store(0, Relaxed);
        if at == 0 {
            return;
        }
        let base = ARENA.0.as_ptr().expose_provenance();
        if (base..base.wrapping_add(ARENA_LEN)).contains(&at) {
            return;
        }
        if let Some(bytes) = rec_layout(len).and_then(|l| l.total.checked_next_multiple_of(4096)) {
            let _ = raw::munmap(at, bytes);
        }
    }
}

static START_RECS: RecsTable = RecsTable::new();

type RecObj = niji_ld::reloc::Obj<'static>;
type RecSyms = niji_ld::symbols::Object<'static>;
// Every record block starts on at least a 16-byte boundary (arena or page-aligned mmap), and every
// section's element size is a multiple of 8 bytes with alignment at most 8.
const _: () = assert!(
    align_of::<RecSyms>() <= 8
        && size_of::<RecSyms>().is_multiple_of(8)
        && align_of::<RecObj>() <= 8
        && size_of::<RecObj>().is_multiple_of(8)
        && align_of::<u64>() == 8
        && align_of::<core::sync::atomic::AtomicU64>() == 8
);

/// Byte offsets and sizes of the arrays in one start-time records block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RecLayout {
    biases: usize,
    views: usize,
    kept_hi: usize,
    readers: usize,
    ready_hi: usize,
    extra_words: usize,
    total: usize,
}

/// Compute the checked byte layout of a records block for `len` start-time objects.
fn rec_layout(len: usize) -> Option<RecLayout> {
    if len == 0 {
        return None;
    }
    let extra_words = len.saturating_sub(64).div_ceil(64);
    let biases = 0usize;
    let views = len.checked_mul(size_of::<u64>())?;
    let kept_hi = views.checked_add(len.checked_mul(size_of::<RecSyms>())?)?;
    let readers = kept_hi.checked_add(extra_words.checked_mul(size_of::<core::sync::atomic::AtomicU64>())?)?;
    let ready_hi = readers.checked_add(len.checked_mul(size_of::<RecObj>())?)?;
    let total = ready_hi.checked_add(extra_words.checked_mul(size_of::<core::sync::atomic::AtomicU64>())?)?;
    Some(RecLayout { biases, views, kept_hi, readers, ready_hi, extra_words, total })
}

/// Map a private zero-filled anonymous records block when the static scratch arena cannot hold it.
#[cold]
#[inline(never)]
fn map_records(bytes: usize) -> Option<usize> {
    let aligned = bytes.checked_next_multiple_of(4096)?;
    let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32;
    raw::mmap(0, aligned, map::PROT_READ | map::PROT_WRITE, flags, -1, 0).ok()
}

/// The atomic bitmap word and single-bit mask for object index `k`: `inline` for `k < 64`, or the
/// `(k - 64) / 64` word at `hi_base` (bounded by `extra_words`) for `k >= 64`.
fn rec_bit<'a>(
    inline: &'a core::sync::atomic::AtomicU64,
    hi_base: usize,
    extra_words: usize,
    k: usize,
) -> Option<(&'a core::sync::atomic::AtomicU64, u64)> {
    if k < 64 {
        return Some((inline, 1u64.wrapping_shl(u32::try_from(k).unwrap_or(0))));
    }
    let hi = k.wrapping_sub(64);
    let word = hi >> 6;
    if word >= extra_words {
        return None;
    }
    let bit = 1u64.wrapping_shl(u32::try_from(hi & 63).unwrap_or(0));
    let addr = hi_base.wrapping_add(word.wrapping_mul(size_of::<core::sync::atomic::AtomicU64>()));
    // UNSAFE(slice): one overflow bitmap word inside the records block.
    #[allow(unsafe_code)]
    // SAFETY: `hi_base` is 8-byte aligned inside the zero-initialized records block (either static
    // `ARENA` or a private read-write anonymous mapping kept alive for the table's lifetime), and
    // `word < extra_words` lies within the `extra_words` `AtomicU64` slots reserved by `rec_layout`.
    Some((unsafe { &*core::ptr::with_exposed_provenance::<core::sync::atomic::AtomicU64>(addr) }, bit))
}

/// Room for `len` start-time records; false without it (the start then keeps its lookup views in
/// a temporary table and releases its arena). Takes [`ARENA`] while it fits (zero syscalls), and
/// falls back to one private anonymous mapping otherwise. The readers and overflow ready bitmap
/// lie at the end of the block, untouched until adoption.
pub(super) fn records_open(len: usize) -> bool {
    START_RECS.open(len, true)
}

/// Slot `k` of the record array of `T`s at `at` (an address inside the block [`records_open`] took).
fn rec_slot<T>(at: usize, k: usize) -> *mut T {
    core::ptr::with_exposed_provenance_mut::<T>(at.wrapping_add(k.wrapping_mul(size_of::<T>())))
}

/// Write record slot `p` ([`rec_slot`] of a slot below `len`) while no live slice covers it: by
/// `link` (before any other thread and any reader; its own slice, [`records_syms`], is made after
/// its writes and dies with it) or by [`start_records`]'s lock holder on a slot not yet ready,
/// before it hands the slices out.
fn rec_write<T>(p: *mut T, v: T) {
    // UNSAFE(slice): one record slot in the records block, written before any reader exists.
    #[allow(unsafe_code)]
    // SAFETY: `p` lies inside the records block `RecsTable::open` reserved (16-byte or page aligned,
    // handed out once, writable through the address) and is aligned for `T` (asserted above); no
    // live slice covers the slot while it is written.
    unsafe {
        p.write(v);
    }
}

/// The `len` records of `T` at `at`, every one written: ready ([`start_records`]), `link`'s lookup
/// views for its own use while it runs ([`records_syms`]), or one kept slot [`start_records`] reads
/// before it is ready.
fn rec_slice<T>(at: usize, len: usize) -> &'static [T] {
    // UNSAFE(slice): the complete records, shared for the process's lifetime.
    #[allow(unsafe_code)]
    // SAFETY: the `len` slots at `at` lie in the records block `RecsTable::open` reserved (never
    // unmapped or handed out again while shared), aligned and each written; a ready slot is never
    // written again, `link`'s slice dies with `link` (it never returns) before `start_records`
    // writes, and a kept slot read before it is ready is copied out before any write.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<T>(at), len)
    }
}

/// Write `link`'s lookup view of start-time object `k` into its record ([`records_open`] made room):
/// `link` builds the views there, so keeping them copies nothing. Not yet a kept record
/// ([`record_keep`]).
pub(super) fn record_syms(k: usize, s: RecSyms) {
    START_RECS.write_syms(k, s);
}

/// The first `n` lookup views [`record_syms`] wrote, for `link`'s own use while it runs (`None`
/// without records or with fewer than `n`). `link` never returns (it enters the program), so the
/// slice is dead before [`start_records`] writes a slot again.
pub(super) fn records_syms(n: usize) -> Option<&'static [RecSyms]> {
    START_RECS.syms(n)
}

/// Keep start-time object `k`'s record: the lookup view [`record_syms`] wrote, with the object's load
/// `bias`. Its reader is the view's own ([`start_records`]).
pub(super) fn record_keep(k: usize, bias: u64) {
    START_RECS.keep(k, bias);
}

/// The start-time objects' first `upto` records of `len` (`upto <= len`), all complete: a record
/// `link` kept gets its reader (its view's dynamic section's) and is completed by `adopt` (its lookup
/// view is already whole), a missing one is made by `make` (it reads the object again). `None`
/// without records for `len` objects or when `make` fails. Only the holder of the loader's `STATE`
/// lock calls this: every write happens before the first slice is handed out, and a slot made ready
/// is never written again.
pub(super) fn start_records(
    len: usize,
    upto: usize,
    adopt: impl FnMut(usize, &mut RecObj),
    make: impl FnMut(usize) -> Option<(RecObj, RecSyms)>,
) -> Option<(&'static [RecObj], &'static [RecSyms])> {
    START_RECS.adopt(len, upto, adopt, make)
}

/// `len` bytes of [`ARENA`] not handed out before (16-byte aligned), or `None` when they do not fit.
fn arena_take(len: usize) -> Option<usize> {
    let need = len.checked_next_multiple_of(16)?;
    let mut from = ARENA_USED.load(Relaxed);
    loop {
        let end = from.checked_add(need).filter(|&end| end <= ARENA_LEN)?;
        match ARENA_USED.compare_exchange_weak(from, end, Relaxed, Relaxed) {
            Ok(_) => return Some(ARENA.0.as_ptr().expose_provenance().wrapping_add(from)),
            Err(now) => from = now,
        }
    }
}

/// `len` zero-filled bytes of [`ARENA`] never handed out before, kept for the process (the start's
/// path store, [`super::table::PathStore::at_start`]); `None` when the arena has no room.
pub(super) fn arena_bytes(len: usize) -> Option<&'static mut [u8]> {
    let at = arena_take(len)?;
    // UNSAFE(slice): a range of the scratch arena, handed out once.
    #[allow(unsafe_code)]
    // SAFETY: [at, at + len) lies inside `ARENA` (`arena_take` checked the end), a static of atomic words
    // (writes through its address allowed) never read or written as words; `ARENA_USED` moves back only
    // over given-up bytes (`arena_give_back`), so no slice in use covers these; they are zero (never
    // handed out, or zeroed when given back) and live for the process.
    Some(unsafe { conv::bytes_at_mut(at, len) })
}

/// The records arena (D-27.124): the image views past [`ARENA`] (the start's, once it is full, and
/// every view read after the start), packed 16-byte aligned into chunks of private anonymous memory
/// of at least [`CHUNK`] bytes, whose pages cost memory only once written: `N` objects' views cost
/// about the sum of their sizes, not a page each. A view is never unmapped alone: the arena lives
/// for the process, or `link` unmaps it whole when the start keeps no records ([`records_release`]).
/// Each chunk starts with [`CHUNK_HEAD`] bytes: the previous chunk's address and its own length.
/// The words are read and written only by the holder of `lock`.
struct Chunks {
    lock: core::sync::atomic::AtomicBool,
    /// The current chunk (0: none).
    at: core::sync::atomic::AtomicUsize,
    /// Its first byte not handed out.
    next: core::sync::atomic::AtomicUsize,
    /// Its end.
    end: core::sync::atomic::AtomicUsize,
}

static CHUNKS: Chunks = Chunks {
    lock: core::sync::atomic::AtomicBool::new(false),
    at: core::sync::atomic::AtomicUsize::new(0),
    next: core::sync::atomic::AtomicUsize::new(0),
    end: core::sync::atomic::AtomicUsize::new(0),
};

/// The least chunk: a typical object's views take about 1.4 KiB, so one chunk holds about 45.
const CHUNK: usize = 64 * 1024;
/// A chunk's header: two words.
const CHUNK_HEAD: usize = 16;

/// `f` on [`CHUNKS`] under its lock. Its callers are serialised already (`link` runs before any
/// other thread; later ones hold the loader's `STATE`), so the lock is never contended.
fn chunks_locked<R>(f: impl FnOnce(&Chunks) -> R) -> R {
    use core::sync::atomic::Ordering::{Acquire, Release};
    while CHUNKS.lock.swap(true, Acquire) {
        core::hint::spin_loop();
    }
    let r = f(&CHUNKS);
    CHUNKS.lock.store(false, Release);
    r
}

/// `len` bytes of the records arena not handed out before (16-byte aligned, zero), in the current
/// chunk while it has room, else in a new one; `None` when no chunk can be mapped.
#[inline(never)]
fn chunk_take(len: usize) -> Option<usize> {
    let need = len.checked_next_multiple_of(16)?;
    chunks_locked(|c| {
        let next = c.next.load(Relaxed);
        if c.at.load(Relaxed) != 0 && c.end.load(Relaxed).wrapping_sub(next) >= need {
            c.next.store(next.wrapping_add(need), Relaxed);
            return Some(next);
        }
        let size = need.checked_add(CHUNK_HEAD)?.max(CHUNK).checked_next_multiple_of(4096)?;
        let at = raw::mmap(0, size, map::PROT_READ | map::PROT_WRITE, MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32, -1, 0).ok()?;
        // UNSAFE(slice): the header of a chunk just mapped.
        #[allow(unsafe_code)]
        // SAFETY: `at` is a fresh private read-write mapping of `size >= CHUNK_HEAD` bytes; nothing else
        // refers to it yet, and the slice dies at the end of this statement's block.
        let head = unsafe { conv::bytes_at_mut(at, CHUNK_HEAD) };
        for (word, v) in head.as_chunks_mut::<8>().0.iter_mut().zip([c.at.load(Relaxed), size]) {
            *word = v.to_ne_bytes();
        }
        let data = at.wrapping_add(CHUNK_HEAD);
        c.at.store(at, Relaxed);
        c.end.store(at.wrapping_add(size), Relaxed);
        c.next.store(data.wrapping_add(need), Relaxed);
        Some(data)
    })
}

/// Give back the `len` (zeroed) bytes at `from`, the end of the range [`chunk_take`] handed out
/// last, when nothing was taken after it; otherwise they stay handed out, unused.
fn chunk_give_back(from: usize, len: usize) {
    chunks_locked(|c| {
        let at = c.at.load(Relaxed);
        if let (Some(keep), Some(end)) = (from.checked_next_multiple_of(16), from.checked_add(len).and_then(|e| e.checked_next_multiple_of(16)))
            && at != 0
            && keep >= at.wrapping_add(CHUNK_HEAD)
            && keep <= end
            && c.next.load(Relaxed) == end
        {
            c.next.store(keep, Relaxed);
        }
    });
}

/// Unmap the records arena whole. Only `link` calls it, after the last use of its views, when the
/// start keeps no records (the views were scratch for the start alone).
pub(super) fn records_release() {
    chunks_locked(|c| {
        let mut at = c.at.load(Relaxed);
        while at != 0 {
            // UNSAFE(slice): a chunk's header, read before the chunk is unmapped.
            #[allow(unsafe_code)]
            // SAFETY: `at` is a chunk `chunk_take` mapped (the current one, or one a later chunk's header
            // names) and not yet unmapped; its first CHUNK_HEAD bytes are its header, and the copy below
            // ends the slice's use before the `munmap`.
            let head = unsafe { conv::bytes_at(at, CHUNK_HEAD) };
            let mut w = head.as_chunks::<8>().0.iter().map(|b| usize::from_ne_bytes(*b));
            let (prev, size) = (w.next().unwrap_or(0), w.next().unwrap_or(0));
            let _ = raw::munmap(at, size);
            at = prev;
        }
        c.at.store(0, Relaxed);
        c.next.store(0, Relaxed);
        c.end.store(0, Relaxed);
    });
}

/// `len` zero-filled read-write bytes, never used before. With `arena` (`link`'s views, which end
/// with `link` or are kept with the start's records), from the loader's scratch arena while it has
/// room (no system call, DYN-START-QUICK); otherwise, or when it is full, from the records arena
/// ([`Chunks`]). The views read after the start (`adopt_start`, `own_object`) never take the
/// scratch arena: there, they made `dladdr` report `ld.so` for a `dlopen`ed object's address.
fn scratch(len: usize, name: &[u8], arena: bool) -> &'static mut [u8] {
    let at = arena.then(|| arena_take(len)).flatten().or_else(|| chunk_take(len));
    let at = at.unwrap_or_else(|| fail_with(&[name, b": out of memory for the program's tables\n"], program::FAILURE));
    // UNSAFE(slice): a range of the scratch arena or the records arena, handed out once.
    #[allow(unsafe_code)]
    // SAFETY: [at, at + len) lies in `ARENA` (end checked; atomic words never used as words) or a chunk
    // `chunk_take` mapped read-write; each arena hands a range out once (cursors move back only over given-up,
    // zeroed bytes), so it is zero and unshared; it lives for the process, or until `records_release`, which
    // `link` calls only after the last use of its views.
    unsafe { conv::bytes_at_mut(at, len) }
}

/// Copy `out.len()` bytes of the mapped program at run-time address `at` into `out` (D-27.18).
pub(super) fn read_image(at: usize, out: &mut [u8]) {
    // UNSAFE(slice): bytes of the mapped program, copied before any relocation store.
    #[allow(unsafe_code)]
    // SAFETY: [at, at + len) is the program header table (`AT_PHDR`, ⚑ KERN), the start of its (whole, readable)
    // page, or the file-backed part of one readable `PT_LOAD` mapped by the kernel, `load`, or (ld.so's own ELF
    // header, D-27.23) its first PT_LOAD; the slice lives only for this copy, and nothing stores meanwhile.
    out.copy_from_slice(unsafe { conv::bytes_at(at, out.len()) });
}

/// The `len` file-backed bytes at run-time address `at` of a program `PT_LOAD` that
/// [`niji_ld::elf::Elf::image_span_kind`] calls [`niji_ld::elf::SpanKind::Live`], read in place.
fn live_segment(at: usize, len: usize) -> &'static [u8] {
    // UNSAFE(slice): a PT_LOAD of the program read in place (SpanKind::Live).
    #[allow(unsafe_code)]
    // SAFETY: the caller checked the range is the file-backed part of a readable PT_LOAD, mapped for the
    // process's lifetime. Live means: not writable, the program is not text-relocated, and no segment the
    // relocator may store into overlaps it; the relocator stores only inside writable segments of such an
    // object (reloc `inside`; ld.so's own image not at all), so the bytes do not change until `link` ends.
    unsafe { conv::bytes_at(at, len) }
}

/// The span slots [`image_spans`] can fill for the program header table `table` (`phnum` entries of
/// this machine's byte order): one per `PT_LOAD` and one for `PT_DYNAMIC`'s copy, at most `phnum`.
/// A typical object has 4 `PT_LOAD`s among 10 to 14 headers, so the start's views take about 150
/// bytes less of the scratch arena per object than one slot per header (LOADER-OBJECT-RECORD-2:
/// room for the start's records in the pages its views already touch).
fn span_count(table: &[u8], phnum: usize) -> usize {
    let loads = table.as_chunks::<{ niji_ld::elf::PHDR_SIZE }>().0.iter().take(phnum).filter(|h| h.first_chunk::<4>().is_some_and(|t| u32::from_ne_bytes(*t) == niji_ld::elf::pt::LOAD)).count();
    loads.saturating_add(1).min(phnum)
}

/// `n` empty spans laid over `bytes` (the unique borrow of a [`scratch`] buffer's tail, consumed
/// here): the image reader's span list, sized from the table's `PT_LOAD` count ([`span_count`]), since the number of
/// `PT_LOAD`s has no bound (D-27.15).
fn span_slots(bytes: &'static mut [u8], n: usize, name: &[u8]) -> &'static mut [niji_ld::elf::Span<'static>] {
    use niji_ld::elf::Span;
    let p = bytes.as_mut_ptr().cast::<Span<'static>>();
    if !p.is_aligned() || n.checked_mul(size_of::<Span<'static>>()).is_none_or(|need| need > bytes.len()) {
        fail_with(&[name, b": malformed program headers\n"], program::FAILURE)
    }
    for i in 0..n {
        let slot = p.wrapping_add(i);
        // UNSAFE(slice): one slot of the span list, initialised before the list is formed (D-27.18).
        #[allow(unsafe_code)]
        // SAFETY: `bytes` is the only reference to its memory and is consumed here; `slot` is aligned for `Span`
        // and inside it (`i < n`, and `n` spans fit: checked above).
        unsafe {
            slot.write(Span { vaddr: 0, bytes: &[] });
        }
    }
    // UNSAFE(slice): the span list, in a [`scratch`] buffer (D-27.18).
    #[allow(unsafe_code)]
    // SAFETY: `p` is aligned, `n` spans fit and every one holds a valid empty span (written above); nothing
    // else refers to the memory, and its arena releases it only after the last use ([`records_release`]).
    unsafe {
        core::slice::from_raw_parts_mut(p, n)
    }
}

/// The program as the reader sees it, read from its memory image (ruling #4229, D-27.18): its program
/// header table and `PT_DYNAMIC` copied into one buffer ([`scratch`]), each `PT_LOAD` whose bytes cannot
/// change during loading sliced in place, and each that can change and holds a table copied into a
/// second one, all before the first relocation store. The span list lives in the first buffer, after
/// the table. Returns the reader of the table (checked once) with the spans. `published`:
/// the object's dynamic array may already hold run-time addresses (DL-DYNAMIC-RELOC: `ld.so`'s own
/// from its start, every start-time object's once `link` ended); the copies are turned back into
/// link-time values, so the reader sees what the file holds.
// The span index stays below `spans.len()` (checked before each store).
#[allow(clippy::indexing_slicing)]
pub(super) fn image_view(
    prog: &start::Program,
    bias: usize,
    name: &[u8],
    published: bool,
) -> niji_ld::elf::Elf<'static> {
    use niji_ld::elf::{Span, PHDR_SIZE};
    let table = prog.phnum.saturating_mul(PHDR_SIZE);
    // Pass 1: the header table alone, to find PT_DYNAMIC and size the first mapping. One span per
    // PT_LOAD and one for PT_DYNAMIC's copy: at most phnum (PT_DYNAMIC, required below, is a header
    // that is not a PT_LOAD), in the same buffer after the table (a multiple of 8 bytes from a 16-byte
    // boundary, so aligned for them). Any number of PT_LOADs (D-27.15).
    let whole = prog.phnum.saturating_mul(size_of::<Span<'static>>()).saturating_add(table);
    // Only `link`'s view of the program (`published` false) takes the scratch arena ([`scratch`]).
    let buf = scratch(whole, name, !published);
    let (buf, tail) = buf.split_at_mut(table);
    read_image(prog.phdr, buf);
    let head: &'static [u8] = buf;
    // The slots past the ones the table asks for go back (`whole` was the most it can).
    let n = span_count(head, prog.phnum);
    let (tail, spare) = tail.split_at_mut(n.saturating_mul(size_of::<Span<'static>>()).min(tail.len()));
    arena_give_back(spare);
    let spans = span_slots(tail, n, name);
    let probe = niji_ld::elf::Elf::from_image::<Native>(head, &[]).unwrap_or_else(|_| fail_with(&[name, b": malformed program headers\n"], program::FAILURE));
    image_spans(None, probe, spans, bias, name, published).unwrap_or_else(|what| fail_with(&[name, what], program::FAILURE))
}

/// [`image_view`]'s reading of a mapped object whose program header table has been copied already:
/// `probe`, the image-mode reader of that table (checked once: by [`niji_ld::elf::Elf::from_image`], or
/// by the object's file parse, [`niji_ld::elf::Elf::image_of_file`]), over the spans, written to `spans` (one
/// slot per header), for load bias `bias`; the dynamic array's copy and the segment copies are
/// [`scratch`] buffers.
/// `Err` is the message's text after the object's name: the headers do not describe a readable
/// dynamic array in the mapped image. `file`: the descriptor the object was just mapped from
/// ([`open_start`]), whose bytes the private mapping still shows; the dynamic array's copy is then
/// read from it with one `pread` at the offset its `PT_LOAD` maps, so the loader does not touch
/// that page before the relocator writes it (a read fault and a copy-on-write fault become one).
// The span index stays below `spans.len()` (checked before each store).
#[allow(clippy::indexing_slicing)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn image_spans(
    file: Option<i32>,
    probe: niji_ld::elf::Elf<'static>,
    spans: &'static mut [niji_ld::elf::Span<'static>],
    bias: usize,
    name: &[u8],
    published: bool,
) -> Result<niji_ld::elf::Elf<'static>, &'static [u8]> {
    use niji_ld::elf::{pt, ProgramHeader, Span, SpanKind};
    // The PT_LOADs (up to eight kept) and the first PT_DYNAMIC, from one walk of the headers
    // (LD-ELF-VIEW-ONCE: each later step read every header again); an object with more PT_LOADs
    // walks the table where it reads them, as before.
    let mut kept = [None::<ProgramHeader>; 8];
    let (mut n, mut more, mut dynph) = (0usize, false, None);
    for p in probe.program_headers() {
        if p.p_type == pt::LOAD {
            match kept.get_mut(n) {
                Some(s) => {
                    *s = Some(p);
                    n = n.saturating_add(1);
                }
                None => more = true,
            }
        } else if p.p_type == pt::DYNAMIC && dynph.is_none() {
            dynph = Some(p);
        }
    }
    let loads = || {
        let walk = more.then(|| probe.program_headers().filter(|p| p.p_type == pt::LOAD));
        let few = (!more).then(|| kept.iter().flatten().copied());
        few.into_iter().flatten().chain(walk.into_iter().flatten())
    };
    let run_at = |vaddr: u64| bias.wrapping_add(usize::try_from(vaddr).unwrap_or(usize::MAX));
    let no_dynamic: &'static [u8] = b": no valid dynamic section\n";
    let malformed: &'static [u8] = b": malformed program headers\n";
    let dynph = dynph.ok_or(no_dynamic)?;
    let dlen = usize::try_from(dynph.filesz).unwrap_or(usize::MAX);
    // The array is read from memory only when it lies in the file-backed part of one readable
    // PT_LOAD: the first such PT_LOAD, whose file offset the `pread` below reads from.
    let holder = loads().find(|p| p.flags & 4 != 0 && p.vaddr <= dynph.vaddr && dynph.vaddr.checked_add(dynph.filesz).is_some_and(|e| p.vaddr.checked_add(p.filesz).is_some_and(|f| e <= f)));
    let Some(p) = holder.filter(|_| dlen != 0) else {
        return Err(no_dynamic);
    };
    let buf = scratch(dlen, name, !published);
    match file {
        None => read_image(run_at(dynph.vaddr), buf),
        Some(fd) => {
            let off = dynph.vaddr.wrapping_sub(p.vaddr).checked_add(p.offset).and_then(|o| i64::try_from(o).ok()).ok_or(no_dynamic)?;
            let n = i64::try_from(dlen).map_err(|_| no_dynamic)?;
            if
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `pread64(2)`.
                unsafe { crate::ffi_sys::niji_sys_pread64(i64::from(fd), buf.as_mut_ptr().cast::<c_void>(), n, off) } != n {
                return Err(no_dynamic);
            }
        }
    }
    // A published array (DL-DYNAMIC-RELOC) back to link-time values: the reader's one view.
    let unpublish = published && probe.published_dynamic().is_some();
    let link_time = u64::try_from(bias).unwrap_or(0).wrapping_neg();
    if unpublish {
        niji_ld::elf::shift_address_entries(buf, link_time);
    }
    let dynamic: &'static [u8] = buf;
    // Pass 2: the PT_LOADs that change and hold a table, copied into one buffer.
    // The entries the segments' kinds read, read once (LD-OBJECT-ONCE).
    let tables = probe.image_tables(dynamic);
    // Each PT_LOAD's kind, worked out once (each asks about every header): two bits per PT_LOAD for
    // the first 32, a later one (rare) asked again where it is needed.
    let code = |k: SpanKind| match k {
        SpanKind::Unseen => 0u64,
        SpanKind::Live => 1,
        SpanKind::Copy => 2,
    };
    let shift = |i: usize| u32::try_from(i).unwrap_or(0).wrapping_mul(2);
    // The bytes the Copy segments take, summed in the same pass.
    let (mut known, mut copy_len) = (0u64, 0usize);
    for (i, p) in loads().enumerate() {
        let k = probe.image_span_kind_with(&p, &tables);
        if i < 32 {
            known |= code(k).wrapping_shl(shift(i));
        }
        if k == SpanKind::Copy {
            copy_len = copy_len.saturating_add(usize::try_from(p.filesz).unwrap_or(usize::MAX));
        }
    }
    let kind_of = |i: usize, p: &niji_ld::elf::ProgramHeader| match (i < 32).then(|| known.wrapping_shr(shift(i)) & 3) {
        Some(0) => SpanKind::Unseen,
        Some(1) => SpanKind::Live,
        Some(_) => SpanKind::Copy,
        None => probe.image_span_kind_with(p, &tables),
    };
    let mut copies: &'static mut [u8] = &mut [];
    if copy_len != 0 {
        copies = scratch(copy_len, name, !published);
    }
    let mut k = 0usize;
    for kind in [SpanKind::Copy, SpanKind::Live] {
        for (_, p) in loads().enumerate().filter(|(i, p)| kind_of(*i, p) == kind) {
            let len = usize::try_from(p.filesz).unwrap_or(usize::MAX);
            // A Copy or Live segment is a readable PT_LOAD with file-backed bytes (`image_span_kind_with`),
            // so it maps itself: `mapped` holds without walking the headers again (LD-ELF-VIEW-ONCE).
            if k == spans.len() {
                return Err(malformed);
            }
            let bytes: &'static [u8] = if kind == SpanKind::Copy {
                let (now, rest) = core::mem::take(&mut copies).split_at_mut(len);
                read_image(run_at(p.vaddr), now);
                // The array's bytes in a whole-segment copy (searched before PT_DYNAMIC's own) too.
                let inner = dynph.vaddr.checked_sub(p.vaddr).and_then(|o| usize::try_from(o).ok());
                if let Some(d) = inner.and_then(|o| now.get_mut(o..o.saturating_add(dlen))).filter(|_| unpublish) {
                    niji_ld::elf::shift_address_entries(d, link_time);
                }
                copies = rest;
                now
            } else {
                live_segment(run_at(p.vaddr), len)
            };
            spans[k] = Span { vaddr: p.vaddr, bytes };
            k = k.saturating_add(1);
        }
        if kind == SpanKind::Copy {
            // After the whole-segment copies, before the live slices: PT_DYNAMIC's own copy.
            if k == spans.len() {
                return Err(malformed);
            }
            spans[k] = Span { vaddr: dynph.vaddr, bytes: dynamic };
            k = k.saturating_add(1);
        }
    }
    let spans: &'static [Span<'static>] = spans;
    // The table was checked once, as `probe` (D-27.97).
    probe.with_spans(&spans[..k]).ok_or(malformed)
}

/// A dependency's mapped `file` as the relocator sees it (load bias `bias`). Its `name` may come from
/// the program's string table (an image span), so any lifetime.
pub(super) fn parse<'a>(file: &'static [u8], name: &'a [u8], bias: u64) -> niji_ld::reloc::Obj<'a> {
    let elf = niji_ld::elf::Elf::parse::<Native>(file).unwrap_or_else(|_| fail_with(&[name, b": not a valid ELF file for this machine\n"], program::FAILURE));
    let dynm = elf.dynamic().ok().flatten().unwrap_or_else(|| fail_with(&[name, b": no valid dynamic section\n"], program::FAILURE));
    niji_ld::reloc::Obj::new(dynm, bias, name, None)
}

/// The interpreter as an object of the scope (D-27.20), read from its own memory image like the
/// program ([`image_view`], D-27.23): its ELF header at [`OWN_BASE`] (the first bytes of its first
/// `PT_LOAD`) gives its program header table; no file is opened. It relocated itself at its start,
/// so its writable segments already hold their final values and the reader copies those holding a
/// table before the relocator runs, as for the program.
pub(super) fn own_object(name: &'static [u8]) -> niji_ld::reloc::Obj<'static> {
    let base = OWN_BASE.load(Relaxed);
    let mut header = [0u8; niji_ld::elf::EHDR_SIZE];
    read_image(base, &mut header);
    let Some((phoff, phnum)) = boot::own_headers(&header) else { fail_with(&[name, b": malformed program headers\n"], program::FAILURE) };
    let me = start::Program { phdr: base.wrapping_add(usize::try_from(phoff).unwrap_or(usize::MAX)), phnum, entry: 0 };
    let elf = image_view(&me, base, name, true);
    let dynm = elf.dynamic().ok().flatten().unwrap_or_else(|| fail_with(&[name, b": no valid dynamic section\n"], program::FAILURE));
    niji_ld::reloc::Obj::new(dynm, u64::try_from(base).unwrap_or(0), name, None)
}

/// The program's COPY of each of `niji_ld::reloc::NOTED_COPIES` (0: none), noted while the
/// program is relocated at start (only the program has COPY relocations, and it is relocated once).
static CTYPE_COPIES: [core::sync::atomic::AtomicUsize; 6] = [const { core::sync::atomic::AtomicUsize::new(0) }; 6];
/// Whether [`CTYPE_COPIES`] holds a note.
static CTYPE_COPIED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The address of the loader's COPY note for the C library (`StartInfo::ctype_copies`): six words,
/// each the program's COPY of the legacy ctype object of that place or 0; 0 when the program has
/// none of them (the common case: the C library then reads nothing).
pub(super) fn ctype_copies_address() -> usize {
    if CTYPE_COPIED.load(Relaxed) { CTYPE_COPIES.as_ptr().expose_provenance() } else { 0 }
}

/// Per-load lazy binding mode carried explicitly by [`ProcImage`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LazyMode {
    /// Bind all `JUMP_SLOT`s eagerly (`LD_BIND_NOW`, `RTLD_NOW`, `RTLD_DEEPBIND`, or non-relocation uses).
    Eager,
    /// Startup lazy binding: handles come from static start-time `NODES`.
    Start,
    /// `dlopen` lazy binding: handles come from the live `Loader`'s node table.
    Dlopen,
}

/// The process's memory as the relocator writes it ([`niji_ld::reloc::Image`]).
#[derive(Clone, Copy)]
pub(super) struct ProcImage {
    lazy: LazyMode,
}

impl ProcImage {
    pub(super) const fn eager() -> Self {
        Self { lazy: LazyMode::Eager }
    }

    pub(super) const fn with_lazy(lazy: LazyMode) -> Self {
        Self { lazy }
    }
}

impl niji_ld::reloc::Image for ProcImage {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        let Ok(at) = word(at) else { return };
        // UNSAFE(slice): a relocated field of a loaded object.
        #[allow(unsafe_code)]
        // SAFETY: the relocator checked [at, at + len) lies in a segment of the object that is mapped
        // writable at this moment, and nothing else of the process runs yet.
        unsafe { conv::bytes_at_mut(at, bytes.len()) }.copy_from_slice(bytes);
    }

    fn load(&mut self, at: u64, out: &mut [u8]) {
        let Ok(at) = word(at) else { return };
        // UNSAFE(slice): a word of a loaded object's segment.
        #[allow(unsafe_code)]
        // SAFETY: the relocator checked the range lies in a mapped, readable segment of the object.
        out.copy_from_slice(unsafe { conv::bytes_at(at, out.len()) });
    }

    fn copy(&mut self, to: u64, from: u64, len: u64) {
        let (Ok(to), Ok(from), Ok(len)) = (word(to), word(from), word(len)) else { return };
        // UNSAFE(slice): a provider's data, the source of a COPY relocation.
        #[allow(unsafe_code)]
        // SAFETY: the relocator checked [from, from + len) lies in a mapped segment of the provider.
        let src = unsafe { conv::bytes_at(from, len) };
        // UNSAFE(slice): the program's copy of that data.
        #[allow(unsafe_code)]
        // SAFETY: the relocator checked [to, to + len) lies in a writable segment of the program, a
        // different object from the provider (so the ranges do not overlap).
        unsafe { conv::bytes_at_mut(to, len) }.copy_from_slice(src);
        debug::note_copy(to, from, len);
    }

    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn call(&mut self, resolver: u64) -> u64 {
        let v =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call0(word(resolver).unwrap_or(0)) };
        u64::from_ne_bytes(v.to_ne_bytes())
    }

    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        raw::mprotect(word(at)?, word(len)?, prot).map_err(|_| ())
    }

    fn tlsdesc_static(&mut self) -> Option<u64> {
        Some(crate::arch::tlsdesc_static())
    }

    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        let node = match self.lazy {
            LazyMode::Eager => return None,
            LazyMode::Start => super::dlopen::start_node_address(i),
            LazyMode::Dlopen => super::dlopen::node_address(i),
        };
        let node = u64::try_from(node).ok().filter(|&n| n != 0)?;
        Some([node, crate::arch::lazy_bind()]).filter(|w| w[1] != 0)
    }

    fn tlsdesc_dynamic(&mut self, module: u64, offset: u64) -> Option<[u64; 2]> {
        let record = super::tls::desc_record(module, offset)?;
        Some([crate::arch::tlsdesc_dynamic(), u64::try_from(record).ok()?])
    }

    fn warn(&mut self, parts: &[&[u8]]) {
        write_all(2, b"ld.so: ");
        parts.iter().for_each(|p| write_all(2, p));
    }

    fn noted_copy(&mut self, k: usize, to: u64) {
        if let (Some(slot), Ok(to)) = (CTYPE_COPIES.get(k), word(to)) {
            slot.store(to, Relaxed);
            CTYPE_COPIED.store(true, Relaxed);
        }
    }

    #[allow(clippy::inline_always, reason = "applies one RELR bitmap word inside the relocation loop")]
    #[inline(always)]
    fn add_bits(&mut self, at: u64, bits: u64, bias: u64, little: bool) {
        // The words are in the process's own byte order unless `little` says otherwise.
        let Ok(base) = word(at) else { return };
        if little != cfg!(target_endian = "little") {
            return niji_ld::reloc::add_bits_by_word(self, at, bits, bias, little);
        }
        let mut rest = bits;
        while rest != 0 {
            let w = core::ptr::with_exposed_provenance_mut::<u64>(base.wrapping_add(usize::try_from(rest.trailing_zeros()).unwrap_or(0).wrapping_mul(8)));
            rest &= rest.wrapping_sub(1);
            // UNSAFE(slice): one relocated word of a loaded object, read.
            #[allow(unsafe_code)]
            // SAFETY: the relocator checked each word `at + 8 * k` of the bitmap lies in a
            // segment of the object mapped readable and writable at this moment. RELR does not
            // promise alignment: the access is unaligned.
            let v = unsafe { w.read_unaligned() };
            // UNSAFE(slice): the same word, written back with the bias added.
            #[allow(unsafe_code)]
            // SAFETY: as for the read; nothing else of the process runs yet, so no other
            // reference to the word exists.
            unsafe { w.write_unaligned(v.wrapping_add(bias)) };
        }
    }
}

/// `AT_FDCWD` (kernel UAPI `linux/fcntl.h`): a relative path is taken from the current directory.
pub(super) const AT_FDCWD: i64 = -100;

/// The file `ld.so PROGRAM` (or `--list PROGRAM`) runs for the argument `name`, NUL-terminated as
/// `name` is: `name` itself when it holds a `/`, else the path the loader cache gives for it
/// ([`program::find`], D-27.69: never the working directory). A name the cache does not have ends
/// the start as the reference does (probed): `NAME: error while loading shared libraries: NAME:
/// cannot open shared object file`, status 127. Cold: only the loader run as a command comes here.
#[cold]
#[inline(never)]
pub(super) fn program_file(name: &'static [u8], env: &List<'_>) -> &'static [u8] {
    if name.contains(&b'/') {
        return name;
    }
    let cache = read_cache();
    let ctx = env.ctx(cache.as_ref().map(|(_, c)| c).into());
    let found = match program::find(name, cache.as_ref().map(|(_, c)| c), Native::CACHE_FLAGS, ctx.hwcaps) {
        // The store's copy ends in a NUL and stays mapped for the process, as `name` does.
        program::Found::Cache(path) => PathStore::default().keep(path).map_err(|_| b"cannot allocate memory".as_slice()),
        program::Found::NotFound => Err(b"cannot open shared object file".as_slice()),
        program::Found::AsGiven => Ok(name),
    };
    if let Some((f, _)) = cache {
        let _ = raw::munmap(f.as_ptr().expose_provenance(), f.len());
    }
    found.unwrap_or_else(|text| {
        if name.is_empty() {
            // An empty name: no name before the reason (probed).
            for part in [&b": error while loading shared libraries: "[..], text, b"\n"] {
                write_all(2, part);
            }
            exit(program::FAILURE)
        }
        fail_loading(name, name, text)
    })
}

/// Open, read and map the program file named by the NUL-terminated path at `path` (`ld.so PROGRAM`)
/// with pages of `page` bytes: [`map::load`] (one reservation, each `PT_LOAD` inside it, nothing left
/// mapped on failure). The program and its load bias. Read from its headers as a start dependency is
/// ([`program_from_headers`], D-27.92): no whole-file view, so four mapping calls fewer; any file
/// those headers do not settle goes through [`program_by_view`], which gives every refusal.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn load(path: usize, page: u64, ld: &start::LdEnv<'_>, secure: bool) -> (start::Program, usize) {
    let (fd32, len) = open_program(path);
    let loaded = match program_from_headers(fd32, len, page) {
        Some(loaded) => loaded,
        None => program_by_view(path, fd32, len, page, ld, secure),
    };
    let _ =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
        unsafe { crate::ffi_sys::niji_sys_close(i64::from(fd32)) };
    let at = |v: u64| usize::try_from(v).unwrap_or(0);
    (start::Program { phdr: at(loaded.phdr), phnum: usize::from(loaded.phnum), entry: at(loaded.entry) }, at(loaded.bias))
}

/// The program open at `fd` (`len` bytes) mapped from its first bytes, read with one `pread`
/// ([`read_headers`], [`map::plan_headers`], [`map::map_planned`], the mapper and checks the whole
/// file's [`map::load`] uses); the headers' bytes go back to the scratch arena. `None`, with nothing
/// left mapped, for a file whose headers do not lie in the first bytes read, that they refuse, that
/// asks for an executable stack, or that does not map: the caller reads it whole.
#[inline(never)]
fn program_from_headers(fd: i32, len: usize, page: u64) -> Option<map::Loaded> {
    let head = read_headers(fd, len).ok().flatten()?;
    let loaded = elf::Elf::parse::<Native>(head).ok().and_then(|elf| {
        let plan = map::plan_headers::<Native>(&elf, page, u64::try_from(len).unwrap_or(u64::MAX)).ok()?;
        map::map_planned(&mut ProgramMapper(StartMapper { fd }), &elf, &plan, head, page).ok()
    });
    arena_give_back(head);
    loaded
}

/// [`load`] for a program [`program_from_headers`] does not map: the file read whole through a view,
/// with every refusal and COMPAT-19's executable-stack acceptance. Ends the start on a refusal.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn program_by_view(path: usize, fd32: i32, len: usize, page: u64, ld: &start::LdEnv<'_>, secure: bool) -> map::Loaded {
    let fail = |msg: &[u8]| -> ! { fail_program(path, msg) };
    let fd = i64::from(fd32);
    let file_at = map_view(fd32, len).unwrap_or_else(|_| fail(b"cannot read the program\n"));
    // UNSAFE(slice): the program file, mapped read-only above.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `file_at` are a private read-only mapping of the file, unmapped only
    // after the last use of this slice below.
    let file = unsafe { conv::bytes_at(file_at, len) };
    if !file.starts_with(b"\x7fELF") {
        fail(b"invalid ELF header");
    }
    let loaded = match map::load::<Native, _>(&mut ProgramMapper(StartMapper { fd: fd32 }), file, page) {
        // COMPAT-19: `run` checks the program's request again and refuses it there when not accepted.
        Err(map::MapError::ExecutableStack) if program_accepted(ld, secure, fd32) => map::load_accepting_exec_stack::<Native, _>(&mut ProgramMapper(StartMapper { fd: fd32 }), file, page),
        Err(map::MapError::ExecutableStack) => refuse_exec_stack_program(0, path),
        other => other,
    };
    unmap_view(file_at, len);
    loaded.unwrap_or_else(|e| {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        fail(e.message())
    })
}

/// End the start for the program file named at `path` (NUL-terminated): `PROGRAM: error while loading
/// shared libraries: PROGRAM: <reason>`, status 127 (the reference's form, probed; LDSO-RUN-PROGRAM).
#[cold]
#[inline(never)]
pub(super) fn fail_program(path: usize, msg: &[u8]) -> ! {
    let name = c_string(path);
    fail_loading(name, name, msg.strip_suffix(b"\n").unwrap_or(msg))
}

/// Open the program file `ld.so PROGRAM` (or `--list PROGRAM`) names at `path` (NUL-terminated):
/// its descriptor and size, or the start ends ([`fail_program`]) with the reference's reasons for a
/// missing or unreadable file, a directory and a file shorter than an ELF header (probed:
/// LDSO-RUN-PROGRAM for running, LDSO-PROGRAM-OPTIONS-REST for `--list`). Cold: program mode only.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn open_program(path: usize) -> (i32, usize) {
    let fail = |msg: &[u8]| -> ! { fail_program(path, msg) };
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, core::ptr::with_exposed_provenance(path), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    if fd < 0 {
        fail(match fd {
            -2 => niji_ld::dlopen::FILE_MISSING,
            -13 => b"cannot open shared object file: Permission denied",
            _ => b"cannot open shared object file",
        });
    }
    let fd32 = i32::try_from(fd).unwrap_or(-1);
    let mut st = niji_kernel::uapi::Stat::default();
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } != 0 {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        fail(b"cannot read file data");
    }
    let kind = st.mode & niji_kernel::uapi::S_IFMT;
    if kind == niji_kernel::uapi::S_IFDIR {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        fail(b"cannot read file data: Error 21");
    }
    if kind != niji_kernel::uapi::S_IFREG {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        fail(b"cannot read file data: not a regular file");
    }
    let len = usize::try_from(st.size).ok().filter(|&n| n >= niji_ld::elf::EHDR_SIZE).unwrap_or_else(|| fail(b"file too short"));
    (fd32, len)
}

/// The mapper's system calls ([`map::Mapper`]) on one object's file descriptor.
pub(super) struct SysMapper {
    pub(super) fd: i32,
}

impl map::Mapper for SysMapper {
    fn reserve(&mut self, at: Option<u64>, len: u64) -> Result<u64, ()> {
        let (hint, flags) = match at {
            Some(a) => (a, MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_FIXED_NOREPLACE_I32),
            None => (0, MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32),
        };
        let r = raw::mmap(word(hint)?, word(len)?, 0, flags, -1, 0).map_err(|_| ())?;
        u64::try_from(r).map_err(|_| ())
    }

    fn map_file(&mut self, at: u64, len: u64, prot: i32, offset: u64) -> Result<(), ()> {
        let off = i64::try_from(offset).map_err(|_| ())?;
        raw::mmap(word(at)?, word(len)?, prot, MAP_PRIVATE_I32 | MAP_FIXED_I32, self.fd, off).map(|_| ()).map_err(|_| ())
    }

    fn map_zero(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        raw::mmap(word(at)?, word(len)?, prot, MAP_PRIVATE_I32 | MAP_FIXED_I32 | MAP_ANONYMOUS_I32, -1, 0).map(|_| ()).map_err(|_| ())
    }

    fn store(&mut self, at: u64, len: u64, bytes: Option<&[u8]>) {
        let (Ok(at), Ok(len)) = (word(at), word(len)) else { return };
        // UNSAFE(slice): bytes of a segment page the mapper mapped writable just before this call.
        #[allow(unsafe_code)]
        // SAFETY: `map::load` calls `store` only on [at, at + len) inside a page it mapped private and
        // writable through this mapper, before anything else can see the object.
        let dst = unsafe { conv::bytes_at_mut(at, len) };
        match bytes {
            Some(b) => dst.iter_mut().zip(b).for_each(|(d, s)| *d = *s),
            None => dst.fill(0),
        }
    }

    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        raw::mprotect(word(at)?, word(len)?, prot).map_err(|_| ())
    }

    fn unmap(&mut self, at: u64, len: u64) {
        if let (Ok(at), Ok(len)) = (word(at), word(len)) {
            let _ = raw::munmap(at, len);
        }
    }
}

/// [`SysMapper`] for the objects of the start (its dependencies; the program `ld.so PROGRAM` maps
/// goes through [`ProgramMapper`]): never unmapped, so
/// an aligned reservation's slack stays reserved, inaccessible, rather than being trimmed by two
/// `munmap`s ([`map::Mapper::keeps_slack`], DYN-START-RING).
pub(super) struct StartMapper {
    pub(super) fd: i32,
}

impl map::Mapper for StartMapper {
    fn reserve(&mut self, at: Option<u64>, len: u64) -> Result<u64, ()> {
        SysMapper { fd: self.fd }.reserve(at, len)
    }

    fn map_file(&mut self, at: u64, len: u64, prot: i32, offset: u64) -> Result<(), ()> {
        SysMapper { fd: self.fd }.map_file(at, len, prot, offset)
    }

    fn map_zero(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        SysMapper { fd: self.fd }.map_zero(at, len, prot)
    }

    fn store(&mut self, at: u64, len: u64, bytes: Option<&[u8]>) {
        SysMapper { fd: self.fd }.store(at, len, bytes);
    }

    /// One `pread` from the object's descriptor into the page `map_segment` just mapped writable
    /// ([`open_start`] holds only the file's headers).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn store_file(&mut self, at: u64, len: u64, offset: u64) -> Result<(), ()> {
        let (n, off) = (i64::try_from(len).map_err(|_| ())?, i64::try_from(offset).map_err(|_| ())?);
        let got =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `pread64(2)`.
            unsafe { crate::ffi_sys::niji_sys_pread64(i64::from(self.fd), core::ptr::with_exposed_provenance_mut::<c_void>(word(at)?), n, off) };
        if got == n { Ok(()) } else { Err(()) }
    }

    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        SysMapper { fd: self.fd }.protect(at, len, prot)
    }

    fn unmap(&mut self, at: u64, len: u64) {
        SysMapper { fd: self.fd }.unmap(at, len);
    }

    fn keeps_slack(&self) -> bool {
        true
    }

    fn maps_span(&self) -> bool {
        true
    }

    /// The file mapped anywhere: the reservation and the first segment in one `mmap`.
    fn map_span(&mut self, len: u64, prot: i32, offset: u64) -> Result<u64, ()> {
        let off = i64::try_from(offset).map_err(|_| ())?;
        let r = raw::mmap(0, word(len)?, prot, MAP_PRIVATE_I32, self.fd, off).map_err(|_| ())?;
        u64::try_from(r).map_err(|_| ())
    }
}

/// [`StartMapper`] for the program `ld.so PROGRAM` maps (program mode only): an aligned
/// reservation's slack is trimmed, not kept, so the program takes the address space it takes when
/// the kernel maps it for an exec (LDSO-PROGRAM-MODE-SPACE, D-27.98: up to `p_align` minus a page
/// more otherwise, 2 MiB for a 2 MiB-aligned program). The start's dependencies keep
/// [`StartMapper`]'s rule in both modes.
pub(super) struct ProgramMapper(pub(super) StartMapper);

impl map::Mapper for ProgramMapper {
    fn reserve(&mut self, at: Option<u64>, len: u64) -> Result<u64, ()> {
        self.0.reserve(at, len)
    }

    fn map_file(&mut self, at: u64, len: u64, prot: i32, offset: u64) -> Result<(), ()> {
        self.0.map_file(at, len, prot, offset)
    }

    fn map_zero(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        self.0.map_zero(at, len, prot)
    }

    fn store(&mut self, at: u64, len: u64, bytes: Option<&[u8]>) {
        self.0.store(at, len, bytes);
    }

    fn store_file(&mut self, at: u64, len: u64, offset: u64) -> Result<(), ()> {
        self.0.store_file(at, len, offset)
    }

    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        self.0.protect(at, len, prot)
    }

    fn unmap(&mut self, at: u64, len: u64) {
        self.0.unmap(at, len);
    }

    fn maps_span(&self) -> bool {
        self.0.maps_span()
    }

    fn map_span(&mut self, len: u64, prot: i32, offset: u64) -> Result<u64, ()> {
        self.0.map_span(len, prot, offset)
    }
}

/// An address or length as a machine word.
fn word(v: u64) -> Result<usize, ()> {
    usize::try_from(v).map_err(|_| ())
}

/// `mmap` flags as `i32` (kernel UAPI `asm-generic/mman*.h`, `linux/mman.h`).
pub(super) const MAP_PRIVATE_I32: i32 = 0x02;
const MAP_FIXED_I32: i32 = 0x10;
pub(super) const MAP_ANONYMOUS_I32: i32 = 0x20;
const MAP_FIXED_NOREPLACE_I32: i32 = 0x10_0000;
const MAP_NORESERVE_I32: i32 = 0x4000;
/// `PROT_NONE` (kernel UAPI `asm-generic/mman-common.h`).
const PROT_NONE_I32: i32 = 0;

/// The alignment of a whole-file view ([`map_view`]): the kernel's default fault-around window
/// (`fault_around_bytes`, 64 KiB), the unit in which a read of a file-backed mapping maps pages in.
const VIEW_ALIGN: usize = 0x1_0000;

/// Map the first `len` bytes of the file `fd` private and read-only at an address the loader
/// chooses, a multiple of [`VIEW_ALIGN`]: the view's pages then share fault-around windows exactly
/// as their file offsets do, so the faults its reads cost do not depend on where the kernel would
/// have put the mapping (which varies with the file system holding the file: DYN-START-SPEED-2).
/// The address range is reserved oversized and inaccessible first, the file is mapped over its
/// aligned part, and both ends are given back, so the result is one mapping of exactly `len`
/// bytes (rounded to the page) that `munmap(at, len)` removes. Nothing stays mapped on failure.
pub(super) fn map_view(fd: i32, len: usize) -> Result<usize, ()> {
    if views_hidden() {
        return map_view_hidden(fd, len, |at, n| raw::mprotect(at, n, map::PROT_READ).map_err(|_| ()));
    }
    map_view_as(fd, len, map::PROT_READ)
}

/// [`map_view`] with the protection `prot`: from the start's view arena when it has room, else on
/// its own.
#[inline(always)]
fn map_view_as(fd: i32, len: usize, prot: i32) -> Result<usize, ()> {
    if VIEWS_STATE.load(Relaxed) != VIEWS_NONE
        && let Some(at) = views_take(len) {
            return raw::mmap(at, len, prot, MAP_PRIVATE_I32 | MAP_FIXED_I32, fd, 0).map_err(|_| ());
        }
    map_view_alone(fd, len, prot)
}

/// [`VIEWS_HIDDEN`]: not asked yet.
const HIDDEN_UNKNOWN: u8 = 0;
/// [`VIEWS_HIDDEN`]: views are mapped readable (the bare machine).
const HIDDEN_NO: u8 = 1;
/// [`VIEWS_HIDDEN`]: views are mapped inaccessible, then made readable ([`map_view_hidden`]).
const HIDDEN_YES: u8 = 2;

/// Whether whole-file views are hidden from valgrind ([`views_hidden`]): asked once per process.
static VIEWS_HIDDEN: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(HIDDEN_UNKNOWN);

/// Whether this process runs under valgrind, whose debug-information reader records every readable
/// mapping of an object file made before the object's segments, as a mapping of the object, and keeps
/// it after `munmap` (valgrind 3.24 `di_notify_mmap`, ruling #7301): a whole-file view covers every
/// read-only segment's file range, so valgrind would take those segments' load bias (`.eh_frame`,
/// `.rodata`) from the view, and every stack walk through the object would use unwind data read from
/// the wrong address. A mapping made inaccessible is not recorded, and a later `mprotect` is not
/// either. On the bare machine the views stay as they were (one `mmap` each): the client request
/// costs a few instructions once per process, never a system call.
#[inline]
fn views_hidden() -> bool {
    match VIEWS_HIDDEN.load(Relaxed) {
        HIDDEN_UNKNOWN => views_hidden_ask(),
        v => v == HIDDEN_YES,
    }
}

/// [`views_hidden`]'s first call: valgrind's `RUNNING_ON_VALGRIND` client request.
#[cold]
#[inline(never)]
fn views_hidden_ask() -> bool {
    let hidden = crate::ffi::niji_machine_running_on_valgrind() != 0;
    VIEWS_HIDDEN.store(if hidden { HIDDEN_YES } else { HIDDEN_NO }, Relaxed);
    hidden
}

/// [`map_view`] under valgrind ([`views_hidden`]): the view is mapped inaccessible, so the tool does
/// not take it for a mapping of the object, then made readable by `reveal(at, len)` (an `mprotect`).
/// Nothing stays mapped on failure. One system call per view more than [`map_view_as`].
#[cold]
#[inline(never)]
fn map_view_hidden(fd: i32, len: usize, reveal: impl FnOnce(usize, usize) -> Result<(), ()>) -> Result<usize, ()> {
    let at = map_view_as(fd, len, PROT_NONE_I32)?;
    if reveal(at, len).is_err() {
        unmap_view(at, len);
        return Err(());
    }
    Ok(at)
}

/// [`map_view`] outside the view arena: its own aligned reservation, trimmed to the view.
fn map_view_alone(fd: i32, len: usize, prot: i32) -> Result<usize, ()> {
    const PAGE: usize = 0x1000;
    let mapped = len.checked_add(PAGE - 1).ok_or(())? & !(PAGE - 1);
    let span = mapped.checked_add(VIEW_ALIGN).ok_or(())?;
    let raw = raw::mmap(0, span, 0, MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32, -1, 0).map_err(|_| ())?;
    // `raw` is page-aligned, so `at` is within the first VIEW_ALIGN - PAGE bytes and the view fits.
    let at = raw.wrapping_add(VIEW_ALIGN - 1) & !(VIEW_ALIGN - 1);
    if raw::mmap(at, len, prot, MAP_PRIVATE_I32 | MAP_FIXED_I32, fd, 0).is_err() {
        let _ = raw::munmap(raw, span);
        return Err(());
    }
    // User addresses (below 2^47) plus lengths the kernel accepted: none of these wrap.
    if at != raw {
        let _ = raw::munmap(raw, at.wrapping_sub(raw));
    }
    let end = at.wrapping_add(mapped);
    let _ = raw::munmap(end, raw.wrapping_add(span).wrapping_sub(end));
    Ok(at)
}

/// Address space of the start's view arena ([`views_arm`]): inaccessible until a view is mapped
/// into it, so it commits no memory; a start whose views do not fit maps the rest on their own.
/// 64 MiB (libc.so.6's view is about 6 MiB): every mapping made while it is open lands below it, and
/// at 1 GiB that moved them into another 1 GiB page-table range than the loader's. (The 1 GiB build
/// measured +11.6k kernel instructions on an empty main on the Zen 1 host, together with a text
/// layout split fixed at the same time; the two were not measured apart.)
const VIEWS_LEN: usize = 64 << 20;

/// [`VIEWS_STATE`]: no arena (every view is mapped on its own).
const VIEWS_NONE: u8 = 0;
/// [`VIEWS_STATE`]: armed by `link`, reserved at the first view.
const VIEWS_ARMED: u8 = 1;
/// [`VIEWS_STATE`]: reserved at [`VIEWS_AT`].
const VIEWS_OPEN: u8 = 2;

/// Whether the start's views come from the arena ([`VIEWS_NONE`], [`VIEWS_ARMED`], [`VIEWS_OPEN`]).
static VIEWS_STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(VIEWS_NONE);
/// The arena's reservation (`VIEWS_LEN + VIEW_ALIGN` bytes from here) while [`VIEWS_OPEN`].
static VIEWS_AT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// Bytes of the arena handed out, from its first [`VIEW_ALIGN`] boundary; only grows.
static VIEWS_USED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Take the start's whole-file views (`link`, which runs before any other thread exists) from one
/// arena (DYN-START-RING): one inaccessible reservation at the first view, each view then mapped
/// over its next [`VIEW_ALIGN`]-aligned slot with one `mmap` (same alignment, so the same faults,
/// as [`map_view_alone`]'s), and the whole arena unmapped by one `munmap` ([`views_close`]). Four
/// system calls fewer per loaded object than a reservation and two trims per view and an unmap
/// each. A start with no dependency reserves nothing.
pub(super) fn views_arm() {
    let _ = VIEWS_STATE.compare_exchange(VIEWS_NONE, VIEWS_ARMED, Relaxed, Relaxed);
}

/// The next arena slot for a view of `len` bytes, reserving the arena first when armed; `None`
/// without an arena or when the view does not fit (the caller maps it on its own).
fn views_take(len: usize) -> Option<usize> {
    if VIEWS_STATE.load(Relaxed) == VIEWS_ARMED {
        let span = VIEWS_LEN.checked_add(VIEW_ALIGN)?;
        let Ok(at) = raw::mmap(0, span, 0, MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32, -1, 0) else {
            // No address space for it (an RLIMIT_AS): every view on its own.
            VIEWS_STATE.store(VIEWS_NONE, Relaxed);
            return None;
        };
        VIEWS_AT.store(at, Relaxed);
        VIEWS_STATE.store(VIEWS_OPEN, Relaxed);
    }
    if VIEWS_STATE.load(Relaxed) != VIEWS_OPEN {
        return None;
    }
    // A page-aligned user address plus a length the kernel accepted: no wrap.
    let first = VIEWS_AT.load(Relaxed).wrapping_add(VIEW_ALIGN - 1) & !(VIEW_ALIGN - 1);
    let from = VIEWS_USED.load(Relaxed);
    let end = from.checked_add(len.checked_next_multiple_of(VIEW_ALIGN)?).filter(|&e| e <= VIEWS_LEN)?;
    VIEWS_USED.store(end, Relaxed);
    Some(first.wrapping_add(from))
}

/// Give back the view [`map_view`] made at `at` (`len` bytes). A view inside the arena stays until
/// [`views_close`] unmaps the arena whole: unmapping it alone would open a hole another mapping
/// could take, which the arena's own unmap would then remove.
pub(super) fn unmap_view(at: usize, len: usize) {
    let base = VIEWS_AT.load(Relaxed);
    let inside = VIEWS_STATE.load(Relaxed) == VIEWS_OPEN && at >= base && at.wrapping_sub(base) < VIEWS_LEN.wrapping_add(VIEW_ALIGN);
    if !inside {
        let _ = raw::munmap(at, len);
    }
}

/// End the start's view arena: unmap it with every view in it, after the last use and the last
/// [`unmap_view`] of any of them. Later views (`dlopen`) are mapped on their own, and may reuse
/// the range.
pub(super) fn views_close() {
    if VIEWS_STATE.swap(VIEWS_NONE, Relaxed) == VIEWS_OPEN {
        let _ = raw::munmap(VIEWS_AT.swap(0, Relaxed), VIEWS_LEN.wrapping_add(VIEW_ALIGN));
    }
}

/// Open the NUL-terminated `path` and map the whole file read-only: the file and its descriptor
/// (list mode; [`open_file`] is the run path's opener, which also gives the file's identity).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn open_whole(path: &[u8]) -> Option<(&'static [u8], i64)> {
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    if fd < 0 {
        return None;
    }
    let mut st = niji_kernel::uapi::Stat::default();
    let len = (
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } == 0
        && st.mode & niji_kernel::uapi::S_IFMT == niji_kernel::uapi::S_IFREG)
        .then(|| usize::try_from(st.size).ok().filter(|&n| n > 0))
        .flatten();
    let at = len.and_then(|len| map_view(i32::try_from(fd).unwrap_or(-1), len).ok());
    let (Some(len), Some(at)) = (len, at) else {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        return None;
    };
    // UNSAFE(slice): a file mapped read-only above, never unmapped while the slice is in use.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file; the list mode keeps
    // every such mapping until the process exits (the caller unmaps only a file it rejects, after its
    // last use).
    let file = unsafe { conv::bytes_at(at, len) };
    Some((file, fd))
}

/// The cache (R14-3 (a): `<prefix>/etc/ld.so.cache`), mapped read-only and parsed: the mapping and
/// the reader, or `None` when it is missing, unreadable or inconsistent ("no cache", threat model
/// rule 5; an inconsistent file is unmapped). One reader for program start, `--list` and `dlopen`;
/// none after `ld.so --inhibit-cache` (`state::cache_inhibited`).
pub(super) fn read_cache() -> Option<(&'static [u8], Cache<'static>)> {
    if super::state::cache_inhibited() {
        return None;
    }
    let mut path = PathBuf::default();
    let p = if search::prefixed(search::CACHE_FILE, &mut path) { path.c_str() } else { None }?;
    let (f, id) = super::trusted::system_file(niji_ld::trust::Kind::Cache, p)?;
    let parsed = Cache::parse(f);
    if parsed.is_none() {
        super::trusted::malformed(niji_ld::trust::Kind::Cache, &id, f, p);
    }
    parsed.map(|c| (f, c))
}

/// Why a program-start candidate is not used: passed over (not openable, another machine's object
/// or another ELF class) or refused (the start ends).
#[derive(Clone, Copy)]
pub(super) enum Unusable {
    Skip,
    Refused(Refusal),
}

/// Open, map read-only and check the NUL-terminated candidate `path` a program-start search (or the
/// dependency list) found: (descriptor, mapping, bytes, identity), or why it is not used, by the
/// probed rule [`Refusal::skipped_at_start`]. Pages of `page` bytes. An object asking for an
/// executable stack passes only when `env`'s tunable accepts it (COMPAT-19).
///
/// `checked` receives what the check read ([`Checked`], D-27.71) for an accepted candidate; it is
/// `None` after a refusal and for an object whose executable-stack request the tunable accepted
/// (its plan refused that request, so the caller maps it through the accepting path, which asks
/// the tunable again).
pub(super) fn open_candidate(path: &[u8], page: u64, env: &List<'_>, checked: &mut Option<Checked<'static>>, bind: Bind<'_>) -> Result<(i32, usize, &'static [u8], FileId), Unusable> {
    let mut st = niji_kernel::uapi::Stat::default();
    let view = open_candidate_in(path, page, env, checked, bind, &mut st)?;
    bind_view(view, path, bind, &st, checked)
}

/// The binding guard (TRUSTED-FILES-DESIGN section 4) on a candidate checked through its whole-file
/// view: one that may not answer `bind`'s lookup is unmapped, closed, reported and skipped (and
/// `checked` cleared).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn bind_view(view: (i32, usize, &'static [u8], FileId), path: &[u8], bind: Bind<'_>, st: &niji_kernel::uapi::Stat, checked: &mut Option<Checked<'static>>) -> Result<(i32, usize, &'static [u8], FileId), Unusable> {
    let (fd, at, file, _) = view;
    if !bind.binds(|| super::trusted::soname_of_view(file)) {
        unmap_view(at, file.len());
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(i64::from(fd)) };
        *checked = None;
        return Err(unbound(st, path));
    }
    Ok(view)
}

/// A candidate the binding guard refused: reported (a cache hit whose `DT_SONAME` does not bind to
/// the name looked up) and skipped.
#[cold]
#[inline(never)]
fn unbound(st: &niji_kernel::uapi::Stat, path: &[u8]) -> Unusable {
    super::trusted::report_binding(st, path, super::trusted::Reason::Soname);
    Unusable::Skip
}

// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn open_candidate_in(path: &[u8], page: u64, env: &List<'_>, checked: &mut Option<Checked<'static>>, bind: Bind<'_>, st: &mut niji_kernel::uapi::Stat) -> Result<(i32, usize, &'static [u8], FileId), Unusable> {
    *checked = None;
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    let fd32 = i32::try_from(fd).ok().filter(|&f| f >= 0).ok_or(Unusable::Skip)?;
    let refuse = |r: Refusal| {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        if r.skipped_at_start() { Unusable::Skip } else { Unusable::Refused(r) }
    };
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(st).cast::<c_void>()) } != 0 {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        return Err(Unusable::Skip);
    }
    if bind.refuses_mode(st.mode) {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        super::trusted::report_binding(st, path, super::trusted::Reason::Writable);
        return Err(Unusable::Skip);
    }
    let kind = st.mode & niji_kernel::uapi::S_IFMT;
    if kind == niji_kernel::uapi::S_IFDIR {
        return Err(refuse(Refusal::Directory));
    }
    if kind != niji_kernel::uapi::S_IFREG {
        return Err(refuse(Refusal::Truncated));
    }
    let Some(len) = usize::try_from(st.size).ok().filter(|&n| n >= niji_ld::elf::EHDR_SIZE) else { return Err(refuse(Refusal::TooShort)) };
    view_candidate(fd32, len, (st.dev, st.ino), page, env, checked)
}

/// [`open_candidate`] after its `fstat`: the open regular file `fd` of `len` bytes (at least an
/// ELF header's), identity `id`, mapped whole read-only and checked.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn view_candidate(fd32: i32, len: usize, id: FileId, page: u64, env: &List<'_>, checked: &mut Option<Checked<'static>>) -> Result<(i32, usize, &'static [u8], FileId), Unusable> {
    let fd = i64::from(fd32);
    let refuse = |r: Refusal| {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        if r.skipped_at_start() { Unusable::Skip } else { Unusable::Refused(r) }
    };
    let Ok(at) = map_view(fd32, len) else { return Err(refuse(Refusal::Truncated)) };
    // UNSAFE(slice): a candidate file, mapped read-only above.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file, unmapped here when the
    // file is not used, else only after the caller's last use of the slice (the end of `link`; the
    // list mode keeps it until the process exits).
    let file = unsafe { conv::bytes_at(at, len) };
    let verdict = match niji_ld::dlopen::check_into::<Native>(file, page, checked) {
        Err(Refusal::ExecutableStack) => exec_stack_candidate(fd32, file, page, env),
        v => v,
    };
    if let Err(r) = verdict {
        unmap_view(at, len);
        return Err(refuse(r));
    }
    Ok((fd32, at, file, id))
}

/// Bytes of a start candidate read first ([`open_start`]): its ELF header and, in an object linked
/// the usual way (a dozen headers after the ELF header), its whole program header table.
const HEAD_READ: usize = 1024;

/// A start candidate the search accepted ([`open_start`]).
pub(super) enum Found {
    /// Checked through its whole-file view, as [`open_candidate`] gives it (an executable-stack
    /// request, headers longer than [`HEAD_READ`], or a name opened by path).
    View(i32, usize, &'static [u8], FileId),
    /// Mapped by the plan its headers gave, and read from its image.
    Mapped(Mapped),
    /// Its headers passed, but mapping it failed (nothing stays mapped): (descriptor, identity, why).
    Unmapped(i32, FileId, map::MapError),
}

/// A start dependency mapped from its headers alone and read from its mapped image (LD-START-MAPS).
pub(super) struct Mapped {
    pub(super) fd: i32,
    pub(super) id: FileId,
    pub(super) loaded: map::Loaded,
}

impl Found {
    /// The open descriptor.
    pub(super) fn fd(&self) -> i32 {
        match self {
            Found::View(fd, ..) | Found::Unmapped(fd, ..) => *fd,
            Found::Mapped(m) => m.fd,
        }
    }

    /// The file's identity.
    pub(super) fn id(&self) -> FileId {
        match self {
            Found::View(_, _, _, id) | Found::Unmapped(_, id, _) => *id,
            Found::Mapped(m) => m.id,
        }
    }

    /// The candidate not used after all: its descriptor closed, its view or its mapping released
    /// (its image view's buffers stay in their arena: [`scratch`]).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn release(self) {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(i64::from(self.fd())) };
        match self {
            Found::View(_, at, file, _) => unmap_view(at, file.len()),
            Found::Mapped(m) => m.loaded.unmap(&mut StartMapper { fd: m.fd }),
            Found::Unmapped(..) => {}
        }
    }
}

/// What a search callback knows about the candidate it was handed: how the search reached it and
/// the name it looked up (the binding guard, TRUSTED-FILES-DESIGN section 4).
#[derive(Clone, Copy)]
pub(super) struct Bind<'a> {
    pub(super) via: Via,
    pub(super) name: &'a [u8],
}

impl Bind<'_> {
    /// Whether this candidate's file mode is refused: a secure process takes no library that group
    /// or others can write from the cache or a default directory.
    pub(super) fn refuses_mode(&self, mode: u32) -> bool {
        self.via != Via::Listed && niji_ld::trust::library_refused(super::state::trust_facts().0, true, mode)
    }
    /// Whether the object may answer this lookup: always, but for a cache hit, whose `DT_SONAME`
    /// (read only then, by `soname`) must bind to the name looked up.
    pub(super) fn binds<'a>(&self, soname: impl FnOnce() -> Option<&'a [u8]>) -> bool {
        self.via != Via::Cache || niji_ld::trust::soname_binds(self.name, soname())
    }
}

/// [`open_candidate`] for a program start's dependency (LD-START-MAPS): the same verdict in the
/// same order (the headers, `ET_EXEC`, the plan, then the dynamic section), without a whole-file
/// view. The ELF header and program header table are read with one `pread` into the scratch arena;
/// the plan is made from them against the file's length ([`map::plan_headers`]); the object is
/// mapped by that plan and its dynamic section read from its mapped image, as the program's is
/// ([`image_spans`], D-27.18). A refusal at that last step unmaps the object again. An
/// executable-stack request, headers past [`HEAD_READ`] or a full arena take [`open_candidate`]'s
/// path ([`Found::View`]); so does nothing else. For [`Found::Mapped`], `checked` receives the
/// object in image mode (the reader the relocator uses), its plan and its dynamic section; for
/// [`Found::View`], what [`open_candidate`] gives it.
///
/// The binding guard is checked where the candidate is accepted, before the [`Found`] is made
/// (a cache hit whose `DT_SONAME` does not bind is released, reported and skipped), so the
/// accepted [`Found`] is built once, in place: in `found` (left as it was when the candidate is
/// not used).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn open_start(path: &[u8], page: u64, env: &List<'_>, checked: &mut Option<Checked<'static>>, bind: Bind<'_>, found: &mut Option<Found>) -> Result<(), Unusable> {
    let mut st = niji_kernel::uapi::Stat::default();
    let st = &mut st;
    *checked = None;
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    let fd32 = i32::try_from(fd).ok().filter(|&f| f >= 0).ok_or(Unusable::Skip)?;
    let refuse = |r: Refusal| {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        if r.skipped_at_start() { Unusable::Skip } else { Unusable::Refused(r) }
    };
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(st).cast::<c_void>()) } != 0 {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        return Err(Unusable::Skip);
    }
    if bind.refuses_mode(st.mode) {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
        super::trusted::report_binding(st, path, super::trusted::Reason::Writable);
        return Err(Unusable::Skip);
    }
    let kind = st.mode & niji_kernel::uapi::S_IFMT;
    if kind == niji_kernel::uapi::S_IFDIR {
        return Err(refuse(Refusal::Directory));
    }
    if kind != niji_kernel::uapi::S_IFREG {
        return Err(refuse(Refusal::Truncated));
    }
    let Some(len) = usize::try_from(st.size).ok().filter(|&n| n >= niji_ld::elf::EHDR_SIZE) else { return Err(refuse(Refusal::TooShort)) };
    let id = (st.dev, st.ino);
    let head: &'static [u8] = match read_headers(fd32, len) {
        Ok(Some(head)) => head,
        Ok(None) => return start_by_view(fd32, len, id, page, env, checked, (path, bind, &*st)).map(|f| *found = Some(f)),
        Err(r) => return Err(refuse(r)),
    };
    let elf = elf::Elf::parse::<Native>(head).map_err(|e| refuse(niji_ld::dlopen::of_elf_error(e)))?;
    if elf.header().e_type == elf::et::EXEC {
        return Err(refuse(Refusal::Executable));
    }
    let plan = match map::plan_headers::<Native>(&elf, page, u64::try_from(len).unwrap_or(u64::MAX)) {
        Ok(plan) => plan,
        Err(map::MapError::ExecutableStack) => return start_by_view(fd32, len, id, page, env, checked, (path, bind, &*st)).map(|f| *found = Some(f)),
        Err(e) => return Err(refuse(niji_ld::dlopen::of_map_error(e))),
    };
    let loaded = match map::map_planned(&mut StartMapper { fd: fd32 }, &elf, &plan, head, page) {
        Ok(l) => l,
        Err(e) => {
            if !bind.binds(|| None) {
                let _ =
                    // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                    unsafe { crate::ffi_sys::niji_sys_close(fd) };
                return Err(unbound(st, path));
            }
            *found = Some(Found::Unmapped(fd32, id, e));
            return Ok(());
        }
    };
    match image_object(fd32, head, &elf, loaded.bias, path) {
        Ok((elf, dynm)) => {
            if !bind.binds(|| dyn_string(&dynm, niji_ld::elf::dt::SONAME)) {
                let _ =
                    // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                    unsafe { crate::ffi_sys::niji_sys_close(fd) };
                loaded.unmap(&mut StartMapper { fd: fd32 });
                return Err(unbound(st, path));
            }
            *checked = Some(Checked { elf, plan, dynm });
            *found = Some(Found::Mapped(Mapped { fd: fd32, id, loaded }));
            Ok(())
        }
        Err(r) => {
            loaded.unmap(&mut StartMapper { fd: fd32 });
            Err(refuse(r))
        }
    }
}

/// The first bytes of the open file `fd` (`len` bytes, at least an ELF header's), read with one
/// `pread` into the scratch arena (spilling to the records arena once full): through the end of the
/// program header table its ELF header names, or the whole of the first [`HEAD_READ`] bytes when
/// that table does not lie in the file. `Ok(None)` when the table ends past [`HEAD_READ`] or no
/// arena memory can be obtained: the caller reads the file whole.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn read_headers(fd: i32, len: usize) -> Result<Option<&'static mut [u8]>, Refusal> {
    let first = len.min(HEAD_READ);
    let Some(at) = arena_take(first).or_else(|| chunk_take(first)) else { return Ok(None) };
    // UNSAFE(slice): a range of the scratch or records arena, handed out once.
    #[allow(unsafe_code)]
    // SAFETY: [at, at + first) lies inside `ARENA` (end checked; atomic words never read or written
    // as words) or a read-write chunk from `chunk_take`; no other slice covers these bytes, and
    // they live for the process or until `records_release` after the last use of the start's views.
    let buf = unsafe { conv::bytes_at_mut(at, first) };
    let got =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `pread64(2)`.
        unsafe { crate::ffi_sys::niji_sys_pread64(i64::from(fd), buf.as_mut_ptr().cast::<c_void>(), i64::try_from(first).unwrap_or(0), 0) };
    if usize::try_from(got).ok() != Some(first) {
        // Shorter than its `fstat` size: the file changed under the search.
        arena_give_back(buf);
        return Err(Refusal::Truncated);
    }
    // `e_phoff` (offset 32) and `e_phnum` (offset 56) in the file's byte order (`EI_DATA`, 2: big).
    let big = buf.get(5) == Some(&2);
    let field = |at: usize, n: usize| {
        let b = buf.get(at..at.wrapping_add(n)).unwrap_or(&[]);
        let fold = |a: u64, x: &u8| (a << 8) | u64::from(*x);
        if big { b.iter().fold(0, fold) } else { b.iter().rev().fold(0, fold) }
    };
    let (phoff, phnum) = (field(32, 8), field(56, 2));
    let end = phnum.checked_mul(u64::try_from(niji_ld::elf::PHDR_SIZE).unwrap_or(u64::MAX)).and_then(|t| t.checked_add(phoff));
    let keep = match end.and_then(|e| usize::try_from(e).ok()) {
        Some(e) if e <= first => e.max(niji_ld::elf::EHDR_SIZE),
        Some(e) if e <= len => {
            arena_give_back(buf);
            return Ok(None);
        }
        _ => first,
    };
    let (head, tail) = buf.split_at_mut(keep);
    if !tail.is_empty() {
        arena_give_back(tail);
    }
    Ok(Some(head))
}

/// [`open_start`] for a candidate it does not read from its headers alone: [`open_candidate`]'s
/// path, which maps the file whole (rare: an executable-stack request, very long headers).
#[cold]
#[inline(never)]
fn start_by_view(fd32: i32, len: usize, id: FileId, page: u64, env: &List<'_>, checked: &mut Option<Checked<'static>>, guard: (&[u8], Bind<'_>, &niji_kernel::uapi::Stat)) -> Result<Found, Unusable> {
    let (path, bind, st) = guard;
    let view = view_candidate(fd32, len, id, page, env, checked)?;
    bind_view(view, path, bind, st, checked).map(|(fd, at, file, id)| Found::View(fd, at, file, id))
}

/// The dependency mapped at load bias `bias` by the plan of `elf`, the parse of its first bytes
/// `head`, read from its image ([`image_spans`]): the object in image mode and its dynamic section,
/// with [`niji_ld::dlopen::loadable_dynamic`]'s verdict. Its view's buffers (span list, dynamic
/// array, segment copies) are [`scratch`]'s, also on a refusal.
fn image_object(fd: i32, head: &'static [u8], elf: &elf::Elf<'static>, bias: u64, name: &[u8]) -> Result<(elf::Elf<'static>, elf::Dynamic<'static>), Refusal> {
    let h = elf.header();
    let phnum = usize::from(h.phnum);
    let from = usize::try_from(h.phoff).unwrap_or(usize::MAX);
    // `Elf::parse` checked the table lies in `head`.
    let table = head.get(from..from.saturating_add(phnum.saturating_mul(niji_ld::elf::PHDR_SIZE))).ok_or(Refusal::Malformed)?;
    let n = span_count(table, phnum);
    let slots = scratch(n.saturating_mul(size_of::<niji_ld::elf::Span<'static>>()), name, true);
    let spans = span_slots(slots, n, name);
    // The reader of the table `Elf::parse` checked, not checked again (LD-ELF-VIEW-ONCE).
    let probe = elf.image_of_file::<Native>().ok_or(Refusal::Malformed)?.map_err(|_| Refusal::Malformed)?;
    let img = image_spans(Some(fd), probe, spans, usize::try_from(bias).unwrap_or(0), name, false).map_err(|what| if what.starts_with(b": no valid dynamic") { Refusal::NoDynamic } else { Refusal::Malformed })?;
    let dynm = niji_ld::dlopen::loadable_dynamic(&img)?;
    Ok((img, dynm))
}

/// The dynamic section of the object file `file`, when it is one of this architecture's.
pub(super) fn dynamic_of(file: &'static [u8]) -> Option<elf::Dynamic<'static>> {
    elf::Elf::parse::<Native>(file).ok()?.dynamic().ok().flatten()
}

/// The string of dynamic tag `tag` in `d`.
pub(super) fn dyn_string(d: &elf::Dynamic<'static>, tag: u64) -> Option<&'static [u8]> {
    d.get(tag).and_then(|o| d.string(o).ok())
}

/// `DT_RPATH` or `DT_RUNPATH` (`tag`) of an object for a search: none when `ld.so --inhibit-rpath`
/// names `path`, the path the object was loaded by (the program's: empty). An object without the tag
/// (the common case) costs no more than [`dyn_string`].
#[inline]
pub(super) fn search_list(d: &elf::Dynamic<'static>, tag: u64, path: &[u8]) -> Option<&'static [u8]> {
    let s = dyn_string(d, tag)?;
    match super::state::inhibit_rpath() {
        Some(list) if program::rpath_inhibited(list, path) => None,
        _ => Some(s),
    }
}

/// The directory part of `path` (`$ORIGIN`): `.` for a bare name, `/` for a name in the root.
pub(super) fn dir_of(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|&b| b == b'/') {
        None => b".",
        Some(0) => b"/",
        Some(i) => path.get(..i).unwrap_or(b"."),
    }
}

/// Build a minimal valid ELF64 shared object lookup view for unit tests, optionally defining one
/// global function `sym = (name, value)`.
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::panic,
    reason = "test-only ELF builder with fixed offsets"
)]
pub(super) fn synthetic_dso_syms(sym: Option<(&[u8], u64)>) -> RecSyms {
    let mut img = std::vec![0u8; 512];
    img[0..4].copy_from_slice(b"\x7fELF");
    img[4] = Native::EI_CLASS;
    img[5] = Native::EI_DATA;
    img[6] = 1;
    img[16..18].copy_from_slice(&elf::et::DYN.to_ne_bytes());
    img[18..20].copy_from_slice(&Native::E_MACHINE.to_ne_bytes());
    img[20..24].copy_from_slice(&1u32.to_ne_bytes());
    img[32..40].copy_from_slice(&64u64.to_ne_bytes());
    img[52..54].copy_from_slice(&64u16.to_ne_bytes());
    img[54..56].copy_from_slice(&56u16.to_ne_bytes());
    img[56..58].copy_from_slice(&2u16.to_ne_bytes());
    // PT_LOAD covering the full 512-byte image.
    img[64..68].copy_from_slice(&elf::pt::LOAD.to_ne_bytes());
    img[68..72].copy_from_slice(&4u32.to_ne_bytes());
    img[96..104].copy_from_slice(&512u64.to_ne_bytes());
    img[104..112].copy_from_slice(&512u64.to_ne_bytes());
    img[112..120].copy_from_slice(&4096u64.to_ne_bytes());
    // PT_DYNAMIC at offset 176 (112 bytes).
    img[120..124].copy_from_slice(&elf::pt::DYNAMIC.to_ne_bytes());
    img[124..128].copy_from_slice(&4u32.to_ne_bytes());
    img[128..136].copy_from_slice(&176u64.to_ne_bytes());
    img[136..144].copy_from_slice(&176u64.to_ne_bytes());
    img[144..152].copy_from_slice(&176u64.to_ne_bytes());
    img[152..160].copy_from_slice(&112u64.to_ne_bytes());
    img[160..168].copy_from_slice(&112u64.to_ne_bytes());
    img[168..176].copy_from_slice(&8u64.to_ne_bytes());
    let dyn_entries: [(u64, u64); 6] = [
        (elf::dt::HASH, 288),
        (elf::dt::STRTAB, 320),
        (elf::dt::SYMTAB, 352),
        (elf::dt::STRSZ, 32),
        (elf::dt::SYMENT, 24),
        (elf::dt::NULL, 0),
    ];
    for (i, (t, v)) in dyn_entries.into_iter().enumerate() {
        let off = 176 + i * 16;
        img[off..off + 8].copy_from_slice(&t.to_ne_bytes());
        img[off + 8..off + 16].copy_from_slice(&v.to_ne_bytes());
    }
    // SysV DT_HASH at offset 288: 1 bucket, 1 or 2 chains.
    img[288..292].copy_from_slice(&1u32.to_ne_bytes());
    if let Some((name, value)) = sym {
        assert!(name.len() <= 30, "test symbol name exceeds synthetic strtab");
        img[292..296].copy_from_slice(&2u32.to_ne_bytes());
        img[296..300].copy_from_slice(&1u32.to_ne_bytes());
        img[321..321 + name.len()].copy_from_slice(name);
        img[376..380].copy_from_slice(&1u32.to_ne_bytes());
        img[380] = 0x12; // STB_GLOBAL | STT_FUNC
        img[382..384].copy_from_slice(&1u16.to_ne_bytes());
        img[384..392].copy_from_slice(&value.to_ne_bytes());
        img[392..400].copy_from_slice(&16u64.to_ne_bytes());
    } else {
        img[292..296].copy_from_slice(&1u32.to_ne_bytes());
    }
    let bytes: &'static [u8] = std::boxed::Box::leak(img.into_boxed_slice());
    let parsed = elf::Elf::parse::<Native>(bytes).unwrap();
    let dynm = parsed.dynamic().unwrap().unwrap();
    RecSyms::new(dynm).unwrap()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    reason = "test assertions and address arithmetic"
)]
mod tests {
    use super::{
        map_view_hidden, raw, rec_layout, synthetic_dso_syms, unmap_view, views_hidden,
        RecObj, RecsTable, Relaxed, ARENA, ARENA_LEN,
    };
    use std::os::unix::io::AsRawFd;

    /// no spec clause (start-time record layout bounds): `rec_layout` rejects zero and overflowing
    /// lengths, adds zero overflow bitmap words at `<= 64`, and scales bitmap words cleanly past 64.
    #[test]
    fn records_layout_small_and_overflow_bounds() {
        assert!(rec_layout(0).is_none());
        assert!(rec_layout(usize::MAX).is_none());
        assert_eq!(rec_layout(1).unwrap().extra_words, 0);
        assert_eq!(rec_layout(64).unwrap().extra_words, 0);
        assert_eq!(rec_layout(65).unwrap().extra_words, 1);
        assert_eq!(rec_layout(128).unwrap().extra_words, 1);
        assert_eq!(rec_layout(129).unwrap().extra_words, 2);
        let small = RecsTable::new();
        assert!(small.open(4, true));
        let base = ARENA.0.as_ptr().expose_provenance();
        let at = small.at.load(Relaxed);
        assert!((base..base.wrapping_add(ARENA_LEN)).contains(&at), "small start must use static ARENA");
        let syms = synthetic_dso_syms(None);
        for k in 0..4 {
            small.write_syms(k, syms);
            small.keep(k, 0x1000 * (k as u64 + 1));
        }
        assert_eq!(small.syms(4).unwrap().len(), 4);
        small.release();
    }

    /// no spec clause (unbounded start-time kept records, D-27.113): `RecsTable` opens and adopts
    /// 80 and 130 start-time records across inline (`< 64`) and overflow (`>= 64`) bitmaps without
    /// invoking `make` for kept slots, invokes `make` only for unkept slots, and remembers ready
    /// bits across repeated adoptions.
    #[test]
    fn records_open_and_adopt_past_64_objects() {
        let base_syms = synthetic_dso_syms(Some((b"kept_fn", 0x40)));
        let fallback_syms = synthetic_dso_syms(Some((b"made_fn", 0x80)));
        for len in [80usize, 130usize] {
            let table = RecsTable::new();
            assert!(table.open(len, false), "records open failed for len={len}");
            let unkept = [10usize, 64usize, 70usize, len - 1];
            for k in 0..len {
                table.write_syms(k, base_syms);
                if !unkept.contains(&k) {
                    table.keep(k, 0x10_0000 + (k as u64) * 0x1000);
                }
            }
            assert_eq!(table.syms(len).unwrap().len(), len);
            let mut adopted = std::vec::Vec::new();
            let mut made = std::vec::Vec::new();
            let first_upto = len - 1;
            let (objs, syms) = table
                .adopt(
                    len,
                    first_upto,
                    |k, o| {
                        adopted.push(k);
                        o.name = b"kept";
                    },
                    |k| {
                        made.push(k);
                        let bias = 0x20_0000 + (k as u64) * 0x1000;
                        Some((RecObj::new(fallback_syms.dynamic(), bias, b"made", None), fallback_syms))
                    },
                )
                .expect("first adoption must succeed");
            assert_eq!(objs.len(), first_upto);
            assert_eq!(syms.len(), first_upto);
            assert_eq!(made, std::vec![10, 64, 70], "len={len}: only unkept slots call make");
            assert_eq!(adopted.len(), first_upto - 3);
            for k in [0usize, 63, 65, 79, len - 2] {
                assert_eq!(objs[k].bias, 0x10_0000 + (k as u64) * 0x1000, "kept bias at {k}");
                assert_eq!(objs[k].name, b"kept", "kept slot {k} must be adopted");
            }
            for k in [10usize, 64, 70] {
                assert_eq!(objs[k].bias, 0x20_0000 + (k as u64) * 0x1000, "made bias at {k}");
                assert_eq!(objs[k].name, b"made", "unkept slot {k} must be made");
            }
            // Second adoption up to `len`: ready bits for `< 64` and `>= 64` skip 0..first_upto.
            let mut adopted2 = std::vec::Vec::new();
            let mut made2 = std::vec::Vec::new();
            let (objs2, syms2) = table
                .adopt(
                    len,
                    len,
                    |k, _| adopted2.push(k),
                    |k| {
                        made2.push(k);
                        Some((RecObj::new(fallback_syms.dynamic(), 0x30_0000, b"tail", None), fallback_syms))
                    },
                )
                .expect("second adoption must succeed");
            assert_eq!(objs2.len(), len);
            assert_eq!(syms2.len(), len);
            assert!(adopted2.is_empty(), "len={len}: ready kept slots must not re-adopt");
            assert_eq!(made2, std::vec![len - 1], "len={len}: only newly requested tail slot is made");
            assert_eq!(objs2[len - 1].name, b"tail");
            table.release();
        }
    }

    /// The permissions column of `/proc/self/maps` for the mapping that starts at `at`.
    fn perms_at(at: usize) -> String {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let start = format!("{at:x}-");
        let line = maps.lines().find(|l| l.starts_with(&start)).unwrap_or_else(|| panic!("no mapping at {at:#x}"));
        line.split_whitespace().nth(1).unwrap().to_owned()
    }

    /// LD-START-MAPS (D-27.92); no spec clause (the loader's scratch arena). A range given back in
    /// part (`read_headers` keeps a file's headers and returns the rest of its read) keeps its first
    /// bytes: the next range taken starts at or after their 16-byte rounded end, so bytes still in use
    /// are never handed out twice, and the given-back bytes come back zeroed.
    #[test]
    fn arena_give_back_keeps_the_bytes_still_in_use() {
        let a = super::scratch(200, b"arena", true);
        let at = a.as_ptr().expose_provenance();
        a.fill(0xa5);
        let (kept, tail): (&'static mut [u8], &'static mut [u8]) = a.split_at_mut(100);
        super::arena_give_back(tail);
        let b = super::scratch(64, b"arena", true);
        let next = b.as_ptr().expose_provenance();
        assert!(next >= at.wrapping_add(112), "the next range starts at {next:#x}, inside the kept bytes [{at:#x}, +100)");
        assert!(b.iter().all(|&x| x == 0), "a given-back byte was handed out again without being zeroed");
        b.fill(0x5a);
        assert!(kept.iter().all(|&x| x == 0xa5), "a byte still in use was written through the next range");
    }

    /// VALGRIND-LOADER-VIEW (ruling #7301); no spec clause (a tool's view of the loader). The view
    /// valgrind must not record is inaccessible when it is mapped (a readable file mapping made before
    /// an object's segments is taken for one of the object's own) and readable once `reveal` has run;
    /// a failed `reveal` leaves nothing mapped. Run on the bare machine, where `map_view` itself never
    /// takes this path: the client request answers 0 there.
    #[test]
    fn hidden_view_is_inaccessible_until_revealed_and_the_bare_machine_does_not_hide() {
        assert!(!views_hidden(), "the bare machine answered RUNNING_ON_VALGRIND with a nonzero depth");
        let exe = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let len = usize::try_from(exe.metadata().unwrap().len()).unwrap();
        let mut seen = None;
        let at = map_view_hidden(exe.as_raw_fd(), len, |at, n| {
            seen = Some(perms_at(at));
            raw::mprotect(at, n, niji_ld::map::PROT_READ).map_err(|_| ())
        })
        .expect("the hidden view maps");
        assert_eq!(seen.as_deref(), Some("---p"), "the view was readable when it was mapped: valgrind records it as a mapping of the object");
        assert_eq!(perms_at(at), "r--p", "the revealed view is not readable");
        unmap_view(at, len);
        let mut failed_at = 0;
        let r = map_view_hidden(exe.as_raw_fd(), len, |at, _| {
            failed_at = at;
            Err(())
        });
        assert!(r.is_err(), "a failed reveal was not reported");
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        assert!(!maps.lines().any(|l| l.starts_with(&format!("{failed_at:x}-"))), "a failed reveal left the view mapped");
    }
}
