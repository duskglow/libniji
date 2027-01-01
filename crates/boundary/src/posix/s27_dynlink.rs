//! Translation for spec §27: dynamic linking.
//!
//! `dl_iterate_phdr` (D-27.4): a static program has two objects, as glibc reports them: the
//! main program (name "", `AT_PHDR`/`AT_PHNUM`, bias from `PT_PHDR` or without one from its ELF
//! header as `ld.so` finds it (D-27.18), or in a static PIE the bias its start relocated it by,
//! D-27.12) and the vDSO
//! ("linux-vdso.so.1") when the kernel provided one. `dlpi_adds` is the number of objects,
//! `dlpi_subs` 0; the main program's `dlpi_tls_modid` is 1 and `dlpi_tls_data` the calling
//! thread's block when it has a `PT_TLS` segment. A non-zero callback result ends the walk and is
//! returned. The walk reads immutable startup data only, so it is async-signal-safe.
//!
//! `_dl_find_object` (D-27.5; the unwinder's lookup, libgcc_eh calls it): for a `pc` in one of
//! the main program's `PT_LOAD` segments, that segment's range (a static glibc program reports
//! the segment, not the whole object), for one in the vDSO the vDSO's whole mapped range;
//! `dlfo_eh_frame` is the object's `PT_GNU_EH_FRAME` (0 without one), `dlfo_flags` 0, 0
//! returned. Else -1 and `*result` untouched. In a static program, `dlfo_link_map` is 0.
//!
//! In a program libniji's `ld.so` started, both forward to the loader's lock-free readers
//! (`crates/boundary/src/ld/readers.rs`): every loaded object in load order, the vDSO
//! second, the probed `dlpi_adds`/`dlpi_subs`, and `_dl_find_object`'s whole mapped range with the
//! object's link map (probe `tools/probe/dl/readers`).

use crate::{conv, export, process, tb};
use crate::sys::CSys;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use niji_abi::ctypes::{c_char, c_int, c_long, c_uint, c_void};
use niji_rt::cpu::{feature_leaves, FEATURE_LEAVES};
use niji_abi::layout::{struct_dl_find_object, struct_dl_phdr_info};
use niji_kernel::auxv::Auxv;
use niji_kernel::uapi::{AT_PHDR, AT_PHNUM, AT_SYSINFO_EHDR};

type Callback = Option<extern "C" fn(&struct_dl_phdr_info, usize, *mut c_void) -> c_int>;

const PT_LOAD: u32 = 1;
const PT_TLS: u32 = 7;
#[cfg(feature = "ld")]
const PT_DYNAMIC: u32 = 2;
const PT_GNU_EH_FRAME: u32 = 0x6474_e550;

fn word(w: &[u64], i: usize) -> usize {
    w.get(i).map_or(0, |&v| usize::try_from(v).unwrap_or(0))
}

/// Bias and TLS segment (memsz, align) of the headers at `phdr`: the executable's (`None`; its
/// bias from the start, D-27.12) or the vDSO's (`Some(base)`, bias from its first `PT_LOAD`).
pub(crate) fn scan(phdr: usize, phnum: usize, first_load_bias_from: Option<usize>) -> (usize, Option<(usize, usize)>) {
    // UNSAFE(slice): program headers the kernel mapped (⚑ KERN) and that stay mapped.
    #[allow(unsafe_code)]
    // SAFETY: `AT_PHDR`/`AT_PHNUM` (or the vDSO image's e_phoff/e_phnum) describe mapped headers.
    let w = unsafe { conv::words_at(phdr, phnum.saturating_mul(7)) };
    let hs = || w.as_chunks::<7>().0.iter().take(phnum);
    let ty = |h: &[u64; 7]| u32::try_from(h.first().copied().unwrap_or(0) & 0xffff_ffff).unwrap_or(0);
    let bias = match first_load_bias_from {
        Some(base) => hs().find(|h| ty(h) == PT_LOAD).map_or(0, |h| base.wrapping_sub(word(h, 2))),
        None => process::exe_bias(w, phnum, phdr),
    };
    let tls = hs().find(|h| ty(h) == PT_TLS).map(|h| (word(h, 5), word(h, 6)));
    (bias, tls)
}

/// The vDSO's program header table (address, count) and load bias, from its ELF64 header at
/// `vdso` (`AT_SYSINFO_EHDR`): e_phoff u64 at 32, e_phnum u16 at 56.
pub(crate) fn vdso_headers(vdso: usize) -> (usize, usize, usize) {
    // UNSAFE(slice): the vDSO's ELF64 header (64 bytes), mapped by the kernel.
    #[allow(unsafe_code)]
    // SAFETY: `AT_SYSINFO_EHDR` is the kernel's own vDSO image (KERN).
    let h = unsafe { conv::words_at(vdso, 8) };
    let vphdr = vdso.wrapping_add(word(h, 4));
    let vphnum = usize::try_from(h.get(7).copied().unwrap_or(0) & 0xffff).unwrap_or(0);
    (vphdr, vphnum, scan(vphdr, vphnum, Some(vdso)).0)
}

/// The run-time address of the vDSO's dynamic array (its link map's `l_ld`), from the headers
/// [`vdso_headers`] gave: `bias` plus `PT_DYNAMIC`'s address; 0 without one.
#[cfg(feature = "ld")]
pub(crate) fn vdso_dynamic(phdr: usize, phnum: usize, bias: usize) -> usize {
    // UNSAFE(slice): the vDSO's program headers, mapped by the kernel.
    #[allow(unsafe_code)]
    // SAFETY: `phdr`/`phnum` are the vDSO image's e_phoff/e_phnum (`vdso_headers`): mapped headers.
    let w = unsafe { conv::words_at(phdr, phnum.saturating_mul(7)) };
    w.as_chunks::<7>().0.iter().take(phnum).find(|h| h.first().copied().unwrap_or(0) & 0xffff_ffff == u64::from(PT_DYNAMIC)).map_or(0, |h| bias.wrapping_add(word(h, 2)))
}

/// The low 32 bits of a call's `rax` as the `int` a C function returned there.
pub(crate) fn int_result(r: i64) -> c_int {
    i32::from_ne_bytes(u32::try_from(r & 0xffff_ffff).unwrap_or(0).to_ne_bytes())
}

/// The loader's readers and its `fork` step (`StartInfo::dl_iterate`, `dl_find_object`,
/// `dl_fork`, stored by `runtime::early_init`): 0 in a program `ld.so` did not start.
pub static LOADER_ITERATE: AtomicUsize = AtomicUsize::new(0);
/// The loader's `_dl_find_object` (see [`LOADER_ITERATE`]).
pub static LOADER_FIND: AtomicUsize = AtomicUsize::new(0);
/// The loader's `fork` step (see [`LOADER_ITERATE`] and [`loader_fork`]).
pub static LOADER_FORK: AtomicUsize = AtomicUsize::new(0);

// UNSAFE(extern): invokes a loader-provided 3-argument C entry point registered during `early_init`.
#[allow(unsafe_code)]
#[inline(always)]
fn loader_call3(f: usize, a: i64, b: i64, c: i64) -> i64 {
    // UNSAFE(extern) SAFETY: `f` is a non-zero `ld.so` entry address published in `StartInfo` with this 3-arg C ABI.
    unsafe { crate::ffi::niji_machine_call3(f, a, b, c) }
}

// UNSAFE(extern): invokes a loader-provided 4-argument C entry point registered during `early_init`.
#[allow(unsafe_code)]
#[inline(always)]
fn loader_call4(f: usize, a: i64, b: i64, c: i64, d: i64) -> i64 {
    // UNSAFE(extern) SAFETY: `f` is a non-zero `ld.so` entry address published in `StartInfo` with this 4-arg C ABI.
    unsafe { crate::ffi::niji_machine_call4(f, a, b, c, d) }
}

/// `fork`'s loader step (`crate::fork`): 0 before the clone, 1 in the parent, 2 in the child.
/// Nothing in a program `ld.so` did not start.
pub(crate) fn loader_fork(step: i64) {
    let f = LOADER_FORK.load(Ordering::Acquire);
    if f != 0 {
        let _ = loader_call3(f, step, 0, 0);
    }
}

export! { "GLIBC_2.2.5";
/// `dl_iterate_phdr(cb, data)` (§27.1, s27_1_c_8). In a program `ld.so` started, the loader's
/// walk over every loaded object, `dlopen`'d ones included (`crates/boundary/src/ld/readers.rs`,
/// no lock; the callback may call `dlopen`). Elsewhere the static program's two objects.
pub extern "C" fn dl_iterate_phdr(cb: Callback, data: *mut c_void) -> c_int {
    let Some(cb) = cb else { return 0 };
    let walk = LOADER_ITERATE.load(Ordering::Acquire);
    if walk != 0 {
        #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
        let f = (cb as *const ()).expose_provenance();
        let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
        return int_result(loader_call3(walk, w(f), w(data.expose_provenance()), 0));
    }
    let words = process::AUXV_WORDS.load(core::sync::atomic::Ordering::Acquire);
    let addr = process::AUXV_ADDR.load(core::sync::atomic::Ordering::Acquire);
    let aux = Auxv::from_words(conv::startup_auxv(addr, words));
    let get = |k| aux.get(k).and_then(|v| usize::try_from(v).ok()).unwrap_or(0);
    let (phdr, phnum, vdso) = (get(AT_PHDR), get(AT_PHNUM), get(AT_SYSINFO_EHDR));
    let adds = u64::from(phdr != 0).saturating_add(u64::from(vdso != 0));
    let size = core::mem::size_of::<struct_dl_phdr_info>();
    if phdr != 0 {
        let (bias, tls) = scan(phdr, phnum, None);
        let (modid, data_ptr): (_, usize) = match tls {
            Some((memsz, align)) => (1, tb::tp().wrapping_sub(memsz.next_multiple_of(align.max(1)))),
            None => (0, 0),
        };
        let info = struct_dl_phdr_info { dlpi_addr: u64::try_from(bias).unwrap_or(0), dlpi_name: c"".as_ptr().addr(), dlpi_phdr: phdr, dlpi_phnum: u16::try_from(phnum).unwrap_or(0), dlpi_adds: adds, dlpi_subs: 0, dlpi_tls_modid: modid, dlpi_tls_data: data_ptr };
        let r = cb(&info, size, data);
        if r != 0 {
            return r;
        }
    }
    if vdso != 0 {
        // UNSAFE(slice): the vDSO's ELF64 header (e_phoff u64 at 32, e_phentsize u16 at 54,
        // e_phnum u16 at 56; 64 bytes in all), mapped by the kernel.
        #[allow(unsafe_code)]
        // SAFETY: `AT_SYSINFO_EHDR` is the kernel's own vDSO image (KERN).
        let h = unsafe { conv::words_at(vdso, 8) };
        let phoff = word(h, 4);
        let hw = h.get(6).copied().unwrap_or(0); // bytes 48..56: e_flags, e_ehsize, e_phentsize
        let w7 = h.get(7).copied().unwrap_or(0); // bytes 56..64: e_phnum, e_shentsize, e_shnum, e_shstrndx
        let (phentsize, vphnum) = (usize::try_from((hw >> 48) & 0xffff).unwrap_or(0), usize::try_from(w7 & 0xffff).unwrap_or(0));
        let vphdr = vdso.wrapping_add(phoff);
        debug_assert!(phentsize == 56 || phentsize == 0);
        let (bias, _) = scan(vphdr, vphnum, Some(vdso));
        let info = struct_dl_phdr_info { dlpi_addr: u64::try_from(bias).unwrap_or(0), dlpi_name: c"linux-vdso.so.1".as_ptr().addr(), dlpi_phdr: vphdr, dlpi_phnum: u16::try_from(vphnum).unwrap_or(0), dlpi_adds: adds, dlpi_subs: 0, dlpi_tls_modid: 0, dlpi_tls_data: 0 };
        return cb(&info, size, data);
    }
    0
}}

/// Which addresses [`find_in`] counts as an object's, and the range it reports for one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Extent {
    /// The `PT_LOAD` segment that holds the address (a static program).
    Segment,
    /// The run of segments that holds it, each touching the pages of the one before (an object
    /// the kernel mapped: it leaves the pages between two runs unmapped, so they may hold another
    /// object or mapping, and they are no part of this one: probe R-6 in
    /// `spec/behaviour/dynlink.md`). The value: the page size. Only the loader's readers use it.
    #[cfg_attr(not(feature = "ld"), allow(dead_code))]
    Run(usize),
    /// The whole range, lowest to highest `PT_LOAD` address, gaps between segments included (an
    /// object the loader mapped in one reservation, which keeps its gaps: probe R-5).
    Whole,
}

/// The range and `PT_GNU_EH_FRAME` address of the object (headers `phdr`, `phnum`, load bias
/// `bias`) that holds `pc`, its addresses and the range reported being `extent`'s.
pub(crate) fn find_in(phdr: usize, phnum: usize, bias: usize, pc: usize, extent: Extent) -> Option<(usize, usize, usize)> {
    // UNSAFE(slice): program headers the kernel mapped (⚑ KERN) and that stay mapped.
    #[allow(unsafe_code)]
    // SAFETY: `AT_PHDR`/`AT_PHNUM` (or the vDSO image's e_phoff/e_phnum) describe mapped headers.
    let w = unsafe { conv::words_at(phdr, phnum.saturating_mul(7)) };
    let ty = |h: &[u64; 7]| u32::try_from(h.first().copied().unwrap_or(0) & 0xffff_ffff).unwrap_or(0);
    let loads = || w.as_chunks::<7>().0.iter().take(phnum).filter(|h| ty(h) == PT_LOAD).map(|h| (bias.wrapping_add(word(h, 2)), bias.wrapping_add(word(h, 2)).wrapping_add(word(h, 5))));
    let (lo, hi) = match extent {
        Extent::Whole => (loads().map(|r| r.0).min()?, loads().map(|r| r.1).max()?),
        Extent::Segment => loads().find(|&(lo, hi)| lo <= pc && pc < hi)?,
        Extent::Run(page) => run(loads, phnum, page, pc)?,
    };
    if !(lo..hi).contains(&pc) {
        return None;
    }
    let eh = w.as_chunks::<7>().0.iter().take(phnum).find(|h| ty(h) == PT_GNU_EH_FRAME).map_or(0, |h| bias.wrapping_add(word(h, 2)));
    Some((lo, hi, eh))
}

/// The run of segments (`loads`: their ranges, in any order) whose pages hold `pc`: grown from a
/// segment whose pages hold it by every segment whose pages touch the run's, lowest to highest
/// segment address (the caller checks `pc` lies inside: the bytes between two segments of a run
/// count, as the index's entries do, `crate::ld::index`); `None` when no segment's pages hold
/// `pc`. At most `phnum` passes (each pass that grows the run adds a segment).
#[cold]
#[inline(never)]
fn run<I: Iterator<Item = (usize, usize)>>(loads: impl Fn() -> I, phnum: usize, page: usize, pc: usize) -> Option<(usize, usize)> {
    let mask = page.max(1).wrapping_sub(1);
    let down = |a: usize| a & !mask;
    let up = |a: usize| a.checked_add(mask).map_or(usize::MAX, |b| b & !mask);
    let (mut lo, mut hi) = loads().find(|&(l, h)| l < h && down(l) <= pc && pc < up(h))?;
    for _ in 0..phnum {
        let mut grew = false;
        let (top, bottom) = (up(hi), down(lo));
        for (l, h) in loads().filter(|&(l, h)| l < h && down(l) <= top && bottom <= up(h)) {
            if l < lo || h > hi {
                (lo, hi) = (lo.min(l), hi.max(h));
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    Some((lo, hi))
}

// `runtime`: it describes only a process libniji started (its startup auxv); interposed on a
// host process it would hide the host's shared objects from that process's unwinder.
export! { runtime "GLIBC_2.35";
pub extern "C" fn _dl_find_object(pc: *mut c_void, result: *mut struct_dl_find_object) -> c_int {
    let find = LOADER_FIND.load(Ordering::Acquire);
    if find != 0 {
        let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
        return int_result(loader_call3(find, w(pc.expose_provenance()), w(result.expose_provenance()), 0));
    }
    let pc = pc.addr();
    let words = process::AUXV_WORDS.load(core::sync::atomic::Ordering::Acquire);
    let addr = process::AUXV_ADDR.load(core::sync::atomic::Ordering::Acquire);
    let aux = Auxv::from_words(conv::startup_auxv(addr, words));
    let get = |k| aux.get(k).and_then(|v| usize::try_from(v).ok()).unwrap_or(0);
    let (phdr, phnum, vdso) = (get(AT_PHDR), get(AT_PHNUM), get(AT_SYSINFO_EHDR));
    let mut found = None;
    if phdr != 0 {
        found = find_in(phdr, phnum, scan(phdr, phnum, None).0, pc, Extent::Segment);
    }
    if found.is_none() && vdso != 0 {
        let (vphdr, vphnum, bias) = vdso_headers(vdso);
        found = find_in(vphdr, vphnum, bias, pc, Extent::Whole);
    }
    let Some((lo, hi, eh)) = found else { return -1 };
    // UNSAFE(slice) SAFETY: result points to the caller's struct dl_find_object (§27.1).
    let Some(r) = (unsafe { result.as_mut() }) else { return -1 };
    *r = struct_dl_find_object { dlfo_flags: 0, dlfo_map_start: lo, dlfo_map_end: hi, dlfo_link_map: 0, dlfo_eh_frame: eh, __dflo_reserved: [0; 7] };
    0
}}

/// The `__x86_get_cpuid_feature_leaf` table: entries `0..FEATURE_LEAVES`, then the all-zero
/// entry every other index gets (glibc hands out one shared zero entry). Filled on first use;
/// racing first callers store the same words, so a plain flag suffices.
static LEAVES: [[AtomicU32; 8]; FEATURE_LEAVES + 1] = [const { [const { AtomicU32::new(0) }; 8] }; FEATURE_LEAVES + 1];
static LEAVES_READY: AtomicBool = AtomicBool::new(false);

export! { "GLIBC_2.33";
/// `__x86_get_cpuid_feature_leaf(index)` (§27.5, `<sys/platform/x86.h>`): the
/// `struct cpuid_feature` (raw CPUID words, then the active words) of leaf `index`
/// (`niji_rt::cpu::feature_leaves`); any other index gets an all-zero entry, never null.
pub extern "C" fn __x86_get_cpuid_feature_leaf(index: c_uint) -> *const c_void {
    if !LEAVES_READY.load(Ordering::Acquire) {
        for (entry, words) in LEAVES.iter().zip(feature_leaves(&CSys)) {
            for (slot, w) in entry.iter().zip(words) {
                slot.store(w, Ordering::Relaxed);
            }
        }
        LEAVES_READY.store(true, Ordering::Release);
    }
    let i = usize::try_from(index).unwrap_or(FEATURE_LEAVES).min(FEATURE_LEAVES);
    LEAVES.get(i).map_or(core::ptr::null(), |e| e.as_ptr().cast())
}}

/// The loader's `dlopen` entry (`StartInfo::dlopen`, stored by `runtime::early_init`): 0 in a
/// program `ld.so` did not start (a static program).
pub static LOADER_DLOPEN: AtomicUsize = AtomicUsize::new(0);

crate::internal_entry! {
/// `dlopen(file, mode)` (§27.1, dlopen(3)): `csys/src/machine/dl.S` passes the
/// caller's return address. In a program `ld.so` started, the loader's entry does the work
/// (`crates/boundary/src/ld/dlopen.rs`). In a static program, returns NULL with the text
/// `<file>: shared objects cannot be loaded into a
/// statically linked program`, never a crash.
pub extern "C" fn niji_dl_open(file: *const c_char, mode: c_int, caller: usize) -> *mut c_void {
    let f = LOADER_DLOPEN.load(Ordering::Acquire);
    if f == 0 {
        // UNSAFE(slice): the caller's NUL-terminated name (dlopen(3)), or NULL.
        #[allow(unsafe_code)]
        // SAFETY: a non-NULL `file` is a NUL-terminated string (the C contract); `strz` reads up to
        // its NUL only.
        let name = if file.is_null() { &[][..] } else { unsafe { crate::strz::strz(file.cast()) }.unwrap_or(&[]) };
        crate::dlerr::set(&[name, b": shared objects cannot be loaded into a statically linked program"]);
        return core::ptr::null_mut();
    }
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let r = loader_call4(f, w(file.expose_provenance()), i64::from(mode), w(caller), LMID_CALLER);
    core::ptr::with_exposed_provenance_mut(usize::from_ne_bytes(r.to_ne_bytes()))
}}

/// The namespace argument of the loader's entry for `dlopen`: the caller's namespace (
/// probe N-11); `dlmopen` passes its `lmid` (`crates/boundary/src/ld/dlopen.rs`, `LMID_CALLER`).
const LMID_CALLER: i64 = i64::MIN;

crate::internal_entry! {
/// `dlmopen(lmid, file, mode)` (§27.1, dlmopen(3)): `csys/src/machine/dl.S` passes
/// the caller's return address. In a program `ld.so` started, the loader's `dlopen` entry loads
/// `file` into namespace `lmid` (`LM_ID_BASE`, `LM_ID_NEWLM` or one `dlinfo(RTLD_DI_LMID)` gave).
/// Elsewhere NULL with the static-program text, as [`niji_dl_open`].
pub extern "C" fn niji_dl_mopen(lmid: c_long, file: *const c_char, mode: c_int, caller: usize) -> *mut c_void {
    let f = LOADER_DLOPEN.load(Ordering::Acquire);
    if f == 0 {
        return niji_dl_open(file, mode, caller);
    }
    // `LMID_CALLER` is `dlopen`'s own: from `dlmopen` it is a namespace that does not exist.
    let lmid = if lmid == LMID_CALLER { i64::MAX } else { lmid };
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let r = loader_call4(f, w(file.expose_provenance()), i64::from(mode), w(caller), lmid);
    core::ptr::with_exposed_provenance_mut(usize::from_ne_bytes(r.to_ne_bytes()))
}}

export! { asm "GLIBC_2.34";
/// `dlopen(file, mode)`: the symbol is `csys/src/machine/dl.S`'s (it captures the caller); this is
/// its Rust twin for tests, with no caller (the program is the requester).
pub extern "C" fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void {
    niji_dl_open(file, mode, 0)
}}

niji_kernel::phase! { startup(thread), zeroed;
    /// The loader's `dlsym`/`dlvsym` entry (`StartInfo::dlsym`, stored by `runtime::early_init`): 0 in a
    /// program `ld.so` did not start (a static program).
    pub static LOADER_DLSYM: AtomicUsize = AtomicUsize::new(0);
}

crate::internal_entry! {
/// `dlsym(handle, name)` (`version` NULL) and `dlvsym(handle, name, version)` (§27.1, dlsym(3),
/// dlvsym(3)): `csys/src/machine/dl.S` passes the caller's return address. In a
/// program `ld.so` started, the loader's entry does the work (`crates/boundary/src/ld/dlopen/dlsym.rs`).
/// In a static program (D-27.33), returns NULL with the text `<dlsym|dlvsym>: no
/// symbols can be looked up in a statically linked program`, never a crash. Never inlined: a
/// caller in the library keeps one shape whatever the inliner makes of the lookup (inlined into
/// a loop of six lookups, it was unrolled to 1127 bytes against 671 called).
#[inline(never)]
pub extern "C" fn niji_dl_sym(handle: *mut c_void, name: *const c_char, version: *const c_char, caller: usize) -> *mut c_void {
    let f = LOADER_DLSYM.load(Ordering::Acquire);
    if f == 0 {
        return dl_sym_static(version);
    }
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let r = loader_call4(f, w(handle.expose_provenance()), w(name.expose_provenance()), w(version.expose_provenance()), w(caller));
    core::ptr::with_exposed_provenance_mut(usize::from_ne_bytes(r.to_ne_bytes()))
}}

/// [`niji_dl_sym`] in a program `ld.so` did not start: NULL with the static-program text. Out of
/// line, so a caller [`niji_dl_sym`] is inlined into does not carry `dlerr::set`, whatever that
/// function's size.
#[cold]
#[inline(never)]
fn dl_sym_static(version: *const c_char) -> *mut c_void {
    let who: &[u8] = if version.is_null() { b"dlsym" } else { b"dlvsym" };
    crate::dlerr::set(&[who, b": no symbols can be looked up in a statically linked program"]);
    core::ptr::null_mut()
}

export! { asm "GLIBC_2.34";
/// `dlmopen(lmid, file, mode)`: the symbol is `csys/src/machine/dl.S`'s (it captures the caller);
/// this is its Rust twin for tests, with no caller.
pub extern "C" fn dlmopen(lmid: c_long, file: *const c_char, mode: c_int) -> *mut c_void {
    niji_dl_mopen(lmid, file, mode, 0)
}}

export! { asm "GLIBC_2.34";
/// `dlsym(handle, name)`: the symbol is `csys/src/machine/dl.S`'s (it captures the caller); this is
/// its Rust twin for tests, with no caller (the program is the caller).
pub extern "C" fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void {
    niji_dl_sym(handle, name, core::ptr::null(), 0)
}}

export! { asm "GLIBC_2.34";
/// `dlvsym(handle, name, version)`: the symbol is `csys/src/machine/dl.S`'s; this is its Rust twin
/// for tests, with no caller.
pub extern "C" fn dlvsym(handle: *mut c_void, name: *const c_char, version: *const c_char) -> *mut c_void {
    niji_dl_sym(handle, name, version, 0)
}}

/// The loader's `dlclose` entry (`StartInfo::dlclose`, stored by `runtime::early_init`): 0 in a
/// program `ld.so` did not start (a static program).
pub static LOADER_DLCLOSE: AtomicUsize = AtomicUsize::new(0);

export! { "GLIBC_2.34";
/// `dlclose(handle)` (§27.1, s27_1_c_4, dlclose(3)): in a program `ld.so` started,
/// the loader drops one open of `handle` and unloads what is no longer used
/// (`crates/boundary/src/ld/dlopen.rs`): 0. NULL, a pointer that is not a handle, or a handle with no
/// open left: -1 with the text `dlclose: invalid handle` (D-27.32), never
/// a crash. In a static program no handle exists: the same failure.
pub extern "C" fn dlclose(handle: *mut c_void) -> c_int {
    let f = LOADER_DLCLOSE.load(Ordering::Acquire);
    if f == 0 {
        crate::dlerr::set(&[b"dlclose: invalid handle"]);
        return -1;
    }
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let r = loader_call3(f, w(handle.expose_provenance()), 0, 0);
    if r == 0 { 0 } else { -1 }
}}

export! { "GLIBC_2.34";
/// `dlerror()` (§27.1, dlerror(3)): the calling thread's pending text from its last failed `dl*`
/// call, once (the next call returns NULL until another failure); NULL when none is pending. A
/// successful call clears a pending text. The string stays valid until the thread's next
/// failure or its exit (`crate::dlerr`).
pub extern "C" fn dlerror() -> *mut c_char {
    core::ptr::with_exposed_provenance_mut(crate::dlerr::take())
}}

/// The loader's `dladdr`/`dladdr1` entry (`StartInfo::dladdr`, stored by `runtime::early_init`): 0
/// in a program `ld.so` did not start.
pub static LOADER_DLADDR: AtomicUsize = AtomicUsize::new(0);
/// The loader's `dlinfo` entry (`StartInfo::dlinfo`): 0 in a program `ld.so` did not start.
pub static LOADER_DLINFO: AtomicUsize = AtomicUsize::new(0);

/// `dladdr1` through the loader's entry: 0 (nothing found) in a program `ld.so` did not start.
fn dl_addr(addr: *const c_void, info: *mut c_void, extra: *mut *mut c_void, flags: c_int) -> c_int {
    let f = LOADER_DLADDR.load(Ordering::Acquire);
    if f == 0 {
        return 0;
    }
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let r = loader_call4(f, w(addr.expose_provenance()), w(info.expose_provenance()), w(extra.expose_provenance()), i64::from(flags));
    c_int::try_from(r).unwrap_or(0)
}

export! { "GLIBC_2.34";
/// `dladdr(addr, info)` (§27.1 s27_1_c_6, dladdr(3)): the object holding `addr` and
/// the dynamic symbol holding it (`crates/boundary/src/ld/dlopen/dladdr.rs`); 0 with `*info`
/// untouched when no object holds it, and always in a static program.
pub extern "C" fn dladdr(addr: *const c_void, info: *mut c_void) -> c_int {
    dl_addr(addr, info, core::ptr::null_mut(), 0)
}}

export! { "GLIBC_2.34";
/// `dladdr1(addr, info, extra, flags)` (§27.1 s27_1_c_6): `dladdr`, and for `RTLD_DL_SYMENT` the
/// symbol's `Elf64_Sym` (NULL when none holds it), for `RTLD_DL_LINKMAP` the object's link map, in
/// `*extra`.
pub extern "C" fn dladdr1(addr: *const c_void, info: *mut c_void, extra: *mut *mut c_void, flags: c_int) -> c_int {
    dl_addr(addr, info, extra, flags)
}}

export! { "GLIBC_2.34";
/// `dlinfo(handle, request, arg)` (§27.1 s27_1_c_7, dlinfo(3)): the loader answers
/// (`crates/boundary/src/ld/dlopen/dladdr.rs`). In a static program no handle exists: -1 with the
/// text `dlinfo: invalid handle`.
pub extern "C" fn dlinfo(handle: *mut c_void, request: c_int, arg: *mut c_void) -> c_int {
    let f = LOADER_DLINFO.load(Ordering::Acquire);
    if f == 0 {
        crate::dlerr::set(&[b"dlinfo: invalid handle"]);
        return -1;
    }
    let w = |v: usize| i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes());
    let r = loader_call3(f, w(handle.expose_provenance()), i64::from(request), w(arg.expose_provenance()));
    c_int::try_from(r).unwrap_or(-1)
}}

/// Record one `(caller, selfpc)` arc for `_dl_mcount_wrapper*` when `selfpc` is non-null.
fn dl_mcount_record(selfpc: *mut c_void, caller: usize) {
    if !selfpc.is_null() {
        crate::posix::s28_profiling::mcount_record(caller, selfpc.addr());
    }
}

crate::internal_entry! {
/// `_dl_mcount_wrapper(selfpc)` (§27.1): `csys/src/machine/dl.S` passes the caller's return
/// address. Records the profiling arc `(caller, selfpc)` when gprof profiling is active; no-op
/// when profiling is off or `selfpc` is null.
pub extern "C" fn niji_dl_mcount_wrapper(selfpc: *mut c_void, caller: usize) {
    dl_mcount_record(selfpc, caller);
}}

crate::internal_entry! {
/// `_dl_mcount_wrapper_check(selfpc)` (§27.1, `<dlfcn.h>`): `csys/src/machine/dl.S` passes the
/// caller's return address. Records the profiling arc `(caller, selfpc)` when gprof profiling is
/// active; no-op when profiling is off or `selfpc` is null.
pub extern "C" fn niji_dl_mcount_wrapper_check(selfpc: *mut c_void, caller: usize) {
    dl_mcount_record(selfpc, caller);
}}

export! { asm "GLIBC_2.2.5";
/// `_dl_mcount_wrapper(selfpc)`: the symbol is `csys/src/machine/dl.S`'s (it captures the caller);
/// this is its Rust twin for tests.
pub extern "C" fn _dl_mcount_wrapper(selfpc: *mut c_void) {
    niji_dl_mcount_wrapper(selfpc, 0);
}}

export! { asm "GLIBC_2.2.5";
/// `_dl_mcount_wrapper_check(selfpc)`: the symbol is `csys/src/machine/dl.S`'s (it captures the
/// caller); this is its Rust twin for tests.
pub extern "C" fn _dl_mcount_wrapper_check(selfpc: *mut c_void) {
    niji_dl_mcount_wrapper_check(selfpc, 0);
}}
