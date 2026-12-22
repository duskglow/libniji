//! `backtrace`, `backtrace_symbols` and `backtrace_symbols_fd` (spec §2.7; D-2.7, IP-27),
//! written from the spec and `spec/behaviour/backtrace.md`.
//!
//! A trace is unwound by `niji_rt::unwind` from the registers `getcontext`'s primitive
//! captures. The objects it can unwind through are found without the dynamic linker: the
//! executable (its program headers from `AT_PHDR`) and the image this library is linked into
//! (`__ehdr_start`), the same object in a static program. Their call-frame information is
//! `.eh_frame_hdr` (`PT_GNU_EH_FRAME`), or, for a static executable linked without one, the
//! `.eh_frame` between the start object's label and the terminator `adapter/runtime.c` places
//! after every input section. The stack is read through `process_vm_readv`, so a damaged stack
//! ends a trace instead of faulting. Nothing allocates and nothing takes a lock:
//! `backtrace` and `backtrace_symbols_fd` are async-signal-safe from the first call.
//!
//! Frame texts name the executable by the name it was run as (`program_invocation_name`), as
//! the reference names its main program; an address elsewhere has no object.

use core::cell::Cell;
use core::ffi::c_int;
use core::sync::atomic::AtomicU64;
use core::sync::atomic::Ordering::{Acquire, Release};

use niji::diag::FrameText;
use niji_abi::layout::struct_dl_phdr_info;
use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;
use niji_kernel::mem::IoVec;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{AT_BASE, AT_PHDR, AT_PHNUM};
use niji_rt::start::PHDR_WORDS;
use niji_rt::unwind::{self, Object, OwnMemory, Regs};

use crate::sys::CSys;
use crate::{caller_alloc, conv, ffi, process};

/// Words in a `ucontext_t` (968 bytes).
const UCONTEXT_WORDS: usize = 121;
/// Word indexes of the general registers in a `ucontext_t` (`uc_mcontext.gregs` at byte 40:
/// R12 4, R13 5, R14 6, R15 7, RBP 10, RBX 11, RSP 15, RIP 16; machine/context.S).
const GREGS: [(usize, usize); 8] = [
    (unwind::R12, 9),
    (unwind::R13, 10),
    (unwind::R14, 11),
    (unwind::R15, 12),
    (unwind::RBP, 15),
    (unwind::RBX, 16),
    (unwind::RSP, 20),
    (unwind::RA, 21),
];
/// Bytes per address.
const WORD: usize = 8;
/// Bytes of an ELF header.
const EHDR_LEN: usize = 64;
/// Frames a thread exit's handler walk looks at, at most (D-22.23).
const EXIT_WALK_FRAMES: usize = 1 << 16;

/// The executable's program headers (at `phdr`) and load bias.
#[derive(Clone, Copy)]
struct Executable {
    phdr: usize,
    words: &'static [u64],
    phnum: usize,
    bias: usize,
}

impl Executable {
    fn find() -> Executable {
        let get = |k: u64| process::auxval(k).and_then(|v| usize::try_from(v).ok()).unwrap_or(0);
        let (phdr, phnum) = (get(AT_PHDR), get(AT_PHNUM));
        let words = conv::program_headers(phdr, phnum.saturating_mul(PHDR_WORDS));
        Executable { phdr, words, phnum, bias: process::exe_bias(words, phnum, phdr) }
    }

    /// The executable as an object to unwind through, bounded to `scope`.
    fn object<'a>(&self, scope: &'a conv::Scope<'_>) -> Object<'a> {
        let mut o = unwind::object(self.words, self.phnum, self.bias, |a, n| conv::loaded(scope, a, n));
        let (start, end) = (ffi::niji_link_eh_frame_start(), ffi::niji_link_eh_frame_end());
        if !o.has_cfi() && start != 0 && start < end && o.contains(start) {
            o.set_frames(start, end);
        }
        o
    }

    /// `addr`'s offset from the load bias, if it lies in one of the executable's segments.
    fn offset(&self, addr: usize) -> Option<usize> {
        unwind::in_object(self.words, self.phnum, self.bias, addr).then(|| addr.wrapping_sub(self.bias))
    }
}

/// The image this library is linked into, when it is not the executable (the shared product).
fn library<'a>(scope: &'a conv::Scope<'_>, exe: &Executable) -> Option<Object<'a>> {
    let ehdr = ffi::niji_link_ehdr();
    let (phoff, phnum) = unwind::program_headers(conv::loaded(scope, ehdr, EHDR_LEN))?;
    let phdr = ehdr.checked_add(phoff)?;
    if exe.phdr == phdr {
        return None;
    }
    let words = conv::image_program_headers(scope, phdr, phnum.saturating_mul(PHDR_WORDS));
    let bias = unwind::bias_of(words, phnum, ehdr)?;
    Some(unwind::object(words, phnum, bias, |a, n| conv::loaded(scope, a, n)))
}

/// The registers `getcontext`'s primitive stored in `uc`.
fn registers(uc: &[u64; UCONTEXT_WORDS]) -> Regs {
    let mut regs = Regs::new();
    for (reg, word) in GREGS {
        regs.set(reg, uc.get(word).copied());
    }
    regs
}

/// The address of the exported entry point `f` (`backtrace` or `__backtrace`), which the trace
/// leaves out when it has a frame of its own.
#[allow(clippy::as_conversions)] // a function's address is its pointer value
pub fn entry(f: extern "C" fn(*mut *mut core::ffi::c_void, c_int) -> c_int) -> usize {
    f as usize
}

/// Bytes for `size` pointers; a negative size is 0.
pub fn bytes(size: c_int) -> usize {
    usize::try_from(size).unwrap_or(0).saturating_mul(WORD)
}

/// `backtrace` into `out` (room for `out.len() / 8` addresses): the return addresses of the
/// calling frames, innermost first, from the caller of `entry`. Never inlined: this function
/// captures the registers in its own frame, which the trace then leaves out.
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub fn capture(out: &mut [u8], entry: usize) -> c_int {
    let max = out.len() / WORD;
    if max == 0 {
        return 0;
    }
    let mut uc = [0u64; UCONTEXT_WORDS];
    let _ =
        // UNSAFE(extern) SAFETY: `uc` is a valid exclusive 968-byte `ucontext_t` buffer.
        unsafe { ffi::niji_machine_getcontext(&mut uc) };
    let exe = Executable::find();
    let mut slots = out.as_chunks_mut::<WORD>().0.iter_mut();
    let n = conv::with_scope(|scope| {
        let objects = [exe.object(scope), library(scope, &exe).unwrap_or_default()];
        unwind::trace(&objects, &OwnMemory::new(&CSys), registers(&uc), entry, max, |pc| {
            if let Some(s) = slots.next() {
                s.copy_from_slice(&pc.to_ne_bytes());
            }
        })
    });
    c_int::try_from(n).unwrap_or(c_int::MAX)
}

/// The caller in an `mtrace` line, written into `out` (its length returned): the return
/// address into the first frame whose function is not in `inside` (the C family's entry points
/// and the debugging paths below them), as `<program>:[0x<offset from the load bias>]` when it
/// lies in the executable (so `addr2line` takes it as it is), `[0x<address>]` elsewhere, `??`
/// when the stack cannot be followed. Never inlined: the registers are captured in this frame.
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn caller_text(inside: &[usize], out: &mut [u8]) -> usize {
    let mut uc = [0u64; UCONTEXT_WORDS];
    let _ =
        // UNSAFE(extern) SAFETY: `uc` is a valid exclusive 968-byte `ucontext_t` buffer.
        unsafe { ffi::niji_machine_getcontext(&mut uc) };
    let exe = Executable::find();
    let pc = conv::with_scope(|scope| {
        let objects = [exe.object(scope), library(scope, &exe).unwrap_or_default()];
        unwind::caller(&objects, &OwnMemory::new(&CSys), registers(&uc), inside, 32)
    });
    let mut b = niji::num::format::Bounded::new(out);
    match pc {
        Some(pc) => conv::with_scope(|scope| {
            let (name, value): (&[u8], usize) = match exe.offset(pc) {
                Some(off) => (exe_name(scope), off),
                None => (b"", pc),
            };
            if !name.is_empty() {
                niji::num::format::Sink::put(&mut b, name);
                niji::num::format::Sink::put(&mut b, b":");
            }
            niji::num::format::Sink::put(&mut b, b"[0x");
            niji::num::format::format_u64(&mut b, u64::try_from(value).unwrap_or(0), 16, niji::num::format::Case::Lower);
            niji::num::format::Sink::put(&mut b, b"]");
        }),
        None => niji::num::format::Sink::put(&mut b, b"??"),
    }
    b.stored()
}

/// The last [`handler_possible`] answer for the loaded objects, keyed by the loader's counters:
/// `(dlpi_adds + dlpi_subs) << 1 | answer` (0: none yet; the sum is at least 1 at start and
/// grows with every `dlopen` and `dlclose`, so a key names one set of loaded objects).
static HANDLER_OBJECTS: AtomicU64 = AtomicU64::new(0);

/// What [`scan_object`] works with: this library's program headers (skipped), and its answer.
struct Scan {
    own_phdr: usize,
    loader: usize,
    key: Cell<u64>,
    found: Cell<bool>,
    from_cache: Cell<bool>,
}

/// Whether a frame of some loaded object can have unwind work (D-22.36): `false` when no object
/// but this library has a function with a personality routine and language-specific data
/// ([`unwind::object_has_handler`]); then [`handler_on_stack`] would answer `false` too, so its
/// walk is skipped. The objects' answer is kept until a `dlopen` or `dlclose` changes the set
/// (the loader's counters, read at the walk's first object, before any object is scanned: an
/// object loaded during the scan moves them on, so the kept key never covers it). `true` in a
/// process `ld.so` did not start.
// Never inlined: `cancel::no_unwinder` keeps its small frame (a static exit passes it, and a
// walk passes it as one of the frames it reads).
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn handler_possible() -> bool {
    let walk = crate::posix::s27_dynlink::LOADER_ITERATE.load(Acquire);
    if walk == 0 {
        return true;
    }
    let own_phdr = conv::with_scope(|scope| unwind::program_headers(conv::loaded(scope, ffi::niji_link_ehdr(), EHDR_LEN)).map_or(0, |(off, _)| ffi::niji_link_ehdr().wrapping_add(off)));
    let loader = process::auxval(AT_BASE).and_then(|b| usize::try_from(b).ok()).unwrap_or(0);
    let scan = Scan { own_phdr, loader, key: Cell::new(0), found: Cell::new(false), from_cache: Cell::new(false) };
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    let cb = (scan_object as extern "C" fn(&struct_dl_phdr_info, usize, &Scan) -> c_int as *const ()).expose_provenance();
    let data = core::ptr::from_ref(&scan).expose_provenance();
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let _ =
        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
        unsafe { ffi::niji_machine_call3(walk, w(cb), w(data), 0) };
    let key = scan.key.get();
    if key == 0 {
        return true;
    }
    if !scan.from_cache.get() {
        HANDLER_OBJECTS.store(key << 1 | u64::from(scan.found.get()), Release);
    }
    scan.found.get()
}

/// The loader walk's callback for [`handler_possible`]: at the first object, the kept answer
/// when the counters still match it (1 ends the walk); then each object but this library is
/// scanned until one has a handler (1).
extern "C" fn scan_object(info: &struct_dl_phdr_info, _size: usize, scan: &Scan) -> c_int {
    if scan.key.get() == 0 {
        let key = info.dlpi_adds.saturating_add(info.dlpi_subs).clamp(1, u64::MAX >> 1);
        scan.key.set(key);
        let kept = HANDLER_OBJECTS.load(Acquire);
        if kept >> 1 == key {
            scan.found.set(kept & 1 != 0);
            scan.from_cache.set(true);
            return 1;
        }
    }
    // This library's own image (its program headers, or its base: the shared product is linked
    // at 0, so its bias is where its ELF header is).
    if info.dlpi_phdr == scan.own_phdr || usize::try_from(info.dlpi_addr).is_ok_and(|b| b == ffi::niji_link_ehdr()) {
        return 0;
    }
    let phnum = usize::from(info.dlpi_phnum);
    let bias = usize::try_from(info.dlpi_addr).unwrap_or(0);
    let has = conv::with_scope(|scope| {
        let words = conv::image_program_headers(scope, info.dlpi_phdr, phnum.saturating_mul(PHDR_WORDS));
        let obj = unwind::object(words, phnum, bias, |a, n| conv::loaded(scope, a, n));
        // The loader (`ld.so`, linked at 0: its bias is its base) links its own copies of this
        // library's guards; they do not count, as this library's own are skipped by the walk.
        if scan.loader != 0 && bias == scan.loader { unwind::object_has_lsda_handler(&obj) } else { unwind::object_has_handler(&obj, &[]) }
    });
    if has {
        scan.found.set(true);
        return 1;
    }
    0
}

/// Whether a frame of the calling thread's stack belongs to a function with unwind work
/// (D-22.23: a personality routine and language-specific data, as `-fexceptions` cleanups and
/// C++ destructors and handlers have), found with this library's own call-frame walker: through
/// the executable and this library's image as for a trace, and any other object through the
/// loader's walk over the loaded objects. Never inlined: the registers are captured in this
/// frame (this library's, without unwind work).
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn handler_on_stack() -> bool {
    let mut uc = [0u64; UCONTEXT_WORDS];
    let _ =
        // UNSAFE(extern) SAFETY: `uc` is a valid exclusive 968-byte `ucontext_t` buffer.
        unsafe { ffi::niji_machine_getcontext(&mut uc) };
    let exe = Executable::find();
    conv::with_scope(|scope| {
        let objects = [exe.object(scope), library(scope, &exe).unwrap_or_default()];
        unwind::handler_above(&objects, |pc| frame_object(scope, pc), &own_guards(), &OwnMemory::new(&CSys), registers(&uc), EXIT_WALK_FRAMES)
    })
}

/// The functions of this library whose frames carry a personality routine for its own undo
/// (`pthread_once`'s routine frame, machine/once.S; the guarded calls, machine/guard.S): each also
/// registers an old-style cleanup record that the exit without an unwinder runs, so they need
/// no unwinder (D-22.23).
#[allow(clippy::as_conversions)] // a function's address: the only spelling Rust has
fn own_guards() -> [usize; 2] {
    [ffi::niji_machine_once as unsafe extern "C" fn(usize, usize) -> i32 as usize, ffi::niji_machine_guard as unsafe extern "C" fn(usize, usize, usize) -> i64 as usize]
}

/// What [`holds_pc`] looks for and finds: the object whose loadable segments hold `pc`.
struct Found {
    pc: usize,
    phdr: Cell<usize>,
    phnum: Cell<usize>,
    bias: Cell<usize>,
}

/// The loaded object holding `pc`, a return address in a live frame of the calling thread
/// (D-22.23), through the loader's own walk (not the exported, interposable
/// `dl_iterate_phdr`); `None` when no object holds it or in a program `ld.so` did not start.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn frame_object<'a>(scope: &'a conv::Scope<'_>, pc: usize) -> Option<Object<'a>> {
    let walk = crate::posix::s27_dynlink::LOADER_ITERATE.load(Acquire);
    if walk == 0 {
        return None;
    }
    let found = Found { pc, phdr: Cell::new(0), phnum: Cell::new(0), bias: Cell::new(0) };
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    let cb = (holds_pc as extern "C" fn(&struct_dl_phdr_info, usize, &Found) -> c_int as *const ()).expose_provenance();
    let data = core::ptr::from_ref(&found).expose_provenance();
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    if crate::posix::s27_dynlink::int_result(
        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
        unsafe { ffi::niji_machine_call3(walk, w(cb), w(data), 0) }) == 0 {
        return None;
    }
    let phnum = found.phnum.get();
    let words = conv::image_program_headers(scope, found.phdr.get(), phnum.saturating_mul(PHDR_WORDS));
    Some(unwind::object(words, phnum, found.bias.get(), |a, n| conv::loaded(scope, a, n)))
}

/// The loader walk's callback for [`frame_object`]: 1 (which ends the walk) when the object's
/// loadable segments hold `found.pc`, its program headers and bias then stored in `found`.
extern "C" fn holds_pc(info: &struct_dl_phdr_info, _size: usize, found: &Found) -> c_int {
    let phnum = usize::from(info.dlpi_phnum);
    let bias = usize::try_from(info.dlpi_addr).unwrap_or(0);
    let inside = conv::with_scope(|scope| {
        let words = conv::image_program_headers(scope, info.dlpi_phdr, phnum.saturating_mul(PHDR_WORDS));
        unwind::in_object(words, phnum, bias, found.pc)
    });
    if !inside {
        return 0;
    }
    found.phdr.set(info.dlpi_phdr);
    found.phnum.set(phnum);
    found.bias.set(bias);
    1
}

/// The addresses in `array` (native words).
fn addresses(array: &[u8]) -> impl Iterator<Item = usize> + '_ {
    array.as_chunks::<WORD>().0.iter().map(|w| usize::from_ne_bytes(*w))
}

/// The text of the frame at `addr`.
fn text<'a>(exe: &Executable, name: &'a [u8], addr: usize, fd: bool) -> FrameText<'a> {
    FrameText::new(addr, exe.offset(addr).map(|off| (name, off)), fd)
}

/// The executable's name as it was run, bounded to `scope`.
fn exe_name<'a>(scope: &'a conv::Scope<'_>) -> &'a [u8] {
    conv::process_text(scope, ffi::program_invocation_name.load(Acquire))
}

/// `backtrace_symbols(array, n)`: one caller-owned block holding the `n` pointers and, after
/// them, the `n` NUL-terminated texts they point to (§2.7 HIST: the caller frees only the
/// block). Its address, or `ENOMEM`.
pub fn symbols(array: &[u8]) -> KResult<usize> {
    conv::with_scope(|scope| {
        let (exe, name) = (Executable::find(), exe_name(scope));
        let table = array.len();
        let mut total = table;
        for addr in addresses(array) {
            total = total.checked_add(text(&exe, name, addr, false).len()).and_then(|t| t.checked_add(1)).ok_or(Errno::ENOMEM)?;
        }
        let size = total.max(1);
        let p = caller_alloc::calloc(size, 1);
        let base = p.expose_provenance();
        conv::with_fresh::<u8, _>(p, size, |block| {
            let (pointers, texts) = block.split_at_mut_checked(table).ok_or(Errno::ENOMEM)?;
            let mut at = 0usize;
            for (slot, addr) in pointers.as_chunks_mut::<WORD>().0.iter_mut().zip(addresses(array)) {
                slot.copy_from_slice(&base.wrapping_add(table).wrapping_add(at).to_ne_bytes());
                for part in text(&exe, name, addr, false).parts() {
                    for &b in part {
                        if let Some(d) = texts.get_mut(at) {
                            *d = b;
                        }
                        at = at.saturating_add(1);
                    }
                }
                // The terminating NUL: the block is zeroed.
                at = at.saturating_add(1);
            }
            Ok(base)
        })
        .ok_or(Errno::ENOMEM)?
    })
}

/// `backtrace_symbols_fd(array, n, fd)`: each text and a newline written to `fd`, one `writev`
/// per frame, without allocating. Stops at the first failed write.
pub fn symbols_fd(array: &[u8], fd: Fd) -> KResult<()> {
    conv::with_scope(|scope| {
        let (exe, name) = (Executable::find(), exe_name(scope));
        for addr in addresses(array) {
            let t = text(&exe, name, addr, true);
            let [head, tail] = t.parts();
            CSys.writev(fd, &[IoVec::new(head), IoVec::new(tail)])?;
        }
        Ok(())
    })
}
