//! `cargo xtask headers-gen [--check]`: libniji's C headers (plan/headers.md section 2.4, SL-HEADERS-S05).
//!
//! Inputs: the templates `headers/<path>.h.in` (structure, include guards, libniji-written function-like
//! macros), the feature levels `headers/levels.tsv` (what `features.h` computes in each probed
//! configuration of `spec/abi/ftm-configs.tsv`), the reserved-name policy `headers/reserved.tsv`, and the
//! `spec/abi` tables. Output: `libc-include/<path>`, committed, first line `@generated`. It is a root of
//! its own, not `include/`: tools and tests compile against the build host's headers with `-I include`
//! for `<niji/native.h>`, and libniji's libc headers there would shadow the host's (SL-HEADERS-S05-4).
//! `cargo xtask so` stages both trees into `target/niji/include`.
//!
//! Template markers (one per line unless noted; the decision record of SL-HEADERS-S05 holds the format):
//! * `@@generated`: the `@generated` banner.
//! * `@@emit`: every name `visibility.tsv` assigns to this header, from the tables, each under its
//!   condition, except names the template owns and reserved names `headers/reserved.tsv` omits.
//! * `@@if NAME`: `#if <condition>` with the condition of NAME in this header; the template owns NAME.
//! * `@@owns A B ...`: the template owns these names too (it defines them itself under an `@@if`).
//!   `KIND:NAME` owns only the row of that kind (`struct:statx`: the structure, not the function of that name).
//! * `@@owns-macro A B ...`: the template defines these macros itself; their function rows are still emitted.
//! * `@@value(NAME)` (inline): the C literal of NAME from `macros.tsv`.
//! * `@@addr(NAME)` (inline): the integer value of the pointer constant NAME, a bare literal for a cast (D-X.204).
//! * `@@when NAME [KIND]`: `#if` with the condition of NAME, which the template does not own (KIND: of its
//!   visibility.tsv row of that kind, e.g. `function`; default the first row).
//! * `@@enum TAG [plain]`: `enum TAG` from enumerators.tsv, its enumerators this header lists also self-naming macros
//!   (`plain`: no macros, where the reference's header defines none).
//! * `@@hidden-member MEMBER NAME...`: where an aggregate's member MEMBER is a structure whose tag this header shows
//!   in fewer configurations than the aggregate, the member is spelled, outside the tag's condition, as the scalar
//!   members of that structure named NAME... in order (same offsets and sizes): `struct stat`'s `st_atim` is
//!   `st_atime` and `__st_atimensec` where `struct timespec` belongs to the program (C 7.1.3).
//! * `@@place NAME` ... `@@end`: the lines between (markers included) define macro NAME, which the template writes
//!   itself; the generator moves them to NAME's place in the reference's order of definition (`spec/abi/
//!   macro-order.tsv`) among the macros `@@emit` writes, as `cc -E -dD` shows it (HEADERS-STAGE2-GAPS-S).
//! * `@@fragments` (at most once): the fragments `headers/<path>.h.d/*.frag`, in file-name order, their text in
//!   place of this line before any other marker is read, so a fragment holds markers too (`@@owns`, `@@if`, ...).
//!   A header family that stories add to is one fragment each: adding a family adds a file (HEADERS-FRAGMENTS).
//!   A `.d` directory needs the marker in its template, and holds only `.frag` files.
//!
//! Markers and inputs of one slice only (`@@intc`, `@@syscalls`, ...) live in that slice's module,
//! `headers/slices/<slice>.rs` (a [`Slice`]), which `xtask/build.rs` finds by listing the directory, and the headers
//! of each slice are listed in `headers/slices/<slice>.tsv`: a slice adds files and edits no list or function here
//! (SL-HEADERS-REGISTRY; plan/headers.md section 4, "Adding a slice").
//!
//! A condition is searched over the levels: the smallest disjunction of terms (a level test or the
//! conjunction of two) true in exactly the configurations `visibility.tsv` lists, ignoring the
//! configurations the header rejects and those where the name is already visible without any header.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

mod aggregates;
mod cond;
mod enums;
mod functions;
mod objects;
mod rows;
mod typedefs;
mod types;
mod values;
pub(crate) use cond::*;
use types::*;

const TEMPLATES: &str = "headers";
const OUT: &str = "libc-include";
const LEVELS: &str = "headers/levels.tsv";
const RESERVED: &str = "headers/reserved.tsv";
/// Who provides a declared function libc does not export (rulings #6714, #6715).
const PROVIDERS: &str = "headers/providers.tsv";
/// One table per slice, `<slice>.tsv`: the headers the slice ships, one row each (columns `header`, `p1`, `uapi`;
/// spec/tools/header_check.py reads the other columns).
const SLICE_TABLES: &str = "headers/slices";
/// Function-pointer structure members: the spelling of the type layouts.tsv records only as `fn(...) *`.
const FNMEMBERS: &str = "headers/fnmembers.tsv";
/// Function parameters declared in the array form of an array typedef where prototypes.tsv spells the pointer.
const ARRAYPARAMS: &str = "headers/arrayparams.tsv";
/// A macro's value in one header where the reference's differs from the name's macros.tsv row.
pub(crate) const MACRO_VALUES: &str = "spec/abi/macro-values.tsv";
/// A macro's replacement text where the reference's spelling matters beyond its value (a kernel header's own text).
const MACRO_SPELLINGS: &str = "spec/abi/macro-spellings.tsv";
/// Integer macros spelled as a cast of their literal, which `#if` rejects as the reference's (D-X.204).
const MACRO_CASTS: &str = "spec/abi/macro-casts.tsv";
/// Macros a header defines together under one `#ifndef` of the first (HEADERS-LSEEK-AND-SYSCALL-NAMES).
const MACRO_GROUPS: &str = "headers/macro-groups.tsv";
/// Structure tags the reference defines inside another aggregate's definition.
const NESTED_TAGS: &str = "headers/nested-tags.tsv";
/// The order in which the reference's header, alone, defines its macros (`cc -E -dD`; HEADERS-STAGE2-GAPS-S).
const MACRO_ORDER: &str = "spec/abi/macro-order.tsv";
const BANNER: &str = "/* @generated by `cargo xtask headers-gen` from headers/ and spec/abi. Do not edit. */";

type Rows = Vec<BTreeMap<String, String>>;

fn tsv(root: &Path, rel: &str) -> Result<Rows, String> {
    let text = fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
    let head: Vec<&str> = lines.next().ok_or(format!("{rel}: empty"))?.split('\t').collect();
    Ok(lines.map(|l| head.iter().zip(l.split('\t')).map(|(h, v)| (h.to_string(), v.to_string())).collect()).collect())
}

/// What one header slice adds to the generator: `headers/slices/<slice>.rs` defines `pub(super) const SLICE: Slice`,
/// and `xtask/build.rs` lists the files (SL-HEADERS-REGISTRY), so a slice edits no shared list or function.
struct Slice {
    /// Line markers (`@@name args...`, the first word of a template line) the slice's templates use.
    pub markers: &'static [Marker],
    /// Inline markers: each occurrence of `token` in a template line becomes the value, computed once per run.
    pub inline: &'static [Inline],
    /// Functions the slice's headers declare that no default-version export of the shared library provides
    /// (they link from elsewhere), so the export check leaves them alone.
    pub linked_elsewhere: &'static [&'static str],
}

struct Marker {
    pub name: &'static str,
    /// Called with the generator of the header and the words after the marker; it appends to `g.out`, and
    /// to `g.errors` for a problem.
    pub run: fn(&mut Gen<'_>, &[&str]),
}

struct Inline {
    pub token: &'static str,
    pub value: fn(&Path) -> Result<String, String>,
}

/// The slice modules (`headers/slices/*.rs`), listed by `xtask/build.rs`.
mod slices {
    include!(concat!(env!("OUT_DIR"), "/header_slices.rs"));
}

/// The markers of the generator itself; a slice marker may not reuse one.
const CORE_MARKERS: &[&str] = &["@@generated", "@@emit", "@@owns", "@@owns-macro", "@@if", "@@when", "@@enum", "@@hidden-member", "@@place", "@@end"];

/// The slice marker named `word`.
fn slice_marker(word: &str) -> Option<&'static Marker> {
    slices::ALL.iter().flat_map(|(_, s)| s.markers.iter()).find(|m| m.name == word)
}

/// Two slices defining one marker or inline token, or a slice redefining a core marker.
fn registry_problems() -> Vec<String> {
    let mut seen: BTreeMap<&str, &str> = CORE_MARKERS.iter().map(|m| (*m, "headers.rs")).collect();
    let mut out = Vec::new();
    for (slice, s) in slices::ALL {
        for name in s.markers.iter().map(|m| m.name).chain(s.inline.iter().map(|i| i.token)) {
            if !name.starts_with("@@") {
                out.push(format!("headers/slices/{slice}.rs: marker {name} does not start with @@"));
            }
            if let Some(prev) = seen.insert(name, slice) {
                out.push(format!("headers/slices/{slice}.rs: marker {name} is also defined by {prev}"));
            }
        }
    }
    out
}

/// layouts.tsv's rows against the declaration order the generator emits them in: members are declared in row order, so a
/// member's offset is never below the previous member's of the same aggregate level (a union's members share one offset,
/// a bit-field has its storage unit's) and a member's parts (`m.x`) never start below `m`. A table whose offsets
/// disagree with its rows would otherwise give a header whose layout differs from the table's. One message per problem.
fn layout_order_problems(layouts: &BTreeMap<String, Rows>) -> Vec<String> {
    let mut out = Vec::new();
    for (key, rows) in layouts {
        // The last row seen at each level, by the path of the level's aggregate member (empty: the aggregate itself),
        // and each member's offset by path.
        let mut last: BTreeMap<&str, (u64, &str)> = BTreeMap::new();
        let mut at: BTreeMap<&str, u64> = BTreeMap::new();
        for r in rows.iter().filter(|r| !r["member"].is_empty()) {
            let member = r["member"].as_str();
            let parent = member.rsplit_once('.').map_or("", |(p, _)| p);
            let Ok(off) = r["offset_or_size"].parse::<u64>() else {
                out.push(format!("layouts.tsv: {key}: member `{member}` has the offset `{}`, not a number", r["offset_or_size"]));
                continue;
            };
            // A bit-field's offset is its storage unit's, which may start before the member declared ahead of it
            // (`struct ip_timestamp`): its position is the bit offset. An anonymous aggregate opens a group of its
            // own members, a union's alternatives each at the group's start (`struct udphdr`).
            let (bits, anon) = (r["bitfield"].starts_with("bits "), member.rsplit('.').next() == Some("<anon>"));
            if bits {
                continue;
            }
            if let Some(&(prev_off, prev)) = last.get(parent).filter(|(o, _)| off < *o && !anon) {
                out.push(format!("layouts.tsv: {key}: member `{member}` is at offset {off}, below `{prev}` at {prev_off}, which the rows declare before it"));
            }
            if let Some(&parent_off) = at.get(parent).filter(|o| off < **o) {
                out.push(format!("layouts.tsv: {key}: member `{member}` is at offset {off}, below its enclosing member `{parent}` at {parent_off}"));
            }
            last.insert(parent, (off, member));
            at.insert(member, off);
        }
    }
    out
}

/// The rows of `headers/slices/*.tsv` against the templates: each row's header has a template, no header is in two
/// rows and every template is in a row. One message per problem, naming the row (`headers/slices/s09.tsv:7`).
fn slice_table_problems(root: &Path, templates: &[String]) -> Result<Vec<String>, String> {
    let have: BTreeSet<&str> = templates.iter().map(String::as_str).collect();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut out = Vec::new();
    let mut files: Vec<String> = files_below(&root.join(SLICE_TABLES))?.into_iter().filter(|f| f.ends_with(".tsv") && !f.contains('/')).collect();
    files.sort();
    for f in files {
        let rel = format!("{SLICE_TABLES}/{f}");
        let text = fs::read_to_string(root.join(&rel)).map_err(|e| format!("{rel}: {e}"))?;
        let mut head = true;
        for (i, line) in text.lines().enumerate() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let cells: Vec<&str> = line.split('\t').collect();
            if head {
                head = false;
                if cells.first() != Some(&"header") {
                    out.push(format!("{rel}:{}: the first column is not `header`", i + 1));
                    break;
                }
                continue;
            }
            let (h, at) = (cells[0], format!("{rel}:{}", i + 1));
            if !have.contains(h) {
                out.push(format!("{at}: {h}: no template headers/{h}.in"));
            }
            if let Some(prev) = seen.insert(h.to_string(), at.clone()) {
                out.push(format!("{at}: {h} is also in {prev}"));
            }
        }
    }
    for t in templates.iter().filter(|t| t.ends_with(".h") && !seen.contains_key(*t)) {
        out.push(format!("headers/{t}.in: {t} is in no {SLICE_TABLES}/*.tsv row"));
    }
    Ok(out)
}

struct Tables {
    lv: Levels,
    vis: Rows,
    macros: BTreeMap<String, (String, String)>,
    typedefs: BTreeMap<(String, String), BTreeMap<String, String>>,
    protos: BTreeMap<String, String>,
    layouts: BTreeMap<String, Rows>,
    addr: BTreeMap<String, Vec<(String, String)>>,
    calls: BTreeMap<String, String>,
    /// The symbol a call binds to under `_FILE_OFFSET_BITS=64` where the probes saw one only with `+gnu64` (a GNU-only function).
    lfs: BTreeMap<String, String>,
    nothrow: BTreeSet<String>,
    /// `spec/abi/diagattrs.tsv`: the ` __attribute__ ((...))` text of each function that has diagnostic attributes.
    attrs: BTreeMap<String, String>,
    /// `diagattrs.tsv` rows with noreturn `nonzero:K`: the function and K (1-based), for the GCC wrapper (functions.rs).
    nonzero_noreturn: BTreeMap<String, usize>,
    /// The scalar functions whose vector variants `libmvec.so.1` exports (versions.tsv): their declarations carry
    /// `__NIJI_SIMD` (features.h.in defines it, beside `__NIJI_NOTHROW`, so every unit with a declaration has it),
    /// so a vectorizing compiler calls those variants (D-X.170).
    simd: BTreeSet<String>,
    exported: BTreeSet<String>,
    reserved: BTreeMap<String, String>,
    /// The `linked_elsewhere` names of every slice.
    linked_elsewhere: BTreeSet<&'static str>,
    /// `headers/providers.tsv`: a declared function libc does not provide -> who does (`program`, `debugger`, `none`).
    providers: BTreeMap<String, String>,
    /// initializers.tsv: initializer -> (type, bytes in hexadecimal).
    inits: BTreeMap<String, (String, String)>,
    /// fnmembers.tsv: (layouts.tsv type, member path) -> the member's declarator, `@` standing for its name.
    fnmembers: BTreeMap<(String, String), String>,
    /// arrayparams.tsv: function -> (1-based parameter, array typedef) declared in the array form.
    arrayparams: BTreeMap<String, Vec<(usize, String)>>,
    /// enumerators.tsv: an enumeration tag (`enum __pid_type`, or `typedef idtype_t` for an enumeration without a tag
    /// that a typedef names) -> its enumerators and values, in declaration order.
    enums: BTreeMap<String, Vec<(String, String)>>,
    /// enumerators.tsv: an enumerator -> the tag of its enumeration.
    enum_of: BTreeMap<String, String>,
    /// enum-macros.tsv (HEADERS-CXX-ENUM-TYPES): a macro that is an enumerator in the reference -> the enumerator it
    /// names (itself, or the enumerator of the same enumeration with its value), and the headers where it does not.
    enum_macros: BTreeMap<String, (String, BTreeSet<String>)>,
    /// macro-forms.tsv (HEADERS-FEATURES-FORMS): the (header, macro) pairs whose definition the reference does NOT put
    /// in force over a program's earlier definition of the name (a black-box probe of every macro visibility.tsv shows
    /// under `_GNU_SOURCE`). Those, and macros not visible there (not probed), are emitted under `#ifndef`; every
    /// other one is defined outright, as the reference does.
    guarded: BTreeSet<(String, String)>,
    /// kernel-spelled.tsv (spec/tools/kernel_spelled.py): macros a kernel UAPI header also defines, in another
    /// spelling (`<asm/ioctls.h>`, included first by `<sys/ioctl.h>`, spells FIOASYNC `0x5452`). They stay under
    /// `#ifndef`: with the kernel header in front, its outright definition is the one that replaces a program's, as in
    /// the reference; a second outright definition in another spelling would be a redefinition (header_check.py P5
    /// and its kernel-first orders, `-Wsystem-headers -Werror`).
    kernel_spelled: BTreeSet<String>,
    /// macro-aliases.tsv (HEADERS-STAGE2-GAPS-B): (header, macro) -> the macro name the reference's header defines it as
    /// (`AF_INET` as `PF_INET`), from the black-box alias probe (spec/tools/header_checks/aliases.py).
    macro_aliases: BTreeMap<(String, String), String>,
    /// macro-values.tsv (HEADERS-STAGE2-GAPS-J): (header, macro) -> (type, value) where the reference's header gives
    /// a name another value than its macros.tsv row (one name, unrelated meanings: `DELETE` is 2 in
    /// <protocols/talkd.h> and 0 in <arpa/nameser_compat.h>); every other header takes the macros.tsv row.
    header_values: BTreeMap<(String, String), (String, String)>,
    /// macro-spellings.tsv (HEADERS-STAGE2-GAPS-K): macro -> its replacement text in every header that shows it, where
    /// the reference's spelling matters beyond the value: a kernel UAPI header's own text (the reference's, token for
    /// token: `PPPIOCGFLAGS` as `_IOR('t', 90, int)`), so the two headers meet without a redefinition and the ioctl
    /// requests keep their `_IOR` form. Such a name takes the header's form (`redefined`) despite `kernel_spelled`
    /// (the kernel's text is the same), under the emit-once guard: several libniji headers show some of them
    /// (TIOCSER_TEMT in five), the first one included defines it (header_checks/dup.py).
    spellings: BTreeMap<String, String>,
    /// macro-casts.tsv (D-X.204): the integer macros spelled `((TYPE) LITERAL)`, not usable in `#if`.
    casts: BTreeSet<String>,
    /// headers/macro-groups.tsv (HEADERS-LSEEK-AND-SYSCALL-NAMES): the key macro -> the group's members, the key
    /// first. Every header that shows the key defines the members it shows under one `# ifndef KEY`, each in that
    /// header's own text: the first such header included defines the group, a later one none of it (no redefinition
    /// where two headers spell a member differently, `L_SET` 0 and `SEEK_SET`), and a program's earlier KEY keeps
    /// the whole group out (black-box probe of the reference).
    macro_groups: BTreeMap<String, Vec<String>>,
    /// headers/nested-tags.tsv (HEADERS-STAGE2-GAPS-J): structure tag -> the layouts.tsv aggregate whose definition
    /// defines it, at its member, as the reference does (`struct whoent` inside `struct whod`: C++ names it
    /// `whod::whoent`; in C the tag's scope is the file's either way).
    nested_tags: BTreeMap<String, String>,
    /// macro-order.tsv (HEADERS-STAGE2-GAPS-S): header -> macro -> its rank in the order the reference's header, alone,
    /// defines its macros (`cc -E -dD`; spec/tools/macro_order.py). A build may read that order as data (libapparmor's
    /// protocol table takes the first `IPPROTO_*` name of each value), so a header emits its macros in it.
    macro_order: BTreeMap<String, BTreeMap<String, u32>>,
    /// `vis` by header and name.
    vis_index: VisIndex,
}

/// visibility.tsv by header and name (PLANTS-BUILD-SLOWDOWN). The generator asks for one header's rows of one name
/// once per name it emits; a scan of every row per question (72 278 rows, 83 headers) took about 150 s of each
/// `cargo xtask so`, every plants mutant included. Row indices keep table order, so every answer is the scan's.
#[derive(Default)]
struct VisIndex {
    /// header -> name -> its rows' indices in `vis`, in table order.
    by_name: BTreeMap<String, BTreeMap<String, Vec<usize>>>,
    /// header -> its rows' indices in `vis`, in table order.
    by_header: BTreeMap<String, Vec<usize>>,
    /// header -> the configurations of its `include-error` rows, joined.
    include_error: BTreeMap<String, u64>,
    /// name -> kind -> the configurations of its rows under header `-` (visible without any header), joined.
    bare: BTreeMap<String, BTreeMap<String, u64>>,
}

impl VisIndex {
    fn new(lv: &Levels, vis: &Rows) -> VisIndex {
        let mut ix = VisIndex::default();
        for (i, r) in vis.iter().enumerate() {
            let (header, name, kind) = (&r["header"], &r["name"], &r["kind"]);
            ix.by_name.entry(header.clone()).or_default().entry(name.clone()).or_default().push(i);
            ix.by_header.entry(header.clone()).or_default().push(i);
            let mask = || cond::mask_of(lv, &r["configs"]).unwrap_or(0);
            if kind == "include-error" {
                *ix.include_error.entry(header.clone()).or_insert(0) |= mask();
            }
            if header == "-" {
                *ix.bare.entry(name.clone()).or_default().entry(kind.clone()).or_insert(0) |= mask();
            }
        }
        ix
    }

    /// The rows (of `vis`, the table this index was built from) of `name` in `header`, in table order.
    fn rows<'a>(&'a self, vis: &'a Rows, header: &str, name: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.by_name.get(header).and_then(|m| m.get(name)).into_iter().flatten().map(|&i| &vis[i])
    }

    /// The first row of (`name`, `kind`) in `header`.
    fn row<'a>(&'a self, vis: &'a Rows, header: &str, name: &str, kind: &str) -> Option<&'a BTreeMap<String, String>> {
        self.rows(vis, header, name).find(|r| r["kind"] == kind)
    }

    /// The rows of `header`, in table order.
    fn header_rows<'a>(&'a self, vis: &'a Rows, header: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.by_header.get(header).into_iter().flatten().map(|&i| &vis[i])
    }

    /// The configurations of `header`'s `include-error` rows and of (`name`, `kind`)'s rows under header `-`, joined.
    fn dont_care(&self, header: &str, name: &str, kind: &str) -> u64 {
        self.include_error.get(header).copied().unwrap_or(0) | self.bare.get(name).and_then(|m| m.get(kind)).copied().unwrap_or(0)
    }
}

impl Tables {
    /// The visibility.tsv rows of `name` in `header`, in table order.
    fn vis_rows<'a>(&'a self, header: &str, name: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.vis_index.rows(&self.vis, header, name)
    }

    /// The first visibility.tsv row of (`name`, `kind`) in `header`.
    fn vis_row(&self, header: &str, name: &str, kind: &str) -> Option<&BTreeMap<String, String>> {
        self.vis_index.row(&self.vis, header, name, kind)
    }

    /// Whether `header` defines the macro `name` outright (see `guarded`): visible there under `_GNU_SOURCE`
    /// (configuration `gnu`, where the form was probed), not a macro-forms.tsv row and not `kernel_spelled` (unless a
    /// `spellings` row: the kernel's own text).
    fn redefined(&self, header: &str, name: &str) -> bool {
        let gnu = self.lv.ids.iter().position(|i| i == "gnu");
        let shown = self.vis_row(header, name, "macro").and_then(|r| mask_of(&self.lv, &r["configs"]).ok());
        matches!((gnu, shown), (Some(g), Some(m)) if m >> g & 1 == 1) && !self.guarded.contains(&(header.to_string(), name.to_string()))
            && (!self.kernel_spelled.contains(name) || self.spellings.contains_key(name))
    }

    /// The visibility.tsv rows of `header`, in table order.
    fn header_rows<'a>(&'a self, header: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.vis_index.header_rows(&self.vis, header)
    }

    /// The configurations of `header`'s `include-error` rows and of (`name`, `kind`)'s rows under header `-`, joined.
    fn vis_dont_care(&self, header: &str, name: &str, kind: &str) -> u64 {
        self.vis_index.dont_care(header, name, kind)
    }
}

/// A typedef or a structure or union tag used as a member type that has no layout rows of its own but whose members
/// the rows of the containing aggregate list (`data.ptr`, `data.fd` under a member `data` of type `epoll_data_t`;
/// `__data.__lock` under `__data` of type `struct __pthread_mutex_s`): those rows, at any depth, rebased to the
/// member's offset, are its layout (SL-HEADERS-S09; tags: HEADERS-GEN-COMPLETE; an array's element type from the rows of
/// its first element: HEADERS-TABLES-COMPLETE). Its size and alignment are its
/// typedefs.tsv row's; one without a size is not derived.
fn derive_layouts(layouts: &mut BTreeMap<String, Rows>, typedefs: &BTreeMap<(String, String), BTreeMap<String, String>>) {
    let mut found: Vec<(String, Rows)> = Vec::new();
    for rows in layouts.values() {
        for (i, r) in rows.iter().enumerate().filter(|(_, r)| !r["member"].is_empty() && r["member"] != "<anon>") {
            // An array member's rows describe its first element (`sort_list.addr` of `sort_list[0]`).
            let ty = &r["member_type"].split('[').next().unwrap_or_default().trim_end().to_string();
            let tkey = match ty.split_once(' ') {
                Some((k, t)) if matches!(k, "struct" | "union") && t != "<anon>" => (k.to_string(), t.to_string()),
                Some(_) => continue,
                None => ("typedef".to_string(), ty.clone()),
            };
            let Some(td) = typedefs.get(&tkey).filter(|td| !td["size"].is_empty()) else { continue };
            if layouts.contains_key(ty) || found.iter().any(|(k, _)| k == ty) {
                continue;
            }
            let (Ok(base), prefix) = (r["offset_or_size"].parse::<u64>(), format!("{}.", r["member"])) else { continue };
            let mut sub: Rows = vec![[("type", ty.as_str()), ("member", ""), ("offset_or_size", td["size"].as_str()), ("align", td["align"].as_str()), ("member_type", ""), ("bitfield", "")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()];
            for d in rows[i + 1..].iter().take_while(|d| d["member"].starts_with(&prefix)) {
                let Ok(off) = d["offset_or_size"].parse::<u64>() else { continue };
                let mut n = d.clone();
                n.insert("type".into(), ty.clone());
                n.insert("member".into(), d["member"][prefix.len()..].to_string());
                n.insert("offset_or_size".into(), (off - base).to_string());
                sub.push(n);
            }
            if sub.len() > 1 {
                found.push((ty.clone(), sub));
            }
        }
    }
    layouts.extend(found);
}

fn load(root: &Path) -> Result<Tables, String> {
    let lv = levels(root)?;
    let vis = tsv(root, "spec/abi/visibility.tsv")?;
    let macros = tsv(root, "spec/abi/macros.tsv")?.into_iter().map(|r| (r["name"].clone(), (r["type"].clone(), r["value"].clone()))).collect();
    let typedefs = tsv(root, "spec/abi/typedefs.tsv")?.into_iter().map(|r| ((r["kind"].clone(), r["name"].clone()), r)).collect();
    let protos = tsv(root, "spec/abi/prototypes.tsv")?.into_iter().map(|r| (r["name"].clone(), r["declaration"].clone())).collect();
    let mut layouts: BTreeMap<String, Rows> = BTreeMap::new();
    for r in tsv(root, "spec/abi/layouts.tsv")? {
        layouts.entry(r["type"].clone()).or_default().push(r);
    }
    derive_layouts(&mut layouts, &typedefs);
    let mut addr: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut calls = BTreeMap::new();
    let mut lfs = BTreeMap::new();
    for r in tsv(root, "spec/abi/callsites.tsv")? {
        let sym = &r["symbol"];
        let cfgs: Vec<&str> = r["configs"].split(',').collect();
        if r["mode"] == "call" && !sym.starts_with("__") && *sym != r["name"] && cfgs.iter().all(|c| c.ends_with("+gnu64") && !c.starts_with('!')) {
            lfs.insert(r["name"].clone(), sym.clone());
        }
        match r["mode"].as_str() {
            "addr" => addr.entry(r["name"].clone()).or_default().push((r["configs"].clone(), r["symbol"].clone())),
            "call" if r["configs"] == "*" => {
                calls.insert(r["name"].clone(), r["symbol"].clone());
            }
            _ => {}
        }
    }
    // A function is non-throwing when either C++ probe saw it so: C++17's `noexcept`, or C++98's `throw()` where the
    // C++17 probe could not resolve `&f` (`error`: an overload set of the C++ library's <cmath>, e.g. acosh).
    let nothrow = tsv(root, "spec/abi/noexcept.tsv")?.into_iter().filter(|r| r["cxx17"] == "noexcept" || r["cxx98"] == "throw()").map(|r| r["name"].clone()).collect();
    let diag = tsv(root, "spec/abi/diagattrs.tsv")?;
    let mut nonzero_noreturn = BTreeMap::new();
    for r in &diag {
        if !matches!(r["wur"].as_str(), "" | "1" | "fortify") {
            return Err(format!("spec/abi/diagattrs.tsv: {}: wur {:?} is neither 1 nor fortify", r["name"], r["wur"]));
        }
        match r["noreturn"].as_str() {
            "" | "1" => {}
            v => match v.strip_prefix("nonzero:").and_then(|k| k.parse::<usize>().ok()).filter(|&k| k > 0) {
                Some(k) => {
                    nonzero_noreturn.insert(r["name"].clone(), k);
                }
                None => return Err(format!("spec/abi/diagattrs.tsv: {}: noreturn {v:?} is neither 1 nor nonzero:K", r["name"])),
            },
        }
    }
    let attrs = diag.into_iter().filter_map(|r| attr_text(&r).map(|a| (r["name"].clone(), a))).collect();
    let versions = tsv(root, "spec/abi/versions.tsv")?;
    let simd = simd_scalars(&versions)?;
    let exported = versions.into_iter().filter(|r| r["binding"] == "default").map(|r| r["symbol"].clone()).collect();
    let reserved = tsv(root, RESERVED)?.into_iter().map(|r| (r["name"].clone(), r["policy"].clone())).collect::<BTreeMap<_, _>>();
    check_reserved(&reserved)?;
    let linked_elsewhere = slices::ALL.iter().flat_map(|(_, s)| s.linked_elsewhere.iter().copied()).collect();
    let inits = tsv(root, "spec/abi/initializers.tsv")?.into_iter().map(|r| (r["initializer"].clone(), (r["type"].clone(), r["bytes_hex"].clone()))).collect();
    let fnmembers = tsv(root, FNMEMBERS)?.into_iter().map(|r| ((r["type"].clone(), r["member"].clone()), r["declarator"].clone())).collect();
    let mut arrayparams: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    for r in tsv(root, ARRAYPARAMS)? {
        let k = r["param"].parse().ok().filter(|k| *k > 0).ok_or(format!("{ARRAYPARAMS}: {}: param {:?} is not a 1-based index", r["function"], r["param"]))?;
        arrayparams.entry(r["function"].clone()).or_default().push((k, r["typedef"].clone()));
    }
    let mut enums: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut enum_of = BTreeMap::new();
    for r in tsv(root, "spec/abi/enumerators.tsv")? {
        enum_of.insert(r["name"].clone(), r["tag"].clone());
        enums.entry(r["tag"].clone()).or_default().push((r["name"].clone(), r["value"].clone()));
    }
    let enum_macros = tsv(root, "spec/abi/enum-macros.tsv")?.into_iter().map(|r| (r["name"].clone(), (r["enumerator"].clone(), r["not_in"].split(',').filter(|h| !h.is_empty()).map(String::from).collect()))).collect();
    let kernel_spelled = tsv(root, "spec/abi/kernel-spelled.tsv")?.into_iter().map(|r| r["name"].clone()).collect();
    let guarded = tsv(root, "spec/abi/macro-forms.tsv")?.into_iter().filter(|r| !r["result"].starts_with("replaced")).map(|r| (r["header"].clone(), r["name"].clone())).collect();
    let macro_aliases = tsv(root, "spec/abi/macro-aliases.tsv")?.into_iter().map(|r| ((r["header"].clone(), r["name"].clone()), r["alias"].clone())).collect();
    let header_values = tsv(root, MACRO_VALUES)?.into_iter().map(|r| ((r["header"].clone(), r["name"].clone()), (r["type"].clone(), r["value"].clone()))).collect();
    let macro_groups = tsv(root, MACRO_GROUPS)?.into_iter().map(|r| (r["key"].clone(), r["members"].split(',').map(String::from).collect())).collect();
    let spellings = tsv(root, MACRO_SPELLINGS)?.into_iter().map(|r| (r["name"].clone(), r["spelling"].clone())).collect();
    let casts = tsv(root, MACRO_CASTS)?.into_iter().map(|r| r["name"].clone()).collect();
    let mut nested_tags = BTreeMap::new();
    for r in tsv(root, NESTED_TAGS)? {
        if !layouts.contains_key(&r["outer"]) || !layouts.contains_key(&r["tag"]) {
            return Err(format!("{NESTED_TAGS}: {} in {}: both need layouts.tsv rows", r["tag"], r["outer"]));
        }
        nested_tags.insert(r["tag"].clone(), r["outer"].clone());
    }
    let mut macro_order: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    for r in tsv(root, MACRO_ORDER)? {
        let rank = r["order"].parse().map_err(|e| format!("{MACRO_ORDER}: {} {}: order {:?}: {e}", r["header"], r["name"], r["order"]))?;
        macro_order.entry(r["header"].clone()).or_default().insert(r["name"].clone(), rank);
    }
    let providers = load_providers(root, &vis, &protos, &typedefs, &exported)?;
    let vis_index = VisIndex::new(&lv, &vis);
    Ok(Tables { lv, vis, macros, typedefs, protos, layouts, addr, calls, lfs, nothrow, attrs, nonzero_noreturn, simd, exported, reserved, linked_elsewhere, providers, inits, fnmembers, arrayparams, enums, enum_of, enum_macros, macro_aliases, header_values, spellings, casts, macro_groups, nested_tags, macro_order, guarded, kernel_spelled, vis_index })
}

/// The scalar functions of the `libmvec.so.1` rows of versions.tsv (D-X.170). GCC's `simd ("notinbranch")` attribute
/// makes a vectorizing caller pick the unmasked variant of each of the four x86-64 ISA classes (`b`, `c`, `d`, `e`),
/// with the lane count of the element type, so a function is declared simd only when the table has exactly those
/// four variants, one parameter shape and one element type; anything else is an error, never a call to a missing symbol.
fn simd_scalars(versions: &Rows) -> Result<BTreeSet<String>, String> {
    let mut by: BTreeMap<String, Vec<crate::libmvec::Variant>> = BTreeMap::new();
    let mut bad = Vec::new();
    for r in versions.iter().filter(|r| r["library"] == crate::libmvec::SONAME && r["binding"] == "default") {
        match crate::libmvec::parse(&r["symbol"]) {
            Some(v) => by.entry(v.scalar.clone()).or_default().push(v),
            None => bad.push(format!("{}: not an unmasked vector variant", r["symbol"])),
        }
    }
    for (f, vs) in &by {
        let isas: Vec<char> = vs.iter().map(|v| v.isa).collect();
        let elems: BTreeSet<Result<&str, String>> = vs.iter().map(crate::libmvec::element).collect();
        let shapes: BTreeSet<&str> = vs.iter().map(|v| v.params.as_str()).collect();
        let mut sorted = isas.clone();
        sorted.sort_unstable();
        if sorted != ['b', 'c', 'd', 'e'] || elems.len() != 1 || elems.iter().any(Result::is_err) || shapes.len() != 1 {
            bad.push(format!("{f}: variants {isas:?}, element types {elems:?}, shapes {shapes:?}: want one each of b, c, d, e of one element type and shape"));
        }
    }
    if bad.is_empty() {
        Ok(by.into_keys().collect())
    } else {
        Err(format!("spec/abi/versions.tsv {}: {}", crate::libmvec::SONAME, bad.join("; ")))
    }
}

/// `headers/providers.tsv`, checked: a known provider, a function some table declares, and no default-version export
/// (a row for a function libc now provides is stale: the export check would no longer see that function).
/// `generic` (a type-generic macro's function form: an overload set with no single prototype) instead needs a header
/// that shows the name as a function in some configurations and as a macro in others, and no prototype row.
fn load_providers(root: &Path, vis: &Rows, protos: &BTreeMap<String, String>, typedefs: &BTreeMap<(String, String), BTreeMap<String, String>>, exported: &BTreeSet<String>) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let mut bad = Vec::new();
    for r in tsv(root, PROVIDERS)? {
        let (n, p) = (r["name"].clone(), r["provider"].clone());
        let declared = protos.contains_key(&n) || typedefs.contains_key(&("function".to_string(), n.clone()));
        let shown = |h: &str, k: &str| vis.iter().any(|v| v["header"] == h && v["name"] == n && v["kind"] == k);
        if !matches!(p.as_str(), "program" | "debugger" | "none" | "generic") {
            bad.push(format!("{n}: provider `{p}` is not program, debugger, none or generic"));
        } else if p == "generic" {
            if declared {
                bad.push(format!("{n}: generic, but a prototypes.tsv or typedefs.tsv function row declares it"));
            } else if !vis.iter().any(|v| v["name"] == n && v["kind"] == "function" && shown(&v["header"], "macro")) {
                bad.push(format!("{n}: generic, but no header shows it as both a function and a macro"));
            } else if out.insert(n.clone(), p).is_some() {
                bad.push(format!("{n}: two rows"));
            }
        } else if !declared {
            bad.push(format!("{n}: no prototypes.tsv or typedefs.tsv function row"));
        } else if exported.contains(&n) {
            bad.push(format!("{n}: exported at a default version (versions.tsv), so libc provides it"));
        } else if out.insert(n.clone(), p).is_some() {
            bad.push(format!("{n}: two rows"));
        }
    }
    if bad.is_empty() {
        Ok(out)
    } else {
        Err(format!("{PROVIDERS}: {}", bad.join("; ")))
    }
}

/// The attribute list of one `diagattrs.tsv` row (plan/headers.md slice 19), in a fixed order.
fn attr_text(r: &BTreeMap<String, String>) -> Option<String> {
    let mut a: Vec<String> = Vec::new();
    let f = &r["format"];
    if !f.is_empty() {
        let p: Vec<&str> = f.split(':').collect();
        a.push(format!("__format__ (__{}__, {}, {})", p[0], p[1], p[2]));
    }
    // One format_arg per parameter (ngettext: the singular and the plural); a table without the column has none.
    for j in r.get("format_arg").map(String::as_str).unwrap_or("").split(',').filter(|j| !j.is_empty()) {
        a.push(format!("__format_arg__ ({j})"));
    }
    if !r["nonnull"].is_empty() {
        a.push(format!("__nonnull__ ({})", r["nonnull"].replace(',', ", ")));
    }
    if !r["sentinel"].is_empty() {
        a.push(format!("__sentinel__ ({})", r["sentinel"]));
    }
    if !r["malloc"].is_empty() {
        a.push("__malloc__".into());
    }
    if !r["alloc_size"].is_empty() {
        a.push(format!("__alloc_size__ ({})", r["alloc_size"].replace(',', ", ")));
    }
    if !r["pure"].is_empty() {
        a.push(if r["pure"] == "const" { "__const__" } else { "__pure__" }.into());
    }
    // `nonzero:K` (the call returns unless parameter K is a nonzero constant, error(3)): no attribute on the declaration;
    // functions.rs adds the wrapper that applies noreturn only to such a call.
    if r["noreturn"] == "1" {
        a.push("__noreturn__".into());
    }
    if !r["deprecated"].is_empty() {
        a.push("__deprecated__".into());
    }
    if r["wur"] == "1" {
        a.push("__warn_unused_result__".into());
    }
    let fw = fortify_wur(r);
    match (a.is_empty(), fw.is_empty()) {
        (true, true) => None,
        (true, false) => Some(fw.into()),
        (false, _) => Some(format!(" __attribute__ (({})){fw}", a.join(", "))),
    }
}

/// wur `fortify` (attr_probe: the reference checks the result only under _FORTIFY_SOURCE): ` __NIJI_FWUR`, which
/// features.h defines as warn_unused_result when __NIJI_FORTIFY > 0 and as nothing otherwise.
pub(crate) fn fortify_wur(r: &BTreeMap<String, String>) -> &'static str {
    if r["wur"] == "fortify" { " __NIJI_FWUR" } else { "" }
}

/// Whether headers-gen leaves `name` out (C 7.1.3 reserved identifiers; owner rulings R-H2, R-H3):
/// `__x` and the include-guard shape `_X..._H` unless `headers/reserved.tsv` says emit; other `_X`
/// names (feature-test macros, `_POSIX_*` limits) unless it says omit.
/// The include-guard names a program may test for `header`, the conventional shapes generated from its path
/// (`sys/types.h`: `_SYS_TYPES_H`, `__SYS_TYPES_H`, ...). spec/tools/header_probe.py `guard_candidates` spells the
/// same list; which of them the header defines is visibility.tsv's (HEADERS-STAGE2-GAPS-C).
pub(crate) fn guard_candidates(header: &str) -> Vec<String> {
    let stem = header.strip_suffix(".h").unwrap_or(header);
    let p: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    vec![format!("_{p}_H"), format!("__{p}_H"), format!("_{p}_H_"), format!("__{p}_H__"), format!("{p}_H"), format!("_{p}_H_INCLUDED"), format!("_{p}_INCLUDED")]
}

/// Every `headers/reserved.tsv` policy is `emit`, `emit-once` or `omit`: any other text (a missing tab runs the
/// reason into the policy) would make [`omitted`] leave the name out without a word.
fn check_reserved(reserved: &BTreeMap<String, String>) -> Result<(), String> {
    match reserved.iter().find(|(_, p)| !matches!(p.as_str(), "emit" | "emit-once" | "omit")) {
        Some((n, p)) => Err(format!("{RESERVED}: {n}: policy {p:?} is not emit, emit-once or omit")),
        None => Ok(()),
    }
}

/// The `headers/reserved.tsv` omit rows whose reason names no decision of `ids` (`D-<section>.<n>`, a row of
/// plan/07-decisions/ or a decision record): leaving a declaration out of a header is a decision (D-X.204).
fn omit_rows_without_decision(rows: &[BTreeMap<String, String>], ids: &BTreeSet<String>) -> Vec<String> {
    rows.iter()
        .filter(|r| r.get("policy").map(String::as_str) == Some("omit"))
        .filter(|r| {
            let reason = r.get("reason").map(String::as_str).unwrap_or("");
            !reason.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.')).map(|w| w.trim_end_matches('.')).any(|w| ids.contains(w))
        })
        .map(|r| format!("{RESERVED}: omit row {} names no decision (D-<section>.<n>) in its reason", r["name"]))
        .collect()
}

/// `cargo xtask static` reserved-decisions: every reserved.tsv omit row names its decision.
pub(crate) fn reserved_decisions(root: &Path) -> Result<(), String> {
    let bad = omit_rows_without_decision(&tsv(root, RESERVED)?, &crate::layout::decision_ids(root)?);
    if bad.is_empty() { Ok(()) } else { Err(bad.join("\n")) }
}

pub(crate) fn omitted(reserved: &BTreeMap<String, String>, name: &str) -> bool {
    match reserved.get(name).map(String::as_str) {
        Some("emit" | "emit-once") => false,
        Some(_) => true,
        None => name.starts_with("__") || (name.starts_with('_') && (name.ends_with("_H") || name.ends_with("_H_"))),
    }
}

struct Gen<'a> {
    /// The repository root (a slice marker reads its own table from there).
    root: &'a Path,
    t: &'a Tables,
    header: String,
    out: Vec<String>,
    errors: Vec<String>,
    emitted: BTreeSet<String>,
    /// (name, kind) rows of the templates this one includes, with the configurations in which those headers
    /// supply them (the union over the including chain): a name is covered only where they do (SL-HEADERS-S09).
    covered: BTreeMap<(String, String), u64>,
    /// Names whose macro row the template defines itself (`@@owns-macro`); their function rows are still emitted.
    owned_macros: BTreeSet<String>,
    /// `@@hidden-member`: member name to the names of its scalar members where its structure tag is not visible.
    hidden_members: BTreeMap<String, Vec<String>>,
    /// The `__x` targets of the template's `#define x __x` renames (`rename_targets`): their declarators are
    /// parenthesized, so a program's earlier function-like macro of that name leaves the declaration alone.
    renamed: BTreeSet<String>,
    /// The macros `@@emit` wrote: (name, first line, line after it, the `#if` condition open there, whether that `#if`
    /// line is the item's own), indices into `out` (HEADERS-STAGE2-GAPS-S).
    marks: Vec<(String, usize, usize, String, bool)>,
    /// `@@place NAME` ... `@@end` blocks of the template: (NAME, first line, line after the block) in `out`.
    blocks: Vec<(String, usize, usize)>,
}

/// The targets `__x` of the object-like renames `#define x __x` in a template's text (resolv.h's b64_ntop and
/// res_ninit family). The reference declares the `__x` name whatever function-like `__x` macro a program defined
/// before the include (openssh's openbsd-compat/base64.h defines `__b64_ntop(a,b,c,d)`; black-box probe,
/// HEADERS-STAGE2-GAPS-G); a plain `__x (` declarator would be expanded by such a macro.
fn rename_targets(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.trim_start().strip_prefix('#')?.split_whitespace().collect();
            (w.len() == 3 && w[0] == "define" && w[2].strip_prefix("__") == Some(w[1])).then(|| w[2].to_string())
        })
        .collect()
}

impl Gen<'_> {
    /// `#define` lines of the reference's include guards of this header (HEADERS-STAGE2-GAPS-C): each
    /// `guard_candidates` name visibility.tsv shows in this header as a macro, with its macros.tsv value (a guard
    /// without a row there expands to nothing). Programs test them to learn that a header was included (gmp's
    /// <gmp.h> declares its `FILE *` functions only after a stdio guard).
    fn guards(&mut self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for n in guard_candidates(&self.header) {
            if self.t.vis_row(&self.header, &n, "macro").is_some() {
                let v = if self.t.macros.contains_key(&n) { format!(" {}", self.value(&n)) } else { String::new() };
                // complex.h and tgmath.h: not in C++11 and later, where the C++ library's header of that name stands in.
                // A condition tests the `__NIJI_*` levels, which <features.h> defines: the guard sits before the
                // template's own includes, so it includes <features.h> first (both headers include it anyway).
                let c = self.cond(&n, Some("macro"));
                // The reference's form (macro-forms.tsv `kept`): a program's earlier definition of the guard stays in
                // force (HEADERS-STAGE2-GAPS-F); a guard without a row there is defined outright, as before.
                let kept = !self.t.redefined(&self.header, &n);
                let def = match (c == "1", kept) {
                    (true, false) => format!("#define {n}{v}"),
                    (true, true) => format!("#ifndef {n}\n# define {n}{v}\n#endif"),
                    (false, false) => format!("#include <features.h>\n#if {c}\n# define {n}{v}\n#endif"),
                    (false, true) => format!("#include <features.h>\n#if ({c}) && !defined {n}\n# define {n}{v}\n#endif"),
                };
                out.push((n.clone(), def));
            }
        }
        out
    }

    fn guard(&mut self, key: &str, body: Vec<String>) {
        self.out.push(format!("# ifndef __NIJI_D_{key}"));
        self.out.push(format!("#  define __NIJI_D_{key} 1"));
        self.out.extend(body);
        self.out.push("# endif".into());
    }

    fn emit(&mut self, owned: &BTreeSet<String>) {
        let mut items: Vec<(usize, String, String, String)> = Vec::new();
        let rows: Vec<(String, String)> = self.t.header_rows(&self.header).map(|r| (r["name"].clone(), r["kind"].clone())).collect();
        for (name, kind) in rows {
            // A type-generic macro's function form (provider `generic`) has no prototype to declare: the C++
            // library or the header's template defines its overloads.
            let generic = kind == "function" && self.t.providers.get(&name).is_some_and(|p| p == "generic");
            if kind == "include-error" || generic || owned.contains(&name) || owned.contains(&format!("{kind}:{name}")) || (kind == "macro" && self.owned_macros.contains(&name)) || omitted(&self.t.reserved, &name) || self.is_covered(&name, &kind) || (kind == "enumerator" && self.emitted.contains(&format!("enumerator {name}"))) {
                continue;
            }
            // An enumerator of an enumeration declared in a structure's member (enumerators.tsv `member struct
            // TAG.MEMBER`): that structure's definition declares it (aggregates.rs), never a declaration of its own.
            if kind == "enumerator" && self.t.enum_of.get(&name).is_some_and(|t| t.starts_with("member ")) {
                continue;
            }
            // An enumerator of a declared enumeration: that enumeration, once (its tag row, when this header has one
            // that is emitted: a reserved tag such as `__ns_rcode` is omitted as a row of its own, and its public
            // enumerators then declare it; HEADERS-ENUM-FOLLOWUPS).
            if let Some(tag) = (kind == "enumerator").then(|| self.declared_enum(&name)).flatten() {
                let tag_row = self.t.vis_row(&self.header, &tag, "enum").is_some() && !omitted(&self.t.reserved, &tag);
                if !tag_row && self.emitted.insert(format!("enum {tag}")) {
                    let c = self.cond(&name, Some(&kind));
                    items.push((2, c, tag, "enum".into()));
                }
                continue;
            }
            // An enumerator of an unnamed enumeration a typedef names (enumerators.tsv `typedef NAME`): that typedef,
            // once (its typedef row, when this header has one).
            if let Some(td) = (kind == "enumerator").then(|| self.typedef_enum(&name)).flatten() {
                let td_row = self.t.vis_row(&self.header, &td, "typedef").is_some();
                if !td_row && self.emitted.insert(format!("typedef {td}")) {
                    let c = self.cond(&name, Some(&kind));
                    items.push((3, c, td, "typedef".into()));
                }
                continue;
            }
            // An enumerator of an enumeration without a name (enumerators.tsv `anon FIRST`): that enumeration, once,
            // under the condition of any member this header shows.
            if let Some(tag) = (kind == "enumerator").then(|| self.anon_enum(&name)).flatten() {
                if self.emitted.insert(tag.clone()) {
                    let c = self.anon_cond(&tag);
                    items.push((6, c, tag, "anon".into()));
                }
                continue;
            }
            let rank = ["struct", "union", "enum", "typedef", "object", "function", "enumerator", "macro"].iter().position(|k| *k == kind).unwrap_or(9);
            if rank == 9 {
                self.errors.push(format!("{}: {name}: kind {kind} is not generated yet", self.header));
                continue;
            }
            if !self.emitted.insert(format!("{kind} {name}")) {
                self.errors.push(format!("{}: {kind} {name} emitted twice", self.header));
                continue;
            }
            let c = self.cond(&name, Some(&kind));
            items.push((rank, c, name, kind));
        }
        items.sort();
        // Macros in the reference's order of definition (macro-order.tsv; a name without a rank after the ranked
        // ones, in the sorted order): `cc -E -dD` shows it, and a build may read it as data (HEADERS-STAGE2-GAPS-S).
        let empty = BTreeMap::new();
        let ranks = self.t.macro_order.get(&self.header).unwrap_or(&empty);
        items.sort_by_key(|it| (it.0, if it.3 == "macro" { ranks.get(&it.2).copied().unwrap_or(u32::MAX) } else { 0 }));
        let items = self.definitions_first(items);
        // A macro-groups.tsv member other than the key goes out with its key, where this header defines the key.
        let keys: BTreeSet<String> = items.iter().filter(|it| it.3 == "macro" && self.t.macro_groups.contains_key(&it.2)).map(|it| it.2.clone()).collect();
        let grouped: BTreeSet<String> = keys.iter().flat_map(|k| self.t.macro_groups[k].iter().filter(move |m| *m != k).cloned()).collect();
        let mut open: Option<String> = None;
        for (_, c, name, kind) in items {
            if kind == "macro" && grouped.contains(&name) {
                continue;
            }
            let fresh = open.as_ref() != Some(&c);
            if fresh {
                if open.is_some() {
                    self.out.push("#endif".into());
                }
                self.out.push(format!("#if {c}"));
                open = Some(c.clone());
            }
            let start = self.out.len();
            self.item(&name, &kind);
            if kind == "macro" {
                self.marks.push((name, start, self.out.len(), c, fresh));
            }
        }
        if open.is_some() {
            self.out.push("#endif".into());
        }
    }

    /// `items` (sorted) with each macro after the macros of this list its definition names (HEADERS-STAGE2-GAPS-N):
    /// `AF_INET` after `PF_INET`, `ENOTSUP` after `EOPNOTSUPP`. A tool that reads definitions in order (gcc's
    /// `-fdump-go-spec`, which libgo's `mksysinfo.sh` greps) keeps a macro only when every name in its body is
    /// already a macro, as the reference's headers have it. Otherwise the sorted order stands; a cycle keeps it too.
    fn definitions_first(&mut self, items: Vec<(usize, String, String, String)>) -> Vec<(usize, String, String, String)> {
        let at: BTreeMap<String, usize> = items.iter().enumerate().filter(|(_, it)| it.3 == "macro").map(|(i, it)| (it.2.clone(), i)).collect();
        let mut deps: Vec<Vec<usize>> = Vec::with_capacity(items.len());
        for it in &items {
            if it.3 != "macro" {
                deps.push(Vec::new());
                continue;
            }
            // A dry run of the definition: its text is read for names and dropped, and so are any errors (the real
            // emission reports them).
            let (out_len, err_len) = (self.out.len(), self.errors.len());
            self.macro_def(&it.2);
            let text = self.out.split_off(out_len);
            self.errors.truncate(err_len);
            let mut d = Vec::new();
            for line in text.iter().filter_map(|l| l.trim_start_matches(['#', ' ']).strip_prefix("define ")) {
                let body = line.split_once(' ').map_or("", |(_, b)| b);
                d.extend(identifiers(body).filter(|n| *n != it.2).filter_map(|n| at.get(n).copied()));
            }
            deps.push(d);
        }
        // The naming macro waits for the names, which keep their places: each item goes out as soon as every macro it
        // names has, the earliest of the ready ones first (HEADERS-STAGE2-GAPS-S). Moving the named macro up instead
        // would misplace it in the configurations that hide the naming one (fcntl.h's AT_REMOVEDIR, which
        // AT_HANDLE_FID names only under _GNU_SOURCE). A named macro without a place in the reference's order
        // (macro-order.tsv: a kernel header's ETH_ALEN, which net/ethernet.h's ETHER_ADDR_LEN names) moves up to just
        // before its first user instead, so the user keeps its place. In a cycle, the earliest item left goes out.
        let n = items.len();
        let unranked: Vec<bool> = {
            let r = self.t.macro_order.get(&self.header);
            items.iter().map(|it| it.3 == "macro" && !r.is_some_and(|r| r.contains_key(&it.2))).collect()
        };
        let mut waiting = vec![0usize; n];
        let mut users: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, d) in deps.iter_mut().enumerate() {
            d.sort_unstable();
            d.dedup();
            d.retain(|&x| x != i);
            waiting[i] = d.len();
            for &x in d.iter() {
                users[x].push(i);
            }
        }
        // (place, 0 for a moved-up macro, 1 otherwise): a moved-up macro takes its first user's place, just before it.
        let mut key: Vec<(usize, u8)> = (0..n).map(|i| (i, 1)).collect();
        for _ in 0..n {
            let mut changed = false;
            for i in 0..n {
                for &x in &deps[i] {
                    let k = (key[i].0, 0);
                    if unranked[x] && k < key[x] {
                        key[x] = k;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let mut ready: std::collections::BinaryHeap<std::cmp::Reverse<((usize, u8), usize)>> = (0..n).filter(|&i| waiting[i] == 0).map(|i| std::cmp::Reverse((key[i], i))).collect();
        let mut done = vec![false; n];
        let mut order = Vec::with_capacity(n);
        while order.len() < n {
            let i = match ready.pop() {
                Some(std::cmp::Reverse((_, i))) => i,
                None => (0..n).filter(|&i| !done[i]).min_by_key(|&i| key[i]).unwrap_or(0),
            };
            if done[i] {
                continue;
            }
            done[i] = true;
            order.push(i);
            for &u in &users[i] {
                waiting[u] = waiting[u].saturating_sub(1);
                if waiting[u] == 0 && !done[u] {
                    ready.push(std::cmp::Reverse((key[u], u)));
                }
            }
        }
        let mut slots: Vec<Option<(usize, String, String, String)>> = items.into_iter().map(Some).collect();
        order.into_iter().filter_map(|i| slots[i].take()).collect()
    }

    /// How many conditionals (`#if`, `#ifdef`, `#ifndef`) are open at the end of the output so far, the include
    /// guard's included.
    fn cond_depth(&self) -> i32 {
        self.out.iter().filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start)).map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif"))).sum()
    }

    /// Moves each `@@place NAME` block of the template among the macros `@@emit` wrote, to NAME's place in the
    /// reference's order (macro-order.tsv): before the first emitted macro ranked after it when that keeps it after
    /// every emitted macro its definitions name (HEADERS-STAGE2-GAPS-N's rule); otherwise after the last emitted
    /// macro ranked before it or named by it, before the first one when neither exists. `@@enum`'s macros are such
    /// blocks too. A block
    /// whose name has no rank, or a header without emitted macros, keeps its place. Inside an `#if` group of `@@emit`
    /// the block closes the group and opens it again after itself (HEADERS-STAGE2-GAPS-S).
    fn place_blocks(&mut self) {
        let blocks = std::mem::take(&mut self.blocks);
        let empty = BTreeMap::new();
        let ranks = self.t.macro_order.get(&self.header).unwrap_or(&empty);
        // (insertion index, rank, lines) for each moved block, and the lines it leaves.
        let mut moves: Vec<(usize, u32, Vec<String>)> = Vec::new();
        let mut gone = BTreeSet::new();
        for (name, from, to) in blocks {
            let body: Vec<String> = self.out[from..to].to_vec();
            // A block moves as a whole: its conditionals open and close inside it.
            let mut depth = 0i32;
            for d in body.iter().filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start)) {
                depth += i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif"));
                if depth < 0 {
                    break;
                }
            }
            if depth != 0 {
                self.errors.push(format!("headers/{}.in: @@place {name}: the block's #if and #endif lines do not pair", self.header));
                continue;
            }
            let (Some(&r), Some(first)) = (ranks.get(&name), self.marks.first()) else { continue };
            let mut named = BTreeSet::new();
            for l in body.iter().filter_map(|l| l.trim_start_matches(['#', ' ']).strip_prefix("define ")) {
                named.extend(identifiers(l.split_once(' ').map_or("", |(_, b)| b)).map(String::from));
            }
            // Before the first emitted macro ranked after NAME, unless a macro the block names comes later: a macro
            // ranked before NAME may sit later, after a name it waits for (`definitions_first`).
            let after_named = self.marks.iter().filter(|m| named.contains(&m.0)).max_by_key(|m| m.2);
            let before = self.marks.iter().filter(|m| ranks.get(&m.0).is_some_and(|&mr| mr > r)).min_by_key(|m| m.1).filter(|b| after_named.is_none_or(|a| a.2 <= b.1));
            if let Some(b) = before {
                let lines = if b.4 { (b.1 - 1, body) } else { (b.1, [vec!["#endif".to_string()], body, vec![format!("#if {}", b.3)]].concat()) };
                gone.extend(from..to);
                moves.push((lines.0, r, lines.1));
                continue;
            }
            let after = self.marks.iter().filter(|m| ranks.get(&m.0).is_some_and(|&mr| mr < r) || named.contains(&m.0)).max_by_key(|m| m.2);
            let lines = match after {
                // At the end of a group (its `#endif` next): after that `#endif`, outside the group.
                Some(m) if self.out.get(m.2).is_some_and(|l| l == "#endif") => (m.2 + 1, body),
                Some(m) => (m.2, [vec!["#endif".to_string()], body, vec![format!("#if {}", m.3)]].concat()),
                None if first.4 => (first.1 - 1, body),
                None => (first.1, [vec!["#endif".to_string()], body, vec![format!("#if {}", first.3)]].concat()),
            };
            gone.extend(from..to);
            moves.push((lines.0, r, lines.1));
        }
        if moves.is_empty() {
            return;
        }
        moves.sort_by_key(|m| (m.0, m.1));
        let old = std::mem::take(&mut self.out);
        let mut mv = moves.into_iter().peekable();
        for (i, l) in old.into_iter().enumerate() {
            while let Some(m) = mv.next_if(|m| m.0 == i) {
                self.out.extend(m.2);
            }
            if !gone.contains(&i) {
                self.out.push(l);
            }
        }
        for m in mv {
            self.out.extend(m.2);
        }
    }

    /// A macro-groups.tsv group, `key` first ([`Tables::macro_groups`]): each member this header shows, in this
    /// header's text, outright, all under one `# ifndef KEY`. A member shown in other configurations than the key is
    /// an error (one `#if` block holds the group).
    fn macro_group(&mut self, key: &str) {
        let c = self.cond(key, Some("macro"));
        let mut body = vec![format!("# ifndef {key}")];
        for m in self.t.macro_groups[key].clone() {
            if self.t.vis_row(&self.header, &m, "macro").is_none() {
                continue;
            }
            if self.cond(&m, Some("macro")) != c {
                self.errors.push(format!("{}: {MACRO_GROUPS}: {m} is shown in other configurations than its key {key}", self.header));
            }
            let at = self.out.len();
            self.macro_def(&m);
            let mut def = self.out.split_off(at);
            // The member's own `#ifndef` form: the group's guard stands for it.
            if def.len() >= 3 && def[0] == format!("# ifndef {m}") && def.last().is_some_and(|l| l == "# endif") {
                def = def[1..def.len() - 1].iter().map(|l| l.replacen("# ", "#", 1)).collect();
            }
            body.extend(def.into_iter().map(|l| l.replacen('#', "# ", 1)));
        }
        body.push("# endif".into());
        self.out.extend(body);
    }

    /// The definition of macro `name` in this header's form ([`Gen::item`]).
    fn macro_def(&mut self, name: &str) {
        // A macro the reference spells as another name (macro-aliases.tsv: the one-step form, `MSG_TRYHARD` as
        // `MSG_DONTROUTE` though both are enumerators) names it. Else a macro that is an enumerator in the
        // reference names it (enum-macros.tsv), where this header declares it, else its value.
        // An alias the header shows in only some of the macro's configurations names it there only.
        // A macro-spellings.tsv row is the text everywhere (the kernel header's, token for token), in the header's form.
        if let Some(s) = self.t.spellings.get(name) {
            if self.t.redefined(&self.header, name) {
                self.out.push(format!("# define {name} {s}"));
            } else {
                self.out.extend([format!("# ifndef {name}"), format!("#  define {name} {s}"), "# endif".into()]);
            }
            return;
        }
        if let Some((a, Some(c))) = self.macro_alias(name) {
            let v = self.enum_macro(name).unwrap_or_else(|| self.value(name));
            if self.t.redefined(&self.header, name) {
                // As below: the reference's definition replaces a program's earlier one.
                self.out.extend([format!("# if {c}"), format!("#  define {name} {a}"), "# else".into(), format!("#  define {name} {v}"), "# endif".into()]);
            } else {
                self.out.extend([format!("# ifndef {name}"), format!("#  if {c}"), format!("#   define {name} {a}"), "#  else".into(), format!("#   define {name} {v}"), "#  endif".into(), "# endif".into()]);
            }
            return;
        }
        let v = match self.macro_alias(name).map(|(a, _)| a).or_else(|| self.enum_macro(name)) {
            Some(e) => e,
            // macro-casts.tsv (D-X.204): a cast of the literal to the macro's type, which `#if` rejects.
            None if self.t.casts.contains(name) => match self.macro_row(name).cloned() {
                Some((ty, _)) => format!("(({ty}) {})", self.value(name)),
                None => self.value(name),
            },
            None => self.value(name),
        };
        // The reference's form (macro-forms.tsv): a definition that replaces a program's earlier one is emitted
        // unconditionally, so the program's spelling (flex's `SIZE_MAX (~(size_t)0)`) is not the one in force.
        if self.t.redefined(&self.header, name) {
            self.out.push(format!("# define {name} {v}"));
        } else {
            self.out.extend([format!("# ifndef {name}"), format!("#  define {name} {v}"), "# endif".into()]);
        }
    }

    /// The declaration of one table name of a visibility.tsv kind: every placement (`@@emit`, the rows test of
    /// [`rows`]) goes through here to the emitter of its construct.
    fn item(&mut self, name: &str, kind: &str) {
        // An enumerator of an enumeration declared in a structure's member: that structure's definition declares it
        // (as in `emit`).
        if kind == "enumerator" && self.t.enum_of.get(name).is_some_and(|tag| tag.starts_with("member ")) {
            return;
        }
        match kind {
            "macro" if self.t.macro_groups.contains_key(name) => self.macro_group(name),
            "macro" => {
                let at = self.out.len();
                self.macro_def(name);
                // reserved.tsv `emit-once`: a name the reference defines in one internal header that each of its
                // headers reaches. Each libniji header that shows it carries the definition under one guard, so the
                // first one included defines it, in the form above, and no header defines it again
                // (spec/tools/header_checks/dup.py). A macro-spellings.tsv name likewise (HEADERS-STAGE2-GAPS-K).
                if self.t.reserved.get(name).is_some_and(|p| p == "emit-once") || self.t.spellings.contains_key(name) {
                    let body = self.out.split_off(at);
                    self.guard(&format!("m_{name}"), body);
                }
            }
            "enumerator" => {
                // The name is an enumerator and (its macro row) a macro of the same value, as the reference's
                // enumerations with a `#define` each: an anonymous enum constant, declared once per translation unit.
                // An enumerator of an enumeration the tables declare as a tag (typedefs.tsv `enum`; its members are
                // enumerators.tsv rows) is that enumeration's: the whole definition, once per translation unit.
                if let Some(tag) = self.declared_enum(name) {
                    self.tag(&tag, "enum");
                    return;
                }
                // An enumerator of an unnamed enumeration a typedef names: that typedef's whole definition, once.
                if let Some(td) = self.typedef_enum(name) {
                    self.typedef(&td);
                    return;
                }
                // An enumerator of an enumeration without a name: the whole enumeration, once. Emitted outside any
                // header that lists it (the rows test), with every member.
                if let Some(tag) = self.anon_enum(name) {
                    if self.t.vis_row(&self.header, name, "enumerator").is_none() {
                        self.anon_body(&tag, "1", true);
                    } else {
                        let c = self.anon_cond(&tag);
                        self.anon_body(&tag, &c, false);
                    }
                    return;
                }
                let v = self.value(name);
                // A macro of the same name (a kernel header that came first) already provides the value.
                self.guard(&format!("enum_{name}"), vec![format!("#  ifndef {name}"), format!("enum {{ {name} = {v} }};"), "#  endif".into()]);
            }
            "anon" => {
                let c = self.anon_cond(name);
                self.anon_body(name, &c, false);
            }
            "typedef" => self.typedef(name),
            "struct" | "union" | "enum" => self.tag(name, kind),
            "function" => self.function(name),
            _ => self.object(name),
        }
    }
}

/// The identifiers of C text `s` (outside string and character literals; a number's suffix such as `0x10UL` is not
/// one), in order.
fn identifiers(s: &str) -> impl Iterator<Item = &str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || (b[start].is_ascii_digit() && b[i] == b'.')) {
                i += 1;
            }
            if !b[start].is_ascii_digit() {
                out.push(&s[start..i]);
            }
        } else {
            i += 1;
        }
    }
    out.into_iter()
}

/// The code of one template line: comments (`in_comment` carries a `/* */` comment across lines) and the text of
/// string and character literals blanked, so a brace or a keyword in either is not read.
fn code_of(line: &str, in_comment: &mut bool) -> String {
    let b = line.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if *in_comment {
            if b[i..].starts_with(b"*/") {
                *in_comment = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if b[i..].starts_with(b"/*") {
            *in_comment = true;
            i += 2;
        } else if b[i..].starts_with(b"//") {
            break;
        } else if b[i] == b'"' || b[i] == b'\'' {
            let q = b[i];
            out.push(q as char);
            i += 1;
            let start = i;
            while i < b.len() && b[i] != q {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            // `extern "C"` and `extern "C++"` keep their string: it is what the rule reads.
            let s = &line[start..i.min(b.len())];
            if s == "C" || s == "C++" {
                out.push_str(s);
            }
            out.push(q as char);
            i += 1;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

/// The C++-only declarations of a template (HEADERS-STAGE2-GAPS-T): a line starting with `template` or `inline` (C++
/// in a libniji template; C code uses `static` or the `__extern_inline` forms) must be in an `extern "C++" { }`
/// block, and the template opens or closes no `extern "C"` block of its own (its C block is `__NIJI_BEGIN_C` ..
/// `__NIJI_END_C`). A program may include the header inside an `extern "C" { }` of its own (jemalloc's
/// src/jemalloc_cpp.cpp): ending the header's C block there leaves the program's open, and a C function has one
/// declaration per name, so overloads or a template fail; `extern "C++"` gives C++ linkage inside any block.
/// Preprocessor lines are not read; braces are counted per `#if` branch (an `#else` starts again from the depth at
/// its `#if`), so a `}` below the template's own depth is a C block the template did not open.
/// The first words of a template line that make it a C++ declaration ([`cxx_linkage_problems`]).
const CXX_ONLY: [&str; 2] = ["template", "inline"];

fn cxx_linkage_problems(h: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut in_comment, mut directive) = (false, false);
    let (mut depth, mut cxx) = (0i64, None::<i64>);
    let mut branches: Vec<i64> = Vec::new();
    let braces = |c: &str| c.matches('{').count() as i64 - c.matches('}').count() as i64;
    for (n, line) in text.lines().enumerate() {
        let n = n + 1;
        let code = code_of(line, &mut in_comment);
        let c = code.trim();
        if directive || c.starts_with('#') {
            directive = line.trim_end().ends_with('\\');
            let d = c.trim_start_matches('#').trim_start();
            if d.starts_with("if") {
                branches.push(depth);
            } else if d.starts_with("el") {
                depth = *branches.last().unwrap_or(&depth);
            } else if d.starts_with("endif") {
                branches.pop();
            }
            continue;
        }
        let words: Vec<&str> = c.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '"' || ch == '+')).filter(|w| !w.is_empty()).collect();
        if words.first() == Some(&"extern") && words.get(1) == Some(&"\"C++\"") && c.contains('{') {
            cxx = Some(cxx.unwrap_or(0) + braces(c));
            continue;
        }
        if let Some(d) = cxx {
            let d = d + braces(c);
            cxx = (d > 0).then_some(d);
            continue;
        }
        if words.first() == Some(&"extern") && words.get(1) == Some(&"\"C\"") && c.contains('{') {
            out.push(format!("headers/{h}: line {n}: opens an extern \"C\" block of its own; declare C++-only declarations in extern \"C++\" {{ }} instead"));
            continue;
        }
        if words.first().is_some_and(|w| CXX_ONLY.contains(w)) {
            out.push(format!("headers/{h}: line {n}: a C++ declaration (`{}`) outside an extern \"C++\" {{ }} block: it has C linkage inside a program's extern \"C\" block", words[0]));
        }
        depth += braces(c);
        if depth < 0 {
            out.push(format!("headers/{h}: line {n}: closes a block the template did not open (its extern \"C\"); declare C++-only declarations in extern \"C++\" {{ }} instead"));
            depth = 0;
        }
    }
    out
}

/// Every file below `base` (paths relative to it, sorted; symbolic links followed); none when `base` does
/// not exist.
fn files_below(base: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut stack = if base.is_dir() { vec![base.to_path_buf()] } else { Vec::new() };
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Some(rel) = p.strip_prefix(base).ok().and_then(|r| r.to_str()) {
                out.push(rel.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The marker line that takes a template's fragments (`headers/<path>.h.d/*.frag`).
const FRAGMENTS: &str = "@@fragments";

/// The text of template `h` (path without `.in`) with its `@@fragments` line replaced by its fragments, in file-name
/// order. Each fragment ends in a newline. A `.d` directory without the marker, a second marker, a marker without
/// a directory, or a file in it that is not `.frag`, is an error: a fragment is never dropped silently.
fn template_text(root: &Path, h: &str) -> Result<String, String> {
    let at = root.join(TEMPLATES).join(format!("{h}.in"));
    let text = fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))?;
    let dir = root.join(TEMPLATES).join(format!("{h}.d"));
    let markers = text.lines().filter(|l| l.trim_end() == FRAGMENTS).count();
    if markers == 0 {
        return if dir.exists() { Err(format!("headers/{h}.d: headers/{h}.in has no {FRAGMENTS} line")) } else { Ok(text) };
    }
    if markers > 1 {
        return Err(format!("headers/{h}.in: {markers} {FRAGMENTS} lines (at most one)"));
    }
    if !dir.is_dir() {
        return Err(format!("headers/{h}.in: {FRAGMENTS} but no directory headers/{h}.d"));
    }
    let mut frags = Vec::new();
    for e in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if !p.is_file() || !name.ends_with(".frag") {
            return Err(format!("headers/{h}.d/{name}: not a .frag file"));
        }
        frags.push((name, p));
    }
    frags.sort();
    let mut body = String::new();
    for (name, p) in &frags {
        let t = fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !t.ends_with('\n') {
            return Err(format!("headers/{h}.d/{name}: does not end in a newline"));
        }
        if t.lines().any(|l| l.trim_end() == FRAGMENTS) {
            return Err(format!("headers/{h}.d/{name}: a fragment holds no {FRAGMENTS} line"));
        }
        body.push_str(&t);
    }
    let mut out = String::with_capacity(text.len() + body.len());
    for l in text.split_inclusive('\n') {
        if l.trim_end() == FRAGMENTS {
            out.push_str(&body);
        } else {
            out.push_str(l);
        }
    }
    Ok(out)
}

/// `headers/<path>.h.d` directories whose template does not exist (a fragment of no header).
fn orphan_fragment_dirs(root: &Path, names: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut stack = vec![root.join(TEMPLATES)];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let rel = p.strip_prefix(root.join(TEMPLATES)).ok().and_then(|r| r.to_str()).unwrap_or("").to_string();
            match rel.strip_suffix(".d") {
                Some(h) if h.ends_with(".h") => {
                    if !names.iter().any(|n| n == h) {
                        out.push(format!("headers/{rel}: no template headers/{h}.in"));
                    }
                }
                _ => stack.push(p),
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Every template under `headers/` (path relative to it, without `.in`).
fn templates(root: &Path) -> Result<Vec<String>, String> {
    Ok(files_below(&root.join(TEMPLATES))?.into_iter().filter_map(|r| r.strip_suffix(".in").map(String::from)).collect())
}

/// The kernel UAPI directories `stage` copies from the build host (plan/headers.md 2.4, staging), with the
/// places a distribution puts each; the first that exists is used, a missing one is skipped.
const UAPI: &[(&str, &[&str])] = &[
    ("linux", &["/usr/include/linux"]),
    ("asm", &["/usr/include/x86_64-linux-gnu/asm", "/usr/include/asm"]),
    ("asm-generic", &["/usr/include/asm-generic"]),
    ("drm", &["/usr/include/drm"]),
    ("misc", &["/usr/include/misc"]),
    ("mtd", &["/usr/include/mtd"]),
    ("rdma", &["/usr/include/rdma"]),
    ("sound", &["/usr/include/sound"]),
    ("video", &["/usr/include/video"]),
    ("xen", &["/usr/include/xen"]),
];

/// Copy each `(source file, path)` to `dst/path`, built in a fresh sibling directory and renamed into place,
/// so a reader never sees a half-written tree. Two sources giving one path is an error.
fn stage_tree(dst: &Path, files: &[(std::path::PathBuf, String)]) -> Result<usize, String> {
    let parent = dst.parent().ok_or("stage: no parent")?;
    let tmp = parent.join(format!(".{}.{}", dst.file_name().and_then(|n| n.to_str()).unwrap_or("stage"), std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut seen = BTreeSet::new();
    for (src, rel) in files {
        if !seen.insert(rel.as_str()) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(format!("stage: {rel} comes from two trees (the second is {})", src.display()));
        }
        let to = tmp.join(rel);
        fs::create_dir_all(to.parent().ok_or("stage: no parent")?).map_err(|e| e.to_string())?;
        fs::copy(src, &to).map_err(|e| format!("stage: {}: {e}", src.display()))?;
    }
    if dst.exists() {
        fs::remove_dir_all(dst).map_err(|e| format!("stage: {}: {e}", dst.display()))?;
    }
    fs::rename(&tmp, dst).map_err(|e| format!("stage: {}: {e}", dst.display()))?;
    Ok(files.len())
}

/// `cargo xtask so`'s header step: `out/include` = libniji's libc headers (`libc-include/`) plus the native C
/// ABI's (`include/`), and `out/uapi` = the build host's kernel UAPI headers (the `UAPI` list). A program built
/// against libniji's headers uses `-nostdinc -isystem out/include -isystem <compiler include> -isystem out/uapi`.
/// Stages the committed `libc-include/` as it is: whether it matches the templates and the generator is
/// `headers-gen-check`'s question (CI and `cargo xtask precheck`), not every product build's (TOOLING-PAPERCUTS: the
/// check cost each build the whole generator, and a plant on a template or the generator failed in it before the
/// plant's own command ran).
pub fn stage(root: &Path, out: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    for dir in [OUT, "include"] {
        let base = root.join(dir);
        files.extend(files_below(&base)?.into_iter().map(|r| (base.join(&r), r)));
    }
    let n = stage_tree(&out.join("include"), &files)?;
    let mut uapi = Vec::new();
    let mut used = Vec::new();
    for (name, places) in UAPI {
        if let Some(src) = places.iter().map(Path::new).find(|p| p.is_dir()) {
            uapi.extend(files_below(src)?.into_iter().map(|r| (src.join(&r), format!("{name}/{r}"))));
            used.push(*name);
        }
    }
    let u = stage_tree(&out.join("uapi"), &uapi)?;
    println!("so: headers staged: {n} in {}/include, {u} kernel UAPI headers ({}) in {}/uapi", out.display(), used.join(" "), out.display());
    Ok(())
}

/// (path under `libc-include/`, text) per header, and the problems found.
type Generated = (Vec<(String, String)>, Vec<String>);

/// The `#include <x>` lines of a template whose `x` is `known` and that are not conditional: an include right after
/// `@@when` or an `#if` line is conditional, so its names stay emitted in this header under this header's own conditions.
fn unconditional_includes(text: &str, known: impl Fn(&str) -> bool) -> Vec<String> {
    let mut prev = "";
    let mut out = Vec::new();
    for l in text.lines() {
        let inc = l.trim_start().strip_prefix('#').map(str::trim_start).and_then(|l| l.strip_prefix("include")).and_then(|l| l.trim().strip_prefix('<')).and_then(|l| l.strip_suffix('>'));
        if let Some(x) = inc.filter(|x| known(x) && !prev.starts_with("@@when") && !prev.trim_start().starts_with("#if")) {
            out.push(x.to_string());
        }
        prev = l;
    }
    out
}

pub(crate) fn generate(root: &Path) -> Result<Generated, String> {
    let t = load(root)?;
    let mut inline = Vec::new();
    for (_, s) in slices::ALL {
        for i in s.inline {
            inline.push((i.token, (i.value)(root)?));
        }
    }
    let mut out = Vec::new();
    let names = templates(root)?;
    let mut errors = registry_problems();
    errors.extend(layout_order_problems(&t.layouts));
    errors.extend(slice_table_problems(root, &names)?);
    let mut texts = BTreeMap::new();
    for h in &names {
        texts.insert(h.clone(), template_text(root, h)?);
    }
    for (h, text) in &texts {
        errors.extend(cxx_linkage_problems(h, text));
    }
    errors.extend(orphan_fragment_dirs(root, &names)?);
    // `#include <x>` of another template, at any depth: x's names are not emitted again.
    // An include right after `@@when` or an `#if` line is conditional (its names stay emitted here, under this header's own conditions).
    let includes = |text: &str| unconditional_includes(text, |x| texts.contains_key(x));
    for h in names {
        let text = texts[&h].clone();
        let mut seen = BTreeSet::new();
        let mut stack = includes(&text);
        while let Some(x) = stack.pop() {
            if x != h && seen.insert(x.clone()) {
                stack.extend(includes(&texts[&x]));
            }
        }
        // A name is covered by the included headers only in the configurations where one of them shows it (and
        // `is_covered` asks only for the ones that matter for this header's own row): when this header shows it in
        // more (utmp.h has `fd_set` in strict ISO modes, <sys/types.h> only in the BSD set), the header declares
        // it itself.
        let mut covered: BTreeMap<(String, String), u64> = BTreeMap::new();
        for r in seen.iter().flat_map(|x| t.header_rows(x)) {
            *covered.entry((r["name"].clone(), r["kind"].clone())).or_insert(0) |= mask_of(&t.lv, &r["configs"]).unwrap_or(u64::MAX);
        }
        let mut owned = BTreeSet::new();
        let mut owned_macros = BTreeSet::new();
        let mut hidden_members = BTreeMap::new();
        for l in text.lines() {
            if let Some((m, names)) = l.strip_prefix("@@hidden-member ").and_then(|r| r.split_whitespace().collect::<Vec<_>>().split_first().map(|(m, n)| (m.to_string(), n.iter().map(|x| x.to_string()).collect::<Vec<_>>()))) {
                hidden_members.insert(m, names);
            }
            if let Some(rest) = l.strip_prefix("@@owns-macro ") {
                owned_macros.extend(rest.split_whitespace().map(String::from));
            }
            if let Some(rest) = l.strip_prefix("@@if ").or_else(|| l.strip_prefix("@@owns ")) {
                owned.extend(rest.split_whitespace().map(String::from));
            }
            if let Some(n) = l.trim_start().strip_prefix('#').map(str::trim_start).and_then(|l| l.strip_prefix("define ")).and_then(|l| l.split(|c: char| !(c.is_alphanumeric() || c == '_')).next()) {
                // A macro that names its own enumerator (enum-macros.tsv: `#define XATTR_CREATE XATTR_CREATE`) spells
                // no value.
                let names_itself = t.enum_macros.get(n).is_some_and(|(e, _)| e == n) && l.split_whitespace().last() == Some(n) && l.split_whitespace().filter(|w| *w == n).count() == 2;
                if t.macros.contains_key(n) && !l.contains("@@") && !names_itself {
                    errors.push(format!("headers/{h}.in defines {n}, which macros.tsv owns: use @@value({n})"));
                }
            }
        }
        let renamed = rename_targets(&text);
        let mut g = Gen { root, t: &t, header: h.clone(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered, owned_macros, hidden_members, renamed, marks: Vec::new(), blocks: Vec::new() };
        let guards = g.guards();
        owned.extend(guards.iter().map(|(n, _)| n.clone()));
        let mut guard_at = None;
        let mut place: Option<(String, usize)> = None;
        for l in text.lines() {
            let mut words = l.split_whitespace();
            if let Some(m) = words.next().and_then(slice_marker) {
                (m.run)(&mut g, &words.collect::<Vec<_>>());
                continue;
            }
            match l.split_whitespace().next() {
                Some("@@generated") => g.out.push(BANNER.into()),
                Some("@@emit") => g.emit(&owned),
                Some("@@owns") | Some("@@owns-macro") | Some("@@hidden-member") => {}
                // `@@place NAME` ... `@@end`: the lines between are NAME's definition, which [`Gen::place_blocks`] moves to
                // NAME's place in the reference's order among the macros `@@emit` writes (HEADERS-STAGE2-GAPS-S).
                Some("@@place") => match (&place, l.split_whitespace().nth(1)) {
                    (None, Some(n)) => place = Some((n.to_string(), g.out.len())),
                    _ => g.errors.push(format!("headers/{h}.in: {l}: a @@place needs one name and no open @@place")),
                },
                Some("@@end") => match place.take() {
                    Some((n, from)) => g.blocks.push((n, from, g.out.len())),
                    None => g.errors.push(format!("headers/{h}.in: @@end without @@place")),
                },
                Some("@@null") => {
                    // `@@null NAME`: the definition of a `null` macros.tsv row, spelled per language.
                    let n = l.split_whitespace().nth(1).unwrap_or("");
                    match g.t.macros.get(n) {
                        Some((ty, v)) if ty == "null" => match values::null_lines(n, v) {
                            Ok(lines) => g.out.extend(lines),
                            Err(e) => g.errors.push(format!("{}: {n}: {e}", g.header)),
                        },
                        _ => g.errors.push(format!("headers/{h}.in: @@null {n}: no macros.tsv row of type null")),
                    }
                }
                Some("@@enum") => g.enumeration(&l.split_whitespace().skip(1).collect::<Vec<_>>()),
                Some("@@if") | Some("@@when") => {
                    let n = l.split_whitespace().nth(1).unwrap_or("");
                    // An optional third word names the row's kind (`@@when fwrite_unlocked function`): the condition of
                    // that row, not of the first row of the name (a macro row only the -O2 probes show).
                    let c = g.cond(n, l.split_whitespace().nth(2));
                    g.out.push(format!("#if {c}"));
                }
                _ => {
                    let mut line = inline.iter().fold(l.to_string(), |s, (token, value)| s.replace(token, value)).replace(" /* @@computed */", "").replace(" /* @@ */", "");
                    while let Some(i) = line.find("@@attrs(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 8..end].to_string();
                        let v = t.attrs.get(&n).cloned().unwrap_or_else(|| {
                            errors.push(format!("headers/{h}.in: @@attrs({n}): no row in diagattrs.tsv"));
                            String::new()
                        });
                        line.replace_range(i..=end.min(line.len() - 1), v.trim_start());
                    }
                    while let Some(i) = line.find("@@value(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 8..end].to_string();
                        let v = g.value(&n);
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    // `@@addr(NAME)`: the integer value of the pointer constant NAME as a bare literal (`-1`), for the
                    // template's own cast to a one-word typedef: `((locale_t) -1)` reads as arithmetic in `#if`, as the
                    // reference's form does (D-X.204); `@@value` spells the parenthesized `((T) (-1L))`, which `#if` rejects.
                    while let Some(i) = line.find("@@addr(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 7..end].to_string();
                        let v = match g.macro_row(&n).map(|(_, v)| v.clone()) {
                            Some(v) if v.parse::<i64>().is_ok() => v,
                            _ => {
                                g.errors.push(format!("@@addr({n}): no integer macros.tsv value"));
                                String::new()
                            }
                        };
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    // `@@init(NAME)`: the brace initializer of the initializers.tsv row NAME.
                    while let Some(i) = line.find("@@init(") {
                        let end = line[i..].find(')').map(|e| i + e).unwrap_or(line.len());
                        let n = line[i + 7..end].to_string();
                        let v = g.init(&n);
                        line.replace_range(i..=end.min(line.len() - 1), &v);
                    }
                    let own_guard = guard_at.is_none() && line.trim_start().strip_prefix('#').is_some_and(|d| d.trim_start().starts_with("define __NIJI_H_"));
                    g.out.push(line);
                    if own_guard {
                        guard_at = Some(g.out.len());
                    }
                }
            }
        }
        if let Some((n, _)) = place {
            g.errors.push(format!("headers/{h}.in: @@place {n} has no @@end"));
        }
        g.place_blocks();
        if !g.out.iter().any(|l| l == BANNER) {
            g.errors.push(format!("headers/{h}.in has no @@generated line"));
        }
        // The reference's include-guard names of this header, beside libniji's own guard (a template without one,
        // assert.h, after the banner).
        let at = guard_at.unwrap_or_else(|| g.out.iter().position(|l| l == BANNER).map_or(0, |i| i + 1));
        g.out.splice(at..at, guards.into_iter().map(|(_, l)| l));
        errors.extend(g.errors);
        out.push((h, values::floatn_guards(g.out).join("\n") + "\n"));
    }
    Ok((out, errors))
}

/// `--out DIR` writes the generated headers below DIR and nothing else (no `libc-include/`, no orphan removal, no
/// abi-gen): a test or a P2 run can probe the headers the templates make now without touching the tree.
pub fn run_args(root: &Path, args: &[String]) -> Result<(), String> {
    let check = args.iter().any(|a| a == "--check");
    if let Some(i) = args.iter().position(|a| a == "--rows") {
        let dir = args.get(i + 1).ok_or("headers-gen: --rows needs a directory")?;
        return rows::run(root, Path::new(dir));
    }
    match args.iter().position(|a| a == "--out") {
        None => run(root, check),
        Some(_) if check => Err("headers-gen: --out and --check do not go together".into()),
        Some(i) => {
            let dir = args.get(i + 1).ok_or("headers-gen: --out needs a directory")?;
            let files = generated(root)?;
            for (h, text) in &files {
                let p = Path::new(dir).join(h);
                fs::create_dir_all(p.parent().ok_or("no parent")?).map_err(|e| format!("{}: {e}", p.display()))?;
                fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            println!("headers-gen: wrote {} headers below {dir}", files.len());
            Ok(())
        }
    }
}

fn generated(root: &Path) -> Result<Vec<(String, String)>, String> {
    let (files, errors) = generate(root)?;
    if !errors.is_empty() {
        for e in &errors {
            eprintln!("headers-gen: {e}");
        }
        return Err(format!("headers-gen: {} problems", errors.len()));
    }
    Ok(files)
}

pub fn run(root: &Path, check: bool) -> Result<(), String> {
    let files = generated(root)?;
    let mut stale = Vec::new();
    for (h, text) in &files {
        let p = root.join(OUT).join(h);
        if check {
            if fs::read_to_string(&p).ok().as_deref() != Some(text.as_str()) {
                stale.push(h.clone());
            }
        } else {
            fs::create_dir_all(p.parent().ok_or("no parent")?).map_err(|e| e.to_string())?;
            fs::write(&p, text).map_err(|e| e.to_string())?;
        }
    }
    // A file under OUT that no template produces (a removed template's output, a hand-added header)
    // would still be staged and shadow nothing it should: --check refuses it, a write removes it.
    let made: BTreeSet<&str> = files.iter().map(|(h, _)| h.as_str()).collect();
    for orphan in files_below(&root.join(OUT))?.into_iter().filter(|f| !made.contains(f.as_str())) {
        if check {
            stale.push(format!("{orphan} (no template)"));
        } else {
            fs::remove_file(root.join(OUT).join(&orphan)).map_err(|e| format!("{OUT}/{orphan}: {e}"))?;
        }
    }
    if !stale.is_empty() {
        return Err(format!("headers-gen: stale under {OUT}/: {} (run `cargo xtask headers-gen`)", stale.join(" ")));
    }
    println!("headers-gen: {} {} headers", if check { "ok," } else { "wrote" }, files.len());
    if !check {
        // HEADERS-ABI-REGEN: spec/abi/layouts.tsv also feeds abi-gen (`niji_abi::layout` and the Appendix C layout
        // tests, whose `abi_*` names `cargo xtask stubs` checks). A struct row added for a header and written out
        // here alone left those stale, red only in the landing gate (four header slices on 11-17). One command now
        // leaves the headers, the layouts and their tests consistent; abi-gen writes only files whose text changed.
        // `--check` stays headers-only: `abi-gen --check` is its own gate step.
        crate::abi::run(root, false).map_err(|e| format!("headers-gen: abi-gen (spec/abi/layouts.tsv feeds both): {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// No spec clause: the generator's own rule (HEADERS-STAGE2-GAPS-N) that a macro definition is read for the macro
    /// names it uses, so the emitter can place it after them: identifiers outside literals, not a number's suffix.
    #[test]
    fn identifiers_skip_literals_and_number_suffixes() {
        let got: Vec<&str> = super::identifiers(r#"(PF_INET | 0x10UL | 1.5e3f) "AF_X\"Q" 'Y' __A_1"#).collect();
        assert_eq!(got, ["PF_INET", "__A_1"]);
    }

    /// No spec clause beyond C++'s linkage rules (one C function per name; a template has no C linkage): the
    /// generator's rule (HEADERS-STAGE2-GAPS-T) that a template's C++-only declarations are in `extern "C++"`, never
    /// after a `}` that ends the header's own C block. Defect: <math.h>'s issignaling overloads, which the program's
    /// own `extern "C"` around the include gave C linkage (jemalloc's src/jemalloc_cpp.cpp).
    #[test]
    fn cxx_declarations_need_an_extern_cxx_block() {
        let ok = "/* template inline extern \"C\" { } */\n#define __X extern \"C\" {\n#if A\nstruct s {\n#else\nstruct t {\n#endif\n  int a; };\n\
                  extern \"C++\" {\ntemplate <class T> inline int f (T x)\n{\n  return x == 0;\n}\ninline int g (int) { return 0; }\n} /* extern \"C++\" */\nint h (void);\n";
        assert_eq!(super::cxx_linkage_problems("ok.h", ok), Vec::<String>::new());
        let reopen = "#if __NIJI_CXX\n} /* extern \"C\" */\ninline int g (int) { return 0; }\ninline int g (double) { return 0; }\nextern \"C\" {\n#endif\n";
        let got = super::cxx_linkage_problems("m.h", reopen);
        assert_eq!(got.len(), 4, "{got:?}");
        assert!(got[0].contains("line 2: closes a block") && got[1].contains("line 3: a C++ declaration (`inline`)"), "{got:?}");
        assert!(got[3].contains("line 5: opens an extern \"C\" block"), "{got:?}");
        let bare = "template <class T> struct u;\n";
        assert_eq!(super::cxx_linkage_problems("t.h", bare).len(), 1);
        // Each `#if` branch opens one brace; the `}` after the one `};` closes the header's C block.
        let branches = "#if A\nstruct s {\n#else\nstruct t {\n#endif\n  int a; };\n}\n";
        let got = super::cxx_linkage_problems("b.h", branches);
        assert!(got.len() == 1 && got[0].contains("line 7: closes a block"), "{got:?}");
    }

    use super::values::literal;
    use super::*;

    fn layout_rows(rows: &[(&str, &str)]) -> BTreeMap<String, Rows> {
        let made: Rows = rows
            .iter()
            .map(|(m, o)| ["member", "offset_or_size", "bitfield"].iter().zip([*m, *o, if m.starts_with("bf") { "bits 4@0" } else { "" }]).map(|(k, v)| (k.to_string(), v.to_string())).collect())
            .collect();
        BTreeMap::from([("struct niji_test_order".to_string(), made)])
    }

    /// No spec clause: the generator's own rule that layouts.tsv offsets agree with the row (declaration) order.
    #[test]
    fn layout_offsets_follow_the_row_order() {
        // In order, a union's members at one offset, a member's part at its own offset, an anonymous group's members.
        let ok = layout_rows(&[("a", "0"), ("a.x", "0"), ("b", "4"), ("b.x", "4"), ("u", "8"), ("v", "8"), ("c", "16")]);
        assert!(layout_order_problems(&ok).is_empty(), "{:?}", layout_order_problems(&ok));
        // Two members whose offsets are swapped against their rows (struct ip_mreq_source's, as a plant breaks it).
        let swapped = layout_rows(&[("a", "0"), ("b", "8"), ("b.x", "8"), ("c", "4"), ("c.x", "4")]);
        let got = layout_order_problems(&swapped);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].contains("member `c` is at offset 4, below `b` at 8"), "{got:?}");
        // A bit-field's storage unit may start before the member before it; an anonymous group restarts at its own offset.
        let special = layout_rows(&[("a", "0"), ("b", "2"), ("bf", "0"), ("<anon>", "0"), ("x", "0"), ("y", "2"), ("<anon>", "0"), ("z", "0")]);
        assert!(layout_order_problems(&special).is_empty(), "{:?}", layout_order_problems(&special));
        // A part below its member.
        let part = layout_rows(&[("a", "4"), ("a.x", "0")]);
        assert!(layout_order_problems(&part).iter().any(|p| p.contains("below its enclosing member `a`")));
    }

    // no spec clause (PLANTS-BUILD-SLOWDOWN): the visibility.tsv index answers as the row scan did: the row of the
    // kind asked for (not the name's first row), a header's rows in table order, and the configurations that do not
    // decide a name joined from the header's include-error rows and the name's header-less rows of that kind only
    // (GATE-TEST-TIME: the first of two rows of one kind, and the union of a header's two include-error rows)
    /// No spec clause: the generator's own rule that an include after `@@when` or an `#if` line is conditional.
    #[test]
    fn an_include_after_a_condition_is_conditional() {
        let text = "#include <a.h>\n@@when n\n#include <b.h>\n#if X\n# include <c.h>\n#endif\n  #if Y\n#include <d.h>\n#include <e.h>\n#include <unknown.h>\n";
        let got = unconditional_includes(text, |x| x != "unknown.h");
        assert_eq!(got, ["a.h", "e.h"], "b.h follows @@when, c.h and d.h follow an #if line");
    }

    #[test]
    fn vis_index_answers_as_the_row_scan() {
        let lv = cond::levels(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
        let (a, b, c, d) = (lv.ids[0].as_str(), lv.ids[1].as_str(), lv.ids[2].as_str(), lv.ids[3].as_str());
        let row = |h: &str, n: &str, k: &str, cf: &str| [("header", h), ("name", n), ("kind", k), ("configs", cf)].iter().map(|(x, y)| (x.to_string(), y.to_string())).collect::<BTreeMap<_, _>>();
        let vis: Rows = vec![row("h.h", "n", "macro", a), row("h.h", "n", "function", b), row("h.h", "h.h", "include-error", c), row("-", "n", "function", a), row("-", "n", "macro", b), row("g.h", "x", "include-error", b), row("h.h", "m", "macro", "*"), row("h.h", "n", "function", d), row("h.h", "h.h", "include-error", d)];
        let ix = VisIndex::new(&lv, &vis);
        assert_eq!(ix.row(&vis, "h.h", "n", "function").map(|r| r["configs"].as_str()), Some(b), "the first function row");
        assert_eq!(ix.row(&vis, "h.h", "n", "enum"), None);
        let order: Vec<(&str, &str)> = ix.header_rows(&vis, "h.h").map(|r| (r["name"].as_str(), r["kind"].as_str())).collect();
        assert_eq!(order, [("n", "macro"), ("n", "function"), ("h.h", "include-error"), ("m", "macro"), ("n", "function"), ("h.h", "include-error")]);
        let m = |cf: &str| cond::mask_of(&lv, cf).unwrap();
        assert_eq!(ix.dont_care("h.h", "n", "function"), m(c) | m(d) | m(a), "both of h.h's include-error rows");
        assert_eq!(ix.dont_care("h.h", "m", "macro"), m(c) | m(d));
        assert_eq!(ix.dont_care("k.h", "n", "macro"), m(b));
    }

    fn lv() -> Levels {
        // c89, gnu17, posix200809, gnu, cxx17, time64only (rejected)
        let rows: [[i64; 11]; 6] = [
            [1990, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            [2017, 200809, 0, 1, 0, 0, 0, 0, 0, 0, 0],
            [2017, 200809, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            [2023, 200809, 700, 1, 1, 1, 0, 0, 1, 0, 0],
            [2023, 200809, 700, 1, 1, 1, 0, 0, 1, 0, 2],
            [2017, 200809, 0, 1, 0, 0, 0, 1, 0, 0, 0],
        ];
        Levels { ids: ["c89", "gnu17", "posix200809", "gnu", "cxx17", "time64only"].map(String::from).to_vec(), values: rows.iter().map(|r| r.to_vec()).collect(), reject: 1 << 5 }
    }

    // no spec clause: plan/headers.md 2.3 (conditions are exact over the probed configurations).
    #[test]
    fn condition_is_exact() {
        let l = lv();
        let care = 0b011111;
        assert_eq!(condition(&l, 0b011111, care).unwrap(), "1");
        // gnu and cxx17 only: several single literals select them; one of them is chosen.
        let one = condition(&l, 0b011000, care).unwrap();
        assert!(!one.contains("&&") && !one.contains("||"), "{one}");
        let one = condition(&l, 0b011110, care).unwrap();
        assert!(!one.contains("&&") && !one.contains("||"), "{one}");
        // Nothing over the levels separates two configurations with equal levels: no condition.
        let same = Levels { ids: vec!["a".into(), "b".into()], values: vec![vec![0; 11], vec![0; 11]], reject: 0 };
        assert!(condition(&same, 0b01, 0b11).is_none());
        // gnu17 and gnu, not posix200809 nor c89 nor cxx17: needs a conjunction.
        let c = condition(&l, 0b001010, care).unwrap();
        assert!(c.contains("&&") && c.contains("__NIJI_CXX"), "{c}");
    }

    // no spec clause: plan/headers.md 2.4 (constant types survive as literal suffixes).
    #[test]
    fn literals_keep_type() {
        assert_eq!(literal("int", "-2147483648").unwrap(), "(-2147483647-1)");
        assert_eq!(literal("long", "-9223372036854775808").unwrap(), "(-9223372036854775807L-1)");
        assert_eq!(literal("unsigned long", "18446744073709551615").unwrap(), "18446744073709551615UL");
        assert_eq!(literal("int", "-128").unwrap(), "(-128)");
        assert!(literal("double", "1.0").is_err());
    }

    // No spec clause (TS 18661-3 types by compiler support; HEADERS-GETTEXT-CLANG): a _Float128 line is kept only
    // under __NIJI_FLOAT128; a _Float32/64/32x/64x declaration has a C-only fallback in the base types; a constant
    // with such a suffix or builtin has the base type's; casts alone, other lines and look-alike words are untouched.
    #[test]
    fn floatn_lines_are_guarded_by_compiler_support() {
        let g = |l: &str| values::floatn_guards(vec![l.to_string()]);
        assert_eq!(g("extern _Float128 sinf128 (_Float128);"), ["#  if __NIJI_FLOAT128", "extern _Float128 sinf128 (_Float128);", "#  endif"]);
        assert_eq!(
            g("extern _Complex _Float32x cexpf32x (_Complex _Float64x) __asm__ (\"cexpf32x\");"),
            ["#  if __NIJI_FLOATN", "extern _Complex _Float32x cexpf32x (_Complex _Float64x) __asm__ (\"cexpf32x\");", "#  elif !defined __cplusplus", "extern _Complex double cexpf32x (_Complex long double) __asm__ (\"cexpf32x\");", "#  endif"]
        );
        assert_eq!(g("#  define M_PIf64x (3.14e+0f64x)"), ["#  if __NIJI_FLOATN", "#  define M_PIf64x (3.14e+0f64x)", "#  else", "#  define M_PIf64x (3.14e+0L)", "#  endif"]);
        assert_eq!(g("# define SNANF32 (__builtin_nansf32 (\"\"))")[3], "# define SNANF32 (__builtin_nansf (\"\"))");
        assert_eq!(g("# define HUGE_VALF128 (__builtin_inff128 ())")[0], "# if __NIJI_FLOAT128");
        for same in ["# define CMPLXF32(x, y) __builtin_complex ((_Float32) (x), (_Float32) (y))", "# define X 0x1f32", "extern int f32 (int);", "/* _Float128 */"] {
            assert_eq!(g(same), [same]);
        }
    }

    // C11 5.2.4.2.2 (*_DECIMAL_DIG), C99 6.4.4.2 and C++17 [lex.fcon]: a floating value is spelled in decimal, which
    // every language mode lexes, rounded half to even to the digits that carry the type's values exactly. Expected
    // strings from an independent exact-decimal computation (Python's decimal module), not from this code.
    #[test]
    fn floating_literals_are_decimal_and_exact() {
        for (hex, n, want) in [
            ("0x1.921fb54442d18p+1", 17, "3.1415926535897931e+0"),
            ("0x1p-126", 9, "1.17549435e-38"),
            ("0x1.fffffffffffffp+1023", 17, "1.7976931348623157e+308"),
            ("0x1.fffffep+127", 9, "3.40282347e+38"),
            ("0x1.921fb54442d1846ap+1", 21, "3.14159265358979323851e+0"),
            ("0x1.921fb54442d18469898cc51701b8p+1", 36, "3.1415926535897932384626433832795028e+0"),
            ("0x1.8p+0", 1, "2.0e+0"),
            ("0x1.4p+1", 1, "2.0e+0"),
            ("0x1.3ep+3", 1, "1.0e+1"),
            ("0x1.3ep+3", 2, "9.9e+0"),
            ("-0x1.8p-3", 5, "-1.875e-1"),
            ("0x1p-1022", 17, "2.2250738585072014e-308"),
        ] {
            assert_eq!(super::values::decimal(hex, n).unwrap(), want, "{hex} to {n} digits");
        }
        assert_eq!(literal("float", "0x1.fffffep+127").unwrap(), "(3.40282347e+38f)");
        assert_eq!(literal("_Float128", "0x1.921fb54442d18469898cc51701b8p+1").unwrap(), "(3.1415926535897932384626433832795028e+0f128)");
        assert_eq!(literal("_Float32x", "0x1p-1022").unwrap(), "(2.2250738585072014e-308f32x)");
        assert!(literal("_Float64", "1.5").is_err());
    }

    // no spec clause: owner rulings R-H2, R-H3 (reserved names stay out unless listed).
    #[test]
    fn stage_tree_copies_and_refuses_a_path_from_two_trees() {
        // no spec clause: plan/headers.md 2.4 staging (both header roots merge into one include tree).
        let base = std::env::temp_dir().join(format!("headers-stage-test.{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("a/sys")).unwrap();
        fs::write(base.join("a/sys/x.h"), "x").unwrap();
        fs::write(base.join("a/y.h"), "y").unwrap();
        let dst = base.join("out/include");
        fs::create_dir_all(dst.join("old")).unwrap();
        fs::write(dst.join("old/stale.h"), "stale").unwrap();
        let files = vec![(base.join("a/sys/x.h"), "sys/x.h".to_string()), (base.join("a/y.h"), "y.h".to_string())];
        assert_eq!(stage_tree(&dst, &files), Ok(2));
        assert_eq!(files_below(&dst).unwrap(), ["sys/x.h", "y.h"], "the old tree is replaced, not merged into");
        assert_eq!(fs::read_to_string(dst.join("sys/x.h")).unwrap(), "x");
        let twice = vec![files[1].clone(), (base.join("a/sys/x.h"), "y.h".to_string())];
        let e = stage_tree(&dst, &twice).unwrap_err();
        assert!(e.contains("y.h comes from two trees"), "{e}");
        assert_eq!(fs::read_to_string(dst.join("y.h")).unwrap(), "y", "a refused stage leaves the last tree in place");
        fs::remove_dir_all(&base).unwrap();
    }

    // no spec clause: decision D-X.107 (R-H1, `__NIJI__` is always defined) under the libniji rename
    // (records/pending/RENAME-NIJI-CODE-1.toml). Each header that defines it does so alone, through
    // the compiler, against the committed headers only. features.h includes <stdc-predef.h> first,
    // so its own definition is checked with an empty stdc-predef.h ahead in the search path (the
    // case it exists for: another stdc-predef.h found first).
    #[test]
    fn niji_macro_always_defined() {
        use std::io::Write;
        let include = Path::new(env!("CARGO_MANIFEST_DIR")).join("../libc-include");
        let shadow = std::env::temp_dir().join(format!("niji-macro-test.{}", std::process::id()));
        fs::create_dir_all(&shadow).unwrap();
        fs::write(shadow.join("stdc-predef.h"), "/* another stdc-predef.h, first in the search path */\n").unwrap();
        for (h, first) in [("features.h", Some(&shadow)), ("stdc-predef.h", None)] {
            let mut args = vec!["-E".into(), "-nostdinc".into()];
            if let Some(d) = first {
                args.extend(["-I".into(), d.as_os_str().to_owned()]);
            }
            args.extend(["-I".into(), include.as_os_str().to_owned()]);
            let mut cc = std::process::Command::new("cc")
                .args(&args)
                .args(["-x", "c", "-o", "/dev/null", "-"])
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("cc");
            let src = format!("#include <{h}>\n#if !defined __NIJI__ || __NIJI__ != 1\n#error __NIJI__ is not 1\n#endif\n");
            cc.stdin.take().expect("stdin").write_all(src.as_bytes()).expect("write");
            let out = cc.wait_with_output().expect("cc");
            assert!(out.status.success(), "<{h}> alone does not define __NIJI__ as 1: {}", String::from_utf8_lossy(&out.stderr));
        }
        fs::remove_dir_all(&shadow).unwrap();
    }

    #[test]
    fn reserved_policy() {
        let r: BTreeMap<String, String> = [("__pid_t".to_string(), "emit".to_string()), ("_SIGSET_NWORDS".to_string(), "omit".to_string())].into();
        assert!(!omitted(&r, "__pid_t") && omitted(&r, "__off64_t") && omitted(&r, "_STDINT_H"));
        assert!(omitted(&r, "_SIGSET_NWORDS") && !omitted(&r, "_POSIX_ARG_MAX") && !omitted(&r, "INT8_MAX"));
    }

    // no spec clause: tooling (HEADERS-STAGE2-GAPS-L). A reserved.tsv row whose tab between policy and reason is
    // missing reads as policy `emitlibc.so.6 ...`, which omitted() treats as omit: the load refuses it.
    #[test]
    fn reserved_policy_text_is_checked() {
        let ok: BTreeMap<String, String> = [("__environ".to_string(), "emit".to_string()), ("__x".to_string(), "emit-once".to_string()), ("_Y".to_string(), "omit".to_string())].into();
        assert!(check_reserved(&ok).is_ok());
        let bad: BTreeMap<String, String> = [("__environ".to_string(), "emitlibc.so.6 exports __environ".to_string())].into();
        assert!(check_reserved(&bad).unwrap_err().contains("__environ"));
    }

    // no spec clause: tooling (D-X.204). An omit row whose reason names no decision id of the register is reported
    // (a reason naming only a ruling or a story does not count); the repository's own table passes.
    #[test]
    fn reserved_omit_rows_name_their_decision() {
        let ids: BTreeSet<String> = ["D-X.117".to_string()].into();
        let row = |n: &str, p: &str, r: &str| -> BTreeMap<String, String> { [("name".to_string(), n.to_string()), ("policy".to_string(), p.to_string()), ("reason".to_string(), r.to_string())].into() };
        let rows = [row("a", "omit", "D-X.117: x"), row("b", "omit", "ruling #6468 (slice 7)"), row("c", "emit", "no decision"), row("d", "omit", "D-X.999 unknown")];
        let bad = omit_rows_without_decision(&rows, &ids);
        assert!(bad.len() == 2 && bad[0].contains("omit row b ") && bad[1].contains("omit row d "), "{bad:?}");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        reserved_decisions(root).unwrap();
    }

    fn copy_dir(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for e in fs::read_dir(src).unwrap().flatten() {
            let to = dst.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &to);
            } else {
                fs::copy(e.path(), &to).unwrap();
            }
        }
    }

    // no spec clause: HEADERS-ABI-REGEN. A struct row added to spec/abi/layouts.tsv (as a header slice adds one)
    // and written out with `headers-gen` alone leaves abi-gen's outputs current and every Appendix C layout stub
    // id present in the layout tests (the `cargo xtask stubs` check that went red in the landing gate).
    #[test]
    fn headers_gen_regenerates_the_abi_layouts() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root");
        let root = std::env::temp_dir().join(format!("xtask-headers-abi-regen-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["headers", "spec/abi", "spec/unicode", OUT] {
            copy_dir(&src.join(d), &root.join(d));
        }
        for f in ["crates/abi/src/layout.rs", "crates/abi/src/layout_aarch64.rs", "crates/abi/tests/appendix_c_layouts.rs", "crates/abi/tests/appendix_c_layouts_aarch64.rs"] {
            fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            fs::copy(src.join(f), root.join(f)).unwrap();
        }
        let mut problems = Vec::new();
        crate::spec::abi_stubs(&root, false, &mut problems).unwrap();
        assert!(problems.is_empty(), "the copied tree starts consistent: {problems:?}");
        let table = root.join("spec/abi/layouts.tsv");
        let mut text = fs::read_to_string(&table).unwrap();
        assert!(!text.contains("struct niji_regen_probe\t"));
        text.push_str("struct niji_regen_probe\t\t16\t8\t\t\nstruct niji_regen_probe\ta\t0\t\tlong int\t\nstruct niji_regen_probe\tb\t8\t\tint\t\n");
        fs::write(&table, text).unwrap();

        run(&root, false).expect("headers-gen");
        let fresh = crate::abi::run(&root, true);
        crate::spec::abi_stubs(&root, false, &mut problems).unwrap();
        let tests = fs::read_to_string(root.join("crates/abi/tests/appendix_c_layouts.rs")).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert!(fresh.is_ok(), "abi-gen --check after headers-gen alone: {fresh:?}");
        assert!(problems.is_empty(), "stubs after headers-gen alone: {problems:?}");
        assert!(tests.contains("fn abi_struct_niji_regen_probe()"), "the new row has its layout test");
    }

    // no spec clause: SL-HEADERS-REGISTRY (plan/headers.md section 4, "Adding a slice"): the slice modules build.rs
    // lists are all registered, and no two define one marker.
    #[test]
    fn slice_modules_are_listed_and_markers_unique() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut want: Vec<String> = files_below(&root.join("src/headers/slices")).unwrap().into_iter().filter_map(|f| f.strip_suffix(".rs").map(String::from)).collect();
        want.sort();
        assert_eq!(slices::ALL.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>(), want);
        assert!(slice_marker("@@syscalls").is_some() && slice_marker("@@emit").is_none());
        assert_eq!(registry_problems(), Vec::<String>::new());
    }

    // no spec clause: SL-HEADERS-REGISTRY: a slice table row naming a header without a template, a header in two
    // rows and a template in no row each give a problem that names the row or the template.
    #[test]
    fn slice_table_problems_name_the_row() {
        let base = std::env::temp_dir().join(format!("headers-slices-test.{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join(SLICE_TABLES)).unwrap();
        fs::write(base.join(SLICE_TABLES).join("s01.tsv"), "# note\nheader\tp1\tuapi\na.h\t1\t-\nsys/none.h\t0\t-\n").unwrap();
        fs::write(base.join(SLICE_TABLES).join("s02.tsv"), "header\tp1\tuapi\nb.h\t0\t-\na.h\t0\t-\n").unwrap();
        let templates = ["a.h", "b.h", "c.h"].map(String::from);
        let p = slice_table_problems(&base, &templates).unwrap();
        let _ = fs::remove_dir_all(&base);
        assert_eq!(
            p,
            [
                "headers/slices/s01.tsv:4: sys/none.h: no template headers/sys/none.h.in",
                "headers/slices/s02.tsv:3: a.h is also in headers/slices/s01.tsv:3",
                "headers/c.h.in: c.h is in no headers/slices/*.tsv row",
            ]
        );
    }

    // no spec clause: plan/headers.md 2.4 "Generated tests" (HEADERS-GEN-COMPLETE). Every table row, emitted in no
    // header placement, matches the tables in C and C++ (rows.rs: sizes, offsets, types, values, bit-fields,
    // initializers, call-site symbols). Needs gcc, g++ and nm.
    #[test]
    fn every_table_row_is_emitted_and_matches_the_tables() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        if std::process::Command::new("g++").arg("--version").output().is_err() {
            eprintln!("skip: no g++ on this host, the rows test compiles C and C++");
            return;
        }
        let dir = std::env::temp_dir().join(format!("niji-rows-{}", std::process::id()));
        let r = rows::run(&root, &dir);
        let _ = fs::remove_dir_all(&dir);
        if let Err(e) = r {
            panic!("{e}");
        }
    }

    // no spec clause: rulings #6714, #6715 (HEADERS-TABLES-COMPLETE). headers/providers.tsv exempts a function from the
    // export check, so a row that names an unknown provider, no declared function, or a function libc exports at a
    // default version (a stale row that would hide a missing export) is refused.
    #[test]
    fn a_provider_row_is_refused_unless_it_is_needed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let t = load(&root).unwrap();
        assert_eq!(t.providers.get("la_version").map(String::as_str), Some("program"));
        let dir = std::env::temp_dir().join(format!("niji-providers-{}", std::process::id()));
        fs::create_dir_all(dir.join("headers")).unwrap();
        assert_eq!(t.providers.get("iszero").map(String::as_str), Some("generic"));
        let rows = "name\tprovider\tsource\nla_version\tlinker\tx\nniji_no_such_function\tnone\tx\nmalloc\tnone\tx\ngetumask\tnone\tx\nsin\tgeneric\tx\nEOF\tgeneric\tx\niszero\tgeneric\tx\n";
        fs::write(dir.join(PROVIDERS), rows).unwrap();
        let r = load_providers(&dir, &t.vis, &t.protos, &t.typedefs, &t.exported);
        let _ = fs::remove_dir_all(&dir);
        let e = r.expect_err("five bad rows");
        assert!(e.contains("la_version: provider `linker`"), "{e}");
        assert!(e.contains("niji_no_such_function: no prototypes.tsv"), "{e}");
        assert!(e.contains("malloc: exported at a default version"), "{e}");
        // `generic`: a declared function (sin) or a name no header shows as both a function and a macro (EOF: a
        // macro in many headers, a function in none).
        assert!(e.contains("sin: generic, but a prototypes.tsv"), "{e}");
        assert!(e.contains("EOF: generic, but no header"), "{e}");
        assert!(!e.contains("getumask") && !e.contains("iszero"), "{e}");
    }

    // no spec clause: plan/headers.md 2.4 "Generated tests" (HEADERS-TABLES-COMPLETE). An `<anon>` row's `rows K`
    // counts its member rows at its own level only: a member with rows below it (an array of structures) does not use
    // up K, and the aggregate's next member stays outside the anonymous union. The tables' one such `<anon>`
    // (Dl_serinfo's) is the aggregate's last member, where a miscount changes nothing: synthetic rows.
    #[test]
    fn an_anonymous_member_counts_only_its_own_level() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut t = load(&root).unwrap();
        let rows = [
            ("", "32", "8", "", ""),
            ("a", "0", "", "int", ""),
            ("<anon>", "8", "", "union <anon>", "size 16 rows 2"),
            ("p", "8", "", "Dl_serpath[1]", ""),
            ("p.dls_name", "8", "", "char *", ""),
            ("p.dls_flags", "16", "", "unsigned int", ""),
            ("q", "8", "", "long int", ""),
            ("z", "24", "", "long int", ""),
        ];
        let key = "struct niji_test_anon";
        let cols = ["member", "offset_or_size", "align", "member_type", "bitfield"];
        let made: Rows = rows.iter().map(|r| cols.iter().zip([r.0, r.1, r.2, r.3, r.4]).map(|(k, v)| (k.to_string(), v.to_string())).chain([("type".to_string(), key.to_string())]).collect()).collect();
        t.layouts.insert(key.into(), made);
        let g = Gen { root: &root, t: &t, header: "rows".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
        let a = g.aggregate(key).expect("the synthetic rows make an aggregate");
        let lines: Vec<&str> = a.lines.iter().map(|l| l.trim()).collect();
        assert_eq!(lines.last(), Some(&"long z;"), "{lines:#?}");
        assert_eq!(lines.iter().filter(|l| **l == "long z;").count(), 1, "{lines:#?}");
        assert_eq!(lines[lines.len() - 2], "};", "z follows the anonymous union: {lines:#?}");
    }

    // no spec clause: plan/headers.md 2.4 (a GNU-only function the call probes saw bound to its 64-bit twin only under
    // _FILE_OFFSET_BITS=64 is redirected there; one the branch already excludes from it, or one that binds elsewhere, is not).
    // Synthetic names: the rule is data driven, no table row of next needs it.
    #[test]
    fn a_gnu_only_function_is_redirected_to_its_64_bit_twin() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut t = load(&root).unwrap();
        t.lfs.insert("niji_test_f".into(), "niji_test_f64".into());
        t.exported.insert("niji_test_f64".into());
        t.lfs.insert("niji_test_g".into(), "niji_test_g64".into());
        let g = Gen { root: &root, t: &t, header: "rows".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
        let d = "int niji_test_f (int)";
        let l = g.extern_lines("niji_test_f", d, "", "niji_test_f", "#  ", false);
        assert_eq!(l, ["#  if __NIJI_FOB64", "extern int niji_test_f (int) __asm__ (\"niji_test_f64\");", "#  else", "extern int niji_test_f (int);", "#  endif"]);
        assert_eq!(g.extern_lines("niji_test_f", d, "", "niji_test_f", "#  ", true), ["extern int niji_test_f (int);"], "the branch excludes _FILE_OFFSET_BITS=64");
        assert_eq!(g.extern_lines("niji_test_f", d, "", "niji_test_other", "#  ", false), ["extern int niji_test_f (int) __asm__ (\"niji_test_other\");"], "it binds elsewhere");
        assert_eq!(g.extern_lines("niji_test_g", "int niji_test_g (int)", "", "niji_test_g", "#  ", false), ["extern int niji_test_g (int);"], "the twin is not exported");
    }

    // no spec clause: plan/headers.md 2.4 (a structure of bytes only, alignment 1 from its members, is not marked packed).
    #[test]
    fn a_structure_of_bytes_is_not_packed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut t = load(&root).unwrap();
        let cols = ["member", "offset_or_size", "align", "member_type", "bitfield"];
        for (key, rows) in [("struct niji_test_bytes", vec![("", "16", "1", "", ""), ("a", "0", "", "char[16]", "")]), ("struct niji_test_pk", vec![("", "5", "1", "", ""), ("a", "0", "", "char", ""), ("b", "1", "", "int", "")])] {
            let made: Rows = rows.iter().map(|r| cols.iter().zip([r.0, r.1, r.2, r.3, r.4]).map(|(k, v)| (k.to_string(), v.to_string())).chain([("type".to_string(), key.to_string())]).collect()).collect();
            t.layouts.insert(key.into(), made);
        }
        let g = Gen { root: &root, t: &t, header: "rows".into(), out: Vec::new(), errors: Vec::new(), emitted: BTreeSet::new(), covered: BTreeMap::new(), owned_macros: BTreeSet::new(), hidden_members: BTreeMap::new(), renamed: BTreeSet::new(), marks: Vec::new(), blocks: Vec::new() };
        assert_eq!(g.aggregate("struct niji_test_bytes").expect("aggregate").attrs, "");
        assert!(g.aggregate("struct niji_test_pk").expect("aggregate").attrs.contains("__packed__"), "a misaligned int member keeps the mark");
    }

    // no spec clause: plan/headers.md 2.4 "Generated tests" (HEADERS-GEN-COMPLETE). A vector typedef (typedefs.tsv
    // spells it as the demangler does, `float __vector(4)`) is emitted as GCC's vector type, not as a structure of
    // its size and alignment, which a size check cannot tell apart and the psABI passes in other registers (the
    // construct of plant s16c-vector-newtype). next's tables have no vector type yet: synthetic rows through the
    // rows test. Needs gcc and g++.
    #[test]
    fn a_vector_typedef_is_emitted_as_a_vector() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        if std::process::Command::new("g++").arg("--version").output().is_err() {
            eprintln!("skip: no g++ on this host, the rows test compiles C and C++");
            return;
        }
        let mut t = load(&root).unwrap();
        let mut only = BTreeSet::new();
        // niji_test_v8sf is an aligned vector (HEADERS-S16-FOLLOWUP, as La_x86_64_ymm): 32 bytes aligned to 16.
        for (name, cxx, size, align) in [("niji_test_v4sf", "float __vector(4)", "16", "16"), ("niji_test_v2di", "long long __vector(2)", "16", "16"), ("niji_test_v8sf", "float __vector(8)", "32", "16")] {
            let row = [("kind", "typedef"), ("name", name), ("header", "link.h"), ("size", size), ("align", align), ("cxx", cxx)];
            t.typedefs.insert(("typedef".into(), name.into()), row.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
            only.insert(name.to_string());
        }
        let dir = std::env::temp_dir().join(format!("niji-rows-vector-{}", std::process::id()));
        let r = rows::check(&root, &t, &dir, Some(&only));
        let _ = fs::remove_dir_all(&dir);
        let summary = r.unwrap_or_else(|e| panic!("{e}"));
        assert!(summary.contains("typedefs 3 rows, 0 failed"), "{summary}");
    }
}
