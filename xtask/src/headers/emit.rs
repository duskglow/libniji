//! The emitter: one header's text from its template, its rows and the visibility index.

use super::*;

pub(super) struct Gen<'a> {
    /// The repository root (a slice marker reads its own table from there).
    pub(super) root: &'a Path,
    pub(super) t: &'a Tables,
    pub(super) header: String,
    pub(super) out: Vec<String>,
    pub(super) errors: Vec<String>,
    pub(super) emitted: BTreeSet<String>,
    /// (name, kind) rows of the templates this one includes, with the configurations in which those headers
    /// supply them (the union over the including chain): a name is covered only where they do (SL-HEADERS-S09).
    pub(super) covered: BTreeMap<(String, String), u64>,
    /// Names whose macro row the template defines itself (`@@owns-macro`); their function rows are still emitted.
    pub(super) owned_macros: BTreeSet<String>,
    /// `@@hidden-member`: member name to the names of its scalar members where its structure tag is not visible.
    pub(super) hidden_members: BTreeMap<String, Vec<String>>,
    /// The `__x` targets of the template's `#define x __x` renames (`rename_targets`): their declarators are
    /// parenthesized, so a program's earlier function-like macro of that name leaves the declaration alone.
    pub(super) renamed: BTreeSet<String>,
    /// The macros `@@emit` wrote: (name, first line, line after it, the `#if` condition open there, whether that `#if`
    /// line is the item's own), indices into `out` (HEADERS-STAGE2-GAPS-S).
    pub(super) marks: Vec<(String, usize, usize, String, bool)>,
    /// `@@place NAME` ... `@@end` blocks of the template: (NAME, first line, line after the block) in `out`.
    pub(super) blocks: Vec<(String, usize, usize)>,
}

/// Forward declarations of tags (`struct timespec;`) under `#ifndef __cplusplus`, `hash` the directives' `#` and
/// indentation; no tags: nothing (D-X.289). C needs them: a tag first named in a prototype has prototype scope
/// (C 6.2.1p4). C++ does not: an elaborated type specifier finds a visible `::X` and declares the tag in the enclosing
/// namespace only where none is visible ([basic.lookup.elab]), while a bare `struct X;` always declares a new X in the
/// current scope, so a header included inside a namespace would hide a complete `::X` behind an incomplete `ns::X`.
pub(super) fn c_only_tags(hash: &str, tags: Vec<String>) -> Vec<String> {
    if tags.is_empty() {
        return tags;
    }
    [vec![format!("{hash}ifndef __cplusplus")], tags, vec![format!("{hash}endif")]].concat()
}

/// The targets `__x` of the object-like renames `#define x __x` in a template's text (resolv.h's b64_ntop and
/// res_ninit family). The reference declares the `__x` name whatever function-like `__x` macro a program defined
/// before the include (openssh's openbsd-compat/base64.h defines `__b64_ntop(a,b,c,d)`; black-box probe,
/// HEADERS-STAGE2-GAPS-G); a plain `__x (` declarator would be expanded by such a macro.
pub(super) fn rename_targets(text: &str) -> BTreeSet<String> {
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
    pub(super) fn guards(&mut self) -> Vec<(String, String)> {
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

    /// Writes forward declarations of the structure and union tags a declaration names (`struct timespec;`), for C
    /// only (`c_only_tags`), at the directive depth of the output so far.
    pub(super) fn forward_tags(&mut self, tags: Vec<String>) {
        let hash = format!("#{}", " ".repeat(usize::try_from(self.cond_depth() - 1).unwrap_or(0)));
        self.out.extend(c_only_tags(&hash, tags));
    }

    pub(super) fn guard(&mut self, key: &str, body: Vec<String>) {
        self.out.push(format!("# ifndef __NIJI_D_{key}"));
        self.out.push(format!("#  define __NIJI_D_{key} 1"));
        self.out.extend(body);
        self.out.push("# endif".into());
    }

    pub(super) fn emit(&mut self, owned: &BTreeSet<String>) {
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
    pub(super) fn definitions_first(&mut self, items: Vec<(usize, String, String, String)>) -> Vec<(usize, String, String, String)> {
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
    pub(super) fn cond_depth(&self) -> i32 {
        self.out.iter().filter_map(|l| l.trim_start().strip_prefix('#').map(str::trim_start)).map(|d| i32::from(d.starts_with("if")) - i32::from(d.starts_with("endif"))).sum()
    }

    /// Moves each `@@place NAME` block of the template among the macros `@@emit` wrote, to NAME's place in the
    /// reference's order (macro-order.tsv): before the first emitted macro ranked after it when that keeps it after
    /// every emitted macro its definitions name (HEADERS-STAGE2-GAPS-N's rule); otherwise after the last emitted
    /// macro ranked before it or named by it, before the first one when neither exists. `@@enum`'s macros are such
    /// blocks too. A block
    /// whose name has no rank, or a header without emitted macros, keeps its place. Inside an `#if` group of `@@emit`
    /// the block closes the group and opens it again after itself (HEADERS-STAGE2-GAPS-S).
    pub(super) fn place_blocks(&mut self) {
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
    pub(super) fn macro_group(&mut self, key: &str) {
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

    /// The data-model rule (D-X.290) for macro `name`: its ILP32 definition, or None where it is the same in both
    /// models. A macro spelled as another name (`named`) has its own ILP32 value only by name; else its macros.tsv
    /// row goes through [`super::datamodel::ilp32_value`] with its macro-models.tsv width, and a wide value without
    /// a row is a generator error. Every [`Gen::macro_def`] path takes its ILP32 form from here.
    pub(super) fn ilp32_rule(&mut self, name: &str, named: bool) -> Option<String> {
        match (named, self.macro_row(name).cloned()) {
            (false, Some((ty, val))) => {
                let width = self.t.models.get(name).map(String::as_str);
                if width == Some("64") && self.t.casts.contains(name) {
                    self.errors.push(format!("{}: {name}: a 64-bit value cast to {ty}", self.header));
                }
                super::datamodel::ilp32_value(name, &ty, &val, width).unwrap_or_else(|e| {
                    self.errors.push(format!("{}: {e}", self.header));
                    None
                })
            }
            // A macro the reference spells as another (SSIZE_MAX as LONG_MAX): its own ILP32 value where it has one.
            _ => super::datamodel::compiler_value(name).map(String::from),
        }
    }

    /// The definition of macro `name` in this header's form ([`Gen::item`]).
    pub(super) fn macro_def(&mut self, name: &str) {
        // A macro the reference spells as another name (macro-aliases.tsv: the one-step form, `MSG_TRYHARD` as
        // `MSG_DONTROUTE` though both are enumerators) names it. Else a macro that is an enumerator in the
        // reference names it (enum-macros.tsv), where this header declares it, else its value.
        // An alias the header shows in only some of the macro's configurations names it there only.
        // A macro-spellings.tsv row is the text everywhere (the kernel header's, token for token), in the header's form.
        // With a `kernel_defined` condition, the definition is skipped where that kernel header already made its own.
        // The data-model rule (D-X.290) runs first, for every path below: a wide `long` value has its ILP32
        // definition whichever form the header spells it in.
        let named = self.macro_alias(name).map(|(a, _)| a).or_else(|| self.enum_macro(name));
        let ilp32 = self.ilp32_rule(name, named.is_some());
        if let Some(s) = self.t.spellings.get(name).cloned() {
            let open = match (self.t.spelling_kernel.get(name), self.t.redefined(&self.header, name)) {
                (None, true) => None,
                (None, false) => Some(format!("# ifndef {name}")),
                (Some(c), true) => Some(format!("# if !({c})")),
                (Some(c), false) => Some(format!("# if !({c}) && !defined {name}")),
            };
            let def = super::datamodel::define(name, name, &s, ilp32.as_deref(), true);
            match open {
                None => self.out.extend(def),
                Some(o) => {
                    self.out.push(o);
                    self.out.extend(def.into_iter().map(|l| l.replacen("# ", "#  ", 1)));
                    self.out.push("# endif".into());
                }
            }
            return;
        }
        if let Some((a, Some(c))) = self.macro_alias(name) {
            // The other configurations' value: the rule as for an unnamed macro, unless it is an enumerator.
            let e = self.enum_macro(name);
            let ilp32 = self.ilp32_rule(name, e.is_some());
            let v = e.unwrap_or_else(|| self.value(name));
            let mut other = super::datamodel::define(name, name, &v, ilp32.as_deref(), true);
            if self.t.redefined(&self.header, name) {
                // As below: the reference's definition replaces a program's earlier one.
                other = other.into_iter().map(|l| l.replacen("# ", "#  ", 1)).collect();
                self.out.extend([format!("# if {c}"), format!("#  define {name} {a}"), "# else".into()]);
                self.out.extend(other);
                self.out.push("# endif".into());
            } else {
                other = other.into_iter().map(|l| l.replacen("# ", "#   ", 1)).collect();
                self.out.extend([format!("# ifndef {name}"), format!("#  if {c}"), format!("#   define {name} {a}"), "#  else".into()]);
                self.out.extend(other);
                self.out.extend(["#  endif".into(), "# endif".into()]);
            }
            return;
        }
        // macro-casts.tsv (D-X.204): a cast of the literal to the macro's type, which `#if` rejects.
        let cast_to = self.macro_row(name).filter(|_| self.t.casts.contains(name)).map(|(ty, _)| ty.clone());
        let cast = |v: String| match &cast_to {
            Some(ty) => format!("(({ty}) {v})"),
            None => v,
        };
        let v = match named {
            Some(e) => e,
            None => cast(self.value(name)),
        };
        let ilp32 = ilp32.map(cast);
        // The reference's form (macro-forms.tsv): a definition that replaces a program's earlier one is emitted
        // unconditionally, so the program's spelling (flex's `SIZE_MAX (~(size_t)0)`) is not the one in force.
        let redefined = self.t.redefined(&self.header, name);
        self.out.extend(super::datamodel::define(name, name, &v, ilp32.as_deref(), redefined));
    }

    /// The declaration of one table name of a visibility.tsv kind: every placement (`@@emit`, the rows test of
    /// [`rows`]) goes through here to the emitter of its construct.
    pub(super) fn item(&mut self, name: &str, kind: &str) {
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
pub(super) fn identifiers(s: &str) -> impl Iterator<Item = &str> {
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
pub(super) fn code_of(line: &str, in_comment: &mut bool) -> String {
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
