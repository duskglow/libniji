// Specified from spec §22 (phase 6); libthread_db (§22.10) is phase 14, the compat condition
// variable (§22.5) phase 15.
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Clause tests for spec §22 (67 clauses).

#![allow(clippy::unwrap_used, missing_docs)]


/// Build and run C conformance programs against the products (`conformance/run.sh`).
fn conformance(names: &[&str]) {
    static RUNNER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = RUNNER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let products = ["target/niji/libc.a", "target/niji/niji-crt1.o"];
    assert!(products.iter().all(|p| root.join(p).exists()), "the products are missing: run `cargo xtask so` (`cargo xtask test` does)");
    let o = std::process::Command::new("sh").arg(root.join("conformance/run.sh")).args(names).output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

/// §22 Notes: Since 2.34 all of `libpthread` is in `libc.so.6`. `libpthread.so.0` remains as an empty placeholder (⚑ COMPAT).
#[test]
fn s22_n_1() {
    // The products ship libpthread placeholders: -lpthread and DT_NEEDED libpthread.so.0 resolve.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    conformance(&["s22_lifecycle"]);
    for p in ["target/niji/libpthread.so.0", "target/niji/libpthread.a"] {
        assert!(root.join(p).exists(), "{p} is built by `cargo xtask so`");
    }
    let o = std::process::Command::new("readelf").arg("-d").arg(root.join("target/niji/libpthread.so.0")).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("[libpthread.so.0]"), "its soname");
    // D-27.9: it forwards to libc.so.6; its exports and version nodes are checked against
    // versions.tsv by `cargo xtask so` (placeholders.rs).
    assert!(text.contains("Shared library: [libc.so.6]"), "DT_NEEDED libc.so.6");
}

/// §22 Notes (s22_n_1) and the other placeholders (D-27.9, design §16; no spec clause names
/// libdl/librt/libutil/libanl): a program linked with `-lpthread -ldl -lrt -lutil -lanl` links and
/// runs statically; linked dynamically against `libc.so.6` it links and needs each placeholder.
#[test]
fn s22_n_1_placeholders_link() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = root.join("target/niji");
    assert!(lib.join("libc.a").exists() && lib.join("libc.so.6").exists(), "the products are missing: run `cargo xtask so`");
    let dir = std::env::temp_dir().join(format!("niji-s22-n-1-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("p.c");
    std::fs::write(&src, "#include <pthread.h>\n#include <stdio.h>\n#include <time.h>\nint main(void) {\n  struct timespec t;\n  if (pthread_self() == 0 || clock_gettime(CLOCK_MONOTONIC, &t) != 0) return 1;\n  puts(\"placeholders ok\");\n  return 0;\n}\n").unwrap();
    let libs = ["-lpthread", "-ldl", "-lrt", "-lutil", "-lanl"];
    let cc = |args: &[&std::ffi::OsStr]| {
        let o = std::process::Command::new("cc").args(args).output().unwrap();
        assert!(o.status.success(), "cc {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    };
    let stat = dir.join("static");
    let crt1 = lib.join("niji-crt1.o");
    let libc_a = lib.join("libc.a");
    let lflag = format!("-L{}", lib.display());
    let mut a: Vec<&std::ffi::OsStr> = vec!["-static".as_ref(), "-nostdlib".as_ref(), "-fno-builtin".as_ref(), "-o".as_ref(), stat.as_os_str(), crt1.as_os_str(), src.as_os_str(), lflag.as_ref()];
    a.extend(libs.iter().map(std::ffi::OsStr::new));
    a.extend([libc_a.as_os_str(), "-lgcc".as_ref()]);
    cc(&a);
    let o = std::process::Command::new(&stat).output().unwrap();
    assert!(o.status.success() && o.stdout == b"placeholders ok\n", "the static program: {o:?}");
    // Dynamically: by file name (`-l:<soname>`), so the host's libraries are never picked.
    let dynp = dir.join("dynamic");
    let named: Vec<String> = ["libpthread.so.0", "libdl.so.2", "librt.so.1", "libutil.so.1", "libanl.so.1"].iter().map(|s| format!("-l:{s}")).collect();
    let libc_so = lib.join("libc.so.6");
    let mut a: Vec<&std::ffi::OsStr> = vec!["-nostdlib".as_ref(), "-fno-builtin".as_ref(), "-o".as_ref(), dynp.as_os_str(), crt1.as_os_str(), src.as_os_str(), lflag.as_ref(), "-Wl,--no-as-needed".as_ref()];
    a.extend(named.iter().map(std::ffi::OsStr::new));
    a.extend([libc_so.as_os_str(), "-lgcc".as_ref()]);
    cc(&a);
    let o = std::process::Command::new("readelf").arg("-d").arg(&dynp).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    for so in ["libpthread.so.0", "libdl.so.2", "librt.so.1", "libutil.so.1", "libanl.so.1", "libc.so.6"] {
        assert!(text.contains(&format!("Shared library: [{so}]")), "the dynamic program needs {so}:\n{text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
/// §22 Notes: Pthread functions return **error numbers** and do not set `errno` (C0.1). The exceptions are `sem_*`, which use `errno`.
#[test]
fn s22_n_2() {
    // s22_errno: a table of failing pthread calls returns the error number with an errno sentinel
    // left in place; sem_trywait reports EAGAIN through errno.
    conformance(&["s22_errno", "s22_more", "s22_sync"]);
}
/// §22 Notes: **Kernel (section-wide).** Thread synchronization rests on one primitive, the **futex** (`futex`/`futex_time64`), with operations `FUTEX_WAIT`, `FUTEX_WAKE`, `FUTEX_WAIT_BITSET` (absolute timeouts on 
#[test]
fn s22_n_3() {
    conformance(&["s22_sync", "s22_lifecycle"]);
}
/// §22.1 Contract: **`pthread_create(&t, attr, fn, arg)`** starts a new thread in the process running `fn(arg)`. The new thread inherits the creator's signal mask (unless set by attribute), its floating-point environmen
#[test]
fn s22_1_c_1() {
    conformance(&["s22_lifecycle", "s22_more"]);
}
/// §22.1 Contract: **`pthread_exit(v)`** terminates the calling thread. It runs cancellation cleanup handlers, then TLS destructors (§22.6), then makes `v` available to `join`. When the last thread exits, the process ex
#[test]
fn s22_1_c_2() {
    conformance(&["s22_cancel", "s22_last_exit"]);
}
/// §22.1 Contract: **`pthread_join(t, &v)`** waits for `t` to terminate and releases it. The `_np` forms try, time out (on `CLOCK_REALTIME`), or time out on a chosen clock.
#[test]
fn s22_1_c_3() {
    conformance(&["s22_lifecycle"]);
}
/// §22.1 Contract: **`pthread_detach(t)`** means `t`'s resources are released at termination without a join.
#[test]
fn s22_1_c_4() {
    conformance(&["s22_lifecycle"]);
}
/// §22.1 Contract: **`pthread_self`/`pthread_equal`** identify threads. `pthread_t` values of terminated and released threads may be reused.
#[test]
fn s22_1_c_5() {
    conformance(&["s22_lifecycle"]);
}
/// §22.1 Contract: **The C11 `thrd_*` functions** have the same semantics with C11 result codes (`thrd_success`, `thrd_nomem`, `thrd_timedout`, `thrd_busy`, `thrd_error`). `thrd_sleep` returns -1 on interruption (with t
#[test]
fn s22_1_c_6() {
    conformance(&["s22_lifecycle", "s22_sync"]);
}
/// §22.1 Contract: **`__libc_single_threaded`** (2.32) is a `char` that is non-zero while the process has never created a thread. Libraries use it to skip atomic operations.
#[test]
fn s22_1_c_7() {
    conformance(&["s22_lifecycle"]);
}
/// §22.1 Failure: `EAGAIN`: thread or memory limits.
#[test]
fn s22_1_f_1() {
    conformance(&["s22_more"]);
}
/// §22.1 Failure: `EINVAL`: a bad attribute.
#[test]
fn s22_1_f_2() {
    conformance(&["s22_lifecycle"]);
}
/// §22.1 Failure: `EPERM`: a scheduling policy that is not permitted.
#[test]
fn s22_1_f_3() {
    conformance(&["s22_more"]);
}
/// §22.1 Failure: `EDEADLK`: joining self or a join cycle.
#[test]
fn s22_1_f_4() {
    conformance(&["s22_lifecycle", "s22_more"]);
}
/// §22.1 Failure: `ESRCH`/`EINVAL`: the thread is not joinable. Joining a detached thread, or joining twice, is undefined behaviour.
#[test]
fn s22_1_f_5() {
    // Joining a detached thread is reported as EINVAL.
    conformance(&["s22_more"]);
}
/// §22.2 Contract: Build an attribute object that controls a new thread's:
#[test]
fn s22_2_c_0() {
    conformance(&["s22_lifecycle", "s22_more"]);
}
/// §22.2 Contract: detached state;
#[test]
fn s22_2_c_1() {
    conformance(&["s22_lifecycle"]);
}
/// §22.2 Contract: stack: size (at least `PTHREAD_STACK_MIN`, which since 2.34 is `sysconf(_SC_THREAD_STACK_MIN)` and not a constant), a caller-provided stack, and the guard size (rounded to pages; 0 disables the guard)
#[test]
fn s22_2_c_2() {
    conformance(&["s22_lifecycle"]);
}
/// §22.2 Contract: scheduling: policy and parameters, inherited or explicit. Only `PTHREAD_SCOPE_SYSTEM` is supported, and `PROCESS` gives `ENOTSUP`.
#[test]
fn s22_2_c_3() {
    conformance(&["s22_lifecycle", "s22_more"]);
}
/// §22.2 Contract: CPU affinity and initial signal mask. `pthread_getattr_np(t, &a)` returns the *actual* attributes of a running thread, including its stack bounds. For the main thread, these come from `/proc/self/maps
#[test]
fn s22_2_c_4() {
    // A new thread's reported stack: its size, writable range, no guard or TLS block (D-22.32).
    conformance(&["s22_lifecycle", "s22_more", "s22_stack_bounds", "s22_stack_bounds_a128", "s22_stack_bounds_dyn"]);
    // Its policy and priority: the record kept per thread, no system call (D-22.35).
    conformance(&["s22_sched_record", "s22_sched_record_dyn"]);
    // A sched_getaffinity answering ENOSYS still gives 0, the stack and an unset affinity;
    // EPERM is returned (D-22.40).
    conformance(&["s22_getattr_affinity", "s22_getattr_affinity_dyn"]);
}
/// §22.2 Guarantees: The `RLIMIT_STACK` soft limit at startup (8 MiB typically), or 2 MiB if that is unlimited.
#[test]
fn s22_2_g_0() {
    // "At startup": the size is taken by the start code (D-22.31), so under a seccomp filter that
    // kills prlimit64, getrlimit and setrlimit, default-attribute threads and the default
    // attributes still work, and a later setrlimit leaves the default as it was
    // (`stack_sandbox.h`: s22_more after the static start, s22_stack_sandbox after the dynamic
    // one, on the reference and on libniji).
    conformance(&["s22_more", "s22_stack_sandbox"]);
}
/// §22.3 Contract: Request that a target thread terminate.
#[test]
fn s22_3_c_0() {
    conformance(&["s22_cancel"]);
}
/// §22.3 Contract: In the **deferred** mode (the default), the target acts on the request at the next cancellation point (C0.2), or at `pthread_testcancel`.
#[test]
fn s22_3_c_1() {
    conformance(&["s22_cancel", "s22_cancel_points"]);
}
/// §22.3 Contract: In the **asynchronous** mode, the target acts at any instruction. Only async-cancel-safe code may run with this enabled.
#[test]
fn s22_3_c_2() {
    // Asynchronous requests act at the next safe point outside libniji code (D-22.11).
    conformance(&["s22_cancel"]);
}
/// §22.3 Contract: **Cancellation state** may be disabled, in which case requests stay pending.
#[test]
fn s22_3_c_3() {
    conformance(&["s22_cancel"]);
}
/// §22.3 Contract: **Acting on cancellation** runs the cleanup handlers in LIFO order and TLS destructors. In C++, it unwinds the stack with a forced unwind (`abi::__forced_unwind`). The thread then exits with `PTHREAD_
#[test]
fn s22_3_c_4() {
    // C cleanup handlers and TLS destructors in a static program; the C++ forced unwind of a
    // dynamic program is crates/products/tests/runtime/forced_unwind_products.rs (D-22.19).
    conformance(&["s22_cancel"]);
}
/// §22.3 Guarantees: If a cancellation point is cancelled *before* the underlying syscall had a side effect, the side effect did not happen. For `close`, the descriptor is still closed (⚑ KERN). For `read`/`write` cancell
#[test]
fn s22_3_g_0() {
    // Before or after the side effect, never between (s22_cancel_race).
    conformance(&["s22_cancel", "s22_more", "s22_cancel_race"]);
}
/// §22.4 Contract: Mutual exclusion. At most one thread owns a mutex.
#[test]
fn s22_4_c_0() {
    conformance(&["s22_sync"]);
}
/// §22.4 Contract: **Types:** `NORMAL` (self-deadlock on relock), `ERRORCHECK` (`EDEADLK` on relock, `EPERM` on unlock by a non-owner), `RECURSIVE` (a count), and `DEFAULT` (= `NORMAL`). `PTHREAD_MUTEX_ADAPTIVE_NP` spin
#[test]
fn s22_4_c_1() {
    conformance(&["s22_sync"]);
}
/// §22.4 Contract: **Protocols:** `NONE`, `INHERIT` (priority inheritance), `PROTECT` (priority ceiling).
#[test]
fn s22_4_c_2() {
    // PRIO_PROTECT ceilings round-trip; raising a thread to the ceiling needs a real-time policy (privileged).
    conformance(&["s22_sync", "s22_more"]);
}
/// §22.4 Contract: **`pshared`:** usable across processes when the mutex is placed in shared memory.
#[test]
fn s22_4_c_3() {
    conformance(&["s22_more", "s18_fork"]);
}
/// §22.4 Contract: **Robust:** if the owner dies, the next locker gets `EOWNERDEAD` and must call `pthread_mutex_consistent`. Otherwise, after unlocking, the mutex becomes permanently `ENOTRECOVERABLE`.
#[test]
fn s22_4_c_4() {
    conformance(&["s22_sync", "s18_fork"]);
}
/// §22.4 Contract: **Timeouts:** `timedlock` is absolute on `CLOCK_REALTIME`. `clocklock` (2.30) takes the clock: `CLOCK_MONOTONIC` or `CLOCK_REALTIME`.
#[test]
fn s22_4_c_5() {
    // `s22_past_deadline`: every timed wait (mutex, mtx, condition variable, cnd, rwlock read and
    // write, semaphore, timed join) given a deadline already past, a negative tv_sec included:
    // ETIMEDOUT at once when contended, success when free.
    conformance(&["s22_sync", "s22_past_deadline"]);
}
/// §22.4 Contract: **Static initialization:** `PTHREAD_MUTEX_INITIALIZER` (all zero bytes) and the `_NP` initializers for the other types.
#[test]
fn s22_4_c_6() {
    conformance(&["s22_sync"]);
}
/// §22.4 Contract: **C11 `mtx_*`:** `mtx_plain`, `mtx_timed`, `mtx_recursive`.
#[test]
fn s22_4_c_7() {
    conformance(&["s22_sync"]);
}
/// §22.4 Failure: `EBUSY` (trylock), `ETIMEDOUT`, `EDEADLK`, `EPERM`, `EOWNERDEAD`, `ENOTRECOVERABLE`, `EINVAL`, `EAGAIN` (recursion count overflow).
#[test]
fn s22_4_f_0() {
    conformance(&["s22_sync"]);
}
/// §22.5 Contract: **Condition variables.** `wait(c, m)` atomically releases `m` and blocks until signalled, then reacquires `m`. `signal` wakes at least one waiter, and `broadcast` wakes all. Spurious wakeups are permi
#[test]
fn s22_5_c_1() {
    conformance(&["s22_sync"]);
}
/// §22.5 Contract: **Guarantee (glibc 2.25+):** a signal wakes only a waiter that blocked *before* the signal. Waiters are grouped to ensure this.
#[test]
fn s22_5_c_1_1() {
    conformance(&["s22_sync", "s22_order"]);
}
/// §22.5 Contract: ⚑ COMPAT: `pthread_cond_*@GLIBC_2.2.5` implement the pre-2.3.2 condvar ABI for
/// old binaries. `conformance/c/s22_compat_condvar.c` drives the translations behind those versions
/// (`niji_compat_pthread_cond_*`, on the old one-word object) across libniji's threads: signal
/// hands each item to one consumer, broadcast releases every waiter, timedwait meets its deadline,
/// destroy zeroes the word; a lost wakeup hangs the program until its alarm fails it (D-22.13).
#[test]
fn s22_5_c_1_2() {
    conformance(&["s22_compat_condvar"]);
}
/// §22.5 Contract: **Read-write locks.** Many readers or one writer. The preference is set by `kind_np`: `PREFER_READER` (the default; ⚑ HIST: writer starvation is possible), `PREFER_WRITER_NONRECURSIVE`. A recursive re
///
/// `conformance/c/s22_rwlock_self.c` pins what each call form returns when the caller already
/// holds the lock, in every lock configuration: the try forms `EBUSY` for a write-held lock
/// (issue #15), the blocking and timed forms `EDEADLK`, and a bad deadline `EINVAL` first.
#[test]
fn s22_5_c_2() {
    conformance(&["s22_sync", "s22_rwlock_self"]);
}
/// §22.5 Contract: **Spin locks.** Busy-waiting mutual exclusion with no blocking. **Kernel:** none.
#[test]
fn s22_5_c_3() {
    conformance(&["s22_sync"]);
}
/// §22.5 Contract: **Barriers.** Block until `count` threads have arrived. Exactly one of them receives `PTHREAD_BARRIER_SERIAL_THREAD`.
#[test]
fn s22_5_c_4() {
    conformance(&["s22_sync"]);
}
/// §22.5 Contract: **`pthread_once(&o, fn)`/`call_once`.** Run `fn` exactly once across all threads. Others wait until it completes. If `fn` is cancelled, the once object is reset.
#[test]
fn s22_5_c_5() {
    conformance(&["s22_sync", "s22_cancel"]);
}
/// §22.6 Contract: **Keys** are process-wide identifiers. Each thread has its own `void *` value per key (initially NULL), and a key may have a destructor.
#[test]
fn s22_6_c_1() {
    conformance(&["s22_lifecycle"]);
}
/// §22.6 Contract: At thread exit, destructors run for non-NULL values, repeated up to `PTHREAD_DESTRUCTOR_ITERATIONS` (4) rounds while values remain.
#[test]
fn s22_6_c_2() {
    conformance(&["s22_lifecycle", "s22_cancel", "s22_order"]);
}
/// §22.6 Contract: Keys are limited to `PTHREAD_KEYS_MAX` (1024). ⚑ ARB.
#[test]
fn s22_6_c_3() {
    // More than PTHREAD_KEYS_MAX keys are allowed (D-22.5).
    conformance(&["s22_more"]);
}
/// §22.6 Contract: **Language-level TLS** (`__thread`, `_Thread_local`, `thread_local`) gives each thread its own instance of a variable. For dynamically loaded modules, the storage is allocated lazily through `__tls_ge
#[test]
fn s22_6_c_4() {
    // Static TLS here; dynamically loaded modules (__tls_get_addr) arrive with phase 14.
    conformance(&["s22_lifecycle"]);
}
/// §22.6 Guarantees: Static TLS for the executable and initially loaded libraries is at a fixed offset from the thread pointer.
#[test]
fn s22_6_g_0() {
    conformance(&["s22_more"]);
}
/// §22.6 Failure: `pthread_setspecific` (and `tss_set`) never fails with `ENOMEM` in libniji.
#[test]
fn s22_6_f_0() {
    // Under an exhausted address space, keys inside and outside the reference's in-thread range,
    // on the initial thread and on a new thread (D-22.15).
    conformance(&["s22_key_nomem"]);
}
/// §22.7 Contract: A counting semaphore.
#[test]
fn s22_7_c_0() {
    conformance(&["s22_sync"]);
}
/// §22.7 Contract: `post` increments and wakes a waiter. It is **async-signal-safe**, the only synchronization primitive that is.
#[test]
fn s22_7_c_1() {
    conformance(&["s22_more"]);
}
/// §22.7 Contract: `wait` decrements, blocking while the count is 0. The timed forms take an absolute time.
#[test]
fn s22_7_c_2() {
    conformance(&["s22_sync"]);
}
/// §22.7 Contract: `getvalue` reports the count (glibc never reports a negative count for waiters).
#[test]
fn s22_7_c_3() {
    conformance(&["s22_sync"]);
}
/// §22.7 Contract: **Unnamed semaphores** (`sem_init`) are shared between threads or, with `pshared`, between processes.
#[test]
fn s22_7_c_4() {
    conformance(&["s22_sync", "s22_more"]);
}
/// §22.7 Contract: **Named semaphores** (`sem_open(name, O_CREAT|O_EXCL, mode, value)`) are files in `/dev/shm` named `sem.<name>`. Opening the same name twice in one process returns the same address.
#[test]
fn s22_7_c_5() {
    conformance(&["s22_sync", "s22_sem_named_many"]);
}
/// §22.7 Failure: Returns -1 with `errno`: `EAGAIN` (trywait), `ETIMEDOUT`, `EINTR`, `EINVAL`, `EOVERFLOW` (`SEM_VALUE_MAX` = `INT_MAX`), `ENOENT`, `EEXIST`, `EACCES`.
#[test]
fn s22_7_f_0() {
    conformance(&["s22_sync", "s22_more"]);
}
/// §22.8 Contract: **Naming.** Set or get a thread name of at most 15 bytes plus a terminator (⚑ KERN: `TASK_COMM_LEN` is 16). Returns `ERANGE` if too long.
#[test]
fn s22_8_c_1() {
    conformance(&["s22_lifecycle"]);
}
/// §22.8 Contract: **Scheduling.** Per-thread scheduling policy and priority.
#[test]
fn s22_8_c_2() {
    conformance(&["s22_more"]);
}
/// §22.8 Contract: **`pthread_yield`** is `sched_yield`. ⚑ HIST: it is deprecated.
#[test]
fn s22_8_c_3() {
    assert_eq!(niji_boundary::posix::s22_threads::pthread_yield(), 0, "sched_yield");
}
/// §22.8 Contract: **Affinity.** A per-thread CPU mask.
#[test]
fn s22_8_c_4() {
    conformance(&["s22_more"]);
}
/// §22.8 Contract: **`pthread_getcpuclockid`** returns a clock ID that measures the thread's CPU time.
#[test]
fn s22_8_c_5() {
    conformance(&["s22_more"]);
}
/// §22.9 Contract: glibc registers an rseq area for each thread (2.35+, unless disabled with `glibc.pthread.rseq=0`) and publishes its offset from the thread pointer and its size, so that applications can use restartabl
#[test]
fn s22_9_c_0() {
    conformance(&["s22_lifecycle", "s22_more"]);
}
/// Build and run a C harness linked against `target/niji/libthread_db.so.1` and staged headers,
/// executing the selected §22.10 mode (`"init"`, `"list"`, `"lwp"`, `"tls"`, `"tsd"`, `"events"`).
fn run_thread_db_clause(mode: &str) {
    static EXE: std::sync::OnceLock<(std::path::PathBuf, std::path::PathBuf)> = std::sync::OnceLock::new();
    let (exe, lib) = EXE.get_or_init(|| {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lib = root.join("target/niji").canonicalize().unwrap();
        for p in ["libc.so.6", "libthread_db.so", "libthread_db.so.1", "ld-linux-x86-64.so.2", "niji-crt1.o", "include/thread_db.h", "uapi"] {
            assert!(lib.join(p).exists(), "{p} is missing from target/niji: run `cargo xtask so`");
        }
        let dir = root.join("target/test-oracles").join(format!("s22-10-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tdb_clauses.c");
        let exe = dir.join("tdb_clauses");
        std::fs::write(&src, S22_10_HARNESS_SRC).unwrap();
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
        assert!(o.status.success(), "tdb_clauses.c compile failed: {}", String::from_utf8_lossy(&o.stderr));
        (exe, lib)
    });
    let o = std::process::Command::new(exe).arg(mode).env("LD_LIBRARY_PATH", lib).output().unwrap();
    assert!(o.status.success(), "s22_10 mode {mode} exited {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

const S22_10_HARNESS_SRC: &str = r##"/* Mock debugger harness exercising every exported symbol of libthread_db.so.1 (spec §22.10). */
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

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "all";
    (void)mode;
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
    if (td_thr_get_info(&th_early, &info) != TD_OK || info.ti_state != TD_THR_ACTIVE || info.ti_lid != 9999) return 18;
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

/// §22.10 Contract: A library that a *debugger* loads to interpret the thread structures of a target process. The debugger supplies memory and register access callbacks (`ps_pdread`, `ps_pdwrite`, `ps_lgetregs`, `ps_pglobal_lookup`, ...).
#[test]
fn s22_10_c_0() {
    run_thread_db_clause("init");
}

/// §22.10 Contract: reports the thread list (`td_ta_thr_iter`, `td_ta_get_nthreads`, `td_thr_validate`, `td_thr_get_info`).
#[test]
fn s22_10_c_1() {
    run_thread_db_clause("list");
}

/// §22.10 Contract: reports the LWP ↔ thread mapping (`td_ta_map_lwp2thr`, `td_ta_map_id2thr`, `td_thr_get_info`, register callbacks).
#[test]
fn s22_10_c_2() {
    run_thread_db_clause("lwp");
}

/// §22.10 Contract: reports TLS addresses (`td_thr_tlsbase` for DTV and static layouts, `td_thr_tls_get_addr` via `link_map`).
#[test]
fn s22_10_c_3() {
    run_thread_db_clause("tls");
}

/// §22.10 Contract: TSD values (D-22.17: not offered; `td_ta_tsd_iter` and `td_thr_tsd` report `TD_NOCAPAB`).
#[test]
fn s22_10_c_4() {
    run_thread_db_clause("tsd");
}

/// §22.10 Contract: creation and death event breakpoints (D-22.17: debuggers use kernel ptrace clone/exit events; event functions report `TD_NOEVENT`/`TD_NOMSG`/`TD_NOCAPAB`).
#[test]
fn s22_10_c_5() {
    run_thread_db_clause("events");
}
