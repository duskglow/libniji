//! Parsing pass for shell word expansion (spec §14.10; XCU 2.2 and 2.6).

use crate::mem::{InlineVec, LazyInlineVec};

use super::{WordError, Wr};
/// A range of the parsed text: `start..end`.
pub(super) type Span = (usize, usize);

#[derive(Clone, Copy, Debug)]
pub(super) enum Name {
    /// A variable: its name's range in the input.
    Var(Span),
    Positional(usize),
    At,
    Star,
    Count,
    Pid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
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
pub(super) type Range = (usize, usize);

#[derive(Clone, Copy, Debug)]
pub(super) enum Form {
    Plain,
    Length,
    Op { op: Op, colon: bool, word: Range },
}

/// Full specification for a non-plain or special parameter expansion (`${x:-word}`, `$#`, `$@`,
/// etc.), stored out-of-line in `Parser::params` so `Seg` stays 24 bytes.
#[derive(Clone, Copy, Debug)]
pub(super) struct ParamSpec {
    pub(super) name: Name,
    pub(super) form: Form,
    pub(super) quoted: bool,
}

impl Default for ParamSpec {
    fn default() -> ParamSpec {
        ParamSpec { name: Name::Count, form: Form::Plain, quoted: false }
    }
}

/// Plain data (`Copy`): nested words are ranges of the arena, a command's text a range of the
/// input or of the parser's text, so that a call's segments live in inline buffers.
#[derive(Clone, Copy, Debug)]
pub(super) enum Seg {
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
pub(super) type Segs = InlineVec<Seg, 8>;

/// A context the parser is inside (one per open `"..."`, `${name<op>word}` or arithmetic
/// expansion), on [`Parser::frames`]: nesting is a stack on the heap, not recursion, so it is
/// bounded by the text's length (the caller's memory), never by the thread stack.
#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Frame {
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

pub(super) struct Parser<'a> {
    pub(super) s: &'a [u8],
    pub(super) i: usize,
    pub(super) nocmd: bool,
    /// The contexts open inside the current word, innermost last. This stack, `nest`, `text`,
    /// `arena` and `params` are made on first use so common inputs avoid initializing them.
    pub(super) frames: LazyInlineVec<Frame, 2>,
    /// The segments of the open `${...}` words and arithmetic texts, each frame's from its
    /// `first`: moved to `arena` when the frame closes.
    pub(super) nest: LazyInlineVec<Seg, 4>,
    /// Synthesized text buffer (escapes, backquotes, brace words): lazy so inputs referencing
    /// slices of `s` directly never initialize it.
    pub(super) text: LazyInlineVec<u8, 128>,
    /// Index in `segs` where the current word started, preventing cross-word segment merges.
    pub(super) word_seg_start: usize,
    /// Where each word's segments end in the list [`Parser::words`] returns.
    pub(super) ends: InlineVec<usize, 8>,
    /// The segments of nested words (`${x:-word}`, `$((expr))`), each stored when complete.
    pub(super) arena: LazyInlineVec<Seg, 4>,
    /// Out-of-line specs for non-plain or special parameter expansions.
    pub(super) params: LazyInlineVec<ParamSpec, 4>,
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
    pub(super) fn words(&mut self, segs: &mut Segs) -> Wr<()> {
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
