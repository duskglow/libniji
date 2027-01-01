//! End-to-end `ld.so` tests for exported definitions with `versym` index 0 (`VER_NDX_LOCAL`),
//! matching the ELF layout emitted by TinyCC (`tcc 0.9.27`, GitHub issue #67;
//! spec/behaviour/dynlink.md "Symbol binding").
//!
//! 1. An `ET_EXEC` with `DT_HASH` (and `DT_GNU_HASH` variant), `DT_VERSYM`, `DT_VERNEED`, no
//!    `DT_VERDEF`, an exported `GLOBAL DEFAULT` `main` whose `versym[main]` is `0` (or `0x8000`),
//!    and an `R_X86_64_GLOB_DAT` relocation referencing `main`: `ld.so` resolves `main` and exits 0.
//! 2. `ET_DYN` objects (both without and with `DT_VERDEF`) whose exported definitions carry
//!    `versym` `0`, `0x8000`, and `0x8001`: `dlsym` and both unversioned and versioned relocations
//!    resolve them as base definitions, `dlvsym` rejects them, and `STB_LOCAL` definitions remain
//!    rejected.
//!
//! Trace: s27_1_g_0 (symbol resolution and version matching), s27_1_c_3 (`dlsym` and `dlvsym`).
//! Needs `cargo xtask so` and a C compiler (else SKIP).
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::expect_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use niji_ld::arch::{Arch, Native};
use niji_ld::elf::{dt, et, pt, Elf, Sym, RELA_SIZE, SHN_UNDEF, STB_GLOBAL, STV_DEFAULT};

/// `R_X86_64_GLOB_DAT` relocation type (x86-64 psABI).
const R_X86_64_GLOB_DAT: u32 = 6;

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The products a corpus program links against.
struct Kit {
    d: PathBuf,
    ld: PathBuf,
    libc: PathBuf,
    crt1: PathBuf,
}

/// Scratch directory `tag`, `ld.so`, `libc.so.6` without `DT_SONAME` (linked by path), and
/// `niji-crt1.o`, or `None` with the skip reason printed.
fn setup(tag: &str) -> Option<Kit> {
    if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no system C compiler to build the corpus");
        return None;
    }
    let lib = target().join("niji");
    let ld = lib.join(Native::INTERP);
    if !ld.exists() || !lib.join("libc.so.6").exists() || !lib.join("niji-crt1.o").exists() {
        eprintln!("SKIP: ld.so, libc.so.6 or niji-crt1.o not built (run cargo xtask so)");
        return None;
    }
    let d = target().join(format!("ld-tcc-versym-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let d = std::fs::canonicalize(d).unwrap();
    let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
    let elf = Elf::parse::<Native>(&so).unwrap();
    let dynph = elf.find(pt::DYNAMIC).unwrap();
    let (off, len) = (usize::try_from(dynph.offset).unwrap(), usize::try_from(dynph.filesz).unwrap());
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let libc = d.join("libc-dl.so");
    std::fs::write(&libc, &so).unwrap();
    Some(Kit { d, ld, libc, crt1: lib.join("niji-crt1.o") })
}

fn cc(dir: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let c = dir.join(format!("{out}.c"));
    std::fs::write(&c, src).unwrap();
    let o = dir.join(out);
    let r = Command::new("cc")
        .args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"])
        .arg(&c)
        .args(flags)
        .arg("-o")
        .arg(&o)
        .output()
        .unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// File offset of virtual address `vaddr` within its containing `PT_LOAD` segment.
fn vaddr_to_off(elf: &Elf<'_>, vaddr: u64) -> usize {
    let ph = elf
        .program_headers()
        .find(|p| p.p_type == pt::LOAD && p.vaddr <= vaddr && vaddr < p.vaddr + p.filesz)
        .expect("vaddr in PT_LOAD");
    usize::try_from(ph.offset + (vaddr - ph.vaddr)).unwrap()
}

/// Find symbol `name` in the object's `.dynsym` and return `(index, Sym)`.
fn find_sym(bytes: &[u8], name: &[u8]) -> (u32, Sym) {
    let elf = Elf::parse::<Native>(bytes).unwrap();
    let dynm = elf.dynamic().unwrap().unwrap();
    let st = dynm.symtab().unwrap().unwrap();
    for i in 1..st.count().unwrap() {
        let s = st.get(i).unwrap();
        if dynm.string(u64::from(s.name)).unwrap() == name {
            return (i, s);
        }
    }
    panic!("symbol {:?} not found in .dynsym", String::from_utf8_lossy(name));
}

/// Rewrite `versym[sym]` to `raw` in an ELF object's bytes.
fn patch_versym(bytes: &mut [u8], sym: u32, raw: u16) {
    let vs_off = {
        let elf = Elf::parse::<Native>(bytes).unwrap();
        let dynm = elf.dynamic().unwrap().unwrap();
        vaddr_to_off(&elf, dynm.get(dt::VERSYM).expect("DT_VERSYM"))
    };
    let at = vs_off + 2 * usize::try_from(sym).unwrap();
    bytes[at..at + 2].copy_from_slice(&raw.to_le_bytes());
}

fn run_both(k: &Kit, prog: &Path, args: &[&str]) -> Vec<(&'static str, Output)> {
    [
        ("kernel-started", {
            let mut c = Command::new(prog);
            c.args(args);
            c
        }),
        ("ld.so PROGRAM", {
            let mut c = Command::new(&k.ld);
            c.arg(prog).args(args);
            c
        }),
    ]
    .into_iter()
    .map(|(how, mut cmd)| (how, cmd.output().unwrap()))
    .collect()
}

fn assert_ok(how: &str, what: &str, o: &Output) {
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "{what} ({how}): exit {:?}; stderr: {err}", o.status.code());
}

/// s27_1_g_0: an `ET_EXEC` with `DT_HASH` (and `DT_GNU_HASH` variant), `DT_VERSYM`, `DT_VERNEED`,
/// no `DT_VERDEF`, `versym[main] == 0` (and `0x8000`), and an `R_X86_64_GLOB_DAT` relocation
/// targeting `main` resolves `main` and exits 0 under libniji's `ld.so`.
#[test]
fn s27_1_g_0_et_exec_glob_dat_main_with_versym_local() {
    let Some(k) = setup("exec") else { return };
    let stub = cc(&k.d, "libstub.so", "int ext_sym = 123;\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed"]);
    let prog_src = r#"extern int ext_sym;
static __attribute__((noinline)) void *got_slot(void) {
    void *p;
    __asm__ volatile("movq ext_sym@GOTPCREL(%%rip), %0" : "=r"(p));
    return p;
}
int main(void) {
    return got_slot() == (void *)&main ? 0 : 1;
}
"#;
    let interp = format!("-Wl,--dynamic-linker={}", k.ld.display());
    for style in ["sysv", "gnu"] {
        let hash = format!("-Wl,--hash-style={style}");
        let raw_prog = cc(
            &k.d,
            &format!("prog-{style}"),
            prog_src,
            &[
                "-Wa,-mrelax-relocations=no",
                "-nostdlib",
                "-fno-pic",
                "-no-pie",
                "-Wl,--export-dynamic",
                "-Wl,-z,now",
                &hash,
                "-Wl,--no-as-needed",
                &interp,
                k.crt1.to_str().unwrap(),
                stub.to_str().unwrap(),
                k.libc.to_str().unwrap(),
                k.ld.to_str().unwrap(),
                "-lgcc",
            ],
        );
        let mut bytes = std::fs::read(&raw_prog).unwrap();
        let (main_idx, glob_off) = {
            let elf = Elf::parse::<Native>(&bytes).unwrap();
            assert_eq!(elf.header().e_type, et::EXEC, "{style}: ET_EXEC");
            let dynm = elf.dynamic().unwrap().unwrap();
            assert!(dynm.get(dt::VERSYM).is_some(), "{style}: DT_VERSYM");
            assert!(dynm.get(dt::VERNEED).is_some(), "{style}: DT_VERNEED");
            assert!(dynm.get(dt::VERDEF).is_none(), "{style}: no DT_VERDEF");
            if style == "sysv" {
                assert!(dynm.get(dt::HASH).is_some() && dynm.get(dt::GNU_HASH).is_none(), "sysv hash only");
            } else {
                assert!(dynm.get(dt::GNU_HASH).is_some(), "gnu hash");
            }
            let (main_idx, main_sym) = find_sym(&bytes, b"main");
            assert!(main_sym.shndx != SHN_UNDEF && main_sym.bind() == STB_GLOBAL && main_sym.visibility() == STV_DEFAULT, "exported main");
            let (ext_idx, _) = find_sym(&bytes, b"ext_sym");
            let rela_off = vaddr_to_off(&elf, dynm.get(dt::RELA).expect("DT_RELA"));
            let rela_sz = usize::try_from(dynm.get(dt::RELASZ).expect("DT_RELASZ")).unwrap();
            assert_eq!(usize::try_from(dynm.get(dt::RELAENT).unwrap_or(24)).unwrap(), RELA_SIZE);
            let mut hits = Vec::new();
            for off in (rela_off..rela_off + rela_sz).step_by(RELA_SIZE) {
                let info = u64::from_le_bytes(bytes[off + 8..off + 16].try_into().unwrap());
                let r_sym = u32::try_from(info >> 32).unwrap();
                let r_type = u32::try_from(info & 0xffff_ffff).unwrap();
                if r_type == R_X86_64_GLOB_DAT && r_sym == ext_idx {
                    hits.push(off);
                }
            }
            assert_eq!(hits.len(), 1, "{style}: expected one R_X86_64_GLOB_DAT for ext_sym");
            (main_idx, hits[0])
        };
        // Retarget the R_X86_64_GLOB_DAT relocation to `main`.
        let new_info = (u64::from(main_idx) << 32) | u64::from(R_X86_64_GLOB_DAT);
        bytes[glob_off + 8..glob_off + 16].copy_from_slice(&new_info.to_le_bytes());

        for versym_raw in [0u16, 0x8000u16] {
            let mut patched = bytes.clone();
            patch_versym(&mut patched, main_idx, versym_raw);
            let out = k.d.join(format!("prog-{style}-{versym_raw:04x}"));
            std::fs::write(&out, &patched).unwrap();
            std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).unwrap();
            for (how, o) in run_both(&k, &out, &[]) {
                assert_ok(how, &format!("ET_EXEC GLOB_DAT main ({style}, versym {versym_raw:#x})"), &o);
            }
        }
    }
    std::fs::remove_dir_all(&k.d).ok();
}

const DRIVER_C: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>

typedef int fn_t(void);

static int call_sym(void *h, const char *name) {
    fn_t *f = (fn_t *)dlsym(h, name);
    return f ? f() : -1;
}

static int reject_vsym(void *h, const char *name, const char *ver) {
    dlerror();
    void *p = dlvsym(h, name, ver);
    const char *e = dlerror();
    return p == NULL && e != NULL;
}

int main(int argc, char **argv) {
    if (argc < 3) return 99;
    const char *dir = argv[1];
    const char *style = argv[2];
    char p[4096];

    snprintf(p, sizeof p, "%s/libdep.so", dir);
    void *hdep = dlopen(p, RTLD_NOW | RTLD_GLOBAL);
    if (!hdep) { fprintf(stderr, "dep: %s\n", dlerror()); return 1; }

    /* ET_DYN without DT_VERDEF (DT_VERSYM + DT_VERNEED). */
    snprintf(p, sizeof p, "%s/libnoverdef-%s.so", dir, style);
    void *hnv = dlopen(p, RTLD_NOW | RTLD_GLOBAL);
    if (!hnv) { fprintf(stderr, "noverdef: %s\n", dlerror()); return 2; }
    if (call_sym(hnv, "nv_zero") != 10) return 3;
    if (call_sym(hnv, "nv_hzero") != 11) return 4;
    if (call_sym(hnv, "nv_hone") != 12) return 5;
    if (dlsym(hnv, "sym_local") != NULL) return 6;
    if (!reject_vsym(hnv, "nv_zero", "VER_DEP")) return 7;
    if (!reject_vsym(hnv, "nv_hzero", "VER_DEP")) return 8;
    if (!reject_vsym(hnv, "nv_hone", "VER_DEP")) return 9;

    snprintf(p, sizeof p, "%s/libuse_unver-%s.so", dir, style);
    void *hunv = dlopen(p, RTLD_NOW);
    if (!hunv) { fprintf(stderr, "use_unver: %s\n", dlerror()); return 10; }
    if (call_sym(hunv, "use_unver") != 33) return 11;

    /* ET_DYN with DT_VERDEF. */
    snprintf(p, sizeof p, "%s/libverdef-%s.so", dir, style);
    void *hvd = dlopen(p, RTLD_NOW | RTLD_GLOBAL);
    if (!hvd) { fprintf(stderr, "verdef: %s\n", dlerror()); return 12; }
    if (call_sym(hvd, "vd_zero") != 20) return 13;
    if (call_sym(hvd, "vd_hzero") != 21) return 14;
    if (call_sym(hvd, "vd_hone") != 22) return 15;
    if (call_sym(hvd, "ver_fn") != 23) return 16;
    if (dlsym(hvd, "sym_local") != NULL) return 17;
    if (!reject_vsym(hvd, "vd_zero", "VER_1")) return 18;
    if (!reject_vsym(hvd, "vd_hzero", "VER_1")) return 19;
    if (!reject_vsym(hvd, "vd_hone", "VER_1")) return 20;
    fn_t *vf = (fn_t *)dlvsym(hvd, "ver_fn", "VER_1");
    if (!vf || vf() != 23) return 21;

    snprintf(p, sizeof p, "%s/libuse_ver-%s.so", dir, style);
    void *huv = dlopen(p, RTLD_NOW);
    if (!huv) { fprintf(stderr, "use_ver: %s\n", dlerror()); return 22; }
    if (call_sym(huv, "use_ver") != 63) return 23;
    return 0;
}
"#;

/// s27_1_c_3, s27_1_g_0: `ET_DYN` objects (both without and with `DT_VERDEF`, both GNU and SysV
/// hash tables) whose exported symbols have `versym` `0`, `0x8000` or `0x8001` resolve for `dlsym`,
/// unversioned relocations (`Want::Oldest`) and versioned relocations (`Want::Reference`), are
/// rejected by `dlvsym` (`Want::Version`), and keep `STB_LOCAL` symbols hidden.
#[test]
fn s27_1_c_3_et_dyn_versym_local_dlsym_dlvsym_and_reloc() {
    let Some(k) = setup("dso") else { return };
    std::fs::write(k.d.join("dep.map"), "VER_DEP { global: dep_fn; local: *; };\n").unwrap();
    std::fs::write(k.d.join("ver.map"), "VER_1 { global: vd_zero; vd_hzero; vd_hone; ver_fn; local: *; };\n").unwrap();
    let dep_map = format!("-Wl,--version-script={}", k.d.join("dep.map").display());
    let ver_map = format!("-Wl,--version-script={}", k.d.join("ver.map").display());
    let libdep = cc(
        &k.d,
        "libdep.so",
        "int dep_fn(void) { return 1; }\n",
        &["-nostdlib", "-fPIC", "-shared", "-Wl,-soname,libdep.so", &dep_map],
    );
    let noverdef_src = r#"extern int dep_fn(void);
static int sym_local(void) { return 99; }
int nv_zero(void) { return 9 + dep_fn(); }
int nv_hzero(void) { return 11; }
int nv_hone(void) { return 12 + (sym_local() == 0); }
"#;
    let use_unver_src = "extern int nv_zero(void), nv_hzero(void), nv_hone(void);\nint use_unver(void) { return nv_zero() + nv_hzero() + nv_hone(); }\n";
    let verdef_src = r#"static int sym_local(void) { return 99; }
int vd_zero(void) { return 20; }
int vd_hzero(void) { return 21; }
int vd_hone(void) { return 22 + (sym_local() == 0); }
int ver_fn(void) { return 23; }
"#;
    let use_ver_src = "extern int vd_zero(void), vd_hzero(void), vd_hone(void);\nint use_ver(void) { return vd_zero() + vd_hzero() + vd_hone(); }\n";

    let patch_three = |path: &Path, names: [(&str, u16); 3], want_verdef: bool| {
        let mut bytes = std::fs::read(path).unwrap();
        {
            let elf = Elf::parse::<Native>(&bytes).unwrap();
            assert_eq!(elf.header().e_type, et::DYN);
            let dynm = elf.dynamic().unwrap().unwrap();
            assert!(dynm.get(dt::VERSYM).is_some(), "{}: DT_VERSYM", path.display());
            assert_eq!(dynm.get(dt::VERDEF).is_some(), want_verdef, "{}: DT_VERDEF", path.display());
            if !want_verdef {
                assert!(dynm.get(dt::VERNEED).is_some(), "{}: DT_VERNEED", path.display());
            }
        }
        for (name, raw) in names {
            let (idx, _) = find_sym(&bytes, name.as_bytes());
            patch_versym(&mut bytes, idx, raw);
        }
        std::fs::write(path, &bytes).unwrap();
    };

    for style in ["gnu", "sysv"] {
        let hash = format!("-Wl,--hash-style={style}");
        let nv_soname = format!("-Wl,-soname,libnoverdef-{style}.so");
        let nv = cc(
            &k.d,
            &format!("libnoverdef-{style}.so"),
            noverdef_src,
            &["-nostdlib", "-fPIC", "-shared", &hash, &nv_soname, "-Wl,--no-as-needed", libdep.to_str().unwrap()],
        );
        cc(
            &k.d,
            &format!("libuse_unver-{style}.so"),
            use_unver_src,
            &["-nostdlib", "-fPIC", "-shared", &hash, "-Wl,--no-as-needed", nv.to_str().unwrap()],
        );
        patch_three(&nv, [("nv_zero", 0u16), ("nv_hzero", 0x8000), ("nv_hone", 0x8001)], false);

        let vd_soname = format!("-Wl,-soname,libverdef-{style}.so");
        let vd = cc(
            &k.d,
            &format!("libverdef-{style}.so"),
            verdef_src,
            &["-nostdlib", "-fPIC", "-shared", &hash, &vd_soname, &ver_map],
        );
        cc(
            &k.d,
            &format!("libuse_ver-{style}.so"),
            use_ver_src,
            &["-nostdlib", "-fPIC", "-shared", &hash, "-Wl,--no-as-needed", vd.to_str().unwrap()],
        );
        patch_three(&vd, [("vd_zero", 0u16), ("vd_hzero", 0x8000), ("vd_hone", 0x8001)], true);
    }

    let interp = format!("-Wl,--dynamic-linker={}", k.ld.display());
    let driver = cc(
        &k.d,
        "driver",
        DRIVER_C,
        &["-nostdlib", "-fPIE", "-pie", "-Wl,--no-as-needed", &interp, k.crt1.to_str().unwrap(), k.libc.to_str().unwrap(), k.ld.to_str().unwrap(), "-lgcc"],
    );
    for style in ["gnu", "sysv"] {
        for (how, o) in run_both(&k, &driver, &[k.d.to_str().unwrap(), style]) {
            assert_ok(how, &format!("ET_DYN versym local ({style})"), &o);
        }
    }
    std::fs::remove_dir_all(&k.d).ok();
}
