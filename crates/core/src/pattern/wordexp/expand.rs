//! Expansion pass for shell word expansion (spec §14.10; XCU 2.6).

use crate::error::Result;
use crate::locale::Locale;
use crate::mem::{InlineVec, TryVec};

use super::super::fnmatch::Pattern;
use super::super::regex::text::{self, Mode, Unit};
use super::parse::{Form, Name, Op, ParamSpec, Seg, Span};
use super::{SHOWERR, Shell, UNDEF, ValBuf, WordError, Words, Wr, arith, seg_text};
/// How a piece of a word's expansion behaves afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    /// Quoted: neither split nor expanded as a pathname.
    #[default]
    Quoted,
    /// The word's own unquoted text: expanded as a pathname, not split.
    Literal,
    /// The result of an unquoted expansion: split and expanded as a pathname.
    Expanded,
}

/// A word being expanded: its pieces (ranges of one buffer), and field breaks (`"$@"`). A
/// quoted piece, even empty, makes the word a field.
///
/// Inline buffers: a usual word expands without an allocation. The pieces are consecutive
/// ranges of `bytes`: where each ends, and its kind (two arrays of plain values, which are built
/// in place, not moved).
pub(super) struct Pieces {
    bytes: InlineVec<u8, 128>,
    ends: InlineVec<usize, 8>,
    kinds: InlineVec<Kind, 8>,
    breaks: InlineVec<usize, 2>,
}

impl Pieces {
    #[inline(always)]
    pub(super) fn new() -> Pieces {
        Pieces { bytes: InlineVec::new(), ends: InlineVec::new(), kinds: InlineVec::new(), breaks: InlineVec::new() }
    }

    /// Empty again, keeping the allocations (the next word).
    pub(super) fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
        self.kinds.clear();
        self.breaks.clear();
    }

    pub(super) fn push(&mut self, b: &[u8], k: Kind) -> Result<()> {
        self.bytes.extend_from_slice(b)?;
        self.ends.push(self.bytes.len())?;
        self.kinds.push(k)
    }

    fn brk(&mut self) -> Result<()> {
        self.breaks.push(self.ends.len())
    }

    /// The pieces in order: bytes and kind.
    fn iter(&self) -> impl Iterator<Item = (&[u8], Kind)> {
        let bytes = self.bytes.as_slice();
        let ends = self.ends.as_slice();
        ends.iter().zip(self.kinds.as_slice()).enumerate().map(move |(i, (&z, &k))| {
            let a = i.checked_sub(1).and_then(|j| ends.get(j)).copied().unwrap_or(0);
            (bytes.get(a..z).unwrap_or(&[]), k)
        })
    }

    /// The concatenated text (for `${X:=w}`, `${X:?w}`, arithmetic): the pieces are
    /// consecutive ranges of `bytes`.
    fn text(&self) -> &[u8] {
        self.bytes.as_slice()
    }

    /// The text as a pattern (`${X%word}`): quoted pieces escaped.
    fn pattern(&self) -> Result<TryVec<u8>> {
        let mut t = TryVec::new();
        for (b, k) in self.iter() {
            for &c in b.iter() {
                if k == Kind::Quoted && matches!(c, b'*' | b'?' | b'[' | b']' | b'\\') {
                    t.push(b'\\')?;
                }
                t.push(c)?;
            }
        }
        Ok(t)
    }
}

/// A field being built: its bytes, and the same as a pathname pattern (a backslash from an
/// expansion is literal; so is a quoted pattern character). Reused field after field.
///
/// The pattern is the bytes themselves until a byte needs an escape (a backslash, or an inactive
/// pattern character): only then is it kept apart (`same` false). `magic`: an active `*`, `?`
/// or `[` was added (without one the pattern has no metacharacter, so no pathname expansion).
pub(super) struct Field {
    bytes: InlineVec<u8, 128>,
    pattern: TryVec<u8>,
    same: bool,
    magic: bool,
    pub(super) started: bool,
}

impl Field {
    #[inline(always)]
    pub(super) fn new() -> Field {
        Field { bytes: InlineVec::new(), pattern: TryVec::new(), same: true, magic: false, started: false }
    }

    /// Empty again, keeping the allocations.
    pub(super) fn clear(&mut self) {
        self.bytes.clear();
        self.pattern.clear();
        self.same = true;
        self.magic = false;
        self.started = false;
    }

    /// Append `b`; `active`: its pattern characters are active.
    pub(super) fn add(&mut self, b: &[u8], active: bool) -> Result<()> {
        self.started = true;
        // One scan answers both questions for the usual text (no pattern character at all).
        if self.same && !b.iter().any(|&c| matches!(c, b'\\' | b'*' | b'?' | b'[' | b']')) {
            return self.bytes.extend_from_slice(b);
        }
        if active && !self.magic {
            self.magic = b.iter().any(|&c| matches!(c, b'*' | b'?' | b'['));
        }
        let escape = |c: u8| c == b'\\' || (!active && matches!(c, b'*' | b'?' | b'[' | b']'));
        if self.same {
            if !b.iter().any(|&c| escape(c)) {
                return self.bytes.extend_from_slice(b);
            }
            // The first byte that needs an escape: the pattern goes its own way from here.
            self.pattern.clear();
            self.pattern.extend_from_slice(self.bytes.as_slice())?;
            self.same = false;
        }
        self.bytes.extend_from_slice(b)?;
        for &c in b {
            if escape(c) {
                self.pattern.push(b'\\')?;
            }
            self.pattern.push(c)?;
        }
        Ok(())
    }

    /// The field as a pathname pattern.
    fn pattern(&self) -> &[u8] {
        if self.same { self.bytes.as_slice() } else { &self.pattern }
    }
}

/// Work of [`Expander::segs`], on its stack: segments to expand, or the end of a nested word
/// expanded into pieces of its own (the top of the stack of them).
#[derive(Clone, Copy, Debug)]
enum Job<'s> {
    /// Expand `segs` (`quoted`, `in_word` as for [`Expander::segs`]).
    Segs { segs: &'s [Seg], quoted: bool, in_word: bool },
    /// `${name=word}` with the parameter unset (or null): assign the word, which is the result.
    Assign { name: Name, kind: Kind },
    /// `${name?word}` with the parameter unset (or null): the message, and `WRDE_BADVAL`.
    /// `empty`: the word is (the default message).
    Error { name: Name, empty: bool },
    /// `${name%word}` and the like: remove the word's match from the value `vals[at]`.
    Trim { op: Op, kind: Kind, at: Span },
    /// `$((...))` with expansions in its text: evaluate the expanded text.
    Arith { quoted: bool },
}

impl Default for Job<'_> {
    fn default() -> Self {
        Job::Segs { segs: &[], quoted: false, in_word: false }
    }
}

/// A nested word to expand before a segment is complete: `then`, when the word goes to pieces
/// of its own and the segment is finished from them (else it adds to the current pieces).
struct Nested<'s> {
    word: &'s [Seg],
    quoted: bool,
    in_word: bool,
    then: Option<Job<'s>>,
}

pub(super) struct Expander<'a, S: Shell, W: Words> {
    pub(super) sh: &'a mut S,
    pub(super) out: &'a mut W,
    /// The text given to `wordexp` (names and tilde users are ranges of it).
    pub(super) input: &'a [u8],
    /// The parser's text buffer (`Seg::Text` ranges).
    pub(super) text: &'a [u8],
    /// The segments of nested words (`Form::Op`, `Seg::Arith`).
    pub(super) arena: &'a [Seg],
    /// Out-of-line parameter specs (`Seg::ParamSpec`).
    pub(super) params: &'a [ParamSpec],
    pub(super) flags: i32,
    pub(super) loc: &'a Locale,
    /// Whether `IFS` has been queried from the shell yet.
    pub(super) ifs_known: bool,
    /// `IFS` (`None`: unset).
    pub(super) ifs: Option<ValBuf>,
    /// `IFS` as a set of bytes, and the bytes below which it decides alone: every byte in the
    /// single-byte form; ASCII in UTF-8 (an ASCII byte is always a character of its own).
    pub(super) ifs_set: Option<([u64; 4], usize)>,
    /// Reusable value buffer for `Shell::var` and `Shell::home`.
    pub(super) val: Option<ValBuf>,
}

/// The byte set of `ifs` (see `Expander::ifs_set`) in `loc`, when it decides membership.
fn ifs_set(ifs: Option<&[u8]>, loc: &Locale) -> Option<([u64; 4], usize)> {
    let limit = match Mode::of(loc) {
        Mode::Bytes => 256,
        Mode::Multi(crate::text::Encoding::Utf8) => 128,
        Mode::Multi(_) => return None,
    };
    let mut set = [0u64; 4];
    for &b in ifs.unwrap_or(b" \t\n") {
        if let Some(w) = set.get_mut(usize::from(b >> 6)) {
            *w |= 1 << (b & 63);
        }
    }
    Some((set, limit))
}

/// Format `v` as decimal ASCII into `buf`, returning the populated suffix slice.
#[inline]
pub(super) fn format_i64(v: i64, buf: &mut [u8; 21]) -> &[u8] {
    let mut n = v.unsigned_abs();
    let mut k = buf.len();
    loop {
        k -= 1;
        if let Some(slot) = buf.get_mut(k) {
            *slot = b'0' + u8::try_from(n % 10).unwrap_or(0);
        }
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if v < 0 {
        k -= 1;
        if let Some(slot) = buf.get_mut(k) {
            *slot = b'-';
        }
    }
    buf.get(k..).unwrap_or(&[])
}

/// Format `n` as decimal ASCII into `buf`, returning the populated suffix slice.
#[inline]
pub(super) fn format_usize(mut n: usize, buf: &mut [u8; 20]) -> &[u8] {
    let mut k = buf.len();
    loop {
        k -= 1;
        if let Some(slot) = buf.get_mut(k) {
            *slot = b'0' + u8::try_from(n % 10).unwrap_or(0);
        }
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf.get(k..).unwrap_or(&[])
}

/// Whether `b` contains a pathname globbing metacharacter (`*`, `?`, `[`).
#[inline]
pub(super) fn has_glob_magic(b: &[u8]) -> bool {
    b.iter().any(|&c| matches!(c, b'*' | b'?' | b'['))
}

impl<'a, S: Shell, W: Words> Expander<'a, S, W> {
    pub(super) fn undef(&self) -> bool {
        self.flags & UNDEF != 0
    }

    /// The input's bytes in `at`.
    pub(super) fn input(&self, at: Span) -> &'a [u8] {
        self.input.get(at.0..at.1).unwrap_or(&[])
    }

    /// Ensure `IFS` has been queried from the shell (lazy: quoted/tilde-only words never query it).
    #[inline]
    pub(super) fn ensure_ifs(&mut self) -> Wr<()> {
        if !self.ifs_known {
            self.load_ifs()?;
        }
        Ok(())
    }

    #[inline(never)]
    fn load_ifs(&mut self) -> Wr<()> {
        self.ifs_known = true;
        let mut v = self.val.take().unwrap_or_default();
        let set = self.sh.var(b"IFS", &mut v)?;
        if set {
            self.ifs_set = ifs_set(Some(v.as_slice()), self.loc);
            self.ifs = Some(v);
        } else {
            self.val = Some(v);
            self.ifs = None;
            self.ifs_set = ifs_set(None, self.loc);
        }
        Ok(())
    }

    /// True when `bytes` is known to contain no IFS character (empty `IFS`, or every byte is
    /// decided by `ifs_set` and absent from it). Caller must have called [`Self::ensure_ifs`].
    #[inline]
    pub(super) fn no_ifs_byte(&self, bytes: &[u8]) -> bool {
        if self.ifs.as_ref().is_some_and(|i| i.is_empty()) {
            return true;
        }
        let Some((set, limit)) = &self.ifs_set else { return false };
        for &b in bytes {
            if usize::from(b) >= *limit {
                return false;
            }
            if set.get(usize::from(b >> 6)).is_some_and(|w| w & (1 << (b & 63)) != 0) {
                return false;
            }
        }
        true
    }

    /// The value of a parameter into `v`; `false` when it is unset.
    fn lookup(&mut self, name: &Name, v: &mut ValBuf) -> Wr<bool> {
        v.clear();
        let set = match name {
            Name::Var(n) => self.sh.var(self.input(*n), v)?,
            Name::Positional(i) => self.sh.arg(*i, v)?,
            Name::Count => {
                let mut dbuf = [0u8; 20];
                v.extend_from_slice(format_usize(self.sh.arg_count(), &mut dbuf))?;
                true
            }
            Name::Pid => {
                let mut dbuf = [0u8; 21];
                v.extend_from_slice(format_i64(i64::from(self.sh.pid()), &mut dbuf))?;
                true
            }
            Name::At | Name::Star => {
                let n = self.sh.arg_count();
                let mut a = ValBuf::new();
                for i in 1..=n {
                    if i > 1 {
                        v.push(b' ')?;
                    }
                    self.sh.arg(i, &mut a)?;
                    v.extend_from_slice(&a)?;
                }
                true
            }
        };
        Ok(set)
    }

    /// The characters of `v` in the locale (bytes where it is not valid text).
    fn char_bounds(&self, v: &[u8]) -> Result<TryVec<usize>> {
        let mode = Mode::of(self.loc);
        let mut b = TryVec::new();
        let mut i = 0;
        loop {
            b.push(i)?;
            match text::unit_at(mode, v, i) {
                Unit::Char(_, n) => i += n.max(1),
                Unit::Invalid(_) => i += 1,
                Unit::End => return Ok(b),
            }
        }
    }

    /// The number of characters of `v` (bytes where it is not valid text), as
    /// [`Self::char_bounds`] counts them, without a list.
    pub(super) fn char_count(&self, v: &[u8]) -> usize {
        let mode = Mode::of(self.loc);
        if v.is_ascii() && matches!(mode, Mode::Bytes | Mode::Multi(crate::text::Encoding::Utf8)) {
            return v.len();
        }
        let (mut i, mut n) = (0, 0usize);
        loop {
            match text::unit_at(mode, v, i) {
                Unit::Char(_, k) => i += k.max(1),
                Unit::Invalid(_) => i += 1,
                Unit::End => return n,
            }
            n += 1;
        }
    }

    /// A parameter expansion into `p`; `Some` names a nested word to expand first (and what
    /// then finishes it), for [`Self::segs`] to schedule.
    fn param(&mut self, name: &Name, form: &Form, quoted: bool, p: &mut Pieces, vals: &mut TryVec<u8>) -> Wr<Option<Nested<'a>>> {
        let kind = if quoted { Kind::Quoted } else { Kind::Expanded };
        let checks_undef = matches!(name, Name::Var(_) | Name::Positional(_));
        // `$@` and `$*`: one field per argument (unquoted, and `"$@"`).
        if matches!(form, Form::Plain) && matches!(name, Name::At | Name::Star) && !(quoted && matches!(name, Name::Star)) {
            let n = self.sh.arg_count();
            let mut a = ValBuf::new();
            for i in 1..=n {
                if i > 1 {
                    p.brk()?;
                }
                self.sh.arg(i, &mut a)?;
                p.push(&a, kind)?;
            }
            return Ok(None);
        }
        if quoted && matches!(name, Name::Star) && matches!(form, Form::Plain) {
            self.ensure_ifs()?;
            let sep: TryVec<u8> = match &self.ifs {
                None => TryVec::from_slice(b" ")?,
                Some(i) => TryVec::from_slice(i.get(..1).unwrap_or(&[]))?,
            };
            let n = self.sh.arg_count();
            let mut v = TryVec::new();
            let mut a = self.val.take().unwrap_or_default();
            for i in 1..=n {
                if i > 1 {
                    v.extend_from_slice(&sep)?;
                }
                self.sh.arg(i, &mut a)?;
                v.extend_from_slice(&a)?;
            }
            self.val = Some(a);
            p.push(&v, kind)?;
            return Ok(None);
        }
        let mut v = self.val.take().unwrap_or_default();
        let set = self.lookup(name, &mut v)?;
        let res = self.param_value(name, form, kind, checks_undef, set.then_some(v.as_slice()), p, vals);
        self.val = Some(v);
        res
    }

    /// [`Self::param`] for a parameter whose value is `v` (`None`: unset). A pattern removal
    /// keeps the value at the end of `vals` until its word is expanded.
    #[allow(clippy::too_many_arguments)]
    fn param_value(&mut self, name: &Name, form: &Form, kind: Kind, checks_undef: bool, v: Option<&[u8]>, p: &mut Pieces, vals: &mut TryVec<u8>) -> Wr<Option<Nested<'a>>> {
        let quoted = kind == Kind::Quoted;
        match form {
            Form::Plain => {
                if v.is_none() && checks_undef && self.undef() {
                    return Err(WordError::BadVal);
                }
                p.push(v.unwrap_or(&[]), kind)?;
            }
            Form::Length => {
                let Some(v) = v else {
                    if checks_undef && self.undef() {
                        return Err(WordError::BadVal);
                    }
                    p.push(b"0", kind)?;
                    return Ok(None);
                };
                let n = self.char_count(v);
                let mut dbuf = [0u8; 20];
                p.push(format_usize(n, &mut dbuf), kind)?;
            }
            Form::Op { op, colon, word } => {
                let word = self.arena.get(word.0..word.1).unwrap_or(&[]);
                if v.is_none() && checks_undef && self.undef() {
                    return Err(WordError::BadVal);
                }
                let set = v.is_some();
                let null = v.as_ref().is_none_or(|x| x.is_empty());
                let test = if *colon { set && !null } else { set };
                match op {
                    Op::Default => {
                        if test {
                            p.push(v.unwrap_or(&[]), kind)?;
                        } else {
                            return Ok(Some(Nested { word, quoted, in_word: true, then: None }));
                        }
                    }
                    Op::Alt => {
                        if test {
                            return Ok(Some(Nested { word, quoted, in_word: true, then: None }));
                        } else {
                            p.push(b"", kind)?;
                        }
                    }
                    Op::Assign => {
                        if test {
                            p.push(v.unwrap_or(&[]), kind)?;
                        } else {
                            return Ok(Some(Nested { word, quoted: true, in_word: true, then: Some(Job::Assign { name: *name, kind }) }));
                        }
                    }
                    Op::Error => {
                        if test {
                            p.push(v.unwrap_or(&[]), kind)?;
                        } else {
                            return Ok(Some(Nested { word, quoted: true, in_word: true, then: Some(Job::Error { name: *name, empty: word.is_empty() }) }));
                        }
                    }
                    Op::SuffixShort | Op::SuffixLong | Op::PrefixShort | Op::PrefixLong => {
                        let start = vals.len();
                        vals.extend_from_slice(v.unwrap_or(&[]))?;
                        let then = Job::Trim { op: *op, kind, at: (start, vals.len()) };
                        return Ok(Some(Nested { word, quoted, in_word: true, then: Some(then) }));
                    }
                }
            }
        }
        Ok(None)
    }

    /// The end of a pattern removal (`op`): the value `v` without the part that the pattern of
    /// the expanded word `w` matches, into `p` as `kind`.
    fn trim(&mut self, op: Op, kind: Kind, v: &[u8], w: &Pieces, p: &mut Pieces) -> Wr<()> {
        let pat = Pattern::new(&w.pattern()?, 0, self.loc)?;
        let bounds = self.char_bounds(v)?;
        let n = bounds.len();
        let mut cut: Option<(usize, usize)> = None;
        let loc = self.loc;
        let mut try_cut = |a: usize, b: usize| -> Result<bool> {
            if pat.matches(v.get(a..b).unwrap_or(&[]), loc)? {
                cut = Some((a, b));
                return Ok(true);
            }
            Ok(false)
        };
        let len = v.len();
        // Prefix removal: one pass over the value tells which prefixes match in linear time.
        let prefix_ends = if matches!(op, Op::PrefixShort | Op::PrefixLong) { pat.prefix_matches(v, loc)? } else { None };
        // Suffix removal likewise: one backward pass for all suffixes.
        let suffix_starts = if matches!(op, Op::SuffixShort | Op::SuffixLong) { pat.suffix_matches(v, loc)? } else { None };
        match op {
            Op::PrefixShort | Op::PrefixLong if prefix_ends.is_some() => {
                let hit = |&e: &usize| prefix_ends.as_ref().and_then(|m| m.get(e)).copied().unwrap_or(false);
                let found = if matches!(op, Op::PrefixShort) { bounds.iter().find(|&e| hit(e)) } else { bounds.iter().rev().find(|&e| hit(e)) };
                if let Some(&e) = found {
                    cut = Some((0, e));
                }
            }
            Op::SuffixShort | Op::SuffixLong if suffix_starts.is_some() => {
                let hit = |&s: &usize| suffix_starts.as_ref().and_then(|m| m.get(s)).copied().unwrap_or(false);
                // Shortest = the latest start, longest = the earliest.
                let found = if matches!(op, Op::SuffixShort) { bounds.iter().rev().find(|&s| hit(s)) } else { bounds.iter().find(|&s| hit(s)) };
                if let Some(&s) = found {
                    cut = Some((s, len));
                }
            }
            Op::PrefixShort => {
                for &e in bounds.iter() {
                    if try_cut(0, e)? {
                        break;
                    }
                }
            }
            Op::PrefixLong => {
                for k in (0..n).rev() {
                    if try_cut(0, bounds.get(k).copied().unwrap_or(0))? {
                        break;
                    }
                }
            }
            Op::SuffixShort => {
                for k in (0..n).rev() {
                    if try_cut(bounds.get(k).copied().unwrap_or(0), len)? {
                        break;
                    }
                }
            }
            _ => {
                for &s in bounds.iter() {
                    if try_cut(s, len)? {
                        break;
                    }
                }
            }
        }
        let rest: &[u8] = match cut {
            Some((0, b)) if matches!(op, Op::PrefixShort | Op::PrefixLong) => v.get(b..).unwrap_or(&[]),
            Some((a, _)) if matches!(op, Op::SuffixShort | Op::SuffixLong) => v.get(..a).unwrap_or(&[]),
            _ => v,
        };
        p.push(rest, kind)?;
        Ok(())
    }

    /// Expand `segs` into `p`. `quoted`: inside double quotes; `in_word`: the word of a
    /// `${...}` (its unquoted text then behaves as an expansion result).
    ///
    /// A nested word (`${x:-word}`, an arithmetic text with expansions) is a job on a stack on
    /// the heap, not a call: words nest as deep as the parser allowed (the text's length) at no
    /// cost in thread stack. A word whose expansion is finished afterwards (assignment, error,
    /// pattern removal, arithmetic) is expanded into pieces of its own, on `fresh`.
    pub(super) fn segs<'s>(&mut self, segs: &'s [Seg], quoted: bool, in_word: bool, p: &mut Pieces) -> Wr<()>
    where
        'a: 's,
    {
        // The values pattern removals keep while their words are expanded.
        let mut vals: TryVec<u8> = TryVec::new();
        let (mut rest, mut quoted, mut in_word) = (segs, quoted, in_word);
        // The usual list: its segments in order, a nested word that ends it expanded in its
        // place; only a word with more to do after it needs the stack.
        while let Some((s, tail)) = rest.split_first() {
            rest = tail;
            let Some(next) = self.seg(s, quoted, in_word, p, &mut vals)? else { continue };
            if next.then.is_none() && rest.is_empty() {
                (rest, quoted, in_word) = (next.word, next.quoted, next.in_word);
                continue;
            }
            return self.segs_deep(Job::Segs { segs: rest, quoted, in_word }, next, p, vals);
        }
        Ok(())
    }

    /// [`Self::segs`] from a nested word `next` on, `rest` after it: the stack of jobs.
    #[inline(never)]
    fn segs_deep<'s>(&mut self, rest: Job<'s>, next: Nested<'s>, p: &mut Pieces, mut vals: TryVec<u8>) -> Wr<()>
    where
        'a: 's,
    {
        let mut jobs: InlineVec<Job<'s>, 4> = InlineVec::new();
        let mut fresh: TryVec<Pieces> = TryVec::new();
        if matches!(rest, Job::Segs { segs, .. } if !segs.is_empty()) {
            jobs.push(rest)?;
        }
        // The nested word to schedule: its word first, then what finishes it.
        let mut next = Some(next);
        loop {
            if let Some(next) = next.take() {
                if let Some(then) = next.then {
                    fresh.push(Pieces::new())?;
                    jobs.push(then)?;
                }
                jobs.push(Job::Segs { segs: next.word, quoted: next.quoted, in_word: next.in_word })?;
            }
            let Some(job) = jobs.pop() else { return Ok(()) };
            let Job::Segs { segs, quoted, in_word } = job else {
                let w = fresh.pop().ok_or(WordError::Syntax)?;
                let target = match fresh.as_mut_slice().last_mut() {
                    Some(f) => f,
                    None => &mut *p,
                };
                self.finish(job, &w, target, &mut vals)?;
                continue;
            };
            let mut rest = segs;
            while let Some((s, tail)) = rest.split_first() {
                rest = tail;
                let target = match fresh.as_mut_slice().last_mut() {
                    Some(f) => f,
                    None => &mut *p,
                };
                let Some(n) = self.seg(s, quoted, in_word, target, &mut vals)? else { continue };
                if !rest.is_empty() {
                    jobs.push(Job::Segs { segs: rest, quoted, in_word })?;
                }
                next = Some(n);
                break;
            }
        }
    }

    /// The end of a nested word's job: `w` is the word expanded; the result into `p`.
    fn finish(&mut self, job: Job<'_>, w: &Pieces, p: &mut Pieces, vals: &mut TryVec<u8>) -> Wr<()> {
        match job {
            Job::Segs { .. } => Ok(()),
            Job::Assign { name, kind } => {
                let value = w.text();
                match name {
                    Name::Var(n) => self.sh.set_var(self.input(n), value)?,
                    _ => return Err(WordError::Syntax),
                }
                p.push(value, kind)?;
                Ok(())
            }
            Job::Error { name, empty } => {
                let mut msg = TryVec::new();
                match name {
                    Name::Var(n) => msg.extend_from_slice(self.input(n))?,
                    Name::Positional(i) => {
                        let mut dbuf = [0u8; 20];
                        msg.extend_from_slice(format_usize(i, &mut dbuf))?;
                    }
                    _ => {}
                }
                msg.extend_from_slice(b": ")?;
                if empty {
                    msg.extend_from_slice(b"parameter null or not set")?;
                } else {
                    msg.extend_from_slice(w.text())?;
                }
                msg.push(b'\n')?;
                self.sh.stderr(&msg);
                Err(WordError::BadVal)
            }
            Job::Trim { op, kind, at } => {
                let r = self.trim(op, kind, vals.as_slice().get(at.0..at.1).unwrap_or(&[]), w, p);
                vals.truncate(at.0);
                r
            }
            Job::Arith { quoted } => {
                let undef = self.undef();
                let v = arith::evaluate(w.text(), undef, &mut |name: &[u8], out: &mut ValBuf| self.sh.var(name, out))?;
                let mut dbuf = [0u8; 21];
                p.push(format_i64(v, &mut dbuf), if quoted { Kind::Quoted } else { Kind::Expanded })?;
                Ok(())
            }
        }
    }

    /// One segment expanded into `p` (`quoted`, `in_word` as for [`Self::segs`]); `Some`: a
    /// nested word to expand first. Inlined into the usual list's loop of [`Self::segs`] (a
    /// call per segment is the usual word's measured cost); [`Self::segs_deep`] has its own copy.
    #[inline(always)]
    fn seg(&mut self, s: &Seg, quoted: bool, in_word: bool, p: &mut Pieces, vals: &mut TryVec<u8>) -> Wr<Option<Nested<'a>>> {
        {
            match s {
                Seg::Text { at, quoted: q, input } => {
                    let bytes = seg_text(self.input, self.text, *at, *input);
                    let k = if *q || quoted {
                        Kind::Quoted
                    } else if in_word {
                        Kind::Expanded
                    } else {
                        Kind::Literal
                    };
                    p.push(bytes, k)?;
                }
                Seg::Tilde(user) => {
                    let user = self.input(*user);
                    let mut h = self.val.take().unwrap_or_default();
                    let known = self.sh.home(if user.is_empty() { None } else { Some(user) }, &mut h)?;
                    if known {
                        let r = p.push(&h, Kind::Quoted);
                        self.val = Some(h);
                        r?;
                    } else {
                        self.val = Some(h);
                        let mut t = TryVec::from_slice(b"~")?;
                        t.extend_from_slice(user)?;
                        p.push(&t, if in_word { Kind::Expanded } else { Kind::Literal })?;
                    }
                }
                Seg::ParamVar { name, quoted: q } => {
                    return self.param(&Name::Var(*name), &Form::Plain, *q || quoted, p, vals);
                }
                Seg::ParamSpec(idx) => {
                    let spec = self.params.get(*idx).copied().unwrap_or_default();
                    return self.param(&spec.name, &spec.form, spec.quoted || quoted, p, vals);
                }
                Seg::Cmd { at, input, quoted: q } => {
                    let mut o = TryVec::new();
                    let text = seg_text(self.input, self.text, *at, *input);
                    self.sh.run(text, self.flags & SHOWERR != 0, &mut o)?;
                    while o.last() == Some(&b'\n') {
                        o.pop();
                    }
                    p.push(&o, if *q || quoted { Kind::Quoted } else { Kind::Expanded })?;
                }
                Seg::Arith { expr, quoted: q } => {
                    let expr = self.arena.get(expr.0..expr.1).unwrap_or(&[]);
                    let undef = self.undef();
                    let [Seg::Text { at, input, .. }] = expr else {
                        // Expansions in it: the text expanded first (as inside double quotes).
                        return Ok(Some(Nested { word: expr, quoted: true, in_word: false, then: Some(Job::Arith { quoted: *q || quoted }) }));
                    };
                    // Text alone (the usual expression): evaluated where it lies, no expansion.
                    let text = seg_text(self.input, self.text, *at, *input);
                    let v = arith::evaluate(text, undef, &mut |name: &[u8], out: &mut ValBuf| self.sh.var(name, out))?;
                    let mut dbuf = [0u8; 21];
                    p.push(format_i64(v, &mut dbuf), if *q || quoted { Kind::Quoted } else { Kind::Expanded })?;
                }
            }
        }
        Ok(None)
    }

    /// Whether the byte at `v[i]` is in `IFS` when the IFS byte set decides it alone (a
    /// character of its own: see `ifs_set`); `None` otherwise.
    #[inline]
    fn ifs_byte(&self, v: &[u8], i: usize) -> Option<bool> {
        let (set, limit) = self.ifs_set.as_ref()?;
        let b = *v.get(i)?;
        if usize::from(b) >= *limit {
            return None;
        }
        Some(set.get(usize::from(b >> 6)).is_some_and(|w| w & (1 << (b & 63)) != 0))
    }

    /// Whether `c` (a character at `v[i..]`) is in `IFS`, and whether it is IFS white space.
    fn ifs_class(&self, v: &[u8], i: usize) -> (bool, bool, usize) {
        if let (Some((set, limit)), Some(&b)) = (&self.ifs_set, v.get(i))
            && usize::from(b) < *limit {
                let inifs = set.get(usize::from(b >> 6)).is_some_and(|w| w & (1 << (b & 63)) != 0);
                return (inifs, inifs && matches!(b, b' ' | b'\t' | b'\n'), 1);
            }
        let mode = Mode::of(self.loc);
        let (c, n) = match text::unit_at(mode, v, i) {
            Unit::Char(c, n) => (Some(c), n.max(1)),
            _ => (None, 1),
        };
        let ifs: &[u8] = match &self.ifs {
            None => b" \t\n",
            Some(x) => x,
        };
        let Some(c) = c else {
            // An invalid byte is in IFS when IFS holds that byte.
            let b = v.get(i).copied().unwrap_or(0);
            return (ifs.contains(&b), false, 1);
        };
        let mut k = 0;
        while k < ifs.len() {
            match text::unit_at(mode, ifs, k) {
                Unit::Char(d, m) => {
                    if d == c {
                        let white = matches!(c, 0x20 | 0x09 | 0x0a);
                        return (true, white, n);
                    }
                    k += m.max(1);
                }
                _ => {
                    if ifs.get(k) == v.get(i) && n == 1 {
                        return (true, false, 1);
                    }
                    k += 1;
                }
            }
        }
        (false, false, n)
    }

    /// Split the pieces into fields and hand each, pathname-expanded, to the sink, in order
    /// (`cur` is the field being built, reused).
    pub(super) fn emit(&mut self, p: &Pieces, cur: &mut Field) -> Wr<()> {
        cur.clear();
        let mut after_white = false;
        for (idx, (bytes, kind)) in p.iter().enumerate() {
            if p.breaks.as_slice().contains(&idx) && idx > 0 {
                self.field(cur)?;
                cur.clear();
                cur.started = true;
                after_white = false;
            }
            match kind {
                Kind::Quoted => {
                    cur.add(bytes, false)?;
                    after_white = false;
                }
                Kind::Literal => {
                    cur.add(bytes, true)?;
                    after_white = false;
                }
                Kind::Expanded => {
                    if bytes.is_empty() {
                        continue;
                    }
                    self.ensure_ifs()?;
                    if self.ifs.as_ref().is_some_and(|i| i.is_empty()) {
                        cur.add(bytes, true)?;
                        after_white = false;
                        continue;
                    }
                    // The result's characters, each (in IFS, IFS white space); IFS white space
                    // at the start and the end of the result is dropped: first the extent
                    // without it, then its characters.
                    let (mut first, mut end, mut k) = (None, 0, 0);
                    while k < bytes.len() {
                        // A byte the IFS set decides alone: no character decoding.
                        if let Some(inifs) = self.ifs_byte(bytes, k) {
                            if !(inifs && matches!(bytes.get(k), Some(b' ' | b'\t' | b'\n'))) {
                                first = first.or(Some(k));
                                end = k + 1;
                            }
                            k += 1;
                            continue;
                        }
                        let (inifs, white, n) = self.ifs_class(bytes, k);
                        if !(inifs && white) {
                            first = first.or(Some(k));
                            end = k + n;
                        }
                        k += n;
                    }
                    let mut k = first.unwrap_or(end);
                    while k < end {
                        // A run of bytes the IFS set decides alone and outside it: one piece
                        // (adding them one by one gives the same field).
                        let mut run = k;
                        while run < end && self.ifs_byte(bytes, run) == Some(false) {
                            run += 1;
                        }
                        if run > k {
                            cur.add(bytes.get(k..run).unwrap_or(&[]), true)?;
                            after_white = false;
                            k = run;
                            continue;
                        }
                        let (inifs, white, n) = self.ifs_class(bytes, k);
                        let ch = bytes.get(k..k + n).unwrap_or(&[]);
                        k += n;
                        if !inifs {
                            cur.add(ch, true)?;
                            after_white = false;
                        } else if white {
                            if cur.started {
                                self.field(cur)?;
                                cur.clear();
                                after_white = true;
                            }
                        } else {
                            // Another IFS character ends a field; with only IFS white space
                            // since the last field, it delimits that field (no empty one).
                            if cur.started {
                                self.field(cur)?;
                                cur.clear();
                            } else if !after_white {
                                self.out.push(&[])?;
                            }
                            after_white = false;
                        }
                    }
                }
            }
        }
        if cur.started {
            self.field(cur)?;
        }
        Ok(())
    }

    /// One field: pathname expansion when it has an active pattern character, then the sink.
    pub(super) fn field(&mut self, f: &Field) -> Wr<()> {
        let pattern = f.pattern();
        if f.magic && super::super::glob::is_magic(pattern, true) {
            let mut found = TryVec::new();
            self.sh.glob(pattern, &mut found)?;
            if !found.is_empty() {
                for m in found.iter() {
                    self.out.push(m)?;
                }
                return Ok(());
            }
        }
        self.out.push(f.bytes.as_slice())?;
        Ok(())
    }
}
