//! The repository model: crates, module graph, csys symbols and the xtask sources `Repo::load` reads.

use super::*;
use std::sync::OnceLock;

pub(super) struct Crate {
    pub(super) name: String,
    pub(super) dir: String,
    pub(super) deps: BTreeSet<String>,
    /// The package has a library target (`src/lib.rs` or a `[lib]` section). A bin-only package (xtask) has no
    /// `--lib`: its unit tests are those of its bin targets (XTASK-AFFECTED-XTASK-TESTS).
    pub(super) lib: bool,
}

pub(super) struct Node {
    pub(super) krate: String,
    pub(super) name: String,
    /// `lib.rs`, `main.rs`: the crate root.
    pub(super) root: bool,
    pub(super) section: Option<u32>,
    /// GATE-TIER-3: the spec sections the module carries: its `posix/sNN` file name, else its header (`sections_of`).
    pub(super) hdr: BTreeSet<u32>,
    pub(super) refs: BTreeSet<Ref>,
    /// The text of the root file (for its `pub use` statements).
    pub(super) reexports: Vec<BTreeSet<String>>,
    /// The module's source (all its files).
    pub(super) text: String,
    /// The identifiers of `text`, built on first use ([`Node::names_ident`]).
    pub(super) idents: OnceLock<HashSet<String>>,
}

/// The words of `text` as [`is_word`] splits it: maximal runs of ASCII alphanumerics and `_`.
pub(super) fn ident_words(text: &str) -> HashSet<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(String::from).collect()
}

impl Node {
    /// `is_word(&self.text, w)`, from one pass over the text however many words are asked.
    pub(super) fn names_ident(&self, w: &str) -> bool {
        self.idents.get_or_init(|| ident_words(&self.text)).contains(w)
    }
}

impl Target {
    /// `is_word(&self.text, w)`, from one pass over the text however many words are asked.
    pub(super) fn names_ident(&self, w: &str) -> bool {
        self.idents.get_or_init(|| ident_words(&self.text)).contains(w)
    }
}

pub(super) struct Target {
    pub(super) krate: String,
    pub(super) name: String,
    pub(super) sections: BTreeSet<u32>,
    pub(super) refs: BTreeSet<Ref>,
    /// Support directories of `tests/` the target names.
    pub(super) support: BTreeSet<String>,
    /// Needs the products (`cargo xtask so`).
    pub(super) products: bool,
    /// Whole text, lower-cased names of conformance programs it mentions are found by `mentions`.
    pub(super) text: String,
    /// GATE-TIER-3: `text[..own]` is the target's own source (its file, or its directory), without the support files.
    pub(super) own: usize,
    /// AFFECTED-SELECTION-FOLLOWUPS: the Rust files of its support directories the target compiles (relative paths,
    /// followed from its own source through `#[path]`, `mod` and `include!`: `support_edges`); `None` when that cannot
    /// be told (a target with no Rust support file, or an include this reading does not follow): all of them.
    pub(super) uses: Option<BTreeSet<String>>,
    /// The identifiers of `text`, built on first use ([`Target::names_ident`]).
    pub(super) idents: OnceLock<HashSet<String>>,
}

pub(super) struct Conf {
    pub(super) name: String,
    pub(super) sections: BTreeSet<u32>,
    /// The quoted `#include "x"` names of the program.
    pub(super) includes: BTreeSet<String>,
    /// GATE-TIER-2: the C entry points of the workspace it names (keys of `Repo::entries`).
    pub(super) calls: BTreeSet<String>,
}

/// GATE-TIER-2: one Rust definition of a C entry point (`extern "C" fn name`): the module that defines it and the
/// modules its body names. A conformance program is C, so naming-based reach never finds it; it is reached through
/// the entry points it calls instead.
pub(super) struct Entry {
    pub(super) node: usize,
    pub(super) refs: BTreeSet<Ref>,
}

/// A source file of the C layer (`csys/src`).
pub(super) struct CsysFile {
    /// `@generated` (by `cargo xtask csys-gen`): its check runs only in the full gate.
    pub(super) generated: bool,
    /// The symbols it defines (see `csys_symbols`); `None`: unmappable.
    pub(super) symbols: Option<Vec<String>>,
    /// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the `niji_` names it labels or declares global (`csys_labels`), read even
    /// when `symbols` is `None`: an unmappable file still selects the tests that name them (its FULL stays).
    pub(super) labels: Vec<String>,
}

/// One occurrence of a csys symbol outside comments: the file (relative, `/`) and whether the
/// line only declares it (an `extern` block entry or a C prototype).
pub(super) struct SymRef {
    pub(super) file: String,
    pub(super) decl: bool,
}

pub struct Repo {
    pub(super) crates: Vec<Crate>,
    /// GATE-TIER-3: the files of the `tests/` support directories some target names (path -> text).
    pub(super) support_texts: BTreeMap<String, String>,
    /// SELECT-CORE-SUPPORT-HELPER: every Rust file of the `tests/` support directories some target names (relative
    /// paths), used or not: such a file that no target compiles selects none of its crate's targets (`support_users`).
    pub(super) support_rust: BTreeSet<String>,
    /// Transitive dependencies per crate name (dev-dependencies included).
    pub(super) closure: BTreeMap<String, BTreeSet<String>>,
    pub(super) nodes: Vec<Node>,
    pub(super) targets: Vec<Target>,
    pub(super) conf: Vec<Conf>,
    /// Modules named by at least a sixth of all modules (indexes into `nodes`).
    pub(super) hubs: BTreeSet<usize>,
    /// Modules declared only under `#[cfg(feature = "selftest")]` / `#[cfg(test)]` in their crate root, `(crate, module)`:
    /// never in a product (derived from the source by `test_only_modules`).
    pub(super) test_only: BTreeSet<(String, String)>,
    /// `csys/src/...` path -> its symbols.
    pub(super) csys: BTreeMap<String, CsysFile>,
    /// GATE-TIER-2: C symbol -> its Rust definitions (`entries_of`), plus the csys-defined symbols that
    /// `docs/codemap/symbols.tsv` maps to a Rust entry (`printf` -> `niji_vfprintf4`).
    pub(super) entries: BTreeMap<String, Vec<Entry>>,
    /// GATE-TIER-2: modules named by the bodies of at least a sixth of all entries (`stdio`, `conv`, `ret`, ...): like
    /// `hubs`, an entry reaches a change through them only when they changed themselves.
    pub(super) entry_hubs: BTreeSet<usize>,
    /// csys symbol -> its occurrences in the repository's sources and link inputs.
    pub(super) csys_refs: BTreeMap<String, Vec<SymRef>>,
    /// TOOLS-7 (3): `git diff -U0` of `csys/include/` against the base, which the sync writes to `.changed.hdr` (a VM
    /// tree has no history). `None`: not available, so a changed header is not mapped (FULL).
    pub(super) hdr_diff: Option<String>,
    /// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the exported C symbols of `spec/symbols.tsv` -> their spec section.
    pub(super) abi_sections: BTreeMap<String, u32>,
    /// XTASK-AFFECTED-MATH-2: the fit files in the tree (`crates/math/fits/<name>.fit`). A changed fit that is not
    /// here was removed, and `cargo xtask remez --check` cannot check it: FULL.
    pub(super) fits: BTreeSet<String>,
    /// XTASK-AFFECTED-DOCS-PATHS: the xtask sources (path, text) that may read a documentation file; this command's own
    /// unit tests are left out (they name made-up paths, not files they read). XTASK-AFFECTED-TOOL-TESTS: with the
    /// integration tests under `xtask/tests/`.
    pub(super) xtask_texts: Vec<(String, String)>,
    /// XTASK-AFFECTED-EXAMPLES: the crates' example programs, `<crate dir>/examples/<name>.rs` (path, text): which
    /// example a file of a module directory `examples/<d>/` belongs to (`example_steps`).
    pub(super) examples: Vec<(String, String)>,
    /// XTASK-AFFECTED-XTASK-TESTS (D-X.41): `git diff -U0` of `xtask/` against the base (from git, else the file
    /// `.changed.xtask` a sync may write). `None`: no diff, so a changed xtask source cannot be shown to touch only
    /// its test module (FULL, as before).
    pub(super) xtask_diff: Option<String>,
    /// AFFECTED-LAYOUT-ROWS: `git diff -U0` of [`ENTRY_DIFF_DIR`] against the base (from git, else the file
    /// `.changed.abi` a sync may write). `None`: no diff, so a changed entry table selects by its module, as before.
    pub(super) entry_diff: Option<String>,
    /// AFFECTED-LAYOUT-ROWS: the current text of each [`ENTRY_TABLES`] file present in the tree.
    pub(super) entry_texts: BTreeMap<String, String>,
    /// XTASK-AFFECTED-LAYOUT: what `libc.a` links ([`product_image`] of [`IMAGE_MANIFEST`]).
    pub(super) image: Image,
    /// What `ld.so` links ([`product_image`] of [`LDSO_MANIFEST`]): every dynamic program's first system calls.
    pub(super) loader: Image,
}

/// The symbols an assembly source of csys defines: the `.globl`/`.global`/`.weak` names and every
/// label at column 0 that starts with `niji_`. `None` when the file can define symbols this
/// reading does not see (a macro, `#define`, `#include`, `.set`/`.equ`): unmappable. A one-line `.symver a, name@VER` alias is mapped (it defines `a` and `name`).
/// C sources are not read (definitions behind macros and multi-line declarators need the
/// compiler to be sure): `None`.
/// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the `niji_` names an assembly source labels at column 0 or names in a
/// `.globl`/`.global`/`.weak`/`.hidden` line, whatever else it holds (macros, includes): the names a test can use to
/// reach it even when `csys_symbols` cannot map the file.
pub(super) fn csys_labels(text: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for l in text.lines() {
        let t = l.trim_start();
        let first = t.split([' ', '\t']).next().unwrap_or("");
        let names: Vec<&str> = if matches!(first, ".globl" | ".global" | ".weak" | ".hidden") {
            t[first.len()..].split(',').map(str::trim).collect()
        } else if l.starts_with("niji_") {
            l.split_once(':').map(|(x, _)| x).into_iter().collect()
        } else {
            continue;
        };
        out.extend(names.into_iter().filter(|n| n.starts_with("niji_") && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(str::to_string));
    }
    out.into_iter().collect()
}

pub(super) fn csys_symbols(path: &str, text: &str) -> Option<Vec<String>> {
    if !path.ends_with(".S") {
        return None;
    }
    let mut out = Vec::new();
    let mut in_macro = false;
    for l in text.lines() {
        let t = l.trim_start();
        let first = t.split([' ', '\t']).next().unwrap_or("");
        // CLASSED-SLOT-INFRA (D-4.53): a `.macro` body that declares nothing global and labels only `.L` locals defines no
        // symbol where it is written (its expansions are read where they occur); a `#define` of an upper-case name to a
        // number literal renames nothing. Anything else in either stays unmappable.
        if in_macro {
            let label = l.split_once(':').is_some_and(|(x, _)| !x.is_empty() && !x.starts_with(".L") && !x.contains([' ', '\t']));
            if first == ".endm" {
                in_macro = false;
            } else if label || matches!(first, ".macro" | ".globl" | ".global" | ".weak" | ".symver" | ".set" | ".equ" | ".equiv" | "#define" | "#include") {
                return None;
            }
            continue;
        }
        if first == ".macro" {
            in_macro = true;
            continue;
        }
        if first == "#define" {
            let mut w = t[first.len()..].split_whitespace();
            let name_ok = w.next().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'));
            let value_ok = w.next().is_some_and(|v| v.bytes().all(|b| b.is_ascii_hexdigit() || b == b'x')) && w.next().is_none();
            if name_ok && value_ok {
                continue;
            }
            return None;
        }
        if matches!(first, ".macro" | "#define" | "#include" | ".set" | ".equ" | ".equiv" | ".include" | ".irp" | ".rept") {
            return None;
        }
        if first == ".symver" {
            // TOOLS-9: a one-line alias `.symver <local>, <name>@<VERSION>` (also `@@`) defines `<name>` (the exported
            // symbol, the one tests and users refer to) and `<local>`. Any other shape stays unmappable.
            let args = t[first.len()..].trim();
            let (local, versioned) = args.split_once(',')?;
            let (local, versioned) = (local.trim(), versioned.trim());
            let name = versioned.split('@').next().unwrap_or("");
            if local.is_empty() || name.is_empty() || !versioned.contains('@') || versioned.contains([' ', '\t', ',']) || local.contains([' ', '\t']) {
                return None;
            }
            out.push(local.to_string());
            out.push(name.to_string());
            continue;
        }
        if let Some(rest) = t.strip_prefix(".globl").or_else(|| t.strip_prefix(".global")).or_else(|| t.strip_prefix(".weak")) {
            out.extend(rest.split([' ', '\t', ',']).filter(|w| !w.is_empty()).map(String::from));
        } else if l.starts_with("niji_")
            && let Some((label, _)) = l.split_once(':') {
                out.push(label.trim().to_string());
            }
    }
    out.sort();
    out.dedup();
    Some(out)
}

/// AFFECTED-SELECTION-FOLLOWUPS: the csys symbols `sym_refs` looks for, with a prefilter in front of the hash: the
/// first bytes and the lengths the symbols have. Most words of the scanned files (`let`, `self`, `u8`, ...) fail one
/// of the two bit tests and are never hashed.
pub(super) struct SymSet<'a> {
    pub(super) set: HashSet<&'a str>,
    /// Bit `b` of word `b / 64`: some symbol starts with byte `b`.
    pub(super) first: [u64; 4],
    /// Bit `n`: some symbol is `n` bytes long (bit 127: 127 bytes or more).
    pub(super) lens: u128,
}

impl<'a> SymSet<'a> {
    pub(super) fn new(set: HashSet<&'a str>) -> SymSet<'a> {
        let (mut first, mut lens) = ([0u64; 4], 0u128);
        for s in &set {
            if let Some(&b) = s.as_bytes().first() {
                first[usize::from(b >> 6)] |= 1 << (b & 63);
            }
            lens |= 1 << s.len().min(127);
        }
        SymSet { set, first, lens }
    }

    pub(super) fn contains(&self, w: &str) -> bool {
        let Some(&b) = w.as_bytes().first() else { return false };
        self.first[usize::from(b >> 6)] & (1 << (b & 63)) != 0 && self.lens & (1 << w.len().min(127)) != 0 && self.set.contains(w)
    }
}

/// The occurrences of `symbols` in `text` (file `rel`), skipping comment lines.
pub(super) fn sym_refs(rel: &str, text: &str, symbols: &SymSet<'_>, out: &mut BTreeMap<String, Vec<SymRef>>) {
    let code = rel.ends_with(".rs") || rel.ends_with(".c") || rel.ends_with(".h") || rel.ends_with(".S");
    for l in text.lines() {
        let t = l.trim();
        if code && (t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || (rel.ends_with(".S") && t.starts_with('#') && !t.starts_with("#include"))) {
            continue;
        }
        for w in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| symbols.contains(w)) {
            // `fn name(...);` in an extern block, or a C prototype, or a C `extern` object declaration
            // (`extern unsigned char name;`, XTASK-PRECHECK-SKIP-ASM-AFFECTED): a declaration, not a use.
            let c_object = !rel.ends_with(".rs") && t.starts_with("extern ") && !t.contains('(') && t.trim_end_matches(';').trim_end().ends_with(w);
            let decl = code && t.ends_with(';') && !t.contains('=') && !t.contains('{') && (t.contains(&format!("fn {w}(")) || (!rel.ends_with(".rs") && t.contains(&format!("{w}("))) || t.contains(&format!("static {w}:")) || t.contains(&format!("static mut {w}:")) || c_object);
            out.entry(w.to_string()).or_default().push(SymRef { file: rel.to_string(), decl });
        }
    }
}

pub(super) fn read(path: &Path) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

pub(super) fn sorted_dir(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Whether the file at `rel` (relative to the root) reads the symbols it names. Two kinds name symbols without
/// reading them: this command's own source (its unit tests), and the traced-set reason fragments, which name traced
/// keys (csys entries among them) for the traced-set check alone (D-X.276), which links and runs nothing (D-X.1005).
fn reads_symbols(rel: &str) -> bool {
    xtask_module(rel) != Some("affected")
        && !rel.strip_prefix(crate::tracedset::REASONS_DIR).is_some_and(|r| r.starts_with('/'))
}

pub(crate) fn files_under(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    for p in sorted_dir(dir) {
        if p.is_dir() {
            files_under(&p, exts, out);
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e)) {
            out.push(p);
        }
    }
}

pub(super) fn parse_manifest(text: &str) -> (String, BTreeSet<String>) {
    let mut name = String::new();
    let mut deps = BTreeSet::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('[') {
            section = h.trim_end_matches(']').trim_matches('[').to_string();
            // `[dependencies.foo]`
            for prefix in ["dependencies.", "dev-dependencies.", "build-dependencies."] {
                if let Some(d) = section.strip_prefix(prefix) {
                    deps.insert(d.to_string());
                }
            }
            continue;
        }
        if section == "package" {
            if let Some(rest) = l.strip_prefix("name")
                && let Some(v) = rest.trim_start().strip_prefix('=') {
                    name = v.trim().trim_matches('\u{22}').to_string();
                }
        } else if section.ends_with("dependencies") {
            let Some((key, value)) = l.split_once('=') else { continue };
            let key = key.trim();
            if key.is_empty() || key.starts_with('#') || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                continue;
            }
            match value.split_once("package") {
                Some((_, p)) if p.trim_start().starts_with('=') => {
                    deps.insert(p.split('\u{22}').nth(1).unwrap_or(key).to_string());
                }
                _ => {
                    deps.insert(key.to_string());
                }
            }
        }
    }
    (name, deps)
}

/// The leading comment block of a Rust or C file (its declared subject), at most 60 lines.
pub(super) fn header_of(text: &str) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for line in text.lines().take(60) {
        let t = line.trim_start();
        let comment = in_block || t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || t.starts_with("#!") || t.starts_with("#[");
        if !comment {
            break;
        }
        if t.starts_with("/*") && !t.contains("*/") {
            in_block = true;
        }
        if t.contains("*/") {
            in_block = false;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Spec sections of a test or program: its `sNN_` file-name prefix if it has one; otherwise the
/// ones its header names (`§N`, clause IDs `sN_<digit>`, plan rows `D-N.`). Mentions further down
/// a file (a comment about another section) do not make it a test of that section.
pub(super) fn sections_of(file_name: &str, text: &str) -> BTreeSet<u32> {
    let by_name = sections_of_text(file_name, "");
    if by_name.is_empty() { sections_of_text("", &header_of(text)) } else { by_name }
}

/// Spec sections a file name or text carries: `sNN_` prefix, `§N`, clause IDs `sN_<digit>`, plan
/// rows `D-N.`.
pub(super) fn sections_of_text(file_name: &str, text: &str) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    let num = |s: &str| -> Option<u32> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        d.parse().ok()
    };
    if let Some(r) = file_name.strip_prefix('s') {
        let digits = r.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && r[digits..].starts_with('_')
            && let Ok(n) = r[..digits].parse() {
                out.insert(n);
            }
    }
    for part in text.split('§').skip(1) {
        if let Some(n) = num(part) {
            out.insert(n);
        }
    }
    let b = text.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        let boundary = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if !boundary {
            continue;
        }
        if c == b's' {
            let rest = &text[i + 1..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 && rest.as_bytes().get(digits) == Some(&b'_') && rest.as_bytes().get(digits + 1).is_some_and(u8::is_ascii_digit)
                && let Ok(n) = rest[..digits].parse() {
                    out.insert(n);
                }
        } else if c == b'D' && text[i..].starts_with("D-") {
            let rest = &text[i + 2..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 && rest.as_bytes().get(digits) == Some(&b'.')
                && let Ok(n) = rest[..digits].parse() {
                    out.insert(n);
                }
        }
    }
    out
}

/// A reference to a module: the crate it names (`None`: the crate the text is in, or not
/// determined) and the module (the path segment after the crate).
pub(super) type Ref = (Option<String>, String);

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum Tok<'a> {
    Id(&'a str),
    Sep,
    Open,
    Close,
    Comma,
    Semi,
    Star,
}

/// The tokens of a text, line by line (a `//` line has none). Lines are tokenised on their own, so the tokens of texts
/// joined with `\n` are the tokens of each text, one after the other (what [`refs_closed`] relies on).
pub(super) fn tokens(text: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_alphabetic() || c == b'_' {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                out.push(Tok::Id(&line[s..i]));
                continue;
            }
            match c {
                b':' if b.get(i + 1) == Some(&b':') => {
                    out.push(Tok::Sep);
                    i += 1;
                }
                b'{' => out.push(Tok::Open),
                b'}' => out.push(Tok::Close),
                b',' => out.push(Tok::Comma),
                b';' => out.push(Tok::Semi),
                b'*' => out.push(Tok::Star),
                _ => {}
            }
            i += 1;
        }
    }
    out
}

/// Module references of a Rust text. A path rooted at a crate's library name names that crate's
/// module (its second segment); `crate`, `self`, `super` and a bare root name a module of the
/// crate the text is in; paths into `std`, `core` and `alloc` are not ours. In a `use` tree every
/// path is resolved the same way (`use niji::{printf, fs::dir}` names `printf` and `fs`). A
/// `mod` declaration is not a reference. `aliases` maps library names to package names.
pub(super) fn refs_of(text: &str, aliases: &BTreeMap<String, String>) -> BTreeSet<Ref> {
    refs_closed(text, aliases).0
}

/// [`refs_of`], and whether the text is CLOSED: it neither starts nor ends with a `::`, and the reading below ends
/// exactly at its last token with every `use` tree ended by its `;` (no `use`, `mod`, `as` or path is cut off by the
/// end of the text). Every look-ahead of a closed text stays inside it except one, whether the token after its last
/// one is a `::`, and the next closed text does not start with one; its only look-back is whether its first token
/// follows a `::`, and the closed text before it does not end with one. So the references of closed texts joined
/// with `\n` (whose tokens are theirs one after the other, see [`tokens`]) are the union of theirs: `Repo::load` reads
/// a support file shared by many test targets once (AFFECTED-TESTS-ONE-LOAD, D-X.160) and reads a target whole as before when
/// any of its parts is not closed.
pub(super) fn refs_closed<'t, 'k>(text: &'t str, aliases: &'k BTreeMap<String, String>) -> (BTreeSet<Ref>, bool) {
    let toks = tokens(text);
    let mut out: BTreeSet<(Option<&'k str>, &'t str)> = BTreeSet::new();
    let mut record = |path: &[&'t str]| {
        let Some(&root) = path.first() else { return };
        if matches!(root, "std" | "core" | "alloc" | "*") {
            return;
        }
        if let Some(krate) = aliases.get(root) {
            if let Some(&m) = path.get(1)
                && m != "*" {
                    out.insert((Some(krate.as_str()), m));
                }
        } else if matches!(root, "crate" | "self" | "super") {
            if let Some(&m) = path.get(1)
                && m != "*" {
                    out.insert((None, m));
                }
        } else {
            out.insert((None, root));
        }
    };
    let mut cut = false;
    let mut i = 0;
    while i < toks.len() {
        match toks[i] {
            Tok::Id("use") => {
                // The use tree up to its `;`.
                let mut prefixes: Vec<Vec<&str>> = vec![Vec::new()];
                let mut cur: Vec<&str> = Vec::new();
                let mut ended = false;
                i += 1;
                while i < toks.len() {
                    match toks[i] {
                        Tok::Id("as") => {
                            i += 1; // the alias
                        }
                        Tok::Id(w) => cur.push(w),
                        Tok::Star => cur.push("*"),
                        Tok::Sep => {}
                        Tok::Open => {
                            let mut p = prefixes.last().cloned().unwrap_or_default();
                            p.append(&mut cur);
                            prefixes.push(p);
                        }
                        Tok::Comma | Tok::Close | Tok::Semi => {
                            if !cur.is_empty() {
                                let mut full = prefixes.last().cloned().unwrap_or_default();
                                full.append(&mut cur);
                                record(&full);
                            }
                            if toks[i] == Tok::Close && prefixes.len() > 1 {
                                prefixes.pop();
                            }
                            if toks[i] == Tok::Semi {
                                ended = true;
                                break;
                            }
                        }
                    }
                    i += 1;
                }
                cut |= !ended;
            }
            Tok::Id("mod") => {
                i += 2; // the name
            }
            Tok::Id(_) if i > 0 && toks[i - 1] == Tok::Sep => {
                i += 1; // not the start of a path
            }
            Tok::Id(_) => {
                let mut path = Vec::new();
                let mut j = i;
                while let Some(&Tok::Id(w)) = toks.get(j) {
                    path.push(w);
                    if toks.get(j + 1) == Some(&Tok::Sep) {
                        j += 2;
                    } else {
                        break;
                    }
                }
                if path.len() > 1 {
                    record(&path);
                }
                i = j.max(i) + 1;
            }
            _ => i += 1,
        }
    }
    let closed = !cut && i == toks.len() && toks.first() != Some(&Tok::Sep) && toks.last() != Some(&Tok::Sep);
    (out.into_iter().map(|(k, m)| (k.map(String::from), m.to_string())).collect(), closed)
}

/// The identifiers of each `pub use` statement.
pub(super) fn reexports_of(text: &str) -> Vec<BTreeSet<String>> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        let t = line.trim();
        if cur.is_none() && (t.starts_with("pub use ") || t.starts_with("pub(crate) use ")) {
            cur = Some(String::new());
        }
        if let Some(s) = cur.as_mut() {
            s.push_str(t);
            s.push(' ');
            if t.contains(';') {
                let words: BTreeSet<String> = s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '*')).filter(|w| !w.is_empty()).map(String::from).collect();
                out.push(words);
                cur = None;
            }
        }
    }
    out
}

/// GATE-TIER-2: the C entry points a module's text defines (`extern "C" fn name`, `extern "C-unwind" fn name`) and the
/// references of each body (the `fn` line to the first `}` line at its indentation; a one-line body is that line).
pub(super) fn entries_of(text: &str, aliases: &BTreeMap<String, String>) -> Vec<(String, BTreeSet<Ref>)> {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("//") {
            continue;
        }
        let Some(k) = t.find("extern \"C").and_then(|k| t[k..].find(" fn ").map(|f| k + f + 4)) else { continue };
        let name: String = t[k..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if name.is_empty() || t.trim_end().ends_with(';') {
            continue;
        }
        let mut end = i;
        if !(t.trim_end().ends_with('}') && t.contains('{')) {
            end = lines.iter().enumerate().skip(i + 1).find(|(_, m)| !m.trim().is_empty() && indent(m) <= indent(l) && m.trim_start().starts_with('}')).map_or(lines.len() - 1, |(e, _)| e);
        }
        out.push((name, refs_of(&lines[i..=end].join("\n"), aliases)));
    }
    out
}

/// GATE-TIER-2: the identifiers of a C text (comments are not removed: a name in a comment over-selects, never misses).
pub(super) fn c_words(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')).collect()
}

/// The modules a crate root declares only under `#[cfg(feature = "selftest")]` or `#[cfg(test)]` (the cfg line, then
/// `[pub] mod name;` or `mod name {`).
pub(super) fn test_only_modules(nodes: &[Node]) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for n in nodes.iter().filter(|n| n.root) {
        let mut cfg = false;
        for l in n.text.lines().map(str::trim) {
            if l.starts_with("#[cfg(") {
                cfg = l.contains("feature = \"selftest\"") || l == "#[cfg(test)]";
                continue;
            }
            if l.starts_with("#[") || l.is_empty() {
                continue;
            }
            if cfg {
                let rest = l.strip_prefix("pub ").unwrap_or(l);
                if let Some(m) = rest.strip_prefix("mod ") {
                    out.insert((n.krate.clone(), m.trim_end_matches([';', '{', ' ']).to_string()));
                }
            }
            cfg = false;
        }
    }
    out
}

/// XTASK-AFFECTED-LAYOUT: what a product links: `libc.a` ([`Repo::image`]) or `ld.so` ([`Repo::loader`]).
#[derive(Default)]
pub(super) struct Image {
    /// The product crate's own directory with a trailing `/` (the manifest's): outside the workspace, so no
    /// [`Crate`] holds it.
    pub(super) own: String,
    /// The directories of the crates the product links: the normal dependencies of its manifest, transitively
    /// (dev and build dependencies never reach the archive).
    pub(super) dirs: BTreeSet<String>,
    /// `(crate, module)` that a crate root declares only under `#[cfg(feature = "X")]` for a feature the product
    /// does not enable (for `libc.a` boundary's `ld` and `arch`; for `ld.so` its `runtime`, `ldconfig`, `localedef`).
    pub(super) off: BTreeSet<(String, String)>,
}

/// The normal dependencies of a manifest (`[dependencies]`, `[target.*.dependencies]`; not dev or build) and the
/// features each edge enables: `Some` for an inline `features = [...]` or none, `None` when the edge can enable
/// features this reading does not see (`workspace = true`, a `[dependencies.<name>]` table).
pub(super) fn link_deps(text: &str) -> BTreeMap<String, Option<BTreeSet<String>>> {
    dep_edges(text, "dependencies", None)
}

/// The edges of one dependency table `kind` (`dependencies`, `dev-dependencies`, `workspace.dependencies`; the
/// `[target.*.<kind>]` tables too) and the features each enables, as [`link_deps`]. XTASK-AFFECTED-LOADER: with `ws`
/// (the root manifest's `workspace.dependencies`), a `workspace = true` edge enables its own list plus the workspace
/// entry's, `None` when that entry is unknown.
pub(super) fn dep_edges(text: &str, kind: &str, ws: Option<&BTreeMap<String, Option<BTreeSet<String>>>>) -> BTreeMap<String, Option<BTreeSet<String>>> {
    let mut out: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('[') {
            section = h.trim_end_matches(']').trim_matches('[').to_string();
            if let Some(d) = section.strip_prefix(&format!("{kind}.")) {
                out.insert(d.to_string(), None);
            }
            continue;
        }
        if !(section == kind || (section.starts_with("target.") && section.ends_with(&format!(".{kind}")))) {
            continue;
        }
        let Some((key, value)) = l.split_once('=') else { continue };
        let key = key.trim();
        if key.is_empty() || key.starts_with('#') || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            continue;
        }
        let name = match value.split_once("package") {
            Some((_, p)) if p.trim_start().starts_with('=') => p.split('\u{22}').nth(1).unwrap_or(key).to_string(),
            _ => key.to_string(),
        };
        let list = value.match_indices("features").find_map(|(i, _)| value[i + "features".len()..].trim_start().strip_prefix('=')?.trim_start().strip_prefix('[')?.split_once(']').map(|(l, _)| l));
        let own: BTreeSet<String> = list.unwrap_or_default().split('\u{22}').skip(1).step_by(2).map(String::from).collect();
        let feats: Option<BTreeSet<String>> = match (value.contains("workspace"), ws) {
            (false, _) => Some(own),
            (true, Some(ws)) => ws.get(&name).cloned().flatten().map(|w| w.into_iter().chain(own).collect()),
            (true, None) => None,
        };
        let slot = out.entry(name).or_insert_with(|| Some(BTreeSet::new()));
        match (slot.as_mut(), feats) {
            (Some(s), Some(f)) => s.extend(f),
            _ => *slot = None,
        }
    }
    out
}

/// The features a manifest's `[features]` table turns on for `enabled` (plus `default`), followed through the table;
/// another crate's features (`crate/feature`, `dep:`) are left out.
pub(super) fn features_on(manifest: &str, enabled: &BTreeSet<String>) -> BTreeSet<String> {
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut section = "";
    for l in manifest.lines().map(str::trim) {
        if l.starts_with('[') {
            section = l;
            continue;
        }
        if section == "[features]"
            && let Some((k, v)) = l.split_once('=') {
                table.insert(k.trim().to_string(), v.split('\u{22}').skip(1).step_by(2).map(String::from).collect());
            }
    }
    let mut on: BTreeSet<String> = enabled.iter().cloned().chain(std::iter::once("default".to_string())).collect();
    let mut stack: Vec<String> = on.iter().cloned().collect();
    while let Some(f) = stack.pop() {
        for g in table.get(&f).into_iter().flatten().filter(|g| !g.contains('/') && !g.starts_with("dep:")) {
            if on.insert(g.clone()) {
                stack.push(g.clone());
            }
        }
    }
    on
}

/// The modules a crate root declares under exactly `#[cfg(feature = "X")]`, `(X, module)`. Any other cfg (`any(..)`,
/// stacked attributes) is not read: the module counts as linked.
pub(super) fn feature_gated_modules(root_text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut gate: Option<&str> = None;
    for l in root_text.lines().map(str::trim) {
        if let Some(rest) = l.strip_prefix("#[cfg(feature = \u{22}") {
            gate = if gate.is_none() { rest.strip_suffix("\u{22})]") } else { None };
            continue;
        }
        if l.starts_with("#[cfg") {
            gate = None;
            continue;
        }
        if l.starts_with("#[") || l.starts_with("//") || l.is_empty() {
            continue;
        }
        if let Some(f) = gate
            && let Some(m) = l.strip_prefix("pub ").unwrap_or(l).strip_prefix("mod ") {
                out.push((f.to_string(), m.trim_end_matches([';', '{', ' ']).to_string()));
            }
        gate = None;
    }
    out
}

/// The crates the product built from `manifest` links and their modules left out by feature: the same reading for
/// `libc.a` ([`IMAGE_MANIFEST`]) and `ld.so` ([`LDSO_MANIFEST`]). An edge whose features cannot be read leaves
/// nothing out.
pub(super) fn product_image(root: &Path, manifest: &str, crates: &[Crate], nodes: &[Node]) -> Image {
    let own = manifest.rsplit_once('/').map_or("", |(d, _)| d);
    let mut img = Image { own: format!("{own}/"), ..Image::default() };
    let mut feats: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut stack: Vec<(String, Option<BTreeSet<String>>)> = link_deps(&read(&root.join(manifest))).into_iter().collect();
    while let Some((name, f)) = stack.pop() {
        let Some(c) = crates.iter().find(|c| c.name == name) else { continue };
        let slot = feats.entry(name.clone()).or_insert_with(|| Some(BTreeSet::new()));
        match (slot.as_mut(), f) {
            (Some(s), Some(f)) => s.extend(f),
            _ => *slot = None,
        }
        if img.dirs.insert(c.dir.clone()) {
            stack.extend(link_deps(&read(&root.join(&c.dir).join("Cargo.toml"))));
        }
    }
    for c in crates.iter().filter(|c| img.dirs.contains(&c.dir)) {
        let Some(Some(enabled)) = feats.get(&c.name) else { continue };
        let on = features_on(&read(&root.join(&c.dir).join("Cargo.toml")), enabled);
        for n in nodes.iter().filter(|n| n.root && n.krate == c.name) {
            img.off.extend(feature_gated_modules(&n.text).into_iter().filter(|(x, _)| !on.contains(x)).map(|(_, m)| (c.name.clone(), m)));
        }
    }
    img
}

/// AFFECTED-SELECTION-FOLLOWUPS: the ld.so product: the dependencies it builds and the features it enables on them.
pub(super) const LDSO_MANIFEST: &str = "crates/ld-so/Cargo.toml";

/// AFFECTED-SELECTION-FOLLOWUPS: the crate whose products tests run the built `ld.so` (from the products directory). A
/// file only the ld.so product is built from ([`Repo::loader_only`]) is reached by none of them through names or
/// dependencies (niji-ld is a dependency of boundary, not a dependent), so its change selects them all: every program
/// they run starts through it.
pub(super) const LDSO_TEST_CRATE: &str = "niji-ld";

/// XTASK-AFFECTED-LOADER: the features `affected --run` adds to every crate's test build (its second pass).
pub(super) const RUN_FEATURES: &[(&str, &[&str])] = &[("niji-boundary", &["export", "selftest"])];

/// XTASK-AFFECTED-LOADER: the modules a crate root declares under `#[cfg(feature = "X")]` or
/// `#[cfg(any(feature = "X", feature = "Y", ...))]`, with the features any of which compiles them in. Any other cfg
/// (`all`, `not`, stacked attributes) is not read: the module counts as compiled.
pub(super) fn module_gates(root_text: &str) -> Vec<(BTreeSet<String>, String)> {
    let mut out = Vec::new();
    // Some(Some(features)): the next item is gated on any of them; Some(None): by a cfg this reading does not follow.
    let mut gate: Option<Option<BTreeSet<String>>> = None;
    for l in root_text.lines().map(str::trim) {
        if let Some(c) = l.strip_prefix("#[cfg(").and_then(|r| r.strip_suffix(")]")) {
            let inner = c.strip_prefix("any(").and_then(|r| r.strip_suffix(')')).unwrap_or(c);
            let set: Option<BTreeSet<String>> = inner
                .split(',')
                .map(|p| p.trim().strip_prefix("feature").and_then(|r| r.trim_start().strip_prefix('=')).and_then(|r| r.trim().strip_prefix('\u{22}')?.strip_suffix('\u{22}')).map(String::from))
                .collect();
            gate = Some(if gate.is_none() { set } else { None });
            continue;
        }
        if l.starts_with("#[cfg") {
            gate = Some(None);
            continue;
        }
        if l.starts_with("#[") || l.starts_with("//") || l.is_empty() {
            continue;
        }
        if let Some(Some(fs)) = gate.take()
            && let Some(m) = l.strip_prefix("pub ").unwrap_or(l).strip_prefix("mod ") {
                out.push((fs, m.trim_end_matches([';', '{', ' ']).to_string()));
            }
    }
    out
}

/// XTASK-AFFECTED-LOADER: per crate, the workspace crates its test build compiles code of (dev-dependencies
/// included), transitively. The crate's own edges always count. A dependency's edge onward (`B` -> `C`) counts
/// only when a module of `B` that names `C` is compiled in with the features `B` gets in that build (the union of
/// every edge into `B` there, plus [`RUN_FEATURES`]): niji-math's tests take boundary with `selftest`, and the
/// boundary modules that use niji-ld (`bootstrap`, `ld`, `arch`) are built only for the libc and ld.so
/// products, so a loader change does not reach niji-math's suites (DL-INIT-ORDER-2 ran them for 2203 s). Kept
/// whenever this cannot tell: features unknown (a `workspace = true` entry with its own features, a crate whose
/// features another crate's feature table sets), no module of `B` names `C` (a use this reading does not see).
pub(super) fn build_closures(root: &Path, crates: &[Crate], nodes: &[Node]) -> BTreeMap<String, BTreeSet<String>> {
    type Edges = BTreeMap<String, Option<BTreeSet<String>>>;
    let names: BTreeSet<&str> = crates.iter().map(|c| c.name.as_str()).collect();
    let top = read(&root.join("Cargo.toml"));
    let ws = dep_edges(&top, "workspace.dependencies", None);
    let manifest: BTreeMap<&str, String> = crates.iter().map(|c| (c.name.as_str(), read(&root.join(&c.dir).join("Cargo.toml")))).collect();
    let edges = |c: &str, kind: &str| -> Edges { dep_edges(&manifest[c], kind, Some(&ws)).into_iter().filter(|(d, _)| d != c && names.contains(d.as_str())).collect() };
    let normal: BTreeMap<&str, Edges> = names.iter().map(|&c| (c, edges(c, "dependencies"))).collect();
    let dev: BTreeMap<&str, Edges> = names.iter().map(|&c| (c, edges(c, "dependencies").into_iter().chain(edges(c, "dev-dependencies")).collect())).collect();
    // `niji/selftest` in boundary's feature table: niji's features are set from outside, not followed.
    let mut cross: BTreeSet<String> = BTreeSet::new();
    for m in manifest.values() {
        let mut in_features = false;
        for l in m.lines().map(str::trim) {
            if l.starts_with('[') {
                in_features = l == "[features]";
            } else if in_features {
                cross.extend(l.split('\u{22}').skip(1).step_by(2).filter_map(|v| v.split_once('/')).map(|(d, _)| d.trim_end_matches('?').to_string()));
            }
        }
    }
    let gates: BTreeMap<&str, Vec<(BTreeSet<String>, String)>> = nodes.iter().filter(|n| n.root).map(|n| (n.krate.as_str(), module_gates(&n.text))).collect();
    let mut out = BTreeMap::new();
    for a in crates {
        let a_name = a.name.as_str();
        // The features each crate of the build gets: every edge into it, unified (None: unknown).
        let mut feats: Edges = BTreeMap::new();
        let mut members: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<(String, Option<BTreeSet<String>>)> = dev[a_name].clone().into_iter().collect();
        while let Some((b, f)) = stack.pop() {
            if b == a.name {
                continue;
            }
            let slot = feats.entry(b.clone()).or_insert_with(|| Some(BTreeSet::new()));
            match (slot.as_mut(), f) {
                (Some(s), Some(f)) => s.extend(f),
                _ => *slot = None,
            }
            if members.insert(b.clone()) {
                stack.extend(normal[b.as_str()].clone());
            }
        }
        for (c, fs) in RUN_FEATURES {
            if let Some(Some(s)) = feats.get_mut(*c) {
                s.extend(fs.iter().map(|f| f.to_string()));
            }
        }
        let live = |b: &str, c: &str| -> bool {
            let Some(Some(f)) = feats.get(b).filter(|_| !cross.contains(b)) else { return true };
            let on = features_on(&manifest[b], f);
            let off = |m: &str| gates.get(b).is_some_and(|g| g.iter().any(|(fs, x)| x == m && fs.is_disjoint(&on)));
            let namers: Vec<&Node> = nodes.iter().filter(|n| n.krate == b && n.refs.iter().any(|(k, _)| k.as_deref() == Some(c))).collect();
            namers.is_empty() || namers.iter().any(|n| n.root || !off(&n.name))
        };
        // The crate's own edges (normal, dev and build: `parse_manifest`) always count.
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<String> = a.deps.iter().filter(|d| names.contains(d.as_str()) && **d != a.name).cloned().collect();
        while let Some(b) = stack.pop() {
            if seen.insert(b.clone()) {
                stack.extend(normal[b.as_str()].keys().filter(|c| live(&b, c)).cloned());
            }
        }
        out.insert(a.name.clone(), seen);
    }
    out
}

/// SO-MUTANT-PRODUCTS: the product groups (`so::GROUPS`) a test's text names beyond libc, which every set holds:
/// the interpreter (`INTERP`, `ld-linux`, `ld.so`), libm (`libm`, `-lm`), the placeholder libraries and libresolv,
/// the tools. `None` when the text names the whole products directory to a program that may read any of them
/// (`conformance`).
pub fn products_named(text: &str) -> Option<crate::so::Products> {
    use crate::so::Group;
    if text.contains("conformance") {
        return None;
    }
    let any = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let mut set = std::collections::BTreeSet::from([Group::Libc]);
    for (g, words) in [
        (Group::Ld, &["INTERP", "ld-linux", "ld.so", "ld_so", "ldso"][..]),
        (Group::Libm, &["libm", "-lm", "libmvec"][..]),
        (Group::Libs, &["libpthread", "libdl", "librt", "libutil", "libanl", "malloc_debug", "libresolv", "-lpthread", "-ldl", "-lrt", "-lutil", "-lanl", "-lresolv", "placeholder"][..]),
        (Group::Tools, &["ldconfig", "localedef", "getconf", "getent", "iconv", "ldd"][..]),
    ] {
        if any(words) {
            set.insert(g);
        }
    }
    Some(crate::so::Products(set))
}

/// Whether a test target's text (its source and the support files it names) uses the products, so they are built
/// before it runs. `join("niji")`: the products directory under the target dir, as the ld tests that run the built
/// `ld.so` name it (`target().join("niji").join(Native::INTERP)`).
pub fn names_products(text: &str) -> bool {
    text.contains("target/niji")
        || text.contains("join(\"niji\")")
        || text.contains("libc.a")
        || text.contains("niji-crt1")
        || text.contains("conformance")
}

/// XTASK-GATE-HONEST item 1: the text of every file `files` compile through a literal `#[path = "..."]` or
/// `include!("...")` (each resolved against the including file's directory, as rustc resolves an outline module's
/// path attribute), followed transitively, wherever it lives (another crate's `tests/support/`). The products
/// classification reads it beside the target's own text: `corpus.rs`, reached from niji-products' corpus modules,
/// names `target/niji/libc.a` and its own text does not. A file that cannot be read adds nothing.
pub fn path_included_text(files: &[PathBuf]) -> String {
    let mut seen: BTreeSet<PathBuf> = files.iter().cloned().collect();
    let mut stack: Vec<PathBuf> = files.to_vec();
    let mut out = String::new();
    while let Some(f) = stack.pop() {
        let text = read(&f);
        if !files.contains(&f) {
            out.push('\n');
            out.push_str(&text);
        }
        let dir = f.parent().map(Path::to_path_buf).unwrap_or_default();
        for l in text.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
            if !(l.starts_with("#[path") || l.contains("include!(")) {
                continue;
            }
            let Some(lit) = l.split('"').nth(1).filter(|s| s.ends_with(".rs")) else { continue };
            let next = normalize(&dir.join(lit));
            if seen.insert(next.clone()) {
                stack.push(next);
            }
        }
    }
    out
}

/// `a/b/../c` as `a/c` (lexically; the files followed are in the tree, no symlinks are resolved).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

impl Repo {
    /// XTASK-AFFECTED-LAYOUT: can a change to `f` change what a static program links from `libc.a`? A source,
    /// data file or build script of a crate the libc product links (not a module compiled only for tests or only
    /// under a feature the product does not enable), a C or assembly source or header of csys (boundary's build
    /// script compiles it), the libc product crate itself (its hot-text list included) and the image tools.
    pub(super) fn reaches_image(&self, f: &str) -> bool {
        f.starts_with("csys/src/") || f.starts_with("csys/include/") || IMAGE_TOOLS.iter().any(|t| in_xtask_file(t, f)) || self.links(&self.image, f)
    }

    /// Can a change to `f` change what `ld.so` links, by the rule [`Repo::reaches_image`] applies to `libc.a`: a
    /// source, data file or build script of a crate the ld.so product links (not a module compiled only for tests
    /// or only under a feature the product does not enable: boundary's `ld` and `arch` are in) and the product crate.
    pub(super) fn reaches_loader(&self, f: &str) -> bool {
        self.links(&self.loader, f)
    }

    /// Does a change to `f` reach `ld.so` and not `libc.a` (boundary's `ld` and `arch`, the ld.so product crate)?
    pub(super) fn loader_only(&self, f: &str) -> bool {
        !self.reaches_image(f) && self.reaches_loader(f)
    }

    /// Is `f` part of what `img` is built from: its product crate, or a manifest, build script or linked source
    /// module of a crate it links?
    fn links(&self, img: &Image, f: &str) -> bool {
        if f.starts_with(&img.own) {
            return true;
        }
        let Some(c) = self.crate_of(f).filter(|c| img.dirs.contains(&c.dir)) else { return false };
        let inner = &f[c.dir.len() + 1..];
        if inner == "build.rs" || inner == "Cargo.toml" {
            return true;
        }
        let Some(src) = inner.strip_prefix("src/") else { return false };
        let top = src.split('/').next().unwrap_or(src);
        let key = (c.name.clone(), top.split('.').next().unwrap_or(top).to_string());
        !self.test_only.contains(&key) && !img.off.contains(&key)
    }

    /// Is `krate::module` declared only under a test cfg?
    #[cfg(test)]
    pub fn test_only_has(&self, krate: &str, module: &str) -> bool {
        self.test_only.contains(&(krate.to_string(), module.to_string()))
    }

    /// XTASK-PLANTS-PRODUCTS-REBUILD: does test target `name` (of package `krate`, or of any package) use the products,
    /// by the rule `run` uses to build them? `None` when no target or more than one has that name.
    pub fn test_uses_products(&self, krate: Option<&str>, name: &str) -> Option<bool> {
        let mut found = self.targets.iter().filter(|t| t.name == name && krate.is_none_or(|k| t.krate == k));
        let first = found.next()?;
        if found.next().is_some() {
            return None;
        }
        Some(first.products)
    }

    /// PLANTS-REBUILD-ONLY-NEEDED: test target `name` (of package `krate`, or of any package, as
    /// [`Repo::test_uses_products`] finds it) as its package's directory (relative to the root) and the support
    /// directories of `tests/` it names; `None` when no target or more than one has that name.
    pub fn test_target_dirs(&self, krate: Option<&str>, name: &str) -> Option<(String, Vec<String>)> {
        let mut found = self.targets.iter().filter(|t| t.name == name && krate.is_none_or(|k| t.krate == k));
        let first = found.next()?;
        if found.next().is_some() {
            return None;
        }
        let dir = self.crates.iter().find(|c| c.name == first.krate)?.dir.clone();
        Some((dir, first.support.iter().cloned().collect()))
    }

    pub fn load(root: &Path) -> Repo {
        let top = read(&root.join("Cargo.toml"));
        let mut members = Vec::new();
        if let Some(i) = top.find("members")
            && let Some(open) = top[i..].find('[')
                && let Some(close) = top[i + open..].find(']') {
                    members = top[i + open + 1..i + open + close].split('\u{22}').skip(1).step_by(2).map(String::from).collect();
                }
        let mut crates = Vec::new();
        for dir in &members {
            let manifest = read(&root.join(dir).join("Cargo.toml"));
            let (name, deps) = parse_manifest(&manifest);
            if !name.is_empty() {
                let lib = root.join(dir).join("src/lib.rs").is_file() || manifest.lines().any(|l| l.trim() == "[lib]");
                crates.push(Crate { name, dir: dir.clone(), deps, lib });
            }
        }
        let aliases: BTreeMap<String, String> = crates.iter().map(|c| (c.name.replace('-', "_"), c.name.clone())).collect();
        let mut nodes = Vec::new();
        let mut targets = Vec::new();
        let mut support_texts = BTreeMap::new();
        let mut support_rust = BTreeSet::new();
        for c in crates.iter().filter(|c| c.dir != "xtask") {
            let cdir = root.join(&c.dir);
            // Nodes: top-level modules of src (one per file of boundary's `posix/`).
            let src = cdir.join("src");
            for p in sorted_dir(&src) {
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                let mut files = Vec::new();
                if p.is_dir() {
                    files_under(&p, &["rs"], &mut files);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    files.push(p.clone());
                } else {
                    continue;
                }
                if p.is_dir() && stem == "posix" && c.name == "niji-boundary" {
                    for f in files {
                        let n = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                        let text = read(&f);
                        nodes.push(Node { krate: c.name.clone(), section: sections_of(&n, "").into_iter().next(), hdr: sections_of(&n, &text), name: n, root: false, refs: refs_of(&text, &aliases), reexports: Vec::new(), text, idents: Default::default() });
                    }
                    continue;
                }
                let text: String = files.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n");
                let root_file = !p.is_dir() && (stem == "lib" || stem == "main");
                nodes.push(Node { krate: c.name.clone(), name: stem, root: root_file, section: None, hdr: sections_of("", &text), refs: refs_of(&text, &aliases), reexports: if root_file { reexports_of(&text) } else { Vec::new() }, text, idents: Default::default() });
            }
            // Test targets: tests/*.rs and tests/*/main.rs, with the support directories they name.
            let tdir = cdir.join("tests");
            let entries = sorted_dir(&tdir);
            let subdirs: Vec<(String, PathBuf)> = entries.iter().filter(|p| p.is_dir()).map(|p| (p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.clone())).collect();
            // AFFECTED-TESTS-ONE-LOAD, D-X.160: each support directory's files (path, text, references, closed), read once for
            // every target of the crate that names it (core's `oracle/` is named by about a hundred).
            type SupportFile = (String, String, BTreeSet<Ref>, bool);
            let mut support_files: BTreeMap<String, Vec<SupportFile>> = BTreeMap::new();
            if c.name == crate::products_area::PACKAGE {
                // PRODUCTS-AREA-BINARIES (D-X.218): each module of an area binary is a test set of its own (the logical
                // `(niji-products, <module>)`, `products_area::locate`), its text its own file; the support it includes
                // lives in other crates' `tests/` and is reached by path (the cross-crate rule of `select_files`).
                for p in entries.iter().filter(|p| p.is_dir() && p.join("main.rs").is_file()) {
                    for f in sorted_dir(p) {
                        let Some(name) = f.file_name().and_then(|s| s.to_str()).and_then(|n| n.strip_suffix(".rs")).filter(|n| *n != "main").map(str::to_string) else { continue };
                        let text = read(&f);
                        let products = names_products(&text) || names_products(&path_included_text(std::slice::from_ref(&f)));
                        targets.push(Target { krate: c.name.clone(), sections: sections_of(&name, &text), refs: refs_of(&text, &aliases), name, support: BTreeSet::new(), products, own: text.len(), text, uses: None, idents: Default::default() });
                    }
                }
                continue;
            }
            for p in &entries {
                let (name, file) = if p.is_dir() {
                    if !p.join("main.rs").exists() {
                        continue;
                    }
                    (p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.join("main.rs"))
                } else if p.extension().is_some_and(|e| e == "rs") {
                    (p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.clone())
                } else {
                    continue;
                };
                let mut text = read(&file);
                let mut own_files = vec![file.clone()];
                if p.is_dir() {
                    let mut all = Vec::new();
                    files_under(p, &["rs", "c", "h"], &mut all);
                    text = all.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n");
                    own_files = all.into_iter().filter(|f| f.extension().is_some_and(|e| e == "rs")).collect();
                }
                let own = text.len();
                // The support directories the target names: as before, by the text read so far (its own, then the files
                // of each directory it names, in order).
                let mut support = BTreeSet::new();
                let mut named = text.clone();
                for (d, dp) in &subdirs {
                    if *dp != *p && named.contains(d.as_str()) {
                        support.insert(d.clone());
                        let files = support_files.entry(d.clone()).or_insert_with(|| {
                            let mut all = Vec::new();
                            files_under(dp, &["rs", "c", "h"], &mut all);
                            all.iter()
                                .map(|f| {
                                    let t = read(f);
                                    let (r, c) = refs_closed(&t, &aliases);
                                    (f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/"), t, r, c)
                                })
                                .collect()
                        });
                        for (_, t, _, _) in files.iter() {
                            named.push('\n');
                            named.push_str(t);
                        }
                    }
                }
                // AFFECTED-SELECTION-FOLLOWUPS: the Rust files of those directories the target compiles, followed from its
                // own source through `#[path]`, `mod` and `include!` (`support_edges`); `None` when a line includes a file
                // by a path this reading cannot see.
                let rust: Vec<&str> = support.iter().flat_map(|d| support_files[d].iter()).map(|(rel, ..)| rel.as_str()).filter(|r| r.ends_with(".rs")).collect();
                let mut uses: Option<BTreeSet<String>> = None;
                if !rust.is_empty() {
                    let mut seen: BTreeSet<&str> = BTreeSet::new();
                    let mut stack = support_edges(&text, &rust);
                    while let Some(next) = stack.as_mut().and_then(Vec::pop) {
                        if seen.insert(next) {
                            let edges = support_edges(&support_files.values().flatten().find(|(rel, ..)| rel == next).map_or(String::new(), |f| f.1.clone()), &rust);
                            match (stack.as_mut(), edges) {
                                (Some(s), Some(e)) => s.extend(e),
                                _ => stack = None,
                            }
                        }
                    }
                    if stack.is_some() {
                        uses = Some(seen.into_iter().map(String::from).collect());
                    }
                }
                // The target's references: its own text's, and each support file it uses (computed once) when every part
                // is closed (`refs_closed`: then the union is what reading the joined text gives); else the joined text's.
                // A file it uses: a non-Rust file of a directory it names (named by stem: `support_namers`), and a Rust one
                // that `uses` holds (every Rust file of the directories when `uses` is `None`).
                let (mut refs, mut closed) = refs_closed(&text, &aliases);
                for d in &support {
                    for (rel, t, r, c) in support_files[d].iter().filter(|(rel, ..)| !rel.ends_with(".rs") || uses.as_ref().is_none_or(|u| u.contains(rel))) {
                        text.push('\n');
                        text.push_str(t);
                        if !support_texts.contains_key(rel) {
                            support_texts.insert(rel.clone(), t.clone());
                        }
                        closed &= *c;
                        if closed {
                            refs.extend(r.iter().cloned());
                        }
                    }
                }
                if !closed {
                    refs = refs_of(&text, &aliases);
                }
                let products = names_products(&text) || names_products(&path_included_text(&own_files));
                targets.push(Target { krate: c.name.clone(), sections: sections_of(&name, &text), refs, name, support, products, text, own, uses, idents: Default::default() });
            }
            support_rust.extend(support_files.values().flatten().map(|(rel, ..)| rel).filter(|r| r.ends_with(".rs")).cloned());
        }
        // GATE-TIER-2: the C entry points and the modules each one's body names.
        let mut entries: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        for (x, n) in nodes.iter().enumerate() {
            for (name, refs) in entries_of(&n.text, &aliases) {
                entries.entry(name).or_default().push(Entry { node: x, refs });
            }
        }
        // A symbol csys defines and hands to a Rust entry (`printf` -> `niji_vfprintf4`): the codemap's
        // "first implementation call" column. A stale codemap only loses these extra names.
        for l in read(&root.join("docs/codemap/symbols.tsv")).lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if let (Some(sym), Some(imp)) = (f.first(), f.get(3))
                && !entries.contains_key(*sym) && entries.contains_key(*imp) {
                    let to: Vec<Entry> = entries[*imp].iter().map(|e| Entry { node: e.node, refs: e.refs.clone() }).collect();
                    entries.insert(sym.to_string(), to);
                }
        }
        // AFFECTED-TESTS-ONE-LOAD, D-X.160: the nodes each reference names, by (crate, module), so that a count below goes from a
        // text's references to the nodes they name instead of asking every text about every node.
        let mut node_index: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (x, n) in nodes.iter().enumerate() {
            node_index.entry((n.krate.as_str(), n.name.as_str())).or_default().push(x);
        }
        // The nodes `refs` (of a text in crate `krate`) names: `(Some(c), m)` names `m` of `c`, `(None, m)` names `m` of `krate`.
        let named = |refs: &BTreeSet<Ref>, krate: &str| -> BTreeSet<usize> {
            refs.iter().filter_map(|(c, m)| node_index.get(&(c.as_deref().unwrap_or(krate), m.as_str()))).flatten().copied().collect()
        };
        let mut named_by: BTreeMap<usize, usize> = BTreeMap::new();
        let all_entries: Vec<&Entry> = entries.values().flatten().collect();
        for e in &all_entries {
            for x in named(&e.refs, &nodes[e.node].krate) {
                *named_by.entry(x).or_default() += 1;
            }
        }
        let entry_hubs: BTreeSet<usize> = named_by.into_iter().filter(|&(_, k)| k * 6 >= all_entries.len()).map(|(x, _)| x).collect();
        let mut conf = Vec::new();
        for p in sorted_dir(&root.join("conformance/c")) {
            if p.extension().is_some_and(|e| e == "c") {
                let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                let text = read(&p);
                let includes = text.lines().filter_map(|l| l.trim().strip_prefix("#include")).filter_map(|r| r.trim().strip_prefix('\u{22}')).filter_map(|r| r.split('\u{22}').next()).map(String::from).collect();
                let calls = c_words(&text).into_iter().filter(|w| entries.contains_key(*w)).map(String::from).collect();
                conf.push(Conf { sections: sections_of(&name, &text), name, includes, calls });
            }
        }
        // The C layer: the symbols of each source and where the repository names them.
        let mut csys = BTreeMap::new();
        let mut all_csys = Vec::new();
        files_under(&root.join("csys/src"), &["S", "c"], &mut all_csys);
        let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
        for p in &all_csys {
            let (r, text) = (rel(p), read(p));
            csys.insert(r.clone(), CsysFile { generated: text.contains("@generated"), symbols: csys_symbols(&r, &text), labels: csys_labels(&text) });
        }
        // AFFECTED-TESTS-ONE-LOAD, D-X.160: a hash set, since `sym_refs` asks it about every word of the scanned files.
        let symbols = SymSet::new(csys.values().filter_map(|c| c.symbols.as_ref()).flatten().map(String::as_str).collect());
        let mut csys_refs = BTreeMap::new();
        let mut scan = Vec::new();
        for (dir, exts) in [
            ("crates", &["rs", "c", "h", "S", "map", "ld", "lds", "version", "tsv", "txt", "toml", "sh", "py"][..]),
            ("conformance", &["c", "h", "sh"][..]),
            ("csys", &["c", "h", "S", "tsv"][..]),
            ("include", &["h"][..]),
            ("spec", &["tsv"][..]),
            ("scripts", &["sh", "py", "txt", "map"][..]),
            ("xtask/src", &["rs"][..]),
            ("layout", &["tsv"][..]),
        ] {
            files_under(&root.join(dir), exts, &mut scan);
        }
        scan.retain(|p| reads_symbols(&rel(p)));
        for p in &scan {
            sym_refs(&rel(p), &read(p), &symbols, &mut csys_refs);
        }
        // A hub: a node named by at least a sixth of all nodes (`x` names `y`: `(Some(y's crate), y)` or, in `y`'s crate,
        // `(None, y)` is one of `x`'s references).
        let mut names_of: Vec<usize> = vec![0; nodes.len()];
        for x in &nodes {
            for y in named(&x.refs, &x.krate) {
                names_of[y] += 1;
            }
        }
        let hubs = (0..nodes.len()).filter(|&y| names_of[y] * 6 >= nodes.len()).collect();
        let test_only = test_only_modules(&nodes);
        let image = product_image(root, IMAGE_MANIFEST, &crates, &nodes);
        let loader = product_image(root, LDSO_MANIFEST, &crates, &nodes);
        let closure = build_closures(root, &crates, &nodes);
        let mut xs = Vec::new();
        files_under(&root.join("xtask/src"), &["rs"], &mut xs);
        // XTASK-AFFECTED-TOOL-TESTS: the integration tests too, so a docs or tool path one of them names (the probe
        // client, `tools/probe/probe`) selects the xtask tests (`docs_readers`).
        files_under(&root.join("xtask/tests"), &["rs"], &mut xs);
        let xtask_texts = xs
            .iter()
            .map(|p| {
                let text = read(p);
                // This command's own unit tests name sample paths: they read nothing.
                let text = if p.ends_with("xtask/src/affected/tests.rs") { String::new() } else { text };
                (rel(p), text)
            })
            .collect();
        let mut examples = Vec::new();
        for c in &crates {
            let mut xs = Vec::new();
            files_under(&root.join(&c.dir).join("examples"), &["rs"], &mut xs);
            let top = format!("{}/examples/", c.dir);
            examples.extend(xs.iter().map(|p| (rel(p), p)).filter(|(r, _)| r.strip_prefix(&top).is_some_and(|n| !n.contains('/'))).map(|(r, p)| (r, read(p))));
        }
        examples.sort();
        let abi_sections = read(&root.join("spec/symbols.tsv")).lines().skip(1).filter_map(|l| { let mut c = l.split('\t'); Some((c.next()?.to_string(), c.next()?.parse().ok()?)) }).collect();
        Repo { crates, support_texts, support_rust, closure, nodes, targets, conf, hubs, test_only, image, loader, csys, entries, entry_hubs, csys_refs, abi_sections, hdr_diff: fs::read_to_string(root.join(".changed.hdr")).ok(), fits: fit_files(root), xtask_texts, examples, xtask_diff: fs::read_to_string(root.join(".changed.xtask")).ok(), entry_diff: fs::read_to_string(root.join(".changed.abi")).ok(), entry_texts: ENTRY_TABLES.iter().filter_map(|f| fs::read_to_string(root.join(f)).ok().map(|t| (f.to_string(), t))).collect() }
    }

    /// The module of the graph a source path belongs to, `(crate, module)`, as `classify_path` names it.
    pub(crate) fn module_of(&self, path: &str) -> Option<(String, String)> {
        let c = self.crate_of(path)?;
        let inner = path[c.dir.len() + 1..].strip_prefix("src/")?;
        let parts: Vec<&str> = inner.split('/').collect();
        let stem = |s: &str| s.split('.').next().unwrap_or(s).to_string();
        let name = if c.name == "niji-boundary" && parts.len() >= 2 && parts[0] == "posix" { stem(parts[1]) } else { stem(parts[0]) };
        Some((c.name.clone(), name))
    }

    /// AFFECTED-LAYOUT-ROWS: the changed entries of entry table `f` when its base diff changes only entries
    /// ([`entry_change`]); `None` for any other file, without a diff or text, or for any other change.
    pub(super) fn entry_change(&self, f: &str) -> Option<BTreeSet<String>> {
        if !ENTRY_TABLES.contains(&f) {
            return None;
        }
        entry_change(self.entry_diff.as_deref()?, f, self.entry_texts.get(f)?)
    }

    pub(super) fn crate_of(&self, path: &str) -> Option<&Crate> {
        self.crates.iter().find(|c| path.starts_with(&format!("{}/", c.dir)))
    }

    /// `c` and every crate that depends on it.
    pub(super) fn dependents(&self, c: &str) -> BTreeSet<String> {
        self.crates.iter().filter(|x| x.name == c || self.closure.get(&x.name).is_some_and(|d| d.contains(c))).map(|x| x.name.clone()).collect()
    }

    pub(super) fn may_use(&self, user: &str, used: &str) -> bool {
        user == used || self.closure.get(user).is_some_and(|d| d.contains(used))
    }
}
