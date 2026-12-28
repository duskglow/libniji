//! Function declarations: the prototype (prototypes.tsv, or the resolved type of typedefs.tsv), `noexcept`, and the
//! symbol each configuration's call site references (callsites.tsv), checked against the default-version exports.
use super::*;

/// headers/redirects.tsv: the declaration a function has in the configurations whose calls bind to another symbol,
/// where that form differs from prototypes.tsv's (strerror_r's XSI form, `__xpg_strerror_r`).
pub(super) const REDIRECTS: &str = "headers/redirects.tsv";

/// The declaration of `name` bound to `sym` in a redirects.tsv row's form: its declaration (spelled with `name`),
/// its nonnull parameters and, `wur` 1, warn_unused_result (`fortify`: under _FORTIFY_SOURCE only).
fn redirect_line(name: &str, sym: &str, nt: &str, r: &BTreeMap<String, String>) -> String {
    let mut a = Vec::new();
    if !r["nonnull"].is_empty() {
        a.push(format!("__nonnull__ ({})", r["nonnull"].replace(',', ", ")));
    }
    if r["wur"] == "1" {
        a.push("__warn_unused_result__".to_string());
    }
    let fw = fortify_wur(r);
    let at = if a.is_empty() { fw.to_string() } else { format!(" __attribute__ (({})){fw}", a.join(", ")) };
    let decl = r["declaration"].replacen(&format!("{sym} ("), &format!("{name} ("), 1);
    format!("extern {decl}{nt} __asm__ (\"{sym}\"){at};")
}

/// What a declaration needs before it: the reserved typedefs it spells, the public typedefs it spells, the structure
/// and union tags it names, and the problems found while spelling it. Each entry once, in first-use order.
#[derive(Default)]
pub(super) struct Needs {
    typedefs: Vec<String>,
    pub(super) public_typedefs: Vec<String>,
    tags: Vec<String>,
    errors: Vec<String>,
}

impl Needs {
    fn add(&mut self, other: &Needs) {
        let union = |to: &mut Vec<String>, from: &[String]| {
            for x in from {
                if !to.contains(x) {
                    to.push(x.clone());
                }
            }
        };
        union(&mut self.typedefs, &other.typedefs);
        union(&mut self.public_typedefs, &other.public_typedefs);
        union(&mut self.tags, &other.tags);
        union(&mut self.errors, &other.errors);
    }

    /// The text of `d`, recording its needs: the declaration is used.
    fn take<'a>(&mut self, d: &'a Spelled) -> &'a str {
        self.add(&d.needs);
        &d.text
    }
}

/// A declaration's text and its needs. Spelling one writes nothing to the header; `Gen::emit_needs` writes the needs
/// of the declarations a header uses.
pub(super) struct Spelled {
    pub(super) text: String,
    needs: Needs,
}

impl Gen<'_> {
    /// The declaration of `name`, its needs written to the header.
    pub(super) fn declaration(&mut self, name: &str) -> Option<String> {
        let d = self.spell_reported(name)?;
        let mut needs = Needs::default();
        let text = needs.take(&d).to_string();
        self.emit_needs(needs);
        Some(text)
    }

    /// `spell(name, name)`; a function without a prototype is an error of this header.
    fn spell_reported(&mut self, name: &str) -> Option<Spelled> {
        self.spell(name, name).map_err(|e| self.errors.push(e)).ok()
    }

    /// Writes the typedefs and tags `needs` names, and records its problems.
    fn emit_needs(&mut self, needs: Needs) {
        for t in &needs.typedefs {
            self.typedef(t);
        }
        self.forward_tags(needs.tags);
        self.errors.extend(needs.errors);
    }

    /// The declaration of `name` as prototypes.tsv records it, its typedef names spelled as the header shows them where
    /// it shows the function `shown`.
    fn spell(&self, name: &str, shown: &str) -> Result<Spelled, String> {
        // A function whose prototype the reference's own header leaves unrecorded (its parameter is a tag only
        // the header names) has its resolved type in typedefs.tsv (`int (int, sgttyb*)`): spelled as a prototype.
        let from_type = self.t.typedefs.get(&("function".to_string(), name.to_string())).filter(|_| !self.t.protos.contains_key(name)).and_then(|r| {
            let (ret, args) = r["cxx"].split_once(" (")?;
            let args = args.strip_suffix(')')?;
            // A pointer to a constant is spelled `const T *`.
            let args: Vec<String> = self.c_words(args).split(", ").map(|a| a.strip_suffix(" const *").map_or(a.to_string(), |t| format!("const {t} *"))).collect();
            Some(format!("{} {name} ({})", self.c_words(ret), args.join(", ")))
        });
        let Some(d) = from_type.as_ref().or_else(|| self.t.protos.get(name)) else {
            return Err(format!("{}: function {name} not in prototypes.tsv", self.header));
        };
        let d = d.strip_prefix("extern ").unwrap_or(d);
        let mut out = String::new();
        let mut word = String::new();
        let mut own = Needs::default();
        let mut prev = String::new();
        for c in d.chars().chain(std::iter::once(' ')) {
            if c.is_alphanumeric() || c == '_' {
                word.push(c);
                continue;
            }
            if !word.is_empty() {
                if prev == "struct" || prev == "union" {
                    own.tags.push(format!("{prev} {word};"));
                }
                // `complex` is <complex.h>'s macro for the keyword (C 7.3.1): a declaration spells the keyword.
                let w = if word == name {
                    word.clone()
                } else if word == "complex" {
                    "_Complex".to_string()
                } else {
                    self.spelled(shown, &word)
                };
                // A reserved twin stands in for a name the header does not show, and may be unshown too.
                let twin = w != word && w == format!("__{word}");
                let reserved = !scalar(&w) && omitted(&self.t.reserved, &w);
                if (twin || reserved) && self.t.typedefs.contains_key(&("typedef".to_string(), w.clone())) {
                    own.typedefs.push(w.clone());
                } else if word != name
                    && !matches!(prev.as_str(), "struct" | "union" | "enum")
                    && !omitted(&self.t.reserved, &w)
                    && self.t.typedefs.contains_key(&("typedef".to_string(), w.clone()))
                {
                    own.public_typedefs.push(w.clone());
                }
                out.push_str(&w);
                prev = std::mem::take(&mut word);
            }
            out.push(c);
        }
        // The decayed form of the compiler's `va_list` (an array of one `__va_list_tag`).
        let out = out.trim_end().replace("__va_list_tag *", "__builtin_va_list").replace("__va_list_tag*", "__builtin_va_list");
        let text = self.array_params(name, out, &mut own.errors);
        let mut needs = Needs::default();
        needs.add(&own);
        Ok(Spelled { text, needs })
    }

    /// The spelling of the type name `word` in the declaration of the function `name`: the typedef name
    /// prototypes.tsv records (the reference's `-aux-info` spelling: `size_t`, `__pid_t`), not its base type, so a tool
    /// that reads declarations by name (bindgen maps `size_t` to `usize`) sees the same types. A standard
    /// name this header does not show in every configuration that shows the function is spelled with its reserved
    /// twin (`__ssize_t` for `ssize_t`), else with its base type; the caller emits a reserved name's typedef.
    fn spelled(&self, name: &str, word: &str) -> String {
        // `__gwchar_t` is reserved: its typedef (the compiler's wchar_t type) stands in for wchar_t, which <inttypes.h>
        // does not define in C (C 7.8.2.3).
        if word == "__gwchar_t" {
            return word.to_string();
        }
        let td = |w: &str| self.t.typedefs.get(&("typedef".to_string(), w.to_string()));
        let Some(r) = td(word).filter(|r| scalar(&r["cxx"])) else { return self.resolve(word) };
        if omitted(&self.t.reserved, word) || self.shows_typedef(name, word) {
            return word.to_string();
        }
        let twin = format!("__{word}");
        match td(&twin) {
            Some(t) if t["cxx"] == r["cxx"] => twin,
            _ => self.resolve(word),
        }
    }

    /// Condition of function `name`, conjoined with the condition of each public typedef its prototype spells whenever
    /// that typedef covers `name` in every normal configuration but its rendered guard is not syntactically implied by
    /// `name`'s guard (so a program's standalone `#define __USE_*` never exposes a prototype whose typedef is hidden).
    pub(super) fn fn_cond(&mut self, name: &str) -> String {
        let mut cur = self.cond(name, Some("function"));
        if cur == "0" || cur == "1" {
            return cur;
        }
        let Ok(spelled) = self.spell(name, name) else { return cur };
        let Some(f_row) = self.t.vis_row(&self.header, name, "function") else { return cur };
        let all = all_mask(self.t.lv.ids.len());
        let care = all & !self.dont_care(name, "function");
        let Ok(fm) = mask_of(&self.t.lv, &f_row["configs"]) else { return cur };
        for td in spelled.needs.public_typedefs {
            let Some(t_row) = self.t.vis_row(&self.header, &td, "typedef") else { continue };
            let Ok(tm) = mask_of(&self.t.lv, &t_row["configs"]) else { continue };
            if fm & care & !tm != 0 {
                continue;
            }
            let tc = self.cond(&td, Some("typedef"));
            if tc == "0" || tc == "1" || implies_syntactically(&cur, &tc) {
                continue;
            }
            cur = conjoin(&cur, &tc);
        }
        cur
    }

    /// Whether this header shows the typedef `ty` in every configuration that matters where it shows the function
    /// `name` (visibility.tsv), so a declaration may spell it.
    fn shows_typedef(&self, name: &str, ty: &str) -> bool {
        let row = |n: &str, kind: &str| self.t.vis_row(&self.header, n, kind);
        let (Some(f), Some(t)) = (row(name, "function"), row(ty, "typedef")) else { return false };
        let all = all_mask(self.t.lv.ids.len());
        let care = all & !self.dont_care(name, "function") & !self.fortify_mask();
        let mask = |r: &BTreeMap<String, String>| mask_of(&self.t.lv, &r["configs"]).unwrap_or(0);
        let (fm, tm) = (mask(f), mask(t));
        fm & care & !tm == 0
    }

    /// headers/arrayparams.tsv: the listed parameters of `name`, pointers to an array typedef's element type in `decl`,
    /// spelled in the array form (`unsigned long long [27]`), which GCC's -Warray-parameter tells apart.
    fn array_params(&self, name: &str, decl: String, errors: &mut Vec<String>) -> String {
        let Some(rows) = self.t.arrayparams.get(name).cloned() else { return decl };
        let open = format!("{name} (");
        let (Some(at), Some(head)) = (decl.find(&open).map(|i| i + open.len()), decl.strip_suffix(')')) else {
            errors.push(format!("{}: {name}: arrayparams.tsv row, but `{decl}` is no prototype", self.header));
            return decl;
        };
        // The parameters, split at the commas outside parentheses and brackets.
        let mut params = vec![String::new()];
        let mut depth = 0i32;
        for c in head[at..].chars() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                ',' if depth == 0 => {
                    params.push(String::new());
                    continue;
                }
                _ => {}
            }
            if let Some(p) = params.last_mut() {
                p.push(c);
            }
        }
        for (k, td) in rows {
            let Some(p) = params.get_mut(k - 1) else {
                errors.push(format!("{}: {name}: arrayparams.tsv parameter {k} of {} parameters", self.header, params.len()));
                continue;
            };
            let t = p.trim();
            let (cst, base) = t.strip_prefix("const ").map_or(("", t), |b| ("const ", b));
            // `[N]`: a plain bound on the parameter's own pointee (`const struct timespec [2]`).
            let plain = td.strip_prefix('[').and_then(|n| n.strip_suffix(']')).filter(|n| n.parse::<u64>().is_ok());
            let (elem, bound) = if let Some(n) = plain {
                let Some(e) = base.strip_suffix('*').map(str::trim_end).filter(|e| !e.is_empty()) else {
                    errors.push(format!("{}: {name}: parameter {k} `{t}` is no pointer for the bound `{td}`", self.header));
                    continue;
                };
                (e.to_string(), n.to_string())
            } else {
                let ty = self.t.typedefs.get(&("typedef".to_string(), td.clone())).map(|r| r["cxx"].clone());
                // `E [N]`: the element type and the bound.
                let arr = ty.as_deref().and_then(|t| t.rsplit_once(" [")).and_then(|(e, n)| Some((e, n.strip_suffix(']')?))).filter(|(_, n)| n.parse::<u64>().is_ok());
                let Some((elem, bound)) = arr else {
                    errors.push(format!("{}: {name}: arrayparams.tsv typedef `{td}` is not an array typedef in typedefs.tsv", self.header));
                    continue;
                };
                (self.c_words(elem), bound.to_string())
            };
            // The parameter's own spelling of the element (`elf_greg_t`) stays when it names the same type.
            let own = base.strip_suffix('*').map(str::trim_end).unwrap_or("");
            if own != elem && self.resolve(own) != elem {
                errors.push(format!("{}: {name}: parameter {k} `{t}` is not a pointer to `{td}`'s element type `{elem}`", self.header));
                continue;
            }
            *p = format!("{}{cst}{own} [{bound}]", if k == 1 { "" } else { " " });
        }
        format!("{}{})", &head[..at], params.join(","))
    }

    /// The declaration of `name` bound to its large-file twin `sym` (`lseek64`): the twin's prototype under `name`, so
    /// it spells the twin's typedef names (`__off64_t`); None for any other symbol. Writes nothing.
    pub(super) fn twin_declaration(&self, name: &str, sym: &str) -> Option<Spelled> {
        if sym != format!("{name}64") || !self.t.protos.contains_key(sym) {
            return None;
        }
        let own = self.spell(name, name).ok()?;
        let mut twin = self.spell(sym, name).ok()?;
        twin.text = twin.text.replacen(&format!("{sym} ("), &format!("{name} ("), 1);
        // Only a respelling: each word that differs is a scalar typedef of the same type (`__off_t`, `__off64_t`);
        // a twin of another type (`glob64_t`) keeps the function's own declaration.
        let (a, b): (Vec<&str>, Vec<&str>) = (identifiers(&own.text).collect(), identifiers(&twin.text).collect());
        let scalar_td = |x: &str| self.cxx(x).is_some_and(|c| scalar(&c));
        let same = |x: &str, y: &str| x == y || (scalar_td(x) && self.resolve(x) == self.resolve(y));
        (a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| same(x, y))).then_some(twin)
    }

    /// The large-file twin a declaration of `name` binding to `sym` is redirected to under `__NIJI_FOB64`, if any
    /// (the `excl` of `extern_lines`).
    fn fob_twin(&self, name: &str, sym: &str, excl: bool) -> Option<&String> {
        self.t.lfs.get(name).filter(|y| sym == name && !excl && self.t.exported.contains(*y))
    }

    /// The lines of the branch of `name` binding to `sym` under the condition `c`: the twin's declaration where
    /// `sym` is the large-file twin, else `own` (its needs and its text); the needs of what the lines use go to `used`.
    fn branch_lines(&self, name: &str, own: (&Needs, &str), nt: &str, sym: &str, c: &str, used: &mut Needs)
    -> Vec<String> {
        let bound = self.twin_declaration(name, sym);
        let d = match &bound {
            Some(t) => used.take(t),
            None => {
                used.add(own.0);
                own.1
            }
        };
        let excl = c.contains("!__NIJI_FOB64") && !c.contains("||");
        let twin = self.fob_twin(name, sym, excl).and_then(|y| self.twin_declaration(name, y));
        self.extern_lines(name, d, nt, sym, "#   ", excl, twin.as_ref().map(|t| used.take(t)))
    }

    /// The declaration of `name` binding to `sym`. A function that binds to its own name is redirected to its 64-bit twin under
    /// `_FILE_OFFSET_BITS=64` where the call probes saw that (`lfs`); the addresses probed in no GNU configuration cannot show it.
    /// `excl`: the branch's own condition already excludes `_FILE_OFFSET_BITS=64` (a plain conjunction with `!__NIJI_FOB64`).
    /// `twin`: the declaration bound to the large-file twin under __NIJI_FOB64 (`decl` when None).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn extern_lines(&self, name: &str, decl: &str, nt: &str, sym: &str, ind: &str, excl: bool, twin: Option<&str>) -> Vec<String> {
        // The attributes (slice 19) come after the assembler label (GCC's declarator order).
        let at = self.t.attrs.get(name).map(String::as_str).unwrap_or("");
        // A libmvec function bound to its own name (the variants' names are the symbol's) is declared simd
        // (D-X.170); `__NIJI_SIMD` comes from features.h (as `__NIJI_NOTHROW` does), empty unless the configuration
        // vectorizes.
        let simd = if sym == name && self.t.simd.contains(name) { " __NIJI_SIMD" } else { "" };
        match self.fob_twin(name, sym, excl) {
            Some(y) => vec![
                format!("{ind}if __NIJI_FOB64"),
                format!("extern {}{nt} __asm__ (\"{y}\"){at};", twin.unwrap_or(decl)),
                format!("{ind}else"),
                format!("extern {decl}{nt}{at}{simd};"),
                format!("{ind}endif"),
            ],
            _ if sym != name => vec![format!("extern {decl}{nt} __asm__ (\"{sym}\"){at};")],
            _ => vec![format!("extern {decl}{nt}{at}{simd};")],
        }
    }

    /// diagattrs.tsv noreturn `nonzero:K` (error, error_at_line: error(3) returns when the status is 0): the declaration
    /// carries no noreturn; when GCC optimizes, an always-inline wrapper calls a noreturn alias of the same symbol only
    /// for a nonzero constant argument K, so a status-0 or variable call is compiled as returning (D-2.13).
    /// Clang and C++ (no `__builtin_va_arg_pack` in clang) get the plain declaration.
    fn nonzero_wrapper(&mut self, name: &str, decl: &str, nt: &str, sym: &str, k: usize) -> Vec<String> {
        let at = self.t.attrs.get(name).map(String::as_str).unwrap_or("");
        let parsed = decl.strip_prefix("void ").and_then(|d| d.strip_prefix(&format!("{name} ("))).and_then(|p| p.strip_suffix(')'));
        let Some(params) = parsed.map(|p| p.split(", ").collect::<Vec<_>>()).filter(|ps| ps.len() >= k && ps.iter().all(|p| !p.contains('('))) else {
            self.errors.push(format!("{}: {name}: noreturn nonzero:{k} needs a void function of simple parameters, not `{decl}`", self.header));
            return Vec::new();
        };
        let fixed: Vec<&str> = params.iter().copied().filter(|p| *p != "...").collect();
        let variadic = fixed.len() < params.len();
        let named: Vec<String> = fixed.iter().enumerate().map(|(i, p)| if p.ends_with('*') { format!("{p}__p{i}") } else { format!("{p} __p{i}") }).collect();
        let mut args: Vec<String> = (0..fixed.len()).map(|i| format!("__p{i}")).collect();
        if variadic {
            args.push("__builtin_va_arg_pack ()".into());
        }
        let (named, args, params) = (named.join(", ") + if variadic { ", ..." } else { "" }, args.join(", "), params.join(", "));
        let at_nr = match at.strip_suffix("))") {
            Some(a) => format!("{a}, __noreturn__))"),
            None => " __attribute__ ((__noreturn__))".into(),
        };
        let p = format!("__p{}", k - 1);
        vec![
            "#  if defined __OPTIMIZE__ && defined __GNUC__ && !defined __clang__ && !defined __cplusplus".into(),
            format!("extern void __niji_nr_{name} ({params}){nt} __asm__ (\"{sym}\"){at_nr};"),
            format!("extern void __niji_rt_{name} ({params}){nt} __asm__ (\"{sym}\"){at};"),
            format!("extern __inline __attribute__ ((__always_inline__, __gnu_inline__, __artificial__)) void {name} ({named}){nt}"),
            "{".into(),
            format!("  if (__builtin_constant_p ({p}) && {p} != 0)"),
            format!("    __niji_nr_{name} ({args});"),
            "  else".into(),
            format!("    __niji_rt_{name} ({args});"),
            "}".into(),
            "#  endif".into(),
        ]
    }

    pub(super) fn function(&mut self, name: &str) {
        let Some(own) = self.spell_reported(name) else { return };
        // A rename target (`#define x __x` in the template): `(__x) (...)`, which no function-like macro expands.
        let decl = match self.renamed.contains(name) {
            true => own.text.replacen(&format!("{name} ("), &format!("({name}) ("), 1),
            false => own.text.clone(),
        };
        // The needs of the declarations the branches below use, written before the function's block.
        let mut used = Needs::default();
        let nt = if self.t.nothrow.contains(name) { " __NIJI_NOTHROW" } else { "" };
        // A configuration in which the probe's own `&f` did not compile (`!error`) says nothing about the symbol, and a
        // C++-mangled name that no library exports is a declaration without C linkage: libniji declares every function
        // `extern "C"`, so the plain name is the symbol (docs/differences-from-glibc.md).
        let syms: Vec<(String, String)> = self.t.addr.get(name).cloned().unwrap_or_default().into_iter().filter(|(_, s)| s != "!error" && !(s.starts_with("_Z") && !self.t.exported.contains(s))).collect();
        let builtin = self.t.calls.get(name).map(|s| s == "-").unwrap_or(false);
        let distinct: BTreeSet<&String> = syms.iter().map(|(_, s)| s).collect();
        let mut body = Vec::new();
        if distinct.len() <= 1 {
            let sym = distinct.into_iter().next().cloned().unwrap_or_else(|| name.to_string());
            // A function headers/providers.tsv gives to the program, the debugger or no library is declared all the same.
            if !builtin && !self.t.exported.contains(&sym) && !self.t.linked_elsewhere.contains(sym.as_str()) && !(sym == name && self.t.providers.contains_key(name)) {
                self.errors.push(format!("{}: {name} references {sym}, not exported at a default version", self.header));
            }
            used.add(&own.needs);
            let twin = self.fob_twin(name, &sym, false).and_then(|y| self.twin_declaration(name, y));
            body.extend(self.extern_lines(name, &decl, nt, &sym, "#  ", false, twin.as_ref().map(|t| used.take(t))));
            if let Some(&k) = self.t.nonzero_noreturn.get(name) {
                body.extend(self.nonzero_wrapper(name, &decl, nt, &sym, k));
            }
        } else if self.t.nonzero_noreturn.contains_key(name) {
            self.errors.push(format!("{}: {name}: noreturn nonzero:K with more than one symbol is not supported", self.header));
        } else {
            let all = all_mask(self.t.lv.ids.len());
            // `addr` probes run in no fortify configuration (callsites.tsv): those do not decide the symbol.
            let care = all & !self.t.lv.reject & !self.fortify_mask();
            let redirects: BTreeMap<String, BTreeMap<String, String>> = match tsv(self.root, REDIRECTS) {
                Ok(rows) => rows.into_iter().map(|r| (r["symbol"].clone(), r)).collect(),
                Err(e) => {
                    self.errors.push(e);
                    BTreeMap::new()
                }
            };
            for (i, (configs, sym)) in syms.iter().enumerate() {
                if !self.t.exported.contains(sym) {
                    self.errors.push(format!("{}: {name} references {sym}, not exported at a default version", self.header));
                }
                let m = mask_of(&self.t.lv, configs).unwrap_or(0);
                let c = condition(&self.t.lv, m, care).unwrap_or_else(|| {
                    self.errors.push(format!("{}: {name}: no condition selects {configs}", self.header));
                    "0".into()
                });
                body.push(format!("#  {} {c}", if i == 0 { "if" } else { "elif" }));
                match redirects.get(sym.as_str()) {
                    Some(r) => body.push(redirect_line(name, sym, nt, r)),
                    None => body.extend(self.branch_lines(name, (&own.needs, &decl), nt, sym, &c, &mut used)),
                }
            }
            body.push("#  endif".into());
        }
        // `_Bool` (C 6.2.5; stdbit.h's stdc_has_single_bit_*) is no C++ keyword: there the same type is `bool`.
        let body = body.into_iter().flat_map(|l| if l.starts_with("extern ") && l.contains("_Bool") { vec!["#  ifdef __cplusplus".into(), l.replace("_Bool", "bool"), "#  else".into(), l, "#  endif".into()] } else { vec![l] }).collect();
        self.emit_needs(used);
        self.guard(name, body);
    }
}
