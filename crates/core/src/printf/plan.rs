//! Simple-format planner, single-conversion decoders, and [`PlanCache`].

use super::simple::{INT_FIELD, LoneInt};
use super::{Unit, simple_conv};

/// One conversion of a simple format (see [`simple`]), small so that a whole format's fit in
/// a few registers' worth of stack.
#[derive(Clone, Copy, Debug)]
pub(super) struct SimpleConv {
    /// At most four digits; 0 for a `*` width ([`F_STAR`]).
    pub(super) width: u16,
    /// The integer type's width in bits (`int_bits` of the length modifier).
    pub(super) bits: u8,
    /// The conversion letter; `%` for `%%`.
    pub(super) letter: u8,
    /// A floating conversion's precision (`.N`, at most two digits); [`NO_PREC`] for none.
    pub(super) prec: u8,
    /// The flags, packed so the struct stays six bytes: [`F_LEFT`] ...
    pub(super) flags: u8,
}

pub(super) const F_LEFT: u8 = 1;
pub(super) const F_ZERO: u8 = 2;
pub(super) const F_ALT: u8 = 4;
pub(super) const F_PLUS: u8 = 8;
pub(super) const F_SPACE: u8 = 16;
/// Set on `e E f F g G`.
pub(super) const F_FLOAT: u8 = 32;
/// Set on a `*` width: its `int` argument comes before the value.
pub(super) const F_STAR: u8 = 64;

impl SimpleConv {
    pub(super) fn has(self, f: u8) -> bool {
        self.flags & f != 0
    }
}

/// [`SimpleConv::prec`] of a conversion without a precision.
pub(super) const NO_PREC: u8 = u8::MAX;

/// [`SimpleConv::prec`] of a floating conversion with a `*` precision: its `int` comes after
/// the width's (if that is `*` too) and before the value; a negative one counts as none.
pub(super) const PREC_STAR: u8 = u8::MAX - 1;

/// Out-of-line parser for simple conversions with flags, width, precision, or length modifiers
/// (`j` is the offset immediately after `%`).
#[inline(never)]
#[allow(clippy::result_unit_err)]
// TIER(printf::simple_conv): out-of-line parser for simple conversions with flags, width, or prec.
pub(super) fn simple_conv_spec(fmt: &[u8], mut j: usize) -> core::result::Result<(SimpleConv, usize), ()> {
    let mut flags = 0u8;
    loop {
        match fmt.get(j) {
            Some(b'-') => flags |= F_LEFT,
            Some(b'0') => flags |= F_ZERO,
            Some(b'#') => flags |= F_ALT,
            Some(b'+') => flags |= F_PLUS,
            Some(b' ') => flags |= F_SPACE,
            _ => break,
        }
        j += 1;
    }
    let mut width = 0u16;
    let mut digits = 0;
    while let Some(&d) = fmt.get(j).filter(|d| d.is_ascii_digit()) {
        // At most four digits: wider fields (and their INT_MAX rule) take the general path.
        digits += 1;
        if digits > 4 {
            return Err(());
        }
        width = width * 10 + u16::from(d - b'0');
        j += 1;
    }
    // Width then the letter, with no precision or length modifier (`%08x`): no further scan.
    if let Some(&letter @ (b'd' | b'i' | b'u' | b'x' | b'X' | b's' | b'c')) = fmt.get(j)
        && flags & (F_ALT | F_PLUS | F_SPACE) == 0 {
            return Ok((SimpleConv { width, bits: 32, letter, prec: NO_PREC, flags }, j + 1));
        }
    // A `*` width right after the flags (`%*s`, `%-*s`, `%*.*f`): parsed out of line, with no
    // precision or length scan here.
    if digits == 0 && fmt.get(j) == Some(&b'*') {
        return simple_star(fmt, j + 1, flags);
    }
    // A precision (floating conversions only): at most two digits, or `*`.
    let mut prec = NO_PREC;
    if fmt.get(j) == Some(&b'.') {
        j += 1;
        prec = simple_prec(fmt, &mut j)?;
    }
    let (bits, len) = match (fmt.get(j), fmt.get(j + 1)) {
        (Some(b'h'), Some(b'h')) => (8, 2),
        (Some(b'h'), _) => (16, 1),
        (Some(b'l'), Some(b'l')) => (64, 2),
        (Some(b'l' | b'j' | b'z' | b't'), _) => (64, 1),
        _ => (32, 0),
    };
    j += len;
    let plain = prec == NO_PREC && flags & (F_ALT | F_PLUS | F_SPACE) == 0;
    match fmt.get(j) {
        Some(&letter @ (b'd' | b'i' | b'u' | b'x' | b'X')) if plain => Ok((SimpleConv { width, bits, letter, prec, flags }, j + 1)),
        Some(&letter @ (b's' | b'c')) if len == 0 && plain => Ok((SimpleConv { width, bits, letter, prec, flags }, j + 1)),
        Some(&letter @ (b'e' | b'E' | b'f' | b'F' | b'g' | b'G')) if len == 0 => Ok((SimpleConv { width, bits, letter, prec, flags: flags | F_FLOAT }, j + 1)),
        // A `*` width right after the flags: parsed out of line, so the written-width
        // conversions above pay nothing for it.
        Some(b'*') if digits == 0 && len == 0 && prec == NO_PREC => simple_star(fmt, j + 1, flags),
        _ => Err(()),
    }
}

/// The rest of a simple conversion after its flags and a `*` width (`%*s`, ls -l's link count
/// column), `j` being just past the `*`: a length modifier for `d i u x X`, then the letter. Its
/// `int` is read before the value ([`F_STAR`]). No digits, precision or floating conversion
/// (`simple_float` takes the width from the plan): those take the general path.
#[cold]
#[inline(never)]
// TIER(printf::simple_conv_spec): cold parser for `*` width/precision in simple formats.
fn simple_star(fmt: &[u8], mut j: usize, flags: u8) -> core::result::Result<(SimpleConv, usize), ()> {
    let flags = flags | F_STAR;
    // The letter right after the `*` (`%*s` / `%-*s`): skip precision, length, and floating scans.
    if fmt.get(j) != Some(&b'.') && flags & (F_ALT | F_PLUS | F_SPACE) == 0
        && let Some(&letter @ (b's' | b'c' | b'd' | b'i' | b'u' | b'x' | b'X')) = fmt.get(j) {
            return Ok((SimpleConv { width: 0, bits: 32, letter, prec: NO_PREC, flags }, j + 1));
        }
    // A floating conversion (gawk's `"%*.*f"`): a precision of at most two digits or `*`, then
    // the letter; its `int`s and the value are read by `simple_float_star`.
    let mut prec = NO_PREC;
    if fmt.get(j) == Some(&b'.') {
        j += 1;
        prec = simple_prec(fmt, &mut j)?;
    }
    if let Some(&letter @ (b'e' | b'E' | b'f' | b'F' | b'g' | b'G')) = fmt.get(j) {
        return Ok((SimpleConv { width: 0, bits: 0, letter, prec, flags: flags | F_FLOAT }, j + 1));
    }
    if prec != NO_PREC || flags & (F_ALT | F_PLUS | F_SPACE) != 0 {
        return Err(());
    }
    let (bits, len) = match (fmt.get(j), fmt.get(j + 1)) {
        (Some(b'h'), Some(b'h')) => (8, 2),
        (Some(b'h'), _) => (16, 1),
        (Some(b'l'), Some(b'l')) => (64, 2),
        (Some(b'l' | b'j' | b'z' | b't'), _) => (64, 1),
        _ => (32, 0),
    };
    j += len;
    match fmt.get(j) {
        Some(&letter @ (b'd' | b'i' | b'u' | b'x' | b'X')) => Ok((SimpleConv { width: 0, bits, letter, prec: NO_PREC, flags }, j + 1)),
        Some(&letter @ (b's' | b'c')) if len == 0 => Ok((SimpleConv { width: 0, bits, letter, prec: NO_PREC, flags }, j + 1)),
        _ => Err(()),
    }
}

/// The precision of a simple conversion, `j` being just past its `.`: at most two digits
/// (none is 0), or [`PREC_STAR`] for a `*`; `Err(())` for three digits or more.
// TIER(printf::simple_conv_spec): parses <=2-digit or `*` precision for simple conversions.
fn simple_prec(fmt: &[u8], j: &mut usize) -> core::result::Result<u8, ()> {
    if fmt.get(*j) == Some(&b'*') {
        *j += 1;
        return Ok(PREC_STAR);
    }
    let mut p = 0u8;
    let mut n = 0;
    while let Some(&d) = fmt.get(*j).filter(|d| d.is_ascii_digit()) {
        n += 1;
        if n > 2 {
            return Err(());
        }
        p = p * 10 + (d - b'0');
        *j += 1;
    }
    Ok(p)
}

/// The conversions (`%%` included) [`simple_into`] keeps; [`render_simple`] parses any further
/// ones again as it goes.
pub(super) const SIMPLE_MAX: usize = 8;

/// [`SimpleFormat`]'s unused entries (all-zero so [`SimpleFormat::new`] lowers to zero stores).
const NO_CONV: (SimpleConv, u8, u8) = (SimpleConv { width: 0, bits: 0, letter: 0, prec: 0, flags: 0 }, 0, 0);

/// The literal-run byte of a plan entry whose run before the `%` is too long to store: the
/// renderer searches for that `%`.
pub(super) const LIT_SCAN: u8 = u8::MAX;

/// Set in [`SimpleFormat::kinds`] when the format has more conversions than the plan keeps.
pub(super) const F_MORE: u8 = 128;

/// A simple format's first conversions, parsed once by [`simple_into`] for [`render_simple`]:
/// each conversion and its length from the `%` (the offsets are found again by the scan for
/// `%` that copies the literal text anyway). 64 bytes: two vector stores to set up; a larger
/// plan, or one returned by value, costs more than the second parse it saves.
#[derive(Clone, Copy, Debug)]
pub struct SimpleFormat {
    pub(super) convs: [(SimpleConv, u8, u8); SIMPLE_MAX],
    pub(super) n: u8,
    /// [`F_FLOAT`] and [`F_STAR`] of every conversion (kept or not), OR-ed: a floating one makes
    /// [`render_simple`] need the locale's radix and the rounding mode from its `env`; a `*` width
    /// selects the instance that reads widths (so formats without one run the code they did before).
    pub(super) kinds: u8,
}

/// Where the pieces of a [`SimpleFormat::pair_s`] plan lie in the format, and the second string's field.
#[derive(Clone, Copy, Debug)]
pub struct PairS {
    /// Start of the first `%s`, and the start of the text after it.
    pub at0: usize,
    /// The text after the first `%s` starts here.
    pub after0: usize,
    /// Start of the second conversion, and the start of the text after it.
    pub at1: usize,
    /// The text after the second conversion starts here.
    pub after1: usize,
    /// The written width (0 with a `*`).
    width: usize,
    /// Whether the second conversion's width is a `*` (an `int` argument before its string).
    pub star: bool,
    /// Whether the conversion has `-`.
    left: bool,
}

impl PairS {
    /// The second string's field width and whether it is left-justified; `star_arg` is the
    /// `int` argument of a `*` width (ignored without one): a negative one left-justifies its
    /// magnitude, as [`render_simple`] does.
    pub fn field(&self, star_arg: u64) -> (usize, bool) {
        if !self.star {
            return (self.width, self.left);
        }
        let w = star_width(&mut || star_arg);
        (usize::try_from(w.unsigned_abs()).unwrap_or(0), self.left || w < 0)
    }
}

/// A single-conversion simple plan ([`SimpleFormat::is_lone`]) decoded in one check.
#[derive(Clone, Copy, Debug)]
pub enum SingleConv {
    /// Text around one plain `%s`: `(at, after)`.
    Str(usize, usize),
    /// Text around one right-justified integer of at most [`INT_FIELD`] width.
    Int(LoneInt),
    /// Text around one plain `%c`: `(at, after)`.
    Char(usize, usize),
}

impl SimpleFormat {
    /// An empty plan for [`simple_into`].
    pub const fn new() -> SimpleFormat {
        SimpleFormat { convs: [NO_CONV; SIMPLE_MAX], n: 0, kinds: 0 }
    }

    /// Decode a single-conversion plan ([`SimpleFormat::is_lone`]) in one check.
    #[inline(always)]
    pub fn single_conv(&self) -> Option<SingleConv> {
        if self.n != 1 || self.kinds != 0 {
            return None;
        }
        let &(c, len, lit) = self.convs.first()?;
        if lit == LIT_SCAN {
            return None;
        }
        let at = usize::from(lit);
        let after = at + usize::from(len);
        match c.letter {
            b'd' | b'i' | b'u' | b'x' | b'X' if !c.has(F_LEFT) && usize::from(c.width) <= INT_FIELD => {
                Some(SingleConv::Int(LoneInt { at, after, conv: c }))
            }
            b's' if c.width == 0 && c.flags == 0 => Some(SingleConv::Str(at, after)),
            b'c' if c.width == 0 && c.flags == 0 => Some(SingleConv::Char(at, after)),
            _ => None,
        }
    }

    /// For the plan of a format that is literal text around ONE plain `%s` (no width, no flags,
    /// nothing else to convert; tar -tv's `" %s"`): where its `%s` starts and where the text
    /// after it starts. [`render_simple`] would write the text before, the string, the text
    /// after - the caller may write exactly those (D-12.21).
    pub fn lone_s(&self) -> Option<(usize, usize)> {
        if self.n != 1 || self.kinds != 0 {
            return None;
        }
        let &(c, len, lit) = self.convs.first()?;
        (c.letter == b's' && c.width == 0 && c.flags == 0 && lit != LIT_SCAN).then(|| (usize::from(lit), usize::from(lit) + usize::from(len)))
    }

    /// The plan of text around one right-justified integer conversion (`d i u x X`, no `-`, a
    /// width of at most [`INT_FIELD`], no `*`) and nothing else to convert (`%02x`, `%jd`): the
    /// caller may write the text before, [`LoneInt::field`], the text after.
    pub fn lone_int(&self) -> Option<LoneInt> {
        if self.n != 1 || self.kinds != 0 {
            return None;
        }
        let &(c, len, lit) = self.convs.first()?;
        let ok = matches!(c.letter, b'd' | b'i' | b'u' | b'x' | b'X') && !c.has(F_LEFT) && usize::from(c.width) <= INT_FIELD && lit != LIT_SCAN;
        ok.then(|| LoneInt { at: usize::from(lit), after: usize::from(lit) + usize::from(len), conv: c })
    }

    /// For the plan of text around ONE plain `%c` (no width, no flags, nothing else to convert;
    /// gawk's `"*.*%c"`): where its `%c` starts and where the text after it starts. The caller
    /// may write the text before, the argument's low byte, the text after.
    pub fn lone_c(&self) -> Option<(usize, usize)> {
        if self.n != 1 || self.kinds != 0 {
            return None;
        }
        let &(c, len, lit) = self.convs.first()?;
        (c.letter == b'c' && c.width == 0 && c.flags == 0 && lit != LIT_SCAN).then(|| (usize::from(lit), usize::from(lit) + usize::from(len)))
    }

    /// The plan of text around TWO strings: a plain `%s` and then `%s`, `%Ns`, `%-Ns`, `%*s` or `%-*s` (ls -l's
    /// `"%s %*s "`: the mode column and the link count), nothing else to convert. The caller may write
    /// the pieces as [`render_simple`] would.
    pub fn pair_s(&self) -> Option<PairS> {
        // Exactly two kept conversions leaves no room for [`F_MORE`], and two `s` leave none for
        // [`F_FLOAT`]: only a `*` width can be among the kinds.
        if self.n != 2 {
            return None;
        }
        let &(c0, len0, lit0) = self.convs.first()?;
        let &(c1, len1, lit1) = self.convs.get(1)?;
        if c0.letter != b's' || c0.width != 0 || c0.flags != 0 || c1.letter != b's' || c1.flags & !(F_LEFT | F_STAR) != 0 || lit0 == LIT_SCAN || lit1 == LIT_SCAN {
            return None;
        }
        let after0 = usize::from(lit0) + usize::from(len0);
        let at1 = after0 + usize::from(lit1);
        Some(PairS { at0: usize::from(lit0), after0, at1, after1: at1 + usize::from(len1), width: usize::from(c1.width), star: c1.has(F_STAR), left: c1.has(F_LEFT) })
    }

    /// Whether the plan has exactly two conversions (the only plans [`SimpleFormat::pair_s`] accepts).
    pub fn is_pair(&self) -> bool {
        self.n == 2 && self.kinds & !F_STAR == 0
    }

    /// Whether the plan has exactly one conversion and no `*` width or floating one: the only
    /// plans [`SimpleFormat::lone_s`], [`SimpleFormat::lone_int`] and [`SimpleFormat::lone_c`] accept.
    pub fn is_lone(&self) -> bool {
        self.n == 1 && self.kinds == 0
    }

    /// Whether the format has a floating conversion (its `env` must be a full one).
    pub fn has_float(&self) -> bool {
        self.kinds & F_FLOAT != 0
    }

    /// Whether the format has a `*` width (render it with `STAR` true).
    pub fn has_star(&self) -> bool {
        self.kinds & F_STAR != 0
    }
}

impl Default for SimpleFormat {
    fn default() -> SimpleFormat {
        SimpleFormat::new()
    }
}

/// The longest format a [`PlanCache`] keeps (tar's `"%s %s/%s %*s %-*s"` is 18 bytes).
pub(crate) const PLAN_CACHE_FMT: usize = 40;

/// One format a [`PlanCache`] keeps: its bytes, and its plan when it is simple.
#[derive(Clone, Copy, Debug)]
struct CachedPlan {
    /// The format's length; 0 for an unused entry (an empty format is never cached).
    len: u8,
    /// Whether the format is simple (`plan` is then what [`simple_into`] made of it).
    simple: bool,
    text: [u8; PLAN_CACHE_FMT],
    plan: SimpleFormat,
}

const NO_CACHED: CachedPlan = CachedPlan { len: 0, simple: false, text: [0; PLAN_CACHE_FMT], plan: SimpleFormat::new() };

/// What [`PlanCache::fill`] found out about a format.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Planned {
    /// Simple: its plan is in the caller's `plan`.
    Simple,
    /// Not simple: the general parse renders it.
    General,
    /// Not cached (empty or longer than [`PLAN_CACHE_FMT`]): the caller decides as usual.
    Unknown,
}

/// The last two formats a stream printed and what [`simple_into`] made of them
/// (D-12.21): a hit costs a length and byte compare instead of the parse (tar -tv prints two
/// formats per member). Keyed on the format's BYTES, never its address alone: a caller may
/// build formats in a buffer it rewrites. A cache, not state: two caches always compare equal.
#[derive(Clone, Copy, Debug)]
pub struct PlanCache {
    entries: [CachedPlan; 2],
    /// The entry the next miss replaces.
    next: u8,
}

impl PlanCache {
    /// An empty cache.
    pub const fn new() -> PlanCache {
        PlanCache { entries: [NO_CACHED; 2], next: 0 }
    }

    /// Whether `fmt` is simple, its plan (on [`Planned::Simple`]) written into `plan`, which
    /// must be a new one: from the cache, or parsed by [`simple_into`] and kept.
    pub fn fill(&mut self, fmt: &[u8], plan: &mut SimpleFormat) -> Planned {
        let len = fmt.len();
        if len == 0 || len > PLAN_CACHE_FMT {
            return Planned::Unknown;
        }
        // Length first (one compare rejects most other formats), then the bytes.
        for e in &self.entries {
            if usize::from(e.len) == len && e.text.get(..len).is_some_and(|t| same_short(t, fmt)) {
                if e.simple {
                    *plan = e.plan;
                    return Planned::Simple;
                }
                return Planned::General;
            }
        }
        let simple = simple_into(fmt, plan);
        let slot = usize::from(self.next & 1);
        if let Some(e) = self.entries.get_mut(slot) {
            e.len = u8::try_from(len).unwrap_or(0);
            e.simple = simple;
            if let Some(t) = e.text.get_mut(..len) {
                t.copy_from_slice(fmt);
            }
            e.plan = if simple { *plan } else { SimpleFormat::new() };
        }
        self.next ^= 1;
        if simple { Planned::Simple } else { Planned::General }
    }

    /// [`PlanCache::fill`] without the copy: on a hit the kept plan itself is lent
    /// (`Some` exactly on [`Planned::Simple`]); a miss parses and keeps the format as `fill` does.
    #[inline]
    pub fn route(&mut self, fmt: &[u8]) -> (Planned, Option<&SimpleFormat>) {
        let len = fmt.len();
        if len == 0 || len > PLAN_CACHE_FMT {
            return (Planned::Unknown, None);
        }
        let [e0, e1] = &self.entries;
        let hit = if usize::from(e0.len) == len && e0.text.get(..len).is_some_and(|t| same_short(t, fmt)) {
            Some(0usize)
        } else if usize::from(e1.len) == len && e1.text.get(..len).is_some_and(|t| same_short(t, fmt)) {
            Some(1usize)
        } else {
            None
        };
        if let Some(at) = hit {
            let [e0, e1] = &self.entries;
            let e = if at == 0 { e0 } else { e1 };
            return if e.simple { (Planned::Simple, Some(&e.plan)) } else { (Planned::General, None) };
        }
        self.route_miss(fmt)
    }

    /// Cold miss path for [`PlanCache::route`], kept out of line so cache hits pay no
    /// `SimpleFormat` stack setup or planner call frame.
    #[cold]
    #[inline(never)]
    fn route_miss(&mut self, fmt: &[u8]) -> (Planned, Option<&SimpleFormat>) {
        let mut plan = SimpleFormat::new();
        self.fill(fmt, &mut plan);
        // `fill` kept it in the entry it replaced, then moved `next` on.
        let at = usize::from((self.next ^ 1) & 1);
        let [e0, e1] = &self.entries;
        let e = if at == 0 { e0 } else { e1 };
        if e.simple { (Planned::Simple, Some(&e.plan)) } else { (Planned::General, None) }
    }
}

/// Whether `a` and `b` (the same length, 1..=[`PLAN_CACHE_FMT`]) hold the same bytes: words
/// with an overlapping last one, the tail first (formats sharing a prefix differ late), in
/// line rather than through `bcmp` (a call cost about as much as the compare of a short format).
#[inline(always)]
// TIER(printf::PlanCache): inline word-wise equality for <=PLAN_CACHE_FMT cached format strings.
pub(super) fn same_short(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    if n >= 8 {
        let w = |s: &[u8], i: usize| u64::from_ne_bytes(s.get(i..i + 8).and_then(|x| x.try_into().ok()).unwrap_or([0; 8]));
        if w(a, n - 8) != w(b, n - 8) {
            return false;
        }
        let mut i = 0;
        while i + 8 < n {
            if w(a, i) != w(b, i) {
                return false;
            }
            i += 8;
        }
        return true;
    }
    if n >= 4 {
        let w = |s: &[u8], i: usize| u32::from_ne_bytes(s.get(i..i + 4).and_then(|x| x.try_into().ok()).unwrap_or([0; 4]));
        return w(a, n - 4) == w(b, n - 4) && w(a, 0) == w(b, 0);
    }
    if n >= 2 {
        let w = |s: &[u8], i: usize| u16::from_ne_bytes(s.get(i..i + 2).and_then(|x| x.try_into().ok()).unwrap_or([0; 2]));
        return w(a, n - 2) == w(b, n - 2) && w(a, 0) == w(b, 0);
    }
    a.first() == b.first()
}

impl Default for PlanCache {
    fn default() -> PlanCache {
        PlanCache::new()
    }
}

impl PartialEq for PlanCache {
    /// A cache is not state: it never makes two streams' records differ.
    fn eq(&self, _: &PlanCache) -> bool {
        true
    }
}

impl Eq for PlanCache {}

/// [`simple_into`] into a new plan.
// TIER(printf::render): allocates and plans a fast-path SimpleFormat, else None for general parse.
pub fn simple(fmt: &[u8]) -> Option<SimpleFormat> {
    let mut plan = SimpleFormat::new();
    simple_into(fmt, &mut plan).then_some(plan)
}

/// Whether `fmt` is a simple format: literal text and only `%%` and conversions `d i u x X`
/// (with no length modifier or `hh h l ll j z t`), `s` and `c`, with no flags but `-` and `0` and a width of at most four
/// digits or `*` (no precision, no positions), and `e E f F g G` (written width only) of a `double` (also with `# + space` and a
/// precision of at most two digits), each at most 255 bytes long; if so, its first
/// [`SIMPLE_MAX`] conversions are in `plan` (a new one). [`render_simple`] formats exactly
/// these as [`render`] does; the rest goes through the general parse.
/// Inlined where called, so a caller that passes a [`crate::bytes::Bounded`] slice gets the plain
/// search loop alone (D-4.75).
#[inline(always)]
// TIER(printf::render): plans a simple format into caller storage (D-4.75).
pub fn simple_into(fmt: &[u8], plan: &mut SimpleFormat) -> bool {
    simple_into_with(fmt, plan, u8::find_pct)
}

/// [`simple_into`] with a caller-supplied `%` search (`find_pct`), so callers with a faster
/// slice scanner share the same planner without duplicating it.
#[inline(always)]
// TIER(printf::render): simple format planner parameterized by the `%` scanner.
pub fn simple_into_with(fmt: &[u8], plan: &mut SimpleFormat, mut find_pct: impl FnMut(&[u8]) -> Option<usize>) -> bool {
    let mut i = 0;
    while i < fmt.len()
        && let Some(k) = fmt.get(i..).and_then(&mut find_pct)
    {
        let Ok((conv, next)) = simple_conv(fmt, i + k) else { return false };
        // A run of repeated flags can make a conversion longer than its stored length allows.
        let Ok(len) = u8::try_from(next - (i + k)) else { return false };
        // A `*` precision reads an `int` too: the `STAR` instance renders it.
        plan.kinds |= conv.flags & (F_FLOAT | F_STAR) | if conv.prec == PREC_STAR { F_STAR } else { 0 };
        if let Some(slot) = plan.convs.get_mut(usize::from(plan.n)) {
            // The literal run before the `%` (fits in the entry's spare byte): the renderer
            // need not search for the `%` again.
            *slot = (conv, len, u8::try_from(k).ok().filter(|&r| r != LIT_SCAN).unwrap_or(LIT_SCAN));
            plan.n += 1;
        } else {
            plan.kinds |= F_MORE;
        }
        i = next;
    }
    true
}

/// A `*` width of a simple format: the next argument as an `int` (a negative one left-justifies
/// its magnitude, as `count` does on the general path).
fn star_width(next: &mut dyn FnMut() -> u64) -> i32 {
    i32::from_ne_bytes(u32::try_from(next() & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes())
}
