//! Shell word expansion (spec §14.10; XCU 2.2 and 2.6; D-14.5): tilde, parameter, command and
//! arithmetic expansion, field splitting, pathname
//! expansion and quote removal, in process; only command substitution runs `/bin/sh` (the
//! [`Shell`] the caller supplies does).
//!
//! # Two passes
//!
//! 1. **Parse** the whole text into words before anything is expanded. Every syntactic error is
//!    found here, left to right: an unquoted `| & ; < > ( ) { }` or newline is
//!    `WRDE_BADCHAR`; an unterminated quote, `$(`, `$((`, `${` or backquote, a trailing
//!    backslash, or a parameter form POSIX does not define is `WRDE_SYNTAX`; and with
//!    `WRDE_NOCMD` any command substitution, wherever it is (inside `${...}`, inside `$((...))`,
//!    a backquote inside `${...}`, `$()`), is `WRDE_CMDSUB` (detection is
//!    syntactic and fails closed).
//! 2. **Expand** word by word, left to right, giving each finished field to the [`Words`]
//!    sink: `WRDE_BADVAL` (an unset variable with `WRDE_UNDEF`, or `${X:?}`), arithmetic errors
//!    (`WRDE_SYNTAX`, or `WRDE_BADVAL` for an unset variable with `WRDE_UNDEF`), and
//!    `WRDE_NOSPACE` when memory or the sink fails (the fields given so far are the partial
//!    result POSIX describes).
//!
//! # Expansion rules
//!
//! * Quotes protect from field splitting and pathname expansion; the results of unquoted
//!   expansions (parameters, command output, arithmetic) are split on `IFS` and, with the word's
//!   own unquoted text, expanded as pathnames (sorted; a pattern without a match stays as
//!   written). Inside an unquoted `${X:-word}`, the quoted parts of `word` stay protected
//!   (XCU 2.6.2).
//! * Field splitting (XCU 2.6.5): `IFS` unset means space, tab, newline; `IFS` white space at
//!   the start or end of an expansion's result is dropped, inside it a run of IFS white space
//!   (with at most one other IFS character) ends a field; each other IFS character ends a field,
//!   so two of them in a row delimit an empty one. A word whose expansion is empty and has no
//!   quoted part produces no field.
//! * Tilde (XCU 2.6.1): an unquoted `~` at the start of a word (or right after the first `=` of
//!   an assignment-like word), with the plain characters up to `/` or `:`: `~` is `$HOME` (the
//!   passwd entry when `HOME` is unset), `~user` the user's home; an unknown user leaves the
//!   text unchanged. The result is not split or expanded further.
//! * Parameters: `$name`, `${name}`, the POSIX forms `- = ? +` with and without `:`, `#`,
//!   `% %% # ##` (patterns as `fnmatch`), `${#name}`. `$0`-`$9`, `${n}`, `$#`, `$@`, `$*` are
//!   the program's arguments, `$$` the process ID (POSIX leaves them unspecified for `wordexp`;
//!   as glibc). `$?`, `$-`, `$!` stay literal text. `${X:=w}` sets `X` in the caller's
//!   environment (as glibc). `${X:?w}` writes `X: w` to standard error and
//!   fails with `WRDE_BADVAL` (an error, never an empty success).
//! * Arithmetic: the POSIX operator set on signed 64-bit integers, see [`arith`].
//!   `$[...]` is accepted as an old form of `$((...))`.

#![allow(clippy::arithmetic_side_effects)] // offsets are bounded by the lengths of the texts; arithmetic on values uses checked operations

use crate::error::{Errno, Result};
use crate::locale::Locale;
use crate::mem::{InlineVec, LazyInlineVec, TryVec};

use super::fnmatch::Pattern;
use super::regex::text::{self, Mode, Unit};

/// `WRDE_DOOFFS`.
pub const DOOFFS: i32 = 1;
/// `WRDE_APPEND`.
pub const APPEND: i32 = 1 << 1;
/// `WRDE_NOCMD`.
pub const NOCMD: i32 = 1 << 2;
/// `WRDE_REUSE`.
pub const REUSE: i32 = 1 << 3;
/// `WRDE_SHOWERR`.
pub const SHOWERR: i32 = 1 << 4;
/// `WRDE_UNDEF`.
pub const UNDEF: i32 = 1 << 5;

/// A failure, as the `WRDE_*` return values name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordError {
    /// `WRDE_NOSPACE` (1).
    NoSpace,
    /// `WRDE_BADCHAR` (2).
    BadChar,
    /// `WRDE_BADVAL` (3).
    BadVal,
    /// `WRDE_CMDSUB` (4).
    CmdSub,
    /// `WRDE_SYNTAX` (5).
    Syntax,
}

impl WordError {
    /// The return value.
    pub fn code(self) -> i32 {
        match self {
            WordError::NoSpace => 1,
            WordError::BadChar => 2,
            WordError::BadVal => 3,
            WordError::CmdSub => 4,
            WordError::Syntax => 5,
        }
    }
}

impl From<Errno> for WordError {
    fn from(_: Errno) -> WordError {
        WordError::NoSpace
    }
}

type Wr<T> = core::result::Result<T, WordError>;

/// A parameter's value or a home directory, as the shell gives it: inline for a usual one (no
/// allocation).
pub type ValBuf = InlineVec<u8, 192>;

/// What word expansion needs from the process.
pub trait Shell {
    /// The value of variable `name` into `out` (cleared first); `false` when it is unset.
    fn var(&mut self, name: &[u8], out: &mut ValBuf) -> Result<bool>;
    /// Assign a shell environment binding during `${param:=word}` expansion.
    fn set_var(&mut self, name: &[u8], value: &[u8]) -> Result<()>;
    /// The number of positional parameters (`$#`).
    fn arg_count(&mut self) -> usize;
    /// Positional parameter `i` (0: the program name) into `out`; `false` when there is none.
    fn arg(&mut self, i: usize, out: &mut ValBuf) -> Result<bool>;
    /// The process ID (`$$`).
    fn pid(&mut self) -> i32;
    /// The home directory of `user` into `out` (`None`: `$HOME`, even empty, or the caller's
    /// passwd entry when `HOME` is unset); `false` when unknown.
    fn home(&mut self, user: Option<&[u8]>, out: &mut ValBuf) -> Result<bool>;
    /// Run `command` with `/bin/sh -c` and capture its standard output into `out`; its
    /// standard error goes to `/dev/null` unless `show_err`.
    fn run(&mut self, command: &[u8], show_err: bool, out: &mut TryVec<u8>) -> Result<()>;
    /// Write `text` to standard error.
    fn stderr(&mut self, text: &[u8]);
    /// The paths matching `pattern` (backslash escapes active), sorted, into `out`; none when
    /// nothing matches.
    fn glob(&mut self, pattern: &[u8], out: &mut TryVec<TryVec<u8>>) -> Result<()>;
}

/// Where the fields go.
pub trait Words {
    /// One more field.
    fn push(&mut self, word: &[u8]) -> Result<()>;
}

// ------------------------------------------------------------------------------ the parse

/// A range of the parsed text: `start..end`.
type Span = (usize, usize);

#[derive(Clone, Copy, Debug)]
enum Name {
    /// A variable: its name's range in the input.
    Var(Span),
    Positional(usize),
    At,
    Star,
    Count,
    Pid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Default,
    Assign,
    Error,
    Alt,
    SuffixShort,
    SuffixLong,
    PrefixShort,
    PrefixLong,
}

/// A nested word: its segments' range in the parser's arena.
type Range = (usize, usize);

#[derive(Clone, Copy, Debug)]
enum Form {
    Plain,
    Length,
    Op { op: Op, colon: bool, word: Range },
}

/// Full specification for a non-plain or special parameter expansion (`${x:-word}`, `$#`, `$@`,
/// etc.), stored out-of-line in `Parser::params` so `Seg` stays 24 bytes.
#[derive(Clone, Copy, Debug)]
struct ParamSpec {
    name: Name,
    form: Form,
    quoted: bool,
}

impl Default for ParamSpec {
    fn default() -> ParamSpec {
        ParamSpec { name: Name::Count, form: Form::Plain, quoted: false }
    }
}

/// Plain data (`Copy`): nested words are ranges of the arena, a command's text a range of the
/// input or of the parser's text, so that a call's segments live in inline buffers.
#[derive(Clone, Copy, Debug)]
enum Seg {
    /// Text of the word itself: a range of the input (`input`; text as it stands there, not
    /// copied) or of the parser's text buffer; `quoted` when it came from quotes or a backslash.
    Text { at: Span, quoted: bool, input: bool },
    /// A tilde prefix (the user name's range in the input, empty for `~`).
    Tilde(Span),
    /// Plain variable expansion (`$NAME` or `${NAME}`); `quoted` inside double quotes.
    ParamVar { name: Span, quoted: bool },
    /// Non-plain or special parameter expansion: index into `Parser::params`.
    ParamSpec(usize),
    /// A command substitution (the command text).
    Cmd { at: Span, input: bool, quoted: bool },
    /// An arithmetic expansion (its text, expanded as inside double quotes).
    Arith { expr: Range, quoted: bool },
}

impl Default for Seg {
    fn default() -> Seg {
        Seg::Text { at: (0, 0), quoted: false, input: false }
    }
}

/// A word list under construction: inline for a usual text.
type Segs = InlineVec<Seg, 8>;

/// A context the parser is inside (one per open `"..."`, `${name<op>word}` or arithmetic
/// expansion), on [`Parser::frames`]: nesting is a stack on the heap, not recursion, so it is
/// bounded by the text's length (the caller's memory), never by the thread stack.
#[derive(Clone, Copy, Debug, Default)]
enum Frame {
    /// Inside double quotes: the segments go to the enclosing context's list.
    #[default]
    DQuote,
    /// The word of `${name<op>word}` (`quoted`: the expansion is inside double quotes): its
    /// segments are `nest[first..]`; `depth` counts unmatched `{`; `at_start`: nothing of the word
    /// has been read yet (a tilde prefix may start it).
    Brace { name: Name, op: Op, colon: bool, quoted: bool, depth: usize, at_start: bool, first: usize },
    /// The text of `$((...))` (`$[...]`: `square`): its segments are `nest[first..]`; `depth`
    /// counts unmatched opening brackets; `quoted`: the expansion is inside double quotes.
    Arith { square: bool, quoted: bool, depth: usize, first: usize },
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    nocmd: bool,
    /// The contexts open inside the current word, innermost last. This stack, `nest`, `text`,
    /// `arena` and `params` are made on first use so common inputs avoid initializing them.
    frames: LazyInlineVec<Frame, 2>,
    /// The segments of the open `${...}` words and arithmetic texts, each frame's from its
    /// `first`: moved to `arena` when the frame closes.
    nest: LazyInlineVec<Seg, 4>,
    /// Synthesized text buffer (escapes, backquotes, brace words): lazy so inputs referencing
    /// slices of `s` directly never initialize it.
    text: LazyInlineVec<u8, 128>,
    /// Index in `segs` where the current word started, preventing cross-word segment merges.
    word_seg_start: usize,
    /// Where each word's segments end in the list [`Parser::words`] returns.
    ends: InlineVec<usize, 8>,
    /// The segments of nested words (`${x:-word}`, `$((expr))`), each stored when complete.
    arena: LazyInlineVec<Seg, 4>,
    /// Out-of-line specs for non-plain or special parameter expansions.
    params: LazyInlineVec<ParamSpec, 4>,
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Append `b` to the text of `segs`: to its last segment when that is text quoted alike and
/// belongs to the current word/context (`segs.len() > first`), else as a new segment.
fn push_text<const N: usize>(segs: &mut InlineVec<Seg, N>, first: usize, text: &mut LazyInlineVec<u8, 128>, b: &[u8], quoted: bool) -> Wr<()> {
    if segs.len() > first
        && let Some(Seg::Text { at, quoted: q, input: false }) = segs.as_mut_slice().last_mut()
        && *q == quoted {
            let tv = text.force();
            if at.1 != tv.len() {
                let start = tv.len();
                for k in at.0..at.1 {
                    let c = tv.as_slice().get(k).copied().unwrap_or(0);
                    tv.push(c)?;
                }
                *at = (start, tv.len());
            }
            tv.extend_from_slice(b)?;
            at.1 = tv.len();
            return Ok(());
        }
    let tv = text.force();
    let start = tv.len();
    tv.extend_from_slice(b)?;
    segs.push(Seg::Text { at: (start, tv.len()), quoted, input: false })?;
    Ok(())
}

/// Append the input's bytes `at` to the text of `segs` without copying them: to its last
/// segment when that is a range of the input quoted alike that ends where `at` starts (never
/// before `first`, of an earlier word or enclosing context), else as a new segment.
fn push_input<const N: usize>(segs: &mut InlineVec<Seg, N>, first: usize, at: Span, quoted: bool) -> Wr<()> {
    if segs.len() > first
        && let Some(Seg::Text { at: last, quoted: q, input: true }) = segs.as_mut_slice().last_mut()
        && *q == quoted && last.1 == at.0 {
            last.1 = at.1;
            return Ok(());
        }
    segs.push(Seg::Text { at, quoted, input: true })?;
    Ok(())
}

/// Whether `b` ends a run of plain bytes in an unquoted word (it may need handling of its own).
fn ends_plain_run(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'|' | b'&' | b';' | b'<' | b'>' | b'(' | b')' | b'{' | b'}' | b'\\' | b'\'' | b'"' | b'$' | b'`' | b'~' | b'=')
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn peek_at(&self, k: usize) -> Option<u8> {
        self.s.get(self.i + k).copied()
    }

    /// Where the current context's segments start in `nest`: the innermost open `${...}` word
    /// or arithmetic text (double quotes write to their enclosing context's list); `None` when
    /// the context is the word itself (its segments go to the word list).
    #[inline]
    fn nest_first(&self) -> Option<usize> {
        let f = self.frames.as_slice();
        let top = match f.last() {
            Some(Frame::DQuote) => f.len().checked_sub(2).and_then(|k| f.get(k)),
            t => t,
        };
        match top {
            Some(Frame::Brace { first, .. } | Frame::Arith { first, .. }) => Some(*first),
            _ => None,
        }
    }

    /// Build a parameter segment, keeping plain `$VAR`/`${VAR}` inline in `Seg`.
    fn make_param(&mut self, name: Name, form: Form, quoted: bool) -> Wr<Seg> {
        if let (Name::Var(span), Form::Plain) = (name, form) {
            return Ok(Seg::ParamVar { name: span, quoted });
        }
        let idx = self.params.len();
        self.params.push(ParamSpec { name, form, quoted })?;
        Ok(Seg::ParamSpec(idx))
    }

    /// [`push_text`] to the current context's list.
    fn put_text(&mut self, segs: &mut Segs, b: &[u8], quoted: bool) -> Wr<()> {
        match self.nest_first() {
            Some(first) => push_text(self.nest.force(), first, &mut self.text, b, quoted),
            None => push_text(segs, self.word_seg_start, &mut self.text, b, quoted),
        }
    }

    /// [`push_input`] to the current context's list.
    fn put_input(&mut self, segs: &mut Segs, at: Span, quoted: bool) -> Wr<()> {
        match self.nest_first() {
            Some(first) => push_input(self.nest.force(), first, at, quoted),
            None => push_input(segs, self.word_seg_start, at, quoted),
        }
    }

    /// A segment onto the current context's list.
    fn put(&mut self, segs: &mut Segs, s: Seg) -> Wr<()> {
        match self.nest_first() {
            Some(_) => self.nest.push(s)?,
            None => segs.push(s)?,
        }
        Ok(())
    }

    /// The innermost frame's bracket count set to `d`.
    fn set_depth(&mut self, d: usize) {
        if let Some(Frame::Brace { depth, .. } | Frame::Arith { depth, .. }) = self.frames.as_mut_slice().last_mut() {
            *depth = d;
        }
    }

    /// Parse until every open context is closed, one step of the innermost at a time: a context
    /// opened inside another is a frame pushed, not a call, so nesting costs no thread stack.
    ///
    /// Out of line: only a word with an open context gets here, and inlined into
    /// [`Parser::word`] the frame machine's registers cost the plain word's loop spills.
    #[inline(never)]
    fn nested(&mut self, segs: &mut Segs) -> Wr<()> {
        loop {
            match self.frames.as_slice().last().copied() {
                None => return Ok(()),
                Some(Frame::DQuote) => self.dquote_step(segs)?,
                Some(Frame::Brace { quoted, depth, at_start, .. }) => self.brace_step(segs, quoted, depth, at_start)?,
                Some(Frame::Arith { square, depth, .. }) => self.arith_step(segs, square, depth)?,
            }
        }
    }

    /// Close the innermost `${...}` word or arithmetic text (its closing bytes read): its
    /// segments into the arena, and the expansion they make onto the enclosing context's list.
    fn close(&mut self, segs: &mut Segs) -> Wr<()> {
        let frame = self.frames.pop();
        let first = match frame {
            Some(Frame::Brace { first, .. } | Frame::Arith { first, .. }) => first,
            _ => return Err(WordError::Syntax),
        };
        let start = self.arena.len();
        self.arena.extend_from_slice(self.nest.as_slice().get(first..).unwrap_or(&[]))?;
        let r = (start, self.arena.len());
        self.nest.truncate(first);
        let seg = match frame {
            Some(Frame::Brace { name, op, colon, quoted, .. }) => self.make_param(name, Form::Op { op, colon, word: r }, quoted)?,
            Some(Frame::Arith { quoted, .. }) => Seg::Arith { expr: r, quoted },
            _ => return Err(WordError::Syntax),
        };
        self.put(segs, seg)
    }

    /// The words of the whole text: their segments in one list (one allocation for all the
    /// words, not one per word); where each word's segments end in it goes to `ends`.
    fn words(&mut self, segs: &mut Segs) -> Wr<()> {
        loop {
            while matches!(self.peek(), Some(b' ' | b'\t')) {
                self.i += 1;
            }
            if self.peek().is_none() {
                return Ok(());
            }
            self.word_seg_start = segs.len();
            self.word(segs)?;
            self.ends.push(segs.len())?;
        }
    }

    /// A tilde prefix at the current `~`: the user name and the offset after it, when the
    /// characters up to `/`, `:`, a blank or the end are plain.
    fn tilde_prefix(&self) -> Option<(usize, usize)> {
        let start = self.i + 1;
        let mut k = start;
        loop {
            match self.s.get(k).copied() {
                None | Some(b'/' | b':' | b' ' | b'\t') => return Some((start, k)),
                Some(b'\\' | b'\'' | b'"' | b'$' | b'`' | b'\n' | b'|' | b'&' | b';' | b'<' | b'>' | b'(' | b')' | b'{' | b'}') => return None,
                Some(_) => k += 1,
            }
        }
    }

    /// One unquoted word, up to a blank or the end: its segments appended to `segs`.
    fn word(&mut self, segs: &mut Segs) -> Wr<()> {
        let word_start = self.i;
        // Whether a `~` here may start a tilde prefix (the word's start, or after the first `=`
        // of an assignment-like word).
        let mut tilde_ok = true;
        let mut assignment_seen = false;
        loop {
            let Some(b) = self.peek() else { return Ok(()) };
            let tilde_here = tilde_ok;
            tilde_ok = false;
            match b {
                b' ' | b'\t' => return Ok(()),
                b'\n' | b'|' | b'&' | b';' | b'<' | b'>' | b'(' | b')' | b'{' | b'}' => return Err(WordError::BadChar),
                b'\\' => {
                    let Some(n) = self.peek_at(1) else { return Err(WordError::Syntax) };
                    self.i += 2;
                    if n != b'\n' {
                        push_text(segs, self.word_seg_start, &mut self.text, &[n], true)?;
                    }
                }
                b'\'' => {
                    let start = self.i + 1;
                    let Some(len) = self.s.get(start..).and_then(|r| r.iter().position(|&c| c == b'\'')) else { return Err(WordError::Syntax) };
                    push_input(segs, self.word_seg_start, (start, start + len), true)?;
                    self.i = start + len + 1;
                }
                b'"' => {
                    self.i += 1;
                    // A quoted piece even when empty.
                    push_input(segs, self.word_seg_start, (self.i, self.i), true)?;
                    self.dquote_word(segs)?;
                }
                b'$' => {
                    self.dollar(segs, false)?;
                    if !self.frames.is_empty() {
                        self.nested(segs)?;
                    }
                }
                b'`' => self.backquote(segs, false)?,
                b'~' if tilde_here => match self.tilde_prefix() {
                    Some((a, z)) => {
                        segs.push(Seg::Tilde((a, z)))?;
                        self.i = z;
                    }
                    None => {
                        push_input(segs, self.word_seg_start, (self.i, self.i + 1), false)?;
                        self.i += 1;
                    }
                },
                b'=' if !assignment_seen => {
                    assignment_seen = true;
                    let name = self.s.get(word_start..self.i).unwrap_or(&[]);
                    tilde_ok = name.first().is_some_and(|&c| is_name_start(c)) && name.iter().all(|&c| is_name(c));
                    push_input(segs, self.word_seg_start, (self.i, self.i + 1), false)?;
                    self.i += 1;
                }
                _ => {
                    // This byte and the plain bytes after it, as one piece of text.
                    let start = self.i;
                    let run = self.s.get(start + 1..).and_then(|r| r.iter().position(|&c| ends_plain_run(c))).map_or(self.s.len(), |k| start + 1 + k);
                    push_input(segs, self.word_seg_start, (start, run), false)?;
                    self.i = run;
                }
            }
        }
    }

    /// Where the run of plain bytes inside double quotes that starts at `start` ends.
    fn dquote_run(&self, start: usize) -> usize {
        self.s.get(start + 1..).and_then(|r| r.iter().position(|&c| matches!(c, b'"' | b'\\' | b'$' | b'`'))).map_or(self.s.len(), |k| start + 1 + k)
    }

    /// Double quotes in the word's own context (no frame open; the opening `"` read), up to
    /// and including the closing `"`: the usual case, read here without a frame. Their
    /// segments go to the word's list, as from a [`Frame::DQuote`] with nothing under it. An
    /// expansion that opens a context (`${name<op>word}`, `$((...))`) gets the double quotes'
    /// frame under it, and [`Parser::nested`] reads the rest.
    ///
    /// Out of line, as [`Parser::nested`]: the plain word's loop keeps its registers.
    #[inline(never)]
    fn dquote_word(&mut self, segs: &mut Segs) -> Wr<()> {
        loop {
            let Some(b) = self.peek() else { return Err(WordError::Syntax) };
            match b {
                b'"' => {
                    self.i += 1;
                    return Ok(());
                }
                b'$' => {
                    self.dollar(segs, true)?;
                    if let Some(opened) = self.frames.pop() {
                        self.frames.push(Frame::DQuote)?;
                        self.frames.push(opened)?;
                        return self.nested(segs);
                    }
                }
                b'\\' | b'`' => self.dquote_step(segs)?,
                _ => {
                    let start = self.i;
                    let run = self.dquote_run(start);
                    push_input(segs, self.word_seg_start, (start, run), true)?;
                    self.i = run;
                }
            }
        }
    }

    /// One step inside double quotes (the innermost frame): a run of text, an escape, an
    /// expansion, or the closing `"` (the frame ends).
    fn dquote_step(&mut self, segs: &mut Segs) -> Wr<()> {
        let Some(b) = self.peek() else { return Err(WordError::Syntax) };
        match b {
            b'"' => {
                self.i += 1;
                self.frames.pop();
            }
            b'\\' => {
                let Some(n) = self.peek_at(1) else { return Err(WordError::Syntax) };
                match n {
                    b'\n' => self.i += 2,
                    b'$' | b'`' | b'"' | b'\\' => {
                        self.put_text(segs, &[n], true)?;
                        self.i += 2;
                    }
                    _ => {
                        // The backslash stays, as it stands in the input.
                        self.put_input(segs, (self.i, self.i + 1), true)?;
                        self.i += 1;
                    }
                }
            }
            b'$' => self.dollar(segs, true)?,
            b'`' => self.backquote(segs, true)?,
            _ => {
                // This byte and the plain bytes after it, as one piece of text.
                let start = self.i;
                let run = self.dquote_run(start);
                self.put_input(segs, (start, run), true)?;
                self.i = run;
            }
        }
        Ok(())
    }

    /// A backquoted command substitution at the current `` ` ``.
    fn backquote(&mut self, segs: &mut Segs, quoted: bool) -> Wr<()> {
        let start = self.text.len();
        let mut k = self.i + 1;
        loop {
            match self.s.get(k).copied() {
                None => return Err(WordError::Syntax),
                Some(b'`') => break,
                Some(b'\\') => {
                    let Some(n) = self.s.get(k + 1).copied() else { return Err(WordError::Syntax) };
                    if n == b'$' || n == b'`' || n == b'\\' || (quoted && n == b'"') {
                        self.text.push(n)?;
                    } else {
                        self.text.push(b'\\')?;
                        self.text.push(n)?;
                    }
                    k += 2;
                }
                Some(c) => {
                    self.text.push(c)?;
                    k += 1;
                }
            }
        }
        self.i = k + 1;
        if self.nocmd {
            return Err(WordError::CmdSub);
        }
        let at = (start, self.text.len());
        self.put(segs, Seg::Cmd { at, input: false, quoted })
    }

    /// The end of a `$(...)` whose text starts at `from`: the offset of its `)`.
    fn command_end(&self, from: usize) -> Wr<usize> {
        let mut depth = 1usize;
        let mut k = from;
        loop {
            match self.s.get(k).copied() {
                None => return Err(WordError::Syntax),
                Some(b'\\') => k += 2,
                Some(b'\'') => {
                    let Some(len) = self.s.get(k + 1..).and_then(|r| r.iter().position(|&c| c == b'\'')) else { return Err(WordError::Syntax) };
                    k += len + 2;
                }
                Some(b'"') => {
                    k += 1;
                    loop {
                        match self.s.get(k).copied() {
                            None => return Err(WordError::Syntax),
                            Some(b'\\') => k += 2,
                            Some(b'"') => break,
                            Some(_) => k += 1,
                        }
                    }
                    k += 1;
                }
                Some(b'`') => {
                    k += 1;
                    loop {
                        match self.s.get(k).copied() {
                            None => return Err(WordError::Syntax),
                            Some(b'\\') => k += 2,
                            Some(b'`') => break,
                            Some(_) => k += 1,
                        }
                    }
                    k += 1;
                }
                Some(b'(') => {
                    depth += 1;
                    k += 1;
                }
                Some(b')') => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(k);
                    }
                    k += 1;
                }
                Some(_) => k += 1,
            }
        }
    }

    /// An arithmetic expansion whose text starts at the current offset and ends at `close` (`))`
    /// for `$((`, `]` for `$[`), parsed as inside double quotes; `quoted`: the expansion is.
    /// Plain text is read here whole; anything else opens a frame ([`Self::arith_step`]).
    fn arith_open(&mut self, segs: &mut Segs, square: bool, quoted: bool) -> Wr<()> {
        if let Some(expr) = self.arith_plain(square)? {
            return self.put(segs, Seg::Arith { expr, quoted });
        }
        let first = self.nest.len();
        self.frames.push(Frame::Arith { square, quoted, depth: 0, first })?;
        Ok(())
    }

    /// The text of an arithmetic expansion when it is plain (no `\`, `$` or backquote) and
    /// well-formed: read whole, into the arena as one range of the input, not copied (`None`:
    /// the frame's steps read it).
    fn arith_plain(&mut self, square: bool) -> Wr<Option<Range>> {
        // The usual expression is plain text: one scan finds its end and it is one piece of text.
        // Anything that needs handling of its own (`\`, `$`, a backquote) takes the frame's
        // steps from the start; so does a malformed end (the steps give the error).
        let (open, close) = if square { (b'[', b']') } else { (b'(', b')') };
        let rest = self.s.get(self.i..).unwrap_or(&[]);
        let mut depth = 0usize;
        let mut k = 0usize;
        while let Some(&c) = rest.get(k) {
            if matches!(c, b'\\' | b'$' | b'`') {
                break;
            }
            if c == open {
                depth += 1;
            } else if c == close {
                if depth > 0 {
                    depth -= 1;
                } else if square || rest.get(k + 1) == Some(&b')') {
                    let start = self.arena.len();
                    self.arena.push(Seg::Text { at: (self.i, self.i + k), quoted: true, input: true })?;
                    self.i += k + if square { 1 } else { 2 };
                    return Ok(Some((start, self.arena.len())));
                } else {
                    break;
                }
            }
            k += 1;
        }
        Ok(None)
    }

    /// One step of an arithmetic expansion's text (the innermost frame; `depth`: its unmatched
    /// opening brackets): a bracket, an escape, an expansion, a run of text, or the end.
    fn arith_step(&mut self, segs: &mut Segs, square: bool, depth: usize) -> Wr<()> {
        let Some(b) = self.peek() else { return Err(WordError::Syntax) };
        match b {
            b'(' if !square => {
                self.set_depth(depth + 1);
                self.put_text(segs, b"(", true)?;
                self.i += 1;
            }
            b')' if !square => {
                if depth == 0 {
                    if self.peek_at(1) == Some(b')') {
                        self.i += 2;
                        return self.close(segs);
                    }
                    return Err(WordError::Syntax);
                }
                self.set_depth(depth - 1);
                self.put_text(segs, b")", true)?;
                self.i += 1;
            }
            b'[' if square => {
                self.set_depth(depth + 1);
                self.put_text(segs, b"[", true)?;
                self.i += 1;
            }
            b']' if square => {
                if depth == 0 {
                    self.i += 1;
                    return self.close(segs);
                }
                self.set_depth(depth - 1);
                self.put_text(segs, b"]", true)?;
                self.i += 1;
            }
            b'\\' => {
                let Some(n) = self.peek_at(1) else { return Err(WordError::Syntax) };
                match n {
                    b'\n' => {}
                    b'$' | b'`' | b'"' | b'\\' => self.put_text(segs, &[n], true)?,
                    _ => self.put_text(segs, &[b'\\', n], true)?,
                }
                self.i += 2;
            }
            b'$' => self.dollar(segs, true)?,
            b'`' => self.backquote(segs, true)?,
            _ => {
                // This byte and the plain bytes after it, as one piece of text.
                let start = self.i;
                let s = self.s;
                let run = s.get(start + 1..).and_then(|r| r.iter().position(|&c| matches!(c, b'(' | b')' | b'[' | b']' | b'\\' | b'$' | b'`'))).map_or(s.len(), |k| start + 1 + k);
                self.put_text(segs, s.get(start..run).unwrap_or(&[]), true)?;
                self.i = run;
            }
        }
        Ok(())
    }

    /// An expansion at the current `$`, onto the current context's list. One that contains a
    /// nested text (`${name<op>word}`, arithmetic with expansions) opens a frame instead: it is
    /// complete when the frame closes.
    fn dollar(&mut self, segs: &mut Segs, quoted: bool) -> Wr<()> {
        let Some(n) = self.peek_at(1) else {
            self.put_text(segs, b"$", quoted)?;
            self.i += 1;
            return Ok(());
        };
        match n {
            b'(' if self.peek_at(2) == Some(b'(') => {
                self.i += 3;
                self.arith_open(segs, false, quoted)?;
            }
            b'(' => {
                let end = self.command_end(self.i + 2)?;
                let at = (self.i + 2, end);
                self.i = end + 1;
                if self.nocmd {
                    return Err(WordError::CmdSub);
                }
                self.put(segs, Seg::Cmd { at, input: true, quoted })?;
            }
            b'[' => {
                self.i += 2;
                self.arith_open(segs, true, quoted)?;
            }
            b'{' => {
                self.i += 2;
                if let Some(p) = self.braced(quoted)? {
                    self.put(segs, p)?;
                }
            }
            c if is_name_start(c) => {
                let start = self.i + 1;
                let mut k = start;
                while self.s.get(k).is_some_and(|&c| is_name(c)) {
                    k += 1;
                }
                self.put(segs, Seg::ParamVar { name: (start, k), quoted })?;
                self.i = k;
            }
            c if c.is_ascii_digit() => {
                let seg = self.make_param(Name::Positional(usize::from(c - b'0')), Form::Plain, quoted)?;
                self.put(segs, seg)?;
                self.i += 2;
            }
            b'@' | b'*' | b'#' | b'$' => {
                let name = match n {
                    b'@' => Name::At,
                    b'*' => Name::Star,
                    b'#' => Name::Count,
                    _ => Name::Pid,
                };
                let seg = self.make_param(name, Form::Plain, quoted)?;
                self.put(segs, seg)?;
                self.i += 2;
            }
            b'?' | b'-' | b'!' => {
                // Left as written (as glibc; POSIX leaves them unspecified for wordexp).
                self.put_text(segs, &[b'$', n], quoted)?;
                self.i += 2;
            }
            _ => {
                self.put_text(segs, b"$", quoted)?;
                self.i += 1;
            }
        }
        Ok(())
    }

    /// A `${...}` after its `{`: the expansion, or `None` when it has a word (`${name<op>word}`),
    /// whose frame is then open ([`Self::brace_step`]).
    fn braced(&mut self, quoted: bool) -> Wr<Option<Seg>> {
        let mut length = false;
        if self.peek() == Some(b'#') && self.peek_at(1).is_some_and(|c| c != b'}') {
            let after = self.peek_at(1).unwrap_or(0);
            if is_name_start(after) || after.is_ascii_digit() || matches!(after, b'@' | b'*' | b'$') {
                length = true;
                self.i += 1;
            }
        }
        let name = match self.peek() {
            Some(c) if is_name_start(c) => {
                let start = self.i;
                while self.peek().is_some_and(is_name) {
                    self.i += 1;
                }
                Name::Var((start, self.i))
            }
            Some(c) if c.is_ascii_digit() => {
                let mut v = 0usize;
                while let Some(d) = self.peek().filter(u8::is_ascii_digit) {
                    v = v.saturating_mul(10).saturating_add(usize::from(d - b'0'));
                    self.i += 1;
                }
                Name::Positional(v)
            }
            Some(b'@') => {
                self.i += 1;
                Name::At
            }
            Some(b'*') => {
                self.i += 1;
                Name::Star
            }
            Some(b'$') => {
                self.i += 1;
                Name::Pid
            }
            _ => return Err(WordError::Syntax),
        };
        if length {
            if self.peek() != Some(b'}') {
                return Err(WordError::Syntax);
            }
            self.i += 1;
            return Ok(Some(self.make_param(name, Form::Length, quoted)?));
        }
        let Some(c) = self.peek() else { return Err(WordError::Syntax) };
        if c == b'}' {
            self.i += 1;
            return Ok(Some(self.make_param(name, Form::Plain, quoted)?));
        }
        let (op, colon, len) = match (c, self.peek_at(1)) {
            (b':', Some(b'-')) => (Op::Default, true, 2),
            (b':', Some(b'=')) => (Op::Assign, true, 2),
            (b':', Some(b'?')) => (Op::Error, true, 2),
            (b':', Some(b'+')) => (Op::Alt, true, 2),
            (b'-', _) => (Op::Default, false, 1),
            (b'=', _) => (Op::Assign, false, 1),
            (b'?', _) => (Op::Error, false, 1),
            (b'+', _) => (Op::Alt, false, 1),
            (b'%', Some(b'%')) => (Op::SuffixLong, false, 2),
            (b'%', _) => (Op::SuffixShort, false, 1),
            (b'#', Some(b'#')) => (Op::PrefixLong, false, 2),
            (b'#', _) => (Op::PrefixShort, false, 1),
            _ => return Err(WordError::Syntax),
        };
        self.i += len;
        // The usual word, plain bytes up to its `}` (nothing the steps below treat apart: no
        // quote, escape, brace, expansion or leading `~`): one text segment, without a frame.
        let rest = self.s.get(self.i..).unwrap_or(&[]);
        if let Some(n) = rest.iter().position(|&b| matches!(b, b'}' | b'{' | b'\\' | b'\'' | b'"' | b'$' | b'`'))
            && rest.get(n) == Some(&b'}') && rest.first() != Some(&b'~') {
                let start = self.arena.len();
                if n > 0 {
                    let at = self.text.len();
                    self.text.extend_from_slice(rest.get(..n).unwrap_or(&[]))?;
                    self.arena.push(Seg::Text { at: (at, self.text.len()), quoted, input: false })?;
                }
                self.i += n + 1;
                return Ok(Some(self.make_param(name, Form::Op { op, colon, word: (start, self.arena.len()) }, quoted)?));
            }
        let first = self.nest.len();
        self.frames.push(Frame::Brace { name, op, colon, quoted, depth: 0, at_start: true, first })?;
        Ok(None)
    }

    /// One step of the word of a `${name<op>word}` (the innermost frame), up to and including
    /// the `}` that closes it (brace levels counted, quoted strings and substitutions skipped:
    /// XCU 2.6.2); `depth` and `at_start` as in [`Frame::Brace`].
    fn brace_step(&mut self, segs: &mut Segs, quoted: bool, depth: usize, at_start: bool) -> Wr<()> {
        if at_start
            && let Some(Frame::Brace { at_start, .. }) = self.frames.as_mut_slice().last_mut() {
                *at_start = false;
            }
        let Some(b) = self.peek() else { return Err(WordError::Syntax) };
        match b {
            b'}' if depth == 0 => {
                self.i += 1;
                return self.close(segs);
            }
            b'}' => {
                self.set_depth(depth - 1);
                self.put_text(segs, b"}", quoted)?;
                self.i += 1;
            }
            b'{' => {
                self.set_depth(depth + 1);
                self.put_text(segs, b"{", quoted)?;
                self.i += 1;
            }
            b'\\' => {
                let Some(n) = self.peek_at(1) else { return Err(WordError::Syntax) };
                self.i += 2;
                if n == b'\n' {
                    return Ok(());
                }
                if quoted && !matches!(n, b'$' | b'`' | b'"' | b'\\' | b'}') {
                    self.put_text(segs, &[b'\\', n], true)?;
                } else {
                    self.put_text(segs, &[n], true)?;
                }
            }
            b'\'' if !quoted => {
                let start = self.i + 1;
                let Some(len) = self.s.get(start..).and_then(|r| r.iter().position(|&c| c == b'\'')) else { return Err(WordError::Syntax) };
                let t = self.s.get(start..start + len).unwrap_or(&[]);
                let at = self.text.len();
                self.text.extend_from_slice(t)?;
                let end = self.text.len();
                self.put(segs, Seg::Text { at: (at, end), quoted: true, input: false })?;
                self.i = start + len + 1;
            }
            b'"' => {
                self.i += 1;
                let at = self.text.len();
                self.put(segs, Seg::Text { at: (at, at), quoted: true, input: false })?;
                self.frames.push(Frame::DQuote)?;
            }
            b'$' => self.dollar(segs, quoted)?,
            b'`' => self.backquote(segs, quoted)?,
            b'~' if at_start && !quoted => match self.tilde_prefix_in_brace() {
                Some((a, z)) => {
                    self.put(segs, Seg::Tilde((a, z)))?;
                    self.i = z;
                }
                None => {
                    self.put_text(segs, b"~", false)?;
                    self.i += 1;
                }
            },
            _ => {
                self.put_text(segs, &[b], quoted)?;
                self.i += 1;
            }
        }
        Ok(())
    }

    /// A tilde prefix at the start of a `${...}` word (ends at `/`, `:` or the closing `}`).
    fn tilde_prefix_in_brace(&self) -> Option<(usize, usize)> {
        let start = self.i + 1;
        let mut k = start;
        loop {
            match self.s.get(k).copied() {
                Some(b'/' | b':' | b'}') => return Some((start, k)),
                None | Some(b'\\' | b'\'' | b'"' | b'$' | b'`' | b'{' | b' ' | b'\t' | b'\n') => return None,
                Some(_) => k += 1,
            }
        }
    }
}

// ------------------------------------------------------------------------------ expansion

/// How a piece of a word's expansion behaves afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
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
struct Pieces {
    bytes: InlineVec<u8, 128>,
    ends: InlineVec<usize, 8>,
    kinds: InlineVec<Kind, 8>,
    breaks: InlineVec<usize, 2>,
}

impl Pieces {
    #[inline(always)]
    fn new() -> Pieces {
        Pieces { bytes: InlineVec::new(), ends: InlineVec::new(), kinds: InlineVec::new(), breaks: InlineVec::new() }
    }

    /// Empty again, keeping the allocations (the next word).
    fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
        self.kinds.clear();
        self.breaks.clear();
    }

    fn push(&mut self, b: &[u8], k: Kind) -> Result<()> {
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
struct Field {
    bytes: InlineVec<u8, 128>,
    pattern: TryVec<u8>,
    same: bool,
    magic: bool,
    started: bool,
}

impl Field {
    #[inline(always)]
    fn new() -> Field {
        Field { bytes: InlineVec::new(), pattern: TryVec::new(), same: true, magic: false, started: false }
    }

    /// Empty again, keeping the allocations.
    fn clear(&mut self) {
        self.bytes.clear();
        self.pattern.clear();
        self.same = true;
        self.magic = false;
        self.started = false;
    }

    /// Append `b`; `active`: its pattern characters are active.
    fn add(&mut self, b: &[u8], active: bool) -> Result<()> {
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

struct Expander<'a, S: Shell, W: Words> {
    sh: &'a mut S,
    out: &'a mut W,
    /// The text given to `wordexp` (names and tilde users are ranges of it).
    input: &'a [u8],
    /// The parser's text buffer (`Seg::Text` ranges).
    text: &'a [u8],
    /// The segments of nested words (`Form::Op`, `Seg::Arith`).
    arena: &'a [Seg],
    /// Out-of-line parameter specs (`Seg::ParamSpec`).
    params: &'a [ParamSpec],
    flags: i32,
    loc: &'a Locale,
    /// Whether `IFS` has been queried from the shell yet.
    ifs_known: bool,
    /// `IFS` (`None`: unset).
    ifs: Option<ValBuf>,
    /// `IFS` as a set of bytes, and the bytes below which it decides alone: every byte in the
    /// single-byte form; ASCII in UTF-8 (an ASCII byte is always a character of its own).
    ifs_set: Option<([u64; 4], usize)>,
    /// Reusable value buffer for `Shell::var` and `Shell::home`.
    val: Option<ValBuf>,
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
fn format_i64(v: i64, buf: &mut [u8; 21]) -> &[u8] {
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
fn format_usize(mut n: usize, buf: &mut [u8; 20]) -> &[u8] {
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
fn has_glob_magic(b: &[u8]) -> bool {
    b.iter().any(|&c| matches!(c, b'*' | b'?' | b'['))
}

impl<'a, S: Shell, W: Words> Expander<'a, S, W> {
    fn undef(&self) -> bool {
        self.flags & UNDEF != 0
    }

    /// The input's bytes in `at`.
    fn input(&self, at: Span) -> &'a [u8] {
        self.input.get(at.0..at.1).unwrap_or(&[])
    }

    /// Ensure `IFS` has been queried from the shell (lazy: quoted/tilde-only words never query it).
    #[inline]
    fn ensure_ifs(&mut self) -> Wr<()> {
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
    fn no_ifs_byte(&self, bytes: &[u8]) -> bool {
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
    fn char_count(&self, v: &[u8]) -> usize {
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
    fn segs<'s>(&mut self, segs: &'s [Seg], quoted: bool, in_word: bool, p: &mut Pieces) -> Wr<()>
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
    fn emit(&mut self, p: &Pieces, cur: &mut Field) -> Wr<()> {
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
    fn field(&mut self, f: &Field) -> Wr<()> {
        let pattern = f.pattern();
        if f.magic && super::glob::is_magic(pattern, true) {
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

/// The field of a word of text alone (`w`, its segments; `text`, the parser's buffer) when no
/// field buffer is needed for it: its segments are consecutive ranges of `text` (they are, unless
/// one was moved) and none of its unquoted text holds a pattern character (no pathname expansion,
/// so the field is the bytes as they stand; quoted text is never active). `None` otherwise.
fn plain_word<'t>(w: &[Seg], input: &'t [u8], text: &'t [u8]) -> Option<&'t [u8]> {
    let (Some(Seg::Text { at: first, input: src, .. }), Some(Seg::Text { at: last, .. })) = (w.first(), w.last()) else { return None };
    let all = if *src { input } else { text };
    let mut next = first.0;
    for s in w {
        let Seg::Text { at, quoted, input } = s else { return None };
        if input != src || at.0 != next || (!*quoted && all.get(at.0..at.1)?.iter().any(|&c| matches!(c, b'*' | b'?' | b'['))) {
            return None;
        }
        next = at.1;
    }
    all.get(first.0..last.1)
}

/// The bytes of a `Seg::Text`: `at` in the input (`from_input`) or in the parser's text buffer.
#[inline]
fn seg_text<'t>(input: &'t [u8], text: &'t [u8], at: Span, from_input: bool) -> &'t [u8] {
    if from_input { input } else { text }.get(at.0..at.1).unwrap_or(&[])
}

/// True when every segment of `w` needs neither IFS splitting nor active pathname expansion:
/// text without active glob metacharacters, tilde prefixes, and quoted plain variables.
#[inline]
fn is_direct_word(w: &[Seg], input: &[u8], text: &[u8]) -> bool {
    if w.is_empty() {
        return false;
    }
    for s in w {
        match s {
            Seg::Text { at, quoted, input: from_in } => {
                if !*quoted && has_glob_magic(seg_text(input, text, *at, *from_in)) {
                    return false;
                }
            }
            Seg::Tilde(_) | Seg::ParamVar { quoted: true, .. } => {}
            _ => return false,
        }
    }
    true
}

/// `wordexp(words, flags)` in `loc`: the fields, in order, to `out`. On `WRDE_NOSPACE` the
/// fields given so far are the partial result; on any other error the caller discards them.
pub fn wordexp<S: Shell, W: Words>(words: &[u8], flags: i32, loc: &Locale, sh: &mut S, out: &mut W) -> core::result::Result<(), WordError> {
    let mut parser = Parser {
        s: words,
        i: 0,
        nocmd: flags & NOCMD != 0,
        frames: LazyInlineVec::new(),
        nest: LazyInlineVec::new(),
        text: LazyInlineVec::new(),
        word_seg_start: 0,
        ends: InlineVec::new(),
        arena: LazyInlineVec::new(),
        params: LazyInlineVec::new(),
    };
    let mut segs = Segs::new();
    parser.words(&mut segs)?;
    let parsed = segs.as_slice();
    // The parser stays where it is: its buffers are borrowed, not moved.
    let (text, ends, arena, params) = (
        parser.text.as_slice(),
        parser.ends.as_slice(),
        parser.arena.as_slice(),
        parser.params.as_slice(),
    );
    let mut ex = Expander {
        sh,
        out,
        input: words,
        text,
        arena,
        params,
        flags,
        loc,
        ifs_known: false,
        ifs: None,
        ifs_set: None,
        val: None,
    };
    // Lazy buffers: words handled directly never initialize `Pieces` or `Field`.
    let mut p: Option<Pieces> = None;
    let mut field: Option<Field> = None;
    let mut direct: LazyInlineVec<u8, 128> = LazyInlineVec::new();
    let mut start = 0;
    for &end in ends {
        let w = parsed.get(start..end).unwrap_or(&[]);
        start = end;
        if let Some(b) = plain_word(w, words, text) {
            ex.out.push(b)?;
            continue;
        }
        // Single unquoted `$VAR`: emit directly when its value has no IFS byte or glob magic.
        if let [Seg::ParamVar { name, quoted: false }] = w {
            let mut v = ex.val.take().unwrap_or_default();
            let set = ex.sh.var(ex.input(*name), &mut v)?;
            if !set {
                ex.val = Some(v);
                if ex.undef() {
                    return Err(WordError::BadVal);
                }
                continue;
            }
            if v.is_empty() {
                ex.val = Some(v);
                continue;
            }
            ex.ensure_ifs()?;
            if ex.no_ifs_byte(&v) && !has_glob_magic(&v) {
                let r = ex.out.push(&v);
                ex.val = Some(v);
                r?;
                continue;
            }
            let pieces = p.get_or_insert_with(Pieces::new);
            pieces.clear();
            let r = pieces.push(&v, Kind::Expanded);
            ex.val = Some(v);
            r?;
            let f = field.get_or_insert_with(Field::new);
            ex.emit(pieces, f)?;
            continue;
        }
        // Single plain `$((expr))`: evaluate into stack digits and emit directly unless IFS splits it.
        if let [Seg::Arith { expr, quoted }] = w
            && let Some(&[Seg::Text { at, input, .. }]) = ex.arena.get(expr.0..expr.1)
        {
            let expr_text = seg_text(words, text, at, input);
            let undef = ex.undef();
            let v = arith::evaluate(expr_text, undef, &mut |name: &[u8], out: &mut ValBuf| ex.sh.var(name, out))?;
            let mut dbuf = [0u8; 21];
            let digits = format_i64(v, &mut dbuf);
            if *quoted {
                ex.out.push(digits)?;
                continue;
            }
            ex.ensure_ifs()?;
            if ex.no_ifs_byte(digits) {
                ex.out.push(digits)?;
                continue;
            }
            let pieces = p.get_or_insert_with(Pieces::new);
            pieces.clear();
            pieces.push(digits, Kind::Expanded)?;
            let f = field.get_or_insert_with(Field::new);
            ex.emit(pieces, f)?;
            continue;
        }
        // Single `${VAR:-word}`, `${VAR-word}`, `${VAR:+word}`, `${VAR+word}`, or `${#VAR}`:
        // emit directly without initializing `Pieces` or `Field` when no IFS split or glob applies.
        if let [Seg::ParamSpec(idx)] = w
            && let Some(&ParamSpec { name: Name::Var(name), form, quoted }) = ex.params.get(*idx)
        {
            match form {
                Form::Length => {
                    let mut v = ex.val.take().unwrap_or_default();
                    let set = ex.sh.var(ex.input(name), &mut v)?;
                    if !set {
                        ex.val = Some(v);
                        if ex.undef() {
                            return Err(WordError::BadVal);
                        }
                        if quoted {
                            ex.out.push(b"0")?;
                            continue;
                        }
                        ex.ensure_ifs()?;
                        if ex.no_ifs_byte(b"0") {
                            ex.out.push(b"0")?;
                            continue;
                        }
                    } else {
                        let n = ex.char_count(&v);
                        ex.val = Some(v);
                        let mut dbuf = [0u8; 20];
                        let digits = format_usize(n, &mut dbuf);
                        if quoted {
                            ex.out.push(digits)?;
                            continue;
                        }
                        ex.ensure_ifs()?;
                        if ex.no_ifs_byte(digits) {
                            ex.out.push(digits)?;
                            continue;
                        }
                    }
                }
                Form::Op { op: op @ (Op::Default | Op::Alt), colon, word } => {
                    let mut v = ex.val.take().unwrap_or_default();
                    let set = ex.sh.var(ex.input(name), &mut v)?;
                    if !set && ex.undef() {
                        ex.val = Some(v);
                        return Err(WordError::BadVal);
                    }
                    let test = if colon { set && !v.is_empty() } else { set };
                    let handled = match (op, test) {
                        (Op::Default, true) => {
                            let ok = if quoted {
                                ex.out.push(&v)?;
                                true
                            } else if v.is_empty() {
                                true
                            } else {
                                ex.ensure_ifs()?;
                                if ex.no_ifs_byte(&v) && !has_glob_magic(&v) {
                                    ex.out.push(&v)?;
                                    true
                                } else {
                                    false
                                }
                            };
                            ex.val = Some(v);
                            ok
                        }
                        (Op::Alt, false) => {
                            ex.val = Some(v);
                            if quoted {
                                ex.out.push(&[])?;
                            }
                            true
                        }
                        _ => {
                            ex.val = Some(v);
                            match ex.arena.get(word.0..word.1) {
                                Some([]) => {
                                    if quoted {
                                        ex.out.push(&[])?;
                                    }
                                    true
                                }
                                Some(&[Seg::Text { at, quoted: wq, input: from_in }]) => {
                                    let bytes = seg_text(words, text, at, from_in);
                                    if quoted || wq {
                                        ex.out.push(bytes)?;
                                        true
                                    } else if bytes.is_empty() {
                                        true
                                    } else {
                                        ex.ensure_ifs()?;
                                        if ex.no_ifs_byte(bytes) && !has_glob_magic(bytes) {
                                            ex.out.push(bytes)?;
                                            true
                                        } else {
                                            false
                                        }
                                    }
                                }
                                _ => false,
                            }
                        }
                    };
                    if handled {
                        continue;
                    }
                }
                _ => {}
            }
        }
        // Quoted/tilde/non-magic word (e.g. `"c $HOME"`, `~/a`, `d\ e`): assemble directly.
        if is_direct_word(w, words, text) {
            let buf = direct.force();
            buf.clear();
            let mut fallback = false;
            for s in w {
                match s {
                    Seg::Text { at, input, .. } => {
                        buf.extend_from_slice(seg_text(words, text, *at, *input))?;
                    }
                    Seg::ParamVar { name, quoted: true } => {
                        let mut v = ex.val.take().unwrap_or_default();
                        let set = ex.sh.var(ex.input(*name), &mut v)?;
                        if !set {
                            ex.val = Some(v);
                            if ex.undef() {
                                return Err(WordError::BadVal);
                            }
                        } else {
                            let r = buf.extend_from_slice(&v);
                            ex.val = Some(v);
                            r?;
                        }
                    }
                    Seg::Tilde(user) => {
                        let u = ex.input(*user);
                        let mut v = ex.val.take().unwrap_or_default();
                        let known = ex.sh.home(if u.is_empty() { None } else { Some(u) }, &mut v)?;
                        if known {
                            let r = buf.extend_from_slice(&v);
                            ex.val = Some(v);
                            r?;
                        } else {
                            ex.val = Some(v);
                            if has_glob_magic(u) {
                                fallback = true;
                                break;
                            }
                            buf.push(b'~')?;
                            buf.extend_from_slice(u)?;
                        }
                    }
                    _ => {
                        fallback = true;
                        break;
                    }
                }
            }
            if !fallback {
                ex.out.push(buf.as_slice())?;
                continue;
            }
        }
        if w.iter().all(|s| matches!(s, Seg::Text { .. })) {
            let f = field.get_or_insert_with(Field::new);
            f.clear();
            for s in w {
                if let Seg::Text { at, quoted, input } = s {
                    f.add(seg_text(words, text, *at, *input), !*quoted)?;
                }
            }
            if f.started {
                ex.field(f)?;
            }
            continue;
        }
        let pieces = p.get_or_insert_with(Pieces::new);
        pieces.clear();
        ex.segs(w, false, false, pieces)?;
        let f = field.get_or_insert_with(Field::new);
        ex.emit(pieces, f)?;
    }
    Ok(())
}

pub mod arith {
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A text that opens no `${...}` word and no arithmetic text is parsed without making the
    /// nesting stacks (their inline storage is made on first use, not filled on every call); one
    /// that opens them makes them.
    // no spec clause: lazy allocation of nesting stacks; XCU 2.6 defines the words.
    #[test]
    fn the_nesting_stacks_are_made_only_when_a_text_nests() {
        let parse = |s: &[u8]| {
            let mut p = Parser {
                s,
                i: 0,
                nocmd: true,
                frames: LazyInlineVec::new(),
                nest: LazyInlineVec::new(),
                text: LazyInlineVec::new(),
                word_seg_start: 0,
                ends: InlineVec::new(),
                arena: LazyInlineVec::new(),
                params: LazyInlineVec::new(),
            };
            let mut segs = Segs::new();
            p.words(&mut segs).unwrap();
            (p.frames.is_made(), p.nest.is_made(), p.arena.is_made())
        };
        for s in [&b"cc -O2 -Wall -o prog main.c util.c -lm"[..], b"'a b' \"c $HOME\" d\\ e", b"$WORDS", b"~/a $HOME b", b"x=~/y \"$1\" $#"] {
            assert_eq!(parse(s), (false, false, false), "{:?}", core::str::from_utf8(s));
        }
        for s in [&b"${HOME:-/x}"[..], b"${HOME:-$x}", b"\"${HOME:-a b}\"", b"$((1+2))", b"$(($x+2))"] {
            assert_ne!(parse(s), (false, false, false), "{:?}", core::str::from_utf8(s));
        }
        assert!(parse(b"${HOME:-$x}").0, "an expansion inside a ${{...}} word opens a frame");
    }

    #[test]
    fn lazy_ifs_and_direct_paths_match_posix_semantics() {
        // Clauses: s14_10_c_0 (XCU 2.6: lazy IFS avoids lookups on quoted/tilde words, direct
        // expansion preserves splitting, globbing, empty quoted words, and WRDE_UNDEF).
        assert!(core::mem::size_of::<Seg>() <= 24, "Seg grew past 24 bytes: {}", core::mem::size_of::<Seg>());

        struct MockShell {
            home: Vec<u8>,
            ifs: Option<Vec<u8>>,
            vars: Vec<(&'static [u8], Vec<u8>)>,
            args: Vec<Vec<u8>>,
            ifs_queries: usize,
            glob_queries: Vec<Vec<u8>>,
        }
        impl Shell for MockShell {
            fn var(&mut self, name: &[u8], out: &mut ValBuf) -> Result<bool> {
                out.clear();
                if name == b"IFS" {
                    self.ifs_queries = self.ifs_queries.saturating_add(1);
                    if let Some(ref v) = self.ifs {
                        out.extend_from_slice(v)?;
                        return Ok(true);
                    }
                    return Ok(false);
                }
                if name == b"HOME" {
                    out.extend_from_slice(&self.home)?;
                    return Ok(true);
                }
                for (k, v) in &self.vars {
                    if *k == name {
                        out.extend_from_slice(v)?;
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            fn set_var(&mut self, _: &[u8], _: &[u8]) -> Result<()> { Ok(()) }
            fn arg_count(&mut self) -> usize { self.args.len() }
            fn arg(&mut self, i: usize, out: &mut ValBuf) -> Result<bool> {
                out.clear();
                if let Some(a) = i.checked_sub(1).and_then(|k| self.args.get(k)) {
                    out.extend_from_slice(a)?;
                    return Ok(true);
                }
                Ok(false)
            }
            fn pid(&mut self) -> i32 { 1234 }
            fn home(&mut self, user: Option<&[u8]>, out: &mut ValBuf) -> Result<bool> {
                out.clear();
                if user.is_none() {
                    out.extend_from_slice(&self.home)?;
                    return Ok(true);
                }
                Ok(false)
            }
            fn run(&mut self, _: &[u8], _: bool, _: &mut TryVec<u8>) -> Result<()> { Ok(()) }
            fn stderr(&mut self, _: &[u8]) {}
            fn glob(&mut self, pat: &[u8], out: &mut TryVec<TryVec<u8>>) -> Result<()> {
                self.glob_queries.push(pat.to_vec());
                let mut m = TryVec::new();
                m.extend_from_slice(b"matched")?;
                out.push(m)?;
                Ok(())
            }
        }
        struct Collect(Vec<Vec<u8>>);
        impl Words for Collect {
            fn push(&mut self, w: &[u8]) -> Result<()> {
                self.0.push(w.to_vec());
                Ok(())
            }
        }

        let loc = Locale::C;
        let run = |input: &[u8], flags: i32, sh: &mut MockShell| -> core::result::Result<Vec<Vec<u8>>, WordError> {
            let mut out = Collect(Vec::new());
            wordexp(input, flags, &loc, sh, &mut out)?;
            Ok(out.0)
        };

        // Quoted and tilde words never query IFS.
        let mut sh = MockShell {
            home: b"/u/me".to_vec(),
            ifs: None,
            vars: vec![(b"EMPTY", b"".to_vec()), (b"MULTI", b"a:b".to_vec()), (b"PAT", b"*.rs".to_vec())],
            args: vec![b"one".to_vec(), b"two".to_vec()],
            ifs_queries: 0,
            glob_queries: Vec::new(),
        };
        assert_eq!(run(b"'a b' \"c $HOME\" d\\ e", NOCMD, &mut sh).unwrap(), vec![b"a b".to_vec(), b"c /u/me".to_vec(), b"d e".to_vec()]);
        assert_eq!(sh.ifs_queries, 0, "quoted/escaped words must not query IFS");
        assert_eq!(run(b"~/a \"$(($((1+2))*3))\" \"$((1 + 2 * 3))\"", NOCMD, &mut sh).unwrap(), vec![b"/u/me/a".to_vec(), b"9".to_vec(), b"7".to_vec()]);
        assert_eq!(sh.ifs_queries, 0, "tilde and quoted arith must not query IFS");

        // Unset / empty quoted and unquoted variables.
        assert_eq!(run(b"$UNSET $EMPTY \"$UNSET\"", NOCMD, &mut sh).unwrap(), vec![b"".to_vec()]);
        assert_eq!(run(b"$UNSET", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));
        assert_eq!(run(b"\"$UNSET\"", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));

        // Unquoted $VAR with IFS splitting and glob magic.
        sh.ifs = Some(b":".to_vec());
        assert_eq!(run(b"$MULTI", NOCMD, &mut sh).unwrap(), vec![b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(run(b"$PAT", NOCMD, &mut sh).unwrap(), vec![b"matched".to_vec()]);
        assert_eq!(sh.glob_queries.last().map(Vec::as_slice), Some(&b"*.rs"[..]));

        // Arithmetic split when IFS contains a digit.
        sh.ifs = Some(b"2".to_vec());
        assert_eq!(run(b"$((100 + 23))", NOCMD, &mut sh).unwrap(), vec![b"1".to_vec(), b"3".to_vec()]);

        // Quoted "$*" uses first byte of IFS.
        sh.ifs = Some(b":".to_vec());
        assert_eq!(run(b"\"$*\"", NOCMD, &mut sh).unwrap(), vec![b"one:two".to_vec()]);

        // Unknown tilde user without/with glob magic, and empty HOME.
        assert_eq!(run(b"~nosuch ~nosuch*", NOCMD, &mut sh).unwrap(), vec![b"~nosuch".to_vec(), b"matched".to_vec()]);
        sh.home.clear();
        assert_eq!(run(b"~", NOCMD, &mut sh).unwrap(), vec![b"".to_vec()]);

        // s14_10_c_3: direct single-ParamSpec fast paths (${VAR:-w}, ${VAR-w}, ${VAR:+w}, ${VAR+w}, ${#VAR}).
        sh.home = b"/u/cbench/dir".to_vec();
        sh.ifs = None;
        assert_eq!(
            run(b"${HOME:-/} ${UNSET:-x} ${#HOME} ${#UNSET}", NOCMD, &mut sh).unwrap(),
            vec![b"/u/cbench/dir".to_vec(), b"x".to_vec(), b"13".to_vec(), b"0".to_vec()]
        );
        assert_eq!(
            run(b"${EMPTY:-def} ${EMPTY-def} \"${EMPTY-def}\" ${EMPTY:+alt} ${EMPTY+alt} ${HOME:+yes}", NOCMD, &mut sh).unwrap(),
            vec![b"def".to_vec(), b"".to_vec(), b"alt".to_vec(), b"yes".to_vec()]
        );
        assert_eq!(run(b"\"${UNSET:+x}\" \"${UNSET:-}\"", NOCMD, &mut sh).unwrap(), vec![b"".to_vec(), b"".to_vec()]);
        assert_eq!(run(b"${UNSET:-'a b'}", NOCMD, &mut sh).unwrap(), vec![b"a b".to_vec()]);
        assert_eq!(run(b"${UNSET:-x}", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));
        assert_eq!(run(b"${#UNSET}", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));
        // IFS splitting and globbing on default/alt values and digit-in-IFS on ${#VAR}.
        sh.ifs = Some(b":".to_vec());
        assert_eq!(
            run(b"${MULTI:-x} ${UNSET:-p:q} ${PAT:-x} ${UNSET:-*.rs}", NOCMD, &mut sh).unwrap(),
            vec![b"a".to_vec(), b"b".to_vec(), b"p".to_vec(), b"q".to_vec(), b"matched".to_vec(), b"matched".to_vec()]
        );
        sh.ifs = Some(b"3".to_vec());
        assert_eq!(run(b"${#HOME}", NOCMD, &mut sh).unwrap(), vec![b"1".to_vec()]);
    }
}
