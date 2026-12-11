//! Text read forward through a source (spec §0.4 text arguments, §4, §8, §12.7; TEXT-CURSOR,
//! D-4.74; EFFICIENT-BY-CONSTRUCTION pillar 1).
//!
//! One input model for every engine that parses or searches text. A [`Source`] is looked at one
//! unit ahead ([`Source::peek`]) and taken unit by unit ([`Source::bump`]); it counts what it
//! took ([`Source::taken`]: an end pointer or a length comes out of the same pass); and it may
//! lend its units in bulk ([`Source::window`], [`Source::take`], [`Source::digits`]), so an
//! engine's inner loop runs over a slice. scanf's input (D-12.37), C text read in place by the
//! boundary (`strz::byte_text`, `strz::wide_text`) and text whose length is already known
//! ([`Known`], the explicit adapter: a call site holding a slice says so) are all sources.
//! Nothing measures C text first, so a call whose answer rests on its first units reads about
//! those, however far the text goes on.
//!
//! [`Held`] is the capability of a source whose text sits in memory: its window can grow
//! ([`Held::more`]) and its rest can be lent whole ([`Held::rest`]), for the engines that need a
//! growing head (the floating parser) or the whole text (a collation key).

use core::cmp::Ordering;

use crate::bytes::Unit;
use crate::num::parse::{accumulate, digit_of};

/// Text read forward: the one cursor of the parsing and searching engines.
pub trait Source {
    /// The unit the source lends: `u8` for bytes, `i32` for `wchar_t` (D-4.1).
    type Unit: Unit;

    /// The next unit's value ([`Unit::as_code`]), not yet taken; `None` at the end.
    fn peek(&mut self) -> Option<u32>;

    /// Take the unit [`Source::peek`] returned (nothing at the end).
    fn bump(&mut self);

    /// The units taken since the start.
    fn taken(&self) -> usize;

    /// Bulk hook: the units after the position that the source holds now, none of them the end,
    /// reading on first when it holds none. Empty at the end, and always for a source that lends
    /// no window (this default): the engines then go unit by unit.
    #[inline(always)]
    fn window(&mut self) -> &[Self::Unit] {
        &[]
    }

    /// Bulk hook: take `n` units of the window (at most as many as it holds).
    #[inline(always)]
    fn take(&mut self, n: usize) {
        for _ in 0..n {
            if self.peek().is_none() {
                break;
            }
            self.bump();
        }
    }

    /// Bulk hook: take the digits of `base` that come next into the magnitude `mag` (saturated
    /// at `u64::MAX`, `over` set when it did not fit); how many were taken. The source stops on
    /// the first unit that is not such a digit (the end never is one).
    #[inline(always)]
    fn digits(&mut self, base: u32, mag: &mut u64, over: &mut bool) -> usize {
        let mut n = 0usize;
        loop {
            let w = self.window();
            if w.is_empty() {
                while let Some(d) = digit_of(self.peek(), base) {
                    accumulate(mag, over, base, d);
                    n = n.saturating_add(1);
                    self.bump();
                }
                return n;
            }
            let mut k = 0usize;
            for &u in w {
                let Some(d) = digit_of(Some(u.as_code()), base) else { break };
                accumulate(mag, over, base, d);
                k = k.saturating_add(1);
            }
            let all = k == w.len();
            self.take(k);
            n = n.saturating_add(k);
            if !all {
                return n;
            }
        }
    }
}

/// A [`Source`] whose text sits in memory: the known units run contiguously from the position,
/// and more are learnt on request, so the window can grow and the rest can be lent whole.
pub trait Held: Source {
    /// The known units from the position on (none of them the end); nothing is read.
    fn known(&self) -> &[Self::Unit];

    /// Learn the next units after the known ones; `false` once the end is known (nothing is read
    /// again after that).
    fn more(&mut self) -> bool;

    /// The units from the position to the end, read to it: for the engines that need the whole
    /// text (a collation key); its length is the length the pass found.
    fn rest(&mut self) -> &[Self::Unit] {
        while self.more() {}
        self.known()
    }
}

/// Text whose units are all known already: the explicit adapter that hands a slice (the text
/// without its terminator) to an engine.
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

impl<T: Unit> Source for Known<'_, T> {
    type Unit = T;

    #[inline(always)]
    fn peek(&mut self) -> Option<u32> {
        self.s.get(self.i).map(|&u| u.as_code())
    }

    #[inline(always)]
    fn bump(&mut self) {
        self.take(1);
    }

    #[inline(always)]
    fn taken(&self) -> usize {
        self.i
    }

    #[inline(always)]
    fn window(&mut self) -> &[T] {
        self.known()
    }

    #[inline(always)]
    fn take(&mut self, n: usize) {
        self.i = self.i.saturating_add(n).min(self.s.len());
    }
}

impl<T: Unit> Held for Known<'_, T> {
    #[inline(always)]
    fn known(&self) -> &[T] {
        self.s.get(self.i..).unwrap_or(&[])
    }

    #[inline(always)]
    fn more(&mut self) -> bool {
        false
    }
}

/// The next unit, not taken: the window's first, or the peeked one of a source without one.
#[inline(always)]
fn first<C: Source + ?Sized>(t: &mut C) -> Option<C::Unit> {
    match t.window().first() {
        Some(&u) => Some(u),
        None => t.peek().map(C::Unit::of_code),
    }
}

/// Take every unit to the end; the text's length (the units taken from the start).
pub fn to_end<C: Source + ?Sized>(t: &mut C) -> usize {
    loop {
        let n = t.window().len();
        if n == 0 {
            if t.peek().is_none() {
                return t.taken();
            }
            t.bump();
        } else {
            t.take(n);
        }
    }
}

/// `strchr`/`wcschr` (spec §4.4): the index of the first `x` from the start, the terminator's
/// when `x` is zero (the text's length: the terminator is searchable), `None` when the text holds
/// no `x`. Reads only up to the answer.
pub fn find<C: Source + ?Sized>(t: &mut C, x: C::Unit) -> Option<usize> {
    if x == C::Unit::ZERO {
        return Some(to_end(t));
    }
    loop {
        let at = t.taken();
        let w = t.window();
        if let Some(i) = C::Unit::find_unit(w, x) {
            return Some(at.saturating_add(i));
        }
        let n = w.len();
        if n == 0 {
            if first(t)? == x {
                return Some(at);
            }
            t.bump();
        } else {
            t.take(n);
        }
    }
}

/// `strchrnul`/`wcschrnul`: as [`find`], the terminator's index when the text holds no `x`.
pub fn find_or_end<C: Source + ?Sized>(t: &mut C, x: C::Unit) -> usize {
    find_where(t, |c| c == x).unwrap_or_else(|| t.taken())
}

/// `strpbrk`/`wcspbrk`: the index of the first unit for which `member` holds, `None` when no
/// unit before the terminator does. Reads only up to the answer.
pub fn find_where<C: Source + ?Sized>(t: &mut C, member: impl Fn(C::Unit) -> bool) -> Option<usize> {
    loop {
        let at = t.taken();
        let w = t.window();
        if let Some(i) = w.iter().position(|&c| member(c)) {
            return Some(at.saturating_add(i));
        }
        let n = w.len();
        if n == 0 {
            if member(first(t)?) {
                return Some(at);
            }
            t.bump();
        } else {
            t.take(n);
        }
    }
}

/// `strspn`/`wcsspn` (and `strcspn`/`wcscspn` with the negated predicate): the length of the
/// run from the start whose units all satisfy `member`. Reads only up to the first unit that
/// does not (or the terminator).
pub fn span<C: Source + ?Sized>(t: &mut C, member: impl Fn(C::Unit) -> bool) -> usize {
    find_where(t, |c| !member(c)).unwrap_or_else(|| t.taken())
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
pub fn compare<A, B>(a: &mut A, b: &mut B, end: End, fold: impl Fn(A::Unit) -> A::Unit) -> Ordering
where
    A: Source + ?Sized,
    B: Source<Unit = A::Unit> + ?Sized,
{
    loop {
        let x = a.window();
        let y = b.window();
        let n = x.len().min(y.len());
        if n > 0 {
            if let Some((u, v)) = x.iter().zip(y).map(|(&u, &v)| (fold(u), fold(v))).find(|(u, v)| u != v) {
                return u.cmp(&v);
            }
            a.take(n);
            b.take(n);
            continue;
        }
        // One side holds nothing now: its end, or a source that lends no window.
        let zero = A::Unit::ZERO;
        match (first(a), first(b)) {
            (None, None) => return Ordering::Equal,
            (None, Some(v)) => return if end == End::Zero { fold(zero).cmp(&fold(v)) } else { Ordering::Less },
            (Some(u), None) => return if end == End::Zero { fold(u).cmp(&fold(zero)) } else { Ordering::Greater },
            (Some(u), Some(v)) => {
                let (u, v) = (fold(u), fold(v));
                if u != v {
                    return u.cmp(&v);
                }
                a.take(1);
                b.take(1);
            }
        }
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
    /// its reads. `lend: false` makes it a source without a window (scanf's sources today).
    struct Drip<'a> {
        s: &'a [i32],
        seen: usize,
        pos: usize,
        k: usize,
        reads: usize,
        lend: bool,
    }

    impl Source for Drip<'_> {
        type Unit = i32;
        fn peek(&mut self) -> Option<u32> {
            if self.pos == self.seen {
                self.more();
            }
            self.s[..self.seen].get(self.pos).map(|&u| u.as_code())
        }
        fn bump(&mut self) {
            if self.pos < self.seen {
                self.pos += 1;
            }
        }
        fn taken(&self) -> usize {
            self.pos
        }
        fn window(&mut self) -> &[i32] {
            if !self.lend {
                return &[];
            }
            if self.pos == self.seen {
                self.more();
            }
            &self.s[self.pos..self.seen]
        }
        fn take(&mut self, n: usize) {
            self.pos = (self.pos + n).min(self.seen);
        }
    }

    impl Held for Drip<'_> {
        fn known(&self) -> &[i32] {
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
    }

    fn drip(s: &[i32], k: usize) -> Drip<'_> {
        Drip { s, seen: 0, pos: 0, k, reads: 0, lend: true }
    }

    fn drip_unlent(s: &[i32], k: usize) -> Drip<'_> {
        Drip { lend: false, ..drip(s, k) }
    }

    #[test]
    fn engines_give_the_slice_answers_at_every_window_split() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: the engines' answers equal the
        // whole-slice functions they replace, whatever the window sizes and for a source that
        // lends no window; negative units and prefixes order by each end rule).
        let texts: [&[i32]; 8] = [&[], &[1], &[5], &[1, 2, 3], &[5, -1, 7, 5, 9], &[3; 40], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17], &[-7, 3]];
        for k in [1, 2, 3, 7, 64] {
            for make in [drip, drip_unlent] {
                for &a in &texts {
                    for x in [0, 1, 5, 7, 9, 3, 42, -1] {
                        let set = [x, 3];
                        assert_eq!(find(&mut make(a, k), x), bytes::find_z(a, x), "find {a:?} {x} k {k}");
                        assert_eq!(find_or_end(&mut make(a, k), x), bytes::find_z_or_end(a, x), "find_or_end {a:?} {x} k {k}");
                        assert_eq!(span(&mut make(a, k), bytes::member_of(&set)), bytes::span(a, bytes::member_of(&set)), "span {a:?} {set:?} k {k}");
                        assert_eq!(span(&mut make(a, k), bytes::not_member_of(&set)), bytes::span(a, bytes::not_member_of(&set)), "cspan {a:?} {set:?} k {k}");
                        assert_eq!(find_where(&mut make(a, k), bytes::member_of(&set)), bytes::find_any(a, bytes::member_of(&set)), "pbrk {a:?} {set:?} k {k}");
                    }
                    for &b in &texts {
                        assert_eq!(compare(&mut make(a, k), &mut drip(b, k + 1), End::Zero, |u| u), bytes::compare_text(a, b), "cmp {a:?} {b:?} k {k}");
                        assert_eq!(compare(&mut drip(a, k), &mut make(b, k), End::Zero, |u| u.abs()), bytes::compare_text_by(a, b, |u: i32| u.abs()), "fold {a:?} {b:?} k {k}");
                        assert_eq!(compare(&mut make(a, k + 2), &mut make(b, k), End::First, |u| u), a.cmp(b), "slice order {a:?} {b:?} k {k}");
                    }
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
        let num: Vec<i32> = core::iter::once(i32::from(b'7')).chain(core::iter::repeat_n(i32::from(b'x'), 3999)).collect();
        let mut t = drip(&num, 16);
        assert_eq!(parse_i64(&mut t, 10, Dialect::C99).used, 1, "a digit run stops at its first non-digit");
        assert_eq!(t.reads, 1);
        let mut t = drip(&long, 16);
        assert_eq!(find(&mut t, 0), Some(4000), "the terminator's index is the length");
        assert_eq!(t.taken(), 4000);
        let mut t = drip(&long, 16);
        assert_eq!(t.rest().len(), 4000, "the rest is the whole text, read once");
    }

    #[test]
    fn the_number_parsers_give_the_whole_text_answers_at_every_window_split() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: strtol's prefix and strtod's head rule
        // hold across window ends; the answer is the one over the whole text).
        let radix = [i32::from(b'.')];
        for s in ["  -0x1Fz", "0x", "0xg", "0b101", "0b2", "017", "9223372036854775808", "-9223372036854775809", "+", "- 1", " 12345,lorem", "1.5e+3x", "1.5e+", "-inf", "infinity", "nan(12)", "nan(", "0x1p-2", ".5", "x", "        "] {
            let w: Vec<i32> = s.bytes().map(i32::from).collect();
            for k in [1, 2, 3, 5, 16] {
                for (base, d) in [(0, Dialect::C99), (10, Dialect::C99), (16, Dialect::C23), (0, Dialect::C23), (2, Dialect::C23), (2, Dialect::C99)] {
                    for make in [drip, drip_unlent] {
                        let (p, q) = (parse_i64(&mut make(&w, k), base, d), parse_i64(&mut Known::new(&w[..]), base, d));
                        assert_eq!((p.value, p.used, p.status), (q.value, q.used, q.status), "{s:?} k {k} base {base}");
                        let (p, q) = (parse_u64(&mut make(&w, k), base, d), parse_u64(&mut Known::new(&w[..]), base, d));
                        assert_eq!((p.parsed.value, p.parsed.used, p.parsed.status, p.negated), (q.parsed.value, q.parsed.used, q.parsed.status, q.negated), "{s:?} k {k} base {base}");
                    }
                }
                let p = parse_float_text(&mut drip(&w, k), &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                let q = parse_float_text(&mut Known::new(&w[..]), &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                assert_eq!((p.bits, p.used), (q.bits, q.used), "{s:?} k {k}");
            }
        }
    }
}
