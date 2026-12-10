//! Scratch reach markers (BOUNDARY-TEST-REACH-2 measurement; never lands).
//!
//! The first call of an instrumented function in a process creates the empty file
//! `/tmp/niji-reach/<tag>@<id>`, where `<tag>` is `NEXTEST_BINARY_ID` from the environment of
//! the process or of its nearest ancestor that has it (`untagged` otherwise). Raw syscalls
//! only (the C layer's `niji_sys_*`, which return `-errno` and leave errno alone); no
//! allocation, no thread-local storage.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::ffi_sys::{niji_sys_close, niji_sys_getppid, niji_sys_openat, niji_sys_read};

const DIR: &[u8] = b"/tmp/niji-reach/";
const KEY: &[u8] = b"NEXTEST_BINARY_ID=";
const TAGMAX: usize = 96;
static TAG: [AtomicU8; TAGMAX] = [const { AtomicU8::new(0) }; TAGMAX];
/// 0: not looked up yet; n + 1: the tag is `TAG[..n]`.
static TAG_LEN: AtomicUsize = AtomicUsize::new(0);
static SENT: [AtomicBool; niji_legacy::reach::N] = [const { AtomicBool::new(false) }; niji_legacy::reach::N];
static SENT_RT: [AtomicBool; niji_rt::reach::N] = [const { AtomicBool::new(false) }; niji_rt::reach::N];

fn push(buf: &mut [u8; 320], n: &mut usize, b: u8) {
    if *n < buf.len() - 1 {
        buf[*n] = if b == b'/' || b == 0 { b'_' } else { b };
        *n += 1;
    }
}

fn push_num(buf: &mut [u8; 320], n: &mut usize, mut v: u64) {
    let mut d = [0u8; 20];
    let mut k = 0;
    loop {
        d[k] = b'0' + (v % 10) as u8;
        k += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while k > 0 {
        k -= 1;
        push(buf, n, d[k]);
    }
}

/// Open `/proc/<pid>/<leaf>` (`pid` 0: self).
fn open_proc(pid: u64, leaf: &[u8]) -> i64 {
    let mut p = [0u8; 320];
    let mut n = 0;
    for &b in b"/proc" {
        p[n] = b;
        n += 1;
    }
    p[n] = b'/';
    n += 1;
    if pid == 0 {
        for &b in b"self" {
            push(&mut p, &mut n, b);
        }
    } else {
        push_num(&mut p, &mut n, pid);
    }
    p[n] = b'/';
    n += 1;
    for &b in leaf {
        push(&mut p, &mut n, b);
    }
    p[n] = 0;
    niji_sys_openat(-100, p.as_ptr() as *const c_void, 0o2000000, 0)
}

/// The tag from `/proc/<pid>/environ` into `TAG`; its length, if found.
fn tag_of(pid: u64) -> Option<usize> {
    let fd = open_proc(pid, b"environ");
    if fd < 0 {
        return None;
    }
    let mut chunk = [0u8; 128];
    let (mut at_start, mut k, mut len, mut found) = (true, 0usize, 0usize, None);
    'outer: loop {
        let r = niji_sys_read(fd, chunk.as_mut_ptr() as *mut c_void, chunk.len() as i64);
        if r <= 0 {
            break;
        }
        for &b in &chunk[..r as usize] {
            if k == KEY.len() {
                if b == 0 || len == TAGMAX {
                    found = Some(len);
                    break 'outer;
                }
                TAG[len].store(b, Relaxed);
                len += 1;
                continue;
            }
            if b == 0 {
                at_start = true;
                k = 0;
                continue;
            }
            if at_start && b == KEY[k] {
                k += 1;
            } else {
                at_start = false;
                k = 0;
            }
        }
    }
    if found.is_none() && k == KEY.len() {
        found = Some(len);
    }
    niji_sys_close(fd);
    found
}

/// The parent of `pid` from `/proc/<pid>/stat`.
fn parent_of(pid: u64) -> u64 {
    let fd = open_proc(pid, b"stat");
    if fd < 0 {
        return 0;
    }
    let mut s = [0u8; 256];
    let r = niji_sys_read(fd, s.as_mut_ptr() as *mut c_void, s.len() as i64);
    niji_sys_close(fd);
    if r <= 0 {
        return 0;
    }
    let s = &s[..r as usize];
    let Some(close) = s.iter().rposition(|&b| b == b')') else { return 0 };
    // ") S <ppid> "
    let mut v = 0u64;
    for &b in s.iter().skip(close + 4) {
        if !b.is_ascii_digit() {
            break;
        }
        v = v * 10 + u64::from(b - b'0');
    }
    v
}

fn tag() -> usize {
    let t = TAG_LEN.load(Relaxed);
    if t != 0 {
        return t - 1;
    }
    let mut n = tag_of(0);
    if n.is_none() {
        let mut pid = niji_sys_getppid() as u64;
        for _ in 0..8 {
            if pid <= 1 {
                break;
            }
            n = tag_of(pid);
            if n.is_some() {
                break;
            }
            pid = parent_of(pid);
        }
    }
    let n = match n {
        Some(n) => n,
        None => {
            for (i, &b) in b"untagged".iter().enumerate() {
                TAG[i].store(b, Relaxed);
            }
            8
        }
    };
    TAG_LEN.store(n + 1, Relaxed);
    n
}

fn write_marker(id: &str) -> bool {
    let n_tag = tag();
    let mut p = [0u8; 320];
    let mut n = 0;
    for &b in DIR {
        p[n] = b;
        n += 1;
    }
    for t in TAG.iter().take(n_tag) {
        push(&mut p, &mut n, t.load(Relaxed));
    }
    push(&mut p, &mut n, b'@');
    for &b in id.as_bytes() {
        push(&mut p, &mut n, b);
    }
    p[n] = 0;
    let fd = niji_sys_openat(-100, p.as_ptr() as *const c_void, 0o1 | 0o100 | 0o2000000, 0o666);
    if fd >= 0 {
        niji_sys_close(fd);
        return true;
    }
    false
}

/// The legacy and rt crates's flags that are set and not yet written.
pub fn flush_legacy() {
    flush(&niji_legacy::reach::FLAGS, &niji_legacy::reach::NAMES, &SENT);
    flush(&niji_rt::reach::FLAGS, &niji_rt::reach::NAMES, &SENT_RT);
}

fn flush(flags: &[AtomicBool], names: &[&str], sent: &[AtomicBool]) {
    for (i, f) in flags.iter().enumerate() {
        if f.load(Relaxed) && !sent[i].swap(true, Relaxed) && !write_marker(names[i]) {
            sent[i].store(false, Relaxed);
        }
    }
}

/// Record the first call of function `id` in this process (up to four tries if the marker
/// cannot be written).
#[inline(never)]
pub fn mark(id: &'static str, once: &AtomicU8) {
    let s = once.load(Relaxed);
    if s >= 4 {
        return;
    }
    once.store(if write_marker(id) { 255 } else { s + 1 }, Relaxed);
    flush_legacy();
}

extern "C" fn reach_fini() {
    flush_legacy();
}

// UNSAFE(export) SAFETY: scratch measurement only; a `.fini_array` entry is a pointer to a
// function taking no arguments, which `reach_fini` is.
#[used]
#[allow(unsafe_code)]
#[unsafe(link_section = ".fini_array")]
static REACH_FINI: extern "C" fn() = reach_fini;
