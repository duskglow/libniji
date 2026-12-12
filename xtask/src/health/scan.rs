//! One measured file: its functions with their metrics and fingerprints, test ranges, allow sites, memo statics,
//! long lines and size. Works on the stripped text (comments and literals removed, lines kept).

use super::{BRANCHY_FN, DEEP_FN, HUGE_FILE, LONG_FN, LONG_LINE, Report, comments};

/// One function with a body.
pub(crate) struct Func {
    pub name: String,
    pub fp: String,
    /// 1-based line of the name.
    pub line: usize,
    pub lines: usize,
    pub decisions: usize,
    pub nest: usize,
    pub export: bool,
    pub test: bool,
}

/// What a file contributes beyond the per-area counts it adds directly.
pub(crate) struct FileScan {
    pub funcs: Vec<Func>,
    /// Significant lines outside test code (1-based line, whitespace-collapsed text), for the copy windows.
    pub sig: Vec<(usize, String)>,
    /// Per 0-based line: the line is test code.
    pub tests: Vec<bool>,
}

/// The stripped text of one file with its line index and test ranges.
pub(crate) struct Text<'a> {
    pub raw: Vec<&'a str>,
    pub code: Vec<&'a str>,
    pub bytes: &'a [u8],
    pub marks: &'a [bool],
    starts: Vec<usize>,
    braces: Vec<(usize, usize)>,
    /// Per 0-based line: the line is test code.
    pub tests: Vec<bool>,
}

impl<'a> Text<'a> {
    pub(crate) fn new(raw: &'a str, code: &'a str, marks: &'a [bool]) -> Self {
        let bytes = code.as_bytes();
        let mut starts = vec![0];
        starts.extend(bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1));
        let mut braces = Vec::new();
        let mut stack = Vec::new();
        for (i, b) in bytes.iter().enumerate() {
            match b {
                b'{' => stack.push(i),
                b'}' => {
                    if let Some(o) = stack.pop() {
                        braces.push((o, i));
                    }
                }
                _ => {}
            }
        }
        braces.sort_unstable();
        let (raw, code) = (raw.split('\n').collect(), code.split('\n').collect::<Vec<_>>());
        let lines = code.len();
        let mut t = Text { raw, code, bytes, marks, starts, braces, tests: vec![false; lines] };
        for (a, z) in t.test_ranges() {
            t.tests[a..=z].iter_mut().for_each(|x| *x = true);
        }
        t
    }

    pub(crate) fn line_of(&self, off: usize) -> usize {
        self.starts.partition_point(|&s| s <= off) - 1
    }

    pub(crate) fn start_of(&self, line: usize) -> usize {
        self.starts[line]
    }

    pub(crate) fn close_of(&self, open: usize) -> Option<usize> {
        self.braces.binary_search_by_key(&open, |p| p.0).ok().map(|i| self.braces[i].1)
    }

    pub(crate) fn in_test(&self, line: usize) -> bool {
        self.tests.get(line).copied().unwrap_or(false)
    }

    /// The line holds a comment and no code.
    pub(crate) fn comment_only(&self, k: usize) -> bool {
        self.marks.get(k).copied().unwrap_or(false) && self.code.get(k).is_some_and(|c| c.trim().is_empty())
    }

    /// `tag` (`TIER(`, `MEMO(`) on line `k` or in the comment and attribute lines directly above it.
    pub(crate) fn tagged(&self, k: usize, tag: &str) -> bool {
        if self.raw.get(k).is_some_and(|r| r.contains(tag)) {
            return true;
        }
        let mut j = k;
        while j > 0 && (self.comment_only(j - 1) || self.code[j - 1].trim_start().starts_with("#[")) {
            j -= 1;
            if self.raw[j].contains(tag) {
                return true;
            }
        }
        false
    }

    /// The offset of the `{` that opens the body of the item starting at `from`, or `None` when a `;` at bracket depth
    /// 0 ends it first.
    pub(crate) fn body_open(&self, from: usize) -> Option<usize> {
        let mut depth = 0i32;
        for (k, &b) in self.bytes.iter().enumerate().skip(from) {
            match b {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b';' if depth <= 0 => return None,
                b'{' if depth <= 0 => return Some(k),
                _ => {}
            }
        }
        None
    }

    /// Line ranges of the braced items under a test attribute ([`test_attr`]). An attribute on a field, variant, match
    /// arm or expression marks nothing: only an item start ([`item_start`]) after the attributes opens a range.
    fn test_ranges(&self) -> Vec<(usize, usize)> {
        let b = self.bytes;
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(p) = find(b, b"#[", at) {
            at = p + 2;
            let end = bracket_end(b, p + 1);
            if !test_attr(&b[p + 2..end.saturating_sub(1).max(p + 2)]) {
                continue;
            }
            let item = skip_attrs(b, end);
            if !item_start(b, item) {
                continue;
            }
            if let Some(close) = self.body_open(item).and_then(|o| self.close_of(o)) {
                out.push((self.line_of(p), self.line_of(close)));
            }
        }
        out
    }
}

/// The attribute text inside `#[..]` makes its item test code: `test`, or `cfg(p)` where `p` holds only under `test`.
pub(crate) fn test_attr(inner: &[u8]) -> bool {
    let s: Vec<u8> = inner.iter().copied().filter(|c| !c.is_ascii_whitespace()).collect();
    s == b"test" || s.strip_prefix(b"cfg(").and_then(|r| r.strip_suffix(b")")).is_some_and(needs_test)
}

/// The cfg predicate `p` (whitespace removed) is `test` or an `all(..)` with such an argument.
fn needs_test(p: &[u8]) -> bool {
    let Some(args) = p.strip_prefix(b"all(").and_then(|r| r.strip_suffix(b")")) else { return p == b"test" };
    let mut depth = 0i32;
    let mut from = 0;
    for (k, c) in args.iter().copied().enumerate().chain([(args.len(), b',')]) {
        match c {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                if needs_test(&args[from..k]) {
                    return true;
                }
                from = k + 1;
            }
            _ => {}
        }
    }
    false
}

/// An item, a block or a `let` starts at `at` (after any `pub(..)`): a keyword, `{`, or a macro call `name!`.
fn item_start(b: &[u8], at: usize) -> bool {
    const KEYWORDS: [&[u8]; 15] = [
        b"fn", b"mod", b"impl", b"struct", b"enum", b"union", b"trait", b"type", b"const", b"static", b"use",
        b"extern", b"unsafe", b"async", b"let",
    ];
    let word_end = |s: usize| s + b[s..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_').count();
    let skip_ws = |s: usize| s + b[s..].iter().take_while(|c| c.is_ascii_whitespace()).count();
    let mut s = at;
    if &b[s..word_end(s)] == b"pub" {
        s = skip_ws(word_end(s));
        if b.get(s) == Some(&b'(') {
            s = skip_ws(find(b, b")", s).map_or(b.len(), |e| e + 1));
        }
    }
    let e = word_end(s);
    b.get(s) == Some(&b'{') || KEYWORDS.contains(&&b[s..e]) || (e > s && b.get(e) == Some(&b'!'))
}

pub(crate) fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

/// The offset after whitespace and `#[...]` attributes starting at `at`.
fn skip_attrs(b: &[u8], mut at: usize) -> usize {
    loop {
        while at < b.len() && b[at].is_ascii_whitespace() {
            at += 1;
        }
        if !(b.get(at) == Some(&b'#') && b.get(at + 1) == Some(&b'[')) {
            return at;
        }
        at = bracket_end(b, at + 1);
    }
}

/// The offset after the `]` closing the `[` at `open`.
fn bracket_end(b: &[u8], open: usize) -> usize {
    let mut depth = 0;
    for (k, &c) in b.iter().enumerate().skip(open) {
        depth += i32::from(c == b'[') - i32::from(c == b']');
        if depth == 0 {
            return k + 1;
        }
    }
    b.len()
}

/// Identifier tokens of `code` as byte ranges (a token starting with a digit is skipped).
pub(crate) fn words(code: &[u8]) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < code.len() {
            let c = code[i];
            let word = c.is_ascii_alphanumeric() || c == b'_';
            if !word {
                i += 1;
                continue;
            }
            let s = i;
            while i < code.len() && (code[i].is_ascii_alphanumeric() || code[i] == b'_') {
                i += 1;
            }
            if !c.is_ascii_digit() {
                return Some((s, i));
            }
        }
        None
    })
}

fn next_ident(b: &[u8], mut at: usize) -> Option<(usize, usize)> {
    while at < b.len() && b[at].is_ascii_whitespace() {
        at += 1;
    }
    let s = at;
    if !b.get(at).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') {
        return None;
    }
    while at < b.len() && (b[at].is_ascii_alphanumeric() || b[at] == b'_') {
        at += 1;
    }
    Some((s, at))
}

/// An item (a function or a scope that names the functions inside it).
struct Item {
    func: bool,
    name: String,
    start: usize,
    open: usize,
    close: usize,
}

/// `impl` starts an item here (not `-> impl Trait` or `x: impl Trait`).
fn item_position(b: &[u8], s: usize) -> bool {
    let before = b[..s].iter().rposition(|c| !c.is_ascii_whitespace());
    match before {
        None => true,
        Some(p) => {
            matches!(b[p], b'{' | b'}' | b';' | b']') || b[..=p].ends_with(b"unsafe") || b[..=p].ends_with(b"default")
        }
    }
}

/// `Type` for `impl<T> Type<T>`, `<Type as Trait>` for `impl Trait for Type`.
fn impl_label(head: &[u8]) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for (k, &c) in head.iter().enumerate() {
        match c {
            b'<' => depth += 1,
            b'>' if k > 0 && head[k - 1] == b'-' => {}
            b'>' => depth -= 1,
            _ if depth == 0 => out.push(c as char),
            _ => {}
        }
    }
    let text = out.split(" where ").next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    match text.split_once(" for ") {
        Some((tr, ty)) => format!("<{ty} as {tr}>"),
        None => text,
    }
}

fn rust_items(t: &Text) -> Vec<Item> {
    let b = t.bytes;
    let mut items = Vec::new();
    for (s, e) in words(b) {
        let (func, name, from) = match &b[s..e] {
            b"fn" | b"mod" | b"trait" => match next_ident(b, e) {
                Some((ns, ne)) => (&b[s..e] == b"fn", String::from_utf8_lossy(&b[ns..ne]).into_owned(), ne),
                None => continue,
            },
            b"impl" if item_position(b, s) => (false, String::new(), e),
            _ => continue,
        };
        let Some(open) = t.body_open(from) else { continue };
        let Some(close) = t.close_of(open) else { continue };
        let name = if &b[s..e] == b"impl" { impl_label(&b[e..open]) } else { name };
        items.push(Item { func, name, start: s, open, close });
    }
    items
}

/// `#[no_mangle]`, `#[export_name]` or `extern "C"` just before the `fn` at `s`.
fn exported(b: &[u8], s: usize) -> bool {
    let pre = &b[s.saturating_sub(300)..s];
    let cut = pre.iter().rposition(|&c| c == b'}' || c == b';').map_or(0, |p| p + 1);
    let pre = &pre[cut..];
    let trimmed = String::from_utf8_lossy(pre);
    let trimmed = trimmed.trim_end();
    find(pre, b"no_mangle", 0).is_some() || find(pre, b"export_name", 0).is_some() || trimmed.ends_with("extern \"\"")
}

/// (code lines, decisions, nest) of the body between `open` and `close`.
fn metrics(b: &[u8], open: usize, close: usize, rust: bool) -> (usize, usize, usize) {
    let body = &b[open..=close];
    let trivial: &[&[u8]] = &[b"", b"{", b"}", b"};", b"},", b")", b");", b"),"];
    let lines = body.split(|&c| c == b'\n').filter(|l| !trivial.contains(&l.trim_ascii())).count();
    let kws: &[&[u8]] = if rust { &[b"if", b"while", b"for", b"loop"] } else { &[b"if", b"while", b"for", b"case"] };
    let mut decisions = words(body).filter(|&(s, e)| kws.contains(&&body[s..e])).count();
    decisions += count(body, b"&&") + count(body, b"||") + if rust { count(body, b"=>") } else { count(body, b"?") };
    let (mut depth, mut max) = (0usize, 0usize);
    for &c in body {
        if c == b'{' {
            depth += 1;
            max = max.max(depth);
        } else if c == b'}' {
            depth = depth.saturating_sub(1);
        }
    }
    (lines, decisions, max.saturating_sub(1))
}

fn count(hay: &[u8], pat: &[u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i + pat.len() <= hay.len() {
        if &hay[i..i + pat.len()] == pat {
            n += 1;
            i += pat.len();
        } else {
            i += 1;
        }
    }
    n
}

/// Functions of a Rust file with fingerprints `path::scope::...::name` (`#2` on a repeated one).
fn rust_functions(t: &Text, path: &str) -> Vec<Func> {
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for it in rust_items(t) {
        while stack.last().is_some_and(|(close, _)| *close < it.start) {
            stack.pop();
        }
        if it.func {
            let mut fp = path.to_string();
            for (_, s) in &stack {
                fp.push_str("::");
                fp.push_str(s);
            }
            fp = format!("{fp}::{}", it.name);
            let n = seen.entry(fp.clone()).and_modify(|n| *n += 1).or_insert(1usize);
            if *n > 1 {
                fp = format!("{fp}#{n}");
            }
            let (lines, decisions, nest) = metrics(t.bytes, it.open, it.close, true);
            let line = t.line_of(it.start);
            let test = t.in_test(line);
            out.push(Func {
                name: it.name.clone(),
                fp,
                line: line + 1,
                lines,
                decisions,
                nest,
                export: exported(t.bytes, it.start),
                test,
            });
        }
        stack.push((it.close, it.name));
    }
    out
}

/// A C function head (`type name(params) [__attribute__((...))]`) before a top-level `{`: the name's range.
fn c_head_name(head: &[u8]) -> Option<(usize, usize)> {
    let text = String::from_utf8_lossy(head);
    // A head starting `const` or `struct x *` may be a function's return type: data is told apart by its `=` or by
    // not ending in `)` (below).
    if text.contains('=') || text.trim_start().starts_with("typedef") {
        return None;
    }
    let mut end = head.len();
    while end > 0 && head[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if let Some(a) = find(&head[..end], b"__attribute__", 0)
        && head[..end].ends_with(b"))")
    {
        end = a;
        while end > 0 && head[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
    }
    if end == 0 || head[end - 1] != b')' {
        return None;
    }
    let mut depth = 0;
    let mut k = end;
    while k > 0 {
        k -= 1;
        depth += i32::from(head[k] == b')') - i32::from(head[k] == b'(');
        if depth == 0 {
            break;
        }
    }
    let mut ne = k;
    while ne > 0 && head[ne - 1].is_ascii_whitespace() {
        ne -= 1;
    }
    let mut ns = ne;
    while ns > 0 && (head[ns - 1].is_ascii_alphanumeric() || head[ns - 1] == b'_') {
        ns -= 1;
    }
    let name = &head[ns..ne];
    let keyword = [&b"if"[..], b"while", b"for", b"switch", b"return", b"sizeof"].contains(&name);
    (ns < ne && !name[0].is_ascii_digit() && !keyword).then_some((ns, ne))
}

fn c_functions(t: &Text, path: &str) -> Vec<Func> {
    let b = t.bytes;
    let mut out = Vec::new();
    let (mut depth, mut last, mut i) = (0usize, 0usize, 0usize);
    while i < b.len() {
        match b[i] {
            b'#' if depth == 0 && (i == 0 || b[i - 1] == b'\n') => {
                while i < b.len() && !(b[i] == b'\n' && b[i - 1] != b'\\') {
                    i += 1;
                }
                last = i;
                continue;
            }
            b'{' if depth == 0 => {
                if let Some(((ns, ne), close)) = c_head_name(&b[last..i]).zip(t.close_of(i)) {
                    let name = String::from_utf8_lossy(&b[last + ns..last + ne]).into_owned();
                    let (lines, decisions, nest) = metrics(b, i, close, false);
                    let line = t.line_of(last + ns) + 1;
                    out.push(Func {
                        fp: format!("{path}::{name}"),
                        name,
                        line,
                        lines,
                        decisions,
                        nest,
                        export: true,
                        test: false,
                    });
                    i = close + 1;
                    last = i;
                    continue;
                }
                depth += 1;
            }
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    last = i + 1;
                }
            }
            b';' if depth == 0 => last = i + 1,
            _ => {}
        }
        i += 1;
    }
    out
}

/// Lints of the `allow`/`expect` attributes of a Rust file, each with whether it carries a reason.
fn allows(t: &Text) -> Vec<(usize, String, bool)> {
    let b = t.bytes;
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(p) = find(b, b"#", at) {
        at = p + 1;
        let open = p + 1 + usize::from(b.get(p + 1) == Some(&b'!'));
        if b.get(open) != Some(&b'[') {
            continue;
        }
        let end = bracket_end(b, open);
        let attr = &b[open..end];
        let line = t.line_of(p);
        let reason = words(attr).any(|(s, e)| &attr[s..e] == b"reason")
            || (line.saturating_sub(2)..=line).any(|k| t.marks.get(k) == Some(&true));
        for (_, e) in words(attr).filter(|&(s, e)| matches!(&attr[s..e], b"allow" | b"expect")) {
            let rest = &attr[e..];
            let Some(po) = rest.iter().position(|c| !c.is_ascii_whitespace()).filter(|&k| rest[k] == b'(') else {
                continue;
            };
            let mut depth = 0;
            let mut inner = String::new();
            for &c in &rest[po..] {
                depth += i32::from(c == b'(') - i32::from(c == b')');
                if depth == 0 {
                    break;
                }
                inner.push(c as char);
            }
            for lint in inner[1..].split(',').map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("reason")) {
                out.push((line, lint.to_string(), reason));
            }
        }
        at = end.max(at);
    }
    out
}

/// `NAME` when the line declares a memo static (`static [mut] NAME:` with CACHE, MEMO, LAST, PREV, REMEMBER, SEEN
/// or HINT in an upper-case name).
fn memo_static(line: &str) -> Option<&str> {
    let mut t = line.trim_start();
    if let Some(r) = t.strip_prefix("pub") {
        t = r.trim_start();
        if t.starts_with('(') {
            t = t[t.find(')')? + 1..].trim_start();
        }
    }
    t = t.strip_prefix("static ")?.trim_start();
    t = t.strip_prefix("mut ").map_or(t, str::trim_start);
    let n = t.bytes().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_').count();
    let name = &t[..n];
    let key = ["CACHE", "MEMO", "LAST", "PREV", "REMEMBER", "SEEN", "HINT"].iter().any(|k| name.contains(k));
    (key && t[n..].trim_start().starts_with(':')).then_some(name)
}

/// A function name marking a second path for one job (`_fast`, `_head`, `quick_`, ...).
pub(crate) fn tier_name(name: &str) -> bool {
    const WORDS: [&str; 14] = [
        "fast", "short", "quick", "head", "cold", "slow", "onepass", "cached", "memo", "simple", "shortcut", "tier",
        "fastpath", "small",
    ];
    name.split('_').any(|seg| {
        WORDS.iter().any(|w| seg.strip_prefix(w).is_some_and(|r| r.is_empty() || r.as_bytes()[0].is_ascii_digit()))
    })
}

/// Scan one measured file: adds its per-area counts and sites to `rep`.
pub(crate) fn scan_file(path: &str, area: &str, raw: &str, code: &str, marks: &[bool], rep: &mut Report) -> FileScan {
    let rust = path.ends_with(".rs");
    let t = Text::new(raw, code, marks);
    let live = |k: usize| !t.in_test(k);
    let code_lines = (0..t.code.len()).filter(|&k| live(k) && !t.code[k].trim().is_empty()).count();
    rep.add(area, "files", 1);
    rep.add(area, "code_lines", code_lines);
    if code_lines > HUGE_FILE {
        rep.add(area, "huge_files", 1);
        rep.site("huge_files", area, path.to_string(), (path, 1), code_lines, String::new());
    }
    long_lines(&t, path, area, rep);
    let funcs = if rust { rust_functions(&t, path) } else { c_functions(&t, path) };
    for f in funcs.iter().filter(|f| !f.test) {
        function_signals(f, &t, path, area, rep);
    }
    if rust {
        allow_and_memo_signals(&t, path, area, rep);
    }
    comments::scan(&t, path, area, rep);
    let sig = (0..t.code.len())
        .filter(|&k| live(k))
        .filter_map(|k| {
            let norm = t.code[k].split_whitespace().collect::<Vec<_>>().join(" ");
            super::copies::significant(&norm).then_some((k + 1, norm))
        })
        .collect();
    FileScan { funcs, sig, tests: t.tests }
}

fn long_lines(t: &Text, path: &str, area: &str, rep: &mut Report) {
    let long: Vec<(usize, usize)> = t
        .raw
        .iter()
        .enumerate()
        .filter(|(k, r)| r.len() > LONG_LINE && !t.in_test(*k))
        .map(|(k, r)| (k, r.chars().count()))
        .filter(|&(_, n)| n > LONG_LINE)
        .collect();
    if let Some(&(first, _)) = long.first() {
        let widest = long.iter().map(|x| x.1).max().unwrap_or(0);
        rep.add(area, "long_lines", long.len());
        rep.site("long_lines", area, path.to_string(), (path, first + 1), long.len(), format!("widest {widest}"));
    }
}

fn function_signals(f: &Func, t: &Text, path: &str, area: &str, rep: &mut Report) {
    rep.add(area, "functions", 1);
    let note = format!("{} lines, {} decisions, depth {}", f.lines, f.decisions, f.nest);
    if f.lines > LONG_FN {
        rep.add(area, "long_fns", 1);
        rep.site("long_fns", area, f.fp.clone(), (path, f.line), f.lines, note.clone());
    }
    if f.decisions > BRANCHY_FN {
        rep.add(area, "branchy_fns", 1);
        rep.site("branchy_fns", area, f.fp.clone(), (path, f.line), f.decisions, note.clone());
    }
    if f.nest >= DEEP_FN {
        rep.add(area, "deep_fns", 1);
        rep.site("deep_fns", area, f.fp.clone(), (path, f.line), f.nest, note);
    }
    if f.lines > LONG_FN || f.decisions > BRANCHY_FN || f.nest >= DEEP_FN {
        let over = super::Over { lines: f.lines, decisions: f.decisions, path: path.to_string(), line: f.line };
        rep.over.insert(f.fp.clone(), over);
    }
    if tier_name(&f.name) {
        rep.add(area, "tier_fns", 1);
        if !t.tagged(f.line - 1, "TIER(") {
            rep.add(area, "tier_fns_untagged", 1);
            rep.site("tier_fns_untagged", area, f.fp.clone(), (path, f.line), 1, String::new());
        }
    }
}

fn allow_and_memo_signals(t: &Text, path: &str, area: &str, rep: &mut Report) {
    for (line, lint, reason) in allows(t).into_iter().filter(|a| !t.in_test(a.0)) {
        rep.add(area, "allows", 1);
        if !reason {
            rep.add(area, "allows_no_reason", 1);
            rep.site("allows_no_reason", area, format!("{path}#{lint}"), (path, line + 1), 1, lint);
        }
    }
    for k in (0..t.code.len()).filter(|&k| !t.in_test(k)) {
        let Some(name) = memo_static(t.code[k]) else { continue };
        rep.add(area, "memo_statics", 1);
        if !t.tagged(k, "MEMO(") {
            rep.add(area, "memo_statics_untagged", 1);
            rep.site("memo_statics_untagged", area, format!("{path}::{name}"), (path, k + 1), 1, String::new());
        }
    }
}
