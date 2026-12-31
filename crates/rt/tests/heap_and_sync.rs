//! Internal tests of `sync` and `heap`: the heap against a fake page source with
//! fault injection at every page request, a randomised allocation-trace fuzzer checking the
//! block invariants, misuse detection, shard ownership and NUMA placement (D-3.10), and the
//! futex primitives under real threads.

#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, missing_docs)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use niji_boundary::sys::CSys;
use niji_rt::futex::Scope;
use niji_rt::heap::{
    class_for, Heap, HANDOVER_LARGE_BYTES, Misuse, Pages, RacePoint, ALIGN, CLASSES, KEEP_EMPTY, LARGE_AGE, LARGE_KEEP_BYTES, MAX_SMALL, MID_GROWTH, PAGE, SEG,
};
use niji_rt::sync::{RawCondvar, RawMutex, RawOnce, RawRwLock};

/// A mapping of the fake address space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mapping {
    len: usize,
    /// Its metadata storage in `FakePages::store`.
    slot: usize,
    node: Option<u32>,
}

/// A fake address space: mappings get synthetic aligned addresses and remember the node they
/// asked for; metadata words are real atomics, allocated the first time the heap reads a
/// mapping and freed with the fake. The heap never touches blocks, so nothing else is needed.
struct FakePages {
    next: RefCell<usize>,
    maps: RefCell<BTreeMap<usize, Mapping>>,
    store: Vec<OnceLock<Box<[AtomicU64]>>>,
    calls: RefCell<usize>,
    fail_at: RefCell<Option<usize>>,
    /// When true, `map` fails while `remap` can still move an existing mapping.
    fail_map: Cell<bool>,
    discarded: RefCell<usize>,
    /// Every `wipe` (address, length), in order, and every range kept out of core dumps.
    wiped: RefCell<Vec<(usize, usize)>>,
    undumped: RefCell<Vec<(usize, usize)>>,
    /// Every range advised against transparent huge pages (D-3.36), in order.
    no_huge: RefCell<Vec<(usize, usize)>>,
    /// Every range advised for transparent huge pages, in order.
    huge: RefCell<Vec<(usize, usize)>>,
    /// Ordered THP advice and discard events (for checking demotion strictly before discard).
    thp_events: RefCell<Vec<ThpEvent>>,
    /// The shard the "calling thread" is on.
    shard: Cell<usize>,
    /// How often the heap read the calling thread's node (`Pages::shard`).
    shard_reads: Cell<usize>,
    /// The simulated machine's allowed NUMA nodes (several unless a test says otherwise, so
    /// that `shard` chooses the shard), and how often the heap asked for them.
    nodes: Cell<usize>,
    node_asks: Cell<usize>,
    /// The "calling thread" (each has its own cache word).
    thread: Cell<usize>,
    slots: [AtomicUsize; 8],
    /// The address-space limit the heap is told about (T14).
    limit: Cell<Option<usize>>,
    /// Run once at the heap's next [`RacePoint::RemotePinned`] (another "thread's" calls there).
    hook: RefCell<Option<Hook>>,
    /// Where [`FakePages::hook`] runs (`RemotePinned` unless a test says otherwise).
    hook_at: Cell<RacePoint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThpEvent {
    Huge(usize, usize),
    NoHuge(usize, usize),
    Discard(usize, usize),
}

type Hook = Box<dyn FnOnce(&FakePages)>;

/// Fails the whole test process with a message when a test body has not finished in `secs`
/// seconds: a broken remote-free protocol can loop inside the heap, and a hang costs a gate.
struct Watchdog(Arc<AtomicU32>);

impl Watchdog {
    fn new(name: &'static str, secs: u64) -> Watchdog {
        let done = Arc::new(AtomicU32::new(0));
        let d = done.clone();
        std::thread::spawn(move || {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
            while std::time::Instant::now() < end {
                if d.load(Ordering::Relaxed) != 0 {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            eprintln!("WATCHDOG: {name} still running after {secs} s (the heap looped: a corrupt pending list?)");
            std::process::exit(101);
        });
        Watchdog(done)
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.0.store(1, Ordering::Relaxed);
    }
}

impl FakePages {
    fn new() -> FakePages {
        FakePages {
            next: RefCell::new(0x1000_0000),
            maps: RefCell::new(BTreeMap::new()),
            store: (0..1 << 16).map(|_| OnceLock::new()).collect(),
            calls: RefCell::new(0),
            fail_at: RefCell::new(None),
            fail_map: Cell::new(false),
            discarded: RefCell::new(0),
            wiped: RefCell::new(Vec::new()),
            undumped: RefCell::new(Vec::new()),
            no_huge: RefCell::new(Vec::new()),
            huge: RefCell::new(Vec::new()),
            thp_events: RefCell::new(Vec::new()),
            shard: Cell::new(0),
            shard_reads: Cell::new(0),
            nodes: Cell::new(2),
            node_asks: Cell::new(0),
            thread: Cell::new(0),
            slots: Default::default(),
            limit: Cell::new(None),
            hook: RefCell::new(None),
            hook_at: Cell::new(RacePoint::RemotePinned),
        }
    }
    fn mapping_of(&self, addr: usize) -> (usize, Mapping) {
        let maps = self.maps.borrow();
        let (&base, &m) = maps.range(..=addr).next_back().unwrap();
        assert!(addr < base + m.len, "{addr:#x} is mapped");
        (base, m)
    }
}

impl Pages for FakePages {
    type General = Self;
    fn general(&self) -> &Self {
        self
    }
    fn address_limit(&self) -> Option<usize> {
        self.limit.get()
    }
    fn map(&self, len: usize, align: usize, node: Option<u32>) -> Option<usize> {
        assert!(align.is_power_of_two() && align >= PAGE);
        let n = *self.calls.borrow();
        *self.calls.borrow_mut() += 1;
        if self.fail_map.get() || *self.fail_at.borrow() == Some(n) {
            return None;
        }
        // An address-space limit counts every mapping, as RLIMIT_AS does.
        let mapped: usize = self.maps.borrow().values().map(|m| m.len).sum();
        if self.limit.get().is_some_and(|l| mapped + len > l) {
            return None;
        }
        let mut next = self.next.borrow_mut();
        let addr = next.next_multiple_of(align);
        *next = addr + len.next_multiple_of(PAGE) + 16 * PAGE;
        self.maps.borrow_mut().insert(addr, Mapping { len, slot: n, node });
        Some(addr)
    }
    fn map_room(&self, head: usize, len: usize, room: usize, align: usize, node: Option<u32>) -> Option<usize> {
        // As the kernel places it: the room past the aligned address stays free (`next` skips it).
        let start = self.map(head + len, PAGE, node)?;
        let addr = (start + head).next_multiple_of(align);
        let m = self.maps.borrow_mut().remove(&start).unwrap();
        self.maps.borrow_mut().insert(addr - head, m);
        *self.next.borrow_mut() = addr + room.max(len) + 16 * PAGE;
        Some(addr)
    }
    fn grow(&self, addr: usize, len: usize, node: Option<u32>) -> bool {
        let n = *self.calls.borrow();
        *self.calls.borrow_mut() += 1;
        let mapped: usize = self.maps.borrow().values().map(|m| m.len).sum();
        let taken = self.maps.borrow().range(..addr + len).next_back().is_some_and(|(&b, m)| b + m.len > addr);
        if *self.fail_at.borrow() == Some(n) || taken || self.limit.get().is_some_and(|l| mapped + len > l) {
            return false;
        }
        // The kernel merges the new pages into the mapping they extend (one VMA).
        let below = self.maps.borrow().range(..addr).next_back().map(|(&b, m)| (b, m.len));
        match below {
            Some((b, l)) if b + l == addr => self.maps.borrow_mut().get_mut(&b).unwrap().len += len,
            _ => {
                self.maps.borrow_mut().insert(addr, Mapping { len, slot: n, node });
            }
        }
        true
    }
    fn unmap(&self, addr: usize, len: usize) {
        assert_eq!(self.maps.borrow_mut().remove(&addr).map(|m| m.len), Some(len), "unmap of exactly a mapping");
    }
    fn discard(&self, addr: usize, len: usize) {
        let (base, m) = self.mapping_of(addr);
        assert!(addr + len <= base + m.len, "discard inside one mapping");
        *self.discarded.borrow_mut() += len;
        self.thp_events.borrow_mut().push(ThpEvent::Discard(addr, len));
    }
    fn remap(&self, addr: usize, old_len: usize, new_len: usize) -> Option<usize> {
        let m = *self.maps.borrow().get(&addr).unwrap();
        assert_eq!(m.len, old_len);
        let was = self.fail_map.replace(false);
        let nb = self.map(new_len, PAGE, m.node);
        self.fail_map.set(was);
        let nb = nb?;
        self.unmap(addr, old_len);
        Some(nb)
    }
    fn wipe(&self, addr: usize, len: usize) {
        assert_eq!(self.maps.borrow().get(&addr).map(|m| m.len), Some(len), "a wipe covers exactly a live mapping");
        self.wiped.borrow_mut().push((addr, len));
    }
    fn exclude_from_dumps(&self, addr: usize, len: usize) {
        assert_eq!(self.maps.borrow().get(&addr).map(|m| m.len), Some(len), "exactly a mapping");
        self.undumped.borrow_mut().push((addr, len));
    }
    fn no_huge(&self, addr: usize, len: usize) {
        let (base, m) = self.mapping_of(addr);
        assert!(len > 0 && addr + len <= base + m.len, "advice inside one mapping");
        self.no_huge.borrow_mut().push((addr, len));
        self.thp_events.borrow_mut().push(ThpEvent::NoHuge(addr, len));
    }
    fn huge(&self, addr: usize, len: usize) {
        let (base, m) = self.mapping_of(addr);
        assert!(len > 0 && addr + len <= base + m.len, "advice inside one mapping");
        self.huge.borrow_mut().push((addr, len));
        self.thp_events.borrow_mut().push(ThpEvent::Huge(addr, len));
    }
    fn words(&self, addr: usize, n: usize) -> &[AtomicU64] {
        let (base, m) = self.mapping_of(addr);
        assert!(addr.is_multiple_of(8) && addr + 8 * n <= base + m.len, "metadata inside the mapping");
        let all = self.store[m.slot].get_or_init(|| (0..m.len / 8).map(|_| AtomicU64::new(0)).collect());
        let off = (addr - base) / 8;
        &all[off..off + n]
    }
    fn shard(&self) -> usize {
        self.shard_reads.set(self.shard_reads.get() + 1);
        self.shard.get()
    }
    fn allowed_nodes(&self) -> usize {
        self.node_asks.set(self.node_asks.get() + 1);
        self.nodes.get()
    }
    fn cache_slot(&self) -> Option<&AtomicUsize> {
        Some(&self.slots[self.thread.get()])
    }
    fn race_point(&self, at: RacePoint) {
        if at != self.hook_at.get() {
            return;
        }
        let hook = self.hook.borrow_mut().take();
        if let Some(f) = hook {
            f(self);
        }
    }
}

struct Gen(u64);
impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn size_mix(g: &mut Gen) -> usize {
    match g.below(10) {
        0..=5 => g.below(256) as usize,
        6..=7 => g.below(8192) as usize,
        8 => g.below(MAX_SMALL as u64 + 1) as usize,
        _ => MAX_SMALL + g.below(300_000) as usize,
    }
}

#[test]
fn classes_cover_every_small_size_with_the_fundamental_alignment() {
    // Clauses: s3_1_c_1, s3_1_g_3 (D-3.10).
    for size in 0..=MAX_SMALL {
        let c = class_for(size, ALIGN).unwrap();
        assert!(CLASSES[c] >= size.max(1) && CLASSES[c].is_multiple_of(ALIGN));
        assert!(c == 0 || CLASSES[c - 1] < size.max(1), "the smallest fitting class");
    }
    // Smaller alignments pick the same class (the table path for sizes up to 1024).
    for align in [1, 2, 4, 8] {
        for size in 0..=1100 {
            assert_eq!(class_for(size, align), class_for(size, ALIGN), "size {size} align {align}");
        }
    }
    assert_eq!(class_for(MAX_SMALL + 1, ALIGN), None);
    assert_eq!(class_for(100, 2 * PAGE), None, "over-page alignment goes large");
}

#[test]
fn a_block_up_to_1024_bytes_exceeds_its_request_by_at_most_an_eighth() {
    // Clauses: s3_1_c_1 (D-3.26; GitHub issue #21). Up to 1024 bytes a
    // class is at most an eighth (and 16 bytes) above the class below, so no request pays more:
    // with a quarter, find's 264-byte directory entries took 320 bytes each.
    for size in 1..=1024 {
        let c = class_for(size, ALIGN).unwrap();
        let below = if c == 0 { 0 } else { CLASSES[c - 1] };
        let over = CLASSES[c] - size;
        assert!(over < (below / 8).max(16), "size {size}: class {} wastes {over} bytes (class below {below})", CLASSES[c]);
    }
    for align in [32, 64, 128, 256, 512, 1024, 2048, 4096] {
        let c = class_for(100, align).unwrap();
        assert_eq!(CLASSES[c] % align, 0, "every block of the class is aligned");
    }
}

#[test]
fn the_allocation_trace_fuzzer_keeps_every_invariant() {
    let _wd = Watchdog::new("the_allocation_trace_fuzzer_keeps_every_invariant", 120);
    // Clauses: s3_1_g_1, s3_1_g_3, s3_1_c_7, s3_1_c_3, s3_1_t_0 (D-3.10, D-3.11).
    let heap = Heap::new();
    let pages = FakePages::new();
    let mut g = Gen(0x5EED);
    let mut live: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for step in 0..60_000 {
        // Three simulated threads: frees by a thread that does not own the block take the
        // remote path, and owners collect them later (D-3.11).
        pages.thread.set(g.below(3) as usize);
        match g.below(10) {
            0..=4 => {
                let size = size_mix(&mut g);
                let align = 1usize << g.below(13);
                let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, align).unwrap();
                assert_eq!(b.addr % align.max(ALIGN), 0, "step {step}: alignment");
                assert!(b.usable >= size, "step {step}: usable");
                if let Some((&a, &(u, _))) = live.range(..=b.addr).next_back() {
                    assert!(a + u <= b.addr, "step {step}: overlaps the block below");
                }
                if let Some((&a, _)) = live.range(b.addr..).next() {
                    assert!(b.addr + b.usable <= a, "step {step}: overlaps the block above");
                }
                live.insert(b.addr, (b.usable, size));
            }
            5..=8 if !live.is_empty() => {
                let k = *live.keys().nth(g.below(live.len() as u64) as usize).unwrap();
                assert_eq!(heap.usable(&CSys, &pages, k), Ok(live[&k].0));
                heap.free(&CSys, &pages, k).unwrap();
                live.remove(&k);
            }
            9 if !live.is_empty() => {
                let k = *live.keys().nth(g.below(live.len() as u64) as usize).unwrap();
                let new_size = size_mix(&mut g).max(1);
                let mut copied = None;
                let b = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, k, new_size, |f, t, len| copied = Some((f, t, len))).unwrap().unwrap();
                let (old_usable, _) = live.remove(&k).unwrap();
                if let Some((f, t, len)) = copied {
                    assert_eq!((f, t, len), (k, b.addr, old_usable.min(new_size)), "step {step}: moved contents");
                }
                assert!(b.usable >= new_size);
                live.insert(b.addr, (b.usable, new_size));
            }
            _ => {}
        }
    }
    // Remote frees count as free before their owner collects them (D-3.4); trimming collects.
    let collect_all = |pages: &FakePages| {
        for t in 0..3 {
            pages.thread.set(t);
            heap.trim(&CSys, pages);
        }
    };
    let in_use: usize = live.values().map(|v| v.0).sum();
    assert_eq!(heap.stats(&CSys, &pages).in_use, in_use, "the in-use count matches the live blocks before collection");
    collect_all(&pages);
    assert_eq!(heap.stats(&CSys, &pages).in_use, in_use, "the in-use count matches the live blocks");
    for (i, k) in live.keys().copied().enumerate() {
        pages.thread.set(i % 3);
        heap.free(&CSys, &pages, k).unwrap();
    }
    collect_all(&pages);
    let s = heap.stats(&CSys, &pages);
    assert_eq!((s.in_use, s.large_blocks, s.large_mapped), (0, 0, 0), "everything returned");
    assert!(s.releasable > 0, "emptied slabs went back to their shards");
    assert!(*pages.discarded.borrow() > 0, "and trimming released their pages");
}

#[test]
fn misuse_is_detected() {
    // Clauses: s3_1_f_3 (D-3.11, D-3.13).
    let heap = Heap::new();
    let pages = FakePages::new();
    let a = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 40, ALIGN).unwrap().addr;
    assert_eq!(heap.free(&CSys, &pages, a + 8), Err(Misuse::InvalidPointer), "inside a block");
    assert_eq!(heap.free(&CSys, &pages, 0x10), Err(Misuse::InvalidPointer), "not heap memory");
    heap.free(&CSys, &pages, a).unwrap();
    assert_eq!(heap.free(&CSys, &pages, a), Err(Misuse::DoubleFree));
    let big = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap().addr;
    heap.free(&CSys, &pages, big).unwrap();
    assert_eq!(heap.free(&CSys, &pages, big), Err(Misuse::DoubleFree), "a kept large block is free (D-3.13)");
    assert_eq!(heap.usable(&CSys, &pages, big), Err(Misuse::DoubleFree));
    assert_eq!(heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big, 10, |_, _, _| {}), Err(Misuse::DoubleFree));
    heap.trim(&CSys, &pages);
    assert_eq!(heap.free(&CSys, &pages, big), Err(Misuse::InvalidPointer), "an unmapped large block is unknown");
    assert_eq!(heap.usable(&CSys, &pages, a), Err(Misuse::DoubleFree));
    // A block freed by another thread and then by its owner is a double free too.
    let x = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 40, ALIGN).unwrap().addr;
    pages.thread.set(1);
    heap.free(&CSys, &pages, x).unwrap();
    assert_eq!(heap.free(&CSys, &pages, x), Err(Misuse::DoubleFree), "twice remotely");
    pages.thread.set(0);
    assert_eq!(heap.free(&CSys, &pages, x), Err(Misuse::DoubleFree), "remotely, then by the owner");
    assert_eq!(heap.usable(&CSys, &pages, x), Err(Misuse::DoubleFree));
}

#[test]
fn every_page_request_can_fail_without_damage() {
    // Clauses: s3_1_f_1 (S8, X5).
    let probe = FakePages::new();
    let heap = Heap::new();
    let plan: Vec<(usize, usize)> = (0..40).map(|i| (16 + i * 3000, [ALIGN, 64, 8192][i % 3])).collect();
    for &(s, a) in &plan {
        heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &probe, s, a).unwrap();
    }
    let requests = *probe.calls.borrow();
    assert!(requests >= 3);
    for fail in 0..requests {
        let heap = Heap::new();
        let pages = FakePages::new();
        *pages.fail_at.borrow_mut() = Some(fail);
        let mut got = Vec::new();
        let mut failures = 0;
        for &(s, a) in &plan {
            match heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, s, a) {
                Some(b) => got.push(b.addr),
                None => failures += 1,
            }
        }
        // The failed request's allocation fails, or (a segment that could not be mapped) is
        // served by a mapping of its own (T14); no other allocation is affected.
        assert!(failures <= 1, "request {fail}: at most the failed request's allocation fails");
        for p in got {
            heap.free(&CSys, &pages, p).unwrap();
        }
        assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
    }
}

#[test]
fn an_address_space_limit_sizes_the_registries() {
    // Clauses: s3_1_c_1, s3_1_f_1 (T14). Under a limit of 20 MiB the registries are small and a
    // segment maps only the slabs it hands out (four segments' first parts
    // fit well under the limit): 100 blocks of 7 classes take one mapping, one page of
    // registries, the cache chunk, the segment's 256 KiB of metadata and the 16 slabs a new
    // segment maps first, 7 of them used; no large registry. Under 1 GiB the same small
    // registries.
    let pages = FakePages::new();
    pages.limit.set(Some(20 << 20));
    let heap = Heap::new();
    let blocks: Vec<usize> = (0..100).map(|i| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 24 + i, ALIGN).unwrap().addr).collect();
    let lens: Vec<usize> = pages.maps.borrow().values().map(|m| m.len).collect();
    assert_eq!(lens, [(64 << 10) + 17 * (256 << 10)], "small registries, a segment's first slabs: {lens:?}");
    for b in blocks {
        heap.free(&CSys, &pages, b).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
    let pages = FakePages::new();
    pages.limit.set(Some(1 << 30));
    let heap = Heap::new();
    let a = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 40, ALIGN).unwrap().addr;
    let lens: Vec<usize> = pages.maps.borrow().values().map(|m| m.len).collect();
    // One mapping: the first cache chunk (page 0 packed with the generation-0 registries and
    // initial cache, D-3.19), then the segment's first part: its 256 KiB of metadata and sixteen
    // 256 KiB slabs.
    assert_eq!(lens, [(64 << 10) + 17 * (256 << 10)], "small registries and a segment's first slabs: {lens:?}");
    heap.free(&CSys, &pages, a).unwrap();
}

#[test]
fn a_raised_address_space_limit_lets_the_heap_grow() {
    // Clauses: s3_1_c_1, s3_1_f_1 (T14): a process that raises
    // its address-space limit after the heap's first reservations can grow the heap past the
    // earlier limit: the registries chosen for 20 MiB grow by generations. Without a limit the
    // first allocation maps one range: `the_first_allocation_reserves_one_mapping`.
    let pages = FakePages::new();
    pages.limit.set(Some(20 << 20));
    let heap = Heap::new();
    let mut blocks = Vec::new();
    while let Some(b) = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1024, ALIGN) {
        blocks.push(b.addr);
        assert!(blocks.len() < 1 << 20, "the limit must stop it");
    }
    let under = blocks.len();
    assert!(under > 1000, "{under} blocks under 20 MiB");
    pages.limit.set(Some(4 << 30));
    for _ in 0..50_000 {
        blocks.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    // Raised again, to no limit at all (the case of setrlimit(RLIM_INFINITY)).
    pages.limit.set(None);
    for i in 0..40 * 1024 {
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1024, ALIGN);
        assert!(b.is_some(), "1 KiB block {i} after the limit was removed");
        blocks.push(b.unwrap().addr);
    }
    let big = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap();
    blocks.push(big.addr);
    let mut sorted = blocks.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), blocks.len(), "no block handed out twice");
    for b in blocks {
        heap.free(&CSys, &pages, b).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn every_segment_byte_is_advised_against_huge_pages() {
    // Trace: D-3.36 (no spec clause: footprint). The first reservation (tables, first cache chunk
    // and first segment, one mapping), each growth in place and a later segment are advised
    // against transparent huge pages, all of each, when they are made: 20 MiB of 1 KiB blocks
    // grows the first segment past its 16 slabs and maps a second one. Large blocks are not
    // segments and are not advised.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let first = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 24, ALIGN).unwrap().addr;
    let (base, m) = pages.mapping_of(first);
    assert_eq!(*pages.no_huge.borrow(), [(base, m.len)], "the first reservation, whole, at once");
    let mut blocks = vec![first];
    for _ in 0..20 * 1024 {
        blocks.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    let big = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 4 << 20, ALIGN).unwrap().addr;
    let advised = pages.no_huge.borrow().clone();
    let segments: std::collections::BTreeSet<usize> = blocks.iter().map(|&b| pages.mapping_of(b).0).collect();
    assert!(segments.len() >= 2, "a later segment was mapped: {segments:x?}");
    assert!(advised.len() > segments.len(), "growth in place was advised too: {advised:x?}");
    for &s in &segments {
        let len = pages.maps.borrow()[&s].len;
        let mut covered: Vec<(usize, usize)> = advised.iter().copied().filter(|&(a, _)| a >= s && a < s + len).collect();
        covered.sort_unstable();
        let end = covered.iter().fold(s, |at, &(a, l)| {
            assert_eq!(a, at, "segment {s:#x}: advised ranges are contiguous, no gap at {at:#x}");
            a + l
        });
        assert_eq!(end, s + len, "segment {s:#x}: advised to its end");
    }
    assert!(!advised.iter().any(|&(a, _)| pages.mapping_of(a).0 == pages.mapping_of(big).0), "a large block is not advised");
    for b in blocks.into_iter().chain([big]) {
        heap.free(&CSys, &pages, b).unwrap();
    }
}

/// The real page source with a cache word of its own: the heap's segments in this (host C
/// library) process, mapped and advised as libniji's are.
struct RealPages<'a, 'id>(&'a niji_boundary::heap::KernelPages<'id>, AtomicUsize);

impl Pages for RealPages<'_, '_> {
    type General = Self;
    fn general(&self) -> &Self {
        self
    }
    fn map(&self, len: usize, align: usize, node: Option<u32>) -> Option<usize> {
        self.0.map(len, align, node)
    }
    fn unmap(&self, addr: usize, len: usize) {
        self.0.unmap(addr, len);
    }
    fn discard(&self, addr: usize, len: usize) {
        self.0.discard(addr, len);
    }
    fn remap(&self, addr: usize, old_len: usize, new_len: usize) -> Option<usize> {
        self.0.remap(addr, old_len, new_len)
    }
    fn map_room(&self, head: usize, len: usize, room: usize, align: usize, node: Option<u32>) -> Option<usize> {
        self.0.map_room(head, len, room, align, node)
    }
    fn grow(&self, addr: usize, len: usize, node: Option<u32>) -> bool {
        self.0.grow(addr, len, node)
    }
    fn wipe(&self, addr: usize, len: usize) {
        self.0.wipe(addr, len);
    }
    fn no_huge(&self, addr: usize, len: usize) {
        self.0.no_huge(addr, len);
    }
    fn huge(&self, addr: usize, len: usize) {
        self.0.huge(addr, len);
    }
    fn words(&self, addr: usize, n: usize) -> &[AtomicU64] {
        self.0.words(addr, n)
    }
    fn allowed_nodes(&self) -> usize {
        1
    }
    fn cache_slot(&self) -> Option<&AtomicUsize> {
        Some(&self.1)
    }
}

/// The `VmFlags` of the mapping holding `addr`, from `/proc/self/smaps`.
fn vm_flags_at(addr: usize) -> Option<String> {
    let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
    let mut inside = false;
    for line in smaps.lines() {
        // A mapping's header line starts with its range, `lo-hi` in hex; its field lines with a name.
        let range = line.split_whitespace().next().and_then(|r| r.split_once('-'));
        if let Some((Ok(lo), Ok(hi))) = range.map(|(lo, hi)| (usize::from_str_radix(lo, 16), usize::from_str_radix(hi, 16))) {
            inside = (lo..hi).contains(&addr);
            continue;
        }
        if let Some(flags) = line.strip_prefix("VmFlags:").filter(|_| inside) {
            return Some(flags.trim().to_owned());
        }
    }
    None
}

#[test]
fn a_new_segment_carries_no_huge_pages_in_its_vm_flags() {
    // Trace: D-3.36 (no spec clause: footprint). The kernel's own record, on any host whatever its
    // transparent huge page setting: sparse start-up allocations, unpromotable metadata-window
    // slabs and incomplete 2 MiB groups carry `nh` (not `hg`) in `VmFlags`; full dense 2 MiB slab
    // groups promote to `hg` (not `nh`); freeing and trimming demotes every group back to `nh`.
    if !std::path::Path::new("/sys/kernel/mm/transparent_hugepage").exists() {
        eprintln!("skipped: this kernel has no transparent huge pages, so MADV_NOHUGEPAGE is refused and no mapping shows nh");
        return;
    }
    const SLAB: usize = 1 << 18;
    const HUGE: usize = 2 << 20;
    let has_flag = |flags: &str, name: &str| flags.split_whitespace().any(|f| f == name);
    let a = niji_rt::cap::Alloc::assume();
    niji_boundary::heap::KernelPages::with(|kp| {
        // 1. Sparse start-up allocations across 16 classes stay `nh` everywhere.
        let sparse_real = RealPages(kp, AtomicUsize::new(0));
        let sparse_heap = Heap::new();
        let mut sparse = Vec::new();
        for &sz in &CLASSES[..16] {
            sparse.push(sparse_heap.alloc(a, &CSys, &sparse_real, sz, ALIGN).unwrap().addr);
        }
        for &b in &sparse {
            let flags = vm_flags_at(b).unwrap();
            assert!(has_flag(&flags, "nh") && !has_flag(&flags, "hg"), "sparse block {b:#x}: expected nh without hg, got VmFlags {flags}");
        }
        for b in sparse {
            sparse_heap.free(&CSys, &sparse_real, b).unwrap();
        }

        // 2. Dense growth across 2+ segments promotes full 2 MiB groups to `hg` while keeping
        //    metadata-window slabs (`0..7`) and incomplete trailing groups at `nh`.
        let real = RealPages(kp, AtomicUsize::new(0));
        let heap = Heap::new();
        let mut blocks = Vec::new();
        for _ in 0..20 * 1024 {
            blocks.push(heap.alloc(a, &CSys, &real, 1024, ALIGN).unwrap().addr);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut slabs = std::collections::BTreeSet::new();
        let mut group_counts: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for &b in &blocks {
            let slab = b & !(SLAB - 1);
            if slabs.insert(slab) {
                let seg = slab & !(SEG - 1);
                seen.insert(seg);
                let off = slab - seg;
                if off >= HUGE {
                    *group_counts.entry((seg, (off - HUGE) / HUGE)).or_insert(0) += 1;
                }
            }
        }
        assert!(seen.len() >= 2, "a later segment was checked too: {seen:x?}");
        let full_groups = group_counts.values().filter(|&&n| n == 8).count();
        assert!(full_groups >= 7, "expected at least 7 full 2 MiB groups, got {full_groups}");
        for &slab in &slabs {
            let seg = slab & !(SEG - 1);
            let off = slab - seg;
            let flags = vm_flags_at(slab).unwrap();
            let dense_group = off >= HUGE && group_counts.get(&(seg, (off - HUGE) / HUGE)) == Some(&8);
            if dense_group {
                assert!(has_flag(&flags, "hg") && !has_flag(&flags, "nh"), "dense slab {slab:#x}: expected hg without nh, got VmFlags {flags}");
            } else {
                assert!(has_flag(&flags, "nh") && !has_flag(&flags, "hg"), "unpromoted slab {slab:#x}: expected nh without hg, got VmFlags {flags}");
            }
        }

        // 3. Freeing all blocks and trimming demotes every promoted group back to `nh`.
        for b in blocks {
            heap.free(&CSys, &real, b).unwrap();
        }
        heap.trim(&CSys, &real);
        for &slab in &slabs {
            let flags = vm_flags_at(slab).unwrap();
            assert!(has_flag(&flags, "nh") && !has_flag(&flags, "hg"), "trimmed slab {slab:#x}: expected nh without hg, got VmFlags {flags}");
        }
    });
}

#[test]
fn sparse_and_startup_allocations_never_promote_huge_pages() {
    // no spec clause (footprint: bare, start-up, and sparse allocations never promote THP).
    const HUGE: usize = 2 << 20;
    let a = niji_rt::cap::Alloc::assume();

    // 1. Bare single allocation.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let b = heap.alloc(a, &CSys, &pages, 16, ALIGN).unwrap().addr;
    assert!(pages.huge.borrow().is_empty(), "bare allocation must not promote");
    heap.free(&CSys, &pages, b).unwrap();

    // 2. Sixteen distinct small classes (start-up shape, covering slabs 0..16 sparsely).
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let startup: Vec<usize> = CLASSES[..16].iter().map(|&sz| heap.alloc(a, &CSys, &pages, sz, ALIGN).unwrap().addr).collect();
    assert!(pages.huge.borrow().is_empty(), "start-up classes must not promote");
    for p in startup {
        heap.free(&CSys, &pages, p).unwrap();
    }

    // 3. Single-word classes (4 KiB..64 KiB): 14 classes spanning slabs 0..14 with 1 block each,
    //    plus a dense 1 KiB slab 14 that triggers a group-0 scan; sparse single-word slabs 7..14
    //    must reject promotion despite having a full-slab R_BITS frontier.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let mut mixed: Vec<usize> = CLASSES[39..53].iter().map(|&sz| heap.alloc(a, &CSys, &pages, sz, ALIGN).unwrap().addr).collect();
    for _ in 0..256 {
        mixed.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    assert!(pages.huge.borrow().is_empty(), "sparse single-word slabs must not promote");
    for p in mixed {
        heap.free(&CSys, &pages, p).unwrap();
    }

    // 4. Seven full slabs in group 0 plus an eighth slab below the 75% density threshold.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let mut blocks: Vec<usize> = (0..14 * 256).map(|_| heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr).collect();
    // 128 blocks in slab 14 opens words 0 and 1 (128 KiB = 50% < 75%): still no promotion.
    for _ in 0..128 {
        blocks.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    assert!(pages.huge.borrow().is_empty(), "50%-opened eighth slab must not promote yet");
    // The 129th block opens word 2 (192 KiB = 75%): group 0 now promotes once.
    blocks.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    let seg0 = blocks[0] & !(SEG - 1);
    assert_eq!(*pages.huge.borrow(), [(seg0 + HUGE, HUGE)], "group 0 promotes exactly at 75% frontier");
    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }
}

#[test]
fn dense_slab_groups_promote_demote_before_discard_and_repromote() {
    // no spec clause (footprint: dense 2 MiB slab groups promote once, demote strictly before
    // discard in release_slab and trim, and re-promote cleanly without double-promoting).
    const SLAB: usize = 1 << 18;
    const HUGE: usize = 2 << 20;
    let a = niji_rt::cap::Alloc::assume();

    // 1. Promotion, demotion strictly before discard via release_slab (keep_empty = 0), no
    //    redundant demotion on a second slab discard, and clean re-promotion after discard.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    heap.set_keep_empty(0);
    let mut blocks: Vec<usize> = (0..16 * 256).map(|_| heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr).collect();
    let seg0 = blocks[0] & !(SEG - 1);
    let group0 = seg0 + HUGE;
    assert_eq!(group0 % HUGE, 0);
    assert_eq!(*pages.huge.borrow(), [(group0, HUGE)], "only aligned 2 MiB group 0 promotes, once");

    let slab7 = group0;
    let slab8 = group0 + SLAB;
    pages.thp_events.borrow_mut().clear();
    blocks.retain(|&p| {
        if (p & !(SLAB - 1)) == slab7 {
            heap.free(&CSys, &pages, p).unwrap();
            false
        } else {
            true
        }
    });
    assert_eq!(
        *pages.thp_events.borrow(),
        [ThpEvent::NoHuge(group0, HUGE), ThpEvent::Discard(slab7, SLAB)],
        "release_slab must demote the 2 MiB group strictly before discarding slab 7"
    );

    pages.thp_events.borrow_mut().clear();
    blocks.retain(|&p| {
        if (p & !(SLAB - 1)) == slab8 {
            heap.free(&CSys, &pages, p).unwrap();
            false
        } else {
            true
        }
    });
    assert_eq!(
        *pages.thp_events.borrow(),
        [ThpEvent::Discard(slab8, SLAB)],
        "discarding a second slab in an already-demoted group must not emit a duplicate NoHuge"
    );

    // Re-allocating pops slab 8 then slab 7 (both discarded, frontiers reset to 0).
    pages.thp_events.borrow_mut().clear();
    for _ in 0..256 + 128 {
        blocks.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    assert!(pages.thp_events.borrow().is_empty(), "discarded slab must be refilled past threshold before re-promoting");
    for _ in 0..128 {
        blocks.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    assert_eq!(*pages.thp_events.borrow(), [ThpEvent::Huge(group0, HUGE)], "group re-promotes once when refilled densely");
    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }

    // 2. Demotion strictly before discard via Heap::trim (kept empty slabs stay warm until trim).
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let mut blocks: Vec<usize> = (0..16 * 256).map(|_| heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr).collect();
    let seg0 = blocks[0] & !(SEG - 1);
    let group0 = seg0 + HUGE;
    let slab7 = group0;
    let slab8 = group0 + SLAB;
    assert_eq!(*pages.huge.borrow(), [(group0, HUGE)]);
    pages.thp_events.borrow_mut().clear();
    for target in [slab7, slab8] {
        blocks.retain(|&p| {
            if (p & !(SLAB - 1)) == target {
                heap.free(&CSys, &pages, p).unwrap();
                false
            } else {
                true
            }
        });
    }
    assert!(pages.thp_events.borrow().is_empty(), "warm kept slabs stay resident without demotion until trim");
    assert!(heap.trim(&CSys, &pages));
    assert_eq!(
        *pages.thp_events.borrow(),
        [ThpEvent::NoHuge(group0, HUGE), ThpEvent::Discard(slab8, SLAB), ThpEvent::Discard(slab7, SLAB)],
        "trim must demote once strictly before discarding kept slabs"
    );
    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }

    // 3. Re-adopting a warm (non-discarded) dense slab promotes when it completes the group.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    let mut blocks: Vec<usize> = (0..14 * 256 + 1).map(|_| heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr).collect();
    let seg0 = blocks[0] & !(SEG - 1);
    let group0 = seg0 + HUGE;
    let slab13 = group0 + 6 * SLAB;
    // Free slab 13 so it sits warm on sh.empty (frontier 256 KiB) while group 0 is unpromoted.
    blocks.retain(|&p| {
        if (p & !(SLAB - 1)) == slab13 {
            heap.free(&CSys, &pages, p).unwrap();
            false
        } else {
            true
        }
    });
    // Fill slab 14 completely; slab 13 is unowned, so group 0 must not promote yet.
    for _ in 0..255 {
        blocks.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    }
    assert!(pages.huge.borrow().is_empty(), "group with an unowned warm slab must not promote");
    // The next allocation pops warm slab 13 (frontier already 256 KiB): group 0 promotes immediately.
    blocks.push(heap.alloc(a, &CSys, &pages, 1024, ALIGN).unwrap().addr);
    assert_eq!(*pages.huge.borrow(), [(group0, HUGE)], "re-adopting warm dense slab completes and promotes group");
    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }

    // 4. Single-word class (64 KiB, 4 blocks/slab): promotes when the 8th slab retires full.
    let pages = FakePages::new();
    pages.nodes.set(1);
    let heap = Heap::new();
    heap.set_keep_empty(0);
    let mut blocks: Vec<usize> = (0..15 * 4).map(|_| heap.alloc(a, &CSys, &pages, 65536, ALIGN).unwrap().addr).collect();
    let seg0 = blocks[0] & !(SEG - 1);
    let group0 = seg0 + HUGE;
    blocks.push(heap.alloc(a, &CSys, &pages, 65536, ALIGN).unwrap().addr);
    assert_eq!(*pages.huge.borrow(), [(group0, HUGE)], "dense 64 KiB group promotes once slab 14 retires");
    for _ in 0..3 {
        blocks.push(heap.alloc(a, &CSys, &pages, 65536, ALIGN).unwrap().addr);
    }
    assert_eq!(pages.huge.borrow().len(), 1, "no double promotion for 64 KiB class");
    pages.thp_events.borrow_mut().clear();
    blocks.retain(|&p| {
        if (p & !(SLAB - 1)) == group0 {
            heap.free(&CSys, &pages, p).unwrap();
            false
        } else {
            true
        }
    });
    assert_eq!(
        *pages.thp_events.borrow(),
        [ThpEvent::NoHuge(group0, HUGE), ThpEvent::Discard(group0, SLAB)],
        "64 KiB group demotes before discard"
    );
    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }
}

#[test]
fn the_first_allocation_reserves_one_mapping() {
    // Clauses: s3_1_c_1 (T14, D-3.14, D-3.19). No limit (or 64 GiB and more): the first
    // allocation maps one range: the first cache chunk (whose page 0 packs the generation-0
    // cache table, segment bases, segment hash and the initial thread's cache together), then
    // the first segment at its 16 MiB boundary, mapped as far as its first 16 slabs; the next 99
    // blocks (7 classes in all) fit in them: still one mapping. Growth in place is tested by
    // `segments_are_aligned_and_found_from_any_address`. The generations that follow are tested
    // under a raised limit (`a_raised_address_space_limit_lets_the_heap_grow`).
    for limit in [None, Some(64usize << 30)] {
        let pages = FakePages::new();
        pages.limit.set(limit);
        let heap = Heap::new();
        let first = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 24, ALIGN).unwrap().addr;
        assert_eq!(*pages.calls.borrow(), 1, "{limit:?}: one page request for the first allocation");
        let blocks: Vec<usize> = (1..100).map(|i| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 24 + i, ALIGN).unwrap().addr).collect();
        let maps: Vec<(usize, usize)> = pages.maps.borrow().iter().map(|(&b, m)| (b, m.len)).collect();
        assert_eq!(maps.len(), 1, "{limit:?}: {maps:?}");
        let (base, len) = maps[0];
        let seg = base + (64 << 10);
        assert_eq!((seg % SEG, len), (0, (64 << 10) + 17 * (256 << 10)), "{limit:?}");
        // Page 0 holds the 128-byte generation-0 registries header without overlap: cache table
        // (4 words; entry 0 is the first cache at base + 128, sharing page 0), segment bases
        // (4 words; entry 0 is the segment) and segment hash (8 words; the entry
        // `key << 21 | index + 1` at the key's slot of the heap's multiplicative hash).
        let w = |x: usize| u64::try_from(x).unwrap();
        let reg: Vec<(usize, u64)> = pages.words(base, 16).iter().map(|v| v.load(Ordering::Relaxed)).enumerate().filter(|&(_, v)| v != 0).collect();
        let key = w(seg / SEG);
        let slot = usize::try_from(key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - 21)).unwrap() & 7;
        assert_eq!(reg, [(0, w(base + 128)), (4, w(seg)), (8 + slot, (key << 21) | 1)], "{limit:?}: registry header on page 0");
        assert_eq!(pages.words(base + 128, 1)[0].load(Ordering::Relaxed), 1, "{limit:?}: first cache id at base + 128");
        assert_eq!(first / SEG, seg / SEG, "{limit:?}: the block is in the first segment");
        heap.free(&CSys, &pages, first).unwrap();
        for b in blocks {
            heap.free(&CSys, &pages, b).unwrap();
        }
        assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
    }
}

#[test]
fn first_cache_and_registries_pack_on_one_page_and_grow_cleanly() {
    // Clauses: s3_1_c_1, s3_1_t_0 (D-3.19: generation-0 registries and initial cache share
    // page 0 so the first small allocation touches only 3 metadata pages, later caches do not
    // straddle pages, and both cache and segment registries grow cleanly into generation 1).
    let heap = Heap::new();
    let pages = FakePages::new();
    pages.nodes.set(1);

    // First small allocation: exactly 3 distinct 4 KiB metadata pages carry non-zero state
    // (page 0: registries + cache 0; segment 0 head page; segment 0 local bitmap page 0).
    let b0 = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 16, ALIGN).unwrap();
    let (map_base, map_len) = {
        let maps = pages.maps.borrow();
        assert_eq!(maps.len(), 1);
        let (&b, &m) = maps.iter().next().unwrap();
        (b, m.len)
    };
    let seg0 = map_base + (64 << 10);
    let touched_pages: Vec<usize> = (0..map_len / PAGE)
        .map(|p| map_base + p * PAGE)
        .filter(|&addr| pages.words(addr, PAGE / 8).iter().any(|w| w.load(Ordering::Relaxed) != 0))
        .collect();
    assert_eq!(touched_pages, [map_base, seg0, seg0 + PAGE], "first small malloc touches exactly 3 metadata pages");

    // Create 6 threads (> generation-0 capacity 4): cache 0 sits at map_base + 128 (page 0),
    // caches 1..6 each start on a distinct page boundary (no page straddling), and generation 1
    // of cache_tab publishes cleanly.
    let mut cache_addrs = vec![pages.slots[0].load(Ordering::Relaxed)];
    assert_eq!(cache_addrs[0], map_base + 128);
    let mut thread_blocks = vec![b0.addr];
    for t in 1..6usize {
        pages.thread.set(t);
        let blk = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap();
        let caddr = pages.slots[t].load(Ordering::Relaxed);
        assert!(caddr.is_multiple_of(PAGE), "cache {t} starts on a page boundary");
        assert_eq!(caddr, map_base + t * PAGE, "cache {t} sits on page {t} of the first chunk");
        assert_eq!(heap.own_cache_id(&pages), (t + 1) as u64);
        cache_addrs.push(caddr);
        thread_blocks.push(blk.addr);
    }

    // Exercise remote free, park, unpark, and park_others across generation-0 (cache 0) and
    // generation-1 (caches 4, 5) caches.
    pages.thread.set(5);
    heap.free(&CSys, &pages, thread_blocks[0]).unwrap();
    pages.thread.set(0);
    heap.park(&CSys, &pages);
    pages.thread.set(6);
    let reused = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 16, ALIGN).unwrap();
    assert_eq!(heap.own_cache_id(&pages), 1, "unparked cache 0 retains id 1");
    assert_eq!(pages.slots[6].load(Ordering::Relaxed), cache_addrs[0], "unparked cache 0 keeps its packed page-0 address");
    assert_eq!(reused.addr, thread_blocks[0], "remote free collected on park and reused after unpark");
    heap.free(&CSys, &pages, reused.addr).unwrap();
    for (t, &blk) in thread_blocks.iter().enumerate().skip(1) {
        pages.thread.set(t);
        heap.free(&CSys, &pages, blk).unwrap();
    }
    pages.thread.set(6);
    heap.park_others(&CSys, &pages);
    let mut parked = [0u64; 8];
    assert_eq!(heap.parked_ids(&pages, &mut parked), 5, "park_others parks caches across gen 0 and gen 1");

    // Grow past 4 segments (> generation-0 capacity 4) into segment generation 1 (128 entries,
    // bases and hash packed in one 3072-byte mapping): 1200 x 64 KiB spans 5+ segments.
    let big: Vec<usize> = (0..1200).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr).collect();
    let segs = segment_nodes(&pages);
    assert!(segs.len() >= 5, "allocated across generation 0 and generation 1 segments: {}", segs.len());
    assert_eq!(pages.maps.borrow().values().filter(|m| m.len == 128 * 3 * 8).count(), 1, "segment generation 1 packs bases and hash in one page");
    for &p in &big {
        assert_eq!(heap.usable(&CSys, &pages, p), Ok(65536));
    }
    for &p in big.iter().rev() {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn large_blocks_map_and_unmap_and_remap() {
    // Clauses: s3_1_c_3, s3_1_g_3, s3_1_i_0, s3_2_c_6 (D-3.13).
    let heap = Heap::new();
    let pages = FakePages::new();
    // Warm up: the first large block also maps the heap's large-block table.
    let w = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1_000_000, ALIGN).unwrap();
    assert!(w.zeroed && w.usable >= 1_000_000 && w.addr.is_multiple_of(PAGE), "a fresh mapping");
    heap.free(&CSys, &pages, w.addr).unwrap();
    let before = pages.maps.borrow().clone();
    let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1_000_000, ALIGN).unwrap();
    assert_eq!((b.addr, b.zeroed), (w.addr, false), "a kept block is reused, not known to be zero (D-3.13)");
    // A kept block more than twice the request plus 1 MiB is not taken (D-3.13).
    let huge = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 3_200_000, ALIGN).unwrap();
    heap.free(&CSys, &pages, huge.addr).unwrap();
    let small = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1_000_000, ALIGN).unwrap();
    assert_ne!(small.addr, huge.addr);
    heap.free(&CSys, &pages, small.addr).unwrap();
    let again = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1_200_000, ALIGN).unwrap();
    assert_eq!(again.addr, huge.addr, "within the bound it is");
    heap.free(&CSys, &pages, again.addr).unwrap();
    let mut copied = false;
    let grown = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, b.addr, 5_000_000, |_, _, _| copied = true).unwrap().unwrap();
    assert!(!copied, "a large block grows by remapping, without a copy");
    assert!(grown.usable >= 5_000_000);
    let al = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, 1 << 16).unwrap();
    assert_eq!(al.addr % (1 << 16), 0, "over-page alignment");
    heap.free(&CSys, &pages, grown.addr).unwrap();
    heap.free(&CSys, &pages, al.addr).unwrap();
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0, "kept blocks are not in use");
    assert!(heap.trim(&CSys, &pages));
    let s = heap.stats(&CSys, &pages);
    assert_eq!((s.large_blocks, s.large_mapped, s.in_use), (0, 0, 0), "large mappings are gone after a trim");
    let after = pages.maps.borrow().clone();
    assert!(after.iter().all(|(a, l)| before.get(a) == Some(l) || l.len < 1_000_000), "no large block's mapping survives");
    assert!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, usize::MAX / 2 + 1, ALIGN).is_none(), "above PTRDIFF_MAX");
}

#[test]
fn kept_large_blocks_stay_within_the_process_bound_and_age_out() {
    // Trace: no spec clause (footprint: kept large blocks are bounded process-wide by
    // max(16 MiB, 4 MiB per live thread) and dropped once unused for LARGE_AGE large operations
    // of their cache, while a hot alloc/free loop keeps reusing its block: D-3.13).
    const MIB: usize = 1 << 20;
    let heap = Heap::new();
    let pages = FakePages::new();
    let alloc = |n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr;
    let free = |p| heap.free(&CSys, &pages, p).unwrap();
    let mapped = || heap.stats(&CSys, &pages).large_mapped;
    // A burst of five 6 MiB blocks, all freed: one live thread keeps 16 MiB at most, two blocks.
    let burst: Vec<usize> = (0..5).map(|_| alloc(6 * MIB)).collect();
    burst.into_iter().for_each(free);
    assert_eq!(mapped(), 12 * MIB, "kept past the bound");
    // Six more live threads raise the bound to 4 MiB each (28 MiB): the cache's own limit of
    // four blocks is what stops the next burst.
    for t in 1..=6 {
        pages.thread.set(t);
        free(alloc(48));
    }
    pages.thread.set(0);
    let burst: Vec<usize> = (0..5).map(|_| alloc(6 * MIB)).collect();
    burst.into_iter().for_each(free);
    assert_eq!(mapped(), 24 * MIB, "the bound scales with the live threads");
    // They exit: the bound is 16 MiB again, applied at the next free.
    for t in 1..=6 {
        pages.thread.set(t);
        heap.park(&CSys, &pages);
    }
    pages.thread.set(0);
    free(alloc(20 * MIB));
    assert_eq!(mapped(), 12 * MIB, "back within the bound once the threads exited");
    // Aging: an 8 MiB block the hot 1 MiB loop never takes goes after LARGE_AGE operations.
    assert!(heap.trim(&CSys, &pages));
    let hot = alloc(MIB);
    let cold = alloc(8 * MIB);
    free(cold);
    let maps = pages.maps.borrow().len();
    let mut p = hot;
    for _ in 0..LARGE_AGE / 2 {
        free(p);
        assert_eq!(mapped(), 9 * MIB, "the cold block is kept while young");
        p = alloc(MIB);
        assert_eq!(p, hot, "the hot block is reused");
    }
    free(p);
    assert_eq!(mapped(), MIB, "the cold block went after {LARGE_AGE} large operations");
    assert_eq!(pages.maps.borrow().len(), maps - 1, "the hot loop mapped nothing");
    // A new mapping is a large operation too: misses alone age kept blocks out.
    free(alloc(8 * MIB));
    let fresh: Vec<usize> = (0..LARGE_AGE).map(|_| alloc(2 * MIB)).collect();
    assert_eq!(mapped(), fresh.len() * 2 * MIB, "the kept blocks went after {LARGE_AGE} mappings");
    fresh.into_iter().for_each(free);
    assert!(heap.trim(&CSys, &pages));
    // With no bytes to keep, a freed block goes back at once.
    heap.set_keep_large(0);
    free(alloc(MIB));
    assert_eq!(mapped(), 0, "nothing is kept with the bound at 0");
}

// ------------------------------------------------------------------------------ secure blocks (D-X.11)

#[test]
fn secure_blocks_are_wiped_on_every_release_and_never_kept() {
    // Trace: no spec clause (secure heap blocks, the heap engine); D-X.11.
    let heap = Heap::new();
    let pages = FakePages::new();
    // Ordinary blocks, small and large, are never wiped, and a large one is kept (D-3.13).
    let s = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 40, ALIGN).unwrap();
    let l = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap();
    heap.free(&CSys, &pages, s.addr).unwrap();
    heap.free(&CSys, &pages, l.addr).unwrap();
    assert!(pages.wiped.borrow().is_empty() && pages.undumped.borrow().is_empty(), "ordinary blocks are never wiped");

    // A secure block: a fresh mapping of its own (zero, page-aligned), kept out of core dumps,
    // never the kept ordinary block.
    let a = heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 32, ALIGN).unwrap();
    assert!(a.zeroed && a.usable == PAGE && a.addr.is_multiple_of(PAGE));
    assert_ne!(a.addr, l.addr, "a kept ordinary block is not reused for a secure one");
    assert_eq!(*pages.undumped.borrow(), [(a.addr, PAGE)]);
    assert_eq!(heap.usable(&CSys, &pages, a.addr), Ok(PAGE));
    // `free`: wiped while still mapped (FakePages checks), then unmapped, not kept.
    heap.free(&CSys, &pages, a.addr).unwrap();
    assert_eq!(*pages.wiped.borrow(), [(a.addr, PAGE)]);
    assert!(!pages.maps.borrow().contains_key(&a.addr), "unmapped at once");
    assert_eq!(heap.free(&CSys, &pages, a.addr), Err(Misuse::InvalidPointer), "a released secure block is unknown");

    // Alignment and size as `alloc`'s.
    let al = heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, 1 << 16).unwrap();
    assert_eq!(al.addr % (1 << 16), 0, "over-page alignment");
    let zero = heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 0, ALIGN).unwrap();
    assert!(zero.usable == PAGE && zero.addr != al.addr, "size 0 is a unique block");
    assert!(heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 16, 3).is_none(), "not a power of two");
    assert!(heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 16, 0).is_none());
    assert!(heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, usize::MAX / 2 + 1, ALIGN).is_none(), "above PTRDIFF_MAX");

    // `resize`: within the mapping in place, without a wipe; beyond it into a new secure block,
    // the old one wiped (never remapped, even when large).
    let b = heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 3000, ALIGN).unwrap();
    let wipes = pages.wiped.borrow().len();
    let mut copied = None;
    for size in [10, PAGE] {
        let same = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, b.addr, size, |f, t, n| copied = Some((f, t, n))).unwrap().unwrap();
        assert_eq!(same.addr, b.addr, "in place");
    }
    assert_eq!((copied, pages.wiped.borrow().len()), (None, wipes), "no copy, no wipe in place");
    let moved = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, b.addr, 100_000, |f, t, n| copied = Some((f, t, n))).unwrap().unwrap();
    assert_eq!(copied, Some((b.addr, moved.addr, PAGE)), "the contents moved");
    assert_eq!(pages.wiped.borrow()[wipes..], [(b.addr, PAGE)], "the old block wiped");
    assert!(!pages.maps.borrow().contains_key(&b.addr));
    assert!(pages.undumped.borrow().contains(&(moved.addr, moved.usable)), "the new block is secure");
    let big = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, moved.addr, 400_000, |f, t, n| copied = Some((f, t, n))).unwrap().unwrap();
    assert_eq!(copied, Some((moved.addr, big.addr, moved.usable)), "a large secure block is copied, not remapped");
    assert_eq!(pages.wiped.borrow().last(), Some(&(moved.addr, moved.usable)));
    copied = None;
    let shrunk = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big.addr, 70_000, |f, t, n| copied = Some((f, t, n))).unwrap().unwrap();
    assert_eq!((shrunk.addr, copied), (big.addr, None), "a secure block shrinks in place");
    assert!(heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big.addr, usize::MAX / 2 + 1, |_, _, _| {}).unwrap().is_none(), "a failure leaves it");

    // A free from another thread (large blocks have no owner) wipes too.
    pages.thread.set(1);
    heap.free(&CSys, &pages, big.addr).unwrap();
    pages.thread.set(0);
    assert_eq!(pages.wiped.borrow().last(), Some(&(big.addr, big.usable)));

    // Thread exit (park), a fork child's parking of the other threads, and `trim` never hold a
    // secure block: a live one stays live and mapped, a released one was wiped at its release.
    let c = heap.alloc_secure(niji_rt::cap::Alloc::assume(), &CSys, &pages, 3 * PAGE, ALIGN).unwrap();
    let wipes = pages.wiped.borrow().len();
    pages.thread.set(1);
    heap.park(&CSys, &pages);
    pages.thread.set(0);
    heap.park_others(&CSys, &pages);
    heap.park(&CSys, &pages);
    heap.trim(&CSys, &pages);
    assert_eq!(pages.wiped.borrow().len(), wipes, "nothing released a live secure block");
    assert!(pages.maps.borrow().contains_key(&c.addr));
    for blk in [c, al, zero] {
        heap.free(&CSys, &pages, blk.addr).unwrap();
    }
    assert_eq!(pages.wiped.borrow()[wipes..], [(c.addr, c.usable), (al.addr, al.usable), (zero.addr, zero.usable)]);
    heap.trim(&CSys, &pages);
    assert_eq!(pages.wiped.borrow().len(), wipes + 3, "and nothing wipes them again");
    let st = heap.stats(&CSys, &pages);
    assert_eq!((st.in_use, st.large_blocks), (0, 0), "every secure mapping is gone");
}

// ------------------------------------------------------------------------------ shards (D-3.10)

/// The node each segment (a mapping of 16 MiB or more at a 16 MiB boundary: the first one also
/// holds registries, D-3.19) asked for, by base.
fn segment_nodes(pages: &FakePages) -> BTreeMap<usize, Option<u32>> {
    // A segment starts at a 16 MiB boundary inside a mapping (after the registries in the first).
    pages.maps.borrow().iter().filter(|&(&b, m)| b.next_multiple_of(SEG) < b + m.len).map(|(&b, m)| (b.next_multiple_of(SEG), m.node)).collect()
}

#[test]
fn shards_place_their_memory_on_their_node() {
    // Trace: no spec clause (NUMA placement of the heap's shards); D-3.10, D-3.12, M3.
    let heap = Heap::new();
    let pages = FakePages::new();
    heap.set_numa(true);
    pages.shard.set(5);
    let a = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    // Another thread, on node 9.
    pages.thread.set(1);
    pages.shard.set(9);
    let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    let segs = segment_nodes(&pages);
    assert_eq!(segs.values().copied().collect::<Vec<_>>(), [Some(5), Some(9)], "one segment per shard, on its node");
    assert_ne!(a.addr / SEG, b.addr / SEG, "shards never share a segment");
    assert_eq!(segs.get(&(a.addr / SEG * SEG)), Some(&Some(5)));
    let big = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap();
    assert_eq!(pages.maps.borrow()[&big.addr].node, Some(9), "large blocks too");
    heap.set_numa(false);
    pages.thread.set(2);
    pages.shard.set(11);
    heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    assert_eq!(segment_nodes(&pages).values().filter(|n| n.is_none()).count(), 1, "without NUMA: the default policy");
}

#[test]
fn under_an_address_space_limit_a_moved_thread_takes_held_slabs_before_a_new_segment() {
    // Trace: no spec clause (address space under a limit, T14; a thread that changes node mid-run,
    // GitHub issue #21); D-3.12, D-3.22. Node 0's shard holds a never-used
    // mapped slab (one class used of its segment's first 16) or empty slabs (a whole segment of
    // 64 KiB blocks, freed). The thread then runs on node 1: under a limit it takes node 0's
    // slab; without one its node gets a segment of its own (placement per node).
    for empty in [false, true] {
        for limit in [None, Some(1usize << 30)] {
            let heap = Heap::new();
            let pages = FakePages::new();
            heap.set_numa(true);
            pages.shard.set(0);
            let a = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
            if empty {
                // 62 slabs of four 64 KiB blocks fill the segment's other slabs (no never-used
                // slab is left); freed, they go back to shard 0 as empty slabs.
                let big: Vec<usize> = (0..62 * 4).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr).collect();
                assert_eq!(segment_nodes(&pages).len(), 1, "the 64 KiB blocks fit the first segment");
                for p in big {
                    heap.free(&CSys, &pages, p).unwrap();
                }
            }
            pages.limit.set(limit);
            pages.thread.set(1);
            pages.shard.set(1);
            let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 200, ALIGN).unwrap();
            let segs = segment_nodes(&pages);
            if limit.is_some() {
                assert_eq!(segs.len(), 1, "empty slabs {empty}: under a limit node 1 maps no segment while node 0 holds slabs: {segs:?}");
                assert_eq!(b.addr / SEG, a.addr / SEG, "empty slabs {empty}: the block lies in node 0's segment");
            } else {
                assert_eq!(segs.values().copied().collect::<Vec<_>>(), [Some(0), Some(1)], "empty slabs {empty}: without a limit node 1 gets its segment");
            }
        }
    }
}

#[test]
fn a_segment_after_the_first_maps_one_growth_step_first() {
    // Trace: no spec clause (address space of the heap's segments, T14; GitHub issue #21); D-3.22,
    // D-3.24. The first reservation's segment maps its metadata and 16 slabs (start-up); a segment
    // mapped after it (here node 1's) maps its metadata and 8, the step a segment grows by, and
    // then grows by that step. Mapping 16 there left a second node 8 slabs (2 MiB) of address
    // space above the first node's next growth, under a limit too.
    let (meta, slab) = (256usize << 10, 256usize << 10);
    let heap = Heap::new();
    let pages = FakePages::new();
    heap.set_numa(true);
    pages.shard.set(0);
    let a = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap().addr;
    let first = meta + 16 * slab;
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first, "the first segment: metadata and 16 slabs");
    pages.thread.set(1);
    pages.shard.set(1);
    // 64 KiB blocks, four per slab: 32 fill node 1's first 8 slabs, the 33rd takes a ninth.
    let mut big: Vec<usize> = (0..8 * 4).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr).collect();
    assert_eq!(segment_nodes(&pages).values().copied().collect::<Vec<_>>(), [Some(0), Some(1)], "node 1 has a segment of its own");
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first + meta + 8 * slab, "node 1's segment maps its metadata and 8 slabs first");
    big.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr);
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first + meta + 16 * slab, "then it grows by 8 slabs");
    // Another mapping inside the next step (e.g. a later segment's head in the
    // window's last page, the locale archive under a limit): the growth maps the 3 slabs below
    // it instead of ending the segment, and only a step with no slab free maps a new segment.
    let seg1 = big[0] & !(SEG - 1);
    pages.maps.borrow_mut().insert(seg1 + meta + 19 * slab, Mapping { len: PAGE, slot: usize::MAX, node: None });
    // 31 blocks fill the 16 mapped slabs (the ninth holds one), the next one needs a seventeenth.
    big.extend((0..31).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr));
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first + meta + 16 * slab, "16 slabs filled, nothing grown");
    big.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr);
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first + meta + 19 * slab, "the refused step maps the 3 slabs below the other mapping");
    assert_eq!(big.last().map(|&p| p & !(SEG - 1)), Some(seg1), "the block lies in the grown segment");
    big.extend((0..11).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr));
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first + meta + 19 * slab, "19 slabs filled, nothing grown");
    big.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr);
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, first + 2 * meta + 27 * slab, "no slab fits: a new segment with its metadata and 8 slabs");
    assert_ne!(big.last().map(|&p| p & !(SEG - 1)), Some(seg1), "the block lies in the new segment");
    pages.maps.borrow_mut().remove(&(seg1 + meta + 19 * slab));
    for p in big.into_iter().chain([a]) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn one_allowed_node_never_reads_the_node() {
    // Trace: no spec clause (NUMA placement of the heap's shards); D-3.12 as amended by D-3.20.
    // One allowed node: the set is asked once, on the first slow path; the thread's node is never
    // read, not on a cache's first choice and not on a slab refill; placement stays first touch.
    let heap = Heap::new();
    let pages = FakePages::new();
    pages.nodes.set(1);
    pages.shard.set(5);
    assert_eq!(pages.node_asks.get(), 0, "nothing asked before the first allocation");
    let mut blocks = Vec::new();
    // Enough 64-byte blocks to fill several slabs: each new slab is a refill (a slow path).
    for _ in 0..20_000 {
        blocks.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 64, ALIGN).unwrap().addr);
    }
    pages.thread.set(1);
    pages.shard.set(9);
    blocks.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 64, ALIGN).unwrap().addr);
    assert_eq!(pages.node_asks.get(), 1, "the allowed-node set is asked exactly once");
    assert_eq!(pages.shard_reads.get(), 0, "one node: the thread's node is never read");
    let segs = segment_nodes(&pages);
    assert_eq!(segs.len(), 1, "both threads use shard 0's one segment: {segs:?}");
    assert!(segs.values().all(Option::is_none), "one node: the kernel's default placement");
}

#[test]
fn several_allowed_nodes_place_each_threads_slabs_on_its_node() {
    // Trace: no spec clause (NUMA placement of the heap's shards); D-3.12 as amended by D-3.20.
    // Two allowed nodes and no `set_numa` call: the heap turns placement on itself, reads the
    // node on slow paths only (never per allocation), and each thread's slabs sit on its node.
    let heap = Heap::new();
    let pages = FakePages::new();
    pages.nodes.set(2);
    pages.shard.set(0);
    let a = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    let reads_after_first = pages.shard_reads.get();
    assert!(reads_after_first >= 1, "the first slow path reads the node");
    for _ in 0..100 {
        heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    }
    assert_eq!(pages.shard_reads.get(), reads_after_first, "no node read on the fast path");
    pages.thread.set(1);
    pages.shard.set(1);
    let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    assert_eq!(pages.node_asks.get(), 1, "the allowed-node set is asked exactly once");
    let segs = segment_nodes(&pages);
    assert_eq!(segs.get(&(a.addr / SEG * SEG)), Some(&Some(0)), "node 0's slab on node 0: {segs:?}");
    assert_eq!(segs.get(&(b.addr / SEG * SEG)), Some(&Some(1)), "node 1's slab on node 1: {segs:?}");
}

#[test]
fn a_shard_that_cannot_map_takes_free_slabs_of_another_shard() {
    // The donor is the caller's next shard, its previous shard, and a distant one.
    for (donor, caller) in [(0, 1), (1, 0), (0, 5)] {
        borrow_from_another_shard(donor, caller);
    }
}

fn borrow_from_another_shard(donor: usize, caller: usize) {
    // Trace: no spec clause (allocation under an address-space limit: no spurious ENOMEM while
    // another shard holds free slabs); D-3.10, D-3.12.
    let _wd = Watchdog::new("a_shard_that_cannot_map_takes_free_slabs_of_another_shard", 30);
    let heap = Heap::new();
    let pages = FakePages::new();
    // Shard 0 maps its segment; thread 1 on shard 1 gets its cache (via a large block) but no segment.
    // A segment maps its slabs as they are used: nine classes leave seven mapped slabs free.
    pages.shard.set(donor);
    for size in [100, 16, 32, 48, 64, 80, 96, 128, 160] {
        heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, ALIGN).unwrap();
    }
    pages.thread.set(1);
    pages.shard.set(caller);
    let big = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap();
    heap.free(&CSys, &pages, big.addr).unwrap();
    // The limit now leaves no room for another segment.
    let mapped: usize = pages.maps.borrow().values().map(|m| m.len).sum();
    pages.limit.set(Some(mapped));
    let segs_before = segment_nodes(&pages).len();
    let mut got = Vec::new();
    // Small, odd-class, aligned and larger-small requests all share the slab refill.
    for (size, align) in [(100, ALIGN), (24, ALIGN), (1000, ALIGN), (64, 64), (200, 256), (5000, ALIGN), (MAX_SMALL, ALIGN)] {
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, align).unwrap(); // no spurious ENOMEM while another shard holds free slabs
        assert_eq!(b.addr % align, 0);
        assert!(segment_nodes(&pages).contains_key(&(b.addr / SEG * SEG)), "the block lies in an existing segment");
        got.push(b.addr);
    }
    assert_eq!(segment_nodes(&pages).len(), segs_before, "nothing was mapped");
    // Blocks freed by the borrowing thread go home: shard 0 serves them again afterwards.
    for &a in &got {
        heap.free(&CSys, &pages, a).unwrap();
    }
    pages.thread.set(0);
    pages.shard.set(donor);
    for _ in 0..50 {
        heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    }
    // A request no shard can serve still fails (the fallback is bounded).
    pages.thread.set(1);
    pages.shard.set(caller);
    assert!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 24, ALIGN).is_none());
}

#[test]
fn a_thread_whose_cache_cannot_be_made_takes_a_parked_cache_of_another_shard() {
    // Trace: no spec clause (allocation under an address-space limit: no spurious ENOMEM when a new
    // thread's cache chunk cannot be mapped but another shard has a parked cache); D-3.10, D-3.11.
    let _wd = Watchdog::new("a_thread_whose_cache_cannot_be_made_takes_a_parked_cache_of_another_shard", 30);
    let heap = Heap::new();
    let pages = FakePages::new();
    // Thread 0 on shard 0 has a cache and a segment; thread 1 on shard 3 gets its segment.
    pages.shard.set(0);
    heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    pages.thread.set(1);
    pages.shard.set(3);
    heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap();
    // A segment maps its slabs as they are used: 60 slabs of 64 KiB blocks,
    // freed, leave 59 empty slabs on shard 3, more than a cache chunk has caches, so the new
    // threads below run out of cache room, not of slabs.
    let big: Vec<usize> = (0..240).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr).collect();
    for p in big {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // No room for any further mapping. "New threads" (their cache word cleared, nothing parked) use up
    // the cache chunk and then cannot make a cache.
    let mapped: usize = pages.maps.borrow().values().map(|m| m.len).sum();
    pages.limit.set(Some(mapped));
    let mut last = Some(());
    for _ in 0..64 {
        pages.slots[1].store(0, Ordering::Relaxed);
        last = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).map(|_| ());
        if last.is_none() {
            break;
        }
    }
    assert!(last.is_none(), "the cache chunk is spent and no cache can be made");
    // Thread 0 exits: its cache is parked on shard 0. A new thread on shard 3 takes it.
    pages.thread.set(0);
    pages.shard.set(0);
    heap.park(&CSys, &pages);
    pages.thread.set(1);
    pages.shard.set(3);
    pages.slots[1].store(0, Ordering::Relaxed);
    let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).unwrap(); // no spurious ENOMEM
    heap.free(&CSys, &pages, b.addr).unwrap();
    // Nothing is left to take now: the next new thread fails, bounded.
    pages.slots[1].store(0, Ordering::Relaxed);
    assert!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 100, ALIGN).is_none());
}

#[test]
fn blocks_return_to_their_owner_whoever_frees_them() {
    let _wd = Watchdog::new("blocks_return_to_their_owner_whoever_frees_them", 30);
    // Clauses: s3_1_t_0, s3_1_f_3 (D-3.11, M4).
    let heap = Heap::new();
    let pages = FakePages::new();
    // Thread 0 on node 3 allocates; thread 1 on node 4 frees everything (remote frees).
    pages.shard.set(3);
    let mine: Vec<_> = (0..1000).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr).collect();
    pages.thread.set(1);
    pages.shard.set(4);
    for &p in &mine {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.free(&CSys, &pages, mine[0]), Err(Misuse::DoubleFree), "detected across threads");
    // Thread 1 allocates from its own slab, on its own node's segment.
    let again = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap();
    assert!(!mine.contains(&again.addr), "thread 1 allocates from its own slab");
    assert_ne!(again.addr / SEG, mine[0] / SEG);
    // The owner collects the remote frees and reuses the blocks.
    pages.thread.set(0);
    assert_eq!(heap.stats(&CSys, &pages).in_use, 48, "uncollected remote frees count as free (D-3.4)");
    heap.trim(&CSys, &pages);
    let reused = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap();
    assert_eq!(reused.addr, mine[0], "thread 0 gets its first block back");
    // realloc moves a block into the calling thread's cache.
    pages.thread.set(1);
    let moved = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, reused.addr, 5000, |_, _, _| {}).unwrap().unwrap();
    assert_eq!(moved.addr / SEG, again.addr / SEG);
    heap.free(&CSys, &pages, moved.addr).unwrap();
    heap.free(&CSys, &pages, again.addr).unwrap();
    pages.thread.set(0);
    heap.trim(&CSys, &pages);
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn a_remote_free_landing_after_the_owners_scan_is_collected_later() {
    let _wd = Watchdog::new("a_remote_free_landing_after_the_owners_scan_is_collected_later", 30);
    // Clauses: s3_1_f_3 (D-3.15: a late remote free is seen by this collection or queues the slab again).
    let heap = Rc::new(Heap::new());
    let pages = FakePages::new();
    let x = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr;
    let y = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr;
    // Thread 1 frees x: the slab goes on thread 0's pending list.
    pages.thread.set(1);
    heap.free(&CSys, &pages, x).unwrap();
    // Thread 1 frees y; once it has pinned the slab, and before its remote bit is set, thread 0
    // collects (trim): it takes the slab off its pending list and scans past y's word.
    let h = Rc::clone(&heap);
    *pages.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
        p.thread.set(0);
        h.trim(&CSys, p);
        p.thread.set(1);
    }));
    heap.free(&CSys, &pages, y).unwrap();
    assert!(pages.hook.borrow().is_none(), "the race point was reached");
    // The next collection must see y: both blocks come back (lowest free block first).
    pages.thread.set(0);
    heap.trim(&CSys, &pages);
    let mut again = [0; 2].map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr);
    again.sort_unstable();
    let mut want = [x, y];
    want.sort_unstable();
    assert_eq!(again, want, "a remote free after the owner's scan was never collected (leak)");
}

#[test]
fn a_remote_double_free_whose_slab_moved_its_bitmap_is_refused() {
    // Clauses: s3_1_f_3 (D-3.32: a remote free checks after its pin that the slab's bitmap slot is
    // the one it read; a double free racing the slab's release and new placement is refused).
    let _wd = Watchdog::new("a_remote_double_free_whose_slab_moved_its_bitmap_is_refused", 30);
    let heap = Rc::new(Heap::new());
    let pages = FakePages::new();
    // Thread 0 fills its first 48-byte slab (5461 blocks) and starts a second one, then frees
    // every block of the first but `x`: the first slab is no longer current and holds one block.
    let blocks: Vec<_> = (0..6000).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr).collect();
    let first = blocks[0] & !((1 << 18) - 1);
    let x = blocks[0];
    for &p in blocks[1..].iter().filter(|&&p| p & !((1 << 18) - 1) == first) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // Thread 1 frees x. After its check of x's bit and before its pin, thread 0 frees x too (the
    // slab empties and goes home) and a 16-byte block takes the slab again: a 16-byte class needs
    // a 2 KiB bitmap, longer than the 48-byte class's 1 KiB slot, so the slab gets a new slot.
    let h = Rc::clone(&heap);
    pages.hook_at.set(RacePoint::RemoteChecked);
    *pages.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
        p.thread.set(0);
        h.free(&CSys, p, x).unwrap();
        let y = h.alloc(niji_rt::cap::Alloc::assume(), &CSys, p, 16, ALIGN).unwrap().addr;
        assert_eq!(y & !((1 << 18) - 1), first, "the emptied slab is taken again");
        p.thread.set(1);
    }));
    pages.thread.set(1);
    assert_eq!(heap.free(&CSys, &pages, x), Err(Misuse::DoubleFree), "a free whose slab moved its bitmap was taken");
    assert!(pages.hook.borrow().is_none(), "the race point was reached");
    // The refused free gave its pin back: the slab's 16-byte blocks still come and go.
    pages.thread.set(0);
    let z = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 16, ALIGN).unwrap().addr;
    heap.free(&CSys, &pages, z).unwrap();
}

#[test]
fn a_remote_double_free_whose_slab_changed_owner_is_refused() {
    // Clauses: s3_1_f_3 (a remote free checks after its pin that R_OWNER still matches the
    // owner read before the pin; a double free racing slab release and re-adoption by another
    // owner with the same bitmap slot is refused without setting a stray remote bit or leaving
    // a pin behind).
    let _wd = Watchdog::new("a_remote_double_free_whose_slab_changed_owner_is_refused", 30);

    // 1. Slab released and re-adopted by thread 2 for the same class (same R_BITS, new R_OWNER).
    let heap = Rc::new(Heap::new());
    let pages = FakePages::new();
    let blocks: Vec<_> = (0..6000)
        .map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr)
        .collect();
    let first = blocks[0] & !((1 << 18) - 1);
    let x = blocks[0];
    for &p in blocks[1..].iter().filter(|&&p| p & !((1 << 18) - 1) == first) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    let adopted = Rc::new(Cell::new(0usize));
    let adopted_cb = Rc::clone(&adopted);
    let h = Rc::clone(&heap);
    pages.hook_at.set(RacePoint::RemoteChecked);
    *pages.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
        p.thread.set(0);
        h.free(&CSys, p, x).unwrap();
        p.thread.set(2);
        let y = h.alloc(niji_rt::cap::Alloc::assume(), &CSys, p, 48, ALIGN).unwrap().addr;
        assert_eq!(y, x, "thread 2 re-adopted the emptied slab with the same bitmap slot");
        adopted_cb.set(y);
        p.thread.set(1);
    }));
    pages.thread.set(1);
    assert_eq!(heap.free(&CSys, &pages, x), Err(Misuse::DoubleFree), "stale-owner remote double free must be refused");
    assert!(pages.hook.borrow().is_none(), "the race point was reached");
    pages.thread.set(0);
    heap.trim(&CSys, &pages);
    pages.thread.set(2);
    let y = adopted.get();
    assert_eq!(heap.free(&CSys, &pages, y), Ok(()), "new owner's live block must not have a stray remote bit");
    heap.set_keep_empty(0);
    heap.park(&CSys, &pages);
    assert!(heap.stats(&CSys, &pages).empty_slabs >= 1, "unpinned slab returned to shard on park");

    // 2. Slab released and still unowned (R_OWNER == 0, same R_BITS).
    let heap2 = Rc::new(Heap::new());
    let pages2 = FakePages::new();
    let blocks2: Vec<_> = (0..6000)
        .map(|_| heap2.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages2, 48, ALIGN).unwrap().addr)
        .collect();
    let first2 = blocks2[0] & !((1 << 18) - 1);
    let x2 = blocks2[0];
    for &p in blocks2[1..].iter().filter(|&&p| p & !((1 << 18) - 1) == first2) {
        heap2.free(&CSys, &pages2, p).unwrap();
    }
    let h2 = Rc::clone(&heap2);
    pages2.hook_at.set(RacePoint::RemoteChecked);
    *pages2.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
        p.thread.set(0);
        h2.free(&CSys, p, x2).unwrap();
        p.thread.set(1);
    }));
    pages2.thread.set(1);
    assert_eq!(heap2.free(&CSys, &pages2, x2), Err(Misuse::DoubleFree), "unowned-slab remote double free must be refused");
    assert!(pages2.hook.borrow().is_none(), "the race point was reached");
    pages2.thread.set(2);
    let y2 = heap2.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages2, 48, ALIGN).unwrap().addr;
    assert_eq!(y2, x2, "thread 2 adopts the unowned slab cleanly");
    assert_eq!(heap2.free(&CSys, &pages2, y2), Ok(()), "no stray remote bit left on the unowned slab");
}

#[test]
fn a_refused_remote_double_free_leaves_no_pin_behind() {
    // Clauses: s3_1_f_3 (D-3.15: a refused remote free gives its pin back, or the slab never goes home).
    let _wd = Watchdog::new("a_refused_remote_double_free_leaves_no_pin_behind", 30);
    let run = |double: bool| {
        let heap = Heap::new();
        let pages = FakePages::new();
        let mine: Vec<_> = (0..20_000).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap().addr).collect();
        pages.thread.set(1);
        for &p in &mine {
            heap.free(&CSys, &pages, p).unwrap();
        }
        if double {
            assert_eq!(heap.free(&CSys, &pages, mine[0]), Err(Misuse::DoubleFree));
        }
        pages.thread.set(0);
        heap.trim(&CSys, &pages);
        heap.trim(&CSys, &pages);
        heap.stats(&CSys, &pages).releasable
    };
    let clean = run(false);
    assert!(clean > 0, "emptied slabs went back to their shard");
    assert_eq!(run(true), clean, "a refused double free pinned its slab: it was never released");
}

#[test]
fn realloc_takes_one_fused_path_and_forecasts_growth() {
    // Trace: no spec clause beyond s3_1_c_7 (fused small resize, growth forecast); D-3.11, S6.
    let heap = Heap::new();
    let pages = FakePages::new();
    let a = |n: usize| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap();
    let resize = |p: usize, n: usize| {
        let mut copied = None;
        let r = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, p, n, |f, t, len| copied = Some((f, t, len)));
        (r, copied)
    };
    // Current slabs for the target classes below, so that the moves take the fused path.
    for n in [16, 80, 192] {
        let w = a(n).addr;
        heap.free(&CSys, &pages, w).unwrap();
    }
    // `malloc`'d blocks keep their own class: no forecast outside `resize`.
    let b = a(20);
    assert_eq!((b.usable, heap.usable(&CSys, &pages, b.addr)), (32, Ok(32)), "malloc(20) is not forecast");
    // Hint words: fill two bitmap words of the class-32 slab, so the cache searches a later word.
    let fill: Vec<usize> = (0..130).map(|_| a(32).addr).collect();
    let old = fill[5];
    // Growth past the class moves, copying the whole old slot, into the class for twice the request.
    let (r, copied) = resize(old, 40);
    let grown = r.unwrap().unwrap();
    assert_eq!(copied, Some((old, grown.addr, 32)), "the old block's contents moved");
    assert_eq!(grown.usable, CLASSES[class_for(80, ALIGN).unwrap()], "the forecast class (2 x 40)");
    assert_eq!(heap.usable(&CSys, &pages, grown.addr), Ok(grown.usable), "the new block is live at its class");
    assert_eq!(heap.usable(&CSys, &pages, old), Err(Misuse::DoubleFree), "the old block is free");
    // The old block is free and searched first again: the next allocation of its class gets it.
    assert_eq!(a(32).addr, old, "the freed slot is the cache's next block of its class");
    let old2 = fill[6];
    let g2 = resize(old2, 33).0.unwrap().unwrap();
    // A freed block is a double free for `resize`, in the fused path as in the general one.
    assert_eq!(resize(old2, 50).0, Err(Misuse::DoubleFree), "resize after a fused move");
    assert_eq!(heap.free(&CSys, &pages, old2), Err(Misuse::DoubleFree), "free after a fused move");
    heap.free(&CSys, &pages, fill[7]).unwrap();
    assert_eq!(resize(fill[7], 10).0, Err(Misuse::DoubleFree), "resize after free");
    // The caller's next doubling stays in place, with no copy, and the class does not go stale.
    let (r, copied) = resize(grown.addr, 80);
    assert_eq!((r.unwrap().unwrap().addr, copied), (grown.addr, None), "in place");
    assert_eq!(heap.usable(&CSys, &pages, grown.addr), Ok(80));
    let (r, copied) = resize(grown.addr, 81);
    let g3 = r.unwrap().unwrap();
    assert_eq!(copied, Some((grown.addr, g3.addr, 80)));
    assert_eq!((g3.usable, heap.usable(&CSys, &pages, g3.addr)), (176, Ok(176)), "forecast 162 -> class 176");
    // A shrink below half the next class down moves without a forecast, copying the request.
    let (r, copied) = resize(g3.addr, 10);
    let small = r.unwrap().unwrap();
    assert_eq!((small.usable, copied), (16, Some((g3.addr, small.addr, 10))));
    assert_eq!(heap.usable(&CSys, &pages, g3.addr), Err(Misuse::DoubleFree));
    // A block another thread freed is not live for its owner's `resize`.
    let x = a(40).addr;
    pages.thread.set(1);
    heap.free(&CSys, &pages, x).unwrap();
    pages.thread.set(0);
    assert_eq!(resize(x, 90).0, Err(Misuse::DoubleFree), "remotely freed, then resized by the owner (to class 192)");
    // Above the cap: no forecast.
    let y = a(1024).addr;
    let big = resize(y, 1500).0.unwrap().unwrap();
    assert_eq!(big.usable, CLASSES[class_for(1500, ALIGN).unwrap()], "no forecast above FORECAST_CAP");
    for p in [g2.addr, small.addr, big.addr] {
        heap.free(&CSys, &pages, p).unwrap();
    }
}

#[test]
fn every_class_places_blocks_by_index_and_finds_them_again() {
    // Trace: s3_1_c_1, s3_1_c_3, s3_1_c_5 (alignment, usable size, in-place resize, release and
    // reuse for every size class); D-3.18 (the shift form of power-of-two classes), D-3.16.
    const SLAB: usize = 1 << 18;
    let heap = Heap::new();
    let pages = FakePages::new();
    for (c, &size) in CLASSES.iter().enumerate() {
        // Past the first bitmap word where the slab has the blocks for it.
        let count = (SLAB / size).min(130);
        let blocks: Vec<usize> = (0..count).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, ALIGN).unwrap().addr).collect();
        let first = blocks[0];
        for (i, &p) in blocks.iter().enumerate() {
            assert_eq!(p - first, i * size, "class {c} ({size} B): block {i} sits at index times size");
            assert_eq!(p % ALIGN, 0, "class {c}: block {i} aligned");
            assert_eq!(heap.usable(&CSys, &pages, p), Ok(size), "class {c}: block {i} usable size");
        }
        for (i, &p) in blocks.iter().enumerate() {
            // Interior addresses at the alignment step, and the middle of the block.
            for inner in [ALIGN, size / 2, size - ALIGN] {
                if inner != 0 && inner < size {
                    assert_eq!(heap.free(&CSys, &pages, p + inner), Err(Misuse::InvalidPointer), "class {c}: {inner} B inside block {i}");
                }
            }
            if size > ALIGN && i % 7 == 0 {
                let kept = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, p, size - ALIGN, |_, _, _| {}).unwrap().unwrap();
                assert_eq!(kept.addr, p, "class {c}: block {i} resized within its class stays in place");
            }
        }
        // Free from the top, so the lowest free block is the next one handed out again.
        for (i, &p) in blocks.iter().enumerate().rev() {
            assert_eq!(heap.free(&CSys, &pages, p), Ok(()), "class {c}: block {i} freed");
            assert_eq!(heap.free(&CSys, &pages, p), Err(Misuse::DoubleFree), "class {c}: block {i} freed twice");
        }
        assert_eq!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, ALIGN).unwrap().addr, first, "class {c}: block 0 reused");
        heap.free(&CSys, &pages, first).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn freed_blocks_of_another_slab_are_reused_before_fresh_words() {
    // Trace: no spec clause (block placement): a class whose current slab
    // has no free block below its touched frontier takes its partial slab when a bitmap word of
    // that slab's written blocks is free, and opens a fresh word of the current slab otherwise.
    const SLAB: usize = 1 << 18;
    const SIZE: usize = 288;
    for (freed, switches) in [(300, true), (64, true), (63, false)] {
        let heap = Heap::new();
        let pages = FakePages::new();
        let a: Vec<usize> = (0..SLAB / SIZE).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, SIZE, ALIGN).unwrap().addr).collect();
        let a0 = a[0];
        assert!(a.iter().all(|&p| (a0..a0 + SLAB).contains(&p)), "the first slab holds {} blocks", a.len());
        // The second slab: its first four words (256 blocks) are written.
        let b: Vec<usize> = (0..256).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, SIZE, ALIGN).unwrap().addr).collect();
        assert!(b.iter().all(|&p| !(a0..a0 + SLAB).contains(&p)) && b[255] == b[0] + 255 * SIZE);
        for &p in &a[..freed] {
            heap.free(&CSys, &pages, p).unwrap();
        }
        let next = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, SIZE, ALIGN).unwrap().addr;
        if switches {
            assert_eq!(next, a0, "{freed} written blocks free in the first slab: its lowest is reused before a fresh word");
            for (i, &p) in a[1..freed].iter().enumerate() {
                assert_eq!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, SIZE, ALIGN).unwrap().addr, p, "first slab block {} reused", i + 1);
            }
            // The first slab is full again: the second continues where it stopped.
            assert_eq!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, SIZE, ALIGN).unwrap().addr, b[0] + 256 * SIZE);
        } else {
            assert_eq!(next, b[0] + 256 * SIZE, "{freed} free blocks (less than a word): the current slab opens its next word");
        }
    }
}

#[test]
fn the_free_fast_path_finds_each_blocks_own_slab() {
    // Trace: no spec clause (the free fast path's slab hints); D-3.11, S6.
    const SLAB: usize = 1 << 18;
    let heap = Heap::new();
    let pages = FakePages::new();
    let a = |n: usize| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr;
    // An older slab: fill a 32-byte slab, so the next block opens a new current slab; a free
    // into the old one must not be applied to the new one's bitmap.
    let per = SLAB / 32;
    let old: Vec<usize> = (0..per).map(|_| a(32)).collect();
    let new = a(32);
    assert_eq!(new & (SLAB - 1), old[0] & (SLAB - 1), "block 0 of the next slab");
    assert_ne!((new / SLAB) % 16, (old[0] / SLAB) % 16, "the test needs the two slabs in different hint words");
    heap.free(&CSys, &pages, old[0]).unwrap();
    assert_eq!(heap.free(&CSys, &pages, new), Ok(()), "the new slab's block 0 is still live");
    assert_eq!(heap.free(&CSys, &pages, old[0]), Err(Misuse::DoubleFree));
    assert_eq!(heap.free(&CSys, &pages, new), Err(Misuse::DoubleFree));
    assert_eq!(heap.stats(&CSys, &pages).in_use, (per - 1) * 32);
    for &p in &old[1..] {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // Mixed classes, at their boundaries: every free reaches its own block, in any order.
    let sizes = [16, 17, 32, 33, 128, 129, 1024, 1025, 4096, 4097, 65536];
    for round in 0..3 {
        let live: Vec<(usize, usize)> = sizes.iter().map(|&n| (a(n), n)).collect();
        let class_size = |n: usize| CLASSES[class_for(n, ALIGN).unwrap()];
        assert_eq!(heap.stats(&CSys, &pages).in_use, sizes.iter().map(|&n| class_size(n)).sum::<usize>());
        for &(p, n) in &live {
            assert_eq!(heap.usable(&CSys, &pages, p), Ok(class_size(n)));
            assert_eq!(heap.free(&CSys, &pages, p + 8), Err(Misuse::InvalidPointer), "inside a block ({n} B)");
        }
        // Free in an order that differs from the allocation order each round.
        let mut order: Vec<usize> = (0..live.len()).collect();
        order.rotate_left(round * 4 + 1);
        if round == 1 {
            order.reverse();
        }
        for (k, &i) in order.iter().enumerate() {
            heap.free(&CSys, &pages, live[i].0).unwrap();
            assert_eq!(heap.free(&CSys, &pages, live[i].0), Err(Misuse::DoubleFree), "{} B", live[i].1);
            for &j in &order[k + 1..] {
                assert_eq!(heap.usable(&CSys, &pages, live[j].0), Ok(class_size(live[j].1)), "a neighbour stays live");
            }
        }
        assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
    }
    // Another thread's free of a block of a class it also has a current slab of: a remote free.
    let x = a(48);
    pages.thread.set(1);
    let y = a(48);
    heap.free(&CSys, &pages, x).unwrap();
    assert_eq!(heap.free(&CSys, &pages, x), Err(Misuse::DoubleFree), "twice remotely");
    heap.free(&CSys, &pages, y).unwrap();
    pages.thread.set(0);
    assert_eq!(heap.free(&CSys, &pages, x), Err(Misuse::DoubleFree), "remotely, then by the owner");
    heap.trim(&CSys, &pages);
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn malloc_reuses_blocks_freed_into_several_words() {
    // Trace: no spec clause (the allocation hint's free groups); D-3.16.
    let heap = Heap::new();
    let pages = FakePages::new();
    // Five bitmap words of 16-byte blocks in use: the class's first slab, from block 0.
    let live: Vec<usize> = (0..320).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 8, ALIGN).unwrap().addr).collect();
    for (i, &p) in live.iter().enumerate() {
        assert_eq!(p, live[0] + i * 16, "block {i} of one slab");
    }
    for round in 0..3 {
        // gawk's regex sets: frees into words 4, 3, 3 and 2, then as many mallocs: the hint
        // word first, then the lowest free block of the free groups - malloc's way (the fast
        // path, then `alloc_group` at the top of `malloc_general`), never the slow path.
        let freed = [live[4 * 64 + 5], live[3 * 64 + 9], live[3 * 64 + 10], live[2 * 64 + 7]];
        for &p in &freed {
            heap.free(&CSys, &pages, p).unwrap();
        }
        let malloc = |m: usize| {
            let b = Heap::alloc_fast(niji_rt::cap::Alloc::assume(), &pages, 8, ALIGN).or_else(|| Heap::alloc_group(niji_rt::cap::Alloc::assume(), &pages, 8));
            assert!(b.is_some(), "round {round}: malloc {m} left the fast path and alloc_group");
            b.map_or(0, |b| b.addr)
        };
        let mut got: Vec<usize> = (0..4).map(malloc).collect();
        got.sort_unstable();
        let mut want = freed.to_vec();
        want.sort_unstable();
        assert_eq!(got, want, "round {round}: the freed blocks come back");
    }
    // Words 0-4 are full again: the next block is the lowest free one, block 320.
    let next = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 8, ALIGN).unwrap().addr;
    assert_eq!(next, live[0] + 320 * 16, "word 5's first block");
    for p in live.into_iter().chain([next]) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn segments_are_aligned_and_found_from_any_address() {
    // Trace: no spec clause (the heap's segment registry); D-3.10, M5.
    let heap = Heap::new();
    let pages = FakePages::new();
    // 64 KiB blocks: four per slab, 252 per segment, so this spans four segments.
    let blocks: Vec<_> = (0..900).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 65536, ALIGN).unwrap().addr).collect();
    let segs = segment_nodes(&pages);
    assert_eq!(segs.len(), 4);
    for &p in &blocks {
        assert!(segs.contains_key(&(p / SEG * SEG)), "every block lies in a registered, aligned segment");
        assert_eq!(heap.usable(&CSys, &pages, p), Ok(65536));
    }
    for &p in blocks.iter().rev() {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // Three whole segments and the fourth as far as used: 36 slabs in
    // use, 40 mapped by growth steps of at most 8 (16, 24, 32, 40).
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, 3 * SEG + (256 << 10) + 40 * (256 << 10));
}

#[test]
fn a_large_block_in_a_segments_unmapped_tail_is_found_as_large() {
    // Trace: no spec clause (the heap's block lookup); D-3.10, D-3.13.
    // Invariant: a segment maps its 16 MiB window only as far as it is used, so another mapping
    // (here a large block) can sit in the window's unmapped tail. An address there belongs to no
    // slab: free, usable and realloc take it to the large-block table, which knows the block and
    // reports any other address there as invalid.
    let heap = Heap::new();
    let pages = FakePages::new();
    let small = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 40, ALIGN).unwrap().addr;
    // The first large block maps the large-block table too: keep it alive so that the next
    // large block is a fresh mapping, not a kept one (D-3.13).
    let warm = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap().addr;
    let window = small / SEG * SEG;
    let (seg_start, seg_map) = pages.mapping_of(small);
    let tail = seg_start + seg_map.len;
    assert!(tail + (4 << 20) < window + SEG, "the segment is mapped only as far as it is used");
    // The kernel's next mapping goes into the window's free tail.
    *pages.next.borrow_mut() = tail + 4 * PAGE;
    let big = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1 << 20, ALIGN).unwrap().addr;
    assert!(big > tail && big + (1 << 20) <= window + SEG, "the large block {big:#x} sits in the segment's window tail");
    assert!(heap.usable(&CSys, &pages, big).is_ok_and(|u| u >= 1 << 20), "a large block in a window tail is found: {:?}", heap.usable(&CSys, &pages, big));
    assert_eq!(heap.free(&CSys, &pages, big + PAGE), Err(Misuse::InvalidPointer), "inside the large block: not a block");
    let grown = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big, 3 << 20, |_, _, _| {});
    assert!(matches!(grown, Ok(Some(_))), "a large block in a window tail grows");
    let grown = grown.unwrap().unwrap();
    assert_eq!(heap.free(&CSys, &pages, grown.addr), Ok(()), "a large block in a window tail is freed");
    heap.free(&CSys, &pages, warm).unwrap();
    heap.free(&CSys, &pages, small).unwrap();
}

// ------------------------------------------------------------------------------ sync

#[test]
fn a_group_mutex_marks_its_group_on_every_take() {
    // no spec clause (D-22.38): a fork child frees a lock group only under its bit, so every way
    // of taking a group's lock sets the bit first. Bits 28-31 are no group's, so no other test
    // sets them.
    use niji_rt::sync::{groups_used, GroupMutex};
    fn check<const G: u32>(take: fn(&GroupMutex<G>)) {
        let m = GroupMutex::<G>::new();
        assert_eq!(m.group(), G);
        assert_eq!(groups_used() & G, 0, "{G:#x} set before any take");
        take(&m);
        assert_ne!(groups_used() & G, 0, "{G:#x} not set by its take");
    }
    check::<{ 1 << 28 }>(|m| drop(m.lock(&CSys)));
    check::<{ 1 << 29 }>(|m| drop(m.lock_in(&CSys, Scope::Private)));
    check::<{ 1 << 30 }>(|m| {
        m.lock_raw(&CSys, Scope::Private);
        m.unlock(&CSys, Scope::Private);
    });
    check::<{ 1 << 31 }>(|m| {
        assert!(m.try_lock());
        m.unlock(&CSys, Scope::Private);
    });
}

#[test]
fn mutex_excludes_and_wakes() {
    // Clauses: s22_4_c_0, s22_n_3 (D-22.1).
    let m = Arc::new(RawMutex::new());
    let n = Arc::new(AtomicUsize::new(0));
    let racy = Arc::new(AtomicU32::new(0));
    let hs: Vec<_> = (0..8).map(|_| {
        let (m, n, racy) = (m.clone(), n.clone(), racy.clone());
        std::thread::spawn(move || {
            for _ in 0..20_000 {
                let _g = m.lock(&CSys);
                // A non-atomic read-modify-write made safe only by the lock.
                let v = racy.load(Ordering::Relaxed);
                racy.store(v + 1, Ordering::Relaxed);
                n.fetch_add(1, Ordering::Relaxed);
            }
        })
    }).collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(racy.load(Ordering::Relaxed), 160_000);
    assert!(!m.is_locked());
    assert!(m.try_lock() && !m.try_lock());
    m.unlock(&CSys, Scope::Private);
}

#[test]
fn once_runs_exactly_once() {
    // Clauses: s22_5_c_5.
    let once = Arc::new(RawOnce::new());
    let runs = Arc::new(AtomicUsize::new(0));
    let hs: Vec<_> = (0..8).map(|_| {
        let (once, runs) = (once.clone(), runs.clone());
        std::thread::spawn(move || {
            once.call_once(&CSys, || {
                std::thread::sleep(std::time::Duration::from_millis(20));
                runs.fetch_add(1, Ordering::SeqCst);
            });
            assert!(once.is_done(), "every caller returns after it finished");
        })
    }).collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn rwlock_shares_readers_and_excludes_writers() {
    // Clauses: s22_5_c_2.
    let l = Arc::new(RawRwLock::new());
    assert!(l.try_read() && l.try_read(), "readers share");
    assert!(!l.try_write());
    l.unlock(&CSys, Scope::Private);
    l.unlock(&CSys, Scope::Private);
    assert!(l.try_write() && !l.try_read());
    l.unlock(&CSys, Scope::Private);
    let v = Arc::new(AtomicU64::new(0));
    let hs: Vec<_> = (0..6).map(|i| {
        let (l, v) = (l.clone(), v.clone());
        std::thread::spawn(move || {
            for _ in 0..5_000 {
                if i % 2 == 0 {
                    l.write(&CSys, Scope::Private);
                    let x = v.load(Ordering::Relaxed);
                    v.store(x + 1, Ordering::Relaxed);
                } else {
                    l.read(&CSys, Scope::Private);
                    let _ = v.load(Ordering::Relaxed);
                }
                l.unlock(&CSys, Scope::Private);
            }
        })
    }).collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(v.load(Ordering::Relaxed), 15_000);
}

#[test]
fn condvar_hands_off() {
    // Clauses: s22_5_c_1.
    let m = Arc::new(RawMutex::new());
    let cv = Arc::new(RawCondvar::new());
    let ready = Arc::new(AtomicU32::new(0));
    let (m2, cv2, r2) = (m.clone(), cv.clone(), ready.clone());
    let waiter = std::thread::spawn(move || {
        m2.lock_raw(&CSys, Scope::Private);
        while r2.load(Ordering::Relaxed) == 0 {
            cv2.wait(&CSys, &m2, Scope::Private);
        }
        m2.unlock(&CSys, Scope::Private);
    });
    std::thread::sleep(std::time::Duration::from_millis(20));
    m.lock_raw(&CSys, Scope::Private);
    ready.store(1, Ordering::Relaxed);
    cv.notify_all(&CSys, Scope::Private);
    m.unlock(&CSys, Scope::Private);
    waiter.join().unwrap();
}

#[test]
fn a_mid_size_buffer_grown_by_half_skips_classes() {
    // Trace: no spec clause beyond s3_1_c_7 (mid-size growth forecast up to MAX_SMALL); D-3.11.
    let heap = Heap::new();
    let pages = FakePages::new();
    let mut p = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 2187, ALIGN).unwrap().addr;
    // tar's directory buffer: each step half again the last, 2 KiB to 56 KiB.
    let (mut moves, mut usable) = (0, 0);
    for n in [3280, 4920, 7380, 11070, 16605, 24907, 37360, 56040] {
        let mut copied = false;
        let b = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, p, n, |_, _, _| copied = true).unwrap().unwrap();
        assert!(b.usable >= n, "a resized block holds its request");
        if copied {
            moves += 1;
            assert!(b.usable >= MID_GROWTH * n, "a block moved upward gets about four times the request: {n} -> {}", b.usable);
            // A forecast past the largest class is a mapping of its own (D-3.30), not the
            // largest class: the 64 KiB block it was cut to stayed behind, filled, when the next
            // move copied it into a mapping.
            assert_eq!(pages.maps.borrow().contains_key(&b.addr), MID_GROWTH * n > MAX_SMALL, "{n}: a large block exactly when the forecast is above MAX_SMALL");
            // Resized again to the request it was forecast for, it stays where it is.
            let mut back = false;
            let same = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, b.addr, n, |_, _, _| back = true).unwrap().unwrap();
            assert!(!back && same.addr == b.addr, "a forecast block moved back down: {n}");
        }
        (p, usable) = (b.addr, b.usable);
    }
    assert_eq!(moves, 2, "two moves: 3280 and 16605 (REALLOC-GROW)");
    assert_eq!(usable, (MID_GROWTH * 16605).next_multiple_of(PAGE), "the second move maps the forecast of 16605 (D-3.30)");
    // Past MAX_SMALL the forecast block serves the request where it is; beyond its length the
    // request is exact and the block is remapped, never copied.
    let mut copied = false;
    let big = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, p, MAX_SMALL + 1, |_, _, _| copied = true).unwrap().unwrap();
    assert!(!copied && big.addr == p, "a forecast block serves MAX_SMALL + 1 in place");
    let big = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big.addr, 2 * MAX_SMALL, |_, _, _| copied = true).unwrap().unwrap();
    assert!(!copied, "a large block grows by remap, not a copy");
    assert!(big.usable < 3 * MAX_SMALL, "no forecast for a large block");
    // Shrunk to a size whose forecast is no longer this long, it moves back into a slab.
    let small = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big.addr, 8000, |_, _, _| copied = true).unwrap().unwrap();
    assert!(copied && !pages.maps.borrow().contains_key(&small.addr), "a large block shrunk to 8000 bytes moves into a slab");
    let big = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, small.addr, MAX_SMALL + 1, |_, _, _| {}).unwrap().unwrap();
    // A large block whose remap fails is copied into a new mapping, never kept at its old
    // length while reported grown.
    *pages.fail_at.borrow_mut() = Some(*pages.calls.borrow());
    let mut copied = None;
    let moved = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, big.addr, 4 * MAX_SMALL, |f, t, len| copied = Some((f, t, len))).unwrap().unwrap();
    assert_eq!(copied, Some((big.addr, moved.addr, big.usable)), "a failed remap falls back to a copy");
    assert!(moved.usable >= 4 * MAX_SMALL && pages.maps.borrow().get(&moved.addr).is_some_and(|m| m.len >= moved.usable), "the new block is mapped for its length");
    heap.free(&CSys, &pages, moved.addr).unwrap();
}

#[test]
fn the_fast_paths_follow_each_free_and_each_filled_word() {
    // Trace: no spec clause (the allocation hint and free groups, D-3.16).
    for size in [8, 200, 1000] {
        let heap = Heap::new();
        let pages = FakePages::new();
        let fast = || Heap::alloc_fast(niji_rt::cap::Alloc::assume(), &pages, size, ALIGN).map(|b| b.addr);
        let mut live: Vec<usize> = (0..65).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, ALIGN).unwrap().addr).collect();
        // Word 0 filled, so the slow path took block 64 from word 1 and moved the hint there:
        // the fast path alone serves the next block.
        let b = fast();
        assert!(b.is_some(), "{size} B: the fast path missed after the slow path filled into word 1");
        live.push(b.unwrap());
        while live.len() < 256 {
            live.push(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, ALIGN).unwrap().addr);
        }
        let u = live[1] - live[0];
        for (i, &p) in live.iter().enumerate() {
            assert_eq!(p, live[0] + i * u, "{size} B: block {i} of one slab");
        }
        // A free through the segment (not the slab hint) points the hint at its word too.
        let p = live[2 * 64 + 7];
        assert!(Heap::free_seg(&pages, p), "{size} B: a block of the current slab");
        assert_eq!(fast(), Some(p), "{size} B: the fast path takes the block free_seg released");
        // Frees into words 3, 3 and 2: the fast path takes word 2's; with word 2 full, alloc_group
        // takes the lowest free block (word 3) and moves the hint there, so the fast path takes the other.
        for i in [3 * 64 + 9, 3 * 64 + 10, 2 * 64 + 5] {
            heap.free(&CSys, &pages, live[i]).unwrap();
        }
        assert_eq!(fast(), Some(live[2 * 64 + 5]), "{size} B: the hint follows the last free");
        assert_eq!(fast(), None, "{size} B: word 2 is full again");
        assert_eq!(Heap::alloc_group(niji_rt::cap::Alloc::assume(), &pages, size).map(|b| b.addr), Some(live[3 * 64 + 9]), "{size} B: alloc_group serves every common size");
        assert_eq!(fast(), Some(live[3 * 64 + 10]), "{size} B: alloc_group moved the hint to word 3");
    }
}

#[test]
fn a_current_slab_takes_back_a_slab_hint_another_slab_overwrote() {
    // Trace: no spec clause (the free fast path's slab hints, D-3.11).
    let heap = Heap::new();
    let pages = FakePages::new();
    // One current slab per class, 56 in one segment: slabs 32 apart share a slab-hint word, so
    // the later slab's adoption overwrote the earlier slab's hint.
    let first: Vec<usize> = CLASSES
        .iter()
        .map(|&n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr)
        .collect();
    for (&n, &p) in CLASSES.iter().zip(&first) {
        // Freeing a block whose current slab's hint was overwritten misses `free_hint` once,
        // takes the hint back in `free_seg`, and subsequent frees hit `free_hint`.
        assert!(Heap::free_fast(&pages, p), "{n} B: current slab frees through free_fast and refreshes its hint");
        let b = Heap::alloc_fast(niji_rt::cap::Alloc::assume(), &pages, n, ALIGN);
        assert!(b.is_some(), "{n} B: the current slab has a free block");
        assert!(Heap::free_hint(&pages, b.unwrap().addr), "{n} B: a block from the fast path is freed through its slab hint");
    }
}

#[test]
fn freed_blocks_are_reused_before_a_new_slab() {
    // Trace: no spec clause (partial slabs and collected remote frees come first, D-3.11, D-3.15).
    let _wd = Watchdog::new("freed_blocks_are_reused_before_a_new_slab", 30);
    let heap = Heap::new();
    let pages = FakePages::new();
    // Four full slabs of 64 blocks of 4096 bytes: A, B, C and the current one, D.
    let live: Vec<usize> = (0..256).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 4096, ALIGN).unwrap().addr).collect();
    for s in 0..4 {
        assert_eq!(live[s * 64 + 63], live[s * 64] + 63 * 4096, "slab {s} holds 64 blocks");
    }
    // The owner frees into the full slabs A and B; another thread frees into C and D.
    let here = [live[3], live[64 + 10], live[64 + 20]];
    let remote = [live[128 + 5], live[192 + 7]];
    for &p in &here {
        heap.free(&CSys, &pages, p).unwrap();
    }
    pages.thread.set(1);
    for &p in &remote {
        heap.free(&CSys, &pages, p).unwrap();
    }
    pages.thread.set(0);
    let mut got: Vec<usize> = (0..5).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 4096, ALIGN).unwrap().addr).collect();
    got.sort_unstable();
    let mut want = [here.as_slice(), remote.as_slice()].concat();
    want.sort_unstable();
    assert_eq!(got, want, "the freed blocks come back before a new slab's");

    // A class with no slab of its own takes a freed block of one of the two classes above, from
    // a class with a partial slab, before a new slab (D-3.34; GitHub issue #21's refill step).
    let heap = Heap::new();
    let pages = FakePages::new();
    // Class 6144: two full slabs of 42 blocks; one freed in each, so the first is partial.
    let big: Vec<usize> = (0..84).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 6144, ALIGN).unwrap().addr).collect();
    // Class 5120 lists a slab (the hint reaches class 3584) and takes its freed block back.
    let e: Vec<usize> = (0..102).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 5120, ALIGN).unwrap().addr).collect();
    heap.free(&CSys, &pages, e[7]).unwrap();
    assert_eq!(heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 5120, ALIGN).unwrap().addr, e[7], "class 5120's own freed block first");
    for &p in &[big[3], big[50]] {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // Class 8192: one slab, its current, with a freed block and no partial slab.
    let x: Vec<usize> = (0..2).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 8192, ALIGN).unwrap().addr).collect();
    heap.free(&CSys, &pages, x[0]).unwrap();
    let own = |size: usize, align: usize, why: &str| {
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, align).unwrap();
        assert_eq!(b.usable, size, "{size} B (align {align}): {why}");
        assert!(!big.contains(&b.addr) && b.addr != x[0], "{size} B: {why}");
    };
    own(3584, ALIGN, "class 6144 is three classes above: not offered");
    own(4096, 4096, "a 6144-byte block is not 4096-aligned: not offered");
    own(7168, ALIGN, "class 8192 has no partial slab: its current slab's free block stays its own");
    // Class 5120: the current slab's freed block, then the partial slab's, then a slab of its own.
    for want in [big[50], big[3]] {
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 5120, ALIGN).unwrap();
        assert_eq!((b.addr, b.usable), (want, 6144), "a freed 6144-byte block serves 5120 bytes");
        assert_eq!(heap.usable(&CSys, &pages, b.addr), Ok(6144), "the usable size is the block's class");
    }
    own(5120, ALIGN, "class 6144 has no freed block left: a slab of its own");
    for p in [big[3], big[50]] {
        assert_eq!(heap.free(&CSys, &pages, p), Ok(()), "a spilled block is freed into its own class");
    }

    // The partial slab the spill makes current may be one `reuse_partial` listed, with nothing
    // written free: the spill goes on to the slab after it in the list, and does not give up
    // (and clear the hint) while that slab has freed blocks; a slab further down is a known
    // limit (D-3.34).
    let heap = Heap::new();
    let pages = FakePages::new();
    // Class 2048 (128 blocks a slab): A and C full, B current with its first word full.
    let s: Vec<usize> = (0..320).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 2048, ALIGN).unwrap().addr).collect();
    let (a, c, b) = (&s[..128], &s[128..256], &s[256..]);
    assert_eq!((a[127] - a[0], c[127] - c[0], b[63] - b[0]), (127 * 2048, 127 * 2048, 63 * 2048), "slabs of 128 blocks");
    for &p in c[..64].iter().chain(&a[..64]) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // B's next word would open: A takes its place (`reuse_partial`) and B is listed ahead of C.
    for i in 0..64 {
        let x = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 2048, ALIGN).unwrap();
        assert!(a.contains(&x.addr), "2048 B #{i}: A's freed blocks first");
    }
    for i in 0..3 {
        let x = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 1792, ALIGN).unwrap();
        assert!(x.usable == 2048 && c.contains(&x.addr), "1792 B #{i}: B lists nothing written free; C's freed 2048-byte block serves it, got {x:?}");
    }
}

#[test]
fn a_free_racing_a_remote_free_of_the_same_block_keeps_the_slab_consistent() {
    // Clauses: s3_1_f_3 (D-3.15: a remote bit for a block that is not live is ignored; a pinned slab stays).
    let _wd = Watchdog::new("a_free_racing_a_remote_free_of_the_same_block_keeps_the_slab_consistent", 30);
    {
        // Sequential: a remote free of a block that is not live is refused.
        let heap = Heap::new();
        let pages = FakePages::new();
        let x = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap();
        heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 48, ALIGN).unwrap();
        heap.free(&CSys, &pages, x.addr).unwrap();
        pages.thread.set(1);
        assert_eq!(heap.free(&CSys, &pages, x.addr), Err(Misuse::DoubleFree), "freed by its owner, then remotely");
        assert_eq!(heap.free(&CSys, &pages, x.addr + 5 * x.usable), Err(Misuse::DoubleFree), "a block never allocated, remotely");
    }
    // Racing: the owner frees x while another thread's free of x is pinned (the race point), so
    // the remote bit lands on a block that is no longer live. With `keep`, y stays live.
    for keep in [false, true] {
        let heap = Rc::new(Heap::new());
        let pages = FakePages::new();
        let a: Vec<usize> = (0..65).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 4096, ALIGN).unwrap().addr).collect();
        let (x, y) = (a[0], a[1]);
        for &p in &a[if keep { 2 } else { 1 }..64] {
            heap.free(&CSys, &pages, p).unwrap();
        }
        let h = Rc::clone(&heap);
        *pages.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
            p.thread.set(0);
            h.free(&CSys, p, x).unwrap();
            p.thread.set(1);
        }));
        pages.thread.set(1);
        heap.free(&CSys, &pages, x).unwrap();
        assert!(pages.hook.borrow().is_none(), "keep {keep}: the race point was reached");
        pages.thread.set(0);
        heap.trim(&CSys, &pages);
        if keep {
            assert_eq!(heap.usable(&CSys, &pages, y), Ok(4096), "the stray remote bit was not counted as a free");
            assert_eq!(heap.stats(&CSys, &pages).in_use, 2 * 4096, "y and the second slab's block");
        }
        // Every block of the slab is allocated and freed again: no stray remote bit is left.
        let again: Vec<usize> = (0..128).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 4096, ALIGN).unwrap().addr).collect();
        assert!(again.contains(&x), "keep {keep}: x is allocated again");
        for p in again {
            assert_eq!(heap.free(&CSys, &pages, p), Ok(()), "keep {keep}: a block allocated again is freed once");
        }
    }
}

#[test]
fn remote_frees_collected_into_the_current_slab_are_reused_first() {
    // Trace: no spec clause (a collection restarts the current slab's search, D-3.16).
    let _wd = Watchdog::new("remote_frees_collected_into_the_current_slab_are_reused_first", 60);
    const SLAB: usize = 1 << 18;
    let heap = Heap::new();
    let pages = FakePages::new();
    let a = || heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 8, ALIGN).unwrap().addr;
    let per = SLAB / 16;
    // Slab A of 16-byte blocks full, then slab B current; A's first and last blocks freed (A listed).
    let first: Vec<usize> = (0..per).map(|_| a()).collect();
    for _ in 0..per {
        a();
    }
    heap.free(&CSys, &pages, first[0]).unwrap();
    heap.free(&CSys, &pages, first[per - 1]).unwrap();
    // B is full: A is current again and gives both back, the second through the group search
    // (which clears the groups it finds full).
    assert_eq!(a(), first[0]);
    assert_eq!(a(), first[per - 1]);
    // Another thread frees a block in A's group 10; the owner collects it while A is current.
    let p = first[40 * 64 + 1];
    pages.thread.set(1);
    heap.free(&CSys, &pages, p).unwrap();
    pages.thread.set(0);
    heap.trim(&CSys, &pages);
    assert_eq!(a(), p, "the collected block comes back before a new slab's");
}

#[test]
fn emptied_slabs_past_the_kept_count_give_their_pages_back() {
    // Trace: no spec clause (a shard keeps KEEP_EMPTY emptied slabs resident and discards the
    // rest as they empty, D-3.33).
    let _wd = Watchdog::new("emptied_slabs_past_the_kept_count_give_their_pages_back", 60);
    const SLAB: usize = 1 << 18;
    // A 4 MiB peak of 1 KiB blocks, all freed: the slabs emptied (the current one stays with
    // the thread's cache).
    let peak = |heap: &Heap, pages: &FakePages| {
        let blocks: Vec<usize> = (0..4096).map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, pages, 1024, ALIGN).unwrap().addr).collect();
        for b in blocks {
            heap.free(&CSys, pages, b).unwrap();
        }
        heap.stats(&CSys, pages).empty_slabs
    };
    let discarded = |pages: &FakePages| *pages.discarded.borrow() / SLAB;
    let heap = Heap::new();
    let pages = FakePages::new();
    let empty = peak(&heap, &pages);
    assert!(empty > KEEP_EMPTY + 2, "{empty} slabs emptied");
    assert_eq!(discarded(&pages), empty - KEEP_EMPTY, "all but the kept ones go back as they empty");
    // A trim releases the kept ones only: the others are marked discarded.
    heap.trim(&CSys, &pages);
    assert_eq!(discarded(&pages), empty, "trim skips the slabs discarded already");
    // A second peak takes the slabs back (resident again once used) and empties them again.
    assert_eq!(peak(&heap, &pages), empty);
    assert_eq!(discarded(&pages), 2 * empty - KEEP_EMPTY, "a reused slab is discarded again");
    // Keep none, two, or above the maximum (the maximum: more than this peak empties).
    for (keep, gone) in [(0, empty), (2, empty - 2), (usize::MAX, 0)] {
        let heap = Heap::new();
        let pages = FakePages::new();
        heap.set_keep_empty(keep);
        assert_eq!(peak(&heap, &pages), empty);
        assert_eq!(discarded(&pages), gone, "keep {keep}");
    }
}

#[test]
fn exited_threads_leave_no_empty_slab_or_large_block_in_their_parked_caches() {
    // Trace: no spec clause (footprint: a parked cache holds no kept large block, the hand-over pool
    // holds its allowance until aged, and only the
    // most recently parked one keeps empty slabs, within the kept budget: D-3.13, D-3.33).
    let _wd = Watchdog::new("exited_threads_leave_no_empty_slab_or_large_block_in_their_parked_caches", 60);
    const SLAB: usize = 1 << 18;
    let heap = Heap::new();
    let pages = FakePages::new();
    let alloc = |n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr;
    // The main thread's live set, before any worker starts.
    let main: Vec<usize> = (0..64).map(|_| alloc(48)).collect();
    // A GUI-shaped pool, all alive at once: each worker allocates blocks of every class and
    // image-sized large blocks, frees them all, and exits.
    const WORKERS: usize = 6;
    let sets: Vec<Vec<usize>> = (1..=WORKERS)
        .map(|t| {
            pages.thread.set(t);
            let mut live: Vec<usize> = CLASSES.iter().flat_map(|&size| [alloc(size), alloc(size), alloc(size)]).collect();
            live.extend((0..3000).map(|i| alloc(16 + (i * 40) % 1024)));
            live.extend((0..4).map(|_| alloc(1 << 20)));
            live
        })
        .collect();
    for (t, live) in sets.into_iter().enumerate() {
        pages.thread.set(t + 1);
        for p in live {
            heap.free(&CSys, &pages, p).unwrap();
        }
        heap.park(&CSys, &pages);
    }
    pages.thread.set(0);
    let mut ids = [0u64; 8];
    assert_eq!(heap.parked_ids(&pages, &mut ids), WORKERS, "every worker's cache is parked");
    assert_eq!(heap.parked_holding(&CSys, &pages, &mut ids), 0, "a parked cache holds an empty slab or a large block: {ids:?}");
    let s = heap.stats(&CSys, &pages);
    // The last exits' newest blocks wait in the hand-over pool, within its allowance.
    assert_eq!((s.large_blocks, s.large_mapped), (2, HANDOVER_LARGE_BYTES), "the hand-over pool holds its allowance");
    // Unused for LARGE_AGE large operations of the process (here the main thread's, of a size
    // they cannot serve), they go: only the main thread's own kept block stays.
    for _ in 0..LARGE_AGE {
        let b = alloc(8 << 20);
        heap.free(&CSys, &pages, b).unwrap();
    }
    let aged = heap.stats(&CSys, &pages);
    assert_eq!((aged.large_blocks, aged.large_mapped), (1, 8 << 20), "the exited threads' large blocks were unmapped once aged");
    assert!(s.empty_slabs >= CLASSES.len(), "every class's slab went back: {} empty", s.empty_slabs);
    // Back near the pre-thread level: of the emptied slabs, only the shard's kept count and the
    // last parked cache's warm ones (at most one per class) stay resident: what a trim still
    // finds to discard, warm ones included.
    let before = *pages.discarded.borrow();
    heap.trim(&CSys, &pages);
    let resident = (*pages.discarded.borrow() - before) / SLAB;
    assert!(resident <= KEEP_EMPTY + CLASSES.len(), "{resident} emptied slabs still resident");
    let after = heap.stats(&CSys, &pages).empty_slabs;
    assert!(after > s.empty_slabs, "the trim gave the last parked cache's warm slabs back: {} -> {after} empty", s.empty_slabs);
    assert_eq!(s.in_use, main.len() * 48, "the main thread's set is untouched");
    for p in main {
        heap.free(&CSys, &pages, p).unwrap();
    }
}

#[test]
fn a_live_thread_keeps_reusing_its_large_block_after_workers_exit() {
    // Trace: no spec clause (D-3.13: exited threads' large blocks go to the hand-over pool within
    // its allowance, inside the process-wide bound, and a live cache over the bound drops the
    // pool's blocks before its own, so its malloc/free loop maps nothing per iteration).
    let _wd = Watchdog::new("a_live_thread_keeps_reusing_its_large_block_after_workers_exit", 60);
    // The default allowance (4 MiB blocks are not handed over) and one that holds all four.
    for allowance in [HANDOVER_LARGE_BYTES, 16 << 20] {
        let heap = Heap::new();
        heap.set_handover_large(allowance);
        let pages = FakePages::new();
        let alloc = |n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr;
        heap.free(&CSys, &pages, alloc(48)).unwrap();
        pages.thread.set(1);
        let live: Vec<usize> = (0..4).map(|_| alloc(4 << 20)).collect();
        pages.thread.set(0);
        heap.free(&CSys, &pages, alloc(48)).unwrap();
        pages.thread.set(1);
        for p in live {
            heap.free(&CSys, &pages, p).unwrap();
        }
        heap.park(&CSys, &pages);
        pages.thread.set(0);
        let first = alloc(1 << 20);
        heap.free(&CSys, &pages, first).unwrap();
        let calls = *pages.calls.borrow();
        for i in 0..200 {
            let b = alloc(1 << 20);
            assert_eq!(b, first, "iteration {i} (allowance {allowance}): the main thread's large block was not reused");
            heap.free(&CSys, &pages, b).unwrap();
        }
        assert_eq!(*pages.calls.borrow(), calls, "allowance {allowance}: the main thread's loop made new mappings");
    }
}

#[test]
fn caches_parked_together_or_during_a_trim_leave_only_the_head_warm() {
    // Trace: no spec clause (footprint: warmth is settled under the pool's lock, so only the
    // head of a shard's pool keeps warm slabs however parks and trims interleave: D-3.33).
    let _wd = Watchdog::new("caches_parked_together_or_during_a_trim_leave_only_the_head_warm", 60);
    let heap = Rc::new(Heap::new());
    let pages = FakePages::new();
    // Thread `t` empties a slab of every class: its cache would park warm on its own.
    let empty_all = |t: usize| {
        pages.thread.set(t);
        let live: Vec<usize> = CLASSES.iter().map(|&n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr).collect();
        for b in live {
            heap.free(&CSys, &pages, b).unwrap();
        }
    };
    // At race point `at`, thread `t` parks its cache, then the interrupted call goes on.
    let park_at = |at: RacePoint, t: usize| {
        let h = Rc::clone(&heap);
        pages.hook_at.set(at);
        *pages.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
            let was = p.thread.get();
            p.thread.set(t);
            h.park(&CSys, p);
            p.thread.set(was);
        }));
    };
    let mut ids = [0u64; 8];
    // Thread 2 parks after thread 1 has cooled its cache and before thread 1's push.
    empty_all(1);
    empty_all(2);
    park_at(RacePoint::Parking, 2);
    pages.thread.set(1);
    heap.park(&CSys, &pages);
    assert!(pages.hook.borrow().is_none(), "the park race point was reached");
    assert_eq!(heap.parked_ids(&pages, &mut ids), 2);
    assert_eq!(heap.parked_holding(&CSys, &pages, &mut ids), 0, "two parks at once left more than the head warm: {ids:?}");
    // Thread 3 parks while a trim has the pool out: the trim's caches go back below it.
    empty_all(3);
    park_at(RacePoint::PoolDetached, 3);
    pages.thread.set(0);
    heap.trim(&CSys, &pages);
    assert!(pages.hook.borrow().is_none(), "the trim race point was reached");
    assert_eq!(heap.parked_ids(&pages, &mut ids), 2);
    assert_eq!(heap.parked_holding(&CSys, &pages, &mut ids), 0, "a park during a trim was buried warm: {ids:?}");
}

#[test]
fn blocks_of_an_exited_thread_are_freed_by_another_and_reused() {
    // Clauses: s3_1_f_3 (D-3.11, D-3.33: remote frees into a parked cache, whose slabs with
    // live blocks stay listed with it).
    let _wd = Watchdog::new("blocks_of_an_exited_thread_are_freed_by_another_and_reused", 60);
    let heap = Heap::new();
    let pages = FakePages::new();
    let alloc = |n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr;
    // Thread 2 is running (it has a cache of its own). Worker 1 makes blocks (a full slab, a
    // current one, a large one), hands them over and exits.
    pages.thread.set(2);
    let own = alloc(48);
    pages.thread.set(1);
    let made: Vec<usize> = (0..7000).map(|_| alloc(48)).collect();
    let big = alloc(1 << 20);
    let gone = heap.own_cache_id(&pages);
    heap.park(&CSys, &pages);
    // Thread 2 frees them all: remote frees into the parked cache, every one checked.
    pages.thread.set(2);
    for &p in made.iter().chain([&big]) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.free(&CSys, &pages, made[6999]), Err(Misuse::DoubleFree), "detected in a parked cache's slab");
    assert_eq!(heap.stats(&CSys, &pages).in_use, 48, "only thread 2's own block is live");
    // The next new thread takes the parked cache over and reuses the freed blocks.
    pages.thread.set(3);
    let again = alloc(48);
    assert_eq!(heap.own_cache_id(&pages), gone, "the parked cache is taken over");
    assert!(made.contains(&again), "a block freed into the parked cache is reused");
    heap.free(&CSys, &pages, again).unwrap();
    heap.free(&CSys, &pages, own).unwrap();
    heap.park(&CSys, &pages);
    let mut ids = [0u64; 1];
    assert_eq!(heap.parked_holding(&CSys, &pages, &mut ids), 0);
}

#[test]
fn a_pointer_past_a_slabs_last_block_is_invalid() {
    // Clauses: s3_1_f_3 (D-3.11, D-3.13: an address that is not a block's start is misuse).
    const SLAB: usize = 1 << 18;
    let heap = Heap::new();
    let pages = FakePages::new();
    for &size in CLASSES.iter().filter(|&&n| !SLAB.is_multiple_of(n)) {
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, size, ALIGN).unwrap();
        assert_eq!(b.usable, size);
        // The slab's tail: where block `SLAB / size` would start, inside the slab.
        let tail = (b.addr & !(SLAB - 1)) + SLAB / size * size;
        assert_eq!(heap.usable(&CSys, &pages, tail), Err(Misuse::InvalidPointer), "{size} B: usable of the tail");
        assert_eq!(heap.free(&CSys, &pages, tail), Err(Misuse::InvalidPointer), "{size} B: free of the tail");
        heap.free(&CSys, &pages, b.addr).unwrap();
    }
}

#[test]
fn large_cache_eviction_accounts_for_each_evicted_block() {
    // Trace: no spec clause (D-3.13: per-thread large-block cache evicts oldest entries by their
    // own lengths without underflow or budget drift).
    const MIB: usize = 1 << 20;
    let heap = Heap::new();
    // Keep the process-wide bound above LARGE_KEEP_BYTES so the per-thread byte cap drives eviction.
    heap.set_keep_large(2 * LARGE_KEEP_BYTES);
    let pages = FakePages::new();
    let alloc = |n| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap().addr;
    let free = |p| heap.free(&CSys, &pages, p).unwrap();

    // Entry 0 (30 MiB) exceeds entries 1 and 2 (10 MiB each): freeing 50 MiB evicts entries 0 and
    // 1 (40 MiB total) and keeps entry 2 + the new block (60 MiB).
    let (a, b, c, d) = (alloc(30 * MIB), alloc(10 * MIB), alloc(10 * MIB), alloc(50 * MIB));
    for p in [a, b, c, d] {
        free(p);
    }
    let s = heap.stats(&CSys, &pages);
    assert_eq!((s.large_blocks, s.large_mapped, s.in_use), (2, 60 * MIB, 0), "large-first multi-entry eviction");
    assert!(!pages.maps.borrow().contains_key(&a) && !pages.maps.borrow().contains_key(&b), "entries 0 and 1 unmapped");
    assert!(pages.maps.borrow().contains_key(&c) && pages.maps.borrow().contains_key(&d), "entry 2 and new block kept");
    assert!(heap.trim(&CSys, &pages));

    // Entry 0 (1 MiB) is smaller than entry 1 (40 MiB): freeing 50 MiB evicts entries 0 and 1
    // (41 MiB total) and keeps entry 2 + the new block (60 MiB).
    let (e, f, g, h) = (alloc(MIB), alloc(40 * MIB), alloc(10 * MIB), alloc(50 * MIB));
    for p in [e, f, g, h] {
        free(p);
    }
    let s = heap.stats(&CSys, &pages);
    assert_eq!((s.large_blocks, s.large_mapped, s.in_use), (2, 60 * MIB, 0), "small-first multi-entry eviction");
    assert!(!pages.maps.borrow().contains_key(&e) && !pages.maps.borrow().contains_key(&f), "entries 0 and 1 unmapped");
    assert!(pages.maps.borrow().contains_key(&g) && pages.maps.borrow().contains_key(&h), "entry 2 and new block kept");
    assert!(heap.trim(&CSys, &pages));
    assert_eq!(heap.stats(&CSys, &pages).large_mapped, 0);
}

#[test]
fn remap_large_never_returns_an_untracked_block_when_table_growth_fails() {
    // Clauses: s3_1_c_7, s3_1_f_1 (D-3.13: realloc failure leaves the original block intact and
    // tracked, never returning a pointer absent from the large table).
    let heap = Heap::new();
    let pages = FakePages::new();
    // Generation 0 holds 256 slots and grows at 3/4 load (192 entries); keep 192 large blocks
    // live so the next insertion must map generation 1.
    let mut blocks: Vec<usize> = (0..192)
        .map(|_| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 2 * MAX_SMALL, ALIGN).unwrap().addr)
        .collect();
    let target = blocks[0];
    let old_usable = heap.usable(&CSys, &pages, target).unwrap();

    // Persistent failure on new table mappings while mremap itself would succeed.
    pages.fail_map.set(true);
    let mut copied = false;
    let res = heap.resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, target, 4 * MAX_SMALL, |_, _, _| copied = true);
    assert_eq!(res, Ok(None), "realloc fails cleanly when large-table growth fails");
    assert!(!copied, "nothing was copied on OOM");
    assert_eq!(heap.usable(&CSys, &pages, target), Ok(old_usable), "original block remains tracked with its old size");
    assert_eq!(pages.maps.borrow().get(&target).map(|m| m.len), Some(old_usable), "original mapping is intact");

    // Transient failure on the table-growth mapping alone: resize falls back to alloc+copy+free,
    // and the returned block is tracked and freeable.
    pages.fail_map.set(false);
    *pages.fail_at.borrow_mut() = Some(*pages.calls.borrow());
    let mut moved_copy = None;
    let grown = heap
        .resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, target, 4 * MAX_SMALL, |f, t, n| moved_copy = Some((f, t, n)))
        .unwrap()
        .unwrap();
    assert_eq!(moved_copy, Some((target, grown.addr, old_usable)), "fallback copies from the intact original block");
    assert_eq!(heap.usable(&CSys, &pages, grown.addr), Ok(grown.usable), "returned block is tracked");
    blocks[0] = grown.addr;

    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }
    heap.trim(&CSys, &pages);
    let s = heap.stats(&CSys, &pages);
    assert_eq!((s.in_use, s.large_blocks, s.large_mapped), (0, 0, 0), "all large blocks accounted for and released");
}

#[test]
fn find_seg_reads_generation_count_before_capacity() {
    // Trace: no spec clause (D-3.10: lock-free segment lookup acquires `seg.ngens` before reading
    // `seg.cap`, preventing a racing first segment publication from observing capacity 0 with
    // ngens 1).
    let empty_heap = Heap::new();
    let empty_pages = FakePages::new();
    assert_eq!(empty_heap.usable(&CSys, &empty_pages, 0x1000), Err(Misuse::InvalidPointer));

    let heap = Rc::new(Heap::new());
    let pages = FakePages::new();
    let created = Rc::new(Cell::new(0usize));
    let created_hook = Rc::clone(&created);
    let h = Rc::clone(&heap);
    pages.hook_at.set(RacePoint::FindSeg);
    *pages.hook.borrow_mut() = Some(Box::new(move |p: &FakePages| {
        p.thread.set(1);
        let b = h.alloc(niji_rt::cap::Alloc::assume(), &CSys, p, 48, ALIGN).unwrap();
        created_hook.set(b.addr);
        p.thread.set(0);
    }));
    assert_eq!(heap.usable(&CSys, &pages, 0x1000), Err(Misuse::InvalidPointer), "lookup racing first segment init does not underflow");
    assert!(pages.hook.borrow().is_none(), "the FindSeg race point was reached");
    let block = created.get();
    assert_ne!(block, 0, "the racing thread allocated a small block");
    assert_eq!(heap.usable(&CSys, &pages, block), Ok(48), "published segment is found");
    heap.free(&CSys, &pages, block).unwrap();
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn large_live_set_random_churn_across_multiple_segments() {
    // Clauses: s3_1_g_1, s3_1_g_3, s3_1_c_7, s3_1_f_3 (large-live-set random churn across
    // multiple segments, non-current quick reuse, R_USED group-mask promotion, and trim).
    let _wd = Watchdog::new("large_live_set_random_churn_across_multiple_segments", 120);
    let heap = Heap::new();
    let pages = FakePages::new();
    let alloc = |n: usize| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap();

    // Direct verification of quick reuse, R_USED accounting, and non-current R_USED group mask
    // on class 1024 B (256 blocks per slab): fill slabs A and B (B is current and full).
    let a: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    let b: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    // Free a[10] into full non-current A, reuse via alloc_group (bringing A's R_USED back to 256),
    // then free all 256 blocks of A while B remains current to verify exact R_USED accounting.
    heap.free(&CSys, &pages, a[10]).unwrap();
    assert_eq!(heap.usable(&CSys, &pages, a[10]), Err(Misuse::DoubleFree));
    let quick = Heap::alloc_group(niji_rt::cap::Alloc::assume(), &pages, 1024).map(|blk| blk.addr);
    assert_eq!(quick, Some(a[10]), "alloc_group reuses non-current quick slot");
    for &p in &a {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 256 * 1024, "only slab B remains live");
    // Refill a second slab C (current) so B becomes non-current and full, then free two blocks
    // in B: alloc_group reuses b[10], and the next alloc promotes B via its R_USED group mask.
    let c: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    heap.free(&CSys, &pages, b[10]).unwrap();
    heap.free(&CSys, &pages, b[200]).unwrap();
    assert_eq!(Heap::alloc_group(niji_rt::cap::Alloc::assume(), &pages, 1024).map(|blk| blk.addr), Some(b[10]));
    let mapped_before = heap.stats(&CSys, &pages).small_mapped;
    let promoted = alloc(1024).addr;
    assert_eq!(promoted, b[200], "promoted partial slab reuses freed block via R_USED group mask");
    assert_eq!(heap.stats(&CSys, &pages).small_mapped, mapped_before, "no extra slab mapped");
    for &p in b.iter().chain(&c) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);

    // Large live set spanning multiple segments (> 16 MiB) across mixed 16..2048 B classes.
    let mut g = Gen(0x00C0_FFEE_1234);
    let mut slots: Vec<(usize, usize)> = Vec::with_capacity(22_000);
    let mut live: BTreeMap<usize, usize> = BTreeMap::new();
    let pick_size = |rng: &mut Gen| -> usize {
        match rng.below(16) {
            0 => 16,
            1 => 32,
            2..=4 => 16 + (rng.below(240) as usize),
            5..=9 => 256 + (rng.below(769) as usize),
            _ => 1024 + (rng.below(1025) as usize),
        }
    };
    for _ in 0..22_000 {
        let sz = pick_size(&mut g);
        let blk = alloc(sz);
        assert_eq!(blk.addr % ALIGN, 0);
        assert!(blk.usable >= sz);
        assert!(live.insert(blk.addr, blk.usable).is_none(), "unique live address");
        slots.push((blk.addr, blk.usable));
    }
    assert!(heap.stats(&CSys, &pages).small_mapped > SEG, "live set spans multiple segments");

    // Random free + malloc churn (plus periodic realloc and cached slow-path entry calls).
    for round in 0..25_000usize {
        let idx = (g.below(slots.len() as u64)) as usize;
        let (old_addr, old_usable) = slots[idx];
        assert_eq!(heap.usable(&CSys, &pages, old_addr), Ok(old_usable));
        if round % 37 == 0 {
            let new_sz = pick_size(&mut g);
            let moved = heap
                .resize(niji_rt::cap::Alloc::assume(), &CSys, &pages, old_addr, new_sz, |_, _, _| {})
                .unwrap()
                .unwrap();
            assert_eq!(live.remove(&old_addr), Some(old_usable));
            assert!(moved.usable >= new_sz);
            if let Some((&lo, &lo_u)) = live.range(..=moved.addr).next_back() {
                assert!(lo + lo_u <= moved.addr, "round {round}: overlap below");
            }
            if let Some((&hi, _)) = live.range(moved.addr..).next() {
                assert!(moved.addr + moved.usable <= hi, "round {round}: overlap above");
            }
            live.insert(moved.addr, moved.usable);
            slots[idx] = (moved.addr, moved.usable);
            continue;
        }
        if round % 53 == 0 {
            let cache = pages.cache_word();
            heap.free_slow_cached(&CSys, &pages, old_addr, cache).unwrap();
        } else {
            heap.free(&CSys, &pages, old_addr).unwrap();
        }
        assert_eq!(live.remove(&old_addr), Some(old_usable));
        assert_eq!(heap.free(&CSys, &pages, old_addr), Err(Misuse::DoubleFree));
        let new_sz = pick_size(&mut g);
        let blk = if round % 59 == 0 {
            let cache = pages.cache_word();
            heap.alloc_slow_cached(niji_rt::cap::Alloc::assume(), &CSys, &pages, new_sz, ALIGN, cache).unwrap()
        } else {
            alloc(new_sz)
        };
        assert_eq!(blk.addr % ALIGN, 0);
        assert!(blk.usable >= new_sz);
        if let Some((&lo, &lo_u)) = live.range(..=blk.addr).next_back() {
            assert!(lo + lo_u <= blk.addr, "round {round}: overlap below");
        }
        if let Some((&hi, _)) = live.range(blk.addr..).next() {
            assert!(blk.addr + blk.usable <= hi, "round {round}: overlap above");
        }
        live.insert(blk.addr, blk.usable);
        slots[idx] = (blk.addr, blk.usable);
    }

    let expected_in_use: usize = live.values().sum();
    assert_eq!(heap.stats(&CSys, &pages).in_use, expected_in_use, "in_use matches live set after churn");

    for (addr, _) in slots {
        heap.free(&CSys, &pages, addr).unwrap();
    }
    assert!(heap.trim(&CSys, &pages));
    let s = heap.stats(&CSys, &pages);
    assert_eq!(s.in_use, 0, "all churn blocks released");
    assert!(*pages.discarded.borrow() > 0, "emptied slabs discarded");
}

#[test]
fn multi_segment_multi_thread_churn_with_remote_frees_and_park() {
    // Clauses: s3_1_g_1, s3_1_f_3, s3_1_c_3 (quick slot clearing on slab release, flushing on
    // park, and multi-thread remote-free churn across multiple segments).
    let _wd = Watchdog::new("multi_segment_multi_thread_churn_with_remote_frees_and_park", 120);
    let heap = Heap::new();
    let pages = FakePages::new();
    let alloc = |n: usize| heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, n, ALIGN).unwrap();

    // 1. Emptying a non-current slab while K_REUSE points into it must clear K_REUSE so that a
    // later thread adopting that slab for another class never collides with stale K_REUSE.
    pages.thread.set(0);
    let slab_a: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    let slab_b: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    // Free slab_a[1] first so K_REUSE targets index 1 (whose bit remains 0 when thread 1 allocates
    // only index 0 of slab_a for class 960 B).
    heap.free(&CSys, &pages, slab_a[1]).unwrap();
    heap.free(&CSys, &pages, slab_a[0]).unwrap();
    for &p in &slab_a[2..] {
        heap.free(&CSys, &pages, p).unwrap();
    }
    // Thread 1 adopts emptied slab_a for a different class (960 B) and allocates its first block.
    pages.thread.set(1);
    let other_cls = alloc(960);
    assert_eq!(other_cls.addr, slab_a[0], "thread 1 reused emptied slab_a for 960 B");
    // Thread 0 allocates 1024 B (slab_b is full): must NOT return stale slab_a[0].
    pages.thread.set(0);
    let fresh = alloc(1024);
    assert_ne!(fresh.addr, other_cls.addr, "stale K_REUSE must not alias another thread's slab");
    assert_eq!(heap.usable(&CSys, &pages, other_cls.addr), Ok(960));
    assert_eq!(heap.usable(&CSys, &pages, fresh.addr), Ok(1024));
    heap.free(&CSys, &pages, fresh.addr).unwrap();
    for &p in &slab_b {
        heap.free(&CSys, &pages, p).unwrap();
    }
    pages.thread.set(1);
    heap.free(&CSys, &pages, other_cls.addr).unwrap();
    heap.park(&CSys, &pages);

    // 2. Parking a thread while K_REUSE holds the sole freed block of an unlisted slab must flush
    // that slab onto K_PARTIAL so the next thread adopting the cache reuses it before mapping.
    pages.thread.set(2);
    let w_a: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    let w_b: Vec<usize> = (0..256).map(|_| alloc(1024).addr).collect();
    heap.free(&CSys, &pages, w_a[7]).unwrap();
    let parked_id = heap.own_cache_id(&pages);
    heap.park(&CSys, &pages);
    let mut bad = [0u64; 8];
    assert_eq!(heap.parked_holding(&CSys, &pages, &mut bad), 0);

    pages.thread.set(3);
    let reused = alloc(1024).addr;
    assert_eq!(heap.own_cache_id(&pages), parked_id, "thread 3 took over parked cache");
    assert_eq!(reused, w_a[7], "park flushed unlisted K_REUSE slab onto K_PARTIAL");
    for &p in w_a.iter().chain(&w_b) {
        heap.free(&CSys, &pages, p).unwrap();
    }
    heap.park(&CSys, &pages);

    // 3. Multi-threaded random churn mixing local frees, remote frees, and class 0 (16 B).
    let mut g = Gen(0xBEEF_5678);
    let mut live: Vec<(usize, usize, usize)> = Vec::with_capacity(6_000);
    for i in 0..6_000usize {
        let t = i % 3;
        pages.thread.set(t);
        let sz = match i % 5 {
            0 => 16,
            1 => 32,
            2 => 256,
            3 => 1024,
            _ => 2048,
        };
        let blk = alloc(sz);
        live.push((blk.addr, blk.usable, t));
    }
    for step in 0..8_000usize {
        let idx = (g.below(live.len() as u64)) as usize;
        let (addr, usable, owner) = live[idx];
        // Alternate local and remote frees.
        let freer = if step % 3 == 0 { (owner + 1) % 3 } else { owner };
        pages.thread.set(freer);
        assert_eq!(heap.usable(&CSys, &pages, addr), Ok(usable));
        heap.free(&CSys, &pages, addr).unwrap();
        let allocer = (g.below(3)) as usize;
        pages.thread.set(allocer);
        let sz = match g.below(5) {
            0 => 16,
            1 => 32,
            2 => 256,
            3 => 1024,
            _ => 2048,
        };
        let blk = alloc(sz);
        assert!(blk.usable >= sz);
        live[idx] = (blk.addr, blk.usable, allocer);
    }
    let expected: usize = live.iter().map(|&(_, u, _)| u).sum();
    assert_eq!(heap.stats(&CSys, &pages).in_use, expected);
    for (addr, _, _) in live {
        pages.thread.set(0);
        heap.free(&CSys, &pages, addr).unwrap();
    }
    for t in 0..3 {
        pages.thread.set(t);
        heap.trim(&CSys, &pages);
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn multi_generation_segment_registry_lookup_and_churn() {
    // no spec clause (segment registry generation > 0 lookup and base resolution under churn)
    let _wd = Watchdog::new("multi_generation_segment_registry_lookup_and_churn", 120);
    let heap = Heap::new();
    let pages = FakePages::new();
    // Seed generation-0 capacity to 8 segments (128 MiB / 16 MiB), then lift the limit so
    // allocations spill into generation 1 (segments 8..9).
    pages.limit.set(Some(128 << 20));
    let seed = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, 64, ALIGN).unwrap();
    pages.limit.set(None);

    let mut blocks: Vec<usize> = Vec::with_capacity(2_600);
    for _ in 0..2_600 {
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, MAX_SMALL, ALIGN).unwrap();
        assert_eq!(b.usable, MAX_SMALL);
        blocks.push(b.addr);
    }
    assert!(heap.stats(&CSys, &pages).small_mapped > 8 * SEG, "allocated past generation 0 into generation 1");

    // Verify lookups and random churn hit segments in both generation 0 and generation 1.
    let mut g = Gen(0x9876_5432);
    for _ in 0..2_000 {
        let idx = (g.below(blocks.len() as u64)) as usize;
        let old = blocks[idx];
        assert_eq!(heap.usable(&CSys, &pages, old), Ok(MAX_SMALL));
        heap.free(&CSys, &pages, old).unwrap();
        let b = heap.alloc(niji_rt::cap::Alloc::assume(), &CSys, &pages, MAX_SMALL, ALIGN).unwrap();
        assert_eq!(b.usable, MAX_SMALL);
        blocks[idx] = b.addr;
    }
    assert_eq!(heap.stats(&CSys, &pages).in_use, blocks.len() * MAX_SMALL + seed.usable);

    heap.free(&CSys, &pages, seed.addr).unwrap();
    for p in blocks {
        heap.free(&CSys, &pages, p).unwrap();
    }
    assert!(heap.trim(&CSys, &pages));
    assert_eq!(heap.stats(&CSys, &pages).in_use, 0);
}

#[test]
fn fast_path_slab_hint_and_free_group_invariants_hold_across_all_classes() {
    // Clauses: s3_1_c_1, s3_1_g_1, s3_1_c_7, s3_1_f_3 (D-3.11, D-3.16, D-3.26).
    let heap = Heap::new();
    let pages = FakePages::new();
    let a = niji_rt::cap::Alloc::assume();
    let alloc = |n: usize| heap.alloc(a, &CSys, &pages, n, ALIGN).unwrap();

    // 0. Immediate free_hint after first adoption (make_current_at populates C_SLABS), and tiny
    // address < SLAB rejected even when class 0 has block 1 live and C_SLABS[0] is empty (0).
    let first64 = alloc(64);
    assert!(Heap::free_hint(&pages, first64.addr), "make_current_at must populate C_SLABS for immediate free_hint");
    let c0_a = alloc(16);
    let c0_b = alloc(16);
    assert!(!Heap::free_hint(&pages, 16), "tiny address < SLAB must not match empty C_SLABS[0]");
    assert_eq!(Heap::fit(&pages, 16, 16), niji_rt::heap::Fit::Other);
    assert!(Heap::free_hint(&pages, c0_b.addr));
    assert!(Heap::free_hint(&pages, c0_a.addr));

    // 1. All 56 classes live simultaneously (> 32 SLAB_HINTS slots): verifies make_current_at
    // populates the hint on adoption, free_seg refreshes colliding hints, and invalid pointers
    // (including tiny addresses < SLAB and unaligned/tail offsets) are rejected by free_hint/fit.
    let mut live = Vec::with_capacity(CLASSES.len());
    for &sz in &CLASSES {
        let b = alloc(sz);
        assert_eq!(b.usable, sz);
        assert!(!Heap::free_hint(&pages, b.addr + 1), "misaligned pointer rejected by free_hint");
        assert_eq!(Heap::fit(&pages, b.addr + 1, sz), niji_rt::heap::Fit::Other);
        assert_eq!(heap.free(&CSys, &pages, b.addr + 1), Err(Misuse::InvalidPointer));
        assert_eq!(heap.free(&CSys, &pages, 16), Err(Misuse::InvalidPointer));
        live.push((b.addr, sz));
    }
    // Non-colliding high classes hit free_hint directly; colliding low classes hit free_seg and
    // refresh C_SLABS so the immediately following pair hits free_hint directly.
    for &(addr, sz) in &live {
        heap.free(&CSys, &pages, addr).unwrap();
        assert_eq!(heap.free(&CSys, &pages, addr), Err(Misuse::DoubleFree));
        let b2 = Heap::alloc_fast(a, &pages, sz, ALIGN);
        assert!(b2.is_some(), "class {sz}: alloc_fast reuses freed block");
        let b2 = b2.unwrap();
        assert_eq!(b2.addr, addr, "class {sz}: alloc_fast reuses freed block at hint");
        assert!(Heap::free_hint(&pages, b2.addr), "class {sz}: free_hint hits refreshed slab hint");
        assert!(!Heap::free_hint(&pages, b2.addr), "class {sz}: free_hint rejects double free");
    }

    // 2. Full-group recovery (was_full) and K_HINT updates across bitmap words.
    // Fresh heap so section 1's 56-class C_SLABS collisions do not mask class 64 B / 32 B hints.
    // Fill 256 blocks (group 0 = words 0..4) plus 1 block in word 4 of class 3 (64 B) so
    // alloc_group clears group 0 in K_FREE.
    let heap_fg = Heap::new();
    let pages_fg = FakePages::new();
    let alloc_fg = |n: usize| heap_fg.alloc(a, &CSys, &pages_fg, n, ALIGN).unwrap();
    let mut blk64: Vec<usize> = (0..257).map(|_| alloc_fg(64).addr).collect();
    // Free one block in word 0 (was_full == true, K_HINT was 4 != 0): must restore K_FREE bit 0
    // and update K_HINT to 0 so alloc_fast immediately reuses blk64[0].
    let target0 = blk64[0];
    assert!(Heap::free_hint(&pages_fg, target0));
    let reused0 = Heap::alloc_fast(a, &pages_fg, 64, ALIGN);
    assert!(reused0.is_some(), "alloc_fast after free from full word");
    assert_eq!(reused0.unwrap().addr, target0);
    // Now free blk64[0] (word 0, was_full == true) and blk64[256] (word 4, K_HINT != 4):
    // alloc_fast takes blk64[256] from K_HINT=4, then alloc_group finds blk64[0] via restored bit 0.
    assert!(Heap::free_hint(&pages_fg, blk64[0]));
    assert!(Heap::free_hint(&pages_fg, blk64[256]));
    assert_eq!(Heap::alloc_fast(a, &pages_fg, 64, ALIGN).map(|b| b.addr), Some(blk64[256]));
    assert_eq!(Heap::alloc_group(a, &pages_fg, 64).map(|b| b.addr), Some(blk64[0]));
    // Free blk64[0] and blk64[1] (second free has was_full == false) and verify both reuse cleanly.
    assert!(Heap::free_hint(&pages_fg, blk64[0]));
    assert!(Heap::free_hint(&pages_fg, blk64[1]));
    let r1 = Heap::alloc_fast(a, &pages_fg, 64, ALIGN).unwrap().addr;
    let r2 = Heap::alloc_fast(a, &pages_fg, 64, ALIGN).unwrap().addr;
    assert_ne!(r1, r2);
    assert!((r1 == blk64[0] && r2 == blk64[1]) || (r1 == blk64[1] && r2 == blk64[0]));
    blk64[0] = r1;
    blk64[1] = r2;
    for p in blk64 {
        heap_fg.free(&CSys, &pages_fg, p).unwrap();
    }

    // 3. Fit + resize_held when moving out of a completely full bitmap word (was_full == true).
    let mut blk32: Vec<usize> = (0..64).map(|_| alloc_fg(32).addr).collect();
    // Ensure class 12 (208 B) has a warm current slab so resize_held takes its fast move path.
    let warm200 = alloc_fg(200);
    heap_fg.free(&CSys, &pages_fg, warm200.addr).unwrap();
    assert_eq!(Heap::fit(&pages_fg, blk32[0], 24), niji_rt::heap::Fit::Same(32));
    let fit200 = Heap::fit(&pages_fg, blk32[0], 200);
    let held = match fit200 {
        niji_rt::heap::Fit::Held(h) => Some(h),
        _ => None,
    };
    assert!(held.is_some(), "expected Fit::Held, got {fit200:?}");
    let held = held.unwrap();
    let mut copied = 0usize;
    let moved = heap_fg
        .resize_held(a, &CSys, &pages_fg, blk32[0], 200, held, |_, _, len| copied = len)
        .unwrap()
        .unwrap();
    assert_eq!(copied, 32);
    assert!(moved.usable >= 200);
    // Word 0 of class 32 B was full before resize_held freed blk32[0]: alloc_fast must reuse it.
    let re32 = Heap::alloc_fast(a, &pages_fg, 32, ALIGN);
    assert!(re32.is_some(), "alloc_fast reuses block freed by resize_held");
    let re32 = re32.unwrap();
    assert_eq!(re32.addr, blk32[0]);
    blk32[0] = re32.addr;
    heap_fg.free(&CSys, &pages_fg, moved.addr).unwrap();
    for p in blk32 {
        heap_fg.free(&CSys, &pages_fg, p).unwrap();
    }

    // 4. Retiring a current slab clears K_REC alongside K_CUR so alloc_fast returns None cleanly.
    // Force cool() to release the empty current slab by keeping budget 0 via park after setting
    // keep_empty(0).
    let heap2 = Heap::new();
    let pages2 = FakePages::new();
    heap2.set_keep_empty(0);
    let p = heap2.alloc(a, &CSys, &pages2, 64, ALIGN).unwrap();
    heap2.free(&CSys, &pages2, p.addr).unwrap();
    heap2.park(&CSys, &pages2);
    // Unpark into a fresh thread and verify alloc_fast returns None before refill runs.
    pages2.thread.set(1);
    let q = heap2.alloc(a, &CSys, &pages2, 128, ALIGN).unwrap();
    assert!(Heap::alloc_fast(a, &pages2, 64, ALIGN).is_none(), "retired class 64 B has K_REC == 0");
    heap2.free(&CSys, &pages2, q.addr).unwrap();
}

#[test]
fn slab_hint_fast_paths_cover_resize_alignment_zero_remote_and_fork_park() {
    // Clauses: s3_1_c_1, s3_1_c_3, s3_1_c_5, s3_1_c_7, s3_1_f_3; D-3.11, D-3.16, D-18.6.
    const SLAB: usize = 1 << 18;
    let a = niji_rt::cap::Alloc::assume();

    // 1. Fit & free_hint across all 56 classes: grow/shrink within usable size, min_keep boundary
    // (including classes >= 44 where slack is 4), zero/oversize, misaligned, interior, and tail.
    let heap = Heap::new();
    let pages = FakePages::new();
    let mut live = Vec::with_capacity(CLASSES.len());
    for (c, &sz) in CLASSES.iter().enumerate() {
        let b = heap.alloc(a, &CSys, &pages, sz, ALIGN).unwrap();
        assert_eq!(b.usable, sz);
        assert!(b.addr.is_multiple_of(ALIGN));
        // Ensure slab hint is fresh for this class even past 32 live classes.
        let p = b.addr;
        assert_eq!(Heap::fit(&pages, p, 0), niji_rt::heap::Fit::Other);
        assert_eq!(Heap::fit(&pages, p, MAX_SMALL + 1), niji_rt::heap::Fit::Other);
        assert_eq!(Heap::fit(&pages, p + 8, sz), niji_rt::heap::Fit::Other);
        assert!(!Heap::free_hint(&pages, p + 8));
        if sz > ALIGN {
            assert_eq!(Heap::fit(&pages, p + ALIGN, sz), niji_rt::heap::Fit::Other);
            assert!(!Heap::free_hint(&pages, p + ALIGN));
        }
        // Tail offset past the last block (when SLAB is not a multiple of sz, e.g. 48 B).
        let n = SLAB / sz;
        if n * sz < SLAB {
            let tail = (p & !(SLAB - 1)) + n * sz;
            assert!(!Heap::free_hint(&pages, tail), "class {c} ({sz} B): tail past last block rejected");
            assert_eq!(Heap::fit(&pages, tail, sz), niji_rt::heap::Fit::Other);
        }
        let min_keep = if c == 0 {
            0
        } else if sz > MID_GROWTH * niji_rt::heap::MID_FORECAST {
            CLASSES[c - 1] / MID_GROWTH
        } else {
            CLASSES[c - 1] / 2
        };
        assert_eq!(Heap::fit(&pages, p, sz), niji_rt::heap::Fit::Same(sz), "class {c}: exact size");
        assert_eq!(Heap::fit(&pages, p, min_keep + 1), niji_rt::heap::Fit::Same(sz), "class {c}: min_keep + 1");
        if min_keep > 0 {
            assert!(matches!(Heap::fit(&pages, p, min_keep), niji_rt::heap::Fit::Held(_)), "class {c}: min_keep moves");
        }
        if sz < MAX_SMALL {
            assert!(matches!(Heap::fit(&pages, p, sz + 1), niji_rt::heap::Fit::Held(_)), "class {c}: sz + 1 moves");
        }
        live.push(p);
    }
    for p in live {
        heap.free(&CSys, &pages, p).unwrap();
    }

    // 2. Zero-size allocation and multi-word HK_WORD/HK_WBASE transitions via alloc_fast/free_hint.
    let heap2 = Heap::new();
    let pages2 = FakePages::new();
    let z = heap2.alloc(a, &CSys, &pages2, 0, ALIGN).unwrap();
    assert!(z.addr.is_multiple_of(ALIGN));
    assert!(Heap::free_hint(&pages2, z.addr));
    let z2 = Heap::alloc_fast(a, &pages2, 0, ALIGN).unwrap();
    assert_eq!(z2.addr, z.addr);
    assert!(Heap::free_hint(&pages2, z2.addr));

    let blks: Vec<usize> = (0..320).map(|_| heap2.alloc(a, &CSys, &pages2, 48, ALIGN).unwrap().addr).collect();
    // Free across words 4, 2, 0 (updating HK_WORD and HK_WBASE each time) and verify exact reuse.
    for idx in [4 * 64 + 17, 2 * 64 + 3, 5] {
        assert!(Heap::free_hint(&pages2, blks[idx]));
        let got = Heap::alloc_fast(a, &pages2, 48, ALIGN).unwrap();
        assert_eq!(got.addr, blks[idx], "idx {idx}: HK_WORD/HK_WBASE reused exact block");
    }
    for p in blks {
        heap2.free(&CSys, &pages2, p).unwrap();
    }

    // 3. Retired slab clears both words of C_SLABS (including slot 0, so small addresses < SLAB
    // cannot match stale SLAB_META after retirement).
    let heap3 = Heap::new();
    let pages3 = FakePages::new();
    heap3.set_keep_empty(0);
    let mut c32 = Vec::with_capacity(33);
    for &sz in &CLASSES[..33] {
        c32.push(heap3.alloc(a, &CSys, &pages3, sz, ALIGN).unwrap().addr);
    }
    for p in c32 {
        heap3.free(&CSys, &pages3, p).unwrap();
    }
    heap3.park(&CSys, &pages3);
    pages3.thread.set(1);
    let keep = heap3.alloc(a, &CSys, &pages3, 64, ALIGN).unwrap();
    for &sz in &CLASSES[..33] {
        assert!(!Heap::free_hint(&pages3, sz), "retired slot 0 must reject small address {sz}");
        assert_eq!(Heap::fit(&pages3, sz, sz), niji_rt::heap::Fit::Other);
    }
    heap3.free(&CSys, &pages3, keep.addr).unwrap();

    // 4. Cross-thread free and fork-child park_others keep fast-path liveness and slab hints sound.
    let heap4 = Heap::new();
    let pages4 = FakePages::new();
    let t0_blk = heap4.alloc(a, &CSys, &pages4, 64, ALIGN).unwrap();
    pages4.thread.set(1);
    let t1_blk = heap4.alloc(a, &CSys, &pages4, 64, ALIGN).unwrap();
    // Thread 1 remotely frees thread 0's block; thread 0's free_hint/fit must reject it.
    heap4.free(&CSys, &pages4, t0_blk.addr).unwrap();
    pages4.thread.set(0);
    assert!(!Heap::free_hint(&pages4, t0_blk.addr));
    assert_eq!(Heap::fit(&pages4, t0_blk.addr, 64), niji_rt::heap::Fit::Other);
    assert_eq!(heap4.free(&CSys, &pages4, t0_blk.addr), Err(Misuse::DoubleFree));
    // Simulate fork child: park all caches except thread 0, then continue allocating/freeing.
    heap4.park_others(&CSys, &pages4);
    let after = heap4.alloc(a, &CSys, &pages4, 64, ALIGN).unwrap();
    assert_eq!(Heap::fit(&pages4, after.addr, 48), niji_rt::heap::Fit::Same(64));
    assert!(Heap::free_hint(&pages4, after.addr));
    heap4.free(&CSys, &pages4, t1_blk.addr).unwrap();
    heap4.trim(&CSys, &pages4);
    assert_eq!(heap4.stats(&CSys, &pages4).in_use, 0);
}

#[test]
fn large_alloc_and_remap_reject_flag_bit_lengths() {
    // Clauses: s3_1_c_1, s3_1_c_7, s3_1_f_1 (large-block length-word SECURE/CACHED flag-bit bound).
    let heap = Heap::new();
    let pages = FakePages::new();
    let a = niji_rt::cap::Alloc::assume();
    let big = 1usize << 62;

    assert!(heap.alloc_secure(a, &CSys, &pages, big, ALIGN).is_none(), "alloc_secure >= 1<<62 must fail");
    assert_eq!(*pages.calls.borrow(), 0, "alloc_secure rejected before calling Pages::map");

    // Initialize the thread cache and map one live large block, then verify every flag-bit
    // alloc/remap request is rejected with zero additional Pages::map/remap calls.
    let blk = heap.alloc(a, &CSys, &pages, 2 * MAX_SMALL, ALIGN).unwrap();
    let calls_before = *pages.calls.borrow();
    assert!(heap.alloc(a, &CSys, &pages, big, ALIGN).is_none(), "alloc >= 1<<62 must fail");
    assert!(heap.alloc(a, &CSys, &pages, big - PAGE + 1, ALIGN).is_none(), "page-rounded len == 1<<62 must fail");
    assert!(heap.alloc_secure(a, &CSys, &pages, big, ALIGN).is_none(), "alloc_secure >= 1<<62 must fail");
    let mut copied = false;
    let res = heap.resize(a, &CSys, &pages, blk.addr, big, |_, _, _| copied = true);
    assert_eq!(res, Ok(None), "remap/resize to >= 1<<62 must fail cleanly");
    assert!(!copied, "nothing copied on rejected resize");
    assert_eq!(*pages.calls.borrow(), calls_before, "flag-bit lengths rejected before Pages::map/remap");
    assert_eq!(heap.usable(&CSys, &pages, blk.addr), Ok(blk.usable), "original block stays intact");

    heap.free(&CSys, &pages, blk.addr).unwrap();
    heap.trim(&CSys, &pages);
    assert_eq!(heap.stats(&CSys, &pages).large_mapped, 0);
}
