//! The generator's inputs: slices and markers, the loaded tables and their checks, providers, attributes and reserved names.

use super::*;

/// What one header slice adds to the generator: `headers/slices/<slice>.rs` defines `pub(super) const SLICE: Slice`,
/// and `xtask/build.rs` lists the files (SL-HEADERS-REGISTRY), so a slice edits no shared list or function.
pub(super) struct Slice {
    /// Line markers (`@@name args...`, the first word of a template line) the slice's templates use.
    pub markers: &'static [Marker],
    /// Inline markers: each occurrence of `token` in a template line becomes the value, computed once per run.
    pub inline: &'static [Inline],
    /// Functions the slice's headers declare that no default-version export of the shared library provides
    /// (they link from elsewhere), so the export check leaves them alone.
    pub linked_elsewhere: &'static [&'static str],
}

pub(super) struct Marker {
    pub name: &'static str,
    /// Called with the generator of the header and the words after the marker; it appends to `g.out`, and
    /// to `g.errors` for a problem.
    pub run: fn(&mut Gen<'_>, &[&str]),
}

pub(super) struct Inline {
    pub token: &'static str,
    pub value: fn(&Path) -> Result<String, String>,
}

/// The markers of the generator itself; a slice marker may not reuse one.
pub(super) const CORE_MARKERS: &[&str] = &["@@generated", "@@emit", "@@owns", "@@owns-macro", "@@if", "@@when", "@@enum", "@@hidden-member", "@@place", "@@end"];

/// The slice marker named `word`.
pub(super) fn slice_marker(word: &str) -> Option<&'static Marker> {
    slices::ALL.iter().flat_map(|(_, s)| s.markers.iter()).find(|m| m.name == word)
}

/// Two slices defining one marker or inline token, or a slice redefining a core marker.
pub(super) fn registry_problems() -> Vec<String> {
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
pub(super) fn layout_order_problems(layouts: &BTreeMap<String, Rows>) -> Vec<String> {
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
pub(super) fn slice_table_problems(root: &Path, templates: &[String]) -> Result<Vec<String>, String> {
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

pub(super) struct Tables {
    pub(super) lv: Levels,
    pub(super) vis: Rows,
    pub(super) macros: BTreeMap<String, (String, String)>,
    pub(super) typedefs: BTreeMap<(String, String), BTreeMap<String, String>>,
    pub(super) protos: BTreeMap<String, String>,
    pub(super) layouts: BTreeMap<String, Rows>,
    pub(super) addr: BTreeMap<String, Vec<(String, String)>>,
    pub(super) calls: BTreeMap<String, String>,
    /// The symbol a call binds to under `_FILE_OFFSET_BITS=64` where the probes saw one only with `+gnu64` (a GNU-only function).
    pub(super) lfs: BTreeMap<String, String>,
    pub(super) nothrow: BTreeSet<String>,
    /// `spec/abi/diagattrs.tsv`: the ` __attribute__ ((...))` text of each function that has diagnostic attributes.
    pub(super) attrs: BTreeMap<String, String>,
    /// `diagattrs.tsv` rows with noreturn `nonzero:K`: the function and K (1-based), for the GCC wrapper (functions.rs).
    pub(super) nonzero_noreturn: BTreeMap<String, usize>,
    /// The scalar functions whose vector variants `libmvec.so.1` exports (versions.tsv): their declarations carry
    /// `__NIJI_SIMD` (features.h.in defines it, beside `__NIJI_NOTHROW`, so every unit with a declaration has it),
    /// so a vectorizing compiler calls those variants (D-X.170).
    pub(super) simd: BTreeSet<String>,
    pub(super) exported: BTreeSet<String>,
    pub(super) reserved: BTreeMap<String, String>,
    /// The `linked_elsewhere` names of every slice.
    pub(super) linked_elsewhere: BTreeSet<&'static str>,
    /// `headers/providers.tsv`: a declared function libc does not provide -> who does (`program`, `debugger`, `none`).
    pub(super) providers: BTreeMap<String, String>,
    /// initializers.tsv: initializer -> (type, bytes in hexadecimal).
    pub(super) inits: BTreeMap<String, (String, String)>,
    /// fnmembers.tsv: (layouts.tsv type, member path) -> the member's declarator, `@` standing for its name.
    pub(super) fnmembers: BTreeMap<(String, String), String>,
    /// arrayparams.tsv: function -> (1-based parameter, array typedef) declared in the array form.
    pub(super) arrayparams: BTreeMap<String, Vec<(usize, String)>>,
    /// enumerators.tsv: an enumeration tag (`enum __pid_type`, or `typedef idtype_t` for an enumeration without a tag
    /// that a typedef names) -> its enumerators and values, in declaration order.
    pub(super) enums: BTreeMap<String, Vec<(String, String)>>,
    /// enumerators.tsv: an enumerator -> the tag of its enumeration.
    pub(super) enum_of: BTreeMap<String, String>,
    /// enum-macros.tsv (HEADERS-CXX-ENUM-TYPES): a macro that is an enumerator in the reference -> the enumerator it
    /// names (itself, or the enumerator of the same enumeration with its value), and the headers where it does not.
    pub(super) enum_macros: BTreeMap<String, (String, BTreeSet<String>)>,
    /// macro-forms.tsv (HEADERS-FEATURES-FORMS): the (header, macro) pairs whose definition the reference does NOT put
    /// in force over a program's earlier definition of the name (a black-box probe of every macro visibility.tsv shows
    /// under `_GNU_SOURCE`). Those, and macros not visible there (not probed), are emitted under `#ifndef`; every
    /// other one is defined outright, as the reference does.
    pub(super) guarded: BTreeSet<(String, String)>,
    /// kernel-spelled.tsv (spec/tools/kernel_spelled.py): macros a kernel UAPI header also defines, in another
    /// spelling (`<asm/ioctls.h>`, included first by `<sys/ioctl.h>`, spells FIOASYNC `0x5452`). They stay under
    /// `#ifndef`: with the kernel header in front, its outright definition is the one that replaces a program's, as in
    /// the reference; a second outright definition in another spelling would be a redefinition (header_check.py P5
    /// and its kernel-first orders, `-Wsystem-headers -Werror`).
    pub(super) kernel_spelled: BTreeSet<String>,
    /// macro-aliases.tsv (HEADERS-STAGE2-GAPS-B): (header, macro) -> the macro name the reference's header defines it as
    /// (`AF_INET` as `PF_INET`), from the black-box alias probe (spec/tools/header_checks/aliases.py).
    pub(super) macro_aliases: BTreeMap<(String, String), String>,
    /// macro-values.tsv (HEADERS-STAGE2-GAPS-J): (header, macro) -> (type, value) where the reference's header gives
    /// a name another value than its macros.tsv row (one name, unrelated meanings: `DELETE` is 2 in
    /// <protocols/talkd.h> and 0 in <arpa/nameser_compat.h>); every other header takes the macros.tsv row.
    pub(super) header_values: BTreeMap<(String, String), (String, String)>,
    /// macro-spellings.tsv (HEADERS-STAGE2-GAPS-K): macro -> its replacement text in every header that shows it, where
    /// the reference's spelling matters beyond the value: a kernel UAPI header's own text (the reference's, token for
    /// token: `PPPIOCGFLAGS` as `_IOR('t', 90, int)`), so the two headers meet without a redefinition and the ioctl
    /// requests keep their `_IOR` form. Such a name takes the header's form (`redefined`) despite `kernel_spelled`
    /// (the kernel's text is the same), under the emit-once guard: several libniji headers show some of them
    /// (TIOCSER_TEMT in five), the first one included defines it (header_checks/dup.py).
    pub(super) spellings: BTreeMap<String, String>,
    /// macro-spellings.tsv `kernel_defined`: the condition under which a kernel UAPI header included earlier has
    /// defined the name (linux/libc-compat.h's markers); the definition is skipped there, the kernel's stays in force.
    pub(super) spelling_kernel: BTreeMap<String, String>,
    /// macro-casts.tsv (D-X.204): the integer macros spelled `((TYPE) LITERAL)`, not usable in `#if`.
    pub(super) casts: BTreeSet<String>,
    /// macro-models.tsv (D-X.290): name -> `long` (the word's value under ILP32) or `64` (64 bits in every model).
    pub(super) models: BTreeMap<String, String>,
    /// headers/macro-groups.tsv (HEADERS-LSEEK-AND-SYSCALL-NAMES): the key macro -> the group's members, the key
    /// first. Every header that shows the key defines the members it shows under one `# ifndef KEY`, each in that
    /// header's own text: the first such header included defines the group, a later one none of it (no redefinition
    /// where two headers spell a member differently, `L_SET` 0 and `SEEK_SET`), and a program's earlier KEY keeps
    /// the whole group out (black-box probe of the reference).
    pub(super) macro_groups: BTreeMap<String, Vec<String>>,
    /// headers/nested-tags.tsv (HEADERS-STAGE2-GAPS-J): structure tag -> the layouts.tsv aggregate whose definition
    /// defines it, at its member, as the reference does (`struct whoent` inside `struct whod`: C++ names it
    /// `whod::whoent`; in C the tag's scope is the file's either way).
    pub(super) nested_tags: BTreeMap<String, String>,
    /// headers/kernel-guards.tsv (D-X.263): structure tag -> the macro a kernel UAPI header defines it under, which
    /// libniji's definition tests and defines too.
    pub(super) kernel_guards: BTreeMap<String, String>,
    /// macro-order.tsv (HEADERS-STAGE2-GAPS-S): header -> macro -> its rank in the order the reference's header, alone,
    /// defines its macros (`cc -E -dD`; spec/tools/macro_order.py). A build may read that order as data (libapparmor's
    /// protocol table takes the first `IPPROTO_*` name of each value), so a header emits its macros in it.
    pub(super) macro_order: BTreeMap<String, BTreeMap<String, u32>>,
    /// `vis` by header and name.
    pub(super) vis_index: VisIndex,
}

/// visibility.tsv by header and name (PLANTS-BUILD-SLOWDOWN). The generator asks for one header's rows of one name
/// once per name it emits; a scan of every row per question (72 278 rows, 83 headers) took about 150 s of each
/// `cargo xtask so`, every plants mutant included. Row indices keep table order, so every answer is the scan's.
#[derive(Default)]
pub(super) struct VisIndex {
    /// header -> name -> its rows' indices in `vis`, in table order.
    pub(super) by_name: BTreeMap<String, BTreeMap<String, Vec<usize>>>,
    /// header -> its rows' indices in `vis`, in table order.
    pub(super) by_header: BTreeMap<String, Vec<usize>>,
    /// header -> the configurations of its `include-error` rows, joined.
    pub(super) include_error: BTreeMap<String, u64>,
    /// name -> kind -> the configurations of its rows under header `-` (visible without any header), joined.
    pub(super) bare: BTreeMap<String, BTreeMap<String, u64>>,
}

impl VisIndex {
    pub(super) fn new(lv: &Levels, vis: &Rows) -> VisIndex {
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
    pub(super) fn rows<'a>(&'a self, vis: &'a Rows, header: &str, name: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.by_name.get(header).and_then(|m| m.get(name)).into_iter().flatten().map(|&i| &vis[i])
    }

    /// The first row of (`name`, `kind`) in `header`.
    pub(super) fn row<'a>(&'a self, vis: &'a Rows, header: &str, name: &str, kind: &str) -> Option<&'a BTreeMap<String, String>> {
        self.rows(vis, header, name).find(|r| r["kind"] == kind)
    }

    /// The rows of `header`, in table order.
    pub(super) fn header_rows<'a>(&'a self, vis: &'a Rows, header: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.by_header.get(header).into_iter().flatten().map(|&i| &vis[i])
    }

    /// The configurations of `header`'s `include-error` rows and of (`name`, `kind`)'s rows under header `-`, joined.
    pub(super) fn dont_care(&self, header: &str, name: &str, kind: &str) -> u64 {
        self.include_error.get(header).copied().unwrap_or(0) | self.bare.get(name).and_then(|m| m.get(kind)).copied().unwrap_or(0)
    }
}

impl Tables {
    /// The visibility.tsv rows of `name` in `header`, in table order.
    pub(super) fn vis_rows<'a>(&'a self, header: &str, name: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.vis_index.rows(&self.vis, header, name)
    }

    /// The first visibility.tsv row of (`name`, `kind`) in `header`.
    pub(super) fn vis_row(&self, header: &str, name: &str, kind: &str) -> Option<&BTreeMap<String, String>> {
        self.vis_index.row(&self.vis, header, name, kind)
    }

    /// Whether `header` defines the macro `name` outright (see `guarded`): visible there under `_GNU_SOURCE`
    /// (configuration `gnu`, where the form was probed), not a macro-forms.tsv row and not `kernel_spelled` (unless a
    /// `spellings` row: the kernel's own text).
    pub(super) fn redefined(&self, header: &str, name: &str) -> bool {
        let gnu = self.lv.ids.iter().position(|i| i == "gnu");
        let shown = self.vis_row(header, name, "macro").and_then(|r| mask_of(&self.lv, &r["configs"]).ok());
        matches!((gnu, shown), (Some(g), Some(m)) if m >> g & 1 == 1) && !self.guarded.contains(&(header.to_string(), name.to_string()))
            && (!self.kernel_spelled.contains(name) || self.spellings.contains_key(name))
    }

    /// The visibility.tsv rows of `header`, in table order.
    pub(super) fn header_rows<'a>(&'a self, header: &str) -> impl Iterator<Item = &'a BTreeMap<String, String>> + 'a {
        self.vis_index.header_rows(&self.vis, header)
    }

    /// The configurations of `header`'s `include-error` rows and of (`name`, `kind`)'s rows under header `-`, joined.
    pub(super) fn vis_dont_care(&self, header: &str, name: &str, kind: &str) -> u64 {
        self.vis_index.dont_care(header, name, kind)
    }
}

/// A typedef or a structure or union tag used as a member type that has no layout rows of its own but whose members
/// the rows of the containing aggregate list (`data.ptr`, `data.fd` under a member `data` of type `epoll_data_t`;
/// `__data.__lock` under `__data` of type `struct __pthread_mutex_s`): those rows, at any depth, rebased to the
/// member's offset, are its layout (SL-HEADERS-S09; tags: HEADERS-GEN-COMPLETE; an array's element type from the rows of
/// its first element: HEADERS-TABLES-COMPLETE). Its size and alignment are its
/// typedefs.tsv row's; one without a size is not derived.
pub(super) fn derive_layouts(layouts: &mut BTreeMap<String, Rows>, typedefs: &BTreeMap<(String, String), BTreeMap<String, String>>) {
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

/// macro-spellings.tsv: each name's text, and the `kernel_defined` condition of the names that have one.
type Spellings = (BTreeMap<String, String>, BTreeMap<String, String>);
fn spelling_tables(root: &Path) -> Result<Spellings, String> {
    let rows = tsv(root, MACRO_SPELLINGS)?;
    let text = rows.iter().map(|r| (r["name"].clone(), r["spelling"].clone())).collect();
    let kernel = rows.iter()
        .filter_map(|r| r.get("kernel_defined").filter(|c| !c.is_empty() && *c != "-").map(|c| (r["name"].clone(), c.clone())))
        .collect();
    Ok((text, kernel))
}

pub(super) fn load(root: &Path) -> Result<Tables, String> {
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
    let (spellings, spelling_kernel) = spelling_tables(root)?;
    let casts = tsv(root, MACRO_CASTS)?.into_iter().map(|r| r["name"].clone()).collect();
    let models = tsv(root, MACRO_MODELS)?.into_iter().map(|r| (r["name"].clone(), r["width"].clone())).collect();
    let mut nested_tags = BTreeMap::new();
    for r in tsv(root, NESTED_TAGS)? {
        if !layouts.contains_key(&r["outer"]) || !layouts.contains_key(&r["tag"]) {
            return Err(format!("{NESTED_TAGS}: {} in {}: both need layouts.tsv rows", r["tag"], r["outer"]));
        }
        nested_tags.insert(r["tag"].clone(), r["outer"].clone());
    }
    let mut kernel_guards = BTreeMap::new();
    for r in tsv(root, KERNEL_GUARDS)? {
        if !layouts.contains_key(&r["tag"]) {
            return Err(format!("{KERNEL_GUARDS}: {}: needs layouts.tsv rows", r["tag"]));
        }
        kernel_guards.insert(r["tag"].clone(), r["macro"].clone());
    }
    let mut macro_order: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    for r in tsv(root, MACRO_ORDER)? {
        let rank = r["order"].parse().map_err(|e| format!("{MACRO_ORDER}: {} {}: order {:?}: {e}", r["header"], r["name"], r["order"]))?;
        macro_order.entry(r["header"].clone()).or_default().insert(r["name"].clone(), rank);
    }
    let providers = load_providers(root, &vis, &protos, &typedefs, &exported)?;
    let vis_index = VisIndex::new(&lv, &vis);
    Ok(Tables { lv, vis, macros, typedefs, protos, layouts, addr, calls, lfs, nothrow, attrs, nonzero_noreturn, simd, exported, reserved, linked_elsewhere, providers, inits, fnmembers, arrayparams, enums, enum_of, enum_macros, macro_aliases, header_values, spellings, spelling_kernel, casts, models, macro_groups, nested_tags, kernel_guards, macro_order, guarded, kernel_spelled, vis_index })
}

/// The scalar functions of the `libmvec.so.1` rows of versions.tsv (D-X.170). GCC's `simd ("notinbranch")` attribute
/// makes a vectorizing caller pick the unmasked variant of each of the four x86-64 ISA classes (`b`, `c`, `d`, `e`),
/// with the lane count of the element type, so a function is declared simd only when the table has exactly those
/// four variants, one parameter shape and one element type; anything else is an error, never a call to a missing symbol.
pub(super) fn simd_scalars(versions: &Rows) -> Result<BTreeSet<String>, String> {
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
pub(super) fn load_providers(root: &Path, vis: &Rows, protos: &BTreeMap<String, String>, typedefs: &BTreeMap<(String, String), BTreeMap<String, String>>, exported: &BTreeSet<String>) -> Result<BTreeMap<String, String>, String> {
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
pub(super) fn attr_text(r: &BTreeMap<String, String>) -> Option<String> {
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
pub(super) fn check_reserved(reserved: &BTreeMap<String, String>) -> Result<(), String> {
    match reserved.iter().find(|(_, p)| !matches!(p.as_str(), "emit" | "emit-once" | "omit")) {
        Some((n, p)) => Err(format!("{RESERVED}: {n}: policy {p:?} is not emit, emit-once or omit")),
        None => Ok(()),
    }
}

/// The `headers/reserved.tsv` omit rows whose reason names no decision of `ids` (`D-<section>.<n>`, a row of
/// plan/07-decisions/ or a decision record): leaving a declaration out of a header is a decision (D-X.204).
pub(super) fn omit_rows_without_decision(rows: &[BTreeMap<String, String>], ids: &BTreeSet<String>) -> Vec<String> {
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
