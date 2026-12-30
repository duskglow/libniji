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
pub mod arith;
mod expand;
mod parse;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

use expand::{Expander, Field, Kind, Pieces, format_i64, format_usize, has_glob_magic};
use parse::{Form, Name, Op, ParamSpec, Parser, Seg, Segs, Span};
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
