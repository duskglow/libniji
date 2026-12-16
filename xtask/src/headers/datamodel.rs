//! The data model (D-X.290): the tables are x86-64's (LP64). Where a type or a value is the data model's rather than a
//! libc ABI choice, the headers follow the compiler's model, so a 32-bit compile (`-m32`, `-mx32`) against them sees
//! one consistent ILP32 model: the typedefs take the compiler's predefined type ([`compiler_type`]), and the limits,
//! formats and constant macros have an ILP32 definition beside the tables' one ([`ilp32_value`], [`ilp32_intc`]),
//! chosen by the one switch [`ILP32`]. Under LP64 every definition is the tables' one, unchanged.
//!
//! Left on the tables' spelling on purpose (the libc ABI's `long` types, 4 bytes under ILP32 as on the i386 psABI):
//! the `fast` 16- and 32-bit types, `register_t`, `off_t`, `ino_t`, `time_t` and the other word-sized kernel and libc
//! types, `sig_atomic_t`; and every structure layout and ioctl number (x86-64's: libniji has no 32-bit library).

/// The preprocessor condition under which the compiler's data model is ILP32. gcc 13 and clang-19 define `__ILP32__`
/// under both `-m32` (i386) and `-mx32` (x32), and not under x86-64's LP64 (probed); a compiler that defines neither
/// gets the tables' x86-64 headers.
pub(crate) const ILP32: &str = "defined __ILP32__";

/// The compiler's predefined macro for a typedef whose type is the data model's, not a libc choice (GCC manual,
/// "Common Predefined Macros"; clang defines the same names): the width-named integers (with the BSD `u_intN_t` and
/// `quad_t` spellings), the pointer- and size-wide ones, wint_t, and the types that are 64 bits in every data model by
/// definition (the large-file `64` types, `loff_t`, at least 64 bits for `int_fast64_t` (C11 7.20.1.3), and ELF's
/// Xword, Sxword and 64-bit Addr, Off, Relr (gABI)). On x86-64 each macro is the typedefs.tsv type (header_checks/
/// compiler_types.py). `ssize_t` is the signed type of size_t's width, ptrdiff_t's on every x86 data model (LP64,
/// ILP32, x32). A `__` twin maps as its public name. Not here: the libc ABI's `long` types (module comment; clang and
/// gcc disagree on int_fast16_t for x86-64), 4 bytes under ILP32 as on i386.
pub(super) fn compiler_type(name: &str) -> Option<String> {
    let n = name.strip_prefix("__").unwrap_or(name);
    let m = match n {
        "size_t" => "SIZE",
        "ssize_t" => "PTRDIFF",
        "intptr_t" => "INTPTR",
        "uintptr_t" => "UINTPTR",
        "intmax_t" => "INTMAX",
        "uintmax_t" => "UINTMAX",
        "wint_t" => "WINT",
        "quad_t" | "off64_t" | "blkcnt64_t" | "loff_t" | "suseconds64_t" | "int_fast64_t" | "Elf32_Sxword"
        | "Elf64_Sxword" => "INT64",
        "u_quad_t" | "ino64_t" | "fsblkcnt64_t" | "fsfilcnt64_t" | "rlim64_t" | "uint_fast64_t" | "Elf32_Xword"
        | "Elf64_Xword" | "Elf64_Addr" | "Elf64_Off" | "Elf64_Relr" => "UINT64",
        _ => {
            let core = n.strip_suffix("_t")?;
            let (u, rest) = match core.strip_prefix("u_").or_else(|| core.strip_prefix('u')) {
                Some(r) => ("U", r),
                None => ("", core),
            };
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

/// The ILP32 value of a macro that the compiler's predefined macros give (the types that change width or type
/// with the model), by name. Widths are `sizeof * __CHAR_BIT__`: the `*_WIDTH__` macros are newer than those.
const COMPILER_VALUES: &[(&str, &str)] = &[
    ("INT64_MIN", "(-__INT64_MAX__ - 1)"),
    ("INT64_MAX", "__INT64_MAX__"),
    ("UINT64_MAX", "__UINT64_MAX__"),
    ("INT_LEAST64_MIN", "(-__INT_LEAST64_MAX__ - 1)"),
    ("INT_LEAST64_MAX", "__INT_LEAST64_MAX__"),
    ("UINT_LEAST64_MAX", "__UINT_LEAST64_MAX__"),
    ("INT_FAST64_MIN", "(-__INT64_MAX__ - 1)"),
    ("INT_FAST64_MAX", "__INT64_MAX__"),
    ("UINT_FAST64_MAX", "__UINT64_MAX__"),
    ("INTPTR_MIN", "(-__INTPTR_MAX__ - 1)"),
    ("INTPTR_MAX", "__INTPTR_MAX__"),
    ("UINTPTR_MAX", "__UINTPTR_MAX__"),
    ("INTMAX_MIN", "(-__INTMAX_MAX__ - 1)"),
    ("INTMAX_MAX", "__INTMAX_MAX__"),
    ("UINTMAX_MAX", "__UINTMAX_MAX__"),
    ("PTRDIFF_MIN", "(-__PTRDIFF_MAX__ - 1)"),
    ("PTRDIFF_MAX", "__PTRDIFF_MAX__"),
    ("SIZE_MAX", "__SIZE_MAX__"),
    ("SSIZE_MAX", "__PTRDIFF_MAX__"),
    // wchar_t is the compiler's (`long` under gcc -m32, `int` under clang -m32); clang has no __WCHAR_MIN__.
    ("WCHAR_MIN", "(-__WCHAR_MAX__ - 1)"),
    ("WCHAR_MAX", "__WCHAR_MAX__"),
    ("INTPTR_WIDTH", "(__SIZEOF_POINTER__ * __CHAR_BIT__)"),
    ("UINTPTR_WIDTH", "(__SIZEOF_POINTER__ * __CHAR_BIT__)"),
    ("PTRDIFF_WIDTH", "(__SIZEOF_PTRDIFF_T__ * __CHAR_BIT__)"),
    ("SIZE_WIDTH", "(__SIZEOF_SIZE_T__ * __CHAR_BIT__)"),
    ("INT_FAST16_WIDTH", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("UINT_FAST16_WIDTH", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("INT_FAST32_WIDTH", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("UINT_FAST32_WIDTH", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("LONG_BIT", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("LONG_WIDTH", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("ULONG_WIDTH", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("LONGBITS", "(__SIZEOF_LONG__ * __CHAR_BIT__)"),
    ("PTRBITS", "(__SIZEOF_POINTER__ * __CHAR_BIT__)"),
];

/// The ILP32 value of `name` from the compiler's predefined macros, where [`COMPILER_VALUES`] names one.
pub(super) fn compiler_value(name: &str) -> Option<&'static str> {
    COMPILER_VALUES.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// The ILP32 definition of a macro whose macros.tsv value (type `ty`, x86-64's) is LP64's, or None where the value
/// is the same in both models. By name ([`COMPILER_VALUES`]); a `PRI`/`SCN` format of a type that is `long long`
/// (64-bit, greatest-width) or `int` (pointer-wide) under ILP32; else a `long` or `unsigned long` value outside the
/// 32-bit type by its macro-models.tsv `width`: `long` is LONG_MIN, LONG_MAX or the sign-extended 32-bit value
/// (ULONG_MAX, `~4095UL`), `64` keeps the value as `long long`; a wide value without a row is an error.
pub(super) fn ilp32_value(name: &str, ty: &str, value: &str, width: Option<&str>) -> Result<Option<String>, String> {
    if let Some(v) = compiler_value(name) {
        return Ok(Some(v.to_string()));
    }
    if let Some(rest) = name.strip_prefix("PRI").or_else(|| name.strip_prefix("SCN")) {
        let mut cs = rest.chars();
        let (Some(c), kind) = (cs.next(), cs.as_str()) else { return Ok(None) };
        let modifier = match kind {
            "64" | "LEAST64" | "FAST64" | "MAX" => "ll",
            "PTR" => "",
            _ => return Ok(None),
        };
        if value != format!("\"l{c}\"") {
            return Err(format!("{name}: the LP64 format {value} is not \"l{c}\""));
        }
        return Ok(Some(format!("\"{modifier}{c}\"")));
    }
    let bad = || Err(format!("{name}: no ILP32 form for the {ty} value {value} (macro-models.tsv width {width:?})"));
    match (ty, width) {
        ("long", _) if value.parse::<i64>().is_ok_and(|v| i32::try_from(v).is_ok()) => Ok(None),
        ("unsigned long", _) if value.parse::<u64>().is_ok_and(|v| u32::try_from(v).is_ok()) => Ok(None),
        ("long" | "unsigned long", None) => bad(),
        ("long", Some("64")) => match value.parse::<i64>() {
            Ok(i64::MIN) => Ok(Some("(-9223372036854775807LL - 1)".into())),
            Ok(v) => Ok(Some(format!("{v}LL"))),
            _ => bad(),
        },
        ("unsigned long", Some("64")) => value.parse::<u64>().map_or_else(|_| bad(), |v| Ok(Some(format!("{v}ULL")))),
        ("long", Some("long")) => match value.parse::<i64>() {
            Ok(i64::MAX) => Ok(Some("__LONG_MAX__".into())),
            Ok(i64::MIN) => Ok(Some("(-__LONG_MAX__ - 1L)".into())),
            _ => bad(),
        },
        ("unsigned long", Some("long")) => match value.parse::<u64>() {
            Ok(u64::MAX) => Ok(Some("(__LONG_MAX__ * 2UL + 1UL)".into())),
            Ok(v) if i32::try_from(v as i64).is_ok() => Ok(Some(format!("{}UL", v as u32))),
            _ => bad(),
        },
        ("long" | "unsigned long", _) => bad(),
        _ => Ok(None),
    }
}

/// The ILP32 body of an integer-constant macro (C 7.20.4) whose least-width or greatest-width type is `long long`
/// under ILP32 (the compiler's `__INT_LEAST64_TYPE__` and `__INTMAX_TYPE__`, gcc 13 and clang-19).
pub(super) fn ilp32_intc(name: &str) -> Option<&'static str> {
    match name {
        "INT64_C" | "INTMAX_C" => Some("c ## LL"),
        "UINT64_C" | "UINTMAX_C" => Some("c ## ULL"),
        _ => None,
    }
}

/// The lines defining `name` (`head` is `name` or `name(c)`) as `lp64`, and as `ilp32` under [`ILP32`] when given:
/// unconditionally where the definition replaces a program's (`redefined`), else under `#ifndef name`.
pub(super) fn define(name: &str, head: &str, lp64: &str, ilp32: Option<&str>, redefined: bool) -> Vec<String> {
    let body = match ilp32 {
        None => vec![format!("define {head} {lp64}")],
        Some(i) => {
            let (ilp32, lp64) = (format!(" define {head} {i}"), format!(" define {head} {lp64}"));
            vec![format!("if {ILP32}"), ilp32, "else".into(), lp64, "endif".into()]
        }
    };
    if redefined {
        body.into_iter().map(|l| format!("# {l}")).collect()
    } else {
        let mut out = vec![format!("# ifndef {name}")];
        out.extend(body.into_iter().map(|l| format!("#  {l}")));
        out.push("# endif".into());
        out
    }
}
