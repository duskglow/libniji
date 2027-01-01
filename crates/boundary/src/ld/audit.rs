//! Runtime rtld-audit driver (`LD_AUDIT`, `DT_AUDIT`, `DT_DEPAUDIT`, `--audit`; spec §27.2).
//!
//! All state is allocated lazily via `mmap` only when an audit module is requested, so normal
//! dynamic startup pays only one relaxed atomic load (`active()`) and zero extra pages or syscalls.

use core::ffi::c_void;
use core::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize};

use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY, S_IFMT, S_IFREG};
use niji_ld::arch::{Arch, Native};
use niji_ld::audit::{
    self, AuditRule, Elf64Sym, LA_ACT_ADD, LA_ACT_CONSISTENT, LA_ACT_DELETE, LAV_CURRENT,
};
use niji_ld::dlopen::{self as dl, Refusal};
use niji_ld::elf::{self, pt, Sym};
use niji_ld::reloc::{self, NoRoom, Obj, Objects, SymbolMemo};
use niji_ld::search::{self, CacheRef, PathBuf, Scope, Via};
use niji_ld::symbols::{Object, Request, ScopeOrder, Want};
use niji_ld::{init, map, program, start};

use crate::{conv, raw};

use super::debug;
use super::dlopen;
use super::entry::List;
use super::image::{
    AT_FDCWD, Bind, FileId, MAP_ANONYMOUS_I32, MAP_PRIVATE_I32, ProcImage, SysMapper, dir_of,
    dyn_string, own_object, read_cache, read_image, search_list,
};
use super::initfini::array_words;
use super::io::{c_string, stack_word, write_all};
use super::table::PathStore;
use super::tls::PROVISIONAL;

#[cfg(not(test))]
use crate::arch::LOADER_BUILD_TAG;
#[cfg(test)]
static LOADER_BUILD_TAG: [u8; start::private::TAG_LEN] = start::private::tag("unit-test");

/// Maximum active audit modules supported concurrently.
const MAX_AUDITORS: usize = 16;
/// Maximum objects tracked per audit namespace (the audit module plus its private dependencies).
const MAX_AUD_OBJS: usize = 32;
/// Per-auditor regular object slot capacity (vDSO uses dedicated fields on [`Auditor`]).
const COOKIE_CAP: usize = 1024;
const MAP_NORESERVE_I32: i32 = 0x4000;

/// Address of the lazily mapped [`AuditState`] once at least one auditor passed `la_version`.
static STATE_ADDR: AtomicUsize = AtomicUsize::new(0);
/// Set when provisional libc early-init ran in `PROVISIONAL` during audit loading (even if every
/// auditor later declined `la_version` and `STATE_ADDR` remained 0).
static PROVISIONAL_USED: AtomicBool = AtomicBool::new(false);
/// Ensures teardown `la_objclose` and auditor destructors run at most once.
static FINI_DONE: AtomicBool = AtomicBool::new(false);

/// Whether at least one audit module is active.
#[inline]
pub(super) fn active() -> bool {
    STATE_ADDR.load(Relaxed) != 0
}

/// Whether provisional libc initialization populated `PROVISIONAL` during audit startup.
#[inline]
pub(super) fn provisional_used() -> bool {
    PROVISIONAL_USED.load(Acquire)
}

/// Shared `libc.so.6` loaded early by an audit module, reused by `link` if the program also needs it.
#[derive(Clone, Copy)]
pub(super) struct SharedLibc {
    pub(super) obj: Obj<'static>,
    pub(super) id: FileId,
    pub(super) phdr: usize,
    pub(super) phnum: usize,
    pub(super) path: &'static [u8],
}

/// Public `struct link_map` layout used for objects inside an isolated audit namespace.
#[repr(C)]
struct AuditLinkMap {
    l_addr: usize,
    l_name: usize,
    l_ld: usize,
    l_next: usize,
    l_prev: usize,
}

/// One active audit module, its resolved `la_*` hooks, private namespace link maps, and per-object
/// cookies and bind flags.
#[repr(C)]
struct Auditor {
    ns: usize,
    version: u32,
    n_maps: usize,
    n_fini: usize,
    la_activity: usize,
    la_objsearch: usize,
    la_objopen: usize,
    la_preinit: usize,
    la_symbind64: usize,
    la_objclose: usize,
    maps: [AuditLinkMap; MAX_AUD_OBJS],
    fini: [[u64; 3]; MAX_AUD_OBJS],
    cookies: [AtomicUsize; COOKIE_CAP],
    flags: [AtomicU32; COOKIE_CAP],
    opened: [AtomicBool; COOKIE_CAP],
    vdso_cookie: AtomicUsize,
    vdso_flags: AtomicU32,
    vdso_opened: AtomicBool,
}

impl Auditor {
    fn cookie_ptr(&self, obj: usize) -> usize {
        self.cookies
            .get(obj)
            .map_or(0, |c| c.as_ptr().expose_provenance())
    }

    fn bind_flags(&self, obj: usize) -> u32 {
        self.flags.get(obj).map_or(0, |f| f.load(Acquire))
    }

    fn set_bind_flags(&self, obj: usize, fl: u32) {
        if let Some(slot) = self.flags.get(obj) {
            slot.store(fl, Release);
        }
    }

    fn is_opened(&self, obj: usize) -> bool {
        self.opened.get(obj).is_some_and(|o| o.load(Acquire))
    }

    fn set_opened(&self, obj: usize, v: bool) {
        if let Some(slot) = self.opened.get(obj) {
            slot.store(v, Release);
        }
    }

    fn clear_obj(&self, obj: usize) {
        if let Some(c) = self.cookies.get(obj) {
            c.store(0, Release);
        }
        self.set_bind_flags(obj, 0);
        self.set_opened(obj, false);
    }

    fn vdso_cookie_ptr(&self) -> usize {
        self.vdso_cookie.as_ptr().expose_provenance()
    }

    fn clear_vdso(&self) {
        self.vdso_cookie.store(0, Release);
        self.vdso_flags.store(0, Release);
        self.vdso_opened.store(false, Release);
    }
}

/// Process-wide audit state, mapped privately on demand.
#[repr(C)]
struct AuditState {
    count: usize,
    auditors: [Auditor; MAX_AUDITORS],
}

const _: () = {
    const fn assert_sync<T: Sync>() {}
    assert_sync::<AuditState>();
};

fn state() -> Option<&'static AuditState> {
    let at = STATE_ADDR.load(Acquire);
    if at == 0 {
        return None;
    }
    // UNSAFE(slice): published `AuditState` in a private anonymous mapping never unmapped.
    #[allow(unsafe_code)]
    // SAFETY: `at` was mapped for `size_of::<AuditState>()` bytes, zero-initialized, populated
    // before `STATE_ADDR` was published with `Release`, and never unmapped; all fields mutated
    // after publication are atomics (`AtomicUsize`, `AtomicU32`, `AtomicBool`), so `AuditState`
    // is `Sync`.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<AuditState>(at) })
}

#[inline]
fn word_i64(v: usize) -> i64 {
    i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes())
}

#[inline]
fn u64_of_i64(v: i64) -> u64 {
    u64::from_ne_bytes(v.to_ne_bytes())
}

fn emit_ignored(name: &[u8], reason: &[u8], secure: bool) {
    if !secure {
        for part in audit::load_ignored(name, reason) {
            write_all(2, part);
        }
    }
}

/// Look up an exported symbol in an audit module's symbol table (`Want::Default`).
fn lookup_hook(obj: &Obj<'_>, sym: &Object<'_>, name: &[u8]) -> usize {
    let req = Request::new(name, Want::Default);
    let Ok(Some(def)) = sym.lookup(&req) else { return 0 };
    if def.st.shndx == elf::SHN_UNDEF {
        return 0;
    }
    usize::try_from(obj.bias.wrapping_add(def.st.value)).unwrap_or(0)
}

/// Opened and privately mapped regular file for an audit candidate.
struct OpenedAuditFile {
    fd: i32,
    at: usize,
    bytes: &'static [u8],
    id: FileId,
}

impl OpenedAuditFile {
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn close(&self) {
        let _ =
            // UNSAFE(extern) SAFETY: `self.fd` is an open descriptor owned by this struct.
            unsafe { crate::ffi_sys::niji_sys_close(i64::from(self.fd)) };
    }

    fn drop_file(&self) {
        let _ = raw::munmap(self.at, self.bytes.len());
        self.close();
    }
}

/// Open a regular file and map it privately read-only (outside `link`'s temporary view arena).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn open_audit_file(
    c_path: &[u8],
    bind: Bind<'_>,
    set_uid_only: bool,
) -> Result<OpenedAuditFile, Option<Refusal>> {
    let fd =
        // UNSAFE(extern) SAFETY: `c_path` is a NUL-terminated path buffer for `openat(2)`.
        unsafe {
            crate::ffi_sys::niji_sys_openat(
                AT_FDCWD,
                core::ptr::with_exposed_provenance(c_path.as_ptr().expose_provenance()),
                i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC),
                0,
            )
        };
    let Ok(fd32) = i32::try_from(fd) else {
        return Err(None);
    };
    if fd32 < 0 {
        return Err(None);
    }
    let close = || {
        let _ =
            // UNSAFE(extern) SAFETY: `fd` is an open file descriptor owned by this function.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
    };
    let mut st = niji_kernel::uapi::Stat::default();
    if
        // UNSAFE(extern) SAFETY: `fd` is open and `&mut st` is a valid writable `Stat`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } != 0
    {
        close();
        return Err(None);
    }
    if bind.refuses_mode(st.mode) {
        close();
        return Err(None);
    }
    if set_uid_only && !start::preload_mode_admits(st.mode) {
        close();
        return Err(None);
    }
    if st.mode & S_IFMT != S_IFREG {
        close();
        return Err(Some(Refusal::Directory));
    }
    let Some(len) = usize::try_from(st.size).ok().filter(|&n| n >= elf::EHDR_SIZE) else {
        close();
        return Err(Some(Refusal::TooShort));
    };
    let Ok(at) = raw::mmap(0, len, map::PROT_READ, MAP_PRIVATE_I32, fd32, 0) else {
        close();
        return Err(Some(Refusal::Truncated));
    };
    // UNSAFE(slice): read-only private mapping of the file just mapped above.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are mapped `PROT_READ | MAP_PRIVATE` and live until explicitly
    // unmapped on rollback (never unmapped once kept for an active auditor or shared libc).
    let bytes = unsafe { conv::bytes_at(at, len) };
    Ok(OpenedAuditFile { fd: fd32, at, bytes, id: (st.dev, st.ino) })
}

/// Search trusted directories only (secure-mode bare audit module names).
fn search_trusted_audit(
    name: &[u8],
    try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool,
) {
    let mut cand = PathBuf::default();
    search::trusted_dirs::<Native>(&mut |dir| {
        cand.clear();
        if cand.push(dir) && cand.push(b"/") && cand.push(name) && try_open(&mut cand, Via::Default) {
            core::ops::ControlFlow::Break(())
        } else {
            core::ops::ControlFlow::Continue(())
        }
    });
}

/// One loaded object inside an audit namespace while building it.
#[derive(Clone, Copy)]
struct AudSlot {
    obj: Obj<'static>,
    sym: Object<'static>,
    id: FileId,
    path: &'static [u8],
    file: (usize, usize),
    reserve: (u64, u64),
    private: bool,
    pre_relocated: bool,
}

impl AudSlot {
    fn preloaded(obj: Obj<'static>, sym: Object<'static>, id: FileId, path: &'static [u8]) -> Self {
        Self { obj, sym, id, path, file: (0, 0), reserve: (0, 0), private: false, pre_relocated: true }
    }

    fn unmap_if_private(&self) {
        if !self.private {
            return;
        }
        if self.reserve.1 != 0 {
            map::Mapper::unmap(&mut SysMapper { fd: -1 }, self.reserve.0, self.reserve.1);
        }
        if self.file.1 != 0 {
            let _ = raw::munmap(self.file.0, self.file.1);
        }
    }
}

/// Objects and dependency edges collected while building one isolated audit namespace.
struct AudSet {
    slots: [Option<AudSlot>; MAX_AUD_OBJS],
    n: usize,
    edges: [(usize, usize); MAX_AUD_OBJS * 4],
    ne: usize,
}

impl AudSet {
    fn new() -> Self {
        Self { slots: [None; MAX_AUD_OBJS], n: 0, edges: [(0, 0); MAX_AUD_OBJS * 4], ne: 0 }
    }

    fn unmap_all(&self) {
        for s in self.slots.iter().take(self.n).flatten() {
            s.unmap_if_private();
        }
    }

    fn find_by_name(&self, name: &[u8], bare: bool) -> Option<usize> {
        for (j, slot) in self.slots.iter().take(self.n).enumerate() {
            if let Some(s) = slot
                && (s.obj.name == name || (bare && s.obj.soname == Some(name)))
            {
                return Some(j);
            }
        }
        None
    }

    fn find_by_id(&self, id: FileId) -> Option<usize> {
        for (j, slot) in self.slots.iter().take(self.n).enumerate() {
            if let Some(s) = slot
                && s.id == id
            {
                return Some(j);
            }
        }
        None
    }

    fn push(&mut self, slot: AudSlot) -> Option<usize> {
        let idx = self.n;
        let dst = self.slots.get_mut(idx)?;
        *dst = Some(slot);
        self.n = idx.wrapping_add(1);
        Some(idx)
    }

    fn push_interp(&mut self, name: &'static [u8]) -> Result<usize, &'static [u8]> {
        let obj = own_object(name);
        let Ok(sym) = Object::new(obj.dynm) else { return Err(audit::MISSING_REASON) };
        self.push(AudSlot::preloaded(obj, sym, (u64::MAX, u64::MAX), b"")).ok_or(b"cannot allocate memory")
    }

    fn push_shared_libc(&mut self, sl: SharedLibc) -> Result<usize, &'static [u8]> {
        let Ok(sym) = Object::new(sl.obj.dynm) else { return Err(audit::MISSING_REASON) };
        self.push(AudSlot::preloaded(sl.obj, sym, sl.id, sl.path)).ok_or(b"cannot allocate memory")
    }

    fn push_edge(&mut self, from: usize, to: usize) {
        if let Some(e) = self.edges.get_mut(self.ne) {
            *e = (from, to);
            self.ne = self.ne.wrapping_add(1);
        }
    }
}

/// Shared startup state threaded through audit library loading.
struct AuditLoadEnv<'a, 'b, 'c> {
    env: &'c List<'b>,
    cache: &'c search::LazyCache<'c>,
    page: u64,
    sp: usize,
    store: &'a mut PathStore,
    shared_libc: &'a mut Option<SharedLibc>,
}

/// Target descriptor for one object search inside an audit namespace.
#[derive(Clone, Copy)]
struct AuditTarget {
    name: &'static [u8],
    bare: bool,
    set_uid_only: bool,
}

/// Outcome recorded by the search callback for [`load_one_into_audit`].
#[derive(Default)]
struct ProbeOutcome {
    found: Option<usize>,
    refusal: Option<Refusal>,
    oom: bool,
}

impl ProbeOutcome {
    fn record_pushed(&mut self, res: Result<usize, &'static [u8]>) {
        match res {
            Ok(idx) => self.found = Some(idx),
            Err(r) if r == b"cannot allocate memory" => self.oom = true,
            Err(_) => {}
        }
    }
}

/// Run provisional `__niji_libc_early_init` so an audit module depending on `libc.so.6` has an
/// initialized C library during `la_version`, `la_objsearch`, `la_objopen`, and `la_symbind64`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn run_provisional_early_init(early_init: u64, sp: usize) {
    let argc = stack_word(sp);
    let argv = sp.wrapping_add(8);
    let envp = argv.wrapping_add(usize::try_from(argc).unwrap_or(0).wrapping_add(1).wrapping_mul(8));
    let mut auxv = envp;
    while stack_word(auxv) != 0 {
        auxv = auxv.wrapping_add(8);
    }
    let info = start::private::StartInfo {
        argc: usize::try_from(argc).unwrap_or(0),
        argv,
        envp,
        auxv: auxv.wrapping_add(8),
        stack_end: sp,
        init: 0,
        init_array: 0,
        init_array_len: 0,
        rseq_size: 0,
        tls_size: 0,
        tls_align: 0,
        tls_init: 0,
        tls_release: 0,
        dlopen: dlopen::entry_address(),
        dlsym: dlopen::dlsym::entry_address(),
        dl_iterate: super::readers::iterate_address(),
        dl_find_object: super::readers::find_object_address(),
        dl_fork: dlopen::fork_address(),
        dlclose: dlopen::close_address(),
        dladdr: dlopen::dladdr::dladdr_address(),
        dlinfo: dlopen::dladdr::dlinfo_address(),
        dl_pin: dlopen::pin_address(),
        ctype_copies: super::image::ctype_copies_address(),
    };
    PROVISIONAL_USED.store(true, Release);
    let at = core::ptr::from_ref(&info).expose_provenance();
    let _ =
        // UNSAFE(extern) SAFETY: `early_init` is the verified `NIJI_PRIVATE` entry point of
        // libniji's `libc.so.6`, and `info` is live for the call.
        unsafe { crate::ffi::niji_machine_call3(usize::try_from(early_init).unwrap_or(0), word_i64(at), 0, 0) };
}

/// Relocate and initialize `libc.so.6` once as a shared library usable by audit namespaces and
/// later reused by the main program in `link`.
#[allow(clippy::too_many_arguments, reason = "cold helper taking shared libc mapping fields directly")]
fn init_shared_libc(
    obj: Obj<'static>,
    sym: Object<'static>,
    id: FileId,
    phdr: usize,
    phnum: usize,
    path: &'static [u8],
    early_init: u64,
    sp: usize,
    page: u64,
) -> Option<SharedLibc> {
    let interp_obj = own_object(Native::INTERP.as_bytes());
    let Ok(interp_sym) = Object::new(interp_obj.dynm) else { return None };
    let objs = [obj, interp_obj];
    let syms = [sym, interp_sym];
    let global = [0usize, 1usize];
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    let mut img = ProcImage::eager();
    let mut unique = ScopeOrder;
    let mut room = NoRoom;
    let mut memo = SymbolMemo::new(&mut room);
    if reloc::relocate::<Native, _>(&set, 0, &mut img, page, &mut unique, &mut memo).is_err() {
        return None;
    }
    if let Some(o0) = objs.first() {
        reloc::publish_dynamic(o0, &mut img);
    }
    if reloc::protect_relro(core::slice::from_ref(&obj), &mut img, page).is_err() {
        return None;
    }
    run_provisional_early_init(early_init, sp);
    Some(SharedLibc { obj, id, phdr, phnum, path })
}

/// Map an opened ELF candidate, detect and initialize shared `libc.so.6` if matched, and insert
/// the resulting slot into `set`.
fn map_audit_object(
    opened: OpenedAuditFile,
    dynm: elf::Dynamic<'static>,
    name: &'static [u8],
    shown: &[u8],
    load: &mut AuditLoadEnv<'_, '_, '_>,
    set: &mut AudSet,
    out: &mut ProbeOutcome,
) {
    let loaded = match map::load::<Native, _>(&mut SysMapper { fd: opened.fd }, opened.bytes, load.page) {
        Ok(l) => l,
        Err(e) => {
            opened.drop_file();
            out.refusal = Some(dl::of_map_error(e));
            return;
        }
    };
    opened.close();
    let rollback = || {
        map::Mapper::unmap(&mut SysMapper { fd: -1 }, loaded.base, loaded.span);
        let _ = raw::munmap(opened.at, opened.bytes.len());
    };
    let Ok(sym) = Object::new(dynm) else {
        rollback();
        out.refusal = Some(Refusal::Malformed);
        return;
    };
    let Ok(kept_path) = load.store.keep(shown) else {
        rollback();
        out.oom = true;
        return;
    };
    let kept_given = load.store.keep(name).unwrap_or(kept_path);
    let obj = Obj::new(dynm, loaded.bias, kept_given, None);
    let phdr = usize::try_from(loaded.phdr).unwrap_or(0);
    let phnum = usize::from(loaded.phnum);

    // Check if this is libniji's `libc.so.6` via `NIJI_PRIVATE` build tag.
    let one_obj = [obj];
    let one_sym = [sym];
    match start::private::find(&one_obj, &one_sym, None, &LOADER_BUILD_TAG, |at, dst| {
        read_image(usize::try_from(at).unwrap_or(0), dst);
    }) {
        Ok(Some(found)) => {
            let sl = init_shared_libc(
                obj,
                sym,
                opened.id,
                phdr,
                phnum,
                kept_path,
                found.early_init,
                load.sp,
                load.page,
            );
            let Some(sl) = sl else {
                rollback();
                out.refusal = Some(Refusal::Malformed);
                return;
            };
            *load.shared_libc = Some(sl);
            out.record_pushed(set.push_shared_libc(sl));
            return;
        }
        Err(_) => {
            rollback();
            out.refusal = Some(Refusal::Malformed);
            return;
        }
        Ok(None) => {}
    }

    let slot = AudSlot {
        obj,
        sym,
        id: opened.id,
        path: kept_path,
        file: (opened.at, opened.bytes.len()),
        reserve: (loaded.base, loaded.span),
        private: true,
        pre_relocated: false,
    };
    if let Some(idx) = set.push(slot) {
        out.found = Some(idx);
    } else {
        rollback();
        out.oom = true;
    }
}

/// Search callback for one candidate path in an audit namespace. Returns `true` to stop searching.
fn probe_audit_candidate(
    p: &mut PathBuf,
    via: Via,
    target: AuditTarget,
    load: &mut AuditLoadEnv<'_, '_, '_>,
    set: &mut AudSet,
    out: &mut ProbeOutcome,
) -> bool {
    let Some(c_path) = p.c_str() else { return false };
    let shown = c_path.strip_suffix(b"\0").unwrap_or(c_path);
    let bind = Bind { via, name: target.name };
    let opened = match open_audit_file(c_path, bind, target.set_uid_only) {
        Ok(v) => v,
        Err(r) => {
            if let Some(r) = r {
                out.refusal = Some(r);
            }
            return false;
        }
    };
    if let Some(j) = set.find_by_id(opened.id) {
        opened.drop_file();
        out.found = Some(j);
        return true;
    }
    if let Some(sl) = *load.shared_libc
        && sl.id == opened.id
    {
        opened.drop_file();
        out.record_pushed(set.push_shared_libc(sl));
        return true;
    }
    let elf = match dl::check::<Native>(opened.bytes, load.page) {
        Ok(e) => e,
        Err(r) => {
            opened.drop_file();
            if r.skipped(target.bare) {
                return false;
            }
            out.refusal = Some(r);
            return true;
        }
    };
    let Ok(Some(dynm)) = elf.dynamic() else {
        opened.drop_file();
        out.refusal = Some(Refusal::NoDynamic);
        return true;
    };
    if !bind.binds(|| dyn_string(&dynm, elf::dt::SONAME)) {
        opened.drop_file();
        return false;
    }
    if dyn_string(&dynm, elf::dt::SONAME) == Some(Native::INTERP.as_bytes()) {
        opened.drop_file();
        out.record_pushed(set.push_interp(target.name));
        return true;
    }
    map_audit_object(opened, dynm, target.name, shown, load, set, out);
    true
}

/// Open and map one object into `set` (returning its index in `set.slots`, or an error reason).
fn load_one_into_audit(
    name: &'static [u8],
    chain: &[Scope<'_>],
    set_uid_only: bool,
    load: &mut AuditLoadEnv<'_, '_, '_>,
    set: &mut AudSet,
) -> Result<usize, &'static [u8]> {
    let bare = !name.contains(&b'/');
    if let Some(j) = set.find_by_name(name, bare) {
        return Ok(j);
    }
    if name == Native::INTERP.as_bytes() {
        return set.push_interp(name);
    }
    if bare
        && let Some(sl) = *load.shared_libc
        && sl.obj.soname == Some(name)
    {
        return set.push_shared_libc(sl);
    }

    let (env, cache) = (load.env, load.cache);
    let ctx = env.ctx(CacheRef::Lazy(cache, read_cache));
    let target = AuditTarget { name, bare, set_uid_only };
    let mut out = ProbeOutcome::default();
    let mut try_open = |p: &mut PathBuf, via: Via| probe_audit_candidate(p, via, target, load, set, &mut out);
    if set_uid_only {
        search_trusted_audit(name, &mut try_open);
    } else {
        search::search::<Native>(name, chain, &ctx, &mut try_open);
    }

    if let Some(idx) = out.found {
        return Ok(idx);
    }
    if out.oom {
        return Err(b"cannot allocate memory");
    }
    if let Some(r) = out.refusal {
        return Err(r.text());
    }
    Err(audit::MISSING_REASON)
}

/// Load the root audit module and its transitive `DT_NEEDED` dependencies into `set`.
fn load_audit_deps(
    aud_name: &'static [u8],
    prog_scope: Scope<'_>,
    set_uid_only: bool,
    load: &mut AuditLoadEnv<'_, '_, '_>,
    set: &mut AudSet,
) -> Result<(), &'static [u8]> {
    let root_chain = [prog_scope];
    load_one_into_audit(aud_name, &root_chain, set_uid_only, load, set)?;

    let mut q = 0usize;
    while q < set.n {
        let Some(cur) = set.slots.get(q).copied().flatten() else {
            q = q.wrapping_add(1);
            continue;
        };
        if cur.pre_relocated {
            q = q.wrapping_add(1);
            continue;
        }
        let cur_rpath = search_list(&cur.obj.dynm, elf::dt::RPATH, cur.path);
        let cur_runpath = search_list(&cur.obj.dynm, elf::dt::RUNPATH, cur.path);
        let cur_origin = Some(cur.path).filter(|p| !p.is_empty()).map(dir_of);
        let dep_chain = [Scope { rpath: cur_rpath, runpath: cur_runpath, origin: cur_origin }, prog_scope];
        for needed in cur.obj.dynm.needed() {
            let Ok(needed) = needed else {
                return Err(Refusal::Malformed.text());
            };
            let dep_idx = load_one_into_audit(needed, &dep_chain, false, load, set)?;
            set.push_edge(q, dep_idx);
        }
        q = q.wrapping_add(1);
    }
    Ok(())
}

/// Relocate all private objects of an audit namespace in reverse load order, publish dynamic
/// entries, and apply RELRO protections.
fn relocate_audit_set(
    set: &AudSet,
    objs_s: &[Obj<'static>],
    syms_s: &[Object<'static>],
    global_s: &[usize],
    page: u64,
) -> Result<(), &'static [u8]> {
    let reloc_set = Objects { objs: objs_s, syms: syms_s, global: global_s };
    let mut img = ProcImage::eager();
    let mut unique = ScopeOrder;
    let mut room = NoRoom;
    let mut memo = SymbolMemo::new(&mut room);
    let mut deferred_mask = 0u64;
    let is_private_unrelocated = |k: usize| set.slots.get(k).and_then(|s| *s).is_some_and(|s| !s.pre_relocated);

    for k in (0..set.n).rev() {
        if !is_private_unrelocated(k) {
            continue;
        }
        match reloc::relocate_first::<Native, _>(&reloc_set, k, &mut img, page, &mut unique, &mut memo) {
            Ok(false) => {}
            Ok(true) => {
                if let Some(bit) = u32::try_from(k).ok().and_then(|b| 1u64.checked_shl(b)) {
                    deferred_mask |= bit;
                }
            }
            Err(_) => return Err(b"relocation error"),
        }
    }
    for k in (0..set.n).rev() {
        let has = u32::try_from(k)
            .ok()
            .and_then(|b| 1u64.checked_shl(b))
            .is_some_and(|bit| deferred_mask & bit != 0);
        if has && is_private_unrelocated(k) {
            reloc::relocate_deferred::<Native, _>(&reloc_set, k, &mut img, &mut unique, &mut memo)
                .map_err(|_| &b"relocation error"[..])?;
        }
    }
    for (k, o) in objs_s.iter().enumerate() {
        if is_private_unrelocated(k) {
            reloc::publish_dynamic(o, &mut img);
        }
    }
    for (k, o) in objs_s.iter().enumerate() {
        if is_private_unrelocated(k)
            && reloc::protect_relro(core::slice::from_ref(o), &mut img, page).is_err()
        {
            return Err(b"cannot protect RELRO segment");
        }
    }
    Ok(())
}

/// Run constructors of private objects in an audit namespace in dependency order.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn run_audit_inits(set: &AudSet, objs_s: &[Obj<'static>], order: &[usize], sp: usize) {
    let argc = stack_word(sp);
    let argv = sp.wrapping_add(8);
    let envp = argv.wrapping_add(usize::try_from(argc).unwrap_or(0).wrapping_add(1).wrapping_mul(8));
    let (a, b, c) = (i64::from_ne_bytes(argc.to_ne_bytes()), word_i64(argv), word_i64(envp));
    for &i in order {
        if set.slots.get(i).and_then(|s| *s).is_none_or(|s| s.pre_relocated) {
            continue;
        }
        if let Some(o) = objs_s.get(i) {
            let h = init::hooks(&o.dynm, o.bias, false);
            for f in init::init_calls(h.init, array_words(h.init_array)) {
                let _ =
                    // UNSAFE(extern) SAFETY: `f` is a relocated constructor of an audit namespace DSO.
                    unsafe { crate::ffi::niji_machine_call3(usize::try_from(f).unwrap_or(0), a, b, c) };
            }
        }
    }
}

/// Populate the private link-map chain and debugger rendezvous space for an active auditor.
fn populate_audit_maps(aud: &mut Auditor, set: &AudSet, ns: usize) {
    let mut nm = 0usize;
    let mut prev_map = 0usize;
    for i in 0..set.n {
        let Some(s) = set.slots.get(i).copied().flatten() else { continue };
        if !s.private {
            continue;
        }
        let dynv = s.obj.elf().find(pt::DYNAMIC).map_or(0, |p| p.vaddr);
        let l_ld = usize::try_from(s.obj.bias.wrapping_add(dynv)).unwrap_or(0);
        let l_name = if s.path.is_empty() {
            c"".as_ptr().expose_provenance()
        } else {
            s.path.as_ptr().expose_provenance()
        };
        if let Some(m) = aud.maps.get_mut(nm) {
            m.l_addr = usize::try_from(s.obj.bias).unwrap_or(0);
            m.l_name = l_name;
            m.l_ld = l_ld;
            m.l_prev = prev_map;
            m.l_next = 0;
            let cur_addr = core::ptr::from_ref(m).expose_provenance();
            if prev_map != 0
                && let Some(prev_idx) = nm.checked_sub(1)
                && let Some(pm) = aud.maps.get_mut(prev_idx)
            {
                pm.l_next = cur_addr;
            }
            prev_map = cur_addr;
            nm = nm.wrapping_add(1);
        }
    }
    aud.n_maps = nm;
    if let Some(space) = debug::space(ns) {
        space.mark_audit();
        if let Some(first_map) = aud.maps.first().filter(|_| nm > 0) {
            space.set_head(core::ptr::from_ref(first_map).expose_provenance());
        }
    }
}

/// Record private finalizers in reverse init order for process teardown.
fn record_audit_fini(aud: &mut Auditor, set: &AudSet, objs_s: &[Obj<'static>], order: &[usize]) {
    let mut nf = 0usize;
    for &i in order.iter().rev() {
        if set.slots.get(i).and_then(|s| *s).is_none_or(|s| s.pre_relocated) {
            continue;
        }
        if let Some(o) = objs_s.get(i) {
            let h = init::hooks(&o.dynm, o.bias, false);
            if let Some(slot) = aud.fini.get_mut(nf) {
                *slot = [h.fini_array.addr, h.fini_array.len, h.fini];
                nf = nf.wrapping_add(1);
            }
        }
    }
    aud.n_fini = nf;
}

/// Allocate an isolated link-map namespace and register one accepted auditor in `st`.
fn register_auditor(
    st: &mut AuditState,
    slot_idx: usize,
    ver: u32,
    aud_root: (&Obj<'static>, &Object<'static>),
    set: &AudSet,
    objs_s: &[Obj<'static>],
    order: &[usize],
) -> bool {
    let (aud_obj, aud_sym) = aud_root;
    let ns = debug::space_new().unwrap_or(0);
    let Some(aud) = st.auditors.get_mut(slot_idx) else {
        return false;
    };
    aud.ns = ns;
    aud.version = ver;
    aud.la_activity = lookup_hook(aud_obj, aud_sym, audit::SYM_ACTIVITY);
    aud.la_objsearch = lookup_hook(aud_obj, aud_sym, audit::SYM_OBJSEARCH);
    aud.la_objopen = lookup_hook(aud_obj, aud_sym, audit::SYM_OBJOPEN);
    aud.la_preinit = lookup_hook(aud_obj, aud_sym, audit::SYM_PREINIT);
    aud.la_symbind64 = lookup_hook(aud_obj, aud_sym, audit::SYM_SYMBIND64);
    aud.la_objclose = lookup_hook(aud_obj, aud_sym, audit::SYM_OBJCLOSE);
    populate_audit_maps(aud, set, ns);
    record_audit_fini(aud, set, objs_s, order);
    st.count = slot_idx.wrapping_add(1);
    true
}

/// Load, relocate, initialize, and handshake one audit library in its own isolated namespace.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn load_one_auditor(
    aud_name: &'static [u8],
    prog_scope: Scope<'_>,
    load: &mut AuditLoadEnv<'_, '_, '_>,
    st: &mut AuditState,
) {
    let slot_idx = st.count;
    if slot_idx >= MAX_AUDITORS {
        emit_ignored(aud_name, b"too many audit libraries", load.env.secure);
        return;
    }
    let set_uid_only = match audit::rule(aud_name, load.env.secure) {
        AuditRule::Skip => return,
        AuditRule::TrustedSetUid => true,
        AuditRule::Search => false,
    };

    let mut set = AudSet::new();
    if let Err(reason) = load_audit_deps(aud_name, prog_scope, set_uid_only, load, &mut set) {
        set.unmap_all();
        emit_ignored(aud_name, reason, load.env.secure);
        return;
    }

    let Some(first) = set.slots.first().copied().flatten() else { return };
    let mut objs = [first.obj; MAX_AUD_OBJS];
    let mut syms = [first.sym; MAX_AUD_OBJS];
    let mut global = [0usize; MAX_AUD_OBJS];
    for i in 0..set.n {
        if let Some(s) = set.slots.get(i).copied().flatten() {
            if let Some(o) = objs.get_mut(i) {
                *o = s.obj;
            }
            if let Some(sy) = syms.get_mut(i) {
                *sy = s.sym;
            }
            if let Some(g) = global.get_mut(i) {
                *g = i;
            }
        }
    }
    let objs_s = objs.get(..set.n).unwrap_or(&[]);
    let syms_s = syms.get(..set.n).unwrap_or(&[]);
    let global_s = global.get(..set.n).unwrap_or(&[]);

    if reloc::check_versions(objs_s).is_err() {
        set.unmap_all();
        emit_ignored(aud_name, b"symbol version mismatch", load.env.secure);
        return;
    }
    let (Some(aud_obj), Some(aud_sym)) = (objs_s.first(), syms_s.first()) else {
        set.unmap_all();
        return;
    };
    let la_version = lookup_hook(aud_obj, aud_sym, audit::SYM_VERSION);
    if la_version == 0 {
        set.unmap_all();
        emit_ignored(aud_name, audit::NO_VERSION_REASON, load.env.secure);
        return;
    }
    if let Err(reason) = relocate_audit_set(&set, objs_s, syms_s, global_s, load.page) {
        set.unmap_all();
        emit_ignored(aud_name, reason, load.env.secure);
        return;
    }

    let mut order = [0usize; MAX_AUD_OBJS];
    let mut work = [init::Walk::default(); MAX_AUD_OBJS];
    let ord_len = init::init_order(set.n, set.edges.get(..set.ne).unwrap_or(&[]), &mut order, &mut work).unwrap_or(0);
    let ord_s = order.get(..ord_len).unwrap_or(&[]);
    run_audit_inits(&set, objs_s, ord_s, load.sp);

    let ret =
        // UNSAFE(extern) SAFETY: `la_version` is the resolved entry point of the relocated audit DSO.
        unsafe { crate::ffi::niji_machine_call3(la_version, i64::from(LAV_CURRENT), 0, 0) };
    let ver = u32::try_from(u64_of_i64(ret) & 0xffff_ffff).unwrap_or(0);
    if ver == 0 {
        set.unmap_all();
        return;
    }
    if !audit::version_accepted(ver) {
        set.unmap_all();
        emit_ignored(aud_name, audit::BAD_VERSION_REASON, load.env.secure);
        return;
    }
    if !register_auditor(st, slot_idx, ver, (aud_obj, aud_sym), &set, objs_s, ord_s) {
        set.unmap_all();
    }
}

/// Load all audit modules requested by `--audit`, `LD_AUDIT`, `DT_AUDIT`, and `DT_DEPAUDIT`.
/// Cold: only called from `link()` when at least one audit source is present.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "cold startup entry receiving link state directly")]
pub(super) fn load_start<'c>(
    prog_obj: &Obj<'static>,
    prog_origin: Option<&'static [u8]>,
    prog_node_addr: usize,
    sp: usize,
    page: u64,
    env: &'c List<'_>,
    cache: &'c search::LazyCache<'c>,
    store: &mut PathStore,
) -> Option<SharedLibc> {
    // Ensure `%fs:0x10` (`self_ptr`) is populated in `PROVISIONAL` in case an audit module uses
    // libc before `install_tls` installs the final thread block.
    let tb = core::ptr::from_ref(&PROVISIONAL).expose_provenance();
    const SELF_IDX: usize = core::mem::offset_of!(niji_rt::tls::ThreadBlock, self_ptr) / 8;
    if let Some(w) = PROVISIONAL.0.get(SELF_IDX) {
        w.store(tb, Relaxed);
    }

    let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
    let Ok(at) = raw::mmap(0, core::mem::size_of::<AuditState>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0) else {
        return None;
    };
    let prog_scope = Scope {
        rpath: search_list(&prog_obj.dynm, elf::dt::RPATH, b""),
        runpath: search_list(&prog_obj.dynm, elf::dt::RUNPATH, b""),
        origin: prog_origin,
    };

    let mut shared_libc: Option<SharedLibc> = None;
    let loaded_count = {
        // UNSAFE(slice): freshly mapped zero-initialized `AuditState`, exclusively owned before publication.
        #[allow(unsafe_code)]
        // SAFETY: `at` is a private read-write page-aligned mapping of `size_of::<AuditState>()`
        // zeroed bytes (all-zero is a valid `AuditState`), not yet published to `STATE_ADDR`, and
        // this unique borrow ends before `STATE_ADDR.store` or `raw::munmap`.
        let st: &mut AuditState = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<AuditState>(at) };
        let mut load = AuditLoadEnv { env, cache, page, sp, store, shared_libc: &mut shared_libc };

        // 1. `--audit` option (program mode only; cannot run in secure mode).
        if let Some(opt) = env.audit_opt {
            for name in program::audit_names(opt) {
                load_one_auditor(name, prog_scope, &mut load, st);
            }
        }
        // 2. `LD_AUDIT` environment variable.
        if let Some(val) = env.audit {
            for name in audit::env_names(val) {
                load_one_auditor(name, prog_scope, &mut load, st);
            }
        }
        // 3. `DT_AUDIT` and `DT_DEPAUDIT` entries on the program.
        if prog_obj.dynm.has_audit() {
            for entry in prog_obj.dynm.audit_entries().map_while(Result::ok) {
                for name in audit::env_names(entry) {
                    load_one_auditor(name, prog_scope, &mut load, st);
                }
            }
        }
        st.count
    };

    if loaded_count > 0 {
        STATE_ADDR.store(at, Release);
        objopen(0, prog_node_addr, 0);
        activity(0, LA_ACT_ADD);
    } else {
        let _ = raw::munmap(at, core::mem::size_of::<AuditState>());
    }
    shared_libc
}

/// Invoke `la_activity(&cookie, flag)` on every active auditor.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn activity(head_obj: usize, flag: u32) {
    let Some(st) = state() else { return };
    let n = st.count.min(MAX_AUDITORS);
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        if aud.la_activity == 0 {
            continue;
        }
        let cookie = aud.cookie_ptr(head_obj);
        if cookie == 0 {
            continue;
        }
        let _ =
            // UNSAFE(extern) SAFETY: `la_activity` is a resolved C callback in the active auditor;
            // `cookie` points to the auditor's live cookie slot for `head_obj`.
            unsafe { crate::ffi::niji_machine_call3(aud.la_activity, word_i64(cookie), i64::from(flag), 0) };
    }
}

/// Invoke `la_objsearch(name, &cookie, flag)` on every active auditor in order.
/// Returns `None` if any auditor returned `NULL` (skip), `Some(false)` if unchanged, or
/// `Some(true)` with the replacement NUL-terminated path written into `out`.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn objsearch(name: &[u8], req_obj: usize, flag: u32, out: &mut PathBuf) -> Option<bool> {
    let Some(st) = state() else { return Some(false) };
    let n = st.count.min(MAX_AUDITORS);
    let mut cur = PathBuf::default();
    if !cur.push(name) {
        return Some(false);
    }
    let mut changed = false;
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        if aud.la_objsearch == 0 {
            continue;
        }
        let cookie = aud.cookie_ptr(req_obj);
        if cookie == 0 {
            continue;
        }
        let Some(c_cur) = cur.c_str() else { return Some(false) };
        let ptr = c_cur.as_ptr().expose_provenance();
        let ret =
            // UNSAFE(extern) SAFETY: `la_objsearch` is a resolved C callback in the active auditor;
            // `ptr` is NUL-terminated and `cookie` points to a live cookie slot.
            unsafe {
                crate::ffi::niji_machine_call3(aud.la_objsearch, word_i64(ptr), word_i64(cookie), i64::from(flag))
            };
        let ret_addr = usize::try_from(u64_of_i64(ret)).unwrap_or(0);
        if ret_addr == 0 {
            return None;
        }
        if ret_addr != ptr {
            let next = c_string(ret_addr);
            if next != cur.as_bytes() {
                cur.clear();
                if !cur.push(next) {
                    return None;
                }
                changed = true;
            }
        }
    }
    if changed {
        out.clear();
        if !out.push(cur.as_bytes()) {
            return None;
        }
        Some(true)
    } else {
        Some(false)
    }
}

/// Invoke `la_objopen(map, lmid, &cookie)` on every active auditor for object `obj`.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn objopen(obj: usize, map_addr: usize, lmid: i64) {
    let Some(st) = state() else { return };
    if map_addr == 0 || obj >= COOKIE_CAP {
        return;
    }
    let n = st.count.min(MAX_AUDITORS);
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        aud.clear_obj(obj);
        aud.set_opened(obj, true);
        if aud.la_objopen == 0 {
            continue;
        }
        let cookie = aud.cookie_ptr(obj);
        let ret =
            // UNSAFE(extern) SAFETY: `la_objopen` is a resolved C callback; `map_addr` is a live
            // `struct link_map` and `cookie` points to the auditor's live cookie slot.
            unsafe { crate::ffi::niji_machine_call3(aud.la_objopen, word_i64(map_addr), lmid, word_i64(cookie)) };
        let fl = u32::try_from(u64_of_i64(ret) & 0xffff_ffff).unwrap_or(0);
        aud.set_bind_flags(obj, fl);
    }
}

/// Cold wrapper around [`objsearch`] for `LA_SER_ORIG` at startup: keeps `PathBuf` off `link`'s
/// stack frame and stores any replacement string NUL-terminated in `store`.
/// Returns `None` if an auditor returned `NULL` (skip), else `Some(effective_name)`.
#[cold]
#[inline(never)]
pub(super) fn objsearch_orig<'a>(
    name: &'a [u8],
    req_obj: usize,
    secure: bool,
    store: &mut PathStore,
) -> Option<&'a [u8]> {
    let flag = if secure { audit::LA_SER_ORIG | audit::LA_SER_SECURE } else { audit::LA_SER_ORIG };
    let mut buf = PathBuf::default();
    match objsearch(name, req_obj, flag, &mut buf)? {
        false => Some(name),
        true => store.keep(buf.as_bytes()).ok(),
    }
}

/// Cold wrapper around [`objsearch`] for a search candidate path in `p`.
/// Returns `false` if an auditor returned `NULL` (skip candidate), else `true` (with `p` updated
/// if redirected).
#[cold]
#[inline(never)]
pub(super) fn objsearch_candidate(p: &mut PathBuf, req_obj: usize, via: Via, secure: bool) -> bool {
    let mut out = PathBuf::default();
    match objsearch(p.as_bytes(), req_obj, via.audit_flag(secure), &mut out) {
        None => false,
        Some(false) => true,
        Some(true) => {
            p.clear();
            p.push(out.as_bytes())
        }
    }
}

/// Check whether active auditors admit search candidate `p` (returning `false` if skipped).
#[inline]
pub(super) fn admits_candidate(p: &mut PathBuf, req_obj: usize, via: Via, secure: bool) -> bool {
    !active() || via == Via::Listed || objsearch_candidate(p, req_obj, via, secure)
}

/// Notify active auditors of the implicit `ld.so` link map (when not already opened via
/// `DT_NEEDED`) and the vDSO link map after `rendezvous_start`.
#[inline]
pub(super) fn notify_start_objs(n: usize, include_interp_slot: bool) {
    if active() {
        notify_start_objs_active(n, include_interp_slot);
    }
}

#[cold]
#[inline(never)]
fn notify_start_objs_active(n: usize, include_interp_slot: bool) {
    if include_interp_slot {
        objopen(n, dlopen::start_node_address(n), 0);
    }
    objopen_vdso(debug::vdso_map());
}

/// Notify active auditors of `LA_ACT_CONSISTENT` when auditing is active.
#[inline]
pub(super) fn notify_consistent(head_obj: usize) {
    if active() {
        activity(head_obj, LA_ACT_CONSISTENT);
    }
}

/// Deliver `LA_ACT_DELETE`, `la_objclose` for each unloaded object index, and `LA_ACT_CONSISTENT`
/// outside loader locks and scratch borrows.
#[cold]
#[inline(never)]
pub(super) fn notify_close_batch(objs: &[u32]) {
    if objs.is_empty() || !active() {
        return;
    }
    activity(0, LA_ACT_DELETE);
    for &j in objs {
        objclose(usize::try_from(j).unwrap_or(usize::MAX));
    }
    activity(0, LA_ACT_CONSISTENT);
}

/// Notify active auditors of the vDSO link map using dedicated per-auditor state.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn objopen_vdso(map_addr: usize) {
    let Some(st) = state() else { return };
    if map_addr == 0 {
        return;
    }
    let n = st.count.min(MAX_AUDITORS);
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        aud.clear_vdso();
        aud.vdso_opened.store(true, Release);
        if aud.la_objopen == 0 {
            continue;
        }
        let cookie = aud.vdso_cookie_ptr();
        let ret =
            // UNSAFE(extern) SAFETY: `la_objopen` is a resolved C callback; `map_addr` is the
            // live vDSO `struct link_map` and `cookie` points to the auditor's live vDSO slot.
            unsafe { crate::ffi::niji_machine_call3(aud.la_objopen, word_i64(map_addr), 0, word_i64(cookie)) };
        let fl = u32::try_from(u64_of_i64(ret) & 0xffff_ffff).unwrap_or(0);
        aud.vdso_flags.store(fl, Release);
    }
}

/// Invoke `la_objclose(&vdso_cookie)` on every active auditor that saw the vDSO.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn objclose_vdso() {
    let Some(st) = state() else { return };
    let n = st.count.min(MAX_AUDITORS);
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        if !aud.vdso_opened.load(Acquire) {
            continue;
        }
        if aud.la_objclose != 0 {
            let cookie = aud.vdso_cookie_ptr();
            let _ =
                // UNSAFE(extern) SAFETY: `la_objclose` is a resolved C callback; `cookie` is live.
                unsafe { crate::ffi::niji_machine_call3(aud.la_objclose, word_i64(cookie), 0, 0) };
        }
        aud.clear_vdso();
    }
}

/// Invoke `la_preinit(&cookie)` on every active auditor (after relocations, before constructors).
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn preinit(prog_obj: usize) {
    let Some(st) = state() else { return };
    let n = st.count.min(MAX_AUDITORS);
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        if aud.la_preinit == 0 {
            continue;
        }
        let cookie = aud.cookie_ptr(prog_obj);
        if cookie == 0 {
            continue;
        }
        let _ =
            // UNSAFE(extern) SAFETY: `la_preinit` is a resolved C callback; `cookie` is a live slot.
            unsafe { crate::ffi::niji_machine_call3(aud.la_preinit, word_i64(cookie), 0, 0) };
    }
}

/// Invoke `la_symbind64` on every active auditor that enabled `LA_FLG_BINDFROM` on `ref_obj` and
/// `LA_FLG_BINDTO` on `def_obj`. Returns the (possibly redirected) target address.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "passes all six rtld-audit la_symbind64 arguments and flags")]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn symbind(
    ref_obj: usize,
    def_obj: usize,
    def_sym_idx: u32,
    def_sym: &Sym,
    sym_name: &[u8],
    val: u64,
    init_flags: u32,
) -> u64 {
    let Some(st) = state() else { return val };
    let n = st.count.min(MAX_AUDITORS);
    let mut esym = Elf64Sym::from_sym(def_sym, val);
    let mut sb_flags = init_flags;
    // Guarantee NUL termination for `symname` in a stack buffer (falling back to `.dynstr`'s own
    // NUL-terminated bytes for names longer than 255 bytes).
    let mut name_buf = [0u8; 256];
    let name_ptr = if sym_name.len() < name_buf.len() {
        if let Some(dst) = name_buf.get_mut(..sym_name.len()) {
            dst.copy_from_slice(sym_name);
        }
        name_buf.as_ptr().expose_provenance()
    } else {
        sym_name.as_ptr().expose_provenance()
    };

    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        if aud.la_symbind64 == 0 {
            continue;
        }
        if !audit::should_symbind(aud.bind_flags(ref_obj), aud.bind_flags(def_obj)) {
            continue;
        }
        let ref_cook = aud.cookie_ptr(ref_obj);
        let def_cook = aud.cookie_ptr(def_obj);
        if ref_cook == 0 || def_cook == 0 {
            continue;
        }
        let ret =
            // UNSAFE(extern) SAFETY: `la_symbind64` is a resolved C callback; all six arguments
            // point to live, properly aligned stack/cookie objects for the duration of the call.
            unsafe {
                crate::ffi::niji_machine_call6(
                    aud.la_symbind64,
                    word_i64(core::ptr::from_mut(&mut esym).expose_provenance()),
                    i64::from(def_sym_idx),
                    word_i64(ref_cook),
                    word_i64(def_cook),
                    word_i64(core::ptr::from_mut(&mut sb_flags).expose_provenance()),
                    word_i64(name_ptr),
                )
            };
        let new_val = u64_of_i64(ret);
        if new_val != esym.st_value {
            esym.st_value = new_val;
            sb_flags |= audit::LA_SYMB_ALTVALUE;
        }
    }
    esym.st_value
}

/// Invoke `la_objclose(&cookie)` on every active auditor that saw `obj` in `la_objopen`, and clear
/// its per-object cookie/flags for future slot reuse.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn objclose(obj: usize) {
    let Some(st) = state() else { return };
    if obj >= COOKIE_CAP {
        return;
    }
    let n = st.count.min(MAX_AUDITORS);
    for aud in st.auditors.get(..n).unwrap_or(&[]) {
        if !aud.is_opened(obj) {
            continue;
        }
        if aud.la_objclose != 0 {
            let cookie = aud.cookie_ptr(obj);
            let _ =
                // UNSAFE(extern) SAFETY: `la_objclose` is a resolved C callback; `cookie` is live.
                unsafe { crate::ffi::niji_machine_call3(aud.la_objclose, word_i64(cookie), 0, 0) };
        }
        aud.clear_obj(obj);
    }
}

/// Process teardown: deliver `LA_ACT_DELETE`, `la_objclose` for every still-open object,
/// `LA_ACT_CONSISTENT`, and then run each audit module's own finalizers.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn fini_all() {
    let Some(st) = state() else { return };
    if FINI_DONE.swap(true, AcqRel) {
        return;
    }
    let n = st.count.min(MAX_AUDITORS);
    activity(0, LA_ACT_DELETE);
    objclose_vdso();
    for j in (0..COOKIE_CAP).rev() {
        let any = st.auditors.get(..n).unwrap_or(&[]).iter().any(|aud| aud.is_opened(j));
        if any {
            objclose(j);
        }
    }
    activity(0, LA_ACT_CONSISTENT);
    for aud in st.auditors.get(..n).unwrap_or(&[]).iter().rev() {
        for &[addr, len, fini] in aud.fini.get(..aud.n_fini).unwrap_or(&[]) {
            for f in init::fini_calls(fini, array_words(init::Array { addr, len })) {
                let _ =
                    // UNSAFE(extern) SAFETY: `f` is a relocated destructor of an audit namespace DSO.
                    unsafe { crate::ffi::niji_machine_call0(usize::try_from(f).unwrap_or(0)) };
            }
        }
    }
}
