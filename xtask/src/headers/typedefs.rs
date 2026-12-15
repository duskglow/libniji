//! Typedefs from typedefs.tsv: scalar, qualified, vector, array, function and function-pointer types, aggregates with or
//! without a layout, incomplete types (no size), the character types C++ has as keywords, and typedefs named for
//! linkage through a structure or union tag.
use super::*;

impl Gen<'_> {
    pub(super) fn typedef(&mut self, name: &str) {
        let Some(r) = self.t.typedefs.get(&("typedef".to_string(), name.to_string())).cloned() else {
            self.errors.push(format!("{}: typedef {name} not in typedefs.tsv", self.header));
            return;
        };
        let cxx = r["cxx"].clone();
        let opaque = |kw: &str| format!("{kw} {{ char __niji_opaque[{}] __attribute__ ((__aligned__ ({}))); }}", r["size"], r["align"]);
        // A qualified scalar (pthread_spinlock_t is `int volatile`) is still a scalar typedef.
        let body = if matches!(name, "size_t" | "ptrdiff_t" | "wchar_t") && COMPILER_STDDEF_HEADERS.contains(&self.header.as_str()) {
            // The compiler's <stddef.h> through its `__need_*` request (that type only): a header-rewriting build
            // step such as gcc's fixincludes, which looks for a typedef of these three in these headers, then
            // leaves the header alone (HEADERS-STAGE2-GAPS-I). wchar_t is a keyword in C++. Once the whole
            // <stddef.h> is in (C23 7.21: it defines __STDC_VERSION_STDDEF_H__) the type is declared, and gcc 13's
            // header entered again for one type in C2X mode redefines that macro (-Wsystem-headers; P9).
            let cond = if name == "wchar_t" { "#  if !defined __cplusplus && !defined __STDC_VERSION_STDDEF_H__" } else { "#  if !defined __STDC_VERSION_STDDEF_H__" };
            vec![cond.into(), format!("#   define __need_{name}"), "#   include <stddef.h>".into(), "#  endif".into()]
        } else if cxx.is_empty() && matches!(name, "wchar_t" | "char16_t" | "char32_t") {
            // A keyword in C++ (typedefs.tsv leaves its spelling empty; char16_t and char32_t from C++11); in C the
            // compiler's type (C11 7.19, 7.28).
            let ty = format!("__{}_TYPE__", name.trim_end_matches("_t").to_uppercase());
            let cond = if name == "wchar_t" { "#  ifndef __cplusplus" } else { "#  if !defined __cplusplus || __cplusplus < 201103L" };
            vec![cond.into(), format!("typedef {ty} {name};"), "#  endif".into()]
        } else if cxx.is_empty() && name == "char8_t" {
            // C23 7.30: `unsigned char`; a keyword in C++ where the compiler says so (`__cpp_char8_t`, C++20).
            vec!["#  if !defined __cplusplus || !defined __cpp_char8_t".into(), format!("typedef unsigned char {name};"), "#  endif".into()]
        } else if let Some((elem, _)) = vector_type(&cxx) {
            // A vector type (`La_x86_64_xmm` is `float __vector(4)`): GCC's `vector_size`, the row's size. A
            // structure of that size and alignment is another type, passed in other registers (psABI 3.2.3).
            // An aligned vector: a row whose alignment is below its size (`La_x86_64_ymm` is `float __vector(8)`,
            // size 32, alignment 16) keeps that alignment; on a typedef, GCC's `aligned` may lower it.
            let aligned = if r["align"] != r["size"] { format!(", __aligned__ ({})", r["align"]) } else { String::new() };
            vec![format!("typedef {elem} {name} __attribute__ ((__vector_size__ ({}){aligned}));", r["size"])]
        } else if scalar(&cxx) || scalar(cxx.replace("volatile", "").replace("const", "").trim()) {
            scalar_typedef(name, &cxx)
        } else if cxx.ends_with(']') && !cxx.contains('(') {
            // An array type (`elf_gregset_t` is `unsigned long long [27]`; `jmp_buf` an array of one structure).
            let i = cxx.find('[').unwrap_or(0);
            let elem = cxx[..i].trim();
            if elem == "__va_list_tag" {
                // The compiler's `va_list` (psABI 3.5.7: an array of one `__va_list_tag`).
                vec![format!("typedef __builtin_va_list {name};")]
            } else if let Some(kind) = ["struct", "union"].into_iter().find(|k| self.tag_known(k, elem)) {
                self.tag(elem, kind);
                vec![format!("typedef {kind} {elem} {name}{};", &cxx[i..])]
            } else {
                vec![format!("typedef {elem} {name}{};", &cxx[i..])]
            }
        } else if let Some(open) = cxx.find('(') {
            // A function or function-pointer type (`int (*)(void const*, void const*)` or `int (void*)`).
            let (ret, rest) = cxx.split_at(open);
            let args = self.type_words(rest);
            let ret = self.type_words(ret);
            match args.strip_prefix("(*)") {
                Some(a) => vec![format!("typedef {} (*{name}){a};", ret.trim_end())],
                None => vec![format!("typedef {} {name}{args};", ret.trim_end())],
            }
        } else if name == "__gwchar_t" {
            // C 7.8.2.3 (see resolve()): the compiler's wchar_t type in C, wchar_t itself in C++ (features.h).
            vec![format!("typedef __NIJI_WCHAR {name};")]
        } else if let Some(kind) = ["struct", "union"].into_iter().find(|k| (cxx == name || cxx.is_empty()) && self.t.typedefs.contains_key(&(k.to_string(), name.to_string()))) {
            // The typedef and its tag share the name (`typedef struct ucontext_t {..} ucontext_t`): C++ has one class
            // of that name, so the typedef names the tag.
            self.tag(name, kind);
            vec![format!("typedef {kind} {name} {name};")]
        } else if let Some(body) = (cxx == name || cxx.is_empty()).then(|| self.typedef_enum_body(name)).flatten() {
            // An enumeration without a tag (enumerators.tsv `typedef NAME`): `typedef enum { ... } NAME;`.
            body
        } else if cxx == name || cxx.is_empty() {
            match self.aggregate(name) {
                Some(a) => {
                    self.emit_nested(a.nested);
                    if a.td_attrs.is_empty() && a.attrs.is_empty() && self.union_tag(name) {
                        // A union the program may name as `union N` as well as `N` (C 6.7.2.3): the tag carries the
                        // members, so C++ sees a union of that name, not an unnamed union named for linkage. A union
                        // with attributes (the transparent unions of <sys/socket.h>) stays unnamed.
                        [vec![format!("union {name} {{")], a.lines, vec!["};".into(), format!("typedef union {name} {name};")]].concat()
                    } else {
                        [vec![format!("typedef {}{} {{", a.kw, a.attrs)], a.lines, vec![format!("}} {name}{};", a.td_attrs)]].concat()
                    }
                }
                // No size: an incomplete type the program only points to.
                None if r["size"].is_empty() => vec![format!("typedef struct {name} {name};")],
                None => vec![format!("typedef {} {name};", opaque("struct"))],
            }
        } else if self.t.typedefs.contains_key(&("typedef".to_string(), cxx.clone())) {
            // Named for linkage by another typedef (C++ mangles through it): that one comes first.
            self.typedef(&cxx);
            vec![format!("typedef {cxx} {name};")]
        } else if self.t.enums.contains_key(&format!("enum {cxx}")) {
            // An enumeration named for linkage by its tag (`ns_type` is `enum __ns_type`, whose members are
            // enumerators.tsv rows): the whole enumeration under its tag's guard, then the typedef
            // (HEADERS-ENUM-FOLLOWUPS; before, a structure of the enumeration's size).
            self.tag(&cxx, "enum");
            vec![format!("typedef enum {cxx} {name};")]
        } else if !cxx.chars().all(|c| c.is_alphanumeric() || c == '_') {
            // A pointer to a structure (`locale_t` is `struct __locale_struct *`): the tag stays incomplete.
            vec![format!("typedef struct {} {name};", cxx.replace('*', " *"))]
        } else if cxx == "_IO_FILE" && !self.t.vis.iter().any(|v| v["header"] == self.header && v["name"] == cxx && v["kind"] == "struct") {
            // `FILE` named by a header that does not show the tag (`wchar.h`; `stdio.h` defines `struct _IO_FILE`)
            // only declares the tag: visibility.tsv has the structure incomplete there.
            [c_only_tags("#  ", vec![format!("struct {cxx};")]), vec![format!("typedef struct {cxx} {name};")]].concat()
        } else {
            // The structure or union is named for linkage by `cxx` (`fpos_t` is `struct _G_fpos_t`, `__sigval_t`
            // `union sigval`): defined here, under the guard its tag row (tag()) uses, so it is defined once.
            // Its members are layouts.tsv rows under the typedef's name, or under the tag's (`td_thrhandle_t` is
            // `struct td_thrhandle`, whose rows the tag keys).
            let a = self.aggregate(name).or_else(|| {
                let tag = ["struct", "union"].into_iter().map(|k| format!("{k} {cxx}")).find(|k| self.t.layouts.contains_key(k))?;
                self.aggregate(&tag)
            });
            let kind = ["union", "struct"].into_iter().find(|k| self.t.typedefs.contains_key(&(k.to_string(), cxx.clone()))).or(a.as_ref().map(|a| a.kw)).unwrap_or("struct");
            // Where this header shows the tag in fewer configurations than the typedef (`union sigval` beside
            // `__sigval_t` in sys/pidfd.h), the tag belongs to the program outside its condition (C 7.1.3): there the
            // typedef names an untagged aggregate of the same members.
            let narrow = self.narrower_tag(("typedef", name), (kind, &cxx));
            let mut td = String::new();
            let mut untagged = Vec::new();
            let def = match a {
                Some(a) => {
                    self.emit_nested(a.nested);
                    td = a.td_attrs;
                    if narrow.is_some() {
                        untagged = [vec![format!("typedef {kind}{} {{", a.attrs)], a.lines.clone(), vec![format!("}} {name}{td};")]].concat();
                    }
                    [vec![format!("{kind}{} {cxx} {{", a.attrs)], a.lines, vec!["};".into()]].concat()
                }
                // No size: an incomplete type the program only points to (`DIR` is `struct __dirstream`).
                None if r["size"].is_empty() => vec![format!("{kind} {cxx};")],
                None => vec![format!("{};", opaque(&format!("{kind} {cxx}")))],
            };
            match narrow.filter(|_| !untagged.is_empty()) {
                Some(c) => {
                    self.out.push(format!("# if {c}"));
                    self.guard(&format!("{kind}_{cxx}"), def);
                    self.out.push("# endif".into());
                    [vec![format!("#  if {c}"), format!("typedef {kind} {cxx} {name}{td};"), "#  else".into()], untagged, vec!["#  endif".into()]].concat()
                }
                None => {
                    self.guard(&format!("{kind}_{cxx}"), def);
                    vec![format!("typedef {kind} {cxx} {name}{td};")]
                }
            }
        };
        let body = match self.pointer_form(name) {
            Some((c, m)) => [vec![format!("#  if {c}")], body, vec!["#  else".into(), format!("#   define {name} {m}"), "#  endif".into()]].concat(),
            None => body,
        };
        self.guard(name, body);
    }

    /// A transparent union (layouts.tsv) that this header shows as a macro in other configurations (visibility.tsv:
    /// `__SOCKADDR_ARG` is the union in C with `_GNU_SOURCE`, a macro otherwise and in C++): the typedef's condition and the macro's
    /// expansion, a pointer of the union's first member type (a `__restrict` one where the head row says
    /// `restrict`), the type a transparent union argument is passed as (GCC manual, transparent_union).
    fn pointer_form(&mut self, name: &str) -> Option<(String, String)> {
        let rows = self.t.layouts.get(name)?;
        let head = rows.iter().find(|r| r["member"].is_empty());
        if !aggregates::transparent_union(head) {
            return None;
        }
        let first = rows.iter().find(|r| !r["member"].is_empty())?["member_type"].trim_end().to_string();
        let restrict = head.is_some_and(|r| r["bitfield"].split_whitespace().any(|w| w == "restrict"));
        let m = if restrict { format!("{first}__restrict") } else { first };
        if self.rows(name).iter().any(|r| r["kind"] == "macro") {
            return Some((self.cond(name, Some("typedef")), m));
        }
        // No row of this header (the rows test's placement-independent unit): each form in the one language that
        // has it, the union in (GNU) C, the pointer in C++.
        Some(("!defined __cplusplus".into(), m))
    }

    /// The C++ form of a `typedefs.tsv` typedef, or an error.
    pub(super) fn cxx(&self, name: &str) -> Option<String> {
        self.t.typedefs.get(&("typedef".to_string(), name.to_string())).map(|r| r["cxx"].clone())
    }
}

/// The headers whose size_t, ptrdiff_t and wchar_t come from the compiler's <stddef.h>: the files gcc's fixincludes
/// `gnu_types` fix tests for a typedef of one of the three (fixincludes/inclhack.def, gcc 14; the libniji headers of
/// that name). Elsewhere the typedef stays.
const COMPILER_STDDEF_HEADERS: &[&str] = &["stdlib.h", "unistd.h", "sys/types.h", "sys/stdtypes.h", "memory.h", "stddef.h"];

/// A scalar typedef: the compiler's own type where it predefines one (`compiler_type`), so a program built for another
/// data model (`-m32`) sees the type its compiler's <stddef.h> and <stdint.h> use; typedefs.tsv's spelling, the same
/// type on x86-64, where it does not (D-X.290).
fn scalar_typedef(name: &str, cxx: &str) -> Vec<String> {
    let spelled = format!("typedef {} {name};", cxx.replace('*', " *"));
    match compiler_type(name) {
        Some(m) => {
            vec![format!("#  ifdef {m}"), format!("typedef {m} {name};"), "#  else".into(), spelled, "#  endif".into()]
        }
        None => vec![spelled],
    }
}

/// The compiler's predefined macro for a typedef whose type is the data model's, not a libc choice (GCC manual,
/// "Common Predefined Macros"; clang defines the same names): the width-named integers, the pointer- and size-wide
/// ones and wint_t. `ssize_t` is the signed type of size_t's width, which is ptrdiff_t's on every data model of the
/// x86 psABIs (LP64, ILP32, x32). Not here: the `fast` types and sig_atomic_t, which the libc's ABI fixes (clang and
/// gcc disagree on int_fast16_t for x86-64), and the file-offset types, which depend on _FILE_OFFSET_BITS.
fn compiler_type(name: &str) -> Option<String> {
    let n = name.strip_prefix("__").unwrap_or(name);
    let m = match n {
        "size_t" if n == name => "SIZE",
        "ssize_t" => "PTRDIFF",
        "intptr_t" => "INTPTR",
        "uintptr_t" if n == name => "UINTPTR",
        "intmax_t" => "INTMAX",
        "uintmax_t" => "UINTMAX",
        "wint_t" if n == name => "WINT",
        "quad_t" if n != name => "INT64",
        "u_quad_t" if n != name => "UINT64",
        _ => {
            let core = n.strip_suffix("_t")?;
            let (u, rest) = core.strip_prefix('u').map_or(("", core), |r| ("U", r));
            let rest = rest.strip_prefix("int")?;
            let (least, bits) = rest.strip_prefix("_least").map_or(("", rest), |b| ("_LEAST", b));
            if !matches!(bits, "8" | "16" | "32" | "64") {
                return None;
            }
            return Some(format!("__{u}INT{least}{bits}_TYPE__"));
        }
    };
    Some(format!("__{m}_TYPE__"))
}
