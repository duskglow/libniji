//! D-X.244: the release `libc.so.6` reads its own Rust statics directly, never through the GOT.
//!
//! A data load through the GOT is `mov sym@GOTPCREL(%rip), %reg` and then the access; once the linker relaxes it, it
//! is `lea sym(%rip), %reg` and then the access: one instruction more than `mov sym(%rip)`. In the `release` profile
//! (fat LTO, one codegen unit) every Rust static the library does not export is internal, so the compiler addresses
//! it directly. The `fast` tool profile (thin LTO, 16 units) reaches another unit's statics through the GOT, and
//! stable rustc has no flag that changes that, so this check runs on release builds only.
//!
//! The check reads the GOT relocations of the archive `libc.so.6` is linked from and types each target from the
//! linked library's own symbol table, which holds the names of every link input (the archive, the assembly and C
//! side objects, `libgcc`) and the linker's, except definitions the link dropped as unused; those are typed from
//! the archive. A target that is not a function and not exported by `libc.so.6` must name an object of
//! [`ALLOWED`]. A Rust-mangled (`_R`) target is never allowed. Exported data
//! stays GOT-indirect on purpose: a program's copy relocation of `stdout`, `environ` or `__libc_single_threaded`
//! makes its copy the one the library must use. A GOT call or jump is relaxed to `addr32 call`, no instruction
//! more, so functions are not counted.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The non-exported data the release library may reach through the GOT, by reason. Each is defined outside Rust
/// (in C, in assembly or by the linker) or is a weak reference the link may leave undefined; Rust names such an
/// object through an `extern` declaration and C through a weak one, and both reach it through the GOT.
pub const ALLOWED: &[(&str, &[&str])] = &[
    (
        "CPU dispatch words: written once by cpu::init_with, read when a kernel is resolved and once per large copy or fill (the assembly kernels read them directly)",
        &[
            "niji_machine_avx2",
            "niji_machine_cmp_long",
            "niji_machine_cmp_low",
            "niji_machine_cmp_mid",
            "niji_machine_cmp_sse",
            "niji_machine_cmp_sse_null",
            "niji_machine_cmp_wide",
            "niji_machine_move_long",
            "niji_machine_move_span",
            "niji_machine_set_mid",
            "niji_machine_fold_limit",
            "niji_machine_fill_erms_from",
            "niji_machine_fill_gap_from",
            "niji_machine_fill_gap_to",
            "niji_machine_chr_limit",
        ],
    ),
    ("process and thread flags read by the assembly fast paths: written at start-up, on the first cancellation or first aio request, read by Rust on those slow paths only", &["niji_machine_owned", "niji_machine_cancel_live", "niji_machine_aio_used"]),
    ("start-up words: read once per process or per thread start", &["__libc_stack_end", "__rseq_offset", "__rseq_size"]),
    ("the initial thread's resolver state: read by the resolver entries, whose cost is the lookup", &["_res"]),
    ("the classified pages (an assembly label): their address is taken by the pagemap guard", &["niji_classed_page0"]),
    ("the image bounds: their address is taken by the start-up relocator, by backtrace and by the caller-allocation check", &["__ehdr_start", "_end"]),
    (
        "weak references to what a static link defines (the constructor and destructor lists, `_init`, `_fini`, the IRELATIVE relocations, the unwind tables): their address is taken, and tested for 0, once at start-up or exit or by backtrace",
        &[
            "__preinit_array_start",
            "__preinit_array_end",
            "__init_array_start",
            "__init_array_end",
            "__fini_array_start",
            "__fini_array_end",
            "_init",
            "_fini",
            "__rela_iplt_start",
            "__rela_iplt_end",
            "niji_eh_frame_start",
        ],
    ),
];

const GOT: [&str; 3] = ["R_X86_64_GOTPCREL", "R_X86_64_GOTPCRELX", "R_X86_64_REX_GOTPCRELX"];

/// What a passing check counted.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// GOT loads of exported data (kept for copy relocations).
    pub exported: usize,
    /// GOT loads of [`ALLOWED`] objects.
    pub allowed: usize,
}

/// The check on the archive `libc.so.6` was linked from and the linked object.
pub fn check(archive: &Path, so: &Path) -> Result<Counts, String> {
    let text = |args: &[&str], f: &Path| -> Result<String, String> {
        let o = crate::so::command("readelf").args(args).arg(f).output().map_err(|e| format!("readelf: {e}"))?;
        if !o.status.success() {
            return Err(format!("readelf {args:?} {} failed", f.display()));
        }
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    errors(&text(&["-rW"], archive)?, &text(&["-sW"], archive)?, &text(&["-sW"], so)?).map_err(|e| format!("{}: {e} (xtask/src/gotdata.rs, D-X.244)", so.display()))
}

/// The defined symbols of `readelf -sW` text as `(table, name, is a function)`, the name with any `@version` cut.
fn defined(text: &str) -> impl Iterator<Item = (&str, &str, bool)> {
    let mut table = "";
    text.lines().filter_map(move |l| {
        if let Some(rest) = l.strip_prefix("Symbol table '") {
            table = rest.split('\'').next().unwrap_or("");
            return None;
        }
        // `Num: Value Size Type Bind Vis Ndx Name`
        let f: Vec<&str> = l.split_whitespace().collect();
        let keep = f.len() >= 8 && f[0].ends_with(':') && f[6] != "UND" && !matches!(f[3], "SECTION" | "FILE");
        keep.then(|| (table, f[7].split('@').next().unwrap_or(""), matches!(f[3], "FUNC" | "IFUNC")))
    })
}

/// A name counts as a function only when every definition of it is one (a local of another type may share it).
fn note<'a>(map: &mut BTreeMap<&'a str, bool>, name: &'a str, function: bool) {
    *map.entry(name).or_insert(true) &= function;
}

/// [`check`] on `readelf -rW` and `readelf -sW` text of the archive and `readelf -sW` text (`.dynsym` and `.symtab`)
/// of the library. A target is typed from the library's `.symtab`; one absent there is an archive definition the
/// link dropped with every reference to it (`--gc-sections`), typed from the archive, or is undefined (data).
pub fn errors(relocs: &str, archive_syms: &str, so_syms: &str) -> Result<Counts, String> {
    if !so_syms.contains("Symbol table '.symtab'") {
        return Err("no .symtab: the check types GOT targets from the linked library's own symbol table, so it needs an unstripped library".into());
    }
    let (mut exported, mut function, mut dropped) = (BTreeSet::<&str>::new(), BTreeMap::<&str, bool>::new(), BTreeMap::<&str, bool>::new());
    for (table, name, is_fn) in defined(so_syms) {
        match table {
            ".dynsym" => {
                exported.insert(name);
            }
            ".symtab" => note(&mut function, name, is_fn),
            _ => {}
        }
    }
    for (_, name, is_fn) in defined(archive_syms).filter(|(_, name, _)| !function.contains_key(name)) {
        note(&mut dropped, name, is_fn);
    }
    let allowed: BTreeSet<&str> = ALLOWED.iter().flat_map(|(_, names)| names.iter().copied()).collect();
    let (mut counts, mut bad) = (Counts::default(), BTreeMap::<&str, usize>::new());
    for l in relocs.lines() {
        let mut f = l.split_whitespace();
        let (Some(ty), Some(name)) = (f.nth(2), f.nth(1)) else { continue };
        if !GOT.contains(&ty) || function.get(name).or_else(|| dropped.get(name)) == Some(&true) {
            continue;
        }
        if exported.contains(name) {
            counts.exported += 1;
        } else if !name.starts_with("_R") && allowed.contains(name) {
            counts.allowed += 1;
        } else {
            *bad.entry(name).or_default() += 1;
        }
    }
    if !bad.is_empty() {
        let list: Vec<String> = bad.iter().take(10).map(|(n, c)| format!("{n} ({c})")).collect();
        return Err(format!(
            "{} GOT loads of {} non-exported targets not typed as functions, each one instruction more than a direct read: {}{}; a Rust static is read directly in the release profile, so its GOT form means the profile or the item's linkage changed; a C, assembly or linker object needs a row in ALLOWED with its reason; an assembly function needs `.type <name>, @function`",
            bad.values().sum::<usize>(),
            bad.len(),
            list.join(", "),
            if bad.len() > 10 { ", ..." } else { "" }
        ));
    }
    // The library reads exported data (`environ`, `stdout`) through the GOT: none seen means the input was not read.
    if counts.exported == 0 {
        return Err("no GOT load of exported data found: the relocation or symbol text was not read".into());
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;


    // no spec clause: build tooling (D-X.244).
    const HEAD: &str = "   Num:    Value          Size Type    Bind   Vis      Ndx Name\n";
    const DYN: &str = "Symbol table '.dynsym' contains 2 entries:\n     1: 0000000000001000     8 OBJECT  GLOBAL DEFAULT   20 environ@@GLIBC_2.2.5\n";
    // `niji_machine_unwind_force` stands for a function of a side object (assembly, C or libgcc): not in the archive.
    const SYMTAB: &str = "Symbol table '.symtab' contains 9 entries:\n     1: 0000000000002000     8 OBJECT  LOCAL  DEFAULT   22 _RNvNtCs1_4niji4heap5DEBUG\n     2: 0000000000003000    16 FUNC    LOCAL  DEFAULT   10 _RNvNtCs1_4niji4heap5alloc\n     3: 0000000000002008     1 OBJECT  LOCAL  DEFAULT   22 niji_machine_avx2\n     4: 0000000000002009     1 OBJECT  LOCAL  DEFAULT   22 niji_new_word\n     5: 0000000000003010     3 FUNC    LOCAL  DEFAULT   10 niji_machine_unwind_force\n     6: 0000000000002010     8 OBJECT  LOCAL  DEFAULT   22 niji_twice\n     7: 0000000000003020     8 FUNC    LOCAL  DEFAULT   10 niji_twice\n     8: 0000000000001000     8 OBJECT  GLOBAL DEFAULT   20 environ@@GLIBC_2.2.5\n";

    // The archive's own table: `___adddf3` and `DEAD` are definitions the link dropped (absent from SYMTAB).
    const ARCHIVE: &str = "File: libc-so-input.a(lib.o)\n\nSymbol table '.symtab' contains 6 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000000000    16 FUNC    LOCAL  DEFAULT    2 _RNvNtCs1_4niji4heap5alloc\n     2: 0000000000000000   638 FUNC    GLOBAL HIDDEN     9 _RNvNtCs1_17compiler_builtins5float8___adddf3\n     3: 0000000000000000     8 OBJECT  LOCAL  DEFAULT    5 _RNvNtCs1_4niji4heap4DEAD\n     4: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND niji_machine_unwind_force\n     5: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND _RNvNtCs1_17compiler_builtins5float8___adddf3\n";

    fn so() -> String {
        [DYN, HEAD, "\n", SYMTAB, HEAD].concat()
    }

    fn reloc(ty: &str, sym: &str) -> String {
        format!("File: libc-so-input.a(lib.o)\n000000000000001c  0000000400000029 {ty} 0000000000000000 {sym} - 4\n")
    }

    #[test]
    fn exported_data_and_allowed_objects_pass_and_are_counted() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_REX_GOTPCRELX", "niji_machine_avx2"), reloc("R_X86_64_GOTPCRELX", "_RNvNtCs1_4niji4heap5alloc")].concat();
        assert_eq!(errors(&r, ARCHIVE, &so()), Ok(Counts { exported: 1, allowed: 1 }));
    }

    #[test]
    fn a_function_defined_outside_the_archive_passes_unlisted() {
        assert!(!ALLOWED.iter().any(|(_, names)| names.contains(&"niji_machine_unwind_force")));
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_GOTPCRELX", "niji_machine_unwind_force")].concat();
        assert_eq!(errors(&r, ARCHIVE, &so()), Ok(Counts { exported: 1, allowed: 0 }));
    }

    #[test]
    fn a_function_the_link_dropped_is_typed_from_the_archive() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_GOTPCRELX", "_RNvNtCs1_17compiler_builtins5float8___adddf3")].concat();
        assert_eq!(errors(&r, ARCHIVE, &so()), Ok(Counts { exported: 1, allowed: 0 }));
    }

    #[test]
    fn a_rust_static_the_link_dropped_is_still_data() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_REX_GOTPCRELX", "_RNvNtCs1_4niji4heap4DEAD")].concat();
        let e = errors(&r, ARCHIVE, &so()).unwrap_err();
        assert!(e.contains("_RNvNtCs1_4niji4heap4DEAD (1)"), "{e}");
    }

    #[test]
    fn a_name_with_a_data_definition_is_data() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_REX_GOTPCRELX", "niji_twice")].concat();
        let e = errors(&r, ARCHIVE, &so()).unwrap_err();
        assert!(e.contains("niji_twice (1)"), "{e}");
    }

    #[test]
    fn a_rust_static_through_the_got_fails() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_REX_GOTPCRELX", "_RNvNtCs1_4niji4heap5DEBUG")].concat();
        let e = errors(&r, ARCHIVE, &so()).unwrap_err();
        assert!(e.contains("_RNvNtCs1_4niji4heap5DEBUG (1)"), "{e}");
    }

    #[test]
    fn no_allowed_name_is_rust_mangled() {
        assert!(ALLOWED.iter().flat_map(|(_, names)| names.iter()).all(|n| !n.starts_with("_R")));
    }

    #[test]
    fn an_unlisted_c_object_through_the_got_fails() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_GOTPCREL", "niji_new_word")].concat();
        assert!(errors(&r, ARCHIVE, &so()).unwrap_err().contains("niji_new_word (1)"));
    }

    #[test]
    fn a_library_without_symtab_fails() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_GOTPCRELX", "niji_machine_unwind_force")].concat();
        let e = errors(&r, ARCHIVE, &[DYN, HEAD].concat()).unwrap_err();
        assert!(e.contains("no .symtab"), "{e}");
    }

    #[test]
    fn input_without_exported_data_loads_fails() {
        assert!(errors(&reloc("R_X86_64_REX_GOTPCRELX", "niji_machine_avx2"), ARCHIVE, &so()).unwrap_err().contains("not read"));
    }
}
