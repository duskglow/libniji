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
//! ([`more`]) and its rest can be lent whole ([`Held::rest`]), for the engines that need a
//! growing head (the floating parser) or the whole text (a collation key).

use core::cmp::Ordering;

use crate::bytes::Unit;
use crate::num::parse::{accumulate, digit_of, Radix};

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

    /// Take the next unit and return it; `None` at the end.
    #[inline(always)]
    fn step(&mut self) -> Option<Self::Unit> {
        let u = Self::Unit::of_code(self.peek()?);
        self.bump();
        Some(u)
    }

    /// The units from the position that the source reads one at a time before it may lend a
    /// window: engines stepping two sources go unit by unit that far without asking for one.
    /// 0: windows from here; `usize::MAX` (this default): it never lends one.
    #[inline(always)]
    fn unlent(&self) -> usize {
        usize::MAX
    }

    /// Bulk hook: the units after the position that the source holds now, none of them the end,
    /// reading on first when it holds none. Empty at the end, and wherever the source lends no
    /// window (always for this default; a C-text cursor's head): the engines then go unit by
    /// unit, and back to the window once one is lent.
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

    /// Bulk hook: take the units before the first one `stop` holds for and leave that one next;
    /// it, or `None` at the end (every unit taken). `stop` sees each unit once, in order, up to
    /// and including the one it holds for. The one loop of every search, span and digit run: a
    /// source that reads C text in place runs it over the text itself.
    #[inline(always)]
    fn seek<S: Stop<Self::Unit>>(&mut self, stop: &mut S) -> Option<Self::Unit> {
        loop {
            let w = self.window();
            let n = w.len();
            if n == 0 {
                let u = Self::Unit::of_code(self.peek()?);
                if stop.stop(u) {
                    return Some(u);
                }
                self.bump();
                continue;
            }
            if let Some(i) = stop.find_in(w) {
                let u = w.get(i).copied();
                self.take(i);
                return u;
            }
            self.take(n);
        }
    }

    /// Take the digits of `radix` that come next into the magnitude `mag` (saturated at
    /// `u64::MAX`, `over` set when it did not fit); how many were taken, and the unit after
    /// them as [`Source::peek`] reports it (so the caller need not peek again). Stops on the
    /// first unit that is not such a digit (the end never is one).
    #[inline(always)]
    fn digits(&mut self, radix: Radix, mag: &mut u64, over: &mut bool) -> (usize, Option<u32>) {
        let start = self.taken();
        let next = self.seek(&mut DigitRun::new(radix, mag, over));
        (self.taken().saturating_sub(start), next.map(Unit::as_code))
    }
}

/// [`Source::digits`]'s stop: takes each digit of its radix into the magnitude and holds for
/// any other unit. It holds for the zero unit whatever the radix (the zero unit is no digit of
/// any [`Radix`]): a source reading C text in place may rely on that to test for the terminator
/// only where the run stops.
pub struct DigitRun<'m> {
    radix: Radix,
    mag: &'m mut u64,
    over: &'m mut bool,
}

impl<'m> DigitRun<'m> {
    /// A run of `radix` digits into `mag` and `over` (see [`Source::digits`]).
    #[inline(always)]
    pub fn new(radix: Radix, mag: &'m mut u64, over: &'m mut bool) -> Self {
        Self { radix, mag, over }
    }
}

impl<T: Unit> Stop<T> for DigitRun<'_> {
    #[inline(always)]
    fn stop(&mut self, u: T) -> bool {
        let base = self.radix.get();
        let Some(d) = digit_of(Some(u.as_code()), base) else { return true };
        if *self.mag < SAFE {
            *self.mag = self.mag.wrapping_mul(u64::from(base)).wrapping_add(u64::from(d));
        } else if !*self.over {
            // Saturated already: the rest of the run is only taken.
            accumulate(self.mag, self.over, base, d);
        }
        false
    }
}

/// Below this magnitude `mag * base + digit` fits in a `u64` for every base up to 36
/// (36 * 2^58 < 2^64): [`Source::digits`] multiplies and adds without an overflow check there.
const SAFE: u64 = 1 << 58;

/// Where [`Source::seek`] stops: a predicate on units (any `FnMut(T) -> bool`), or [`Is`].
pub trait Stop<T> {
    /// Whether the search stops at `u` (called once per unit, in order).
    fn stop(&mut self, u: T) -> bool;

    /// The index of the first unit of `w` to stop at, [`Stop::stop`] having seen the units up to
    /// it.
    #[inline(always)]
    fn find_in(&mut self, w: &[T]) -> Option<usize>
    where
        T: Copy,
    {
        w.iter().position(|&u| self.stop(u))
    }
}

impl<T, F: FnMut(T) -> bool> Stop<T> for F {
    #[inline(always)]
    fn stop(&mut self, u: T) -> bool {
        self(u)
    }
}

/// Stop at one unit value: a window is searched by the vector unit search ([`Unit::find_unit`]).
#[derive(Clone, Copy, Debug)]
pub struct Is<T>(pub T);

impl<T: Unit> Stop<T> for Is<T> {
    #[inline(always)]
    fn stop(&mut self, u: T) -> bool {
        u == self.0
    }

    #[inline(always)]
    fn find_in(&mut self, w: &[T]) -> Option<usize> {
        T::find_unit(w, self.0)
    }
}

/// A [`Source`] whose text sits in memory: the known units run contiguously from the position,
/// and more are learnt on request ([`more`]), so the window can grow and the rest can be lent
/// whole.
pub trait Held: Source {
    /// The known units from the position on (none of them the end); nothing is read.
    fn known(&self) -> &[Self::Unit];

    /// The source's step: learn some units after the known ones; how many (0 once the end is
    /// known: nothing is read again after that). Only [`more`] can call it (it alone makes a
    /// [`Reveal`]), so every engine grows the known units geometrically.
    fn reveal(&mut self, by: Reveal) -> usize;

    /// Whether the known units reach the end of the text (nothing more to learn): an engine that
    /// decides from a head then knows the head is the whole text.
    fn ended(&self) -> bool;

    /// The units from the position to the end, read to it: for the engines that need the whole
    /// text (a collation key); its length is the length the pass found.
    fn rest(&mut self) -> &[Self::Unit] {
        while more(self) {}
        self.known()
    }
}

/// The right to call [`Held::reveal`]: only [`more`] makes one.
#[derive(Debug)]
pub struct Reveal(());

/// Learn at least as many units again as [`Held::known`] holds (all the rest if fewer remain);
/// `false` once the end is known. An engine that decides on the known units and calls this when
/// they cannot decide does linear work in the units it reads: each pass sees at least twice the
/// units of the last (D-4.74 GROW).
#[inline(always)]
pub fn more<C: Held + ?Sized>(t: &mut C) -> bool {
    let have = t.known().len();
    let mut got = t.reveal(Reveal(()));
    if got == 0 {
        return false;
    }
    while got < have {
        let n = t.reveal(Reveal(()));
        if n == 0 {
            break;
        }
        got = got.saturating_add(n);
    }
    true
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

    #[inline(always)]
    fn unlent(&self) -> usize {
        0
    }
}

impl<T: Unit> Held for Known<'_, T> {
    #[inline(always)]
    fn known(&self) -> &[T] {
        self.s.get(self.i..).unwrap_or(&[])
    }

    #[inline(always)]
    fn reveal(&mut self, _: Reveal) -> usize {
        0
    }

    #[inline(always)]
    fn ended(&self) -> bool {
        true
    }
}

/// Take every unit to the end; the text's length (the units taken from the start).
#[inline(always)]
pub fn to_end<C: Source + ?Sized>(t: &mut C) -> usize {
    t.seek(&mut |_| false);
    t.taken()
}

/// `strchr`/`wcschr` (spec §4.4): the index of the first `x` from the start, the terminator's
/// when `x` is zero (the text's length: the terminator is searchable), `None` when the text holds
/// no `x`. Reads only up to the answer.
#[inline(always)]
pub fn find<C: Source + ?Sized>(t: &mut C, x: C::Unit) -> Option<usize> {
    if x == C::Unit::ZERO {
        return Some(to_end(t));
    }
    t.seek(&mut Is(x))?;
    Some(t.taken())
}

/// `strchrnul`/`wcschrnul`: as [`find`], the terminator's index when the text holds no `x`.
#[inline(always)]
pub fn find_or_end<C: Source + ?Sized>(t: &mut C, x: C::Unit) -> usize {
    find_where(t, |c| c == x).unwrap_or_else(|| t.taken())
}

/// `strpbrk`/`wcspbrk`: the index of the first unit for which `member` holds, `None` when no
/// unit before the terminator does. Reads only up to the answer.
#[inline(always)]
pub fn find_where<C: Source + ?Sized>(t: &mut C, member: impl Fn(C::Unit) -> bool) -> Option<usize> {
    t.seek(&mut |c| member(c))?;
    Some(t.taken())
}

/// `strspn`/`wcsspn` (and `strcspn`/`wcscspn` with the negated predicate): the length of the
/// run from the start whose units all satisfy `member`. Reads only up to the first unit that
/// does not (or the terminator).
#[inline(always)]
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
/// first deciding difference (or both terminators). While both sources read unit by unit
/// ([`Source::unlent`], tested before each pair, so an inlined `step` keeps only its unit read)
/// both are stepped together; the first pair is compared before the loop, so a call it decides
/// needs none of the loop's state. The window loop is out of line.
#[inline(always)]
pub fn compare<A, B>(a: &mut A, b: &mut B, end: End, fold: impl Fn(A::Unit) -> A::Unit) -> Ordering
where
    A: Source + ?Sized,
    B: Source<Unit = A::Unit> + ?Sized,
{
    if a.unlent() > 0 && b.unlent() > 0 {
        if let Some(o) = compare_step(a, b, end, &fold) {
            return o;
        }
        while a.unlent() > 0 && b.unlent() > 0 {
            if let Some(o) = compare_step(a, b, end, &fold) {
                return o;
            }
        }
    }
    compare_windows(a, b, end, &fold)
}

/// One pair of [`compare`]'s unit loop: the order, if this pair decides it.
#[inline(always)]
fn compare_step<A, B>(a: &mut A, b: &mut B, end: End, fold: &impl Fn(A::Unit) -> A::Unit) -> Option<Ordering>
where
    A: Source + ?Sized,
    B: Source<Unit = A::Unit> + ?Sized,
{
    match (a.step(), b.step()) {
        (Some(u), Some(v)) => {
            let (u, v) = (fold(u), fold(v));
            if u != v { Some(u.cmp(&v)) } else { None }
        }
        (u, v) => Some(at_end(u, v, end, fold)),
    }
}

/// How [`compare`] orders when at least one side is at its end (`None`).
#[inline(always)]
fn at_end<T: Unit>(u: Option<T>, v: Option<T>, end: End, fold: &impl Fn(T) -> T) -> Ordering {
    match (u, v) {
        (Some(u), Some(v)) => fold(u).cmp(&fold(v)),
        (None, None) => Ordering::Equal,
        (None, Some(v)) => if end == End::Zero { fold(T::ZERO).cmp(&fold(v)) } else { Ordering::Less },
        (Some(u), None) => if end == End::Zero { fold(u).cmp(&fold(T::ZERO)) } else { Ordering::Greater },
    }
}

/// [`compare`] past the units read one at a time: windows compared in bulk.
#[inline(never)]
fn compare_windows<A, B>(a: &mut A, b: &mut B, end: End, fold: &impl Fn(A::Unit) -> A::Unit) -> Ordering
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
        match (a.peek().map(A::Unit::of_code), b.peek().map(A::Unit::of_code)) {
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

/// The next byte of `c` without taking it; 0 at the end.
#[inline(always)]
fn byte<C: Source<Unit = u8> + ?Sized>(c: &mut C) -> u8 {
    c.peek().map_or(0, u8::of_code)
}

/// `strverscmp` (spec §4.3; the rules are [`crate::bytes::compare_versions`]'): the order of two
/// texts where runs of decimal digits compare by value. Reads both texts only up to the deciding
/// byte, one pass each.
pub fn compare_versions<A, B>(a: &mut A, b: &mut B) -> Ordering
where
    A: Source<Unit = u8> + ?Sized,
    B: Source<Unit = u8> + ?Sized,
{
    loop {
        let (x, y) = (byte(a), byte(b));
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let o = if x == b'0' || y == b'0' { fraction_runs(a, b, x, y) } else { integral_runs(a, b) };
            if o != Ordering::Equal {
                return o;
            }
            continue;
        }
        if x != y {
            return x.cmp(&y);
        }
        if x == 0 {
            return Ordering::Equal;
        }
        a.bump();
        b.bump();
    }
}

/// Two digit runs without a leading zero, from their first digits: the longer is larger, then
/// the first differing digit decides. `Equal` leaves both sources after their runs.
#[inline(always)]
fn integral_runs<A, B>(a: &mut A, b: &mut B) -> Ordering
where
    A: Source<Unit = u8> + ?Sized,
    B: Source<Unit = u8> + ?Sized,
{
    let mut first = Ordering::Equal;
    loop {
        let (x, y) = (byte(a), byte(b));
        match (x.is_ascii_digit(), y.is_ascii_digit()) {
            (true, true) => {
                if first == Ordering::Equal {
                    first = x.cmp(&y);
                }
                a.bump();
                b.bump();
            }
            (false, false) => return first,
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
        }
    }
}

/// Two digit runs from their first digits `x` and `y`, at least one of them `0` (a fractional
/// part). `Equal` leaves both sources where the comparison goes on as text: after both runs, or
/// after the shorter one's digits where one run's digits after the zeros are a prefix of the
/// other's.
#[inline(always)]
fn fraction_runs<A, B>(a: &mut A, b: &mut B, x: u8, y: u8) -> Ordering
where
    A: Source<Unit = u8> + ?Sized,
    B: Source<Unit = u8> + ?Sized,
{
    if x != b'0' {
        return Ordering::Greater;
    }
    if y != b'0' {
        return Ordering::Less;
    }
    let (mut x, mut y) = (x, y);
    // As many leading zeros on each side so far; more zeros is the smaller fraction.
    while x == b'0' && y == b'0' {
        a.bump();
        b.bump();
        (x, y) = (byte(a), byte(b));
    }
    match (x == b'0', y == b'0') {
        (true, _) => return Ordering::Less,
        (_, true) => return Ordering::Greater,
        _ => {}
    }
    // A run of zeros only is larger than one with more digits.
    match (x.is_ascii_digit(), y.is_ascii_digit()) {
        (false, false) => return Ordering::Equal,
        (false, true) => return Ordering::Greater,
        (true, false) => return Ordering::Less,
        (true, true) => {}
    }
    while x.is_ascii_digit() && y.is_ascii_digit() {
        if x != y {
            return x.cmp(&y);
        }
        a.bump();
        b.bump();
        (x, y) = (byte(a), byte(b));
    }
    Ordering::Equal
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use crate::bytes;
    use crate::num::parse::{parse_float_bits, parse_float_text, parse_i64, parse_u64, Dialect};
    use crate::num::{Format, Rounding};

    /// Text revealed `k` units per read, as a C-text cursor reveals it window by window; counts
    /// its reads, and in `lent` the units [`Held::known`] lent (a head parse's work). It lends no
    /// window before position `head` (`usize::MAX`: never, as scanf's sources; a small `head`:
    /// as a C-text cursor's head, read unit by unit).
    struct Drip<'a> {
        s: &'a [i32],
        seen: usize,
        pos: usize,
        k: usize,
        reads: usize,
        head: usize,
        lent: core::cell::Cell<usize>,
    }

    impl Source for Drip<'_> {
        type Unit = i32;
        fn peek(&mut self) -> Option<u32> {
            if self.pos == self.seen {
                self.reveal(Reveal(()));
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
            if self.pos < self.head {
                return &[];
            }
            if self.pos == self.seen {
                self.reveal(Reveal(()));
            }
            &self.s[self.pos..self.seen]
        }
        fn take(&mut self, n: usize) {
            self.pos = (self.pos + n).min(self.seen);
        }
    }

    impl Held for Drip<'_> {
        fn known(&self) -> &[i32] {
            self.lent.set(self.lent.get() + (self.seen - self.pos));
            &self.s[self.pos..self.seen]
        }
        fn reveal(&mut self, _: Reveal) -> usize {
            if self.seen == self.s.len() {
                return 0;
            }
            self.reads += 1;
            let was = self.seen;
            self.seen = (self.seen + self.k).min(self.s.len());
            self.seen - was
        }
        fn ended(&self) -> bool {
            self.seen == self.s.len()
        }
    }

    fn drip(s: &[i32], k: usize) -> Drip<'_> {
        Drip { s, seen: 0, pos: 0, k, reads: 0, head: 0, lent: core::cell::Cell::new(0) }
    }

    fn drip_unlent(s: &[i32], k: usize) -> Drip<'_> {
        Drip { head: usize::MAX, ..drip(s, k) }
    }

    fn drip_head(s: &[i32], k: usize) -> Drip<'_> {
        Drip { head: 3, ..drip(s, k) }
    }

    #[test]
    fn engines_give_the_slice_answers_at_every_window_split() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: the engines' answers equal the
        // whole-slice functions they replace, whatever the window sizes, for a source that
        // lends no window and for one that lends none only in its head; negative units and
        // prefixes order by each end rule).
        let texts: [&[i32]; 8] = [&[], &[1], &[5], &[1, 2, 3], &[5, -1, 7, 5, 9], &[3; 40], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17], &[-7, 3]];
        for k in [1, 2, 3, 7, 64] {
            for make in [drip, drip_unlent, drip_head] {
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
    fn the_digit_run_saturates_at_the_top_of_every_base() {
        const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        // Clauses: §8 strtoul (a value out of range saturates at ULONG_MAX); no spec clause for
        // the unchecked multiply-add below `SAFE`: u64::MAX in each base fits, and the same text
        // with a larger last digit overflows, so the bound is right at every base's edge.
        for base in 2..=36u32 {
            let radix = Radix::new(base).unwrap();
            let mut text = Vec::new();
            let mut v = u64::MAX;
            while v > 0 {
                text.push(DIGITS[usize::try_from(v % u64::from(base)).unwrap()]);
                v /= u64::from(base);
            }
            text.reverse();
            let (mut mag, mut over) = (0u64, false);
            let (n, next) = Known::new(&text[..]).digits(radix, &mut mag, &mut over);
            assert_eq!((n, next, mag, over), (text.len(), None, u64::MAX, false), "base {base}");
            let last = text.len() - 1;
            if text[last] != DIGITS[usize::try_from(base - 1).unwrap()] {
                text[last] = DIGITS[usize::try_from(base - 1).unwrap()];
                let (mut mag, mut over) = (0u64, false);
                Known::new(&text[..]).digits(radix, &mut mag, &mut over);
                assert_eq!((mag, over), (u64::MAX, true), "base {base} past the top");
            }
            text.push(b'0');
            let (mut mag, mut over) = (0u64, false);
            Known::new(&text[..]).digits(radix, &mut mag, &mut over);
            assert_eq!((mag, over), (u64::MAX, true), "base {base}, one digit more");
        }
    }

    #[test]
    fn a_digit_run_holds_for_the_zero_unit_and_only_bases_2_to_36_make_one() {
        // Clauses: no spec clause (the C-text cursor runs a DigitRun over the text in place and
        // tests for the terminator only where the run stops: every DigitRun must stop at 0).
        for base in [0, 1, 37, 64, 256, u32::MAX] {
            assert_eq!(Radix::new(base), None, "base {base}");
        }
        for base in 0..=40u32 {
            let Some(radix) = Radix::new(base) else {
                assert!(!(2..=36).contains(&base), "base {base} refused");
                continue;
            };
            assert_eq!(radix.get(), base);
            let (mut mag, mut over) = (0u64, false);
            let mut run = DigitRun::new(radix, &mut mag, &mut over);
            assert!(Stop::<u8>::stop(&mut run, 0), "base {base}, byte 0");
            assert!(Stop::<i32>::stop(&mut run, 0), "base {base}, wide 0");
            let (mut mag, mut over) = (0u64, false);
            assert_eq!(Known::new(&b"1\x001"[..]).digits(radix, &mut mag, &mut over), (1, Some(0)), "base {base}");
        }
    }

    #[test]
    fn the_number_parsers_give_the_whole_text_answers_at_every_window_split() {
        // Clauses: no spec clause (TEXT-CURSOR, D-4.74: strtol's prefix and strtod's head rule
        // hold across window ends; the answer is the one over the whole text).
        let radix = [i32::from(b'.')];
        for s in ["  -0x1Fz", "0x", "0xg", "0b101", "0b2", "017", "9223372036854775808", "-9223372036854775809", "+", "- 1", " 12345,lorem", "1.5e+3x", "1.5e+", "-inf", "infinity", "nan(12)", "nan(", "0x1p-2", ".5", "x", "        ", "1.5,lorem", "1.5-3", "1.5.5", "1e5 x", "0x1.8p-3,", "0x1.8p,", "7\u{e9}"] {
            let w: Vec<i32> = s.bytes().map(i32::from).collect();
            for k in [1, 2, 3, 5, 16] {
                for (base, d) in [(0, Dialect::C99), (10, Dialect::C99), (16, Dialect::C23), (0, Dialect::C23), (2, Dialect::C23), (2, Dialect::C99)] {
                    for make in [drip, drip_unlent, drip_head] {
                        let (p, q) = (parse_i64(&mut make(&w, k), base, d), parse_i64(&mut Known::new(&w[..]), base, d));
                        assert_eq!((p.value, p.used, p.status), (q.value, q.used, q.status), "{s:?} k {k} base {base}");
                        let (p, q) = (parse_u64(&mut make(&w, k), base, d), parse_u64(&mut Known::new(&w[..]), base, d));
                        assert_eq!((p.parsed.value, p.parsed.used, p.parsed.status, p.negated), (q.parsed.value, q.parsed.used, q.parsed.status, q.negated), "{s:?} k {k} base {base}");
                    }
                }
                let q = parse_float_bits(&w, &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                let p = parse_float_text(&mut drip(&w, k), &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                assert_eq!((p.bits, p.used), (q.bits, q.used), "{s:?} k {k}");
                let p = parse_float_text(&mut Known::new(&w[..]), &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                assert_eq!((p.bits, p.used), (q.bits, q.used), "{s:?} k {k}");
            }
        }
    }

    #[test]
    fn the_float_parse_does_linear_work_on_long_runs() {
        // Clauses: no spec clause (D-4.74 GROW: a head parse retried on a longer head sees at
        // least twice the units each time, so its work is linear in the units read, whatever
        // the source's window size: a long digit run, long white space before a number or before
        // nothing).
        const N: usize = 100_000;
        let radix = [i32::from(b'.')];
        let digits: Vec<i32> = core::iter::repeat_n(i32::from(b'1'), N).chain(core::iter::once(i32::from(b','))).collect();
        let space: Vec<i32> = core::iter::repeat_n(i32::from(b' '), N).chain(b"1.5,".iter().map(|&b| i32::from(b))).collect();
        let blank: Vec<i32> = core::iter::repeat_n(i32::from(b' '), N).collect();
        for (name, w, used) in [("digits", &digits, N), ("space", &space, N + 3), ("blank", &blank, 0)] {
            let q = parse_float_bits(w, &radix, Format::F64, Rounding::Nearest, Dialect::C99);
            assert_eq!(q.used, used, "{name}: the whole-text parse");
            // A C-text cursor's widest wide window first (with its head), then narrower ones.
            for k in [1024, 16, 1] {
                let mut t = if k == 1024 { drip_head(w, k) } else { drip(w, k) };
                let p = parse_float_text(&mut t, &radix, Format::F64, Rounding::Nearest, Dialect::C99);
                assert_eq!((p.bits, p.used), (q.bits, q.used), "{name} k {k}");
                // Doubling: the heads lent (to the parse, and once per growth) sum to at most
                // twice the last each, and the last is at most the text.
                assert!(t.lent.get() <= 4 * w.len(), "{name} k {k}: {} units parsed for {} units of text", t.lent.get(), w.len());
            }
        }
    }
}
