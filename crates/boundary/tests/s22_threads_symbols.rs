// Specified from spec §22 (phase 6; `pthread_sigmask` in phase 5); the libthread_db entries (td_*) are phase 14.
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Translation-layer tests for the exported symbols of spec §22 (239 entries).
//! Test names keep the exported C name verbatim (`sym_<name>`) for traceability.
//!
//! Thread creation, cancellation and everything that needs a thread descriptor are exports of
//! the products only (this host-started process keeps the host's threads): those symbols are
//! checked through the C conformance programs that call them, statically linked against
//! `libc.a`, and through their versioned entry in `libc.so.6`. The objects and attributes, which
//! touch only caller memory, are also called in process.
#![allow(non_snake_case)]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, missing_docs)]
#![allow(unused_imports)]

use niji_boundary::errno;
use std::sync::atomic::{AtomicUsize, Ordering};
use niji_boundary::posix::s20_signals as sig;

use niji_abi::layout::{
    cnd_t, cpu_set_t, mtx_t, pthread_attr_t, pthread_barrier_t, pthread_barrierattr_t, pthread_cond_t, pthread_condattr_t, pthread_mutex_t,
    pthread_mutexattr_t, pthread_rwlock_t, pthread_rwlockattr_t, pthread_spinlock_t, pthread_t, sem_t, sigset_t, struct_sched_param, thrd_t,
};
use niji_boundary::posix::s22_threads as t;

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
mod products;
use products::{archived, compat_only, conformance, exported, loader_owned};

const EINVAL: i32 = 22;
const EBUSY: i32 = 16;
const EAGAIN: i32 = 11;
const ENOTSUP: i32 = 95;

// In-process translation checks for the functions that touch only caller memory: the objects
// and attributes need no thread descriptor, so they run in this (host-started) process.

fn attr() -> pthread_attr_t {
    let mut a = pthread_attr_t { __size: [0; 56] };
    assert_eq!(t::pthread_attr_init(&mut a), 0);
    a
}

fn attr_roundtrip() {
    let mut a = attr();
    let mut v = -1;
    assert_eq!(t::pthread_attr_getdetachstate(&a, Some(&mut v)), 0);
    assert_eq!(v, 0, "PTHREAD_CREATE_JOINABLE");
    assert_eq!(t::pthread_attr_setdetachstate(&mut a, 1), 0);
    t::pthread_attr_getdetachstate(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_attr_setdetachstate(&mut a, 7), EINVAL);
    assert_eq!(t::pthread_attr_setstacksize(&mut a, 1 << 20), 0);
    let mut sz = 0;
    t::pthread_attr_getstacksize(&a, Some(&mut sz));
    assert_eq!(sz, 1 << 20);
    assert_eq!(t::pthread_attr_setstacksize(&mut a, 100), EINVAL, "below PTHREAD_STACK_MIN");
    assert_eq!(t::pthread_attr_setguardsize(&mut a, 8192), 0);
    t::pthread_attr_getguardsize(&a, Some(&mut sz));
    assert_eq!(sz, 8192);
    assert_eq!(t::pthread_attr_setschedpolicy(&mut a, 1), 0, "SCHED_FIFO");
    t::pthread_attr_getschedpolicy(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_attr_setschedpolicy(&mut a, 9), EINVAL);
    let p = struct_sched_param { sched_priority: 3 };
    assert_eq!(t::pthread_attr_setschedparam(&mut a, Some(&p)), 0);
    let mut q = struct_sched_param { sched_priority: 0 };
    t::pthread_attr_getschedparam(&a, Some(&mut q));
    assert_eq!(q.sched_priority, 3);
    assert_eq!(t::pthread_attr_setinheritsched(&mut a, 1), 0, "PTHREAD_EXPLICIT_SCHED");
    t::pthread_attr_getinheritsched(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_attr_setinheritsched(&mut a, 5), EINVAL);
    assert_eq!(t::pthread_attr_setscope(&mut a, 0), 0, "PTHREAD_SCOPE_SYSTEM");
    t::pthread_attr_getscope(&a, Some(&mut v));
    assert_eq!(v, 0);
    assert_eq!(t::pthread_attr_setscope(&mut a, 1), ENOTSUP, "PTHREAD_SCOPE_PROCESS");
    let base = core::ptr::without_provenance_mut::<core::ffi::c_void>(0x10_0000);
    assert_eq!(t::pthread_attr_setstack(&mut a, base, 1 << 20), 0);
    let mut addr = core::ptr::null_mut();
    t::pthread_attr_getstack(&a, Some(&mut addr), Some(&mut sz));
    assert_eq!((addr, sz), (base, 1 << 20));
    assert_eq!(t::pthread_attr_setstackaddr(&mut a, base), 0);
    t::pthread_attr_getstackaddr(&a, Some(&mut addr));
    assert_eq!(addr, base, "the stack's top");
    let mut set = cpu_set_t { __bits: [0; 16] };
    set.__bits[0] = 0b101;
    assert_eq!(t::pthread_attr_setaffinity_np(&mut a, core::mem::size_of::<cpu_set_t>(), &set), 0);
    let mut got = cpu_set_t { __bits: [0; 16] };
    assert_eq!(t::pthread_attr_getaffinity_np(&a, core::mem::size_of::<cpu_set_t>(), &mut got), 0);
    assert_eq!(got.__bits, set.__bits);
    let mut m = sigset_t { __val: [0; 16] };
    assert_eq!(t::pthread_attr_getsigmask_np(&a, Some(&mut m)), -1, "PTHREAD_ATTR_NO_SIGMASK_NP");
    m.__val[0] = 1 << 9;
    assert_eq!(t::pthread_attr_setsigmask_np(&mut a, Some(&m)), 0);
    let mut back = sigset_t { __val: [0; 16] };
    assert_eq!(t::pthread_attr_getsigmask_np(&a, Some(&mut back)), 0);
    assert_eq!(back.__val[0] & (1 << 9), 1 << 9, "SIGUSR1");
    assert_eq!(t::pthread_attr_destroy(&mut a), 0);
}

fn mutexattr_roundtrip() {
    let mut a = pthread_mutexattr_t { __size: [0; 4] };
    assert_eq!(t::pthread_mutexattr_init(&mut a), 0);
    let mut v = -1;
    t::pthread_mutexattr_gettype(&a, Some(&mut v));
    assert_eq!(v, 0, "PTHREAD_MUTEX_NORMAL");
    assert_eq!(t::pthread_mutexattr_settype(&mut a, 1), 0, "RECURSIVE");
    t::pthread_mutexattr_getkind_np(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_mutexattr_setkind_np(&mut a, 2), 0, "ERRORCHECK");
    t::pthread_mutexattr_gettype(&a, Some(&mut v));
    assert_eq!(v, 2);
    assert_eq!(t::__pthread_mutexattr_settype(&mut a, 9), EINVAL);
    assert_eq!(t::pthread_mutexattr_setpshared(&mut a, 1), 0);
    t::pthread_mutexattr_getpshared(&a, Some(&mut v));
    assert_eq!(v, 1, "PTHREAD_PROCESS_SHARED");
    assert_eq!(t::pthread_mutexattr_setpshared(&mut a, 4), EINVAL);
    assert_eq!(t::pthread_mutexattr_setprotocol(&mut a, 2), 0, "PTHREAD_PRIO_PROTECT");
    t::pthread_mutexattr_getprotocol(&a, Some(&mut v));
    assert_eq!(v, 2);
    assert_eq!(t::pthread_mutexattr_setprotocol(&mut a, 7), EINVAL);
    // §22.4 Protocols (D-22.33, probed): a ceiling never set reads as the SCHED_FIFO minimum, on
    // the attribute and on a priority-protected mutex made from it; 0 is out of range.
    t::pthread_mutexattr_getprioceiling(&a, Some(&mut v));
    assert_eq!(v, 1, "a fresh attribute's ceiling");
    let mut m = pthread_mutex_t { __size: [0; 40] };
    assert_eq!(t::pthread_mutex_init(&mut m, &a), 0);
    v = -1;
    assert_eq!(t::pthread_mutex_getprioceiling(&m, Some(&mut v)), 0);
    assert_eq!(v, 1, "a priority-protected mutex's ceiling from a fresh attribute");
    assert_eq!(t::pthread_mutex_destroy(&mut m), 0);
    assert_eq!(t::pthread_mutexattr_setprioceiling(&mut a, 0), EINVAL);
    assert_eq!(t::pthread_mutexattr_setprioceiling(&mut a, 10), 0);
    t::pthread_mutexattr_getprioceiling(&a, Some(&mut v));
    assert_eq!(v, 10);
    assert_eq!(t::pthread_mutexattr_setrobust(&mut a, 1), 0, "PTHREAD_MUTEX_ROBUST");
    t::pthread_mutexattr_getrobust_np(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_mutexattr_setrobust_np(&mut a, 0), 0);
    t::pthread_mutexattr_getrobust(&a, Some(&mut v));
    assert_eq!(v, 0);
    assert_eq!(t::pthread_mutexattr_setrobust(&mut a, 3), EINVAL);
    assert_eq!(t::pthread_mutexattr_destroy(&mut a), 0);
    assert_eq!(t::__pthread_mutexattr_init(&mut a), 0);
    assert_eq!(t::__pthread_mutexattr_destroy(&mut a), 0);
}

fn condattr_roundtrip() {
    let mut a = pthread_condattr_t { __size: [0; 4] };
    assert_eq!(t::pthread_condattr_init(&mut a), 0);
    let mut v = -1;
    t::pthread_condattr_getclock(&a, Some(&mut v));
    assert_eq!(v, 0, "CLOCK_REALTIME");
    assert_eq!(t::pthread_condattr_setclock(&mut a, 1), 0, "CLOCK_MONOTONIC");
    t::pthread_condattr_getclock(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_condattr_setclock(&mut a, 2), EINVAL, "a CPU-time clock");
    assert_eq!(t::pthread_condattr_setpshared(&mut a, 1), 0);
    t::pthread_condattr_getpshared(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_condattr_setpshared(&mut a, 3), EINVAL);
    assert_eq!(t::pthread_condattr_destroy(&mut a), 0);
}

fn rwlockattr_roundtrip() {
    let mut a = pthread_rwlockattr_t { __size: [0; 8] };
    assert_eq!(t::pthread_rwlockattr_init(&mut a), 0);
    let mut v = -1;
    t::pthread_rwlockattr_getkind_np(&a, Some(&mut v));
    assert_eq!(v, 0, "PTHREAD_RWLOCK_PREFER_READER_NP");
    assert_eq!(t::pthread_rwlockattr_setkind_np(&mut a, 2), 0, "PREFER_WRITER_NONRECURSIVE");
    t::pthread_rwlockattr_getkind_np(&a, Some(&mut v));
    assert_eq!(v, 2);
    assert_eq!(t::pthread_rwlockattr_setkind_np(&mut a, 9), EINVAL);
    assert_eq!(t::pthread_rwlockattr_setpshared(&mut a, 1), 0);
    t::pthread_rwlockattr_getpshared(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_rwlockattr_setpshared(&mut a, 2), EINVAL);
    assert_eq!(t::pthread_rwlockattr_destroy(&mut a), 0);
}

fn barrierattr_roundtrip() {
    let mut a = pthread_barrierattr_t { __size: [0; 4] };
    assert_eq!(t::pthread_barrierattr_init(&mut a), 0);
    let mut v = -1;
    t::pthread_barrierattr_getpshared(&a, Some(&mut v));
    assert_eq!(v, 0, "PTHREAD_PROCESS_PRIVATE");
    assert_eq!(t::pthread_barrierattr_setpshared(&mut a, 1), 0);
    t::pthread_barrierattr_getpshared(&a, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::pthread_barrierattr_setpshared(&mut a, 2), EINVAL);
    assert_eq!(t::pthread_barrierattr_destroy(&mut a), 0);
}

fn spin_roundtrip() {
    let mut l = pthread_spinlock_t(7);
    assert_eq!(t::pthread_spin_init(&mut l, 0), 0);
    assert_eq!(l.0, 0, "unlocked");
    assert_eq!(t::pthread_spin_lock(&mut l), 0);
    assert_eq!(t::pthread_spin_trylock(&mut l), EBUSY);
    assert_eq!(t::pthread_spin_unlock(&mut l), 0);
    assert_eq!(t::pthread_spin_trylock(&mut l), 0);
    assert_eq!(t::pthread_spin_unlock(&mut l), 0);
    assert_eq!(t::pthread_spin_destroy(&mut l), 0);
}

fn sem_roundtrip() {
    let mut s = sem_t { __size: [0; 32] };
    assert_eq!(t::sem_init(&mut s, 0, 1), 0);
    let mut v = -1;
    assert_eq!(t::sem_getvalue(&mut s, Some(&mut v)), 0);
    assert_eq!(v, 1);
    assert_eq!(t::sem_trywait(&mut s), 0);
    niji_boundary::errno::set_raw(0);
    assert_eq!(t::sem_trywait(&mut s), -1);
    assert_eq!(niji_boundary::errno::get(), EAGAIN);
    assert_eq!(t::sem_post(&mut s), 0);
    t::sem_getvalue(&mut s, Some(&mut v));
    assert_eq!(v, 1);
    assert_eq!(t::sem_destroy(&mut s), 0);
    niji_boundary::errno::set_raw(0);
    assert_eq!(t::sem_init(&mut s, 0, u32::MAX), -1, "above SEM_VALUE_MAX");
    assert_eq!(niji_boundary::errno::get(), EINVAL);
}

fn objects_roundtrip() {
    let mut m = pthread_mutex_t { __size: [0; 40] };
    assert_eq!(t::pthread_mutex_init(&mut m, core::ptr::null()), 0);
    assert_eq!(t::pthread_mutex_destroy(&mut m), 0);
    assert_eq!(t::__pthread_mutex_init(&mut m, core::ptr::null()), 0);
    assert_eq!(t::__pthread_mutex_destroy(&mut m), 0);
    let mut c = pthread_cond_t { __size: [0; 48] };
    assert_eq!(t::pthread_cond_init(&mut c, core::ptr::null()), 0);
    assert_eq!(t::pthread_cond_signal(&mut c), 0, "no waiters");
    assert_eq!(t::pthread_cond_broadcast(&mut c), 0);
    assert_eq!(t::pthread_cond_destroy(&mut c), 0);
    let mut rw = pthread_rwlock_t { __size: [0; 56] };
    assert_eq!(t::pthread_rwlock_init(&mut rw, core::ptr::null()), 0);
    assert_eq!(t::pthread_rwlock_destroy(&mut rw), 0);
    assert_eq!(t::__pthread_rwlock_init(&mut rw, core::ptr::null()), 0);
    assert_eq!(t::__pthread_rwlock_destroy(&mut rw), 0);
    let mut b = pthread_barrier_t { __size: [0; 32] };
    assert_eq!(t::pthread_barrier_init(&mut b, core::ptr::null(), 0), EINVAL, "a count of 0");
    assert_eq!(t::pthread_barrier_init(&mut b, core::ptr::null(), 2), 0);
    assert_eq!(t::pthread_barrier_destroy(&mut b), 0);
    let mut cc = cnd_t { __size: [0; 48] };
    assert_eq!(t::cnd_init(&mut cc), 0, "thrd_success");
    assert_eq!(t::cnd_signal(&mut cc), 0);
    assert_eq!(t::cnd_broadcast(&mut cc), 0);
    t::cnd_destroy(&mut cc);
    let mut mm = mtx_t { __size: [0; 40] };
    assert_eq!(t::mtx_init(&mut mm, 0), 0, "mtx_plain");
    t::mtx_destroy(&mut mm);
    assert_eq!(t::mtx_init(&mut mm, 1 | 2), 0, "mtx_recursive | mtx_timed");
    t::mtx_destroy(&mut mm);
    assert_eq!(t::mtx_init(&mut mm, 8), 2, "an unknown kind: thrd_error");
}

fn equal_check() {
    assert_ne!(t::pthread_equal(pthread_t(5), pthread_t(5)), 0);
    assert_eq!(t::pthread_equal(pthread_t(5), pthread_t(6)), 0);
    assert_ne!(t::thrd_equal(thrd_t(9), thrd_t(9)), 0);
    assert_eq!(t::thrd_equal(thrd_t(9), thrd_t(8)), 0);
}

fn concurrency_check() {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(t::pthread_setconcurrency(4), 0);
    assert_eq!(t::pthread_getconcurrency(), 4, "a hint, stored");
    assert_eq!(t::pthread_setconcurrency(-1), EINVAL);
    assert_eq!(t::pthread_setconcurrency(0), 0);
    assert_eq!(t::pthread_getconcurrency(), 0);
}

#[test]
fn sym_call_once() {
    exported("call_once");
    conformance(&["s22_sync", "s22_once_unwind"]);
}
#[test]
fn sym_cnd_broadcast() {
    objects_roundtrip();
    exported("cnd_broadcast");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_cnd_destroy() {
    objects_roundtrip();
    exported("cnd_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_cnd_init() {
    objects_roundtrip();
    exported("cnd_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_cnd_signal() {
    objects_roundtrip();
    exported("cnd_signal");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_cnd_timedwait() {
    exported("cnd_timedwait");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_cnd_wait() {
    exported("cnd_wait");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___libc_single_threaded() {
    exported("__libc_single_threaded");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_mtx_destroy() {
    objects_roundtrip();
    exported("mtx_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_mtx_init() {
    objects_roundtrip();
    exported("mtx_init");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_mtx_lock() {
    exported("mtx_lock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_mtx_timedlock() {
    exported("mtx_timedlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_mtx_trylock() {
    exported("mtx_trylock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_mtx_unlock() {
    exported("mtx_unlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_atfork() {
    compat_only("pthread_atfork");
    conformance(&["s18_fork"]);
}
#[test]
fn sym_pthread_attr_destroy() {
    attr_roundtrip();
    exported("pthread_attr_destroy");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_pthread_attr_getaffinity_np() {
    attr_roundtrip();
    exported("pthread_attr_getaffinity_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getdetachstate() {
    attr_roundtrip();
    exported("pthread_attr_getdetachstate");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getguardsize() {
    attr_roundtrip();
    exported("pthread_attr_getguardsize");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_attr_getinheritsched() {
    attr_roundtrip();
    exported("pthread_attr_getinheritsched");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getschedparam() {
    attr_roundtrip();
    exported("pthread_attr_getschedparam");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getschedpolicy() {
    attr_roundtrip();
    exported("pthread_attr_getschedpolicy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getscope() {
    attr_roundtrip();
    exported("pthread_attr_getscope");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getsigmask_np() {
    attr_roundtrip();
    exported("pthread_attr_getsigmask_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getstack() {
    attr_roundtrip();
    exported("pthread_attr_getstack");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_attr_getstackaddr() {
    attr_roundtrip();
    exported("pthread_attr_getstackaddr");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_getstacksize() {
    attr_roundtrip();
    exported("pthread_attr_getstacksize");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_pthread_attr_init() {
    attr_roundtrip();
    exported("pthread_attr_init");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_pthread_attr_setaffinity_np() {
    attr_roundtrip();
    exported("pthread_attr_setaffinity_np");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_attr_setdetachstate() {
    attr_roundtrip();
    exported("pthread_attr_setdetachstate");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_attr_setguardsize() {
    attr_roundtrip();
    exported("pthread_attr_setguardsize");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_attr_setinheritsched() {
    attr_roundtrip();
    exported("pthread_attr_setinheritsched");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_attr_setschedparam() {
    attr_roundtrip();
    exported("pthread_attr_setschedparam");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_attr_setschedpolicy() {
    attr_roundtrip();
    exported("pthread_attr_setschedpolicy");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_attr_setscope() {
    attr_roundtrip();
    exported("pthread_attr_setscope");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_attr_setsigmask_np() {
    attr_roundtrip();
    exported("pthread_attr_setsigmask_np");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_attr_setstack() {
    attr_roundtrip();
    exported("pthread_attr_setstack");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_setstackaddr() {
    attr_roundtrip();
    exported("pthread_attr_setstackaddr");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_attr_setstacksize() {
    attr_roundtrip();
    exported("pthread_attr_setstacksize");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_pthread_barrier_destroy() {
    objects_roundtrip();
    exported("pthread_barrier_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_barrier_init() {
    objects_roundtrip();
    exported("pthread_barrier_init");
    conformance(&["s17_setxid", "s17_setxid_ids", "s22_sync"]);
}
#[test]
fn sym_pthread_barrier_wait() {
    exported("pthread_barrier_wait");
    conformance(&["s17_setxid", "s17_setxid_ids", "s22_sync"]);
}
#[test]
fn sym_pthread_barrierattr_destroy() {
    barrierattr_roundtrip();
    exported("pthread_barrierattr_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_barrierattr_getpshared() {
    barrierattr_roundtrip();
    exported("pthread_barrierattr_getpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_barrierattr_init() {
    barrierattr_roundtrip();
    exported("pthread_barrierattr_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_barrierattr_setpshared() {
    barrierattr_roundtrip();
    exported("pthread_barrierattr_setpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_cancel() {
    exported("pthread_cancel");
    conformance(&["s22_cancel", "s22_cancel_points", "s22_more", "s22_cancel_fast"]);
}
#[test]
fn sym__pthread_cleanup_pop() {
    exported("_pthread_cleanup_pop");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym__pthread_cleanup_pop_restore() {
    compat_only("_pthread_cleanup_pop_restore");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym__pthread_cleanup_push() {
    exported("_pthread_cleanup_push");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym__pthread_cleanup_push_defer() {
    compat_only("_pthread_cleanup_push_defer");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_cleanup_routine() {
    exported("__pthread_cleanup_routine");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_clockjoin_np() {
    exported("pthread_clockjoin_np");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_cond_broadcast() {
    objects_roundtrip();
    exported("pthread_cond_broadcast");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_cond_clockwait() {
    exported("pthread_cond_clockwait");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_cond_destroy() {
    objects_roundtrip();
    exported("pthread_cond_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_cond_init() {
    objects_roundtrip();
    exported("pthread_cond_init");
    conformance(&["s22_sync"]);
}
/// s22_5_c_1_2: the old (pre-2.3.2) condition variable is one word, zeroed by `init`, filled in on
/// first use and zero again after `destroy`; `init` refuses a shared or monotonic attribute after
/// zeroing (tools/probe/compat/compat_condvar.c). No thread waits here (waits need the products).
#[test]
fn sym_niji_compat_pthread_cond_objects() {
    let mut w: u64 = 0xa5a5_a5a5_a5a5_a5a5;
    assert_eq!(t::niji_compat_pthread_cond_init(&mut w, core::ptr::null()), 0);
    assert_eq!(w, 0, "init zeroes the word");
    assert_eq!(t::niji_compat_pthread_cond_signal(&mut w), 0);
    assert_ne!(w, 0, "first use installs the condition variable");
    let first = w;
    assert_eq!(t::niji_compat_pthread_cond_broadcast(&mut w), 0);
    assert_eq!(w, first, "later uses keep it");
    assert_eq!(t::niji_compat_pthread_cond_destroy(&mut w), 0);
    assert_eq!(w, 0, "destroy detaches it");
    assert_eq!(t::niji_compat_pthread_cond_destroy(&mut w), 0, "destroy of an unused object");
    let mut a = pthread_condattr_t { __size: [0; 4] };
    assert_eq!(t::pthread_condattr_init(&mut a), 0);
    assert_eq!(t::pthread_condattr_setpshared(&mut a, 1), 0);
    w = u64::MAX;
    assert_eq!(t::niji_compat_pthread_cond_init(&mut w, &a), 22, "process-shared refused (EINVAL)");
    assert_eq!(w, 0, "zeroed before the refusal");
    assert_eq!(t::pthread_condattr_init(&mut a), 0);
    assert_eq!(t::pthread_condattr_setclock(&mut a, 1), 0);
    assert_eq!(t::niji_compat_pthread_cond_init(&mut w, &a), 22, "CLOCK_MONOTONIC refused (EINVAL)");
    assert_eq!(t::niji_compat_pthread_cond_signal(core::ptr::null_mut()), 22, "NULL: EINVAL");
}
/// s22_5_c_1_2: the old condition variable across libniji's threads, through the products: signal
/// hands each of 20000 items to one of 4 consumers, broadcast releases 4 waiters for each of 2000
/// generations, timedwait returns 0 when signalled before its deadline and ETIMEDOUT past it, and
/// destroy zeroes the word. A lost wakeup hangs the program until its alarm fails it.
#[test]
fn sym_niji_compat_pthread_cond_threads() {
    conformance(&["s22_compat_condvar"]);
}
#[test]
fn sym_pthread_cond_signal() {
    objects_roundtrip();
    exported("pthread_cond_signal");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_cond_timedwait() {
    exported("pthread_cond_timedwait");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_cond_wait() {
    exported("pthread_cond_wait");
    conformance(&["s22_cancel", "s22_sync"]);
}
#[test]
fn sym_pthread_condattr_destroy() {
    condattr_roundtrip();
    exported("pthread_condattr_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_condattr_getclock() {
    condattr_roundtrip();
    exported("pthread_condattr_getclock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_condattr_getpshared() {
    condattr_roundtrip();
    exported("pthread_condattr_getpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_condattr_init() {
    condattr_roundtrip();
    exported("pthread_condattr_init");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_condattr_setclock() {
    condattr_roundtrip();
    exported("pthread_condattr_setclock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_condattr_setpshared() {
    condattr_roundtrip();
    exported("pthread_condattr_setpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_create() {
    exported("pthread_create");
    conformance(&["s17_setxid", "s17_setxid_ids", "s18_fork"]);
}
#[test]
fn sym_pthread_detach() {
    exported("pthread_detach");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_pthread_equal() {
    equal_check();
    exported("pthread_equal");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_exit() {
    exported("pthread_exit");
    conformance(&["s22_cancel", "s22_last_exit"]);
}
#[test]
fn sym_pthread_getaffinity_np() {
    exported("pthread_getaffinity_np");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_getattr_default_np() {
    exported("pthread_getattr_default_np");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_getattr_np() {
    exported("pthread_getattr_np");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_getconcurrency() {
    concurrency_check();
    exported("pthread_getconcurrency");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_getcpuclockid() {
    exported("pthread_getcpuclockid");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_getname_np() {
    exported("pthread_getname_np");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_getschedparam() {
    exported("pthread_getschedparam");
    conformance(&["s22_more"]);
}
#[test]
fn sym___pthread_getspecific() {
    compat_only("__pthread_getspecific");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_getspecific() {
    exported("pthread_getspecific");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_join() {
    exported("pthread_join");
    conformance(&["s17_setxid", "s17_setxid_ids", "s18_fork"]);
}
#[test]
fn sym___pthread_key_create() {
    exported("__pthread_key_create");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_key_create() {
    exported("pthread_key_create");
    conformance(&["s22_cancel", "s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_pthread_key_delete() {
    exported("pthread_key_delete");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_kill() {
    exported("pthread_kill");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym_pthread_kill_other_threads_np() {
    compat_only("pthread_kill_other_threads_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_clocklock() {
    exported("pthread_mutex_clocklock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_consistent_np() {
    compat_only("pthread_mutex_consistent_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_consistent() {
    exported("pthread_mutex_consistent");
    conformance(&["s18_fork", "s22_sync"]);
}
#[test]
fn sym___pthread_mutex_destroy() {
    objects_roundtrip();
    compat_only("__pthread_mutex_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_destroy() {
    objects_roundtrip();
    exported("pthread_mutex_destroy");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_mutex_getprioceiling() {
    exported("pthread_mutex_getprioceiling");
    conformance(&["s22_more"]);
}
#[test]
fn sym___pthread_mutex_init() {
    objects_roundtrip();
    compat_only("__pthread_mutex_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_init() {
    objects_roundtrip();
    exported("pthread_mutex_init");
    conformance(&["s18_fork", "s22_more", "s22_sync"]);
}
#[test]
fn sym___pthread_mutex_lock() {
    compat_only("__pthread_mutex_lock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_lock() {
    exported("pthread_mutex_lock");
    conformance(&["s18_fork", "s22_cancel", "s22_more"]);
}
#[test]
fn sym_pthread_mutex_setprioceiling() {
    exported("pthread_mutex_setprioceiling");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_mutex_timedlock() {
    exported("pthread_mutex_timedlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym___pthread_mutex_trylock() {
    compat_only("__pthread_mutex_trylock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutex_trylock() {
    exported("pthread_mutex_trylock");
    conformance(&["s22_cancel", "s22_sync"]);
}
#[test]
fn sym___pthread_mutex_unlock() {
    compat_only("__pthread_mutex_unlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn mutex_unlock_checks_the_owner_of_checked_types() {
    // Clauses: s22_4_c_0 (the inlined unlock fast path keeps the owner checks). An
    // error-checking or recursive mutex held by this thread: another thread's unlock is EPERM and
    // leaves it held; an unlocked error-checking mutex's unlock is EPERM; a recursive mutex held
    // twice stays held after one unlock.
    const EPERM: i32 = 1;
    for ty in [2, 1] {
        let mut a = pthread_mutexattr_t { __size: [0; 4] };
        assert_eq!(t::pthread_mutexattr_init(&mut a), 0);
        assert_eq!(t::pthread_mutexattr_settype(&mut a, ty), 0);
        let mut m = pthread_mutex_t { __size: [0; 40] };
        assert_eq!(t::pthread_mutex_init(&mut m, &a), 0);
        let mp: *mut pthread_mutex_t = &mut m;
        if ty == 2 {
            assert_eq!(t::pthread_mutex_unlock(mp), EPERM, "unlocking an unlocked error-checking mutex");
        }
        assert_eq!(t::pthread_mutex_lock(mp), 0);
        let addr = mp.expose_provenance();
        let other = std::thread::spawn(move || t::pthread_mutex_unlock(core::ptr::with_exposed_provenance_mut(addr))).join().unwrap();
        assert_eq!(other, EPERM, "type {ty}: unlock by a thread that does not own it");
        // Tried from another thread: the owner's own trylock of a recursive mutex succeeds (POSIX).
        let still = std::thread::spawn(move || t::pthread_mutex_trylock(core::ptr::with_exposed_provenance_mut(addr))).join().unwrap();
        assert_eq!(still, EBUSY, "type {ty}: still held after the other thread's unlock");
        if ty == 1 {
            assert_eq!(t::pthread_mutex_lock(mp), 0, "recursive relock");
            assert_eq!(t::pthread_mutex_unlock(mp), 0);
            let held = std::thread::spawn(move || t::pthread_mutex_trylock(core::ptr::with_exposed_provenance_mut(addr))).join().unwrap();
            assert_eq!(held, EBUSY, "a recursive mutex locked twice is held after one unlock");
        }
        assert_eq!(t::pthread_mutex_unlock(mp), 0);
        let free = std::thread::spawn(move || {
            let p = core::ptr::with_exposed_provenance_mut(addr);
            (t::pthread_mutex_trylock(p), t::pthread_mutex_unlock(p))
        })
        .join()
        .unwrap();
        assert_eq!(free, (0, 0), "type {ty}: released by the owner's last unlock");
        assert_eq!(t::pthread_mutex_destroy(mp), 0);
    }
}

/// Runs `f` on a helper thread; a hang (a lost wake-up leaves a waiter asleep for good) fails the
/// test instead of stalling the run. 120 s is a hang detector, not a speed bound.
fn within_hang_limit(what: &str, f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        f();
        let _ = tx.send(());
    });
    assert!(rx.recv_timeout(std::time::Duration::from_secs(120)).is_ok(), "{what}: no progress (a waiter was never woken?)");
}

#[test]
fn mutex_kinds_exclude_under_contention() {
    // Clauses: s22_4_c_0 (inlined fast paths). Eight threads each take every kind
    // of plain mutex 4000 times (the recursive one two levels deep, through the nested fast path)
    // and bump a counter with a separate load and store: any lost update (no exclusion) or lost
    // wake-up (a release that does not wake a sleeper) shows as a wrong total or a hang.
    for ty in [0, 1, 2, 3] {
        within_hang_limit(&format!("type {ty}"), move || {
            let mut a = pthread_mutexattr_t { __size: [0; 4] };
            assert_eq!(t::pthread_mutexattr_init(&mut a), 0);
            assert_eq!(t::pthread_mutexattr_settype(&mut a, ty), 0);
            let m: &'static mut pthread_mutex_t = Box::leak(Box::new(pthread_mutex_t { __size: [0; 40] }));
            assert_eq!(t::pthread_mutex_init(m, &a), 0);
            let addr = core::ptr::from_mut(m).expose_provenance();
            let counter: &'static AtomicUsize = Box::leak(Box::new(AtomicUsize::new(0)));
            let (threads, rounds) = (8, 4000);
            let hs: Vec<_> = (0..threads)
                .map(|_| {
                    std::thread::spawn(move || {
                        let p: *mut pthread_mutex_t = core::ptr::with_exposed_provenance_mut(addr);
                        for i in 0..rounds {
                            assert_eq!(t::pthread_mutex_lock(p), 0);
                            let nested = ty == 1 && i % 2 == 0;
                            if nested {
                                assert_eq!(t::pthread_mutex_lock(p), 0);
                            }
                            let v = counter.load(Ordering::Relaxed);
                            for _ in 0..(i % 7) {
                                core::hint::spin_loop();
                            }
                            counter.store(v + 1, Ordering::Relaxed);
                            if nested {
                                assert_eq!(t::pthread_mutex_unlock(p), 0);
                            }
                            assert_eq!(t::pthread_mutex_unlock(p), 0);
                        }
                    })
                })
                .collect();
            for h in hs {
                h.join().unwrap();
            }
            assert_eq!(counter.load(Ordering::Relaxed), threads * rounds, "type {ty}: updates lost");
            assert_eq!(t::pthread_mutex_destroy(m), 0, "type {ty}: left free");
        });
    }
}

#[test]
fn mutex_kind_rules_on_the_fast_paths() {
    // Clauses: s22_4_c_0. Relock by the owner: EDEADLK (error-checking), one more level
    // (recursive, trylock too); trylock of a held mutex: EBUSY; a recursive mutex is released only
    // by its last unlock; an error-checking one unlocked twice: EPERM.
    const EPERM: i32 = 1;
    const EDEADLK: i32 = 35;
    let mk = |ty: i32| {
        let mut a = pthread_mutexattr_t { __size: [0; 4] };
        assert_eq!(t::pthread_mutexattr_init(&mut a), 0);
        assert_eq!(t::pthread_mutexattr_settype(&mut a, ty), 0);
        let m: &'static mut pthread_mutex_t = Box::leak(Box::new(pthread_mutex_t { __size: [0; 40] }));
        assert_eq!(t::pthread_mutex_init(m, &a), 0);
        core::ptr::from_mut(m)
    };
    let other_try = |p: *mut pthread_mutex_t| {
        let a = p.expose_provenance();
        std::thread::spawn(move || {
            let p = core::ptr::with_exposed_provenance_mut(a);
            let r = t::pthread_mutex_trylock(p);
            if r == 0 {
                assert_eq!(t::pthread_mutex_unlock(p), 0);
            }
            r
        })
        .join()
        .unwrap()
    };
    let e = mk(2);
    assert_eq!(t::pthread_mutex_lock(e), 0);
    assert_eq!(t::pthread_mutex_lock(e), EDEADLK);
    assert_eq!(t::pthread_mutex_trylock(e), EBUSY);
    assert_eq!(other_try(e), EBUSY);
    assert_eq!(t::pthread_mutex_unlock(e), 0);
    assert_eq!(t::pthread_mutex_unlock(e), EPERM);
    assert_eq!(other_try(e), 0);
    let r = mk(1);
    assert_eq!(t::pthread_mutex_lock(r), 0);
    assert_eq!(t::pthread_mutex_lock(r), 0);
    assert_eq!(t::pthread_mutex_trylock(r), 0);
    for left in [2, 1] {
        assert_eq!(t::pthread_mutex_unlock(r), 0);
        assert_eq!(other_try(r), EBUSY, "{left} level(s) still held");
    }
    assert_eq!(t::pthread_mutex_unlock(r), 0);
    assert_eq!(t::pthread_mutex_unlock(r), EPERM);
    assert_eq!(other_try(r), 0);
    let n = mk(0);
    assert_eq!(t::pthread_mutex_trylock(n), 0);
    assert_eq!(t::pthread_mutex_trylock(n), EBUSY);
    assert_eq!(other_try(n), EBUSY);
    assert_eq!(t::pthread_mutex_unlock(n), 0);
    assert_eq!(other_try(n), 0);
}

#[test]
fn sym_pthread_mutex_unlock() {
    exported("pthread_mutex_unlock");
    conformance(&["s18_fork", "s22_cancel", "s22_more"]);
}
#[test]
fn sym___pthread_mutexattr_destroy() {
    mutexattr_roundtrip();
    compat_only("__pthread_mutexattr_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_destroy() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_getkind_np() {
    mutexattr_roundtrip();
    compat_only("pthread_mutexattr_getkind_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_getprioceiling() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_getprioceiling");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_mutexattr_getprotocol() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_getprotocol");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_getpshared() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_getpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_getrobust_np() {
    mutexattr_roundtrip();
    compat_only("pthread_mutexattr_getrobust_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_getrobust() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_getrobust");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_gettype() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_gettype");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_mutexattr_init() {
    mutexattr_roundtrip();
    compat_only("__pthread_mutexattr_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_init() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_init");
    conformance(&["s18_fork", "s22_more", "s22_sync"]);
}
#[test]
fn sym_pthread_mutexattr_setkind_np() {
    mutexattr_roundtrip();
    compat_only("pthread_mutexattr_setkind_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_setprioceiling() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_setprioceiling");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_mutexattr_setprotocol() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_setprotocol");
    conformance(&["s22_more", "s22_sync"]);
}
#[test]
fn sym_pthread_mutexattr_setpshared() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_setpshared");
    conformance(&["s18_fork", "s22_more"]);
}
#[test]
fn sym_pthread_mutexattr_setrobust_np() {
    mutexattr_roundtrip();
    compat_only("pthread_mutexattr_setrobust_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_setrobust() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_setrobust");
    conformance(&["s18_fork", "s22_sync"]);
}
#[test]
fn sym___pthread_mutexattr_settype() {
    mutexattr_roundtrip();
    compat_only("__pthread_mutexattr_settype");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_mutexattr_settype() {
    mutexattr_roundtrip();
    exported("pthread_mutexattr_settype");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_once() {
    compat_only("__pthread_once");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_once() {
    exported("pthread_once");
    conformance(&["s22_cancel", "s22_sync", "s22_once_unwind", "s22_once_cxx"]);
}
#[test]
fn sym___pthread_register_cancel_defer() {
    exported("__pthread_register_cancel_defer");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_register_cancel() {
    exported("__pthread_register_cancel");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym_pthread_rwlock_clockrdlock() {
    exported("pthread_rwlock_clockrdlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_clockwrlock() {
    exported("pthread_rwlock_clockwrlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_rwlock_destroy() {
    objects_roundtrip();
    compat_only("__pthread_rwlock_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_destroy() {
    objects_roundtrip();
    exported("pthread_rwlock_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_rwlock_init() {
    objects_roundtrip();
    compat_only("__pthread_rwlock_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_init() {
    objects_roundtrip();
    exported("pthread_rwlock_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_rwlock_rdlock() {
    compat_only("__pthread_rwlock_rdlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_rdlock() {
    exported("pthread_rwlock_rdlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_rwlock_timedrdlock() {
    exported("pthread_rwlock_timedrdlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_timedwrlock() {
    exported("pthread_rwlock_timedwrlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_rwlock_tryrdlock() {
    compat_only("__pthread_rwlock_tryrdlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_tryrdlock() {
    exported("pthread_rwlock_tryrdlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_rwlock_trywrlock() {
    compat_only("__pthread_rwlock_trywrlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_trywrlock() {
    exported("pthread_rwlock_trywrlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym___pthread_rwlock_unlock() {
    compat_only("__pthread_rwlock_unlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_unlock() {
    exported("pthread_rwlock_unlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym___pthread_rwlock_wrlock() {
    compat_only("__pthread_rwlock_wrlock");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlock_wrlock() {
    exported("pthread_rwlock_wrlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_rwlockattr_destroy() {
    rwlockattr_roundtrip();
    exported("pthread_rwlockattr_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlockattr_getkind_np() {
    rwlockattr_roundtrip();
    exported("pthread_rwlockattr_getkind_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlockattr_getpshared() {
    rwlockattr_roundtrip();
    exported("pthread_rwlockattr_getpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlockattr_init() {
    rwlockattr_roundtrip();
    exported("pthread_rwlockattr_init");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlockattr_setkind_np() {
    rwlockattr_roundtrip();
    exported("pthread_rwlockattr_setkind_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_rwlockattr_setpshared() {
    rwlockattr_roundtrip();
    exported("pthread_rwlockattr_setpshared");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_self() {
    exported("pthread_self");
    // s22_tid_offset: the TID at `pthread_self() + 720` (no spec clause; libniji#41, D-22.10),
    // static and under libniji's ld.so (the dynamic runner also checks the reference library).
    conformance(&["s22_cancel_points", "s22_lifecycle", "s22_more", "s22_tid_offset"]);
    products::conformance_dynamic(&["s22_tid_offset"]);
}
#[test]
fn sym_pthread_setaffinity_np() {
    exported("pthread_setaffinity_np");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_setattr_default_np() {
    exported("pthread_setattr_default_np");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_setcancelstate() {
    exported("pthread_setcancelstate");
    conformance(&["s22_cancel", "s22_cancel_points", "s22_more"]);
}
#[test]
fn sym_pthread_setcanceltype() {
    exported("pthread_setcanceltype");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym_pthread_setconcurrency() {
    concurrency_check();
    exported("pthread_setconcurrency");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_setname_np() {
    exported("pthread_setname_np");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_setschedparam() {
    exported("pthread_setschedparam");
    conformance(&["s22_more"]);
}
#[test]
fn sym_pthread_setschedprio() {
    exported("pthread_setschedprio");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_setspecific() {
    compat_only("__pthread_setspecific");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_setspecific() {
    exported("pthread_setspecific");
    conformance(&["s22_cancel", "s22_lifecycle"]);
}
#[test]
fn sym_pthread_sigmask() {
    // In a fresh thread: the mask is per thread.
    std::thread::spawn(|| {
        let mut set = niji_abi::layout::sigset_t { __val: [0; 16] };
        sig::sigaddset(Some(&mut set), 10);
        let mut old = niji_abi::layout::sigset_t { __val: [9; 16] };
        assert_eq!(sig::pthread_sigmask(0, core::ptr::from_ref(&set), core::ptr::from_mut(&mut old)), 0);
        let mut now = niji_abi::layout::sigset_t { __val: [0; 16] };
        sig::pthread_sigmask(0, core::ptr::null(), core::ptr::from_mut(&mut now));
        assert_eq!(sig::sigismember(Some(&now), 10), 1);
        errno::set_raw(0);
        assert_eq!(sig::pthread_sigmask(9, core::ptr::from_ref(&set), core::ptr::null_mut()), 22, "the error number, returned");
        assert_eq!(errno::get(), 0, "errno untouched");
    })
    .join()
    .unwrap();
}
#[test]
fn sym_pthread_sigqueue() {
    exported("pthread_sigqueue");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym_pthread_spin_destroy() {
    spin_roundtrip();
    exported("pthread_spin_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_pthread_spin_init() {
    spin_roundtrip();
    exported("pthread_spin_init");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_spin_lock() {
    spin_roundtrip();
    exported("pthread_spin_lock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_spin_trylock() {
    spin_roundtrip();
    exported("pthread_spin_trylock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_spin_unlock() {
    spin_roundtrip();
    exported("pthread_spin_unlock");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_pthread_testcancel() {
    exported("pthread_testcancel");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym_pthread_timedjoin_np() {
    exported("pthread_timedjoin_np");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_pthread_tryjoin_np() {
    exported("pthread_tryjoin_np");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym___pthread_unregister_cancel_restore() {
    exported("__pthread_unregister_cancel_restore");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___pthread_unregister_cancel() {
    exported("__pthread_unregister_cancel");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym___pthread_unwind_next() {
    exported("__pthread_unwind_next");
    conformance(&["s22_cancel"]);
}
#[test]
fn sym_pthread_yield() {
    compat_only("pthread_yield");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___rseq_flags() {
    loader_owned("__rseq_flags");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym___rseq_offset() {
    loader_owned("__rseq_offset");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym___rseq_size() {
    loader_owned("__rseq_size");
    conformance(&["s22_lifecycle", "s22_more"]);
}
#[test]
fn sym_sem_clockwait() {
    exported("sem_clockwait");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_sem_close() {
    exported("sem_close");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_sem_destroy() {
    sem_roundtrip();
    exported("sem_destroy");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_sem_getvalue() {
    sem_roundtrip();
    exported("sem_getvalue");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_sem_init() {
    sem_roundtrip();
    exported("sem_init");
    conformance(&["s22_cancel", "s22_more", "s22_sync"]);
}
#[test]
fn sym_sem_open() {
    exported("sem_open");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_sem_post() {
    sem_roundtrip();
    exported("sem_post");
    conformance(&["s22_more", "s22_sync"]);
}
#[test]
fn sym_sem_timedwait() {
    exported("sem_timedwait");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_sem_trywait() {
    sem_roundtrip();
    exported("sem_trywait");
    conformance(&["s22_more", "s22_sync"]);
}
#[test]
fn sym_sem_unlink() {
    exported("sem_unlink");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_sem_wait() {
    exported("sem_wait");
    conformance(&["s22_cancel", "s22_more", "s22_sync"]);
}
/// Run the mock-debugger harness once against `target/niji/libthread_db.so.1` (and libniji's
/// staged `<thread_db.h>` / `<proc_service.h>` headers), exercising every `td_*` symbol.
fn thread_db_harness() {
    static OK: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    OK.get_or_init(|| {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lib = root.join("target/niji").canonicalize().unwrap();
        for p in ["libc.so.6", "libthread_db.so", "libthread_db.so.1", "ld-linux-x86-64.so.2", "niji-crt1.o", "include/thread_db.h", "uapi"] {
            assert!(lib.join(p).exists(), "{p} missing from target/niji: run `cargo xtask so`");
        }
        let dir = scratch::Scratch::dir("s22-td-symbols");
        let src = dir.join("td_all.c");
        let exe = dir.join("td_all");
        std::fs::write(&src, TD_HARNESS_SRC).unwrap();
        let gccinc = std::process::Command::new("cc").arg("-print-file-name=include").output().unwrap().stdout;
        let gccinc = String::from_utf8(gccinc).unwrap();
        let o = std::process::Command::new("cc")
            .args(["-std=gnu17", "-O1", "-Wall", "-Wextra", "-Werror", "-nostdinc", "-isystem"])
            .arg(lib.join("include"))
            .args(["-isystem", gccinc.trim(), "-isystem"])
            .arg(lib.join("uapi"))
            .args(["-nostdlib", "-fno-builtin"])
            .arg(lib.join("niji-crt1.o"))
            .arg(&src)
            .arg(format!("-L{}", lib.display()))
            .arg(format!("-Wl,--dynamic-linker={}", lib.join("ld-linux-x86-64.so.2").display()))
            .arg("-lthread_db")
            .arg(lib.join("libc.so.6"))
            .arg("-lgcc")
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(o.status.success(), "td_all.c compile failed: {}", String::from_utf8_lossy(&o.stderr));
        let o = std::process::Command::new(&exe).env("LD_LIBRARY_PATH", &lib).output().unwrap();
        assert!(o.status.success(), "td_all exited {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
    });
}

const TD_HARNESS_SRC: &str = r##"/* Mock debugger harness exercising every exported symbol of libthread_db.so.1 (spec §22.10). */
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <sys/types.h>
#include <thread_db.h>
#include <proc_service.h>

enum {
    D_MAGIC, D_VERSION, D_WORDS, D_LIST, D_LIVE, D_TLS_IMAGE, D_TB_TID, D_TB_DTV, D_NEXT, D_TP, D_FLAGS,
    D_START, D_STACK_LO, D_STACK_SIZE, D_PRIO, D_EXITED, D_DTV_HEADER, D_LM_TLS_MODID, D_SELF, D_COUNT
};
#define DEBUG_MAGIC 0x31626474696a696eULL
#define REG_FS_BASE 21

typedef struct {
    uint64_t next;
    uint64_t tp;
    uint32_t flags;
    uint32_t prio;
    uint64_t start;
    uint64_t stack_lo;
    uint64_t stack_size;
} MockDesc;

typedef struct {
    uint64_t self;
    uint64_t dtv;
    uint32_t tid;
    uint32_t pad;
} MockTb;

typedef struct {
    uint64_t l_addr;
    uint64_t l_name;
    uint64_t l_ld;
    uint64_t l_next;
    uint64_t l_prev;
    uint32_t tls_modid;
    uint32_t pad;
} MockLinkMap;

struct ps_prochandle {
    uint64_t *desc_ptr;
    uint64_t fs_base;
    int pid;
    int gregs_get;
    int gregs_set;
    int fpregs_get;
    int fpregs_set;
    int last_lwp;
};

ps_err_e ps_pglobal_lookup(struct ps_prochandle *ph, const char *obj, const char *name, psaddr_t *addr) {
    (void)obj;
    if (ph->desc_ptr && strcmp(name, "__niji_thread_db") == 0) {
        *addr = (psaddr_t)ph->desc_ptr;
        return PS_OK;
    }
    return PS_NOSYM;
}

ps_err_e ps_pdread(struct ps_prochandle *ph, psaddr_t addr, void *buf, size_t size) {
    (void)ph;
    if (addr == NULL || (uintptr_t)addr >= 0x8000000000000000ULL) return PS_BADADDR;
    memcpy(buf, (const void *)addr, size);
    return PS_OK;
}

ps_err_e ps_pdwrite(struct ps_prochandle *ph, psaddr_t addr, const void *buf, size_t size) {
    (void)ph;
    if (addr == NULL) return PS_BADADDR;
    memcpy((void *)addr, buf, size);
    return PS_OK;
}

ps_err_e ps_lgetregs(struct ps_prochandle *ph, lwpid_t lwp, elf_greg_t regs[27]) {
    memset(regs, 0, sizeof(elf_greg_t) * 27);
    regs[REG_FS_BASE] = ph->fs_base;
    ph->gregs_get++;
    ph->last_lwp = (int)lwp;
    return PS_OK;
}

ps_err_e ps_lsetregs(struct ps_prochandle *ph, lwpid_t lwp, const elf_greg_t regs[27]) {
    (void)regs;
    ph->gregs_set++;
    ph->last_lwp = (int)lwp;
    return PS_OK;
}

ps_err_e ps_lgetfpregs(struct ps_prochandle *ph, lwpid_t lwp, prfpregset_t *regs) {
    memset(regs, 0, sizeof(*regs));
    ph->fpregs_get++;
    ph->last_lwp = (int)lwp;
    return PS_OK;
}

ps_err_e ps_lsetfpregs(struct ps_prochandle *ph, lwpid_t lwp, const prfpregset_t *regs) {
    (void)regs;
    ph->fpregs_set++;
    ph->last_lwp = (int)lwp;
    return PS_OK;
}

pid_t ps_getpid(struct ps_prochandle *ph) {
    return ph->pid;
}

ps_err_e ps_get_thread_area(struct ps_prochandle *ph, lwpid_t lwp, int idx, psaddr_t *base) {
    (void)ph; (void)lwp; (void)idx; (void)base;
    return PS_ERR;
}

static int iter_cb(const td_thrhandle_t *th, void *data) {
    (void)th;
    int *cnt = (int *)data;
    (*cnt)++;
    return 0;
}

static int tsd_cb(thread_key_t key, void (*dest)(void *), void *data) {
    (void)key; (void)dest; (void)data;
    return 0;
}

int main(void) {
    if (td_init() != TD_OK) return 1;
    if (td_log() != TD_OK) return 2;
    const char **syms = td_symbol_list();
    if (!syms || !syms[0] || strcmp(syms[0], "__niji_thread_db") != 0 || syms[1] != NULL) return 3;

    unsigned char tls_block[64];
    uint64_t dtv[4] = { 1, 1, (uint64_t)(uintptr_t)tls_block, 0 };
    MockTb tb_active = { 0, (uint64_t)(uintptr_t)dtv, 4242, 0 };
    MockTb tb_zombie = { 0, 0, 0, 0 };
    tb_active.self = (uint64_t)(uintptr_t)&tb_active;
    tb_zombie.self = (uint64_t)(uintptr_t)&tb_zombie;

    MockDesc d_zombie = { 0, (uint64_t)(uintptr_t)&tb_zombie, 1u, 5, 0x2000, 0x30000, 0x10000 };
    MockDesc d_active = { (uint64_t)(uintptr_t)&d_zombie, (uint64_t)(uintptr_t)&tb_active, 0u, 7, 0x1000, 0x10000, 0x20000 };
    uint64_t list_head = (uint64_t)(uintptr_t)&d_active;
    uint64_t live_cnt = 2;
    uint64_t tls_image[4] = { 0x4000, 16, 24, 16 };

    uint64_t dbg[D_COUNT] = {
        DEBUG_MAGIC,
        1,
        D_COUNT,
        (uint64_t)(uintptr_t)&list_head,
        (uint64_t)(uintptr_t)&live_cnt,
        (uint64_t)(uintptr_t)tls_image,
        offsetof(MockTb, tid),
        offsetof(MockTb, dtv),
        offsetof(MockDesc, next),
        offsetof(MockDesc, tp),
        offsetof(MockDesc, flags),
        offsetof(MockDesc, start),
        offsetof(MockDesc, stack_lo),
        offsetof(MockDesc, stack_size),
        offsetof(MockDesc, prio),
        1u,
        2u,
        offsetof(MockLinkMap, tls_modid),
        0,
    };
    dbg[D_SELF] = (uint64_t)(uintptr_t)dbg;

    struct ps_prochandle ph = { dbg, (uint64_t)(uintptr_t)&tb_active, 9999, 0, 0, 0, 0, 0 };
    td_thragent_t *ta = NULL;
    if (td_ta_new(&ph, &ta) != TD_OK || ta == NULL) return 4;

    struct ps_prochandle *got_ph = NULL;
    if (td_ta_get_ph(ta, &got_ph) != TD_OK || got_ph != &ph) return 5;

    int nth = 0;
    if (td_ta_get_nthreads(ta, &nth) != TD_OK || nth != 2) return 6;

    int any_cnt = 0, act_cnt = 0, zom_cnt = 0;
    if (td_ta_thr_iter(ta, iter_cb, &any_cnt, TD_THR_ANY_STATE, 0, NULL, 0) != TD_OK || any_cnt != 2) return 7;
    if (td_ta_thr_iter(ta, iter_cb, &act_cnt, TD_THR_ACTIVE, 0, NULL, 0) != TD_OK || act_cnt != 1) return 8;
    if (td_ta_thr_iter(ta, iter_cb, &zom_cnt, TD_THR_ZOMBIE, 0, NULL, 0) != TD_OK || zom_cnt != 1) return 9;

    td_thrhandle_t th_lwp, th_id, th_z;
    if (td_ta_map_lwp2thr(ta, 4242, &th_lwp) != TD_OK || th_lwp.th_unique != (void *)&tb_active) return 10;
    if (td_ta_map_id2thr(ta, (pthread_t)(uintptr_t)&tb_active, &th_id) != TD_OK || th_id.th_unique != (void *)&tb_active) return 11;
    if (td_ta_map_id2thr(ta, (pthread_t)0xdeadbeefULL, &th_z) != TD_NOTHR) return 12;
    if (td_thr_validate(&th_id) != TD_OK) return 13;
    td_thrhandle_t th_bad = { ta, (void *)0xdeadbeefULL };
    if (td_thr_validate(&th_bad) != TD_NOTHR) return 14;

    td_thrinfo_t info;
    if (td_thr_get_info(&th_id, &info) != TD_OK) return 15;
    if (info.ti_tid != (uintptr_t)&tb_active || info.ti_lid != 4242 || info.ti_state != TD_THR_ACTIVE) return 16;
    if (info.ti_startfunc != (void *)0x1000 || info.ti_stkbase != (void *)0x30000 || info.ti_stksize != 0x20000 || info.ti_pri != 7) return 17;

    MockTb tb_early = { 0, 0, 0, 0 };
    uint64_t saved_head = list_head, saved_live = live_cnt;
    list_head = 0; live_cnt = 0;
    td_thrhandle_t th_early = { ta, &tb_early };
    if (td_thr_validate(&th_early) != TD_OK) return 18;
    if (td_thr_get_info(&th_early, &info) != TD_OK || info.ti_state != TD_THR_ACTIVE || info.ti_lid != 9999) return 18;
    td_thrhandle_t th_unreadable = { ta, (void *)0xdead000000000000ULL };
    if (td_thr_validate(&th_unreadable) != TD_NOTHR) return 18;
    if (td_thr_get_info(&th_unreadable, &info) != TD_OK || info.ti_state != TD_THR_UNKNOWN || info.ti_lid != 0) return 18;
    list_head = saved_head; live_cnt = saved_live;

    elf_greg_t gregs[27];
    prfpregset_t fpregs;
    if (td_thr_getgregs(&th_id, gregs) != TD_OK || ph.last_lwp != 4242) return 19;
    if (td_thr_setgregs(&th_id, gregs) != TD_OK) return 20;
    if (td_thr_getfpregs(&th_id, &fpregs) != TD_OK) return 21;
    if (td_thr_setfpregs(&th_id, &fpregs) != TD_OK) return 22;
    if (ph.gregs_get < 2 || ph.gregs_set != 1 || ph.fpregs_get != 1 || ph.fpregs_set != 1) return 23;

    psaddr_t base = NULL, addr = NULL;
    if (td_thr_tlsbase(&th_id, 1, &base) != TD_OK || base != (psaddr_t)tls_block) return 24;
    if (td_thr_tlsbase(&th_id, 0, &base) != TD_NOTLS) return 25;
    if (td_thr_tlsbase(&th_id, 2, &base) != TD_TLSDEFER) return 26;
    MockLinkMap lm_ok = { 0, 0, 0, 0, 0, 1, 0 };
    MockLinkMap lm_none = { 0, 0, 0, 0, 0, 0, 0 };
    if (td_thr_tls_get_addr(&th_id, &lm_ok, 12, &addr) != TD_OK || addr != (psaddr_t)(tls_block + 12)) return 27;
    if (td_thr_tls_get_addr(&th_id, &lm_none, 0, &addr) != TD_NOTLS) return 28;
    td_thrhandle_t th_stat = { ta, &tb_zombie };
    if (td_thr_tlsbase(&th_stat, 1, &base) != TD_OK || (uintptr_t)base != (uintptr_t)&tb_zombie - 32) return 29;

    td_ta_stats_t st;
    if (td_ta_enable_stats(ta, 1) != TD_OK) return 30;
    if (td_ta_get_stats(ta, &st) != TD_OK || st.nthreads != 2) return 31;
    if (td_ta_reset_stats(ta) != TD_OK) return 32;

    td_thr_events_t ev;
    td_event_emptyset(&ev);
    td_notify_t notify;
    td_event_msg_t msg;
    if (td_ta_event_addr(ta, TD_CREATE, &notify) != TD_NOEVENT) return 33;
    if (td_ta_set_event(ta, &ev) != TD_NOCAPAB || td_ta_clear_event(ta, &ev) != TD_NOCAPAB) return 34;
    if (td_ta_event_getmsg(ta, &msg) != TD_NOMSG) return 35;
    if (td_thr_event_enable(&th_id, 1) != TD_NOCAPAB) return 36;
    if (td_thr_set_event(&th_id, &ev) != TD_NOCAPAB || td_thr_clear_event(&th_id, &ev) != TD_NOCAPAB) return 37;
    if (td_thr_event_getmsg(&th_id, &msg) != TD_NOMSG) return 38;
    void *tsd_v = NULL;
    if (td_ta_tsd_iter(ta, tsd_cb, NULL) != TD_NOCAPAB || td_thr_tsd(&th_id, 0, &tsd_v) != TD_NOCAPAB) return 39;
    if (td_ta_setconcurrency(ta, 2) != TD_NOCAPAB) return 40;
    int xsz = 0;
    char xbuf[16];
    if (td_thr_getxregsize(&th_id, &xsz) != TD_NOXREGS || td_thr_getxregs(&th_id, xbuf) != TD_NOXREGS || td_thr_setxregs(&th_id, xbuf) != TD_NOXREGS) return 41;
    if (td_thr_dbsuspend(&th_id) != TD_NOCAPAB || td_thr_dbresume(&th_id) != TD_NOCAPAB) return 42;
    sigset_t ss;
    memset(&ss, 0, sizeof ss);
    if (td_thr_setprio(&th_id, 1) != TD_NOCAPAB || td_thr_setsigpending(&th_id, 0, &ss) != TD_NOCAPAB || td_thr_sigsetmask(&th_id, &ss) != TD_NOCAPAB) return 43;

    if (td_ta_delete(ta) != TD_OK) return 44;

    /* Simulated pre-relocation descriptor: stored pointers lack load bias. */
    const uint64_t sim_bias = 0x8000000000000000ULL;
    uint64_t dbg_unreloc[D_COUNT];
    memcpy(dbg_unreloc, dbg, sizeof dbg);
    dbg_unreloc[D_LIST] -= sim_bias;
    dbg_unreloc[D_LIVE] -= sim_bias;
    dbg_unreloc[D_TLS_IMAGE] -= sim_bias;
    dbg_unreloc[D_SELF] = (uint64_t)(uintptr_t)dbg_unreloc - sim_bias;
    struct ps_prochandle ph_u = { dbg_unreloc, (uint64_t)(uintptr_t)&tb_active, 9999, 0, 0, 0, 0, 0 };
    td_thragent_t *ta_u = NULL;
    if (td_ta_new(&ph_u, &ta_u) != TD_OK || ta_u == NULL) return 45;
    int nth_u = 0;
    if (td_ta_get_nthreads(ta_u, &nth_u) != TD_OK || nth_u != 2) return 46;
    td_thrhandle_t th_u;
    if (td_ta_map_id2thr(ta_u, (pthread_t)(uintptr_t)&tb_active, &th_u) != TD_OK) return 47;
    td_thrhandle_t th_u_stat = { ta_u, &tb_zombie };
    if (td_thr_tlsbase(&th_u_stat, 1, &base) != TD_OK || (uintptr_t)base != (uintptr_t)&tb_zombie - 32) return 48;
    if (td_ta_delete(ta_u) != TD_OK) return 49;
    return 0;
}
"##;

/// §22.10: `td_init` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_init() {
    products::lib_exported("libthread_db.so.1", "td_init");
    thread_db_harness();
}
/// §22.10: `td_log` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_log() {
    products::lib_exported("libthread_db.so.1", "td_log");
    thread_db_harness();
}
/// §22.10: `td_symbol_list` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_symbol_list() {
    products::lib_exported("libthread_db.so.1", "td_symbol_list");
    thread_db_harness();
}
/// §22.10: `td_ta_clear_event` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_clear_event() {
    products::lib_exported("libthread_db.so.1", "td_ta_clear_event");
    thread_db_harness();
}
/// §22.10: `td_ta_delete` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_delete() {
    products::lib_exported("libthread_db.so.1", "td_ta_delete");
    thread_db_harness();
}
/// §22.10: `td_ta_enable_stats` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_enable_stats() {
    products::lib_exported("libthread_db.so.1", "td_ta_enable_stats");
    thread_db_harness();
}
/// §22.10: `td_ta_event_addr` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_event_addr() {
    products::lib_exported("libthread_db.so.1", "td_ta_event_addr");
    thread_db_harness();
}
/// §22.10: `td_ta_event_getmsg` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_event_getmsg() {
    products::lib_exported("libthread_db.so.1", "td_ta_event_getmsg");
    thread_db_harness();
}
/// §22.10: `td_ta_get_nthreads` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_get_nthreads() {
    products::lib_exported("libthread_db.so.1", "td_ta_get_nthreads");
    thread_db_harness();
}
/// §22.10: `td_ta_get_ph` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_get_ph() {
    products::lib_exported("libthread_db.so.1", "td_ta_get_ph");
    thread_db_harness();
}
/// §22.10: `td_ta_get_stats` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_get_stats() {
    products::lib_exported("libthread_db.so.1", "td_ta_get_stats");
    thread_db_harness();
}
/// §22.10: `td_ta_map_id2thr` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_map_id2thr() {
    products::lib_exported("libthread_db.so.1", "td_ta_map_id2thr");
    thread_db_harness();
}
/// §22.10: `td_ta_map_lwp2thr` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_map_lwp2thr() {
    products::lib_exported("libthread_db.so.1", "td_ta_map_lwp2thr");
    thread_db_harness();
}
/// §22.10: `td_ta_new` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_new() {
    products::lib_exported("libthread_db.so.1", "td_ta_new");
    thread_db_harness();
}
/// §22.10: `td_ta_reset_stats` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_reset_stats() {
    products::lib_exported("libthread_db.so.1", "td_ta_reset_stats");
    thread_db_harness();
}
/// §22.10: `td_ta_set_event` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_set_event() {
    products::lib_exported("libthread_db.so.1", "td_ta_set_event");
    thread_db_harness();
}
/// §22.10: `td_ta_setconcurrency` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_setconcurrency() {
    products::lib_exported("libthread_db.so.1", "td_ta_setconcurrency");
    thread_db_harness();
}
/// §22.10: `td_ta_thr_iter` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_thr_iter() {
    products::lib_exported("libthread_db.so.1", "td_ta_thr_iter");
    thread_db_harness();
}
/// §22.10: `td_ta_tsd_iter` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_ta_tsd_iter() {
    products::lib_exported("libthread_db.so.1", "td_ta_tsd_iter");
    thread_db_harness();
}
/// §22.10: `td_thr_clear_event` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_clear_event() {
    products::lib_exported("libthread_db.so.1", "td_thr_clear_event");
    thread_db_harness();
}
/// §22.10: `td_thr_dbresume` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_dbresume() {
    products::lib_exported("libthread_db.so.1", "td_thr_dbresume");
    thread_db_harness();
}
/// §22.10: `td_thr_dbsuspend` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_dbsuspend() {
    products::lib_exported("libthread_db.so.1", "td_thr_dbsuspend");
    thread_db_harness();
}
/// §22.10: `td_thr_event_enable` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_event_enable() {
    products::lib_exported("libthread_db.so.1", "td_thr_event_enable");
    thread_db_harness();
}
/// §22.10: `td_thr_event_getmsg` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_event_getmsg() {
    products::lib_exported("libthread_db.so.1", "td_thr_event_getmsg");
    thread_db_harness();
}
/// §22.10: `td_thr_get_info` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_get_info() {
    products::lib_exported("libthread_db.so.1", "td_thr_get_info");
    thread_db_harness();
}
/// §22.10: `td_thr_getfpregs` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_getfpregs() {
    products::lib_exported("libthread_db.so.1", "td_thr_getfpregs");
    thread_db_harness();
}
/// §22.10: `td_thr_getgregs` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_getgregs() {
    products::lib_exported("libthread_db.so.1", "td_thr_getgregs");
    thread_db_harness();
}
/// §22.10: `td_thr_getxregs` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_getxregs() {
    products::lib_exported("libthread_db.so.1", "td_thr_getxregs");
    thread_db_harness();
}
/// §22.10: `td_thr_getxregsize` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_getxregsize() {
    products::lib_exported("libthread_db.so.1", "td_thr_getxregsize");
    thread_db_harness();
}
/// §22.10: `td_thr_set_event` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_set_event() {
    products::lib_exported("libthread_db.so.1", "td_thr_set_event");
    thread_db_harness();
}
/// §22.10: `td_thr_setfpregs` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_setfpregs() {
    products::lib_exported("libthread_db.so.1", "td_thr_setfpregs");
    thread_db_harness();
}
/// §22.10: `td_thr_setgregs` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_setgregs() {
    products::lib_exported("libthread_db.so.1", "td_thr_setgregs");
    thread_db_harness();
}
/// §22.10: `td_thr_setprio` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_setprio() {
    products::lib_exported("libthread_db.so.1", "td_thr_setprio");
    thread_db_harness();
}
/// §22.10: `td_thr_setsigpending` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_setsigpending() {
    products::lib_exported("libthread_db.so.1", "td_thr_setsigpending");
    thread_db_harness();
}
/// §22.10: `td_thr_setxregs` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_setxregs() {
    products::lib_exported("libthread_db.so.1", "td_thr_setxregs");
    thread_db_harness();
}
/// §22.10: `td_thr_sigsetmask` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_sigsetmask() {
    products::lib_exported("libthread_db.so.1", "td_thr_sigsetmask");
    thread_db_harness();
}
/// §22.10: `td_thr_tls_get_addr` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_tls_get_addr() {
    products::lib_exported("libthread_db.so.1", "td_thr_tls_get_addr");
    thread_db_harness();
}
/// §22.10: `td_thr_tlsbase` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_tlsbase() {
    products::lib_exported("libthread_db.so.1", "td_thr_tlsbase");
    thread_db_harness();
}
/// §22.10: `td_thr_tsd` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_tsd() {
    products::lib_exported("libthread_db.so.1", "td_thr_tsd");
    thread_db_harness();
}
/// §22.10: `td_thr_validate` exported by `libthread_db.so.1` at its default version and exercised by the debugger harness.
#[test]
fn sym_td_thr_validate() {
    products::lib_exported("libthread_db.so.1", "td_thr_validate");
    thread_db_harness();
}
#[test]
fn sym_thrd_create() {
    exported("thrd_create");
    conformance(&["s22_lifecycle", "s22_sync"]);
}
#[test]
fn sym_thrd_current() {
    exported("thrd_current");
    conformance(&["s22_lifecycle"]);
}
#[test]
fn sym_thrd_detach() {
    exported("thrd_detach");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_thrd_equal() {
    equal_check();
    exported("thrd_equal");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_thrd_exit() {
    exported("thrd_exit");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_thrd_join() {
    exported("thrd_join");
    conformance(&["s22_lifecycle", "s22_sync"]);
}
#[test]
fn sym_thrd_sleep() {
    exported("thrd_sleep");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_thrd_yield() {
    exported("thrd_yield");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_tss_create() {
    exported("tss_create");
    conformance(&["s22_sync"]);
}
#[test]
fn sym_tss_delete() {
    exported("tss_delete");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_tss_get() {
    exported("tss_get");
    conformance(&["s22_symbols"]);
}
#[test]
fn sym_tss_set() {
    exported("tss_set");
    conformance(&["s22_sync"]);
}
