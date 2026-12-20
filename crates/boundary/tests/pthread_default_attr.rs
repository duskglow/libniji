//! Concurrency regression tests for process-wide default thread attributes
//! (`pthread_setattr_default_np`, `pthread_getattr_default_np`, `pthread_create(NULL, ...)`,
//! `thrd_create`, and `fork` under contention; spec §22.1, §22.2, §18.2).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    missing_docs,
    reason = "test assertions"
)]

use core::ffi::{c_int, c_void};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::{Acquire, Relaxed, Release, SeqCst}};
use std::sync::{Arc, Barrier, Mutex};

use niji_abi::layout::{cpu_set_t, pthread_attr_t, pthread_t, sigset_t, thrd_t};
use niji_boundary::fork;
use niji_boundary::posix::s22_threads as t;
use niji_boundary::sys::CSys;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::SIGKILL;

static SERIAL: Mutex<()> = Mutex::new(());
static ALLOWED_MASK: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
static WORKER_OK: AtomicUsize = AtomicUsize::new(0);
static WORKER_BAD: AtomicUsize = AtomicUsize::new(0);

const STACK_A: usize = 256 * 1024;
const STACK_B: usize = 512 * 1024;
const STACK_C: usize = 384 * 1024;
const GUARD_A: usize = 8192;
const GUARD_B: usize = 16384;
const GUARD_C: usize = 4096;
const SIG_A_BIT: u64 = 1 << 9;
const SIG_B_BIT: u64 = 1 << 11;
const NO_SIGMASK: c_int = -1;

fn init_attr() -> pthread_attr_t {
    let mut a = pthread_attr_t { __size: [0; 56] };
    assert_eq!(t::pthread_attr_init(&mut a), 0);
    a
}

struct DefaultRestore(pthread_attr_t);

impl DefaultRestore {
    fn save() -> Self {
        let mut saved = pthread_attr_t { __size: [0; 56] };
        assert_eq!(t::pthread_getattr_default_np(&mut saved), 0);
        Self(saved)
    }
}

impl Drop for DefaultRestore {
    fn drop(&mut self) {
        let _ = t::pthread_setattr_default_np(&self.0);
        let _ = t::pthread_attr_destroy(&mut self.0);
    }
}

fn allowed_cpus() -> (usize, usize) {
    let mut raw = [0u8; 128];
    let n = CSys.sched_getaffinity(0, &mut raw).expect("sched_getaffinity");
    for (i, chunk) in raw.as_chunks::<8>().0.iter().enumerate() {
        ALLOWED_MASK[i].store(usize::from_ne_bytes(*chunk), Release);
    }
    let mut first = None;
    let mut second = None;
    for cpu in 0..(n * 8).min(1024) {
        if (raw[cpu / 8] & (1u8 << (cpu % 8))) != 0 {
            if first.is_none() {
                first = Some(cpu);
            } else if second.is_none() {
                second = Some(cpu);
                break;
            }
        }
    }
    let a = first.expect("at least one allowed CPU");
    (a, second.unwrap_or(a))
}

fn make_profile(
    stack: usize,
    guard: usize,
    detach: c_int,
    sigbit: Option<u64>,
    affinity: Option<&[u8]>,
) -> pthread_attr_t {
    let mut a = init_attr();
    assert_eq!(t::pthread_attr_setstacksize(&mut a, stack), 0);
    assert_eq!(t::pthread_attr_setguardsize(&mut a, guard), 0);
    assert_eq!(t::pthread_attr_setdetachstate(&mut a, detach), 0);
    if let Some(bit) = sigbit {
        let mut s = sigset_t { __val: [0; 16] };
        s.__val[0] = bit;
        assert_eq!(t::pthread_attr_setsigmask_np(&mut a, Some(&s)), 0);
    }
    if let Some(mask) = affinity {
        assert_eq!(t::pthread_attr_setaffinity_np(&mut a, mask.len(), mask.as_ptr().cast::<cpu_set_t>()), 0);
    }
    a
}

/// Validate that `got` matches one of the three coherent profiles (A, B, or C).
/// Returns 0 if coherent, or a non-zero error code (safe to call in a forked child).
fn check_coherent(got: &pthread_attr_t, cpu_a: usize, cpu_b: usize, detach_b: c_int) -> i32 {
    let mut sz = 0usize;
    let mut guard = 0usize;
    let mut detach = -1;
    let mut sig = sigset_t { __val: [0; 16] };
    let mut aff = [0u8; 256];
    if t::pthread_attr_getstacksize(got, Some(&mut sz)) != 0 {
        return 10;
    }
    if t::pthread_attr_getguardsize(got, Some(&mut guard)) != 0 {
        return 11;
    }
    if t::pthread_attr_getdetachstate(got, Some(&mut detach)) != 0 {
        return 12;
    }
    let sig_rc = t::pthread_attr_getsigmask_np(got, Some(&mut sig));
    if t::pthread_attr_getaffinity_np(got, aff.len(), aff.as_mut_ptr().cast::<cpu_set_t>()) != 0 {
        return 13;
    }
    match sz {
        STACK_A => {
            if guard != GUARD_A || detach != 0 || sig_rc != 0 || sig.__val[0] != SIG_A_BIT {
                return 20;
            }
            for (i, &b) in aff.iter().enumerate() {
                let want = if i == cpu_a / 8 { 1u8 << (cpu_a % 8) } else { 0 };
                if b != want {
                    return 21;
                }
            }
            0
        }
        STACK_B => {
            if guard != GUARD_B || detach != detach_b || sig_rc != 0 || sig.__val[0] != SIG_B_BIT {
                return 30;
            }
            for (i, &b) in aff.iter().enumerate() {
                let want = if i == cpu_b / 8 { 1u8 << (cpu_b % 8) } else { 0 };
                if b != want {
                    return 31;
                }
            }
            0
        }
        STACK_C => {
            if guard != GUARD_C || detach != 0 || sig_rc != NO_SIGMASK {
                return 40;
            }
            if aff.iter().any(|&b| b != 0xff) {
                return 41;
            }
            0
        }
        _ => 50,
    }
}

extern "C" fn verify_thread_affinity(_: *mut c_void) -> *mut c_void {
    let mut got = [0u8; 128];
    let ok = match CSys.sched_getaffinity(0, &mut got) {
        Ok(n) if n > 0 => {
            let mut any = false;
            let mut subset = true;
            for (i, chunk) in got.as_chunks::<8>().0.iter().enumerate() {
                let v = usize::from_ne_bytes(*chunk);
                let allow = ALLOWED_MASK[i].load(Acquire);
                if v != 0 {
                    any = true;
                }
                if (v & !allow) != 0 {
                    subset = false;
                }
            }
            any && subset
        }
        _ => false,
    };
    if ok {
        WORKER_OK.fetch_add(1, Relaxed);
        core::ptr::without_provenance_mut(1)
    } else {
        WORKER_BAD.fetch_add(1, Relaxed);
        core::ptr::null_mut()
    }
}

extern "C" fn verify_c11_affinity(arg: *mut c_void) -> c_int {
    if verify_thread_affinity(arg).is_null() { 0 } else { 1 }
}

fn reap_with_guard(pid: i32) -> (i32, i32) {
    for _ in 0..5000 {
        match CSys.wait4(pid, 1, None) {
            Ok((got, st)) if got == pid => return (st.wrapping_shr(8) & 0xff, st & 0x7f),
            Ok(_) => std::thread::sleep(core::time::Duration::from_millis(2)),
            Err(niji_kernel::errno::Errno::EINTR) => continue,
            Err(_) => break,
        }
    }
    let _ = CSys.kill(pid, SIGKILL);
    let (_, st) = CSys.wait4(pid, 0, None).unwrap_or((0, 0x7f));
    (st.wrapping_shr(8) & 0xff, st & 0x7f)
}

/// Clauses: s22_2_c_1: concurrent `pthread_setattr_default_np` and `pthread_getattr_default_np`
/// with 128 B, 256 B, and unset affinity masks observe only coherent snapshots and never corrupt
/// or double-free callers' private affinity buffers.
#[test]
fn concurrent_setattr_getattr_with_affinity_no_torn_reads_or_double_free() {
    let _g = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    niji_rt::thread::mode::leave();
    let _restore = DefaultRestore::save();
    let (cpu_a, cpu_b) = allowed_cpus();

    let mut mask_a = [0u8; 128];
    mask_a[cpu_a / 8] = 1u8 << (cpu_a % 8);
    let mut mask_b = [0u8; 256];
    mask_b[cpu_b / 8] = 1u8 << (cpu_b % 8);

    let mut init = make_profile(STACK_A, GUARD_A, 0, Some(SIG_A_BIT), Some(&mask_a));
    assert_eq!(t::pthread_setattr_default_np(&init), 0);
    assert_eq!(t::pthread_attr_destroy(&mut init), 0);

    let stop = Arc::new(AtomicBool::new(false));
    let bar = Arc::new(Barrier::new(6));

    let mut writers = Vec::new();
    for id in 0..3usize {
        let bar = bar.clone();
        let stop = stop.clone();
        writers.push(std::thread::spawn(move || {
            let mut pa = make_profile(STACK_A, GUARD_A, 0, Some(SIG_A_BIT), Some(&mask_a));
            let mut pb = make_profile(STACK_B, GUARD_B, 1, Some(SIG_B_BIT), Some(&mask_b));
            let mut pc = make_profile(STACK_C, GUARD_C, 0, None, None);
            bar.wait();
            for step in 0..600usize {
                let p = match (step + id) % 3 {
                    0 => &pa,
                    1 => &pb,
                    _ => &pc,
                };
                assert_eq!(t::pthread_setattr_default_np(p), 0);
            }
            // Verify each writer's private affinity buffers survived untouched before destroy.
            let mut out = [0u8; 256];
            assert_eq!(t::pthread_attr_getaffinity_np(&pa, out.len(), out.as_mut_ptr().cast()), 0);
            assert_eq!(out[..128], mask_a);
            assert_eq!(t::pthread_attr_getaffinity_np(&pb, out.len(), out.as_mut_ptr().cast()), 0);
            assert_eq!(out, mask_b);
            assert_eq!(t::pthread_attr_destroy(&mut pa), 0);
            assert_eq!(t::pthread_attr_destroy(&mut pb), 0);
            assert_eq!(t::pthread_attr_destroy(&mut pc), 0);
            if id == 0 {
                stop.store(true, SeqCst);
            }
        }));
    }

    let mut readers = Vec::new();
    for _ in 0..3 {
        let bar = bar.clone();
        let stop = stop.clone();
        readers.push(std::thread::spawn(move || {
            bar.wait();
            let mut reads = 0usize;
            while !stop.load(SeqCst) || reads < 300 {
                let mut got = pthread_attr_t { __size: [0; 56] };
                assert_eq!(t::pthread_getattr_default_np(&mut got), 0);
                let rc = check_coherent(&got, cpu_a, cpu_b, 1);
                assert_eq!(rc, 0, "torn default attribute snapshot (code {rc})");
                assert_eq!(t::pthread_attr_destroy(&mut got), 0);
                reads += 1;
            }
        }));
    }

    for w in writers {
        w.join().expect("writer panicked");
    }
    stop.store(true, SeqCst);
    for r in readers {
        r.join().expect("reader panicked");
    }
}

/// Clauses: s22_1_c_1, s22_2_c_1: concurrent `pthread_setattr_default_np` with affinity masks
/// and `pthread_create(NULL, ...)` / `thrd_create` never hits UAF during child start handshake.
#[test]
fn concurrent_setattr_with_pthread_create_and_thrd_create() {
    let _g = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    niji_rt::thread::mode::leave();
    let _restore = DefaultRestore::save();
    let (cpu_a, cpu_b) = allowed_cpus();
    WORKER_OK.store(0, SeqCst);
    WORKER_BAD.store(0, SeqCst);

    let mut mask_a = [0u8; 128];
    mask_a[cpu_a / 8] = 1u8 << (cpu_a % 8);
    let mut mask_b = [0u8; 256];
    mask_b[cpu_b / 8] = 1u8 << (cpu_b % 8);

    let mut init = make_profile(STACK_A, GUARD_A, 0, Some(SIG_A_BIT), Some(&mask_a));
    assert_eq!(t::pthread_setattr_default_np(&init), 0);
    assert_eq!(t::pthread_attr_destroy(&mut init), 0);

    let stop = Arc::new(AtomicBool::new(false));
    let bar = Arc::new(Barrier::new(3));

    let mut writers = Vec::new();
    for id in 0..2usize {
        let stop = stop.clone();
        let bar = bar.clone();
        writers.push(std::thread::spawn(move || {
            let mut pa = make_profile(STACK_A, GUARD_A, 0, Some(SIG_A_BIT), Some(&mask_a));
            let mut pb = make_profile(STACK_B, GUARD_B, 0, Some(SIG_B_BIT), Some(&mask_b));
            let mut pc = make_profile(STACK_C, GUARD_C, 0, None, None);
            bar.wait();
            let mut step = id;
            while !stop.load(SeqCst) {
                let p = match step % 3 {
                    0 => &pa,
                    1 => &pb,
                    _ => &pc,
                };
                assert_eq!(t::pthread_setattr_default_np(p), 0);
                step += 1;
            }
            assert_eq!(t::pthread_attr_destroy(&mut pa), 0);
            assert_eq!(t::pthread_attr_destroy(&mut pb), 0);
            assert_eq!(t::pthread_attr_destroy(&mut pc), 0);
        }));
    }

    bar.wait();
    for i in 0..80usize {
        if i % 2 == 0 {
            let mut tid = pthread_t(0);
            assert_eq!(
                t::pthread_create(
                    Some(&mut tid),
                    core::ptr::null(),
                    verify_thread_affinity as extern "C" fn(*mut c_void) -> *mut c_void as usize,
                    core::ptr::null_mut(),
                ),
                0,
                "pthread_create(NULL) failed at iteration {i}"
            );
            let mut ret = core::ptr::null_mut();
            assert_eq!(t::pthread_join(tid, Some(&mut ret)), 0);
            assert_eq!(ret.expose_provenance(), 1);
        } else {
            let mut ctid = thrd_t(0);
            assert_eq!(
                t::thrd_create(
                    Some(&mut ctid),
                    verify_c11_affinity as extern "C" fn(*mut c_void) -> c_int as usize,
                    core::ptr::null_mut(),
                ),
                0,
                "thrd_create failed at iteration {i}"
            );
            let mut cres = 0;
            assert_eq!(t::thrd_join(ctid, Some(&mut cres)), 0);
            assert_eq!(cres, 1);
        }
    }
    stop.store(true, SeqCst);
    for w in writers {
        w.join().expect("writer panicked");
    }
    assert_eq!(WORKER_BAD.load(SeqCst), 0);
    assert_eq!(WORKER_OK.load(SeqCst), 80);
}

/// Clauses: s18_2_c_1_3, s22_2_c_1 (D-18.6): `fork` under concurrent `pthread_setattr_default_np`
/// contention delivers a coherent, unlocked `DEFAULT_ATTR` in every child.
#[test]
fn concurrent_setattr_with_fork_preserves_coherent_defaults() {
    let _g = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    niji_rt::thread::mode::leave();
    let _restore = DefaultRestore::save();
    let (cpu_a, cpu_b) = allowed_cpus();

    let mut mask_a = [0u8; 128];
    mask_a[cpu_a / 8] = 1u8 << (cpu_a % 8);
    let mut mask_b = [0u8; 256];
    mask_b[cpu_b / 8] = 1u8 << (cpu_b % 8);

    let mut child_update = make_profile(STACK_A, GUARD_A, 0, Some(SIG_A_BIT), Some(&mask_a));
    assert_eq!(t::pthread_setattr_default_np(&child_update), 0);

    let stop = Arc::new(AtomicBool::new(false));
    let ready = Arc::new(Barrier::new(3));
    let mut workers = Vec::new();
    for id in 0..2usize {
        let stop = stop.clone();
        let ready = ready.clone();
        workers.push(std::thread::spawn(move || {
            let mut pa = make_profile(STACK_A, GUARD_A, 0, Some(SIG_A_BIT), Some(&mask_a));
            let mut pb = make_profile(STACK_B, GUARD_B, 0, Some(SIG_B_BIT), Some(&mask_b));
            let mut pc = make_profile(STACK_C, GUARD_C, 0, None, None);
            ready.wait();
            let mut step = id;
            while !stop.load(SeqCst) {
                let p = match step % 3 {
                    0 => &pa,
                    1 => &pb,
                    _ => &pc,
                };
                assert_eq!(t::pthread_setattr_default_np(p), 0);
                step += 1;
            }
            assert_eq!(t::pthread_attr_destroy(&mut pa), 0);
            assert_eq!(t::pthread_attr_destroy(&mut pb), 0);
            assert_eq!(t::pthread_attr_destroy(&mut pc), 0);
        }));
    }

    ready.wait();
    for _ in 0..10 {
        let pid = fork::fork().expect("fork");
        if pid == 0 {
            let mut got = pthread_attr_t { __size: [0; 56] };
            if t::pthread_getattr_default_np(&mut got) != 0 {
                CSys.exit_group(1);
            }
            let rc = check_coherent(&got, cpu_a, cpu_b, 0);
            if rc != 0 {
                CSys.exit_group(rc);
            }
            if t::pthread_attr_destroy(&mut got) != 0 {
                CSys.exit_group(2);
            }
            if t::pthread_setattr_default_np(&child_update) != 0 {
                CSys.exit_group(3);
            }
            CSys.exit_group(0);
        }
        assert_eq!(reap_with_guard(pid), (0, 0), "fork child failed under DEFAULT_ATTR contention");
    }

    stop.store(true, SeqCst);
    for w in workers {
        w.join().expect("worker panicked");
    }
    assert_eq!(t::pthread_attr_destroy(&mut child_update), 0);
}
