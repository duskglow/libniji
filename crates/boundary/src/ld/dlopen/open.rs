//! Library search, candidate mapping, `dlopen` entry dispatch, rollback, and TLS placement.

use super::super::{
    AT_FDCWD, AUXV_WORDS_MAX, START_ORIGIN, START_PAGE, START_RUN_PATH, SysMapper, c_string,
    dyn_string, ld_entries, read_auxv, read_cache, report_nonshared,
};
use super::close::reclaim;
use super::load::{
    MODS_IN_PLACE, call_stack_exec, exec_stack_accepted, fail_parts, l_path_static, libc_of,
    load_set, shstk_unmarked, thread_walk, tls_room_past,
};
use super::state::{Ctors, describe, start_arg};
use super::tables::syms_of;
use super::dlsym;
use super::{
    CAP, DT_RPATH, DT_RUNPATH, DT_SONAME, Loader, NO_MEMORY, NO_ROOM, Node, S_IFDIR, S_IFMT,
    S_IFREG, STATE, ix, ix32, loader, room, with_scratch_mut,
};
use crate::{conv, dlerr, raw};
use core::ffi::c_void;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use niji_kernel::auxv::Auxv;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY};
use niji_ld::arch::{Arch, Native};
use niji_ld::cache::Cache;
use niji_ld::dlopen::{self as dl, Mode, Refusal};
use niji_ld::elf::{dt, pt};
use niji_ld::search::{self, Ctx, PathBuf, PlatformRef, Scope, Via};
use niji_ld::tls::{self as ltls, Module, Placed};
use niji_ld::reloc::Obj;
use niji_ld::symbols::Object;
use niji_ld::{init, map, start};

/// A failed call whose dlerror text is set (always before the attempt is unwound: the text's parts
/// may lie in the attempt's mappings and arena spans).
pub(super) struct Fail;

/// What the search for one name found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Found {
    /// Not found.
    Missing,
    /// Under `RTLD_NOLOAD`: a file that is not loaded and has no header fault (NULL with no text).
    NotLoaded,
    /// From [`find`]: not found, reported as too long because the name or path exceeds the limits
    /// ([`dl::miss_too_long`], D-27.119). From [`candidate`]: this candidate's open was refused as
    /// too long, so [`find`] passes it over and keeps searching.
    TooLong,
    /// An object already in the loader (or earlier in this attempt).
    Loaded(usize),
    /// A new object, now at index `k` of the attempt.
    New(usize),
    /// A candidate refused: the reason and the path it was found at (a span of the path arena).
    Refused(Refusal, (u32, u32)),
    /// Out of room (objects, paths or dependency entries) or a mapping failure: libniji's own text.
    Full(&'static [u8]),
}

/// The search context of one call: the start's environment, auxiliary vector and the cache.
pub(super) struct Env {
    pub(super) secure: bool,
    pub(super) library_path: Option<&'static [u8]>,
    pub(super) origin_path: Option<&'static [u8]>,
    pub(super) features: niji_rt::cpu::Features,
    pub(super) cache: Option<(&'static [u8], Cache<'static>)>,
    /// The `LD_DEBUG=libs` writer, when asked for ([`super::super::io::libs_log`]).
    pub(super) libs_log: Option<niji_ld::search::LibsLog>,
}

impl Env {
    pub(super) fn read() -> Env {
        Env::read_with(true)
    }

    /// The environment without the cache (a caller that lists directories, never opens a name).
    pub(super) fn read_paths() -> Env {
        Env::read_with(false)
    }

    fn read_with(with_cache: bool) -> Env {
        let (envp, auxv) = (start_arg(2), start_arg(3));
        let mut copy = [0u64; AUXV_WORDS_MAX];
        let words = if auxv == 0 { 0 } else { read_auxv(auxv, &mut copy).unwrap_or(0) };
        let aux = Auxv::from_words(copy.get(..words).unwrap_or(&[]));
        let secure = start::secure(&aux);
        // Only the `LD_` entries: the settings read here (`LD_LIBRARY_PATH`, `LD_ORIGIN_PATH`, `LD_DEBUG`) are
        // among them, and the others are never measured.
        let ld = start::ld_env(ld_entries(envp));
        let features = Native::features(&aux, &crate::sys::CSys);
        // `ld.so --library-path` replaces LD_LIBRARY_PATH and `--inhibit-cache` the cache, as at start.
        // (`read_cache` reads none after `--inhibit-cache`.)
        let (option_path, _) = super::super::state::program_options();
        let cache = if with_cache { read_cache() } else { None };
        Env {
            secure,
            library_path: option_path.or(ld.library_path).filter(|p| !p.is_empty()),
            origin_path: ld.origin_path,
            features,
            cache,
            libs_log: super::super::io::libs_log(secure, ld.debug),
        }
    }

    pub(super) fn ctx(&self) -> Ctx<'_> {
        Ctx {
            secure: self.secure,
            library_path: if self.secure { None } else { self.library_path.filter(|p| !p.is_empty()) },
            origin_path: if self.secure { None } else { self.origin_path },
            platform: PlatformRef::Of(&self.features, super::super::state::intel),
            hwcaps: super::super::state::program_hwcaps().unwrap_or_else(|| Native::hwcaps(&self.features)),
            cache: self.cache.as_ref().map(|(_, c)| c).into(),
            libs_log: self.libs_log,
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        if let Some((f, _)) = self.cache {
            let _ = raw::munmap(f.as_ptr().expose_provenance(), f.len());
        }
    }
}

/// The search scope of object `i`: its `DT_RPATH`, `DT_RUNPATH` and `$ORIGIN` (the directory of
/// the path it was opened by; unknown for a start-time object without one).
pub(super) fn scope_of(l: &Loader, i: usize) -> Scope<'static> {
    let Some(o) = l.objs_upto(l.n.get().max(i.saturating_add(1))).get(i).copied() else { return Scope::default() };
    let origin = if i == 0 {
        // The program's has no path of its own ([`look_up_origin`]).
        Some(l.origin_bytes()).filter(|d| !d.is_empty())
    } else {
        let path = l.path(i);
        path.iter().rposition(|&b| b == b'/').and_then(|p| path.get(..p.max(1)))
    };
    // UNSAFE(slice): a span of the loader's path arena, which rewinds only past freed objects, or
    // the program's published origin.
    #[allow(unsafe_code)]
    // SAFETY: the bytes stay in the loader's mapping for the process's lifetime and a written span
    // is never rewritten while it is in use: a failed attempt rewinds only past its own spans, and
    // `reclaim` only past the spans of objects already unmapped; the origin is written once.
    let origin: Option<&'static [u8]> = origin.map(|s| unsafe { conv::bytes_at(s.as_ptr().expose_provenance(), s.len()) });
    // The path `ld.so --inhibit-rpath` matches: the one the object was loaded by (the program's: empty).
    let loaded: &[u8] = if i == 0 { b"" } else { l.path(i) };
    let list = |tag| super::super::image::search_list(&o.dynm, tag, loaded);
    Scope { rpath: list(DT_RPATH), runpath: list(DT_RUNPATH), origin }
}

/// Whether a search can expand the program's `$ORIGIN`: a token in its `DT_RPATH` or `DT_RUNPATH`.
pub(super) fn origin_listed(l: &Loader) -> bool {
    let Some(o) = l.objs_upto(l.n.get()).first() else { return false };
    [DT_RPATH, DT_RUNPATH].into_iter().any(|t| dyn_string(&o.dynm, t).is_some_and(|s| s.contains(&b'$')))
}

/// Look up the program's `$ORIGIN` once: the start's when it looked it up, else by
/// the start's rule now ([`super::super::link::program_origin`]), so `dlopen`, `RTLD_DI_SERINFO` and
/// `RTLD_DI_ORIGIN` expand it as the start did. Cold: only for a search that can expand it.
#[cold]
#[inline(never)]
pub(super) fn look_up_origin(l: &Loader) {
    if l.origin_tried.get() {
        return;
    }
    l.origin_tried.set(true);
    let mut out = PathBuf::default();
    let len = START_ORIGIN[1].load(Acquire);
    if len != 0 {
        // UNSAFE(slice): the start's copy of the program's origin in its path store.
        #[allow(unsafe_code)]
        // SAFETY: the start kept the bytes in its path store, never released or rewritten, and
        // published their length (Release) after writing them.
        let kept = unsafe { conv::bytes_at(START_ORIGIN[0].load(Relaxed), len) };
        if !out.push(kept) {
            return;
        }
    } else if !super::super::link::program_origin(START_RUN_PATH.load(Relaxed), &mut out) {
        return;
    }
    l.set_origin(out.as_bytes());
}

/// [`candidate`] under `RTLD_NOLOAD`, given the file's [`dl::noload_fault`]: the file dropped, then
/// "not loaded" (NULL, no text), passed over in a search, or refused with its text.
fn noload_answer(l: &Loader, fault: Option<Refusal>, shown: &[u8], searched: bool, drop_file: impl FnOnce()) -> Option<Found> {
    drop_file();
    match fault {
        None => Some(Found::NotLoaded),
        Some(r) if r.skipped(searched) => None,
        Some(r) => Some(l.keep(shown).map_or(Found::Full(NO_ROOM), |s| Found::Refused(r, s))),
    }
}

/// Temporarily clear `l.space`, mark `*released`, and run `f` with `STATE` unlocked.
pub(super) fn without_state<R>(l: &Loader, released: &mut bool, f: impl FnOnce() -> R) -> R {
    let saved = l.space.replace(0);
    *released = true;
    STATE.unlock();
    let r = f();
    STATE.lock();
    l.space.set(saved);
    r
}

/// Context passed into [`find`] and [`candidate`] for one search step of `load_set`.
pub(super) struct FindCtx<'a> {
    pub(super) env: &'a Env,
    pub(super) own: &'a [usize],
    pub(super) k: usize,
    pub(super) noload: bool,
    pub(super) reserve: bool,
    pub(super) page: u64,
}

/// Mapped-file metadata passed to [`init_new_node`].
struct MappedMeta {
    span: (u32, u32),
    id: (u64, u64),
    file: (usize, usize),
}

/// Populate node `k`, stage its reader entry, and reserve it as `loading` when `reserve` is set.
#[allow(clippy::indexing_slicing, reason = "k is grown before init_new_node is called")]
fn init_new_node(
    l: &'static Loader,
    k: usize,
    o: &Obj<'static>,
    meta: MappedMeta,
    loaded: &map::Loaded,
    reserve: bool,
) {
    let (span, id, file) = (meta.span, meta.id, meta.file);
    let name = l.names.addr(usize::try_from(span.0).unwrap_or(usize::MAX));
    describe(l, k, o, name, id, true);
    let node = &l.nodes[k];
    node.path.set(span);
    node.deps.set((0, 0));
    node.opens.set(0);
    node.pins.set(0);
    node.global.set(false);
    node.ns.set(l.space.get());
    node.nodelete.set(o.dynm.get(dl::DT_FLAGS_1).is_some_and(|f| f & dl::DF_1_NODELETE != 0));
    node.fini.set([0; 3]);
    node.file.set(file);
    node.reserve.set((loaded.base, loaded.span));
    node.binds.set((0, 0));
    node.binds_cap.set(0);
    node.finalising.set(false);
    node.gone.set(false);
    node.freed.set(false);
    node.loading.set(reserve);
    super::super::readers::stage(
        k,
        node.l_addr.get(),
        name,
        usize::try_from(loaded.phdr).unwrap_or(0),
        usize::from(loaded.phnum),
    );
    if reserve {
        l.n_loading.set(l.n_loading.get().saturating_add(1));
        l.n.set(k.saturating_add(1));
    }
}

/// Check whether `(st.dev, st.ino)` is already loaded in the active namespace below slot `k`.
fn already_loaded(
    l: &Loader,
    st: &niji_kernel::uapi::Stat,
    path: &[u8],
    bind: &super::super::image::Bind<'_>,
    k: usize,
    fc: &FindCtx<'_>,
) -> Option<Option<Found>> {
    let j = (0..k).find(|&j| {
        l.nodes.get(j).is_some_and(|nd| !nd.gone.get() && (nd.dev.get(), nd.ino.get()) == (st.dev, st.ino))
            && l.in_space(j)
    })?;
    if !bind.binds(|| l.objs_upto(k).get(j).and_then(|o| o.soname)) {
        super::super::trusted::report_binding(st, path, super::super::trusted::Reason::Soname);
        return Some(None);
    }
    if l.loading(j) && !fc.own.contains(&j) {
        return Some(Some(if fc.noload { Found::NotLoaded } else { Found::Full(IN_FLIGHT_TEXT) }));
    }
    Some(Some(Found::Loaded(j)))
}

/// Open the candidate `path` for the attempt whose next index is `k`; see [`Found`].
// The arena spans and indices are checked before use.
#[allow(clippy::indexing_slicing)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn candidate(
    l: &'static Loader,
    path: &[u8],
    bind: super::super::image::Bind<'_>,
    k: usize,
    searched: bool,
    fc: &FindCtx<'_>,
) -> Option<Found> {
    let (noload, page) = (fc.noload, fc.page);
    let given = bind.name;
    let cpath = path.as_ptr().expose_provenance();
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, core::ptr::with_exposed_provenance(cpath), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0) };
    // A name the kernel refuses as too long: passed over like any unopened candidate, with its
    // cause kept for the text ([`find`]).
    if fd.checked_neg() == Some(i64::from(niji_kernel::Errno::ENAMETOOLONG.get())) {
        return Some(Found::TooLong);
    }
    let fd32 = i32::try_from(fd).ok().filter(|&f| f >= 0)?;
    let close = || {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
    };
    let shown = path.strip_suffix(b"\0").unwrap_or(path);
    let mut st = niji_kernel::uapi::Stat::default();
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } != 0 {
        close();
        return None;
    }
    // The binding guard, before an already-loaded match: a secure process takes no library that
    // group or others can write from the cache or a default directory.
    if bind.refuses_mode(st.mode) {
        close();
        super::super::trusted::report_binding(&st, path, super::super::trusted::Reason::Writable);
        return None;
    }
    if let Some(ans) = already_loaded(l, &st, path, &bind, k, fc) {
        close();
        return ans;
    }
    let refused = |l: &Loader, r: Refusal| Some(l.keep(shown).map_or(Found::Full(NO_ROOM), |s| Found::Refused(r, s)));
    let kind = st.mode & S_IFMT;
    if kind == S_IFDIR {
        close();
        return refused(l, Refusal::Directory);
    }
    if kind != S_IFREG {
        close();
        return Some(Found::Full(b"cannot read file data: not a regular file"));
    }
    let Some(len) = usize::try_from(st.size).ok().filter(|&s| s >= niji_ld::elf::EHDR_SIZE) else {
        close();
        return refused(l, Refusal::TooShort);
    };
    let Ok(at) = super::super::map_view(fd32, len) else {
        close();
        return Some(Found::Full(b"cannot read file data"));
    };
    // UNSAFE(slice): the candidate's file, mapped read-only above.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file. It is unmapped on
    // every path that drops the object (refusal, failed attempt) after the last use of the slice,
    // and otherwise kept for the process's lifetime (the loaded object's `Obj` reads it).
    let file: &'static [u8] = unsafe { conv::bytes_at(at, len) };
    let drop_file = || {
        let _ = raw::munmap(at, len);
        close();
    };
    // `RTLD_NOLOAD` reads the header stage only; load policy is never asked (D-27.120).
    if noload {
        return noload_answer(l, dl::noload_fault::<Native>(file), shown, searched, drop_file);
    }
    // COMPAT-19: an object asking for an executable stack, accepted under the start-time tunable.
    let mut exec_stack = false;
    let elf = match dl::check::<Native>(file, page) {
        Ok(e) => e,
        Err(Refusal::ExecutableStack) if exec_stack_accepted(fd32) => match dl::check_accepting_exec_stack::<Native>(file, page) {
            Ok(e) => {
                exec_stack = true;
                e
            }
            Err(r) => {
                drop_file();
                return refused(l, r);
            }
        },
        Err(r) if r.skipped(searched) => {
            drop_file();
            return None;
        }
        Err(r) => {
            drop_file();
            return refused(l, r);
        }
    };
    let Ok(Some(dynm)) = elf.dynamic() else {
        drop_file();
        return refused(l, Refusal::NoDynamic);
    };
    if init::checked_hooks(&dynm, 0, false).is_err() {
        drop_file();
        return refused(l, Refusal::Malformed);
    }
    // A cache entry whose object names another soname than the name looked up is not the name's library: skipped, the search goes on.
    if !bind.binds(|| dyn_string(&dynm, DT_SONAME)) {
        drop_file();
        super::super::trusted::report_binding(&st, path, super::super::trusted::Reason::Soname);
        return None;
    }
    // D-21.6: with the calling thread's shadow stack on, an object not marked for it.
    if crate::ffi::niji_machine_ssp() != 0 && !niji_ld::shstk::marked::<Native>(&elf) && !shstk_unmarked(l) {
        drop_file();
        return refused(l, Refusal::Shstk);
    }
    // `ld.so` by any path is the start-time `ld.so`.
    if dyn_string(&dynm, DT_SONAME) == Some(Native::INTERP.as_bytes()) {
        drop_file();
        return Some(l.by_soname(Native::INTERP.as_bytes(), k).map_or(Found::Missing, Found::Loaded));
    }
    // Room in every object table for object `k` (memory is the bound).
    if !l.grow_to(k.saturating_add(1), k) {
        drop_file();
        return Some(Found::Full(NO_ROOM));
    }
    let loaded = if exec_stack {
        map::load_accepting_exec_stack::<Native, _>(&mut SysMapper { fd: fd32 }, file, page)
    } else {
        map::load::<Native, _>(&mut SysMapper { fd: fd32 }, file, page)
    };
    close();
    let loaded = match loaded {
        Ok(x) => x,
        Err(e) => {
            let _ = raw::munmap(at, len);
            return refused(l, dl::of_map_error(e));
        }
    };
    if exec_stack {
        // Before the object's relocation and constructors, which may need the executable stack;
        // kept if the set later fails (the reference's stacks stay executable too).
        super::super::exec_main_stack(start_arg(3), START_PAGE.load(Relaxed));
        call_stack_exec(l);
    }
    let Ok(sym) = Object::new(dynm) else {
        loaded.unmap(&mut SysMapper { fd: -1 });
        let _ = raw::munmap(at, len);
        super::super::readers::count_unmapped(1);
        return refused(l, Refusal::Malformed);
    };
    let Some((span, kept_given)) = l.keep_names(shown, given) else {
        loaded.unmap(&mut SysMapper { fd: -1 });
        let _ = raw::munmap(at, len);
        super::super::readers::count_unmapped(1);
        return Some(Found::Full(NO_ROOM));
    };
    let o = Obj::new(dynm, loaded.bias, kept_given, None);
    report_nonshared(&elf, shown);
    l.objs.set(k, o);
    l.syms.set(k, sym);
    init_new_node(l, k, &o, MappedMeta { span, id: (st.dev, st.ino), file: (at, len) }, &loaded, fc.reserve);
    Some(Found::New(k))
}

const IN_FLIGHT_TEXT: &[u8] = b"cannot load object while its relocation is in progress";

/// Invoke `la_objsearch(..., LA_SER_ORIG)` outside `STATE`. Returns `None` if skipped.
#[cold]
#[inline(never)]
fn audit_search_orig<'a>(
    l: &Loader,
    name: &'a [u8],
    req: usize,
    secure: bool,
    buf: &'a mut PathBuf,
    released: &mut bool,
) -> Option<&'a [u8]> {
    let flag = if secure {
        niji_ld::audit::LA_SER_ORIG | niji_ld::audit::LA_SER_SECURE
    } else {
        niji_ld::audit::LA_SER_ORIG
    };
    match without_state(l, released, || super::super::audit::objsearch(name, req, flag, buf))? {
        false => Some(name),
        true => Some(buf.as_bytes()),
    }
}

/// Invoke `la_objsearch` for a search candidate outside `STATE`.
#[cold]
#[inline(never)]
fn audit_search_candidate(
    l: &Loader,
    p: &mut PathBuf,
    req: usize,
    via: Via,
    secure: bool,
    released: &mut bool,
) -> bool {
    without_state(l, released, || super::super::audit::objsearch_candidate(p, req, via, secure))
}

/// Find `name` (needed by object `req`, or by the caller for the root): a bare name first matches
/// a loaded object's `DT_SONAME` (P-2), then the search runs with `chain` as requesters. Releases
/// `STATE` around `la_objsearch` callbacks so foreign code never runs under loader locks.
pub(super) fn find(
    l: &'static Loader,
    name: &[u8],
    req: usize,
    chain: &[Scope<'_>],
    fc: &FindCtx<'_>,
    released: &mut bool,
) -> Found {
    let mut orig_buf = PathBuf::default();
    let search_name: &[u8] = if super::super::audit::active() {
        let Some(s) = audit_search_orig(l, name, req, fc.env.secure, &mut orig_buf, released) else {
            return Found::Missing;
        };
        s
    } else {
        name
    };
    let cur_k = if fc.reserve { l.n.get() } else { fc.k };
    let bare = dl::bare(search_name);
    if bare {
        let hit = l
            .by_soname_in(search_name, cur_k, fc.own)
            .or_else(|| l.by_given_in(search_name, cur_k, fc.own));
        if let Some(j) = hit {
            return Found::Loaded(j);
        }
        if l.in_flight_name(search_name, cur_k) {
            return if fc.noload { Found::NotLoaded } else { Found::Full(IN_FLIGHT_TEXT) };
        }
    } else if let Some(j) = l
        .by_soname(Native::INTERP.as_bytes(), cur_k)
        .filter(|&j| l.nodes.get(j).is_some_and(|nd| nd.l_name.get() != 0 && c_string(nd.l_name.get()) == search_name))
    {
        return Found::Loaded(j);
    }
    let ctx = fc.env.ctx();
    let mut out = Found::Missing;
    let (mut too_long, mut other) = (false, false);
    let found = search::search::<Native>(search_name, chain, &ctx, &mut |p: &mut PathBuf, via: Via| {
        if super::super::audit::active()
            && via != Via::Listed
            && !audit_search_candidate(l, p, req, via, fc.env.secure, released)
        {
            return false;
        }
        let Some(c) = p.c_str() else { return false };
        let slot = if fc.reserve { l.n.get() } else { fc.k };
        match candidate(l, c, super::super::image::Bind { via, name: search_name }, slot, bare, fc) {
            Some(Found::TooLong) => {
                too_long = true;
                false
            }
            Some(f) => {
                out = f;
                true
            }
            None => {
                other = true;
                false
            }
        }
    });
    if !found && dl::miss_too_long(name, too_long, other) {
        return Found::TooLong;
    }
    out
}

/// `dlopen`'s namespace argument to the loader's entry: the caller's namespace (probe N-11).
const LMID_CALLER: i64 = i64::MIN;
/// `<dlfcn.h>`'s `LM_ID_BASE` and `LM_ID_NEWLM`.
const LM_ID_BASE: i64 = 0;
const LM_ID_NEWLM: i64 = -1;
const EINVAL_TEXT: &[u8] = b": Invalid argument";

/// One `dlopen` or `dlmopen` under the lock: the handle (0 on failure) and the constructors to run.
/// The namespace (D-27.110, the texts of probe N-6 and N-7): `dlopen` loads into its
/// caller's, `dlmopen` into `lmid`'s (an existing one, or a new one for `LM_ID_NEWLM`); an
/// `RTLD_GLOBAL` load into a namespace other than the base one is refused.
pub(super) fn open_locked(file: usize, mode: i32, caller: usize, lmid: i64) -> (usize, Ctors) {
    let given: &[u8] = if file == 0 { b"" } else { c_string(file) };
    let m = match dl::mode(mode) {
        Ok(m) => m,
        Err(e) => {
            if e.prefixed() {
                dlerr::set(&[given, b": ", e.text()]);
            } else {
                dlerr::set(&[e.text()]);
            }
            return (0, Ctors::none());
        }
    };
    if lmid == LM_ID_NEWLM {
        if m.global {
            dlerr::set(&[b"invalid mode", EINVAL_TEXT]);
            return (0, Ctors::none());
        }
        if given.is_empty() {
            dlerr::set(&[b"invalid namespace", EINVAL_TEXT]);
            return (0, Ctors::none());
        }
        if m.noload {
            // Nothing can be loaded in a namespace not made yet: no text (N-6).
            dlerr::clear();
            return (0, Ctors::none());
        }
    }
    let Some(l) = loader() else {
        dlerr::set(&[given, b": cannot set up the dynamic loader's state"]);
        return (0, Ctors::none());
    };
    reclaim(l);
    let space = match lmid {
        LMID_CALLER => l.nodes.get(dlsym::caller_index(l, caller)).map_or(0, |nd| nd.ns.get()),
        LM_ID_BASE => 0,
        LM_ID_NEWLM => match super::super::debug::space_new().and_then(|k| u16::try_from(k).ok()) {
            Some(k) => k,
            None => {
                dlerr::set(&[given, b": no more namespaces available for dlmopen()", EINVAL_TEXT]);
                return (0, Ctors::none());
            }
        },
        k => match usize::try_from(k)
            .ok()
            .filter(|&k| super::super::debug::space(k).is_some_and(|s| !s.is_audit() && s.head() != 0))
            .and_then(|k| u16::try_from(k).ok())
        {
            Some(k) => k,
            None => {
                dlerr::set(&[given, b": invalid target namespace in dlmopen()", EINVAL_TEXT]);
                return (0, Ctors::none());
            }
        },
    };
    if space != 0 && m.global {
        dlerr::set(&[b"invalid mode", EINVAL_TEXT]);
        return (0, Ctors::none());
    }
    if space != 0 {
        libc_of(l);
    }
    if given.is_empty() {
        // The program's handle from any namespace (N-2).
        reopen(l, 0, m);
        dlerr::clear();
        return (l.node_addr(0), Ctors::none());
    }
    // The vDSO is in namespace 0 only: another namespace searches for a file of its name (N-12).
    if let Some(h) = (space == 0).then(|| vdso_handle(given)).flatten() {
        dlerr::clear();
        return (h, Ctors::none());
    }
    let prev_space = l.space.replace(space);
    let r = load_set(l, given, m, caller);
    l.space.set(prev_space);
    match r {
        // Also an `RTLD_NOLOAD` open of a file not loaded (handle 0): it clears the pending text.
        Ok((h, ctors)) => {
            dlerr::clear();
            (h, ctors)
        }
        Err(Fail) => (0, Ctors::none()),
    }
}

/// The vDSO's handle (its link map, which the start put after the program's) for `given` equal to
/// its link map's name `linux-vdso.so.1`, `RTLD_NOLOAD` or not; `None` for any other name or when
/// the process has no vDSO. A bare name matches a loaded object before any search, so a file of
/// that name is never opened (probed on the Zen 1 host: the same handle both ways, a path never
/// matches). `RTLD_GLOBAL` does not add it to the global scope (D-27.107). Out of line: a rare name.
#[cold]
#[inline(never)]
fn vdso_handle(given: &[u8]) -> Option<usize> {
    let map = super::super::debug::vdso_map();
    (map != 0 && given == b"linux-vdso.so.1").then_some(map)
}

/// One more `dlopen` of loaded object `i`: count, `RTLD_NODELETE`, `RTLD_GLOBAL` promotion.
pub(super) fn reopen(l: &Loader, i: usize, m: Mode) {
    let promote = m.global && l.nodes.get(i).is_some_and(|n| !n.global.get());
    if let Some(node) = l.nodes.get(i) {
        let (opens, pin) = dl::reopen(node.opens.get());
        node.opens.set(opens);
        if pin || m.nodelete {
            node.nodelete.set(true);
        }
    }
    if promote {
        with_scratch_mut(l, |s| {
            let mut local0 = [0u32; CAP];
            let local = room(&mut local0, s.map(|s| &mut s.local), l.n.get(), 0);
            let len = local_scope(l, i, local);
            make_global(l, local.get(..len).unwrap_or(&[]));
        });
    }
}

/// The breadth-first local scope of `root` (itself first) into `out` (room for every object): its
/// length.
// `len` stays at most `out.len()`: every index is below `l.n` and appears once.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
pub(super) fn local_scope(l: &Loader, root: usize, out: &mut [u32]) -> usize {
    let Ok(r) = u32::try_from(root) else { return 0 };
    let Some(first) = out.first_mut() else { return 0 };
    *first = r;
    let mut len = 1usize;
    let mut q = 0usize;
    while q < len {
        let deps = l.deps_of(ix(out[q]));
        for &d in deps {
            if len < out.len() && !out[..len].contains(&d) {
                out[len] = d;
                len += 1;
            }
        }
        q += 1;
    }
    len
}

/// Append `set`'s objects that are not global yet to the global scope (`RTLD_GLOBAL`).
pub(super) fn make_global(l: &Loader, set: &[u32]) {
    l.with_global_mut(|global| {
        let mut ng = l.n_global.get();
        for &i in set {
            let i = ix(i);
            let Some(node) = l.nodes.get(i) else { continue };
            if node.gone.get() || node.loading.get() || node.global.get() {
                continue;
            }
            node.global.set(true);
            // Never short: `grow_to` gave the scope room for every object.
            if let Some(slot) = global.get_mut(ng) {
                *slot = i;
                ng = ng.saturating_add(1);
            }
        }
        l.n_global.set(ng);
    });
}

fn unwind_one_mapping(l: &Loader, i: usize) {
    let space = l.nodes.get(i).map_or(0, |nd| nd.ns.get());
    if let Some(s) = (space != 0).then(|| super::super::debug::space(usize::from(space))).flatten()
        && s.root() == Some(i)
    {
        s.set_root(None);
    }
    if let Some(node) = l.nodes.get(i) {
        let (res_base, res_span) = node.reserve.get();
        let (file_at, file_len) = node.file.get();
        map::Mapper::unmap(&mut SysMapper { fd: -1 }, res_base, res_span);
        let _ = raw::munmap(file_at, file_len);
    }
}

fn unwind_one_tls(l: &Loader, i: usize, cap: usize) {
    let tls = l.objs_upto(cap).get(i).and_then(|o| o.tls);
    if let Some(p) = tls {
        if p.tp_offset == ltls::NO_STATIC {
            super::super::tls::desc_release(p.module);
        } else {
            l.with_surplus_mut(|s| {
                let _ = s.free(p.tp_offset);
            });
        }
        l.with_ids_mut(|ids, more| ids.put_back(p.module, more.all_mut()));
    }
}

/// Unmap `base..k` and release their TLS placements and module IDs (shared by [`unwind`] and
/// fork cleanup).
pub(super) fn unwind_objects(l: &Loader, base: usize, k: usize) {
    for i in base..k {
        unwind_one_mapping(l, i);
    }
    super::super::readers::count_unmapped(k.saturating_sub(base));
    let cap = l.n.get().max(k);
    for i in (base..k).rev() {
        unwind_one_tls(l, i, cap);
    }
}

/// Unmap every object in `objs` and release its TLS placement and module ID.
fn unwind_objects_set(l: &Loader, objs: &[usize]) {
    if objs.is_empty() {
        return;
    }
    let mut cap = l.n.get();
    for &i in objs {
        cap = cap.max(i.saturating_add(1));
        unwind_one_mapping(l, i);
    }
    super::super::readers::count_unmapped(objs.len());
    for &i in objs.iter().rev() {
        unwind_one_tls(l, i, cap);
    }
}

/// Unmap the objects `base..k` of a failed attempt before `STATE` was ever released, and rewind
/// the arenas and the unique table.
pub(super) fn unwind(l: &Loader, base: usize, k: usize, names_top: usize, deps_top: usize, unique_mark: usize) {
    unwind_objects(l, base, k);
    l.names.set_top(names_top);
    l.deps.set_top(deps_top);
    l.with_unique_mut(|u| u.truncate(unique_mark));
    if base < l.n.get() {
        // A set [`settle`] moved below the top: its slots are freed slots again.
        for i in base..k {
            if let Some(nd) = l.nodes.get(i) {
                free_slot(nd);
            }
        }
        l.holes.set(l.holes.get().saturating_add(k.saturating_sub(base)));
    }
}

/// Unmap `objs` after `STATE` has been released: invalidates pending/owned `STB_GNU_UNIQUE` rows,
/// scrubs any global-scope references to `objs`, frees only `objs`, and lets [`reclaim`] shrink
/// `n` and the arenas without disturbing objects loaded by nested calls.
pub(super) fn unwind_reserved_set(l: &Loader, objs: &[usize], unique_tag: u64) {
    l.with_unique_mut(|u| u.purge_tag_set(unique_tag, objs));
    if objs.is_empty() {
        return;
    }
    unwind_objects_set(l, objs);
    let ng = l.n_global.get();
    let w = l.with_global_mut(|global| {
        let mut w = 0usize;
        for r in 0..ng {
            let g = global.get(r).copied().unwrap_or(usize::MAX);
            if !objs.contains(&g) {
                if let Some(slot) = global.get_mut(w) {
                    *slot = g;
                }
                w = w.saturating_add(1);
            }
        }
        w
    });
    l.n_global.set(w);
    let mut cleared = 0usize;
    for &i in objs {
        if let Some(nd) = l.nodes.get(i) {
            if nd.loading.get() {
                cleared = cleared.saturating_add(1);
            }
            free_slot(nd);
        }
    }
    l.n_loading.set(l.n_loading.get().saturating_sub(cleared));
    l.holes.set(l.holes.get().saturating_add(objs.len()));
    reclaim(l);
}

/// Mark `nd` an unused slot: unloaded and freed, matching no file.
pub(super) fn free_slot(nd: &Node) {
    nd.tls_modid.store(0, Release);
    nd.gone.set(true);
    nd.freed.set(true);
    nd.loading.set(false);
    nd.finalising.set(false);
    nd.opens.set(0);
    nd.pins.set(0);
    nd.global.set(false);
    nd.deps.set((0, 0));
    nd.binds.set((0, 0));
    nd.binds_cap.set(0);
    nd.dev.set(u64::MAX);
    nd.ino.set(u64::MAX.wrapping_sub(1));
}

/// Move the new set `t..k`, written at the top and not yet relocated or published, into the first
/// run of freed slots below the top that holds it: its base there, or `None` (nothing changed) when
/// no run does. Freed slots are past their grace period, so no reader can be on them, and the set's
/// nodes, records and reader entries are not visible yet. The set's paths stay where they are; its
/// dependency lists are renumbered. The top slots it leaves are unused again (at and past `n`).
#[cold]
#[inline(never)]
pub(super) fn settle(l: &Loader, t: usize, k: usize) -> Option<usize> {
    let s = k.checked_sub(t).filter(|&s| s > 0)?;
    let mut run = 0usize;
    let mut h = None;
    for i in l.n_start.get()..t {
        run = if l.nodes.get(i).is_some_and(|nd| nd.gone.get() && nd.freed.get()) { run.saturating_add(1) } else { 0 };
        if run == s {
            h = Some(i.wrapping_add(1).wrapping_sub(s));
            break;
        }
    }
    let h = h?;
    // Everything the move reads is there before anything moves: it never stops half way.
    let whole = |i: usize| {
        let deps = l.nodes.get(i).map(|nd| nd.deps.get());
        l.objs_upto(k).get(i).is_some() && syms_of(&l.syms, k).get(i).is_some() && deps.is_some_and(|d| d.1 == 0 || l.dep_span(d).len() == ix(d.1))
    };
    if !(t..k).all(whole) || !(h..h.wrapping_add(s)).all(|i| l.nodes.get(i).is_some()) {
        return None;
    }
    let to = |j: u32| -> u32 {
        let j = ix(j);
        if (t..k).contains(&j) { ix32(j.wrapping_sub(t).wrapping_add(h)) } else { ix32(j) }
    };
    for m in 0..s {
        let (src, dst) = (t.wrapping_add(m), h.wrapping_add(m));
        let (Some(o), Some(sy)) = (l.objs_upto(k).get(src).copied(), syms_of(&l.syms, k).get(src).copied()) else { continue };
        let Some(nd) = l.nodes.get(src) else { continue };
        let w = (
            nd.l_addr.get(), nd.l_name.get(), nd.l_ld.get(), nd.dev.get(), nd.ino.get(),
            nd.lo.get(), nd.hi.get(), nd.nodelete.get(), nd.ns.get(), nd.deps.get(),
            nd.path.get(), nd.file.get(), nd.reserve.get(),
        );
        let tls_modid = nd.tls_modid.load(Relaxed);
        // Checked above: the span is inside one mapped generation.
        let _ = l.deps.rewrite(ix(w.9 .0), ix(w.9 .1), to);
        l.objs.set(dst, o);
        l.syms.set(dst, sy);
        let prev = l.node_addr(dst.wrapping_sub(1));
        let Some(d) = l.nodes.get(dst) else { continue };
        d.l_addr.set(w.0);
        d.l_name.set(w.1);
        d.l_ld.set(w.2);
        d.tls_modid.store(tls_modid, Relaxed);
        d.dev.set(w.3);
        d.ino.set(w.4);
        d.lo.set(w.5);
        d.hi.set(w.6);
        d.nodelete.set(w.7);
        d.ns.set(w.8);
        d.deps.set(w.9);
        d.path.set(w.10);
        d.file.set(w.11);
        d.reserve.set(w.12);
        d.l_next.store(0, Relaxed);
        d.l_prev.store(prev, Relaxed);
        d.opens.set(0);
        d.pins.set(0);
        d.global.set(false);
        d.fini.set([0; 3]);
        d.binds.set((0, 0));
        d.binds_cap.set(0);
        d.root.set(0);
        d.finalising.set(false);
        d.gone.set(false);
        d.freed.set(false);
        d.loading.set(false);
        super::super::readers::restage(src, dst);
        if let Some(nd) = l.nodes.get(src) {
            free_slot(nd);
        }
    }
    l.holes.set(l.holes.get().saturating_sub(s));
    l.reordered.set(true);
    super::super::readers::reorder();
    Some(h)
}

/// The chain's last node once sets went below the top ([`settle`]): the walk from the program
/// along `l_next` (the live objects, each once).
#[cold]
#[inline(never)]
pub(super) fn chain_tail(l: &Loader) -> usize {
    let mut i = 0usize;
    for _ in 0..l.n.get() {
        match chain_next(l, i) {
            Some(j) => i = j,
            None => break,
        }
    }
    i
}

/// The node after node `i` in the chain (the vDSO's link map stepped over), under the lock.
pub(super) fn chain_next(l: &Loader, i: usize) -> Option<usize> {
    let next = l.nodes.get(i).map_or(0, |nd| super::super::debug::past_vdso(nd.l_next.load(Relaxed)));
    if next == 0 { None } else { l.index_of(next) }
}

/// Link the new set `objs` (its internal `l_next`/`l_prev` links already written) at the end of
/// its namespace's list after the namespace's last node, else as its head, and before the shared
/// objects' link maps (N-9). One Release store publishes it, as in the base namespace.
#[cold]
#[inline(never)]
pub(super) fn link_in_space_set(l: &Loader, objs: &[usize]) {
    let (Some(&first_idx), Some(&last_idx)) = (objs.first(), objs.last()) else { return };
    let Some(s) = super::super::debug::space(usize::from(l.space.get())) else { return };
    let head = s.head();
    let ln = l.n.get();
    let tail = l.index_of(head).map(|mut i| {
        for _ in 0..ln {
            match chain_next(l, i) {
                Some(j) => i = j,
                None => break,
            }
        }
        i
    });
    let prev = tail.map_or(0, |t| l.node_addr(t));
    // The shared objects' link maps go after the set: the C library, then `ld.so`.
    let mut maps = [(0usize, 0usize, 0usize); 2];
    let libc = l.libc.get();
    for j in 0..l.n_start.get() {
        if !l.shared(j) {
            continue;
        }
        let at = usize::from(j != libc);
        if let (Some(m), Some(nd)) = (maps.get_mut(at), l.nodes.get(j)) {
            *m = (nd.l_addr.get(), nd.l_name.get(), nd.l_ld.get());
        }
    }
    let after = s.link_shared(maps, l.node_addr(last_idx));
    if let Some(nd) = l.nodes.get(last_idx) {
        nd.l_next.store(after, Relaxed);
    }
    if let Some(nd) = l.nodes.get(first_idx) {
        nd.l_prev.store(prev, Relaxed);
    }
    let first = l.node_addr(first_idx);
    match tail.and_then(|t| l.nodes.get(t)) {
        Some(t) => t.l_next.store(first, Release),
        None => s.set_head(first),
    }
}

/// Pin the definers of committed unique-table entries recorded since mark `from`: an object whose
/// `STB_GNU_UNIQUE` definition was bound is never unloaded (plan §1, design §5).
pub(super) fn pin_unique(l: &Loader, from: usize) {
    l.with_unique_mut(|u| {
        for obj in u.committed_owners(from) {
            if let Some(node) = l.nodes.get(obj)
                && !node.gone.get() {
                    node.nodelete.set(true);
                }
        }
    });
}

/// Commit and pin every alive `STB_GNU_UNIQUE` entry recorded by `load_set` attempt `tag`.
pub(super) fn pin_and_commit_unique(l: &Loader, tag: u64) {
    l.with_unique_mut(|u| {
        u.commit_tag(tag, |obj| {
            if let Some(node) = l.nodes.get(obj)
                && !node.gone.get() {
                    node.nodelete.set(true);
                }
        });
    });
}

/// Give each new object in `objs` with `PT_TLS` a module ID and a place in the static surplus,
/// recorded in its `Obj` for relocation and in `new` for [`super::super::publish_tls`]; `new.mods` stays
/// empty for a set without TLS. Nothing is written to any thread yet. A static block that has no
/// place fails with `<path>: cannot allocate memory in static TLS block`, as does a C library
/// without the thread walk.
pub(super) fn place_tls(l: &Loader, objs: &[usize], end: usize, new: &mut super::super::NewTls) -> Result<(), Fail> {
    let (lo, hi, tp_align) = super::super::surplus();
    for &i in objs {
        let Some(mut o) = l.objs_upto(end).get(i).copied() else { continue };
        let Some(ph) = o.elf().find(pt::TLS) else { continue };
        let m = Module::of(&ph);
        let refused = |l: &Loader| fail_parts(&[l_path_static(l, i), b": ", Refusal::StaticTls.text()]);
        if !ltls::image_in_load(o.elf(), &m) {
            return Err(fail_parts(&[l_path_static(l, i), b": ", Refusal::Malformed.text()]));
        }
        if thread_walk(l) == 0 {
            return Err(refused(l));
        }
        let floor = super::super::module_floor();
        if (l.surplus_is_full() || l.ids_top(floor) >= MODS_IN_PLACE) && !tls_room_past(l, floor) {
            return Err(fail_parts(&[l_path_static(l, i), NO_MEMORY]));
        }
        // Only an object marked `DF_STATIC_TLS` (initial-exec accesses) needs a place in every
        // thread's static area; any other gets its block per thread on demand, so the
        // surplus stays for the objects that need it.
        let static_tls = o.dynm.get(dt::FLAGS).is_some_and(|f| f & dt::DF_STATIC_TLS != 0);
        let (off, dyn_word) = if static_tls {
            let Some(off) = l.with_surplus_mut(|s| s.place::<Native>(lo, hi, tp_align, &m)) else { return Err(refused(l)) };
            (off, 0)
        } else {
            let Some(word) = ltls::dynamic_word(m.align, m.vaddr) else {
                return Err(fail_parts(&[l_path_static(l, i), b": ", Refusal::Malformed.text()]));
            };
            (ltls::NO_STATIC, word)
        };
        let free = |l: &Loader| {
            if static_tls {
                l.with_surplus_mut(|s| {
                    let _ = s.free(off);
                });
            }
        };
        let Some(id) = l.with_ids_mut(|ids, more| ids.take(floor, more.all_mut())) else {
            free(l);
            return Err(refused(l));
        };
        let word = if static_tls { u64::from_ne_bytes(off.to_ne_bytes()) } else { dyn_word };
        if new.mods.push([o.bias.wrapping_add(m.vaddr), m.filesz, m.memsz, id, word]).is_err() {
            l.with_ids_mut(|ids, more| ids.put_back(id, more.all_mut()));
            free(l);
            return Err(fail_parts(&[l_path_static(l, i), NO_MEMORY]));
        }
        o.tls = Some(Placed { module: id, tp_offset: off });
        l.objs.set(i, o);
        if let Some(nd) = l.nodes.get(i) {
            nd.tls_modid.store(u32::try_from(id).unwrap_or(0), Release);
        }
    }
    Ok(())
}
