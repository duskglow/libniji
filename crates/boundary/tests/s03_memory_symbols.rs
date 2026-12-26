// Specified from spec §3 and its Appendix B list. Generated stubs were replaced by real tests of
// the SAME NAME (see crates/spectest); `cargo xtask stubs` now only checks coverage.

//! Translation-layer tests for the exported symbols of spec §3 (60 entries).
//! Test names keep the exported C name verbatim (`sym_<name>`) for traceability.
//!
//! Memory the library hands out is written and read through the exported `memset`/`memcpy`,
//! never with `unsafe` here. The heap is process-wide, so tests that compare its statistics hold
//! [`GLOBAL`]. Aborts and exits run in a re-executed copy of this binary (`NIJI_S03_PROBE`):
//! forking a multi-threaded test process and then allocating could deadlock.
#![no_builtins] // calls to libc names (labs, strlen, ...) reach libniji's export, not LLVM's folding
#![allow(non_snake_case)]
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, missing_docs)]

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;

use core::ptr::null_mut;
use core::sync::atomic::Ordering::Relaxed;
use std::os::unix::process::ExitStatusExt;
use std::sync::{Mutex, MutexGuard};

use niji_abi::ctypes::{c_int, c_void};
use niji_abi::layout::{struct_obstack, struct_obstack__temp};
use niji_boundary::data;
use niji_boundary::errno;
use niji_boundary::posix::s03_memory as s;
use niji_boundary::posix::s04_strings as st;
use niji_boundary::posix::s12_stdio as x;
use niji_boundary::selftest::{self, opaque, ChildEnd};
use niji_boundary::sys::CSys;
use niji_kernel::sys::Sys;

const ENOMEM: i32 = 12;
const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;
const PAGE: usize = 4096;
const PROBE: &str = "NIJI_S03_PROBE";

static GLOBAL: Mutex<()> = Mutex::new(());

fn global() -> MutexGuard<'static, ()> {
    GLOBAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn fill(p: *mut c_void, byte: u8, n: usize) {
    st::memset(p, c_int::from(byte), n);
}

fn bytes(p: *const c_void, n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    st::memcpy(v.as_mut_ptr().cast(), p, n);
    v
}

fn addr(p: *const c_void) -> usize {
    p as usize
}

/// The probe this process was re-executed for, if any.
fn probe() -> Option<String> {
    std::env::var(PROBE).ok()
}

/// Re-execute this test binary running only `test` with the probe `name` set.
fn run_probe(test: &str, name: &str) -> std::process::Output {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--include-ignored", "--test-threads=1", "--nocapture"])
        .env(PROBE, name)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("running 1 test"), "the child ran no test (libtest filtered it out): {:?}", out.status);
    out
}

fn stderr_has(o: &std::process::Output, text: &str) -> bool {
    String::from_utf8_lossy(&o.stderr).contains(text)
}

/// Run `body` alone in a re-executed copy of this binary (one test, one thread), so that heap
/// statistics see no other test's allocations. In the copy, `body` runs directly once libtest's
/// main thread has parked (`selftest::others_settled`): until then it still maps and allocates
/// (68 KiB right after starting this thread), which a body that sets `RLIMIT_AS` from the size it
/// measures or compares heap statistics would see on a loaded host.
fn isolated(test: &str, body: impl FnOnce()) {
    if probe().as_deref() == Some(test) {
        assert!(selftest::others_settled(), "{test}: libtest's main thread never parked in futex, or /proc unreadable (hang guard)");
        body();
        return;
    }
    let o = run_probe(test, test);
    assert!(o.status.success(), "{test} in isolation: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

// ------------------------------------------------------------------------------ allocation

#[test]
fn sym_malloc() {
    let p = opaque::malloc(100);
    assert!(!p.is_null() && addr(p).is_multiple_of(16), "aligned for any fundamental type");
    assert!(s::malloc_usable_size(p) >= 100);
    fill(p, 0xAB, 100);
    assert_eq!(bytes(p, 100), vec![0xAB; 100]);
    let z1 = opaque::malloc(0);
    let z2 = opaque::malloc(0);
    assert!(!z1.is_null() && z1 != z2, "malloc(0) is a unique pointer (D-3.2)");
    opaque::free(z1);
    opaque::free(z2);
    let big = opaque::malloc(3 << 20);
    assert!(!big.is_null());
    fill(big, 1, 3 << 20);
    opaque::free(big);
    opaque::free(p);
    errno::set_raw(0);
    assert!(opaque::malloc(usize::MAX - 64).is_null());
    assert_eq!(errno::get(), ENOMEM);
}

#[test]
fn sym___libc_malloc() {
    let p = s::__libc_malloc(24);
    assert!(!p.is_null());
    s::__libc_free(p);
}

#[test]
fn sym_free() {
    match probe().as_deref() {
        Some("double") => {
            let q = opaque::malloc(40);
            opaque::free(q);
            niji_boundary::selftest::expect_crash();
            opaque::free(q);
            return;
        }
        Some("invalid") => {
            let q = opaque::malloc(40);
            niji_boundary::selftest::expect_crash();
            opaque::free(q.cast::<u8>().wrapping_add(8).cast());
            return;
        }
        _ => {}
    }
    opaque::free(null_mut());
    let p = opaque::malloc(40);
    errno::set_raw(77);
    opaque::free(p);
    assert_eq!(errno::get(), 77, "free never changes errno");
    let o = run_probe("sym_free", "double");
    assert_eq!(o.status.signal(), Some(6), "a double free aborts (S4)");
    assert!(stderr_has(&o, "free(): double free detected"));
    let o = run_probe("sym_free", "invalid");
    assert_eq!(o.status.signal(), Some(6));
    assert!(stderr_has(&o, "free(): invalid pointer"));
}

#[test]
fn sym___libc_free() {
    s::__libc_free(null_mut());
    s::__libc_free(opaque::malloc(1));
}

#[test]
fn sym_cfree() {
    s::cfree(null_mut());
    s::cfree(opaque::calloc(2, 3));
}

#[test]
fn sym_calloc() {
    for n in [1usize, 100, 5000, 70_000, 2 << 20] {
        let p = opaque::malloc(n);
        fill(p, 0xFF, n);
        opaque::free(p);
        let z = opaque::calloc(1, n);
        assert_eq!(bytes(z, n), vec![0; n], "{n} bytes zeroed even when reused");
        opaque::free(z);
    }
    errno::set_raw(0);
    assert!(opaque::calloc(usize::MAX / 2, 3).is_null(), "an overflowing product");
    assert_eq!(errno::get(), ENOMEM);
    let z = opaque::calloc(0, 9);
    assert!(!z.is_null());
    opaque::free(z);
}

#[test]
fn sym___libc_calloc() {
    let z = s::__libc_calloc(4, 8);
    assert_eq!(bytes(z, 32), vec![0; 32]);
    opaque::free(z);
}

#[test]
fn sym_realloc() {
    if probe().as_deref() == Some("stale") {
        let x = opaque::malloc(8);
        opaque::free(x);
        niji_boundary::selftest::expect_crash();
        opaque::realloc(x, 16);
        return;
    }
    let p = opaque::realloc(null_mut(), 10);
    assert!(!p.is_null(), "NULL is malloc");
    st::memcpy(p, b"0123456789".as_ptr().cast(), 10);
    let q = opaque::realloc(p, 100_000);
    assert_eq!(bytes(q, 10), b"0123456789", "contents survive growth");
    let r = opaque::realloc(q, 4);
    assert_eq!(bytes(r, 4), b"0123", "and shrinking");
    let big = opaque::realloc(r, 4 << 20);
    assert_eq!(bytes(big, 4), b"0123");
    let big2 = opaque::realloc(big, 9 << 20);
    assert_eq!(bytes(big2, 4), b"0123", "a large block grows by remapping");
    errno::set_raw(0);
    assert!(opaque::realloc(big2, usize::MAX - 64).is_null());
    assert_eq!(errno::get(), ENOMEM);
    assert_eq!(bytes(big2, 4), b"0123", "a failed realloc leaves the block intact");
    errno::set_raw(5);
    assert!(opaque::realloc(big2, 0).is_null(), "size 0 frees (D-3.2)");
    assert_eq!(errno::get(), 5, "without an error");
    let o = run_probe("sym_realloc", "stale");
    assert_eq!(o.status.signal(), Some(6));
    assert!(stderr_has(&o, "realloc(): double free detected"));
}

#[test]
fn sym___libc_realloc() {
    let p = s::__libc_realloc(null_mut(), 3);
    let q = s::__libc_realloc(p, 300);
    assert!(!q.is_null());
    opaque::free(q);
}

#[test]
fn sym_reallocarray() {
    let p = s::reallocarray(null_mut(), 10, 4);
    assert!(s::malloc_usable_size(p) >= 40);
    errno::set_raw(0);
    assert!(s::reallocarray(p, usize::MAX / 2, 3).is_null());
    assert_eq!(errno::get(), ENOMEM, "an overflowing product leaves the block intact");
    opaque::free(p);
}

// ------------------------------------------------------------------------------ alignment

#[test]
fn sym_aligned_alloc() {
    for a in [1usize, 8, 16, 64, 4096, 1 << 16, 1 << 21] {
        let p = opaque::aligned_alloc(a, 100);
        assert!(!p.is_null() && addr(p).is_multiple_of(a), "alignment {a}");
        opaque::free(p);
    }
    let p = opaque::aligned_alloc(64, 7);
    assert!(!p.is_null(), "any size is accepted (C17)");
    opaque::free(p);
    errno::set_raw(0);
    assert!(opaque::aligned_alloc(24, 48).is_null());
    assert_eq!(errno::get(), EINVAL, "not a power of two");
}

#[test]
fn sym_memalign() {
    let p = s::memalign(256, 10);
    assert_eq!(addr(p) % 256, 0);
    let q = s::memalign(24, 10);
    assert_eq!(addr(q) % 32, 0, "rounded up to a power of two");
    opaque::free(p);
    opaque::free(q);
}

#[test]
fn sym___libc_memalign() {
    let p = s::__libc_memalign(128, 1);
    assert_eq!(addr(p) % 128, 0);
    opaque::free(p);
}

#[test]
fn sym_posix_memalign() {
    let mut out: *mut c_void = null_mut();
    assert_eq!(opaque::posix_memalign(Some(&mut out), 64, 100), 0);
    assert!(!out.is_null() && addr(out).is_multiple_of(64));
    opaque::free(out);
    let sentinel = 0x1234usize as *mut c_void;
    let mut out = sentinel;
    errno::set_raw(0);
    assert_eq!(opaque::posix_memalign(Some(&mut out), 4, 10), EINVAL, "not a multiple of sizeof(void *)");
    assert_eq!(opaque::posix_memalign(Some(&mut out), 48, 10), EINVAL, "not a power of two");
    assert_eq!(opaque::posix_memalign(Some(&mut out), 64, usize::MAX - 64), ENOMEM);
    assert_eq!(out, sentinel, "untouched on failure");
    assert_eq!(errno::get(), 0, "the error is returned, errno unchanged");
}

#[test]
fn sym_valloc() {
    let p = s::valloc(10);
    assert_eq!(addr(p) % PAGE, 0);
    opaque::free(p);
}

#[test]
fn sym___libc_valloc() {
    let p = s::__libc_valloc(PAGE + 1);
    assert_eq!(addr(p) % PAGE, 0);
    opaque::free(p);
}

#[test]
fn sym_pvalloc() {
    let p = s::pvalloc(10);
    assert_eq!(addr(p) % PAGE, 0);
    assert!(s::malloc_usable_size(p) >= PAGE, "rounded to whole pages");
    let z = s::pvalloc(0);
    assert!(s::malloc_usable_size(z) >= PAGE, "at least one page");
    opaque::free(p);
    opaque::free(z);
}

#[test]
fn sym___libc_pvalloc() {
    let p = s::__libc_pvalloc(PAGE + 1);
    assert!(s::malloc_usable_size(p) >= 2 * PAGE);
    opaque::free(p);
}

// ------------------------------------------------------------------------------ introspection

#[test]
fn sym_malloc_usable_size() {
    assert_eq!(s::malloc_usable_size(null_mut()), 0);
    for n in [1usize, 17, 1000, 65_536, 65_537, 1 << 20] {
        let p = opaque::malloc(n);
        let u = s::malloc_usable_size(p);
        assert!(u >= n);
        fill(p, 7, u);
        opaque::free(p);
    }
}

#[test]
fn sym_malloc_trim() {
    isolated("sym_malloc_trim", || {
        let ps: Vec<_> = (0..200).map(|_| opaque::malloc(20_000)).collect();
        for p in ps {
            opaque::free(p);
        }
        assert_eq!(s::malloc_trim(0), 1, "empty slabs went back to the kernel");
        let r = s::malloc_trim(0);
        assert!(r == 0 || r == 1);
    });
}

#[test]
fn sym_mallopt() {
    for p in [-1, -2, -3, -6, -8] {
        assert_eq!(s::mallopt(p, 1), 1, "parameter {p} accepted (D-3.4)");
    }
    assert_eq!(s::mallopt(-4, 1), 1, "M_MMAP_MAX accepted and ignored (D-3.4)");
    assert_eq!(s::mallopt(12345, 1), 1, "an unknown parameter is accepted, as glibc does");
    assert_eq!(s::mallopt(1, 161), 0, "M_MXFAST above 160 is refused");
}

#[test]
fn sym___libc_mallopt() {
    assert_eq!(s::__libc_mallopt(-1, 1 << 20), 1);
}

#[test]
fn sym_mallinfo2() {
    isolated("sym_mallinfo2", || {
        let a = s::mallinfo2();
        let p = opaque::malloc(5 << 20);
        let b = s::mallinfo2();
        assert_eq!(b.hblks, a.hblks + 1, "one more large block");
        assert!(b.hblkhd >= a.hblkhd + (5 << 20));
        assert!(b.uordblks >= a.uordblks + (5 << 20), "bytes in use");
        assert_eq!((b.ordblks, b.smblks, b.usmblks, b.fsmblks), (0, 0, 0, 0), "arena-specific fields are 0");
        opaque::free(p);
        let c = s::mallinfo2();
        // The process is not quiescent (the harness thread and the interposed runtime may allocate a
        // few bytes between two calls), so "no longer in use" is checked as: the 5 MiB block left the
        // in-use count, and what remains differs from the start by far less than the block.
        const NOISE: u64 = 64 << 10;
        assert!(c.uordblks.abs_diff(a.uordblks) <= NOISE, "no longer in use: {} vs {}", c.uordblks, a.uordblks);
        assert!(b.uordblks.saturating_sub(c.uordblks) + NOISE >= 5 << 20, "the freed block left the in-use count");
        // The thread keeps the block for reuse (D-3.13): still mapped until a trim.
        assert_eq!(c.hblks, a.hblks + 1);
        assert_eq!(s::malloc_trim(0), 1);
        let d = s::mallinfo2();
        assert_eq!(d.hblks, a.hblks);
        assert!(d.uordblks.abs_diff(a.uordblks) <= NOISE, "in use after trim: {} vs {}", d.uordblks, a.uordblks);
    });
}

#[test]
fn sym_mallinfo() {
    isolated("sym_mallinfo", || {
        // The process is not quiescent (the harness thread and the interposed runtime may allocate a few
        // bytes between two calls), so `mallinfo` is compared with `mallinfo2` within one
        // window: two `mallinfo2` reads around it that agree. A budget of tries, no clock.
        const TRIES: u32 = 1000;
        let window = (0..TRIES).find_map(|_| {
            let before = s::mallinfo2();
            let m = s::mallinfo();
            let after = s::mallinfo2();
            (before.uordblks == after.uordblks).then_some((m, before))
        });
        assert!(window.is_some(), "mallinfo2's bytes in use changed around every one of {TRIES} mallinfo calls");
        let (m, m2) = window.unwrap();
        assert_eq!(i64::from(m.uordblks), i64::try_from(m2.uordblks).unwrap().min(i64::from(i32::MAX)), "mallinfo's bytes in use within a quiescent window");
        assert!(m.hblks >= 0 && m.arena >= 0, "saturated, never negative");
    });
}

#[test]
fn sym___libc_mallinfo() {
    isolated("sym___libc_mallinfo", || {
        assert_eq!(s::__libc_mallinfo().ordblks, 0);
    });
}

#[test]
fn sym_malloc_stats() {
    if probe().as_deref() == Some("stats") {
        let p = opaque::malloc(1 << 20);
        s::malloc_stats();
        opaque::free(p);
        return;
    }
    let o = run_probe("sym_malloc_stats", "stats");
    assert!(o.status.success());
    for line in ["Total (incl. mmap):", "system bytes", "in use bytes", "max mmap regions"] {
        assert!(stderr_has(&o, line), "{line}");
    }
}

#[test]
fn sym_malloc_info() {
    let mut buf = vec![0u8; 8192];
    let fp = x::fmemopen(buf.as_mut_ptr().cast(), buf.len(), c"w".as_ptr());
    assert!(!fp.is_null());
    let p = opaque::malloc(1 << 20);
    assert_eq!(s::malloc_info(0, fp), 0);
    assert_eq!(x::fflush(fp), 0);
    let text = String::from_utf8_lossy(&buf[..buf.iter().position(|&b| b == 0).unwrap()]).into_owned();
    assert!(text.starts_with("<malloc version=\"1\">\n") && text.ends_with("</malloc>\n"), "{text}");
    let mmap = text.lines().find(|l| l.starts_with("<total type=\"mmap\"")).unwrap();
    assert!(!mmap.contains("count=\"0\""), "the 1 MiB block is a mapping: {mmap}");
    assert_eq!(text.lines().filter(|l| l.starts_with("<heap ")).count(), 1, "one heap (D-3.4)");
    errno::set_raw(0);
    assert_eq!(s::malloc_info(-1, fp), -1);
    assert_eq!(errno::get(), EINVAL, "malloc_info(3): EINVAL for options other than 0");
    assert_eq!(x::fclose(fp), 0);
    opaque::free(p);
}

#[test]
fn sym___libc_freeres() {
    // errno is left alone (s29_4_c_1 covers what is released)
    errno::set_raw(12345);
    s::__libc_freeres();
    assert_eq!(errno::get(), 12345, "__libc_freeres leaves errno alone");
    opaque::free(opaque::malloc(1));
}

#[test]
fn sym_malloc_get_state() {
    errno::set_raw(0);
    assert!(s::malloc_get_state().is_null());
    assert_eq!(errno::get(), ENOSYS, "a compat stub that fails (D-3.5)");
}

#[test]
fn sym_malloc_set_state() {
    errno::set_raw(0);
    assert_eq!(s::malloc_set_state(null_mut()), -1);
    assert_eq!(errno::get(), ENOSYS);
}

#[test]
fn sym___default_morecore() {
    // Compat-only (`__default_morecore@GLIBC_2.2.5`): the translation under its internal name.
    assert!(s::niji_compat___default_morecore(4096).is_null(), "the heap never uses the break (D-3.7)");
    assert!(s::niji_compat___default_morecore(0).is_null());
}

// ------------------------------------------------------------------------------ debugging

extern "C" fn no_abort(_: c_int) {}

#[test]
fn sym_mcheck() {
    assert_eq!(s::mcheck(Some(no_abort)), -1, "after the process's first allocation: too late, checking stays off");
    assert_eq!(s::mcheck(None), -1);
}

#[test]
fn sym_mcheck_pedantic() {
    assert_eq!(s::mcheck_pedantic(None), -1);
}

#[test]
fn sym_mcheck_check_all() {
    s::mcheck_check_all();
}

#[test]
fn sym_mprobe() {
    let p = opaque::malloc(8);
    assert_eq!(s::mprobe(p), -1, "MCHECK_DISABLED");
    opaque::free(p);
}

#[test]
fn sym_mtrace() {
    s::mtrace();
    opaque::free(opaque::malloc(3));
    s::muntrace();
}

#[test]
fn sym_muntrace() {
    s::muntrace();
}

#[test]
fn sym_tr_break() {
    // Compat-only (`tr_break@GLIBC_2.2.5`): a no-op mtrace breakpoint.
    errno::set_raw(12345);
    s::niji_compat_tr_break();
    assert_eq!(errno::get(), 12345, "tr_break does nothing, errno included");
}

// ------------------------------------------------------------------------------ inert data

fn inert(cell: &core::sync::atomic::AtomicUsize) {
    let _g = global();
    assert_eq!(cell.load(Relaxed), 0, "initially NULL");
    cell.store(0xDEAD_0000, Relaxed);
    let p = opaque::malloc(64);
    opaque::free(opaque::realloc(p, 128));
    opaque::free(s::memalign(64, 8));
    cell.store(0, Relaxed);
}

#[test]
fn sym___malloc_hook() {
    inert(&data::__malloc_hook);
}

#[test]
fn sym___free_hook() {
    inert(&data::__free_hook);
}

#[test]
fn sym___realloc_hook() {
    inert(&data::__realloc_hook);
}

#[test]
fn sym___memalign_hook() {
    inert(&data::__memalign_hook);
}

#[test]
fn sym___after_morecore_hook() {
    inert(&data::__after_morecore_hook);
}

#[test]
fn sym___malloc_initialize_hook() {
    inert(&data::__malloc_initialize_hook);
}

#[test]
fn sym___morecore() {
    inert(&data::__morecore);
}

#[test]
fn sym_mallwatch() {
    inert(&data::mallwatch);
}

#[test]
fn sym__obstack() {
    inert(&data::_obstack);
}

// ------------------------------------------------------------------------------ program break

fn break_moves(_: &CSys) -> i32 {
    let old = s::sbrk(0) as usize;
    if s::sbrk(8192) as usize != old || s::sbrk(0) as usize != old + 8192 {
        return 1;
    }
    if data::__curbrk.load(Relaxed) != old + 8192 {
        return 2;
    }
    if s::sbrk(-8192) as usize != old + 8192 || s::sbrk(0) as usize != old {
        return 3;
    }
    if s::brk((old + 4096) as *mut c_void) != 0 || s::sbrk(0) as usize != old + 4096 {
        return 4;
    }
    errno::set_raw(0);
    if s::sbrk(isize::MAX) as isize != -1 || errno::get() != ENOMEM {
        return 5;
    }
    errno::set_raw(0);
    if s::brk(usize::MAX as *mut c_void) != -1 || errno::get() != ENOMEM {
        return 6;
    }
    0
}

fn break_moves_dunder(_: &CSys) -> i32 {
    let old = s::__sbrk(0) as usize;
    i32::from(s::__sbrk(4096) as usize != old || s::__sbrk(0) as usize != old + 4096)
}

fn break_recorded(_: &CSys) -> i32 {
    i32::from(s::sbrk(0) as usize != data::__curbrk.load(Relaxed))
}

// The break moves in a forked child only: the child allocates nothing, and in the test process
// the break belongs to the harness's own allocator.
#[test]
fn sym_sbrk() {
    assert_eq!(selftest::in_child(break_moves).unwrap(), ChildEnd::Exited(0));
}

#[test]
fn sym___sbrk() {
    assert_eq!(selftest::in_child(break_moves_dunder).unwrap(), ChildEnd::Exited(0));
}

#[test]
fn sym_brk() {
    assert_eq!(selftest::in_child(break_moves).unwrap(), ChildEnd::Exited(0));
}

#[test]
fn sym___curbrk() {
    assert_eq!(selftest::in_child(break_recorded).unwrap(), ChildEnd::Exited(0), "sbrk records the break");
}

// ------------------------------------------------------------------------------ obstacks

extern "C" fn chunk_malloc(n: usize) -> *mut c_void {
    opaque::malloc(n)
}

extern "C" fn chunk_free(p: *mut c_void) {
    opaque::free(p);
}

extern "C" fn chunk_malloc_arg(arg: *mut c_void, n: usize) -> *mut c_void {
    if arg as usize != 0xA5A5 {
        CSys.exit_group(70);
    }
    opaque::malloc(n)
}

extern "C" fn chunk_free_arg(arg: *mut c_void, p: *mut c_void) {
    if arg as usize != 0xA5A5 {
        CSys.exit_group(71);
    }
    opaque::free(p);
}

extern "C" fn chunk_fail(_: usize) -> *mut c_void {
    null_mut()
}

fn obstack() -> struct_obstack {
    struct_obstack {
        chunk_size: 0,
        chunk: 0,
        object_base: 0,
        next_free: 0,
        chunk_limit: 0,
        temp: struct_obstack__temp { tempint: 0 },
        alignment_mask: 0,
        chunkfun: 0,
        freefun: 0,
        extra_arg: 0,
        use_extra_arg: [0],
    }
}

fn begin(h: &mut struct_obstack, size: c_int) {
    assert_eq!(s::_obstack_begin(Some(h), size, 0, chunk_malloc as *const () as usize, chunk_free as *const () as usize), 1);
}

/// `obstack_grow(h, data, n)` as the `<obstack.h>` macro does it.
fn grow(h: &mut struct_obstack, data: &[u8]) {
    if h.chunk_limit - h.next_free < data.len() {
        s::_obstack_newchunk(Some(h), data.len() as c_int);
    }
    st::memcpy(h.next_free as *mut c_void, data.as_ptr().cast(), data.len());
    h.next_free += data.len();
}

/// `obstack_finish(h)` as the macro does it.
fn finish(h: &mut struct_obstack) -> usize {
    let m = h.alignment_mask as usize;
    let obj = h.object_base;
    h.next_free = ((h.next_free + m) & !m).min(h.chunk_limit);
    h.object_base = h.next_free;
    obj
}

#[test]
fn sym__obstack_begin() {
    let mut h = obstack();
    begin(&mut h, 0);
    assert_eq!(h.chunk_size, 4064, "0 selects the default chunk size");
    assert_eq!(h.alignment_mask, 15, "and the default alignment");
    assert_eq!(h.object_base % 16, 0);
    assert_eq!(h.object_base, h.next_free, "an empty object");
    assert!(h.chunk_limit > h.next_free);
    s::obstack_free(Some(&mut h), null_mut());
    let mut h = obstack();
    assert_eq!(s::_obstack_begin(Some(&mut h), 200, 64, chunk_malloc as *const () as usize, chunk_free as *const () as usize), 1);
    assert_eq!((h.chunk_size, h.alignment_mask, h.object_base % 64), (200, 63, 0));
    s::obstack_free(Some(&mut h), null_mut());
}

#[test]
fn sym__obstack_begin_1() {
    let mut h = obstack();
    assert_eq!(s::_obstack_begin_1(Some(&mut h), 64, 0, chunk_malloc_arg as *const () as usize, chunk_free_arg as *const () as usize, 0xA5A5 as *mut c_void), 1);
    assert_eq!(h.use_extra_arg[0] & 1, 1);
    grow(&mut h, &[9; 500]);
    s::obstack_free(Some(&mut h), null_mut());
    assert_eq!(h.chunk, 0);
}

#[test]
fn sym__obstack_newchunk() {
    let mut h = obstack();
    begin(&mut h, 64);
    let first = h.chunk;
    grow(&mut h, b"hello ");
    grow(&mut h, &[b'x'; 300]);
    assert_ne!(h.chunk, first, "a new chunk");
    let obj = finish(&mut h);
    let got = bytes(obj as *const c_void, 306);
    assert_eq!(&got[..6], b"hello ", "the growing object moved with its contents");
    assert!(got[6..].iter().all(|&b| b == b'x'));
    s::obstack_free(Some(&mut h), null_mut());
}

#[test]
fn sym__obstack_allocated_p() {
    let mut h = obstack();
    begin(&mut h, 64);
    grow(&mut h, b"abc");
    let a = finish(&mut h);
    grow(&mut h, &[1; 400]);
    let b = finish(&mut h);
    assert_eq!(s::_obstack_allocated_p(Some(&mut h), a as *mut c_void), 1);
    assert_eq!(s::_obstack_allocated_p(Some(&mut h), b as *mut c_void), 1);
    let other = opaque::malloc(8);
    assert_eq!(s::_obstack_allocated_p(Some(&mut h), other), 0);
    opaque::free(other);
    s::obstack_free(Some(&mut h), null_mut());
}

#[test]
fn sym_obstack_free() {
    if probe().as_deref() == Some("foreign") {
        let mut h = obstack();
        begin(&mut h, 64);
        niji_boundary::selftest::expect_crash();
        s::obstack_free(Some(&mut h), 0x10 as *mut c_void);
        return;
    }
    let mut h = obstack();
    begin(&mut h, 64);
    grow(&mut h, b"keep");
    let keep = finish(&mut h);
    grow(&mut h, &[2; 1000]);
    let _dropped = finish(&mut h);
    s::obstack_free(Some(&mut h), keep as *mut c_void);
    assert_eq!((h.object_base, h.next_free), (keep, keep), "back to the freed object");
    assert_eq!(s::_obstack_allocated_p(Some(&mut h), keep as *mut c_void), 1, "its chunk survives");
    s::obstack_free(Some(&mut h), null_mut());
    let o = run_probe("sym_obstack_free", "foreign");
    assert_eq!(o.status.signal(), Some(6), "an object in no chunk aborts");
}

#[test]
fn sym__obstack_free() {
    let mut h = obstack();
    begin(&mut h, 0);
    grow(&mut h, b"z");
    s::_obstack_free(Some(&mut h), null_mut());
    assert_eq!(h.chunk, 0);
}

#[test]
fn sym__obstack_memory_used() {
    let mut h = obstack();
    begin(&mut h, 256);
    assert_eq!(s::_obstack_memory_used(Some(&mut h)), 256);
    grow(&mut h, &[0; 600]);
    assert!(s::_obstack_memory_used(Some(&mut h)) > 600);
    s::obstack_free(Some(&mut h), null_mut());
}

extern "C" fn exit_9() {
    CSys.exit_group(9);
}

#[test]
fn sym_obstack_alloc_failed_handler() {
    match probe().as_deref() {
        Some("handler") => {
            data::obstack_alloc_failed_handler.store(exit_9 as *mut (), Relaxed);
            let mut h = obstack();
            s::_obstack_begin(Some(&mut h), 0, 0, chunk_fail as *const () as usize, chunk_free as *const () as usize);
            return;
        }
        Some("default") => {
            let mut h = obstack();
            s::_obstack_begin(Some(&mut h), 0, 0, chunk_fail as *const () as usize, chunk_free as *const () as usize);
            return;
        }
        _ => {}
    }
    let o = run_probe("sym_obstack_alloc_failed_handler", "default");
    assert_eq!(o.status.code(), Some(1), "the default handler exits with obstack_exit_failure");
    assert!(stderr_has(&o, "memory exhausted"));
    let o = run_probe("sym_obstack_alloc_failed_handler", "handler");
    assert_eq!(o.status.code(), Some(9), "a replaced handler runs");
}

#[test]
fn sym_obstack_exit_failure() {
    if probe().as_deref() == Some("status") {
        data::obstack_exit_failure.store(42, Relaxed);
        let mut h = obstack();
        begin(&mut h, 64);
        h.chunkfun = chunk_fail as *const () as usize;
        // An object that fills the chunk: _obstack_newchunk cannot get another.
        h.next_free = h.chunk_limit;
        s::_obstack_newchunk(Some(&mut h), 10);
        return;
    }
    assert_eq!(data::obstack_exit_failure.load(Relaxed), 1);
    let o = run_probe("sym_obstack_exit_failure", "status");
    assert_eq!(o.status.code(), Some(42));
}

// ------------------------------------------------------------------------------ page source

#[test]
fn kernel_pages_align_and_leave_placement_to_first_touch() {
    // Trace: no spec clause (the heap's kernel page source); D-3.28, M3.
    use niji_boundary::heap::KernelPages;
    use niji_rt::heap::{Pages, SEG};
    KernelPages::with(|pages| {
        let a = pages.map(SEG, SEG, Some(0)).unwrap();
        assert_eq!(a % SEG, 0, "aligned as asked (segments are found by address, D-3.28)");
        fill(a as *mut c_void, 7, SEG);
        let b = pages.map(3 * PAGE, PAGE, None).unwrap();
        assert_eq!(bytes(b as *const c_void, 3 * PAGE), vec![0; 3 * PAGE], "fresh mappings read as zero");
        // D-3.28: a mapping for a node's shard gets no memory policy of its own (no `mbind`, a call a
        // sandbox may kill): the policy governing it is the one governing a mapping for no node,
        // the process's, and the kernel places each page where it is first touched. Compared, not
        // assumed: the test process may run under a policy of its own (numactl).
        match (selftest::policy_of(a), selftest::policy_of(b)) {
            (Ok(pa), Ok(pb)) => assert_eq!(pa, pb, "the node's mapping has a memory policy of its own (mode, first mask word)"),
            (Err(e), _) | (_, Err(e)) => assert_eq!(e, niji_kernel::Errno::ENOSYS, "only a kernel without CONFIG_NUMA may refuse"),
        }
        pages.unmap(a, SEG);
        pages.unmap(b, 3 * PAGE);
    });
}

/// This process's address-space size (`/proc/self/statm` field 1, in pages), in bytes. Read
/// into a stack buffer, never allocating: a limit derived from it must cover everything mapped
/// when the limit applies, and an allocation here can map heap address space after the read
/// (`read_to_string` reads a short file before it allocates; in a libniji process the thread's
/// first allocation maps 2 MiB of the heap's: the gap test then failed in every libniji process).
fn vm_size() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 128];
    let n = std::fs::File::open("/proc/self/statm").and_then(|mut f| f.read(&mut buf)).unwrap();
    let text = core::str::from_utf8(buf.get(..n).unwrap_or_default()).unwrap();
    text.split_whitespace().next().unwrap().parse::<u64>().unwrap() * PAGE as u64
}

#[test]
fn kernel_pages_map_aligned_under_an_address_space_limit() {
    // Trace: no spec clause (the heap's kernel page source under RLIMIT_AS, T14; issue #21).
    // Under a limit that leaves room for a segment but not for the
    // alignment slack, `map` and `map_room` still return aligned, zero-filled, writable memory
    // (the exact placement path), and `grow` extends the `map_room` mapping in place. In a
    // re-executed copy: the limit is process-wide.
    isolated("kernel_pages_map_aligned_under_an_address_space_limit", || {
        use niji_boundary::heap::KernelPages;
        use niji_kernel::uapi::{Rlimit, MAP_ANONYMOUS, MAP_NORESERVE, MAP_PRIVATE, PROT_READ, PROT_WRITE, RLIMIT_AS, RLIM_INFINITY};
        use niji_rt::heap::{Pages, SEG};
        KernelPages::with(|pages| {
            let (head, len) = (2 * PAGE, SEG / 4);
            // Room for one SEG mapping and a quarter more, never for SEG plus its alignment.
            let limit = vm_size() + (SEG + SEG / 4) as u64;
            CSys.prlimit(0, RLIMIT_AS, Some(&Rlimit { cur: limit, max: RLIM_INFINITY })).unwrap();
            let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE;
            let over = CSys.mmap(0, 2 * SEG, PROT_READ | PROT_WRITE, flags, None, 0);
            assert!(over.is_err(), "precondition: the limit refuses the over-mapping, so the exact path is taken");
            let a = pages.map(SEG, SEG, None).unwrap_or(0);
            assert_ne!(a, 0, "map: SEG bytes at a SEG boundary fit under the limit");
            assert_eq!(a % SEG, 0, "map: aligned as asked");
            fill(a as *mut c_void, 7, PAGE);
            fill((a + SEG - PAGE) as *mut c_void, 7, PAGE);
            assert_eq!(bytes((a + PAGE) as *const c_void, PAGE), vec![0; PAGE], "map: zero-filled");
            pages.unmap(a, SEG);
            let b = pages.map_room(head, len, SEG, SEG, None).unwrap_or(0);
            assert_ne!(b, 0, "map_room: head + len bytes fit under the limit");
            assert_eq!(b % SEG, 0, "map_room: the address after the head is aligned");
            assert_eq!(bytes((b + len - PAGE) as *const c_void, PAGE), vec![0; PAGE], "map_room: zero-filled to its end");
            fill((b - head) as *mut c_void, 7, head + len);
            pages.unmap(b - head, head + len);
            // Under the limit the exact path promises no room above, so `grow` gets a known hole: the
            // upper half of a mapping of its own, given back.
            let c = pages.map(2 * len, PAGE, None).unwrap_or(0);
            assert_ne!(c, 0, "2 * len bytes fit under the limit");
            pages.unmap(c + len, len);
            assert!(!pages.grow(c, len, None), "grow: a taken range is never replaced");
            assert!(pages.grow(c + len, len, None), "grow: a free range that fits the limit is mapped");
            assert_eq!(bytes((c + 2 * len - PAGE) as *const c_void, PAGE), vec![0; PAGE], "grow: zero-filled");
            fill((c + len) as *mut c_void, 7, len);
            pages.unmap(c, 2 * len);
        });
    });
}

#[test]
fn kernel_pages_map_aligned_past_a_gap_without_an_aligned_range() {
    // Trace: no spec clause (the heap's kernel page source under RLIMIT_AS, T14; issue #21).
    // The kernel's first choice for SEG bytes is made a gap that holds
    // SEG bytes but no SEG-aligned range (pinned by a page at each end), as a gap just above a
    // segment is in a process whose heap is libniji's. Under a limit that refuses the
    // over-mapping, `map` still returns an aligned range (from another gap) and leaves nothing
    // of its own in the pinned gap. Nothing allocates between the layout and the check: the
    // heap could otherwise place its own mapping in the gap.
    isolated("kernel_pages_map_aligned_past_a_gap_without_an_aligned_range", || {
        use niji_boundary::heap::KernelPages;
        use niji_kernel::uapi::{Rlimit, MAP_ANONYMOUS, MAP_FIXED_NOREPLACE, MAP_NORESERVE, MAP_PRIVATE, PROT_NONE, PROT_READ, PROT_WRITE, RLIMIT_AS, RLIM_INFINITY};
        use niji_rt::heap::{Pages, SEG};
        KernelPages::with(|pages| {
            let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE;
            let pin = |at: usize| -> Option<usize> {
                let got = CSys.mmap(at, PAGE, PROT_NONE, flags | MAP_FIXED_NOREPLACE, None, 0).ok()?.addr();
                (got == at).then_some(got)
            };
            let mut pins = [0usize; 16];
            let mut held = 0;
            let mut keep = |p: Option<usize>| {
                if let (Some(p), Some(slot)) = (p, pins.get_mut(held)) {
                    *slot = p;
                    held += 1;
                }
            };
            let probe = |len: usize| -> usize {
                let p = CSys.mmap(0, len, PROT_READ | PROT_WRITE, flags, None, 0).map(|r| r.addr()).unwrap_or(0);
                assert_ne!(p, 0, "a mapping before any limit");
                pages.unmap(p, len);
                p
            };
            // The gap: SEG + PAD bytes (PAD: the huge-page alignment a kernel may give anonymous
            // mappings, which then only uses a gap of len + PAD), pinned by a page at each end, at
            // `gap` with no multiple of SEG in [gap, gap + PAD]: room for SEG bytes, none aligned.
            // Carved from the kernel's first choice for SEG + 3 * PAD bytes.
            const PAD: usize = 2 << 20;
            let r = probe(SEG + 3 * PAD);
            let gap = if r % SEG != 0 && r % SEG < SEG - PAD { r } else { r + PAD + PAGE };
            keep(pin(gap - PAGE));
            keep(pin(gap + SEG + PAD));
            // Higher gaps that fit SEG bytes but not SEG + 3 * PAD are split by a page in their
            // middle until the kernel's first choice for SEG bytes is the gap.
            let mut first = false;
            for _ in 0..8 {
                let q = probe(SEG);
                if q >= gap && q < gap + SEG + PAD {
                    first = true;
                    break;
                }
                keep(pin(q + SEG / 2));
            }
            assert!(first, "precondition: the gap is the kernel's first choice for SEG bytes within 8 splits");
            // Taken after the layout (its pins count), with nothing allocating until the check:
            // room for SEG bytes (and the call's page blockers) and then exactly for the whole gap
            // (SEG + PAD), never for the over-mapping; a page mapped after this figure fails the check.
            let limit = vm_size() + (SEG + PAD) as u64;
            CSys.prlimit(0, RLIMIT_AS, Some(&Rlimit { cur: limit, max: RLIM_INFINITY })).unwrap();
            assert!(CSys.mmap(0, 2 * SEG, PROT_READ | PROT_WRITE, flags, None, 0).is_err(), "precondition: the limit refuses the over-mapping");
            let a = pages.map(SEG, SEG, None).unwrap_or(0);
            assert_ne!(a, 0, "map: an aligned SEG range from another gap fits under the limit");
            assert_eq!(a % SEG, 0, "map: aligned as asked");
            assert!(a + SEG <= gap || a >= gap + SEG + PAD, "map: never inside the pinned gap");
            fill(a as *mut c_void, 7, PAGE);
            pages.unmap(a, SEG);
            let back_r = CSys.mmap(gap, SEG + PAD, PROT_READ | PROT_WRITE, flags | MAP_FIXED_NOREPLACE, None, 0).map(|r| r.addr());
            // EEXIST: a page of the call's left in the gap; ENOMEM: the limit did not cover the layout.
            assert_eq!(back_r, Ok(gap), "map: the pinned gap is whole again (no page of the call's left in it)");
            pages.unmap(gap, SEG + PAD);
            for &p in pins.get(..held).unwrap_or(&[]) {
                pages.unmap(p, PAGE);
            }
        });
    });
}

#[test]
fn kernel_pages_place_a_later_segment_when_both_aligned_slots_are_taken() {
    // Trace: no spec clause (the heap's kernel page source under RLIMIT_AS, T14; issue #21,
    // D-3.25). A segment after the first reservation's maps its metadata
    // and 8 slabs (`map_room(0, LATER, SEG, SEG)`, LATER = 2304 KiB, D-3.24). Under a limit that
    // refuses the over-mapping, the kernel's first choice for LATER bytes is made a gap with no
    // aligned range whose two aligned neighbours (the multiples of SEG below and above it) are
    // taken too: blocking (down, up + LATER) a LATER apart takes ceil((SEG + LATER) / LATER) = 9
    // pages, and the call must still return an aligned range from another gap. (find over 200000
    // entries in en_US.UTF-8 hit this with snapshot 22.4: the heap mapped per request.)
    isolated("kernel_pages_place_a_later_segment_when_both_aligned_slots_are_taken", || {
        use niji_boundary::heap::KernelPages;
        use niji_kernel::uapi::{Rlimit, MAP_ANONYMOUS, MAP_FIXED_NOREPLACE, MAP_NORESERVE, MAP_PRIVATE, PROT_NONE, PROT_READ, PROT_WRITE, RLIMIT_AS, RLIM_INFINITY};
        use niji_rt::heap::{Pages, SEG};
        const LATER: usize = 2304 << 10;
        const PAD: usize = 2 << 20;
        KernelPages::with(|pages| {
            let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE;
            let pin = |at: usize| -> Option<usize> {
                let got = CSys.mmap(at, PAGE, PROT_NONE, flags | MAP_FIXED_NOREPLACE, None, 0).ok()?.addr();
                (got == at).then_some(got)
            };
            // Below `top`, the largest range of 4 * SEG, 2 * SEG, ... down to LATER bytes that is free
            // (MAP_FIXED_NOREPLACE): a higher gap is covered in a few calls whatever its size (a page
            // per split took 57 for the 64 MiB the loader leaves when the process is libniji's).
            let cover = |top: usize| -> Option<(usize, usize)> {
                let mut size = 4 * SEG;
                loop {
                    if let Some(at) = top.checked_sub(size)
                        && let Ok(m) = CSys.mmap(at, size, PROT_NONE, flags | MAP_FIXED_NOREPLACE, None, 0) {
                            if m.addr() == at {
                                return Some((at, size));
                            }
                            pages.unmap(m.addr(), size);
                        }
                    if size == LATER {
                        return None;
                    }
                    size = (size / 2).max(LATER);
                }
            };
            let mut pins = [(0usize, 0usize); 64];
            let mut held = 0;
            let mut keep = |p: Option<(usize, usize)>| {
                if let (Some(p), Some(slot)) = (p, pins.get_mut(held)) {
                    *slot = p;
                    held += 1;
                }
            };
            let pin = |at: usize| pin(at).map(|p| (p, PAGE));
            let probe = |len: usize| -> usize {
                let p = CSys.mmap(0, len, PROT_READ | PROT_WRITE, flags, None, 0).map(|r| r.addr()).unwrap_or(0);
                assert_ne!(p, 0, "a mapping before any limit");
                pages.unmap(p, len);
                p
            };
            // In a free range of 3 * SEG: `down` the highest multiple of SEG at most 2 * SEG above its
            // start (so `down + SEG` is in it or its upper end, and little of it lies above the
            // gap), the gap [gap, gap + LATER + PAD) a quarter SEG above `down` (PAD: room for a
            // huge-page aligned placement), pinned at each end, and a page pinned at `down` and at
            // `down + SEG` (already taken when that is the range's end): the gap holds LATER bytes,
            // no multiple of SEG fits LATER bytes in it, and both aligned candidates are taken.
            let r = probe(3 * SEG);
            let down = (r + 2 * SEG) & !(SEG - 1);
            let gap = down + SEG / 4;
            keep(pin(down));
            keep(pin(down + SEG));
            keep(pin(gap - PAGE));
            keep(pin(gap + LATER + PAD));
            // Higher gaps that fit LATER bytes are covered (from the probe's end down) until the gap
            // is the kernel's first choice for LATER bytes.
            let mut first = false;
            for _ in 0..48 {
                let q = probe(LATER);
                if q >= gap && q < gap + LATER + PAD {
                    first = true;
                    break;
                }
                keep(cover(q + LATER).or_else(|| pin(q)));
            }
            assert!(first, "precondition: the gap is the kernel's first choice for LATER bytes within 48 covers");
            // Room for LATER bytes, the call's page blockers and the whole gap, never for the
            // over-mapping (SEG + LATER and more).
            let limit = vm_size() + (LATER + PAD) as u64;
            CSys.prlimit(0, RLIMIT_AS, Some(&Rlimit { cur: limit, max: RLIM_INFINITY })).unwrap();
            assert!(CSys.mmap(0, SEG, PROT_READ | PROT_WRITE, flags, None, 0).is_err(), "precondition: the limit refuses the over-mapping");
            let a = pages.map_room(0, LATER, SEG, SEG, None).unwrap_or(0);
            assert_ne!(a, 0, "map_room: an aligned later segment from another gap fits under the limit (blockers per round too few?)");
            assert_eq!(a % SEG, 0, "map_room: aligned as asked");
            assert!(a + LATER <= gap || a >= gap + LATER + PAD, "map_room: never inside the pinned gap");
            fill(a as *mut c_void, 7, PAGE);
            pages.unmap(a, LATER);
            let back = CSys.mmap(gap, LATER + PAD, PROT_READ | PROT_WRITE, flags | MAP_FIXED_NOREPLACE, None, 0).map(|r| r.addr());
            assert_eq!(back, Ok(gap), "map_room: the pinned gap is whole again (no blocker left in it)");
            pages.unmap(gap, LATER + PAD);
            for &(p, len) in pins.get(..held).unwrap_or(&[]) {
                pages.unmap(p, len);
            }
        });
    });
}

/// no spec clause (libniji's in-place rule): `realloc` returns the same pointer
/// while the request fits the block's class and is more than half the class below it, and moves
/// the block otherwise. The export tests this before its general path.
#[test]
// opaque-ok: the test needs the export's own in-place rule (pointer identity), not a folded call
fn realloc_in_place_fit_rule() {
    let _g = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    let p = s::malloc(17);
    assert!(!p.is_null());
    let q = s::realloc(p, 24);
    assert_eq!(q, p, "17 -> 24 stays in the same class");
    let r = s::realloc(q, 1000);
    assert!(!r.is_null());
    assert_ne!(r, q, "a request beyond the class moves the block");
    let t = s::realloc(r, 2);
    assert!(!t.is_null());
    assert_ne!(t, r, "a request at most half the class below moves the block back down");
    let u = s::realloc(t, 0);
    assert!(u.is_null(), "size 0 frees and returns NULL");

    // The lower bound is exact: in the 32-byte class a request of 9 stays (more than half of 16)
    // and 8 moves; in the 1024-byte class 481 stays (more than half of 960, eight classes per
    // doubling up to 1024: D-3.26) and 480 moves.
    for (first, keep, moved) in [(17usize, 9usize, 8usize), (1000, 481, 480)] {
        let p = s::malloc(first);
        assert!(!p.is_null());
        assert_eq!(s::realloc(p, keep), p, "{first} -> {keep} stays");
        let m = s::realloc(p, moved);
        assert!(!m.is_null());
        assert_ne!(m, p, "{first} -> {moved} moves to the class below");
        s::free(m);
    }
}

/// `realloc` across every small size class boundary: growing one byte past
/// a class, back to it, and shrinking to half the class below, through the export (the fused
/// path `Heap::fit` / `resize_held`), keeps the old bytes and returns a block whose usable size
/// covers the request; a request that fits the class and is above half the class below stays
/// in place.
// Clauses: s3_1_c_3, s3_1_g_2 (and malloc_usable_size: at least the request).
#[test]
fn realloc_keeps_bytes_and_usable_size_at_every_class_boundary() {
    let _g = global();
    // The class sizes, from the heap itself: 1, then one past each usable size, up to 64 KiB.
    let mut classes = Vec::new();
    let mut n = 1;
    while n <= 65536 {
        let p = opaque::malloc(n);
        let u = s::malloc_usable_size(p);
        opaque::free(p);
        assert!(u >= n);
        classes.push(u);
        n = u + 1;
    }
    assert!(classes.len() > 20, "small classes found: {classes:?}");
    let pattern = |i: usize| u8::try_from(i * 7 % 251).unwrap_or(0) ^ 0x5a;
    for (i, &u) in classes.iter().enumerate() {
        let below = if i == 0 { 0 } else { classes[i - 1] };
        let mut p = opaque::malloc(u);
        assert_eq!(s::malloc_usable_size(p), u);
        // Every usable byte (malloc_usable_size's bytes are the caller's).
        let src: Vec<u8> = (0..u).map(pattern).collect();
        st::memcpy(p, src.as_ptr().cast(), u);
        // Within the class: in place.
        for n in [u, below / 2 + 1, (below / 2 + u) / 2] {
            if n == 0 || n > u {
                continue;
            }
            let q = opaque::realloc(p, n);
            assert_eq!(q, p, "class {u}: realloc to {n} stays in place");
            assert!(s::malloc_usable_size(q) >= n);
        }
        // Growth past the class: all `u` old bytes kept.
        let grown = opaque::realloc(p, u + 1);
        assert!(!grown.is_null());
        assert!(s::malloc_usable_size(grown) > u, "class {u}: growth by one byte gets room for it");
        let got = bytes(grown, u);
        assert!(got.iter().enumerate().all(|(k, &b)| b == pattern(k)), "class {u}: growth kept every byte");
        // Back to the class size, then to half the class below: the bytes the request covers.
        p = opaque::realloc(grown, u);
        assert!(s::malloc_usable_size(p) >= u);
        assert!(bytes(p, u).iter().enumerate().all(|(k, &b)| b == pattern(k)), "class {u}: back to {u} kept every byte");
        let half = (below / 2).max(1);
        let small = opaque::realloc(p, half);
        assert!(s::malloc_usable_size(small) >= half);
        assert!(bytes(small, half).iter().enumerate().all(|(k, &b)| b == pattern(k)), "class {u}: shrink to {half} kept its bytes");
        opaque::free(small);
    }
}

/// `mtrace` attributes each traced allocation, reallocation, and free to the calling site in the
/// executable (`<prog>:[0x<offset>]`) rather than an internal wrapper such as `Caller::capture` or
/// `free_general`, so distinct call sites log distinct caller offsets.
// Clause: s3_3_c_3.
#[test]
fn mtrace_logs_distinct_executable_caller_addresses() {
    if probe().as_deref() == Some("mtrace_callers") {
        assert!(selftest::others_settled(), "libtest main thread did not settle");
        let do_malloc: extern "C" fn(usize) -> *mut c_void = core::hint::black_box(s::malloc);
        let do_calloc: extern "C" fn(usize, usize) -> *mut c_void = core::hint::black_box(s::calloc);
        let do_realloc: extern "C" fn(*mut c_void, usize) -> *mut c_void = core::hint::black_box(s::realloc);
        let do_free: extern "C" fn(*mut c_void) = core::hint::black_box(s::free);
        s::mtrace();
        let a = do_malloc(10);
        let b = do_malloc(20);
        let c = do_calloc(4, 8);
        let a = do_realloc(a, 100);
        do_free(b);
        do_free(c);
        do_free(a);
        s::muntrace();
        CSys.exit_group(0);
    }
    let exe = std::env::current_exe().unwrap();
    let path = scratch::Scratch::path("mtrace-callers");
    let o = std::process::Command::new(&exe)
        .args(["mtrace_logs_distinct_executable_caller_addresses", "--exact", "--include-ignored", "--test-threads=1"])
        .env(PROBE, "mtrace_callers")
        .env("MALLOC_TRACE", &*path)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("running 1 test"), "the child ran no test (libtest filtered it out): {:?}", o.status);
    assert!(o.status.success(), "child failed: {:?} {}", o.status, String::from_utf8_lossy(&o.stderr));
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.starts_with("= Start\n") && log.ends_with("= End\n"), "{log}");

    let prefix = format!("{}:[0x", exe.to_string_lossy());
    let mut events: Vec<(u64, &str)> = Vec::new();
    for line in log.lines() {
        let Some(rest) = line.strip_prefix("@ ") else { continue };
        let (caller, tail) = rest.split_once(' ').unwrap();
        let hex = caller.strip_prefix(&prefix).and_then(|s| s.strip_suffix(']'));
        assert!(hex.is_some(), "expected executable caller `{prefix}<hex>]`, got `{caller}`\n{log}");
        let off = u64::from_str_radix(hex.unwrap(), 16).unwrap();
        events.push((off, tail));
    }
    assert_eq!(events.len(), 8, "expected 8 traced events (2 malloc, 1 calloc, 2 realloc, 3 free):\n{log}");
    assert!(events[0].1.starts_with("+ 0x") && events[0].1.ends_with(" 0xa"), "malloc(10):\n{log}");
    assert!(events[1].1.starts_with("+ 0x") && events[1].1.ends_with(" 0x14"), "malloc(20):\n{log}");
    assert!(events[2].1.starts_with("+ 0x") && events[2].1.ends_with(" 0x20"), "calloc(4, 8):\n{log}");
    assert!(events[3].1.starts_with("< 0x"), "realloc old:\n{log}");
    assert!(events[4].1.starts_with("> 0x") && events[4].1.ends_with(" 0x64"), "realloc new:\n{log}");
    assert!(events[5].1.starts_with("- 0x"), "free(b):\n{log}");
    assert!(events[6].1.starts_with("- 0x"), "free(c):\n{log}");
    assert!(events[7].1.starts_with("- 0x"), "free(a):\n{log}");
    assert_eq!(events[3].0, events[4].0, "realloc < and > share one call site:\n{log}");

    let unique: std::collections::BTreeSet<u64> = [
        events[0].0,
        events[1].0,
        events[2].0,
        events[3].0,
        events[5].0,
        events[6].0,
        events[7].0,
    ]
    .into_iter()
    .collect();
    assert_eq!(unique.len(), 7, "all 7 call sites must log distinct executable offsets:\n{log}");
}
