//! `cargo xtask native`: the native Rust interface's examples (D-X.10), built for both paths;
//! the static one is run and its output checked.
//!
//! 1. The products (`cargo xtask so`), if `target/niji` lacks them.
//! 2. `niji-native` on its own with each feature: `cargo clippy -p niji-native --all-targets
//!    --features <f> -- -D warnings` and `cargo test -p niji-native --lib --features <f>`.
//! 3. Two link helpers in `target/niji/native`:
//!    * `niji-cc`, the linker driver rustc is given: `cc` with `niji-crt1.o` first. The start
//!      object must lead the link: its `.eh_frame` label marks the start of the executable's
//!      call-frame information (D-2.7), and rustc places link arguments after its own objects.
//!    * `personality.o` from `crates/native/link/personality.c`: a weak `rust_eh_personality`
//!      that aborts. Rust's precompiled `core` and `alloc` name it in their call-frame
//!      information; libniji's `libc.so.6` exports none (`libc.a` defines one), so the dynamic
//!      links need it; a panic=abort program never calls it. Their `_Unwind_Resume` comes from
//!      the unwinder, libgcc_eh (`-lgcc_eh`), whose `dl_iterate_phdr` and `_dl_find_object`
//!      libniji defines in both `libc.a` and `libc.so.6`.
//!    * `nounwind.o` from `crates/native/link/nounwind.c`: weak `_Unwind_Resume` and
//!      `rust_eh_personality` that abort, the no-unwind helper of Rust ABI version lr1's
//!      recorded link (`cargo xtask rust-dylib`, `spec/abi/rust-abi.toml`); the examples here
//!      no longer link it.
//! 4. The static example, linked like a product (GNU ld; rust-lld would put the end label of
//!    `.eh_frame`, a section `.eh_frame.niji_end`, outside it):
//!
//!    ```text
//!    cargo rustc -p niji-native --example native_static --features static -- \
//!        -C linker=target/niji/native/niji-cc -C linker-features=-lld \
//!        -C link-arg=-nostartfiles -C link-arg=-nostdlib \
//!        -C relocation-model=static -C target-feature=+crt-static \
//!        -C link-arg=-Wl,--start-group -C link-arg=target/niji/libc.a -C link-arg=-lgcc_eh \
//!        -C link-arg=-Wl,--end-group -C link-arg=-lgcc
//!    ```
//!
//!    It is then run with an empty environment except `NIJI_NATIVE_GREETING=hello` and a POSIX
//!    `TZ` rule, with a fresh directory and two arguments; its standard output must be exactly
//!    [`EXPECTED`], its standard error empty and its status 0. The executable must have no
//!    program interpreter and no dynamic section, and its `_Unwind_Resume` must be the
//!    unwinder's (defined, not weak).
//! 5. The dynamic example, linked against libniji's `libc.so.6`:
//!
//!    ```text
//!    cargo rustc -p niji-native --example native_dynamic --features dynamic -- \
//!        -C linker=target/niji/native/niji-cc -C linker-features=-lld \
//!        -C link-arg=-nostartfiles -C link-arg=-nostdlib -C link-arg=target/niji/native/personality.o \
//!        -C link-arg=target/niji/libc.so.6 -C link-arg=-lgcc_eh -C link-arg=-lgcc
//!    ```
//!
//!    `readelf` must show `libc.so.6` as its only `DT_NEEDED` entry and every native function
//!    except `niji_heap_usable_size` (no safe use) referenced at its node (`@NIJI_NATIVE_1`),
//!    and no other `niji_` name. This link is not run (5b runs one under libniji's `ld.so`).
//!    Its program interpreter is the host's, which would load the host's `libc.so.6` (no
//!    `RUNPATH` points at `target/niji`) and stop at the missing `NIJI_NATIVE_1`, never
//!    libniji's library.
//!
//!    Step 5b links the dynamic example again in the same way, with
//!    `-Wl,--dynamic-linker=target/niji/ld-linux-x86-64.so.2`, so it needs `libc.so.6` by name
//!    as a program built for libniji does; it is run as in step 4 with
//!    `LD_LIBRARY_PATH=target/niji` added (libniji's loader finds its libraries there): the same
//!    output with `linkage dynamic` in its first line (D-27.24), status 0, and its
//!    `_Unwind_Resume` the unwinder's.
//!
//! 6. The proof that `niji_secure_zero` is never optimised away (D-X.11): the boundary's
//!    example `secure_zero_codegen` is built with the release profile (fat LTO, one codegen
//!    unit), not position-independent so that calls name their targets:
//!
//!    ```text
//!    cargo rustc --release -p niji-boundary --example secure_zero_codegen -- -C relocation-model=static
//!    ```
//!
//!    and disassembled (`objdump -d -C`, and `objdump -s -j .got` to resolve calls through the
//!    GOT). Three functions zero a dead 4096-byte local buffer. In the two controls (`fill(0)`,
//!    and `bytes::wipe` without the barrier) the zeroing must be gone: no `memset` call, no
//!    `rep stos`. In `dead_secure_zero`, which calls `niji_secure_zero` inlined, a zeroing of
//!    0x1000 bytes must remain, followed by the call to `niji_machine_barrier`.
//!
//! The examples are `#![no_std]` `#![no_main]` programs. A static `std` program still cannot
//! link against libniji: `libc.a`'s strong `rust_eh_personality` (csys/src/adapter/runtime.c)
//! collides with `std`'s.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The static example's standard output, exactly.
const EXPECTED: &str = "\
native example: linkage static
ok heap: 1000 words (sum 499500); 100 lines aligned to 64 after growth
ok secure: 28-byte secret grown to 5028 bytes (capacity 64 to 8224, moved by the heap), truncated intact; zeroed buffer of 32; stack buffer of 32 zeroed
ok args: 4 (alpha beta)
ok env: NIJI_NATIVE_GREETING=hello; set, overwrite, unset; 2 entries
ok file: 23 bytes written, read back, renamed, removed
ok clock: realtime after 2026-01-01, monotonic non-decreasing
ok tz: 1782907200 is 2026-07-01 14:00:00 CEST (+7200, dst 1, weekday 3, yearday 181); 2026-01-15 13:00:00 CET is 1768478400; with TZ=JST-9 2026-07-01 21:00:00 JST
ok clean api: 1782907200 is 2026-07-01 12:00:00 UTC
ok kernel types: ENOENT(2) is the facade's Errno
ok locale: LC_ALL=C, LC_CTYPE=C, decimal point \".\"
ok process: pid is positive
ok nscache: enabled and idle, 6 categories; switched off and on, invalidated
ok aio: worker threads chosen before the first request
ok getpass: default: no bound; set to 4096 and back
native example: 14 of 14 steps passed
";

/// The steps only the static example runs. `kernel types` checks the re-export of
/// `niji-kernel`'s public types, which the facade makes with feature `static` only (D-X.10:
/// the dynamic facade compiles in the stateless clean API and reaches everything else through
/// `libc.so.6`), so the dynamic example has no such step.
const STATIC_ONLY: &[&str] = &["kernel types"];

/// The standard output the example with `linkage` (`static` or `dynamic`) must print: for
/// `static` exactly [`EXPECTED`]; for `dynamic` that output with its own first line, without
/// the [`STATIC_ONLY`] steps, and with a last line counting the steps left.
pub(crate) fn expected(linkage: &str) -> String {
    if linkage == "static" {
        return EXPECTED.to_string();
    }
    let lines: Vec<&str> = EXPECTED.lines().filter(|l| !STATIC_ONLY.iter().any(|s| l.strip_prefix("ok ").and_then(|r| r.strip_prefix(s)).is_some_and(|r| r.starts_with(':')))).collect();
    let steps = lines.iter().filter(|l| l.starts_with("ok ")).count();
    let mut out = String::new();
    for line in lines {
        if line == "native example: linkage static" {
            out.push_str(&format!("native example: linkage {linkage}"));
        } else if line.starts_with("native example: ") && line.ends_with(" steps passed") {
            out.push_str(&format!("native example: {steps} of {steps} steps passed"));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// The time zone the static example runs in (a POSIX rule: no zone database needed).
const TZ: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

/// The native function no example references: it takes any address, so the facade has no safe
/// use for it.
pub(crate) const UNUSED: &[&str] = &["niji_heap_usable_size"];

fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{cmd:?} failed: {status}")) }
}

fn output(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{cmd:?} failed: {}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `s` quoted for `sh`.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Build `example` with `feature` and the link arguments `link`: the executable.
fn build(root: &Path, example: &str, feature: &str, link: &[String]) -> Result<PathBuf, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(&cargo).current_dir(root).args(["rustc", "-q", "-p", "niji-native", "--example", example, "--features", feature, "--"]).args(link))?;
    Ok(root.join("target/debug/examples").join(example))
}

/// How an example is started: `loader`, if given, is `ld.so` run as a program with the
/// example as its first argument; `library_path`, if given, is the example's `LD_LIBRARY_PATH`.
#[derive(Clone, Copy, Default)]
pub(crate) struct Launch<'a> {
    pub(crate) loader: Option<&'a Path>,
    pub(crate) library_path: Option<&'a str>,
}

/// Run an example as step 4 describes; its errors. Its standard output must be `expected`.
pub(crate) fn run_example(root: &Path, name: &str, exe: &Path, dir: &Path, expected: &str, launch: Launch<'_>) -> Result<Vec<String>, String> {
    let work = dir.join("run");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let mut cmd = match launch.loader {
        Some(ld) => {
            let mut c = Command::new(ld);
            c.arg(exe);
            c
        }
        None => Command::new(exe),
    };
    cmd.current_dir(root).arg(&work).args(["alpha", "beta"]).env_clear().env("NIJI_NATIVE_GREETING", "hello").env("TZ", TZ);
    if let Some(path) = launch.library_path {
        cmd.env("LD_LIBRARY_PATH", path);
    }
    // The `env` step counts the environment's entries: `LD_LIBRARY_PATH` is one more.
    let expected = if launch.library_path.is_some() { expected.replace("; set, overwrite, unset; 2 entries\n", "; set, overwrite, unset; 3 entries\n") } else { expected.to_string() };
    let out = cmd.output().map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut errors = Vec::new();
    if out.status.code() != Some(0) {
        errors.push(format!("{name}: status {}, expected 0", out.status));
    }
    if stdout != expected {
        errors.push(format!("{name}: unexpected output\n--- got\n{stdout}--- expected\n{expected}---"));
    }
    if !stderr.is_empty() {
        errors.push(format!("{name}: standard error is not empty:\n{stderr}"));
    }
    let left: Vec<_> = fs::read_dir(&work).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name()).collect();
    if !left.is_empty() {
        errors.push(format!("{name}: left {left:?} in {}", work.display()));
    }
    let _ = fs::remove_dir_all(&work);
    Ok(errors)
}

/// The static example: run it and compare its output; check it has no interpreter.
fn check_static(root: &Path, exe: &Path, dir: &Path) -> Result<(), String> {
    let mut errors = run_example(root, "native_static", exe, dir, &expected("static"), Launch::default())?;
    let headers = output(Command::new("readelf").args(["-lW"]).arg(exe))?;
    if headers.contains("INTERP") || headers.contains("DYNAMIC") {
        errors.push("native_static: has a program interpreter or a dynamic section; a static link has neither".to_string());
    }
    errors.extend(unwinder_linked("native_static", exe)?);
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}

/// The error if `exe`'s `_Unwind_Resume` is not the unwinder's: the symbol table must define
/// it with a binding other than `WEAK` (an aborting weak stand-in is `WEAK`; libgcc_eh's is
/// `GLOBAL`, or `LOCAL` once its hidden visibility is applied).
fn unwinder_linked(name: &str, exe: &Path) -> Result<Option<String>, String> {
    let syms = output(Command::new("readelf").args(["-sW"]).arg(exe))?;
    let bindings: Vec<String> = syms
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.get(7) == Some(&"_Unwind_Resume") && f.get(6).is_some_and(|n| *n != "UND"))
        .filter_map(|f| f.get(4).map(|b| (*b).to_string()))
        .collect();
    Ok(match bindings.as_slice() {
        [b] if b != "WEAK" => None,
        _ => Some(format!("{name}: _Unwind_Resume defined with bindings {bindings:?}, expected the unwinder's one definition (GLOBAL or LOCAL, not WEAK)")),
    })
}

/// The dynamic example: its needed libraries and native references. The number of native
/// symbols and the program interpreter.
fn check_dynamic(root: &Path, exe: &Path) -> Result<(usize, String), String> {
    let mut errors = Vec::new();
    let dynamic = output(Command::new("readelf").args(["-dW"]).arg(exe))?;
    let needed: Vec<&str> = dynamic.lines().filter(|l| l.contains("(NEEDED)")).filter_map(|l| l.split('[').nth(1)?.split(']').next()).collect();
    if needed != ["libc.so.6"] {
        errors.push(format!("native_dynamic: needs {needed:?}, expected only libc.so.6"));
    }
    let syms = output(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(exe))?;
    let mut refs: BTreeMap<String, String> = BTreeMap::new();
    for line in syms.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if let (Some(&"UND"), Some(sym)) = (f.get(6), f.get(7)) {
            if let Some((name, ver)) = sym.split_once('@') {
                if name.starts_with("niji_") {
                    refs.insert(name.to_string(), ver.trim_start_matches('@').to_string());
                }
            } else if sym.starts_with("niji_") {
                refs.insert((*sym).to_string(), String::new());
            }
        }
    }
    let want: BTreeMap<String, String> = crate::native::symbols(root)?.into_iter().filter(|(s, _)| !UNUSED.contains(&s.as_str())).collect();
    for (sym, node) in &want {
        match refs.get(sym) {
            Some(v) if v == node => {}
            Some(v) => errors.push(format!("native_dynamic: references {sym}@{v}, expected {sym}@{node}")),
            None => errors.push(format!("native_dynamic: does not reference {sym}")),
        }
    }
    for sym in refs.keys().filter(|s| !want.contains_key(*s)) {
        errors.push(format!("native_dynamic: references {sym}, which is not a native function it should use"));
    }
    let headers = output(Command::new("readelf").args(["-lW"]).arg(exe))?;
    let interp = headers.lines().find_map(|l| l.split("Requesting program interpreter: ").nth(1)).map(|s| s.trim_end_matches(']').to_string()).unwrap_or_default();
    if interp.is_empty() {
        errors.push("native_dynamic: no program interpreter".to_string());
    }
    if errors.is_empty() { Ok((refs.len(), interp)) } else { Err(errors.join("\n")) }
}

/// The functions of an `objdump -d -C` listing: demangled name -> (address, instruction lines).
fn functions(asm: &str) -> BTreeMap<String, (u64, Vec<String>)> {
    let mut out = BTreeMap::new();
    let mut current: Option<(String, u64, Vec<String>)> = None;
    for line in asm.lines() {
        // A header: `000000000020fdc0 <name>:`.
        let header = line.strip_suffix(">:").and_then(|l| l.split_once(" <")).and_then(|(a, n)| Some((u64::from_str_radix(a.trim(), 16).ok()?, n)));
        if let Some((addr, name)) = header {
            if let Some((n, a, body)) = current.take() {
                out.insert(n, (a, body));
            }
            current = Some((name.to_string(), addr, Vec::new()));
        } else if let Some((_, _, body)) = current.as_mut() {
            if line.contains(":\t") {
                body.push(line.to_string());
            }
        }
    }
    if let Some((n, a, body)) = current {
        out.insert(n, (a, body));
    }
    out
}

/// The 8-byte words of an `objdump -s -j .got` listing, by address.
fn got_words(dump: &str) -> BTreeMap<u64, u64> {
    let mut bytes = BTreeMap::new();
    for line in dump.lines() {
        let mut fields = line.split_whitespace();
        let Some(addr) = fields.next().and_then(|a| u64::from_str_radix(a, 16).ok()) else { continue };
        let mut at = addr;
        // Up to four groups of eight hex digits; the ASCII column after them is not hex.
        for group in fields.take(4).take_while(|g| g.len() == 8 && g.bytes().all(|b| b.is_ascii_hexdigit())) {
            for i in (0..8).step_by(2) {
                if let Ok(b) = u8::from_str_radix(&group[i..i + 2], 16) {
                    bytes.insert(at, b);
                }
                at += 1;
            }
        }
    }
    let mut words = BTreeMap::new();
    for &a in bytes.keys() {
        let word: Option<Vec<u8>> = (0..8).map(|i| bytes.get(&(a + i)).copied()).collect();
        if let Some(w) = word.and_then(|w| <[u8; 8]>::try_from(w).ok()) {
            words.insert(a, u64::from_le_bytes(w));
        }
    }
    words
}

/// Step 6's build, the arguments after `cargo`: the release profile (fat LTO, one codegen unit), the longest build of
/// the step on a train that changes the workspace crates. The train's prebuild (`overlap.rs`,
/// GATE-VARIANT-BUILD-OVERLAP-2) runs the same command ahead, so the step finds it fresh.
pub const SECURE_ZERO_BUILD: [&str; 10] = ["rustc", "-q", "--release", "-p", "niji-boundary", "--example", "secure_zero_codegen", "--", "-C", "relocation-model=static"];

/// Step 6: the proof that `niji_secure_zero`'s zeroing survives where a plain one is
/// removed (D-X.11; the module documentation). A summary of what was seen.
fn check_secure_zero(root: &Path) -> Result<String, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(&cargo).current_dir(root).args(SECURE_ZERO_BUILD))?;
    let exe = root.join("target/release/examples/secure_zero_codegen");
    let funcs = functions(&output(Command::new("objdump").args(["-d", "--no-show-raw-insn", "-C"]).arg(&exe))?);
    let got = got_words(&output(Command::new("objdump").args(["-s", "-j", ".got"]).arg(&exe))?);
    // The barrier's address; absent if nothing calls it (then nothing is linked in).
    let barrier = funcs.get("niji_machine_barrier").map(|f| f.0);
    let body = |name: &str| -> Result<&Vec<String>, String> {
        funcs.iter().find(|(n, _)| n.ends_with(&format!("::{name}"))).map(|(_, (_, b))| b).ok_or(format!("secure_zero_codegen: no function {name} (inlined or folded?)"))
    };
    let is_call = |l: &str| l.contains("\tcall ") || l.contains("\tjmp ");
    let zeroes = |l: &str| l.contains("rep stos") || (is_call(l) && l.contains("<memset"));
    // A call to the barrier: direct, or through a GOT slot holding its address.
    let to_barrier = |l: &str| {
        is_call(l)
            && (l.contains("<niji_machine_barrier>")
                || (l.contains("(%rip)") && l.split('#').nth(1).and_then(|t| t.split_whitespace().next()).and_then(|a| u64::from_str_radix(a, 16).ok()).and_then(|slot| got.get(&slot)).is_some_and(|&a| Some(a) == barrier)))
    };
    let mut errors = Vec::new();
    for control in ["dead_fill", "dead_wipe_without_barrier"] {
        let b = body(control)?;
        if b.iter().any(|l| zeroes(l)) {
            errors.push(format!("secure_zero_codegen: {control} still zeroes its dead buffer: this build does not show that dead zeroing is removed"));
        }
        if b.iter().any(|l| to_barrier(l)) {
            errors.push(format!("secure_zero_codegen: {control} calls the barrier"));
        }
    }
    let b = body("dead_secure_zero")?;
    let zero_at = b.iter().position(|l| zeroes(l));
    let barrier_at = b.iter().position(|l| to_barrier(l));
    match (zero_at, barrier_at) {
        (Some(z), Some(c)) if z < c => {
            if !b.iter().take(z).any(|l| l.contains("$0x1000,")) {
                errors.push("secure_zero_codegen: dead_secure_zero zeroes, but not visibly 0x1000 bytes".to_string());
            }
        }
        (None, _) => errors.push("secure_zero_codegen: dead_secure_zero's zeroing was optimised away".to_string()),
        (_, None) => errors.push("secure_zero_codegen: dead_secure_zero does not call niji_machine_barrier".to_string()),
        _ => errors.push("secure_zero_codegen: dead_secure_zero calls the barrier before zeroing".to_string()),
    }
    if errors.is_empty() {
        Ok("niji_secure_zero under fat LTO: the 4096-byte zeroing of a dead buffer stays, before the barrier call, where fill(0) and an unbarriered wipe are removed".to_string())
    } else {
        Err(errors.join("\n"))
    }
}

/// A copy of `libc_so` in `dir` whose `DT_SONAME` tag is retagged `DT_CHECKSUM`, so a program
/// linked against it names it by path (#4537). `cargo xtask so` ships one (`libc-by-path.so`);
/// the examples here link `libc.so.6` by its soname.
pub(crate) fn libc_by_path(libc_so: &Path, dir: &Path) -> Result<PathBuf, String> {
    let mut so = fs::read(libc_so).map_err(|e| format!("{}: {e}", libc_so.display()))?;
    let word = |so: &[u8], at: usize, n: usize| so.get(at..at.saturating_add(n)).map_or(0, |b| b.iter().rev().fold(0usize, |v, &x| v.wrapping_shl(8) | usize::from(x)));
    let (phoff, phentsize, phnum) = (word(&so, 0x20, 8), word(&so, 0x36, 2), word(&so, 0x38, 2));
    // PT_DYNAMIC (2): its file offset and size.
    let ph = (0..phnum).map(|i| phoff.wrapping_add(i.wrapping_mul(phentsize))).find(|&p| word(&so, p, 4) == 2).ok_or("libc.so.6 has no PT_DYNAMIC")?;
    let (off, len) = (word(&so, ph.wrapping_add(8), 8), word(&so, ph.wrapping_add(32), 8));
    // DT_SONAME (14) becomes DT_CHECKSUM (0x6ffffdf8).
    let at = (off..off.saturating_add(len)).step_by(16).find(|&o| word(&so, o, 8) == 14).ok_or("libc.so.6 has no DT_SONAME")?;
    so.get_mut(at..at.saturating_add(8)).ok_or("DT_SONAME entry out of the file")?.copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let out = dir.join("libc-by-path.so");
    fs::write(&out, &so).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(out)
}

/// Step 1: the products, built if `target/niji` lacks one. Their paths: `libc.a`,
/// `libc.so.6`, `niji-crt1.o`.
pub(crate) fn products(root: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let niji = root.join("target/niji");
    let (libc_a, libc_so, crt1) = (niji.join("libc.a"), niji.join("libc.so.6"), niji.join("niji-crt1.o"));
    if !(libc_a.is_file() && libc_so.is_file() && crt1.is_file()) {
        crate::so::run_so(root)?;
    }
    Ok((libc_a, libc_so, crt1))
}

/// Step 3: the link helpers in `target/niji/native` (also used by `cargo xtask rust-dylib`):
/// the directory, the driver `niji-cc`, `nounwind.o` and `personality.o`.
pub(crate) fn link_helpers(root: &Path) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), String> {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let crt1 = root.join("target/niji/niji-crt1.o");
    let dir = root.join("target/niji/native");
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let driver = dir.join("niji-cc");
    let script = format!(
        "#!/bin/sh\n# @generated by `cargo xtask native`: the C compiler driver with libniji's start object first.\nexec {} {} \"$@\"\n",
        quote(&cc),
        quote(&crt1.to_string_lossy())
    );
    fs::write(&driver, script).map_err(|e| format!("{}: {e}", driver.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&driver, fs::Permissions::from_mode(0o755)).map_err(|e| format!("{}: {e}", driver.display()))?;
    }
    let nounwind = dir.join("nounwind.o");
    run(Command::new(&cc).args(["-c", "-O2", "-fno-asynchronous-unwind-tables"]).arg(root.join("crates/native/link/nounwind.c")).arg("-o").arg(&nounwind))?;
    let personality = dir.join("personality.o");
    run(Command::new(&cc).args(["-c", "-O2", "-fno-asynchronous-unwind-tables"]).arg(root.join("crates/native/link/personality.c")).arg("-o").arg(&personality))?;
    Ok((dir, driver, nounwind, personality))
}

/// The crate's features each checked and tested on its own (step 2 of [`run_native`]).
pub const CRATE_FEATURES: [&str; 2] = ["static", "dynamic"];

/// Step 2's cargo commands for `feature`, the arguments after `cargo`: clippy, then the unit tests. The train's
/// prebuild (`overlap.rs`, GATE-VARIANT-BUILD-OVERLAP) builds the same ahead.
pub fn crate_steps(feature: &str) -> [Vec<&str>; 2] {
    [
        vec!["clippy", "-q", "-p", "niji-native", "--all-targets", "--features", feature, "--", "-D", "warnings"],
        vec!["test", "-q", "-p", "niji-native", "--lib", "--features", feature],
    ]
}

pub fn run_native(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let (libc_a, libc_so, _) = products(root)?;

    // 2. The crate on its own, with each feature.
    for feature in CRATE_FEATURES {
        for args in crate_steps(feature) {
            run(Command::new(&cargo).current_dir(root).args(args))?;
        }
    }

    // 3. The link helpers.
    let (dir, driver, _, personality) = link_helpers(root)?;

    let arg = |a: &str| vec!["-C".to_string(), a.to_string()];
    let link_arg = |p: &Path| arg(&format!("link-arg={}", p.display()));
    let mut common = Vec::new();
    common.extend(arg(&format!("linker={}", driver.display())));
    common.extend(arg("linker-features=-lld"));
    common.extend(arg("link-arg=-nostartfiles"));
    common.extend(arg("link-arg=-nostdlib"));

    // 4. The static example: libgcc_eh in a group with `libc.a` (each needs the other).
    let mut link = common.clone();
    link.extend(arg("relocation-model=static"));
    link.extend(arg("target-feature=+crt-static"));
    link.extend(arg("link-arg=-Wl,--start-group"));
    link.extend(link_arg(&libc_a));
    link.extend(arg("link-arg=-lgcc_eh"));
    link.extend(arg("link-arg=-Wl,--end-group"));
    link.extend(arg("link-arg=-lgcc"));
    let exe = build(root, "native_static", "static", &link)?;
    check_static(root, &exe, &dir)?;

    // 5. The dynamic example.
    let mut link = common;
    link.extend(link_arg(&personality));
    link.extend(link_arg(&libc_so));
    link.extend(arg("link-arg=-lgcc_eh"));
    link.extend(arg("link-arg=-lgcc"));
    let exe = build(root, "native_dynamic", "dynamic", &link)?;
    let (count, interp) = check_dynamic(root, &exe)?;

    // 5b. The same example run under libniji's `ld.so` (D-27.24): linked the same way with that
    // loader as its interpreter, it needs `libc.so.6` by name and the loader finds it on
    // `LD_LIBRARY_PATH`; its output must be the static one's without the static-only steps
    // (`expected("dynamic")`).
    let ld = root.join("target/niji/ld-linux-x86-64.so.2");
    link.extend(arg(&format!("link-arg=-Wl,--dynamic-linker={}", ld.display())));
    let exe = build(root, "native_dynamic", "dynamic", &link)?;
    let niji = root.join("target/niji");
    let niji = niji.to_string_lossy();
    let mut errors = run_example(root, "native_dynamic", &exe, &dir, &expected("dynamic"), Launch { loader: None, library_path: Some(&niji) })?;
    errors.extend(unwinder_linked("native_dynamic", &exe)?);
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    // 6. The zeroing proof.
    let proof = check_secure_zero(root)?;

    let steps = |linkage| expected(linkage).lines().filter(|l| l.starts_with("ok ")).count();
    let (stat, dynamic) = (steps("static"), steps("dynamic"));
    println!("native: niji-native clean with each feature; static example ran ({stat} steps, output as expected); dynamic example linked (NEEDED libc.so.6, {count} native symbols at their nodes, interpreter {interp}) and ran under libniji's ld.so ({dynamic} steps, output as expected); both with libgcc_eh's _Unwind_Resume; {proof}");
    Ok(())
}
