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
//!
//! A table of rows (keys and names) stays one `const` source: [`const_column!`](crate::const_column)
//! takes its columns at build time, the names as a pool source (C texts through [`c_text`]), the
//! keys as a plain array.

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
    /// [`mismatch`] already prove. Read through `Self::TEXT` here, not [`c_ptr`]: each instance of a
    /// generic function may hold its own copy of the text, and `get_c` must give the same address.
    #[inline]
    fn addr(i: usize) -> Option<usize> {
        let &(at, n) = Self::ROWS.get(i)?;
        if n == 0 { None } else { Some(Self::TEXT.as_ptr().wrapping_add(usize::from(at)).expose_provenance()) }
    }

    /// The number of rows.
    fn rows() -> usize {
        Self::ROWS.len()
    }

    /// The first row whose string is `s` (exact bytes; an absent row never is).
    fn find(s: &[u8]) -> Option<usize> {
        (0..Self::rows()).find(|&i| Self::get(i).is_some_and(|r| r.as_bytes() == s))
    }

    /// The row whose string is `s`, by a binary search: the pool's strings are sorted by their bytes,
    /// without repeats or absent rows (the caller's test checks its source).
    fn search_sorted(s: &[u8]) -> Option<usize> {
        // `lo..hi` holds the row if any.
        let (mut lo, mut hi) = (0, Self::rows());
        while lo < hi {
            let mid = lo.midpoint(hi);
            match Self::get(mid)?.as_bytes().cmp(s) {
                core::cmp::Ordering::Less => lo = mid.saturating_add(1),
                core::cmp::Ordering::Greater => hi = mid,
                core::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }
}

/// Row `i`'s NUL-terminated string in pool `P` as a pointer, `None` for an absent row or one past the end:
/// the one decode of a row into an address, const so that an exported table of C pointers (`sys_siglist`,
/// `h_errlist`) is built from a pool at compile time. No bounds check on the text: the build's rows put
/// each string inside it, and [`mismatch`] checks the result.
#[allow(clippy::indexing_slicing, clippy::as_conversions, reason = "a const fn: `i` is checked against the rows")]
pub const fn c_ptr<P: Pool + ?Sized>(i: usize) -> Option<*const u8> {
    if i >= P::ROWS.len() {
        return None;
    }
    let (at, n) = P::ROWS[i];
    if n == 0 { None } else { Some(P::TEXT.as_ptr().wrapping_add(at as usize)) }
}

/// The value of the first row of `rows` keyed `key`, copied out. A lookup over a `const` table of keyed
/// rows goes through this, not `iter().find()`: inlined, a `find` that hands back the row becomes a
/// switch table of row addresses (absolute, so in RELRO and relocated at every start), while a copied-out
/// value becomes a table of values in `.rodata`. The release build rejects the first (D-X.1002).
#[inline]
pub fn value_of<K: PartialEq + Copy, V: Copy>(rows: &[(K, V)], key: K) -> Option<V> {
    rows.iter().find_map(|&(k, v)| (k == key).then_some(v))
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

/// The NUL-terminated `b` without its NUL, for a pool source (`b"\0"` gives `""`, an absent row). The build
/// fails unless `b` ends in a NUL, holds no other NUL, and is UTF-8:
///
/// ```compile_fail,E0080
/// const T: &str = niji_kernel::strpool::c_text(b"A");
/// let _ = T;
/// ```
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, reason = "a const fn: an error fails the build")]
pub const fn c_text(b: &[u8]) -> &str {
    let (last, s) = match b.split_last() {
        Some((&last, s)) => (last, s),
        None => (1, b),
    };
    assert!(last == 0, "a C text without its NUL");
    let mut i = 0;
    while i < s.len() {
        assert!(s[i] != 0, "a C text with a NUL before its end");
        i += 1;
    }
    as_str(s)
}

/// At build time, the column `$e` of each row `$r` of the `const` table `$t` (`[T; N]`) as a `[U; N]`
/// (`U: Copy`): splits a keyed table into a pool source and plain columns (D-X.1001), e.g.
/// `const KEYS: [u32; T.len()] = const_column!(T, |r| r.0);` and
/// `const NAME_SRC: [&str; T.len()] = const_column!(T, |r| c_text(r.1));`. An empty table fails the build.
#[macro_export]
macro_rules! const_column {
    ($t:expr, |$r:ident| $e:expr) => {{
        let t = &$t;
        #[allow(clippy::indexing_slicing, reason = "a const item: an error fails the build")]
        let mut out = [{
            let $r = &t[0];
            $e
        }; $t.len()];
        let mut i = 1;
        #[allow(
            clippy::indexing_slicing,
            clippy::arithmetic_side_effects,
            reason = "a const item: an error fails the build"
        )]
        while i < t.len() {
            out[i] = {
                let $r = &t[i];
                $e
            };
            i += 1;
        }
        out
    }};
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

    const KEYED: [(u16, &[u8]); 3] = [(7, b"seven\0"), (0, b"\0"), (9, b"nine\0")];
    const KEYED_SRC: [&str; KEYED.len()] = crate::const_column!(KEYED, |r| super::c_text(r.1));
    const KEYED_KEYS: [u16; KEYED.len()] = crate::const_column!(KEYED, |r| r.0);

    const SORTED: [&str; 4] = ["a", "ab", "b", "c"];
    crate::str_pool!(Sorted = SORTED);

    // no spec clause: the lookups by string over a pool (D-X.1001).
    #[test]
    fn lookups_find_each_row() {
        for (i, s) in SRC.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
            assert_eq!(Small::find(s.as_bytes()), Some(i), "{s}");
        }
        for (i, s) in SORTED.iter().enumerate() {
            assert_eq!(Sorted::search_sorted(s.as_bytes()), Some(i), "{s}");
        }
        for absent in [&b""[..], b"on", b"fives", b"aa", b"0", b"d", b"\xff"] {
            assert_eq!((Small::find(absent), Sorted::search_sorted(absent)), (None, None), "{absent:?}");
        }
        // Keyed rows: the first row with the key, none for a missing key.
        let keyed = [(3, 'a'), (1, 'b'), (3, 'c'), (7, 'd')];
        let got: Vec<_> = [3, 1, 7, 0, 2, 8].iter().map(|&k| super::value_of(&keyed, k)).collect();
        assert_eq!(got, [Some('a'), Some('b'), Some('d'), None, None, None]);
    }

    // no spec clause: the const decode of a row into its string's address (D-X.1001), as an exported
    // table of C pointers is built.
    #[test]
    fn c_ptr_points_at_each_row_and_nowhere_else() {
        const PTRS: [Option<*const u8>; 6] = {
            let mut t = [None; 6];
            let mut i = 0;
            while i < 6 {
                t[i] = super::c_ptr::<Small>(i);
                i += 1;
            }
            t
        };
        // Present exactly where a row is; the address is not compared (the const's copy of the text may be
        // another than `get_c`'s); the exported tables' tests compare the texts.
        for (i, p) in PTRS.iter().enumerate() {
            assert_eq!(p.is_some(), Small::get_c(i).is_some(), "row {i}");
        }
    }

    // no spec clause: a keyed table split into a pool source and its key column (D-X.1001).
    #[test]
    fn columns_split_a_keyed_table() {
        assert_eq!((KEYED_SRC, KEYED_KEYS), (["seven", "", "nine"], [7, 0, 9]));
    }

    // no spec clause: a C text converts only with its one NUL at the end; anything else fails the
    // build (a const call), here the run-time panic of the same function.
    #[test]
    fn c_text_takes_exactly_one_nul_at_the_end() {
        use super::c_text;
        assert_eq!((c_text(b"\0"), c_text(b"A\0"), c_text(b"\xc3\xa9\0")), ("", "A", "é"));
        for bad in [&b""[..], b"A", b"AB", b"A\0B\0", b"\0\0", b"A\0\0"] {
            assert!(std::panic::catch_unwind(|| c_text(bad)).is_err(), "{bad:?}");
        }
    }
}
