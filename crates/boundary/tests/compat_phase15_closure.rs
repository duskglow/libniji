//! Closure tests for compat-only `@GLIBC_2.x` symbols across `libm.so.6` and `libc.so.6`.
//!
//! Covers the in-process compat entries (matherr, value-taking totalorder*, superseded POSIX
//! versions, string/signal/inline helpers, and SunRPC/XDR/SVC compat stubs) plus an end-to-end
//! `.symver` link/version/execution test against `libc.so.6` and `libm.so.6`.
#![allow(non_snake_case)]
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::as_conversions, clippy::indexing_slicing, missing_docs)]

#[path = "../../core/tests/support/skip_note.rs"]
mod skip_note;
#[path = "../../core/tests/support/scratch.rs"]
mod scratch;

use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::collections::BTreeSet;
use std::ffi::CString;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use niji_abi::layout::{cpu_set_t, pthread_attr_t, regex_t, regmatch_t, sigset_t, struct__pthread_cleanup_buffer};
use niji_boundary::errno;
use niji_boundary::posix::{
    s04_strings, s10_math, s11_lowio, s13_filesystem, s14_search, s15_sockets, s18_processes,
    s20_signals, s22_threads, s23_time, s24_system, s29_legacy, s29_rpc_svc,
};
use niji_kernel::uapi::{Itimerspec, Timespec};

const EBADF: i32 = 9;
const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;
const EOPNOTSUPP: i32 = 95;
const CLOCK_MONOTONIC: c_int = 1;
const LIO_READ: c_int = 0;
const LIO_WAIT: c_int = 0;
const SIGEV_NONE: c_int = 1;

#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
struct Cb {
    fildes: c_int,
    opcode: c_int,
    reqprio: c_int,
    _p0: c_int,
    buf: usize,
    nbytes: usize,
    value: u64,
    signo: c_int,
    notify: c_int,
    function: usize,
    attrs: usize,
    _sev: [u64; 4],
    _next: usize,
    _abs: [c_int; 2],
    error: c_int,
    _p1: c_int,
    ret: isize,
    offset: i64,
    _res: [u64; 4],
}

fn blank_regex() -> regex_t {
    regex_t { buffer: 0, allocated: 0, used: 0, syntax: 0, fastmap: 0, translate: 0, re_nsub: 0, can_be_null: [0] }
}

/// Clauses: `s10_0_c2_0`, `s0_6_c0_6_0` (`matherr@GLIBC_2.2.5`, value-taking `totalorder*`/`totalordermag*`).
#[test]
fn compat_libm_matherr_and_totalorder() {
    assert_eq!(s10_math::niji_compat_matherr(ptr::null_mut()), 0, "default matherr returns 0");

    // Signed zero and ordering for f64 compat entries.
    for f in [s10_math::niji_compat_totalorder, s10_math::niji_compat_totalorderf32x, s10_math::niji_compat_totalorderf64] {
        assert_eq!(f(-0.0_f64, 0.0_f64), 1, "-0.0 <= +0.0");
        assert_eq!(f(0.0_f64, -0.0_f64), 0, "+0.0 !<= -0.0");
        assert_eq!(f(-2.0_f64, 1.0_f64), 1, "-2.0 <= 1.0");
        assert_eq!(f(1.0_f64, -2.0_f64), 0, "1.0 !<= -2.0");
        assert_eq!(f(0.0_f64, f64::NAN), 1, "finite <= +NaN");
        assert_eq!(f(f64::NAN, 0.0_f64), 0, "+NaN !<= finite");
    }

    // Signed zero and ordering for f32 compat entries.
    for f in [s10_math::niji_compat_totalorderf, s10_math::niji_compat_totalorderf32] {
        assert_eq!(f(-0.0_f32, 0.0_f32), 1);
        assert_eq!(f(0.0_f32, -0.0_f32), 0);
        assert_eq!(f(-2.0_f32, 1.0_f32), 1);
        assert_eq!(f(1.0_f32, -2.0_f32), 0);
    }

    // Magnitude total order for f64 and f32 compat entries.
    for f in [s10_math::niji_compat_totalordermag, s10_math::niji_compat_totalordermagf32x, s10_math::niji_compat_totalordermagf64] {
        assert_eq!(f(-0.0_f64, 0.0_f64), 1);
        assert_eq!(f(0.0_f64, -0.0_f64), 1);
        assert_eq!(f(1.0_f64, -2.0_f64), 1, "|1.0| <= |-2.0|");
        assert_eq!(f(-2.0_f64, 1.0_f64), 0, "|-2.0| !<= |1.0|");
    }
    for f in [s10_math::niji_compat_totalordermagf, s10_math::niji_compat_totalordermagf32] {
        assert_eq!(f(-0.0_f32, 0.0_f32), 1);
        assert_eq!(f(0.0_f32, -0.0_f32), 1);
        assert_eq!(f(1.0_f32, -2.0_f32), 1);
        assert_eq!(f(-2.0_f32, 1.0_f32), 0);
    }
}

static NFTW_VISITS: AtomicUsize = AtomicUsize::new(0);

extern "C" fn nftw_ret_two(_path: *const c_char, _st: *const c_void, _flag: c_int, _ftw: *mut c_void) -> c_int {
    NFTW_VISITS.fetch_add(1, Ordering::Relaxed);
    2
}

extern "C" fn nftw_count(_path: *const c_char, _st: *const c_void, _flag: c_int, _ftw: *mut c_void) -> c_int {
    NFTW_VISITS.fetch_add(1, Ordering::Relaxed);
    0
}

/// Clauses: `s13_3_c_2`, `s0_6_c0_6_0` (`nftw@GLIBC_2.2.5`, `nftw64@GLIBC_2.2.5`).
#[test]
fn compat_nftw_masks_flags_and_actionretval() {
    let dir = scratch::Scratch::dir("compat-nftw");
    std::fs::write(dir.join("a"), b"1").unwrap();
    std::fs::write(dir.join("b"), b"2").unwrap();
    let cpath = CString::new(dir.as_os_str().as_encoded_bytes()).unwrap();

    // Unknown flag bit 0x20 is masked out instead of failing.
    NFTW_VISITS.store(0, Ordering::Relaxed);
    assert_eq!(s13_filesystem::niji_compat_nftw(cpath.as_ptr(), Some(nftw_count), 8, 0x20), 0);
    assert_eq!(NFTW_VISITS.load(Ordering::Relaxed), 3);

    // FTW_ACTIONRETVAL (0x10) is ignored in GLIBC_2.2.5: callback returning 2 stops the walk immediately.
    NFTW_VISITS.store(0, Ordering::Relaxed);
    assert_eq!(s13_filesystem::niji_compat_nftw(cpath.as_ptr(), Some(nftw_ret_two), 8, 0x10), 2);
    assert_eq!(NFTW_VISITS.load(Ordering::Relaxed), 1);

    NFTW_VISITS.store(0, Ordering::Relaxed);
    assert_eq!(s13_filesystem::niji_compat_nftw64(cpath.as_ptr(), Some(nftw_ret_two), 8, 0x10 | 0x20), 2);
    assert_eq!(NFTW_VISITS.load(Ordering::Relaxed), 1);
}

/// Clauses: `s14_9_c_1_2`, `s0_6_c0_6_0` (`regexec@GLIBC_2.2.5`).
#[test]
fn compat_regexec_ignores_startend_and_unknown_eflags() {
    let mut re = blank_regex();
    assert_eq!(s14_search::regcomp(Some(&mut re), c"^abc$".as_ptr(), 0), 0);

    // Unknown eflags bit 0x80 is ignored.
    assert_eq!(s14_search::niji_compat_regexec(Some(&re), c"abc".as_ptr(), 0, ptr::null_mut(), 0x80), 0);
    // REG_NOTBOL (1) is honoured.
    assert_eq!(s14_search::niji_compat_regexec(Some(&re), c"abc".as_ptr(), 0, ptr::null_mut(), 1), 1);
    // REG_STARTEND (4) is ignored: NUL-terminated "abc\0xyz" still matches even though pmatch[0] spans 0..7.
    let buf = b"abc\0xyz\0";
    let mut pm = [regmatch_t { rm_so: 0, rm_eo: 7 }];
    assert_eq!(s14_search::niji_compat_regexec(Some(&re), buf.as_ptr().cast(), 1, pm.as_mut_ptr(), 4), 0);
    assert_eq!((pm[0].rm_so, pm[0].rm_eo), (0, 3));

    s14_search::regfree(Some(&mut re));
}

/// Clauses: `s18_4_c_0`, `s0_6_c0_6_0` (`posix_spawn@GLIBC_2.2.5`, `posix_spawnp@GLIBC_2.2.5`).
#[test]
fn compat_posix_spawn_falls_back_to_sh_on_enoexec() {
    let dir = scratch::Scratch::dir("compat-spawn");
    let script = dir.join("noshebang.sh");
    std::fs::write(&script, b"exit 42\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cpath = CString::new(script.as_os_str().as_encoded_bytes()).unwrap();
    let argv: [*mut c_char; 2] = [cpath.as_ptr().cast_mut(), ptr::null_mut()];
    let envp: [*mut c_char; 1] = [ptr::null_mut()];

    // Compat posix_spawn falls back to /bin/sh on ENOEXEC and runs the script.
    let mut pid = 0;
    let rc = s18_processes::niji_compat_posix_spawn(Some(&mut pid), cpath.as_ptr(), None, None, argv.as_ptr(), envp.as_ptr());
    assert_eq!(rc, 0, "compat posix_spawn should run no-#! script via /bin/sh");
    let mut status = 0;
    assert_eq!(s18_processes::waitpid(pid, Some(&mut status), 0), pid);
    assert_eq!(status, 42 << 8);

    // Compat posix_spawnp with explicit path also falls back to /bin/sh.
    let mut pid2 = 0;
    let rc2 = s18_processes::niji_compat_posix_spawnp(Some(&mut pid2), cpath.as_ptr(), None, None, argv.as_ptr(), envp.as_ptr());
    assert_eq!(rc2, 0, "compat posix_spawnp should run no-#! script via /bin/sh");
    let mut status2 = 0;
    assert_eq!(s18_processes::waitpid(pid2, Some(&mut status2), 0), pid2);
    assert_eq!(status2, 42 << 8);

    // Empty argv (`{ NULL }`) must not read past argv[0] during `/bin/sh` fallback.
    let empty_argv: [*mut c_char; 1] = [ptr::null_mut()];
    let mut pid3 = 0;
    let rc3 = s18_processes::niji_compat_posix_spawn(Some(&mut pid3), cpath.as_ptr(), None, None, empty_argv.as_ptr(), envp.as_ptr());
    assert_eq!(rc3, 0, "compat posix_spawn with empty argv should still run no-#! script via /bin/sh");
    let mut status3 = 0;
    assert_eq!(s18_processes::waitpid(pid3, Some(&mut status3), 0), pid3);
    assert_eq!(status3, 42 << 8);
}

/// Clauses: `s23_4_c_3`, `s0_6_c0_6_0` (`timer_{create,settime,gettime,getoverrun,delete}@GLIBC_2.2.5`).
#[test]
fn compat_timer_32bit_id_lifecycle() {
    let mut slot = [0x1111_1111_i32, 0x2222_2222_i32];
    let rc = s23_time::niji_compat_timer_create(CLOCK_MONOTONIC, None, Some(&mut slot[0]));
    assert_eq!(rc, 0, "compat timer_create succeeds");
    assert_eq!(slot[1], 0x2222_2222_i32, "only 4 bytes written into timer_t slot");
    let id = slot[0];

    let arm = Itimerspec {
        interval: Timespec { sec: 0, nsec: 0 },
        value: Timespec { sec: 60, nsec: 0 },
    };
    let mut old = Itimerspec { interval: Timespec { sec: 0, nsec: 0 }, value: Timespec { sec: 0, nsec: 0 } };
    assert_eq!(s23_time::niji_compat_timer_settime(id, 0, &arm, &mut old), 0);

    let mut cur = Itimerspec { interval: Timespec { sec: 0, nsec: 0 }, value: Timespec { sec: 0, nsec: 0 } };
    assert_eq!(s23_time::niji_compat_timer_gettime(id, &mut cur), 0);
    assert!(cur.value.sec > 0 || cur.value.nsec > 0, "armed timer has positive remaining time");
    assert_eq!(s23_time::niji_compat_timer_getoverrun(id), 0);
    assert_eq!(s23_time::niji_compat_timer_delete(id), 0);

    // Deleted id and out-of-range id fail with EINVAL.
    errno::set_raw(0);
    assert_eq!((s23_time::niji_compat_timer_gettime(id, &mut cur), errno::get()), (-1, EINVAL));
    errno::set_raw(0);
    assert_eq!((s23_time::niji_compat_timer_delete(4095), errno::get()), (-1, EINVAL));

    // Deleting must release the 32-bit compat slot so the next create reuses it (no slot leak).
    let mut reused = -1_i32;
    assert_eq!(s23_time::niji_compat_timer_create(CLOCK_MONOTONIC, None, Some(&mut reused)), 0);
    assert_eq!(reused, id, "deleted compat timer slot must be released and reused");
    assert_eq!(s23_time::niji_compat_timer_delete(reused), 0);
}

/// Clauses: `s11_11_c_0`, `s0_6_c0_6_0` (`lio_listio@GLIBC_2.2.5`, `lio_listio64@GLIBC_2.2.5`).
#[test]
fn compat_lio_listio_old_return_contract() {
    let fd = s11_lowio::niji_open3(c"/dev/zero".as_ptr(), 0, 0);
    assert!(fd >= 0);

    for listio in [s11_lowio::niji_compat_lio_listio, s11_lowio::niji_compat_lio_listio64] {
        let mut good_buf = [0x55u8; 4];
        let mut bad_buf = [0x77u8; 4];
        let mut good = Cb { fildes: fd, opcode: LIO_READ, buf: good_buf.as_mut_ptr().addr(), nbytes: 4, notify: SIGEV_NONE, ..Cb::default() };
        let mut bad = Cb { fildes: -1, opcode: LIO_READ, buf: bad_buf.as_mut_ptr().addr(), nbytes: 4, notify: SIGEV_NONE, ..Cb::default() };
        let list: [*mut c_void; 2] = [ptr::from_mut(&mut good).cast(), ptr::from_mut(&mut bad).cast()];

        // GLIBC_2.2.5 returns 0 even when one element fails, recording EBADF on that aiocb.
        assert_eq!(listio(LIO_WAIT, list.as_ptr(), 2, None), 0);
        assert_eq!(s11_lowio::aio_error(ptr::from_ref(&good).cast()), 0);
        assert_eq!(s11_lowio::aio_return(ptr::from_mut(&mut good).cast()), 4);
        assert_eq!(good_buf, [0u8; 4]);
        assert_eq!(s11_lowio::aio_error(ptr::from_ref(&bad).cast()), EBADF);

        // Invalid mode still fails with EINVAL.
        errno::set_raw(0);
        assert_eq!((listio(99, list.as_ptr(), 1, None), errno::get()), (-1, EINVAL));
    }

    assert_eq!(s11_lowio::close(fd), 0);
}

/// Clauses: `s24_3_c_4`, `s22_8_c_4`, `s0_6_c0_6_0` (two-argument `GLIBC_2.3.3` affinity entries).
#[test]
fn compat_affinity_2arg_abi() {
    let mut mask = cpu_set_t { __bits: [0; 16] };
    assert_eq!(s24_system::niji_compat_sched_getaffinity(0, ptr::from_mut(&mut mask).cast()), 0);
    assert!(mask.__bits.iter().any(|&w| w != 0), "at least one CPU bit set");
    assert_eq!(s24_system::niji_compat_sched_setaffinity(0, ptr::from_ref(&mask).cast()), 0);

    let me = s22_threads::pthread_self();
    let mut pmask = cpu_set_t { __bits: [0; 16] };
    assert_eq!(s22_threads::niji_compat_pthread_getaffinity_np(me, &mut pmask), 0);
    assert!(pmask.__bits.iter().any(|&w| w != 0));
    assert_eq!(s22_threads::niji_compat_pthread_setaffinity_np(me, &pmask), 0);

    let mut attr = pthread_attr_t { __size: [0; 56] };
    assert_eq!(s22_threads::pthread_attr_init(&mut attr), 0);
    assert_eq!(s22_threads::niji_compat_pthread_attr_setaffinity_np(&mut attr, &pmask), 0);
    let mut got = cpu_set_t { __bits: [0; 16] };
    assert_eq!(s22_threads::niji_compat_pthread_attr_getaffinity_np(&attr, &mut got), 0);
    assert_eq!(got.__bits, pmask.__bits);
    assert_eq!(s22_threads::niji_compat_pthread_attr_setaffinity_np(&mut attr, ptr::null()), 0);
    assert_eq!(s22_threads::pthread_attr_destroy(&mut attr), 0);
}

/// Clauses: `s0_6_c0_6_0`, `s4_1_c_0`, `s20_1_c_0` (string, signal, inline-helper, and misc compat wrappers).
#[test]
fn compat_string_signal_misc_wrappers() {
    assert_eq!(s04_strings::niji_compat___strspn_c1(c"aaab".as_ptr(), i32::from(b'a')), 3);
    assert_eq!(s04_strings::niji_compat___strcspn_c1(c"xyz:1".as_ptr(), i32::from(b':')), 3);
    assert!(!s04_strings::niji_compat___strpbrk_c2(c"hello".as_ptr(), i32::from(b'l'), i32::from(b'o')).is_null());

    let mut sep_buf = *b"a:b\0";
    let mut p = sep_buf.as_mut_ptr().cast::<c_char>();
    let tok = s04_strings::niji_compat___strsep_1c(Some(&mut p), b':' as c_char);
    assert!(!tok.is_null() && !p.is_null());

    let mut tok_buf = *b"x,y\0";
    let mut save = ptr::null_mut();
    let t1 = s04_strings::niji_compat___strtok_r_1c(tok_buf.as_mut_ptr().cast(), b',' as c_char, Some(&mut save));
    assert!(!t1.is_null());

    // Failing inline-helper compat stubs return NULL with ENOSYS.
    errno::set_raw(0);
    assert!(s04_strings::niji_compat___strcpy_small().is_null() && errno::get() == ENOSYS);
    errno::set_raw(0);
    assert!(s04_strings::niji_compat___stpcpy_small().is_null() && errno::get() == ENOSYS);
    errno::set_raw(0);
    assert!(s04_strings::niji_compat___mempcpy_small().is_null() && errno::get() == ENOSYS);

    // Signal bitset and sigvec compat wrappers.
    let mut set = sigset_t { __val: [0; 16] };
    assert_eq!(s20_signals::niji_compat___sigaddset(Some(&mut set), 10), 0);
    assert_eq!(s20_signals::niji_compat___sigismember(Some(&set), 10), 1);
    assert_eq!(s20_signals::niji_compat___sigdelset(Some(&mut set), 10), 0);
    assert_eq!(s20_signals::niji_compat___sigismember(Some(&set), 10), 0);
    assert_eq!(s20_signals::niji_compat_sigvec(10, ptr::null(), ptr::null_mut()), 0);

    // Misc compat wrappers.
    assert_eq!(s15_sockets::niji_compat___ivaliduser(ptr::null_mut(), 0, c"a".as_ptr(), c"a".as_ptr()), -1);
    assert_eq!(s24_system::niji_compat_vtimes(ptr::null_mut(), ptr::null_mut()), 0);
    let mut ubuf = [0u8; 32];
    errno::set_raw(0);
    assert_eq!(s13_filesystem::niji_compat_ustat(u64::MAX, Some(&mut ubuf)), -1);
    s22_threads::niji_compat_pthread_kill_other_threads_np();
    assert_eq!(s22_threads::niji_compat_pthread_atfork(0, 0, 0), 0);

    let mut cbuf = struct__pthread_cleanup_buffer { __routine: 0, __arg: 0, __canceltype: 0, __prev: 0 };
    s22_threads::niji_compat__pthread_cleanup_push_defer(&mut cbuf, 0, ptr::null_mut());
    s22_threads::niji_compat__pthread_cleanup_pop_restore(&mut cbuf, 0);
}

/// Clauses: `s29_1_c_1`, `s0_6_c0_6_0` (`__rpc_thread_svc_*` and all 31 `xdr_*@GLIBC_2.2.5` stubs).
#[test]
fn compat_rpc_svc_and_xdr_stubs() {
    let max_p = s29_rpc_svc::niji_compat___rpc_thread_svc_max_pollfd();
    assert!(!max_p.is_null());
    let poll_p = s29_rpc_svc::niji_compat___rpc_thread_svc_pollfd();
    assert!(!poll_p.is_null());

    let check = |name: &str, rc: c_int| {
        assert_eq!((rc, errno::get()), (0, EOPNOTSUPP), "{name} returns FALSE with EOPNOTSUPP");
    };
    errno::set_raw(0); check("xdr_netobj", s29_legacy::niji_compat_xdr_netobj(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_accepted_reply", s29_legacy::niji_compat_xdr_accepted_reply(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_array", s29_legacy::niji_compat_xdr_array(ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0, 0, None));
    errno::set_raw(0); check("xdr_authdes_cred", s29_legacy::niji_compat_xdr_authdes_cred(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_authdes_verf", s29_legacy::niji_compat_xdr_authdes_verf(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_authunix_parms", s29_legacy::niji_compat_xdr_authunix_parms(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_callhdr", s29_legacy::niji_compat_xdr_callhdr(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_callmsg", s29_legacy::niji_compat_xdr_callmsg(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_cryptkeyarg", s29_legacy::niji_compat_xdr_cryptkeyarg(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_cryptkeyarg2", s29_legacy::niji_compat_xdr_cryptkeyarg2(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_cryptkeyres", s29_legacy::niji_compat_xdr_cryptkeyres(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_des_block", s29_legacy::niji_compat_xdr_des_block(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_getcredres", s29_legacy::niji_compat_xdr_getcredres(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_key_netstarg", s29_legacy::niji_compat_xdr_key_netstarg(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_key_netstres", s29_legacy::niji_compat_xdr_key_netstres(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_keybuf", s29_legacy::niji_compat_xdr_keybuf(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_keystatus", s29_legacy::niji_compat_xdr_keystatus(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_netnamestr", s29_legacy::niji_compat_xdr_netnamestr(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_opaque_auth", s29_legacy::niji_compat_xdr_opaque_auth(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_pmap", s29_legacy::niji_compat_xdr_pmap(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_pmaplist", s29_legacy::niji_compat_xdr_pmaplist(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_pointer", s29_legacy::niji_compat_xdr_pointer(ptr::null_mut(), ptr::null_mut(), 0, None));
    errno::set_raw(0); check("xdr_reference", s29_legacy::niji_compat_xdr_reference(ptr::null_mut(), ptr::null_mut(), 0, None));
    errno::set_raw(0); check("xdr_rejected_reply", s29_legacy::niji_compat_xdr_rejected_reply(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_replymsg", s29_legacy::niji_compat_xdr_replymsg(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_rmtcall_args", s29_legacy::niji_compat_xdr_rmtcall_args(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_rmtcallres", s29_legacy::niji_compat_xdr_rmtcallres(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_union", s29_legacy::niji_compat_xdr_union(ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null(), None));
    errno::set_raw(0); check("xdr_unixcred", s29_legacy::niji_compat_xdr_unixcred(ptr::null_mut(), ptr::null_mut()));
    errno::set_raw(0); check("xdr_vector", s29_legacy::niji_compat_xdr_vector(ptr::null_mut(), ptr::null_mut(), 0, 0, None));

    errno::set_raw(0);
    assert_eq!((s29_legacy::niji_compat_xdr_sizeof(None, ptr::null_mut()), errno::get()), (0, EOPNOTSUPP));
}

/// Clauses: `s0_6_c0_6_0`, `s10_0_c2_0` (end-to-end `.symver` binding and execution of closed compat symbols).
#[test]
fn symver_phase15_compat_symbols_bind_and_run() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let products = root.join("target/niji");
    let libc_so = products.join("libc.so.6");
    let libm_so = products.join("libm.so.6");
    let ldso = products.join("ld-linux-x86-64.so.2");
    if !libc_so.exists() || !libm_so.exists() || !ldso.exists() || !products.join("niji-crt1.o").exists() {
        skip_note::skipped("skipped: products not built in target/niji");
        return;
    }
    for tool in ["cc", "readelf"] {
        if skip_note::missing(tool) {
            skip_note::skipped(&format!("skipped: no {tool}"));
            return;
        }
    }

    // 1. Verify readelf --dyn-syms on libm.so.6 and libc.so.6 exports the closed compat symbols.
    let dynsyms = |so: &PathBuf| -> BTreeSet<String> {
        let out = Command::new("readelf").args(["--dyn-syms", "-W"]).arg(so).output().unwrap();
        assert!(out.status.success(), "readelf failed on {}", so.display());
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                (f.len() >= 8 && f[0].ends_with(':') && f[6] != "UND").then(|| f[7].to_string())
            })
            .collect()
    };
    let libm_syms = dynsyms(&libm_so);
    for want in [
        "_LIB_VERSION@GLIBC_2.2.5",
        "matherr@GLIBC_2.2.5",
        "exp10f@GLIBC_2.2.5",
        "lgamma@GLIBC_2.2.5",
        "lgammaf@GLIBC_2.2.5",
        "lgammal@GLIBC_2.2.5",
        "totalorder@GLIBC_2.25",
        "totalorderf@GLIBC_2.25",
        "totalorderl@GLIBC_2.25",
        "totalorderf128@GLIBC_2.26",
        "totalorderf32@GLIBC_2.27",
        "totalorderf32x@GLIBC_2.27",
        "totalorderf64@GLIBC_2.27",
        "totalorderf64x@GLIBC_2.27",
        "totalordermag@GLIBC_2.25",
        "totalordermagf@GLIBC_2.25",
        "totalordermagl@GLIBC_2.25",
        "totalordermagf128@GLIBC_2.26",
        "totalordermagf32@GLIBC_2.27",
        "totalordermagf32x@GLIBC_2.27",
        "totalordermagf64@GLIBC_2.27",
        "totalordermagf64x@GLIBC_2.27",
    ] {
        assert!(libm_syms.contains(want), "libm.so.6 missing {want}");
    }

    let libc_syms = dynsyms(&libc_so);
    for want in [
        "_res@GLIBC_2.2.5",
        "rpc_createerr@GLIBC_2.2.5",
        "svc_fdset@GLIBC_2.2.5",
        "svc_max_pollfd@GLIBC_2.2.5",
        "svc_pollfd@GLIBC_2.2.5",
        "svcauthdes_stats@GLIBC_2.2.5",
        "__key_decryptsession_pk_LOCAL@GLIBC_2.2.5",
        "__key_encryptsession_pk_LOCAL@GLIBC_2.2.5",
        "__key_gendes_LOCAL@GLIBC_2.2.5",
        "__res_hnok@GLIBC_2.2.5",
        "__res_query@GLIBC_2.2.5",
        "__strcpy_small@GLIBC_2.2.5",
        "nftw@GLIBC_2.2.5",
        "regexec@GLIBC_2.2.5",
        "quick_exit@GLIBC_2.10",
        "posix_spawn@GLIBC_2.2.5",
        "lio_listio@GLIBC_2.2.5",
        "timer_create@GLIBC_2.2.5",
        "sched_getaffinity@GLIBC_2.3.3",
        "pthread_getaffinity_np@GLIBC_2.3.3",
        "pthread_atfork@GLIBC_2.2.5",
        "__rpc_thread_svc_max_pollfd@GLIBC_2.2.5",
        "xdr_netobj@GLIBC_2.2.5",
        "xdr_sizeof@GLIBC_2.2.5",
    ] {
        assert!(libc_syms.contains(want), "libc.so.6 missing {want}");
    }

    // 2. Compile and run a C program binding old compat versions with `.symver` under libniji's ld.so.
    let work = scratch::Scratch::dir("compat-symver");
    let lib = work.join("lib");
    let soname = work.join("soname");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&soname).unwrap();
    for (installed, prod) in [
        ("crt1.o", "niji-crt1.o"),
        ("Scrt1.o", "niji-crt1.o"),
        ("crti.o", "niji-crti.o"),
        ("crtn.o", "niji-crtn.o"),
        ("libc_nonshared.a", "libc_nonshared.a"),
    ] {
        std::os::unix::fs::symlink(products.join(prod), lib.join(installed)).unwrap();
    }
    std::fs::write(
        soname.join("libc.so"),
        format!(
            "GROUP ( \"{}\" \"{}\" AS_NEEDED ( \"{}\" ) )\n",
            libc_so.display(),
            lib.join("libc_nonshared.a").display(),
            ldso.display(),
        ),
    )
    .unwrap();
    std::fs::write(soname.join("libm.so"), format!("GROUP ( \"{}\" )\n", libm_so.display())).unwrap();

    let c_src = r#"
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern int c_LIB_VERSION;
__asm__(".symver c_LIB_VERSION, _LIB_VERSION@GLIBC_2.2.5");
int c_matherr(void *);
__asm__(".symver c_matherr, matherr@GLIBC_2.2.5");
float c_exp10f(float);
__asm__(".symver c_exp10f, exp10f@GLIBC_2.2.5");
double c_lgamma(double);
__asm__(".symver c_lgamma, lgamma@GLIBC_2.2.5");
int c_totalorder(double, double);
__asm__(".symver c_totalorder, totalorder@GLIBC_2.25");
int c_totalorderl(long double, long double);
__asm__(".symver c_totalorderl, totalorderl@GLIBC_2.25");
int c_totalorderf128(__float128, __float128);
__asm__(".symver c_totalorderf128, totalorderf128@GLIBC_2.26");
int c_totalordermagl(long double, long double);
__asm__(".symver c_totalordermagl, totalordermagl@GLIBC_2.25");
int c_totalordermagf128(__float128, __float128);
__asm__(".symver c_totalordermagf128, totalordermagf128@GLIBC_2.26");

int c_res_hnok(const char *);
__asm__(".symver c_res_hnok, __res_hnok@GLIBC_2.2.5");
size_t c_strcspn_c1(const char *, int);
__asm__(".symver c_strcspn_c1, __strcspn_c1@GLIBC_2.2.5");
char *c_strcpy_small(void);
__asm__(".symver c_strcpy_small, __strcpy_small@GLIBC_2.2.5");
int c_timer_create(int, void *, int *);
__asm__(".symver c_timer_create, timer_create@GLIBC_2.2.5");
int c_timer_delete(int);
__asm__(".symver c_timer_delete, timer_delete@GLIBC_2.2.5");
int c_sched_getaffinity(int, void *);
__asm__(".symver c_sched_getaffinity, sched_getaffinity@GLIBC_2.3.3");
int c_xdr_netobj(void *, void *);
__asm__(".symver c_xdr_netobj, xdr_netobj@GLIBC_2.2.5");

extern unsigned char c_res[568];
__asm__(".symver c_res, _res@GLIBC_2.2.5");
extern unsigned char c_rpc_createerr[32];
__asm__(".symver c_rpc_createerr, rpc_createerr@GLIBC_2.2.5");
extern void *__res_state(void);
extern int __res_init(void);

int main(void) {
    if (c_LIB_VERSION != 2) return 1;
    if (c_matherr(NULL) != 0) return 2;
    if (!(c_exp10f(2.0f) > 99.9f && c_exp10f(2.0f) < 100.1f)) return 3;
    if (!(c_lgamma(3.0) > 0.69 && c_lgamma(3.0) < 0.70)) return 4;
    if (c_totalorder(-0.0, 0.0) != 1 || c_totalorder(0.0, -0.0) != 0) return 5;
    if (c_totalorderl(-0.0L, 0.0L) != 1 || c_totalorderl(0.0L, -0.0L) != 0) return 6;
    if (c_totalorderf128((__float128)-0.0, (__float128)0.0) != 1) return 7;
    if (c_totalorderf128((__float128)0.0, (__float128)-0.0) != 0) return 8;
    if (c_totalordermagl(1.0L, -2.0L) != 1 || c_totalordermagl(-2.0L, 1.0L) != 0) return 9;
    if (c_totalordermagf128((__float128)1.0, (__float128)-2.0) != 1) return 10;
    if (c_res_hnok("example.com") == 0) return 11;
    if (c_strcspn_c1("abc:d", ':') != 3) return 12;
    errno = 0;
    if (c_strcpy_small() != NULL || errno != ENOSYS) return 13;
    int tid[2] = { 0x11111111, 0x22222222 };
    if (c_timer_create(1, NULL, &tid[0]) != 0 || tid[1] != 0x22222222) return 14;
    if (c_timer_delete(tid[0]) != 0) return 15;
    unsigned char mask[128];
    memset(mask, 0, sizeof(mask));
    if (c_sched_getaffinity(0, mask) != 0) return 16;
    errno = 0;
    if (c_xdr_netobj(NULL, NULL) != 0 || errno != EOPNOTSUPP) return 17;
    if (c_res[0] != 0 || c_rpc_createerr[0] != 0) return 18;
    if (__res_state() != (void *)c_res) return 19;
    if (__res_init() != 0) return 20;
    int any_nonzero = 0;
    for (size_t i = 0; i < sizeof(c_res); i++) {
        if (c_res[i] != 0) { any_nonzero = 1; break; }
    }
    if (!any_nonzero) return 21;
    return 0;
}
"#;
    let src_path = work.join("compat_probe.c");
    let obj_path = work.join("compat_probe.o");
    let exe_path = work.join("compat_probe");
    std::fs::write(&src_path, c_src).unwrap();

    let comp = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-fPIE", "-fno-builtin", "-c"])
        .arg(&src_path)
        .arg("-o")
        .arg(&obj_path)
        .output()
        .unwrap();
    assert!(comp.status.success(), "compile failed: {}", String::from_utf8_lossy(&comp.stderr));

    let link = Command::new("cc")
        .arg(format!("-B{}", lib.display()))
        .arg(format!("-Wl,--dynamic-linker={}", ldso.display()))
        .arg(format!("-L{}", soname.display()))
        .arg(format!("-Wl,-rpath-link={}", products.display()))
        .arg(&obj_path)
        .arg("-lm")
        .arg("-o")
        .arg(&exe_path)
        .output()
        .unwrap();
    assert!(link.status.success(), "link failed: {}", String::from_utf8_lossy(&link.stderr));

    let run = Command::new("env")
        .arg(format!("LD_LIBRARY_PATH={}", products.display()))
        .arg(&exe_path)
        .env_clear()
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "compat_probe exited {:?}; stderr: {}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
}
