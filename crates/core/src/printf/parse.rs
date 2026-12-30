//! Format string parser for [`super::parse`], [`super::parse_into`], and [`super::parse_from`].

use crate::error::{Errno, Result};
use crate::mem::InlineVec;

use super::{
    Class, Conv, Count, INT_MAX, Len, NL_ARGMAX, Parsed, Piece, Registered, Registry, Unit, builtin_class,
    digit_value, is_conversion, next_pct,
};

/// Parse `fmt` (bytes or wide units). `reg` gives the registered modifiers and conversions
/// (D-12.8): a modifier is matched once, after the precision and before the length; a
/// registered letter takes the arguments its argument function asks for, in order from its
/// position.
pub fn parse<U: Unit>(fmt: &[U], reg: &mut dyn Registry) -> Result<Parsed> {
    let mut p = Parsed::new();
    parse_into(fmt, reg, &mut p)?;
    Ok(p)
}

impl Parsed {
    /// An empty parse, to be filled by [`parse_into`].
    pub fn new() -> Self {
        Self::with_room()
    }

    /// An empty parse that stops where its room ends instead of allocating (see `more`).
    pub fn bounded() -> Self {
        Parsed { bounded: true, ..Self::with_room() }
    }
}

impl<const N: usize> Parsed<N> {
    /// An empty parse with room for `N` pieces and classes inline.
    pub fn with_room() -> Self {
        Parsed { pieces: InlineVec::new(), classes: InlineVec::new(), overflow: false, more: None, positional: false, bounded: false }
    }
}

impl<const N: usize> Default for Parsed<N> {
    fn default() -> Self {
        Self::with_room()
    }
}

/// [`parse`] into `p` (an empty parse), which the caller keeps in place: the parse is kept
/// inline and is not moved.
pub fn parse_into<U: Unit, const N: usize>(fmt: &[U], reg: &mut dyn Registry, p: &mut Parsed<N>) -> Result<()> {
    parse_from(fmt, reg, p, 0)
}

/// [`parse_into`] of the format from index `start` on (a directive's `%` or literal text),
/// its first sequential argument numbered 0: the rest of a format whose bounded parse stopped
/// there ([`Parsed::more`]).
pub fn parse_from<U: Unit, const N: usize>(fmt: &[U], reg: &mut dyn Registry, p: &mut Parsed<N>, start: usize) -> Result<()> {
    let at = |i: usize| fmt.get(i).map_or(0, |&u| u.into());
    let mut next = 0usize; // the next sequential argument
    let mut i = start;
    let mut lit = start;
    let pct = u32::from(b'%');
    // Read a decimal number at `j`: its value and the index after it.
    let number = |mut j: usize| -> (Option<usize>, usize) {
        let mut v: Option<usize> = None;
        while let Some(d) = digit_value(at(j)) {
            v = Some(v.unwrap_or(0).saturating_mul(10).saturating_add(d));
            j += 1;
        }
        (v, j)
    };
    let set_class = |idx: usize, c: Class, classes: &mut InlineVec<Class, N>| -> Result<()> {
        while classes.len() <= idx {
            classes.push(Class::Int)?;
        }
        if let Some(slot) = classes.get_mut(idx) {
            *slot = c;
        }
        Ok(())
    };
    loop {
        i = next_pct(fmt, i);
        if i >= fmt.len() {
            break;
        }
        // A bounded parse stops before a directive that might not fit: a directive adds at
        // most two pieces (the text before it and itself).
        if p.bounded && p.pieces.len() + 2 > N {
            p.more = Some(lit);
            return Ok(());
        }
        if lit < i {
            p.pieces.push(Piece::Text(lit, i))?;
        }
        let start = i;
        i += 1;
        if at(i) == pct {
            p.pieces.push(Piece::Text(i, i + 1))?;
            i += 1;
            lit = i;
            continue;
        }
        let mut c = Conv { span: (start, start), ..Conv::default() };
        // `n$`: the argument's position.
        let mut positional = None;
        if let (Some(n), j) = number(i)
            && at(j) == u32::from(b'$') && n > 0 {
                if n > NL_ARGMAX {
                    return Err(Errno::EINVAL);
                }
                positional = Some(n - 1);
                p.positional = true;
                i = j + 1;
            }
        // Flags.
        loop {
            match u8::try_from(at(i)).unwrap_or(0) {
                b'-' => c.flags.left = true,
                b'+' => c.flags.plus = true,
                b' ' => c.flags.space = true,
                b'#' => c.flags.alt = true,
                b'0' => c.flags.zero = true,
                b'\'' => c.flags.group = true,
                b'I' => c.flags.i18n = true,
                _ => break,
            }
            i += 1;
        }
        // A `*` count: positional (`*m$`) or the next argument.
        let star = |i: &mut usize, next: &mut usize, named: &mut bool| -> Result<Count> {
            if let (Some(m), j) = number(*i)
                && at(j) == u32::from(b'$') && m > 0 {
                    if m > NL_ARGMAX {
                        return Err(Errno::EINVAL);
                    }
                    *i = j + 1;
                    *named = true;
                    return Ok(Count::Arg(m - 1));
                }
            let idx = *next;
            *next += 1;
            Ok(Count::Arg(idx))
        };
        // Width.
        if at(i) == u32::from(b'*') {
            i += 1;
            c.width = star(&mut i, &mut next, &mut p.positional)?;
        } else if let (Some(w), j) = number(i) {
            c.width = Count::Fixed(w);
            p.overflow |= w > INT_MAX;
            i = j;
        }
        // Precision.
        if at(i) == u32::from(b'.') {
            i += 1;
            if at(i) == u32::from(b'*') {
                i += 1;
                c.prec = star(&mut i, &mut next, &mut p.positional)?;
            } else {
                let (v, j) = number(i);
                c.prec = Count::Fixed(v.unwrap_or(0));
                p.overflow |= v.is_some_and(|v| v > INT_MAX);
                i = j;
            }
        }
        // A registered modifier: the longest match.
        if let Some((n, bit)) = reg.modifier(&|k| at(i + k)) {
            i += n;
            c.user = bit;
        }
        // Length.
        let ch = |k: usize| u8::try_from(at(k)).unwrap_or(0);
        c.len = match ch(i) {
            b'h' if ch(i + 1) == b'h' => {
                i += 2;
                Len::Char
            }
            b'h' => {
                i += 1;
                Len::Short
            }
            b'l' if ch(i + 1) == b'l' => {
                i += 2;
                Len::LongLong
            }
            b'l' => {
                i += 1;
                Len::Long
            }
            b'L' | b'q' => {
                i += 1;
                Len::LongDouble
            }
            b'j' => {
                i += 1;
                Len::Max
            }
            b'z' | b'Z' => {
                i += 1;
                Len::Size
            }
            b't' => {
                i += 1;
                Len::Ptrdiff
            }
            b'w' => {
                let fast = ch(i + 1) == b'f';
                let from = if fast { i + 2 } else { i + 1 };
                match number(from) {
                    (Some(n), j) => {
                        i = j;
                        let n = u16::try_from(n).unwrap_or(0);
                        if fast { Len::Fast(n) } else { Len::Bits(n) }
                    }
                    _ => Len::None,
                }
            }
            _ => Len::None,
        };
        c.letter = at(i);
        if i >= fmt.len() {
            p.pieces.push(Piece::Truncated)?;
            lit = fmt.len();
            break;
        }
        // `%` after flags, width or precision prints `%` (the reference library ignores them).
        if c.letter == pct {
            p.pieces.push(Piece::Text(i, i + 1))?;
            i += 1;
            lit = i;
            continue;
        }
        let builtin = is_conversion(c.letter);
        let first = positional.unwrap_or(next);
        // A bounded parse (only without registered conversions: one argument at most) stops
        // at a directive whose argument positions lie past its room.
        let last = [c.width, c.prec].iter().fold(first + 1, |m, count| if let Count::Arg(a) = *count { m.max(a + 1) } else { m });
        if p.bounded && last > N {
            p.more = Some(start);
            return Ok(());
        }
        let registered = reg.conversion(&c, first)?;
        if !builtin && matches!(registered, Registered::No) {
            // Not a conversion: the text from `%` on is output as it is.
            let end = (i + 1).min(fmt.len());
            p.pieces.push(Piece::Bad(start, end))?;
            i = end;
            lit = i;
            continue;
        }
        i += 1;
        c.span = (start, i);
        c.custom = !matches!(registered, Registered::No);
        // The built-in rules: one argument, none for `%m` or a letter only a handler knows.
        let own = [builtin_class(c.letter, c.len)];
        let args: &[Class] = match &registered {
            Registered::Args(v) => v.as_slice(),
            _ if builtin && c.letter != u32::from(b'm') => &own,
            _ => &[],
        };
        c.arg = first;
        c.nargs = args.len();
        if positional.is_none() {
            next += c.nargs;
        }
        for (k, class) in args.iter().enumerate() {
            set_class(first + k, *class, &mut p.classes)?;
        }
        for count in [c.width, c.prec] {
            if let Count::Arg(a) = count
                && p.classes.len() <= a {
                    set_class(a, Class::Int, &mut p.classes)?;
                }
        }
        p.pieces.push(Piece::Conv(c))?;
        lit = i;
    }
    if lit < fmt.len() {
        if p.bounded && p.pieces.len() >= N {
            p.more = Some(lit);
            return Ok(());
        }
        p.pieces.push(Piece::Text(lit, fmt.len()))?;
    }
    Ok(())
}
