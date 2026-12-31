//! The C synchronisation objects (`niji_rt::pthread_sync`) under real threads: mutual
//! exclusion for every type, the error-checking and recursive contracts, timeouts on both
//! clocks, the condition variable's ordering guarantee (§22.5), read-write lock preferences,
//! barriers over many rounds, once objects, and semaphores.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, missing_docs)]

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use niji_boundary::sys::CSys;
use niji_kernel::errno::{Errno, KResult};
use niji_kernel::sys::Sys;
use niji_kernel::uapi::Timespec;
use niji_rt::futex::{Clock, Scope};
use niji_rt::pthread_sync::{self as ps, Barrier, Cond, Ctx, LockWait, Mutex, RwLock, Sem};
use niji_rt::thread::mode::{Alone, Shared};

struct T;

impl Ctx for T {
    type S = CSys;
    fn sys(&self) -> &CSys {
        &CSys
    }
    fn tid(&self) -> u32 {
        CSys.gettid() as u32
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
}

struct Obj {
    w: Vec<AtomicU32>,
    l: Vec<AtomicUsize>,
}

impl Obj {
    fn new(n: usize) -> Arc<Obj> {
        Arc::new(Obj { w: (0..n).map(|_| AtomicU32::new(0)).collect(), l: (0..2).map(|_| AtomicUsize::new(0)).collect() })
    }
    fn mutex(&self) -> Mutex<'_> {
        Mutex::new(&self.w, &self.l, 0)
    }
}

fn after(clock: Clock, d: Duration) -> Timespec {
    let id = if clock == Clock::Realtime { 0 } else { 1 };
    let now = CSys.clock_gettime(id).unwrap();
    let ns = now.nsec + d.subsec_nanos() as i64;
    Timespec { sec: now.sec + d.as_secs() as i64 + ns / 1_000_000_000, nsec: ns % 1_000_000_000 }
}

#[test]
fn every_mutex_type_excludes() {
    // Clauses: s22_4_c_0, s22_4_c_1 (D-22.1).
    for kind in [ps::MUTEX_NORMAL, ps::MUTEX_RECURSIVE, ps::MUTEX_ERRORCHECK, ps::MUTEX_ADAPTIVE] {
        let m = Obj::new(10);
        m.mutex().init(kind, 0);
        let counter = Arc::new(AtomicU32::new(0));
        let inside = Arc::new(AtomicU32::new(0));
        let hs: Vec<_> = (0..8)
            .map(|_| {
                let (m, counter, inside) = (Arc::clone(&m), Arc::clone(&counter), Arc::clone(&inside));
                std::thread::spawn(move || {
                    for _ in 0..5000 {
                        m.mutex().lock(&T, LockWait::Block).unwrap();
                        assert_eq!(inside.fetch_add(1, SeqCst), 0, "kind {kind}: two holders");
                        counter.fetch_add(1, SeqCst);
                        // Whichever path took it (fast or contended), `__count` is
                        // the recursion depth of a recursive mutex and 0 in the other types.
                        assert_eq!(m.w[1].load(SeqCst), u32::from(kind == ps::MUTEX_RECURSIVE), "kind {kind}: count word");
                        inside.fetch_sub(1, SeqCst);
                        m.mutex().unlock(&T).unwrap();
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(counter.load(SeqCst), 40_000);
        assert_eq!(m.mutex().destroy(), Ok(()));
    }
}

#[test]
fn only_a_recursive_mutex_keeps_a_count() {
    // Clauses: s22_4_c_0, s22_4_c_1 (black-box probes show `__count` 0 for normal,
    // error-checking and adaptive mutexes, held or not, and the depth for a recursive one).
    for kind in [ps::MUTEX_NORMAL, ps::MUTEX_RECURSIVE, ps::MUTEX_ERRORCHECK, ps::MUTEX_ADAPTIVE] {
        for alone in [true, false] {
            let o = Obj::new(10);
            o.mutex().init(kind, 0);
            let lock = || if alone { o.mutex().lock_in(&T, Alone::assume(), LockWait::Block) } else { o.mutex().lock_in(&T, Shared, LockWait::Block) };
            let unlock = || if alone { o.mutex().unlock_in(&T, Alone::assume()) } else { o.mutex().unlock_in(&T, Shared) };
            let rec = kind == ps::MUTEX_RECURSIVE;
            lock().unwrap();
            assert_eq!(o.w[1].load(SeqCst), u32::from(rec), "kind {kind} alone {alone}: held once");
            if rec {
                lock().unwrap();
                assert_eq!(o.w[1].load(SeqCst), 2, "kind {kind} alone {alone}: held twice");
                unlock().unwrap();
                assert_eq!(o.w[1].load(SeqCst), 1, "kind {kind} alone {alone}: held once again");
            }
            unlock().unwrap();
            assert_eq!(o.w[1].load(SeqCst), 0, "kind {kind} alone {alone}: released");
            assert_eq!(o.w[0].load(SeqCst), 0, "kind {kind} alone {alone}: lock word");
        }
    }
}

/// One mutex operation in thread mode `Alone` (`true`: plain loads and stores on the fast paths;
/// each object is touched by the test's thread only) or `Shared`.
type Step<'a> = dyn Fn(&Obj, bool) -> Result<(), Errno> + 'a;

#[test]
fn only_thread_paths_leave_the_words_the_atomic_paths_leave() {
    // Clauses: s22_4_c_0, s22_4_c_1, s22_4_f_0.
    let words = |o: &Obj| o.w.iter().map(|x| x.load(SeqCst)).collect::<Vec<_>>();
    for kind in [ps::MUTEX_NORMAL, ps::MUTEX_RECURSIVE, ps::MUTEX_ERRORCHECK, ps::MUTEX_ADAPTIVE] {
        let (a, b) = (Obj::new(10), Obj::new(10));
        a.mutex().init(kind, 0);
        b.mutex().init(kind, 0);
        // The same sequence through both contexts: lock, try, relock, unlock twice, unlock.
        let steps: [&Step<'_>; 6] = [
            &|o, al| if al { o.mutex().lock_in(&T, Alone::assume(), LockWait::Block) } else { o.mutex().lock_in(&T, Shared, LockWait::Block) },
            &|o, al| if al { o.mutex().lock_in(&T, Alone::assume(), LockWait::Try) } else { o.mutex().lock_in(&T, Shared, LockWait::Try) },
            &|o, al| {
                if kind == ps::MUTEX_NORMAL || kind == ps::MUTEX_ADAPTIVE {
                    Ok(()) // relocking would deadlock
                } else if al {
                    o.mutex().lock_in(&T, Alone::assume(), LockWait::Block)
                } else {
                    o.mutex().lock_in(&T, Shared, LockWait::Block)
                }
            },
            &|o, al| if al { o.mutex().unlock_in(&T, Alone::assume()) } else { o.mutex().unlock_in(&T, Shared) },
            &|o, al| if al { o.mutex().unlock_in(&T, Alone::assume()) } else { o.mutex().unlock_in(&T, Shared) },
            &|o, al| if al { o.mutex().unlock_in(&T, Alone::assume()) } else { o.mutex().unlock_in(&T, Shared) },
        ];
        for (i, s) in steps.iter().enumerate() {
            assert_eq!(s(&a, true), s(&b, false), "kind {kind} step {i}: result");
            assert_eq!(words(&a), words(&b), "kind {kind} step {i}: words");
        }
        assert_eq!(a.mutex().destroy(), Ok(()), "kind {kind}: released");
    }
    // A waiter mark (2) is released through the general path, which wakes.
    let m = Obj::new(10);
    m.mutex().init(ps::MUTEX_NORMAL, 0);
    m.mutex().lock_in(&T, Alone::assume(), LockWait::Block).unwrap();
    m.w[0].store(2, SeqCst);
    m.mutex().unlock_in(&T, Alone::assume()).unwrap();
    assert_eq!(m.w[0].load(SeqCst), 0);
}

#[test]
fn errorcheck_and_recursive_contracts() {
    // Clauses: s22_4_c_1, s22_4_f_0.
    let e = Obj::new(10);
    e.mutex().init(ps::MUTEX_ERRORCHECK, 0);
    assert_eq!(e.mutex().unlock(&T), Err(Errno::EPERM), "unlock of an unlocked mutex");
    e.mutex().lock(&T, LockWait::Block).unwrap();
    assert_eq!(e.mutex().lock(&T, LockWait::Block), Err(Errno::EDEADLK));
    assert_eq!(e.mutex().destroy(), Err(Errno::EBUSY));
    let e2 = Arc::clone(&e);
    std::thread::spawn(move || {
        assert_eq!(e2.mutex().unlock(&T), Err(Errno::EPERM), "a non-owner");
        assert_eq!(e2.mutex().lock(&T, LockWait::Try), Err(Errno::EBUSY));
    })
    .join()
    .unwrap();
    e.mutex().unlock(&T).unwrap();

    let r = Obj::new(10);
    r.mutex().init(ps::MUTEX_RECURSIVE, 0);
    for _ in 0..3 {
        r.mutex().lock(&T, LockWait::Block).unwrap();
    }
    r.mutex().unlock(&T).unwrap();
    r.mutex().unlock(&T).unwrap();
    let r2 = Arc::clone(&r);
    std::thread::spawn(move || assert_eq!(r2.mutex().lock(&T, LockWait::Try), Err(Errno::EBUSY), "still held once")).join().unwrap();
    r.mutex().unlock(&T).unwrap();
    assert_eq!(r.mutex().unlock(&T), Err(Errno::EPERM));
    // The recursion count cannot overflow (§22.4: EAGAIN).
    r.mutex().lock(&T, LockWait::Block).unwrap();
    r.w[1].store(u32::MAX, SeqCst);
    assert_eq!(r.mutex().lock(&T, LockWait::Block), Err(Errno::EAGAIN));
    r.w[1].store(1, SeqCst);
    r.mutex().unlock(&T).unwrap();
}

#[test]
fn timed_locks_time_out_on_both_clocks() {
    // Clauses: s22_4_c_5, s22_4_f_0.
    let m = Obj::new(10);
    m.mutex().init(ps::MUTEX_NORMAL, 0);
    m.mutex().lock(&T, LockWait::Block).unwrap();
    let m2 = Arc::clone(&m);
    std::thread::spawn(move || {
        for clock in [Clock::Realtime, Clock::Monotonic] {
            let t0 = Instant::now();
            let at = after(clock, Duration::from_millis(30));
            assert_eq!(m2.mutex().lock(&T, LockWait::Until(clock, &at)), Err(Errno::ETIMEDOUT));
            spectest::elapsed::assert_not_before("not before its time", t0, Duration::from_millis(25));
        }
        let bad = Timespec { sec: 0, nsec: 2_000_000_000 };
        assert_eq!(m2.mutex().lock(&T, LockWait::Until(Clock::Realtime, &bad)), Err(Errno::EINVAL), "an invalid time when it would block");
    })
    .join()
    .unwrap();
    m.mutex().unlock(&T).unwrap();
    let bad = Timespec { sec: 0, nsec: -1 };
    assert_eq!(m.mutex().lock(&T, LockWait::Until(Clock::Realtime, &bad)), Ok(()), "not checked when the mutex is free");
}

#[test]
fn a_signal_wakes_only_a_waiter_that_blocked_before_it() {
    // Clauses: s22_5_c_1_1, s22_5_c_1.
    // W1 waits; the main thread signals while holding the mutex; W2 starts waiting after the
    // signal, before W1 can run. W1 must wake; W2 must not (it times out).
    let m = Obj::new(10);
    let c = Obj::new(12);
    m.mutex().init(ps::MUTEX_NORMAL, 0);
    Cond::new(&c.w).init(0);
    let woke1 = Arc::new(AtomicU32::new(0));
    let ready = Arc::new(AtomicU32::new(0));
    let (m1, c1, w1, r1) = (Arc::clone(&m), Arc::clone(&c), Arc::clone(&woke1), Arc::clone(&ready));
    let h1 = std::thread::spawn(move || {
        m1.mutex().lock(&T, LockWait::Block).unwrap();
        r1.store(1, SeqCst);
        Cond::new(&c1.w).wait(&T, &m1.mutex(), None).unwrap();
        w1.store(1, SeqCst);
        m1.mutex().unlock(&T).unwrap();
    });
    while ready.load(SeqCst) == 0 {
        std::thread::yield_now();
    }
    // W1 holds the mutex until it waits; taking it here means W1 is waiting.
    m.mutex().lock(&T, LockWait::Block).unwrap();
    Cond::new(&c.w).signal(&T);
    let (m2, c2) = (Arc::clone(&m), Arc::clone(&c));
    let entered = Arc::new(AtomicU32::new(0));
    let e2 = Arc::clone(&entered);
    let h2 = std::thread::spawn(move || {
        m2.mutex().lock(&T, LockWait::Block).unwrap();
        e2.store(1, SeqCst);
        let at = after(Clock::Realtime, Duration::from_millis(200));
        let r = Cond::new(&c2.w).wait(&T, &m2.mutex(), Some((Clock::Realtime, &at)));
        m2.mutex().unlock(&T).unwrap();
        r
    });
    // Let W2 queue on the mutex before releasing it: it waits after the signal.
    std::thread::sleep(Duration::from_millis(20));
    m.mutex().unlock(&T).unwrap();
    h1.join().unwrap();
    assert_eq!(woke1.load(SeqCst), 1);
    assert_eq!(h2.join().unwrap(), Err(Errno::ETIMEDOUT), "the later waiter did not take the earlier signal");
    assert_eq!(entered.load(SeqCst), 1);
}

#[test]
fn broadcast_wakes_all_and_producer_consumer_loses_nothing() {
    // Clauses: s22_5_c_1.
    let m = Obj::new(10);
    let c = Obj::new(12);
    m.mutex().init(ps::MUTEX_NORMAL, 0);
    Cond::new(&c.w).init(ps::COND_MONOTONIC);
    let items = Arc::new(AtomicU32::new(0));
    let taken = Arc::new(AtomicU32::new(0));
    let consumers: Vec<_> = (0..6)
        .map(|_| {
            let (m, c, items, taken) = (Arc::clone(&m), Arc::clone(&c), Arc::clone(&items), Arc::clone(&taken));
            std::thread::spawn(move || loop {
                m.mutex().lock(&T, LockWait::Block).unwrap();
                while items.load(SeqCst) == 0 {
                    if taken.load(SeqCst) >= 6000 {
                        m.mutex().unlock(&T).unwrap();
                        return;
                    }
                    Cond::new(&c.w).wait(&T, &m.mutex(), None).unwrap();
                }
                items.fetch_sub(1, SeqCst);
                taken.fetch_add(1, SeqCst);
                m.mutex().unlock(&T).unwrap();
            })
        })
        .collect();
    for _ in 0..6000 {
        m.mutex().lock(&T, LockWait::Block).unwrap();
        items.fetch_add(1, SeqCst);
        Cond::new(&c.w).signal(&T);
        m.mutex().unlock(&T).unwrap();
    }
    while taken.load(SeqCst) < 6000 {
        std::thread::yield_now();
    }
    m.mutex().lock(&T, LockWait::Block).unwrap();
    Cond::new(&c.w).broadcast(&T);
    m.mutex().unlock(&T).unwrap();
    for h in consumers {
        h.join().unwrap();
    }
    assert_eq!(taken.load(SeqCst), 6000);
    let at = after(Clock::Monotonic, Duration::from_millis(10));
    m.mutex().lock(&T, LockWait::Block).unwrap();
    assert_eq!(Cond::new(&c.w).wait(&T, &m.mutex(), Some((Cond::new(&c.w).clock(), &at))), Err(Errno::ETIMEDOUT));
    m.mutex().unlock(&T).unwrap();
}

#[test]
fn rwlocks_share_readers_exclude_writers_and_detect_self_deadlock() {
    // Clauses: s22_5_c_2 (D-22.4).
    for kind in [ps::RW_PREFER_READER, ps::RW_PREFER_WRITER_NONRECURSIVE] {
        let l = Obj::new(14);
        RwLock::new(&l.w).init(kind, false);
        let readers = Arc::new(AtomicU32::new(0));
        let writers = Arc::new(AtomicU32::new(0));
        let hs: Vec<_> = (0..8)
            .map(|i| {
                let (l, readers, writers) = (Arc::clone(&l), Arc::clone(&readers), Arc::clone(&writers));
                std::thread::spawn(move || {
                    for _ in 0..2000 {
                        if i % 4 == 0 {
                            RwLock::new(&l.w).write(&T, LockWait::Block).unwrap();
                            assert_eq!(writers.fetch_add(1, SeqCst), 0);
                            assert_eq!(readers.load(SeqCst), 0);
                            writers.fetch_sub(1, SeqCst);
                        } else {
                            RwLock::new(&l.w).read(&T, LockWait::Block).unwrap();
                            readers.fetch_add(1, SeqCst);
                            assert_eq!(writers.load(SeqCst), 0);
                            readers.fetch_sub(1, SeqCst);
                        }
                        RwLock::new(&l.w).unlock(&T).unwrap();
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        let r = RwLock::new(&l.w);
        r.write(&T, LockWait::Block).unwrap();
        assert_eq!(r.write(&T, LockWait::Block), Err(Errno::EDEADLK));
        assert_eq!(r.read(&T, LockWait::Block), Err(Errno::EDEADLK));
        // The try forms report a lock the caller holds for writing as busy (issue #15).
        assert_eq!(r.read(&T, LockWait::Try), Err(Errno::EBUSY));
        assert_eq!(r.write(&T, LockWait::Try), Err(Errno::EBUSY));
        assert_eq!(r.destroy(), Err(Errno::EBUSY));
        r.unlock(&T).unwrap();
        assert_eq!(r.unlock(&T), Err(Errno::EPERM));
        r.read(&T, LockWait::Block).unwrap();
        r.read(&T, LockWait::Block).unwrap(); // recursive read
        let l2 = Arc::clone(&l);
        std::thread::spawn(move || assert_eq!(RwLock::new(&l2.w).write(&T, LockWait::Try), Err(Errno::EBUSY))).join().unwrap();
        r.unlock(&T).unwrap();
        r.unlock(&T).unwrap();
    }
}

#[test]
fn barriers_choose_one_serial_thread_per_round() {
    // Clauses: s22_5_c_4.
    let b = Obj::new(8);
    assert_eq!(Barrier::new(&b.w).init(0, false), Err(Errno::EINVAL));
    Barrier::new(&b.w).init(5, false).unwrap();
    let serial = Arc::new(AtomicU32::new(0));
    let hs: Vec<_> = (0..5)
        .map(|_| {
            let (b, serial) = (Arc::clone(&b), Arc::clone(&serial));
            std::thread::spawn(move || {
                for _ in 0..500 {
                    if Barrier::new(&b.w).wait(&T) == ps::BARRIER_SERIAL {
                        serial.fetch_add(1, SeqCst);
                    }
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(serial.load(SeqCst), 500, "exactly one per round");
    assert_eq!(Barrier::new(&b.w).destroy(&T), Ok(()));
}

/// Context that checks the barrier has not been destroyed before each wait and yields right
/// after returning from a futex wait to expose waking-thread UAF races deterministically.
struct BarrierSpyCtx {
    destroyed: Arc<AtomicU32>,
    delay: Duration,
}

impl Ctx for BarrierSpyCtx {
    type S = CSys;
    fn sys(&self) -> &CSys {
        &CSys
    }
    fn tid(&self) -> u32 {
        CSys.gettid() as u32
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
    fn wait(&self, word: &AtomicU32, expected: u32, scope: Scope, deadline: Option<(Clock, &Timespec)>, _: bool) -> KResult<()> {
        assert_eq!(self.destroyed.load(SeqCst), 0, "waiter touched barrier after destroy");
        let r = niji_rt::futex::wait_until(&CSys, word, expected, scope, deadline);
        if self.delay.is_zero() {
            std::thread::yield_now();
        } else {
            std::thread::sleep(self.delay);
        }
        r
    }
}

#[test]
fn barriers_multi_wave_and_immediate_destroy_are_safe() {
    // Clauses: s22_5_c_4 (D-22.4).
    // 1. Single-thread barrier (`count == 1`).
    let b1 = Obj::new(8);
    Barrier::new(&b1.w).init(1, false).unwrap();
    assert_eq!(Barrier::new(&b1.w).wait(&T), ps::BARRIER_SERIAL);
    assert_eq!(Barrier::new(&b1.w).destroy(&T), Ok(()));

    // 2. Multi-wave with 2 * count threads colliding concurrently (with watchdog).
    // Each outer round releases all 2 * count threads together into the count-thread barrier
    // (forming two colliding back-to-back waves per round without stranding < count threads
    // at shutdown).
    let count = 4u32;
    let threads = 8usize;
    let rounds = 300u32;
    let b = Obj::new(8);
    Barrier::new(&b.w).init(count, false).unwrap();
    let gate = Arc::new(std::sync::Barrier::new(threads));
    let serial = Arc::new(AtomicU32::new(0));
    let (tx, rx) = std::sync::mpsc::channel();
    let hs: Vec<_> = (0..threads)
        .map(|_| {
            let (b, gate, serial, tx) = (Arc::clone(&b), Arc::clone(&gate), Arc::clone(&serial), tx.clone());
            std::thread::spawn(move || {
                for r in 0..rounds {
                    gate.wait();
                    let rc = Barrier::new(&b.w).wait(&T);
                    assert!(rc == 0 || rc == ps::BARRIER_SERIAL, "unexpected barrier return {rc}");
                    if rc == ps::BARRIER_SERIAL {
                        serial.fetch_add(1, SeqCst);
                    }
                    gate.wait();
                    assert_eq!(
                        serial.load(SeqCst),
                        (r + 1) * 2,
                        "round {r}: expected 2 serial threads across 2 colliding waves"
                    );
                }
                let _ = tx.send(());
            })
        })
        .collect();
    for i in 0..threads {
        assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok(), "multi-wave worker {i} deadlocked");
    }
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(serial.load(SeqCst), rounds * 2, "exactly one serial thread per completed wave with 2 * count threads");
    assert_eq!(Barrier::new(&b.w).destroy(&T), Ok(()));

    // 3. Immediate destroy + zero-poisoning right after `PTHREAD_BARRIER_SERIAL_THREAD` (no
    // waking waiter may touch the barrier afterward).
    for iter in 0..40 {
        let b = Obj::new(8);
        Barrier::new(&b.w).init(4, false).unwrap();
        let destroyed = Arc::new(AtomicU32::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let (b, destroyed, tx) = (Arc::clone(&b), Arc::clone(&destroyed), tx.clone());
                std::thread::spawn(move || {
                    let ctx = BarrierSpyCtx { destroyed: Arc::clone(&destroyed), delay: Duration::ZERO };
                    let r = Barrier::new(&b.w).wait(&ctx);
                    if r == ps::BARRIER_SERIAL {
                        assert_eq!(Barrier::new(&b.w).destroy(&T), Ok(()));
                        destroyed.store(1, SeqCst);
                        // Overwrite every word with 0 (simulating free + reuse): any waiter
                        // still looping on `B_ROUND == 0` would re-enter `wait` and fail.
                        for w in &b.w {
                            w.store(0, SeqCst);
                        }
                    }
                    let _ = tx.send(r);
                })
            })
            .collect();
        let mut serials = 0u32;
        for i in 0..4 {
            let r = rx.recv_timeout(Duration::from_secs(5));
            assert!(r.is_ok(), "iter {iter} thread {i} deadlocked after serial destroy");
            if r.unwrap() == ps::BARRIER_SERIAL {
                serials += 1;
            }
        }
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(serials, 1, "iter {iter}: expected one serial thread");
    }

    // 4. Immediate `Barrier::destroy` from a non-serial thread while waking waiters are delayed
    // inside `wait`: `destroy` must block until all waiters have finished leaving.
    for iter in 0..10 {
        let b = Obj::new(8);
        Barrier::new(&b.w).init(4, false).unwrap();
        let destroyed = Arc::new(AtomicU32::new(0));
        let claimed_destroy = Arc::new(AtomicU32::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let (b, destroyed, claimed, tx) = (Arc::clone(&b), Arc::clone(&destroyed), Arc::clone(&claimed_destroy), tx.clone());
                std::thread::spawn(move || {
                    let ctx = BarrierSpyCtx { destroyed: Arc::clone(&destroyed), delay: Duration::from_millis(2) };
                    let r = Barrier::new(&b.w).wait(&ctx);
                    if r == 0 && claimed.swap(1, SeqCst) == 0 {
                        assert_eq!(Barrier::new(&b.w).destroy(&T), Ok(()));
                        destroyed.store(1, SeqCst);
                        for w in &b.w {
                            w.store(0, SeqCst);
                        }
                    }
                    let _ = tx.send(r);
                })
            })
            .collect();
        let mut serials = 0u32;
        for i in 0..4 {
            let r = rx.recv_timeout(Duration::from_secs(5));
            assert!(r.is_ok(), "non-serial destroy iter {iter} thread {i} deadlocked");
            if r.unwrap() == ps::BARRIER_SERIAL {
                serials += 1;
            }
        }
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(serials, 1, "non-serial destroy iter {iter}: expected one serial thread");
    }

    // 5. `destroy` while a thread is still waiting for the wave to fill reports `EBUSY`.
    let b = Obj::new(8);
    Barrier::new(&b.w).init(2, false).unwrap();
    let b_w = Arc::clone(&b);
    let (tx, rx) = std::sync::mpsc::channel();
    let waiter = std::thread::spawn(move || {
        let r = Barrier::new(&b_w.w).wait(&T);
        let _ = tx.send(r);
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while b.w[1].load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "waiter did not enter barrier");
        std::thread::yield_now();
    }
    assert_eq!(Barrier::new(&b.w).destroy(&T), Err(Errno::EBUSY));
    let r_main = Barrier::new(&b.w).wait(&T);
    let r_other = rx.recv_timeout(Duration::from_secs(5));
    assert!(r_other.is_ok(), "waiter did not exit after partner arrived");
    let r_other = r_other.unwrap();
    waiter.join().unwrap();
    assert!((r_main == ps::BARRIER_SERIAL) ^ (r_other == ps::BARRIER_SERIAL));
    assert_eq!(Barrier::new(&b.w).destroy(&T), Ok(()));
}

#[test]
fn once_runs_once_and_a_reset_lets_it_run_again() {
    // Clauses: s22_5_c_5.
    let word = Arc::new(AtomicU32::new(0));
    let runs = Arc::new(AtomicU32::new(0));
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let (word, runs) = (Arc::clone(&word), Arc::clone(&runs));
            std::thread::spawn(move || {
                ps::once(&CSys, &word, || {
                    std::thread::sleep(Duration::from_millis(10));
                    runs.fetch_add(1, SeqCst);
                });
                assert_eq!(runs.load(SeqCst), 1, "callers return after it completed");
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let w2 = AtomicU32::new(0);
    let mut n = 0;
    ps::once(&CSys, &w2, || ps::once_reset(&CSys, &AtomicU32::new(0)));
    ps::once(&CSys, &w2, || n += 1);
    assert_eq!(n, 0);
    ps::once_reset(&CSys, &w2);
    ps::once(&CSys, &w2, || n += 1);
    assert_eq!(n, 1, "after a reset (a cancelled routine) it runs again");
}

#[test]
fn semaphores_count_block_and_time_out() {
    // Clauses: s22_7_c_1, s22_7_c_2, s22_7_c_3, s22_7_f_0.
    let s = Obj::new(8);
    assert_eq!(Sem::new(&s.w).init(ps::SEM_VALUE_MAX + 1, false), Err(Errno::EINVAL));
    Sem::new(&s.w).init(0, false).unwrap();
    assert_eq!(Sem::new(&s.w).wait(&T, LockWait::Try), Err(Errno::EAGAIN));
    let at = after(Clock::Realtime, Duration::from_millis(20));
    assert_eq!(Sem::new(&s.w).wait(&T, LockWait::Until(Clock::Realtime, &at)), Err(Errno::ETIMEDOUT));
    let got = Arc::new(AtomicU32::new(0));
    let hs: Vec<_> = (0..4)
        .map(|_| {
            let (s, got) = (Arc::clone(&s), Arc::clone(&got));
            std::thread::spawn(move || {
                for _ in 0..1000 {
                    Sem::new(&s.w).wait(&T, LockWait::Block).unwrap();
                    got.fetch_add(1, SeqCst);
                }
            })
        })
        .collect();
    for _ in 0..4000 {
        Sem::new(&s.w).post(&CSys).unwrap();
    }
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(got.load(SeqCst), 4000);
    assert_eq!(Sem::new(&s.w).value(), 0);
    Sem::new(&s.w).init(ps::SEM_VALUE_MAX, false).unwrap();
    assert_eq!(Sem::new(&s.w).post(&CSys), Err(Errno::EOVERFLOW));
}

#[test]
fn a_priority_inheritance_mutex_never_takes_the_plain_fast_path() {
    // Clauses: s22_4_c_0, s22_4_c_2.
    // The plain fast path is for plain kinds only. A PI mutex's lock word holds the
    // owner's TID (the kernel's protocol), not the plain 1.
    let p = Obj::new(10);
    p.mutex().init(ps::MUTEX_NORMAL | ps::KIND_PI, 0);
    p.mutex().lock(&T, LockWait::Block).unwrap();
    assert_eq!(p.w[0].load(SeqCst), T.tid(), "PI lock word");
    p.mutex().unlock(&T).unwrap();
    assert_eq!(p.w[0].load(SeqCst), 0);
}

/// A thread whose every futex wait the kernel refuses with one error (a rejected argument, a
/// seccomp filter), counting the waits. Its TID (1) is no other holder's.
struct Refused {
    err: Errno,
    waits: AtomicU32,
}

/// Refused waits a call may make before it is retrying forever (one is enough for every loop).
const RETRIES: u32 = 1000;

impl Ctx for Refused {
    type S = CSys;
    fn sys(&self) -> &CSys {
        &CSys
    }
    fn tid(&self) -> u32 {
        1
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
    fn wait(&self, _: &AtomicU32, _: u32, _: Scope, _: Option<(Clock, &Timespec)>, _: bool) -> KResult<()> {
        let n = self.waits.fetch_add(1, SeqCst) + 1;
        assert!(n <= RETRIES, "a refused wait ({:?}) was retried {n} times", self.err);
        Err(self.err)
    }
}

#[test]
fn a_wait_the_kernel_refuses_ends_the_call_with_its_error() {
    // no spec clause: a wait that ends neither by a wake-up (EAGAIN,
    // EINTR) nor by ETIMEDOUT can never succeed when retried, so every blocking and timed lock,
    // condition-variable and semaphore wait returns the kernel's error instead of looping.
    let past = Timespec { sec: 1, nsec: 0 };
    for err in [Errno::EINVAL, Errno::ENOSYS, Errno::EFAULT] {
        for how in [LockWait::Block, LockWait::Until(Clock::Monotonic, &past), LockWait::Until(Clock::Realtime, &past)] {
            let r = Refused { err, waits: AtomicU32::new(0) };
            let deadline = match how {
                LockWait::Until(c, t) => Some((c, t)),
                _ => None,
            };
            // Mutexes another thread holds: plain, adaptive, priority-protected, robust.
            for kind in [ps::MUTEX_NORMAL, ps::MUTEX_ADAPTIVE, ps::KIND_PP, ps::KIND_ROBUST] {
                let m = Obj::new(10);
                m.mutex().init(kind, 0);
                m.mutex().lock(&T, LockWait::Block).unwrap();
                assert_eq!(m.mutex().lock(&r, how), Err(err), "mutex kind {kind}");
                m.mutex().unlock(&T).unwrap();
            }
            // A condition-variable wait, which returns with the mutex held.
            let (m, c) = (Obj::new(10), Obj::new(12));
            m.mutex().init(ps::MUTEX_NORMAL, 0);
            Cond::new(&c.w).init(0);
            m.mutex().lock(&r, LockWait::Block).unwrap();
            assert_eq!(Cond::new(&c.w).wait(&r, &m.mutex(), deadline), Err(err), "cond");
            m.mutex().unlock(&r).unwrap();
            // Read and write locks of a read-write lock held the other way.
            let l = Obj::new(14);
            RwLock::new(&l.w).init(ps::RW_PREFER_READER, false);
            RwLock::new(&l.w).write(&T, LockWait::Block).unwrap();
            assert_eq!(RwLock::new(&l.w).read(&r, how), Err(err), "rwlock read");
            RwLock::new(&l.w).unlock(&T).unwrap();
            RwLock::new(&l.w).read(&T, LockWait::Block).unwrap();
            assert_eq!(RwLock::new(&l.w).write(&r, how), Err(err), "rwlock write");
            RwLock::new(&l.w).unlock(&T).unwrap();
            // A semaphore at 0.
            let s = Obj::new(8);
            Sem::new(&s.w).init(0, false).unwrap();
            assert_eq!(Sem::new(&s.w).wait(&r, how), Err(err), "semaphore");
        }
    }
}

#[test]
fn a_deadline_with_a_negative_second_has_passed() {
    // Clauses: s22_4_c_5, s22_7_c_2: a negative tv_sec is before every
    // reading of either clock; the wait times out at once, where the kernel would refuse it.
    for clock in [Clock::Realtime, Clock::Monotonic] {
        for sec in [-1, i64::MIN] {
            let at = Timespec { sec, nsec: 0 };
            let m = Obj::new(10);
            m.mutex().init(ps::MUTEX_NORMAL, 0);
            m.mutex().lock(&T, LockWait::Block).unwrap();
            let m2 = Arc::clone(&m);
            let r = std::thread::spawn(move || m2.mutex().lock(&T, LockWait::Until(clock, &at))).join().unwrap();
            assert_eq!(r, Err(Errno::ETIMEDOUT), "contended mutex, {clock:?} {sec}");
            m.mutex().unlock(&T).unwrap();
            assert_eq!(m.mutex().lock(&T, LockWait::Until(clock, &at)), Ok(()), "a free mutex is taken");
            m.mutex().unlock(&T).unwrap();
            let s = Obj::new(8);
            Sem::new(&s.w).init(0, false).unwrap();
            assert_eq!(Sem::new(&s.w).wait(&T, LockWait::Until(clock, &at)), Err(Errno::ETIMEDOUT), "semaphore at 0, {clock:?} {sec}");
        }
    }
}

#[test]
fn an_invalid_deadline_is_an_error_only_when_the_mutex_would_block() {
    // Clauses: s22_4_c_5, s22_7_c_2 (D-22.26): a tv_nsec outside
    // 0..999999999 is not looked at when the mutex is free (every kind takes it, through its own
    // try path); a held one gives EINVAL whatever tv_sec, a past one included. A semaphore reports
    // EINVAL even when it could be taken, and keeps its value.
    let bad = [Timespec { sec: -1, nsec: 1_000_000_000 }, Timespec { sec: -1, nsec: -1 }, Timespec { sec: 5, nsec: 1_000_000_000 }];
    let kinds = [
        ps::MUTEX_NORMAL,
        ps::MUTEX_RECURSIVE,
        ps::MUTEX_ERRORCHECK,
        ps::MUTEX_ADAPTIVE,
        ps::MUTEX_NORMAL | ps::KIND_ROBUST,
        ps::MUTEX_NORMAL | ps::KIND_PP,
        ps::MUTEX_NORMAL | ps::KIND_PI,
        ps::MUTEX_NORMAL | ps::KIND_PI | ps::KIND_ROBUST,
    ];
    for clock in [Clock::Realtime, Clock::Monotonic] {
        for at in bad {
            for kind in kinds {
                let m = Obj::new(10);
                m.mutex().init(kind, 1);
                assert_eq!(m.mutex().lock(&T, LockWait::Until(clock, &at)), Ok(()), "free, kind {kind:#x}, {clock:?} {at:?}");
                m.mutex().unlock(&T).unwrap();
                // Held by this thread; a PI kind's other thread meets it in the kernel's try-lock.
                m.mutex().lock(&T, LockWait::Block).unwrap();
                let m2 = Arc::clone(&m);
                let r = std::thread::spawn(move || m2.mutex().lock(&T, LockWait::Until(clock, &at))).join().unwrap();
                assert_eq!(r, Err(Errno::EINVAL), "held, kind {kind:#x}, {clock:?} {at:?}");
                m.mutex().unlock(&T).unwrap();
            }
            let s = Obj::new(8);
            Sem::new(&s.w).init(1, false).unwrap();
            assert_eq!(Sem::new(&s.w).wait(&T, LockWait::Until(clock, &at)), Err(Errno::EINVAL), "semaphore at 1, {clock:?} {at:?}");
            assert_eq!(Sem::new(&s.w).wait(&T, LockWait::Try), Ok(()), "the value is kept");
        }
    }
}

#[test]
fn robust_and_pp_mutexes_wake_all_contended_waiters() {
    // Clauses: s22_4_c_0, s22_4_c_2, s22_4_c_3.
    const CEILING_MASK: u32 = !((1u32 << ps::CEILING_SHIFT) - 1);
    for kind in [ps::MUTEX_NORMAL | ps::KIND_ROBUST, ps::MUTEX_NORMAL | ps::KIND_PP] {
        let is_robust = kind & ps::KIND_ROBUST != 0;
        // Deterministic 3-thread contention: holder holds while two waiters park in the kernel;
        // holder unlocks once, waking one waiter, which must preserve the waiters state so its
        // unlock wakes the remaining waiter.
        for round in 0..5 {
            let m = Obj::new(10);
            m.mutex().init(kind, if is_robust { 0 } else { 1 });
            m.mutex().lock(&T, LockWait::Block).unwrap();

            let entered = Arc::new(AtomicU32::new(0));
            let acquired = Arc::new(AtomicU32::new(0));
            let (tx, rx) = std::sync::mpsc::channel();
            let hs: Vec<_> = (0..2)
                .map(|_| {
                    let (m, entered, acquired, tx) = (Arc::clone(&m), Arc::clone(&entered), Arc::clone(&acquired), tx.clone());
                    std::thread::spawn(move || {
                        entered.fetch_add(1, SeqCst);
                        m.mutex().lock(&T, LockWait::Block).unwrap();
                        acquired.fetch_add(1, SeqCst);
                        m.mutex().unlock(&T).unwrap();
                        let _ = tx.send(());
                    })
                })
                .collect();

            let deadline = Instant::now() + Duration::from_secs(3);
            while entered.load(SeqCst) < 2 {
                assert!(Instant::now() < deadline, "kind {kind:#x} round {round}: waiters did not start");
                std::thread::yield_now();
            }
            while {
                let v = m.w[0].load(SeqCst);
                if is_robust { v & niji_kernel::uapi::FUTEX_WAITERS == 0 } else { v & !CEILING_MASK != 2 }
            } {
                assert!(Instant::now() < deadline, "kind {kind:#x} round {round}: waiter bit not set");
                std::thread::yield_now();
            }
            // Give the second waiter time to enter futex_wait so both are parked before unlock.
            std::thread::sleep(Duration::from_millis(20));

            m.mutex().unlock(&T).unwrap();
            for i in 0..2 {
                assert!(
                    rx.recv_timeout(Duration::from_secs(3)).is_ok(),
                    "kind {kind:#x} round {round}: waiter {i} stranded (lost-wakeup deadlock)"
                );
            }
            for h in hs {
                h.join().unwrap();
            }
            assert_eq!(acquired.load(SeqCst), 2, "kind {kind:#x} round {round}: both waiters acquired");
            assert_eq!(m.mutex().destroy(), Ok(()), "kind {kind:#x} round {round}: unlocked");
        }

        // 4-thread contention stress with a watchdog so any lost wakeup fails fast.
        let m = Obj::new(10);
        m.mutex().init(kind, if is_robust { 0 } else { 1 });
        let counter = Arc::new(AtomicU32::new(0));
        let inside = Arc::new(AtomicU32::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let (m, counter, inside, tx) = (Arc::clone(&m), Arc::clone(&counter), Arc::clone(&inside), tx.clone());
                std::thread::spawn(move || {
                    for _ in 0..400 {
                        m.mutex().lock(&T, LockWait::Block).unwrap();
                        assert_eq!(inside.fetch_add(1, SeqCst), 0, "kind {kind:#x}: mutual exclusion broken");
                        counter.fetch_add(1, SeqCst);
                        inside.fetch_sub(1, SeqCst);
                        m.mutex().unlock(&T).unwrap();
                    }
                    let _ = tx.send(());
                })
            })
            .collect();
        for i in 0..4 {
            assert!(
                rx.recv_timeout(Duration::from_secs(5)).is_ok(),
                "kind {kind:#x}: stress worker {i} deadlocked"
            );
        }
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(counter.load(SeqCst), 1600, "kind {kind:#x}: all acquisitions completed");
        assert_eq!(m.mutex().destroy(), Ok(()));
    }
}

#[test]
fn set_prioceiling_preserves_waiter_state_under_contention() {
    // Clauses: s22_4_c_2.
    const CEILING_MASK: u32 = !((1u32 << ps::CEILING_SHIFT) - 1);
    let m = Obj::new(10);
    m.mutex().init(ps::MUTEX_NORMAL | ps::KIND_PP, 1);

    // Deterministic check: a waiter parks (state == 2) while the holder updates the ceiling.
    m.mutex().lock(&T, LockWait::Block).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let m2 = Arc::clone(&m);
    let h = std::thread::spawn(move || {
        m2.mutex().lock(&T, LockWait::Block).unwrap();
        m2.mutex().unlock(&T).unwrap();
        let _ = tx.send(());
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while m.w[0].load(SeqCst) & !CEILING_MASK != 2 {
        assert!(Instant::now() < deadline, "waiter did not mark state == 2");
        std::thread::yield_now();
    }
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(m.mutex().set_prioceiling(&T, 7), Ok(1));
    assert_eq!(m.w[0].load(SeqCst) & !CEILING_MASK, 2, "set_prioceiling must preserve waiter state 2");
    assert_eq!(m.mutex().prioceiling(), Ok(7));
    m.mutex().unlock(&T).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "waiter stranded after set_prioceiling");
    h.join().unwrap();

    // Tight concurrent race: holder runs set_prioceiling while a waiter transitions state 1 -> 2.
    let round = Arc::new(AtomicU32::new(0));
    let done = Arc::new(AtomicU32::new(0));
    let (m_w, r_w, d_w) = (Arc::clone(&m), Arc::clone(&round), Arc::clone(&done));
    let rounds = 10_000u32;
    let waiter = std::thread::spawn(move || {
        for r in 1..=rounds {
            while r_w.load(SeqCst) < r {
                core::hint::spin_loop();
            }
            m_w.mutex().lock(&T, LockWait::Block).unwrap();
            m_w.mutex().unlock(&T).unwrap();
            d_w.store(r, SeqCst);
        }
    });
    let mut expected_ceil = 7u32;
    for r in 1..=rounds {
        m.mutex().lock(&T, LockWait::Block).unwrap();
        round.store(r, SeqCst);
        for k in 0..8u32 {
            let next_ceil = ((r + k) % 50) + 1;
            assert_eq!(m.mutex().set_prioceiling(&T, next_ceil), Ok(expected_ceil));
            expected_ceil = next_ceil;
        }
        m.mutex().unlock(&T).unwrap();
        let w_deadline = Instant::now() + Duration::from_secs(3);
        while done.load(SeqCst) < r {
            assert!(Instant::now() < w_deadline, "round {r}: waiter stranded (set_prioceiling clobbered state == 2)");
            std::thread::yield_now();
        }
    }
    waiter.join().unwrap();
    assert_eq!(m.mutex().prioceiling(), Ok(expected_ceil));
    assert_eq!(m.mutex().destroy(), Ok(()));

    // Unheld set_prioceiling racing with 2 contending lock/unlock threads.
    let m = Obj::new(10);
    m.mutex().init(ps::MUTEX_NORMAL | ps::KIND_PP, 1);
    let (tx, rx) = std::sync::mpsc::channel();
    let hs: Vec<_> = (0..3)
        .map(|i| {
            let (m, tx) = (Arc::clone(&m), tx.clone());
            std::thread::spawn(move || {
                for k in 1..=300u32 {
                    if i == 0 {
                        let _ = m.mutex().set_prioceiling(&T, (k % 20) + 1).unwrap();
                    } else {
                        m.mutex().lock(&T, LockWait::Block).unwrap();
                        m.mutex().unlock(&T).unwrap();
                    }
                }
                let _ = tx.send(());
            })
        })
        .collect();
    for i in 0..3 {
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "unheld set_prioceiling worker {i} deadlocked");
    }
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(m.mutex().destroy(), Ok(()));
}

/// Custom context for deterministic rwlock interleaving: pauses on the first `wait` until
/// released, then either returns a fixed result or delegates to the kernel futex wait.
struct SyncHookCtx {
    at_wait: Arc<AtomicU32>,
    proceed: Arc<AtomicU32>,
    fixed: Option<KResult<()>>,
}

impl Ctx for SyncHookCtx {
    type S = CSys;
    fn sys(&self) -> &CSys {
        &CSys
    }
    fn tid(&self) -> u32 {
        CSys.gettid() as u32
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
    fn wait(&self, word: &AtomicU32, expected: u32, scope: Scope, deadline: Option<(Clock, &Timespec)>, _: bool) -> KResult<()> {
        if self.at_wait.fetch_add(1, SeqCst) == 0 {
            let limit = Instant::now() + Duration::from_secs(3);
            while self.proceed.load(SeqCst) == 0 {
                assert!(Instant::now() < limit, "hook ctx timed out waiting to proceed");
                std::thread::yield_now();
            }
            if let Some(r) = self.fixed {
                return r;
            }
        }
        niji_rt::futex::wait_until(&CSys, word, expected, scope, deadline)
    }
}

#[test]
fn rwlock_prefer_writer_timed_timeout_does_not_strand_readers() {
    // Clauses: s22_5_c_2 (D-22.4).
    // Deterministic interleaving: writer times out while the lock is free, after an incoming
    // reader observed the waiting writer and right before the reader enters futex_wait.
    let l = Obj::new(14);
    RwLock::new(&l.w).init(ps::RW_PREFER_WRITER_NONRECURSIVE, false);
    RwLock::new(&l.w).read(&T, LockWait::Block).unwrap();

    let w_at_wait = Arc::new(AtomicU32::new(0));
    let w_proceed = Arc::new(AtomicU32::new(0));
    let w_ctx = SyncHookCtx { at_wait: Arc::clone(&w_at_wait), proceed: Arc::clone(&w_proceed), fixed: Some(Err(Errno::ETIMEDOUT)) };
    let l_w = Arc::clone(&l);
    let writer = std::thread::spawn(move || RwLock::new(&l_w.w).write(&w_ctx, LockWait::Block));

    let deadline = Instant::now() + Duration::from_secs(3);
    while w_at_wait.load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "writer did not reach wait");
        std::thread::yield_now();
    }
    // Release the read lock: lock is now free while the waiting writer is still counted.
    RwLock::new(&l.w).unlock(&T).unwrap();

    let r_at_wait = Arc::new(AtomicU32::new(0));
    let r_proceed = Arc::new(AtomicU32::new(0));
    let r_ctx = SyncHookCtx { at_wait: Arc::clone(&r_at_wait), proceed: Arc::clone(&r_proceed), fixed: None };
    let (r_tx, r_rx) = std::sync::mpsc::channel();
    let l_r = Arc::clone(&l);
    let reader = std::thread::spawn(move || {
        RwLock::new(&l_r.w).read(&r_ctx, LockWait::Block).unwrap();
        RwLock::new(&l_r.w).unlock(&T).unwrap();
        let _ = r_tx.send(());
    });

    while r_at_wait.load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "reader did not block behind waiting writer");
        std::thread::yield_now();
    }
    // Let the timed writer finish timing out and waking before the reader enters futex_wait.
    w_proceed.store(1, SeqCst);
    assert_eq!(writer.join().unwrap(), Err(Errno::ETIMEDOUT));

    // Release the reader into futex_wait: it must observe the change (EAGAIN) and acquire.
    r_proceed.store(1, SeqCst);
    assert!(
        r_rx.recv_timeout(Duration::from_secs(3)).is_ok(),
        "reader stranded forever after timed writer timed out on writer-preferring rwlock"
    );
    reader.join().unwrap();
    assert_eq!(RwLock::new(&l.w).destroy(), Ok(()));

    // Real-kernel timed writer while another reader holds the lock: once the writer times out,
    // an incoming reader already parked behind it must wake and acquire the shared read lock.
    let l = Obj::new(14);
    RwLock::new(&l.w).init(ps::RW_PREFER_WRITER_NONRECURSIVE, false);
    RwLock::new(&l.w).read(&T, LockWait::Block).unwrap();
    let (w_tx, w_rx) = std::sync::mpsc::channel();
    let l_w = Arc::clone(&l);
    let writer = std::thread::spawn(move || {
        let at = after(Clock::Monotonic, Duration::from_millis(100));
        let r = RwLock::new(&l_w.w).write(&T, LockWait::Until(Clock::Monotonic, &at));
        let _ = w_tx.send(r);
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while l.w[1].load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "timed writer did not register");
        std::thread::yield_now();
    }
    let (r_tx, r_rx) = std::sync::mpsc::channel();
    let l_r = Arc::clone(&l);
    let reader = std::thread::spawn(move || {
        RwLock::new(&l_r.w).read(&T, LockWait::Block).unwrap();
        RwLock::new(&l_r.w).unlock(&T).unwrap();
        let _ = r_tx.send(());
    });
    assert_eq!(w_rx.recv_timeout(Duration::from_secs(3)), Ok(Err(Errno::ETIMEDOUT)));
    // Main still holds the read lock: the incoming reader must still wake and acquire.
    assert!(
        r_rx.recv_timeout(Duration::from_secs(3)).is_ok(),
        "incoming reader stayed blocked after timed writer timed out while another reader held lock"
    );
    RwLock::new(&l.w).unlock(&T).unwrap();
    writer.join().unwrap();
    reader.join().unwrap();
    assert_eq!(RwLock::new(&l.w).destroy(), Ok(()));

    // Multi-threaded stress with timed writers and readers racing on RW_PREFER_WRITER_NONRECURSIVE.
    let l = Obj::new(14);
    RwLock::new(&l.w).init(ps::RW_PREFER_WRITER_NONRECURSIVE, false);
    let stop = Arc::new(AtomicU32::new(0));
    let (tx, rx) = std::sync::mpsc::channel();
    let writers: Vec<_> = (0..2)
        .map(|_| {
            let (l, tx) = (Arc::clone(&l), tx.clone());
            std::thread::spawn(move || {
                for _ in 0..80 {
                    let at = after(Clock::Monotonic, Duration::from_millis(1));
                    match RwLock::new(&l.w).write(&T, LockWait::Until(Clock::Monotonic, &at)) {
                        Ok(()) => RwLock::new(&l.w).unlock(&T).unwrap(),
                        Err(Errno::ETIMEDOUT) => {}
                        Err(e) => assert_eq!(Ok(()), Err(e), "unexpected timed write error"),
                    }
                }
                let _ = tx.send(());
            })
        })
        .collect();
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let (l, stop, tx) = (Arc::clone(&l), Arc::clone(&stop), tx.clone());
            std::thread::spawn(move || {
                while stop.load(SeqCst) == 0 {
                    RwLock::new(&l.w).read(&T, LockWait::Block).unwrap();
                    std::thread::yield_now();
                    RwLock::new(&l.w).unlock(&T).unwrap();
                }
                let _ = tx.send(());
            })
        })
        .collect();
    for i in 0..2 {
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "timed writer {i} deadlocked");
    }
    stop.store(1, SeqCst);
    for i in 0..4 {
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "reader {i} deadlocked after timed writers finished");
    }
    for h in writers.into_iter().chain(readers) {
        h.join().unwrap();
    }
    assert_eq!(RwLock::new(&l.w).destroy(), Ok(()));
}

/// Custom context whose `tid()` triggers a signal or broadcast on `cond` once, hitting the
/// exact window between `C_WAITERS += 1` and `m.unlock` returning `EPERM`.
struct CondSignalOnTidCtx {
    cond: Arc<Obj>,
    broadcast: bool,
    fired: AtomicU32,
}

impl Ctx for CondSignalOnTidCtx {
    type S = CSys;
    fn sys(&self) -> &CSys {
        &CSys
    }
    fn tid(&self) -> u32 {
        if self.fired.swap(1, SeqCst) == 0 {
            if self.broadcast {
                Cond::new(&self.cond.w).broadcast(&T);
            } else {
                Cond::new(&self.cond.w).signal(&T);
            }
        }
        CSys.gettid() as u32
    }
    fn fast_tid(&self) -> Option<u32> {
        None
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
}

/// Custom context that simulates a pending wakeup while `C_SEQ` is unchanged and returns a
/// wait error, exercising `C_WAKEUPS` clamping on the `futex::woken` error branch.
struct CondErrorWithPendingCtx {
    cond: Arc<Obj>,
    err: Errno,
}

impl Ctx for CondErrorWithPendingCtx {
    type S = CSys;
    fn sys(&self) -> &CSys {
        &CSys
    }
    fn tid(&self) -> u32 {
        CSys.gettid() as u32
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
    fn wait(&self, _: &AtomicU32, _: u32, _: Scope, _: Option<(Clock, &Timespec)>, _: bool) -> KResult<()> {
        self.cond.w[3].store(1, SeqCst);
        Err(self.err)
    }
}

#[test]
fn cond_eperm_rollback_and_error_wait_clamp_wakeups() {
    // Clauses: s22_5_c_1, s22_5_c_1_1.
    // 1. Concurrent signal or broadcast while `m.unlock` fails with EPERM must not leave
    // `C_WAKEUPS > C_WAITERS` and deadlock subsequent single waiters.
    for broadcast in [false, true] {
        let c = Obj::new(12);
        Cond::new(&c.w).init(0);
        let em = Obj::new(10);
        em.mutex().init(ps::MUTEX_ERRORCHECK, 0);

        let ctx = CondSignalOnTidCtx { cond: Arc::clone(&c), broadcast, fired: AtomicU32::new(0) };
        assert_eq!(Cond::new(&c.w).wait(&ctx, &em.mutex(), None), Err(Errno::EPERM));
        assert_eq!(ctx.fired.load(SeqCst), 1, "broadcast={broadcast}: hook did not fire");
        assert_eq!(c.w[2].load(SeqCst), 0, "broadcast={broadcast}: C_WAITERS must return to 0");
        assert_eq!(c.w[3].load(SeqCst), 0, "broadcast={broadcast}: C_WAKEUPS must be clamped to 0");

        // A subsequent single waiter must wake on a single signal (not deadlock).
        let m = Obj::new(10);
        m.mutex().init(ps::MUTEX_NORMAL, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let (c2, m2) = (Arc::clone(&c), Arc::clone(&m));
        let waiter = std::thread::spawn(move || {
            m2.mutex().lock(&T, LockWait::Block).unwrap();
            Cond::new(&c2.w).wait(&T, &m2.mutex(), None).unwrap();
            m2.mutex().unlock(&T).unwrap();
            let _ = tx.send(());
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        while c.w[2].load(SeqCst) == 0 {
            assert!(Instant::now() < deadline, "broadcast={broadcast}: waiter did not block");
            std::thread::yield_now();
        }
        m.mutex().lock(&T, LockWait::Block).unwrap();
        Cond::new(&c.w).signal(&T);
        m.mutex().unlock(&T).unwrap();
        assert!(
            rx.recv_timeout(Duration::from_secs(3)).is_ok(),
            "broadcast={broadcast}: subsequent single waiter deadlocked due to unclamped C_WAKEUPS"
        );
        waiter.join().unwrap();
        assert_eq!(Cond::new(&c.w).destroy(&T), Ok(()));
    }

    // 2. Error exit from wait (`ETIMEDOUT`) must also clamp `C_WAKEUPS <= C_WAITERS`.
    let c = Obj::new(12);
    Cond::new(&c.w).init(0);
    let m = Obj::new(10);
    m.mutex().init(ps::MUTEX_NORMAL, 0);
    let err_ctx = CondErrorWithPendingCtx { cond: Arc::clone(&c), err: Errno::ETIMEDOUT };
    m.mutex().lock(&T, LockWait::Block).unwrap();
    assert_eq!(Cond::new(&c.w).wait(&err_ctx, &m.mutex(), None), Err(Errno::ETIMEDOUT));
    m.mutex().unlock(&T).unwrap();
    assert_eq!(c.w[2].load(SeqCst), 0, "C_WAITERS must be 0 after error exit");
    assert_eq!(c.w[3].load(SeqCst), 0, "C_WAKEUPS must be clamped on error exit");

    let (tx, rx) = std::sync::mpsc::channel();
    let (c2, m2) = (Arc::clone(&c), Arc::clone(&m));
    let waiter = std::thread::spawn(move || {
        m2.mutex().lock(&T, LockWait::Block).unwrap();
        Cond::new(&c2.w).wait(&T, &m2.mutex(), None).unwrap();
        m2.mutex().unlock(&T).unwrap();
        let _ = tx.send(());
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while c.w[2].load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "post-error waiter did not block");
        std::thread::yield_now();
    }
    m.mutex().lock(&T, LockWait::Block).unwrap();
    Cond::new(&c.w).signal(&T);
    m.mutex().unlock(&T).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "post-error waiter deadlocked");
    waiter.join().unwrap();
    assert_eq!(Cond::new(&c.w).destroy(&T), Ok(()));
}

#[test]
fn cond_destroy_reports_ebusy_and_drains_woken_waiters_and_signallers() {
    // Clauses: s22_5_c_1.
    // 1. EBUSY with 2 un-signalled waiters, and still EBUSY after waking only 1 with signal.
    let c = Obj::new(12);
    let m = Obj::new(10);
    Cond::new(&c.w).init(0);
    m.mutex().init(ps::MUTEX_NORMAL, 0);
    let hs: Vec<_> = (0..2)
        .map(|_| {
            let (c, m) = (Arc::clone(&c), Arc::clone(&m));
            std::thread::spawn(move || {
                m.mutex().lock(&T, LockWait::Block).unwrap();
                Cond::new(&c.w).wait(&T, &m.mutex(), None).unwrap();
                m.mutex().unlock(&T).unwrap();
            })
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(3);
    while c.w[2].load(SeqCst) < 2 {
        assert!(Instant::now() < deadline, "waiters did not block");
        std::thread::yield_now();
    }
    assert_eq!(Cond::new(&c.w).destroy(&T), Err(Errno::EBUSY), "2 un-signalled waiters");
    m.mutex().lock(&T, LockWait::Block).unwrap();
    Cond::new(&c.w).signal(&T);
    m.mutex().unlock(&T).unwrap();
    assert_eq!(Cond::new(&c.w).destroy(&T), Err(Errno::EBUSY), "1 un-signalled waiter remains");
    m.mutex().lock(&T, LockWait::Block).unwrap();
    Cond::new(&c.w).broadcast(&T);
    m.mutex().unlock(&T).unwrap();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(Cond::new(&c.w).destroy(&T), Ok(()));

    /// Context that checks `destroyed == 0` only when waiting on a word belonging to `cond`
    /// (not when re-acquiring the caller's mutex after leaving `cond`) and delays briefly right
    /// after returning from `C_SEQ` wait to expose missing `Cond::destroy` draining.
    struct CondSpyCtx {
        cond: Arc<Obj>,
        destroyed: Arc<AtomicU32>,
        delay: Duration,
    }

    impl Ctx for CondSpyCtx {
        type S = CSys;
        fn sys(&self) -> &CSys {
            &CSys
        }
        fn tid(&self) -> u32 {
            CSys.gettid() as u32
        }
        fn robust(&self) -> Option<&[AtomicUsize; 3]> {
            None
        }
        fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
            None
        }
        fn wait(&self, word: &AtomicU32, expected: u32, scope: Scope, deadline: Option<(Clock, &Timespec)>, _: bool) -> KResult<()> {
            let on_cond = self.cond.w.iter().any(|w| core::ptr::eq(word, w));
            if on_cond {
                assert_eq!(self.destroyed.load(SeqCst), 0, "waiter touched condvar after destroy");
            }
            let r = niji_rt::futex::wait_until(&CSys, word, expected, scope, deadline);
            if on_cond {
                std::thread::sleep(self.delay);
                assert_eq!(self.destroyed.load(SeqCst), 0, "condvar destroyed while waiter was still inside Cond::wait");
            }
            r
        }
    }

    // 2. Destroy-after-broadcast while holding the mutex and while waking waiters are delayed
    // inside `Cond::wait`: destroy must wait for all waiters to leave `Cond`, must not deadlock
    // on `m`, and no waiter may touch `Cond` after destroy + zero-poisoning.
    for iter in 0..10 {
        let c = Obj::new(12);
        let m = Obj::new(10);
        Cond::new(&c.w).init(0);
        m.mutex().init(ps::MUTEX_NORMAL, 0);
        let destroyed = Arc::new(AtomicU32::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let (c, m, destroyed, tx) = (Arc::clone(&c), Arc::clone(&m), Arc::clone(&destroyed), tx.clone());
                std::thread::spawn(move || {
                    let ctx = CondSpyCtx { cond: Arc::clone(&c), destroyed: Arc::clone(&destroyed), delay: Duration::from_millis(2) };
                    m.mutex().lock(&T, LockWait::Block).unwrap();
                    Cond::new(&c.w).wait(&ctx, &m.mutex(), None).unwrap();
                    m.mutex().unlock(&T).unwrap();
                    let _ = tx.send(());
                })
            })
            .collect();
        let deadline = Instant::now() + Duration::from_secs(3);
        while c.w[2].load(SeqCst) < 4 {
            assert!(Instant::now() < deadline, "iter {iter}: waiters did not block");
            std::thread::yield_now();
        }
        m.mutex().lock(&T, LockWait::Block).unwrap();
        Cond::new(&c.w).broadcast(&T);
        // Must drain `C_REFS` before returning, without deadlocking on `m`.
        assert_eq!(Cond::new(&c.w).destroy(&T), Ok(()), "iter {iter}: destroy after broadcast");
        assert_eq!(c.w[5].load(SeqCst), 0, "iter {iter}: C_REFS must be 0 when destroy returns");
        destroyed.store(1, SeqCst);
        for w in &c.w {
            w.store(0, SeqCst);
        }
        m.mutex().unlock(&T).unwrap();
        for i in 0..4 {
            assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "iter {iter} waiter {i} deadlocked");
        }
        for h in hs {
            h.join().unwrap();
        }
    }

    // 3. `Cond::destroy` waits for active callers (`C_REFS`) and spins while only `COND_DRAIN`
    // remains set (final wake-all before `store(0)`).
    let c = Obj::new(12);
    Cond::new(&c.w).init(0);
    c.w[5].store(1, SeqCst);
    let (tx, rx) = std::sync::mpsc::channel();
    let c2 = Arc::clone(&c);
    let destroyer = std::thread::spawn(move || {
        let _ = tx.send(Cond::new(&c2.w).destroy(&T));
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while c.w[5].load(SeqCst) != (1 | (1 << 31)) {
        assert!(Instant::now() < deadline, "destroy did not set COND_DRAIN");
        std::thread::yield_now();
    }
    assert!(rx.try_recv().is_err(), "destroy returned while active caller remained");
    c.w[5].store(1 << 31, SeqCst);
    let _ = niji_rt::futex::wake_all(&CSys, &c.w[5], Scope::Private);
    std::thread::sleep(Duration::from_millis(5));
    assert!(rx.try_recv().is_err(), "destroy returned while COND_DRAIN sentinel was still set");
    c.w[5].store(0, SeqCst);
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(Ok(())));
    destroyer.join().unwrap();

    // 4. Waiter destroys immediately after waking from an unlocked signal/broadcast.
    for all in [false, true] {
        for round in 0..80u32 {
            let c = Obj::new(12);
            let m = Obj::new(10);
            Cond::new(&c.w).init(0);
            m.mutex().init(ps::MUTEX_NORMAL, 0);
            let ready = Arc::new(AtomicU32::new(0));
            let (tx, rx) = std::sync::mpsc::channel();
            let (c2, m2, r2) = (Arc::clone(&c), Arc::clone(&m), Arc::clone(&ready));
            let waiter = std::thread::spawn(move || {
                m2.mutex().lock(&T, LockWait::Block).unwrap();
                r2.store(1, SeqCst);
                Cond::new(&c2.w).wait(&T, &m2.mutex(), None).unwrap();
                m2.mutex().unlock(&T).unwrap();
                assert_eq!(Cond::new(&c2.w).destroy(&T), Ok(()));
                for w in &c2.w {
                    w.store(0, SeqCst);
                }
                let _ = tx.send(());
            });
            let deadline = Instant::now() + Duration::from_secs(3);
            while ready.load(SeqCst) == 0 {
                assert!(Instant::now() < deadline, "all={all} round={round}: waiter not ready");
                std::thread::yield_now();
            }
            m.mutex().lock(&T, LockWait::Block).unwrap();
            m.mutex().unlock(&T).unwrap();
            if all {
                Cond::new(&c.w).broadcast(&T);
            } else {
                Cond::new(&c.w).signal(&T);
            }
            assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "all={all} round={round}: waiter deadlocked");
            waiter.join().unwrap();
        }
    }
}

#[test]
fn sem_post_and_wait_never_lose_wakeups_under_contention() {
    // Clauses: s22_7_c_1, s22_7_c_2, s22_7_c_3.
    // 1. Tight 2-thread ping-pong on two zero-initialized semaphores (Dekker post/wait edge).
    let a = Obj::new(8);
    let b = Obj::new(8);
    Sem::new(&a.w).init(0, false).unwrap();
    Sem::new(&b.w).init(0, false).unwrap();
    let rounds = 4000u32;
    let (tx, rx) = std::sync::mpsc::channel();
    let (a2, b2) = (Arc::clone(&a), Arc::clone(&b));
    let pong = std::thread::spawn(move || {
        for _ in 0..rounds {
            Sem::new(&a2.w).wait(&T, LockWait::Block).unwrap();
            Sem::new(&b2.w).post(&CSys).unwrap();
        }
        let _ = tx.send(());
    });
    for _ in 0..rounds {
        Sem::new(&a.w).post(&CSys).unwrap();
        Sem::new(&b.w).wait(&T, LockWait::Block).unwrap();
    }
    assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "ping-pong semaphore deadlocked");
    pong.join().unwrap();
    assert_eq!(Sem::new(&a.w).value(), 0);
    assert_eq!(Sem::new(&b.w).value(), 0);

    // 2. Multi-producer / multi-consumer stress with watchdog.
    let s = Obj::new(8);
    Sem::new(&s.w).init(0, false).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let consumers: Vec<_> = (0..4)
        .map(|_| {
            let (s, tx) = (Arc::clone(&s), tx.clone());
            std::thread::spawn(move || {
                for _ in 0..2000 {
                    Sem::new(&s.w).wait(&T, LockWait::Block).unwrap();
                }
                let _ = tx.send(());
            })
        })
        .collect();
    let producers: Vec<_> = (0..4)
        .map(|_| {
            let s = Arc::clone(&s);
            std::thread::spawn(move || {
                for _ in 0..2000 {
                    Sem::new(&s.w).post(&CSys).unwrap();
                }
            })
        })
        .collect();
    for p in producers {
        p.join().unwrap();
    }
    for i in 0..4 {
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "consumer {i} deadlocked on sem_wait");
    }
    for h in consumers {
        h.join().unwrap();
    }
    assert_eq!(Sem::new(&s.w).value(), 0);
}

/// Custom context for `Barrier::wait` that pauses a waking waiter until `destroy` has armed
/// `OUT_WAITERS`, then records `B_OUT` at the instant `c.sys()` is fetched for `futex::wake_all`.
struct BarrierWakeOrderCtx {
    b: Arc<Obj>,
    proceed: Arc<AtomicU32>,
    woke_from_round: Arc<AtomicU32>,
    out_at_wake: Arc<AtomicU32>,
}

impl Ctx for BarrierWakeOrderCtx {
    type S = CSys;
    fn sys(&self) -> &CSys {
        if self.woke_from_round.load(SeqCst) != 0 {
            self.out_at_wake.store(self.b.w[4].load(SeqCst), SeqCst);
        }
        &CSys
    }
    fn tid(&self) -> u32 {
        CSys.gettid() as u32
    }
    fn robust(&self) -> Option<&[AtomicUsize; 3]> {
        None
    }
    fn links(&self, _: usize) -> Option<&[AtomicUsize]> {
        None
    }
    fn wait(&self, word: &AtomicU32, expected: u32, scope: Scope, deadline: Option<(Clock, &Timespec)>, _: bool) -> KResult<()> {
        let r = niji_rt::futex::wait_until(&CSys, word, expected, scope, deadline);
        self.woke_from_round.store(1, SeqCst);
        let limit = Instant::now() + Duration::from_secs(3);
        while self.proceed.load(SeqCst) == 0 {
            assert!(Instant::now() < limit, "BarrierWakeOrderCtx timed out waiting to proceed");
            std::thread::yield_now();
        }
        r
    }
}

#[test]
fn barrier_init_bounds_and_wake_all_keeps_b_out_nonzero() {
    // Clauses: s22_5_c_4 (no spec clause for internal B_OUT wake ordering).
    // 1. `Barrier::init` must reject 0 and any count reaching `OUT_WAITERS` (`0x8000_0000`).
    let b = Obj::new(8);
    assert_eq!(Barrier::new(&b.w).init(0, false), Err(Errno::EINVAL));
    assert_eq!(Barrier::new(&b.w).init(0x8000_0000, false), Err(Errno::EINVAL));
    assert_eq!(Barrier::new(&b.w).init(u32::MAX, false), Err(Errno::EINVAL));
    assert_eq!(Barrier::new(&b.w).init(0x7fff_ffff, false), Ok(()));

    // 2. Last thread leaving a wave must keep `B_OUT` nonzero (`OUT_WAITERS`) across `wake_all`.
    Barrier::new(&b.w).init(2, false).unwrap();
    let proceed = Arc::new(AtomicU32::new(0));
    let woke_from_round = Arc::new(AtomicU32::new(0));
    let out_at_wake = Arc::new(AtomicU32::new(u32::MAX));
    let ctx = BarrierWakeOrderCtx {
        b: Arc::clone(&b),
        proceed: Arc::clone(&proceed),
        woke_from_round: Arc::clone(&woke_from_round),
        out_at_wake: Arc::clone(&out_at_wake),
    };
    let b_w = Arc::clone(&b);
    let waiter = std::thread::spawn(move || Barrier::new(&b_w.w).wait(&ctx));
    let deadline = Instant::now() + Duration::from_secs(3);
    while b.w[1].load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "barrier waiter did not arrive");
        std::thread::yield_now();
    }
    assert_eq!(Barrier::new(&b.w).wait(&T), 0, "trigger exits first while waiter is paused");
    while woke_from_round.load(SeqCst) == 0 {
        assert!(Instant::now() < deadline, "waiter did not wake from B_ROUND");
        std::thread::yield_now();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let b_d = Arc::clone(&b);
    let destroyer = std::thread::spawn(move || {
        let _ = tx.send(Barrier::new(&b_d.w).destroy(&T));
    });
    while b.w[4].load(SeqCst) != (1 | (1 << 31)) {
        assert!(Instant::now() < deadline, "destroyer did not set OUT_WAITERS on B_OUT");
        std::thread::yield_now();
    }
    proceed.store(1, SeqCst);
    assert_eq!(waiter.join().unwrap(), ps::BARRIER_SERIAL);
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(Ok(())));
    destroyer.join().unwrap();
    assert_eq!(
        out_at_wake.load(SeqCst),
        1 << 31,
        "B_OUT must remain OUT_WAITERS across futex::wake_all so destroy cannot race free"
    );
    assert_eq!(b.w[4].load(SeqCst), 0);

    // 3. `Barrier::drain` spins rather than sleeping when only `OUT_WAITERS` remains set.
    Barrier::new(&b.w).init(2, false).unwrap();
    b.w[4].store(1 << 31, SeqCst);
    let (tx, rx) = std::sync::mpsc::channel();
    let b_d = Arc::clone(&b);
    let destroyer = std::thread::spawn(move || {
        let _ = tx.send(Barrier::new(&b_d.w).destroy(&T));
    });
    std::thread::sleep(Duration::from_millis(10));
    assert!(rx.try_recv().is_err(), "destroy returned while OUT_WAITERS sentinel was set");
    b.w[4].store(0, SeqCst);
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(Ok(())));
    destroyer.join().unwrap();
}
