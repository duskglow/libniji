//! `ld.so`'s `dlopen` (D-27.34). The C library's `dlopen` reaches [`entry`] through
//! `StartInfo::dlopen` with the name,
//! the mode and its caller's return address.
//!
//! * **State.** One [`Loader`] in a private anonymous mapping made at the first call (nothing at
//!   start: `link` only records a few words per object). It holds every object as the relocator
//!   sees it (the start-time objects read again from their memory images, as `link` read them),
//!   their lookup views, the link-map nodes (the public `struct link_map` prefix first), the global
//!   scope, and two arenas (paths, dependency lists) that grow by generations never moved
//!   ([`Arena`]). A new set is linked in with one Release
//!   store; `dlclose` ([`close_entry`]) unlinks what it unloads.
//! * **Locks.** The writer lock [`CALL`], re-entrant for its owner (a constructor may call
//!   `dlopen`), held for the whole call; inside it [`STATE`] while the call changes the loader's
//!   state, which `fork` waits for. `STATE` is released before any IFUNC resolver or
//!   constructor runs. Readers take neither (`super::readers`); the lock order is written at [`CALL`].
//! * **A new set.** The name is found (the caller's object as requester), every object of the set
//!   is opened, checked ([`niji_ld::dlopen::check`]), identified by (`st_dev`, `st_ino`) and
//!   mapped; versions are checked; pass 1 of the relocation resolves every reference of the whole
//!   set without running foreign code; only then pass 2 runs the IFUNC resolvers, the
//!   RELRO pages are protected, the set is published, and the constructors run in
//!   `init::init_order`. Any failure before publication unmaps every new object and leaves the
//!   loader as it was, with one dlerror text set.
//!
//! * **Unloading** (probe `== close`). `dlclose` drops one
//!   open; an object stays while it is initial, `nodelete`, open, pinned by a pending C++
//!   `thread_local` destructor ([`pin_entry`]), or reachable from such an object through its
//!   dependencies and its relocations' bindings ([`live_set`]). The others run their
//!   finalisers (the reverse of the constructor log; `DT_FINI_ARRAY` backwards, then `DT_FINI`)
//!   holding `CALL` only, still published; then they are unpublished under `STATE` and unmapped once
//!   every reader that may have seen them has left ([`reclaim`]); a slot is reused after that.
//!
//! * **Lazy binding** (start-time and `RTLD_LAZY`, D-27.121): eligible `JUMP_SLOT` entries wait for
//!   their first call ([`lazy`]); `LD_BIND_NOT` resolves on every call without updating the slot.

use super::table::{Arena, Gens, Grown, Spill, Wide, ZeroValid};
use super::{
    MAP_ANONYMOUS_I32, MAP_PRIVATE_I32, START_PAGE, c_string, dyn_string,
};
use crate::{conv, dlerr, raw, tb};
use core::cell::{Cell, UnsafeCell};
use core::ffi::c_void;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize};
use niji_ld::reloc::Obj;
use niji_ld::symbols::Object;
use niji_ld::tls as ltls;
use niji_ld::{init, map, search};

mod close;
mod load;
mod open;
mod state;
mod tables;

pub(super) use close::{close_address, fini_exit, pin_address};
pub(super) use load::stacks_executable_at_start;
pub(super) use state::start_scope;

use close::{reclaim, room_wait};
use open::{
    Env, free_slot, local_scope, look_up_origin, open_locked, origin_listed, pin_unique, scope_of,
    unwind_objects,
};
use state::{adopt_deps, adopt_start, file_id, start_arg};
use tables::{Recs, SHN_ABS, Uniq, Unique, objs_of, syms_of};

/// The object tables' entries in place (their generation 0: the link-map nodes in `ld.so`'s data,
/// the object records, the readers' table, the lock-held lists and the stack scratch). Past it each
/// table grows by generations ([`OBJ_GENS`]): memory is the
/// only bound on the objects a process holds. The start-time objects stay below it (the start
/// writes their nodes before any loader exists).
pub(super) const CAP: usize = 512;
/// Generations of the object tables past [`CAP`]: indices fit 32 bits (`CAP << OBJ_GENS` = 2^32,
/// past the mappings the kernel lets a process hold: every object takes two or more).
pub(super) const OBJ_GENS: usize = 23;
/// An object index as stored (dependency lists, the constructor log, roots); indices fit 32 bits.
fn ix32(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}
/// A stored index as an index.
fn ix(i: u32) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}
/// An index of a new object relative to its set's first, for `init::init_order`'s edges.
#[derive(Clone, Copy)]
struct Rel(u32);
impl From<Rel> for usize {
    fn from(r: Rel) -> usize {
        ix(r.0)
    }
}
/// One `dlopen` adds any number of new objects: its per-object tables
/// ([`Binds`], [`Ctors`], the pass-2 marks, the dependency edges and the init walk, the new TLS
/// modules) hold their first [`INLINE`] entries in place and spill to a mapping beyond that,
/// reserved before anything is published; the only failure left is that mapping's,
/// `<file>: cannot allocate memory`.
const NO_MEMORY: &[u8] = b": cannot allocate memory";
/// [`Found::Full`]'s text when an arena cannot grow (memory is the only bound).
const NO_ROOM: &[u8] = b"cannot allocate memory";
/// Dependency edges between one call's new objects held in place (a set of a few dozen objects
/// has a few hundred).
const EDGES_INLINE: usize = 256;
/// The path arena's bytes in place (its generation 0, in the loader's mapping); later generations
/// double, each mapped at its first use and never moved: the paths of every object the process holds
/// `l_name`, `dlpi_name` and `dli_fname` point into it.
const NAMES: usize = 128 * 1024;
/// Generations of the path arena past the one in place (its offsets fit 32 bits: 4 GiB of paths,
/// past the mappings the kernel lets a process hold for that many objects).
const NAMES_GENS: usize = 15;
type Names = Arena<u8, NAMES, NAMES_GENS>;
/// The dependency-list arena's entries in place (generation 0), then generations as for the paths:
/// every object's dependencies and recorded bindings, however many.
const DEPS: usize = 16 * 1024;
const DEPS_GENS: usize = 18;
type Deps = Arena<u32, DEPS, DEPS_GENS>;

const DT_SONAME: u64 = 14;
const DT_RPATH: u64 = 15;
const DT_RUNPATH: u64 = 29;
const S_IFMT: u32 = 0o170_000;
const S_IFDIR: u32 = 0o040_000;
const S_IFREG: u32 = 0o100_000;
const MAP_NORESERVE_I32: i32 = 0x4000;
const FUTEX_WAIT_PRIVATE: i64 = 128;
const FUTEX_WAKE_PRIVATE: i64 = 129;

/// One object's link map: `<link.h>`'s public `struct link_map` prefix, then libniji's own fields.
/// All-zero is a valid value (the loader's mapping starts zeroed).
#[repr(C)]
struct Node {
    /// `l_addr`: the load bias.
    l_addr: Cell<usize>,
    /// `l_name`: the NUL-terminated name (`""` for the program).
    l_name: Cell<usize>,
    /// `l_ld`: the run-time address of the dynamic section.
    l_ld: Cell<usize>,
    /// `l_next`: the next node, published with Release.
    l_next: AtomicUsize,
    /// `l_prev`.
    l_prev: AtomicUsize,
    /// TLS module ID (0: none), at `DEBUG_LM_MODID` (40) for `libthread_db.so.1`.
    tls_modid: AtomicU32,
    _modid_pad: u32,
    /// The file's identity (start-time program: `u64::MAX`).
    dev: Cell<u64>,
    ino: Cell<u64>,
    /// The mapped range [`lo`, `hi`): which object a caller address is in.
    lo: Cell<usize>,
    hi: Cell<usize>,
    /// Direct `dlopen` calls holding it (saturating, read by `dlclose`).
    opens: Cell<u32>,
    /// Pending C++ `thread_local` destructors of any thread registered with an address in it
    /// ([`pin_entry`], spec s1_2_c_6): it stays loaded while any is left.
    pins: Cell<u32>,
    /// Never unloaded (initial, `RTLD_NODELETE`, `DF_1_NODELETE`, or `opens` or `pins` saturated).
    nodelete: Cell<bool>,
    /// In the global scope.
    global: Cell<bool>,
    /// Its link-map namespace (D-27.110; 0 the base one): in the padding before `deps`.
    ns: Cell<u16>,
    /// Its dependencies (indices), a span of the dependency arena.
    deps: Cell<(u32, u32)>,
    /// Its path (a span of the path arena, NUL after it): `$ORIGIN` and messages.
    path: Cell<(u32, u32)>,
    /// Reserved capacity in the dependency arena for `binds` (fits in alignment padding before `fini`).
    binds_cap: Cell<u32>,
    /// Its finalisation words: `DT_FINI_ARRAY` address and length, `DT_FINI`.
    fini: Cell<[u64; 3]>,
    /// A `dlopen`ed object's read-only file mapping (address, length), which its `Obj` reads.
    file: Cell<(usize, usize)>,
    /// A `dlopen`ed object's reservation (base, span): what `dlclose` (and a failed attempt) unmaps.
    reserve: Cell<(u64, u64)>,
    /// A `dlopen`ed object: the root of the call that loaded it, whose local scope it was relocated
    /// with (`RTLD_NEXT` and `RTLD_DEFAULT` from it search that scope, probe P-5); itself once that
    /// root is unloaded.
    root: Cell<u32>,
    /// The objects its relocations bound to outside itself (indices), a span of the dependency
    /// arena: they stay loaded while it does (probe `== close` C-3).
    binds: Cell<(u32, u32)>,
    /// `dlclose` (or the exit) is running its finalisers.
    finalising: Cell<bool>,
    /// Unloaded: out of the chain, the scopes and the readers' table; its memory is
    /// unmapped and the slot reusable once `freed`.
    gone: Cell<bool>,
    freed: Cell<bool>,
    /// Reserved by an in-flight `dlopen` while Pass 2 IFUNC resolvers run outside `STATE`.
    loading: Cell<bool>,
}

/// The loader's state (module documentation). Every mutable field uses interior mutability so
/// writers hold `&Loader` (never `&mut Loader`), avoiding aliasing with lock-free readers.
#[repr(C)]
struct Loader {
    /// Objects loaded (`objs[..n]`, `syms[..n]` initialised).
    n: Cell<usize>,
    /// Entries of `global`.
    n_global: Cell<usize>,
    /// The start-time objects (`ld.so` included when it joined at adoption), and how many of them
    /// are global: the start's own global scope, `global[..n_start_global]`.
    n_start: Cell<usize>,
    n_start_global: Cell<usize>,
    /// The namespace's `STB_GNU_UNIQUE` table (plan §2): the first definition bound for a (name,
    /// version) is every later binding's.
    unique: UnsafeCell<Unique>,
    /// The namespace the `dlopen` or `dlmopen` in progress loads into (0 otherwise): the
    /// objects it matches by name or file are this namespace's and the shared ones ([`Loader::shared`]).
    space: Cell<u16>,
    /// `dlopen`ed objects whose constructors started, in that order (destructors run backwards).
    n_log: AtomicUsize,
    log: UnsafeCell<Spill<u32, CAP>>,
    global: UnsafeCell<Spill<usize, CAP>>,
    /// The link-map nodes: the first [`CAP`] in [`NODES`], then the directory of their
    /// later generations.
    nodes: Nodes,
    objs: Recs<Obj<'static>>,
    syms: Recs<Object<'static>>,
    /// The readers' table's generations past its static [`CAP`] entries (`super::readers`).
    readers: Gens<CAP, OBJ_GENS>,
    /// Objects every table and the scratch of `dlclose` and the exit have room for ([`grow_to`];
    /// below [`CAP`]: [`CAP`]).
    room: Cell<usize>,
    /// [`Scratch`]'s address once the count passed [`CAP`] (0: not made).
    scratch: Cell<usize>,
    /// Finalisers of a `dlclose` or the exit past a [`Finis`]'s [`CAP`] in place: entries
    /// `0..fin_top` belong to the calls in progress (nested by a destructor's `dlclose`, last in
    /// first out). Never moved: [`Finis::run`] reads them without the loader.
    fin: Grown<Fin, CAP, OBJ_GENS>,
    fin_top: Cell<usize>,
    /// The dependency lists (`Node::deps`, `Node::binds`) and the paths (`Node::path`): spans of
    /// arenas that grow by generations never moved ([`Arena`]); their tops are the attempt marks.
    deps: Deps,
    names: Names,
    /// The static surplus's places for `dlopen`ed modules (DL-16d).
    surplus: UnsafeCell<ltls::Surplus<super::Places>>,
    /// `__niji_thread_walk`'s address once looked up (0: not yet).
    thread_walk: Cell<usize>,
    /// The C library's object index once the first load into a namespace other than the base one
    /// looked it up (0: not yet, or none; index 0 is the program): [`Loader::shared`].
    libc: Cell<usize>,
    /// `__niji_owner_unload`'s address once looked up (0: not yet).
    owner_unload: Cell<usize>,
    /// The TLS module IDs of `dlopen`ed modules (an unloaded module's ID is reused).
    ids: UnsafeCell<ltls::ModuleIds>,
    /// The free bits of module IDs past the ones `ids` holds, grown by
    /// the `dlopen` that takes such an ID ([`tls_room_past`]).
    ids_more: UnsafeCell<Wide<u64>>,
    /// Unloaded objects still mapped: (index, whether the reader parity flipped since it was
    /// unpublished; [`reclaim`]).
    n_retired: Cell<usize>,
    retired: UnsafeCell<Spill<(u32, bool), CAP>>,
    /// Freed slots below `n` (unloaded, unmapped, their grace period over): a new set that fits in
    /// a run of them goes there instead of the top ([`settle`]).
    holes: Cell<usize>,
    /// Count of slots currently reserved in flight (`loading == true`) during Pass 2 IFUNC resolution.
    n_loading: Cell<usize>,
    /// A set went below the top at least once: index order is no longer load order, so the chain's
    /// tail is found by walking it ([`chain_tail`]).
    reordered: Cell<bool>,
    /// Monotonic counter incremented on every set publication (detects nested Pass 2 publications).
    publish_seq: Cell<u64>,
    /// Monotonic non-zero tag assigned to each `load_set` attempt's pending `STB_GNU_UNIQUE` rows.
    unique_tag: Cell<u64>,
    /// The program's `$ORIGIN` ([`program_origin`]): `origin[..origin_len]`, published
    /// once (`origin_len` 0: not known); `origin_tried` once looked up.
    origin_tried: Cell<bool>,
    origin_len: AtomicUsize,
    origin: UnsafeCell<[u8; search::PATH_MAX]>,
}

/// One finaliser entry of a [`Finis`] past its [`CAP`] in place.
#[derive(Clone, Copy)]
#[repr(C)]
struct Fin {
    call: [u64; 3],
    range: (usize, usize),
    idx: u32,
}
impl ZeroValid for Fin {}

/// The scratch of the calls that run past [`CAP`] objects (`dlclose`'s live set and unload list, the
/// exit's order, a new set's scope, `dlsym`'s scope), in a mapping of its own made by the `dlopen`
/// that first passes [`CAP`] and sized by every `dlopen` that grows the count ([`grow_to`]), so
/// `dlclose` and the exit never allocate. Within [`CAP`] the stack arrays serve, as before. Taken
/// only by the lock holder, non-recursively ([`with_scratch_mut`]).
struct Scratch {
    keep: Wide<bool>,
    stack: Wide<u32>,
    set: Wide<bool>,
    out: Wide<u32>,
    local: Wide<u32>,
    scope: Wide<usize>,
    seen: Wide<bool>,
    pos: Wide<u32>,
    unit: Wide<u32>,
    rank: Wide<u32>,
    logged: Wide<u32>,
    order: Wide<u32>,
    walk: Wide<init::ExitWalk>,
}

impl Scratch {
    fn reserve(&mut self, n: usize) -> bool {
        self.keep.reserve(n) && self.stack.reserve(n) && self.set.reserve(n) && self.out.reserve(n) && self.local.reserve(n) && self.scope.reserve(n) && self.seen.reserve(n) && self.pos.reserve(n) && self.unit.reserve(n) && self.rank.reserve(n) && self.logged.reserve(n) && self.order.reserve(n) && self.walk.reserve(n)
    }
}

/// Run `f` with the loader's [`Scratch`] (`None` while the count never passed [`CAP`]). The caller
/// holds `STATE` and calls this non-recursively, before any foreign code runs, so the borrow ends
/// when `f` returns.
fn with_scratch_mut<R>(l: &Loader, f: impl FnOnce(Option<&mut Scratch>) -> R) -> R {
    let at = l.scratch.get();
    if at == 0 {
        return f(None);
    }
    // UNSAFE(slice): the loader's scratch in its own mapping.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a private read-write mapping of `size_of::<Scratch>()` bytes, page
    // aligned, made by `grow_to` and never unmapped; all-zero is a valid `Scratch` (empty buffers).
    // Only the `STATE` lock holder calls this, non-recursively, and the borrow ends when `f` returns.
    let s = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<Scratch>(at) };
    f(Some(s))
}

/// Scope entries kept on the stack for `dlsym` and lazy binding before spilling to [`Scratch`].
const SMALL_SCOPE: usize = 32;

/// Ensure [`Scratch::scope`] and [`Scratch::local`] hold at least `n` entries when `n` exceeds
/// [`SMALL_SCOPE`]. Called under `STATE`.
#[cold]
#[inline(never)]
fn ensure_scope_scratch(l: &Loader, n: usize) -> bool {
    if n <= SMALL_SCOPE {
        return true;
    }
    if l.scratch.get() == 0 {
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
        let Ok(at) = raw::mmap(0, size_of::<Scratch>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0) else {
            return false;
        };
        l.scratch.set(at);
    }
    with_scratch_mut(l, |s| s.is_some_and(|s| s.scope.reserve(n) && s.local.reserve(n)))
}

/// `n` entries of scratch filled with `fill`: `inline` (the stack array within [`CAP`]) when it holds
/// them, else the loader's reserved buffer; empty when neither has the room (not reached: every
/// `dlopen` that grows the count reserves it first).
fn room<'a, T: ZeroValid>(inline: &'a mut [T], wide: Option<&'a mut Wide<T>>, n: usize, fill: T) -> &'a mut [T] {
    let s = if n <= inline.len() { inline.get_mut(..n) } else { wide.and_then(|w| w.slice_mut(n)) };
    let s = s.unwrap_or(&mut []);
    s.fill(fill);
    s
}

/// The loader's address (0: not made yet).
static LOADER: AtomicUsize = AtomicUsize::new(0);

const NODE_WORDS: usize = CAP * size_of::<Node>() / 8;
const _: () = assert!(size_of::<Node>().is_multiple_of(8) && core::mem::align_of::<Node>() <= 64);

/// Entries of `ld.so`'s table of thread-local modules ([`thread_mods_head`]) held before the nodes.
pub(super) const MODS_HEAD: usize = 16;
const _: () = assert!((MODS_HEAD * 5 * 8).is_multiple_of(64));

/// The storage of every link-map node: in `ld.so`'s own zero-filled data rather than in the
/// loader's mapping, so the start fills the start-time objects' public `struct link_map` prefix
/// ([`start_node`]) for the debugger rendezvous before any `dlopen`, and a node's address (an
/// object's handle and link map) is the same from the start to the exit. Only the pages the start
/// writes are touched (a node is under 200 bytes). The first [`MODS_HEAD`] entries of the
/// thread-local module table come first: the build places this table first in `ld.so`'s `.lbss`,
/// on the page the end of `.bss` already shares, so a start writes its first nodes and its first
/// thread-local modules there, not on new pages.
#[repr(C, align(64))]
struct NodeSpace {
    mods: [[AtomicU64; 5]; MODS_HEAD],
    nodes: [AtomicU64; NODE_WORDS],
}

static NODES: NodeSpace = NodeSpace { mods: [const { [const { AtomicU64::new(0) }; 5] }; MODS_HEAD], nodes: [const { AtomicU64::new(0) }; NODE_WORDS] };

/// Node 0's address (64-byte aligned); node `i` is `size_of::<Node>()` bytes further per index.
fn nodes_base() -> usize {
    core::ptr::from_ref(&NODES.nodes).expose_provenance()
}

/// The first [`MODS_HEAD`] entries of `ld.so`'s table of thread-local modules (`super::thread_mod`).
// TIER(none; table accessor): returns the fixed inline prefix of the TLS module table.
pub(super) fn thread_mods_head() -> &'static [[AtomicU64; 5]; MODS_HEAD] {
    &NODES.mods
}

const _: () = {
    assert!(size_of::<Node>() == 184);
    assert!(core::mem::offset_of!(Node, tls_modid) == niji_rt::thread::DEBUG_LM_MODID);
};

/// The nodes in [`NODES`] (generation 0), for [`Nodes`] and the start.
fn gen0_nodes() -> &'static [Node; CAP] {
    // UNSAFE(slice): the link-map nodes in `ld.so`'s data.
    #[allow(unsafe_code)]
    // SAFETY: NODES.nodes is a zero-filled, 64-byte aligned array of CAP Nodes (all-zero is a valid
    // Node; every field uses interior mutability `Cell`/`AtomicUsize`, so a shared reference never
    // aliases lock-free readers reading published fields).
    unsafe { &*core::ptr::with_exposed_provenance::<[Node; CAP]>(nodes_base()) }
}

/// The loader's view of the link-map nodes: the first [`CAP`] in
/// [`NODES`], then generations never moved ([`Gens`]), so a node's address (a handle, a link map)
/// stays valid for the process. Accessed only via shared `&Node` references (interior mutability)
/// so writers under `STATE` never alias lock-free readers. All-zero is the view with no later
/// generation.
#[repr(C)]
struct Nodes {
    gens: Gens<CAP, OBJ_GENS>,
}

impl Nodes {
    /// Node `i`'s address, 0 when its generation is not mapped.
    fn addr(&self, i: usize) -> usize {
        self.gens.at(nodes_base(), size_of::<Node>(), i)
    }

    /// The index of the node at `addr`.
    fn index_of(&self, addr: usize) -> Option<usize> {
        self.gens.index(nodes_base(), size_of::<Node>(), addr)
    }

    /// Room for nodes `0..len`.
    fn reserve(&self, len: usize) -> bool {
        len <= CAP || self.gens.reserve(size_of::<Node>(), len)
    }

    fn get(&self, i: usize) -> Option<&Node> {
        if i < CAP {
            return gen0_nodes().get(i);
        }
        let at = self.addr(i);
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): one node of a mapped generation.
        #[allow(unsafe_code)]
        // SAFETY: `at` is node `i` of a generation `reserve` mapped (read-write, page aligned, never
        // unmapped; a node is 184 bytes, so every one is 8-byte aligned); all-zero is a valid Node;
        // every field uses interior mutability, so shared references never alias lock-free readers.
        Some(unsafe { &*core::ptr::with_exposed_provenance::<Node>(at) })
    }

    /// Nodes `0..n` in order (as far as they are mapped).
    fn upto(&self, n: usize) -> impl Iterator<Item = &Node> + '_ {
        (0..n).map_while(|i| self.get(i))
    }
}

impl core::ops::Index<usize> for Nodes {
    type Output = Node;
    // Past every mapped node: the array's bounds check, as when the nodes were one array.
    #[allow(clippy::indexing_slicing)]
    fn index(&self, i: usize) -> &Node {
        match self.get(i) {
            Some(n) => n,
            None => &gen0_nodes()[i],
        }
    }
}

/// The name the start gave start-time object `k`'s link map ([`start_node`]), 0 when it linked none.
pub(super) fn start_name(k: usize) -> usize {
    if k >= CAP {
        return 0;
    }
    let at = nodes_base().wrapping_add(k.wrapping_mul(size_of::<Node>())).wrapping_add(core::mem::offset_of!(Node, l_name));
    // UNSAFE(slice): one word of a start-time node in `ld.so`'s data.
    #[allow(unsafe_code)]
    // SAFETY: `k < CAP`: the word is inside NODES.nodes (aligned: a usize field of a Node). The start wrote
    // it before any reader or `dlopen` ran, and nothing writes it again (`adopt_start` keeps a
    // linked node's prefix; slots are reused only past the start-time objects).
    unsafe { core::ptr::with_exposed_provenance::<usize>(at).read() }
}

/// The start's link map of start-time object `k` ([`super::link`], before any `dlopen`, one
/// thread): its public prefix, with `l_prev` = `prev` (the previous link map's address, 0 for the
/// program's) and no `l_next` yet ([`link_next`]). `name` is a NUL-terminated string kept for the
/// process's lifetime. The node's address, or 0 when `k` is past the nodes ([`CAP`]).
pub(super) fn start_node(k: usize, l_addr: usize, name: usize, l_ld: usize, prev: usize, tls_modid: u32) -> usize {
    let Some(node) = gen0_nodes().get(k) else { return 0 };
    node.l_addr.set(l_addr);
    node.l_name.set(name);
    node.l_ld.set(l_ld);
    node.l_prev.store(prev, Relaxed);
    node.l_next.store(0, Relaxed);
    node.tls_modid.store(tls_modid, Release);
    core::ptr::from_ref(node).expose_provenance()
}

/// Link `next` after start-time node `k` ([`super::link`], one thread).
pub(super) fn link_next(k: usize, next: usize) {
    if let Some(p) = gen0_nodes().get(k) {
        p.l_next.store(next, Release);
    }
}

/// The permanent address of start-time node `k` (its handle and link map), or `0` when `k >= CAP`.
pub(super) fn start_node_address(k: usize) -> usize {
    gen0_nodes().get(k).map_or(0, |n| core::ptr::from_ref(n).expose_provenance())
}

/// The start-time object index of `handle` in generation 0 (`NODES`), or `None`.
pub(super) fn start_handle_index(handle: usize) -> Option<usize> {
    let base = nodes_base();
    let step = size_of::<Node>();
    let off = handle.checked_sub(base)?;
    if !off.is_multiple_of(step) {
        return None;
    }
    let i = off.checked_div(step)?;
    (i < CAP).then_some(i)
}

/// A futex mutex re-entrant for its owner: `word` 0 free, 1 held, 2 held with waiters; the
/// holder's thread pointer and depth are written by the holder only.
struct Reentrant {
    word: AtomicU32,
    owner: AtomicUsize,
    depth: AtomicUsize,
}

impl Reentrant {
    const fn new() -> Reentrant {
        Reentrant { word: AtomicU32::new(0), owner: AtomicUsize::new(0), depth: AtomicUsize::new(0) }
    }

    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn futex(&self, op: i64, val: u32) {
        let addr = self.word.as_ptr().cast::<c_void>();
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `futex(2)`.
            unsafe { crate::ffi_sys::niji_sys_futex(addr, op, i64::from(val), core::ptr::null(), core::ptr::null_mut(), 0) };
    }

    fn lock(&self) {
        let me = tb::tp();
        if self.owner.load(Relaxed) == me {
            self.depth.store(self.depth.load(Relaxed).saturating_add(1), Relaxed);
            return;
        }
        if let Err(mut c) = self.word.compare_exchange(0, 1, Acquire, Relaxed) {
            if c != 2 {
                c = self.word.swap(2, Acquire);
            }
            while c != 0 {
                self.futex(FUTEX_WAIT_PRIVATE, 2);
                c = self.word.swap(2, Acquire);
            }
        }
        self.owner.store(me, Relaxed);
        self.depth.store(1, Relaxed);
    }

    fn unlock(&self) {
        let d = self.depth.load(Relaxed).saturating_sub(1);
        self.depth.store(d, Relaxed);
        if d != 0 {
            return;
        }
        self.owner.store(0, Relaxed);
        if self.word.swap(0, Release) == 2 {
            self.futex(FUTEX_WAKE_PRIVATE, 1);
        }
    }

    /// Whether the calling thread holds the lock (at any depth).
    fn held_by_caller(&self) -> bool {
        self.owner.load(Relaxed) == tb::tp()
    }

    /// In a `fork` child, whose only thread is the caller: free the lock when another thread (one
    /// that does not exist here) held it; the caller's own hold stays.
    fn reset_in_child(&self) {
        if self.owner.load(Relaxed) != tb::tp() {
            self.owner.store(0, Relaxed);
            self.depth.store(0, Relaxed);
            self.word.store(0, Relaxed);
        }
    }
}

// Lock order: the loader's writer lock [`CALL`] -> its state lock [`STATE`] -> the thread-list
// lock (`thread::list_lock`) -> the loader arena's lock (dynamic TLS blocks; the dlerror records
// take none) -> the C library's
// internal locks (heap, stdio, ...). A constructor runs holding `CALL` only, so it may call
// `malloc`, stdio, `pthread_create` and the loader itself (both locks are re-entrant); `fork`'s
// prepare step takes `STATE` before every library lock (`crate::fork::lock_all`). Readers take no
// lock (`super::readers`). Checked by crates/ld/tests/dlopen_concurrent.rs (constructors that call
// into the library and the loader; `fork` during another thread's `dlopen`).

/// The writer lock: held for a whole `dlopen` call, constructors included, so `dlopen`s run one at
/// a time (probe P-8: a second thread's `dlopen` waits for the first's constructors).
static CALL: Reentrant = Reentrant::new();
/// The state lock: held (inside `CALL`) only while a call changes the loader's state, which runs
/// no foreign code but IFUNC resolvers. `fork` takes it, so a child never sees half a change, and
/// never waits for a constructor (probe P-9: `fork` returns while another thread's constructor
/// runs, and the child can `dlopen`).
static STATE: Reentrant = Reentrant::new();

pub(super) mod dladdr;
pub(super) mod dlsym;
pub(super) mod lazy;

/// One reader's view of the published objects (plan §4 `read_section`, D-27.1, D-27.30). It reads
/// only what publication made final: the chain (`l_next`, Acquire), and each published node's
/// range, names and path, object and symbol tables, all written before the Release store that
/// linked them and not written again until the slot is reused (a failed attempt rewrites only
/// unpublished indices). `dlclose` ([`unload`]) unlinks a node by storing its predecessor's
/// `l_next` and leaves the node's own `l_next`, range and path as they were, so a reader standing
/// on it walks on to the live chain; the slot is reused only after every reader counted before
/// the unlink has left ([`reclaim`]). It never forms a reference to the [`Loader`] or a [`Node`],
/// whose other fields (`opens`, `global`, `gone`) the writer may change under the lock.
pub(super) struct View {
    at: usize,
}

/// Run `f` over the published objects without the writer lock (D-27.1), counted as a reader in
/// [`readers::read_section`](super::readers::read_section): nothing it may reach is
/// unmapped or its slot reused before it leaves. `f` must not wait for another thread. The process's
/// first loader call builds the loader's state under [`STATE`] (the lock every state change holds;
/// taking it without [`CALL`] keeps the lock order, as `fork` does); `None` when it cannot be
/// built, or when the calling thread holds [`STATE`] (a signal handler that interrupted the first
/// `dlopen` while it builds the state), whose re-entrant hold must not build a second one.
pub(super) fn read_section<R>(f: impl FnOnce(&View) -> R) -> Option<R> {
    let mut at = LOADER.load(Acquire);
    if at == 0 {
        if STATE.owner.load(Relaxed) == tb::tp() {
            return None;
        }
        STATE.lock();
        let made = loader().is_some();
        STATE.unlock();
        at = LOADER.load(Acquire);
        if !made || at == 0 {
            return None;
        }
    }
    Some(super::readers::read_section(|_| f(&View { at })))
}

/// [`View::find`] for a caller already inside a read section (`dl_iterate_phdr` in chain order):
/// `None` also when no loader state exists (nothing went below the top then).
pub(super) fn chain_find(pred: impl FnMut(usize) -> bool) -> Option<usize> {
    let at = LOADER.load(Acquire);
    if at == 0 {
        return None;
    }
    View { at }.find(pred)
}

impl View {
    /// Node `i`'s address (the handle and link map of object `i`): below [`CAP`] in [`NODES`], else
    /// one directory load (0: not mapped).
    #[inline(always)]
    pub(super) fn node_addr(&self, i: usize) -> usize {
        Gens::<CAP, OBJ_GENS>::at_in(self.node_dir(), nodes_base(), size_of::<Node>(), i)
    }

    /// Node `i`'s address, `None` when its generation is not mapped (within [`CAP`], no test).
    #[inline(always)]
    fn node_of(&self, i: usize) -> Option<usize> {
        if i < CAP {
            return Some(nodes_base().wrapping_add(i.wrapping_mul(size_of::<Node>())));
        }
        Some(self.node_addr(i)).filter(|&a| a != 0)
    }

    /// The address of the nodes' directory of later generations.
    fn node_dir(&self) -> usize {
        self.at.wrapping_add(core::mem::offset_of!(Loader, nodes))
    }

    /// The index of the node at `addr` outside generation 0, by the directory.
    #[inline(never)]
    fn index_past(&self, addr: usize) -> Option<usize> {
        Gens::<CAP, OBJ_GENS>::index_in(self.node_dir(), nodes_base(), size_of::<Node>(), addr)
    }

    /// The program's `$ORIGIN` once published ([`look_up_origin`]), else `None`.
    pub(super) fn program_origin(&self) -> Option<&'static [u8]> {
        let len_at = self.at.wrapping_add(core::mem::offset_of!(Loader, origin_len));
        // UNSAFE(slice): the published origin length in the loader's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: `self.at` is the loader's mapping, never unmapped; the field is an aligned AtomicUsize.
        let len = unsafe { &*core::ptr::with_exposed_provenance::<AtomicUsize>(len_at) }.load(Acquire);
        if len == 0 {
            return None;
        }
        let at = self.at.wrapping_add(core::mem::offset_of!(Loader, origin));
        // UNSAFE(slice): the published origin bytes in the loader's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: the first `len` bytes were written before `origin_len` was stored (Release, read
        // above with Acquire) and are never written again; the mapping is never unmapped.
        Some(unsafe { conv::bytes_at(at, len) })
    }

    /// A published, final field of node `i` (`off` from [`core::mem::offset_of`]).
    fn field<T: Copy + Default>(&self, i: usize, off: usize) -> T {
        let Some(node) = self.node_of(i) else { return T::default() };
        let at = node.wrapping_add(off);
        // UNSAFE(slice): one field of a published node in the loader's own mapping.
        #[allow(unsafe_code)]
        // SAFETY: `i` came from the published chain: the node is in `ld.so`'s data or a generation
        // mapped before its publication, never unmapped (0 is no node: refused); `off` is a field's offset (aligned for `T`); the field was written before
        // the node's publication and not again (`unload` keeps it) until `reclaim` reuses the slot
        // after this counted reader has left, so this read does not race with the writer.
        unsafe { core::ptr::with_exposed_provenance::<T>(at).read() }
    }

    /// The next published node after `i` (0: none); the vDSO's link map, which is no node, is
    /// stepped over.
    fn next(&self, i: usize) -> usize {
        let Some(node) = self.node_of(i) else { return 0 };
        let at = node.wrapping_add(core::mem::offset_of!(Node, l_next));
        // UNSAFE(slice): the atomic `l_next` word of a published node.
        #[allow(unsafe_code)]
        // SAFETY: as in `field`; an atomic may be read while the writer stores it.
        let next = unsafe { &*core::ptr::with_exposed_provenance::<AtomicUsize>(at) };
        super::debug::past_vdso(next.load(Acquire))
    }

    /// The first published object, in chain order, for which `pred` holds.
    pub(super) fn find(&self, mut pred: impl FnMut(usize) -> bool) -> Option<usize> {
        let found = self.find_base(&mut pred);
        if found.is_some() || super::debug::spaces_made() == 0 {
            return found;
        }
        self.find_spaces(&mut pred)
    }

    /// The chains of the namespaces past the base one, in id order.
    #[cold]
    #[inline(never)]
    fn find_spaces(&self, pred: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        (1..=super::debug::spaces_made()).find_map(|k| {
            let head = super::debug::space(k).filter(|s| !s.is_audit()).map_or(0, super::debug::Space::head);
            if head == 0 { None } else { self.find_past(head, pred) }
        })
    }

    /// [`View::find`] over the base namespace's chain.
    fn find_base(&self, pred: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        let first = nodes_base();
        let mut i = 0usize;
        // Generation 0 as before: the index is bounded by CAP where it is decoded, so the node reads
        // in `pred` and `next` need no test of their own; the first node past it continues in
        // `find_past`. Every published object once (a chain longer than the indices is no chain
        // of ours).
        for _ in 0..CAP {
            if pred(i) {
                return Some(i);
            }
            let next = self.next(i);
            if next == 0 {
                return None;
            }
            let k = next.wrapping_sub(first).checked_div(size_of::<Node>())?;
            if next < first || k >= CAP {
                return self.find_past(next, pred);
            }
            // `k < CAP` already; the mask (CAP is a power of two) is what lets the compiler drop
            // the node reads' own `i < CAP` tests (it folds the test above into one on the byte
            // offset and loses the index's bound): one `and` a step instead of a compare and a merge.
            const { assert!(CAP.is_power_of_two()) };
            i = k & CAP.wrapping_sub(1);
        }
        None
    }

    /// [`View::find`] from the node at `next` on, once the walk left generation 0.
    #[cold]
    #[inline(never)]
    fn find_past(&self, mut next: usize, pred: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        let first = nodes_base();
        // A chain of distinct nodes holds at most the nodes the mapped generations have: a longer
        // walk decoded a wrong node and ends here, not after 2^32 steps. A generation mapped during
        // the walk raises the bound before it ends (its nodes may be on the chain now).
        // Counted from here: `find` hands over at the first node outside generation 0, and the
        // chain may come back to generation 0 after it.
        let mut bound = Gens::<CAP, OBJ_GENS>::mapped_in(self.node_dir());
        let mut steps = 0usize;
        loop {
            if steps >= bound {
                let now = Gens::<CAP, OBJ_GENS>::mapped_in(self.node_dir());
                if now <= bound {
                    return None;
                }
                bound = now;
            }
            steps = steps.wrapping_add(1);
            let off = next.wrapping_sub(first);
            let i = if next >= first && off < CAP.wrapping_mul(size_of::<Node>()) {
                off.checked_div(size_of::<Node>())?
            } else {
                self.index_past(next)?
            };
            if pred(i) {
                return Some(i);
            }
            next = self.next(i);
            if next == 0 {
                return None;
            }
        }
    }

    /// Object `i`'s mapped range [lo, hi).
    /// Node `i`'s link-map namespace (`dlinfo(RTLD_DI_LMID)`).
    pub(super) fn ns(&self, i: usize) -> u16 {
        self.field(i, core::mem::offset_of!(Node, ns))
    }

    pub(super) fn range(&self, i: usize) -> (usize, usize) {
        (self.field(i, core::mem::offset_of!(Node, lo)), self.field(i, core::mem::offset_of!(Node, hi)))
    }

    /// `l_name` of object `i`.
    pub(super) fn l_name(&self, i: usize) -> usize {
        self.field(i, core::mem::offset_of!(Node, l_name))
    }

    /// Object `i`'s path (NUL-terminated in the path arena) as an address and a length; (0, 0)
    /// when unknown.
    pub(super) fn path(&self, i: usize) -> (usize, usize) {
        let (a, b): (u32, u32) = self.field(i, core::mem::offset_of!(Node, path));
        if b == 0 {
            return (0, 0);
        }
        let names = self.at.wrapping_add(core::mem::offset_of!(Loader, names));
        let at = Names::addr_in(names, usize::try_from(a).unwrap_or(usize::MAX));
        if at == 0 {
            return (0, 0);
        }
        (at, usize::try_from(b).unwrap_or(0))
    }

    /// Object `i` as the relocator saw it.
    pub(super) fn obj(&self, i: usize) -> Option<&Obj<'static>> {
        let at = Recs::<Obj<'static>>::addr_in(self.at.wrapping_add(core::mem::offset_of!(Loader, objs)), i);
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): a published object record in the loader's mapping or a generation of it.
        #[allow(unsafe_code)]
        // SAFETY: `i` came from the published chain, so record `i` (in place below CAP, else in a
        // generation mapped before it was written, never moved or unmapped) was initialised before
        // the Release store that published it and is not written again until the slot is reused,
        // after this counted reader has left (`reclaim`), and the mapping outlives the view.
        Some(unsafe { &*core::ptr::with_exposed_provenance::<Obj<'static>>(at) })
    }

    /// Object `i`'s symbol tables.
    pub(super) fn syms(&self, i: usize) -> Option<&Object<'static>> {
        let at = Recs::<Object<'static>>::addr_in(self.at.wrapping_add(core::mem::offset_of!(Loader, syms)), i);
        if at == 0 {
            return None;
        }
        // UNSAFE(slice): a published symbol-table record in the loader's mapping or a generation.
        #[allow(unsafe_code)]
        // SAFETY: as in `obj`.
        Some(unsafe { &*core::ptr::with_exposed_provenance::<Object<'static>>(at) })
    }
}

/// The address of [`entry`], for `StartInfo::dlopen`.
pub(super) fn entry_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (entry as *const ()).expose_provenance()
}

/// The address of [`fork_step`], for `StartInfo::dl_fork`.
pub(super) fn fork_address() -> usize {
    #[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
    (fork_step as *const ()).expose_provenance()
}

/// `fork`'s loader step (`crate::fork::lock_all`/`unlock_all`, while other threads exist): 0 takes
/// [`STATE`] before the clone, 1 (parent) releases it, 2 (child) releases it and frees [`CALL`]
/// when a thread that is gone held it, and clears the gone threads' reader counts
/// (`readers::after_fork_child`). The child keeps every published object, those whose
/// constructors that thread was running included (probe P-9: listed, `RTLD_NOLOAD` finds them).
extern "C" fn fork_step(step: usize) -> usize {
    match step {
        0 => STATE.lock(),
        1 => STATE.unlock(),
        _ => {
            super::readers::after_fork_child();
            if !CALL.held_by_caller() && LOADER.load(Acquire) != 0 {
                cleanup_abandoned_loading();
            }
            STATE.unlock();
            CALL.reset_in_child();
        }
    }
    0
}

/// Unwind any in-flight Pass 2 `loading` slots owned by a thread that vanished across `fork` so
/// they cannot stay permanently pinned or return unusable handles in the child.
#[cold]
#[inline(never)]
fn cleanup_abandoned_loading() {
    let Some(l) = loader() else { return };
    let ln = l.n.get();
    let mut any = false;
    for i in l.n_start.get()..ln {
        if l.nodes.get(i).is_some_and(|nd| !nd.gone.get() && nd.loading.get()) {
            any = true;
            unwind_objects(l, i, i.saturating_add(1));
            l.with_unique_mut(|u| u.purge_obj(i));
            if let Some(nd) = l.nodes.get(i) {
                free_slot(nd);
            }
            l.holes.set(l.holes.get().saturating_add(1));
        }
    }
    l.n_loading.set(0);
    if any {
        l.with_unique_mut(|u| u.purge_pending());
        let ng = l.n_global.get();
        let w = l.with_global_mut(|global| {
            let mut w = 0usize;
            for r in 0..ng {
                let g = global.get(r).copied().unwrap_or(usize::MAX);
                if !l.gone(g) {
                    if let Some(slot) = global.get_mut(w) {
                        *slot = g;
                    }
                    w = w.saturating_add(1);
                }
            }
            w
        });
        l.n_global.set(w);
        l.space.set(0);
        reclaim(l);
    }
}

/// `dlopen(file, mode)` (`lmid` [`LMID_CALLER`]) or `dlmopen(lmid, file, mode)` called from
/// `caller` (a return address in the calling object): the handle, or 0 with the calling thread's
/// dlerror text set (none when `RTLD_NOLOAD` finds a file that is not loaded).
extern "C" fn entry(file: usize, mode: i32, caller: usize, lmid: i64) -> usize {
    room_wait();
    CALL.lock();
    STATE.lock();
    let (handle, ctors) = open_locked(file, mode, caller, lmid);
    STATE.unlock();
    // The loader borrow has ended: constructors may call back into the loader.
    ctors.run();
    CALL.unlock();
    handle
}

/// The address of node `i` (its link map) once the loader's state exists, else 0; no reference to
/// the state is made.
pub(super) fn node_address(i: usize) -> usize {
    let at = LOADER.load(Acquire);
    if at == 0 {
        return 0;
    }
    View { at }.node_addr(i)
}

/// Entry `i` of the readers' table past its static [`CAP`] (`super::readers`): its address in a
/// generation mapped (and in the loader's directory) before the entry was staged; 0 when there is
/// none. Read without a lock and without a reference to the loader.
pub(super) fn reader_entry(i: usize) -> usize {
    let at = LOADER.load(Acquire);
    if at == 0 || i < CAP {
        return 0;
    }
    Gens::<CAP, OBJ_GENS>::at_in(at.wrapping_add(core::mem::offset_of!(Loader, readers)), 0, super::readers::ENTRY_BYTES, i)
}

/// Initialise a freshly mapped [`Loader`] at `at` before it is published in [`LOADER`].
/// Any borrow of `at` ends before this returns so the caller can `munmap` on failure without a
/// dangling reference.
fn init_loader(at: usize) -> bool {
    // UNSAFE(slice): freshly mapped loader state, not yet published to any other thread.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a private read-write mapping of `size_of::<Loader>()` bytes, page-aligned,
    // just mapped by `loader()` and not yet published in `LOADER`; a zeroed `Loader` is valid.
    // The borrow ends before this function returns.
    let l: &Loader = unsafe { &*core::ptr::with_exposed_provenance::<Loader>(at) };
    if !adopt_start(l) {
        return false;
    }
    if origin_listed(l) {
        look_up_origin(l);
    }
    dladdr::keep_start_paths(l);
    // After the kept paths: a start-time object without `DT_SONAME` has its given name by now.
    adopt_deps(l, l.n_start.get())
}

/// The loader, made (with the start-time objects) at the first call. Returns `&'static Loader`
/// (never `&mut Loader`), with interior mutability for lock-held fields, so lock-free readers
/// never alias a `&mut` over concurrently read loader tables.
fn loader() -> Option<&'static Loader> {
    let mut at = LOADER.load(Acquire);
    if at == 0 {
        let flags = MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32 | MAP_NORESERVE_I32;
        at = raw::mmap(0, size_of::<Loader>(), map::PROT_READ | map::PROT_WRITE, flags, -1, 0).ok()?;
        if !init_loader(at) {
            let _ = raw::munmap(at, size_of::<Loader>());
            return None;
        }
        LOADER.store(at, Release);
    }
    // UNSAFE(slice): the published loader state in its own mapping.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a private read-write mapping of `size_of::<Loader>()` bytes, page-aligned,
    // initialised before `LOADER` was published and never unmapped; every mutable field is wrapped
    // in `Cell`, `Atomic*`, or `UnsafeCell`.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<Loader>(at) })
}
