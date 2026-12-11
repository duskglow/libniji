//! Building the bench programs against libniji or the host C library, and the proof that libniji's loader runs them.

use super::*;

/// A C benchmark is `bench/c/<name>.c`: what only a process libniji started can measure (the
/// thread block, for one). It is linked statically against the products like a conformance
/// program. What it is linked against: the products, or the host C library (for the
/// comparison of `compare`), dynamically or statically.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Build {
    Niji,
    /// Measurement only (MEASURE-1): the products' archive built with `-Ctarget-cpu=x86-64-v3`
    /// (`target/niji-v3/libc.a`), an upper bound on what CPU multiversioning could buy.
    NijiV3,
    /// Measurement only (MEASURE-1): the libniji build linked with `--sort-section=name`: the same
    /// code in another order, to size the code-layout effect on a row.
    NijiSorted,
    /// BENCH-COMPARE-LIBC: the products' `libc.so.6`, linked dynamically (position-independent, like the host
    /// dynamic build) with libniji's `ld-linux-x86-64.so.2` as the program interpreter and the library named by
    /// path (`DYNAMIC_LIBC`), so it runs in the same fixed environment as every other build (no
    /// `LD_LIBRARY_PATH`). Not made for the libm bench (`c_build`).
    NijiDynamic,
    HostDynamic,
    HostStatic,
}

/// The file name of `build`'s program for bench `name` in `target/niji/bench`.
pub(super) fn exe_name(name: &str, build: Build) -> String {
    match build {
        Build::Niji => name.to_string(),
        Build::NijiV3 => format!("{name}.v3"),
        Build::NijiSorted => format!("{name}.sorted"),
        Build::NijiDynamic => format!("{name}.niji-dynamic"),
        Build::HostDynamic => format!("{name}.host-dynamic"),
        Build::HostStatic => format!("{name}.host-static"),
    }
}

/// Set by `compare --no-build`: `c_build` returns the existing programs instead of compiling.
pub(crate) static COMPARE_NO_BUILD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Builds `bench/c/<name>.c` into `target/niji/bench` and returns the program's path. The
/// host builds use the same compiler flags as the products' build (`-fno-builtin` included), so
/// both sides run identical code.
/// The C benches that call libm (M6-0 `cbench_libm`): libniji's `libm.a` goes before `libc.a`, the
/// host builds add `-lm`. The archive is the one `cargo xtask so` stages (D-10.7), like `xtask mathcmp`.
pub(super) fn uses_libm(name: &str) -> bool {
    name == "cbench_libm"
}

pub(super) fn c_build(root: &Path, name: &str, build: Build) -> Result<std::path::PathBuf, String> {
    let dir = root.join("target/niji/bench");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if COMPARE_NO_BUILD.load(std::sync::atomic::Ordering::Relaxed) {
        // `compare --no-build`: measure the programs a `--build-only` run left (timing hosts have no compiler).
        let exe = dir.join(exe_name(name, build));
        return if exe.exists() { Ok(exe) } else { Err(format!("{name}: --no-build: {} does not exist (run --build-only first)", exe.display())) };
    }
    if build == Build::NijiDynamic {
        if uses_libm(name) {
            // libm.so.6 needs libc.so.6 by soname, which only an installed libniji loader finds (D-27.16).
            return Err(format!("{name}: no libniji dynamic build: libniji's libm.so.6 needs libc.so.6 by soname, which libniji's loader takes from its installed prefix only (D-27.16)"));
        }
        crate::native_examples::libc_by_path(&root.join("target/niji/libc.so.6"), &dir)?;
    }
    let (mut cmd, exe) = c_build_command(root, name, build);
    let built = cmd.output().map_err(|e| format!("{name}: {e}"))?;
    if !built.status.success() {
        return Err(format!("{name} does not build:
{}", String::from_utf8_lossy(&built.stderr)));
    }
    if build == Build::NijiDynamic {
        // MEASURE-LOADER-PROOF: the proof tool goes with the program, so a staged tree can prove it.
        loader_proof_tool(root)?;
    }
    Ok(exe)
}

/// BENCH-COMPARE-LIBC: the copy of libniji's `libc.so.6` without its soname that `c_build` writes in
/// `target/niji/bench` (`native_examples::libc_by_path`), so the libniji dynamic build names it by path.
pub(super) const DYNAMIC_LIBC: &str = "libc-by-path.so";

/// The compiler's own start file `f` (`crtbeginS.o`, `crtendS.o`: `__dso_handle` and the frame tables), as
/// `<cc> -print-file-name=<f>` names it; `f` itself when the compiler does not answer.
pub(super) fn crt_file(cc: &str, f: &str) -> String {
    Command::new(cc)
        .arg(format!("-print-file-name={f}"))
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| f.to_string())
}

/// The program interpreter (`PT_INTERP`) of the 64-bit little-endian ELF image `elf`; `None` for anything else.
pub(super) fn elf_interp(elf: &[u8]) -> Option<String> {
    let n = |at: usize, w: usize| -> Option<usize> {
        let b = elf.get(at..at.checked_add(w)?)?;
        usize::try_from(b.iter().rev().fold(0u64, |a, &x| (a << 8) | u64::from(x))).ok()
    };
    if elf.get(..6)? != b"\x7fELF\x02\x01" {
        return None;
    }
    let (phoff, phentsize, phnum) = (n(0x20, 8)?, n(0x36, 2)?, n(0x38, 2)?);
    (0..phnum).find_map(|i| {
        let ph = phoff.checked_add(i.checked_mul(phentsize)?)?;
        (n(ph, 4)? == 3).then_some(())?;
        let (off, size) = (n(ph.checked_add(8)?, 8)?, n(ph.checked_add(0x20)?, 8)?);
        let s = elf.get(off..off.checked_add(size)?)?;
        Some(String::from_utf8_lossy(s.split(|&b| b == 0).next()?).into_owned())
    })
}

/// Why the libniji dynamic program `exe` cannot run here: its interpreter (an absolute path into the tree that
/// built it) is missing, as in a staged tree unpacked elsewhere. `None` when it can run.
pub(super) fn dynamic_unrunnable(exe: &Path) -> Option<String> {
    let interp = fs::read(exe).ok().and_then(|b| elf_interp(&b))?;
    (!Path::new(&interp).exists()).then(|| format!("its interpreter {interp} (the building tree's loader) is not on this machine"))
}

/// MEASURE-LOADER-PROOF: the libniji dynamic column is measured only when libniji's loader is what starts `exe`.
/// `validation/loader_proof.c` (built into `target/niji/bench/`) starts `exe` once, unmeasured, stopped at its exec, and
/// checks that the object the kernel mapped as the interpreter carries the build id of `root`'s
/// `target/niji/ld-linux-x86-64.so.2` and is about to run; the counted runs are separate processes and pay nothing.
/// Any other loader would report its own numbers as libniji's, so a refusal ends the bench. A file that is not ELF
/// is no `c_build` output (a staged tree's test stand-in script): nothing to prove.
pub(crate) fn prove_loader(root: &Path, exe: &Path) -> Result<(), String> {
    let mut magic = [0u8; 4];
    if fs::File::open(exe).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic)).is_err() || magic != *b"\x7fELF" {
        return Ok(());
    }
    let tool = loader_proof_tool(root)?;
    let out = Command::new(&tool).arg(root.join("target/niji/ld-linux-x86-64.so.2")).arg(exe).output().map_err(|e| format!("{}: {e}", tool.display()))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!("{}: not measured, libniji's loader would not start it: {}", exe.display(), String::from_utf8_lossy(&out.stderr).trim()))
}

/// The loader proof tool, `target/niji/bench/loader_proof`: built from `validation/loader_proof.c` on a build host
/// (with the libniji dynamic program, so a staged tree carries it), the built one under `--no-build` (timing hosts
/// have no compiler).
pub(super) fn loader_proof_tool(root: &Path) -> Result<std::path::PathBuf, String> {
    let (src, tool) = (root.join("validation/loader_proof.c"), root.join("target/niji/bench/loader_proof"));
    if COMPARE_NO_BUILD.load(std::sync::atomic::Ordering::Relaxed) || !src.is_file() {
        return if tool.is_file() { Ok(tool) } else { Err(format!("{} is not built and {} is not here", tool.display(), src.display())) };
    }
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let out = Command::new(&cc).args(["-O2", "-o"]).arg(&tool).arg(&src).output().map_err(|e| format!("{cc}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{} does not build:\n{}", src.display(), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(tool)
}

/// The compiler command that builds `bench/c/<name>.c` as `build`, and the program it writes.
pub(super) fn c_build_command(root: &Path, name: &str, build: Build) -> (Command, std::path::PathBuf) {
    let dir = root.join("target/niji/bench");
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let mut cmd = Command::new(&cc);
    cmd.args(["-std=c17", "-O2", "-fno-builtin"]);
    let exe = dir.join(exe_name(name, build));
    match build {
        Build::NijiDynamic => {
            // A driver's link of a position-independent program (the host dynamic build's default), with libniji's
            // start files, libniji's loader as the interpreter, and libniji's libc.so.6 named by path through the copy
            // `c_build` writes (`DYNAMIC_LIBC`): libniji's loader takes the `libc.so.6` soname from its installed
            // prefix only (D-27.16), never DT_RUNPATH, and the cold rows re-execute with a fixed environment, so
            // neither a RUNPATH nor LD_LIBRARY_PATH would reach every process.
            let p = root.join("target/niji");
            let gcc_file = |f: &str| crt_file(&cc, f);
            cmd.arg("-nostdlib")
                .arg(format!("-Wl,--dynamic-linker={}", p.join("ld-linux-x86-64.so.2").display()))
                .arg(p.join("niji-crt1.o"))
                .arg(p.join("niji-crti.o"))
                .arg(gcc_file("crtbeginS.o"))
                .arg("-I")
                .arg(root.join("include"))
                .arg(root.join(format!("bench/c/{name}.c")))
                .arg(dir.join(DYNAMIC_LIBC))
                .arg(p.join("libc_nonshared.a"))
                .arg("-lgcc")
                .arg(gcc_file("crtendS.o"))
                .arg(p.join("niji-crtn.o"));
        }
        Build::Niji | Build::NijiV3 | Build::NijiSorted => {
            let lib = if build == Build::NijiV3 { "target/niji-v3/libc.a" } else { "target/niji/libc.a" };
            cmd.args(["-static", "-nostdlib"]);
            if build == Build::NijiSorted {
                cmd.arg("-Wl,--sort-section=name");
            }
            cmd.arg(root.join("target/niji/niji-crt1.o"))
                .arg("-I")
                .arg(root.join("include"))
                .arg(root.join(format!("bench/c/{name}.c")));
            if uses_libm(name) {
                cmd.arg(root.join("target/niji/libm.a"));
            }
            cmd.arg(root.join(lib)).arg("-lgcc");
        }
        Build::HostDynamic | Build::HostStatic => {
            if build == Build::HostStatic {
                cmd.arg("-static");
            }
            cmd.arg(root.join(format!("bench/c/{name}.c")));
            if uses_libm(name) {
                cmd.arg("-lm");
            }
        }
    }
    cmd.arg("-o").arg(&exe);
    (cmd, exe)
}

/// The host-library build of `bench/c/<name>.c` (dynamically linked), rebuilt only when the
/// source is newer than the program (the host C library and compiler are the machine's).
pub(super) fn host_build_cached(root: &Path, name: &str) -> Result<std::path::PathBuf, String> {
    let exe = root.join(format!("target/niji/bench/{name}.host-dynamic"));
    let src = root.join(format!("bench/c/{name}.c"));
    match (mtime(&exe), mtime(&src)) {
        (Some(e), Some(s)) if e >= s => Ok(exe),
        (Some(_), _) if STAGED.load(std::sync::atomic::Ordering::Relaxed) => Ok(exe),
        _ if NO_BUILD.load(std::sync::atomic::Ordering::Relaxed) => Err(format!("bench --no-build: {} is missing or older than bench/c/{name}.c; run `cargo xtask bench --build-only` first", exe.display())),
        _ => c_build(root, name, Build::HostDynamic),
    }
}
