//! Translation for spec §29.1: the XDR record-marking and stdio streams (LG-13).
//!
//! Like the memory stream (`s29_legacy`), these are internal `niji_compat_*` entries (R15-1,
//! R15-2). The record stream's logic (fragments, buffer sizes, refills) is
//! `niji_legacy::sunrpc_rec::RecStream`; this layer keeps it with the caller's handle and
//! `readit`/`writeit` callbacks in a heap block that `x_private` points at. The stdio stream is
//! `fread`/`fwrite`/`ftell`/`fseek`/`fflush` over the caller's `FILE`. Behaviour record:
//! `spec/behaviour/xdr_streams.glibc.txt`, `spec/behaviour/xdr_streams_rec2.glibc.txt`.

use core::ptr;

use niji_rt::cap::Alloc;

use niji_abi::ctypes::{c_char, c_int, c_long, c_uint, c_void};
use niji_abi::layout::FILE;
use niji_legacy::sunrpc::{self as rules, XDR_DECODE, XDR_ENCODE};
use niji_legacy::sunrpc_rec::RecStream;

use super::s11_lowio::lseek;
use super::s12_stdio::{fflush, fread, fseek, ftell, fwrite};
use super::s29_legacy::{Xdr, XdrOps};
use crate::heap;

const SEEK_SET: c_int = 0;
const SEEK_CUR: c_int = 1;

/// `readit` / `writeit`: `(handle, buffer, length)`, returning the byte count.
pub type RecIo = Option<extern "C" fn(*mut c_char, *mut c_char, c_int) -> c_int>;

/// The record stream's private block (`x_private`).
/// `stream` is moved onto the stack while a record operation runs so external
/// `readit`/`writeit` callbacks never alias a live `&mut RecState` or `&mut RecStream`.
#[derive(Debug)]
struct RecState {
    stream: Option<RecStream>,
    handle: *mut c_char,
    readit: RecIo,
    writeit: RecIo,
    destroyed: bool,
}

/// The record stream's operations: `x_ops` of every stream `niji_compat_xdrrec_create` sets up
/// (public so in-process tests can name a stream's table without reading through `x_ops`).
pub static REC_OPS: XdrOps = XdrOps {
    x_getlong: Some(rec_getlong),
    x_putlong: Some(rec_putlong),
    x_getbytes: Some(rec_getbytes),
    x_putbytes: Some(rec_putbytes),
    x_getpostn: Some(rec_getpostn),
    x_setpostn: Some(rec_setpostn),
    x_inline: Some(rec_inline),
    x_destroy: Some(rec_destroy),
    x_getint32: Some(rec_getint32),
    x_putint32: Some(rec_putint32),
};

/// The stdio stream's operations: `x_ops` of every stream `niji_compat_xdrstdio_create` sets up.
pub static STDIO_OPS: XdrOps = XdrOps {
    x_getlong: Some(stdio_getlong),
    x_putlong: Some(stdio_putlong),
    x_getbytes: Some(stdio_getbytes),
    x_putbytes: Some(stdio_putbytes),
    x_getpostn: Some(stdio_getpostn),
    x_setpostn: Some(stdio_setpostn),
    x_inline: Some(stdio_inline),
    x_destroy: Some(stdio_destroy),
    x_getint32: Some(stdio_getint32),
    x_putint32: Some(stdio_putint32),
};

/// A C length for a Rust slice: lengths past `c_int::MAX` are asked for as `c_int::MAX`.
fn c_len(n: usize) -> c_int {
    c_int::try_from(n).unwrap_or(c_int::MAX)
}

fn valid_ptr<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

fn valid_mut<T>(p: *mut T) -> bool {
    valid_ptr(p.cast_const())
}

/// The stream's direction, or `None` when `x` is NULL or misaligned.
// UNSAFE(slice): the stream is a C pointer (§29.1).
#[allow(unsafe_code)]
fn op_of(x: *const Xdr) -> Option<c_int> {
    if !valid_ptr(x) {
        return None;
    }
    // UNSAFE(slice) SAFETY: x was checked non-null and aligned above.
    Some(unsafe { (*x).x_op })
}

// --- the record stream -------------------------------------------------------------------

/// The record stream's validated private block pointer behind `x`.
// UNSAFE(slice): the stream and its private block are C pointers (§29.1).
#[allow(unsafe_code)]
fn rec_ptr(x: *const Xdr) -> Option<*mut RecState> {
    if !valid_ptr(x) {
        return None;
    }
    // UNSAFE(slice) SAFETY: x was checked non-null and aligned above.
    let p = unsafe { (*x).x_private }.cast::<RecState>();
    valid_mut(p).then_some(p)
}

/// Runs `f` with the stream moved onto the stack and closures over copies of the caller's
/// callbacks. No `&mut RecState` is live across `f` or the callbacks, so a re-entrant XDR call
/// inside `readit`/`writeit` cannot alias `RecState` and observes `stream == None`.
// UNSAFE(slice): accesses validated heap-allocated `RecState` via short non-overlapping borrows.
#[allow(unsafe_code)]
fn with_rec<T>(
    x: *const Xdr,
    default: T,
    f: impl FnOnce(&mut RecStream, &mut dyn FnMut(&mut [u8]) -> i64, &mut dyn FnMut(&[u8]) -> i64) -> T,
) -> T {
    let Some(p) = rec_ptr(x) else { return default };
    let taken = {
        // UNSAFE(slice) SAFETY: p is non-null, aligned, and points to an initialized RecState.
        let st = unsafe { &mut *p };
        st.stream.take().map(|stream| (stream, st.handle, st.readit, st.writeit))
    };
    let Some((mut stream, handle, readit, writeit)) = taken else {
        return default;
    };
    let mut rd = |b: &mut [u8]| readit.map_or(-1, |g| i64::from(g(handle, b.as_mut_ptr().cast(), c_len(b.len()))));
    let mut wr = |b: &[u8]| writeit.map_or(-1, |g| i64::from(g(handle, b.as_ptr().cast_mut().cast(), c_len(b.len()))));
    let out = f(&mut stream, &mut rd, &mut wr);
    let mut slot = Some(stream);
    let destroyed = {
        // UNSAFE(slice) SAFETY: p stays allocated until here (re-entrant rec_destroy defers free).
        let st = unsafe { &mut *p };
        if st.destroyed {
            true
        } else {
            st.stream = slot.take();
            false
        }
    };
    if destroyed {
        drop(slot);
        // UNSAFE(slice) SAFETY: p was deferred for destruction by a re-entrant rec_destroy.
        unsafe { ptr::drop_in_place(p) };
        heap::free_entry(p.addr());
    }
    out
}

fn rec_get_word(x: *mut Xdr) -> Option<u32> {
    let mut b = [0; 4];
    with_rec(x, false, |s, r, _| s.get(&mut b, r)).then(|| u32::from_be_bytes(b))
}

fn rec_put_word(x: *mut Xdr, w: u32) -> c_int {
    c_int::from(with_rec(x, false, |s, _, wr| s.put(&w.to_be_bytes(), wr)))
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_getlong(x: *mut Xdr, lp: *mut c_long) -> c_int {
    if !valid_mut(lp) {
        return 0;
    }
    rec_get_word(x).map_or(0, |w| {
        // UNSAFE(slice) SAFETY: lp was checked non-null and aligned above.
        unsafe { lp.write(rules::long_from_wire(w)) };
        1
    })
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_putlong(x: *mut Xdr, lp: *const c_long) -> c_int {
    if !valid_ptr(lp) {
        return 0;
    }
    // UNSAFE(slice) SAFETY: lp was checked non-null and aligned above.
    let l = unsafe { lp.read() };
    rec_put_word(x, rules::low32(l))
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_getint32(x: *mut Xdr, ip: *mut i32) -> c_int {
    if !valid_mut(ip) {
        return 0;
    }
    rec_get_word(x).map_or(0, |w| {
        // UNSAFE(slice) SAFETY: ip was checked non-null and aligned above.
        unsafe { ip.write(i32::from_be_bytes(w.to_be_bytes())) };
        1
    })
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_putint32(x: *mut Xdr, ip: *const i32) -> c_int {
    if !valid_ptr(ip) {
        return 0;
    }
    // UNSAFE(slice) SAFETY: ip was checked non-null and aligned above.
    let i = unsafe { ip.read() };
    rec_put_word(x, u32::from_be_bytes(i.to_be_bytes()))
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_getbytes(x: *mut Xdr, addr: *mut c_char, len: c_uint) -> c_int {
    if rec_ptr(x).is_none() {
        return 0;
    }
    if len == 0 {
        return 1;
    }
    if addr.is_null() {
        return 0;
    }
    // UNSAFE(slice) SAFETY: len > 0 and addr was checked non-null; addr has room for len bytes.
    let buf = unsafe { core::slice::from_raw_parts_mut(addr.cast::<u8>(), rules::count(len)) };
    c_int::from(with_rec(x, false, |s, r, _| s.get(buf, r)))
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_putbytes(x: *mut Xdr, addr: *const c_char, len: c_uint) -> c_int {
    if rec_ptr(x).is_none() {
        return 0;
    }
    if len == 0 {
        return 1;
    }
    if addr.is_null() {
        return 0;
    }
    // UNSAFE(slice) SAFETY: len > 0 and addr was checked non-null; addr holds len bytes.
    let data = unsafe { core::slice::from_raw_parts(addr.cast::<u8>(), rules::count(len)) };
    c_int::from(with_rec(x, false, |s, _, w| s.put(data, w)))
}

/// The handle as a descriptor (its low 32 bits): the descriptor's offset plus the buffered
/// output (encode) or minus the unread input (decode); `u32::MAX` when the offset is unknown.
// UNSAFE(slice): reads RecState via a short borrow after validating x and x_private.
#[allow(unsafe_code)]
extern "C" fn rec_getpostn(x: *const Xdr) -> c_uint {
    let Some(op) = op_of(x) else { return c_uint::MAX };
    let Some(p) = rec_ptr(x) else { return c_uint::MAX };
    let (handle, pending) = {
        // UNSAFE(slice) SAFETY: p is non-null, aligned, and points to an initialized RecState.
        let st = unsafe { &*p };
        let Some(stream) = st.stream.as_ref() else { return c_uint::MAX };
        let pend = match op {
            XDR_ENCODE => stream.out_pending(),
            XDR_DECODE => stream.in_pending(),
            _ => return c_uint::MAX,
        };
        (st.handle, pend)
    };
    let fd = c_int::from_ne_bytes(u32::try_from(handle.addr() & 0xffff_ffff).unwrap_or(0).to_ne_bytes());
    let Ok(at) = u64::try_from(lseek(fd, 0, SEEK_CUR)) else { return c_uint::MAX };
    let pos = match op {
        XDR_ENCODE => at.wrapping_add(u64::try_from(pending).unwrap_or(0)),
        XDR_DECODE => at.wrapping_sub(u64::try_from(pending).unwrap_or(0)),
        _ => return c_uint::MAX,
    };
    u32::try_from(pos & 0xffff_ffff).unwrap_or(c_uint::MAX)
}

extern "C" fn rec_setpostn(_x: *mut Xdr, _pos: c_uint) -> c_int {
    0
}

// UNSAFE(slice): accesses RecState via a short borrow after validating x and x_private.
#[allow(unsafe_code)]
extern "C" fn rec_inline(x: *mut Xdr, len: c_uint) -> *mut i32 {
    let Some(op) = op_of(x) else { return ptr::null_mut() };
    let Some(p) = rec_ptr(x) else { return ptr::null_mut() };
    // UNSAFE(slice) SAFETY: p is non-null, aligned, and points to an initialized RecState.
    let st = unsafe { &mut *p };
    let Some(stream) = st.stream.as_mut() else { return ptr::null_mut() };
    let n = rules::count(len);
    let (range, buf) = match op {
        XDR_ENCODE => (stream.put_inline(n), stream.out_bytes()),
        XDR_DECODE => (stream.get_inline(n), stream.in_bytes()),
        _ => return ptr::null_mut(),
    };
    range.and_then(|r| buf.get_mut(r)).map_or(ptr::null_mut(), |s| s.as_mut_ptr().cast())
}

// UNSAFE(slice): the stream and its private block are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn rec_destroy(x: *mut Xdr) {
    let Some(p) = rec_ptr(x) else { return };
    // UNSAFE(slice) SAFETY: rec_ptr checked x is non-null and aligned.
    unsafe { (*x).x_private = ptr::null_mut() };
    let active = {
        // UNSAFE(slice) SAFETY: p is non-null, aligned, and points to an initialized RecState.
        let st = unsafe { &mut *p };
        if st.stream.is_none() {
            st.destroyed = true;
            true
        } else {
            false
        }
    };
    if !active {
        // UNSAFE(slice) SAFETY: p is the block xdrrec_create wrote; it is dropped once, here.
        unsafe { ptr::drop_in_place(p) };
        heap::free_entry(p.addr());
    }
}

// UNSAFE(slice): initializes the caller's XDR and heap-allocated RecState after validation.
#[allow(unsafe_code)]
fn xdrrec_create_impl(al: Alloc<'_>, x: *mut Xdr, sendsize: c_uint, recvsize: c_uint, handle: *mut c_char, readit: RecIo, writeit: RecIo) {
    if !valid_mut(x) {
        return;
    }
    let Some(stream) = RecStream::new(sendsize, recvsize) else { return };
    let p = heap::malloc_entry(al, core::mem::size_of::<RecState>()).cast::<RecState>();
    if p.is_null() {
        return;
    }
    if !p.is_aligned() {
        heap::free_entry(p.addr());
        return;
    }
    // UNSAFE(slice) SAFETY: p is a fresh block of RecState's size, non-null and aligned.
    unsafe { p.write(RecState { stream: Some(stream), handle, readit, writeit, destroyed: false }) };
    // UNSAFE(slice) SAFETY: x was checked non-null and aligned above.
    let xr = unsafe { &mut *x };
    xr.x_ops = &REC_OPS;
    xr.x_private = p.cast();
}

fn xdrrec_endofrecord_impl(x: *mut Xdr, sendnow: c_int) -> c_int {
    c_int::from(with_rec(x, false, |s, _, w| s.end_of_record(sendnow != 0, w)))
}

fn xdrrec_skiprecord_impl(x: *mut Xdr) -> c_int {
    c_int::from(with_rec(x, false, |s, r, _| s.skip_record(r)))
}

fn xdrrec_eof_impl(x: *mut Xdr) -> c_int {
    c_int::from(with_rec(x, true, |s, r, _| s.eof(r)))
}

crate::internal_entry! {
/// `xdrrec_create`: a record stream over the caller's callbacks; `x_op` is the caller's. When
/// the buffers cannot be had the stream is left as it was.
pub extern "C" fn niji_compat_xdrrec_create(x: *mut Xdr, sendsize: c_uint, recvsize: c_uint, handle: *mut c_char, readit: RecIo, writeit: RecIo) {
    xdrrec_create_impl(heap::grant(), x, sendsize, recvsize, handle, readit, writeit)
}}

crate::internal_entry! {
/// `xdrrec_endofrecord`: ends the record being encoded; sends it now when `sendnow` is set.
pub extern "C" fn niji_compat_xdrrec_endofrecord(x: *mut Xdr, sendnow: c_int) -> c_int {
    xdrrec_endofrecord_impl(x, sendnow)
}}

crate::internal_entry! {
/// `xdrrec_skiprecord`: skips the rest of the record being decoded and starts the next.
pub extern "C" fn niji_compat_xdrrec_skiprecord(x: *mut Xdr) -> c_int {
    xdrrec_skiprecord_impl(x)
}}

crate::internal_entry! {
/// `xdrrec_eof`: consumes the rest of the record; 1 when no more input is buffered.
pub extern "C" fn niji_compat_xdrrec_eof(x: *mut Xdr) -> c_int {
    xdrrec_eof_impl(x)
}}

// --- the stdio stream --------------------------------------------------------------------

// UNSAFE(slice): the stream is a C pointer (§29.1).
#[allow(unsafe_code)]
fn file(x: *const Xdr) -> Option<*mut FILE> {
    if !valid_ptr(x) {
        return None;
    }
    // UNSAFE(slice) SAFETY: x was checked non-null and aligned above.
    let fp = unsafe { (*x).x_private }.cast::<FILE>();
    (!fp.is_null()).then_some(fp)
}

fn stdio_get_word(x: *mut Xdr) -> Option<u32> {
    let fp = file(x)?;
    let mut b = [0u8; 4];
    (fread(b.as_mut_ptr().cast(), 4, 1, fp) == 1).then(|| u32::from_be_bytes(b))
}

fn stdio_put_word(x: *mut Xdr, w: u32) -> c_int {
    let Some(fp) = file(x) else { return 0 };
    let b = w.to_be_bytes();
    c_int::from(fwrite(b.as_ptr().cast(), 4, 1, fp) == 1)
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn stdio_getlong(x: *mut Xdr, lp: *mut c_long) -> c_int {
    if !valid_mut(lp) {
        return 0;
    }
    stdio_get_word(x).map_or(0, |w| {
        // UNSAFE(slice) SAFETY: lp was checked non-null and aligned above.
        unsafe { lp.write(rules::long_from_wire(w)) };
        1
    })
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn stdio_putlong(x: *mut Xdr, lp: *const c_long) -> c_int {
    if !valid_ptr(lp) {
        return 0;
    }
    // UNSAFE(slice) SAFETY: lp was checked non-null and aligned above.
    let l = unsafe { lp.read() };
    stdio_put_word(x, rules::low32(l))
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn stdio_getint32(x: *mut Xdr, ip: *mut i32) -> c_int {
    if !valid_mut(ip) {
        return 0;
    }
    stdio_get_word(x).map_or(0, |w| {
        // UNSAFE(slice) SAFETY: ip was checked non-null and aligned above.
        unsafe { ip.write(i32::from_be_bytes(w.to_be_bytes())) };
        1
    })
}

// UNSAFE(slice): the stream and the objects are C pointers (§29.1).
#[allow(unsafe_code)]
extern "C" fn stdio_putint32(x: *mut Xdr, ip: *const i32) -> c_int {
    if !valid_ptr(ip) {
        return 0;
    }
    // UNSAFE(slice) SAFETY: ip was checked non-null and aligned above.
    let i = unsafe { ip.read() };
    stdio_put_word(x, u32::from_be_bytes(i.to_be_bytes()))
}

extern "C" fn stdio_getbytes(x: *mut Xdr, addr: *mut c_char, len: c_uint) -> c_int {
    let Some(fp) = file(x) else { return 0 };
    if len == 0 {
        return 1;
    }
    if addr.is_null() {
        return 0;
    }
    c_int::from(fread(addr.cast::<c_void>(), rules::count(len), 1, fp) == 1)
}

extern "C" fn stdio_putbytes(x: *mut Xdr, addr: *const c_char, len: c_uint) -> c_int {
    let Some(fp) = file(x) else { return 0 };
    if len == 0 {
        return 1;
    }
    if addr.is_null() {
        return 0;
    }
    c_int::from(fwrite(addr.cast::<c_void>(), rules::count(len), 1, fp) == 1)
}

/// `ftell`, truncated to 32 bits (`-1` reads as `u32::MAX`).
extern "C" fn stdio_getpostn(x: *const Xdr) -> c_uint {
    let Some(fp) = file(x) else { return c_uint::MAX };
    let at = ftell(fp);
    u32::try_from(at & 0xffff_ffff).unwrap_or(c_uint::MAX)
}

extern "C" fn stdio_setpostn(x: *mut Xdr, pos: c_uint) -> c_int {
    let Some(fp) = file(x) else { return 0 };
    c_int::from(fseek(fp, i64::from(pos), SEEK_SET) == 0)
}

extern "C" fn stdio_inline(_x: *mut Xdr, _len: c_uint) -> *mut i32 {
    ptr::null_mut()
}

extern "C" fn stdio_destroy(x: *mut Xdr) {
    if let Some(fp) = file(x) {
        fflush(fp);
    }
}

// UNSAFE(slice): initializes the caller's XDR after validating non-null and alignment.
#[allow(unsafe_code)]
fn xdrstdio_create_impl(x: *mut Xdr, fp: *mut FILE, op: c_int) {
    if !valid_mut(x) {
        return;
    }
    // UNSAFE(slice) SAFETY: x was checked non-null and aligned above.
    let xr = unsafe { &mut *x };
    xr.x_op = op;
    xr.x_ops = &STDIO_OPS;
    xr.x_private = fp.cast();
}

crate::internal_entry! {
/// `xdrstdio_create`: a stream over the caller's `FILE` in direction `op`.
pub extern "C" fn niji_compat_xdrstdio_create(x: *mut Xdr, fp: *mut FILE, op: c_int) {
    xdrstdio_create_impl(x, fp, op)
}}
