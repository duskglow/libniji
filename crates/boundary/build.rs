//! Compile the C syscall layer (`csys/`) into a static library and link it.
//!
//! The C layer is freestanding: it includes only its own header and the compiler-provided
//! <stddef.h>, <stdint.h> and <stdarg.h>, and is built with -Werror. No external build crates
//! are used (zero-dependency policy); the compiler is `$CC` or `cc`, the archiver `$AR` or `ar`.
#![allow(clippy::disallowed_methods)] // a host tool: S8 governs the library crates only

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

include!("jcc_pad.rs");
include!("csys_deps.rs");

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            sources(&p, out);
        } else if matches!(p.extension().and_then(|e| e.to_str()), Some("c" | "S")) {
            out.push(p);
        }
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("niji-boundary build: {msg}");
    std::process::exit(1)
}

fn main() {
    // Not ported to another architecture yet (OD-10, plan/06-phases/20 A-2): csys is x86_64 C and assembly, and
    // the host `cc` below would put x86_64 objects into a foreign target's build. Stop here with the stories that
    // port it (docs/arch-seams.md) instead. The x86_64 build is unchanged.
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    // A-8: the portable scanners (`strz::portable`) replace the assembly ones on a target without
    // tuned kernels; the test-only feature `portable-scan` forces them on x86_64.
    println!("cargo::rustc-check-cfg=cfg(niji_portable_scan)");
    if arch != "x86_64" || env::var_os("CARGO_FEATURE_PORTABLE_SCAN").is_some() {
        println!("cargo::rustc-cfg=niji_portable_scan");
    }
    if arch != "x86_64" {
        fail(&format!("not ported to target_arch {arch}: csys and the machine kernels are x86_64 only (aarch64: syscalls A-3, csys A-6, string kernels A-8); `cargo xtask arch-check` checks the crates that build without csys"));
    }
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let csys = manifest.join("../../csys");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let cc = env::var("CC").unwrap_or_else(|_| "cc".into());
    let ar = env::var("AR").unwrap_or_else(|_| "ar".into());
    // PRODUCT-BUILD-BOUNDARY-ONCE: watch what this script compiles, not all of csys/ (the utilities, start files and
    // nonshared objects are `cargo xtask so`'s, and a change to them rebuilt this crate in every product build). The
    // sources' directory is watched whole, so an added or removed source reruns the scan; cargo watches a directory
    // recursively, so the three sources there that `cargo xtask so` assembles itself (below) stay watched. Every
    // other file is a header a compile read, from the compiler's dependency output ([`depfile_paths`]).
    println!("cargo:rerun-if-changed={}", csys.join("src").display());
    println!("cargo:rerun-if-changed=jcc_pad.rs");
    println!("cargo:rerun-if-changed=csys_deps.rs");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=AR");

    // The shipped products define NIJI_EXPORT: the C adapters then carry the exported glibc
    // names (variadic entry points, the floating-ABI forwarders of OD-C4).
    let export = env::var_os("CARGO_FEATURE_EXPORT").is_some();
    // The products' runtime (`__libc_start_main`, `environ`, ...): NIJI_RUNTIME.
    let runtime = env::var_os("CARGO_FEATURE_RUNTIME").is_some();
    // The ld.so product (feature `ld`, D-27.13): NIJI_LD (the image anchor, adapter/image_anchor.c).
    let ld = env::var_os("CARGO_FEATURE_LD").is_some();

    // The libm product (`crates/libm-so`): NIJI_LIBM names the math forwarders it owns.
    let libm = env::var_os("CARGO_FEATURE_LIBM").is_some();

    let mut srcs = Vec::new();
    sources(&csys.join("src"), &mut srcs);
    // `_start` belongs only to the start object (`cargo xtask so`), never to an archive that
    // test executables link next to the host's own start files.
    // The compat versions' `.symver` stubs belong to libc.so.6 alone (`cargo xtask so`, LG-1,
    // R15-2): a static link cannot bind a non-default version.
    // The interpreter's names for tools (`strcmp`, VALGRIND-LDSO-SYMBOLS) belong to ld.so's link alone.
    // libc.a's `realloc` member (machine/realloc.S, ruling #7583) belongs to libc.a alone (`cargo xtask so`).
    srcs.retain(|p| !matches!(p.file_name().and_then(|n| n.to_str()), Some("entry.S" | "compat_aliases.S" | "ld_names.S" | "realloc.S")));
    let mut objs = Vec::new();
    let mut read = std::collections::BTreeSet::new();
    for (i, src) in srcs.iter().enumerate() {
        // The math forwarders call Rust functions that exist only in the products that own
        // them (D-10.7): elsewhere they are compiled for checking but not archived.
        let linked = match src.file_name().and_then(|n| n.to_str()) {
            Some("math_libc.c") => export,
            Some("math_both.c") => export || libm,
            Some("math_libm.c" | "libm_init.c" | "libm_compat.c") => libm,
            // The C library product takes its unwinder entries from `cargo xtask so`: a form that
            // returns 0 for libc.so.6, weak references for libc.a (D-22.21).
            Some("unwinder.S") => !runtime,
            _ => true,
        };
        let obj = out.join(format!("csys_{i}.o"));
        let dep = out.join(format!("csys_{i}.d"));
        let mut cmd = Command::new(&cc);
        // The hot kernels keep every jump off 32-byte boundaries (D-4.67, jcc_pad.rs).
        let jcc_pad = src.file_name().and_then(|n| n.to_str()).is_some_and(|n| JCC_PAD_FILES.contains(&n));
        cmd.args(if jcc_pad { JCC_PAD_FLAGS } else { &[] });
        // One section per function, so the products drop what they do not use (`--gc-sections`).
        // Function entries on 64 bytes, like the Rust functions (D-4.33, `-align-all-functions=6`).
        cmd.args(["-std=c17", "-O2", "-fPIC", "-ffreestanding", "-fno-builtin", "-nostdlib", "-ffunction-sections", "-fdata-sections",
                  "-fno-stack-protector", "-falign-functions=64", "-Wall", "-Wextra", "-Werror"])
            .arg(if linked { "-c" } else { "-fsyntax-only" })
            .arg("-MD").arg("-MF").arg(&dep)
            .args(export.then_some("-DNIJI_EXPORT"))
            .args(runtime.then_some("-DNIJI_RUNTIME"))
            .args(ld.then_some("-DNIJI_LD"))
            .args(libm.then_some("-DNIJI_LIBM"))
            .arg("-I").arg(csys.join("include"))
            .arg(src);
        if linked {
            cmd.arg("-o").arg(&obj);
        }
        match cmd.status() {
            Ok(s) if s.success() => {
                if linked {
                    objs.push(obj);
                }
            }
            other => fail(&format!("compiling {} failed: {other:?}", src.display())),
        }
        let text = fs::read_to_string(&dep).unwrap_or_else(|e| fail(&format!("{}: {e} (the compiler's dependency output for {})", dep.display(), src.display())));
        read.extend(depfile_paths(&text));
    }
    // The headers and other files the compiles read outside the watched sources' directory.
    let src_dir = csys.join("src");
    for p in read.iter().filter(|p| !p.starts_with(&src_dir)) {
        println!("cargo:rerun-if-changed={}", p.display());
    }
    let lib = out.join("libniji_csys.a");
    let _ = fs::remove_file(&lib);
    let status = Command::new(&ar).arg("rcs").arg(&lib).args(&objs).status();
    if !matches!(status, Ok(s) if s.success()) {
        fail(&format!("archiving the C syscall layer failed: {status:?}"));
    }
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=niji_csys");
}
