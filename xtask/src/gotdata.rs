//! D-X.244: the release `libc.so.6` reads its own Rust statics directly, never through the GOT.
//!
//! A data load through the GOT is `mov sym@GOTPCREL(%rip), %reg` and then the access; once the linker relaxes it, it
//! is `lea sym(%rip), %reg` and then the access: one instruction more than `mov sym(%rip)`. In the `release` profile
//! (fat LTO, one codegen unit) every Rust static the library does not export is internal, so the compiler addresses
//! it directly. The `fast` tool profile (thin LTO, 16 units) reaches another unit's statics through the GOT, and
//! stable rustc has no flag that changes that, so this check runs on release builds only.
//!
//! The check reads the GOT relocations of the archive `libc.so.6` is linked from. Each one whose target is not a
//! function and not exported by `libc.so.6` must name an object of [`ALLOWED`]. A Rust-mangled (`_R`) target is
//! never allowed. Exported data stays GOT-indirect on purpose: a program's copy relocation of `stdout`, `environ`
//! or `__libc_single_threaded` makes its copy the one the library must use.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// The non-exported data the release library may reach through the GOT, by reason. Each is defined in C,
/// assembly or by the linker, so the Rust side names it through an `extern` declaration, which stable rustc
/// always addresses through the GOT.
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
            "niji_machine_chr_limit",
        ],
    ),
    ("process and thread flags read by the assembly fast paths: written at start-up, on the first cancellation or first aio request, read by Rust on those slow paths only", &["niji_machine_owned", "niji_machine_cancel_live", "niji_machine_aio_used"]),
    ("start-up words: read once per process or per thread start", &["__libc_stack_end", "__rseq_offset", "__rseq_size"]),
    ("the initial thread's resolver state: read by the resolver entries, whose cost is the lookup", &["_res"]),
    ("the classified pages (an assembly label): their address is taken by the pagemap guard", &["niji_classed_page0"]),
    (
        "linker-defined bounds and the unwinder entries: their address is taken at start-up, by backtrace or by cancellation unwinding",
        &[
            "__ehdr_start",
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
            "_end",
            "niji_eh_frame_start",
            "niji_machine_unwind_force",
            "niji_machine_unwind_get_cfa",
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
        let o = Command::new("readelf").args(args).arg(f).output().map_err(|e| format!("readelf: {e}"))?;
        if !o.status.success() {
            return Err(format!("readelf {args:?} {} failed", f.display()));
        }
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    errors(&text(&["-rW"], archive)?, &text(&["-sW"], archive)?, &text(&["--dyn-syms", "-W"], so)?).map_err(|e| format!("{}: {e} (xtask/src/gotdata.rs, D-X.244)", so.display()))
}

/// [`check`] on `readelf -rW` and `readelf -sW` text of the archive and `readelf --dyn-syms -W` text of the library.
pub fn errors(relocs: &str, syms: &str, dynsyms: &str) -> Result<Counts, String> {
    let fields = |l: &str| l.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    let exported: BTreeSet<String> = dynsyms.lines().map(fields).filter(|f| f.len() >= 8 && f[0].ends_with(':') && f[6] != "UND").map(|f| f[7].split('@').next().unwrap_or("").to_string()).collect();
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    for f in syms.lines().map(fields).filter(|f| f.len() >= 8 && f[0].ends_with(':') && f[6] != "UND" && f[3] != "SECTION") {
        types.entry(f[7].clone()).or_insert_with(|| f[3].clone());
    }
    let allowed: BTreeSet<&str> = ALLOWED.iter().flat_map(|(_, names)| names.iter().copied()).collect();
    let (mut counts, mut bad) = (Counts::default(), BTreeMap::<String, usize>::new());
    for f in relocs.lines().map(fields).filter(|f| f.len() >= 5 && GOT.contains(&f[2].as_str())) {
        let name = f[4].as_str();
        if matches!(types.get(name).map(String::as_str), Some("FUNC" | "IFUNC")) {
            continue;
        }
        if exported.contains(name) {
            counts.exported += 1;
        } else if !name.starts_with("_R") && allowed.contains(name) {
            counts.allowed += 1;
        } else {
            *bad.entry(name.to_string()).or_default() += 1;
        }
    }
    if !bad.is_empty() {
        let list: Vec<String> = bad.iter().take(10).map(|(n, c)| format!("{n} ({c})")).collect();
        return Err(format!(
            "{} GOT loads of {} non-exported data objects, each one instruction more than a direct read: {}{}; a Rust static is read directly in the release profile, so its GOT form means the profile or the item's linkage changed; a C, assembly or linker object needs a row in ALLOWED with its reason",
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
    const SYMS: &str = "File: libc-so-input.a(lib.o)\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000000000     8 OBJECT  LOCAL  DEFAULT    5 _RNvNtCs1_4niji4heap5DEBUG\n     2: 0000000000000000    16 FUNC    LOCAL  DEFAULT    2 _RNvNtCs1_4niji4heap5alloc\n     3: 0000000000000000     8 OBJECT  GLOBAL DEFAULT    5 environ\n     4: 0000000000000000     1 OBJECT  GLOBAL DEFAULT    5 niji_machine_avx2\n     5: 0000000000000000     1 OBJECT  GLOBAL DEFAULT    5 niji_new_word\n";
    const DYN: &str = "Symbol table '.dynsym' contains 2 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000001000     8 OBJECT  GLOBAL DEFAULT   20 environ@@GLIBC_2.2.5\n";

    fn reloc(ty: &str, sym: &str) -> String {
        format!("File: libc-so-input.a(lib.o)\n000000000000001c  0000000400000029 {ty} 0000000000000000 {sym} - 4\n")
    }

    #[test]
    fn exported_data_and_allowed_objects_pass_and_are_counted() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_REX_GOTPCRELX", "niji_machine_avx2"), reloc("R_X86_64_GOTPCRELX", "_RNvNtCs1_4niji4heap5alloc")].concat();
        assert_eq!(errors(&r, SYMS, DYN), Ok(Counts { exported: 1, allowed: 1 }));
    }

    #[test]
    fn a_rust_static_through_the_got_fails() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_REX_GOTPCRELX", "_RNvNtCs1_4niji4heap5DEBUG")].concat();
        let e = errors(&r, SYMS, DYN).unwrap_err();
        assert!(e.contains("_RNvNtCs1_4niji4heap5DEBUG (1)"), "{e}");
    }

    #[test]
    fn an_unlisted_c_object_through_the_got_fails() {
        let r = [reloc("R_X86_64_REX_GOTPCRELX", "environ"), reloc("R_X86_64_GOTPCREL", "niji_new_word")].concat();
        assert!(errors(&r, SYMS, DYN).unwrap_err().contains("niji_new_word (1)"));
    }

    #[test]
    fn input_without_exported_data_loads_fails() {
        assert!(errors(&reloc("R_X86_64_REX_GOTPCRELX", "niji_machine_avx2"), SYMS, DYN).unwrap_err().contains("not read"));
    }
}
