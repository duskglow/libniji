//! `LC_COLLATE` (spec Appendix D.1.4) from a locale source's collation statements.
//!
//! The source orders *items*: collating symbols, characters, collating elements (contractions)
//! and the undefined characters. Each character or element line gives its weights per level as
//! references to items; a weight's value is its item's place in the final order. The writer
//! keeps the order as a linked list (`reorder-after` inserts after an existing item, and a line
//! for an item already placed moves it), numbers it, then writes the multibyte and wide lookup
//! tables (D.1.4 "Element lookup") with each element's weights.
//!
//! Settled by comparing keys with the reference's compiled locales (black-box probe):
//! * every character the source does not order shares one element, placed after the symbols
//!   listed before the first `order_start` and before every character, wherever an `UNDEFINED`
//!   line stands; its weights are that line's, or without one empty at every level but the
//!   last, where it has its own place;
//! * a line under `reorder-after` that moves a character keeps the rules of its section;
//! * in the multibyte tables each byte of a sequence that is not an ordered character is an
//!   element of its own with the undefined weights;
//! * `..` on a line of its own orders the characters between the code points of the lines
//!   before and after it; `..` as a weight is the character itself.
//!
//! The weight numbers are libniji's own (D-31.20): the order of keys equals the reference's,
//! their bytes need not.
#![allow(clippy::arithmetic_side_effects)] // positions and offsets count items of one source (far below u32::MAX; table sizes checked when written)
#![allow(clippy::indexing_slicing)] // node ids the order itself returned (never from the source), and byte positions checked against their length first

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::build::{File, MAGIC};
use crate::charset::Charset;
use crate::lex::{self, Tok};
use crate::source::Stmt;
use crate::{Error, ErrorKind, Result, TryVec};

/// Level rule bits (D.1.4 `_NL_COLLATE_RULESETS`).
const FORWARD: u8 = 1;
const BACKWARD: u8 = 2;
const POSITION: u8 = 4;

/// The most levels a ruleset may have.
const MAX_LEVELS: usize = 16;

/// An item of the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    /// The list's head (no item).
    Head,
    /// A collating symbol, by id.
    Sym(u32),
    /// A character.
    Char(u32),
    /// A collating element, by id.
    Elem(u32),
    /// The characters of a `..` line not yet placed one by one, by id ([`Collation::runs`]).
    Run(u32),
    /// The undefined characters.
    Undef,
}

/// One weight of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wt {
    /// The place of an item.
    Of(Key),
    /// The item itself (`..`, or a level the line leaves out).
    Me,
}

#[derive(Debug)]
struct Node {
    key: Key,
    /// Weights per level (`None`: a symbol or an item without weights).
    weights: Option<TryVec<TryVec<Wt>>>,
    ruleset: u8,
    prev: usize,
    next: usize,
    live: bool,
}

/// The order being built.
struct Order {
    nodes: TryVec<Node>,
    at: BTreeMap<Key, usize>,
    tail: usize,
}

impl Order {
    fn new() -> Result<Order> {
        let mut nodes = TryVec::new();
        nodes.push(Node { key: Key::Head, weights: None, ruleset: 0, prev: 0, next: usize::MAX, live: true })?;
        Ok(Order { nodes, at: BTreeMap::new(), tail: 0 })
    }

    fn unlink(&mut self, i: usize) {
        let (p, n) = (self.nodes[i].prev, self.nodes[i].next);
        self.nodes[p].next = n;
        if n == usize::MAX {
            self.tail = p;
        } else {
            self.nodes[n].prev = p;
        }
        self.nodes[i].live = false;
    }

    /// Place `key` after node `after` (moving it if it is placed already); the new node.
    fn place(&mut self, key: Key, weights: Option<TryVec<TryVec<Wt>>>, ruleset: u8, after: usize) -> Result<usize> {
        let mut after = after;
        if let Some(&old) = self.at.get(&key) {
            if old == after {
                after = self.nodes[old].prev;
            }
            self.unlink(old);
        }
        let i = self.nodes.len();
        let next = self.nodes[after].next;
        self.nodes.push(Node { key, weights, ruleset, prev: after, next, live: true })?;
        self.nodes[after].next = i;
        if next == usize::MAX {
            self.tail = i;
        } else {
            self.nodes[next].prev = i;
        }
        self.at.insert(key, i);
        Ok(i)
    }
}

/// The collation statements, parsed.
struct Collation {
    order: Order,
    levels: usize,
    rulesets: TryVec<TryVec<u8>>,
    elems: TryVec<TryVec<u32>>,
    /// `UNDEFINED` was written (its node is `Key::Undef`).
    explicit_undef: bool,
    /// The first node placed inside an `order_start` section.
    first_in_section: Option<usize>,
    /// The `..` lines, by id: the code points strictly between the lines before and after.
    runs: TryVec<(u32, u32)>,
    /// The runs still one node each, by their first code point: their characters are not in
    /// `order.at` until [`expand`] places them (a run of all of Unicode stays one node when the
    /// order is plain code point order, which is then written without rules).
    open: BTreeMap<u32, u32>,
}

/// Place the characters of run `id` one by one where its node is (each with the run's weights,
/// skipping those the charmap lacks or the order has already, as an eager `..` would have).
fn expand(c: &mut Collation, cs: &Charset, id: u32) -> Result<()> {
    let Some(&(lo, hi)) = c.runs.get(usize::try_from(id).unwrap_or(usize::MAX)) else { return Ok(()) };
    c.open.remove(&lo.saturating_add(1));
    let Some(node) = c.order.at.remove(&Key::Run(id)) else { return Ok(()) };
    let ws = c.order.nodes[node].weights.take().ok_or(Error::syntax(0, "a run without weights"))?;
    let ruleset = c.order.nodes[node].ruleset;
    let mut after = node;
    for cp in lo.saturating_add(1)..hi {
        if !cs.has(cp) || c.order.at.contains_key(&Key::Char(cp)) {
            continue;
        }
        after = c.order.place(Key::Char(cp), Some(clone_weights(&ws)?), ruleset, after)?;
    }
    c.order.unlink(node);
    Ok(())
}

/// The open run holding `cp`, if any.
fn run_of(c: &Collation, cp: u32) -> Option<u32> {
    let (_, &id) = c.open.range(..=cp).next_back()?;
    let &(_, hi) = c.runs.get(usize::try_from(id).ok()?)?;
    (cp < hi).then_some(id)
}

/// Expand the open run holding `cp` (a line is about to name that character).
fn touch(c: &mut Collation, cs: &Charset, cp: u32) -> Result<()> {
    match run_of(c, cp) {
        Some(id) => expand(c, cs, id),
        None => Ok(()),
    }
}

/// Split `toks` at `;`.
fn fields(toks: &[Tok]) -> impl Iterator<Item = &[Tok]> {
    toks.split(|t| matches!(t, Tok::Semi))
}

/// The ids of the names of a string's `<name>` list.
fn names(raw: &[u8], esc: u8) -> Result<TryVec<TryVec<u8>>> {
    let mut out = TryVec::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'<' {
            return Err(Error::syntax(0, "a weight string holds text that is not a <name>"));
        }
        let mut name = TryVec::new();
        i += 1;
        while i < raw.len() && raw[i] != b'>' {
            if raw[i] == esc && i + 1 < raw.len() {
                i += 1;
            }
            name.push(raw[i])?;
            i += 1;
        }
        i += 1;
        out.push(name)?;
    }
    Ok(out)
}

/// The names of a symbol range `a..b` (a shared prefix, then hexadecimal numbers of one width).
fn name_range(a: &[u8], b: &[u8], f: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let bad = Error::syntax(0, "a symbol range whose ends differ in more than a hexadecimal number");
    if a.len() != b.len() {
        return Err(bad);
    }
    let hex_from = |s: &[u8]| s.iter().rposition(|c| !c.is_ascii_hexdigit()).map_or(0, |p| p + 1);
    let mut start = hex_from(a).max(hex_from(b));
    while start < a.len() && a[..start] != b[..start] {
        start += 1;
    }
    if start >= a.len() || a[..start] != b[..start] {
        return Err(bad);
    }
    let num = |s: &[u8]| core::str::from_utf8(s).ok().and_then(|t| u32::from_str_radix(t, 16).ok());
    let (Some(lo), Some(hi)) = (num(&a[start..]), num(&b[start..])) else { return Err(bad) };
    let width = a.len() - start;
    for v in lo..=hi {
        let mut name = TryVec::from_slice(&a[..start])?;
        for k in (0..width).rev() {
            let d = (v >> (4 * k)) & 15;
            name.push(b"0123456789ABCDEF"[usize::try_from(d).unwrap_or(0)])?;
        }
        f(&name)?;
    }
    Ok(())
}

struct Names {
    syms: BTreeMap<Vec<u8>, u32>,
    elems: BTreeMap<Vec<u8>, u32>,
}

impl Names {
    fn key(&self, name: &[u8], no: u32) -> Result<Key> {
        if let Some(&e) = self.elems.get(name) {
            return Ok(Key::Elem(e));
        }
        if let Some(&s) = self.syms.get(name) {
            return Ok(Key::Sym(s));
        }
        lex::ucs_name(name).map(Key::Char).ok_or(Error::syntax(no, "an unknown collating symbol"))
    }
}

/// The rule byte of one level field (`forward`, `backward`, `position`, joined by `,`).
fn rule(field: &[Tok], no: u32) -> Result<u8> {
    let mut r = 0;
    for t in field {
        match t {
            Tok::Word(w) if w.as_slice() == b"forward" => r |= FORWARD,
            Tok::Word(w) if w.as_slice() == b"backward" => r |= BACKWARD,
            Tok::Word(w) if w.as_slice() == b"position" => r |= POSITION,
            Tok::Comma => {}
            _ => return Err(Error::syntax(no, "an unknown level rule")),
        }
    }
    if r & (FORWARD | BACKWARD) == 0 {
        r |= FORWARD;
    }
    Ok(r)
}

/// The weights of a line after its first token (`None` with no weights: the item itself at every level).
fn weights(toks: &[Tok], levels: usize, n: &Names, esc: u8, no: u32) -> Result<TryVec<TryVec<Wt>>> {
    let mut out: TryVec<TryVec<Wt>> = TryVec::new();
    if !toks.is_empty() {
        for f in fields(toks) {
            let mut w = TryVec::new();
            match f {
                [Tok::Word(x)] if x.as_slice() == b"IGNORE" => {}
                [Tok::Word(x)] if x.as_slice() == b".." || x.as_slice() == b"..." => w.push(Wt::Me)?,
                [Tok::Sym(s)] => w.push(Wt::Of(n.key(s, no)?))?,
                [Tok::Str(raw)] => {
                    for name in names(raw, esc).map_err(|e| Error { line: no, ..e })?.iter() {
                        w.push(Wt::Of(n.key(name, no)?))?;
                    }
                }
                [] => w.push(Wt::Me)?,
                _ => return Err(Error::syntax(no, "a weight is not a symbol, a string, IGNORE or ..")),
            }
            out.push(w)?;
        }
    }
    if out.len() > levels {
        return Err(Error::syntax(no, "more weights than levels"));
    }
    while out.len() < levels {
        let mut w = TryVec::new();
        w.push(Wt::Me)?;
        out.push(w)?;
    }
    Ok(out)
}

fn clone_weights(ws: &[TryVec<Wt>]) -> Result<TryVec<TryVec<Wt>>> {
    let mut out = TryVec::with_capacity(ws.len())?;
    for w in ws {
        out.push(w.try_clone()?)?;
    }
    Ok(out)
}

fn parse(stmts: &[Stmt], cs: &Charset) -> Result<Collation> {
    let mut c = Collation {
        order: Order::new()?,
        levels: 0,
        rulesets: TryVec::new(),
        elems: TryVec::new(),
        explicit_undef: false,
        first_in_section: None,
        runs: TryVec::new(),
        open: BTreeMap::new(),
    };
    let mut n = Names { syms: BTreeMap::new(), elems: BTreeMap::new() };
    let mut defined: TryVec<TryVec<u8>> = TryVec::new();
    // `ifdef` nesting: whether each open branch is taken.
    let mut cond: TryVec<(bool, bool)> = TryVec::new();
    let mut in_section = false;
    let mut ruleset: u8 = 0;
    // Where the next line goes (`reorder-after` moves it), or the tail.
    let mut cursor: Option<usize> = None;
    // `..` waiting for the next line: the node it follows, its weights and the code point before it.
    let mut ellipsis: Option<(usize, TryVec<TryVec<Wt>>, u32)> = None;
    for s in stmts {
        let kw = s.keyword();
        let no = s.no;
        let args = s.args();
        let arg_word = || args.first().and_then(Tok::word).unwrap_or(&[]);
        match kw {
            b"ifdef" | b"ifndef" => {
                let on = defined.iter().any(|d| d.as_slice() == arg_word());
                let on = if kw == b"ifdef" { on } else { !on };
                let outer = cond.iter().all(|c| c.0);
                cond.push((on && outer, on))?;
                continue;
            }
            b"else" => {
                let outer = cond.len() < 2 || cond[..cond.len() - 1].iter().all(|c| c.0);
                let Some(top) = cond.last_mut() else { return Err(Error::syntax(no, "else without ifdef")) };
                *top = (!top.1 && outer, true);
                continue;
            }
            b"endif" => {
                cond.pop().ok_or(Error::syntax(no, "endif without ifdef"))?;
                continue;
            }
            _ => {}
        }
        if !cond.iter().all(|c| c.0) {
            continue;
        }
        match kw {
            b"define" => defined.push(TryVec::from_slice(arg_word())?)?,
            b"script" => {}
            b"collating-symbol" => {
                let mut add = |name: &[u8]| -> Result<()> {
                    let id = u32::try_from(n.syms.len()).unwrap_or(u32::MAX);
                    if !n.syms.contains_key(name) {
                        n.syms.insert(TryVec::from_slice(name)?.into_inner(), id);
                    }
                    Ok(())
                };
                match args {
                    [Tok::Sym(a)] => add(a)?,
                    [Tok::Sym(a), Tok::Word(d), Tok::Sym(b)] if d.as_slice() == b".." => name_range(a, b, &mut add).map_err(|e| Error { line: no, ..e })?,
                    _ => return Err(Error::syntax(no, "collating-symbol needs a <name>")),
                }
            }
            b"collating-element" => {
                let (Some(Tok::Sym(name)), Some(Tok::Word(from)), Some(Tok::Str(raw))) = (args.first(), args.get(1), args.get(2)) else {
                    return Err(Error::syntax(no, "collating-element needs <name> from \"string\""));
                };
                if from.as_slice() != b"from" {
                    return Err(Error::syntax(no, "collating-element needs from"));
                }
                let seq = lex::decode_string(raw, s.esc, no)?;
                if seq.len() < 2 {
                    return Err(Error::syntax(no, "a collating element needs two characters or more"));
                }
                match n.elems.get(name.as_slice()) {
                    Some(&id) => {
                        if let Some(old) = c.elems.get_mut(usize::try_from(id).unwrap_or(usize::MAX)) {
                            *old = seq;
                        }
                    }
                    None => {
                        let id = u32::try_from(c.elems.len()).unwrap_or(u32::MAX);
                        c.elems.push(seq)?;
                        n.elems.insert(name.try_clone()?.into_inner(), id);
                    }
                }
            }
            b"order_start" => {
                let mut rules = TryVec::new();
                for f in fields(args) {
                    if let [Tok::Sym(_)] = f {
                        continue; // the section's script name
                    }
                    rules.push(rule(f, no)?)?;
                }
                if rules.is_empty() {
                    rules.push(FORWARD)?;
                }
                if rules.len() > MAX_LEVELS {
                    return Err(Error::syntax(no, "too many levels"));
                }
                if c.levels == 0 {
                    c.levels = rules.len();
                } else if c.levels != rules.len() {
                    return Err(Error::syntax(no, "sections with different numbers of levels"));
                }
                let at = match c.rulesets.iter().position(|r| r.as_slice() == rules.as_slice()) {
                    Some(at) => at,
                    None => {
                        c.rulesets.push(rules)?;
                        c.rulesets.len() - 1
                    }
                };
                ruleset = u8::try_from(at).map_err(|_| Error::syntax(no, "too many level rule sets"))?;
                in_section = true;
                cursor = None;
            }
            b"order_end" => {
                in_section = false;
                cursor = None;
            }
            b"reorder-after" => {
                let [Tok::Sym(a)] = args else { return Err(Error::syntax(no, "reorder-after needs a <name>")) };
                let k = n.key(a, no)?;
                if let Key::Char(cp) = k {
                    touch(&mut c, cs, cp)?;
                }
                let &at = c.order.at.get(&k).ok_or(Error::syntax(no, "reorder-after names an item without a place"))?;
                ruleset = c.order.nodes[at].ruleset;
                cursor = Some(at);
            }
            b"reorder-end" => cursor = None,
            b"reorder-sections-after" | b"reorder-sections-end" => {
                return Err(Error::syntax(no, "reorder-sections-after is not supported"));
            }
            _ => {
                // An order line: an item (or UNDEFINED, or an ellipsis), then its weights.
                let toks = s.toks.as_slice();
                let rest = toks.get(1..).unwrap_or(&[]);
                let after = cursor.unwrap_or(c.order.tail);
                let levels = c.levels;
                let placed = match toks.first() {
                    Some(Tok::Word(w)) if w.as_slice() == b".." || w.as_slice() == b"..." => {
                        let prev = c.order.nodes[after].key;
                        let Key::Char(cp) = prev else { return Err(Error::syntax(no, "an ellipsis not after a character")) };
                        ellipsis = Some((after, weights(rest, levels, &n, s.esc, no)?, cp));
                        continue;
                    }
                    Some(Tok::Word(w)) if w.as_slice() == b"UNDEFINED" => {
                        c.explicit_undef = true;
                        let ws = weights(rest, levels, &n, s.esc, no)?;
                        c.order.place(Key::Undef, Some(ws), ruleset, after)?
                    }
                    Some(Tok::Sym(name)) => {
                        // An item that is no character of the charmap and no declared symbol or
                        // element: its line is skipped, like an undefined name in LC_CTYPE (spec §31.8).
                        let Ok(k) = n.key(name, no) else { continue };
                        // A run's node is never the tail or the cursor, so `after` outlives this.
                        if let Key::Char(cp) = k {
                            touch(&mut c, cs, cp)?;
                        }
                        let mut after = after;
                        if let Some((from, ws, lo)) = ellipsis.take() {
                            let Key::Char(hi) = k else { return Err(Error::syntax(no, "an ellipsis not before a character")) };
                            after = from;
                            let first = lo.saturating_add(1);
                            if first < hi {
                                // The characters between stay one node (`expand` places them when a
                                // later line names one, or for the tables). Open runs are disjoint:
                                // one this overlaps is placed first, so its characters keep their
                                // places as with an eager `..`.
                                while let Some((_, &id)) = c.open.range(..hi).next_back() {
                                    if c.runs.get(usize::try_from(id).unwrap_or(usize::MAX)).is_some_and(|r| r.1 > first) {
                                        expand(&mut c, cs, id)?;
                                    } else {
                                        break;
                                    }
                                }
                                let id = u32::try_from(c.runs.len()).map_err(|_| Error::syntax(no, "too many ellipses"))?;
                                c.runs.push((lo, hi))?;
                                c.open.insert(first, id);
                                after = c.order.place(Key::Run(id), Some(ws), ruleset, after)?;
                            }
                        }
                        let ws = if matches!(k, Key::Sym(_)) && rest.is_empty() { None } else { Some(weights(rest, levels, &n, s.esc, no)?) };
                        // A line under reorder-after moves an item placed already: it keeps its
                        // section's rules (tr_TR moves letters after symbols of no section).
                        let rules = match (cursor, c.order.at.get(&k)) {
                            (Some(_), Some(&old)) => c.order.nodes[old].ruleset,
                            _ => ruleset,
                        };
                        c.order.place(k, ws, rules, after)?
                    }
                    _ => return Err(Error::syntax(no, "an unknown collation statement")),
                };
                if cursor.is_some() {
                    cursor = Some(placed);
                }
                if in_section && c.first_in_section.is_none() {
                    c.first_in_section = Some(placed);
                }
            }
        }
    }
    if ellipsis.is_some() {
        return Err(Error::syntax(0, "an ellipsis at the end of the order"));
    }
    if !cond.is_empty() {
        return Err(Error::syntax(0, "ifdef without endif"));
    }
    Ok(c)
}

/// Prefix-free, order-keeping byte codes for the ranks `0..n` of one level's weights: every
/// code byte is in `2..=255` (never `0`, the key terminator, or `1`, the level separator),
/// using 1-, 2-, and 3-byte codes with disjoint lead-byte ranges so low ranks stay compact.
struct Codes {
    one: usize,
    two: usize,
}

impl Codes {
    /// Digit range `2..=255` (254 values per byte, excluding `0` and `1`).
    const RADIX: usize = 254;
    const RADIX2: usize = Self::RADIX * Self::RADIX;
    /// Keep at least this many 1-byte codes whenever `n` fits, so `UNDEFINED` and early ranks
    /// encode as 1 byte instead of bloating sort keys.
    const MIN_ONE: usize = 16;
    const MAX_ONE_TWO: usize = Self::MIN_ONE + (Self::RADIX - Self::MIN_ONE) * Self::RADIX;
    const MAX_WITH_MIN_ONE: usize = Self::MIN_ONE + (Self::RADIX - Self::MIN_ONE) * Self::RADIX2;
    const STEP_THREE: usize = Self::RADIX2 - Self::RADIX;

    fn new(n: usize) -> Codes {
        if n <= Self::RADIX {
            return Codes { one: Self::RADIX, two: 0 };
        }
        let three = if n <= Self::MAX_ONE_TWO {
            0
        } else if n <= Self::MAX_WITH_MIN_ONE {
            (n - Self::MAX_ONE_TWO).div_ceil(Self::STEP_THREE)
        } else if n <= Self::RADIX * Self::RADIX2 {
            (n - Self::RADIX2).div_ceil(Self::STEP_THREE)
        } else {
            return Codes { one: 0, two: 0 };
        };
        let base = Self::RADIX + three * (Self::RADIX2 - 1);
        let two = n.saturating_sub(base).div_ceil(Self::RADIX - 1);
        Codes { one: Self::RADIX - three - two, two }
    }

    fn put(&self, r: usize, out: &mut TryVec<u8>) -> Result<()> {
        let b = |v: usize| u8::try_from(v).map_err(|_| Error::syntax(0, "too many weights in one level"));
        let two_cap = self.two * Self::RADIX;
        if r < self.one {
            out.push(b(2 + r)?)?;
        } else if r - self.one < two_cap {
            let x = r - self.one;
            out.push(b(2 + self.one + x / Self::RADIX)?)?;
            out.push(b(2 + x % Self::RADIX)?)?;
        } else {
            let x = r - self.one - two_cap;
            out.push(b(2 + self.one + self.two + x / Self::RADIX2)?)?;
            out.push(b(2 + (x / Self::RADIX) % Self::RADIX)?)?;
            out.push(b(2 + x % Self::RADIX)?)?;
        }
        Ok(())
    }
}

/// One element to write: its multibyte bytes, its code points, ruleset and weights per level.
struct Out {
    bytes: Option<TryVec<u8>>,
    cps: TryVec<u32>,
    ruleset: u8,
    weights: TryVec<TryVec<u32>>,
}

/// What a source without an `order_start` gets: refused, nothing written even with `-c` (probed:
/// status 1, no file; a section of `collating-symbol` lines alone too). The line is the END line's.
pub const EMPTY: Error = Error { kind: ErrorKind::Refused, line: 0, what: "LC_COLLATE: empty category description not allowed" };

/// Write `LC_COLLATE` for the statements `stmts` (after `copy`) and the charmap `cs`;
/// `defaults`: the category the source does not define (no rules, D-31.29).
pub fn write(stmts: &[Stmt], cs: &Charset, defaults: bool) -> Result<TryVec<u8>> {
    let mut c = parse(stmts, cs)?;
    if c.levels == 0 {
        if !defaults {
            return Err(EMPTY);
        }
        // No rules: code point order (D.1.4 `_NL_COLLATE_NRULES` 0), the hash size word (0) and no
        // tables: the reference's file for an undefined category, item for item (probed).
        return no_rules(None);
    }
    if code_point_order(&c, cs) {
        return no_rules(Some(cs));
    }
    let mut ids: TryVec<u32> = TryVec::new();
    for &id in c.open.values() {
        ids.push(id)?;
    }
    for &id in ids.iter() {
        expand(&mut c, cs, id)?;
    }
    let mut f = File::new();
    let levels = c.levels;
    // The shared undefined element goes before the first character of the sections, wherever
    // an UNDEFINED line stands (ja_JP's last line: its undefined characters sort first).
    let (ws, rules) = match c.order.at.get(&Key::Undef).copied() {
        Some(u) => {
            if c.first_in_section == Some(u) {
                c.first_in_section = Some(c.order.nodes[u].next).filter(|&n| n != usize::MAX);
            }
            let node = &mut c.order.nodes[u];
            (node.weights.take(), node.ruleset)
        }
        None => (None, 0),
    };
    let ws = match ws {
        Some(ws) => ws,
        None => {
            let mut ws: TryVec<TryVec<Wt>> = TryVec::new();
            for l in 0..levels {
                let mut w = TryVec::new();
                if l + 1 == levels {
                    w.push(Wt::Me)?;
                }
                ws.push(w)?;
            }
            ws
        }
    };
    if let Some(u) = c.order.at.get(&Key::Undef).copied() {
        c.order.unlink(u);
        c.order.at.remove(&Key::Undef);
    }
    let after = c.first_in_section.map_or(c.order.tail, |i| c.order.nodes[i].prev);
    c.order.place(Key::Undef, Some(ws), rules, after)?;
    // Number the order.
    let mut pos: BTreeMap<Key, u32> = BTreeMap::new();
    let mut next: u32 = 2;
    let mut i = c.order.nodes[0].next;
    while i != usize::MAX {
        pos.insert(c.order.nodes[i].key, next);
        next += 1;
        i = c.order.nodes[i].next;
    }
    let resolve = |ws: &TryVec<TryVec<Wt>>, me: u32| -> Result<TryVec<TryVec<u32>>> {
        let mut out = TryVec::new();
        for l in ws.iter() {
            let mut v = TryVec::new();
            for w in l.iter() {
                v.push(match *w {
                    Wt::Me => me,
                    Wt::Of(k) => *pos.get(&k).ok_or(Error::syntax(0, "a weight names an item without a place in the order"))?,
                })?;
            }
            out.push(v)?;
        }
        Ok(out)
    };
    // The undefined element first: its weights are at offset 0, which absent entries name.
    let undef_node = c.order.at.get(&Key::Undef).copied().ok_or(Error::syntax(0, "no undefined element"))?;
    let undef_pos = pos.get(&Key::Undef).copied().unwrap_or(0);
    let undef_ws = c.order.nodes[undef_node].weights.as_ref().ok_or(Error::syntax(0, "UNDEFINED without weights"))?;
    let mut outs: TryVec<Out> = TryVec::new();
    outs.push(Out { bytes: None, cps: TryVec::new(), ruleset: 0, weights: resolve(undef_ws, undef_pos)? })?;
    // Collation-sequence values: each character's place among the characters.
    let mut collseq: BTreeMap<u32, u32> = BTreeMap::new();
    let mut seq: u32 = 0;
    let mut i = c.order.nodes[0].next;
    while i != usize::MAX {
        let node = &c.order.nodes[i];
        i = node.next;
        let Some(ws) = node.weights.as_ref() else { continue };
        let me = pos.get(&node.key).copied().unwrap_or(0);
        let cps = match node.key {
            Key::Char(cp) => {
                collseq.insert(cp, seq);
                seq += 1;
                TryVec::from_slice(&[cp])?
            }
            Key::Elem(e) => c.elems.get(usize::try_from(e).unwrap_or(usize::MAX)).ok_or(Error::syntax(0, "a bad element"))?.try_clone()?,
            _ => continue,
        };
        if !cps.iter().all(|&cp| cs.has(cp)) {
            continue;
        }
        let mut b = TryVec::new();
        let mut ok = true;
        for &cp in cps.iter() {
            ok &= cs.encode(cp, &mut b)?;
        }
        outs.push(Out { bytes: ok.then_some(b), cps, ruleset: node.ruleset, weights: resolve(ws, me)? })?;
    }
    write_tables(&mut f, &c, &outs, &collseq, cs)?;
    f.finish(MAGIC[3])
}

/// Whether the order is plain code point order: every character of the charmap placed, in
/// increasing code point order, each weighted by itself at every level, the first level not
/// backward, no collating element and no `UNDEFINED` line. Such an order compares strings as
/// their code points do, which a file without rules states in 1.4 KB where the tables for all of
/// Unicode take megabytes (D-31.31). Open runs are checked as ranges, never expanded.
fn code_point_order(c: &Collation, cs: &Charset) -> bool {
    if c.explicit_undef {
        return false;
    }
    let me = |ws: &Option<TryVec<TryVec<Wt>>>, cp: Option<u32>| {
        ws.as_ref().is_some_and(|ws| ws.iter().all(|l| matches!(l.as_slice(), [Wt::Me]) || cp.is_some_and(|cp| l.as_slice() == [Wt::Of(Key::Char(cp))])))
    };
    let forward = |r: u8| c.rulesets.get(usize::from(r)).and_then(|r| r.first()).is_some_and(|&r| r & BACKWARD == 0);
    // The code points placed, as increasing inclusive ranges.
    let mut covered: TryVec<(u32, u32)> = TryVec::new();
    let mut i = c.order.nodes[0].next;
    while i != usize::MAX {
        let node = &c.order.nodes[i];
        i = node.next;
        let (lo, hi) = match node.key {
            Key::Head | Key::Sym(_) => continue,
            Key::Elem(_) | Key::Undef => return false,
            Key::Char(cp) if !cs.has(cp) => continue,
            Key::Char(cp) if me(&node.weights, Some(cp)) => (cp, cp),
            Key::Run(id) if me(&node.weights, None) => {
                // A character of the run's range placed by its own line is before the run (its code
                // point at least the run's first) or after it (at most the run's last): out of order.
                let Some(&(lo, hi)) = c.runs.get(usize::try_from(id).unwrap_or(usize::MAX)) else { return false };
                (lo + 1, hi - 1)
            }
            _ => return false,
        };
        if !forward(node.ruleset) {
            return false;
        }
        // Adjacent ranges merge (an order written line by line is one range).
        match covered.last_mut() {
            Some(l) if l.1 >= lo => return false,
            Some(l) if l.1.checked_add(1) == Some(lo) => l.1 = hi,
            _ => {
                if covered.push((lo, hi)).is_err() {
                    return false;
                }
            }
        }
    }
    // Every character of the charmap is in a range (a run's range holds every character between
    // its ends that the charmap has, none being placed elsewhere), and the charmap's byte order
    // is its code point order: a file without rules compares the bytes (strcoll) and the code
    // points (wcscoll), which agree only then (UTF-8 and ISO-8859-1 yes, KOI8-R no).
    let mut last: Option<u32> = None;
    cs.map().mappings().all(|(cp, _, _)| {
        let k = covered.partition_point(|r| r.1 < cp);
        let rising = last.is_none_or(|l| l < cp);
        last = Some(cp);
        rising && covered.get(k).is_some_and(|r| r.0 <= cp)
    })
}

/// A file without rules (code point order): with `cs`, the collation-sequence values of the
/// bytes and of the first 256 code points (each its own value) and the codeset name, as in the
/// reference's compiled C.UTF-8 (probed); without, nothing more (an undefined category).
fn no_rules(cs: Option<&Charset>) -> Result<TryVec<u8>> {
    let mut f = File::new();
    f.word(0)?; // 0 NRULES
    for _ in 1..13 {
        f.raw(true, TryVec::new())?;
    }
    f.word(0)?; // 13 the collating-symbol hash size
    f.raw(true, TryVec::new())?;
    f.raw(true, TryVec::new())?;
    match cs {
        None => {
            for _ in 16..19 {
                f.raw(true, TryVec::new())?;
            }
        }
        Some(cs) => {
            let mut seqmb = TryVec::with_capacity(256)?;
            for b in 0..=255u8 {
                seqmb.push(b)?;
            }
            f.raw(false, seqmb)?; // 16 COLLSEQMB
            f.raw(true, crate::ctype::table_u32(&|cp| (cp < 256).then_some(cp), u32::MAX)?)?; // 17 COLLSEQWC
            let mut name = TryVec::from_slice(cs.name())?;
            name.push(0)?;
            f.raw(false, name)?; // 18 CODESET
        }
    }
    f.finish(MAGIC[3])
}

/// Store `data` in `pool`, sharing identical runs; its offset in units of `unit` bytes.
fn share(pool: &mut TryVec<u8>, seen: &mut BTreeMap<Vec<u8>, usize>, data: TryVec<u8>, unit: usize) -> Result<usize> {
    if let Some(&at) = seen.get(data.as_slice()) {
        return Ok(at);
    }
    let at = pool.len() / unit;
    pool.extend_from_slice(&data)?;
    seen.insert(data.into_inner(), at);
    Ok(at)
}

fn entry(ruleset: u8, offset: usize) -> Result<i32> {
    if offset >= 1 << 24 {
        return Err(Error::syntax(0, "the weight table is over 16 MiB"));
    }
    i32::try_from(u32::from(ruleset) << 24 | u32::try_from(offset).unwrap_or(0)).map_err(|_| Error::syntax(0, "too many level rule sets"))
}

fn write_tables(f: &mut File, c: &Collation, outs: &[Out], collseq: &BTreeMap<u32, u32>, cs: &Charset) -> Result<()> {
    let levels = c.levels;
    // Per level, the ranks of the weights used, for the multibyte codes.
    let mut codes: TryVec<(BTreeMap<u32, usize>, Codes)> = TryVec::new();
    for l in 0..levels {
        let mut used: BTreeMap<u32, usize> = BTreeMap::new();
        for o in outs.iter().filter(|o| o.bytes.is_some() || o.cps.is_empty()) {
            for &w in o.weights[l].iter() {
                used.insert(w, 0);
            }
        }
        for (r, v) in used.values_mut().enumerate() {
            *v = r;
        }
        let n = used.len();
        codes.push((used, Codes::new(n)))?;
    }
    let mut wmb: TryVec<u8> = TryVec::new();
    let mut wwc: TryVec<u8> = TryVec::new();
    let mut seen_mb: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    let mut seen_wc: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    // Per element: (multibyte entry, wide entry).
    let mut ents: TryVec<(i32, i32)> = TryVec::new();
    for o in outs {
        let mut mb = TryVec::new();
        let mut wc = TryVec::new();
        for (l, ws) in o.weights.iter().enumerate() {
            let mut b = TryVec::new();
            for &w in ws.iter() {
                if let Some(&r) = codes[l].0.get(&w) {
                    codes[l].1.put(r, &mut b)?;
                }
            }
            mb.push(u8::try_from(b.len()).map_err(|_| Error::syntax(0, "an element's weights at one level are over 255 bytes"))?)?;
            mb.extend_from_slice(&b)?;
            wc.extend_from_slice(&u32::try_from(ws.len()).unwrap_or(0).to_le_bytes())?;
            for &w in ws.iter() {
                wc.extend_from_slice(&w.to_le_bytes())?;
            }
        }
        let m = share(&mut wmb, &mut seen_mb, mb, 1)?;
        let w = share(&mut wwc, &mut seen_wc, wc, 4)?;
        ents.push((entry(o.ruleset, m)?, entry(o.ruleset, w)?))?;
    }
    // Multibyte lookup: one-byte elements in TABLEMB, longer ones in lists by their first byte.
    let mut tablemb = [0i32; 256];
    let mut lists: BTreeMap<u8, TryVec<(usize, i32)>> = BTreeMap::new();
    for (k, o) in outs.iter().enumerate().skip(1) {
        let Some(b) = o.bytes.as_ref() else { continue };
        match b.as_slice() {
            [one] => tablemb[usize::from(*one)] = ents[k].0,
            [first, ..] => lists.entry(*first).or_default().push((k, ents[k].0))?,
            [] => {}
        }
    }
    let mut extramb: TryVec<u8> = TryVec::new();
    extramb.extend_from_slice(&[0; 4])?;
    for (&first, list) in lists.iter_mut() {
        let rest = |k: usize| outs[k].bytes.as_ref().map_or(&[][..], |b| b.get(1..).unwrap_or(&[]));
        list.sort_by(|a, b| rest(b.0).len().cmp(&rest(a.0).len()).then(rest(a.0).cmp(rest(b.0))));
        let own = tablemb[usize::from(first)];
        let at = i32::try_from(extramb.len()).map_err(|_| Error::syntax(0, "the element lists are too large"))?;
        tablemb[usize::from(first)] = -at;
        let mut last: Option<&[u8]> = None;
        for &(k, e) in list.iter() {
            let r = rest(k);
            if last == Some(r) {
                continue; // two elements with the same bytes: the first placed wins
            }
            last = Some(r);
            extramb.extend_from_slice(&e.to_le_bytes())?;
            extramb.push(u8::try_from(r.len()).map_err(|_| Error::syntax(0, "a collating element over 255 bytes"))?)?;
            extramb.extend_from_slice(r)?;
            while !extramb.len().is_multiple_of(4) {
                extramb.push(0)?;
            }
        }
        extramb.extend_from_slice(&own.to_le_bytes())?;
        extramb.extend_from_slice(&[0; 4])?;
    }
    // Wide lookup: code points in TABLEWC, elements in lists by their first code point.
    let mut single: BTreeMap<u32, i32> = BTreeMap::new();
    let mut wlists: BTreeMap<u32, TryVec<usize>> = BTreeMap::new();
    for (k, o) in outs.iter().enumerate().skip(1) {
        match o.cps.as_slice() {
            [one] => {
                single.insert(*one, ents[k].1);
            }
            [first, ..] => wlists.entry(*first).or_default().push(k)?,
            [] => {}
        }
    }
    let mut extrawc: TryVec<u8> = TryVec::new();
    extrawc.extend_from_slice(&[0; 4])?;
    let mut wide: BTreeMap<u32, i32> = single.clone();
    for (&first, list) in wlists.iter_mut() {
        let rest = |k: usize| outs[k].cps.get(1..).unwrap_or(&[]);
        list.sort_by(|&a, &b| rest(b).len().cmp(&rest(a).len()).then(rest(a).cmp(rest(b))));
        let at = i32::try_from(extrawc.len() / 4).map_err(|_| Error::syntax(0, "the element lists are too large"))?;
        let mut last: Option<&[u32]> = None;
        for &k in list.iter() {
            let r = rest(k);
            if last == Some(r) {
                continue;
            }
            last = Some(r);
            extrawc.extend_from_slice(&ents[k].1.to_le_bytes())?;
            extrawc.extend_from_slice(&u32::try_from(r.len()).unwrap_or(0).to_le_bytes())?;
            for &cp in r {
                extrawc.extend_from_slice(&cp.to_le_bytes())?;
            }
        }
        extrawc.extend_from_slice(&single.get(&first).copied().unwrap_or(0).to_le_bytes())?;
        extrawc.extend_from_slice(&[0; 4])?;
        wide.insert(first, -at);
    }
    let tablewc = crate::ctype::table_i32(&|cp| wide.get(&cp).copied())?;
    // Collation sequence by byte (one-byte characters only; 0xff otherwise) and by code point.
    let mut seqmb = [0xffu8; 256];
    let mut bytes: TryVec<(u32, u8)> = TryVec::new();
    for b in 0..=255u8 {
        if let Some(&s) = cs.byte_char(b).and_then(|cp| collseq.get(&cp)) {
            bytes.push((s, b))?;
        }
    }
    bytes.sort_unstable();
    for (r, &(_, b)) in bytes.iter().enumerate() {
        seqmb[usize::from(b)] = u8::try_from(r).unwrap_or(0xff);
    }
    let seqwc = crate::ctype::table_u32(&|cp| collseq.get(&cp).copied(), u32::MAX)?;

    f.word(u32::try_from(levels).unwrap_or(0))?; // 0 NRULES
    let mut rs = TryVec::new();
    for r in c.rulesets.iter() {
        rs.extend_from_slice(r)?;
    }
    f.raw(false, rs)?; // 1 RULESETS
    f.raw(true, i32s(&tablemb)?)?; // 2 TABLEMB
    f.raw(false, wmb)?; // 3 WEIGHTMB
    f.raw(true, extramb)?; // 4 EXTRAMB
    f.raw(true, TryVec::from_slice(&[0; 4])?)?; // 5 INDIRECTMB
    for _ in 6..9 {
        f.raw(true, TryVec::new())?;
    }
    f.raw(true, tablewc)?; // 9 TABLEWC
    f.raw(true, wwc)?; // 10 WEIGHTWC
    f.raw(true, extrawc)?; // 11 EXTRAWC
    f.raw(true, TryVec::from_slice(&[0; 4])?)?; // 12 INDIRECTWC
    // 13-15: the collating-symbol hash (names for `[[.name.]]`): one empty slot.
    f.word(1)?;
    f.raw(true, TryVec::from_slice(&[0; 8])?)?;
    f.raw(true, TryVec::new())?;
    f.raw(false, TryVec::from_slice(&seqmb)?)?; // 16 COLLSEQMB
    f.raw(true, seqwc)?; // 17 COLLSEQWC
    let mut name = TryVec::from_slice(cs.name())?;
    name.push(0)?;
    f.raw(false, name)?; // 18 CODESET
    Ok(())
}

fn i32s(v: &[i32]) -> Result<TryVec<u8>> {
    let mut out = TryVec::with_capacity(4 * v.len())?;
    for x in v {
        out.extend_from_slice(&x.to_le_bytes())?;
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::Codes;
    use crate::TryVec;

    fn encode(codes: &Codes, r: usize) -> Vec<u8> {
        let mut out = TryVec::new();
        codes.put(r, &mut out).unwrap();
        out.into_inner()
    }

    /// no spec clause (LC_COLLATE weight encoding invariant): every byte of every encoded rank is
    /// in `2..=255` (never `0x00` or `0x01`), codes are strictly increasing and prefix-free, and
    /// low ranks stay compact across 1-, 2-, and 3-byte regimes.
    #[test]
    fn codes_never_emit_nul_or_separator_and_preserve_order() {
        for n in [1, 10, 254, 255, 507, 508, 1000, 50_709, 60_468, 60_469, 64_263, 64_516, 64_769, 64_770, 70_000] {
            let c = Codes::new(n);
            assert!(c.one >= Codes::MIN_ONE, "n={n}: expected at least {} one-byte codes, got {}", Codes::MIN_ONE, c.one);
            let mut prev: Option<Vec<u8>> = None;
            for r in 0..n {
                let cur = encode(&c, r);
                assert!((1..=3).contains(&cur.len()), "n={n} r={r}: bad length {}", cur.len());
                assert!(cur.iter().all(|&b| b >= 2), "n={n} r={r}: forbidden byte in {cur:02x?}");
                if let Some(p) = &prev {
                    assert!(p < &cur, "n={n} r={r}: order broken ({p:02x?} >= {cur:02x?})");
                    assert!(!cur.starts_with(p), "n={n} r={r}: not prefix-free ({p:02x?} prefix of {cur:02x?})");
                }
                prev = Some(cur);
            }
            assert_eq!(encode(&c, 0).len(), 1, "n={n}: rank 0 must be 1 byte");
            if n >= 128 {
                assert!(encode(&c, 127).len() <= 2, "n={n}: rank 127 must be <= 2 bytes");
            }
        }
        let max_n = Codes::RADIX * Codes::RADIX2;
        for n in [128_525, 128_526, 200_000, 1_112_064, Codes::MAX_WITH_MIN_ONE, Codes::MAX_WITH_MIN_ONE + 1, max_n] {
            let c = Codes::new(n);
            let t1 = c.one;
            let t2 = c.one + c.two * Codes::RADIX;
            let mut pts = vec![0, 1, t1.saturating_sub(1), t1, t1 + 1, t2.saturating_sub(1), t2, t2 + 1, n - 2, n - 1];
            pts.retain(|&r| r < n);
            pts.sort_unstable();
            pts.dedup();
            let mut prev: Option<Vec<u8>> = None;
            for r in pts {
                let cur = encode(&c, r);
                assert!((1..=3).contains(&cur.len()), "n={n} r={r}: bad length");
                assert!(cur.iter().all(|&b| b >= 2), "n={n} r={r}: forbidden byte in {cur:02x?}");
                if let Some(p) = &prev {
                    assert!(p < &cur, "n={n} r={r}: order broken ({p:02x?} >= {cur:02x?})");
                    assert!(!cur.starts_with(p), "n={n} r={r}: not prefix-free");
                }
                prev = Some(cur);
            }
            if n <= Codes::MAX_WITH_MIN_ONE {
                assert_eq!(encode(&c, 0).len(), 1, "n={n}: rank 0 must be 1 byte");
            }
        }
        let mut overflow = TryVec::new();
        assert!(Codes::new(max_n).put(max_n, &mut overflow).is_err(), "rank past 254^3 must error");
    }
}
