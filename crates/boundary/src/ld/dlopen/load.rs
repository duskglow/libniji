//! Dependency-closure loading, relocation passes, IFUNC replay, stack policy, and error formatting.

use super::super::state::bind_now;
use super::super::table::{Gens, INLINE, MemoMap, Table};
use super::super::{
    AUXV_WORDS_MAX, LazyMode, MAP_ANONYMOUS_I32, MAP_PRIVATE_I32, ProcImage, START_N, START_PAGE,
    c_string, env_entries, read_auxv,
};
use super::close::record_binds;
use super::open::{
    Env, Fail, Found, chain_tail, find, link_in_space, local_scope, look_up_origin, make_global,
    pin_and_commit_unique, place_tls, reopen, scope_of, settle, unwind, unwind_reserved,
};
use super::state::{Ctors, start_arg};
use super::tables::{Binds, Uniq, objs_of, syms_of};
use super::dlsym;
use super::{
    CALL, CAP, EDGES_INLINE, Loader, MAP_NORESERVE_I32, NO_MEMORY, OBJ_GENS, Rel, STATE, Scratch,
    ix, ix32, loader, room, with_scratch_mut,
};
use crate::{conv, dlerr, raw};
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use niji_kernel::auxv::Auxv;
use niji_ld::arch::{Arch, Native};
use niji_ld::dlopen::{self as dl, Mode, Refusal};
use niji_ld::reloc::{self, Objects, RelocError, VersionError};
use niji_ld::symbols::{Request, Want};
use niji_ld::tls as ltls;
use niji_ld::{init, map, start};

/// The module IDs whose free bits and table entries are in place.
#[allow(clippy::as_conversions)] // const context: `try_from` is not const; 512 fits
pub(super) const MODS_IN_PLACE: u64 = ltls::MODULES_MAX as u64;

/// [`place_tls`] past the room in place (rare): a larger store of
/// surplus places when it is full, then, for the next new module ID, the word of its free bit and
/// its entry of the module table every new thread copies. `false` when a mapping cannot be made
/// (the store and words grown so far stay, as every table's generations do).
#[cold]
#[inline(never)]
pub(super) fn tls_room_past(l: &Loader, floor: u64) -> bool {
    if l.surplus_is_full() && !l.with_surplus_mut(|s| s.store_mut().grow()) {
        return false;
    }
    let next = l.ids_top(floor).saturating_add(1);
    l.with_ids_mut(|_, more| more.reserve(ltls::ModuleIds::words_for(next))) && super::super::reserve_thread_mods(next)
}

/// [`Loader::grow_to`] past the room the tables have (more than [`CAP`] objects, rare): every
/// table's generations, the lock-held lists, the records' contiguous copies, the readers' table,
/// the `fin` store and the [`Scratch`] (made now the first time), each for `len` objects. `room`
/// moves only when all of them have it.
#[cold]
#[inline(never)]
// TIER(dlopen::ensure_room): cold table-growth path allocating next-generation loader arrays.
pub(super) fn grow_cold(l: &Loader, len: usize, written: usize) -> bool {
    if len > Gens::<CAP, OBJ_GENS>::MOST {
        return false;
    }
    let tables = l.nodes.reserve(len)
        && l.objs.reserve(len, written)
        && l.syms.reserve(len, written)
        && l.readers.reserve(super::super::readers::ENTRY_BYTES, len)
        && l.fin.reserve(len)
        && l.with_global_mut(|g| g.reserve(len))
        && l.with_log_mut(|log| log.reserve(len))
        && l.with_retired_mut(|r| r.reserve(len));
    if !tables {
        return false;
    }
    if l.scratch.get() == 0 {
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
        let Ok(at) = raw::mmap(0, size_of::<Scratch>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0) else { return false };
        l.scratch.set(at);
    }
    if !with_scratch_mut(l, |s| s.is_some_and(|s| s.reserve(len))) {
        return false;
    }
    l.room.set(len);
    true
}

/// Records in [`Loader::libc`] the start object that defines `__niji_thread_walk` at `NIJI_PRIVATE`
/// (the C library, whatever its name), once: only a load into another namespace asks, so
/// a program that never calls `dlmopen` never looks.
#[cold]
#[inline(never)]
pub(super) fn libc_of(l: &Loader) {
    if l.libc.get() != 0 {
        return;
    }
    let req = Request::new(start::private::THREAD_WALK, Want::Version(start::private::NODE));
    let n = START_N.load(Acquire).min(l.n.get());
    l.libc.set(syms_of(&l.syms, n).iter().position(|s| s.lookup(&req).ok().flatten().is_some()).unwrap_or(0));
}

/// The C library's `__niji_thread_walk` (a start object's, at `NIJI_PRIVATE`), looked up once
/// by the first `dlopen` that loads TLS; 0 when no start object has it.
pub(super) fn thread_walk(l: &Loader) -> usize {
    if l.thread_walk.get() == 0 {
        let req = Request::new(start::private::THREAD_WALK, Want::Version(start::private::NODE));
        let n = START_N.load(Acquire).min(l.n.get());
        let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
        l.thread_walk.set(found.and_then(|a| usize::try_from(a).ok()).unwrap_or(0));
    }
    l.thread_walk.get()
}

/// COMPAT-19: whether the start-time `GLIBC_TUNABLES` (the environment and auxiliary vector the
/// process started with, as the search reads them) set `niji.compat.execstack=1`; never in a
/// secure process. Reached only for an object asking for an executable stack.
#[cold]
#[inline(never)]
pub(super) fn exec_stack_accepted(fd: i32) -> bool {
    let (envp, auxv) = (start_arg(2), start_arg(3));
    let mut copy = [0u64; AUXV_WORDS_MAX];
    let words = if auxv == 0 { 0 } else { read_auxv(auxv, &mut copy).unwrap_or(0) };
    let secure = start::secure(&Auxv::from_words(copy.get(..words).unwrap_or(&[])));
    start::ld_env(env_entries(envp)).tunables.is_some_and(|t| niji::config::Tunables::parse(t, secure).exec_stack == Some(true))
        || super::super::exec_stack::listed(super::super::exec_stack::Mapped::Fd(fd), secure)
}

/// D-21.6: whether an object not marked for the shadow stack loads while it is on, in the mode the
/// start's tunables asked for (none: the process turned it on itself; the default rule):
/// refused, loaded, or loaded after the C library's `__niji_shstk_off` turned it off in every thread
/// (`permissive`; without that function, in the calling thread).
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn shstk_unmarked(l: &Loader) -> bool {
    use niji_ld::shstk::{on_dlopen, OnDlopen, ShstkMode};
    let m = niji_ld::shstk::mode_of(super::super::entry::SHSTK_WANTED.load(Relaxed) & !super::super::entry::EXEC_STACK_LISTED).unwrap_or(ShstkMode::Default);
    match on_dlopen(m, false) {
        OnDlopen::Load => true,
        OnDlopen::Refuse => false,
        OnDlopen::Disable => {
            let req = Request::new(start::private::SHSTK_OFF, Want::Version(start::private::NODE));
            let n = START_N.load(Acquire).min(l.n.get());
            let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
            match found.and_then(|a| usize::try_from(a).ok()) {
                Some(f) => {
                    let _ =
                        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                        unsafe { crate::ffi::niji_machine_call3(f, 0, 0, 0) };
                }
                None => {
                    // ARCH(x86_64): arch_prctl(158) ARCH_SHSTK_DISABLE (0x5002) of ARCH_SHSTK_SHSTK (1).
                    let _ = raw::syscall(158, [0x5002, 1, 0, 0, 0, 0]);
                }
            }
            true
        }
    }
}

/// COMPAT-19: call the C library's `__niji_stack_exec` (a start object's, at `NIJI_PRIVATE`) once
/// an object asking for an executable stack is accepted; nothing when no start object has it.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn call_stack_exec(l: &Loader) {
    let req = Request::new(start::private::STACK_EXEC, Want::Version(start::private::NODE));
    let n = START_N.load(Acquire).min(l.n.get());
    let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
    if let Some(f) = found.and_then(|a| usize::try_from(a).ok()) {
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call3(f, 0, 0, 0) };
    }
}

/// COMPAT-19 at start without libniji's C library (`run_init`): the program or a start-up
/// dependency asking for an executable stack was accepted; before any constructor, the later thread
/// stacks of a start object defining `__niji_stack_exec` are made executable (the loader made the
/// main stack executable).
#[cold]
#[inline(never)]
pub(in crate::ld) fn stacks_executable_at_start() {
    CALL.lock();
    STATE.lock();
    if let Some(l) = loader() {
        call_stack_exec(l);
    }
    STATE.unlock();
    CALL.unlock();
}

/// The C library's `__niji_owner_unload` (a start object's, at `NIJI_PRIVATE`; D-27.29),
/// looked up once by the first `dlclose` that unloads an object; 0 when no start object has it.
pub(super) fn owner_unload(l: &Loader) -> usize {
    if l.owner_unload.get() == 0 {
        let req = Request::new(start::private::OWNER_UNLOAD, Want::Version(start::private::NODE));
        let n = START_N.load(Acquire).min(l.n.get());
        let found = l.objs_upto(n).iter().zip(syms_of(&l.syms, n)).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
        l.owner_unload.set(found.and_then(|a| usize::try_from(a).ok()).unwrap_or(0));
    }
    l.owner_unload.get()
}

/// The text of a failed attempt that found `f` for `name`.
fn found_text<'a>(l: &'a Loader, name: &'a [u8], f: Found, out: &'a mut [&'a [u8]; 3]) -> &'a [&'a [u8]] {
    match f {
        Found::Missing => *out = [name, b": ", dl::FILE_MISSING],
        Found::TooLong => *out = [name, b": ", dl::NAME_TOO_LONG],
        Found::Refused(r, span) => {
            let p = l.path_span(span).unwrap_or(name);
            *out = [p, b": ", r.text()];
        }
        Found::Full(t) => *out = [name, b": ", t],
        Found::Loaded(_) | Found::New(_) | Found::NotLoaded => return &[],
    }
    &out[..]
}

/// Pending audit metadata for one Pass 1 or Pass 2 relocation (collected under `STATE`, invoked
/// after releasing `Scratch`, `Unique`, and `STATE`).
#[derive(Clone, Copy)]
struct IfuncAudit {
    ref_obj: usize,
    def_obj: usize,
    def_sym_idx: u32,
    def_sym: niji_ld::elf::Sym,
    name_len: u8,
    name_buf: [u8; 128],
}

impl IfuncAudit {
    fn capture(
        ref_obj: usize,
        def_obj: usize,
        def_sym_idx: u32,
        def_sym: niji_ld::elf::Sym,
        sym_name: &[u8],
    ) -> Self {
        let mut buf = [0u8; 128];
        let n = sym_name.len().min(buf.len());
        if let (Some(dst), Some(src)) = (buf.get_mut(..n), sym_name.get(..n)) {
            dst.copy_from_slice(src);
        }
        Self { ref_obj, def_obj, def_sym_idx, def_sym, name_len: u8::try_from(n).unwrap_or(0), name_buf: buf }
    }

    fn call(&self, val: u64) -> u64 {
        let name = self.name_buf.get(..usize::from(self.name_len)).unwrap_or(&[]);
        super::super::audit::symbind(self.ref_obj, self.def_obj, self.def_sym_idx, &self.def_sym, name, val, 0)
    }
}

/// Buffered Pass 1 relocation binding awaiting `la_symbind64` outside `STATE`.
#[derive(Clone, Copy)]
struct Pass1Bind {
    at: u64,
    delta: u64,
    val: u64,
    width: u8,
    audit: IfuncAudit,
}

/// Pass 1 [`reloc::Image`] wrapper: applies initial relocations without invoking foreign code
/// while `STATE`, `Scratch`, and `Unique` are held, buffering audited bindings for replay outside
/// `STATE`.
struct CollectPass1 {
    inner: ProcImage,
    pending: Option<(u64, IfuncAudit)>,
    binds: Table<Option<Pass1Bind>, 0>,
    oom: bool,
    audit: bool,
}

impl CollectPass1 {
    fn new(lazy: LazyMode, audit: bool) -> Self {
        Self { inner: ProcImage::with_lazy(lazy), pending: None, binds: Table::new(None), oom: false, audit }
    }
}

impl reloc::Image for CollectPass1 {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        reloc::Image::store(&mut self.inner, at, bytes);
        if let Some((val, audit)) = self.pending.take() {
            let width = u8::try_from(bytes.len()).unwrap_or(0);
            let delta = if width == 8 {
                <[u8; 8]>::try_from(bytes).map_or(0, u64::from_le_bytes).wrapping_sub(val)
            } else if width == 4 {
                u64::from(<[u8; 4]>::try_from(bytes).map_or(0, u32::from_le_bytes))
                    .wrapping_sub(val & 0xffff_ffff)
            } else {
                0
            };
            if self.binds.push(Some(Pass1Bind { at, delta, val, width, audit })).is_err() {
                self.oom = true;
            }
        }
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        reloc::Image::load(&mut self.inner, at, out);
    }
    fn copy(&mut self, to: u64, from: u64, len: u64) {
        reloc::Image::copy(&mut self.inner, to, from, len);
    }
    fn call(&mut self, resolver: u64) -> u64 {
        reloc::Image::call(&mut self.inner, resolver)
    }
    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        reloc::Image::protect(&mut self.inner, at, len, prot)
    }
    fn tlsdesc_static(&mut self) -> Option<u64> {
        reloc::Image::tlsdesc_static(&mut self.inner)
    }
    fn tlsdesc_dynamic(&mut self, module: u64, offset: u64) -> Option<[u64; 2]> {
        reloc::Image::tlsdesc_dynamic(&mut self.inner, module, offset)
    }
    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        reloc::Image::lazy_words(&mut self.inner, i)
    }
    fn warn(&mut self, parts: &[&[u8]]) {
        reloc::Image::warn(&mut self.inner, parts);
    }
    fn noted_copy(&mut self, k: usize, to: u64) {
        reloc::Image::noted_copy(&mut self.inner, k, to);
    }
    fn add_bits(&mut self, at: u64, bits: u64, bias: u64, little: bool) {
        reloc::Image::add_bits(&mut self.inner, at, bits, bias, little);
    }
    #[inline]
    fn audit_symbind(&self) -> bool {
        self.audit
    }
    fn symbind(
        &mut self,
        ref_obj: usize,
        def_obj: usize,
        def_sym_idx: u32,
        def_sym: &niji_ld::elf::Sym,
        sym_name: &[u8],
        val: u64,
    ) -> u64 {
        self.pending = Some((val, IfuncAudit::capture(ref_obj, def_obj, def_sym_idx, *def_sym, sym_name)));
        val
    }
}

/// Invoke buffered Pass 1 `la_symbind64` callbacks outside `STATE` (with `base..k` reserved) and
/// patch any redirected relocation slot.
#[cold]
#[inline(never)]
fn apply_pass1_audits(l: &Loader, binds: &Table<Option<Pass1Bind>, 0>) {
    let saved_space = l.space.replace(0);
    STATE.unlock();
    for b in binds.iter().flatten() {
        let new_val = b.audit.call(b.val);
        if new_val != b.val {
            let patched = b.delta.wrapping_add(new_val);
            if b.width == 8 {
                reloc::Image::store(&mut ProcImage::eager(), b.at, &patched.to_le_bytes());
            } else if b.width == 4 {
                let v32 = u32::try_from(patched & 0xffff_ffff).unwrap_or(0);
                reloc::Image::store(&mut ProcImage::eager(), b.at, &v32.to_le_bytes());
            }
        }
    }
    STATE.lock();
    l.space.set(saved_space);
}

/// Guard delivering `LA_ACT_ADD`, per-object `la_objopen` as each DSO is mapped, and
/// `LA_ACT_CONSISTENT` (plus reverse `la_objclose` on error rollback) around `load_set`, releasing
/// `STATE` around activity and rollback callbacks.
struct LoadAudit {
    l: &'static Loader,
    active: bool,
    head: usize,
    opened: Table<u32, 0>,
}

impl LoadAudit {
    #[inline]
    fn begin(l: &'static Loader, noload: bool) -> Self {
        if !super::super::audit::active() || noload {
            return Self { l, active: false, head: 0, opened: Table::new(0) };
        }
        Self::begin_active(l)
    }

    #[cold]
    #[inline(never)]
    fn begin_active(l: &'static Loader) -> Self {
        let space = l.space.get();
        let head = if space == 0 {
            0
        } else {
            super::super::debug::space(usize::from(space))
                .and_then(super::super::debug::Space::root)
                .unwrap_or(0)
        };
        let saved = l.space.replace(0);
        STATE.unlock();
        super::super::audit::activity(head, niji_ld::audit::LA_ACT_ADD);
        STATE.lock();
        l.space.set(saved);
        Self { l, active: true, head, opened: Table::new(0) }
    }

    #[inline]
    fn open_one(&mut self, idx: usize) {
        if super::super::audit::active() {
            self.open_one_active(idx);
        }
    }

    #[cold]
    #[inline(never)]
    fn open_one_active(&mut self, idx: usize) {
        let lmid = i64::from(self.l.space.get());
        super::super::audit::objopen(idx, self.l.node_addr(idx), lmid);
        let _ = self.opened.push(ix32(idx));
    }

    #[inline]
    fn finish(&mut self) {
        if self.active {
            self.finish_active();
        }
        self.opened.clear();
    }

    #[cold]
    #[inline(never)]
    fn finish_active(&mut self) {
        let saved = self.l.space.replace(0);
        STATE.unlock();
        super::super::audit::activity(self.head, niji_ld::audit::LA_ACT_CONSISTENT);
        STATE.lock();
        self.l.space.set(saved);
        self.active = false;
    }

    #[cold]
    #[inline(never)]
    fn drop_active(&mut self) {
        let saved = self.l.space.replace(0);
        STATE.unlock();
        for &j in self.opened.iter().rev() {
            super::super::audit::objclose(ix(j));
        }
        if self.active {
            super::super::audit::activity(self.head, niji_ld::audit::LA_ACT_CONSISTENT);
        }
        STATE.lock();
        self.l.space.set(saved);
    }
}

impl Drop for LoadAudit {
    #[inline]
    fn drop(&mut self) {
        if self.active || !self.opened.is_empty() {
            self.drop_active();
        }
    }
}

/// Reserve `base..k` as in-flight (`loading = true`) before releasing `STATE` for Pass 1 audit
/// callbacks or Pass 2 IFUNC resolvers.
#[allow(clippy::indexing_slicing, reason = "base..k are allocated slots below l.n")]
fn reserve_loading(l: &Loader, base: usize, k: usize, end: usize) {
    l.n.set(end);
    for i in base..k {
        l.nodes[i].loading.set(true);
    }
    l.n_loading.set(l.n_loading.get().saturating_add(k.saturating_sub(base)));
}

#[allow(clippy::indexing_slicing, reason = "base..k are allocated slots below l.n")]
fn clear_loading(l: &Loader, base: usize, k: usize) {
    let mut cleared = 0usize;
    for i in base..k {
        if l.nodes[i].loading.replace(false) {
            cleared = cleared.saturating_add(1);
        }
    }
    l.n_loading.set(l.n_loading.get().saturating_sub(cleared));
}

/// Pass 2 dry-run [`reloc::Image`]: collects each IFUNC `(resolver, store_addr, addend_base,
/// width)` under `STATE` without invoking user code or mutating the image.
struct CollectIfuncs {
    calls: Table<(u64, u64, u64, u8), INLINE>,
    audits: Table<Option<IfuncAudit>, 0>,
    pending: Option<u64>,
    pending_audit: Option<IfuncAudit>,
    has_narrow: bool,
    oom: bool,
    lazy: LazyMode,
    audit: bool,
}

impl CollectIfuncs {
    fn new(lazy: LazyMode) -> Self {
        Self {
            calls: Table::new((0, 0, 0, 0)),
            audits: Table::new(None),
            pending: None,
            pending_audit: None,
            has_narrow: false,
            oom: false,
            lazy,
            audit: super::super::audit::active(),
        }
    }

    fn apply_audit(&self, idx: usize, raw_s: u64) -> u64 {
        self.audits.get(idx).copied().flatten().map_or(raw_s, |a| a.call(raw_s))
    }
}

/// Run collected Pass 2 IFUNC resolvers outside `STATE`, invoking `la_symbind64` when active.
/// Returns `true` on OOM while recording narrow-relocation results.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn run_ifunc_resolvers(collect: &CollectIfuncs, all_vals: &mut Table<u64, INLINE>) -> bool {
    let mut vals_oom = false;
    let record_all = collect.has_narrow;
    for (idx, &(resolver, store_p, zero_val, width)) in collect.calls.iter().enumerate() {
        let raw_s = u64::from_ne_bytes(
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call0(usize::try_from(resolver).unwrap_or(0)) }.to_ne_bytes(),
        );
        let s = collect.apply_audit(idx, raw_s);
        if record_all {
            if all_vals.push(s).is_err() {
                vals_oom = true;
            }
        } else if width == 8 {
            reloc::Image::store(&mut ProcImage::eager(), store_p, &zero_val.wrapping_add(s).to_le_bytes());
        }
    }
    vals_oom
}

impl reloc::Image for CollectIfuncs {
    #[inline]
    fn audit_symbind(&self) -> bool {
        self.audit
    }
    fn symbind(
        &mut self,
        ref_obj: usize,
        def_obj: usize,
        def_sym_idx: u32,
        def_sym: &niji_ld::elf::Sym,
        sym_name: &[u8],
        val: u64,
    ) -> u64 {
        self.pending_audit = Some(IfuncAudit::capture(ref_obj, def_obj, def_sym_idx, *def_sym, sym_name));
        val
    }
    fn store(&mut self, at: u64, bytes: &[u8]) {
        let Some(resolver) = self.pending.take() else { return };
        let aud = self.pending_audit.take();
        let w = u8::try_from(bytes.len()).unwrap_or(0);
        let base = if w == 8 {
            <[u8; 8]>::try_from(bytes).map_or(0, u64::from_le_bytes)
        } else {
            self.has_narrow = true;
            0
        };
        if self.calls.push((resolver, at, base, w)).is_err() {
            self.oom = true;
        }
        if self.audit && self.audits.push(aud).is_err() {
            self.oom = true;
        }
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        reloc::Image::load(&mut ProcImage::eager(), at, out);
    }
    fn copy(&mut self, _to: u64, _from: u64, _len: u64) {}
    fn call(&mut self, resolver: u64) -> u64 {
        self.pending = Some(resolver);
        0
    }
    fn protect(&mut self, _at: u64, _len: u64, _prot: i32) -> Result<(), ()> {
        Ok(())
    }
    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        reloc::Image::lazy_words(&mut ProcImage::with_lazy(self.lazy), i)
    }
}

/// Pass 2 replay [`reloc::Image`] for rare non-8-byte IFUNC relocations: feeds pre-computed
/// resolver results without running user code under `STATE`.
struct ReplayIfuncs<'a> {
    vals: &'a [u64],
    cursor: usize,
    lazy: LazyMode,
}

impl reloc::Image for ReplayIfuncs<'_> {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        reloc::Image::store(&mut ProcImage::eager(), at, bytes);
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        reloc::Image::load(&mut ProcImage::eager(), at, out);
    }
    fn copy(&mut self, _to: u64, _from: u64, _len: u64) {}
    fn call(&mut self, _resolver: u64) -> u64 {
        let v = self.vals.get(self.cursor).copied().unwrap_or(0);
        self.cursor = self.cursor.saturating_add(1);
        v
    }
    fn protect(&mut self, _at: u64, _len: u64, _prot: i32) -> Result<(), ()> {
        Ok(())
    }
    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        reloc::Image::lazy_words(&mut ProcImage::with_lazy(self.lazy), i)
    }
}

/// Load `given` and the objects it needs as one new set, or re-open it (module documentation).
// Indices below CAP are checked before each store; the per-object tables hold `k - base` entries.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::too_many_lines)]
pub(super) fn load_set(l: &'static Loader, given: &[u8], m: Mode, caller: usize) -> Result<(usize, Ctors), Fail> {
    let page = START_PAGE.load(Relaxed);
    let mut audit_guard = LoadAudit::begin(l, m.noload);
    let mut base = l.n.get();
    let (names_top, deps_top) = (l.names.top(), l.deps.top());
    let unique_mark = l.unique_len();
    let unique_tag = l.next_unique_tag();
    let who = dlsym::caller_index(l, caller);
    let env = Env::read();
    // The program's `$ORIGIN` for its own `$ORIGIN` name or an LD_LIBRARY_PATH token (its lists'
    // tokens looked it up when the loader was made).
    let token = |s: Option<&[u8]>| s.is_some_and(|s| s.contains(&b'$'));
    if !l.origin_tried.get() && ((who == 0 && token(Some(given))) || token(env.library_path)) {
        look_up_origin(l);
    }
    let chain = [scope_of(l, who), scope_of(l, 0)];
    let chain = if who == 0 { &chain[..1] } else { &chain[..] };
    let root = find(l, given, who, chain, &env, base, m.noload, page);
    let mut k = base;
    match root {
        Found::Loaded(i) => {
            reopen(l, i, m);
            audit_guard.finish();
            return Ok((l.node_addr(i), Ctors::none()));
        }
        Found::NotLoaded => return Ok((0, Ctors::none())),
        Found::New(idx) => {
            audit_guard.open_one(idx);
            k += 1;
        }
        f => {
            let t = fail_text(l, given, f, who);
            unwind(l, base, base, names_top, deps_top, unique_mark);
            return Err(t);
        }
    }
    // Breadth-first over the new objects' DT_NEEDED (each the requester of its own).
    // Indices relative to `base`.
    let mut edges: Table<(Rel, Rel), EDGES_INLINE> = Table::new((Rel(0), Rel(0)));
    let mut q = base;
    while q < k {
        let o = l.objs_upto(k)[q];
        // Room for every entry first: one list is one span (the arena grows; only memory bounds it).
        let Some(dep_start) = l.deps.open(o.dynm.needed().count()) else {
            let t = fail_parts(&[given, NO_MEMORY]);
            unwind(l, base, k, names_top, deps_top, unique_mark);
            return Err(t);
        };
        for needed in o.dynm.needed() {
            let Ok(needed) = needed else {
                let t = fail_parts(&[l_path_static(l, q), b": ", Refusal::Malformed.text()]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            };
            let chain = [scope_of(l, q), scope_of(l, 0)];
            let f = if needed == Native::INTERP.as_bytes() {
                l.by_soname(needed, k).map_or_else(|| find(l, needed, q, &chain, &env, k, false, page), Found::Loaded)
            } else {
                find(l, needed, q, &chain, &env, k, false, page)
            };
            let j = match f {
                Found::Loaded(j) => j,
                Found::New(j) => {
                    audit_guard.open_one(j);
                    k += 1;
                    j
                }
                Found::Missing => {
                    let t = fail_parts(&[needed, b": ", dl::FILE_MISSING]);
                    unwind(l, base, k, names_top, deps_top, unique_mark);
                    return Err(t);
                }
                f => {
                    let t = fail_text(l, needed, f, who);
                    unwind(l, base, k, names_top, deps_top, unique_mark);
                    return Err(t);
                }
            };
            let edge_full = j >= base && edges.push((Rel(ix32(q - base)), Rel(ix32(j - base)))).is_err();
            // The push stays in the room `open` found (one entry per `DT_NEEDED` entry at most).
            if edge_full || !l.deps.push(ix32(j)) {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            }
        }
        l.nodes[q].deps.set((u32::try_from(dep_start).unwrap_or(0), u32::try_from(l.deps.top() - dep_start).unwrap_or(0)));
        q += 1;
    }
    // The whole set is known: when freed slots below the top can hold it, it goes to the first run
    // that does (a process that closes objects out of order keeps its tables at what it holds).
    if !super::super::audit::active()
        && l.holes.get() >= k - base
        && let Some(h) = settle(l, base, k)
    {
        (base, k) = (h, h + (k - base));
    }
    // Every loaded object and the set: `end` is `k` unless the set went below the top.
    let end = k.max(l.n.get());
    // The set's per-object tables, sized now, while the attempt can still be unwound: from here on
    // only a relocation, version or TLS failure can stop it.
    let Some(mut set_tables) = SetTables::new(base, k - base, end) else {
        let t = fail_parts(&[given, NO_MEMORY]);
        unwind(l, base, k, names_top, deps_top, unique_mark);
        return Err(t);
    };
    // Versions, then pass 1 over the whole set: no foreign code yet.
    // The new set's requirements only (D-27.113): every other object's were checked when it was loaded.
    if let Err(e) = reloc::check_versions_of(l.objs_upto(end), base..k, |j| !l.gone(j) && !l.loading(j)) {
        let t = version_text(l, end, e);
        unwind(l, base, k, names_top, deps_top, unique_mark);
        return Err(t);
    }
    // Static TLS places before relocation (its TPOFF / DTPMOD values need them, DL-16d).
    let mut new_tls = super::super::NewTls::none();
    if let Err(t) = place_tls(l, base, k, &mut new_tls) {
        unwind(l, base, k, names_top, deps_top, unique_mark);
        return Err(t);
    }
    for i in base..k {
        l.nodes[i].root.set(ix32(base));
    }
    let lazy_mode = if m.lazy && !m.deepbind && !bind_now() { LazyMode::Dlopen } else { LazyMode::Eager };
    // Pass 1 in its own scope so every `Scratch`, `objs`, `syms`, and `unique` borrow ends before
    // releasing `STATE` for audited Pass 1 bindings or Pass 2 IFUNC resolvers.
    let mut local_saved: Table<u32, INLINE> = Table::new(0);
    let mut scope_saved: Table<usize, INLINE> = Table::new(0);
    let (has_deferred, pass1_binds) = with_scratch_mut(l, |s| -> Result<(bool, Table<Option<Pass1Bind>, 0>), Fail> {
        let (s_local, s_scope, s_seen) = match s {
            Some(s) => (Some(&mut s.local), Some(&mut s.scope), Some(&mut s.seen)),
            None => (None, None, None),
        };
        let (mut local0, mut scope0, mut seen0) = ([0u32; CAP], [0usize; CAP], [false; CAP]);
        let local = room(&mut local0, s_local, end, 0);
        let llen = local_scope(l, base, local);
        // The new set's scope (plan §2): the global scope, then the root's local scope; with
        // `RTLD_DEEPBIND` the local scope first. Each object once.
        let scope = room(&mut scope0, s_scope, end, 0);
        let mut sn = 0usize;
        let seen = room(&mut seen0, s_seen, end, false);
        let cur_space = l.space.get();
        if cur_space == 0 {
            let global = l.global().iter().copied();
            let local_it = local[..llen].iter().map(|&i| ix(i));
            let mut push = |i: usize| {
                if i < seen.len() && !seen[i] && sn < scope.len() {
                    seen[i] = true;
                    scope[sn] = i;
                    sn += 1;
                }
            };
            if m.deepbind {
                local_it.chain(global).for_each(&mut push);
            } else {
                global.chain(local_it).for_each(&mut push);
            }
        } else {
            // Another namespace: the first set into an empty one is its global scope (N-2).
            if let Some(s) = super::super::debug::space(usize::from(cur_space)).filter(|s| s.head() == 0 && s.root().is_none()) {
                s.set_root(Some(base));
            }
            match space_scope(l, &local[..llen], m.deepbind, scope, seen) {
                Some(n) => sn = n,
                None => {
                    let t = fail_parts(&[given, NO_MEMORY]);
                    unwind(l, base, k, names_top, deps_top, unique_mark);
                    return Err(t);
                }
            }
        }
        let start = l.start_global();
        let (objs, syms) = (objs_of(&l.objs, end), syms_of(&l.syms, end));
        let set = Objects { objs, syms, global: &scope[..sn] };
        let SetTables { binds, deferred, .. } = &mut set_tables;
        // One memo room for pass 1, mapped only if an object uses it.
        let mut room_memo = MemoMap::default();
        let mut memo = reloc::SymbolMemo::new(&mut room_memo);
        let mut img = CollectPass1::new(lazy_mode, super::super::audit::active());
        let pass1 = l.with_unique_mut(|table| {
            let mut unique = Uniq { table, syms, start, binds: Some(binds), space: cur_space, nodes: &l.nodes, tag: unique_tag };
            for i in (base..k).rev() {
                match reloc::relocate_first::<Native, _>(&set, i, &mut img, page, &mut unique, &mut memo) {
                    Ok(d) => deferred[i - base] = d,
                    Err(e) => return Err((i, e)),
                }
            }
            Ok(())
        });
        if let Err((i, e)) = pass1 {
            let t = reloc_text(l, i, e);
            unwind(l, base, k, names_top, deps_top, unique_mark);
            return Err(t);
        }
        if img.oom {
            let t = fail_parts(&[given, NO_MEMORY]);
            unwind(l, base, k, names_top, deps_top, unique_mark);
            return Err(t);
        }
        let any_deferred = (0..(k - base)).any(|j| deferred[j]);
        if m.global {
            if local_saved.reserve(llen).is_err() {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            }
            local_saved[..llen].copy_from_slice(&local[..llen]);
        }
        if any_deferred {
            if scope_saved.reserve(sn).is_err() {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind(l, base, k, names_top, deps_top, unique_mark);
                return Err(t);
            }
            scope_saved[..sn].copy_from_slice(&scope[..sn]);
        }
        Ok((any_deferred, img.binds))
    })?;
    // Record Pass 1 bindings before Pass 2 / audit callbacks so any re-entrant `dlclose` keeps
    // every definer bound by `base..k` alive.
    record_binds(l, base, k, end, &set_tables.binds);
    // Reserve `base..k` (`loading = true`) before releasing `STATE` for Pass 1 audit callbacks or
    // Pass 2 IFUNC resolvers so re-entrant calls cannot alias borrows or overwrite slots.
    let reserved = has_deferred || !pass1_binds.is_empty();
    let seq_before = l.publish_seq.get();
    if reserved {
        reserve_loading(l, base, k, end);
    }
    if !pass1_binds.is_empty() {
        apply_pass1_audits(l, &pass1_binds);
    }
    if has_deferred {
        let saved_space = l.space.get();
        let mut active_scope: Table<usize, INLINE> = Table::new(0);
        if active_scope.reserve(scope_saved.len()).is_err() {
            let t = fail_parts(&[given, NO_MEMORY]);
            unwind_reserved(l, base, k, unique_tag);
            return Err(t);
        }
        let mut room_memo = MemoMap::default();
        let mut memo = reloc::SymbolMemo::new(&mut room_memo);
        for i in (base..k).rev().filter(|&i| set_tables.deferred[i - base]) {
            let mut asn = 0usize;
            for &o in scope_saved.iter() {
                if !l.gone(o) {
                    active_scope[asn] = o;
                    asn += 1;
                }
            }
            let cur_n = l.n.get();
            let mut collect = CollectIfuncs::new(lazy_mode);
            l.space.set(saved_space);
            let dry = {
                let start = l.start_global();
                let (objs, syms) = (objs_of(&l.objs, cur_n), syms_of(&l.syms, cur_n));
                let set = Objects { objs, syms, global: &active_scope[..asn] };
                l.with_unique_mut(|table| {
                    let mut unique = Uniq { table, syms, start, binds: None, space: saved_space, nodes: &l.nodes, tag: unique_tag };
                    reloc::relocate_deferred::<Native, _>(&set, i, &mut collect, &mut unique, &mut memo)
                })
            };
            if let Err(e) = dry {
                let t = reloc_text(l, i, e);
                unwind_reserved(l, base, k, unique_tag);
                return Err(t);
            }
            if collect.oom {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind_reserved(l, base, k, unique_tag);
                return Err(t);
            }
            // All loader borrows ended; clear transient load state and unlock `STATE` before
            // invoking user IFUNC resolvers.
            l.space.set(0);
            STATE.unlock();
            let mut all_vals: Table<u64, INLINE> = Table::new(0);
            let record_all = collect.has_narrow;
            let vals_oom = run_ifunc_resolvers(&collect, &mut all_vals);
            STATE.lock();
            l.space.set(saved_space);
            if vals_oom {
                let t = fail_parts(&[given, NO_MEMORY]);
                unwind_reserved(l, base, k, unique_tag);
                return Err(t);
            }
            if record_all {
                let mut asn = 0usize;
                for &o in scope_saved.iter() {
                    if !l.gone(o) {
                        active_scope[asn] = o;
                        asn += 1;
                    }
                }
                let cur_n = l.n.get();
                let mut replay = ReplayIfuncs { vals: &all_vals, cursor: 0, lazy: lazy_mode };
                let rep = {
                    let start = l.start_global();
                    let (objs, syms) = (objs_of(&l.objs, cur_n), syms_of(&l.syms, cur_n));
                    let set = Objects { objs, syms, global: &active_scope[..asn] };
                    l.with_unique_mut(|table| {
                        let mut unique = Uniq { table, syms, start, binds: None, space: saved_space, nodes: &l.nodes, tag: unique_tag };
                        reloc::relocate_deferred::<Native, _>(&set, i, &mut replay, &mut unique, &mut memo)
                    })
                };
                if let Err(e) = rep {
                    let t = reloc_text(l, i, e);
                    unwind_reserved(l, base, k, unique_tag);
                    return Err(t);
                }
            }
        }
        l.space.set(saved_space);
    }
    // Re-fetch `objs` at current `n`: a nested `dlopen` may have grown `wide`, and a nested
    // `dlclose` may have reclaimed freed tail slots above `k` (never resurrect `l.n..end`).
    let cur_n = l.n.get().max(k);
    {
        let objs = objs_of(&l.objs, cur_n);
        // Each new dynamic array's address entries as run-time addresses, before any reader or
        // constructor sees the object.
        for o in &objs[base..k] {
            reloc::publish_dynamic(o, &mut ProcImage::eager());
        }
        if let Err(i) = reloc::protect_relro(&objs[base..k], &mut ProcImage::eager(), page) {
            let t = fail_parts(&[l_path_static(l, base + i), b": cannot apply additional memory protection after relocation"]);
            if reserved {
                unwind_reserved(l, base, k, unique_tag);
            } else {
                unwind(l, base, k, names_top, deps_top, unique_mark);
            }
            return Err(t);
        }
    }
    // Every thread gets the new modules' blocks, and later threads the table, before any code
    // can reach them (DL-16d; nothing below fails).
    if !new_tls.mods.is_empty() {
        super::super::publish_tls(l.thread_walk.get(), &mut new_tls);
    }
    // Publication, after pass 2 and before the constructors (plan §4): one Release store links the
    // whole new set into the chain, one makes it visible to the readers (`dl_iterate_phdr`,
    // `_dl_find_object`) with `dlpi_adds`. The debugger rendezvous announces it around the change.
    if l.publish_seq.get() != seq_before {
        l.reordered.set(true);
        super::super::readers::reorder();
    }
    if reserved {
        clear_loading(l, base, k);
    }
    super::super::debug::change(niji_ld::debug::State::Add);
    for i in base..k {
        let next = if i + 1 < k { l.node_addr(i + 1) } else { 0 };
        l.nodes[i].l_next.store(next, Relaxed);
    }
    if l.space.get() == 0 {
        // The chain's tail, after which the set goes (the chain is in load order, probe P-12): the
        // last object of the base namespace below the set that is not unloaded (the program at
        // least), or, once a set went below the top or a nested load published, the chain's last node.
        let tail = if l.reordered.get() {
            chain_tail(l)
        } else {
            (0..base).rev().find(|&i| !l.nodes[i].gone.get() && !l.nodes[i].loading.get() && l.nodes[i].ns.get() == 0).unwrap_or(0)
        };
        l.n.set(cur_n);
        let first = l.node_addr(base);
        l.nodes[base].l_prev.store(l.node_addr(tail), Relaxed);
        l.nodes[tail].l_next.store(first, Release);
    } else {
        l.n.set(cur_n);
        link_in_space(l, base, k);
    }
    l.publish_seq.set(l.publish_seq.get().wrapping_add(1));
    super::super::readers::publish(base, k);
    super::super::debug::change(niji_ld::debug::State::Consistent);
    let (opens, pin) = dl::reopen(l.nodes[base].opens.get());
    l.nodes[base].opens.set(opens);
    if pin || m.nodelete {
        l.nodes[base].nodelete.set(true);
    }
    pin_and_commit_unique(l, unique_tag);
    if m.global {
        make_global(l, &local_saved);
    }
    // Constructors of the new set, dependencies first (D-27.19).
    let SetTables { order, work, ctors, .. } = &mut set_tables;
    let len = init::init_order(k - base, &edges, order, work).unwrap_or(0);
    for &j in &order[..len] {
        let i = base + j;
        let o = l.objs_upto(cur_n)[i];
        let h = init::checked_hooks(&o.dynm, o.bias, false).unwrap_or_default();
        l.nodes[i].fini.set([h.fini_array.addr, h.fini_array.len, h.fini]);
        // Never fails: `SetTables::new` gave the table room for every new object.
        let _ = ctors.calls.push((h.init, h.init_array.addr, h.init_array.len));
        let n = l.n_log.load(Relaxed);
        // Never short: `grow_to` gave the log room for every object.
        l.with_log_mut(|log| {
            if let Some(slot) = log.get_mut(n) {
                *slot = ix32(i);
                l.n_log.store(n + 1, Release);
            }
        });
    }
    audit_guard.finish();
    Ok((l.node_addr(base), set_tables.ctors))
}

/// The scope of a new set loaded into another namespace (`load_set`'s for the base one):
/// the namespace's global scope, then the root's local scope `local` (`RTLD_DEEPBIND`: the other
/// way round), each object once. `None` when the namespace's scope does not fit the buffers.
#[cold]
#[inline(never)]
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // `sn` stays below `scope.len()`
fn space_scope(l: &Loader, local: &[u32], deepbind: bool, scope: &mut [usize], seen: &mut [bool]) -> Option<usize> {
    let (mut g0, mut gl0) = ([0usize; CAP], [0u32; CAP]);
    let gn = l.global_of(l.space.get(), &mut g0, &mut gl0)?;
    let mut sn = 0usize;
    let mut push = |i: usize| {
        if i < seen.len() && !seen[i] && sn < scope.len() {
            seen[i] = true;
            scope[sn] = i;
            sn += 1;
        }
    };
    let global = g0[..gn].iter().copied();
    let local_it = local.iter().map(|&i| ix(i));
    if deepbind {
        local_it.chain(global).for_each(&mut push);
    } else {
        global.chain(local_it).for_each(&mut push);
    }
    Some(sn)
}

/// One `dlopen`'s tables with an entry per new object (index - `base`), all sized before the set
/// is relocated: the bindings its relocations make, its pass-2 marks, its init walk and its
/// constructors (filled in init order).
struct SetTables {
    binds: Binds,
    deferred: Table<bool, INLINE>,
    order: Table<usize, INLINE>,
    work: Table<init::Walk, INLINE>,
    ctors: Ctors,
}

impl SetTables {
    /// The tables for `n` new objects from index `base`; `None` when one cannot grow to `n`.
    fn new(base: usize, n: usize, end: usize) -> Option<Self> {
        // A bit per object up to `end` (every loaded object and the set), whole words (`CAP` bits
        // within `CAP` objects).
        let width = base.checked_add(n)?.max(end).max(CAP).div_ceil(64);
        let mut s = SetTables { binds: Binds { base, width, bits: Table::new(0) }, deferred: Table::new(false), order: Table::new(0), work: Table::new(init::Walk::default()), ctors: Ctors::none() };
        s.binds.bits.reserve(n.checked_mul(width)?).ok()?;
        s.deferred.reserve(n).ok()?;
        s.order.reserve(n).ok()?;
        s.work.reserve(n).ok()?;
        s.ctors.calls.reserve(n).ok()?;
        s.ctors.calls.clear();
        Some(s)
    }
}

/// Set the calling thread's dlerror text to `parts` (copied at once into its record).
pub(super) fn fail_parts(parts: &[&[u8]]) -> Fail {
    dlerr::set(parts);
    Fail
}

/// The path of object `i` (its name when it has none) as a `'static` slice.
pub(super) fn l_path_static(l: &Loader, i: usize) -> &'static [u8] {
    let p = l.path(i);
    let p = if p.is_empty() { l.objs_upto(l.n.get().max(i.saturating_add(1))).get(i).map_or(&b"?"[..], |o| o.name) } else { p };
    // UNSAFE(slice): bytes in the loader's mapping or an object's image, both kept for the process.
    #[allow(unsafe_code)]
    // SAFETY: the slice is copied into the dlerror record (`fail_parts`) before any arena rewind.
    unsafe {
        conv::bytes_at(p.as_ptr().expose_provenance(), p.len())
    }
}

fn fail_text(l: &Loader, name: &[u8], f: Found, who: usize) -> Fail {
    if let Found::Refused(Refusal::ExecutableStack, span) = f {
        // COMPAT-19: the object, the `dlopen` caller and the ways in.
        let p = l.path_span(span).unwrap_or(name);
        // The program's own entry has an empty path: name it by `argv[0]`.
        let from = l_path_static(l, who);
        let argv0 = || Some(start_arg(1)).filter(|&v| v != 0).and_then(|v| usize::try_from(super::super::stack_word(v)).ok()).filter(|&a| a != 0).map_or(&b"the program"[..], c_string);
        let from = if from.is_empty() { argv0() } else { from };
        return fail_parts(&[p, b": ", Refusal::ExecutableStack.text(), b" (dlopen called from ", from, b"); ", dl::EXEC_STACK_WAYS]);
    }
    let mut out: [&[u8]; 3] = [b"", b"", b""];
    let parts = found_text(l, name, f, &mut out);
    fail_parts(parts)
}

fn version_text(l: &Loader, k: usize, e: VersionError<'_>) -> Fail {
    fn by_file<'a>(l: &'a Loader, k: usize, file: &'a [u8]) -> &'a [u8] {
        match l.objs_upto(k).iter().enumerate().position(|(j, o)| !l.gone(j) && (o.soname == Some(file) || o.name == file)) {
            Some(j) if !l.path(j).is_empty() => l.path(j),
            _ => file,
        }
    }
    match e {
        VersionError::NoVersions { by, file, version } | VersionError::Missing { by, file, version } => {
            fail_parts(&[by_file(l, k, file), b": version `", version, b"' not found (required by ", l_path_static(l, by), b")"])
        }
        VersionError::Elf(by, _) => fail_parts(&[l_path_static(l, by), b": ", Refusal::Malformed.text()]),
    }
}

fn reloc_text(l: &Loader, i: usize, e: RelocError<'_>) -> Fail {
    let who = l_path_static(l, i);
    match e {
        RelocError::Undefined(sym) => fail_parts(&[who, b": undefined symbol: ", sym]),
        RelocError::IndirectExternAccess(sym) => {
            let msg = e.message();
            fail_parts(&[who, b": ", msg, sym])
        }
        e => {
            let msg = e.message();
            fail_parts(&[who, b": ", msg.strip_suffix(b"\n").unwrap_or(msg)])
        }
    }
}
