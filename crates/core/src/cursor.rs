//! C text read forward on demand (spec §0.4 text arguments, §4, §8; TEXT-CURSOR, D-4.74).
//!
//! An engine that parses or searches C text takes a [`Text`]: the units known so far (never the
//! terminator), and more only when the engine asks for them. Nothing measures the text first, so
//! a call whose answer rests on its first units reads about those (the scanner reads whole
//! aligned groups), however far the text goes on; when a length is needed it comes out of the
//! same pass ([`Text::rest`]).
//!
//! The boundary's cursors (`strz::text`, `strz::wide_text`) read C text in place through the C
//! layer's scanners. Text whose length is already known reaches these engines only through the
//! explicit adapter [`Known`]: a call site that has a slice says so, and a slice-only call does
//! not compile.

use core::cmp::Ordering;

use crate::bytes::Unit;

/// C text read forward on demand: a position, the units known after it, and more on request.
/// The known units run contiguously from the start of the text, and none is the terminator.
pub trait Text<'a> {
    /// The code unit: `u8` for bytes, `i32` for `wchar_t` (D-4.1).
    type Unit: Unit;

    /// The known units from the position on (empty when none is known yet: [`Text::window`]
    /// reads on first).
    fn known(&self) -> &'a [Self::Unit];

    /// Learn the next units after the known ones; `false` once the terminator is known (nothing
    /// is read again after that).
    fn more(&mut self) -> bool;

    /// Move the position on by `n` known units (clamped to the known ones).
    fn take(&mut self, n: usize);

    /// The units taken since the start of the text.
    fn pos(&self) -> usize;

    /// The known units from the position on, reading on first when there are none: empty only at
    /// the terminator.
    #[inline]
    fn window(&mut self) -> &'a [Self::Unit] {
        let w = self.known();
        if w.is_empty() && self.more() { self.known() } else { w }
    }

    /// The unit `i` places after the position, reading on as far as needed; `None` when the
    /// text ends before it (so the terminator itself reads as `None`).
    #[inline]
    fn at(&mut self, i: usize) -> Option<Self::Unit> {
        loop {
            if let Some(&u) = self.known().get(i) {
                return Some(u);
            }
            if !self.more() {
                return None;
            }
        }
    }

    /// The units from the position to the terminator: the rest of the text, read to its end.
    /// For the callers that need the whole text (a collation key, a copy); its length is the
    /// length the pass found.
    fn rest(&mut self) -> &'a [Self::Unit] {
        while self.more() {}
        self.known()
    }
}

/// Text whose units are all known already: the explicit adapter that hands a slice (the text
/// without its terminator) to a cursor engine.
#[derive(Clone, Copy, Debug)]
pub struct Known<'a, T> {
    s: &'a [T],
    i: usize,
}

impl<'a, T> Known<'a, T> {
    /// `s` as text, the position at its start.
    pub fn new(s: &'a [T]) -> Self {
        Known { s, i: 0 }
    }
}

impl<'a, T: Unit> Text<'a> for Known<'a, T> {
    type Unit = T;

    #[inline]
    fn known(&self) -> &'a [T] {
        self.s.get(self.i..).unwrap_or(&[])
    }

    #[inline]
    fn more(&mut self) -> bool {
        false
    }

    #[inline]
    fn take(&mut self, n: usize) {
        self.i = self.i.saturating_add(n).min(self.s.len());
    }

    #[inline]
    fn pos(&self) -> usize {
        self.i
    }
}

/// `strchr`/`wcschr` (spec §4.4): the index of the first `x` from the position, the
/// terminator's when `x` is zero (the text's length: the terminator is searchable), `None` when
/// the text holds no `x`. Reads only up to the answer.
pub fn find<'a, C: Text<'a> + ?Sized>(t: &mut C, x: C::Unit) -> Option<usize> {
    if x == C::Unit::ZERO {
        let n = t.rest().len();
        return Some(t.pos().saturating_add(n));
    }
    loop {
        let w = t.window();
        if w.is_empty() {
            return None;
        }
        if let Some(i) = C::Unit::find_unit(w, x) {
            return Some(t.pos().saturating_add(i));
        }
        t.take(w.len());
    }
}

/// `strchrnul`/`wcschrnul`: as [`find`], the terminator's index when the text holds no `x`.
pub fn find_or_end<'a, C: Text<'a> + ?Sized>(t: &mut C, x: C::Unit) -> usize {
    find_where(t, |c| c == x).unwrap_or_else(|| t.pos())
}

/// `strpbrk`/`wcspbrk`: the index of the first unit for which `member` holds, `None` when no
/// unit before the terminator does. Reads only up to the answer.
pub fn find_where<'a, C: Text<'a> + ?Sized>(t: &mut C, member: impl Fn(C::Unit) -> bool) -> Option<usize> {
    loop {
        let w = t.window();
        if w.is_empty() {
            return None;
        }
        if let Some(i) = w.iter().position(|&c| member(c)) {
            return Some(t.pos().saturating_add(i));
        }
        t.take(w.len());
    }
}

/// `strspn`/`wcsspn` (and `strcspn`/`wcscspn` with the negated predicate): the length of the
/// run from the position whose units all satisfy `member`. Reads only up to the first unit
/// that does not (or the terminator).
pub fn span<'a, C: Text<'a> + ?Sized>(t: &mut C, member: impl Fn(C::Unit) -> bool) -> usize {
    find_where(t, |c| !member(c)).unwrap_or_else(|| t.pos())
}

/// How the end of the shorter text orders against a unit of the other in [`compare`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// As its terminator, a zero unit (`strcmp`, `wcscmp`, `wcscasecmp`: a negative `wchar_t`
    /// orders below the end).
    Zero,
    /// Before every unit: a proper prefix orders first (slice order: `wcscoll` by code point).
    First,
}

/// The order of two texts unit by unit after `fold` (identity for `wcscmp`, the lower-case
/// mapping for `wcscasecmp`), the end ordering as `end` says. Reads both texts only up to the
/// first deciding difference (or both terminators).
pub fn compare<'a, 'b, A, B>(a: &mut A, b: &mut B, end: End, fold: impl Fn(A::Unit) -> A::Unit) -> Ordering
where
    A: Text<'a> + ?Sized,
    B: Text<'b, Unit = A::Unit> + ?Sized,
{
    loop {
        let x = a.window();
        let y = b.window();
        let n = x.len().min(y.len());
        if n == 0 {
            let head = |s: &[A::Unit]| s.first().copied();
            return match (head(x), head(y)) {
                (None, None) => Ordering::Equal,
                (None, Some(v)) if end == End::Zero => fold(A::Unit::ZERO).cmp(&fold(v)),
                (Some(u), None) if end == End::Zero => fold(u).cmp(&fold(A::Unit::ZERO)),
                (None, Some(_)) => Ordering::Less,
                (Some(_), _) => Ordering::Greater,
            };
        }
        if let Some((u, v)) = x.iter().zip(y).map(|(&u, &v)| (fold(u), fold(v))).find(|(u, v)| u != v) {
            return u.cmp(&v);
        }
        a.take(n);
        b.take(n);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use crate::bytes;
    use crate::num::parse::{parse_float_text, parse_i64, parse_u64, Dialect};
    use crate::num::{Format, Rounding};

    /// Text revealed `k` units per read, as a C-text cursor reveals it window by window; counts
    /// its reads.
    struct Drip<'a> {
        s: &'a [i32],
        seen: usize,
        pos: usize,
        k: usize,
        reads: usize,
    }

    impl<'a> Text<'a> for Drip<'a> {
        type Unit = i32;
        fn known(&self) -> &'a [i32] {
            &self.s[self.pos..self.seen]
        }
        fn more(&mut self) -> bool {
            if self.seen == self.s.len() {
                return false;
            }
            self.reads += 1;
            self.seen = (self.seen + self.k).min(self.s.len());
            true
        }
        fn take(&mut self, n: usize) {
            self.pos = (self.pos + n).min(self.seen);
        }
        fn pos(&self) -> usize {
            self.pos
        }
    }

    fn drip(s: &[i32], k: usize) -> Drip<'_> {
        Drip { s, seen: 0, pos: 0, k, reads: 0 }
    }

    #[test]
    fn engines_give_the_slice_answers_at_every_window_split() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: the cursor engines' answers equal the
        // whole-slice functions they replace, whatever the window sizes; negative units and
        // prefixes order by each end rule).
        let texts: [&[i32]; 8] = [&[], &[1], &[5], &[1, 2, 3], &[5, -1, 7, 5, 9], &[3; 40], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17], &[-7, 3]];
        for k in [1, 2, 3, 7, 64] {
            for &a in &texts {
                for x in [0, 1, 5, 7, 9, 3, 42, -1] {
                    let set = [x, 3];
                    assert_eq!(find(&mut drip(a, k), x), bytes::find_z(a, x), "find {a:?} {x} k {k}");
                    assert_eq!(find_or_end(&mut drip(a, k), x), bytes::find_z_or_end(a, x), "find_or_end {a:?} {x} k {k}");
                    assert_eq!(span(&mut drip(a, k), bytes::member_of(&set)), bytes::span(a, bytes::member_of(&set)), "span {a:?} {set:?} k {k}");
                    assert_eq!(span(&mut drip(a, k), bytes::not_member_of(&set)), bytes::span(a, bytes::not_member_of(&set)), "cspan {a:?} {set:?} k {k}");
                    assert_eq!(find_where(&mut drip(a, k), bytes::member_of(&set)), bytes::find_any(a, bytes::member_of(&set)), "pbrk {a:?} {set:?} k {k}");
                }
                for &b in &texts {
                    assert_eq!(compare(&mut drip(a, k), &mut drip(b, k + 1), End::Zero, |u| u), bytes::compare_text(a, b), "cmp {a:?} {b:?} k {k}");
                    assert_eq!(compare(&mut drip(a, k), &mut drip(b, k), End::Zero, |u| u.abs()), bytes::compare_text_by(a, b, |u: i32| u.abs()), "fold {a:?} {b:?} k {k}");
                    assert_eq!(compare(&mut drip(a, k + 2), &mut drip(b, k), End::First, |u| u), a.cmp(b), "slice order {a:?} {b:?} k {k}");
                }
            }
        }
    }

    #[test]
    fn engines_read_only_up_to_the_answer() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: a search, a span and a compare decided
        // in the first window read no further).
        let long: Vec<i32> = (1..=4000).collect();
        let other: Vec<i32> = (2..=4001).collect();
        let mut t = drip(&long, 16);
        assert_eq!(find(&mut t, 3), Some(2));
        assert_eq!(t.reads, 1);
        let mut t = drip(&long, 16);
        assert_eq!(span(&mut t, |c| c < 5), 4);
        assert_eq!(t.reads, 1);
        let (mut a, mut b) = (drip(&long, 16), drip(&other, 16));
        assert_eq!(compare(&mut a, &mut b, End::Zero, |u| u), Ordering::Less);
        assert_eq!((a.reads, b.reads), (1, 1));
        let mut t = drip(&long, 16);
        assert_eq!(find(&mut t, 0), Some(4000), "the terminator's index is the length");
        assert_eq!(t.rest().len(), 4000, "the rest is the whole text, read once");
    }

    #[test]
    fn the_number_parsers_give_the_whole_text_answers_at_every_window_split() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: strtol's prefix look-ahead and strtod's
        // head rule hold across window ends; the answer is the one over the whole text).
        let radix = [i32::from(b'.')];
        for s in ["  -0x1Fz", "0x", "0xg", "0b101", "0b2", "017", "9223372036854775808", "-9223372036854775809", "+", "- 1", " 12345,lorem", "1.5e+3x", "1.5e+", "-inf", "infinity", "nan(12)", "nan(", "0x1p-2", ".5", "x", "        "] {
            let w: Vec<i32> = s.bytes().map(i32::from).collect();
            for k in [1, 2, 3, 5, 16] {
                for (base, d) in [(0, Dialect::C99), (10, Dialect::C99), (16, Dialect::C23), (0, Dialect::C23), (2, Dialect::C23)] {
                    let (p, q) = (parse_i64(&mut drip(&w, k), base, d), parse_i64(&mut Known::new(&w[..]), base, d));
                    assert_eq!((p.value, p.used, p.status), (q.value, q.used, q.status), "{s:?} k {k} base {base}");
                    let (p, q) = (parse_u64(&mut drip(&w, k), base, d), parse_u64(&mut Known::new(&w[..]), base, d));
                    assert_eq!((p.parsed.value, p.parsed.used, p.parsed.status, p.negated), (q.parsed.value, q.parsed.used, q.parsed.status, q.negated), "{s:?} k {k} base {base}");
                }
                let p = parse_float_text(&mut drip(&w, k), &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                let q = parse_float_text(&mut Known::new(&w[..]), &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                assert_eq!((p.bits, p.used), (q.bits, q.used), "{s:?} k {k}");
            }
        }
    }
}
