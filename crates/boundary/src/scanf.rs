//! Formatted input glue (spec §12.7; D-12.6, D-12.13): the scan engine (`niji::scanf`) over a
//! C string, a wide string or a stream, its pointer arguments read from the C `va_list`
//! (`niji_legacy::scanf_va`), the calling thread's locale and rounding mode.

use niji::error::{Errno, KResult};
use niji::scanf::{self as engine, Ctx, FmtUnit, Input, Lent, Outcome, Set, Sink};
use niji::text::Encoding;
use niji_abi::ctypes::{c_char, wchar_t};
use niji_kernel::machine::Machine;
use niji_legacy::scanf_va::Pointers;
use niji_legacy::stdio_compat as sc;

use crate::stdio::{self, Locking};
use crate::sys::CSys;
use crate::va_source::CVa;
use crate::{caller_alloc, conv, errno, locale, strz};

/// The symbol set an export belongs to (0 plain, 1 `__isoc99_`, 2 `__isoc23_`).
pub fn flavour(n: i32) -> Set {
    match n {
        1 => Set::C99,
        2 => Set::C23,
        _ => Set::Gnu,
    }
}

/// The caller's objects, through the pointers of the `va_list`.
struct Args<'a>(Pointers<'a>);

fn word(v: usize) -> i64 {
    i64::from_ne_bytes(u64::try_from(v).unwrap_or(0).to_ne_bytes())
}

impl Sink for Args<'_> {
    fn pointer(&mut self, n: usize) -> usize {
        self.0.get(n).unwrap_or(0)
    }

    fn int(&mut self, addr: usize, size: usize, value: u64) {
        conv::store_int(addr, size, i64::from_ne_bytes(value.to_ne_bytes()));
    }

    fn bytes(&mut self, addr: usize, data: &[u8]) {
        if let Some(d) = conv::out_bytes(addr, data.len()).get_mut(..data.len()) {
            d.copy_from_slice(data);
        }
    }

    fn wide(&mut self, addr: usize, data: &[u32]) {
        for (d, w) in conv::out_bytes(addr, data.len().saturating_mul(4)).chunks_exact_mut(4).zip(data) {
            d.copy_from_slice(&w.to_ne_bytes());
        }
    }

    fn alloc_bytes(&mut self, addr: usize, data: &[u8]) -> KResult<()> {
        let p = caller_alloc::dup_bytes(data)?;
        conv::store_int(addr, 8, word(p));
        Ok(())
    }

    fn alloc_wide(&mut self, addr: usize, data: &[u32]) -> KResult<()> {
        let mut bytes = niji::mem::TryVec::with_capacity(data.len().saturating_mul(4))?;
        for w in data {
            bytes.extend_from_slice(&w.to_ne_bytes())?;
        }
        self.alloc_bytes(addr, &bytes)
    }

    fn null(&mut self, addr: usize) {
        conv::store_int(addr, 8, 0);
    }
}

/// Scan `input` with `fmt` and the arguments of the `va_list` at `ap`: the assignments made,
/// `None` (`EOF`) for an input failure before the first conversion; `errno` is set for a read
/// or encoding error whatever the result, otherwise to `ERANGE` when a floating conversion's
/// result was out of range (D-12.26).
fn run<F: FmtUnit>(fmt: &[F], set: Set, ap: usize, input: &mut dyn Input<'static, Unit = F>) -> KResult<Option<i32>> {
    let loc = locale::current();
    // ARCH(x86_64): rounding mode read from MXCSR; FPCR on aarch64 (A-9)
    let ctx = Ctx { loc, enc: Encoding::of(loc), rounding: niji_legacy::num_compat::rounding(CSys.mxcsr()), set };
    let mut va = CVa(ap);
    let mut args = Args(Pointers::new(&mut va));
    let r = engine::scan(fmt, input, &mut args, ctx)?;
    niji_legacy::num_compat::raise_signals(&CSys, r.signals);
    if r.range {
        errno::set(Errno::ERANGE);
    }
    if let Some(e) = r.error {
        errno::set(e);
    }
    Ok(match r.outcome {
        Outcome::InputFailure => None,
        Outcome::Assigned(n) => Some(i32::try_from(n).unwrap_or(i32::MAX)),
    })
}

/// Units of a string lent at a time: the string is read in chunks of at most this many units as
/// the scan goes, never measured first (D-12.37; `strtol` reads a bounded head the same way).
const CHUNK: usize = 64;

/// A C string, lent in bounded chunks.
struct Text {
    p: *const c_char,
    /// Units taken.
    at: usize,
    /// The first chunk, read before the scan (a bad pointer is the call's error).
    first: Option<&'static [u8]>,
}

impl Input<'static> for Text {
    type Unit = u8;

    // UNSAFE(slice): the caller's C string is read through `strz_n`.
    #[allow(unsafe_code)]
    fn lend(&mut self, used: usize) -> KResult<Lent<'static, u8>> {
        self.at = self.at.saturating_add(used);
        let w = match self.first.take() {
            Some(w) => w,
            // UNSAFE(slice) SAFETY: `p` is a string (§12.7) and every unit before `at` was lent
            // and is not its terminator, so `p + at` is still in it; at most CHUNK bytes are read.
            None => unsafe { strz::strz_n(self.p.wrapping_add(self.at), CHUNK) }?,
        };
        Ok(if w.is_empty() { Lent::End } else { Lent::Units(w, w.len() < CHUNK) })
    }

    fn finish(&mut self, used: usize) {
        self.at = self.at.saturating_add(used);
    }
}

/// A wide C string, lent in bounded chunks.
struct WideText {
    p: *const wchar_t,
    /// Units taken.
    at: usize,
    /// The first chunk, read before the scan.
    first: Option<&'static [i32]>,
}

impl Input<'static> for WideText {
    type Unit = i32;

    // UNSAFE(slice): the caller's wide C string is read through `wcsz_n`.
    #[allow(unsafe_code)]
    fn lend(&mut self, used: usize) -> KResult<Lent<'static, i32>> {
        self.at = self.at.saturating_add(used);
        let w = match self.first.take() {
            Some(w) => w,
            // UNSAFE(slice) SAFETY: as for [`Text`]: `p + at` is still in the wide string; at
            // most CHUNK units are read.
            None => unsafe { strz::wcsz_n(self.p.wrapping_add(self.at), CHUNK) }?,
        };
        Ok(if w.is_empty() { Lent::End } else { Lent::Units(w, w.len() < CHUNK) })
    }

    fn finish(&mut self, used: usize) {
        self.at = self.at.saturating_add(used);
    }
}

/// A byte stream whose lock is held: its read window is lent (D-12.37).
struct Bytes<'a> {
    file: &'static [core::sync::atomic::AtomicUsize],
    ext: &'a mut sc::Ext,
}

impl Input<'static> for Bytes<'_> {
    type Unit = u8;

    fn lend(&mut self, used: usize) -> KResult<Lent<'static, u8>> {
        sc::consume_window(self.file, self.ext, used);
        let w = sc::lend_window(&stdio::Glue, self.file, self.ext)?;
        Ok(if w.is_empty() { Lent::End } else { Lent::Units(w, false) })
    }

    fn finish(&mut self, used: usize) {
        sc::consume_window(self.file, self.ext, used);
    }
}

/// A wide-oriented stream whose lock is held, decoded by its codec one character at a time.
struct Wide<'a> {
    file: &'static [core::sync::atomic::AtomicUsize],
    ext: &'a mut sc::Ext,
    enc: Encoding,
    /// The character lent last.
    held: Option<u32>,
}

impl Input<'static> for Wide<'_> {
    type Unit = i32;

    fn lend(&mut self, _: usize) -> KResult<Lent<'static, i32>> {
        // Everything lent before is taken.
        self.held = None;
        Ok(match sc::getwc(&stdio::Glue, self.file, self.ext, self.enc)? {
            Some(u) => {
                self.held = Some(u);
                Lent::One(i32::from_ne_bytes(u.to_ne_bytes()))
            }
            None => Lent::End,
        })
    }

    fn finish(&mut self, used: usize) {
        if used == 0 {
            if let Some(u) = self.held.take() {
                // One character given back; the stream keeps up to four.
                let _ = sc::ungetwc(self.file, self.ext, u, self.enc);
            }
        }
    }
}

/// `vfscanf(fp, fmt, ap)` (`fp` 0: `stdin`; `ap` the address of the C `va_list`), with the
/// stream locked for the whole call.
pub fn vfscanf(fp: usize, set: Set, fmt: KResult<&[u8]>, ap: usize) -> KResult<Option<i32>> {
    let fmt = fmt?;
    let fp = if fp == 0 { stdio::stdin() } else { fp };
    stdio::with(fp, Locking::Locked, |_, file, ext| run(fmt, set, ap, &mut Bytes { file, ext }))?
}

/// `vsscanf(s, fmt, ap)`: `s` is read as the scan goes, in chunks.
// UNSAFE(slice): the caller's C string is read through `strz_n`.
#[allow(unsafe_code)]
pub fn vsscanf(s: *const c_char, set: Set, fmt: KResult<&[u8]>, ap: usize) -> KResult<Option<i32>> {
    // UNSAFE(slice) SAFETY: `s` is a string (§12.7); at most CHUNK bytes of it are read.
    let first = unsafe { strz::strz_n(s, CHUNK) }?;
    let fmt = fmt?;
    run(fmt, set, ap, &mut Text { p: s, at: 0, first: Some(first) })
}

/// `vfwscanf(fp, fmt, ap)` (`fp` 0: `stdin`): the stream becomes wide-oriented; a
/// byte-oriented one is `EINVAL` (D-12.14).
pub fn vfwscanf(fp: usize, set: Set, fmt: KResult<&[i32]>, ap: usize) -> KResult<Option<i32>> {
    let fmt = fmt?;
    let fp = if fp == 0 { stdio::stdin() } else { fp };
    let enc = Encoding::of(locale::current());
    stdio::with(fp, Locking::Locked, |_, file, ext| {
        if !sc::wide_oriented(file, ext, enc) {
            return Err(Errno::EINVAL);
        }
        run(fmt, set, ap, &mut Wide { file, ext, enc, held: None })
    })?
}

/// `vswscanf(s, fmt, ap)`: `s` is read as the scan goes, in chunks.
// UNSAFE(slice): the caller's wide C string is read through `wcsz_n`.
#[allow(unsafe_code)]
pub fn vswscanf(s: *const wchar_t, set: Set, fmt: KResult<&[i32]>, ap: usize) -> KResult<Option<i32>> {
    // UNSAFE(slice) SAFETY: `s` is a wide string (§12.7); at most CHUNK units of it are read.
    let first = unsafe { strz::wcsz_n(s, CHUNK) }?;
    let fmt = fmt?;
    run(fmt, set, ap, &mut WideText { p: s, at: 0, first: Some(first) })
}
