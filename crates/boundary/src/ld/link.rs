//! Program start's link: the `DT_NEEDED` search from the program and the
//! preloads (`LD_PRELOAD`, `/etc/ld.so.preload`), mapping, versions, relocation and symbol
//! binding (`STB_GNU_UNIQUE` included), the TLS layout, the state `dlopen` reads later, and the
//! debugger rendezvous's start-time link maps ([`super::debug`] fills the structure).

use core::sync::atomic::Ordering::{Relaxed, Release};
use niji_ld::arch::{Arch, Native};
use niji_ld::program;
use niji_ld::dlopen::Refusal;
use niji_ld::search::{self, CacheRef, PathBuf, Scope, Via};
use niji_ld::{boot, elf, init, map, start};
use niji_ld::tls::{self as ltls, Module, Placed};
use crate::ffi_sys::{niji_sys_getcwd, niji_sys_readlinkat};
use super::table::{MemoMap, PathStore, Table, INLINE};
use super::{debug, dlopen};
use super::entry::{List, __libc_stack_end, register_rseq, report_nonshared};
use super::exec_stack::{exec_stack_dependency, listed_at_start};
use super::entry::EXEC_STACK_LISTED;
use super::image::{AT_FDCWD, Bind, FileId, LazyMode, ProcImage, StartMapper, Unusable, dir_of, dyn_string, dynamic_of, file_mode, image_view, open_file, open_start, Found, own_object, parse, read_cache, read_image, search_list, unmap_view, views_arm, views_close};
use super::initfini::run_init;
use super::io::{c_string, fail_loading, fail_with, no_memory, write_all};
use super::state::{OWN_BASE, START_INTERP, START_N, START_OBJS, START_ORIGIN, START_PAGE, START_SPILL};

// The loader's own build tag (D-27.22), which [`start::private::find`] compares with the C library's:
// `__niji_build_tag`, defined by the object `cargo xtask so` assembles from the build's tag and links into
// `ld.so` as into `libc.so.6`, so no crate is compiled with the tag.
#[cfg(not(test))]
use crate::arch::LOADER_BUILD_TAG;
/// A unit-test build links no tag object.
#[cfg(test)]
static LOADER_BUILD_TAG: [u8; start::private::TAG_LEN] = start::private::tag("unit-test");
use super::tls::{INITIAL_TAIL, install_tls, map_area, surplus_bytes};

/// Bit set of start-time objects whose image views stay alive for record keeping.
/// Stores bits `0..64` inline and maps an overflow bitmap only past 64 objects.
struct KeepSet {
    lo: u64,
    hi_at: usize,
    hi_words: usize,
}

impl KeepSet {
    #[inline]
    fn new() -> Self {
        Self { lo: 1, hi_at: 0, hi_words: 0 }
    }

    #[inline]
    fn set(&mut self, k: usize) {
        if k < 64 {
            self.lo |= 1u64.wrapping_shl(u32::try_from(k).unwrap_or(0));
        } else {
            self.set_hi(k);
        }
    }

    #[inline]
    fn has(&self, k: usize) -> bool {
        if k < 64 {
            self.lo & 1u64.wrapping_shl(u32::try_from(k).unwrap_or(0)) != 0
        } else {
            self.has_hi(k)
        }
    }

    #[cold]
    #[inline(never)]
    fn set_hi(&mut self, k: usize) {
        let hi = k.wrapping_sub(64);
        let word = hi >> 6;
        if word >= self.hi_words {
            let Some(need) = word.checked_add(1) else { return };
            let want = need.max(self.hi_words.saturating_mul(2));
            let Some(bytes) = want.checked_mul(8).and_then(|b| b.checked_next_multiple_of(4096)) else {
                return;
            };
            let at = if self.hi_at == 0 {
                let flags = super::image::MAP_PRIVATE_I32 | super::image::MAP_ANONYMOUS_I32;
                crate::raw::mmap(0, bytes, map::PROT_READ | map::PROT_WRITE, flags, -1, 0).ok()
            } else {
                crate::raw::mremap(self.hi_at, self.hi_words.wrapping_mul(8), bytes).ok()
            };
            let Some(at) = at else { return };
            self.hi_at = at;
            self.hi_words = bytes >> 3;
        }
        let p = core::ptr::with_exposed_provenance_mut::<u64>(self.hi_at).wrapping_add(word);
        let bit = 1u64.wrapping_shl(u32::try_from(hi & 63).unwrap_or(0));
        // UNSAFE(slice): read one overflow bitmap word owned by `self`.
        #[allow(unsafe_code)]
        // SAFETY: `self.hi_at` is a page-aligned private read-write mapping of `self.hi_words`
        // `u64` words owned by `self`, and `word < self.hi_words`.
        let prev = unsafe { p.read() };
        // UNSAFE(slice): write back one overflow bitmap word owned exclusively by `self`.
        #[allow(unsafe_code)]
        // SAFETY: as above; `&mut self` guarantees exclusive access.
        unsafe {
            p.write(prev | bit);
        }
    }

    #[cold]
    #[inline(never)]
    fn has_hi(&self, k: usize) -> bool {
        let hi = k.wrapping_sub(64);
        let word = hi >> 6;
        if self.hi_at == 0 || word >= self.hi_words {
            return false;
        }
        let p = core::ptr::with_exposed_provenance::<u64>(self.hi_at).wrapping_add(word);
        let bit = 1u64.wrapping_shl(u32::try_from(hi & 63).unwrap_or(0));
        // UNSAFE(slice): read one overflow bitmap word owned by `self`.
        #[allow(unsafe_code)]
        // SAFETY: `self.hi_at` is a page-aligned private read-write mapping of `self.hi_words`
        // `u64` words owned by `self`, and `word < self.hi_words`.
        let val = unsafe { p.read() };
        val & bit != 0
    }

    #[cold]
    #[inline(never)]
    fn release_hi(&mut self) {
        let _ = crate::raw::munmap(self.hi_at, self.hi_words.wrapping_mul(8));
        self.hi_at = 0;
        self.hi_words = 0;
    }
}

impl Drop for KeepSet {
    fn drop(&mut self) {
        if self.hi_at != 0 {
            self.release_hi();
        }
    }
}

/// Load the program's dependencies, check their versions, relocate everything and protect the RELRO
/// pages (D-27.17). A `DT_NEEDED` name with `/` is opened as given; one without is
/// found by [`search::search`], the search `--list` and `dlopen` use: the requester
/// chain is each object's first requester up to the program, `$ORIGIN` the directory of the path an
/// object was opened by (the program's: from `origin`, looked up at the first search), and the
/// cache is read only when a search reaches it. The program is read from its memory image
/// ([`image_view`], D-27.18), never from its file; `name` names it in messages (its
/// path for `ld.so PROGRAM`, else `argv[0]`).
// Indices stay below `n`; every per-object table is reserved to `n + 1` entries before each store.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::too_many_arguments, clippy::too_many_lines)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn link(prog: &start::Program, bias: usize, page: u64, name: &'static [u8], sp: usize, env: &List<'_>, origin: Origin, preloads: &Preloads<'_>) -> ! {
    use niji_ld::reloc::Obj;
    let prog_name = name;
    // The program's `$ORIGIN`, once looked up ([`Origin::dir`]); LD_LIBRARY_PATH as the search reads it.
    let mut prog_origin: Option<Option<&'static [u8]>> = None;
    let lib_path = if env.secure { None } else { env.ld.library_path };
    // The search state, used only for a name without `/`: each object's first requester and the
    // path it was opened by (empty: unknown, or the program's, from `origin`); the store for the
    // paths found (address space mapped at the first search hit, so it never runs out); the cache.
    let mut parent: Table<usize, INLINE> = Table::new(0);
    let mut paths: Table<&'static [u8], INLINE> = Table::new(&[]);
    let mut store = PathStore::at_start();
    let cache: search::LazyCache<'_> = core::cell::OnceCell::new();
    // The mappings released after the start: the dependencies' whole-file views. The image views'
    // buffers are in the scratch and records arenas: kept with the objects' records when those are
    // kept, else the records arena is released whole (D-27.124).
    let mut maps: Table<(usize, usize), INLINE> = Table::new((0, 0));
    let mut nm = 0usize;
    // Bit `k`: object `k`'s views live in memory the start keeps or can keep (the arenas, the
    // mapped image), not in a whole-file view: its record can be kept.
    // The program's is (its image view).
    let mut keepable = KeepSet::new();
    let image = image_view(prog, bias, name, false);
    // The program's own file is not known (no file is read): (dev, ino) that no file has.
    let mut ids: Table<FileId, INLINE> = Table::new((u64::MAX, u64::MAX));
    // Each object's run-time program header table (address, count), for `dlopen` (DL-16a).
    let mut phdrs: Table<(usize, usize), INLINE> = Table::new((prog.phdr, prog.phnum));
    let dynm = image.dynamic().ok().flatten().unwrap_or_else(|| fail_with(&[name, b": no valid dynamic section\n"], program::FAILURE));
    let first = Obj::new(dynm, u64::try_from(bias).unwrap_or(0), name, None);
    // Load audit modules before `views_arm` so their mappings and any shared libc stay mapped
    // across `views_close`.
    let shared_libc = maybe_start_audit(
        &first, bias, sp, page, env, lib_path, origin, &mut prog_origin, &cache, &mut store,
    );
    let mut pre_relocated: Option<usize> = None;
    // The objects' whole-file views come from one arena, unmapped whole below.
    views_arm();
    let mut objs: Table<Obj<'static>, INLINE> = Table::new(first);
    // Entry 0, the program, in every per-object table (inline: nothing can fail).
    reserve_start_tables((&mut objs, &mut ids, &mut phdrs, &mut paths, &mut parent), 1, name);
    let mut n = 1usize;
    let mut q = 0usize;
    // The interpreter itself, when an object names it (`__tls_get_addr`): already relocated, in the
    // scope with its exports, never relocated again (D-27.20); read from its memory image.
    let mut interp: Option<usize> = None;
    // The DT_NEEDED links (dependent, dependency) in the order each object names them.
    let mut edges: Table<(usize, usize), EDGES_INLINE> = Table::new((0, 0));
    let mut ne = 0usize;
    let mut edge = |from: usize, to: usize, name: &[u8]| {
        edges.reserve(ne + 1).unwrap_or_else(|_| no_memory(name));
        edges[ne] = (from, to);
        ne += 1;
    };
    // The preloads come first, as the program's (q == 0) names before its own
    // DT_NEEDED: after the program and before its dependencies in the scope, linked by no edge.
    let mut pending = preloads.names();
    while q < n {
        let needed = objs[q].dynm;
        let pre_names = core::iter::from_fn(|| if q == 0 { pending.next() } else { None }).map(|(p, from_env)| Ok((p, Some(from_env))));
        for name in pre_names.chain(needed.needed().map(|r| r.map(|p| (p, None)))) {
            let (name, pre) = name.unwrap_or_else(|_| fail_with(&[objs[q].name, b": malformed DT_NEEDED\n"], program::FAILURE));
            let rule = pre.map(|from_env| start::preload_rule(name, from_env, env.secure));
            if rule == Some(start::PreloadRule::Skip) {
                continue;
            }
            let orig_name = name;
            let Some(name) = audit_orig_name(orig_name, q, pre, preloads, prog_name, env.secure, &mut store) else {
                continue;
            };
            let bare = !name.contains(&b'/');
            // A name already loaded; a bare name also matches a loaded object's DT_SONAME (as the
            // dependency list and `dlopen` match it).
            if let Some(j) = objs[..n].iter().position(|o| o.name == name || (bare && o.soname == Some(name))) {
                if pre.is_none() {
                    edge(q, j, name);
                }
                continue;
            }
            let mut is_interp = name == Native::INTERP.as_bytes();
            if is_interp && pre.is_some() {
                continue;
            }
            // Room for object `n` in every per-object table (each holds INLINE entries without a mapping).
            reserve_start_tables((&mut objs, &mut ids, &mut phdrs, &mut paths, &mut parent), n + 1, name);
            // Reuse shared `libc.so.6` if already mapped and relocated for an audit module.
            if reuse_shared_libc(
                shared_libc, &mut pre_relocated, (name, orig_name, bare), (q, n, pre.is_none()),
                (&mut objs, &mut ids, &mut phdrs, &mut paths, &mut parent), &mut keepable, &mut edge,
            ) {
                n += 1;
                continue;
            }
            let mut found = None;
            // What the search's check read of `found` (`None` for a file found by path).
            let mut checked = None;
            if (bare || pre.is_some() || env.secure || name.contains(&b'$')) && !is_interp {
                let mut chain: Table<Scope<'_>, INLINE> = Table::new(Scope::default());
                let depth = build_search_chain(
                    &objs, &paths, &parent, n, q, lib_path, name, origin, &mut prog_origin, &mut store, &mut chain,
                );
                let ctx = env.ctx(CacheRef::Lazy(&cache, read_cache));
                let mut refused: Option<Refusal> = None;
                // The path the search stopped at, kept in the store as it is found (avoiding a
                // path buffer in this frame, which every start's stack would carry).
                let mut at_path: &'static [u8] = &[];
                let set_uid_only = rule == Some(start::PreloadRule::TrustedSetUid);
                let mut try_open = |p: &mut PathBuf, via: Via| {
                    if !super::audit::admits_candidate(p, q, via, env.secure) {
                        return false;
                    }
                    let Some(c) = p.c_str() else { return false };
                    match open_start(c, page, env, &mut checked, Bind { via, name }, &mut found) {
                        Err(Unusable::Skip) => return false,
                        Err(Unusable::Refused(r)) => refused = Some(r),
                        Ok(()) => {
                            if set_uid_only && let Some(hit) = found.take_if(|hit| !start::preload_mode_admits(file_mode(hit.fd()))) {
                                hit.release();
                                checked = None;
                                return false;
                            }
                        }
                    }
                    at_path = store.keep(p.as_bytes()).unwrap_or_else(|_| no_memory(name));
                    true
                };
                if set_uid_only {
                    trusted_search(name, &mut try_open);
                } else {
                    search::search::<Native>(name, &chain[..depth], &ctx, &mut try_open);
                }
                if let Some(r) = refused {
                    if let Some(from_env) = pre {
                        preloads.ignored(name, from_env, r.at_preload());
                        continue;
                    }
                    let (text, by_path) = r.at_start();
                    fail_loading(prog_name, if by_path { at_path } else { name }, text)
                }
                if found.is_none() {
                    if let Some(from_env) = pre {
                        preloads.ignored(name, from_env, start::PRELOAD_MISSING);
                        continue;
                    }
                    fail_loading(prog_name, name, niji_ld::dlopen::FILE_MISSING)
                }
                // Kept for its `$ORIGIN`.
                paths[n] = at_path;
            }
            let id = if is_interp {
                (u64::MAX, u64::MAX)
            } else {
                // Read from its headers as a search's candidate is (the string table entry is
                // NUL-terminated in the mapped object); anything that would refuse it is left to
                // the whole-file path below, which reports it as before. The object stays in
                // `found` (read in place: no copy of it).
                if found.is_none() && open_start(name, page, env, &mut checked, Bind { via: Via::Listed, name }, &mut found).is_err() {
                    found = Some(by_path(name, prog_name, &mut checked));
                }
                // `ld.so` by any name it was found by is the start-time `ld.so`.
                let dynm = match &found {
                    Some(Found::Mapped(_)) => checked.map(|c| c.dynm),
                    Some(Found::View(_, _, file, _)) => checked.map(|c| c.dynm).or_else(|| dynamic_of(file)),
                    Some(Found::Unmapped(..)) | None => None,
                };
                is_interp = bare && dynm.and_then(|d| dyn_string(&d, elf::dt::SONAME)) == Some(Native::INTERP.as_bytes());
                // `found` holds the object here (the search's hit, or one of the two opens above).
                found.as_ref().map_or((u64::MAX, u64::MAX), Found::id)
            };
            // Another path to an object already loaded: the same object, loaded once.
            let again = if is_interp { interp } else { ids[..n].iter().position(|x| *x == id) };
            if (is_interp || again.is_some())
                && let Some(f) = found.take() {
                    f.release();
                }
            if pre.is_some() && (is_interp || again.is_some()) {
                continue;
            }
            if let Some(j) = again {
                edge(q, j, name);
                continue;
            }
            if is_interp {
                objs[n] = own_object(name);
                keepable.set(n);
                paths[n] = &[];
                parent[n] = q;
                edge(q, n, name);
                interp = Some(n);
                audit_open_start(n, &objs[n], paths[n], true, &objs[0]);
                n += 1;
                continue;
            }
            let Some(f) = found else { continue };
            if paths[n].is_empty() && !bare && pre.is_none() {
                // Kept (NUL-terminated) as its link map's name: the DT_NEEDED string is in a mapping
                // released below.
                paths[n] = store.keep(name).unwrap_or_else(|_| no_memory(name));
            }
            // A candidate the search checked is mapped by the plan its check made (the same bytes,
            // planned once); one found by path, or asking for an executable stack, is checked here.
            // A candidate read from its headers is mapped already, by the plan they gave.
            // A view-path object is mapped below, from its descriptor; it is closed after that.
            if !matches!(f, Found::View(..)) {
                let _ =
                    // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                    unsafe { crate::ffi_sys::niji_sys_close(i64::from(f.fd())) };
            }
            let (loaded, dynm) = match f {
                Found::Mapped(m) => {
                    keepable.set(n);
                    // `open_start` gave the image-mode reader with every `Found::Mapped`.
                    let Some(c) = checked else { fail_with(&[name, b": no valid dynamic section\n"], program::FAILURE) };
                    (m.loaded, c.dynm)
                }
                Found::Unmapped(_, _, e) => fail_with(&[name, b": ", e.message()], program::FAILURE),
                Found::View(fd, at, file, _) => {
                    let loaded = match checked {
                        Some(c) => map::map_planned(&mut StartMapper { fd }, &c.elf, &c.plan, file, page),
                        None => match map::load::<Native, _>(&mut StartMapper { fd }, file, page) {
                            Err(map::MapError::ExecutableStack) => exec_stack_dependency(fd, file, page, name, prog_name, env),
                            other => other,
                        },
                    };
                    let _ =
                        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                        unsafe { crate::ffi_sys::niji_sys_close(i64::from(fd)) };
                    let loaded = loaded.unwrap_or_else(|e| fail_with(&[name, b": ", e.message()], program::FAILURE));
                    keep_map(&mut maps, &mut nm, (at, file.len()), name);
                    match checked {
                        Some(c) => (loaded, c.dynm),
                        None => {
                            let o = parse(file, name, loaded.bias);
                            (loaded, o.dynm)
                        }
                    }
                }
            };
            ids[n] = id;
            phdrs[n] = (usize::try_from(loaded.phdr).unwrap_or(0), usize::from(loaded.phnum));
            objs[n] = Obj::new(dynm, loaded.bias, orig_name, None);
            parent[n] = q;
            if pre.is_none() {
                edge(q, n, name);
            }
            audit_open_start(n, &objs[n], paths[n], false, &objs[0]);
            n += 1;
        }
        q += 1;
    }
    finish(
        prog, &mut objs, n, interp, pre_relocated, &paths[..n], &ids[..n], &phdrs[..n],
        &maps[..nm], &edges[..ne], keepable, &cache, preloads, env, prog_name, sp, page,
    )
}

/// Load startup audit modules when `--audit`, `LD_AUDIT`, `DT_AUDIT`, or `DT_DEPAUDIT` is set.
#[inline]
#[allow(clippy::too_many_arguments, reason = "startup helper forwarding link state to cold audit loader")]
fn maybe_start_audit<'c>(
    first: &niji_ld::reloc::Obj<'static>,
    bias: usize,
    sp: usize,
    page: u64,
    env: &'c List<'_>,
    lib_path: Option<&'static [u8]>,
    origin: Origin,
    prog_origin: &mut Option<Option<&'static [u8]>>,
    cache: &'c search::LazyCache<'c>,
    store: &mut PathStore,
) -> Option<super::audit::SharedLibc> {
    if env.audit.is_none() && env.audit_opt.is_none() && !first.dynm.has_audit() {
        return None;
    }
    start_audit(first, bias, sp, page, env, lib_path, origin, prog_origin, cache, store)
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "cold startup audit loader sharing link state")]
fn start_audit<'c>(
    first: &niji_ld::reloc::Obj<'static>,
    bias: usize,
    sp: usize,
    page: u64,
    env: &'c List<'_>,
    lib_path: Option<&'static [u8]>,
    origin: Origin,
    prog_origin: &mut Option<Option<&'static [u8]>>,
    cache: &'c search::LazyCache<'c>,
    store: &mut PathStore,
) -> Option<super::audit::SharedLibc> {
    let ld_vaddr = first.elf().find(elf::pt::DYNAMIC).map_or(0, |p| p.vaddr);
    let prog_ld = usize::try_from(first.bias.wrapping_add(ld_vaddr)).unwrap_or(0);
    let prog_node = dlopen::start_node(0, bias, c"".as_ptr().expose_provenance(), prog_ld, 0, 0);
    let need_origin = |s: Option<&[u8]>| s.is_some_and(|s| s.contains(&b'$'));
    let p_dir = if need_origin(search_list(&first.dynm, elf::dt::RPATH, b""))
        || need_origin(search_list(&first.dynm, elf::dt::RUNPATH, b""))
        || need_origin(lib_path)
        || need_origin(env.audit)
        || need_origin(env.audit_opt)
    {
        *prog_origin.get_or_insert_with(|| origin.dir(store))
    } else {
        None
    };
    super::audit::load_start(first, p_dir, prog_node, sp, page, env, cache, store)
}

/// Apply `la_objsearch(..., LA_SER_ORIG)` to a startup dependency or preload name.
#[inline]
fn audit_orig_name<'a>(
    orig_name: &'a [u8],
    q: usize,
    pre: Option<bool>,
    preloads: &Preloads<'_>,
    prog_name: &'static [u8],
    secure: bool,
    store: &mut PathStore,
) -> Option<&'a [u8]> {
    if !super::audit::active() {
        return Some(orig_name);
    }
    audit_orig_name_active(orig_name, q, pre, preloads, prog_name, secure, store)
}

#[cold]
#[inline(never)]
fn audit_orig_name_active<'a>(
    orig_name: &'a [u8],
    q: usize,
    pre: Option<bool>,
    preloads: &Preloads<'_>,
    prog_name: &'static [u8],
    secure: bool,
    store: &mut PathStore,
) -> Option<&'a [u8]> {
    if let Some(n) = super::audit::objsearch_orig(orig_name, q, secure, store) {
        return Some(n);
    }
    if let Some(from_env) = pre {
        preloads.ignored(orig_name, from_env, start::PRELOAD_MISSING);
        return None;
    }
    fail_loading(prog_name, orig_name, niji_ld::dlopen::FILE_MISSING)
}

/// Per-object start tables reserved together before inserting object `n`.
type StartTables<'a> = (
    &'a mut Table<niji_ld::reloc::Obj<'static>, INLINE>,
    &'a mut Table<FileId, INLINE>,
    &'a mut Table<(usize, usize), INLINE>,
    &'a mut Table<&'static [u8], INLINE>,
    &'a mut Table<usize, INLINE>,
);

#[inline]
fn reserve_start_tables((objs, ids, phdrs, paths, parent): StartTables<'_>, len: usize, name: &[u8]) {
    let grown = [parent.reserve(len), paths.reserve(len), ids.reserve(len), phdrs.reserve(len), objs.reserve(len)];
    if grown.iter().any(Result::is_err) {
        no_memory(name);
    }
}

/// Populate start node `k` and deliver `la_objopen` as soon as object `k` is mapped so subsequent
/// `la_objsearch` calls for `k`'s `DT_NEEDED` dependencies receive `k`'s initialized cookie.
#[inline]
fn audit_open_start(
    k: usize,
    o: &niji_ld::reloc::Obj<'_>,
    path: &'static [u8],
    is_interp: bool,
    prog: &niji_ld::reloc::Obj<'_>,
) {
    if super::audit::active() {
        audit_open_start_active(k, o, path, is_interp, prog);
    }
}

#[cold]
#[inline(never)]
fn audit_open_start_active(
    k: usize,
    o: &niji_ld::reloc::Obj<'_>,
    path: &'static [u8],
    is_interp: bool,
    prog: &niji_ld::reloc::Obj<'_>,
) {
    let l_name = if is_interp {
        interp_name(prog)
    } else if path.is_empty() {
        c"".as_ptr().expose_provenance()
    } else {
        path.as_ptr().expose_provenance()
    };
    let dynv = o.elf().find(elf::pt::DYNAMIC).map_or(0, |p| p.vaddr);
    let l_ld = usize::try_from(o.bias.wrapping_add(dynv)).unwrap_or(0);
    let node = dlopen::start_node(k, usize::try_from(o.bias).unwrap_or(0), l_name, l_ld, 0, 0);
    super::audit::objopen(k, node, 0);
}

/// Reuse `shared_libc` mapped by an audit module when it matches `(name, bare)`.
#[inline]
#[allow(clippy::indexing_slicing, reason = "caller reserves n + 1 entries in every per-object table")]
fn reuse_shared_libc(
    shared_libc: Option<super::audit::SharedLibc>,
    pre_relocated: &mut Option<usize>,
    (name, orig_name, bare): (&'static [u8], &'static [u8], bool),
    (q, n, add_edge): (usize, usize, bool),
    (objs, ids, phdrs, paths, parent): StartTables<'_>,
    keepable: &mut KeepSet,
    edge: &mut impl FnMut(usize, usize, &[u8]),
) -> bool {
    let Some(sl) = shared_libc else { return false };
    if pre_relocated.is_some() || !((bare && sl.obj.soname == Some(name)) || (!bare && sl.path == name)) {
        return false;
    }
    objs[n] = niji_ld::reloc::Obj { name: orig_name, ..sl.obj };
    ids[n] = sl.id;
    phdrs[n] = (sl.phdr, sl.phnum);
    paths[n] = sl.path;
    keepable.set(n);
    parent[n] = q;
    if add_edge {
        edge(q, n, orig_name);
    }
    audit_open_start(n, &objs[n], paths[n], false, &objs[0]);
    *pre_relocated = Some(n);
    true
}

/// Build the requester search chain from object `q` up to the program; returns the chain depth.
#[allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::too_many_arguments,
    reason = "caller bounds q < n and chain is reserved before each store"
)]
fn build_search_chain(
    objs: &Table<niji_ld::reloc::Obj<'static>, INLINE>,
    paths: &Table<&'static [u8], INLINE>,
    parent: &Table<usize, INLINE>,
    n: usize,
    q: usize,
    lib_path: Option<&'static [u8]>,
    name: &[u8],
    origin: Origin,
    prog_origin: &mut Option<Option<&'static [u8]>>,
    store: &mut PathStore,
    chain: &mut Table<Scope<'static>, INLINE>,
) -> usize {
    let (mut depth, mut k) = (0usize, q);
    loop {
        chain.reserve(depth + 1).unwrap_or_else(|_| no_memory(name));
        let d = &objs[k].dynm;
        // `ld.so --inhibit-rpath` matches the path the object was loaded by (the program's: empty).
        let loaded: &'static [u8] = if k == 0 { b"" } else { paths[k] };
        let (rpath, runpath) = (search_list(d, elf::dt::RPATH, loaded), search_list(d, elf::dt::RUNPATH, loaded));
        let dir = if k == 0 {
            // The program's is read only for a search that can expand it: a token in its
            // own lists, in LD_LIBRARY_PATH (expanded with the program's) or in the name.
            let token = |s: Option<&[u8]>| s.is_some_and(|s| s.contains(&b'$'));
            if token(rpath) || token(runpath) || token(lib_path) || name.contains(&b'$') {
                *prog_origin.get_or_insert_with(|| origin.dir(store))
            } else {
                None
            }
        } else {
            Some(loaded).filter(|p| !p.is_empty()).map(dir_of)
        };
        chain[depth] = Scope { rpath, runpath, origin: dir };
        depth += 1;
        // Each first requester was loaded before its object: the chain ends at the program.
        if k == 0 || depth > n {
            break;
        }
        k = parent[k];
    }
    depth
}

/// Publish each relocated start object's dynamic entries and apply RELRO protections.
fn publish_and_protect_start(
    objs: &[niji_ld::reloc::Obj<'static>],
    interp: Option<usize>,
    pre_relocated: Option<usize>,
    page: u64,
) {
    for (k, o) in objs.iter().enumerate() {
        if Some(k) != interp && Some(k) != pre_relocated {
            niji_ld::reloc::publish_dynamic(o, &mut ProcImage::eager());
        }
    }
    for (k, o) in objs.iter().enumerate() {
        if Some(k) != pre_relocated
            && niji_ld::reloc::protect_relro(core::slice::from_ref(o), &mut ProcImage::eager(), page).is_err()
        {
            fail_with(&[o.name, b": cannot protect the RELRO segment\n"], program::FAILURE);
        }
    }
}

/// The start once its objects are loaded: static TLS, versions, symbols, relocation, RELRO, the
/// initialisers and the program's entry. A frame of its own: its tables
/// are not on the stack while [`link`] searches for and opens the objects, the start's deepest call
/// chain, and `link`'s frame holds only the tables that loading needs. `keepable`: the bit set of
/// objects whose records can be kept (see [`link`]).
#[inline(never)]
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::too_many_arguments, clippy::too_many_lines)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn finish(
    prog: &start::Program, objs: &mut Table<niji_ld::reloc::Obj<'static>, INLINE>, n: usize,
    interp: Option<usize>, pre_relocated: Option<usize>, paths: &[&'static [u8]], ids: &[FileId],
    phdrs: &[(usize, usize)], maps: &[(usize, usize)], edges: &[(usize, usize)],
    keepable: KeepSet, cache: &search::LazyCache<'_>, preloads: &Preloads<'_>,
    env: &List<'_>, prog_name: &'static [u8], sp: usize, page: u64,
) -> ! {
    use niji_ld::reloc::{self, Obj, Objects};
    for (k, o) in objs[..n].iter().enumerate() {
        if Some(k) != interp {
            report_nonshared(o.elf(), o.name);
        }
    }
    // Static TLS of the initially loaded objects (D-27.20).
    let mut mods: Table<Option<Module>, INLINE> = Table::new(None);
    let mut placed: Table<Option<Placed>, INLINE> = Table::new(None);
    if mods.reserve(n).is_err() || placed.reserve(n).is_err() {
        no_memory(prog_name);
    }
    for (k, (m, o)) in mods.iter_mut().zip(&objs[..n]).enumerate() {
        if Some(k) == interp {
            continue;
        }
        *m = o.elf().find(niji_ld::elf::pt::TLS).map(|ph| Module::of(&ph));
        if m.is_some_and(|m| !ltls::image_in_load(o.elf(), &m)) {
            fail_with(&[o.name, b": the TLS image lies outside the object's segments\n"], program::FAILURE);
        }
    }
    let area = ltls::layout::<Native>(&mods[..n], &mut placed[..n], INITIAL_TAIL, surplus_bytes()).unwrap_or_else(|e| {
        let at = match e {
            ltls::TlsError::Align(k) | ltls::TlsError::Size(k) => k,
            _ => 0,
        };
        fail_with(&[objs.get(at).map_or(&b"?"[..], |o| o.name), b": malformed or too large TLS segment\n"], program::FAILURE)
    });
    // Room in every thread's dtv for the modules `dlopen` may add (DL-16d): address space only.
    let area = u64::try_from(ltls::MODULES_MAX).ok().and_then(|s| area.with_dtv_slots(s)).unwrap_or_else(|| fail_with(&[b"ld.so: the TLS area is too large\n"], program::FAILURE));
    // The objects ld.so exports (D-27.26): published before any object is relocated, so
    // a program's copy relocation of one reads its final value.
    let area_base = map_area(&area);
    __libc_stack_end.store(sp, Release);
    let rseq_size = register_rseq(area_base.wrapping_add(usize::try_from(area.tp).unwrap_or(0)));
    for (o, p) in objs[..n].iter_mut().zip(&placed[..n]) {
        o.tls = *p;
    }
    let objs = &objs[..n];
    rendezvous_start(objs, &paths[..n], interp, env.vdso.and_then(|v| usize::try_from(v).ok()).unwrap_or(0));
    if let Err(e) = reloc::check_versions(objs) {
        let by = |i: usize| objs.get(i).map_or(&b"?"[..], |o| o.name);
        match e {
            reloc::VersionError::NoVersions { by: b, file, version } => fail_with(&[file, b": version `", version, b"' not found (the object has no version information; required by ", by(b), b")\n"], program::FAILURE),
            reloc::VersionError::Missing { by: b, file, version } => fail_missing_version(objs, paths, b, file, version),
            reloc::VersionError::Elf(b, _) => fail_with(&[by(b), b": malformed version tables\n"], program::FAILURE),
        }
    }
    // The program's view: its canonical PLT entries define their functions.
    let view = |k: usize, o: &Obj<'static>| {
        let mut s = niji_ld::symbols::Object::new(o.dynm).unwrap_or_else(|_| fail_with(&[o.name, b": malformed symbol tables\n"], program::FAILURE));
        if k == 0 {
            s.mark_program();
        }
        s
    };
    // Each object's lookup view, built in its record when the arena has room for the records
    // (D-27.113: kept below, copying nothing), else in a table of its own (one
    // view inline: this frame does not carry room for views the records hold, whose stack pages
    // every start would touch). `ld.so` joins last when no object named it; its record is made at
    // adoption.
    let total = if interp.is_some() { n } else { n + 1 };
    let first_view = view(0, &objs[0]);
    let mut stack_syms: Table<niji_ld::symbols::Object<'static>, 1> = Table::new(first_view);
    let in_records = super::image::records_open(total);
    if in_records {
        for (k, o) in objs.iter().enumerate() {
            super::image::record_syms(k, if k == 0 { first_view } else { view(k, o) });
        }
    } else if stack_syms.reserve(n).is_ok() {
        for (s, (k, o)) in stack_syms.iter_mut().zip(objs.iter().enumerate()).skip(1) {
            *s = view(k, o);
        }
    } else {
        no_memory(prog_name);
    }
    let syms: &[niji_ld::symbols::Object<'static>] = match super::image::records_syms(n).filter(|_| in_records) {
        Some(s) => s,
        None => &stack_syms[..n],
    };
    let mut global: Table<usize, INLINE> = Table::new(0);
    if global.reserve(n).is_err() {
        no_memory(prog_name);
    }
    // The C library's private interface (NIJI_PRIVATE, D-27.22): a library from another
    // build is refused before any of its code runs or any relocation is applied.
    let early = start::private::find(objs, &syms[..n], interp, &LOADER_BUILD_TAG, |at, out| read_image(usize::try_from(at).unwrap_or(0), out)).unwrap_or_else(|e| {
        let (start::private::PrivateError::Mismatch(k) | start::private::PrivateError::Malformed(k)) = e;
        fail_with(&[objs.get(k).map_or(&b"?"[..], |o| o.name), e.message()], program::FAILURE)
    });
    for (k, g) in global.iter_mut().enumerate() {
        *g = k;
    }
    let set = Objects { objs, syms: &syms[..n], global: &global[..n] };
    // The start's lookups all search the global scope, whose order decides each unique name
    // (`ScopeOrder`): no table to fill, so no count of unique names can make the start fail.
    let mut unique = niji_ld::symbols::ScopeOrder;
    // Reverse load order, the interpreter left out: it relocated itself at its start.
    // Pass 1 across all objects before pass 2 runs any deferred IFUNC resolver, so a dependency's
    // resolver sees relocated GOT/PLT/COPY entries in earlier objects including the program.
    // One memo room for every object's passes, mapped only if an object uses it.
    let mut room = MemoMap::default();
    let mut memo = reloc::SymbolMemo::new(&mut room);
    let lazy_mode = if env.ld.bind_now || n >= super::dlopen::CAP { LazyMode::Eager } else { LazyMode::Start };
    let mut img = ProcImage::with_lazy(lazy_mode);
    let skip = |k: usize| Some(k) == interp || Some(k) == pre_relocated;
    let mut deferred_mask = 0u64;
    let mut deferred_hi = false;
    let mut relocated = Ok(());
    for k in (0..n).rev().filter(|&k| !skip(k)) {
        match reloc::relocate_first::<Native, _>(&set, k, &mut img, page, &mut unique, &mut memo) {
            Ok(false) => {}
            Ok(true) => {
                if let Some(bit) = u32::try_from(k).ok().and_then(|s| 1u64.checked_shl(s)) {
                    deferred_mask |= bit;
                } else {
                    deferred_hi = true;
                }
            }
            Err(error) => {
                relocated = Err(reloc::Failure { obj: k, error });
                break;
            }
        }
    }
    if relocated.is_ok() && (deferred_mask != 0 || deferred_hi) {
        relocated = relocate_start_deferred(
            &set, n, interp, pre_relocated, deferred_mask, deferred_hi, lazy_mode, &mut unique, &mut memo,
        );
    }
    drop(room);
    if let Err(f) = relocated {
        let name = objs.get(f.obj).map_or(&b"?"[..], |o| o.name);
        match f.error {
            reloc::RelocError::Undefined(sym) | reloc::RelocError::IndirectExternAccess(sym) => fail_with(&[name, b": ", f.error.message(), sym, b"\n"], program::FAILURE),
            e => fail_with(&[name, b": ", e.message()], program::FAILURE),
        }
    }
    publish_and_protect_start(objs, interp, pre_relocated, page);
    // D-21.6: asked for by the tunables, the shadow stack needs every start object marked; read while
    // the views are mapped.
    let shstk = super::entry::SHSTK_WANTED.load(Relaxed);
    let shstk_lock = if shstk == 0 { None } else { start_rare(objs, &syms[..n], sp, page, shstk) };
    // The program's headers are read here, before their views are unmapped below.
    debug::keep_copy(|| {
        reloc::relro_range(&objs[0], page).map_or((0, 0), |(at, len)| (usize::try_from(at).unwrap_or(0), usize::try_from(at.saturating_add(len)).unwrap_or(usize::MAX)))
    });
    // The images are copied after relocation: a `.tdata` word may hold a relocated address.
    let mut biases: Table<u64, INLINE> = Table::new(0);
    let mut hooks: Table<init::Hooks, INLINE> = Table::new(init::Hooks::default());
    if biases.reserve(n).is_err() || hooks.reserve(n).is_err() {
        no_memory(prog_name);
    }
    for (b, o) in biases.iter_mut().zip(objs) {
        *b = o.bias;
    }
    install_tls(&mods[..n], &biases[..n], &placed[..n], &area, area_base);
    // The interpreter, when in the list, ran its own start already: no hooks of its own here.
    for (i, (h, o)) in hooks.iter_mut().zip(objs).enumerate().filter(|&(i, _)| !skip(i)) {
        *h = init::hooks(&o.dynm, o.bias, i == 0);
    }
    // The cache, when a search read it, is no longer needed; the path store is kept: its paths are the
    // start-time link maps' names.
    let cache_map = cache.get().map_or((0, 0), |(f, _)| (f.as_ptr().expose_provenance(), f.len()));
    let preload_map = (preloads.file.as_ptr().expose_provenance(), preloads.file.len());
    // Each object's lookup view is kept with its bias as its record for the first `dlsym` or
    // `dlopen` (D-27.113; its reader is the view's own), with the arenas
    // its view's buffers are in. An object read from a whole-file view (released below) keeps none.
    // Without records the views were for the start alone: the records arena goes (D-27.124).
    if in_records {
        for k in (0..n).filter(|&k| keepable.has(k)) {
            super::image::record_keep(k, objs[k].bias);
        }
    } else {
        super::image::records_release();
    }
    drop(keepable);
    for &(at, len) in maps.iter().chain([&cache_map, &preload_map]).filter(|m| m.1 != 0) {
        unmap_view(at, len);
    }
    views_close();
    let words = |k: usize, o: &Obj<'_>| {
        let (phdr, phnum) = phdrs[k];
        [u64::try_from(phdr).unwrap_or(0), u64::try_from(phnum).unwrap_or(0), o.bias, ids[k].0, ids[k].1]
    };
    if n <= INLINE {
        for (k, (slot, o)) in START_OBJS.iter().zip(objs).enumerate() {
            slot.iter().zip(words(k, o)).for_each(|(w, v)| w.store(v, Relaxed));
        }
    } else {
        // More objects than the static records hold: all of them in a kept table instead.
        let mut rows: Table<[u64; 5], 0> = Table::new([0; 5]);
        rows.reserve(n).unwrap_or_else(|_| no_memory(prog_name));
        for (k, (row, o)) in rows.iter_mut().zip(objs).enumerate() {
            *row = words(k, o);
        }
        START_SPILL.keep(rows, n).unwrap_or_else(|_| no_memory(prog_name));
    }
    START_INTERP.store(interp.unwrap_or(usize::MAX), Relaxed);
    START_PAGE.store(page, Relaxed);
    START_N.store(n, Release);
    debug::consistent();
    super::audit::notify_consistent(0);
    if let Some(lock) = shstk_lock {
        // From here no frame older than this call returns: the initialisers and the program run on
        // the new shadow stack, and this function ends in the program-entry transfer.
        let _ =
            // UNSAFE(extern) SAFETY: called from the non-returning startup frame so the shadow-stack jump return is valid.
            unsafe { crate::arch::niji_machine_ld_shstk_enter(lock) };
    }
    let fini = run_init(&hooks[..n], edges, sp, early.map(|f| f.early_init), rseq_size);
    crate::arch::enter(sp, prog.entry, fini)
}

/// Pass 2 of start-time relocation: deferred IFUNC resolvers in reverse load order after every
/// start-time object has completed pass 1. Dependencies run first, then any program `COPY`
/// overlapping a dependency's IFUNC-initialized slot is refreshed, then the program runs.
/// Cold: skipped when no object defers an IFUNC.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "cold helper taking startup pass-2 state directly")]
fn relocate_start_deferred(
    set: &niji_ld::reloc::Objects<'_, 'static>, n: usize, interp: Option<usize>, pre_relocated: Option<usize>,
    deferred_mask: u64, deferred_hi: bool, lazy_mode: LazyMode,
    unique: &mut dyn niji_ld::symbols::UniqueRegistry, memo: &mut niji_ld::reloc::SymbolMemo<'_>,
) -> Result<(), niji_ld::reloc::Failure<'static>> {
    let needed = |k: usize| match u32::try_from(k).ok().and_then(|s| 1u64.checked_shl(s)) {
        Some(bit) => deferred_mask & bit != 0,
        None => deferred_hi,
    };
    let mut img = ProcImage::with_lazy(lazy_mode);
    super::dlopen::lazy::set_start_active(Some(set));
    let res = (|| {
        let mut dep_deferred = false;
        for k in (1..n).rev().filter(|&k| Some(k) != interp && Some(k) != pre_relocated) {
            if needed(k) {
                dep_deferred = true;
                niji_ld::reloc::relocate_deferred::<Native, _>(set, k, &mut img, unique, memo)
                    .map_err(|error| niji_ld::reloc::Failure { obj: k, error })?;
            }
        }
        if dep_deferred {
            niji_ld::reloc::refresh_ifunc_copies::<Native, _>(set, |d| Some(d) != interp && needed(d), &mut img, unique)
                .map_err(|error| niji_ld::reloc::Failure { obj: 0, error })?;
        }
        if n > 0 && Some(0) != interp && needed(0) {
            niji_ld::reloc::relocate_deferred::<Native, _>(set, 0, &mut img, unique, memo)
                .map_err(|error| niji_ld::reloc::Failure { obj: 0, error })?;
        }
        Ok(())
    })();
    super::dlopen::lazy::set_start_active(None);
    res
}

/// The start's rarely set byte `SHSTK_WANTED` is not 0: COMPAT-19's allowlist accepted a start
/// object (its stacks become executable now, before any initialiser), and the shadow-stack mode.
#[cold]
#[inline(never)]
fn start_rare(objs: &[niji_ld::reloc::Obj<'static>], syms: &[niji_ld::symbols::Object<'_>], sp: usize, page: u64, code: u8) -> Option<u64> {
    if code & EXEC_STACK_LISTED != 0 {
        listed_at_start(objs, syms, sp, page);
    }
    shstk_decide(objs, code & !EXEC_STACK_LISTED)
}


/// D-21.6: the lock mask to enable the shadow stack with when every start object in `objs` (the
/// program, its `DT_NEEDED` objects and the preloads, with `ld.so` and the C library) is marked for
/// it, in the mode kept as `code`; `None` when one is not. `ld.so` itself, when no object names it,
/// is the build's (marked and checked, D-X.164). Cold: reached only when the tunables ask.
#[cold]
#[inline(never)]
fn shstk_decide(objs: &[niji_ld::reloc::Obj<'static>], code: u8) -> Option<u64> {
    let m = niji_ld::shstk::mode_of(code)?;
    niji_ld::shstk::start_allowed::<Native>(objs.iter().map(|o| o.elf())).then(|| niji_ld::shstk::lock_mask(m))
}

/// `DT_DEBUG`: the dynamic entry the loader points at the debugger rendezvous.
const DT_DEBUG: u64 = 21;

/// A dependency named by a path that [`open_start`] would not use: opened and mapped whole, not
/// checked here (`map::load` checks it and reports why it is refused, `link` stops there).
/// Secure mode, an LD_PRELOAD name: each trusted directory itself, nothing else. Its path buffer is
/// in this rare call's frame, not in [`link`]'s, which every start's stack carries.
#[cold]
#[inline(never)]
fn trusted_search(name: &[u8], try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool) {
    let mut cand = PathBuf::default();
    search::trusted_dirs::<Native>(&mut |dir| {
        cand.clear();
        if cand.push(dir) && cand.push(b"/") && cand.push(name) && try_open(&mut cand, Via::Listed) {
            core::ops::ControlFlow::Break(())
        } else {
            core::ops::ControlFlow::Continue(())
        }
    });
}

#[cold]
#[inline(never)]
fn by_path(name: &[u8], prog_name: &[u8], checked: &mut Option<niji_ld::dlopen::Checked<'static>>) -> Found {
    *checked = None;
    // The string table entry is NUL-terminated in the mapped object.
    let (fd, at, file, id) = open_file(name.as_ptr().expose_provenance()).unwrap_or_else(|| fail_loading(prog_name, name, niji_ld::dlopen::FILE_MISSING));
    Found::View(fd, at, file, id)
}

/// Keep `m` (address, length; length 0: nothing to unmap) in the list of mappings `link` releases
/// after the start, whose first `*nm` entries are in use.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
fn keep_map(maps: &mut Table<(usize, usize), INLINE>, nm: &mut usize, m: (usize, usize), name: &[u8]) {
    if m.1 != 0 {
        maps.reserve(*nm + 1).unwrap_or_else(|_| no_memory(name));
        maps[*nm] = m;
        *nm += 1;
    }
}

/// The debugger rendezvous at the start ([`debug`]): link the start-time objects' link maps
/// in load order (the program `""`, the vDSO `linux-vdso.so.1` when `vdso` (`AT_SYSINFO_EHDR`) is
/// not 0, each other object by the path the start opened it by, `ld.so` at its place, or last when
/// no object named it, by the program's `PT_INTERP`): the order `dl_iterate_phdr` reports. Then
/// fill `_r_debug`, `DT_DEBUG` and call `r_brk` with `RT_ADD`. Before relocation: a program's `COPY`
/// of `_r_debug` then reads the filled structure. Pointer writes only: no allocation, no file read.
// Indices stay below `objs.len()` (== paths.len()). Run once, out of `link`'s line: `link`'s code
// stays as it was apart from the call.
#[allow(clippy::indexing_slicing)]
#[cold]
#[inline(never)]
fn rendezvous_start(
    objs: &[niji_ld::reloc::Obj<'static>],
    paths: &[&'static [u8]],
    interp: Option<usize>,
    vdso: usize,
) {
    let n = objs.len();
    let own_base = OWN_BASE.load(Relaxed);
    let empty = c"".as_ptr().expose_provenance();
    let ld_of = |o: &niji_ld::reloc::Obj<'_>| usize::try_from(o.bias.wrapping_add(o.elf().find(elf::pt::DYNAMIC).map_or(0, |p| p.vaddr))).unwrap_or(0);
    // The previous link map: its address (0: none yet) and its start-time index (None: the vDSO's).
    let mut prev: (usize, Option<usize>) = (0, None);
    let mut put = |k: usize, l_addr: usize, name: usize, l_ld: usize, modid: u32| {
        let at = dlopen::start_node(k, l_addr, name, l_ld, prev.0, modid);
        if at == 0 {
            return 0;
        }
        match prev {
            (0, _) => {}
            (_, Some(p)) => dlopen::link_next(p, at),
            (_, None) => debug::vdso_next(at),
        }
        prev = (at, Some(k));
        if k == 0 && vdso != 0 {
            let v = debug::vdso_node(vdso, at);
            dlopen::link_next(0, v);
            prev = (v, None);
        }
        at
    };
    let mut head = 0;
    for (k, o) in objs.iter().enumerate() {
        let name = if Some(k) == interp {
            interp_name(&objs[0])
        } else if k == 0 || paths[k].is_empty() {
            empty
        } else {
            paths[k].as_ptr().expose_provenance()
        };
        let modid = o.tls.map_or(0, |p| u32::try_from(p.module).unwrap_or(0));
        let at = put(k, usize::try_from(o.bias).unwrap_or(0), name, ld_of(o), modid);
        if k == 0 {
            head = at;
        }
    }
    if interp.is_none() {
        put(n, own_base, interp_name(&objs[0]), own_dynamic(own_base), 0);
    }
    let dt_debug = niji_ld::reloc::dynamic_word(&objs[0], DT_DEBUG).map_or(0, |w| usize::try_from(w).unwrap_or(0));
    debug::start(head, own_base, dt_debug);
    super::audit::notify_start_objs(n, interp.is_none());
}

/// `ld.so`'s `l_ld`: `base` plus its `PT_DYNAMIC`'s `p_vaddr`, read from its own mapped header table
/// as the `dl_iterate_phdr` walk reads it (no view, no parse: a few words per start); 0 when the
/// headers are malformed or name no `PT_DYNAMIC`.
fn own_dynamic(base: usize) -> usize {
    use niji_ld::elf::{EHDR_SIZE, PHDR_SIZE};
    let mut header = [0u8; EHDR_SIZE];
    read_image(base, &mut header);
    let Some((phoff, phnum)) = boot::own_headers(&header) else { return 0 };
    let table = base.wrapping_add(usize::try_from(phoff).unwrap_or(0));
    let mut ph = [0u8; PHDR_SIZE];
    for i in 0..phnum {
        read_image(table.wrapping_add(i.wrapping_mul(PHDR_SIZE)), &mut ph);
        let word = |o: usize| ph.get(o..o.saturating_add(8)).and_then(|b| <[u8; 8]>::try_from(b).ok()).map_or(0, u64::from_ne_bytes);
        if word(0) & 0xffff_ffff == u64::from(elf::pt::DYNAMIC) {
            return base.wrapping_add(usize::try_from(word(16)).unwrap_or(0));
        }
    }
    0
}

/// `ld.so`'s link map name: the program's `PT_INTERP` string in its memory image when a loaded
/// segment holds it, NUL-terminated; else `""`.
fn interp_name(prog: &niji_ld::reloc::Obj<'_>) -> usize {
    let empty = c"".as_ptr().expose_provenance();
    let Some(ph) = prog.elf().find(elf::pt::INTERP).filter(|ph| ph.filesz > 0) else { return empty };
    let end = ph.vaddr.saturating_add(ph.filesz);
    if !prog.elf().program_headers().any(|s| s.p_type == elf::pt::LOAD && s.vaddr <= ph.vaddr && end <= s.vaddr.saturating_add(s.filesz)) {
        return empty;
    }
    let Ok(at) = usize::try_from(prog.bias.wrapping_add(ph.vaddr)) else { return empty };
    let Ok(len) = usize::try_from(ph.filesz) else { return empty };
    let mut last = [0u8; 1];
    read_image(at.wrapping_add(len).wrapping_sub(1), &mut last);
    if last[0] == 0 { at } else { empty }
}

/// `DT_NEEDED` links one start holds without a mapping (more grow the table): twice [`INLINE`].
const EDGES_INLINE: usize = 2 * INLINE;

/// Where the program's `$ORIGIN` comes from ([`Origin::dir`]): the path it was run by (`ld.so
/// PROGRAM`, nonzero), else the file the kernel ran, read only when a search expands the token (a
/// program whose lists name no token never looks it up).
#[derive(Clone, Copy)]
pub(super) struct Origin {
    pub(super) path: usize,
}

impl Origin {
    /// The program's `$ORIGIN` (probed): kernel-started, the directory of the file
    /// the kernel ran (`/proc/self/exe`: absolute, symbolic links resolved), unknown when that cannot
    /// be read (then `LD_ORIGIN_PATH` stands in, as for any unknown origin); run by `ld.so PROGRAM`,
    /// the directory of the path as given, after the working directory when relative (as given when
    /// that cannot be read). Kept in `store`, so the paths found under it, which name their link maps,
    /// are absolute as the program's directory is. Cold: one system call, only for a search that
    /// expands a token.
    #[cold]
    #[inline(never)]
    fn dir(self, store: &mut PathStore) -> Option<&'static [u8]> {
        let mut out = PathBuf::default();
        if !program_origin(self.path, &mut out) {
            return None;
        }
        let kept = store.keep(out.as_bytes()).ok()?;
        // `dlopen` and `dlinfo` read the same directory: the store is never released.
        START_ORIGIN[0].store(kept.as_ptr().expose_provenance(), Relaxed);
        START_ORIGIN[1].store(kept.len(), Release);
        Some(kept)
    }
}

/// The program's `$ORIGIN` ([`Origin::dir`]'s rule) into `out` for a program run by the path at
/// `path` (`ld.so PROGRAM`; 0: started by the kernel). False when it is unknown. Shared by the
/// start and by `dlopen`'s and `dlinfo`'s first look at the program's scope, so both
/// see one directory.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn program_origin(path: usize, out: &mut PathBuf) -> bool {
    let mut buf = [0u8; search::PATH_MAX];
    let cap = i64::try_from(buf.len()).unwrap_or(0);
    out.clear();
    if path == 0 {
        let n =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `readlinkat(2)`.
            unsafe { niji_sys_readlinkat(AT_FDCWD, c"/proc/self/exe".as_ptr().cast(), buf.as_mut_ptr().cast(), cap) };
        // A full buffer may be a cut path; a relative one is not the kernel's.
        let exe = usize::try_from(n).ok().filter(|&n| n < buf.len()).and_then(|n| buf.get(..n)).filter(|p| p.first() == Some(&b'/'));
        return exe.is_some_and(|exe| out.push(dir_of(exe)));
    }
    let given = c_string(path);
    if given.first() != Some(&b'/') {
        // The getcwd system call's length counts the NUL; a directory it cannot reach is not absolute.
        let n =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `getcwd(2)`.
            unsafe { niji_sys_getcwd(buf.as_mut_ptr().cast(), cap) };
        if let Some(cwd) = usize::try_from(n).ok().and_then(|n| buf.get(..n.checked_sub(1)?)).filter(|c| c.first() == Some(&b'/')) {
            let cwd = if cwd == b"/" { &[][..] } else { cwd };
            if out.push(cwd) && out.push(b"/") && out.push(dir_of(given)) {
                return true;
            }
            out.clear();
        }
    }
    out.push(dir_of(given))
}

/// The objects program start preloads: the `LD_PRELOAD` names, then the preload
/// file's (ld.so(8) order; probed), each with whether it came from `LD_PRELOAD`. `ld.so --preload
/// LIST`'s names come after `LD_PRELOAD`'s, under its rule: program mode folds them into `env`
/// (`entry::fold_preload`), so an exec'd start pays nothing for the option.
pub(super) struct Preloads<'a> {
    pub(super) env: &'static [u8],
    pub(super) file: &'static [u8],
    pub(super) file_path: &'a [u8],
}

impl Preloads<'_> {
    pub(super) fn names(&self) -> impl Iterator<Item = (&'static [u8], bool)> {
        start::preload_names(self.env).map(|n| (n, true)).chain(start::preload_file_names(self.file).map(|n| (n, false)))
    }

    /// The "cannot be preloaded" diagnostic for `name` (from `LD_PRELOAD` or `--preload` when
    /// `from_env`: the option's names lie inside its part of the folded value).
    fn ignored(&self, name: &[u8], from_env: bool, reason: &[u8]) {
        let source = match (from_env, from_env && super::state::in_preload_option(name)) {
            (true, true) => b"--preload".as_slice(),
            (true, false) => start::PRELOAD_ENV,
            (false, _) => self.file_path,
        };
        for part in start::preload_ignored(name, source, reason) {
            write_all(2, part);
        }
    }
}

/// The start's failure for a `version` of `file` that `objs[b]` needs and `file` does not define: the
/// plain version error, or, when the requirer is a pinned library that is another C library's
/// ([`start::foreign_pinned`]), the text that says so. Failure-path only, so its path buffer is never
/// on a start's stack.
#[cold]
#[inline(never)]
fn fail_missing_version(
    objs: &[niji_ld::reloc::Obj<'static>], paths: &[&'static [u8]], b: usize, file: &[u8], version: &[u8],
) -> ! {
    let by = objs.get(b).map_or(&b"?"[..], |o| o.name);
    if start::foreign_pinned::<Native>(objs.get(b).and_then(|o| o.soname), file) {
        let mut dir = PathBuf::default();
        let dir: &[u8] = if search::own_lib(b"", &mut dir) { dir.as_bytes() } else { b"?" };
        let path = paths.get(b).copied().filter(|p| !p.is_empty()).unwrap_or(by);
        fail_with(&start::foreign_pinned_report(path, file, version, dir), 1);
    }
    fail_with(&[file, b": version `", version, b"' not found (required by ", by, b")\n"], 1)
}


#[cfg(test)]
mod tests {
    use super::KeepSet;

    /// no spec clause (start-time keepable bitset): `KeepSet` starts with bit 0 set without
    /// mapping, tracks inline and overflow bits past 64 and across bitmap growth, and leaves
    /// unset bits clear.
    #[test]
    fn keep_set_tracks_bits_past_64() {
        let mut ks = KeepSet::new();
        assert!(ks.has(0));
        assert!(!ks.has(1));
        assert!(!ks.has(64));
        assert_eq!(ks.hi_at, 0);

        let marks = [1usize, 63, 64, 65, 127, 128, 300, 1000, 33_000];
        for &k in &marks {
            ks.set(k);
        }
        assert!(ks.has(0));
        for &k in &marks {
            assert!(ks.has(k), "expected bit {k} set");
        }
        for k in [2usize, 62, 66, 126, 129, 299, 1001, 32_999, 33_001] {
            assert!(!ks.has(k), "expected bit {k} clear");
        }
    }
}
