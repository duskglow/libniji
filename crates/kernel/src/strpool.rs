//! String pools: a table of short strings as one text and per row an offset and a length (D-X.1001).
//!
//! A table of `&str` holds a pointer per row. In a shared library every pointer is relocated at every
//! start, so the table lives in RELRO and its pages are written by each process. A pool holds numbers
//! instead: its strings back to back in one text, each followed by a NUL (C callers get them as they
//! are), and per row the string's offset and length. Both are plain bytes in `.rodata`, read only when
//! used. The table's `[&str; N]` source is a `const` that only the build reads.
//!
//! Declare a pool with [`str_pool!`](crate::str_pool) and read it through [`Pool`]. An empty source
//! string is an absent row ([`Pool::get`] gives `None`). The build fails on a source string holding a
//! NUL, a text longer than a `u16` offset reaches, or a text that is not UTF-8.

/// A row: its string's offset in the pool's text and its length without the NUL; `(0, 0)` when absent.
pub type Row = (u16, u16);

/// A pool built by [`str_pool!`](crate::str_pool): its text and its rows.
pub trait Pool {
    /// Every present row's string, each followed by a NUL, in row order.
    const TEXT: &'static str;
    /// Per row, where its string lies in [`Pool::TEXT`].
    const ROWS: &'static [Row];

    /// Row `i`'s string, `None` for an absent row or one past the end.
    #[inline]
    fn get(i: usize) -> Option<&'static str> {
        let &(at, n) = Self::ROWS.get(i)?;
        let at = usize::from(at);
        if n == 0 { None } else { Self::TEXT.get(at..at.saturating_add(usize::from(n))) }
    }

    /// Row `i`'s string with its terminating NUL (for a C caller).
    #[inline]
    fn get_c(i: usize) -> Option<&'static [u8]> {
        let &(at, n) = Self::ROWS.get(i)?;
        let at = usize::from(at);
        if n == 0 { None } else { Self::TEXT.as_bytes().get(at..=at.saturating_add(usize::from(n))) }
    }

    /// The address of row `i`'s NUL-terminated string (for a C caller that takes only the address):
    /// [`Pool::get_c`]'s start without its bounds check on the text, which the build's rows and
    /// [`mismatch`] already prove.
    #[inline]
    fn addr(i: usize) -> Option<usize> {
        let &(at, n) = Self::ROWS.get(i)?;
        if n == 0 { None } else { Some(Self::TEXT.as_ptr().wrapping_add(usize::from(at)).expose_provenance()) }
    }

    /// The number of rows.
    fn rows() -> usize {
        Self::ROWS.len()
    }
}

/// The first row of `src` that pool `P` gives back differently (its string with and without the NUL, its address),
/// or `None`: the run-time check that a pool equals its build-time source.
pub fn mismatch<P: Pool>(src: &[&str]) -> Option<usize> {
    if P::rows() != src.len() {
        return Some(src.len().min(P::rows()));
    }
    src.iter().enumerate().position(|(i, s)| {
        let want = if s.is_empty() { None } else { Some(*s) };
        let c = P::get_c(i);
        P::get(i) != want
            || c.map(|c| c.split_last()) != want.map(|w| Some((&0u8, w.as_bytes())))
            || P::addr(i) != c.map(|c| c.as_ptr().expose_provenance())
    })
}

/// The length of the text of `src`: each non-empty string and its NUL.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, reason = "a const fn: an error fails the build")]
pub const fn text_len(src: &[&str]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < src.len() {
        if !src[i].is_empty() {
            n += src[i].len() + 1;
        }
        i += 1;
    }
    n
}

/// The text of `src`, `B` = [`text_len`]`(src)` bytes.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, reason = "a const fn: an error fails the build")]
pub const fn text<const B: usize>(src: &[&str]) -> [u8; B] {
    let mut t = [0u8; B];
    let (mut i, mut at) = (0, 0);
    while i < src.len() {
        let s = src[i].as_bytes();
        let mut k = 0;
        while k < s.len() {
            assert!(s[k] != 0, "a pooled string holds a NUL");
            t[at] = s[k];
            at += 1;
            k += 1;
        }
        if !s.is_empty() {
            at += 1; // its NUL
        }
        i += 1;
    }
    assert!(at == B, "the pool's text length is not text_len(src)");
    t
}

/// The rows of `src`.
#[allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "a const fn: an error fails the build"
)]
pub const fn rows<const N: usize>(src: &[&str; N]) -> [Row; N] {
    let mut t = [(0u16, 0u16); N];
    let (mut i, mut at) = (0, 0usize);
    while i < N {
        let n = src[i].len();
        if n != 0 {
            assert!(at <= u16::MAX as usize && n <= u16::MAX as usize, "a pool's text past a u16 offset");
            t[i] = (at as u16, n as u16);
            at += n + 1;
        }
        i += 1;
    }
    t
}

/// `bytes` as text; the build fails unless it is UTF-8.
pub const fn as_str(bytes: &[u8]) -> &str {
    let r = core::str::from_utf8(bytes);
    assert!(r.is_ok(), "a pool's text is not UTF-8");
    match r {
        Ok(s) => s,
        Err(_) => "",
    }
}

/// Declare a [`Pool`](crate::strpool::Pool) named `$name` holding the strings of the `const` array
/// `$src` (`[&str; N]`, read only at build time; `""` is an absent row).
#[macro_export]
macro_rules! str_pool {
    ($(#[$m:meta])* $vis:vis $name:ident = $src:path) => {
        $(#[$m])*
        $vis struct $name;

        impl $crate::strpool::Pool for $name {
            const TEXT: &'static str = {
                const BYTES: [u8; $crate::strpool::text_len(&$src)] = $crate::strpool::text(&$src);
                $crate::strpool::as_str(&BYTES)
            };
            const ROWS: &'static [$crate::strpool::Row] = &$crate::strpool::rows(&$src);
        }
    };
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::{mismatch, Pool};

    const SRC: [&str; 5] = ["one", "", "three", "é", "five"];
    crate::str_pool!(Small = SRC);

    // no spec clause: the pool's layout (D-X.1001).
    #[test]
    fn rows_read_back_as_their_source() {
        assert_eq!(Small::TEXT, "one\0three\0é\0five\0");
        assert_eq!(Small::ROWS, [(0, 3), (0, 0), (4, 5), (10, 2), (13, 4)]);
        assert_eq!(mismatch::<Small>(&SRC), None);
        assert_eq!((Small::get(1), Small::get_c(1), Small::get(5), Small::get_c(5)), (None, None, None, None));
        assert_eq!(Small::get_c(4), Some(&b"five\0"[..]));
        assert_eq!(mismatch::<Small>(&["one", "", "three", "é", "fiv"]), Some(4));
        assert_eq!(mismatch::<Small>(&SRC[..4]), Some(4));
    }
}
