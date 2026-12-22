//! `iconv` glue (spec §6.4; D-6.8, D-6.9): an `iconv_t` is a heap block of
//! [`tb::ICONV_WORDS`] words, a tag and then the descriptor's
//! [`niji::iconv::Conv::to_words`]. Conversions use the calling thread's current
//! `LC_CTYPE` for `//TRANSLIT`, and the empty name is its codeset.

use niji_rt::cap::Alloc;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use niji::error::{Errno, KResult};
use niji::iconv::{self, Conv, State};
use niji_legacy::global_locale as gl;

use crate::conv::IconvArgs;
use crate::locale::{self, Glue};
use crate::sys::CSys;
use crate::{heap, tb};

/// Marks a live descriptor ("liiconv\0"); `iconv_close` clears it.
const TAG: usize = 0x6c69_6963_6f6e_7600;

/// The codec a charset name denotes (as `iconv_open` reads it, without suffixes).
pub fn codec_named(name: &[u8]) -> KResult<iconv::Codec> {
    codec(&iconv::parse_name(name))
}

/// The codec of a parsed name: the locale's codeset for an empty one.
fn codec(spec: &iconv::Spec<'_>) -> KResult<iconv::Codec> {
    if spec.name.is_empty() {
        return Ok(iconv::of_locale(locale::current()));
    }
    Glue::with(|g| gl::codec(&CSys, g, spec.name))
}

/// `iconv_open(to, from)`: the descriptor's address, `EINVAL` for an unsupported pair, or
/// `ENOMEM` when a charmap or the descriptor cannot be allocated.
pub fn open(al: Alloc<'_>, to: KResult<&[u8]>, from: KResult<&[u8]>) -> KResult<usize> {
    let (to, from) = (iconv::parse_name(to?), iconv::parse_name(from?));
    let conv = Conv {
        from: codec(&from)?,
        to: codec(&to)?,
        translit: to.translit,
        ignore: to.ignore,
        state: State::default(),
    };
    let addr = heap::alloc_words(al, tb::ICONV_WORDS).ok_or(Errno::ENOMEM)?;
    tb::with_iconv_object(addr, |words| {
        store(words, &conv);
        words.first().ok_or(Errno::ENOMEM)?.store(TAG, Relaxed);
        Ok(())
    })
    .ok_or(Errno::ENOMEM)??;
    Ok(addr)
}

fn store(words: &[AtomicUsize], conv: &Conv) {
    for (w, v) in words.iter().skip(1).zip(conv.to_words()) {
        w.store(v, Relaxed);
    }
}

/// Run `f` on the live descriptor at `cd`, or `EBADF`.
// LAYOUT-HOTKEY-INLINE-STABLE-4: always inlined into its keyed callers (convert, close), so it has no
// key a libm growth could kill; a fixed boundary cost 34 instructions per iconv() call (wl_percall).
#[inline(always)]
fn with_loaded<R>(cd: usize, f: impl FnOnce(&[AtomicUsize], Conv) -> R) -> KResult<R> {
    tb::with_iconv_object(cd, |words| {
        if words.first().map(|w| w.load(Relaxed)) != Some(TAG) {
            return Err(Errno::EBADF);
        }
        let mut v = [0usize; 6];
        for (slot, w) in v.iter_mut().zip(words.iter().skip(1)) {
            *slot = w.load(Relaxed);
        }
        let conv = Conv::from_words(v, &tb::charmap_at).ok_or(Errno::EBADF)?;
        Ok(f(words, conv))
    })
    .ok_or(Errno::EBADF)?
}

/// `iconv(cd, …)`: the irreversible conversions, or the error; the pointers and counts
/// advance past what was converted either way.
pub(crate) fn convert(cd: usize, args: KResult<IconvArgs<'_>>) -> KResult<usize> {
    with_loaded(cd, |words, mut conv| {
        let r = match args? {
            IconvArgs::Reset => {
                conv.reset();
                Ok(0)
            }
            IconvArgs::Flush(mut out) => {
                let o = conv.flush(out.room());
                out.advance(o.written);
                o.result
            }
            IconvArgs::Convert(mut input, mut out) => {
                let o = conv.convert(input.bytes(), out.room(), locale::current());
                input.advance(o.read);
                out.advance(o.written);
                o.result
            }
        };
        store(words, &conv);
        r
    })?
}

/// `iconv_close(cd)`.
pub fn close(cd: usize) -> KResult<()> {
    with_loaded(cd, |words, _| {
        words.first().ok_or(Errno::EBADF)?.store(0, Relaxed);
        Ok(())
    })??;
    heap::free_words(cd);
    Ok(())
}
