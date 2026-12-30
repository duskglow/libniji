//! Wide-character stdio, custom cookies, and temporary files (spec §12.10, §12.12).

use niji::error::{Errno, KResult};
use niji::mem::TryVec;
use niji::text::Encoding;
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_legacy::stdio_compat::{self as sc, Env, Kind};
use niji_rt::cap::Alloc;

use crate::sys::CSys;
use crate::{caller_alloc, conv, locale, tb, thread};

use super::{Glue, Locking, open_stream, with};
/// The calling thread's locale encoding: a stream becoming wide-oriented converts with it.
pub(super) fn encoding() -> Encoding {
    Encoding::of(locale::current())
}

/// `WEOF`.
const WEOF: u32 = u32::MAX;

/// `fgetwc`: the next wide character, `None` at end of input.
/// Front path first (D-12.30, [`sc::getwc_front`]: a whole character in the
/// read window, decoded in place); the locale's encoding is looked up only past it (it matters
/// only to a stream not yet wide-oriented).
pub fn getwc(fp: usize, how: Locking) -> KResult<Option<u32>> {
    with(fp, how, |g, file, ext| match sc::getwc_front(g, file, ext) {
        Some(c) => Ok(Some(c)),
        None => sc::getwc_slow(g, file, ext, encoding()),
    })?
}

/// [`getwc`] with its C result (the character, or `WEOF` with `errno` set; the exports' form):
/// the front path ([`sc::getwc_front`]) on a sealed record that needs no lock taken (as
/// [`with`] decides: the `_unlocked` forms, the only thread, `__fsetlocking`), with no
/// `KResult` round trip; anything else is one call to [`getwc_c_slow`] (D-12.30).
#[inline(always)]
pub fn getwc_c(fp: usize, how: Locking) -> u32 {
    let fast = Glue::with(|glue| {
        let file = tb::file_words_for_stdio(glue, fp)?;
        let ext = sc::ext_word(file);
        if glue.record(fp, ext) && (how == Locking::Unlocked || matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file)) {
            return tb::with_stream_ext(ext, |e| sc::getwc_front(glue, file, e));
        }
        None
    });
    if let Some(c) = fast {
        return c;
    }
    getwc_c_slow(fp, how)
}

/// [`getwc_c`] past its front path: [`getwc`] (under the lock as [`with`] decides).
#[inline(never)]
// TIER(stdio::getwc_c): out-of-line general wide-char read path past the ASCII front path.
fn getwc_c_slow(fp: usize, how: Locking) -> u32 {
    crate::ret::wint_or_weof(getwc(fp, how))
}

/// `__wunderflow`: the next wide character without consuming it.
pub fn peekwc(fp: usize) -> KResult<Option<u32>> {
    let enc = encoding();
    with(fp, Locking::Unlocked, |g, file, ext| {
        let c = sc::getwc(g, file, ext, enc)?;
        if let Some(w) = c {
            sc::ungetwc(file, ext, w, enc)?;
        }
        Ok(c)
    })?
}

/// `fputwc`: the character written.
pub fn putwc(fp: usize, how: Locking, wc: u32) -> KResult<u32> {
    let enc = encoding();
    with(fp, how, |g, file, ext| sc::putwc(g, file, ext, wc, enc).map(|()| wc))?
}

/// `__woverflow(fp, wc)`: write `wc`; with `WEOF`, only flush (0).
pub fn woverflow(fp: usize, wc: u32) -> KResult<u32> {
    if wc == WEOF {
        return with(fp, Locking::Unlocked, |g, file, ext| sc::flush(g, file, ext))?.map(|()| 0);
    }
    putwc(fp, Locking::Unlocked, wc)
}

/// `ungetwc(wc, fp)`: `WEOF` is refused.
pub fn ungetwc(fp: usize, how: Locking, wc: u32) -> KResult<u32> {
    if wc == WEOF {
        return Err(Errno::EINVAL);
    }
    let enc = encoding();
    with(fp, how, |_, file, ext| sc::ungetwc(file, ext, wc, enc).map(|()| wc))?
}

/// `_IO_sungetc(fp)`: give back the last byte read (the stream is not locked, as for
/// `_IO_sungetwc`).
pub fn sungetc(fp: usize) -> KResult<u8> {
    with(fp, Locking::Unlocked, |g, file, ext| sc::unget_last(g, file, ext))?
}

/// `_IO_sungetwc(fp)`: give back the last wide character read.
pub fn sungetwc(fp: usize) -> KResult<u32> {
    let enc = encoding();
    with(fp, Locking::Unlocked, |_, file, ext| sc::unget_last_wide(file, ext, enc))?
}

/// `fgetws(buf, n, fp)`: the characters stored, `None` at end of input before any.
pub fn fgetws(buf: KResult<&mut [i32]>, fp: usize, how: Locking) -> KResult<Option<usize>> {
    let buf = buf?;
    if buf.is_empty() {
        return Err(Errno::EINVAL);
    }
    let enc = encoding();
    with(fp, how, |g, file, ext| sc::getws_into(g, file, ext, buf, enc))?
}

/// `__fgetws_chk(ws, size, n, fp)` (C0.5): as [`fgets_chk`], in wide characters.
pub fn fgetws_chk(buf: KResult<&mut [i32]>, n: usize, fp: usize, how: Locking) -> KResult<Option<usize>> {
    let buf = buf?;
    let cap = buf.len();
    if cap == 0 {
        return Err(Errno::EINVAL);
    }
    let enc = encoding();
    with(fp, how, |g, file, ext| {
        let got = sc::getws_into(g, file, ext, buf, enc)?;
        let nl = i32::from(b'\n');
        let filled = got.is_some_and(|k| k.saturating_add(1) == cap && k.checked_sub(1).and_then(|i| buf.get(i)) != Some(&nl));
        if n > cap && filled && sc::getwc(g, file, ext, enc).ok().flatten().is_some() {
            crate::ret::chk_fail();
        }
        Ok(got)
    })?
}

/// `fputws(s, fp)`: a non-negative count on success.
pub fn fputws(s: KResult<&[i32]>, fp: usize, how: Locking) -> KResult<usize> {
    let s = s?;
    let enc = encoding();
    with(fp, how, |g, file, ext| {
        for &w in s {
            sc::putwc(g, file, ext, u32::from_ne_bytes(w.to_ne_bytes()), enc)?;
        }
        Ok(1)
    })?
}

/// Construct a custom `FILE` stream backed by user-supplied I/O callbacks.
pub fn fopencookie(al: Alloc<'_>, cookie: usize, mode: KResult<&[u8]>, f: niji_abi::layout::cookie_io_functions_t) -> KResult<usize> {
    let m = sc::parse_mode(mode?)?;
    let c = sc::CookieStream { cookie, read: f.read, write: f.write, seek: f.seek, close: f.close };
    open_stream(al, Kind::Cookie(c), &m, -1)
}


// ------------------------------------------------------------------------------ §12.12

/// `tmpfile()`: an update stream on a new file in `P_tmpdir` that no name refers to: an
/// `O_TMPFILE` file, or (where the file system lacks it) a file created exclusively under a
/// random name and unlinked at once.
pub fn tmpfile(al: Alloc<'_>) -> KResult<usize> {
    use niji_kernel::uapi::{O_CLOEXEC, O_CREAT, O_EXCL, O_RDWR, O_TMPFILE};
    let dir = niji_kernel::kpath!("/tmp");
    let fd = match CSys.openat(Fd::CWD, dir, O_TMPFILE | O_RDWR | O_EXCL, 0o600) {
        Ok(fd) => fd,
        Err(_) => {
            let mut name = *b"/tmp/tmpfXXXXXXXXXXXX\0";
            let mut made = Err(Errno::EEXIST);
            for _ in 0..100 {
                let mut r = [0u8; 12];
                let _ = CSys.getrandom(&mut r, niji_kernel::uapi::GRND_NONBLOCK);
                const ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
                for (slot, b) in name.iter_mut().skip(9).zip(r) {
                    *slot = ALPHABET.get(usize::from(b).checked_rem(ALPHABET.len()).unwrap_or(0)).copied().unwrap_or(b'x');
                }
                let path = KStr::from_nul_terminated(&name)?;
                made = CSys.openat(Fd::CWD, path, O_CREAT | O_EXCL | O_RDWR | O_CLOEXEC, 0o600);
                if let Ok(fd) = made {
                    let _ = CSys.unlinkat(Fd::CWD, path, 0);
                    made = Ok(fd);
                    break;
                }
                if made != Err(Errno::EEXIST) {
                    break;
                }
            }
            made?
        }
    };
    let m = sc::Mode { read: true, write: true, first: b'w', ..sc::Mode::default() };
    open_stream(al, Kind::Fd(fd.raw()), &m, fd.raw()).inspect_err(|_| {
        let _ = CSys.close(fd);
    })
}

/// `P_tmpdir`: `tmpnam`'s directory and `tempnam`'s last choice.
const P_TMPDIR: &[u8] = b"/tmp";
/// `L_tmpnam`: the room a `tmpnam` buffer has (`/tmp/file` and six characters fit easily).
const L_TMPNAM: usize = 20;
/// `TMP_MAX`: the number of distinct names (62³), and so the most a call tries.
const TMP_MAX: u32 = 238_328;
/// The characters of a generated name.
const NAME_CHARS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
/// The prefix of a name with none given (and of every `tmpnam` name).
const DEFAULT_PREFIX: &[u8] = b"file";
/// The most of a `tempnam` prefix that is used.
const PREFIX_MAX: usize = 5;

/// `text` and a terminator, for the kernel.
fn terminated(text: &[u8]) -> KResult<TryVec<u8>> {
    let mut v = TryVec::with_capacity(text.len().saturating_add(1))?;
    v.extend_from_slice(text)?;
    v.push(0)?;
    Ok(v)
}

/// Whether `path` names a directory (following symbolic links). Any failure is "no".
fn is_dir(path: &[u8]) -> bool {
    use niji_kernel::uapi::{S_IFDIR, S_IFMT};
    !path.is_empty()
        && terminated(path).is_ok_and(|p| {
            KStr::from_nul_terminated(p.as_slice()).and_then(|k| CSys.fstatat(Fd::CWD, k, 0)).is_ok_and(|st| st.mode & S_IFMT == S_IFDIR)
        })
}

/// 64 unpredictable bits: from `getrandom`, or (where it gives nothing at once) the clocks
/// mixed with `salt`.
fn random_bits(salt: u64) -> u64 {
    use niji_kernel::uapi::{CLOCK_MONOTONIC, CLOCK_REALTIME, GRND_NONBLOCK};
    let mut r = [0u8; 8];
    if CSys.getrandom(&mut r, GRND_NONBLOCK) == Ok(r.len()) {
        return u64::from_ne_bytes(r);
    }
    let ns = |clock| CSys.clock_gettime(clock).map_or(0, |t| u64::from_ne_bytes(t.sec.to_ne_bytes()).wrapping_mul(1_000_000_000).wrapping_add(u64::from_ne_bytes(t.nsec.to_ne_bytes())));
    // A 64-bit finaliser spreads the clock bits over the whole word.
    let mut x = ns(CLOCK_REALTIME) ^ ns(CLOCK_MONOTONIC).rotate_left(32) ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A name `dir/` + `prefix` + six characters of [`NAME_CHARS`], terminated, that does not exist
/// now (spec §12.12). Trailing slashes of `dir` are dropped, but never its first byte. A name
/// that exists (as anything, a dangling symbolic link included) is replaced by another, up to
/// `TMP_MAX` tries (then `EEXIST`); any other failure to look a name up is the error.
fn fresh_name(dir: &[u8], prefix: &[u8]) -> KResult<TryVec<u8>> {
    use niji_kernel::uapi::AT_SYMLINK_NOFOLLOW;
    let keep = dir.iter().rposition(|&b| b != b'/').map_or(1, |i| i.saturating_add(1)).min(dir.len());
    let mut name = TryVec::new();
    name.extend_from_slice(dir.get(..keep).unwrap_or(dir))?;
    name.push(b'/')?;
    name.extend_from_slice(prefix)?;
    let start = name.len();
    name.extend_from_slice(b"XXXXXX\0")?;
    for attempt in 0..TMP_MAX {
        let mut bits = random_bits(u64::from(attempt));
        for slot in name.as_mut_slice().iter_mut().skip(start).take(6) {
            let i = usize::try_from(bits % 62).unwrap_or(0);
            bits /= 62;
            *slot = NAME_CHARS.get(i).copied().unwrap_or(b'x');
        }
        match CSys.fstatat(Fd::CWD, KStr::from_nul_terminated(name.as_slice())?, AT_SYMLINK_NOFOLLOW) {
            Err(Errno::ENOENT) => return Ok(name),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
    }
    Err(Errno::EEXIST)
}

/// `tmpnam(buf)` and `tmpnam_r(buf)` (`reentrant`): a new name in `P_tmpdir` (`TMPDIR` is not
/// consulted), stored in `buf` (`L_tmpnam` bytes) or, for `tmpnam(NULL)`, in the library's
/// buffer; its address. `tmpnam_r` needs a buffer (`EINVAL`, S6). `P_tmpdir` not being a
/// directory is `ENOENT`.
pub fn tmpnam(buf: usize, reentrant: bool) -> KResult<usize> {
    if buf == 0 && reentrant {
        return Err(Errno::EINVAL);
    }
    if !is_dir(P_TMPDIR) {
        return Err(Errno::ENOENT);
    }
    let name = fresh_name(P_TMPDIR, DEFAULT_PREFIX)?;
    let name = name.as_slice();
    if buf == 0 {
        // The calling thread's buffer, the same at each of its calls (D-C0.2).
        return crate::users::with_result_buf::<L_TMPNAM, _>(crate::users::TMPNAM, |own| {
            own.store(name);
            own.addr()
        });
    }
    conv::with_out_bytes(buf, name.len(), |b| b.copy_from_slice(name));
    Ok(buf)
}

/// `tempnam(dir, pfx)`: a new name, in a `malloc`ed block. The directory is the first of
/// `TMPDIR` (outside secure mode), `dir` and `P_tmpdir` that is a directory (none is `ENOENT`);
/// the prefix is the first five bytes of `pfx`, or `file` when it is NULL or empty.
pub fn tempnam(dir: KResult<Option<&[u8]>>, pfx: KResult<Option<&[u8]>>) -> KResult<usize> {
    let (dir, pfx) = (dir?, pfx?);
    let name = conv::with_scope(|scope| {
        let env = crate::process::secure_getenv(b"TMPDIR").map(|a| crate::strz::env_value(scope, a));
        let chosen = [env, dir, Some(P_TMPDIR)].into_iter().flatten().find(|d| is_dir(d)).ok_or(Errno::ENOENT)?;
        let prefix = match pfx {
            Some(p) if !p.is_empty() => p.get(..PREFIX_MAX).unwrap_or(p),
            _ => DEFAULT_PREFIX,
        };
        fresh_name(chosen, prefix)
    })?;
    let text = name.as_slice();
    caller_alloc::dup_z(text.get(..text.len().saturating_sub(1)).unwrap_or(text))
}

/// `ctermid(buf)`: `/dev/tty`, into `buf` or as a static text.
pub fn ctermid(buf: usize) -> usize {
    const TTY: &[u8; 9] = b"/dev/tty\0";
    if buf == 0 {
        return TTY.as_ptr().expose_provenance();
    }
    conv::with_out_bytes(buf, TTY.len(), |b| b.copy_from_slice(TTY));
    buf
}
