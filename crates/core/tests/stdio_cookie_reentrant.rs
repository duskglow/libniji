//! Re-entrant `fopencookie` callback soundness and deferred slot release tests.
//! Spec §12.2 (`fclose`: s12_2_c_4), §12.3 (`fopencookie`: s12_3_c_3),
//! §12.4 (`fflush`: s12_4_c_3_2), §12.5 (`fread`/`fwrite`), §12.8 (`ferror`/`clearerr`/`ftell`).
#![no_builtins]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::panic,
    missing_docs
)]

use core::ptr::{null_mut, with_exposed_provenance_mut, without_provenance_mut};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use niji_abi::ctypes::{c_char, c_int, c_void};
use niji_abi::layout::{cookie_io_functions_t, va_list, FILE};
use niji_boundary::errno;
use niji_boundary::posix::s04_strings as st;
use niji_boundary::posix::s12_stdio as x;
use niji_boundary::selftest;
use niji_rt::thread::mode::{self, Now};

const EOF: c_int = -1;
const EBADF: i32 = 9;
const EIO: i32 = 5;
const SEEK_SET: c_int = 0;
const SEEK_CUR: c_int = 1;
const IOLBF: c_int = 1;
const PROBE: &str = "NIJI_COOKIE_REENTRANT_PROBE";

#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteAction {
    None,
    ReentrantOps,
    FailOnce,
    ReentrantFclose,
    ReentrantFprintf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadAction {
    None,
    ReentrantOps,
    ReentrantFclose,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeekAction {
    None,
    ReentrantOps,
    ClearErr,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloseAction {
    None,
    ReentrantFclose,
}

struct CookieState {
    fp: usize,
    written: Vec<u8>,
    input: Vec<u8>,
    ipos: usize,
    write_calls: usize,
    read_calls: usize,
    seek_calls: usize,
    close_calls: usize,
    write_action: WriteAction,
    read_action: ReadAction,
    seek_action: SeekAction,
    close_action: CloseAction,
    saw_ferror_before: c_int,
    saw_ferror_after: c_int,
    saw_ftell: i64,
    saw_fflush: c_int,
    saw_write_calls_after_fflush: usize,
    saw_nested_read: Vec<u8>,
    saw_inner_fclose: c_int,
    saw_second_fclose: c_int,
    saw_second_fclose_errno: i32,
    saw_blocks_after_inner_fclose: i64,
    saw_inner_fprintf: [c_int; 3],
}

impl CookieState {
    fn new(input: &[u8]) -> Self {
        Self {
            fp: 0,
            written: Vec::new(),
            input: input.to_vec(),
            ipos: 0,
            write_calls: 0,
            read_calls: 0,
            seek_calls: 0,
            close_calls: 0,
            write_action: WriteAction::None,
            read_action: ReadAction::None,
            seek_action: SeekAction::None,
            close_action: CloseAction::None,
            saw_ferror_before: -1,
            saw_ferror_after: -1,
            saw_ftell: -99,
            saw_fflush: -99,
            saw_write_calls_after_fflush: 99,
            saw_nested_read: Vec::new(),
            saw_inner_fclose: -99,
            saw_second_fclose: -99,
            saw_second_fclose_errno: 0,
            saw_blocks_after_inner_fclose: -99,
            saw_inner_fprintf: [-99; 3],
        }
    }
}

static STATES: Mutex<Vec<CookieState>> = Mutex::new(Vec::new());

fn new_state(input: &[u8]) -> usize {
    let mut all = STATES.lock().unwrap();
    all.push(CookieState::new(input));
    all.len()
}

fn with_state<T>(id: usize, f: impl FnOnce(&mut CookieState) -> T) -> T {
    f(&mut STATES.lock().unwrap()[id - 1])
}

fn fp_of(addr: usize) -> *mut FILE {
    with_exposed_provenance_mut(addr)
}

fn stream_vfprintf_ints(fp: *mut FILE, fmt: &str, args: &[u64]) -> c_int {
    let mut words = args.to_vec();
    words.push(0);
    let area: Vec<u128> = words
        .chunks(2)
        .map(|c| u128::from(c[0]) | (u128::from(*c.get(1).unwrap_or(&0)) << 64))
        .collect();
    let mut ap = va_list {
        gp_offset: 48,
        fp_offset: 304,
        overflow_arg_area: area.as_ptr().expose_provenance(),
        reg_save_area: 0,
    };
    let f = CString::new(fmt).unwrap();
    let rc = x::vfprintf(fp, f.as_ptr().cast::<c_char>(), (&raw mut ap).cast::<c_void>());
    let _ = area;
    rc
}

extern "C" fn cb_write(id: usize, buf: *const c_char, n: usize) -> isize {
    let (fp_addr, action) = with_state(id, |s| {
        s.write_calls += 1;
        let act = s.write_action;
        if act != WriteAction::None {
            s.write_action = WriteAction::None;
        }
        (s.fp, act)
    });

    if action == WriteAction::FailOnce {
        errno::set_raw(EIO);
        return -1;
    }

    let mut copy = vec![0u8; n];
    if n > 0 {
        st::memcpy(copy.as_mut_ptr().cast(), buf.cast(), n);
    }

    match action {
        WriteAction::ReentrantOps => {
            let fp = fp_of(fp_addr);
            let fe = x::ferror(fp);
            x::clearerr(fp);
            let pos = x::ftell(fp);
            let fl = x::fflush(fp);
            let calls_after_fl = with_state(id, |s| s.write_calls);
            let nested = b"nested";
            let nw = x::fwrite(nested.as_ptr().cast(), 1, nested.len(), fp);
            assert_eq!(nw, nested.len(), "nested fwrite inside write callback");
            with_state(id, |s| {
                s.saw_ferror_before = fe;
                s.saw_ftell = pos;
                s.saw_fflush = fl;
                s.saw_write_calls_after_fflush = calls_after_fl;
            });
        }
        WriteAction::ReentrantFclose => {
            let fp = fp_of(fp_addr);
            let rc1 = x::fclose(fp);
            let mid_blocks = selftest::caller_blocks();
            errno::set_raw(0);
            let rc2 = x::fclose(fp);
            let err2 = errno::get();
            with_state(id, |s| {
                s.saw_inner_fclose = rc1;
                s.saw_blocks_after_inner_fclose = mid_blocks;
                s.saw_second_fclose = rc2;
                s.saw_second_fclose_errno = err2;
            });
        }
        WriteAction::ReentrantFprintf => {
            let fp = fp_of(fp_addr);
            let r0 = stream_vfprintf_ints(fp, "X=%u|Y=%u|Z=%u", &[1, 2, 3]);
            let r1 = stream_vfprintf_ints(fp, "P=%o|Q=%o|R=%o", &[4, 5, 6]);
            let r2 = stream_vfprintf_ints(fp, "M=%u", &[7]);
            with_state(id, |s| s.saw_inner_fprintf = [r0, r1, r2]);
        }
        WriteAction::None | WriteAction::FailOnce => {}
    }

    with_state(id, |s| s.written.extend_from_slice(&copy));
    n as isize
}

extern "C" fn cb_read(id: usize, buf: *mut c_char, n: usize) -> isize {
    let (fp_addr, action) = with_state(id, |s| {
        s.read_calls += 1;
        let act = s.read_action;
        if act != ReadAction::None {
            s.read_action = ReadAction::None;
        }
        (s.fp, act)
    });

    match action {
        ReadAction::ReentrantOps => {
            let fp = fp_of(fp_addr);
            let fe = x::ferror(fp);
            x::clearerr(fp);
            let pos = x::ftell(fp);
            let fl = x::fflush(fp);
            let mut inner = [0u8; 2];
            let got = x::fread(inner.as_mut_ptr().cast(), 1, inner.len(), fp);
            with_state(id, |s| {
                s.saw_ferror_before = fe;
                s.saw_ftell = pos;
                s.saw_fflush = fl;
                s.saw_nested_read = inner[..got].to_vec();
            });
            let outer = b"AB";
            let k = n.min(outer.len());
            if k > 0 {
                st::memcpy(buf.cast(), outer.as_ptr().cast(), k);
            }
            return k as isize;
        }
        ReadAction::ReentrantFclose => {
            let fp = fp_of(fp_addr);
            let rc1 = x::fclose(fp);
            let mid_blocks = selftest::caller_blocks();
            with_state(id, |s| {
                s.saw_inner_fclose = rc1;
                s.saw_blocks_after_inner_fclose = mid_blocks;
            });
            return 0;
        }
        ReadAction::None => {}
    }

    with_state(id, |s| {
        let avail = s.input.len().saturating_sub(s.ipos);
        let k = n.min(avail).min(2);
        if k > 0 {
            st::memcpy(buf.cast(), s.input[s.ipos..].as_ptr().cast(), k);
            s.ipos += k;
        }
        k as isize
    })
}

extern "C" fn cb_seek(id: usize, pos: Option<&mut i64>, whence: c_int) -> c_int {
    let (fp_addr, action) = with_state(id, |s| {
        s.seek_calls += 1;
        let act = s.seek_action;
        if act != SeekAction::None {
            s.seek_action = SeekAction::None;
        }
        (s.fp, act)
    });

    match action {
        SeekAction::ReentrantOps => {
            let fp = fp_of(fp_addr);
            let fe = x::ferror(fp);
            x::clearerr(fp);
            let fl = x::fflush(fp);
            let nw = x::fwrite(b"Z".as_ptr().cast(), 1, 1, fp);
            assert_eq!(nw, 1, "nested fwrite inside seek callback");
            with_state(id, |s| {
                s.saw_ferror_before = fe;
                s.saw_fflush = fl;
            });
        }
        SeekAction::ClearErr => {
            let fp = fp_of(fp_addr);
            let before = x::ferror(fp);
            x::clearerr(fp);
            let after = x::ferror(fp);
            with_state(id, |s| {
                s.saw_ferror_before = before;
                s.saw_ferror_after = after;
            });
        }
        SeekAction::None => {}
    }

    let Some(p) = pos else { return -1 };
    with_state(id, |s| {
        let base = match whence {
            SEEK_SET => 0i64,
            SEEK_CUR => s.ipos as i64,
            _ => s.input.len().max(s.written.len()) as i64,
        };
        let next = base + *p;
        if next < 0 {
            return -1;
        }
        s.ipos = next as usize;
        *p = next;
        0
    })
}

extern "C" fn cb_close(id: usize) -> c_int {
    let (fp_addr, action) = with_state(id, |s| {
        s.close_calls += 1;
        let act = s.close_action;
        if act != CloseAction::None {
            s.close_action = CloseAction::None;
        }
        (s.fp, act)
    });

    if action == CloseAction::ReentrantFclose {
        let fp = fp_of(fp_addr);
        let rc = x::fclose(fp);
        let mid_blocks = selftest::caller_blocks();
        with_state(id, |s| {
            s.saw_inner_fclose = rc;
            s.saw_blocks_after_inner_fclose = mid_blocks;
        });
    }
    0
}

fn open_cookie(id: usize, mode_str: &str) -> *mut FILE {
    let fns = cookie_io_functions_t {
        read: cb_read as *const () as usize,
        write: cb_write as *const () as usize,
        seek: cb_seek as *const () as usize,
        close: cb_close as *const () as usize,
    };
    let m = CString::new(mode_str).unwrap();
    let fp = x::fopencookie(without_provenance_mut(id), m.as_ptr(), fns);
    assert!(!fp.is_null(), "fopencookie({mode_str}) failed");
    with_state(id, |s| s.fp = fp.expose_provenance());
    fp
}

/// Run `body` in a single-threaded child process with `niji_rt::thread::mode::start()` active
/// so `mode::now()` is `Now::Alone`.
fn run_alone(test: &str, name: &str, body: impl FnOnce()) {
    match std::env::var(PROBE).ok().as_deref() {
        Some(p) if p == name => {
            mode::start();
            assert!(matches!(mode::now(), Now::Alone(_)), "expected Now::Alone in single-threaded child");
            body();
        }
        Some(_) => {}
        None => {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test, "--exact", "--include-ignored", "--test-threads=1", "--nocapture"])
                .env(PROBE, name)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success() && stdout.contains("running 1 test"),
                "{test}/{name} failed in single-threaded child ({:?}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
                out.status,
            );
        }
    }
}

/// Run `body` while a live sibling thread holds the process in `Now::Shared`.
fn run_shared(body: impl FnOnce()) {
    mode::leave();
    let ready = std::sync::Arc::new(AtomicBool::new(false));
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let (r2, s2) = (ready.clone(), stop.clone());
    let helper = std::thread::spawn(move || {
        r2.store(true, Ordering::Release);
        while !s2.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
    });
    while !ready.load(Ordering::Acquire) {
        std::thread::yield_now();
    }
    assert!(matches!(mode::now(), Now::Shared(_)), "expected Now::Shared with sibling thread");
    body();
    stop.store(true, Ordering::Release);
    helper.join().unwrap();
}

fn check_reentrant_write_ops() {
    let b0 = selftest::caller_blocks();
    let id = new_state(b"");
    let fp = open_cookie(id, "w+");
    with_state(id, |s| s.write_action = WriteAction::ReentrantOps);

    let outer = b"outer";
    assert_eq!(x::fwrite(outer.as_ptr().cast(), 1, outer.len(), fp), outer.len());
    assert_eq!(x::fflush(fp), 0);

    with_state(id, |s| {
        assert_eq!(s.saw_ferror_before, 0, "ferror inside write callback");
        assert_eq!(s.saw_ftell, 0, "ftell inside write callback must not double-count detached bytes");
        assert_eq!(s.saw_fflush, 0, "nested fflush inside write callback");
        assert_eq!(s.saw_write_calls_after_fflush, 1, "nested fflush must not re-flush in-flight bytes");
        assert_eq!(s.write_calls, 1, "exactly one write hook call during outer flush");
        assert_eq!(s.written.as_slice(), b"outer", "outer bytes written once without corruption");
    });

    // Nested fwrite("nested") buffered during the callback must survive and flush next.
    assert_eq!(x::fflush(fp), 0);
    with_state(id, |s| {
        assert_eq!(s.write_calls, 2);
        assert_eq!(s.written.as_slice(), b"outernested");
    });

    // Verify clearerr() inside a callback survives cookie_reload + store.
    with_state(id, |s| s.write_action = WriteAction::FailOnce);
    assert_eq!(x::fwrite(b"x".as_ptr().cast(), 1, 1, fp), 1);
    assert_eq!(x::fflush(fp), EOF);
    assert_ne!(x::ferror(fp), 0, "ferror set after failed write");
    with_state(id, |s| s.seek_action = SeekAction::ClearErr);
    assert_eq!(x::ftell(fp), 0);
    with_state(id, |s| {
        assert_ne!(s.saw_ferror_before, 0);
        assert_eq!(s.saw_ferror_after, 0);
    });
    assert_eq!(x::ferror(fp), 0, "clearerr inside seek callback must persist after return");

    assert_eq!(x::fclose(fp), 0);
    assert_eq!(with_state(id, |s| s.close_calls), 1);
    assert_eq!(selftest::caller_blocks(), b0, "all slot and buffer blocks freed");
}

fn check_reentrant_read_ops() {
    let b0 = selftest::caller_blocks();
    let id = new_state(b"XY");
    let fp = open_cookie(id, "r+");
    with_state(id, |s| s.read_action = ReadAction::ReentrantOps);

    let mut out = [0u8; 2];
    assert_eq!(x::fread(out.as_mut_ptr().cast(), 1, out.len(), fp), 2);
    assert_eq!(&out, b"AB", "outer fread receives outer callback bytes cleanly");

    with_state(id, |s| {
        assert_eq!(s.saw_ferror_before, 0);
        assert_eq!(s.saw_ftell, 0);
        assert_eq!(s.saw_fflush, 0);
        assert_eq!(s.saw_nested_read.as_slice(), b"XY", "nested fread inside read callback");
        assert_eq!(s.read_calls, 2);
    });

    assert_eq!(x::fclose(fp), 0);
    assert_eq!(with_state(id, |s| s.close_calls), 1);
    assert_eq!(selftest::caller_blocks(), b0);
}

fn check_reentrant_seek_ops() {
    let b0 = selftest::caller_blocks();
    let id = new_state(b"0123456789");
    let fp = open_cookie(id, "r+");
    with_state(id, |s| s.seek_action = SeekAction::ReentrantOps);

    assert_eq!(x::fseek(fp, 4, SEEK_SET), 0);
    with_state(id, |s| {
        assert_eq!(s.saw_ferror_before, 0);
        assert_eq!(s.saw_fflush, 0);
        assert_eq!(s.seek_calls, 1);
    });
    assert_eq!(x::ftell(fp), 4);
    assert_eq!(x::fclose(fp), 0);
    assert_eq!(selftest::caller_blocks(), b0);
}

fn check_reentrant_fclose_in_write() {
    let b0 = selftest::caller_blocks();
    let id = new_state(b"");
    let fp = open_cookie(id, "w");
    assert_eq!(selftest::caller_blocks(), b0 + 1, "slot allocated");
    assert_eq!(x::fwrite(b"bye".as_ptr().cast(), 1, 3, fp), 3);
    assert_eq!(selftest::caller_blocks(), b0 + 2, "slot + buffer allocated");

    with_state(id, |s| s.write_action = WriteAction::ReentrantFclose);
    assert_eq!(x::fflush(fp), 0);

    with_state(id, |s| {
        assert_eq!(s.saw_inner_fclose, 0, "inner fclose succeeds");
        assert_eq!(s.close_calls, 1, "close hook called once");
        assert_eq!(
            s.saw_blocks_after_inner_fclose,
            b0 + 1,
            "slot must stay pinned until outer cookie operation returns and unlocks"
        );
        assert_eq!(s.saw_second_fclose, EOF, "second nested fclose rejected after seal cleared");
        assert_eq!(s.saw_second_fclose_errno, EBADF);
        assert_eq!(s.written.as_slice(), b"bye");
    });
    assert_eq!(selftest::caller_blocks(), b0, "deferred slot release frees slot once outer returns");
}

fn check_reentrant_fclose_in_read_and_close() {
    // 1. Re-entrant fclose inside read callback
    let b0 = selftest::caller_blocks();
    let id = new_state(b"abcd");
    let fp = open_cookie(id, "r");
    with_state(id, |s| s.read_action = ReadAction::ReentrantFclose);
    let mut buf = [0u8; 4];
    assert_eq!(x::fread(buf.as_mut_ptr().cast(), 1, buf.len(), fp), 0);
    with_state(id, |s| {
        assert_eq!(s.saw_inner_fclose, 0);
        assert_eq!(s.close_calls, 1);
        assert_eq!(s.saw_blocks_after_inner_fclose, b0 + 1, "slot pinned across read callback");
    });
    assert_eq!(selftest::caller_blocks(), b0, "deferred slot freed after fread returns");

    // 2. Re-entrant fclose inside close callback
    let b0 = selftest::caller_blocks();
    let id = new_state(b"");
    let fp = open_cookie(id, "w");
    assert_eq!(x::fwrite(b"hi".as_ptr().cast(), 1, 2, fp), 2);
    with_state(id, |s| s.close_action = CloseAction::ReentrantFclose);
    assert_eq!(x::fclose(fp), 0);
    with_state(id, |s| {
        assert_eq!(s.close_calls, 1, "close hook must not run twice on re-entrant fclose");
        assert_eq!(s.saw_inner_fclose, 0);
        assert_eq!(s.saw_blocks_after_inner_fclose, b0 + 1, "slot pinned across close callback");
        assert_eq!(s.written.as_slice(), b"hi");
    });
    assert_eq!(selftest::caller_blocks(), b0, "deferred slot freed after outer fclose returns");
}

/// s12_3_c_3, s12_4_c_3_2, s12_8: re-entrant `ferror`, `clearerr`, `ftell`, `fflush`, `fwrite`
/// from a `fopencookie` write/seek callback in single-threaded (`Now::Alone`) mode.
#[test]
fn reentrant_write_callback_ops_alone() {
    run_alone("reentrant_write_callback_ops_alone", "write_alone", check_reentrant_write_ops);
}

/// s12_3_c_3, s12_4_c_3_2, s12_8: re-entrant `ferror`, `clearerr`, `ftell`, `fflush`, `fwrite`
/// from a `fopencookie` write/seek callback in multi-threaded (`Now::Shared`) mode.
#[test]
fn reentrant_write_callback_ops_shared() {
    run_shared(check_reentrant_write_ops);
}

/// s12_3_c_3, s12_4_c_3_2, s12_8: re-entrant `ferror`, `clearerr`, `ftell`, `fflush`, `fread`
/// from a `fopencookie` read callback in single-threaded (`Now::Alone`) mode.
#[test]
fn reentrant_read_callback_ops_alone() {
    run_alone("reentrant_read_callback_ops_alone", "read_alone", check_reentrant_read_ops);
}

/// s12_3_c_3, s12_4_c_3_2, s12_8: re-entrant `ferror`, `clearerr`, `ftell`, `fflush`, `fread`
/// from a `fopencookie` read callback in multi-threaded (`Now::Shared`) mode.
#[test]
fn reentrant_read_callback_ops_shared() {
    run_shared(check_reentrant_read_ops);
}

/// s12_3_c_3, s12_8: re-entrant `ferror`, `clearerr`, `fflush`, `fwrite` from a `fopencookie`
/// seek callback in both single-threaded (`Now::Alone`) and multi-threaded (`Now::Shared`) modes.
#[test]
fn reentrant_seek_callback_ops() {
    run_alone("reentrant_seek_callback_ops", "seek_alone", check_reentrant_seek_ops);
    if std::env::var(PROBE).is_err() {
        run_shared(check_reentrant_seek_ops);
    }
}

/// s12_3_c_3, s12_2_c_4: re-entrant `fclose(fp)` inside a `fopencookie` write callback defers
/// freeing the slot until the outer call finishes (no UAF, no leak) in `Now::Alone` mode.
#[test]
fn reentrant_fclose_in_write_callback_alone() {
    run_alone("reentrant_fclose_in_write_callback_alone", "fclose_alone", check_reentrant_fclose_in_write);
}

/// s12_3_c_3, s12_2_c_4: re-entrant `fclose(fp)` inside a `fopencookie` write callback defers
/// freeing the slot until the outer call unlocks `StreamLock` (no UAF, no leak) in `Now::Shared` mode.
#[test]
fn reentrant_fclose_in_write_callback_shared() {
    run_shared(check_reentrant_fclose_in_write);
}

/// s12_3_c_3, s12_2_c_4: re-entrant `fclose(fp)` inside `fopencookie` read and close callbacks
/// in both `Now::Alone` and `Now::Shared` modes.
#[test]
fn reentrant_fclose_in_read_and_close_callbacks() {
    run_alone("reentrant_fclose_in_read_and_close_callbacks", "fclose_rc_alone", check_reentrant_fclose_in_read_and_close);
    if std::env::var(PROBE).is_err() {
        run_shared(check_reentrant_fclose_in_read_and_close);
    }
}

/// s12_3_c_3, s12_2_c_4, no spec clause (slot reuse): repeated `fopencookie` + I/O + `fclose`
/// lifecycle (including re-entrant closes) frees every slot cleanly and works across allocator
/// reuse of freed `FILE` addresses.
#[test]
fn cookie_fclose_lifecycle_and_slot_reuse() {
    let b0 = selftest::caller_blocks();
    let mut seen_addrs = std::collections::HashSet::new();
    let mut reused = false;
    for i in 0..64usize {
        let id = new_state(b"hello");
        let fp = open_cookie(id, "w+");
        let addr = fp.expose_provenance();
        if !seen_addrs.insert(addr) {
            reused = true;
        }
        let msg = format!("iter-{i:02}");
        assert_eq!(x::fwrite(msg.as_ptr().cast(), 1, msg.len(), fp), msg.len());
        if i % 4 == 0 {
            with_state(id, |s| s.write_action = WriteAction::ReentrantFclose);
            assert_eq!(x::fflush(fp), 0);
        } else {
            assert_eq!(x::fflush(fp), 0);
            assert_eq!(x::fseek(fp, 0, SEEK_SET), 0);
            let mut rb = [0u8; 2];
            assert_eq!(x::fread(rb.as_mut_ptr().cast(), 1, rb.len(), fp), 2);
            assert_eq!(&rb, b"he");
            assert_eq!(x::fclose(fp), 0);
        }
        with_state(id, |s| {
            assert_eq!(s.written.as_slice(), msg.as_bytes());
            assert_eq!(s.close_calls, 1);
        });
        assert_eq!(selftest::caller_blocks(), b0, "no leaked blocks at iteration {i}");
    }
    assert!(reused, "allocator should reuse freed FILE slot addresses across 64 open/close cycles");
    let _ = null_mut::<FILE>();
}

fn check_reentrant_fprintf_past_plan_slot_after() {
    let b0 = selftest::caller_blocks();
    let id = new_state(b"");
    let fp = open_cookie(id, "w");
    assert_eq!(x::setvbuf(fp, null_mut(), IOLBF, 0), 0);

    // Exceed PlanSlot::AFTER (8) formatted calls on the same format string before triggering
    // re-entrant vfprintf inside the cookie write callback mid-call.
    let fmt = "outer=%d\nmid=%d\ntail=%x\n";
    for i in 0..12u64 {
        let want = format!("outer={i}\nmid={}\ntail={i:x}\n", i + 100);
        assert_eq!(stream_vfprintf_ints(fp, fmt, &[i, i + 100, i]), want.len() as c_int);
    }

    with_state(id, |s| {
        s.written.clear();
        s.write_action = WriteAction::ReentrantFprintf;
    });
    let rc = stream_vfprintf_ints(fp, fmt, &[12, 34, 0x2a]);
    assert_eq!(rc, "outer=12\nmid=34\ntail=2a\n".len() as c_int);
    assert_eq!(x::fclose(fp), 0);

    with_state(id, |s| {
        assert_eq!(s.saw_inner_fprintf, [11, 11, 3]);
        assert_eq!(
            s.written.as_slice(),
            b"outer=12\nmid=X=1|Y=2|Z=3P=4|Q=5|R=6M=734\ntail=2a\n",
            "re-entrant fprintf must not alias or corrupt outer format plan"
        );
    });
    assert_eq!(selftest::caller_blocks(), b0);
}

/// s12_3_c_3, s12_6: re-entrant `vfprintf` inside a `fopencookie` write callback after
/// `PlanSlot::AFTER` formatted calls must not alias or overwrite the outer call's cached plan.
#[test]
fn reentrant_fprintf_past_plan_slot_after() {
    run_alone(
        "reentrant_fprintf_past_plan_slot_after",
        "fprintf_plan_alone",
        check_reentrant_fprintf_past_plan_slot_after,
    );
    if std::env::var(PROBE).is_err() {
        run_shared(check_reentrant_fprintf_past_plan_slot_after);
    }
}
