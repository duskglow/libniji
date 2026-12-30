//! Arithmetic expansion (XCU 2.6.4; D-14.5): the POSIX shell
//! arithmetic operators on signed 64-bit `long`, as in ISO C: unary `+ - ~ !`, `* / %`,
//! `+ -`, `<< >>`, `< <= > >=`, `== !=`, `&`, `^`, `|`, `&&`, `||` (short-circuit), `?:`,
//! parentheses; decimal, octal (`0` prefix) and hexadecimal (`0x`) constants; variables by
//! name. `WRDE_SYNTAX` for anything else (`++`, `--`, `**`, `,`, a malformed constant or
//! expression), for division or modulo by zero, a shift count outside 0..63, a left shift
//! that loses bits, and signed overflow (`+ - *`, unary minus, `LONG_MIN / -1`,
//! `LONG_MIN % -1`). Assignment operators are refused (expanding a string must
//! not change the caller's state). A variable that is unset is 0, or `WRDE_BADVAL` with
//! `WRDE_UNDEF`; one whose value is not an integer constant (an optional sign, then a
//! constant) is `WRDE_SYNTAX`. The operands of an operator that short-circuiting skips are
//! parsed but not evaluated (no error from them, no variable read).

use super::WordError;
use crate::error::Result;
use crate::mem::TryVec;

/// An operator's spelling as a number (its bytes, little-endian), so that operators are
/// compared as integers, not as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Code(u32);

/// The code of a spelling of one to three bytes (0 for any other).
const fn code(s: &str) -> Code {
    match s.as_bytes() {
        [a] => Code(u32::from_le_bytes([*a, 0, 0, 0])),
        [a, b] => Code(u32::from_le_bytes([*a, *b, 0, 0])),
        [a, b, c] => Code(u32::from_le_bytes([*a, *b, *c, 0])),
        _ => Code(0),
    }
}

const OR: Code = code("||");
const AND: Code = code("&&");
const BIT_OR: Code = code("|");
const BIT_XOR: Code = code("^");
const BIT_AND: Code = code("&");
const EQ: Code = code("==");
const NE: Code = code("!=");
const LT: Code = code("<");
const LE: Code = code("<=");
const GT: Code = code(">");
const GE: Code = code(">=");
const SHL: Code = code("<<");
const SHR: Code = code(">>");
const ADD: Code = code("+");
const SUB: Code = code("-");
const MUL: Code = code("*");
const DIV: Code = code("/");
const REM: Code = code("%");
const NOT: Code = code("!");
const INVERT: Code = code("~");
const QUESTION: Code = code("?");
const COLON: Code = code(":");
const OPEN: Code = code("(");
const CLOSE: Code = code(")");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Num(i64),
    /// A name: offset and length in the text.
    Name(usize, usize),
    Op(Code),
    End,
}

/// The operator at the start of `rest`, longest spelling first: its code and length, or
/// `WRDE_SYNTAX` for a byte that starts no operator and for the spellings that are refused
/// (the assignment operators, `++`, `--`, `**`, `=` and `,`).
/// A direct match on the first bytes: no search through a table of spellings.
fn operator(rest: &[u8]) -> core::result::Result<(Code, usize), WordError> {
    let at = |k: usize| rest.get(k).copied();
    let (a, b) = (at(0).ok_or(WordError::Syntax)?, at(1));
    let two = |c: Code| Ok((c, 2));
    match (a, b) {
        (b'<', Some(b'<')) | (b'>', Some(b'>')) => {
            if at(2) == Some(b'=') {
                Err(WordError::Syntax)
            } else if a == b'<' {
                two(SHL)
            } else {
                two(SHR)
            }
        }
        (b'<', Some(b'=')) => two(LE),
        (b'>', Some(b'=')) => two(GE),
        (b'=', Some(b'=')) => two(EQ),
        (b'!', Some(b'=')) => two(NE),
        (b'&', Some(b'&')) => two(AND),
        (b'|', Some(b'|')) => two(OR),
        (b'+', Some(b'+' | b'=')) | (b'-', Some(b'-' | b'=')) | (b'*', Some(b'*' | b'=')) => Err(WordError::Syntax),
        (b'/' | b'%' | b'&' | b'^' | b'|', Some(b'=')) => Err(WordError::Syntax),
        (b'+', _) => Ok((ADD, 1)),
        (b'-', _) => Ok((SUB, 1)),
        (b'*', _) => Ok((MUL, 1)),
        (b'/', _) => Ok((DIV, 1)),
        (b'%', _) => Ok((REM, 1)),
        (b'<', _) => Ok((LT, 1)),
        (b'>', _) => Ok((GT, 1)),
        (b'&', _) => Ok((BIT_AND, 1)),
        (b'^', _) => Ok((BIT_XOR, 1)),
        (b'|', _) => Ok((BIT_OR, 1)),
        (b'!', _) => Ok((NOT, 1)),
        (b'~', _) => Ok((INVERT, 1)),
        (b'?', _) => Ok((QUESTION, 1)),
        (b':', _) => Ok((COLON, 1)),
        (b'(', _) => Ok((OPEN, 1)),
        (b')', _) => Ok((CLOSE, 1)),
        _ => Err(WordError::Syntax),
    }
}

/// A variable lookup: the value into the buffer; `false` when unset.
pub type Var<'v> = &'v mut dyn FnMut(&[u8], &mut super::ValBuf) -> Result<bool>;

struct P<'t, 'v> {
    t: &'t [u8],
    i: usize,
    tok: Tok,
    undef: bool,
    var: Var<'v>,
    /// Precedence level of the current token when it is a binary operator (`NO_LEVEL` else),
    /// set by `advance` so the climbing loop does not classify the operator again.
    lvl: u8,
}

const NO_LEVEL: u8 = 255;

/// A constant (`0x..`, `0..`, decimal) in `s`, whole.
fn constant(s: &[u8]) -> Option<i64> {
    let (digits, radix) = match s {
        [b'0', b'x' | b'X', rest @ ..] => (rest, 16),
        [b'0', rest @ ..] if !rest.is_empty() => (rest, 8),
        _ => (s, 10),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for &d in digits {
        let x = char::from(d).to_digit(radix)?;
        v = v.checked_mul(i64::from(radix))?.checked_add(i64::from(x))?;
    }
    Some(v)
}

impl P<'_, '_> {
    /// The next token.
    fn advance(&mut self) -> core::result::Result<(), WordError> {
        while self.t.get(self.i).is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n')) {
            self.i += 1;
        }
        self.lvl = NO_LEVEL;
        let Some(&b) = self.t.get(self.i) else {
            self.tok = Tok::End;
            return Ok(());
        };
        if b.is_ascii_digit() && b != b'0' {
            // A decimal constant (not octal or hexadecimal): digits only, folded as they are read.
            let mut j = self.i;
            let mut v: i64 = 0;
            let mut fits = true;
            while let Some(d) = self.t.get(j).copied().filter(u8::is_ascii_digit) {
                match v.checked_mul(10).and_then(|x| x.checked_add(i64::from(d - b'0'))) {
                    Some(x) => v = x,
                    None => fits = false,
                }
                j += 1;
            }
            if fits && !self.t.get(j).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
                self.i = j;
                self.tok = Tok::Num(v);
                return Ok(());
            }
        }
        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = self.i;
            while self.t.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
                self.i += 1;
            }
            let word = self.t.get(start..self.i).unwrap_or(&[]);
            self.tok = if b.is_ascii_digit() { Tok::Num(constant(word).ok_or(WordError::Syntax)?) } else { Tok::Name(start, self.i - start) };
            return Ok(());
        }
        let (code, len) = operator(self.t.get(self.i..).unwrap_or(&[]))?;
        self.i += len;
        self.tok = Tok::Op(code);
        self.lvl = Self::level(code);
        Ok(())
    }

    fn value_of(&mut self, a: usize, n: usize, eval: bool) -> core::result::Result<i64, WordError> {
        if !eval {
            return Ok(0);
        }
        let name = self.t.get(a..a + n).unwrap_or(&[]);
        let mut v = super::ValBuf::new();
        if !(self.var)(name, &mut v)? {
            return if self.undef { Err(WordError::BadVal) } else { Ok(0) };
        }
        let (neg, digits) = match v.split_first() {
            Some((b'-', d)) => (true, d),
            Some((b'+', d)) => (false, d),
            _ => (false, v.as_slice()),
        };
        let c = constant(digits).ok_or(WordError::Syntax)?;
        if neg { c.checked_neg().ok_or(WordError::Syntax) } else { Ok(c) }
    }

    /// The whole expression's value: a conditional expression (`?:`, right-associative)
    /// over the binary operators by precedence (each level's operators applied left to
    /// right, a tighter one's operands first), unary operators and parentheses. An operator
    /// waits on a stack ([`Wait`]) until the token after its right operand binds no
    /// tighter; only operators, `(`, `?` and `:` take an entry ([`Stack`]: inline for a
    /// usual expression, on the heap beyond), never a call: parentheses and operators nest
    /// as deep as the text allows. `eval` false: the operand is parsed, not evaluated (the
    /// side of `&&`, `||` or `?:` that is not taken).
    fn run(&mut self) -> core::result::Result<i64, WordError> {
        let mut stack = Stack::new();
        let mut eval = true;
        loop {
            // An operand: a constant or a name; the unary operators and `(` before it wait.
            let mut v = loop {
                match self.tok {
                    Tok::Num(x) => {
                        self.advance()?;
                        break x;
                    }
                    Tok::Name(a, n) => {
                        self.advance()?;
                        break self.value_of(a, n, eval)?;
                    }
                    Tok::Op(op @ (ADD | SUB | INVERT | NOT)) => {
                        self.advance()?;
                        stack.push(Wait::Unary { op, eval })?;
                    }
                    Tok::Op(OPEN) => {
                        self.advance()?;
                        stack.push(Wait::Close)?;
                    }
                    _ => return Err(WordError::Syntax),
                }
            };
            // The token after it, until one takes another operand (its `eval`).
            eval = loop {
                let prec = match self.tok {
                    Tok::Op(_) if self.lvl != NO_LEVEL => self.lvl.saturating_add(AT_BINARY),
                    Tok::Op(QUESTION) => AT_QUESTION,
                    Tok::Op(COLON) => AT_COLON,
                    _ => AT_END,
                };
                // Apply what binds at least as tight: a `?:` only at a `:` or the end (it
                // groups to the right).
                while let Some(w) = stack.top() {
                    match w {
                        Wait::Unary { op, eval: e } => {
                            v = match op {
                                ADD => v,
                                SUB if e => v.checked_neg().ok_or(WordError::Syntax)?,
                                SUB => 0,
                                INVERT => !v,
                                _ => i64::from(v == 0),
                            };
                        }
                        Wait::Binary { op, prec: p, lhs, eval: e } if p >= prec => {
                            v = if e { combine(op, lhs, v)? } else { 0 };
                            eval = e;
                        }
                        Wait::Else { eval: e, take, a } if prec <= AT_COLON => {
                            v = if !e { 0 } else if take { a } else { v };
                            eval = e;
                        }
                        _ => break,
                    }
                    stack.pop();
                }
                match (self.tok, stack.top()) {
                    (Tok::Op(op), _) if prec >= AT_BINARY => {
                        self.advance()?;
                        stack.push(Wait::Binary { op, prec, lhs: v, eval })?;
                        // Short-circuit: the right side of `&&`/`||` is evaluated only when needed.
                        break match op {
                            AND => eval && v != 0,
                            OR => eval && v == 0,
                            _ => eval,
                        };
                    }
                    _ if prec == AT_QUESTION => {
                        self.advance()?;
                        stack.push(Wait::Then { eval, c: v != 0 })?;
                        break eval && v != 0;
                    }
                    (_, Some(Wait::Then { eval: e, c })) if prec == AT_COLON => {
                        self.advance()?;
                        stack.pop();
                        stack.push(Wait::Else { eval: e, take: c, a: v })?;
                        break e && !c;
                    }
                    (Tok::Op(CLOSE), Some(Wait::Close)) => {
                        // `( ... )` is an operand: the token after it is looked at next.
                        self.advance()?;
                        stack.pop();
                    }
                    (_, None) if prec == AT_END => return Ok(v),
                    // A `:` without its `?`, an unclosed `(` or `?`, a `)` too many.
                    _ => return Err(WordError::Syntax),
                }
            };
        }
    }

    /// The binary operators by precedence (0 binds loosest), all left-associative: `||`,
    /// `&&`, `|`, `^`, `&`, `== !=`, `< <= > >=`, `<< >>`, `+ -`, `* / %`.
    fn level(op: Code) -> u8 {
        match op {
            OR => 0,
            AND => 1,
            BIT_OR => 2,
            BIT_XOR => 3,
            BIT_AND => 4,
            EQ | NE => 5,
            LT | LE | GT | GE => 6,
            SHL | SHR => 7,
            ADD | SUB => 8,
            MUL | DIV | REM => 9,
            _ => NO_LEVEL,
        }
    }
}

/// How tightly the token after an operand binds in [`P::run`]: the end of the expression
/// (or of a parenthesised one) loosest, then `:`, `?`, and the binary operators by level
/// from `AT_BINARY` up.
const AT_END: u8 = 0;
const AT_COLON: u8 = 1;
const AT_QUESTION: u8 = 2;
const AT_BINARY: u8 = 3;

/// What waits for an operand's value in [`P::run`] (`eval` as there).
#[derive(Clone, Copy, Debug)]
enum Wait {
    /// A unary operator to apply.
    Unary { op: Code, eval: bool },
    /// The `)` of a parenthesised expression.
    Close,
    /// A binary operator (binding `prec`) and its left operand.
    Binary { op: Code, prec: u8, lhs: i64, eval: bool },
    /// A conditional expression's middle operand (`c`: whether the condition is true).
    Then { eval: bool, c: bool },
    /// Its last operand (`take`: the condition was true, the value is the middle one, `a`).
    Else { eval: bool, take: bool, a: i64 },
}

/// How many [`Wait`]s [`Stack`] keeps inline: a usual expression needs no more.
const INLINE: usize = 4;

/// [`P::run`]'s stack: its first [`INLINE`] entries in place (no allocation), the rest on
/// the heap, so an expression nests as deep as its text allows.
struct Stack {
    inline: [Wait; INLINE],
    /// The number of entries: the first [`INLINE`] in `inline`, the rest in `heap`.
    len: usize,
    /// The entries above the inline ones.
    heap: TryVec<Wait>,
}

impl Stack {
    #[inline(always)]
    fn new() -> Stack {
        Stack { inline: [Wait::Close; INLINE], len: 0, heap: TryVec::new() }
    }

    #[inline(always)]
    fn push(&mut self, w: Wait) -> Result<()> {
        match self.inline.get_mut(self.len) {
            Some(slot) => *slot = w,
            None => self.heap.push(w)?,
        }
        self.len = self.len.wrapping_add(1);
        Ok(())
    }

    /// Drop the top entry.
    #[inline(always)]
    fn pop(&mut self) {
        if self.len > INLINE {
            self.heap.pop();
        }
        self.len = self.len.saturating_sub(1);
    }

    #[inline(always)]
    fn top(&self) -> Option<Wait> {
        let n = self.len.checked_sub(1)?;
        match self.inline.get(n) {
            Some(w) => Some(*w),
            None => self.heap.last().copied(),
        }
    }
}

/// `lhs op rhs` for a binary operator, evaluated: `WRDE_SYNTAX` for overflow, division by
/// zero and a bad shift.
fn combine(op: Code, lhs: i64, rhs: i64) -> core::result::Result<i64, WordError> {
    Ok(match op {
        OR => i64::from(lhs != 0 || rhs != 0),
        AND => i64::from(lhs != 0 && rhs != 0),
        BIT_OR => lhs | rhs,
        BIT_XOR => lhs ^ rhs,
        BIT_AND => lhs & rhs,
        EQ => i64::from(lhs == rhs),
        NE => i64::from(lhs != rhs),
        LT => i64::from(lhs < rhs),
        LE => i64::from(lhs <= rhs),
        GT => i64::from(lhs > rhs),
        GE => i64::from(lhs >= rhs),
        SHL | SHR => {
            let n = u32::try_from(rhs).ok().filter(|n| *n < 64).ok_or(WordError::Syntax)?;
            if op == SHR {
                lhs >> n
            } else {
                let r = lhs << n;
                if r >> n != lhs {
                    return Err(WordError::Syntax);
                }
                r
            }
        }
        ADD => lhs.checked_add(rhs).ok_or(WordError::Syntax)?,
        SUB => lhs.checked_sub(rhs).ok_or(WordError::Syntax)?,
        MUL => lhs.checked_mul(rhs).ok_or(WordError::Syntax)?,
        DIV => lhs.checked_div(rhs).ok_or(WordError::Syntax)?,
        REM => lhs.checked_rem(rhs).ok_or(WordError::Syntax)?,
        _ => return Err(WordError::Syntax),
    })
}

/// Evaluate `text` (already expanded). `var` reads a variable (`false`: unset).
pub fn evaluate(text: &[u8], undef: bool, var: Var<'_>) -> core::result::Result<i64, WordError> {
    let mut p = P { t: text, i: 0, tok: Tok::End, undef, var, lvl: NO_LEVEL };
    p.advance()?;
    let v = p.run()?;
    if p.tok != Tok::End {
        return Err(WordError::Syntax);
    }
    Ok(v)
}
