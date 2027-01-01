//! The debugger rendezvous (spec s27_4_c_0; the values are `niji_ld::debug`'s). `ld.so` exports
//! `_r_debug` (`GLIBC_2.2.5`) and `_dl_debug_state` (`GLIBC_PRIVATE`), the function a debugger
//! sets its breakpoint on.
//!
//! * **From the start.** [`super::link`] links the start-time objects' link maps (program first,
//!   then load order, `ld.so` at its place or last; [`super::dlopen::start_node`]), then
//!   [`start`] fills the structure, points the program's `DT_DEBUG` at it and calls `r_brk` with
//!   `RT_ADD`; [`consistent`] calls it with `RT_CONSISTENT` once relocation and RELRO are done,
//!   before any constructor. `dlopen` and `dlclose` call [`change`] around each change of the list
//!   (under the loader's lock), so `r_state` is `RT_CONSISTENT` only while the list is.
//! * **A program's copy.** A program that refers to `_r_debug` directly gets a copy of it by a
//!   `COPY` relocation ([`note_copy`] sees it). Every later write goes to `ld.so`'s own structure
//!   (where `DT_DEBUG` points) and to that copy, so both read the same at every `r_brk` call.

use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize};

use niji_ld::debug::{State, BRK, LDBASE, MAP, NEXT, SIZE, SIZE_EXT, STATE, VERSION, VERSION_COPY};

use super::{_dl_debug_state, _r_debug};

/// `<link.h>`'s `struct r_debug` (the first 40 bytes of the rendezvous), every field an atomic: a
/// program reads it while another thread's `dlopen` writes it. A program's copy of `_r_debug` made
/// against the 40-byte symbol is only this.
#[repr(C)]
pub struct RDebugBase {
    r_version: AtomicI32,
    r_map: AtomicUsize,
    r_brk: AtomicUsize,
    r_state: AtomicI32,
    r_ldbase: AtomicUsize,
}

/// `ld.so`'s `_r_debug`: `r_debug_extended` (version 2), the base structure and `r_next`.
#[repr(C)]
pub struct RDebug {
    base: RDebugBase,
    /// The next namespace's rendezvous; null when only the base namespace exists.
    r_next: AtomicUsize,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<RDebugBase>() == SIZE && core::mem::align_of::<RDebugBase>() == 8);
    assert!(offset_of!(RDebugBase, r_map) == MAP && offset_of!(RDebugBase, r_brk) == BRK);
    assert!(offset_of!(RDebugBase, r_state) == STATE && offset_of!(RDebugBase, r_ldbase) == LDBASE);
    assert!(size_of::<RDebug>() == SIZE_EXT && offset_of!(RDebug, r_next) == NEXT && offset_of!(RDebug, base) == 0);
};

impl RDebug {
    /// The zero structure `ld.so`'s `_r_debug` starts as ([`super::_r_debug`]).
    pub(super) const fn new() -> Self {
        Self {
            base: RDebugBase { r_version: AtomicI32::new(0), r_map: AtomicUsize::new(0), r_brk: AtomicUsize::new(0), r_state: AtomicI32::new(0), r_ldbase: AtomicUsize::new(0) },
            r_next: AtomicUsize::new(0),
        }
    }
}

/// `<link.h>`'s public `struct link_map` prefix, for link maps that are not loader `Node`s
/// (the vDSO and `Space::shared`), followed by `tls_modid` (always 0) at `DEBUG_LM_MODID` so
/// `libthread_db.so.1` can read it safely from any `r_map` entry.
#[repr(C)]
struct LinkMap {
    l_addr: AtomicUsize,
    l_name: AtomicUsize,
    l_ld: AtomicUsize,
    l_next: AtomicUsize,
    l_prev: AtomicUsize,
    tls_modid: AtomicU32,
}

const _: () = assert!(core::mem::offset_of!(LinkMap, tls_modid) == niji_rt::thread::DEBUG_LM_MODID);

/// The vDSO's link map (probe: the reference lists it second, as `linux-vdso.so.1`, as
/// `dl_iterate_phdr` does, P-12). It stays in the list for the process's lifetime.
static VDSO_MAP: LinkMap = LinkMap {
    l_addr: AtomicUsize::new(0),
    l_name: AtomicUsize::new(0),
    l_ld: AtomicUsize::new(0),
    l_next: AtomicUsize::new(0),
    l_prev: AtomicUsize::new(0),
    tls_modid: AtomicU32::new(0),
};

/// Fill the vDSO's link map (the image at `vdso`, `AT_SYSINFO_EHDR`) after `prev`, the program's
/// link map; its `l_next` is set by [`vdso_next`]. Its address.
pub(super) fn vdso_node(vdso: usize, prev: usize) -> usize {
    use crate::posix::s27_dynlink::{vdso_dynamic, vdso_headers};
    let (phdr, phnum, bias) = vdso_headers(vdso);
    let m = &VDSO_MAP;
    m.l_addr.store(bias, Relaxed);
    m.l_name.store(c"linux-vdso.so.1".as_ptr().expose_provenance(), Relaxed);
    m.l_ld.store(vdso_dynamic(phdr, phnum, bias), Relaxed);
    m.l_prev.store(prev, Relaxed);
    core::ptr::from_ref(m).expose_provenance()
}

/// The vDSO's link map's address once [`vdso_node`] has filled it, else 0 (`dladdr1`'s
/// `RTLD_DL_LINKMAP` for an address in the vDSO).
pub(super) fn vdso_map() -> usize {
    if VDSO_MAP.l_name.load(Relaxed) == 0 {
        return 0;
    }
    core::ptr::from_ref(&VDSO_MAP).expose_provenance()
}

/// Link `next` after the vDSO's link map.
pub(super) fn vdso_next(next: usize) {
    VDSO_MAP.l_next.store(next, Release);
}

/// `at`, a link map's `l_next`, or when `at` is the vDSO's link map, the one after it: the
/// loader's walks visit its own nodes only.
pub(super) fn past_vdso(at: usize) -> usize {
    if at == core::ptr::from_ref(&VDSO_MAP).expose_provenance() {
        return VDSO_MAP.l_next.load(Acquire);
    }
    at
}

/// The program's copy of `_r_debug` (0: none), from its `COPY` relocation.
static COPY: AtomicUsize = AtomicUsize::new(0);

/// The size of that copy: [`SIZE`] (made against the reference's symbol: no `r_next`) or [`SIZE_EXT`].
static COPY_LEN: AtomicUsize = AtomicUsize::new(0);

fn own() -> usize {
    core::ptr::from_ref(&_r_debug).expose_provenance()
}

/// A `COPY` relocation wrote `len` bytes from `from` to `to`: when it copied `_r_debug`, `to` is
/// the program's copy, written from now on as well (once [`consistent`] checked it). Out of the
/// relocator's line: a `COPY` relocation is rare.
#[cold]
#[inline(never)]
pub(super) fn note_copy(to: usize, from: usize, len: usize) {
    if from == own() && (len == SIZE || len == SIZE_EXT) {
        COPY_LEN.store(len, Relaxed);
        COPY.store(to, Relaxed);
    }
}

/// The program's copy, when there is one.
fn copy() -> Option<&'static RDebugBase> {
    let at = COPY.load(Relaxed);
    if at == 0 {
        return None;
    }
    // UNSAFE(slice): the program's copy of `_r_debug`.
    #[allow(unsafe_code)]
    // SAFETY: `at` is the destination of a COPY relocation of `_r_debug` (`note_copy`): the relocator
    // checked [at, at + len) lies in a writable segment of the program (len at least 40), and `consistent` kept it only
    // when it is 8-byte aligned and outside the program's RELRO range (never made read-only). The
    // program's memory stays mapped for the process; its fields are written only as atomics.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<RDebugBase>(at) })
}

/// Every place the rendezvous lives: `ld.so`'s own, and the program's copy.
fn each(mut f: impl FnMut(&RDebugBase)) {
    f(&_r_debug.base);
    if let Some(c) = copy() {
        f(c);
    }
}

/// Call `r_brk` with `state` (`dlopen`, `dlclose`, the start): the list writes before it are
/// published with the state.
pub(super) fn change(state: State) {
    each(|r| r.r_state.store(state.word(), Release));
    for k in 1..=spaces_made() {
        if let Some(s) = space(k) {
            s.rd.base.r_state.store(state.word(), Release);
        }
    }
    _dl_debug_state();
}

/// The start, once the start-time list is linked from `map` (node 0, the program) and before any
/// object is relocated: fill the rendezvous, point the program's `DT_DEBUG` entry at it (`dt_debug`:
/// the entry's value word, 0 when the program has none or its dynamic array is not writable) and
/// call `r_brk` with `RT_ADD`. Run once.
#[cold]
#[inline(never)]
pub(super) fn start(map: usize, ldbase: usize, dt_debug: usize) {
    let r = &_r_debug.base;
    r.r_version.store(VERSION, Relaxed);
    r.r_map.store(map, Relaxed);
    r.r_brk.store(super::fn_addr0(_dl_debug_state), Relaxed);
    r.r_ldbase.store(ldbase, Relaxed);
    for k in 1..=spaces_made() {
        if let Some(s) = space(k) {
            s.rd.base.r_version.store(VERSION, Relaxed);
            s.rd.base.r_brk.store(super::fn_addr0(_dl_debug_state), Relaxed);
            s.rd.base.r_ldbase.store(ldbase, Relaxed);
        }
    }
    if dt_debug != 0 {
        // UNSAFE(slice): the program's DT_DEBUG value word.
        #[allow(unsafe_code)]
        // SAFETY: `dt_debug` is the value word of a DT_DEBUG entry of the program's dynamic array,
        // which `super::link` found inside a writable segment of the program (8-byte aligned, as
        // every dynamic entry is); RELRO is not applied yet. One thread runs here.
        unsafe { &*core::ptr::with_exposed_provenance::<AtomicUsize>(dt_debug) }.store(own(), Relaxed);
    }
    change(State::Add);
}

/// After relocation and RELRO, while the program's headers are still readable: keep the program's
/// copy when it can be written for the process's lifetime (`relro` gives the program's RELRO range,
/// `[lo, hi)`; asked only when there is a copy) and bring it up to date.
pub(super) fn keep_copy(relro: impl FnOnce() -> (usize, usize)) {
    let at = COPY.load(Relaxed);
    if at != 0 {
        check_copy(at, relro());
    }
}

/// The start-time list is complete and relocated (before any constructor): call `r_brk` with
/// `RT_CONSISTENT`.
pub(super) fn consistent() {
    change(State::Consistent);
}

/// The rare program with a copy (a `COPY` relocation of `_r_debug`): dropped when it is misaligned
/// or in the program's RELRO range, else filled from `ld.so`'s own.
#[cold]
#[inline(never)]
fn check_copy(at: usize, (lo, hi): (usize, usize)) {
    let len = COPY_LEN.load(Relaxed);
    let end = at.saturating_add(len);
    if !at.is_multiple_of(8) || (at < hi && lo < end) {
        COPY.store(0, Relaxed);
        return;
    }
    if let Some(c) = copy() {
        let r = &_r_debug.base;
        // Without room for `r_next` the copy is the version-1 structure (a reader of version 2
        // would read the program's next variable as `r_next`).
        c.r_version.store(if len == SIZE { VERSION_COPY } else { r.r_version.load(Relaxed) }, Relaxed);
        c.r_map.store(r.r_map.load(Relaxed), Relaxed);
        c.r_brk.store(r.r_brk.load(Relaxed), Relaxed);
        c.r_ldbase.store(r.r_ldbase.load(Relaxed), Relaxed);
    }
}

/// Link-map namespaces past the base one (D-27.110): namespace `k` (1 up) has
/// its own rendezvous, linked from the one of `k - 1` by `r_next` once made, never unlinked (probe
/// N-9: an emptied namespace keeps its entry, `r_map` null). That chain is the loader's namespace
/// table too: a namespace's `r_map` is its chain's head and [`Space::root`] the root of the first
/// set loaded into it, whose local scope is the namespace's global scope. Made on the first
/// `LM_ID_NEWLM`, in [`CHUNK`]-entry mappings: nothing at start.
#[repr(C)]
pub(super) struct Space {
    rd: RDebug,
    /// The first set's root plus one (0: none, or unloaded). Under the loader's lock.
    root: AtomicUsize,
    /// Owned by an isolated `LD_AUDIT` / `DT_AUDIT` module (not a `dlmopen` target).
    audit: AtomicBool,
    /// The link maps that list the objects every namespace shares (the C library, then `ld.so`)
    /// at the end of this namespace's list, as the reference lists `ld.so` (N-9).
    /// The loader's walks end at them (they are no node of its own).
    shared: [LinkMap; 2],
}

/// Namespaces per mapping.
const CHUNK: usize = 256;
/// Mappings: namespace ids are `u16` (`super::dlopen`'s node field), so 65535 namespaces past the
/// base one at most.
const CHUNKS: usize = 65_535usize.div_ceil(CHUNK);
static SPACES: [AtomicUsize; CHUNKS] = [const { AtomicUsize::new(0) }; CHUNKS];
/// Namespaces made (their ids are `1..=MADE`); written under the loader's lock.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// Namespace `k` (1 up) once made.
pub(super) fn space(k: usize) -> Option<&'static Space> {
    let i = k.checked_sub(1)?;
    if k > MADE.load(Acquire) {
        return None;
    }
    let at = SPACES.get(i / CHUNK)?.load(Acquire);
    if at == 0 {
        return None;
    }
    let at = at.checked_add((i % CHUNK).checked_mul(size_of::<Space>())?)?;
    // UNSAFE(slice): entry `i % CHUNK` of a namespace mapping.
    #[allow(unsafe_code)]
    // SAFETY: the mapping is `CHUNK` zero-initialised `Space`s (all-zero is a valid `Space`:
    // atomics and words), made by `space_new` and never unmapped; `at` is entry `i % CHUNK` of it.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<Space>(at) })
}

/// How many namespaces past the base one were made (ids `1..=` it); 0 until the first
/// `LM_ID_NEWLM`, so walks over every namespace cost nothing before.
pub(super) fn spaces_made() -> usize {
    MADE.load(Acquire)
}

impl Space {
    /// The namespace's chain head (0: empty).
    // TIER(none; link-map accessor): loads r_debug link-map chain head, not a second path.
    pub(super) fn head(&self) -> usize {
        self.rd.base.r_map.load(Acquire)
    }
    // TIER(none; link-map accessor): stores r_debug link-map chain head, not a second path.
    pub(super) fn set_head(&self, at: usize) {
        self.rd.base.r_map.store(at, Release);
    }
    /// The first set's root (index), while it is loaded.
    pub(super) fn root(&self) -> Option<usize> {
        self.root.load(Relaxed).checked_sub(1)
    }
    pub(super) fn set_root(&self, root: Option<usize>) {
        self.root.store(root.map_or(0, |r| r.saturating_add(1)), Relaxed);
    }
    pub(super) fn mark_audit(&self) {
        self.audit.store(true, Release);
    }
    pub(super) fn is_audit(&self) -> bool {
        self.audit.load(Acquire)
    }
    fn addr(&self) -> usize {
        core::ptr::from_ref(self).expose_provenance()
    }
    /// Fill the shared objects' link maps from `objs` (`(l_addr, l_name, l_ld)` each; an entry
    /// with no name is left out) after `prev`, the namespace's last node: the address of the first
    /// (0: none), which that node's `l_next` takes. Under the loader's lock, before the list is
    /// published.
    pub(super) fn link_shared(&self, objs: [(usize, usize, usize); 2], prev: usize) -> usize {
        let mut first = 0usize;
        let mut last: Option<&LinkMap> = None;
        for (m, (a, name, ld)) in self.shared.iter().zip(objs) {
            if name == 0 {
                continue;
            }
            m.l_addr.store(a, Relaxed);
            m.l_name.store(name, Relaxed);
            m.l_ld.store(ld, Relaxed);
            m.l_next.store(0, Relaxed);
            match last {
                Some(p) => {
                    m.l_prev.store(core::ptr::from_ref(p).expose_provenance(), Relaxed);
                    p.l_next.store(core::ptr::from_ref(m).expose_provenance(), Release);
                }
                None => {
                    m.l_prev.store(prev, Relaxed);
                    first = core::ptr::from_ref(m).expose_provenance();
                }
            }
            last = Some(m);
        }
        first
    }
    /// The namespace's last node is now `prev` (0: the namespace is empty).
    pub(super) fn shared_after(&self, prev: usize) {
        if let Some(m) = self.shared.iter().find(|m| m.l_name.load(Relaxed) != 0) {
            m.l_prev.store(prev, Relaxed);
        }
    }
}

/// A namespace for `LM_ID_NEWLM` (under the loader's lock): the lowest id whose namespace is
/// empty (N-5), else a new one linked at the end of the `r_next` chain; `None` when no mapping can
/// be made or every id is taken.
pub(super) fn space_new() -> Option<usize> {
    let made = MADE.load(Relaxed);
    if let Some(k) = (1..=made)
        .find(|&k| space(k).is_some_and(|s| !s.is_audit() && s.head() == 0 && s.root().is_none()))
    {
        return Some(k);
    }
    let k = made.checked_add(1).filter(|&k| k <= usize::from(u16::MAX))?;
    let slot = SPACES.get(made / CHUNK)?;
    if slot.load(Relaxed) == 0 {
        let at = super::table::map_zeroed(CHUNK.saturating_mul(size_of::<Space>()));
        if at == 0 {
            return None;
        }
        slot.store(at, Release);
    }
    MADE.store(k, Release);
    let s = space(k)?;
    let r = &_r_debug.base;
    s.rd.base.r_version.store(VERSION, Relaxed);
    s.rd.base.r_brk.store(r.r_brk.load(Relaxed), Relaxed);
    s.rd.base.r_ldbase.store(r.r_ldbase.load(Relaxed), Relaxed);
    s.rd.base.r_state.store(r.r_state.load(Relaxed), Relaxed);
    let before = if made == 0 { &_r_debug.r_next } else { &space(made)?.rd.r_next };
    before.store(s.addr(), Release);
    Some(k)
}
