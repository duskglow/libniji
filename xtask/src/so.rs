//! `cargo xtask so`: build the products (implementation-plan.md §6 phase 4).
//!
//! 1. `crates/libc-so` as a static archive: `target/niji/libc.a`.
//!    Before both products are made from it, the library's own calls to `memcpy`, `memmove`
//!    and `memset` are pointed at its internal entries and made direct (D-X.15, `copies.rs`).
//! 2. The version script: every symbol the archive defines that `spec/abi/versions.tsv` gives a
//!    default version in `libc.so.6`, grouped by version node; then the native C ABI's symbols
//!    (`spec/abi/native.tsv`, D-X.10) in their nodes `NIJI_NATIVE_<n>`, each of which the
//!    archive must define; everything else is local (the C layer's `niji_sys_*` and the other
//!    internal `niji_*` names among it). Compat versions (`sym@VER` without `@@`) come from
//!    the generated `.symver` stubs of `csys/src/machine/compat_aliases.S` (`compat.rs`, LG-1),
//!    assembled here and linked into libc.so.6 only (R15-2); each is checked as exported.
//! 3. The shared object, linked from that archive with the script and soname `libc.so.6`:
//!    `target/niji/libc.so.6`. Its dynamic symbol table is then checked: every native symbol
//!    is exported as `name@@NIJI_NATIVE_<n>`, and no other `niji_` name is exported.
//! 4. The start object from `csys/src/machine/entry.S`: `target/niji/niji-crt1.o`, and from the
//!    same file the static-PIE start object `target/niji/niji-rcrt1.o` (D-27.10); the profiling
//!    start object for `-pg` programs from `csys/start/gcrt1.S`: `target/niji/niji-gcrt1.o`.
//!    SL-CRT: `niji-grcrt1.o` (the same file over the static-PIE start, for `-pg -static-pie`),
//!    and `niji-crti.o`, `niji-crtn.o`, `niji-Mcrt1.o` from `csys/start/<name>.S`.
//!    Then the link-time archive `target/niji/libc_nonshared.a` from `csys/nonshared/` (each
//!    member checked: it defines exactly its names, all hidden) and the installed `libc.so`
//!    linker script naming it with libc.so.6 and the loader (D-27.28).
//! 5. Placeholders (`placeholders.rs`, D-27.9): `libpthread.so.0`, `libdl.so.2`, `librt.so.1`, `libutil.so.1`,
//!    `libanl.so.1`, `libc_malloc_debug.so.0` from versions.tsv, their empty archives, and an
//!    empty `libresolv.a` (D-16.6: libresolv's symbols are in `libc.a`).
//!
//! 7. The libm products (`run_libm`, D-10.7; compat versions from `crates/libm-so/compat_aliases.S`, LG-4): `target/niji/libm.a` (one object of the math exports,
//!    everything else local) and `libm.so.6` (linked against `libc.so.6`; it cannot be loaded until
//!    phase 14), both checked with `nm`/`readelf`.
//!
//! One product build runs per tree at a time: `run_so_as` takes an exclusive `flock` on
//! `target/product/.lock` (a second `cargo xtask so` says so and waits). Every product is written
//! under a temporary name (`.<name>.tmp`) and renamed into place, so a reader never sees a
//! half-written archive, and the archives are checked (every member is ELF) before they are
//! published (XTASK-SO-ATOMIC; two concurrent builds had left `libc.a` with zeroed members).
//!
//! The product crate lives outside the workspace (a `no_std` cdylib), so it builds in its own
//! target directory, `target/product` (the interpreter, built with other flags, in `target/product/ld-pie`, so that
//! no build rebuilds another's dependencies: [`ProductBuild`]). The products go to `target/niji`, never to a directory
//! Cargo puts on `LD_LIBRARY_PATH` (`target/release`): a `libc.so.6` there would replace the
//! host's C library for every build script and test Cargo runs.

use crate::hotlists::Layout;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{cmd:?} failed: {status}")) }
}

/// [`run`], then its `step: so/<phase> <seconds>s` line (also when it failed): the cargo builds of `cargo xtask so`.
pub(crate) fn run_timed(phase: &str, cmd: &mut Command) -> Result<(), String> {
    let started = std::time::Instant::now();
    let r = run(cmd);
    println!("{}", phase_line(phase, started.elapsed()));
    r
}

/// The line one phase of `cargo xtask so` prints (PLANTS-BUILD-2): the gate's `step:` format ([`crate::steptime`]) with
/// the name `so/<phase>`, so a log reader that greps `step:` finds it and the gate's own summary, which leaves out
/// names with a `/` (they are parts of a step), does not count it twice.
fn phase_line(phase: &str, d: std::time::Duration) -> String {
    crate::steptime::line(&format!("so/{phase}"), d)
}

/// The phases of one `run_so_as`: each [`Phases::mark`] prints the time since the previous mark (or the start).
struct Phases(std::time::Instant);

impl Phases {
    fn mark(&mut self, phase: &str) {
        println!("{}", phase_line(phase, self.0.elapsed()));
        self.0 = std::time::Instant::now();
    }
}

/// The exclusive lock of one product directory (`<product>/.lock`), held until dropped. Two
/// product builds in one tree used to post-process the same archive at once and left `libc.a`
/// with zeroed members (XTASK-SO-ATOMIC); the second now waits for the first.
pub(crate) struct ProductLock(#[allow(dead_code)] fs::File); // held for its lifetime: closing the file releases the lock

/// Take the exclusive `flock` of `<product>/.lock`, saying so when it has to wait.
// xtask is host tooling built with the pinned stable toolchain (rust-toolchain.toml), not the
// MSRV of the library crates; `File::lock` needs 1.89.
#[allow(clippy::incompatible_msrv)]
pub(crate) fn lock_product_dir(product: &Path) -> Result<ProductLock, String> {
    fs::create_dir_all(product).map_err(|e| format!("{}: {e}", product.display()))?;
    lock_exclusive(&product.join(".lock"), "so: another product build")
}

/// Take the exclusive `flock` of the file `path` (made if absent), held until the returned lock is
/// dropped; when another holder has it, print `<who> holds <path>; waiting for it to finish` and wait.
#[allow(clippy::incompatible_msrv)]
pub(crate) fn lock_exclusive(path: &Path, who: &str) -> Result<ProductLock, String> {
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            eprintln!("{who} holds {}; waiting for it to finish", path.display());
            file.lock().map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Err(fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
    }
    Ok(ProductLock(file))
}

/// The temporary name a product is written under before [`publish`] renames it into place
/// (same directory, so the rename is atomic): `<dir>/.<name>.tmp`. The product lock is held
/// while it exists, so one fixed name per product is enough and nothing piles up.
pub(crate) fn tmp_name(path: &Path) -> std::path::PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.tmp"))
}

/// Rename the finished `tmp` over `dst`: a reader sees the old product or the new one, never a
/// half-written file. An archive the build made gets the shadow-stack property on each member first.
pub(crate) fn publish(tmp: &Path, dst: &Path) -> Result<(), String> {
    // D-X.164: every archive libniji ships has the shadow-stack property on each member.
    if dst.extension().is_some_and(|e| e == "a") {
        crate::cetnote::mark_archive(tmp)?;
    }
    publish_verbatim(tmp, dst)
}

/// [`publish`] without touching the bytes: for files copied from an earlier build (`import`),
/// which must stay identical to the manifest they were checked against.
pub(crate) fn publish_verbatim(tmp: &Path, dst: &Path) -> Result<(), String> {
    fs::rename(tmp, dst).map_err(|e| format!("rename {} -> {}: {e}", tmp.display(), dst.display()))
}

/// Every member of the `ar` archive `path` must be an ELF object (`\x7fELF`). The symbol-table
/// and long-name members are skipped. A zeroed member means the archive was written to while it
/// was being rebuilt (two product builds at once); it is reported here, not as a later
/// `readelf: wrong magic bytes`.
fn check_archive_elf(path: &Path) -> Result<(), String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    archive_elf_errors(&data).map_err(|e| format!("{}: {e}", path.display()))
}

fn archive_elf_errors(data: &[u8]) -> Result<(), String> {
    if !data.starts_with(b"!<arch>\n") {
        return Err("not an ar archive (bad magic); the product build was interrupted or corrupted - was another build running in this tree?".into());
    }
    let (mut pos, mut members, mut bad, mut first) = (8usize, 0usize, 0usize, String::new());
    while pos + 60 <= data.len() {
        let header = &data[pos..pos + 60];
        let name = String::from_utf8_lossy(&header[..16]).trim_end().to_string();
        let size = String::from_utf8_lossy(&header[48..58]).trim().parse::<usize>().map_err(|_| format!("bad member header at byte {pos} (size field not a number)"))?;
        let body = pos + 60;
        if &header[58..60] != b"`\n" || body + size > data.len() {
            return Err(format!("bad member header at byte {pos}: the archive is truncated or corrupt - was another build running in this tree?"));
        }
        if !matches!(name.as_str(), "/" | "//" | "/SYM64/" | "__.SYMDEF" | "__.SYMDEF SORTED") {
            members += 1;
            if !data[body..body + size].starts_with(b"\x7fELF") {
                bad += 1;
                if first.is_empty() {
                    first = name;
                }
            }
        }
        pos = body + size + (size & 1);
    }
    if bad > 0 {
        return Err(format!("{bad} of {members} members are not ELF objects (first: member {first:?}); the archive was corrupted, most likely by two product builds running in one tree at once"));
    }
    Ok(())
}

/// The function the static-PIE start calls before the image is relocated (D-27.10), and the
/// linker-defined symbol it must reach PC-relatively.
const BOOT_ANCHOR: &str = "niji_link_image_header";
const BOOT_ANCHOR_TARGET: &str = "__ehdr_start";

/// D-27.10: the archive member defining [`BOOT_ANCHOR`] (`csys/src/adapter/image_anchor.c`, alone
/// in its file) references [`BOOT_ANCHOR_TARGET`] and has no GOT-typed relocation. A static PIE
/// runs that function before its GOT is relocated: a GOT-indirect read there returns the
/// link-time address (a weak declaration of the symbol makes the compiler emit one).
fn boot_anchor_pc_relative(archive: &Path) -> Result<(), String> {
    let out = Command::new("readelf").args(["-rsW"]).arg(archive).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -rs {} failed", archive.display()));
    }
    boot_anchor_errors(&String::from_utf8_lossy(&out.stdout)).map_err(|e| format!("{}: {e}", archive.display()))
}

/// The check of [`boot_anchor_pc_relative`] on `readelf -rsW` text of an archive (one
/// `File: archive(member)` block per member).
pub fn boot_anchor_errors(readelf: &str) -> Result<(), String> {
    let defines = |l: &str| {
        let f: Vec<&str> = l.split_whitespace().collect();
        f.len() == 8 && f[0].ends_with(':') && f[3] == "FUNC" && f[6] != "UND" && f[7] == BOOT_ANCHOR
    };
    let Some(member) = readelf.split("\nFile: ").find(|m| m.lines().any(defines)) else {
        return Err(format!("no member defines {BOOT_ANCHOR} (D-27.10: the static-PIE start's anchor)"));
    };
    let name = member.lines().next().unwrap_or("?");
    // A relocation line: offset, info, type, value, name (+ addend).
    let relocs = member.lines().filter(|l| l.split_whitespace().nth(2).is_some_and(|t| t.starts_with("R_")));
    let got: Vec<&str> = relocs.clone().filter(|l| l.split_whitespace().nth(2).is_some_and(|t| t.contains("GOT"))).collect();
    if let Some(first) = got.first() {
        return Err(format!(
            "{name}: {BOOT_ANCHOR} is reached through the GOT ({} GOT-typed relocations; first: {}): a static PIE reads it before relocation (D-27.10); declare {BOOT_ANCHOR_TARGET} hidden and not weak",
            got.len(),
            first.trim()
        ));
    }
    if !relocs.clone().any(|l| l.split_whitespace().nth(4) == Some(BOOT_ANCHOR_TARGET)) {
        return Err(format!("{name}: {BOOT_ANCHOR} does not reference {BOOT_ANCHOR_TARGET} (D-27.10)"));
    }
    Ok(())
}

/// D-27.10: the static-PIE start object (`niji-rcrt1.o`) runs before the executable is
/// relocated, so it has no GOT-typed relocation (a GOT slot still holds a link-time address).
fn start_object_pc_relative(object: &Path) -> Result<(), String> {
    let out = Command::new("readelf").args(["-rW"]).arg(object).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -r {} failed", object.display()));
    }
    start_object_errors(&String::from_utf8_lossy(&out.stdout)).map_err(|e| format!("{}: {e}", object.display()))
}

/// The check of [`start_object_pc_relative`] on `readelf -rW` text of one object: no relocation
/// whose type names the GOT, and the call of the relocating start is there.
pub fn start_object_errors(readelf: &str) -> Result<(), String> {
    let relocs: Vec<&str> = readelf.lines().filter(|l| l.split_whitespace().nth(2).is_some_and(|t| t.starts_with("R_"))).collect();
    if let Some(first) = relocs.iter().find(|l| l.split_whitespace().nth(2).is_some_and(|t| t.contains("GOT"))) {
        return Err(format!("the static-PIE start object reaches a symbol through the GOT ({}): it runs before relocation (D-27.10)", first.trim()));
    }
    if !relocs.iter().any(|l| l.split_whitespace().nth(4) == Some(STATIC_PIE_START)) {
        return Err(format!("the static-PIE start object does not call {STATIC_PIE_START} (D-27.10)"));
    }
    Ok(())
}

/// SL-CRT: the start files with no `_start`, each `csys/start/<name>.S` assembled alone into
/// `target/niji/niji-<name>.o` (installed as `<name>.o`), and niji-gcc's `niji-unwinder.o`
/// (the program's own unwinder offered to the C library, D-22.24; installed under that name).
const START_FILES: [&str; 4] = ["crti", "crtn", "Mcrt1", "unwinder"];

/// The relocating start that `niji-rcrt1.o`'s `_start` calls (D-27.10).
const STATIC_PIE_START: &str = "niji_start_main_static_pie";

/// Symbols defined (globally) in an archive or object, by `nm`.
fn defined(path: &Path) -> Result<BTreeSet<String>, String> {
    let out = Command::new("nm").args(["-g", "--defined-only", "-P"]).arg(path).output().map_err(|e| format!("nm: {e}"))?;
    if !out.status.success() {
        return Err(format!("nm {} failed", path.display()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split_whitespace().next()).filter(|s| !s.ends_with(':')).map(str::to_string).collect())
}

/// Every generated compat version exported by `so` as `name@VERSION`, and no compat version that
/// `spec/abi/versions.tsv` lacks for `lib` (LG-1; `libm.so.6`: LG-4). The number of compat versions.
/// `libc.so.6`'s only other non-default exports are the opt-in's registered pairs
/// ([`owner_registered`]); [`take_owner_node`] checks that each of them is exported, non-default.
fn check_compat_exports(root: &Path, so: &Path, lib: &str, compat: &[crate::compat::Entry]) -> Result<usize, String> {
    let out = Command::new("readelf").args(["--dyn-syms", "-W"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf {} failed", so.display()));
    }
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let mut rows: Vec<(String, String)> = if lib == "libc.so.6" { owner_registered() } else { Vec::new() };
    rows.extend(table
        .lines()
        .skip(1)
        .filter_map(|l| match l.split('\t').collect::<Vec<_>>().as_slice() {
            [l, sym, ver, "compat", ..] if *l == lib => Some(((*sym).to_string(), (*ver).to_string())),
            _ => None,
        }));
    let problems = crate::compat::export_problems(lib, &String::from_utf8_lossy(&out.stdout), compat, &rows);
    if problems.is_empty() { Ok(compat.len()) } else { Err(format!("compat versions of {lib}:\n  {}", problems.join("\n  "))) }
}

/// The version script for the symbols in `have` (`libc.so.6`, with the native C ABI's nodes).
pub fn version_script(root: &Path, have: &BTreeSet<String>) -> Result<(String, usize), String> {
    lib_version_script(root, have, "libc.so.6", true)
}

/// The version script of library `lib_name` for the symbols in `have`: their default versions in
/// `spec/abi/versions.tsv`, then (with `native_nodes`) the native C ABI's nodes.
fn lib_version_script(root: &Path, have: &BTreeSet<String>, lib_name: &str, native_nodes: bool) -> Result<(String, usize), String> {
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let mut nodes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut compat_nodes: BTreeSet<String> = BTreeSet::new();
    for line in table.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        if let [lib, sym, ver, binding, ..] = f.as_slice() {
            if *lib == lib_name && *binding == "default" && have.contains(*sym) {
                nodes.entry((*ver).to_string()).or_default().insert((*sym).to_string());
            }
            // A compat version exists when the inputs define the `.symver` alias `sym@VER`
            // itself (single `@`: a non-default version, D-27.4; `compat.rs`). Its node must
            // exist; a compat-only name (no default definition) is also listed in it. A name
            // that has a default version is not: listing it twice would move the default.
            if *lib == lib_name && *binding == "compat" && have.contains(&format!("{sym}@{ver}")) {
                let node = nodes.entry((*ver).to_string()).or_default();
                compat_nodes.insert((*ver).to_string());
                if !have.contains(*sym) {
                    node.insert((*sym).to_string());
                }
            }
        }
    }
    // The reference's nodes no symbol carries (GLIBC_ABI_DT_RELR; crate::empty_versions): defined
    // empty, so a program that requires one starts. Each names the reference's parent (the table's)
    // and carries `local: *`: ld flags a node with no pattern WEAK, and the reference's are not
    // (crate::empty_versions::check compares the flags and the parent).
    let empty: BTreeMap<String, String> = crate::empty_versions::nodes(root, lib_name)?.into_iter().collect();
    for ver in empty.keys() {
        nodes.entry(ver.clone()).or_default();
    }
    // Node order: GLIBC_2.2.5 < GLIBC_2.3 < ... numerically, then the named GLIBC_ nodes
    // (GLIBC_ABI_DT_RELR), GLIBC_PRIVATE last.
    let key = |v: &str| -> (u32, Vec<u32>, String) {
        match v.strip_prefix("GLIBC_") {
            Some("PRIVATE") | None => (2, Vec::new(), v.to_string()),
            Some(n) if n.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) => (0, n.split('.').map(|p| p.parse().unwrap_or(0)).collect(), String::new()),
            Some(_) => (1, Vec::new(), v.to_string()),
        }
    };
    let mut order: Vec<&String> = nodes.keys().collect();
    order.sort_by_key(|v| key(v));
    // `local: *` goes in the first node that holds no compat alias: ld hides a `sym@VER` alias
    // whose own node's `local: *` matches its base name (checked with GNU ld 2.42, LG-1).
    let local_node = order.iter().position(|v| !compat_nodes.contains(*v)).ok_or_else(|| format!("{lib_name}: every version node holds a compat alias; no node can carry `local: *`"))?;
    let mut script = String::from("/* @generated by `cargo xtask so` from spec/abi/versions.tsv and spec/abi/native.tsv. */\n");
    let mut count = 0;
    let mut prev: Option<&String> = None;
    for (i, v) in order.iter().enumerate() {
        // A node that only carries compat aliases lists nothing: `global:` with no names is a
        // syntax error to ld.
        script.push_str(&format!("{v} {{\n"));
        if !nodes[*v].is_empty() {
            script.push_str("  global:\n");
        }
        for s in &nodes[*v] {
            script.push_str(&format!("    {s};\n"));
            // The count is of default versions (`name@@VER`); a compat-only name listed for its
            // `.symver` alias (LG-1, LG-4) exports `name@VER` and is checked on its own.
            if have.contains(s) {
                count += 1;
            }
        }
        if i == local_node || (empty.contains_key(*v) && !compat_nodes.contains(*v)) {
            script.push_str("  local:\n    *;\n");
        }
        match empty.get(*v).or(prev) {
            Some(p) => script.push_str(&format!("}} {p};\n")),
            None => script.push_str("};\n"),
        }
        prev = Some(v);
    }
    if !native_nodes {
        return Ok((script, count));
    }
    // The native C ABI (D-X.10): its own nodes, from its own table; each node extends the
    // previous one.
    let mut native: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (sym, node) in crate::native::symbols(root)? {
        if !have.contains(&sym) {
            return Err(format!("libc.a does not define the native symbol {sym} ({node})"));
        }
        native.entry(node).or_default().insert(sym);
    }
    let mut prev: Option<String> = None;
    for node in crate::native::node_order(&native.keys().cloned().collect()) {
        script.push_str(&format!("{node} {{\n  global:\n"));
        for s in &native[&node] {
            script.push_str(&format!("    {s};\n"));
            count += 1;
        }
        match &prev {
            Some(p) => script.push_str(&format!("}} {p};\n")),
            None => script.push_str("};\n"),
        }
        prev = Some(node);
    }
    // The private start interface with libniji's `ld.so` (design §14, R14-12, D-27.22): its own node.
    script.push_str("NIJI_PRIVATE {\n  global:\n");
    for s in LIBC_PRIVATE {
        if !have.contains(*s) {
            return Err(format!("libc.a does not define the private symbol {s} (NIJI_PRIVATE)"));
        }
        script.push_str(&format!("    {s};\n"));
        count += 1;
    }
    // The aliases the forwarding libraries jump to (SL-SONAMES; `libresolv.so.2`): `--defsym`
    // in the link ([`forward_defsyms`]) defines each over libc.a's own name.
    for (alias, _) in forward_targets(root, have)? {
        script.push_str(&format!("    {alias};\n"));
        count += 1;
    }
    script.push_str("};\n");
    // The opt-in's node (D-27.29): only the `.symver` shims of OWNER_SHIMS name it, non-default.
    script.push_str(&format!("{OWNER_NODE} {{\n}};\n"));
    Ok((script, count))
}

/// The libniji-only version node of the opted-in registrations (DL-ATEXIT-OWNER, D-27.29).
pub const OWNER_NODE: &str = "NIJI_OWNER_1";
/// The names `libc.so.6` exports at [`OWNER_NODE`], each as a NON-default version only.
pub const OWNER_EXPORTS: &[&str] = &["at_quick_exit", "atexit", "pthread_atfork"];
/// The shims giving [`OWNER_EXPORTS`] their versions (linked into libc.so.6 only).
pub const OWNER_SHIMS: &str = "csys/owner/owner.S";
/// The opt-in's `libc.so` script (`niji-owner/libc.so`): the interface stub instead of
/// libc_nonshared.a. Bare names, found on the library search path (`-L<dir>/niji-owner
/// -L<dir>`).
pub const OWNER_SO_SCRIPT: &str = "/* GNU ld script: libniji's C library, opted in to registrations without\n   libc_nonshared.a (D-27.29). libc-owner.so is a link-time interface stub:\n   the program then needs NIJI_OWNER_1 of libc.so.6 and runs only on libniji. */\nOUTPUT_FORMAT(elf64-x86-64)\nGROUP ( libc-owner.so AS_NEEDED ( ld-linux-x86-64.so.2 ) )\n";

/// The opt-in's registered non-default exports: each of [`OWNER_EXPORTS`] at [`OWNER_NODE`] and
/// nothing else (an export at the node under any other name stays a compat-export problem).
fn owner_registered() -> Vec<(String, String)> {
    OWNER_EXPORTS.iter().map(|n| ((*n).to_string(), OWNER_NODE.to_string())).collect()
}

/// Take the [`OWNER_NODE`] versions out of `exported` (they have no versions.tsv rows) and check
/// them: each of [`OWNER_EXPORTS`] exactly once, non-default, and no other name at the node.
pub fn take_owner_node(exported: &mut BTreeMap<String, BTreeMap<String, bool>>) -> Vec<String> {
    let mut errors = Vec::new();
    for name in OWNER_EXPORTS {
        match exported.get_mut(*name).and_then(|v| v.remove(OWNER_NODE)) {
            Some(false) => {}
            Some(true) => errors.push(format!("{name}@@{OWNER_NODE}: the opt-in must be a non-default version (a default link would bind it)")),
            None => errors.push(format!("{name}@{OWNER_NODE} not exported")),
        }
    }
    for (name, vers) in exported.iter() {
        if vers.contains_key(OWNER_NODE) {
            errors.push(format!("{name}: exported at {OWNER_NODE}, which holds only {OWNER_EXPORTS:?}"));
        }
    }
    exported.retain(|_, v| !v.is_empty());
    errors
}

/// `libc.so.6`'s forwarding aliases (SL-SONAMES) and the `libc.a` definition each names: the
/// name itself, or for a compat-only name its body `niji_compat_<name>` (LG-7, D-27.4).
fn forward_targets(root: &Path, have: &BTreeSet<String>) -> Result<Vec<(String, String)>, String> {
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let mut out = Vec::new();
    for (alias, name) in crate::placeholders::forwarded_names(&table)? {
        let compat = format!("niji_compat_{name}");
        let target = if have.contains(&name) {
            name
        } else if have.contains(&compat) {
            compat
        } else {
            return Err(format!("libc.a defines neither {name} nor {compat}, which {alias} (NIJI_PRIVATE) forwards to"));
        };
        out.push((alias, target));
    }
    Ok(out)
}

/// The `--defsym` link options that define `libc.so.6`'s forwarding aliases (SL-SONAMES).
/// Also [`REALLOC_OWN_NAME`] (D-X.225): the routing word starts closed, as libc.a's `realloc` member
/// makes it in a static program; local (the version script), absolute, so no relocation and no import.
fn forward_defsyms(root: &Path, have: &BTreeSet<String>) -> Result<Vec<String>, String> {
    let own = format!("-Wl,--defsym={REALLOC_OWN_NAME}={REALLOC_OWN_VALUE:#x}");
    Ok(forward_targets(root, have)?.into_iter().map(|(alias, target)| format!("-Wl,--defsym={alias}={target}")).chain(std::iter::once(own)).collect())
}

/// `libc.so.6`'s exports at `NIJI_PRIVATE` (design §14, D-27.22): what libniji's `ld.so` calls or reads.
/// `__niji_thread_db` is read by no part of libniji: a debugger's `libthread_db.so.1` finds it by
/// name (spec §22.10, D-22.17).
const LIBC_PRIVATE: &[&str] = &[
    "__niji_build_tag",
    "__niji_libc_early_init",
    "__niji_owner_unload",
    "__niji_resolv_block",
    "__niji_resolv_pfcode",
    "__niji_shstk_off",
    "__niji_stack_exec",
    "__niji_thread_db",
    "__niji_thread_walk",
];

/// The build tag `ld.so` and `libc.so.6` both carry (L14-10, D-27.22; linked in as [`tag_object`], BUILD-TAG-NARROW):
/// FNV-1a 64 over the product sources ([`tag_covers`]: `Cargo.lock`, `csys/`, `include/`, the product workspace's
/// manifest and lock, and the crates a product build compiles without their `tests/`, `benches/` and `examples/`;
/// paths sorted, each path then its bytes), so products built from different sources refuse each other, in a git
/// checkout or a synced copy alike.
///
/// CI-INSTR-REBUILDS (D-27.78): the hash used to cover all of `crates/`, so a change to a test file, a bench or a
/// crate no product compiles changed the tag, and with it every release library (the tag is an input of
/// `niji-boundary` and `niji-ld`, which everything else builds on): 7 to 8 minutes of cargo on the Zen 1 host for
/// products that came out the same. [`check_tag_covers`] holds the narrower set to what the builds read: after each
/// product build, every source file cargo's dep-info names must be one the hash covers, or the build fails.
///
/// BUILD-TAG-NARROW: the tag is no longer a compile input of any crate. It is assembled into an object
/// ([`tag_object`]) that the links of `libc.so.6`, `ld.so` and the freestanding programs take, so a source change
/// rebuilds only the crates that compile the changed file and their dependants, and a tag change alone relinks.
///
/// PLANTS-BUILD-2: a `cargo xtask plants` run sets [`PLANTS_TAG_ENV`] for every command it runs in its copy, so the
/// baseline and every mutant of one run build with that one constant tag. (Until BUILD-TAG-NARROW the tag was an
/// input of `niji-boundary` and `niji-ld`, so a changing hash rebuilt boundary in every product target directory
/// for a mutant that did not touch it.) Products outside a plants copy never see the variable: they keep the
/// hash. The ld.so start-up check (D-27.22) is unchanged: both products of one plants build carry the same tag.
fn build_tag(root: &Path) -> String {
    tag_or_hash(root, std::env::var(PLANTS_TAG_ENV).ok().as_deref())
}

/// The environment variable a plants run sets to give its copy's builds one constant tag ([`build_tag`]).
pub(crate) const PLANTS_TAG_ENV: &str = "NIJI_PLANTS_BUILD_TAG";

/// `fixed` (non-empty) as the tag, else [`source_hash_tag`] of `root`.
fn tag_or_hash(root: &Path, fixed: Option<&str>) -> String {
    match fixed {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => source_hash_tag(root),
    }
}

/// The hash tag of the product sources under `root`.
fn source_hash_tag(root: &Path) -> String {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target") {
                    walk(&p, out);
                }
            } else {
                out.push(p);
            }
        }
    }
    let crates = product_crates(root);
    let mut files = vec![root.join("Cargo.lock")];
    files.extend(TAG_DATA_FILES.iter().map(|f| root.join(f)).filter(|f| f.is_file()));
    for d in ["crates", "csys", "include"] {
        walk(&root.join(d), &mut files);
    }
    files.retain(|f| f.strip_prefix(root).is_ok_and(|rel| tag_covers(rel, &crates)));
    files.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for f in &files {
        eat(f.strip_prefix(root).unwrap_or(f).to_string_lossy().as_bytes());
        eat(&fs::read(f).unwrap_or_default());
    }
    format!("src-{h:016x}")
}

/// The directories of a crate that a library build never reads: cargo compiles them only for `cargo test`,
/// `cargo bench` and `cargo run --example` (CI-INSTR-REBUILDS).
const TAG_SKIPPED_DIRS: &[&str] = &["tests", "benches", "examples"];

/// The files outside `crates/`, `csys/` and `include/` that a product crate's source reads at compile time
/// (`include_bytes!`): niji-core's iconv alias table. [`check_tag_covers`] fails a build that reads another one.
const TAG_DATA_FILES: &[&str] = &["spec/encoding/iconv-aliases.tsv"];

/// Whether [`source_hash_tag`] covers `rel` (a path relative to the workspace root, a file or a directory a build
/// script watches): `Cargo.lock`, the [`TAG_DATA_FILES`], anything under `csys/` or `include/`, the product
/// workspace's `crates/Cargo.toml` and `crates/Cargo.lock`, and anything in a crate of `crates` ([`product_crates`])
/// outside its [`TAG_SKIPPED_DIRS`].
pub(crate) fn tag_covers(rel: &Path, crates: &BTreeSet<String>) -> bool {
    if TAG_DATA_FILES.iter().any(|f| rel == Path::new(f)) {
        return true;
    }
    let parts: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    match parts.as_slice() {
        ["Cargo.lock"] | ["crates", "Cargo.toml" | "Cargo.lock"] => true,
        ["csys" | "include", ..] => true,
        ["crates", c, rest @ ..] => crates.contains(*c) && !(rest.len() > 1 && TAG_SKIPPED_DIRS.contains(&rest[0])),
        _ => false,
    }
}

/// `p` with its `.` and `..` components resolved lexically (a build script names `crates/boundary/../../csys`).
fn lexical(p: &Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The `crates/` directory names a product build compiles: the product crates (the manifests of [`LIBC_BUILD`],
/// [`LIBM_BUILD`], [`LIBRESOLV_BUILD`], [`LD_BUILD`], [`LDCONFIG_BUILD`] and [`LOCALEDEF_BUILD`]) and, transitively, each path dependency
/// of theirs in a `[dependencies]` or `[build-dependencies]` table (a target's own tables too), a `workspace = true`
/// one looked up in the main workspace's `[workspace.dependencies]`. Never a `[dev-dependencies]` entry: a library
/// build does not compile those. A manifest read wrongly here cannot pass unnoticed: [`check_tag_covers`] fails the
/// build when a file it compiled lies outside the set.
pub(crate) fn product_crates(root: &Path) -> BTreeSet<String> {
    let ws: BTreeMap<String, String> = manifest_deps(&fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(), true).into_iter().filter_map(|(n, p)| Some((n, p?))).collect();
    let mut todo: Vec<String> = [&LIBC_BUILD, &LIBM_BUILD, &LIBRESOLV_BUILD, &LD_BUILD, &LDCONFIG_BUILD, &LOCALEDEF_BUILD].iter().filter_map(|b| Some(b.manifest.strip_prefix("crates/")?.strip_suffix("/Cargo.toml")?.to_string())).collect();
    let mut seen = BTreeSet::new();
    while let Some(c) = todo.pop() {
        if !seen.insert(c.clone()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join("crates").join(&c).join("Cargo.toml")) else { continue };
        for (name, path) in manifest_deps(&text, false) {
            let target = match path {
                Some(p) => lexical(&Path::new("crates").join(&c).join(p)),
                None => match ws.get(&name) {
                    Some(p) => lexical(Path::new(p)),
                    None => continue,
                },
            };
            let parts: Vec<&str> = target.components().filter_map(|x| x.as_os_str().to_str()).collect();
            if let ["crates", dep, ..] = parts.as_slice() {
                todo.push(dep.to_string());
            }
        }
    }
    seen
}

/// The path and workspace dependencies of a manifest: `(name, Some(path))` for `path = "..."`, `(name, None)` for
/// `workspace = true`; registry dependencies are left out (`Cargo.lock` covers them). `workspace`: read the
/// `[workspace.dependencies]` table (the main manifest) instead of the package's `[dependencies]`,
/// `[build-dependencies]` and `[target.<cfg>.…]` tables; `[dev-dependencies]` never.
fn manifest_deps(text: &str, workspace: bool) -> Vec<(String, Option<String>)> {
    /// `Some(None)`: a table of dependencies, one per line; `Some(Some(name))`: the table of one dependency.
    fn table(header: &str, workspace: bool) -> Option<Option<String>> {
        let kinds: &[&str] = if workspace { &["workspace.dependencies"] } else { &["dependencies", "build-dependencies"] };
        for k in kinds {
            let whole = header == *k || (!workspace && header.ends_with(&format!(".{k}")));
            if whole {
                return Some(None);
            }
            if let Some(i) = header.rfind(&format!("{k}.")) {
                let before = &header[..i];
                if (before.is_empty() || (!workspace && before.ends_with('.'))) && !header[i + k.len() + 1..].is_empty() {
                    return Some(Some(header[i + k.len() + 1..].trim_matches('"').to_string()));
                }
            }
        }
        None
    }
    /// `path = "..."` and `workspace = true` among `key = value` pairs.
    fn fields(pairs: &str) -> (Option<String>, bool) {
        let (mut path, mut ws) = (None, false);
        for part in pairs.split(',') {
            if let Some((k, v)) = part.split_once('=') {
                match k.trim() {
                    "path" => path = Some(v.trim().trim_matches('"').to_string()),
                    "workspace" => ws = v.trim() == "true",
                    _ => {}
                }
            }
        }
        (path, ws)
    }
    let mut out = Vec::new();
    let mut current: Option<Option<String>> = None;
    let mut one = (None, false);
    let flush = |current: &Option<Option<String>>, one: &(Option<String>, bool), out: &mut Vec<(String, Option<String>)>| {
        if let Some(Some(name)) = current
            && (one.0.is_some() || one.1) {
                out.push((name.clone(), one.0.clone()));
            }
    };
    for raw in text.lines() {
        let line = raw.split(" #").next().unwrap_or("").trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            flush(&current, &one, &mut out);
            one = (None, false);
            current = table(line.trim_matches(|c| c == '[' || c == ']').trim(), workspace);
            continue;
        }
        match &current {
            Some(None) => {
                if let Some((k, v)) = line.split_once('=') {
                    let (path, ws) = fields(v.trim().trim_start_matches('{').trim_end_matches('}'));
                    if path.is_some() || ws {
                        out.push((k.trim().trim_matches('"').to_string(), path));
                    }
                }
            }
            Some(Some(_)) => {
                let (path, ws) = fields(line);
                one = (path.or(one.0), ws || one.1);
            }
            None => {}
        }
    }
    flush(&current, &one, &mut out);
    out
}

/// The paths a cargo dep-info file (`<archive stem>.d`) names as the inputs of its first rule.
fn depinfo_paths(text: &str) -> Vec<std::path::PathBuf> {
    let Some((_, deps)) = text.lines().next().and_then(|l| l.split_once(": ")) else { return Vec::new() };
    let (mut out, mut cur, mut esc) = (Vec::new(), String::new(), false);
    for ch in deps.chars() {
        match (esc, ch) {
            (false, '\\') => esc = true,
            (false, ' ') => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur).into());
                }
            }
            (_, c) => {
                cur.push(c);
                esc = false;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur.into());
    }
    out
}

/// CI-INSTR-REBUILDS (D-27.78): after `build`'s cargo run, every file inside the workspace that the build read
/// (cargo's dep-info for the archive, and the absolute paths its build scripts watch) must be one the build tag
/// covers ([`tag_covers`]). A product source the hash missed would let two builds from different sources carry one
/// tag, so it fails the build, naming the files.
fn check_tag_covers(root: &Path, build: &ProductBuild, product: &Path, profile: Profile) -> Result<(), String> {
    let dir = build.target_dir(product).join(profile.name());
    let info = dir.join(format!("{}.d", build.archive.strip_suffix(".a").unwrap_or(build.archive)));
    let text = fs::read_to_string(&info).map_err(|e| format!("{}: {e} (the dep-info the build-tag check reads)", info.display()))?;
    let mut paths = depinfo_paths(&text);
    for e in fs::read_dir(dir.join("build")).into_iter().flatten().flatten() {
        for l in fs::read_to_string(e.path().join("output")).unwrap_or_default().lines() {
            if let Some(p) = l.strip_prefix("cargo:rerun-if-changed=").or_else(|| l.strip_prefix("cargo::rerun-if-changed="))
                && Path::new(p).is_absolute() {
                    paths.push(p.into());
                }
        }
    }
    missed_by_tag(root, &paths).map_or(Ok(()), |m| Err(format!("so: {} read {m}, which the build tag does not cover (NIJI_BUILD_TAG, D-27.78): extend `tag_covers` in xtask/src/so.rs", build.manifest)))?;
    check_boundary_watch(&dir.join("build"))
}

// The compiler's dependency-output parser `crates/boundary/build.rs` uses (one copy for both).
include!("../../crates/boundary/csys_deps.rs");

/// PRODUCT-BUILD-BOUNDARY-ONCE: niji-boundary's build script in `build` (a cargo target directory's `<profile>/build`)
/// watches what it compiles, so that a csys/ file it does not compile (a utility, a start file) leaves the crate
/// built and a file it compiles rebuilds it: it watches the sources' directory `csys/src`, not all of `csys/`, and
/// every file outside `csys/src` that its compiles read (their dependency output, `out/csys_*.d`). Each run of the
/// script that left dependency output is checked; a run of an older script (none) is not.
fn check_boundary_watch(build: &Path) -> Result<(), String> {
    for e in fs::read_dir(build).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("niji-boundary-")) {
        let deps: Vec<PathBuf> = fs::read_dir(e.path().join("out")).into_iter().flatten().flatten().map(|d| d.path()).filter(|p| p.extension().is_some_and(|x| x == "d")).collect();
        if deps.is_empty() {
            continue;
        }
        let output = e.path().join("output");
        let text = fs::read_to_string(&output).map_err(|err| format!("{}: {err}", output.display()))?;
        let watched: BTreeSet<PathBuf> = text.lines().filter_map(|l| l.strip_prefix("cargo:rerun-if-changed=").or_else(|| l.strip_prefix("cargo::rerun-if-changed="))).map(|p| lexical(Path::new(p))).collect();
        let Some(src) = watched.iter().find(|p| p.ends_with("csys/src")).cloned() else {
            return Err(format!("so: {} does not watch csys/src: a changed or added C source would leave niji-boundary built (PRODUCT-BUILD-BOUNDARY-ONCE)", output.display()));
        };
        if let Some(p) = watched.iter().find(|p| p.ends_with("csys")) {
            return Err(format!("so: {} watches all of {}: a change to a csys/ file it does not compile rebuilds niji-boundary in every product build (PRODUCT-BUILD-BOUNDARY-ONCE)", output.display(), p.display()));
        }
        let mut missed = BTreeSet::new();
        for d in &deps {
            let text = fs::read_to_string(d).map_err(|err| format!("{}: {err}", d.display()))?;
            missed.extend(depfile_paths(&text).iter().map(|p| lexical(p)).filter(|p| !p.starts_with(&src) && !watched.contains(p)));
        }
        if let Some(first) = missed.first() {
            return Err(format!("so: {} does not watch {} file(s) its compiles read (first {}): a change to them would leave niji-boundary built (PRODUCT-BUILD-BOUNDARY-ONCE)", output.display(), missed.len(), first.display()));
        }
    }
    Ok(())
}

/// The files of `paths` inside `root` (outside `target/`) that [`tag_covers`] leaves out, comma-separated; `None`
/// when there are none.
fn missed_by_tag(root: &Path, paths: &[std::path::PathBuf]) -> Option<String> {
    let crates = product_crates(root);
    let roots = [root.to_path_buf(), root.canonicalize().unwrap_or_else(|_| root.to_path_buf())];
    let missed: BTreeSet<String> = paths
        .iter()
        .filter_map(|p| {
            let p = lexical(p);
            let rel = roots.iter().find_map(|r| p.strip_prefix(r).ok())?;
            (!rel.starts_with("target") && !tag_covers(rel, &crates)).then(|| rel.display().to_string())
        })
        .collect();
    (!missed.is_empty()).then(|| missed.into_iter().collect::<Vec<_>>().join(", "))
}

/// Check `libc.so.6`'s dynamic symbol table: every native symbol at its node as the default
/// version (`name@@NODE`), and no other `niji_` name exported. The number of native symbols.
fn check_native_exports(root: &Path, so: &Path) -> Result<usize, String> {
    let out = Command::new("readelf").args(["--dyn-syms", "-W"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf {} failed", so.display()));
    }
    let mut exported: BTreeMap<String, String> = BTreeMap::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if let (Some(sym), Some(ndx)) = (f.get(7), f.get(6))
            && *ndx != "UND"
                && let Some((name, ver)) = sym.split_once('@') {
                    exported.insert(name.to_string(), ver.to_string());
                }
    }
    let want: BTreeMap<String, String> = crate::native::symbols(root)?.into_iter().collect();
    let mut errors = Vec::new();
    for (sym, node) in &want {
        match exported.get(sym) {
            Some(v) if *v == format!("@{node}") => {}
            Some(v) => errors.push(format!("{sym}@{v} in libc.so.6, expected {sym}@@{node}")),
            None => errors.push(format!("{sym} is not exported by libc.so.6")),
        }
    }
    for sym in exported.keys().filter(|s| s.starts_with("niji_") && !want.contains_key(*s)) {
        errors.push(format!("{sym}: exported by libc.so.6 but not a native symbol (spec/abi/native.tsv)"));
    }
    if errors.is_empty() { Ok(want.len()) } else { Err(errors.join("\n")) }
}

/// glibc's binding of every `libc.so.6` export, from the `scope` column of `spec/abi/versions.tsv`
/// (WEAK or GLOBAL; the reference system's `readelf --dyn-syms`): `(symbol, version) -> scope`.
pub fn libc_scopes(root: &Path) -> Result<BTreeMap<(String, String), String>, String> {
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let mut m = BTreeMap::new();
    for line in table.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        if let [lib, sym, ver, _binding, _ty, scope, ..] = f.as_slice()
            && *lib == "libc.so.6" && (*scope == "WEAK" || *scope == "GLOBAL") {
                m.insert(((*sym).to_string(), (*ver).to_string()), (*scope).to_string());
            }
    }
    Ok(m)
}

/// The names glibc exports WEAK from `libc.so.6` (D-27.4 binding). A name whose versions disagree
/// cannot be satisfied by weakening one definition: an error.
pub fn weak_names(scopes: &BTreeMap<(String, String), String>) -> Result<BTreeSet<String>, String> {
    let mut by_name: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for ((sym, _), scope) in scopes {
        by_name.entry(sym).or_default().insert(scope);
    }
    let mixed: Vec<&str> = by_name.iter().filter(|(_, s)| s.len() > 1).map(|(n, _)| *n).collect();
    if !mixed.is_empty() {
        return Err(format!("versions.tsv: symbols with both WEAK and GLOBAL versions in libc.so.6: {}", mixed.join(" ")));
    }
    Ok(by_name.into_iter().filter(|(_, s)| s.contains("WEAK")).map(|(n, _)| n.to_string()).collect())
}

/// Compare the binding of the dynamic symbols in `readelf --dyn-syms -W` text with `scopes`; a
/// message per symbol (with a row in the table) whose binding differs, and the number checked.
pub fn binding_errors(readelf: &str, scopes: &BTreeMap<(String, String), String>) -> (Vec<String>, usize) {
    let (mut errors, mut checked) = (Vec::new(), 0);
    for line in readelf.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        // Num: Value Size Type Bind Vis Ndx Name@Version
        if f.len() < 8 || !f[0].ends_with(':') || f[6] == "UND" || f[6] == "ABS" {
            continue;
        }
        let Some((name, ver)) = f[7].split_once('@') else { continue };
        let ver = ver.trim_start_matches('@');
        if let Some(want) = scopes.get(&(name.to_string(), ver.to_string())) {
            checked += 1;
            if f[4] != want {
                errors.push(format!("{name}@{ver}: {} in libc.so.6, glibc has {want}", f[4]));
            }
        }
    }
    (errors, checked)
}

/// Check `libc.so.6`'s symbol binding against glibc's (owner ruling 2026-10-10, WEAK-EXPORTS).
fn check_binding(root: &Path, so: &Path) -> Result<usize, String> {
    let out = Command::new("readelf").args(["--dyn-syms", "-W"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf {} failed", so.display()));
    }
    let (errors, checked) = binding_errors(&String::from_utf8_lossy(&out.stdout), &libc_scopes(root)?);
    if errors.is_empty() { Ok(checked) } else { Err(format!("binding differs from glibc's (spec/abi/versions.tsv scope):\n{}", errors.join("\n"))) }
}

/// Every version of every name library `lib` exports in `spec/abi/versions.tsv`:
/// `name -> version -> default?` (`binding` column: `default` is `name@@VER`, `compat` is `name@VER`).
pub fn table_versions(root: &Path, lib: &str) -> Result<BTreeMap<String, BTreeMap<String, bool>>, String> {
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let mut m: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    for line in table.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        if let [l, sym, ver, binding, ..] = f.as_slice()
            && *l == lib && (*binding == "default" || *binding == "compat") {
                m.entry((*sym).to_string()).or_default().insert((*ver).to_string(), *binding == "default");
            }
    }
    Ok(m)
}

/// The defined, versioned dynamic symbols in `readelf --dyn-syms -W` text:
/// `name -> version -> default?` (`name@@VER` is the default, `name@VER` a non-default version).
pub fn exported_versions(readelf: &str) -> BTreeMap<String, BTreeMap<String, bool>> {
    let mut m: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    for line in readelf.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        // Num: Value Size Type Bind Vis Ndx Name@Version
        if f.len() < 8 || !f[0].ends_with(':') || f[6] == "UND" || f[6] == "ABS" {
            continue;
        }
        let Some((name, ver)) = f[7].split_once('@') else { continue };
        let default = ver.starts_with('@');
        m.entry(name.to_string()).or_default().insert(ver.trim_start_matches('@').to_string(), default);
    }
    m
}

/// Compare the exported version set of every name with the table, exactly: each name the library
/// exports, and each name the archive (`have`) gives a version the table lists, must have exactly
/// the table's versions, the table's default (`@@`) and no other. Names in `skip` (the native C
/// ABI, checked by [`check_native_exports`]) are not compared. One message per name, and the
/// number of names checked.
pub fn version_set_errors(
    lib: &str,
    exported: &BTreeMap<String, BTreeMap<String, bool>>,
    table: &BTreeMap<String, BTreeMap<String, bool>>,
    have: &BTreeSet<String>,
    skip: &BTreeSet<String>,
    known: &BTreeSet<(String, String)>,
) -> (Vec<String>, usize) {
    let mut names: BTreeSet<&String> = exported.keys().collect();
    for (name, vers) in table {
        // A compat-only name is always compared, so one dropped from the build entirely (its
        // `.symver` lost) still fails unless compat-missing.tsv lists it.
        let compat_only = vers.values().all(|d| !*d);
        if compat_only || (have.contains(name) && vers.values().any(|d| *d)) || vers.iter().any(|(v, d)| !*d && have.contains(&format!("{name}@{v}"))) {
            names.insert(name);
        }
    }
    let show = |n: &str, v: &str, d: bool| format!("{n}{}{v}", if d { "@@" } else { "@" });
    let none = BTreeMap::new();
    let (mut errors, mut checked) = (Vec::new(), 0);
    for name in names.into_iter().filter(|n| !skip.contains(*n)) {
        checked += 1;
        let got = exported.get(name).unwrap_or(&none);
        let Some(want) = table.get(name) else {
            let vs: Vec<String> = got.iter().map(|(v, d)| show(name, v, *d)).collect();
            errors.push(format!("{name}: exported by {lib} as {} but has no {lib} row in versions.tsv", vs.join(" ")));
            continue;
        };
        let mut what = Vec::new();
        for (v, d) in want {
            match got.get(v) {
                None if *d => what.push(format!("default {} missing", show(name, v, true))),
                None if known.contains(&(name.clone(), v.clone())) => {}
                None => what.push(format!("compat {} missing", show(name, v, false))),
                Some(g) if g == d => {}
                Some(_) if *d => what.push(format!("lost its default: {} exported, versions.tsv has {}", show(name, v, false), show(name, v, true))),
                Some(_) => what.push(format!("gained a default: {} exported, versions.tsv has only {}", show(name, v, true), show(name, v, false))),
            }
        }
        for (v, d) in got.iter().filter(|(v, _)| !want.contains_key(*v)) {
            what.push(format!("extra version {} (not in versions.tsv)", show(name, v, *d)));
        }
        if !what.is_empty() {
            errors.push(format!("{name}: {}", what.join("; ")));
        }
    }
    (errors, checked)
}

/// The list of compat versions library `lib` does not export yet (binary-compatibility phase 15):
/// `spec/abi/compat-missing.tsv` for libc.so.6 (ruling #1176), `spec/abi/compat-missing-libm.tsv`
/// for libm.so.6 (ruling #1187). Any other library has no list, so every gap fails.
pub fn compat_missing_list(lib: &str) -> Option<&'static str> {
    match lib {
        "libc.so.6" => Some("spec/abi/compat-missing.tsv"),
        "libm.so.6" => Some("spec/abi/compat-missing-libm.tsv"),
        _ => None,
    }
}

/// The ratchet on a compat-missing list (`list`, rulings #1176 and #1187): the list may only
/// shrink. A listed `(name, version)` that is now exported fails ("remove it"), and so does one
/// that is not a compat (non-default) row of versions.tsv, so the list cannot hide a default or a
/// stray name.
pub fn stale_compat_missing(
    list: &str,
    exported: &BTreeMap<String, BTreeMap<String, bool>>,
    table: &BTreeMap<String, BTreeMap<String, bool>>,
    known: &BTreeSet<(String, String)>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for (s, v) in known {
        if exported.get(s).is_some_and(|m| m.contains_key(v)) {
            errors.push(format!("{s}@{v}: exported, remove it from {list}"));
        } else if table.get(s).and_then(|m| m.get(v)) != Some(&false) {
            errors.push(format!("{s}@{v}: listed in {list} but not a compat version in versions.tsv"));
        }
    }
    errors
}

/// Check the exact version set and default version of every export of `so` (library `lib`)
/// against `spec/abi/versions.tsv` (SO-CHECK-DEFAULT-VERSION). The number of names checked.
fn check_version_sets(root: &Path, so: &Path, lib: &str, have: &BTreeSet<String>, skip: &BTreeSet<String>) -> Result<usize, String> {
    let out = Command::new("readelf").args(["--dyn-syms", "-W"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf {} failed", so.display()));
    }
    let mut exported = exported_versions(&String::from_utf8_lossy(&out.stdout));
    let owner_errors = if lib == "libc.so.6" { take_owner_node(&mut exported) } else { Vec::new() };
    // The compat versions not built yet (the library's compat-missing list): a listed one that
    // is exported makes the list stale, an error too, so it stays exact.
    let mut known = BTreeSet::new();
    let list = compat_missing_list(lib);
    if let Some(list) = list {
        let text = fs::read_to_string(root.join(list)).map_err(|e| format!("{list}: {e}"))?;
        for line in text.lines().filter(|l| !l.starts_with('#')).skip(1) {
            if let Some((s, v)) = line.split_once('\t') {
                known.insert((s.to_string(), v.to_string()));
            }
        }
    }
    let table = table_versions(root, lib)?;
    let (mut errors, checked) = version_set_errors(lib, &exported, &table, have, skip, &known);
    errors.extend(owner_errors);
    if let Some(list) = list {
        errors.extend(stale_compat_missing(list, &exported, &table, &known));
    }
    if errors.is_empty() {
        Ok(checked)
    } else {
        Err(format!("{lib}: {} names whose exported versions differ from spec/abi/versions.tsv:\n{}", errors.len(), errors.join("\n")))
    }
}

/// A copy of `src` in `dst` whose definitions of `names` are weak (`libc.so.6` is linked from it, so its
/// export binding matches glibc's). `libc.a` is weakened wholesale by [`weaken_archive`] instead.
fn weaken_names_in_archive(src: &Path, work: &Path, dst: &Path, names: &BTreeSet<String>) -> Result<(), String> {
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let objcopy = std::env::var("OBJCOPY").unwrap_or_else(|_| "objcopy".into());
    let src = fs::canonicalize(src).map_err(|e| e.to_string())?;
    let listed = Command::new(&ar).arg("t").arg(&src).output().map_err(|e| format!("ar t: {e}"))?;
    let members: Vec<String> = String::from_utf8_lossy(&listed.stdout).lines().map(str::to_string).collect();
    if members.iter().collect::<BTreeSet<_>>().len() != members.len() {
        return Err(format!("{}: duplicate member names; cannot extract them safely", src.display()));
    }
    run(Command::new(&ar).current_dir(work).arg("x").arg(&src))?;
    let list = work.join("weak.names");
    fs::write(&list, names.iter().map(|n| format!("{n}\n")).collect::<String>()).map_err(|e| e.to_string())?;
    for m in &members {
        run(Command::new(&objcopy).arg(format!("--weaken-symbols={}", list.display())).arg(work.join(m)))?;
    }
    let _ = fs::remove_file(dst);
    let mut pack = Command::new(&ar);
    pack.current_dir(work).arg("rcsD").arg(fs::canonicalize(dst.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?.join(dst.file_name().unwrap_or_default()));
    pack.args(&members);
    run(&mut pack)?;
    let _ = fs::remove_dir_all(work);
    Ok(())
}

/// The functions glibc lets a program replace for the whole library ("Replacing malloc" in the
/// GNU C Library manual): the library's own calls go to the program's definition, so these are
/// made weak in place and never renamed (D-X.14). The library hands caller-owned memory out and
/// takes it back only through them (`boundary::caller_alloc`).
const INTERPOSABLE: &[&str] = &["malloc", "free", "calloc", "realloc", "reallocarray", "aligned_alloc", "malloc_usable_size", "memalign", "posix_memalign", "pvalloc", "valloc", "cfree"];

/// The prefix of the library's own name for a function it defines (D-X.14).
pub const OWN_PREFIX: &str = "__niji_libc_";

/// A defined symbol as `readelf -sW` shows it: name, type, bind, section index, value.
type SymRow = (String, String, String, String, String);

/// `readelf -sW` of `obj`: every defined symbol.
fn symbols_of(obj: &Path) -> Result<Vec<SymRow>, String> {
    let out = Command::new("readelf").args(["-sW"]).arg(obj).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -s {} failed", obj.display()));
    }
    let mut v = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        // Num: Value Size Type Bind Vis Ndx Name
        if f.len() == 8 && f[0].ends_with(':') && f[6] != "UND" && f[6] != "ABS" {
            v.push((f[7].to_string(), f[3].to_string(), f[4].to_string(), f[6].to_string(), f[1].to_string()));
        }
    }
    Ok(v)
}

/// The section headers of `obj`: section index (decimal, as `readelf -sW` prints `Ndx`) to whole
/// name. Read from the ELF headers, not `readelf -SW`, which cuts a name at 256 bytes: an alias
/// added at a cut name would land in a section the object does not have (#4375).
pub(crate) fn sections_of(obj: &Path) -> Result<BTreeMap<String, String>, String> {
    let b = fs::read(obj).map_err(|e| format!("{}: {e}", obj.display()))?;
    let headers = crate::hottext::elf_headers(&b).ok_or_else(|| format!("{}: not a well-formed ELF64 little-endian object", obj.display()))?;
    Ok(index_names(headers))
}

/// Section index (decimal) to name, for the headers in index order; the null section 0 is left
/// out (no symbol is defined in it).
fn index_names(headers: Vec<crate::hottext::Shdr>) -> BTreeMap<String, String> {
    headers.into_iter().enumerate().skip(1).map(|(i, h)| (i.to_string(), h.name)).collect()
}

/// Whether a symbol is the library's C-visible name for something (not a mangled Rust name or
/// a versioned one).
fn plain(name: &str) -> bool {
    !(name.starts_with("_ZN") || name.starts_with("_R") || name.contains('@') || name.starts_with('.'))
}

/// The `core::`/`alloc::` names `nm -g -C --defined-only` output (`text`) defines: a static
/// `libc.a` must define none globally, or a Rust program's own `core` and `alloc` collide with
/// them ("multiple definition", COPY-FILL-3). Undefined names are ignored, and so are the
/// members of `compiler_builtins` (the toolchain's own objects, archived unchanged: the same
/// objects a Rust program links, so the library adds no definition of its own there).
fn exported_rust_std(text: &str) -> Vec<String> {
    let mut builtins = false;
    text.lines()
        .filter_map(|l| {
            if let Some(member) = l.strip_suffix(':') {
                builtins = member.starts_with("compiler_builtins-");
                return None;
            }
            if builtins {
                return None;
            }
            let mut f = l.splitn(3, ' ');
            let (_, kind, name) = (f.next()?, f.next()?, f.next()?);
            let std = ["core::", "alloc::", "<core::", "<alloc::"].iter().any(|p| name.starts_with(p)) || name.contains(" as core::") || name.contains(" as alloc::");
            (kind != "U" && kind != "w" && std).then(|| name.to_string())
        })
        .collect()
}

/// `exported_rust_std` over the archive at `archive`, as an error naming the first few.
fn rust_symbols_stay_local(archive: &Path) -> Result<(), String> {
    let out = Command::new("nm").args(["-g", "-C", "--defined-only"]).arg(archive).output().map_err(|e| format!("nm: {e}"))?;
    let found = exported_rust_std(&String::from_utf8_lossy(&out.stdout));
    if found.is_empty() {
        return Ok(());
    }
    Err(format!("{}: {} global core::/alloc:: definitions (a Rust program's static link would collide), e.g. {}", archive.display(), found.len(), found.iter().take(3).cloned().collect::<Vec<_>>().join(", ")))
}

/// Make `src`'s definitions overridable by a program's (D-X.14): every global definition becomes
/// weak, so a program's strong definition of the same name wins instead of colliding with it
/// ("multiple definition"), and the library's own calls keep going to the library's functions.
/// For every global function (but [`INTERPOSABLE`]) the definition and every reference to it in
/// every member is renamed `__niji_libc_<name>` (`objcopy --redefine-syms`), and a weak alias
/// `<name>` is added at the same place for programs. Data symbols and the interposable
/// functions are weakened in place, so the library and the program share the winning
/// definition (a program's `obstack_alloc_failed_handler`, its `malloc`). The result goes to
/// `dst`; `work` is a scratch directory. The numbers of renamed functions and of names weakened
/// in place.
fn weaken_archive(src: &Path, work: &Path, dst: &Path) -> Result<(usize, usize), String> {
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let objcopy = std::env::var("OBJCOPY").unwrap_or_else(|_| "objcopy".into());
    let src = fs::canonicalize(src).map_err(|e| e.to_string())?;
    let listed = Command::new(&ar).arg("t").arg(&src).output().map_err(|e| format!("ar t: {e}"))?;
    let members: Vec<String> = String::from_utf8_lossy(&listed.stdout).lines().map(str::to_string).collect();
    let unique: BTreeSet<&String> = members.iter().collect();
    if unique.len() != members.len() {
        return Err(format!("{}: duplicate member names; cannot extract them safely", src.display()));
    }
    run(Command::new(&ar).current_dir(work).arg("x").arg(&src))?;
    // The functions to rename (every member's global functions) and what is weakened in place.
    let mut rename: BTreeSet<String> = BTreeSet::new();
    let mut in_place: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &members {
        for (name, ty, bind, _, _) in symbols_of(&work.join(m))? {
            if bind != "GLOBAL" || !plain(&name) {
                continue;
            }
            if (ty == "FUNC" || ty == "IFUNC") && !INTERPOSABLE.contains(&name.as_str()) {
                rename.insert(name);
            } else {
                in_place.entry(m.clone()).or_default().insert(name);
            }
        }
    }
    let map = work.join("niji-rename.map");
    fs::write(&map, rename.iter().map(|n| format!("{n} {OWN_PREFIX}{n}\n")).collect::<String>()).map_err(|e| e.to_string())?;
    let mut weakened = 0;
    for m in &members {
        let obj = work.join(m);
        let mut pass1 = Command::new(&objcopy);
        pass1.arg(format!("--redefine-syms={}", map.display()));
        for n in in_place.get(m).into_iter().flatten() {
            pass1.arg(format!("--weaken-symbol={n}"));
            weakened += 1;
        }
        run(pass1.arg(&obj))?;
        // The aliases, at the renamed definitions.
        let sections = sections_of(&obj)?;
        let mut pass2 = Command::new(&objcopy);
        let mut any = false;
        for (name, ty, bind, ndx, value) in symbols_of(&obj)? {
            let Some(orig) = name.strip_prefix(OWN_PREFIX) else { continue };
            if bind != "GLOBAL" && bind != "WEAK" {
                continue;
            }
            let Some(sec) = sections.get(&ndx) else { return Err(format!("{m}: {name} in section {ndx}, which has no name")) };
            let kind = if ty == "IFUNC" { "indirect-function" } else { "function" };
            pass2.arg(format!("--add-symbol={orig}={sec}:0x{value},weak,{kind}"));
            any = true;
        }
        if any {
            run(pass2.arg(&obj))?;
        }
    }
    let _ = fs::remove_file(dst);
    let mut pack = Command::new(&ar);
    pack.current_dir(work).arg("rcsD").arg(fs::canonicalize(dst.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?.join(dst.file_name().unwrap_or_default()));
    pack.args(&members);
    run(&mut pack)?;
    let _ = fs::remove_dir_all(work);
    Ok((rename.len(), weakened))
}

/// The cargo profile the products are built with. `Fast` (`[profile.fast]`: thin LTO, 16 codegen
/// units) is for tests and iteration: a one-line change relinks in 20-40 s instead of 77-95 s.
/// `Release` (fat LTO, one codegen unit) is the shipped configuration: every benchmark, and anything
/// that measures speed, uses it, because performance numbers must come from what ships.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    Fast,
    Release,
}

impl Profile {
    /// The cargo profile name; also the directory below `target/product` that holds its output.
    pub fn name(self) -> &'static str {
        match self {
            Profile::Fast => "fast",
            Profile::Release => "release",
        }
    }

    /// The profile of the test paths (`cargo xtask so`, `test`, `affected`): `Fast`, unless
    /// `NIJI_FULL_PROFILE=1` forces the shipped one (a gate that wants fat-LTO products).
    pub fn for_tests() -> Profile {
        if std::env::var("NIJI_FULL_PROFILE").is_ok_and(|v| !v.is_empty() && v != "0") {
            Profile::Release
        } else {
            Profile::Fast
        }
    }
}

/// One `cargo rustc` build of a product crate as a static archive (XTASK-SO-NOCHANGE-PROFILE).
///
/// Cargo keeps one copy of each dependency per target directory and profile, whatever flags and environment built it,
/// and rebuilds it when the next build's differ (`CARGO_ENCODED_RUSTFLAGS`; until BUILD-TAG-NARROW also
/// `NIJI_BUILD_TAG`, which two library crates read with `option_env!`). The libc, libm and interpreter builds used to share `target/product`
/// with three different settings, so every `xtask so` rebuilt the shared crates three times: about 200 s of a 201 s
/// no-change build on a 4-core Zen 1 slot. So every build that shares a target directory sets the same flags and the
/// same tag, and the interpreter, whose flags differ (`-Crelocation-model=pie`), has a target directory of its own.
/// `so::tests::product_builds_sharing_a_target_directory_build_alike` holds the rule.
pub(crate) struct ProductBuild {
    /// The crate's manifest, relative to the workspace root.
    pub manifest: &'static str,
    /// The archive cargo writes, in `<target directory>/<profile>/`.
    pub archive: &'static str,
    /// The cargo target directory, relative to the product directory (`""`: the product directory itself).
    pub subdir: &'static str,
    /// The build's own flags, after the product flags every build gets (D-4.33).
    pub extra: Option<&'static str>,
}

/// `libc.a` and `libc.so.6` (step 1).
pub(crate) const LIBC_BUILD: ProductBuild = ProductBuild { manifest: "crates/libc-so/Cargo.toml", archive: "libc.a", subdir: "", extra: None };
/// `libm.a` and `libm.so.6` ([`run_libm`]): the libc build's flags and tag, so the two share their dependencies.
pub(crate) const LIBM_BUILD: ProductBuild = ProductBuild { manifest: "crates/libm-so/Cargo.toml", archive: "libm.a", subdir: "", extra: None };
/// libresolv.so.2's own code ([`libresolv_object`], LIBRESOLV-OWN-CODE): the libc build's flags and tag.
pub(crate) const LIBRESOLV_BUILD: ProductBuild = ProductBuild { manifest: "crates/libresolv-so/Cargo.toml", archive: "libresolv.a", subdir: "", extra: None };
/// The interpreter ([`run_ld`]): its own flags, so its own target directory.
pub(crate) const LD_BUILD: ProductBuild = ProductBuild { manifest: "crates/ld-so/Cargo.toml", archive: "libld_so.a", subdir: "ld-pie", extra: Some(LD_RUSTFLAGS) };

impl ProductBuild {
    /// The cargo target directory of this build in `product`.
    pub(crate) fn target_dir(&self, product: &Path) -> std::path::PathBuf {
        if self.subdir.is_empty() { product.to_path_buf() } else { product.join(self.subdir) }
    }

    /// The archive as cargo built it.
    pub(crate) fn raw_archive(&self, product: &Path, profile: Profile) -> std::path::PathBuf {
        self.target_dir(product).join(profile.name()).join(self.archive)
    }

    /// The `cargo rustc` command of this build in `product`. `rustflags` (measurement builds only, MEASURE-1) come
    /// after the build's own flags. No build tag: the links add it ([`tag_object`], BUILD-TAG-NARROW).
    pub(crate) fn command(&self, root: &Path, product: &Path, profile: Profile, rustflags: Option<&str>) -> Command {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = Command::new(cargo);
        cmd.current_dir(root).args(["rustc", "-q", "--profile", profile.name(), "--crate-type", "staticlib", "--manifest-path"]).arg(root.join(self.manifest)).arg("--target-dir").arg(self.target_dir(product));
        let debug = (profile == Profile::Release).then_some(RELEASE_DEBUG_RUSTFLAGS);
        let flags: Vec<&str> = self.extra.into_iter().chain(debug).chain(rustflags).collect();
        let flags = flags.join("\x1f");
        cmd.env("CARGO_ENCODED_RUSTFLAGS", crate::align::encoded_rustflags(root, (!flags.is_empty()).then_some(flags.as_str())));
        cmd
    }
}

/// Which profile built the products now in `target/niji` (`None`: unknown, or none built). The
/// marker is written last, after every product, and removed first, so a half-built set is unknown.
pub fn built_profile(root: &Path) -> Option<Profile> {
    products_profile(&root.join("target/niji"))
}

/// Which profile built the products in `dir` (a `target/niji`, or a copy that kept its `.profile` marker, such as
/// `~/wl/products/<key>`); `None`: no marker, or a name that is no profile.
pub fn products_profile(dir: &Path) -> Option<Profile> {
    match fs::read_to_string(dir.join(".profile")).ok()?.trim() {
        "fast" => Some(Profile::Fast),
        "release" => Some(Profile::Release),
        _ => None,
    }
}

/// The interpreter's and `ldconfig`'s cargo builds, started beside the libc build (PLANTS-BUILD-SLOWDOWN). Their
/// crates build as one codegen unit each ([`LD_RUSTFLAGS`]), so mostly on one thread: after a change to the library
/// crates each took about 50 s on the Skylake-SP build host, after the libc and libm builds and one after the other.
/// Their output is dropped: [`run_ld`] and [`run_ldconfig`] run the same commands again, which cargo answers from
/// these builds (replaying their warnings) or redoes, and they report any failure. Dropping this waits for the
/// builds, so none outlives `run_so_as`, on an error path too.
struct EarlyBuilds(Option<std::thread::JoinHandle<()>>);

impl EarlyBuilds {
    /// `ld` and `tools`: whether the build makes the interpreter and the freestanding tools (SO-MUTANT-PRODUCTS).
    fn start(root: &Path, product: &Path, profile: Profile, ld: bool, tools: bool) -> EarlyBuilds {
        let cmds: Vec<(&str, Command)> = [("early-cargo-ld", &LD_BUILD, ld), ("early-cargo-ldconfig", &LDCONFIG_BUILD, tools), ("early-cargo-localedef", &LOCALEDEF_BUILD, tools)].into_iter().filter(|(_, _, on)| *on).map(|(n, b, _)| (n, b.command(root, product, profile, None))).collect();
        EarlyBuilds(Some(std::thread::spawn(move || {
            for (phase, mut c) in cmds {
                let started = std::time::Instant::now();
                let _ = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                // Beside the libc build, so these seconds overlap the other phases' (named `early-` for that).
                println!("{}", phase_line(phase, started.elapsed()));
            }
        })))
    }
}

impl Drop for EarlyBuilds {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            let _ = h.join();
        }
    }
}

/// The data products: the charmaps, the locale charmaps and the locale sources, which read the source tree and no
/// built product. PIPELINE-TEST-TIME-1127: they were written one after the other after the last library build
/// (15-29 s on the Zen 1 build host, 48 CPUs, `cargo run -p niji-charmaps` and `gzip -9n` per file among them), on
/// the build's critical path; now a thread writes them from the start, beside the library builds, and
/// [`EarlyData::wait`] joins it before the placement check, so every later step sees the same files as before.
/// Dropping this waits for the thread, so none outlives `run_so_as`, on an error path too.
struct EarlyData(Option<std::thread::JoinHandle<Result<Vec<String>, String>>>);

impl EarlyData {
    fn start(root: &Path, release: &Path) -> EarlyData {
        let (root, release) = (root.to_path_buf(), release.to_path_buf());
        EarlyData(Some(std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let r = write_data_products(&root, &release);
            // Beside the library builds, so these seconds overlap the other phases' (named `early-` for that).
            println!("{}", phase_line("early-data", started.elapsed()));
            r
        })))
    }

    /// The data products' lines for the log, once they are all written; the first error otherwise.
    fn wait(mut self) -> Result<Vec<String>, String> {
        match self.0.take().map(std::thread::JoinHandle::join) {
            Some(Ok(r)) => r,
            Some(Err(_)) => Err("so: the thread writing the charmaps and locale sources panicked".into()),
            None => Ok(Vec::new()),
        }
    }
}

impl Drop for EarlyData {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            let _ = h.join();
        }
    }
}

/// Write the data products into `release`; returns the log line of each.
fn write_data_products(root: &Path, release: &Path) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    // SYS-ICONV-COVERAGE: the charmaps generated from public mapping tables, which the system
    // packages install for iconv_open (D-6.8's directory).
    let n = crate::charmaps::write(root, &release.join("charmaps"))?;
    lines.push(format!("so: target/niji/charmaps ({n} charmaps from spec/encoding/charmaps.tsv)"));
    // LOCALE-CHARMAPS-GEN: the charmaps of the built-in codecs, which `locales` ships for localedef.
    let n = crate::charmaps::write_generated(root, &release.join("locale-charmaps"))?;
    lines.push(format!("so: target/niji/locale-charmaps ({n} charmaps read off the built-in codecs, gzipped)"));
    // LOCALE-SOURCES-GEN (D-31.27): the locale sources generated from Unicode CLDR, which
    // `locales` ships in /usr/share/i18n/locales. Written afresh, so a name the generator no
    // longer writes leaves no stale product behind.
    let sources = release.join("locale-sources");
    match std::fs::remove_dir_all(&sources) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", sources.display())),
        _ => {}
    }
    let n = crate::locales::write(root, &sources)?;
    lines.push(format!("so: target/niji/locale-sources ({n} locale sources from Unicode CLDR {})", crate::locales::CLDR));
    Ok(lines)
}

/// `cargo xtask so`: the products with the test profile (see `Profile::for_tests`).
pub fn run_so(root: &Path) -> Result<(), String> {
    run_so_as(root, Profile::for_tests())
}

/// PRECHECK-WASTE-CHECKS: whether this tree's products can be had without a build: [`Have::Built`] when
/// `target/niji` holds them (its manifest's tag, clean head, toolchain and profile are this tree's, as an import
/// checks them: a gate run leaves them so), [`Have::Cached`] when `cargo xtask so` would restore them from the
/// product cache (a copy, seconds) rather than build them (minutes); otherwise why not.
pub(crate) fn products_current(root: &Path) -> Result<Have, String> {
    let layout = Layout::from_env()?;
    let release = root.join("target/niji");
    let want = crate::import::header(root, build_tag(root), &format!("{} {}", Profile::for_tests().name(), layout.name()));
    if let Ok(text) = fs::read_to_string(release.join(crate::import::MANIFEST))
        && let Ok((got, _)) = crate::import::parse_manifest(&text)
        && crate::import::header_errors(&want, &got).is_empty()
    {
        return Ok(Have::Built);
    }
    products_cached(root, layout).map(|()| Have::Cached)
}

/// How [`products_current`] found the products.
#[derive(Debug, PartialEq)]
pub(crate) enum Have {
    Built,
    Cached,
}

/// `Ok` when the product cache holds this tree's set. The headers are staged into a scratch directory and the set
/// key taken there as the build takes it, so nothing in `target/niji` or the cache changes.
fn products_cached(root: &Path, layout: Layout) -> Result<(), String> {
    let scratch = root.join("target/waste/probe-release");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    crate::headers::stage(root, &scratch)?;
    let env = |k: &str| std::env::var(k).ok();
    let ctx = crate::so_cache::Ctx::of_process(root, &env, format!("{} {}", Profile::for_tests().name(), layout.name()))?;
    let present = crate::so_cache::set_present(&ctx, &scratch);
    let _ = fs::remove_dir_all(&scratch);
    match present? {
        true => Ok(()),
        false => Err("this tree's products are not in the product cache (`cargo xtask so` would build them)".into()),
    }
}

/// SO-MUTANT-PRODUCTS: `cargo xtask so --products <set>`, the test profile's build of `set` only ([`run_so_only`]).
pub fn run_so_products(root: &Path, set: &Products) -> Result<(), String> {
    run_so_only(root, Profile::for_tests(), Some(set))
}

/// SO-MUTANT-PRODUCTS: the product groups `cargo xtask so --products` can build alone, by name, with what each holds.
/// The charmaps, locale sources and staged headers (the data products) are written by every build.
pub(crate) const GROUPS: [(&str, Group, &str); 5] = [
    ("libc", Group::Libc, "libc.a, libc.so.6, libc-owner.so, the start objects and libc_nonshared.a"),
    ("ld", Group::Ld, "the interpreter"),
    ("libs", Group::Libs, "the placeholder libraries and libresolv.so.2"),
    ("libm", Group::Libm, "libm and libmvec"),
    ("tools", Group::Tools, "ldconfig, localedef, getconf, getent, iconv and ldd"),
];

/// One group of [`GROUPS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    Libc,
    Ld,
    Libs,
    Libm,
    Tools,
}

/// SO-MUTANT-PRODUCTS: a set of [`GROUPS`] (`libc,ld`), the products a partial build makes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Products(pub(crate) BTreeSet<Group>);

impl Products {
    /// `libc,ld`: names of [`GROUPS`], comma-separated; an unknown or empty name is an error. Every set holds libc:
    /// the other products link against it, so a set that kept the full build's libc would build them on a stale one.
    pub fn parse(text: &str) -> Result<Products, String> {
        let mut set = BTreeSet::from([Group::Libc]);
        for name in text.split(',') {
            let Some((_, g, _)) = GROUPS.iter().find(|(n, _, _)| *n == name) else {
                let known: Vec<&str> = GROUPS.iter().map(|(n, _, _)| *n).collect();
                return Err(format!("so: --products: unknown product group {name:?} (known: {})", known.join(", ")));
            };
            set.insert(*g);
        }
        Ok(Products(set))
    }

    pub(crate) fn has(&self, g: Group) -> bool {
        self.0.contains(&g)
    }

    /// Every group: a set that names them all is the full build.
    pub(crate) fn is_all(&self) -> bool {
        GROUPS.iter().all(|(_, g, _)| self.has(*g))
    }
}

impl std::fmt::Display for Products {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = GROUPS.iter().filter(|(_, g, _)| self.has(*g)).map(|(n, _, _)| *n).collect();
        f.write_str(&names.join(","))
    }
}

/// SO-MUTANT-PRODUCTS: the file in a partial set (`target/niji`) that lists, one path per line, the products the
/// partial build left as the earlier full build made them (`cargo xtask plants` reads it to see a stale read).
pub(crate) const BASELINE_LIST: &str = ".products-baseline";

/// The directories of `target/niji` every build writes again (the staged headers), never listed as left.
const ALWAYS_STAGED: &[&str] = &["include", "uapi"];

/// Why a partial build of `set` cannot start on `release` (`None`: it can): it measures no layout (a traced build is
/// always full), and `release` holds a finished full set whose manifest has this build's tag, profile, layout and
/// toolchain (the commit is not compared: a plants copy holds a mutant).
pub(crate) fn partial_refused(release: &Path, want: &crate::import::Header, layout: Layout, set: &Products) -> Option<String> {
    if layout != Layout::Ungrouped {
        return Some(format!("a traced build is always full ({}=ungrouped allows a partial one)", crate::hotlists::TRACE_ENV));
    }
    if set.is_all() {
        return Some("the set names every group".into());
    }
    if !release.join(".profile").is_file() {
        return Some("no finished product set to keep the other products from".into());
    }
    let text = match fs::read_to_string(release.join(crate::import::MANIFEST)) {
        Ok(t) => t,
        Err(e) => return Some(format!("no products manifest ({e})")),
    };
    let got = match crate::import::parse_manifest(&text) {
        Ok((h, _)) => h,
        Err(e) => return Some(format!("unreadable products manifest ({e})")),
    };
    let differs: Vec<&str> = [("tag", got.tag == want.tag), ("profile and layout", got.profile == want.profile), ("toolchain", got.toolchain == want.toolchain)].into_iter().filter(|(_, same)| !same).map(|(k, _)| k).collect();
    if differs.is_empty() { None } else { Some(format!("the products there were built with another {} (a partial build keeps only a full set of this build's)", differs.join(", "))) }
}

/// A file's identity: a file a build publishes anew (a rename or a rewrite) differs in one of these.
type Identity = (u64, u64, i64, i64, u64);

/// Every file below `release` by its path and identity, but the other commands' directories and [`ALWAYS_STAGED`].
fn identities(release: &Path) -> Result<std::collections::BTreeMap<String, Identity>, String> {
    use std::os::unix::fs::MetadataExt as _;
    fn walk(dir: &Path, rel: &str, out: &mut std::collections::BTreeMap<String, Identity>) -> Result<(), String> {
        for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
            let name = e.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if rel.is_empty() && (OTHER_COMMANDS.contains(&name.as_str()) || ALWAYS_STAGED.contains(&name.as_str())) {
                continue;
            }
            let m = e.path().symlink_metadata().map_err(|er| format!("{}: {er}", e.path().display()))?;
            if m.is_dir() {
                walk(&e.path(), &path, out)?;
            } else {
                out.insert(path, (m.dev(), m.ino(), m.mtime(), m.mtime_nsec(), m.size()));
            }
        }
        Ok(())
    }
    let mut out = std::collections::BTreeMap::new();
    walk(release, "", &mut out)?;
    Ok(out)
}

/// The products of `before` ([`identities`] at the start of a partial build) that are still the same files: left.
fn left_from_baseline(release: &Path, before: &std::collections::BTreeMap<String, Identity>) -> Result<Vec<String>, String> {
    let now = identities(release)?;
    Ok(before.iter().filter(|(p, id)| !p.starts_with('.') && now.get(*p) == Some(id)).map(|(p, _)| p.clone()).collect())
}

/// Step 1 of `run_so`: the product crate as a static archive in `product`, its math names
/// localized, its copies bound to the internal entries (D-X.15), weakened (D-X.14) into `out`.
/// Returns the archive as rustc built it (input of the shared object), the weakening counts and
/// the internal-copies report.
/// `rustflags` (measurement builds only, MEASURE-1: `-Ctarget-cpu=x86-64-v3`) applies to every
/// crate of the product build, after the product flags that every build gets (64-byte function
/// alignment, D-4.33); the products themselves are built with `None`. `profile`: the
/// test paths pass `Profile::for_tests()`; every measurement build (`rustflags` or not) passes
/// `Release`. The cargo output lands in `product/<profile>`, so profiles never share an archive.
/// `layout`: as every product build, a measurement build is grouped from a trace of itself ([`Layout::Traced`],
/// ruling #5463: timing measures the layout that ships); [`Layout::Ungrouped`] only where the build host cannot
/// run the build's code, so its probes cannot be traced (the caller says so in its output).
pub fn build_archive(root: &Path, product: &Path, out: &Path, rustflags: Option<&str>, profile: Profile, layout: Layout) -> Result<(std::path::PathBuf, (usize, usize), crate::copies::Stats), String> {
    let _lock = lock_product_dir(product)?;
    build_archive_locked(root, product, out, rustflags, profile, layout)
}

/// [`build_archive`] with the caller holding the lock of `product` (`run_so_as` holds it for the whole run).
fn build_archive_locked(root: &Path, product: &Path, out: &Path, rustflags: Option<&str>, profile: Profile, layout: Layout) -> Result<(std::path::PathBuf, (usize, usize), crate::copies::Stats), String> {
    // Every product crate gets the 64-byte function alignment (D-4.33), then the caller's flags.
    run_timed("cargo-libc", &mut LIBC_BUILD.command(root, product, profile, rustflags))?;
    check_tag_covers(root, &LIBC_BUILD, product, profile)?;
    // Cargo's archive stays as cargo built it; the steps below work on a fresh copy, so every run
    // post-processes the same input once (a killed run cannot leave a half-edited archive behind).
    let raw = LIBC_BUILD.raw_archive(product, profile);
    let archive = product.join(profile.name()).join("niji-processed.a");
    fs::copy(&raw, &archive).map_err(|e| format!("copy {}: {e}", raw.display()))?;
    // No compiler-rt C object the library does not call (its x86 CPU model) in libc.a or libc.so.6.
    leave_out_builtins_c(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), root, &archive, "libc")?;
    // libc's math exports (`copysign`, `frexp`, ...) must not merge with compiler_builtins' copies,
    // and its copies of libm's names (`fmod`, `ceil`, ...) must not be visible in libc.a: glibc's
    // libc.a does not define them, and a configure test that finds one there drops `-lm`
    // (LIBC-A-PLACEMENT). The libm names glibc's libc.a does define stay as they are.
    let (libc_math, both, libm_only) = crate::math::owners(root)?;
    let names = product.join("libc-math.names");
    let localize = libc_math.union(&both).chain(libm_only.iter().filter(|s| !LIBC_A_LIBM_NAMES.contains(&s.as_str()))).map(|s| format!("{s}\n")).collect::<String>();
    fs::write(&names, localize).map_err(|e| e.to_string())?;
    // The library's own calls of such a name (`fma`, from `mul_add`) go to a private name for the
    // builtins copy, so a static program without `-lm` still links.
    let undef = Command::new("nm").args(["-u", "-P"]).arg(&archive).output().map_err(|e| format!("nm: {e}"))?;
    let needs: BTreeSet<String> = String::from_utf8_lossy(&undef.stdout).lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect();
    let private: Vec<&String> = libm_only.iter().filter(|s| needs.contains(*s) && !LIBC_A_LIBM_NAMES.contains(&s.as_str())).collect();
    if !private.is_empty() {
        let mut objcopy = Command::new("objcopy");
        for s in &private {
            objcopy.arg(format!("--redefine-sym={s}=niji_libc_{s}"));
        }
        run(objcopy.arg(&archive))?;
        run(Command::new(std::env::var("AR").unwrap_or_else(|_| "ar".into())).arg("s").arg(&archive))?;
    }
    localize_builtins(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), &archive, &names, &product.join("libc-work"))?;
    // The library's own copies and fills call its internal entries, directly (D-X.15).
    let copies = crate::copies::direct_internal_copies(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), &archive, &product.join("copies-work"))?;
    // (done in the archive as rustc built it, so `libc.so.6` and the weakened `libc.a` both get it)
    // The written start-up state into the `.data1` cluster first (D-X.64), so that a written object of
    // 1 KiB or more joins it instead of `.lbss`; then the large zero-initialised tables after the small
    // state words, out of the start-up pages (D-X.22). Both after the copies pass: its `ld -r` join of the
    // library's members merges every `.data1` input in member order, which would undo the declared order
    // (ruling #4923); the declared statics' own sections survive the join.
    // The report goes beside the profile's lists, where the products' marker points (one per profile); the
    // report of an earlier build is removed first, as its lists are, so it never stands in for this one.
    let state_report = trace_lists_dir(product, profile).join("startup-state.tsv");
    let _ = fs::remove_file(&state_report);
    let report = crate::coldbss::move_startup_state(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), &archive, &product.join("state-work"))?;
    fs::write(&state_report, report).map_err(|e| format!("{}: {e}", state_report.display()))?;
    crate::coldbss::move_cold_bss(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), &archive, &product.join("coldbss-work"), crate::coldbss::MIN)?;
    // LAYOUT-TRACE-AT-BUILD (LT-1), LAYOUT-TRACE-DEFAULT, LAYOUT-DELETE-LISTS (LT-5): `layout` is the trace of
    // this build (the default of every build, measurement builds included) or the explicit `ungrouped`. A
    // trace-at-build run links its probes against a product finished, ungrouped, from the archive saved here.
    let saved = product.join(profile.name()).join(crate::hottext::PRE_GROUP_ARCHIVE);
    fs::copy(&archive, &saved).map_err(|e| format!("copy {}: {e}", saved.display()))?;
    // The lists start empty (headers only): an ungrouped product is built from them, the trace then rewrites
    // them, and a list of an earlier build never survives into this one.
    let lists = trace_lists_dir(product, profile);
    for g in crate::hotlists::GENERATED {
        let p = lists.join(g);
        fs::write(&p, "# trace-at-build: written by tools/hottext/regen.sh during cargo xtask so\n").map_err(|e| format!("{}: {e}", p.display()))?;
    }
    crate::hotlists::force_dir(&lists);
    if layout == Layout::Traced {
        trace_layout(root, product, profile)?;
    }
    let weak = finish_archive(root, &archive, product, out, layout)?;
    Ok((archive, weak, copies))
}

/// The directory of the lists a trace-at-build run writes and groups from (LT-1): `target/product/<profile>`.
pub fn trace_lists_dir(product: &Path, profile: Profile) -> std::path::PathBuf {
    product.join(profile.name())
}

/// LAYOUT-TRACE-AT-BUILD (LT-1): the start-up lists of this build, from a trace of this build. A product finished
/// ungrouped from [`crate::hottext::PRE_GROUP_ARCHIVE`] (`libc.a`, `niji-crt1.o`, `.profile` in
/// `target/product/<profile>/trace`) is what the probes link against; `tools/hottext/regen.sh --products <dir>`
/// traces them (every probe and `page_faults` mode the contracts measure) and writes the generated lists into
/// [`trace_lists_dir`], which this process then reads ([`crate::hotlists::force_dir`]). Nothing of an earlier build
/// is read: the lists are written fresh, so no function name crosses a build. Not part of `NIJI_BUILD_TAG` (that
/// hashes `crates/`, `csys/` and `include/` only): the trace never causes a second compile.
fn trace_layout(root: &Path, product: &Path, profile: Profile) -> Result<(), String> {
    let lists = trace_lists_dir(product, profile);
    let tracer = std::env::var("HOTTEXT_GDB").unwrap_or_else(|_| "gdb".into());
    let usable = Command::new(&tracer).args(["-nx", "-batch", "-ex", "python print(1)"]).output();
    if !usable.as_ref().is_ok_and(|o| o.status.success()) {
        let why = match usable {
            Ok(o) => format!("{tracer} -batch failed ({}): {}", o.status, String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("")),
            Err(e) => format!("{tracer}: {e}"),
        };
        return Err(format!(
            "so: trace-at-build (the default): no usable tracer ({why}); trace-at-build needs gdb with Python on this builder. Install it, or build an ungrouped product (correct, more start-up faults) with {}=ungrouped",
            crate::hotlists::TRACE_ENV
        ));
    }
    let tdir = lists.join("trace");
    let _ = fs::remove_dir_all(&tdir);
    let saved = lists.join(crate::hottext::PRE_GROUP_ARCHIVE);
    // XTASK-SO-PRODUCT-CACHE: the lists of an earlier trace of this archive, with the same tree (but its Rust
    // sources), tools, xtask binary, environment and profile.
    let env = |k: &str| std::env::var(k).ok();
    let cache_names: Vec<String> = crate::hotlists::GENERATED.iter().map(|g| g.to_string()).chain(std::iter::once("trace.log".to_string())).collect();
    let trace_key = match crate::so_cache::mode(&env) {
        crate::so_cache::Mode::Use => match crate::so_cache::Ctx::of_process(root, &env, profile.name().to_string()).and_then(|ctx| crate::so_cache::trace_key(&ctx, &saved)) {
            Ok(k) => Some(k),
            Err(e) => {
                println!("so: trace cache not usable ({e}): tracing");
                None
            }
        },
        _ => None,
    };
    if let Some(k) = &trace_key
        && let Some(lines) = crate::so_cache::trace_restore(root, k, &lists)? {
            for l in lines {
                println!("{l}");
            }
            return Ok(());
        }
    let mut printed = Vec::new();
    fs::create_dir_all(&tdir).map_err(|e| format!("{}: {e}", tdir.display()))?;
    let copy = tdir.join("niji-processed.a");
    fs::copy(&saved, &copy).map_err(|e| format!("copy {}: {e}", saved.display()))?;
    finish_archive(root, &copy, product, &tdir.join("libc.a"), Layout::Ungrouped)?;
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    build_crt1(root, &cc, &tdir)?;
    fs::write(tdir.join(".profile"), format!("{}\n", profile.name())).map_err(|e| e.to_string())?;
    let log = lists.join("trace.log");
    let logf = fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let errf = logf.try_clone().map_err(|e| e.to_string())?;
    println!("so: trace-at-build: tracing the probes linked against this build (log {})", log.display());
    let before = tracked_files(root)?;
    // HOT-TRACER-COST-2: the trace's own `step:` line (also when it failed): its share of the build shows in every log.
    let started = std::time::Instant::now();
    let st = Command::new("bash")
        .arg(root.join("tools/hottext/regen.sh"))
        .arg(root)
        .arg("--products")
        .arg(&tdir)
        // No Python helper of the trace may leave bytecode (`__pycache__`) in the tree.
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env(crate::hotlists::ENV, &lists)
        .current_dir(root)
        .stdout(logf)
        .stderr(errf)
        .status()
        .map_err(|e| format!("tools/hottext/regen.sh: {e}"))?;
    println!("{}", phase_line("trace-at-build", started.elapsed()));
    // A build never writes the tree: the trace's lists go to `lists` only, and the hand-kept inputs stay
    // as committed (a regen.sh step that rewrites one in place would dirty every trace-mode build).
    let changed = restore_tracked(root, &before)?;
    if !changed.is_empty() {
        return Err(format!(
            "so: trace-at-build: tools/hottext/regen.sh changed {} in {} during the trace (restored); a trace-at-build run writes only {}",
            changed.join(", "),
            crate::hotlists::TRACKED,
            lists.display()
        ));
    }
    if !st.success() {
        let text = fs::read_to_string(&log).unwrap_or_default();
        let tail: Vec<&str> = text.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!("so: trace-at-build: tracing failed ({st}); last lines of {}:\n{}", log.display(), tail.join("\n")));
    }
    for l in fs::read_to_string(&log).unwrap_or_default().lines().filter(|l| l.starts_with("hot-text:") || l.starts_with("startup-text:") || l.starts_with("probe-text:")) {
        let line = format!("so: trace-at-build: {l}");
        println!("{line}");
        printed.push(line);
    }
    if let Some(k) = &trace_key
        && crate::so_cache::reads_in_key(root, "trace cache")? {
            crate::so_cache::trace_store(root, k, &lists, &cache_names, &printed);
        }
    Ok(())
}

/// The regular files directly in [`crate::hotlists::TRACKED`] (the hand-kept layout inputs), by
/// name, with their contents (LAYOUT-TRACE-AT-BUILD: [`trace_layout`] checks the trace left them alone).
fn tracked_files(root: &Path) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let dir = root.join(crate::hotlists::TRACKED);
    let mut out = std::collections::BTreeMap::new();
    for e in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        if e.file_type().map_err(|er| format!("{}: {er}", e.path().display()))?.is_file() {
            let data = fs::read(e.path()).map_err(|er| format!("{}: {er}", e.path().display()))?;
            out.insert(e.file_name().to_string_lossy().into_owned(), data);
        }
    }
    Ok(out)
}

/// Puts [`crate::hotlists::TRACKED`] back as `before` recorded it (a changed or removed file rewritten, an added
/// one removed) and returns the names it had to put back, sorted.
fn restore_tracked(root: &Path, before: &std::collections::BTreeMap<String, Vec<u8>>) -> Result<Vec<String>, String> {
    let dir = root.join(crate::hotlists::TRACKED);
    let after = tracked_files(root)?;
    let mut changed = Vec::new();
    for (name, data) in before {
        if after.get(name) != Some(data) {
            fs::write(dir.join(name), data).map_err(|e| format!("{}: {e}", dir.join(name).display()))?;
            changed.push(name.clone());
        }
    }
    for name in after.keys().filter(|n| !before.contains_key(*n)) {
        fs::remove_file(dir.join(name)).map_err(|e| format!("{}: {e}", dir.join(name).display()))?;
        changed.push(name.clone());
    }
    changed.sort();
    Ok(changed)
}

/// The archive's last steps, after the start-up state placement: the hot-text grouping from the lists `layout`
/// names, the start-up read-only data, the link edges, the weakening (into `out`, published) and its checks.
/// Returns the weakening counts.
fn finish_archive(root: &Path, archive: &Path, product: &Path, out: &Path, layout: crate::hotlists::Layout) -> Result<(usize, usize), String> {
    let list = match layout {
        Layout::Ungrouped => std::path::PathBuf::new(),
        Layout::Traced => crate::hotlists::path("hot-text.list")?,
    };
    lay_out_archive(root, archive, product, &list, layout)?;
    let staged = tmp_name(out);
    finish_staged(root, archive, product, out, &staged)
}

/// The layout steps of [`finish_archive`] on `archive`, in place: the hot-text grouping from `list`, the start-up
/// read-only data and the link-edge words. LAYOUT-DYN-TRACE: libc.so.6's own layout runs them on a copy of the
/// archive before grouping, with its own list ([`relayout_libc_so`]).
fn lay_out_archive(root: &Path, archive: &Path, product: &Path, list: &Path, layout: Layout) -> Result<(), String> {
    // The functions short programs run, grouped into `.text.hot.*` (PAGEFAULTS-2: fewer text faults).
    let (hot, _) = crate::hottext::group(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), archive, list, &product.join("hot-work"), layout)?;
    println!("so: {hot} function sections grouped as hot text");
    // The read-only data start-up reads, after the grouping (it places STARTUP_NAMES), in one aligned section (D-X.62).
    let (ro, ro_bytes, relro, relro_bytes) = crate::startup_ro::place(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), archive, root, &product.join("startup-ro-work"))?;
    println!("so: {ro} start-up read-only data sections in {} (at most {ro_bytes} of {} bytes)", crate::startup_ro::SECTION, crate::startup_ro::ALIGN);
    // STARTUP-DATA-PAGE-ALIGN: and the start-up relro sections in one page-aligned group.
    println!("so: {relro} start-up relro sections in {} (at most {relro_bytes} bytes, from a {}-byte boundary)", crate::startup_ro::RELRO_SECTION, crate::startup_ro::PAGE);
    let edges = exclude_link_edges(archive)?;
    println!("so: {edges} link-edge words excluded from every link output (D-22.16)");
    check_archive_elf(archive)
}

/// The rest of [`finish_archive`]: `archive` (laid out) weakened into `staged` and published as `out`.
fn finish_staged(root: &Path, archive: &Path, product: &Path, out: &Path, staged: &Path) -> Result<(usize, usize), String> {
    let staged = staged.to_path_buf();
    let weak = weaken_archive(archive, &product.join("weaken"), &staged)?;
    // After the weakening pass, which rebuilds the product crate's objects.
    shared_personality_ref(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), &staged, &product.join("personality-work"))?;
    // D-22.21: the published archive only (libc.so.6 keeps the form that returns 0).
    static_unwinder_member(root, &staged, &product.join("unwinder-work"))?;
    println!("so: libc.a refers weakly to the unwinder a static program links (D-22.21)");
    // D-X.225: the published archive only (libc.so.6 is linked from `archive` with the marker defined).
    static_realloc_member(root, &staged, &product.join("realloc-work"))?;
    println!("so: libc.a defines realloc in {REALLOC_MEMBER}: a static program defining realloc starts routed (D-X.225)");
    // LAYOUT-GOT-ORDER (D-X.140): the published archive only (libc.so.6 was linked from `archive`, and a
    // position-independent link keeps these GOT slots anyway), so a static program has no `.got`.
    let got = crate::gotrelax::mark_archive(&staged)?;
    if got.marked == 0 {
        return Err(format!(
            "{}: no plain R_X86_64_GOTPCREL on an add/cmp/... operand to mark (D-X.140): the compiler now emits the relaxable form itself? Check that static programs have no .got, then retire xtask/src/gotrelax.rs",
            staged.display()
        ));
    }
    println!("so: {} GOT operands of add/cmp/... marked relaxable in {} members, {} plain GOTPCREL left (D-X.140)", got.marked, got.members, got.left);
    insert_static_anchors(root, &staged, &product.join("anchor-work"))?;
    rust_symbols_stay_local(&staged)?;
    check_archive_elf(&staged)?;
    boot_anchor_pc_relative(&staged)?;
    publish(&staged, out)?;
    Ok(weak)
}

/// The name every link-edge static carries (D-22.16): a `#[used]` Rust static whose only job is
/// an undefined symbol in its object, so that a static link taking the object also takes the
/// archive member defining that symbol (`NIJI_LINK_EDGE_PTHREAD_ONCE`: the keys pull
/// machine/once.S). Its 8-byte word is never read.
const LINK_EDGE: &str = "NIJI_LINK_EDGE_";

/// Marks each link-edge static's section (`.data.rel.ro.<mangled name>`) `SHF_EXCLUDE` in
/// `archive`: the linker then puts neither the word nor its relocation in any program or in
/// `libc.so.6` (`#[used]` makes the section `SHF_GNU_RETAIN`, so `--gc-sections` alone keeps it,
/// and in `libc.so.6` it would cost a `R_X86_64_RELATIVE` relocation at every start), while the
/// object's undefined symbol still pulls the member. Returns the number of such sections; an
/// archive with none, or one the flag did not reach, is an error.
fn exclude_link_edges(archive: &Path) -> Result<usize, String> {
    let objcopy = std::env::var("OBJCOPY").unwrap_or_else(|_| "objcopy".into());
    let pattern = format!(".data.rel.ro.*{LINK_EDGE}*");
    run(Command::new(&objcopy).arg(format!("--set-section-flags={pattern}=contents,exclude")).arg(archive))?;
    run(Command::new(std::env::var("AR").unwrap_or_else(|_| "ar".into())).arg("s").arg(archive))?;
    let out = Command::new("readelf").args(["-SW"]).arg(archive).output().map_err(|e| format!("readelf: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut found = 0;
    for l in text.lines().filter(|l| l.contains(LINK_EDGE)) {
        // `[Nr] Name Type Address Off Size ES Flg Lk Inf Al`: after the bracketed index, the
        // name is the first field and the flags the seventh (its `.rela` section is not checked).
        let fields: Vec<&str> = l.split(']').nth(1).unwrap_or("").split_whitespace().collect();
        if !fields.first().is_some_and(|n| n.starts_with(".data.rel.ro.")) {
            continue;
        }
        if !fields.get(6).is_some_and(|f| f.contains('E') && !f.contains('A')) {
            return Err(format!("{}: link-edge section not excluded: {}", archive.display(), l.trim()));
        }
        found += 1;
    }
    if found == 0 {
        return Err(format!("{}: no {LINK_EDGE}* section (renamed static? D-22.16)", archive.display()));
    }
    Ok(found)
}

/// `so` carries no link-edge word (D-22.16): no symbol named `NIJI_LINK_EDGE_*`.
fn check_no_link_edge(so: &Path) -> Result<(), String> {
    let out = Command::new("nm").arg(so).output().map_err(|e| format!("nm: {e}"))?;
    match String::from_utf8_lossy(&out.stdout).lines().find(|l| l.contains(LINK_EDGE)) {
        Some(l) => Err(format!("{} carries a link-edge word: {l}", so.display())),
        None => Ok(()),
    }
}

/// The unwinder entries libc.a refers to weakly (machine/unwinder.S, D-22.21).
const STATIC_UNWINDER: [&str; 2] = ["_Unwind_ForcedUnwind", "_Unwind_GetCFA"];

/// The source of the unwinder entries (D-22.21) and the libc.a member made from it.
const UNWINDER_SRC: &str = "csys/src/machine/unwinder.S";
const UNWINDER_MEMBER: &str = "niji-unwinder.o";
/// The entry the library's thread exit calls (machine/unwinder.S).
const UNWINDER_ENTRY: &str = "niji_machine_unwind_force";

/// D-22.21: adds to the published `archive` the member [`UNWINDER_MEMBER`], machine/unwinder.S
/// assembled with -DNIJI_STATIC_ARCHIVE (weak references to [`STATIC_UNWINDER`]); the C layer
/// leaves the file out of the library product, so the archive's thread exit refers to its
/// entries undefined. Before, no member may define [`UNWINDER_ENTRY`] (under any prefix) and
/// some member must refer to it; after, the new member must be the archive's only reference to
/// [`STATIC_UNWINDER`], a weak one each; anything else is an error.
fn static_unwinder_member(root: &Path, archive: &Path, work: &Path) -> Result<(), String> {
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    // `nm -A` lines: `<archive>:<member>:<value> <kind> <name>` (the value is blank when undefined).
    let nm = |args: &[&str]| -> Result<Vec<(String, String, String)>, String> {
        let out = Command::new("nm").args(["-A"]).args(args).arg(archive).output().map_err(|e| format!("nm: {e}"))?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace().rev();
                let (sym, kind) = (w.next()?, w.next()?);
                Some((l.split(':').nth(1)?.to_string(), kind.to_string(), sym.to_string()))
            })
            .collect())
    };
    let defined = nm(&["--defined-only"])?;
    if let Some((m, _, s)) = defined.iter().find(|(_, _, s)| s.ends_with(UNWINDER_ENTRY)) {
        return Err(format!("{}: member {m} defines {s}: {UNWINDER_SRC} must reach libc.a only as {UNWINDER_MEMBER} (crates/boundary/build.rs)", archive.display()));
    }
    let undefined = nm(&["--undefined-only"])?;
    if !undefined.iter().any(|(_, _, s)| s == UNWINDER_ENTRY) {
        return Err(format!("{}: no member refers to {UNWINDER_ENTRY} (crates/boundary/src/cancel.rs)", archive.display()));
    }
    run(Command::new(&cc).arg("-c").arg("-DNIJI_STATIC_ARCHIVE").arg(root.join(UNWINDER_SRC)).arg("-o").arg(work.join(UNWINDER_MEMBER)))?;
    run(Command::new(&ar).current_dir(work).arg("rs").arg(archive).arg(UNWINDER_MEMBER))?;
    let refs: Vec<(String, String, String)> = nm(&["--undefined-only"])?.into_iter().filter(|(_, _, s)| STATIC_UNWINDER.contains(&s.as_str())).collect();
    let want: Vec<(String, String, String)> = STATIC_UNWINDER.iter().map(|s| (UNWINDER_MEMBER.to_string(), "w".to_string(), (*s).to_string())).collect();
    if refs != want {
        return Err(format!("{}: references to the unwinder are {refs:?}, expected only {want:?} (D-22.21)", archive.display()));
    }
    Ok(())
}

/// The source of libc.a's `realloc` member (STATIC-MALLOC-REALLOC-KEY, ruling #7583, owner #10296)
/// and the member made from it.
const REALLOC_SRC: &str = "csys/src/machine/realloc.S";
const REALLOC_MEMBER: &str = "niji-realloc.o";
/// The absolute symbol [`REALLOC_MEMBER`] defines and libc.so.6's link defines too: the routing word's
/// initial value as its address (crates/boundary/src/caller_alloc.rs `REALLOC_OWN_ADDR`).
pub const REALLOC_OWN_NAME: &str = "__niji_realloc_own";
/// Its value, the closed state: heap.rs `REALLOC_OWN_VALUE` (`RESERVE_OPEN + 1`), which
/// `realloc_own_value_matches_the_heap` keeps equal to this.
pub const REALLOC_OWN_VALUE: u64 = 0xfff9;
/// The weak value the static anchors (csys/src/machine/entry.S, `NIJI_STATIC_ANCHOR`) give
/// [`REALLOC_OWN_NAME`]: all ones, the routed state. It stands when the program defines `realloc`,
/// so that the link takes no [`REALLOC_MEMBER`].
const REALLOC_ROUTED_VALUE: i64 = -1;

/// D-X.225: makes a static program's link decide its allocation route. In the published `archive`,
/// the member defining `realloc` (weak, the Rust crate's) has the definition renamed to the library's
/// own name `__niji_libc_realloc` (still weak) and so loses `realloc` itself. The rename also moves
/// that member's own references: the only one allowed is an address load (`R_X86_64_REX_GOTPCRELX`,
/// `heap::entry_points`, MALLOC_TRACE's caller search, which wants the body a frame runs in, not the
/// thunk, a `jmp` that leaves no frame); a call (any other relocation type) is an error, as it would
/// no longer reach a replacement. Every reference to [`REALLOC_OWN_NAME`] is made weak; [`REALLOC_MEMBER`] (`realloc: jmp __niji_libc_realloc`, weak, and
/// the marker at [`REALLOC_OWN_VALUE`]) is appended. A static link takes it only when the program
/// leaves `realloc` undefined. Anything else found before or after is an error.
fn static_realloc_member(root: &Path, archive: &Path, work: &Path) -> Result<(), String> {
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let objcopy = std::env::var("OBJCOPY").unwrap_or_else(|_| "objcopy".into());
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    // `nm -A` lines: `<archive>:<member>:<value> <kind> <name>`: (member, kind, name).
    let nm = |args: &[&str]| -> Result<Vec<(String, String, String)>, String> {
        let out = Command::new("nm").args(["-A"]).args(args).arg(archive).output().map_err(|e| format!("nm: {e}"))?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace().rev();
                let (sym, kind) = (w.next()?, w.next()?);
                Some((l.split(':').nth(1)?.to_string(), kind.to_string(), sym.to_string()))
            })
            .collect())
    };
    let own = format!("{OWN_PREFIX}realloc");
    let defined = nm(&["--defined-only"])?;
    let def: Vec<&(String, String, String)> = defined.iter().filter(|(_, _, s)| s == "realloc").collect();
    let [(dm, kind, _)] = def.as_slice() else { return Err(format!("{}: members defining realloc: {def:?}, expected one (D-X.225)", archive.display())) };
    if kind != "W" {
        return Err(format!("{}: {dm} defines realloc as {kind}, expected weak (D-X.14)", archive.display()));
    }
    if let Some((m, _, s)) = defined.iter().find(|(_, _, s)| *s == own || s == REALLOC_OWN_NAME) {
        return Err(format!("{}: member {m} already defines {s} (D-X.225)", archive.display()));
    }
    let refs: BTreeSet<String> = nm(&["--undefined-only"])?.into_iter().filter(|(_, _, s)| s == REALLOC_OWN_NAME).map(|(m, _, _)| m).collect();
    if refs.is_empty() {
        return Err(format!("{}: no member refers to {REALLOC_OWN_NAME} (crates/boundary/src/heap.rs RESERVE_LAST)", archive.display()));
    }
    let mut change = refs.clone();
    change.insert(dm.clone());
    run(Command::new(&ar).current_dir(work).arg("x").arg(archive).args(&change))?;
    for m in &change {
        let obj = work.join(m);
        let mut c = Command::new(&objcopy);
        if m == dm {
            if !symbols_of(&obj)?.iter().any(|(n, ty, b, _, _)| n == "realloc" && ty == "FUNC" && b == "WEAK") {
                return Err(format!("{m}: no weak function realloc"));
            }
            // `objdump -r` lines: `<offset> <type> <symbol>[+-]<addend>`.
            let out = Command::new("objdump").arg("-r").arg(&obj).output().map_err(|e| format!("objdump: {e}"))?;
            let text = String::from_utf8_lossy(&out.stdout);
            let calls: Vec<&str> = text
                .lines()
                .filter(|l| l.split_whitespace().nth(2).is_some_and(|v| v.split(['+', '-']).next() == Some("realloc")))
                .filter(|l| l.split_whitespace().nth(1) != Some("R_X86_64_REX_GOTPCRELX"))
                .collect();
            if !out.status.success() || !calls.is_empty() {
                return Err(format!("{m}: relocations naming realloc other than an address load: {calls:?}: renamed, such a call would no longer reach a replacement (D-X.225)"));
            }
            c.arg(format!("--redefine-sym=realloc={own}"));
        }
        if refs.contains(m) {
            c.arg(format!("--weaken-symbol={REALLOC_OWN_NAME}"));
        }
        run(c.arg(&obj))?;
    }
    run(Command::new(&ar).current_dir(work).arg("r").arg(archive).args(&change))?;
    run(Command::new(&cc).arg("-c").arg(format!("-DNIJI_REALLOC_OWN={REALLOC_OWN_VALUE:#x}")).arg(root.join(REALLOC_SRC)).arg("-o").arg(work.join(REALLOC_MEMBER)))?;
    run(Command::new(&ar).current_dir(work).arg("rs").arg(archive).arg(REALLOC_MEMBER))?;
    let defined = nm(&["--defined-only"])?;
    let got = |name: &str| -> Vec<(String, String)> { defined.iter().filter(|(_, _, s)| s == name).map(|(m, k, _)| (m.clone(), k.clone())).collect() };
    let want = [("realloc", REALLOC_MEMBER, "W"), (own.as_str(), dm.as_str(), "W"), (REALLOC_OWN_NAME, REALLOC_MEMBER, "A")];
    for (name, m, k) in want {
        if got(name) != [(m.to_string(), k.to_string())] {
            return Err(format!("{}: {name} defined as {:?}, expected only in {m} as {k} (D-X.225)", archive.display(), got(name)));
        }
    }
    let undefined = nm(&["--undefined-only"])?;
    if let Some((m, k, _)) = undefined.iter().find(|(_, k, s)| s == REALLOC_OWN_NAME && k != "w") {
        return Err(format!("{}: {m} refers to {REALLOC_OWN_NAME} as {k}, expected weak: it would pull {REALLOC_MEMBER} into every link (D-X.225)", archive.display()));
    }
    if !undefined.iter().any(|(_, _, s)| s == "realloc") {
        return Err(format!("{}: no member refers to realloc: {REALLOC_MEMBER} would never be linked (D-X.225)", archive.display()));
    }
    let _ = fs::remove_dir_all(work);
    Ok(())
}

/// LAYOUT-RO-STABLE (D-X.143): the linker-script fragment both libc links add. GNU ld's default script puts
/// `.rodata1` (the start-up read-only group, 64 KiB aligned) after `.rodata`, so the gap ahead of the group
/// followed the text's size, and the linker starts a new segment where a gap holds a whole page: one or two
/// read-only PT_LOADs by the text's size (DYN-START-BISECT-1120: two cost each dynamic start about 1,250
/// user instructions, the loader's extra mapping). Placed first, the group starts the read-only segment on
/// its alignment (the gap is the one between segments) and `.rodata` follows it without a gap.
/// VALGRIND-DBG-RODATA (D-X.150): the group's output section is [`LIBC_SO_STARTUP_RO`], not `.rodata1`.
const RODATA1_FIRST: &str = "SECTIONS\n{\n  .startup_ro : { *(.rodata1) }\n}\nINSERT BEFORE .rodata;\n";

/// VALGRIND-DBG-RODATA (D-X.150, GitHub issue #13): the output section of libc.so.6's start-up read-only group
/// (the archive's `.rodata1` input sections, [`RODATA1_FIRST`]). Valgrind's ELF reader (3.24) takes the
/// first section whose name starts with `.rodata` as the object's read-only data and, reading the object's
/// separate debug file (libc6-dbg), asserts that the section named exactly `.rodata` there has that size:
/// with `.rodata1` ahead of `.rodata` every valgrind tool aborted once libc6-dbg was installed. A name
/// outside the `.rodata` prefix leaves `.rodata` the one such section; only the section header's name
/// changes (no loaded byte moves).
pub const LIBC_SO_STARTUP_RO: &str = ".startup_ro";

/// VALGRIND-DBG-RODATA (D-X.150): `so` has at most one section whose name starts with `.rodata`, and it is
/// `.rodata` (what valgrind's reader needs of a shared object with a separate debug file, [`LIBC_SO_STARTUP_RO`]).
fn check_debug_reader_rodata(so: &Path) -> Result<(), String> {
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    debug_reader_rodata_errors(&String::from_utf8_lossy(&secs.stdout)).map_err(|e| format!("{}: {e} (xtask/src/so.rs LIBC_SO_STARTUP_RO)", so.display()))
}

/// STATIC-ARCHIVE-NODEBUG (docs/plans/STATIC-LINK-PULL-DESIGN.md 1.3): strips the `.debug_*` sections of the
/// archive's members. A static link copies them whole into each program though none is mapped. Symbols and
/// allocated sections stay. Run after the utilities, which link the release archive, and only when this build
/// wrote it; [`check_archive_nodebug`] checks the result.
fn strip_archive_debug(archive: &Path) -> Result<(), String> {
    let tmp = tmp_name(archive);
    fs::copy(archive, &tmp).map_err(|e| format!("copy {}: {e}", archive.display()))?;
    run(Command::new("strip").arg("--strip-debug").arg("--enable-deterministic-archives").arg(&tmp))?;
    publish(&tmp, archive)
}

/// After-build check: no member of the shipped `libc.a` has a `.debug_*` section.
fn check_archive_nodebug(archive: &Path) -> Result<(), String> {
    let secs = Command::new("readelf").arg("-SW").arg(archive).output().map_err(|e| format!("readelf: {e}"))?;
    if !secs.status.success() {
        return Err(format!("readelf -SW {}: {}", archive.display(), String::from_utf8_lossy(&secs.stderr).trim()));
    }
    archive_debug_errors(&String::from_utf8_lossy(&secs.stdout)).map_err(|e| format!("{}: {e}", archive.display()))
}

/// The check of [`strip_archive_debug`] on `readelf -SW` text of the archive: no member has a `.debug_*` section.
pub fn archive_debug_errors(readelf: &str) -> Result<(), String> {
    let n = readelf
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().next())
        .filter(|n| n.starts_with(".debug_") || n.starts_with(".zdebug_"))
        .count();
    if n == 0 { Ok(()) } else { Err(format!("{n} debug sections in the archive's members (a static link copies them whole into every program)")) }
}

/// The check of [`check_debug_reader_rodata`] on `readelf -SW` text.
pub fn debug_reader_rodata_errors(readelf: &str) -> Result<(), String> {
    let names: Vec<&str> = readelf
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().next())
        .filter(|n| n.starts_with(".rodata"))
        .collect();
    match names.as_slice() {
        [] | [".rodata"] => Ok(()),
        _ => Err(format!("read-only data sections {}: valgrind reads only one section named `.rodata` (with libc6-dbg installed, a second `.rodata*` section aborts it)", names.join(", "))),
    }
}

/// DYN-START-RING: the linker-script fragment that puts libc.so.6's PLT after its text. GNU ld's default script
/// puts `.plt` and `.plt.got` ahead of `.text` (64 KiB aligned: the window bins), so the gap between them
/// followed the size of the read-only headers and tables before them, and where that gap held a whole page the
/// linker started a second executable PT_LOAD (a few hundred bytes fewer symbols did it: one more program header
/// and mapping per dynamic start, about +3.2k user instructions). After the text, the PLT follows it without a
/// gap and `.text` starts the executable segment on its alignment (the gap is the one between segments).
const PLT_AFTER_TEXT: &str = "SECTIONS\n{\n  .plt : { *(.plt) *(.iplt) }\n  .plt.got : { *(.plt.got) }\n  .plt.sec : { *(.plt.sec) }\n}\nINSERT AFTER .text;\n";

/// LIBC-SELF-BIND (D-27.76, ruling #7401): the functions libc.so.6's own references leave preemptible. The
/// link binds every other reference to a function the library defines to that definition (`--dynamic-list`
/// with `--dynamic-list-data`: `-Bsymbolic-functions` with exceptions), so a start no longer looks up ~230 of
/// the library's own names through the whole scope. These stay preemptible: the malloc family the GNU C Library
/// manual lets a program replace ("Replacing malloc"), whose internal callers (strdup, fopen, every allocation
/// the library hands to its caller) reach the program's definitions, as on the reference. Data stays
/// preemptible as a whole (`--dynamic-list-data`): a program's COPY of `stdout`, `optind`, `__fpu_control` or
/// any other exported object is the one the library uses. Per-family probes of the reference
/// (conformance/c/x_self_bind.c) found no other function whose internal callers reach a program's definition.
/// It is the static archive's list ([`INTERPOSABLE`], D-X.14), so the two links cannot disagree on which
/// functions a program replaces.
pub const LIBC_PREEMPTIBLE: &[&str] = INTERPOSABLE;

/// The `--dynamic-list` file of [`LIBC_PREEMPTIBLE`].
fn libc_dynamic_list() -> String {
    let mut s = String::from("{\n");
    for n in LIBC_PREEMPTIBLE {
        s.push_str(&format!("  {n};\n"));
    }
    s.push_str("};\n");
    s
}

/// LIBC-SELF-BIND: the symbolic relocations of `so` that look up a function the object defines are exactly
/// those of [`LIBC_PREEMPTIBLE`], and the object's data references stay symbolic. Returns the number of
/// symbolic relocations (all names) for the build log.
fn check_self_binding(so: &Path) -> Result<usize, String> {
    let text = |args: &[&str]| -> Result<String, String> {
        let o = Command::new("readelf").args(args).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    self_binding_errors(&text(&["-rW"])?, &text(&["--dyn-syms", "-W"])?).map_err(|e| format!("{}: {e} (xtask/src/so.rs LIBC_PREEMPTIBLE)", so.display()))
}

/// The check of [`check_self_binding`] on `readelf -rW` and `readelf --dyn-syms -W` text.
pub fn self_binding_errors(relocs: &str, dynsyms: &str) -> Result<usize, String> {
    let mut defined: BTreeMap<&str, &str> = BTreeMap::new();
    for l in dynsyms.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() >= 8 && f[0].ends_with(':') && f[6] != "UND" {
            defined.entry(f[7].split('@').next().unwrap_or(f[7])).or_insert(f[3]);
        }
    }
    let (mut symbolic, mut data) = (0usize, 0usize);
    let mut bound_late = BTreeSet::new();
    for l in relocs.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 5 || !f[2].starts_with("R_X86_64_") || f[2].ends_with("RELATIVE") || u64::from_str_radix(f[0], 16).is_err() {
            continue;
        }
        let name = f[4].split('@').next().unwrap_or(f[4]);
        symbolic += 1;
        match defined.get(name) {
            Some(&"FUNC") | Some(&"IFUNC") if !LIBC_PREEMPTIBLE.contains(&name) => {
                bound_late.insert(name);
            }
            Some(&"OBJECT") => data += 1,
            _ => {}
        }
    }
    if !bound_late.is_empty() {
        return Err(format!("{} functions the object defines are still looked up at load time: {}", bound_late.len(), bound_late.into_iter().collect::<Vec<_>>().join(", ")));
    }
    if data == 0 {
        return Err("no symbolic reference to the object's own data is left (a program's COPY relocation of stdout or optind would not be the library's)".into());
    }
    Ok(symbolic)
}

/// DYN-START-RING: `so` has exactly one executable PT_LOAD ([`PLT_AFTER_TEXT`]).
fn check_executable_segment(so: &Path) -> Result<(), String> {
    let ph = Command::new("readelf").arg("-lW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    executable_segment_errors(&String::from_utf8_lossy(&ph.stdout)).map_err(|e| format!("{}: {e} (xtask/src/so.rs PLT_AFTER_TEXT)", so.display()))
}

/// The check of [`check_executable_segment`] on `readelf -lW` text: one PT_LOAD with the `E` flag.
pub fn executable_segment_errors(phdrs: &str) -> Result<(), String> {
    let exec: Vec<&str> = phdrs
        .lines()
        .filter(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            w.first() == Some(&"LOAD") && w.len() >= 8 && w[6..w.len() - 1].contains(&"E")
        })
        .filter_map(|l| l.split_whitespace().nth(2))
        .collect();
    match exec.len() {
        1 => Ok(()),
        0 => Err("no executable PT_LOAD".into()),
        n => Err(format!("{n} executable PT_LOADs ({}), not one: the text's segments depend on the size of what precedes it again", exec.join(", "))),
    }
}

/// LIBC-DATA-STARTUP-PAGES (D-X.224): no dynamic relocation of `so` writes into `.data`, and `.data1` (the
/// written start-up cluster, which holds the relocated writable objects) starts a page.
fn check_relocated_data(so: &Path) -> Result<(), String> {
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    let bytes = fs::read(so).map_err(|e| format!("{}: {e}", so.display()))?;
    relocated_data_errors(&String::from_utf8_lossy(&secs.stdout), &bytes).map_err(|e| format!("{}: {e} (xtask/src/coldbss.rs move_relocated_data)", so.display()))
}

/// The addresses the words of a `DT_RELR` table relocate (ELF gABI: an even word is an address, an odd word
/// a bitmap of the 63 words after the previous address's run).
pub fn relr_targets(words: impl IntoIterator<Item = u64>) -> Vec<u64> {
    let (mut out, mut next) = (Vec::new(), 0u64);
    for w in words {
        if w & 1 == 0 {
            out.push(w);
            next = w.wrapping_add(8);
        } else {
            out.extend((0..63u64).filter(|j| (w >> (j + 1)) & 1 == 1).map(|j| next.wrapping_add(8 * j)));
            next = next.wrapping_add(63 * 8);
        }
    }
    out
}

/// The check of [`check_relocated_data`] on `readelf -SW` text and the object's bytes: no target of its
/// `RELR` or `RELA` sections (the dynamic relocations) inside `.data`, and `.data1` page-aligned.
pub fn relocated_data_errors(sections: &str, bytes: &[u8]) -> Result<(), String> {
    // `[Nr] Name Type Address Off Size ...`
    let secs: Vec<(String, String, u64, usize, usize)> = sections
        .lines()
        .filter_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            let hex = |i: usize| u64::from_str_radix(g.get(i)?, 16).ok();
            Some((g.first()?.to_string(), g.get(1)?.to_string(), hex(2)?, usize::try_from(hex(3)?).ok()?, usize::try_from(hex(4)?).ok()?))
        })
        .collect();
    let find = |n: &str| secs.iter().find(|s| s.0 == n);
    let (_, _, data1, _, _) = find(".data1").ok_or("no .data1 section (the written start-up cluster)")?;
    if data1 % 4096 != 0 {
        return Err(format!(".data1 at {data1:#x}, not on a page: its anchor (entry.S with NIJI_LIBC_SO) is missing"));
    }
    let Some((_, _, d0, _, dsize)) = find(".data") else { return Ok(()) };
    let mut targets = Vec::new();
    for (name, kind, _, off, size) in &secs {
        let words = || bytes.get(*off..off.saturating_add(*size)).ok_or_else(|| format!("{name}: outside the file"));
        match kind.as_str() {
            "RELR" => targets.extend({ let w = words()?; relr_targets((0..w.len() / 8).filter_map(|i| w.get(8 * i..8 * i + 8)?.try_into().ok().map(u64::from_le_bytes))) }),
            "RELA" => { let w = words()?; targets.extend((0..w.len() / 24).filter_map(|i| w.get(24 * i..24 * i + 8)?.try_into().ok().map(u64::from_le_bytes))) },
            _ => {}
        }
    }
    let inside: Vec<String> = targets.iter().filter(|a| (*d0..d0 + *dsize as u64).contains(a)).map(|a| format!("{a:#x}")).collect();
    if inside.is_empty() {
        Ok(())
    } else {
        Err(format!("{} dynamic relocations write into .data ({}): each such page is written at every start", inside.len(), inside.join(", ")))
    }
}

/// LAYOUT-RO-STABLE (D-X.143): `so`'s read-only data after its text is one PT_LOAD, led by the start-up group.
fn check_read_only_segment(so: &Path) -> Result<(), String> {
    let ph = Command::new("readelf").arg("-lW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    read_only_segment_errors(&String::from_utf8_lossy(&ph.stdout), &String::from_utf8_lossy(&secs.stdout)).map_err(|e| format!("{}: {e} (xtask/src/so.rs RODATA1_FIRST)", so.display()))
}

/// The check of [`check_read_only_segment`] on `readelf -lW` and `readelf -SW` text: exactly one read-only
/// (`R`) PT_LOAD after the last executable one, starting at the start-up group's section.
pub fn read_only_segment_errors(phdrs: &str, sections: &str) -> Result<(), String> {
    // `LOAD off vaddr paddr filesz memsz flags align`, the flags as separate words (`R E`).
    let loads: Vec<(u64, String)> = phdrs
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.first() == Some(&"LOAD") && w.len() >= 8).then_some(())?;
            Some((u64::from_str_radix(w[2].trim_start_matches("0x"), 16).ok()?, w[6..w.len() - 1].concat()))
        })
        .collect();
    let text = loads.iter().rposition(|(_, f)| f.contains('E')).ok_or("no executable PT_LOAD")?;
    let ro: Vec<u64> = loads[text + 1..].iter().filter(|(_, f)| f == "R").map(|(a, _)| *a).collect();
    let list = ro.iter().map(|a| format!("{a:#x}")).collect::<Vec<_>>().join(", ");
    if ro.len() != 1 {
        return Err(format!("{} read-only PT_LOADs after the text ({list}), not one: the read-only layout depends on the text's size again", ro.len()));
    }
    let sec = LIBC_SO_STARTUP_RO;
    let at = sections
        .lines()
        .find_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            (g.first() == Some(&sec)).then_some(())?;
            u64::from_str_radix(g.get(2)?, 16).ok()
        })
        .ok_or_else(|| format!("no {sec} section"))?;
    if at != ro[0] {
        return Err(format!("the read-only PT_LOAD starts at {list}, not at {sec} ({at:#x}): the start-up group no longer leads it"));
    }
    Ok(())
}

/// D-22.21: libc.so.6 neither imports nor refers to [`STATIC_UNWINDER`] (it finds the unwinder
/// with `dlsym` at a thread's exit, D-22.19): no symbol and no start-up lookup.
fn check_no_static_unwinder(so: &Path) -> Result<(), String> {
    let out = Command::new("nm").arg("-D").arg(so).output().map_err(|e| format!("nm: {e}"))?;
    match String::from_utf8_lossy(&out.stdout).lines().find(|l| l.split_whitespace().last().is_some_and(|s| STATIC_UNWINDER.contains(&s) || s == REALLOC_OWN_NAME)) {
        Some(l) => Err(format!("{} refers to the unwinder or exports the routing marker: {l} (D-22.21, D-X.225)", so.display())),
        None => Ok(()),
    }
}

/// LAYOUT-DYN-PHASE (D-X.133): libc.so.6's start-up read-only group starts on its alignment `align` (the
/// anchor came first in the link) and holds every object the interpreter reads
/// ([`crate::startup_ro::LOADER_READ`]).
fn check_rodata1_anchor(so: &Path, align: u64) -> Result<(), String> {
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    let syms = Command::new("nm").args(["-D", "-S", "--defined-only"]).arg(so).output().map_err(|e| format!("nm: {e}"))?;
    rodata1_anchor_errors(&String::from_utf8_lossy(&secs.stdout), &String::from_utf8_lossy(&syms.stdout), align).map_err(|e| format!("{}: {e} (csys/src/machine/entry.S NIJI_LIBC_SO, xtask/src/startup_ro.rs)", so.display()))
}

/// The check of [`check_rodata1_anchor`] on `readelf -SW` and `nm -D -S --defined-only` text.
pub fn rodata1_anchor_errors(readelf: &str, nm: &str, align: u64) -> Result<(), String> {
    let sec = LIBC_SO_STARTUP_RO;
    let (at, size) = readelf
        .lines()
        .find_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            (g.first() == Some(&sec)).then_some(())?;
            Some((u64::from_str_radix(g.get(2)?, 16).ok()?, u64::from_str_radix(g.get(4)?, 16).ok()?))
        })
        .ok_or_else(|| format!("no {sec} section"))?;
    if align == 0 || at % align != 0 {
        return Err(format!("{sec} starts at {at:#x}, not on its {align:#x} alignment: the anchor is not the link's first input"));
    }
    for want in crate::startup_ro::LOADER_READ {
        let (addr, len) = nm
            .lines()
            .find_map(|l| {
                let g: Vec<&str> = l.split_whitespace().collect();
                (g.len() == 4 && g[3].split('@').next() == Some(want)).then_some(())?;
                Some((u64::from_str_radix(g[0], 16).ok()?, u64::from_str_radix(g[1], 16).ok()?))
            })
            .ok_or_else(|| format!("{want} is not defined"))?;
        if addr < at || addr + len > at + size {
            return Err(format!("{want} at {addr:#x} (+{len:#x}) lies outside {sec} [{at:#x}, {:#x}): the interpreter's read takes a window of its own", at + size));
        }
    }
    Ok(())
}

/// `niji-crt1.o` in `dir`, assembled for the `libc.a` there; returns its `-D` cluster alignments.
fn build_crt1(root: &Path, cc: &str, dir: &Path) -> Result<(), String> {
    let crt1 = tmp_name(&dir.join("niji-crt1.o"));
    run(Command::new(cc).arg("-c").arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&crt1))?;
    check_start_file(&crt1)?;
    publish(&crt1, &dir.join("niji-crt1.o"))
}

/// CRT-START-FILES (GitHub #27): the static-link anchors, libc.a's first two members (`entry.S`
/// assembled with `-DNIJI_STATIC_ANCHOR`): (member name, the start symbol it defines, static PIE). Each
/// holds the start-up data clusters' empty anchor sections and the text group's end, which the start
/// objects held before, so that only a static link (the one link that reads libc.a) gets them.
const STATIC_ANCHORS: [(&str, &str, bool); 2] = [("niji_static_anchor.o", "__libc_start_main", false), ("niji_static_pie_anchor.o", STATIC_PIE_START, true)];

/// Whether `file` (a link map's input, `.../libc.a(<member>)`) is one of the [`STATIC_ANCHORS`].
pub fn static_anchor_member(file: &str) -> bool {
    STATIC_ANCHORS.iter().any(|a| file.ends_with(&format!("libc.a({})", a.0)))
}

/// Assembles the [`STATIC_ANCHORS`] (each start-up data cluster's start alignment from its size over the
/// whole archive, D-X.64) and inserts them ahead of every other member of `archive`, in that order: a
/// static link takes the first member of the index that defines a symbol still undefined, and the start
/// object leaves exactly the anchor's start symbol undefined, so the anchor is libc.a's first input.
fn insert_static_anchors(root: &Path, archive: &Path, work: &Path) -> Result<(), String> {
    let aligns = crate::startup_ro::cluster_aligns(archive)?;
    println!("so: start-up data cluster alignments {}", aligns.iter().map(|(d, a)| format!("{d}={a}")).collect::<Vec<_>>().join(" "));
    let defines: Vec<String> = aligns.iter().map(|(d, a)| format!("-D{d}={a}")).collect();
    let (cc, ar) = (std::env::var("CC").unwrap_or_else(|_| "cc".into()), std::env::var("AR").unwrap_or_else(|_| "ar".into()));
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let members = |a: &Path| -> Result<Vec<String>, String> {
        let o = Command::new(&ar).arg("t").arg(a).output().map_err(|e| format!("{ar} t: {e}"))?;
        Ok(String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect())
    };
    let first = members(archive)?.into_iter().next().ok_or_else(|| format!("{}: an empty archive", archive.display()))?;
    let mut objs = Vec::new();
    for (name, sym, pie) in STATIC_ANCHORS {
        let o = work.join(name);
        let mut c = Command::new(&cc);
        c.arg("-c").arg("-DNIJI_STATIC_ANCHOR").args(&defines).arg(format!("-DNIJI_START_TARGET={OWN_PREFIX}{sym}"));
        c.arg(format!("-DNIJI_REALLOC_ROUTED={REALLOC_ROUTED_VALUE}"));
        if pie {
            c.arg("-DNIJI_STATIC_PIE");
        }
        run(c.arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&o))?;
        check_group_end(&o)?;
        objs.push(o);
    }
    run(Command::new(&ar).arg("rb").arg(&first).arg(archive).args(&objs))?;
    let now = members(archive)?;
    let want: Vec<&str> = STATIC_ANCHORS.iter().map(|a| a.0).collect();
    if now.iter().take(2).map(String::as_str).ne(want.iter().copied()) {
        return Err(format!("{}: the static anchors {want:?} are not the first members ({:?})", archive.display(), now.iter().take(3).collect::<Vec<_>>()));
    }
    let _ = fs::remove_dir_all(work);
    Ok(())
}

/// The largest section alignment a start object may have: its `_start`'s 64 bytes (CRT-START-FILES).
const START_FILE_ALIGN: u64 = 64;
/// The global definitions a start object may export (a hidden one, such as `niji_eh_frame_start`,
/// exports nothing): `_start`, the data symbols, and gcrt1's `__gmon_start__`.
const START_FILE_EXPORTS: [&str; 5] = ["_start", "__data_start", "data_start", "_IO_stdin_used", "__gmon_start__"];

/// CRT-START-FILES (GitHub #27): a start object holds what a program needs of it and nothing that
/// shapes the program beyond that (`readelf -SW -nW -sW` of `obj`, and `_start`'s first bytes).
fn check_start_file(obj: &Path) -> Result<(), String> {
    let text = |args: &[&str]| -> Result<String, String> {
        let o = Command::new("readelf").args(args).arg(obj).output().map_err(|e| format!("readelf: {e}"))?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let errors = start_file_errors(&text(&["-SW"])?, &text(&["-nW"])?, &text(&["-sW"])?, &text(&["-x", ".text.startup._start"])?);
    match errors.is_empty() {
        true => Ok(()),
        false => Err(format!("{}: {} (CRT-START-FILES, csys/src/machine/entry.S)", obj.display(), errors.join("; "))),
    }
}

/// The check of [`check_start_file`] on readelf's text: every section aligned to at most
/// [`START_FILE_ALIGN`]; the x86 feature (IBT, SHSTK) and ISA (baseline) properties (x86-64 psABI) and the
/// ABI tag (LSB: Linux 3.2.0); `_start` beginning with `endbr64` (the IBT property's promise);
/// `__data_start` global and `data_start` weak, both in `.data`; `_IO_stdin_used` a global 4-byte object;
/// no other exported definition than [`START_FILE_EXPORTS`].
pub fn start_file_errors(sections: &str, notes: &str, symbols: &str, start: &str) -> Vec<String> {
    let mut errors = Vec::new();
    for l in sections.lines() {
        let Some((_, rest)) = l.trim_start().strip_prefix('[').and_then(|r| r.split_once(']')) else { continue };
        let f: Vec<&str> = rest.split_whitespace().collect();
        let (Some(name), Some(align)) = (f.first(), f.last().and_then(|a| a.parse::<u64>().ok())) else { continue };
        if f.len() >= 8 && align > START_FILE_ALIGN {
            errors.push(format!("section {name} aligned to {align} (at most {START_FILE_ALIGN})"));
        }
    }
    let note = |kind: &str, want: &str| notes.lines().any(|l| l.contains(kind) && l.contains(want));
    if !note("NT_GNU_PROPERTY_TYPE_0", "x86 feature: IBT, SHSTK") || !notes.contains("x86 ISA needed: x86-64-baseline") {
        errors.push("no .note.gnu.property with the IBT, SHSTK and x86-64-baseline properties".into());
    }
    if !note("NT_GNU_ABI_TAG", "OS: Linux, ABI: 3.2.0") {
        errors.push("no .note.ABI-tag (Linux, 3.2.0)".into());
    }
    if !start.lines().any(|l| l.trim_start().starts_with("0x00000000 f30f1efa")) {
        errors.push("_start does not begin with endbr64".into());
    }
    let mut data = None;
    let mut have = BTreeSet::new();
    for l in sections.lines() {
        if let Some((ndx, rest)) = l.trim_start().strip_prefix('[').and_then(|r| r.split_once(']'))
            && rest.split_whitespace().next() == Some(".data") {
                data = Some(ndx.trim().to_string());
            }
    }
    for l in symbols.lines() {
        // Num: Value Size Type Bind Vis Ndx Name
        let f: Vec<&str> = l.split_whitespace().collect();
        let [_, _, size, ty, bind, vis, ndx, name] = f[..] else { continue };
        if ndx == "UND" || !matches!(bind, "GLOBAL" | "WEAK") {
            continue;
        }
        have.insert((name, bind, ty, size, ndx == data.as_deref().unwrap_or("?")));
        if vis == "DEFAULT" && !START_FILE_EXPORTS.contains(&name) {
            errors.push(format!("exports {name}"));
        }
    }
    let has = |name: &str, ok: &dyn Fn(&str, &str, &str, bool) -> bool| have.iter().any(|&(n, b, t, s, d)| n == name && ok(b, t, s, d));
    if !has("__data_start", &|b, _, _, d| b == "GLOBAL" && d) {
        errors.push("no global __data_start in .data".into());
    }
    if !has("data_start", &|b, _, _, d| b == "WEAK" && d) {
        errors.push("no weak data_start in .data".into());
    }
    if !has("_IO_stdin_used", &|b, t, s, _| b == "GLOBAL" && t == "OBJECT" && s == "4") {
        errors.push("no global 4-byte object _IO_stdin_used".into());
    }
    errors
}

/// LAYOUT-WINDOW-BINS-5: the static-link anchor ends the window bins with an empty section named
/// [`crate::bins::GROUP_END`] aligned to [`crate::bins::BIN`] (`entry.S`), or the program's text after the
/// group starts wherever the last bin ends.
fn check_group_end(obj: &Path) -> Result<(), String> {
    let out = Command::new("readelf").arg("-SW").arg(obj).output().map_err(|e| format!("readelf: {e}"))?;
    group_end_align(&String::from_utf8_lossy(&out.stdout))
        .filter(|&a| a == crate::bins::BIN)
        .map(|_| ())
        .ok_or_else(|| format!("{}: no {} section aligned to {:#x} (csys/src/machine/entry.S)", obj.display(), crate::bins::GROUP_END, crate::bins::BIN))
}

/// The alignment of the [`crate::bins::GROUP_END`] section in `readelf -SW` output (its last column).
fn group_end_align(readelf: &str) -> Option<u64> {
    readelf
        .lines()
        .find(|l| l.split_whitespace().any(|f| f == crate::bins::GROUP_END))
        .and_then(|l| l.split_whitespace().last()?.parse().ok())
}

/// XTASK-STALE-PRODUCTS: the top-level directories of `target/niji` that other commands write and a product build
/// leaves alone: `bench/` (`cargo xtask bench`), `native/` (the link helpers of `cargo xtask native-examples`) and
/// `rust/`, `rust-test/` (`cargo xtask rust-dylib`).
pub(crate) const OTHER_COMMANDS: &[&str] = &["bench", "native", "rust", "rust-test"];

/// XTASK-STALE-PRODUCTS: a product build owns `target/niji` except [`OTHER_COMMANDS`]. It starts by removing every
/// other entry there (files, links and directories, the dot files included), so the set it ends with is exactly what
/// this build made or imported: a product an earlier build of another tree left (a program no step of this tree
/// makes) cannot be read as built by the manifest lint, the products manifest, an import or a test. No step skips a
/// product it finds already there (each writes its products afresh on every build), so this rebuilds nothing.
/// Returns the names removed, sorted; [`print_dropped`] names those the build did not make again.
pub(crate) fn clear_products(release: &Path) -> Result<Vec<String>, String> {
    let mut removed = Vec::new();
    for e in fs::read_dir(release).map_err(|e| format!("{}: {e}", release.display()))? {
        let e = e.map_err(|e| format!("{}: {e}", release.display()))?;
        let name = e.file_name().to_string_lossy().into_owned();
        if OTHER_COMMANDS.contains(&name.as_str()) {
            continue;
        }
        let path = e.path();
        let is_dir = e.file_type().map_err(|er| format!("{}: {er}", path.display()))?.is_dir();
        let r = if is_dir { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        r.map_err(|er| format!("so: cannot remove the earlier product {}: {er}", path.display()))?;
        removed.push(name);
    }
    removed.sort();
    Ok(removed)
}

/// The names [`clear_products`] removed that the finished build did not make again: products of an earlier tree.
pub(crate) fn dropped_products(release: &Path, cleared: &[String]) -> Vec<String> {
    cleared.iter().filter(|n| release.join(n).symlink_metadata().is_err() && !n.starts_with('.')).cloned().collect()
}

/// The first step of a product build on `release` (`target/niji`): the set is unfinished (no profile marker, no
/// layout marker, no manifest) until the build's last steps write them again, and it holds no product of an earlier
/// build ([`clear_products`], whose names it returns).
fn begin_products(release: &Path) -> Result<Vec<String>, String> {
    fs::create_dir_all(release).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(release.join(".profile"));
    // LAYOUT-TRACE-AT-BUILD: a set built now names its lists only if this run traced (or skipped) the layout.
    let _ = fs::remove_file(release.join(crate::hotlists::MARKER));
    // CI-PRODUCTS-ONCE: the set is unfinished until its manifest is written again, at the end.
    crate::import::remove_manifest(release);
    // XTASK-STALE-PRODUCTS: the set this build ends with is only what it makes (or imports).
    clear_products(release)
}

fn print_dropped(release: &Path, cleared: &[String]) {
    let dropped = dropped_products(release, cleared);
    if !dropped.is_empty() {
        println!("so: removed {} earlier product(s) no step of this tree makes: {}", dropped.len(), dropped.join(", "));
    }
}

pub fn run_so_as(root: &Path, profile: Profile) -> Result<(), String> {
    run_so_only(root, profile, None)
}

/// The product build of `profile`: every product, or (SO-MUTANT-PRODUCTS) with `only`, the groups of that set, the
/// other products left as the finished full set in `target/niji` holds them ([`partial_refused`] says when that
/// cannot be: then every product is built). A partial set is never imported or cached: its manifest's profile line
/// names the set (`<profile> <layout> partial <set>`), and [`BASELINE_LIST`] lists the products it left.
pub fn run_so_only(root: &Path, profile: Profile, only: Option<&Products>) -> Result<(), String> {
    let product = root.join("target/product");
    let release = root.join("target/niji");
    // One product build per tree at a time; the lock is held to the end of this function.
    let _lock = lock_product_dir(&product)?;
    // PLANTS-BUILD-2: a `step: so/<phase> <seconds>s` line per phase (the `so/cargo-*` and `so/early-cargo-*` lines are
    // parts of the phases that hold them, or beside them), so a phase that grows shows in every plants and gate log.
    let (mut phases, run_started) = (Phases(std::time::Instant::now()), std::time::Instant::now());
    // LAYOUT-TRACE-DEFAULT: every product build traces its own layout unless the switch says otherwise.
    let layout = Layout::from_env()?;
    // CI-PRODUCTS-ONCE: what this build is made from, compared by an import and written into the manifest.
    let tag = build_tag(root);
    let mut built_from = crate::import::header(root, tag.clone(), &format!("{} {}", profile.name(), layout.name()));
    // SO-MUTANT-PRODUCTS: a partial build keeps the finished set's other products, so it clears nothing.
    let only = only.and_then(|set| match partial_refused(&release, &built_from, layout, set) {
        None => Some(set),
        Some(why) => {
            println!("so: --products {set}: every product is built: {why}");
            None
        }
    });
    let want = |g: Group| only.is_none_or(|set| set.has(g));
    let (cleared, before) = match only {
        None => (begin_products(&release)?, None),
        Some(set) => {
            let _ = fs::remove_file(release.join(".profile"));
            crate::import::remove_manifest(&release);
            let _ = fs::remove_file(release.join(BASELINE_LIST));
            built_from.profile = format!("{} partial {set}", built_from.profile);
            println!("so: --products {set}: a partial build; the other products stay as the full build left them (listed in {BASELINE_LIST})");
            (Vec::new(), Some(identities(&release)?))
        }
    };
    println!("so: profile {}", profile.name());
    if only.is_none() && crate::import::try_import(&release, &built_from)? {
        print_dropped(&release, &cleared);
        println!("{}", phase_line("total", run_started.elapsed()));
        return Ok(());
    }
    // The headers programs compile against (plan/headers.md 2.4, staging): no build input, so first. Before the
    // product cache's key, which takes them (they copy the host's kernel UAPI headers) by content.
    crate::headers::stage(root, &release)?;
    phases.mark("headers-gen");
    // XTASK-SO-PRODUCT-CACHE: a set whose every input is that of an earlier full build is restored, not rebuilt.
    let env = |k: &str| std::env::var(k).ok();
    let sets = match crate::so_cache::Ctx::of_process(root, &env, format!("{} {}", profile.name(), layout.name())) {
        // SO-MUTANT-PRODUCTS: a partial set is neither restored nor stored.
        _ if only.is_some() => None,
        Ok(ctx) => crate::so_cache::Sets::open(root, &ctx, &release),
        Err(e) => {
            println!("so: product cache not usable ({e}): every product built");
            None
        }
    };
    if let Some(s) = &sets {
        if s.restore(&release, &product)? {
            crate::import::write_manifest(&release, &built_from)?;
            phases.mark("cache-restore");
            print_dropped(&release, &cleared);
            println!("{}", phase_line("total", run_started.elapsed()));
            return Ok(());
        }
        // A partial restore leaves copies behind: the build starts from the staged headers again.
        clear_products(&release)?;
        crate::headers::stage(root, &release)?;
        // PRODUCT-CACHE-KEY-INPUTS: the key takes the product inputs only, so this build's opens of tree files are
        // watched; a set or trace is stored only when every one lies in the key.
        crate::so_cache::watch_reads(root);
    }
    phases.mark("cache-key");
    let early = EarlyBuilds::start(root, &product, profile, want(Group::Ld), want(Group::Tools));
    let data = EarlyData::start(root, &release);
    if layout == Layout::Traced {
        println!("so: trace-at-build (the default; {}=ungrouped opts out): the start-up layout comes from a trace of this build", crate::hotlists::TRACE_ENV);
    }

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    // SO-MUTANT-PRODUCTS: the libc chain (steps 1 to 4), its summary lines printed after the placeholders as before.
    let relink: std::cell::RefCell<Option<LibcRelink>> = std::cell::RefCell::new(None);
    let mut libc_chain = || -> Result<Vec<String>, String> {
        // 1. The archive, with its definitions made overridable (D-X.14).
        let (archive, weak, copies) = build_archive_locked(root, &product, &release.join("libc.a"), None, profile, layout)?;
        phases.mark("libc-archive");

        // 2. The compat versions (LG-1, `compat.rs`): their stubs are assembled here and linked into
        //    libc.so.6 only, never archived (R15-2); every stub's target must be defined by libc.a.
        let compat_obj = product.join("compat_aliases.o");
        run(Command::new(&cc).arg("-c").arg(root.join(crate::compat::FILE)).arg("-o").arg(&compat_obj))?;
        let compat = crate::compat::entries(root)?;
        let mut have = defined(&archive)?;
        let missing: Vec<String> = compat.iter().filter(|e| !have.contains(&e.target)).map(|e| format!("{}@{} -> {}", e.name, e.version, e.target)).collect();
        if !missing.is_empty() {
            return Err(format!("libc.a does not define the target of {} compat versions: {}", missing.len(), missing.join(", ")));
        }
        have.extend(defined(&compat_obj)?);
        // LIBC-DATA-STARTUP-PAGES (D-X.224): the compat object's relocated `.data` objects (the old ctype table
        // pointers) join the written start-up cluster too; this object is linked into libc.so.6 only. Exported
        // `.data` objects join it as well: the loader reads each one a program copy-relocates at its start.
        let scopes = libc_scopes(root)?;
        crate::coldbss::move_relocated_data_object(&compat_obj, &exported_names(&scopes))?;
        // BUILD-TAG-NARROW: `__niji_build_tag@NIJI_PRIVATE` (D-27.22), in the start-up read-only group (LAYOUT-DYN-PHASE).
        let tag_obj = tag_object(&cc, &product, "libc-so-tag", crate::startup_ro::SECTION, &tag)?;
        have.extend(defined(&tag_obj)?);
        // The opted-in registrations (D-27.29): `name@NIJI_OWNER_1` shims, libc.so.6 only. Their
        // targets are the library's own `niji_owner_*` entries (local).
        let owner_obj = product.join("owner.o");
        run(Command::new(&cc).arg("-c").arg(root.join(OWNER_SHIMS)).arg("-o").arg(&owner_obj))?;

        // 3. The version script.
        let (script, count) = version_script(root, &have)?;
        let map = product.join("libc.map");
        fs::write(&map, script).map_err(|e| e.to_string())?;

        // 3. The shared object, linked from the archive as rustc built it (not the weakened copy:
        //    D-X.14 concerns static links only) with only our version script (rustc's own cdylib
        //    script would make every export unversioned). Unreferenced code is dropped.
        //    glibc's WEAK exports (versions.tsv `scope`) are weak definitions in the input, so the
        //    exported binding matches (checked below).
        let so_final = release.join("libc.so.6");
        let so = tmp_name(&so_final);
        let so_input = product.join("libc-so-input.a");
        prepare_libc_so_input(&archive, &product, "", &so_input, &scopes)?;
        // Both links of the library (libc.so.6 and the opt-in's libc-owner.so) define the forwarding
        // aliases (SL-SONAMES) the version script names.
        let defsyms = forward_defsyms(root, &have)?;
        // LAYOUT-DYN-PHASE (D-X.133): the start-up read-only group's anchor (entry.S with -DNIJI_LIBC_SO), the
        // first input of both links, so the group starts on its alignment (as the start object does in a program).
        let rodata1_align = crate::startup_ro::cluster_aligns(&archive)?.into_iter().find(|(d, _)| *d == "NIJI_RODATA1_ALIGN").map_or(crate::startup_ro::ALIGN, |(_, a)| a);
        let anchor = product.join("libc-so-anchor.o");
        run(Command::new(&cc).arg("-c").arg("-DNIJI_LIBC_SO").arg(format!("-DNIJI_RODATA1_ALIGN={rodata1_align}")).arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&anchor))?;
        // D-22.21: the unwinder entries' form that returns 0 (the C layer leaves the file out of the product).
        let unwinder = product.join("libc-so-unwinder.o");
        run(Command::new(&cc).arg("-c").arg(root.join(UNWINDER_SRC)).arg("-o").arg(&unwinder))?;
        // LAYOUT-RO-STABLE (D-X.143): the group leads the read-only segment in both links.
        let ro_first = product.join("libc-rodata1-first.ld");
        fs::write(&ro_first, RODATA1_FIRST).map_err(|e| format!("{}: {e}", ro_first.display()))?;
        // DYN-START-RING: one executable segment whatever the size of the tables before the text.
        let plt_after = product.join("libc-plt-after-text.ld");
        fs::write(&plt_after, PLT_AFTER_TEXT).map_err(|e| format!("{}: {e}", plt_after.display()))?;
        // LIBC-SELF-BIND (D-27.76): the library's own function references bind at link time, but for the malloc family.
        let dyn_list = product.join("libc-preemptible.list");
        fs::write(&dyn_list, libc_dynamic_list()).map_err(|e| format!("{}: {e}", dyn_list.display()))?;
        let link_libc = |owner: &Path, out: &Path, extra: &[&str]| -> Result<Vec<std::ffi::OsString>, String> {
            let mut c = Command::new(&cc);
            c
                .args(["-shared", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro", "-Wl,--hash-style=gnu"]).arg(crate::cetnote::LINK_FLAG)
                // LD-RELR-LOOP (ruling #7402): the relative relocations as DT_RELR words, applied an entry
                // at a time by the loader's RELR pass, instead of 24-byte RELA entries.
                .arg("-Wl,-z,pack-relative-relocs")
                .arg(format!("-Wl,--dynamic-list={}", dyn_list.display()))
                .arg("-Wl,--dynamic-list-data")
                .arg(format!("-Wl,-T,{}", ro_first.display()))
                .arg(format!("-Wl,-T,{}", plt_after.display()))
                .args(extra)
                .arg(format!("-Wl,--version-script={}", map.display()))
                .arg("-Wl,-soname,libc.so.6")
                .args(&defsyms)
                .arg(&anchor)
                .arg(&tag_obj)
                .arg("-Wl,--whole-archive")
                .arg(&so_input)
                .arg("-Wl,--no-whole-archive")
                .arg(&compat_obj)
                .arg(&unwinder)
                .arg(owner)
                .arg("-lgcc")
                .arg("-o")
                .arg(out);
            let args = c.get_args().map(std::ffi::OsStr::to_os_string).collect();
            run(&mut c)?;
            Ok(args)
        };
        let args = link_libc(&owner_obj, &so, &[])?;
        let checks = LibcSoChecks { rodata1_align, compat, have };
        let native = check_libc_so(root, &so, &checks)?;
        // LAYOUT-DYN-TRACE: the link again after the interpreter's trace, from libc.so.6's own layout ([`relayout_libc_so`]).
        *relink.borrow_mut() = Some(LibcRelink { cc: cc.clone(), args, input: so_input.clone(), out: so.clone(), scopes, checks });
        // The 64-byte entry alignment (D-4.33) is contract FN-ALIGN-EXPORTS, checked with the others at the end.
        publish(&so, &so_final)?;
        // The opt-in's link-time interface (D-27.29): the same link with the three entries at the
        // DEFAULT version of NIJI_OWNER_1, so a module linked against it binds them there, and
        // every other name as libc.so.6 exports it (one soname: the link editor loads one object
        // per soname, so a partial stub next to libc.so.6 would hide the library). Link time
        // only: the module's DT_NEEDED libc.so.6 is the library above at run time.
        let owner_link_obj = product.join("owner-link.o");
        run(Command::new(&cc).arg("-c").arg("-DNIJI_OWNER_LINK_STUB").arg(root.join(OWNER_SHIMS)).arg("-o").arg(&owner_link_obj))?;
        let owner_dir = release.join("niji-owner");
        fs::create_dir_all(&owner_dir).map_err(|e| format!("{}: {e}", owner_dir.display()))?;
        let stub = owner_dir.join("libc-owner.so");
        let staged = tmp_name(&stub);
        link_libc(&owner_link_obj, &staged, &["-Wl,--strip-all"])?;
        publish(&staged, &stub)?;
        phases.mark("libc-link");

        // 4. The start object.
        build_crt1(root, &cc, &release)?;
        // The static-PIE start object (D-27.10): the same file, calling the relocating start.
        let rcrt1 = tmp_name(&release.join("niji-rcrt1.o"));
        run(Command::new(&cc).arg("-c").arg("-DNIJI_STATIC_PIE").arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&rcrt1))?;
        start_object_pc_relative(&rcrt1)?;
        check_start_file(&rcrt1)?;
        publish(&rcrt1, &release.join("niji-rcrt1.o"))?;
        // The profiling start object for `-pg` programs (GCRT1-START): the same `_start`, plus
        // `__gmon_start__` in `.preinit_array` (monstartup over the text, atexit(_mcleanup)).
        let gcrt1 = tmp_name(&release.join("niji-gcrt1.o"));
        run(Command::new(&cc).arg("-c").arg(root.join("csys/start/gcrt1.S")).arg("-o").arg(&gcrt1))?;
        check_start_file(&gcrt1)?;
        publish(&gcrt1, &release.join("niji-gcrt1.o"))?;
        // SL-CRT: the `-pg -static-pie` start object, the same file over the static-PIE `_start`
        // (checked like `niji-rcrt1.o`), and the objects every driver link adds: crti.o and crtn.o
        // (the `.init`/`.fini` prologue and epilogue) and Mcrt1.o (no content: no driver names it).
        let grcrt1 = tmp_name(&release.join("niji-grcrt1.o"));
        run(Command::new(&cc).arg("-c").arg("-DNIJI_STATIC_PIE").arg(root.join("csys/start/gcrt1.S")).arg("-o").arg(&grcrt1))?;
        start_object_pc_relative(&grcrt1)?;
        check_start_file(&grcrt1)?;
        publish(&grcrt1, &release.join("niji-grcrt1.o"))?;
        for name in START_FILES {
            let out = tmp_name(&release.join(format!("niji-{name}.o")));
            run(Command::new(&cc).arg("-c").arg(root.join(format!("csys/start/{name}.S"))).arg("-o").arg(&out))?;
            publish(&out, &release.join(format!("niji-{name}.o")))?;
        }
        // The link-time archive and the installed `libc.so` script (D-27.28).
        build_nonshared(root, &cc, &release)?;
        phases.mark("crt");
        let redirected: Vec<String> = copies.redirected.iter().map(|(n, c)| format!("{n} {c}")).collect();
        let kept: usize = copies.kept.values().sum();
        Ok(vec![
            format!("so: internal copies (D-X.15): {} references to the internal entries (redirected now: {}; made relaxable: {}), {kept} other uses of memcpy/memmove/memset kept", copies.internal, redirected.join(", "), copies.relaxable_internal),
            format!("so: GOT calls, jumps and loads made relaxable (D-X.15, PJ-19): {}, {} other GOT uses left as they are", copies.relaxable, copies.unrecognised),
            format!("so: target/niji/libc.a ({} functions overridable with internal calls bound to the library, {} names weak in place), libc.so.6 ({count} versioned symbols, {native} of them native), niji-crt1.o, niji-rcrt1.o, niji-gcrt1.o, niji-grcrt1.o, niji-crti.o, niji-crtn.o, niji-Mcrt1.o, libresolv placeholder", weak.0, weak.1),
        ])
    };
    let libc_lines = if want(Group::Libc) { libc_chain()? } else { Vec::new() };

    // 5. The placeholder libraries (D-27.9, design plan/ph14/design.md §16; spec §22 notes: since
    //    2.34 libpthread is in libc.so.6): libpthread.so.0, libdl.so.2, librt.so.1, libutil.so.1,
    //    libanl.so.1 and libc_malloc_debug.so.0, generated from versions.tsv, linked against
    //    libc.so.6 and each checked against the table; empty static archives for `-l<x>`.
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let cdebug = release_debug_cflags(root, profile);
    if want(Group::Libs) {
        let resolv_own = libresolv_object(root, &ar, profile, &release.join("libc.so.6"))?;
        println!("so: libresolv.so.2's own code: {} names in {}", resolv_own.1.len(), resolv_own.0.display());
        println!("so: {}", crate::placeholders::build(root, &release, &product.join("placeholders"), &cc, &ar, Some(&resolv_own), &cdebug)?);
    }

    //    libresolv (D-16.6, SL-SONAMES): the symbols spec Appendix C places in `libresolv.so.2`
    //    (`inet_net_pton`, `res_*`, `ns_*`, ...) are in `libc.a` like every other symbol, so the
    //    empty `libresolv.a` lets `-lresolv` resolve statically. libresolv.so.2's own code
    //    (LIBRESOLV-OWN-CODE, [`libresolv_object`]) is a separate build of those names; `libc.so.6`
    //    exports only `placeholders::STILL_FORWARDED` as `NIJI_PRIVATE` aliases, which
    //    `libresolv.so.2` (step 5) forwards to.

    for l in &libc_lines {
        println!("{l}");
    }
    phases.mark("placeholders");
    if want(Group::Libm) {
        run_libm(root, &cc, &ar, profile)?;
        phases.mark("libm");
        // libmvec.so.1 (SYS-LIBMVEC): the vector function ABI exports of versions.tsv, each lane libm's
        // scalar function, so it is linked after libm.so.6; libmvec.a and the libmvec.so link.
        println!("so: {}", crate::libmvec::build(root, &release, &product.join("libmvec"), &cc, &ar, &cdebug)?);
        phases.mark("libmvec");
    }
    drop(early);
    phases.mark("early-builds-wait");
    if want(Group::Ld) {
        run_ld(root, &cc, profile, layout)?;
        phases.mark("ld");
        if layout == Layout::Traced && let Some(r) = relink.borrow().as_ref() {
            relayout_libc_so(root, profile, r)?;
            phases.mark("libc-dyn-layout");
        }
    }
    if want(Group::Tools) {
        run_ldconfig(root, &cc, profile)?;
        phases.mark("ldconfig");
        run_localedef(root, &cc, profile)?;
        phases.mark("localedef");
        run_getconf(root, &cc, &release, &cdebug)?;
        run_getent(root, &cc, &cdebug)?;
        run_iconv(root, &cc, &cdebug)?;
        run_ldd(root, &cc, &release, &cdebug)?;
        phases.mark("utilities");
    }
    // The data products, written beside the builds since the start ([`EarlyData`]); their lines print here, in order.
    for line in data.wait()? {
        println!("{line}");
    }
    check_placement(root, &release)?;
    phases.mark("charmaps-placement");
    // STATIC-ARCHIVE-NODEBUG: after the last link over libc.a (the utilities); a partial build that left it keeps it.
    if want(Group::Libc) {
        strip_archive_debug(&release.join("libc.a"))?;
        phases.mark("strip");
    }
    // R14-12: no shared product defines or exports a GLIBC_PRIVATE version.
    crate::placeholders::check_no_private(&release)?;
    check_products_tag(&release, &tag)?;
    crate::safe_statics::check_products(root, &release)?;
    // SYS-ABI-DT-RELR: every symbol-less node of the reference that libniji honours is defined.
    let empty = crate::empty_versions::check(root, &release)?;
    println!("so: {empty} symbol-less version nodes defined ({})", crate::empty_versions::TABLE);
    // After the last product: every layout contract of layout/contracts.tsv (D-X.48) on the products, among them
    // the 64-byte entries (D-4.33), the classed pages' XREF bias (D-X.34), the hot kernels' jumps off 32-byte
    // boundaries (D-4.67) and no build path in any product (PRODUCT-PATH-REMAP).
    // STARTUP-TEXT-WINDOWS (D-X.49) reads its budget for this profile.
    // LAYOUT-TRACE-AT-BUILD: the products name the lists they were grouped from (before the check, whose verdict
    // cache hashes the products directory and so the lists' hashes in the marker).
    let lists = trace_lists_dir(&product, profile);
    if let Some(set) = only {
        // SO-MUTANT-PRODUCTS: an ungrouped set's contracts fail anyway (the warning below); a partial set keeps the
        // full set's layout marker.
        println!("so: --products {set}: the layout contracts are not checked (an ungrouped partial set)");
    } else {
        let tmp = tmp_name(&release.join(crate::hotlists::MARKER));
        fs::write(&tmp, crate::hotlists::marker_text(&release, &lists)).map_err(|e| e.to_string())?;
        publish(&tmp, &release.join(crate::hotlists::MARKER))?;
        match crate::layout::check_products(root, &release, Some(profile.name())) {
            // The explicit opt-out (ruling #5190): an ungrouped product is correct but misses the start-up contracts.
            Err(e) if layout == Layout::Ungrouped => println!("so: WARNING: {}=ungrouped: an UNGROUPED product (no start-up layout; more start-up faults); its layout contracts fail:
{e}", crate::hotlists::TRACE_ENV),
            r => r?,
        }
        phases.mark("layout");
    }
    // D-X.164: every shipped object (each ELF file, each archive member of a product named by a `file` row of
    // tools/deb/manifest.tsv) has the SHSTK property.
    let cet = crate::cetnote::check_release(root, &release)?;
    println!("so: {cet} shipped ELF files and archives carry the SHSTK property (D-X.164, {})", crate::cetnote::SHIPPED_MANIFEST);
    // STATIC-ARCHIVE-NODEBUG: the shipped libc.a, whoever wrote it, has no debug sections.
    check_archive_nodebug(&release.join("libc.a"))?;
    // SO-MUTANT-PRODUCTS: the products this partial build left, before the marker and the manifest (which lists it).
    if let (Some(set), Some(before)) = (only, &before) {
        let left = left_from_baseline(&release, before)?;
        let list = tmp_name(&release.join(BASELINE_LIST));
        let text: String = left.iter().map(|p| format!("{p}\n")).collect();
        fs::write(&list, format!("# SO-MUTANT-PRODUCTS: built --products {set}; these products are the full build's\n{text}")).map_err(|e| e.to_string())?;
        publish(&list, &release.join(BASELINE_LIST))?;
        println!("so: --products {set}: {} product(s) left as the full build made them ({BASELINE_LIST})", left.len());
    }
    // The marker last, so a set that was not finished has none.
    let marker = tmp_name(&release.join(".profile"));
    fs::write(&marker, format!("{}
", profile.name())).map_err(|e| e.to_string())?;
    publish(&marker, &release.join(".profile"))?;
    // CI-PRODUCTS-ONCE: the manifest after the marker, so only a finished set has one.
    crate::import::write_manifest(&release, &built_from)?;
    phases.mark("manifest");
    if let Some(s) = &sets {
        if crate::so_cache::reads_in_key(root, "product cache")? {
            s.store(&release, &product, profile.name());
        }
        phases.mark("cache-store");
    }
    print_dropped(&release, &cleared);
    println!("{}", phase_line("total", run_started.elapsed()));
    Ok(())
}

/// The interpreter product (phase 14 DL-5, R14-2, D-27.13): `crates/ld-so` as a static archive,
/// linked with the `ld` variant of `machine/entry.S` into `target/niji/<Arch::INTERP>`, a shared
/// object whose entry point is `niji_machine_ld_entry` and whose every symbol is local but
/// [`LD_EXPORTS`] (R14-12, D-27.20), then checked: [`check_interp`] (L14-1) and [`check_interp_prerelocation`] (design §1).
/// The interpreter's Rust code runs before its image is relocated (design §0a item 9): with the
/// `pie` model every symbol is local to the image, so calls and data references are PC-relative,
/// never through a GOT slot that still holds a link-time address (rustc's default no-PLT calls
/// load the callee from the GOT; the first, `niji_link_image_header`, crashed ld.so). Every
/// symbol is local in the linked object (version script), so the model's assumption holds.
///
/// LAYOUT-LDSO-WINDOW: one codegen unit per crate in every profile, as `release` already has. With the
/// `fast` profile's 16, a change anywhere in the interpreter's crates re-partitioned them: each unit
/// keeps private copies of the constants it uses (`anon.*`, in `.data.rel.ro` when they hold
/// pointers) and the static data comes out in unit order, so a 46 KiB cold function moved unrelated
/// `.bss` arrays (20 KiB each) between the start-up statics and grew RELRO across a page: +3 start-up
/// faults that came from the partition, not from the change (Skylake-SP host, Linux 6.8).
const LD_RUSTFLAGS: &str = "-Crelocation-model=pie\x1f-Ccodegen-units=1";

/// SYS-DBG-PACKAGE-2: line tables for libniji's own crates in the shipped (`release`) products, which
/// libc6-dbg carries and a debugger reads. The product workspace (crates/Cargo.toml) has its own
/// profiles, so the root Cargo.toml's `debug` never reached these builds. A flag, not the profile's
/// `debug` key: cargo hashes profile settings into `-C metadata`, which changes every Rust symbol
/// hash and with it the bytes of the loaded image; the flag changes the debug sections only
/// (measured: every allocated section of every product and archive member identical, the build-id
/// note aside). The `fast` tool profile stays without DWARF.
const RELEASE_DEBUG_RUSTFLAGS: &str = "-Cdebuginfo=line-tables-only";

/// SYS-DBG-DWARF: the C counterpart of [`RELEASE_DEBUG_RUSTFLAGS`], for the C compiles of the shipped
/// products (the placeholder libraries, libmvec.so.1, the utilities): line tables and function
/// entries without variable locations (`-g1`, what `line-tables-only` gives the crates) in the
/// `release` profile, nothing in `fast`. Debug information leaves the generated code as it is
/// (measured per product: `.text` identical with and without it). `-fdebug-prefix-map` spells the
/// workspace root `/niji` in the debug sections, as `--remap-path-prefix` does for the crates
/// (PRODUCT-PATH-REMAP); `-ffile-prefix-map` is not used because it also rewrites `__FILE__`, a
/// loaded string. Every spelling of the root is mapped ([`debug_prefix_flags`]), the logical one in `$PWD` too.
pub(crate) fn release_debug_cflags(root: &Path, profile: Profile) -> Vec<String> {
    if profile != Profile::Release {
        return Vec::new();
    }
    let pwd = std::env::var_os("PWD").map(std::path::PathBuf::from);
    let mut flags = vec!["-g1".to_string()];
    flags.extend(debug_prefix_flags(root, pwd.as_deref()));
    flags
}

/// BUILD-REPRODUCIBLE-PATHS: `-fdebug-prefix-map=<spelling>=/niji` for every spelling of `root`
/// ([`crate::align::root_spellings`]; `pwd` is the build's `$PWD`, which the compiler records as the compile
/// directory), so the debug sections are the same whatever directory, or symlink to it, the tree is built in.
pub(crate) fn debug_prefix_flags(root: &Path, pwd: Option<&Path>) -> Vec<String> {
    crate::align::root_spellings(root, pwd).iter().map(|r| format!("-fdebug-prefix-map={r}={}", crate::align::REMAP_ROOT)).collect()
}

/// SYS-DBG-DWARF: `objcopy --strip-unneeded` also removes the debug sections; the one-object
/// builds of libm.so.6 and libresolv.so.2's own code keep them (the crates' line tables, which
/// libc6-dbg carries), while unneeded symbols are still removed.
const KEEP_DEBUG_SECTIONS: &str = "--keep-section=.debug_*";

/// What libc.so.6's post-link checks need besides the object and the tree ([`check_libc_so`]).
struct LibcSoChecks {
    rodata1_align: u64,
    compat: Vec<crate::compat::Entry>,
    have: BTreeSet<String>,
}

/// Every check of a linked libc.so.6, and the `.symtab` names it gains ([`name_versioned_defaults`]): one sequence
/// for both links of the library ([`relayout_libc_so`]), so a check added for one holds the other. Returns the
/// number of native exports.
fn check_libc_so(root: &Path, so: &Path, c: &LibcSoChecks) -> Result<usize, String> {
    check_debug_reader_rodata(so)?;
    check_valgrind_string_names(so)?;
    check_rodata1_anchor(so, c.rodata1_align)?;
    check_read_only_segment(so)?;
    check_executable_segment(so)?;
    check_relocated_data(so)?;
    check_no_link_edge(so)?;
    check_no_static_unwinder(so)?;
    let symbolic = check_self_binding(so)?;
    println!("so: {symbolic} symbolic relocations in libc.so.6; of its own functions only the malloc family is looked up (D-27.76)");
    let native = check_native_exports(root, so)?;
    let compat_count = check_compat_exports(root, so, "libc.so.6", &c.compat)?;
    let objects = crate::compat_objects::check(root, so)?;
    println!("so: {objects} data objects exported, each at its versions.tsv size (LG-6)");
    println!("so: {compat_count} compat versions exported as name@VERSION ({})", crate::compat::FILE);
    let bound = check_binding(root, so)?;
    println!("so: binding of {bound} libc.so.6 exports checked against glibc's (spec/abi/versions.tsv scope)");
    let native_names: BTreeSet<String> = crate::native::symbols(root)?.into_iter().map(|(s, _)| s).collect();
    // The native names and the private start interface (NIJI_PRIVATE, D-27.22) are libniji's own
    // nodes: no versions.tsv rows.
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let forwards = crate::placeholders::forwarded_names(&table)?.into_iter().map(|(alias, _)| alias);
    let own_nodes: BTreeSet<String> = native_names.iter().cloned().chain(LIBC_PRIVATE.iter().map(|s| (*s).to_string())).chain(forwards).collect();
    let versioned = check_version_sets(root, so, "libc.so.6", &c.have, &own_nodes)?;
    println!("so: version set and default version of {versioned} libc.so.6 names checked against spec/abi/versions.tsv");
    let named = name_versioned_defaults(so)?;
    println!("so: {named} defaults with a compat version beside them also named name@@VERSION in .symtab (VALGRIND-LOADER-VIEW)");
    Ok(native)
}

/// LAYOUT-DYN-TRACE: what [`relayout_libc_so`] needs of libc.so.6's link: the compiler, the link's arguments, the
/// input it linked (`input`, replaced in a copy of the arguments), its output path, and what the shared input
/// preparation ([`prepare_libc_so_input`]) and checks ([`check_libc_so`]) take.
struct LibcRelink {
    cc: String,
    args: Vec<std::ffi::OsString>,
    input: std::path::PathBuf,
    out: std::path::PathBuf,
    scopes: BTreeMap<(String, String), String>,
    checks: LibcSoChecks,
}

/// The exported names of `scopes` ([`libc_scopes`]).
fn exported_names(scopes: &BTreeMap<(String, String), String>) -> BTreeSet<String> {
    scopes.keys().map(|(s, _)| s.clone()).collect()
}

/// libc.so.6's link input `input` from a laid-out `archive`, one sequence for both links ([`relayout_libc_so`]):
/// glibc's WEAK exports weak ([`weaken_names_in_archive`]), then every `.data` object a dynamic relocation writes or
/// the library exports moved to the written start-up cluster `.data1` (D-X.224; libc.a keeps its layout), with the
/// `so.` phase sections (getopt's state, D-X.226, D-X.243). `tag` keeps each link's work directories apart.
fn prepare_libc_so_input(archive: &Path, product: &Path, tag: &str, input: &Path, scopes: &BTreeMap<(String, String), String>) -> Result<(), String> {
    weaken_names_in_archive(archive, &product.join(format!("weaken-so{tag}")), input, &weak_names(scopes)?)?;
    crate::coldbss::move_relocated_data(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), input, &product.join(format!("reloc-data-work{tag}")), &exported_names(scopes))?;
    Ok(())
}

/// LAYOUT-DYN-TRACE: libc.so.6 laid out from its own list. libc's list comes from static probes only, so the dynamic
/// start (`start_under_niji_ld`, `__niji_libc_early_init`, ...) and what tools call that no static probe does sat
/// wherever object order put them. The interpreter's trace step (`tools/hottext/ldso_trace.sh`) also traces
/// libc.so.6's functions in a dynamic empty main and a tool probe (`libc.dyn.<mode>.names`; the functions run do not
/// depend on where they are placed, so the libc.so.6 linked from libc's list is traced). From them
/// [`crate::hottext::so_lists`] writes libc.so.6's list and signatures ([`crate::hottext::SO_LISTS`]); a copy of the
/// archive before grouping is laid out from them as libc's is ([`lay_out_archive`]), and libc.so.6 is linked again
/// from it with the same arguments, input preparation and checks ([`prepare_libc_so_input`], [`check_libc_so`]).
/// libc.a keeps libc's list (its layout and contracts do not change).
fn relayout_libc_so(root: &Path, profile: Profile, r: &LibcRelink) -> Result<(), String> {
    let product = root.join("target/product");
    let lists = trace_lists_dir(&product, profile);
    let read = |p: std::path::PathBuf| fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
    let mut runs = Vec::new();
    for m in crate::hottext::DYN_MODES {
        runs.push((m, read(lists.join(format!("libc.dyn.{m}.names")))?));
    }
    let runs: Vec<(&str, &str)> = runs.iter().map(|(m, t)| (*m, t.as_str())).collect();
    let (list, sigs, added) = crate::hottext::so_lists(&read(lists.join("hot-text.list"))?, &read(lists.join(crate::bins::SIGNATURES))?, &runs, profile.name())?;
    let dir = lists.join(crate::hottext::SO_LISTS);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let so_list = dir.join("hot-text.list");
    fs::write(&so_list, list).map_err(|e| format!("{}: {e}", so_list.display()))?;
    fs::write(dir.join(crate::bins::SIGNATURES), sigs).map_err(|e| format!("{}: {e}", dir.display()))?;
    let archive = product.join("libc-so-dyn.a");
    fs::copy(lists.join(crate::hottext::PRE_GROUP_ARCHIVE), &archive).map_err(|e| format!("copy {}: {e}", archive.display()))?;
    lay_out_archive(root, &archive, &product, &so_list, Layout::Traced)?;
    let input = product.join("libc-so-dyn-input.a");
    prepare_libc_so_input(&archive, &product, "-dyn", &input, &r.scopes)?;
    let so = tmp_name(&r.out);
    let args: Vec<std::ffi::OsString> = r.args.iter().map(|a| if *a == *r.input { input.clone().into_os_string() } else if *a == *r.out { so.clone().into_os_string() } else { a.clone() }).collect();
    run(Command::new(&r.cc).args(&args))?;
    check_libc_so(root, &so, &r.checks)?;
    let published = root.join("target/niji/libc.so.6");
    publish(&so, &published)?;
    let traced: Vec<&str> = runs.iter().flat_map(|(_, t)| t.lines()).collect();
    let (held, inside) = check_so_plan(&published, &dir.join(crate::bins::PLAN), &traced)?;
    println!("so: libc.so.6 laid out with its dynamic traces: {added} keys only they ran (tier dynamic), list and plan in {}", dir.display());
    println!("so: libc.so.6's hot group holds its own plan: {held} members in plan order, no other function inside; {inside} traced functions, all inside");
    Ok(())
}

/// LAYOUT-DYN-TRACE: the published libc.so.6 holds the plan it was laid out from ([`so_plan_errors`] over its
/// `.symtab`) and holds every function its dynamic traces ran (`traced`); returns the members and traced functions found.
fn check_so_plan(so: &Path, plan: &Path, traced: &[&str]) -> Result<(usize, usize), String> {
    let out = Command::new("readelf").args(["-sW"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -sW {} failed", so.display()));
    }
    let plan_text = fs::read_to_string(plan).map_err(|e| format!("{}: {e}", plan.display()))?;
    so_plan_errors(&String::from_utf8_lossy(&out.stdout), &plan_text, traced).map_err(|e| format!("{}: not laid out from {} (LAYOUT-DYN-TRACE): {e}", so.display(), plan.display()))
}

/// LAYOUT-DYN-TRACE: why a library's hot group does not hold its window-bin plan (`plan`, [`crate::bins::PLAN`]),
/// from `readelf -sW` output: each member's function (the plan's section `.text.sorted.h<n>.<name>` or a filler's
/// `.text.<name>`, found by name among the `.symtab` functions without a version) sits at or after the one before it
/// in plan order (an alias shares an address), and no other function lies inside the group, from its first member
/// to the end (address plus the plan's bytes) of its last, outside every member. A library linked from another
/// plan, or not relinked at all, has members out of order and other functions inside. Each traced name (`traced`,
/// the dynamic runs' `libc.dyn.<mode>.names`; a version suffix `@...` dropped) that names a function of the library
/// lies inside a member: an alias or an entry label shares its member's section, so the whole dynamic start the
/// traces saw is in the group (the layout's purpose). Returns the members found and the traced functions found.
pub(crate) fn so_plan_errors(readelf: &str, plan: &str, traced: &[&str]) -> Result<(usize, usize), String> {
    let symtab = readelf.split_once("Symbol table '.symtab'").map(|(_, t)| t).ok_or("no .symtab")?;
    let mut addr: BTreeMap<&str, u64> = BTreeMap::new();
    let mut funcs = Vec::new();
    for f in symtab.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()) {
        if let [num, value, _, "FUNC", _, _, ndx, name, ..] = f[..]
            && num.ends_with(':')
            && ndx != "UND"
            && !name.contains('@')
            && let Ok(a) = u64::from_str_radix(value, 16)
        {
            addr.entry(name).or_insert(a);
            funcs.push((a, name));
        }
    }
    let mut spans = Vec::new();
    // Members of one list key (`.text.sorted.h<n>.`: functions whose names differ only in a `.llvm.<hash>` suffix)
    // may lie in either order; each lies after every member of the keys before its own (`floor`).
    let mut floor: Option<(u64, &str)> = None;
    let mut cur: Option<(u64, &str)> = None;
    let mut cur_key: Option<&str> = None;
    for l in plan.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let (sec, bytes) = match l.split('\t').collect::<Vec<_>>()[..] {
            [_, sec, bytes, ..] => (sec, bytes.parse::<u64>().map_err(|e| format!("plan row {l:?}: {e}"))?),
            _ => return Err(format!("plan row {l:?}: not <bin> <section> <bytes> ...")),
        };
        let sorted = sec.strip_prefix(".text.sorted.h").and_then(|r| r.split_once('.'));
        let name = sorted.map(|(_, n)| n).or_else(|| sec.strip_prefix(".text.")).ok_or_else(|| format!("plan row {l:?}: not a text section"))?;
        let Some(&a) = addr.get(name) else { continue };
        let key = sorted.map(|(k, _)| k);
        if key.is_none() || key != cur_key {
            floor = floor.max(cur);
            (cur, cur_key) = (None, key);
        }
        if let Some((p, pn)) = floor
            && a < p
        {
            return Err(format!("{name} at {a:#x} is before {pn} at {p:#x}, which the plan puts first"));
        }
        cur = cur.max(Some((a, name)));
        spans.push((a, a.saturating_add(bytes)));
    }
    let lo = spans.first().ok_or("no member of the plan is a function of the library")?.0;
    let hi = spans.iter().map(|s| s.1).max().unwrap_or(lo);
    if let Some((a, n)) = funcs.iter().find(|(a, _)| (lo..hi).contains(a) && !spans.iter().any(|(x, y)| (*x..*y).contains(a))) {
        return Err(format!("{n} at {a:#x} lies inside the hot group {lo:#x}-{hi:#x} but is no member of its plan"));
    }
    let mut inside = std::collections::BTreeSet::new();
    for t in traced.iter().map(|t| t.split('@').next().unwrap_or(t).trim()).filter(|t| !t.is_empty()) {
        let Some(&a) = addr.get(t) else { continue };
        if !spans.iter().any(|(x, y)| (*x..*y).contains(&a)) {
            return Err(format!("{t} at {a:#x}, which a dynamic trace ran, lies outside every member of the hot group {lo:#x}-{hi:#x}"));
        }
        inside.insert(t);
    }
    Ok((spans.len(), inside.len()))
}

fn run_ld(root: &Path, cc: &str, profile: Profile, layout: Layout) -> Result<(), String> {
    use niji_ld::arch::Arch as _;
    let name = niji_ld::arch::Native::INTERP;
    let product = root.join("target/product");
    let release = root.join("target/niji");
    run_timed("cargo-ld", &mut LD_BUILD.command(root, &product, profile, None))?;
    check_tag_covers(root, &LD_BUILD, &product, profile)?;
    let ld = LdLink::prepare(root, cc, &product, &LD_BUILD.raw_archive(&product, profile), &build_tag(root))?;
    let (entry, archive) = (ld.entry.clone(), ld.archive.clone());
    let link = |entry: &Path, archive: &Path, out: &Path| ld.link(cc, entry, archive, out);
    let out = release.join(name);
    let staged = tmp_name(&out);
    // LAYOUT-LDSO-ORDER: the lists of an earlier build never survive into this one.
    let lists = trace_lists_dir(&product, profile);
    for f in [crate::hottext::LDSO_LIST, crate::hottext::LDSO_SIGNATURES] {
        let _ = fs::remove_file(lists.join(f));
    }
    // LAYOUT-DYN-TRACE: libc.so.6's dynamic traces and own lists come from this build's trace only.
    for m in crate::hottext::DYN_MODES {
        let _ = fs::remove_file(lists.join(format!("libc.dyn.{m}.names")));
    }
    let _ = fs::remove_dir_all(lists.join(crate::hottext::SO_LISTS));
    if layout == Layout::Traced {
        let (grouped_entry, grouped) = ldso_layout(root, cc, profile, &release, &entry, &archive, &link)?;
        link(&grouped_entry, &grouped, &staged)?;
    } else {
        link(&entry, &archive, &staged)?;
    }
    check_interp(&staged)?;
    check_interp_prerelocation(&staged)?;
    let span = check_interp_span(&staged)?;
    check_interp_ro_phase(&staged)?;
    check_interp_tool_names(&staged)?;
    check_debug_reader_rodata(&staged)?;
    publish(&staged, &out)?;
    println!("so: target/niji/{name} (the interpreter; L14-1 link check and pre-relocation check passed; mapped span {span:#x}, {LDSO_SPAN_BUCKET:#x} per bucket)");
    Ok(())
}

/// The interpreter's link inputs, made in `dir` from the archive cargo built (`raw`): the archive with its large
/// zero-filled tables moved after the small state words, the entry object, the version script and the span script.
struct LdLink {
    entry: std::path::PathBuf,
    archive: std::path::PathBuf,
    map: std::path::PathBuf,
    span: std::path::PathBuf,
    phase: std::path::PathBuf,
    names: std::path::PathBuf,
    /// The build tag the interpreter compares the C library's with ([`tag_object`]).
    tag: std::path::PathBuf,
}

impl LdLink {
    fn prepare(root: &Path, cc: &str, dir: &Path, raw: &Path, tag: &str) -> Result<LdLink, String> {
        use niji_ld::arch::Arch as _;
        check_ld_units(raw)?;
        // LAYOUT-LDSO-WINDOW: the large zero-filled tables after the small state words (a copy: cargo owns `raw`).
        let archive = dir.join("ld-coldbss.a");
        fs::copy(raw, &archive).map_err(|e| format!("copy {}: {e}", raw.display()))?;
        crate::coldbss::move_cold_bss_first(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), &archive, &dir.join("ld-coldbss-work"), LDSO_COLD_BSS, LDSO_LBSS_FIRST)?;
        let entry = dir.join("ld-entry.o");
        run(Command::new(cc).arg("-c").arg("-DNIJI_LD").arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&entry))?;
        let map = dir.join("ld.map");
        fs::write(&map, ld_version_script(root, niji_ld::arch::Native::INTERP)?).map_err(|e| e.to_string())?;
        let span = dir.join("ld-span.ld");
        fs::write(&span, ldso_span_script()).map_err(|e| e.to_string())?;
        let phase = dir.join("ld-phase.ld");
        fs::write(&phase, ldso_phase_script()).map_err(|e| e.to_string())?;
        let names = dir.join("ld-names.o");
        run(Command::new(cc).arg("-c").arg(root.join("csys/src/machine/ld_names.S")).arg("-o").arg(&names))?;
        let tag = tag_object(cc, dir, "ld-tag", ".rodata", tag)?;
        Ok(LdLink { entry, archive, map, span, phase, names, tag })
    }

    /// Link the interpreter `out` from `entry` (first) and `archive`.
    fn link(&self, cc: &str, entry: &Path, archive: &Path, out: &Path) -> Result<(), String> {
        use niji_ld::arch::Arch as _;
        run(Command::new(cc)
            .args(["-shared", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro", "-Wl,--hash-style=gnu", "-Wl,-z,pack-relative-relocs", "-Wl,-e,niji_machine_ld_entry", "-Wl,-Bsymbolic"])
            .arg(crate::cetnote::LINK_FLAG)
            .arg(format!("-Wl,-T,{}", self.span.display()))
            .arg(format!("-Wl,-T,{}", self.phase.display()))
            .arg(format!("-Wl,--version-script={}", self.map.display()))
            .arg(format!("-Wl,-soname,{}", niji_ld::arch::Native::INTERP))
            .args(LD_TOOL_ALIASES.iter().map(|(name, target)| format!("-Wl,--defsym={name}={target}")))
            .arg(entry)
            .arg(archive)
            // After the archive: its text comes last, so no function of the interpreter moves.
            .arg(&self.names)
            .arg(&self.tag)
            .arg("-lgcc")
            .arg("-o")
            .arg(out))
    }
}

/// LAYOUT-LDSO-WINDOW: the interpreter's mapped span (from its first `PT_LOAD` page to the end of its
/// last, `.bss` included) is rounded up to a whole number of these bytes. The kernel maps the
/// interpreter top-down, so the image's end, not its start, lands at a fixed place: without the
/// rounding, every change in the image's size moved its start (and with it the 64 KiB fault-around
/// window phase of the start-up text group, which starts the text) and every mapping placed below it
/// (vDSO, libc.so.6, the thread block: libc's thread registry hashes the thread pointer's address).
/// With it, growth inside one bucket moves none of them. Measured (Skylake-SP host, Linux 6.8): a
/// 46 KiB cold pad in ld.so changed the N=0 count by +2 unrounded, by +1 with a 64 KiB rounding (a
/// registry slot across a page boundary at the moved thread pointer) and by 0 with this bucket. The
/// rounding is `.bss` only: untouched, no file bytes, no page faults; it costs address space and,
/// as writable private memory, commit charge (under 512 KiB). Kept under 2 MiB so the tail never
/// spans an aligned huge page.
pub(crate) const LDSO_SPAN_BUCKET: u64 = 0x8_0000;

/// LAYOUT-LDSO-WINDOW: the interpreter's `.bss.*` sections from this size on go to `.lbss`, after
/// the small state words ([`crate::coldbss::move_cold_bss`]). With one codegen unit the order of
/// `.bss` is stable but split the words start-up writes into three groups around two 20 KiB tables
/// (`ld::THREAD_MODS`, `ld::readers::TABLE`): three zero-fill faults where two groups' worth of
/// words fit on two pages (Skylake-SP host, fast profile, N=0). 4 KiB, not libc's
/// [`crate::coldbss::MIN`]: below it are the start-up object list (2.5 KiB) and the fini hooks
/// (1.5 KiB), which lie on the pages start-up writes (libc's threshold was not measured here).
const LDSO_COLD_BSS: u64 = 4096;

/// DL-23-2: the interpreter's cold tables placed first in `.lbss`, on the page `.bss`'s last words
/// share, which every start writes: `ld::dlopen::NODES`, the first 16 entries of the thread-local
/// module table (written at the start for each object with a `PT_TLS` segment; the C library has
/// none) and then the link-map nodes (176 bytes each), whose first entries the start fills for the
/// debugger rendezvous (program, each start-time object, `ld.so`). After them, at their own pages:
/// the rest of the module table (`ld::THREAD_MODS`) and `ld::readers::TABLE`. Measured on the
/// Skylake-SP host (fast profile, ASLR off, exact fault counts): with `THREAD_MODS` first, the nodes
/// took a page of their own (+1 fault per dynamic start); with the whole of `THREAD_MODS` after the
/// nodes, a start with a `PT_TLS` object took one (+1); with the head inside `NODES`, neither.
const LDSO_LBSS_FIRST: &[&str] = &["2ld6dlopen5NODES"];

/// The linker script fragment that rounds the interpreter's span ([`LDSO_SPAN_BUCKET`]): an empty
/// `NOLOAD` section after `.lbss` (the last zero-filled section, [`LDSO_COLD_BSS`]), the default
/// script otherwise unchanged (`INSERT`). The image is linked at 0, so aligning the absolute end
/// aligns the span.
pub(crate) fn ldso_span_script() -> String {
    format!("/* @generated by `cargo xtask so` (LAYOUT-LDSO-WINDOW): the interpreter's mapped span rounded to {LDSO_SPAN_BUCKET:#x} bytes. */\nSECTIONS\n{{\n  .niji_ldso_span (NOLOAD) : {{ . = ALIGN({LDSO_SPAN_BUCKET:#x}); }}\n}}\nINSERT AFTER .lbss;\n")
}

/// The interpreter's mapped span: from its lowest `PT_LOAD` page to the page end of its highest,
/// which is what the kernel reserves for it.
pub(crate) fn interp_span(bytes: &[u8]) -> Result<u64, String> {
    let elf = niji_ld::elf::Elf::parse::<niji_ld::arch::Native>(bytes).map_err(|e| format!("{e:?}"))?;
    let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == niji_ld::elf::pt::LOAD).collect();
    let lo = loads.iter().map(|p| p.vaddr & !0xfff).min().ok_or("no PT_LOAD")?;
    let hi = loads.iter().map(|p| p.vaddr.saturating_add(p.memsz).next_multiple_of(0x1000)).max().ok_or("no PT_LOAD")?;
    Ok(hi.saturating_sub(lo))
}

/// LAYOUT-LDSO-WINDOW: the linked interpreter's span is a whole number of [`LDSO_SPAN_BUCKET`]s.
fn check_interp_span(path: &Path) -> Result<u64, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let span = interp_span(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if span == 0 || span % LDSO_SPAN_BUCKET != 0 {
        return Err(format!(
            "{}: the interpreter's mapped span {span:#x} is not a whole number of {LDSO_SPAN_BUCKET:#x}-byte buckets (ld-span.ld not applied?): ld.so growth would move its start-up pages",
            path.display()
        ));
    }
    Ok(span)
}

/// LAYOUT-DYN-PHASE (D-X.133): the interpreter's read-only data (its first section, `.rodata`, and with it
/// every segment after the text) starts at the same phase modulo this window size as its `.text`. The
/// kernel places the interpreter's base (its end at the mmap base, [`LDSO_SPAN_BUCKET`]) at a fixed phase,
/// one page below a 64 KiB boundary with ASLR off, so the text (image offset 0x1000) starts a fault-around
/// window; the read-only data followed the text's end, and the start-up reads in its first 12 KiB
/// straddled a window boundary for 2 of 16 text sizes (+1 fault, Skylake-SP host, fast profile). Cost:
/// up to 60 KiB of address space and file bytes between text and read-only data, never touched.
pub(crate) const LDSO_RO_PHASE: u64 = 0x1_0000;

/// The linker script fragment of [`LDSO_RO_PHASE`]: the location counter moved forward to the text's
/// phase before `.rodata`, the default script otherwise unchanged (`INSERT`).
pub(crate) fn ldso_phase_script() -> String {
    let m = LDSO_RO_PHASE - 1;
    format!("/* @generated by `cargo xtask so` (LAYOUT-DYN-PHASE): the interpreter's read-only data at its text's {LDSO_RO_PHASE:#x}-byte phase. */\nSECTIONS\n{{\n  . = ALIGN(. - (ADDR(.text) & {m:#x}), {LDSO_RO_PHASE:#x}) + (ADDR(.text) & {m:#x});\n}}\nINSERT BEFORE .rodata;\n")
}

/// The check of [`LDSO_RO_PHASE`] on the interpreter's bytes: the first read-only `PT_LOAD` after the
/// executable one starts at the executable one's phase.
pub(crate) fn interp_ro_phase_errors(bytes: &[u8]) -> Result<(), String> {
    const PF_X: u32 = 1;
    const PF_W: u32 = 2;
    let elf = niji_ld::elf::Elf::parse::<niji_ld::arch::Native>(bytes).map_err(|e| format!("{e:?}"))?;
    let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == niji_ld::elf::pt::LOAD).collect();
    let rx = loads.iter().find(|p| p.flags & PF_X != 0).ok_or("no executable PT_LOAD")?;
    let ro = loads.iter().find(|p| p.vaddr > rx.vaddr && p.flags & (PF_X | PF_W) == 0).ok_or("no read-only PT_LOAD after the text")?;
    if (ro.vaddr ^ rx.vaddr) & (LDSO_RO_PHASE - 1) != 0 {
        return Err(format!("read-only data at {:#x}, text at {:#x}: not the same {LDSO_RO_PHASE:#x}-byte phase (ld-phase.ld not applied?)", ro.vaddr, rx.vaddr));
    }
    Ok(())
}

fn check_interp_ro_phase(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    interp_ro_phase_errors(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The members of the interpreter's archive (`ar t` output) that rustc wrote for a codegen unit other
/// than the first of its crate: `ld_so-<hash>.<crate>.<hash>-cgu.<n>.rcgu.o` with `n` > 0. Only the
/// members rustc wrote for this build (the `ld_so-` prefix) count: the C objects and the prebuilt
/// `compiler_builtins` objects are not partitioned by it.
pub(crate) fn split_unit_members(members: &str) -> Vec<&str> {
    let unit = |m: &str| -> Option<u32> { m.rsplit_once("-cgu.")?.1.split('.').next()?.parse().ok() };
    members.lines().filter(|m| m.starts_with("ld_so-") && unit(m).is_some_and(|n| n > 0)).collect()
}

/// LAYOUT-LDSO-WINDOW: the interpreter's crates were built as one codegen unit each ([`LD_RUSTFLAGS`]).
fn check_ld_units(archive: &Path) -> Result<(), String> {
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let out = Command::new(&ar).arg("t").arg(archive).output().map_err(|e| format!("{ar} t {}: {e}", archive.display()))?;
    if !out.status.success() {
        return Err(format!("{ar} t {}: {}", archive.display(), out.status));
    }
    let names = String::from_utf8_lossy(&out.stdout);
    let split = split_unit_members(&names);
    if let Some(first) = split.first() {
        return Err(format!(
            "{}: {} members come from crates split into more than one codegen unit (first {first}): the interpreter's crates build as one unit each (LD_RUSTFLAGS), or a change anywhere in them re-partitions them and moves ld.so's start-up data pages",
            archive.display(),
            split.len()
        ));
    }
    Ok(())
}

/// LAYOUT-LDSO-ORDER: the interpreter's start-up layout, from a trace of this build, as libc's
/// ([`trace_layout`]). The interpreter linked ungrouped (`link`) runs two dynamic programs of this build
/// (`libc.so.6` and `niji-crt1.o` of `release`) under `tools/hottext/ldso_trace.sh`; their traces make
/// `ldso-text.list` and `ldso-text.signatures` ([`crate::hottext::ldso_lists`]) next to libc's lists, and
/// [`crate::hottext::group_ldso`] renames the listed functions of a copy of `archive`, with the entry object
/// `entry` as one of its members (the entry is the first function the trace runs), so the link puts them
/// first in `.text`, from the entry, in trace order, and everything else (`#[cold]` functions included)
/// after them. Returns the grouped entry object and archive to link.
fn ldso_layout(
    root: &Path,
    cc: &str,
    profile: Profile,
    release: &Path,
    entry: &Path,
    archive: &Path,
    link: &dyn Fn(&Path, &Path, &Path) -> Result<(), String>,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    use niji_ld::arch::Arch as _;
    let product = root.join("target/product");
    let lists = trace_lists_dir(&product, profile);
    let tdir = lists.join("ldso-trace");
    let _ = fs::remove_dir_all(&tdir);
    fs::create_dir_all(&tdir).map_err(|e| format!("{}: {e}", tdir.display()))?;
    link(entry, archive, &tdir.join(niji_ld::arch::Native::INTERP))?;
    ldso_trace(root, cc, release, &tdir, &lists, &ldso_prefix())?;
    let mut runs = Vec::new();
    for m in crate::hottext::LDSO_MODES {
        let p = lists.join(format!("ldso.{m}.names"));
        runs.push((m, fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?));
    }
    let runs: Vec<(&str, &str)> = runs.iter().map(|(m, t)| (*m, t.as_str())).collect();
    let (list, sigs) = crate::hottext::ldso_lists(&runs, profile.name());
    let list_path = lists.join(crate::hottext::LDSO_LIST);
    fs::write(&list_path, list).map_err(|e| format!("{}: {e}", list_path.display()))?;
    fs::write(lists.join(crate::hottext::LDSO_SIGNATURES), sigs).map_err(|e| e.to_string())?;
    // The entry object joins a copy of the archive as a member, so the one grouping pass renames its
    // sections too; then it comes out again, linked first as before.
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let work = product.join("ldso-group-work");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    const MEMBER: &str = "niji-ld-entry.o";
    fs::copy(entry, work.join(MEMBER)).map_err(|e| format!("copy {}: {e}", entry.display()))?;
    let grouped = lists.join("ld-grouped.a");
    fs::copy(archive, &grouped).map_err(|e| format!("copy {}: {e}", archive.display()))?;
    run(Command::new(&ar).current_dir(&work).arg("r").arg(&grouped).arg(MEMBER))?;
    let (hot, keys) = crate::hottext::group_ldso(&ar, &grouped, &list_path, &product.join("ldso-hot-work"))?;
    fs::remove_file(work.join(MEMBER)).map_err(|e| e.to_string())?;
    run(Command::new(&ar).current_dir(&work).arg("x").arg(&grouped).arg(MEMBER))?;
    run(Command::new(&ar).arg("d").arg(&grouped).arg(MEMBER))?;
    println!("so: {}: {hot} function sections grouped as start-up text ({keys} traced keys, {})", niji_ld::arch::Native::INTERP, list_path.display());
    Ok((work.join(MEMBER), grouped))
}

/// LDSO-TRACE-PREFIX: `cargo xtask ldso-trace --prefix <dir>`: the interpreter of the built products' profile,
/// compiled again with the installation prefix `<dir>` (the coexist package flavour's build, tools/deb/build.sh)
/// in a cargo target directory of its own (`target/product/ld-prefix`), linked ungrouped and traced as
/// `cargo xtask so` traces its own ([`ldso_trace`]). The trace must read no host file (a configuration file
/// below `<dir>` that the trace does not redirect fails it) and must run the same functions in the same order
/// as the products' own trace: the hot list is the same function of the tree in both flavours.
pub fn run_ldso_trace(root: &Path, args: &[String]) -> Result<(), String> {
    use niji_ld::arch::Arch as _;
    let prefix = match args {
        [f, p] if f == "--prefix" && p.starts_with('/') => p.as_str(),
        _ => return Err("usage: cargo xtask ldso-trace --prefix <absolute dir>".into()),
    };
    let profile = built_profile(root).ok_or("the products are missing or half-built: run `cargo xtask so` first")?;
    let tag = build_tag(root);
    products_of_this_tree(&root.join("target/niji/libc.so.6"), &tag)?;
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let product = root.join("target/product");
    let build = ProductBuild { subdir: "ld-prefix", ..LD_BUILD };
    run(build.command(root, &product, profile, None).env("NIJI_PREFIX", prefix))?;
    let work = build.target_dir(&product).join("work");
    let _ = fs::remove_dir_all(&work);
    let (tdir, lists) = (work.join("trace"), work.join("lists"));
    for d in [&tdir, &lists] {
        fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let ld = LdLink::prepare(root, &cc, &work, &build.raw_archive(&product, profile), &tag)?;
    ld.link(&cc, &ld.entry, &ld.archive, &tdir.join(niji_ld::arch::Native::INTERP))?;
    ldso_trace(root, &cc, &root.join("target/niji"), &tdir, &lists, prefix)?;
    let own = trace_lists_dir(&product, profile);
    for m in crate::hottext::LDSO_MODES {
        let f = format!("ldso.{m}.names");
        let want = fs::read_to_string(own.join(&f)).map_err(|e| format!("{}: {e} (products built without their trace? run `cargo xtask so`)", own.join(&f).display()))?;
        let got = fs::read_to_string(lists.join(&f)).map_err(|e| format!("{}: {e}", lists.join(&f).display()))?;
        if let Some(e) = trace_difference(m, prefix, &want, &got) {
            return Err(e);
        }
        println!("ldso-trace: prefix {prefix}: {m}: {} names, the same as the products' own trace", got.lines().count());
    }
    Ok(())
}

/// LDSO-TRACE-PREFIX: why the `m` trace `got` of the interpreter compiled with `prefix` is not the products' own
/// `want`, or `None` when both run the same functions in the same order. Names are compared without ThinLTO's
/// `.llvm.<n>` suffix: `<n>` is a hash of the contents of the module the promoted function came from, and the prefix
/// is compiled into niji_ld, so a niji_ld function that ThinLTO promotes carries another suffix in each flavour
/// (`Object::lookup_in`, D-27.91). The hot list drops that suffix too ([`crate::hottext::key`]); every other byte of
/// a name must match, and a difference is reported with the names as traced.
fn trace_difference(m: &str, prefix: &str, want: &str, got: &str) -> Option<String> {
    let (w, g): (Vec<String>, Vec<String>) = (want.lines().map(crate::hottext::strip_llvm).collect(), got.lines().map(crate::hottext::strip_llvm).collect());
    if g == w {
        return None;
    }
    let at = w.iter().zip(&g).position(|(a, b)| a != b).unwrap_or(w.len().min(g.len()));
    Some(format!(
        "the {m} trace of the interpreter with prefix {prefix} differs from the products' own ({} vs {} names; first difference at line {}: {:?} vs {:?})",
        g.len(),
        w.len(),
        at + 1,
        got.lines().nth(at),
        want.lines().nth(at)
    ))
}

/// ICONV-CJK-STARTUP-2: `Ok` when the C library at `libc` carries the build tag `tag` (`TAG_PREFIX` then the tag,
/// zero-terminated, as `niji_rt::start::private::tag` lays it out). An interpreter built now carries the tag of
/// the tree as it is now; products left by an earlier tree carry another, and that interpreter refuses their
/// `libc.so.6` (D-27.22) at its first symbol-version check. The prefixed trace then ended early, inside
/// `fail_with`, and read as a different hot list (77 vs 100 names, #7438) instead of as stale products.
fn products_of_this_tree(libc: &Path, tag: &str) -> Result<(), String> {
    let bytes = fs::read(libc).map_err(|e| format!("{}: {e} (run `cargo xtask so` first)", libc.display()))?;
    if carries_tag(&bytes, tag) {
        return Ok(());
    }
    Err(format!(
        "{}: not built from this tree (it carries no build tag {tag}; an interpreter built now would refuse it, D-27.22): run `cargo xtask so` first",
        libc.display()
    ))
}

/// ICONV-CJK-STARTUP-2: whether `bytes` hold the build tag `tag` as the products store it.
fn carries_tag(bytes: &[u8], tag: &str) -> bool {
    use niji_ld::start::private::{TAG_LEN, TAG_PREFIX};
    let mut want = TAG_PREFIX.to_vec();
    want.extend_from_slice(tag.as_bytes());
    want.truncate(TAG_LEN);
    if want.len() < TAG_LEN {
        want.push(0);
    }
    bytes.windows(want.len()).any(|w| w == want.as_slice())
}

/// BUILD-TAG-NARROW: the build tag `tag` ([`build_tag`], laid out by `niji_rt::start::private::tag`) as the object
/// `dir/<stem>.o`, defining `__niji_build_tag` ([`TAG_LEN`](niji_ld::start::private::TAG_LEN) bytes) in `section`.
/// `cargo xtask so` links it into `libc.so.6` (exported at `NIJI_PRIVATE` by the version script, in the start-up
/// read-only group [`crate::startup_ro::SECTION`]), `ld.so` (local: the tag the loader compares the C library's
/// with, D-27.22) and the freestanding programs. No crate is compiled with the tag: as a compile input
/// (`option_env!` in two library crates) it rebuilt every crate under them on any product source change.
pub(crate) fn tag_object(cc: &str, dir: &Path, stem: &str, section: &str, tag: &str) -> Result<std::path::PathBuf, String> {
    let name = String::from_utf8_lossy(niji_ld::start::private::BUILD_TAG);
    let bytes: Vec<String> = niji_ld::start::private::tag(tag).iter().map(u8::to_string).collect();
    let src = format!(
        "\t.section {section},\"a\",@progbits\n\t.globl {name}\n\t.type {name},@object\n\t.size {name},{}\n{name}:\n\t.byte {}\n\t.section .note.GNU-stack,\"\",@progbits\n",
        bytes.len(),
        bytes.join(",")
    );
    let (s, o) = (dir.join(format!("{stem}.s")), dir.join(format!("{stem}.o")));
    fs::write(&s, src).map_err(|e| format!("{}: {e}", s.display()))?;
    run(Command::new(cc).arg("-c").arg(&s).arg("-o").arg(&o))?;
    Ok(o)
}

/// BUILD-TAG-NARROW: `Ok` when `libc.so.6` and the interpreter in `release` both carry the build tag `tag`, the one
/// the start-up check (D-27.22) compares: a build that linked another tag into either fails here, not at the start
/// of every program.
fn check_products_tag(release: &Path, tag: &str) -> Result<(), String> {
    use niji_ld::arch::Arch as _;
    for name in ["libc.so.6", niji_ld::arch::Native::INTERP] {
        let p = release.join(name);
        let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !carries_tag(&bytes, tag) {
            return Err(format!("so: {} does not carry this build's tag {tag} (D-27.22): the build linked another tag object", p.display()));
        }
    }
    Ok(())
}

/// GATE-VARIANT-BUILD-OVERLAP: the cargo build of [`build_native_ld`] alone, in its own target directory: the train
/// starts it beside the main nextest run, and the native pass's setup then finds it fresh.
pub fn native_ld_cargo(root: &Path, prefix: &str) -> Result<Command, String> {
    let profile = built_profile(root).ok_or("the products are missing or half-built: run `cargo xtask so` first")?;
    let mut c = ProductBuild { subdir: "ld-native", ..LD_BUILD }.command(root, &root.join("target/product"), profile, None);
    c.env("NIJI_PREFIX", prefix);
    Ok(c)
}

/// PASS2-NATIVE-RUNNER: the interpreter of the built products' profile compiled with the installation prefix
/// `prefix` (so it pins libraries to `<prefix>/lib` and searches nowhere else), linked ungrouped to `out`. Its
/// cargo target directory (`target/product/ld-native`) and work directory are its own: no other step or test
/// builds there (`run_ldso_trace` and the tests that call it use `ld-prefix`, finding #6821).
pub fn build_native_ld(root: &Path, prefix: &str, out: &Path) -> Result<(), String> {
    let profile = built_profile(root).ok_or("the products are missing or half-built: run `cargo xtask so` first")?;
    // ICONV-CJK-STARTUP-2 (#7456): an interpreter built now carries this tree's tag and refuses a C library left by
    // an earlier tree (D-27.22); say so here, before the build, rather than at the first program the runner starts.
    let tag = build_tag(root);
    products_of_this_tree(&root.join("target/niji/libc.so.6"), &tag)?;
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let product = root.join("target/product");
    let build = ProductBuild { subdir: "ld-native", ..LD_BUILD };
    run(&mut native_ld_cargo(root, prefix)?)?;
    let work = build.target_dir(&product).join("work");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let ld = LdLink::prepare(root, &cc, &work, &build.raw_archive(&product, profile), &tag)?;
    ld.link(&cc, &ld.entry, &ld.archive, out)
}

/// LDSO-TRACE-PREFIX: the installation prefix the interpreter of this build is compiled with: `NIJI_PREFIX` of
/// the environment the product build hands to cargo (`crates/ld/src/search.rs` reads it with `option_env!`), or
/// the loader's own default when it is unset.
fn ldso_prefix() -> String {
    std::env::var_os("NIJI_PREFIX").map_or_else(|| niji_ld::search::DEFAULT_PREFIX.to_string(), |p| p.to_string_lossy().into_owned())
}

/// LDSO-TRACE-PREFIX: the configuration files an interpreter compiled with `prefix` opens, as `prefixed` in
/// `crates/ld/src/search.rs` builds them (`<prefix>/<file>`, no doubled `/`), one per
/// [`niji_ld::search::CONFIG_FILES`].
pub(crate) fn ldso_config_paths(prefix: &str) -> Vec<String> {
    niji_ld::search::CONFIG_FILES.iter().map(|f| format!("{}/{}", prefix.trim_end_matches('/'), String::from_utf8_lossy(f))).collect()
}

/// LAYOUT-LDSO-ORDER: trace the interpreter in `tdir` (`ld-linux-x86-64.so.2`, linked ungrouped), compiled with
/// the installation prefix `prefix`, with `libc.so.6` and `niji-crt1.o` of `release`, under
/// `tools/hottext/ldso_trace.sh`; it writes `ldso.<mode>.names` ([`crate::hottext::LDSO_MODES`]) into `lists`.
/// Each of the interpreter's configuration files below `prefix` ([`ldso_config_paths`]) reads as absent
/// (LDSO-TRACE-PREFIX): the trace reads no host file in either package flavour.
fn ldso_trace(root: &Path, cc: &str, release: &Path, tdir: &Path, lists: &Path, prefix: &str) -> Result<(), String> {
    // LAYOUT-DYN-TRACE: libc_nonshared.a too (the tool probe calls atexit).
    for f in ["niji-crt1.o", "libc_nonshared.a"] {
        fs::copy(release.join(f), tdir.join(f)).map_err(|e| format!("copy {f}: {e}"))?;
    }
    // The programs name libc.so.6 by path (the interpreter takes no libc.so.6 from a run path, #4537).
    let by_path = tdir.join("by-path");
    fs::create_dir_all(&by_path).map_err(|e| format!("{}: {e}", by_path.display()))?;
    let libc = crate::native_examples::libc_by_path(&release.join("libc.so.6"), &by_path)?;
    fs::copy(&libc, tdir.join("libc.so.6")).map_err(|e| format!("copy {}: {e}", libc.display()))?;
    let log = lists.join("ldso-trace.log");
    let logf = fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let errf = logf.try_clone().map_err(|e| e.to_string())?;
    println!("so: trace-at-build: tracing the interpreter (prefix {prefix}; log {})", log.display());
    let before = tracked_files(root)?;
    let started = std::time::Instant::now();
    let st = Command::new("bash")
        .arg(root.join("tools/hottext/ldso_trace.sh"))
        .arg(root)
        .arg("--products")
        .arg(tdir)
        .args(ldso_config_paths(prefix).iter().flat_map(|c| ["--config", c.as_str()]))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("CC", cc)
        .env(crate::hotlists::ENV, lists)
        .current_dir(root)
        .stdout(logf)
        .stderr(errf)
        .status()
        .map_err(|e| format!("tools/hottext/ldso_trace.sh: {e}"))?;
    println!("{}", phase_line("trace-at-build-ldso", started.elapsed()));
    let changed = restore_tracked(root, &before)?;
    if !changed.is_empty() {
        return Err(format!("so: trace-at-build: tools/hottext/ldso_trace.sh changed {} in {} (restored)", changed.join(", "), crate::hotlists::TRACKED));
    }
    let text = fs::read_to_string(&log).unwrap_or_default();
    if !st.success() {
        let tail: Vec<&str> = text.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!("so: trace-at-build: tracing the interpreter failed ({st}); last lines of {}:\n{}", log.display(), tail.join("\n")));
    }
    for l in text.lines().filter(|l| l.starts_with("ldso-text:")) {
        println!("so: trace-at-build: {l}");
    }
    Ok(())
}

/// getconf's name table (UTIL-5) as C: each name of `spec/abi/getconf.tsv` with the kind and number of its constant
/// in `spec/abi/sysconf.tsv`, the table libniji's sysconf, confstr and pathconf answer from (D-24.6), in the file's
/// order (the `-a` order). A constant missing from sysconf.tsv, a repeated name or a bad `listed` cell is an error.
pub(crate) fn getconf_names(sysconf_tsv: &str, getconf_tsv: &str) -> Result<String, String> {
    let mut consts = std::collections::HashMap::new();
    for line in sysconf_tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let [kind, name, number, ..] = f[..] else { return Err(format!("sysconf.tsv: short row {line:?}")) };
        let kind = match kind {
            "sc" => "SC",
            "cs" => "CS",
            k if k.starts_with("pc:") => "PC",
            k => return Err(format!("sysconf.tsv: unknown kind {k:?}")),
        };
        let number: i32 = number.parse().map_err(|_| format!("sysconf.tsv: bad number in {line:?}"))?;
        consts.insert(name, (kind, number));
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = String::from("/* @generated by cargo xtask so from spec/abi/getconf.tsv and spec/abi/sysconf.tsv. Do not edit. */\nstatic const struct name names[] = {\n");
    for line in getconf_tsv.lines().skip(1) {
        let [name, constant, listed, print] = line.split('\t').collect::<Vec<_>>()[..] else { return Err(format!("getconf.tsv: not four cells: {line:?}")) };
        let Some((kind, number)) = consts.get(constant) else { return Err(format!("getconf.tsv: {name}: {constant} is not in sysconf.tsv")) };
        let listed = match listed {
            "yes" => 1,
            "no" => 0,
            l => return Err(format!("getconf.tsv: {name}: listed is {l:?}, not yes or no")),
        };
        let print = match print {
            "signed" => 0,
            "unsigned" => 1,
            p => return Err(format!("getconf.tsv: {name}: print is {p:?}, not signed or unsigned")),
        };
        if !seen.insert(name) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("getconf.tsv: {name:?} repeated or not a plain name"));
        }
        out.push_str(&format!("    {{\"{name}\", {kind}, {listed}, {print}, {number}}},\n"));
    }
    out.push_str("};\n");
    Ok(out)
}

/// The shipped getconf (UTIL-5, D-31 pending record UTIL-GETCONF-1): `csys/util/getconf.c` over the generated name
/// table, linked as a static PIE against this build's `libc.a` and `niji-rcrt1.o`, so its values are libniji's on
/// any host and in any root, with no loader involved.
fn run_getconf(root: &Path, cc: &str, release: &Path, cdebug: &[String]) -> Result<(), String> {
    let read = |p: &str| fs::read_to_string(root.join(p)).map_err(|e| format!("{p}: {e}"));
    let table = getconf_names(&read("spec/abi/sysconf.tsv")?, &read("spec/abi/getconf.tsv")?)?;
    let gen_dir = root.join("target/getconf-gen");
    fs::create_dir_all(&gen_dir).map_err(|e| format!("{}: {e}", gen_dir.display()))?;
    fs::write(gen_dir.join("getconf-names.h"), table).map_err(|e| format!("{}: {e}", gen_dir.display()))?;
    let out = release.join("getconf");
    let staged = tmp_name(&out);
    run(Command::new(cc)
        .args(["-std=c17", "-O2", "-fPIE", "-fno-builtin", "-static-pie", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro"]).arg(crate::cetnote::LINK_FLAG)
        .args(cdebug)
        .arg("-I")
        .arg(&gen_dir)
        .arg(release.join("niji-rcrt1.o"))
        .arg(root.join("csys/util/getconf.c"))
        .arg(release.join("libc.a"))
        .arg("-lgcc")
        .arg("-o")
        .arg(&staged))?;
    check_no_interp(&staged)?;
    publish(&staged, &out)?;
    println!("so: target/niji/getconf (static PIE over libc.a, name table from spec/abi/getconf.tsv)");
    Ok(())
}

/// The shipped ldconfig (UTIL-3, D-31.2):`crates/ldconfig-bin` as a static archive, linked with the `ldconfig`
/// variant of `machine/entry.S` into `target/niji/ldconfig`, a static PIE with no interpreter whose entry point is
/// `niji_machine_ldconfig_entry`. It relocates itself as the interpreter does, so it is built with the
/// interpreter's flags (and shares its target directory: one copy of the library crates) and must pass the same
/// link invariant (L14-1: nothing undefined, no `DT_NEEDED`, only RELATIVE/RELR relocations).
pub(crate) const LDCONFIG_BUILD: ProductBuild = ProductBuild { manifest: "crates/ldconfig-bin/Cargo.toml", archive: "libldconfig_bin.a", subdir: "ld-pie", extra: Some(LD_RUSTFLAGS) };

fn run_ldconfig(root: &Path, cc: &str, profile: Profile) -> Result<(), String> {
    run_freestanding(root, cc, profile, &LDCONFIG_BUILD, "ldconfig", "-DNIJI_LDCONFIG")
}

/// The shipped localedef (UTIL-12, spec §31.8): `crates/localedef-bin` linked as ldconfig is, with the `localedef`
/// variant of `machine/entry.S` (entry `niji_machine_localedef_entry`), into `target/niji/localedef`. It shares
/// ldconfig's target directory and flags (the library crates are built once for both).
pub(crate) const LOCALEDEF_BUILD: ProductBuild = ProductBuild { manifest: "crates/localedef-bin/Cargo.toml", archive: "liblocaledef_bin.a", subdir: "ld-pie", extra: Some(LD_RUSTFLAGS) };

fn run_localedef(root: &Path, cc: &str, profile: Profile) -> Result<(), String> {
    run_freestanding(root, cc, profile, &LOCALEDEF_BUILD, "localedef", "-DNIJI_LOCALEDEF")
}

/// A freestanding static program `target/niji/<name>` (D-31.2): the product crate `build` as a static archive,
/// linked with `machine/entry.S` assembled with `define` into a static PIE whose entry point is
/// `niji_machine_<name>_entry`, checked as the interpreter is (L14-1) and for no `PT_INTERP`.
fn run_freestanding(root: &Path, cc: &str, profile: Profile, build: &ProductBuild, name: &str, define: &str) -> Result<(), String> {
    let product = root.join("target/product");
    let release = root.join("target/niji");
    run_timed(&format!("cargo-{name}"), &mut build.command(root, &product, profile, None))?;
    check_tag_covers(root, build, &product, profile)?;
    let archive = build.raw_archive(&product, profile);
    let entry = product.join(format!("{name}-entry.o"));
    run(Command::new(cc).arg("-c").arg("-DNIJI_LD").arg(define).arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&entry))?;
    let tag = tag_object(cc, &product, &format!("{name}-tag"), ".rodata", &build_tag(root))?;
    let out = release.join(name);
    let staged = tmp_name(&out);
    run(Command::new(cc)
        .args(["-static-pie", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro", "-Wl,--hash-style=gnu", "-Wl,-z,pack-relative-relocs"]).arg(crate::cetnote::LINK_FLAG)
        .arg(format!("-Wl,-e,niji_machine_{name}_entry"))
        .arg(&entry)
        .arg(&archive)
        .arg(&tag)
        .arg("-lgcc")
        .arg("-o")
        .arg(&staged))?;
    check_interp(&staged)?;
    check_no_interp(&staged)?;
    publish(&staged, &out)?;
    println!("so: target/niji/{name} (static PIE, no interpreter; L14-1 link check passed)");
    Ok(())
}

/// getent (UTIL-6, plan/utilities.md §4): `csys/util/getent.c`, a thin front end over the public name service
/// functions, linked dynamically against libniji's `libc.so.6`.
/// * `target/niji/getent`: the shipped program (libc-bin's `/usr/bin/getent`), interpreter
///   `/lib64/ld-linux-x86-64.so.2`, no run path.
/// * `target/niji-test/getent`: the same object linked with this tree's loader as interpreter and against a
///   by-path copy of `libc.so.6` (`native_examples::libc_by_path`, as D-27.24's dynamic example), so the
///   transcripts (`cargo xtask transcript`) run it on libniji's library on a host whose system C library is
///   another one. Kept out of `target/niji`: it names build paths.
pub(crate) const GETENT_TEST: &str = "target/niji-test/getent";
/// iconv (UTIL-7, spec §31.6): `csys/util/iconv.c`, a thin front end over `iconv(3)`, built as getent is.
pub(crate) const ICONV_TEST: &str = "target/niji-test/iconv";

/// locale (UTIL-8, spec §31.7): `csys/util/locale.c`, a front end over `setlocale` and `nl_langinfo`, linked as
/// getent is: `target/niji/locale` (libc-bin's `/usr/bin/locale`) and the test link `target/niji-test/locale`.
pub(crate) const LOCALE_TEST: &str = "target/niji-test/locale";

/// zic and zdump (TZ-TOOLS, spec §31.9, §31.10): `csys/util/zic.c` (the source compiler and TZif writer) and
/// `csys/util/zdump.c` (a front end over `localtime_r`), linked as getent is: `target/niji/zic` (libc-bin's
/// `/usr/sbin/zic`), `target/niji/zdump` (`/usr/bin/zdump`) and the test links under `target/niji-test`.
pub(crate) const ZIC_TEST: &str = "target/niji-test/zic";
pub(crate) const ZDUMP_TEST: &str = "target/niji-test/zdump";
/// gencat (UTIL-14, spec §31.12): `csys/util/gencat.c` (the catalog source compiler and D.2.2 writer), linked as
/// getent is: `target/niji/gencat` (libc-dev-bin's `/usr/bin/gencat`) and the test link `target/niji-test/gencat`.
pub(crate) const GENCAT_TEST: &str = "target/niji-test/gencat";
/// tzselect and pldd (UTIL-TZSELECT-PLDD, spec §31.11, §31.13): `csys/util/tzselect.c` (the interactive zone
/// chooser over the installed zone tables) and `csys/util/pldd.c` (the loaded-object lister, D-31.35), linked as
/// getent is: `target/niji/tzselect` (libc-bin's `/usr/bin/tzselect`), `target/niji/pldd` (`/usr/bin/pldd`) and
/// the test links under `target/niji-test`.
pub(crate) const TZSELECT_TEST: &str = "target/niji-test/tzselect";
pub(crate) const PLDD_TEST: &str = "target/niji-test/pldd";

fn run_getent(root: &Path, cc: &str, cdebug: &[String]) -> Result<(), String> {
    run_dynamic_util(root, cc, "getent", GETENT_TEST, cdebug)?;
    run_dynamic_util(root, cc, "locale", LOCALE_TEST, cdebug)
}

fn run_iconv(root: &Path, cc: &str, cdebug: &[String]) -> Result<(), String> {
    run_dynamic_util(root, cc, "iconv", ICONV_TEST, cdebug)?;
    run_dynamic_util(root, cc, "zic", ZIC_TEST, cdebug)?;
    run_dynamic_util(root, cc, "zdump", ZDUMP_TEST, cdebug)?;
    run_dynamic_util(root, cc, "tzselect", TZSELECT_TEST, cdebug)?;
    run_dynamic_util(root, cc, "pldd", PLDD_TEST, cdebug)?;
    run_dynamic_util(root, cc, "gencat", GENCAT_TEST, cdebug)
}

/// A dynamic front end `csys/util/<name>.c`: `target/niji/<name>` (shipped) and `test` (this tree's loader).
fn run_dynamic_util(root: &Path, cc: &str, name: &str, test: &str, cdebug: &[String]) -> Result<(), String> {
    let product = root.join("target/product");
    let release = root.join("target/niji");
    let obj = product.join(format!("{name}.o"));
    run(Command::new(cc)
        .args(["-std=gnu17", "-O2", "-fPIE", "-Wall", "-Wextra", "-Werror", "-fno-asynchronous-unwind-tables", "-c"])
        .args(cdebug)
        .arg(root.join(format!("csys/util/{name}.c")))
        .arg("-o")
        .arg(&obj))?;
    let link = |out: &Path, interp: &Path, libc: &Path| -> Result<(), String> {
        let mut c = Command::new(cc);
        c.args(["-pie", "-nostdlib", "-Wl,-z,now", "-Wl,-z,relro", "-Wl,--hash-style=gnu", "-Wl,--as-needed"]).arg(crate::cetnote::LINK_FLAG)
            .arg(format!("-Wl,--dynamic-linker={}", interp.display()))
            .arg(release.join("niji-crt1.o"))
            .arg(release.join("niji-crti.o"))
            .arg(&obj)
            .arg(libc)
            .arg(release.join("libc_nonshared.a"))
            .arg("-lgcc")
            .arg(release.join("niji-crtn.o"));
        let staged = tmp_name(out);
        run(c.arg("-o").arg(&staged))?;
        publish(&staged, out)
    };
    link(&release.join(name), Path::new("/lib64/ld-linux-x86-64.so.2"), &release.join("libc.so.6"))?;
    let test_path = root.join(test);
    let dir = test_path.parent().unwrap_or(root);
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let by_path = crate::native_examples::libc_by_path(&release.join("libc.so.6"), dir)?;
    link(&test_path, &release.join("ld-linux-x86-64.so.2"), &by_path)?;
    println!("so: target/niji/{name} (dynamic, libc.so.6), {test} (this tree's loader and library)");
    Ok(())
}

/// ldd (UTIL-4, spec §31.3, D-31.7): `csys/util/ldd.c`, a static PIE over `libc.a` like getconf.
/// * `target/niji/ldd`: the shipped program (libc-bin's `/usr/bin/ldd`); it runs the loader at
///   `/lib64/ld-linux-x86-64.so.2` in trace mode.
/// * `target/niji-test/ldd`: the same source compiled to run this tree's loader (`LDD_RTLD`), for the
///   transcripts on a host whose system loader is another one. Kept out of `target/niji`: it names a build path.
pub(crate) const LDD_TEST: &str = "target/niji-test/ldd";

fn run_ldd(root: &Path, cc: &str, release: &Path, cdebug: &[String]) -> Result<(), String> {
    let link = |out: &Path, rtld: Option<&Path>| -> Result<(), String> {
        let mut c = Command::new(cc);
        c.args(["-std=gnu17", "-O2", "-fPIE", "-Wall", "-Wextra", "-Werror", "-fno-builtin", "-static-pie", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro"]);
        c.args(cdebug).arg(crate::cetnote::LINK_FLAG);
        if let Some(r) = rtld {
            c.arg(format!("-DLDD_RTLD=\"{}\"", r.display()));
        }
        let staged = tmp_name(out);
        run(c.arg(release.join("niji-rcrt1.o")).arg(root.join("csys/util/ldd.c")).arg(release.join("libc.a")).arg("-lgcc").arg("-o").arg(&staged))?;
        check_no_interp(&staged)?;
        publish(&staged, out)
    };
    link(&release.join("ldd"), None)?;
    let test = root.join(LDD_TEST);
    let dir = test.parent().unwrap_or(root);
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    link(&test, Some(&release.join("ld-linux-x86-64.so.2")))?;
    println!("so: target/niji/ldd (static PIE over libc.a), {LDD_TEST} (runs this tree's loader)");
    Ok(())
}

/// A program with no `PT_INTERP`: it runs with no loader and no C library on the system (D-31.2).
fn check_no_interp(path: &Path) -> Result<(), String> {
    const PT_INTERP: u32 = 3;
    let b = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let word = |at: usize, n: usize| -> u64 { b.get(at..at + n).map_or(0, |s| s.iter().rev().fold(0u64, |a, &x| (a << 8) | u64::from(x))) };
    let (phoff, phent, phnum) = (word(32, 8) as usize, word(54, 2) as usize, word(56, 2) as usize);
    if phnum == 0 {
        return Err(format!("{}: no program headers", path.display()));
    }
    if (0..phnum).any(|i| word(phoff + i * phent, 4) as u32 == PT_INTERP) {
        return Err(format!("{}: has PT_INTERP: the static ldconfig must run with no loader (D-31.2)", path.display()));
    }
    Ok(())
}

/// The symbols the interpreter exports (DL-12, D-27.20), each at the version `spec/abi/versions.tsv`
/// gives it for the interpreter's soname (a `GLIBC_PRIVATE` row at `NIJI_PRIVATE`, R14-12); every
/// other symbol stays local.
/// `__libc_stack_end` and the rseq objects live here, not in `libc.so.6` (R14-12, D-27.26).
/// `_r_debug` and `_dl_debug_state`: the debugger rendezvous (DL-23).
/// `_dl_get_tls_static_info`: the static TLS size and alignment, which sanitizer runtimes look up by
/// name (LDSO-TLS-STATIC-INFO).
const LD_EXPORTS: &[&str] = &["__tls_get_addr", "__libc_stack_end", "__rseq_offset", "__rseq_size", "__rseq_flags", "_r_debug", "_dl_debug_state", "_dl_get_tls_static_info"];

/// The interpreter's version script: one node per version of [`LD_EXPORTS`], everything else local.
fn ld_version_script(root: &Path, soname: &str) -> Result<String, String> {
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let mut nodes: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for sym in LD_EXPORTS {
        let version = table.lines().map(|l| l.split('\t').collect::<Vec<_>>()).find(|f| f.first() == Some(&soname) && f.get(1) == Some(sym)).and_then(|f| f.get(2).map(|v| (*v).to_string()));
        let version = version.ok_or_else(|| format!("versions.tsv: no row for {soname} {sym}"))?;
        // No GLIBC_PRIVATE node (R14-12): a private name is libniji's own interface, NIJI_PRIVATE
        // (`_dl_debug_state`, found by name by a debugger, DL-23 / D-27.62).
        let version = if version == "GLIBC_PRIVATE" { "NIJI_PRIVATE".to_string() } else { version };
        nodes.entry(version).or_default().push(sym);
    }
    let mut out = String::new();
    for (i, (version, syms)) in nodes.iter().enumerate() {
        let local = if i == 0 { "  local: *;\n" } else { "" };
        out.push_str(&format!("{version} {{\n  global: {};\n{local}}};\n", syms.join("; ")));
    }
    if out.is_empty() {
        out.push_str("{\n  local: *;\n};\n");
    }
    // The reference's nodes no symbol carries (crate::empty_versions): no symbol, the reference's
    // parent, and `local: *` so that ld does not flag the definition WEAK.
    for (ver, parent) in crate::empty_versions::nodes(root, soname)? {
        if !nodes.contains_key(&ver) {
            out.push_str(&format!("{ver} {{\n  local: *;\n}} {parent};\n"));
        }
    }
    Ok(out)
}

/// L14-1 over a linked interpreter: no undefined symbol, no `DT_NEEDED`, relocations only
/// `RelocKind::Relative` and RELR, no text relocations (`niji_ld::link`, design §1).
pub(crate) fn check_interp(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let r = niji_ld::link::check::<niji_ld::arch::Native>(&bytes).map_err(|e| format!("{}: {e:?}", path.display()))?;
    if r.holds() {
        return Ok(());
    }
    let first = r.first_undefined.map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
    Err(format!(
        "{}: the interpreter's link invariant (L14-1) does not hold: dynamic {}, {} undefined symbols (first {first:?}), {} DT_NEEDED, {} relocations other than RELATIVE/RELR (first {:?}), text relocations {}",
        path.display(), r.dynamic, r.undefined, r.needed, r.other, r.first_other, r.textrel
    ))
}

/// VALGRIND-LDSO-SYMBOLS (GitHub issue #13): the names tools look up in the interpreter's symbol table
/// (valgrind on amd64 refuses to start a program without `strcmp` and `strlen` there or in the debug
/// file libc6-dbg ships). Each is a local function symbol: `strlen` an alias of the interpreter's own
/// string length routine, `strcmp` of `niji_machine_ld_strcmp` in `csys/src/machine/ld_names.S`
/// ([`LD_TOOL_ALIASES`], `--defsym` in the link, sized after it). None is exported (the version
/// script keeps them local).
pub(crate) const LD_TOOL_NAMES: &[&str] = &["strcmp", "strlen"];

/// The names of [`LD_TOOL_NAMES`] the link defines as aliases: (name, the interpreter's function).
const LD_TOOL_ALIASES: &[(&str, &str)] = &[("strcmp", "niji_machine_ld_strcmp"), ("strlen", "niji_machine_strlen")];

/// [`LD_TOOL_NAMES`] over `readelf -sW` of a linked interpreter: each name is a `FUNC` `LOCAL` row of
/// `.symtab`, an alias sits at its target's address, and `.dynsym` has none of them (no new export).
pub(crate) fn tool_names_errors(readelf: &str) -> Result<(), String> {
    // (table, value, type, bind, name, size) of every symbol row.
    let mut table = "";
    let mut rows = Vec::new();
    for line in readelf.lines() {
        if let Some(rest) = line.strip_prefix("Symbol table '") {
            table = rest.split('\'').next().unwrap_or("");
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() == 8 && f[0].ends_with(':') {
            rows.push((table, f[1], f[3], f[4], f[7], f[2]));
        }
    }
    let mut errs = Vec::new();
    for name in LD_TOOL_NAMES {
        if rows.iter().any(|r| r.0 == ".dynsym" && r.4 == *name) {
            errs.push(format!("{name} is in .dynsym (it must stay local)"));
        }
        let Some(row) = rows.iter().find(|r| r.0 == ".symtab" && r.4 == *name) else {
            errs.push(format!("no {name} in .symtab"));
            continue;
        };
        if (row.2, row.3) != ("FUNC", "LOCAL") {
            errs.push(format!("{name} is {} {}, not FUNC LOCAL", row.2, row.3));
        }
        // Valgrind passes over a function symbol of size 0 (measured: a size-0 `strlen` alias, and it
        // still asked for strlen).
        if row.5 == "0" {
            errs.push(format!("{name} has size 0"));
        }
        if let Some((_, target)) = LD_TOOL_ALIASES.iter().find(|(n, _)| n == name) {
            match rows.iter().find(|r| r.0 == ".symtab" && r.4 == *target) {
                Some(t) if t.1 == row.1 => {}
                Some(t) => errs.push(format!("{name} at {}, not at {target}'s {}", row.1, t.1)),
                None => errs.push(format!("no {target} in .symtab (the target of {name})")),
            }
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
}

/// Give each alias of [`LD_TOOL_ALIASES`] in the ELF64 little-endian image `elf` its target's size in
/// `.symtab` (`--defsym` makes a size-0 symbol, which valgrind passes over). Only `st_size` changes:
/// `.symtab` is not loaded, so no loaded byte of the interpreter moves.
pub(crate) fn size_tool_aliases(elf: &mut [u8]) -> Result<(), String> {
    let syms = symtab_entries(elf)?;
    for (alias, target) in LD_TOOL_ALIASES {
        let t = syms.iter().find(|s| s.1 == target.as_bytes()).ok_or_else(|| format!("no {target} in .symtab"))?;
        let a = syms.iter().find(|s| s.1 == alias.as_bytes()).ok_or_else(|| format!("no {alias} in .symtab"))?;
        if a.2 != t.2 {
            return Err(format!("{alias} at {:#x}, not at {target}'s {:#x}", a.2, t.2));
        }
        elf[a.0 + 16..a.0 + 24].copy_from_slice(&t.3.to_le_bytes());
    }
    Ok(())
}

fn check_interp_tool_names(path: &Path) -> Result<(), String> {
    let mut bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    size_tool_aliases(&mut bytes).map_err(|e| format!("{}: sizing the tool aliases: {e}", path.display()))?;
    fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let out = Command::new("readelf").args(["-sW"]).arg(path).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -sW {} failed", path.display()));
    }
    tool_names_errors(&String::from_utf8_lossy(&out.stdout))
        .map_err(|e| format!("{}: the names valgrind looks up in the interpreter (VALGRIND-LDSO-SYMBOLS): {e}", path.display()))
}

/// VALGRIND-LOADER-VIEW (GitHub issue #13): the `.symtab` aliases `name@@VERSION` of `readelf --dyn-syms -W`
/// text: (alias, name, the default's value) for each defined function whose default version has a
/// non-default (compat) version beside it. The link names such a default plain in `.symtab` (the version
/// script versions it, not a `.symver`), while its compat stub is `name@VERSION` there; tools that match
/// `.symtab` names literally and wrap `name@*` (valgrind's helgrind wraps `pthread_create@*`) then wrap the
/// stub but never the default every current program calls. Functions only: tools redirect functions.
pub(crate) fn versioned_default_aliases(dynsyms: &str) -> Vec<(String, String, u64)> {
    let mut defaults = BTreeMap::new();
    let mut compat = BTreeSet::new();
    for line in dynsyms.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        // Num: Value Size Type Bind Vis Ndx Name@Version
        if f.len() < 8 || !f[0].ends_with(':') || f[6] == "UND" || f[6] == "ABS" || !matches!(f[3], "FUNC" | "IFUNC") {
            continue;
        }
        let Some((name, ver)) = f[7].split_once('@') else { continue };
        match ver.strip_prefix('@') {
            Some(v) => {
                if let Ok(value) = u64::from_str_radix(f[1], 16) {
                    defaults.insert(name.to_string(), (v.to_string(), value));
                }
            }
            None => {
                compat.insert(name.to_string());
            }
        }
    }
    defaults.into_iter().filter(|(n, _)| compat.contains(n)).map(|(n, (v, value))| (format!("{n}@@{v}"), n, value)).collect()
}

/// One `.symtab` entry of [`symtab_entries`]: (entry offset, name, value, size).
type SymtabEntry = (usize, Vec<u8>, u64, u64);

/// The `.symtab` of the ELF64 little-endian image `elf`: every symbol's [`SymtabEntry`].
fn symtab_entries(elf: &[u8]) -> Result<Vec<SymtabEntry>, String> {
    fn get(b: &[u8], at: usize, n: usize) -> Result<u64, String> {
        let s = b.get(at..at + n).ok_or_else(|| format!("ELF read at {at:#x} past the end"))?;
        Ok(s.iter().rev().fold(0u64, |v, x| (v << 8) | u64::from(*x)))
    }
    let us = |v: u64| usize::try_from(v).map_err(|e| e.to_string());
    if elf.get(..6) != Some(&[0x7f, b'E', b'L', b'F', 2, 1][..]) {
        return Err("not an ELF64 little-endian object".into());
    }
    let (shoff, shentsize, shnum) = (us(get(elf, 0x28, 8)?)?, us(get(elf, 0x3a, 2)?)?, us(get(elf, 0x3c, 2)?)?);
    let sec = |i: usize| shoff + i * shentsize;
    let symtab = (0..shnum).find(|&i| get(elf, sec(i) + 4, 4).is_ok_and(|t| t == 2)).ok_or("no .symtab")?;
    let (off, size) = (us(get(elf, sec(symtab) + 0x18, 8)?)?, us(get(elf, sec(symtab) + 0x20, 8)?)?);
    let strtab = us(get(elf, sec(symtab) + 0x28, 4)?)?;
    if strtab >= shnum {
        return Err(format!(".symtab links section {strtab}, past the {shnum} sections"));
    }
    let stroff = us(get(elf, sec(strtab) + 0x18, 8)?)?;
    let mut syms = Vec::new();
    for e in (off..off + size).step_by(24) {
        let name_at = stroff + us(get(elf, e, 4)?)?;
        let name = elf.get(name_at..).and_then(|s| s.split(|&c| c == 0).next()).ok_or("symbol name past the end")?.to_vec();
        syms.push((e, name, get(elf, e + 8, 8)?, get(elf, e + 16, 8)?));
    }
    Ok(syms)
}

/// Make each alias of `aliases` (from [`versioned_default_aliases`], already in `.symtab` under its name)
/// a copy of its function's `.symtab` entry, the name aside: binding, type, visibility, section, value and
/// size (valgrind passes over a size-0 function symbol, and takes two symbols as one function only at
/// one address with one size). The function's entry is the non-local one of that name at the default's
/// value. Only `.symtab` changes, which is not loaded.
pub(crate) fn copy_alias_entries(elf: &mut [u8], aliases: &[(String, String, u64)]) -> Result<(), String> {
    let syms = symtab_entries(elf)?;
    for (alias, name, value) in aliases {
        let mut at = syms.iter().filter(|s| s.1 == alias.as_bytes());
        let (Some(a), None) = (at.next(), at.next()) else {
            return Err(format!("{alias}: not once in .symtab"));
        };
        // st_info's binding is its high nibble; 0 is STB_LOCAL.
        let t = syms
            .iter()
            .find(|s| s.1 == name.as_bytes() && s.2 == *value && elf[s.0 + 4] >> 4 != 0)
            .ok_or_else(|| format!("no non-local {name} at {value:#x} in .symtab (the function of {alias})"))?;
        let (from, to) = (t.0, a.0);
        elf.copy_within(from + 4..from + 24, to + 4);
    }
    Ok(())
}

/// The bytes a loader reads of an ELF64 little-endian image: the file header, the program headers and
/// each segment's file range. `Ok` when `before` and `after` agree on all of them.
pub(crate) fn loaded_bytes_errors(before: &[u8], after: &[u8]) -> Result<(), String> {
    fn get(b: &[u8], at: usize, n: usize) -> Result<usize, String> {
        let s = b.get(at..at + n).ok_or_else(|| format!("ELF read at {at:#x} past the end"))?;
        usize::try_from(s.iter().rev().fold(0u64, |v, x| (v << 8) | u64::from(*x))).map_err(|e| e.to_string())
    }
    let ranges = |b: &[u8]| -> Result<Vec<(usize, usize)>, String> {
        let (phoff, phentsize, phnum) = (get(b, 0x20, 8)?, get(b, 0x36, 2)?, get(b, 0x38, 2)?);
        let mut r = vec![(0, 0x40), (phoff, phentsize * phnum)];
        for i in 0..phnum {
            let p = phoff + i * phentsize;
            r.push((get(b, p + 8, 8)?, get(b, p + 0x20, 8)?));
        }
        Ok(r)
    };
    // The section header fields (offset, entry size, count, names) may move: no loader reads them, though
    // a segment at file offset 0 (libc.so.6's first) covers them; they are compared as zero everywhere.
    let unloaded = |i: usize| (0x28..0x30).contains(&i) || (0x3a..0x40).contains(&i);
    let masked = |b: &[u8]| -> Vec<u8> { b.iter().enumerate().map(|(i, x)| if unloaded(i) { 0 } else { *x }).collect() };
    let (before, after) = (masked(before), masked(after));
    if before.get(..0x40) != after.get(..0x40) {
        return Err("the ELF header differs (outside the section header fields)".into());
    }
    let (rb, ra) = (ranges(&before)?, ranges(&after)?);
    if rb != ra {
        return Err("the program headers differ".into());
    }
    for (off, len) in rb.into_iter().skip(1) {
        if before.get(off..off + len) != after.get(off..off + len) {
            return Err(format!("the loaded bytes at file offset {off:#x} ({len} bytes) differ"));
        }
    }
    Ok(())
}

/// [`versioned_default_aliases`] in `.symtab` of the linked library `so`: added by `objcopy` (name only),
/// then each made a copy of its function's entry ([`copy_alias_entries`]). Checked: the loaded bytes and
/// `.dynsym` are unchanged, and each alias sits at its function's value with its size and type.
/// The number of aliases.
fn name_versioned_defaults(so: &Path) -> Result<usize, String> {
    let readelf = |args: &[&str], p: &Path| -> Result<String, String> {
        let out = Command::new("readelf").args(args).arg(p).output().map_err(|e| format!("readelf: {e}"))?;
        if !out.status.success() {
            return Err(format!("readelf {args:?} {} failed", p.display()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let dyn_before = readelf(&["--dyn-syms", "-W"], so)?;
    let aliases = versioned_default_aliases(&dyn_before);
    if aliases.is_empty() {
        return Err(format!("{}: no default version with a compat version beside it", so.display()));
    }
    let before = fs::read(so).map_err(|e| format!("{}: {e}", so.display()))?;
    let mut named = so.as_os_str().to_owned();
    named.push(".named");
    let named = PathBuf::from(named);
    let objcopy = std::env::var("OBJCOPY").unwrap_or_else(|_| "objcopy".into());
    let mut add = Command::new(&objcopy);
    for (alias, _, _) in &aliases {
        add.arg(format!("--add-symbol={alias}=0,global"));
    }
    run(add.arg(so).arg(&named))?;
    let mut after = fs::read(&named).map_err(|e| format!("{}: {e}", named.display()))?;
    copy_alias_entries(&mut after, &aliases).map_err(|e| format!("{}: {e}", so.display()))?;
    loaded_bytes_errors(&before, &after).map_err(|e| format!("{}: naming the versioned defaults: {e}", so.display()))?;
    fs::write(&named, &after).map_err(|e| format!("{}: {e}", named.display()))?;
    if readelf(&["--dyn-syms", "-W"], &named)? != dyn_before {
        return Err(format!("{}: naming the versioned defaults changed .dynsym", so.display()));
    }
    let rows = symbols_with_sizes(&readelf(&["-sW"], &named)?);
    for (alias, name, value) in &aliases {
        let of = |n: &str| rows.iter().find(|r| r.0 == ".symtab" && r.1 == n && u64::from_str_radix(&r.2, 16) == Ok(*value)).map(|r| (&r.3, &r.4));
        match (of(alias), of(name)) {
            (Some(a), Some(f)) if a == f && a.0 != "0" => {}
            (a, f) => return Err(format!("{}: {alias} is {a:?} in .symtab, {name} is {f:?} (size, type)", so.display())),
        }
    }
    fs::rename(&named, so).map_err(|e| format!("{}: {e}", so.display()))?;
    Ok(aliases.len())
}

/// `readelf -sW` rows: (table, name, value, size, type).
fn symbols_with_sizes(readelf: &str) -> Vec<(String, String, String, String, String)> {
    let mut table = String::new();
    let mut rows = Vec::new();
    for line in readelf.lines() {
        if let Some(rest) = line.strip_prefix("Symbol table '") {
            table = rest.split('\'').next().unwrap_or("").to_string();
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() == 8 && f[0].ends_with(':') {
            rows.push((table.clone(), f[7].to_string(), f[1].to_string(), f[2].to_string(), f[3].to_string()));
        }
    }
    rows
}

/// VALGRIND-STRING-REDIRECT (GitHub issue #13): the names memcheck 3.24 replaces in an object whose soname
/// is `libc.so*` on Linux (`shared/vg_replace_strmem.c` in valgrind's source). It binds a replacement to
/// the start address of each function symbol carrying one of these names, so every call that reaches that
/// address, through the PLT or from inside libc, runs the replacement.
const VALGRIND_LIBC_NAMES: &[&str] = &[
    "bcmp", "bcopy", "index", "memccpy", "memchr", "memcmp", "memcpy", "memmove", "mempcpy", "memrchr", "memset",
    "rawmemchr", "rindex", "stpcpy", "stpncpy", "strcasecmp", "strcasecmp_l", "strcasestr", "strcat", "strchr",
    "strchrnul", "strcmp", "strcpy", "strcspn", "strlcat", "strlcpy", "strlen", "strncasecmp", "strncasecmp_l",
    "strncat", "strncmp", "strncpy", "strnlen", "strpbrk", "strrchr", "strspn", "strstr", "wcpncpy", "wcschr",
    "wcscmp", "wcscpy", "wcslen", "wcsncmp", "wcsncpy", "wcsnlen", "wcsrchr", "wmemchr", "wmemcmp",
    "__memcpy_chk", "__memmove_chk", "__stpcpy_chk", "__strcpy_chk",
];

/// The kernels libc calls directly (not through the exported entry) that compute exactly one replaced
/// function, and the local name each carries in `.symtab` (`csys/src/machine/scan.S`, one of valgrind's
/// libc names that no libniji export uses): a call inside libc that skips the entry is replaced too.
const VALGRIND_KERNEL_NAMES: &[(&str, &str)] = &[
    ("niji_machine_strlen", "__GI_strlen"),
    ("niji_machine_strnlen", "__GI_strnlen"),
    ("niji_machine_memchr", "__GI_memchr"),
    ("niji_machine_rawmemchr", "__GI___rawmemchr"),
];

/// Valgrind's view of a function symbol table (`coregrind/m_debuginfo`: `readelf.c` drops a function
/// symbol of size 0; `storage.c`'s `canonicaliseSymtab` merges symbols with the same start and size into
/// one with all their names, and of two overlapping symbols keeps the start for the one that ends first,
/// moving the other past it): (start, size, names), sorted by start.
pub(crate) fn valgrind_symbols(mut syms: Vec<(u64, u64, Vec<String>)>) -> Vec<(u64, u64, Vec<String>)> {
    syms.retain(|s| s.1 > 0);
    loop {
        syms.sort_by_key(|s| s.0);
        let mut merged: Vec<(u64, u64, Vec<String>)> = Vec::with_capacity(syms.len());
        for s in syms {
            match merged.last_mut() {
                Some(m) if (m.0, m.1) == (s.0, s.1) => {
                    for n in s.2 {
                        if !m.2.contains(&n) {
                            m.2.push(n);
                        }
                    }
                }
                _ => merged.push(s),
            }
        }
        syms = merged;
        // One overlap per pass, then sort and merge again (valgrind repeats its passes until none is left).
        let Some(i) = (1..syms.len()).find(|&i| syms[i - 1].0 + syms[i - 1].1 > syms[i].0) else { return syms };
        let (a, b) = (syms[i - 1].clone(), syms[i].clone());
        let (a_end, b_end) = (a.0 + a.1, b.0 + b.1);
        if a.0 < b.0 {
            syms[i - 1].1 = b.0 - a.0;
        } else if a_end > b_end {
            // Same start, `a` longer: `b` keeps the start, `a` moves past `b`'s end.
            syms[i - 1] = b;
            syms[i] = (b_end, a_end - b_end, a.2);
        } else {
            // Same start, `b` longer (same start and end were merged above).
            syms[i] = (a_end, b_end - a_end, b.2);
        }
    }
}

/// The check of [`check_valgrind_string_names`] on `readelf -sW` of libc.so.6: every name of
/// [`VALGRIND_LIBC_NAMES`] that `.dynsym` exports as a function names, in valgrind's view of `.symtab`,
/// the symbol at each address it is exported at, and each kernel of [`VALGRIND_KERNEL_NAMES`] carries its
/// name. A name valgrind cannot see there leaves the function unreplaced: memcheck then reports the vector
/// reads past a string's end that the kernels make inside the string's last aligned block.
pub(crate) fn valgrind_string_names_errors(readelf: &str) -> Result<(), String> {
    let mut table = "";
    let mut symtab = Vec::new();
    let mut exported: Vec<(String, u64)> = Vec::new();
    for line in readelf.lines() {
        if let Some(rest) = line.strip_prefix("Symbol table '") {
            table = rest.split('\'').next().unwrap_or("");
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() != 8 || !f[0].ends_with(':') || !matches!(f[3], "FUNC" | "IFUNC") || f[6] == "UND" {
            continue;
        }
        let (Ok(value), Ok(size)) = (u64::from_str_radix(f[1], 16), f[2].parse::<u64>()) else { continue };
        let name = f[7].split('@').next().unwrap_or("");
        match table {
            ".symtab" => symtab.push((value, size, vec![name.to_string()])),
            ".dynsym" if VALGRIND_LIBC_NAMES.contains(&name) => exported.push((name.to_string(), value)),
            _ => {}
        }
    }
    let view = valgrind_symbols(symtab.clone());
    let names_at = |value: u64| view.iter().find(|s| s.0 == value).map(|s| s.2.clone()).unwrap_or_default();
    let mut errs = Vec::new();
    if exported.is_empty() {
        errs.push("no replaced name in .dynsym".to_string());
    }
    for (name, value) in &exported {
        if !names_at(*value).contains(name) {
            errs.push(format!("{name} (exported at {value:x}) is not a name valgrind sees there (it sees {:?})", names_at(*value)));
        }
    }
    for (kernel, name) in VALGRIND_KERNEL_NAMES {
        match symtab.iter().find(|s| s.2[0] == *kernel) {
            Some(k) if names_at(k.0).iter().any(|n| n == name) => {}
            Some(k) => errs.push(format!("{kernel} (at {:x}) does not carry {name} in valgrind's view (it sees {:?})", k.0, names_at(k.0))),
            None => errs.push(format!("no {kernel} in .symtab")),
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
}

/// VALGRIND-STRING-REDIRECT: [`valgrind_string_names_errors`] on the linked libc.so.6.
fn check_valgrind_string_names(so: &Path) -> Result<(), String> {
    let out = Command::new("readelf").args(["-sW"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -sW {} failed", so.display()));
    }
    valgrind_string_names_errors(&String::from_utf8_lossy(&out.stdout))
        .map_err(|e| format!("{}: the names memcheck replaces (VALGRIND-STRING-REDIRECT): {e}", so.display()))
}

/// The entry primitive of `ld.so` (`machine/entry.S` with `-DNIJI_LD`).
const LD_ENTRY: &str = "niji_machine_ld_entry";
/// The Rust start it calls; only its part up to the call of [`LD_RELOCATOR`] runs unrelocated.
const LD_START: &str = "niji_ld_start";
/// The relocation loop's function (`bootstrap::relocate_image`, a mangled Rust name).
const LD_RELOCATOR: &str = "relocate_image";

/// Design §1 over the linked `ld.so` (D-27.13): no instruction that runs before the relocation loop
/// has finished reads a word a dynamic relocation writes (a GOT slot, a pointer in `.data.rel.ro`):
/// it would still hold its link-time address. Static, over `objdump -d`: the code reached by direct
/// calls and jumps from [`LD_ENTRY`], with [`LD_START`] cut after its call of [`LD_RELOCATOR`].
fn check_interp_prerelocation(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut words = BTreeSet::new();
    niji_ld::link::relocated_words::<niji_ld::arch::Native>(&bytes, |w| {
        words.insert(w);
    })
    .map_err(|e| format!("{}: {e:?}", path.display()))?;
    let out = Command::new("objdump").args(["-d", "--no-show-raw-insn"]).arg(path).output().map_err(|e| format!("objdump: {e}"))?;
    if !out.status.success() {
        return Err(format!("objdump -d {} failed", path.display()));
    }
    prerelocation_errors(&String::from_utf8_lossy(&out.stdout), &words).map_err(|e| format!("{}: {e}", path.display()))
}

/// One function of an `objdump -d` listing: its name, start address and `(address, text)` lines.
struct Func<'a> {
    name: &'a str,
    start: u64,
    insns: Vec<(u64, &'a str)>,
}

/// The functions of an `objdump -d --no-show-raw-insn` listing, in address order.
fn listing(dis: &str) -> Vec<Func<'_>> {
    let mut funcs: Vec<Func<'_>> = Vec::new();
    for line in dis.lines() {
        // A function header starts in column 0 (`0000000000001000 <name>:`); instructions are indented.
        if !line.starts_with(char::is_whitespace) {
            if let Some((Ok(start), Some(name))) = line.split_once(" <").map(|(a, rest)| (u64::from_str_radix(a, 16), rest.strip_suffix(">:"))) {
                funcs.push(Func { name, start, insns: Vec::new() });
            }
            continue;
        }
        let Some((addr, text)) = line.trim_start().split_once(":\t") else { continue };
        if let (Ok(addr), Some(f)) = (u64::from_str_radix(addr, 16), funcs.last_mut()) {
            f.insns.push((addr, text.trim()));
        }
    }
    funcs.sort_by_key(|f| f.start);
    funcs
}

/// The check of [`check_interp_prerelocation`] on a listing and the set of relocated words.
// ARCH(x86_64): the operand syntax read here is objdump's AT&T x86-64 form: `call 1234 <f>`,
// `jcc 1234 <f+0x10>`, `op 0x10(%rip),%reg   # 1234 <sym>`, `call *%reg`; aarch64 needs its own reader.
pub fn prerelocation_errors(dis: &str, relocated: &BTreeSet<u64>) -> Result<(), String> {
    let funcs = listing(dis);
    let find = |name: &str| funcs.iter().position(|f| f.name == name).ok_or_else(|| format!("no function {name} in the listing"));
    let containing = |addr: u64| funcs.iter().rposition(|f| f.start <= addr).filter(|&i| funcs.get(i).is_some_and(|f| f.insns.last().is_some_and(|l| addr <= l.0)));
    let mut todo = vec![find(LD_ENTRY)?];
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    while let Some(i) = todo.pop() {
        let Some(f) = funcs.get(i).filter(|_| seen.insert(i)) else { continue };
        let mut insns = f.insns.as_slice();
        if f.name == LD_START {
            let cut = insns.iter().position(|(_, t)| t.starts_with("call") && t.contains(LD_RELOCATOR));
            let cut = cut.ok_or_else(|| format!("{LD_START} does not call {LD_RELOCATOR} (keep it out of line)"))?;
            insns = insns.get(..=cut).unwrap_or(insns);
        }
        for &(addr, text) in insns {
            let (code, comment) = text.split_once('#').unwrap_or((text, ""));
            // Prefixes objdump prints before the mnemonic (`addr32 call`: a call the linker relaxed).
            let mut words = code.split_whitespace().skip_while(|w| ["addr32", "notrack", "bnd", "data16", "cs", "ds"].contains(w));
            let op = words.next().unwrap_or("");
            let operands = words.next().unwrap_or("");
            let branch = op.starts_with("call") || op.starts_with('j');
            if operands.contains("(%rip)") && !op.starts_with("lea") && !op.starts_with("nop") {
                let target = comment.split_whitespace().next().and_then(|t| u64::from_str_radix(t, 16).ok());
                if target.is_none_or(|t| relocated.range(t.saturating_sub(7)..=t).next().is_some()) {
                    errors.push(format!("{} {addr:x}: `{text}` reads a relocated word before relocation", f.name));
                }
            } else if branch && operands.starts_with('*') {
                // A register-indirect `jmp` is a jump table inside the function (PC-relative
                // entries); a register-indirect call reaches code this check cannot name.
                if op.starts_with("call") {
                    errors.push(format!("{} {addr:x}: `{text}` calls an address the check cannot follow", f.name));
                }
            } else if branch {
                match u64::from_str_radix(operands, 16).ok().map(containing) {
                    Some(Some(j)) => todo.push(j),
                    _ => errors.push(format!("{} {addr:x}: `{text}` branches outside the listed code", f.name)),
                }
            }
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(format!("ld.so reads its data before its relocation loop (design §1, D-27.13):\n{}", errors.join("\n"))) }
}

/// The names `spec/abi/versions.tsv` gives `libm.so.6` only that glibc 2.39's `libc.a` defines all
/// the same (black-box `nm -g --defined-only` of the host's archive, LIBC-A-PLACEMENT, 2026-10-23).
const LIBC_A_LIBM_NAMES: [&str; 28] = [
    "__finitef128", "__isinff128", "__signbitf128", "copysignf128", "copysignf32", "copysignf32x", "copysignf64", "copysignf64x", "frexpf128", "frexpf32", "frexpf32x", "frexpf64", "frexpf64x", "ldexpf128",
    "ldexpf32", "ldexpf32x", "ldexpf64", "ldexpf64x", "modff128", "modff32", "modff32x", "modff64", "modff64x", "scalbnf128", "scalbnf32", "scalbnf32x", "scalbnf64", "scalbnf64x",
];

/// The archive placement of public names (LIBC-A-PLACEMENT): a name in the wrong static archive
/// changes what a configure test finds (`fmod` in `libc.a` made gawk's configure drop `-lm`).
/// From `spec/abi/versions.tsv`: `libc.a` defines no name glibc exports from `libm.so.6` only
/// (except [`LIBC_A_LIBM_NAMES`]) and refers to none it does not define (a static program
/// without `-lm` must link); `libm.a` defines no name glibc exports from `libc.so.6`; `libc.a`
/// defines every name glibc exports from both (LIBC-A-PLACEMENT-2).
fn check_placement(root: &Path, release: &Path) -> Result<(), String> {
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let (mut libc, mut libm) = (BTreeSet::new(), BTreeSet::new());
    for line in table.lines().skip(1) {
        match line.split('\t').collect::<Vec<_>>().as_slice() {
            ["libc.so.6", sym, ..] => libc.insert((*sym).to_string()),
            ["libm.so.6", sym, ..] => libm.insert((*sym).to_string()),
            _ => false,
        };
    }
    let libm_only: BTreeSet<&String> = libm.iter().filter(|s| !libc.contains(*s) && !LIBC_A_LIBM_NAMES.contains(&s.as_str())).collect();
    let libc_a = defined(&release.join("libc.a"))?;
    let libm_a = defined(&release.join("libm.a"))?;
    let out = Command::new("nm").args(["-u", "-P"]).arg(release.join("libc.a")).output().map_err(|e| format!("nm: {e}"))?;
    let needs: BTreeSet<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split_whitespace().next()).filter(|s| !s.ends_with(':')).map(str::to_string).collect();
    let mut errors = Vec::new();
    errors.extend(libm_only.iter().filter(|s| libc_a.contains(**s)).map(|s| format!("libc.a defines {s}, which glibc's libc.a does not (libm.so.6 only)")));
    errors.extend(libm_only.iter().filter(|s| needs.contains(**s) && !libc_a.contains(**s)).map(|s| format!("libc.a refers to {s}, which only libm.a defines")));
    errors.extend(libm_a.iter().filter(|s| libc.contains(*s)).map(|s| format!("libm.a defines {s}, which glibc's libm.a does not (a libc.so.6 name)")));
    // The shared objects follow the same split: libc.so.6 exports no libm.so.6-only name, libm.so.6 none
    // that only libc.so.6 exports (PRE14-LIBC-FMOD). Compat versions (`name@VERSION`) count by their name.
    for (so, wrong, own, other) in [("libc.so.6", &libm, &libc, "libm.so.6"), ("libm.so.6", &libc, &libm, "libc.so.6")] {
        let dynsyms = dynamic_names(&release.join(so))?;
        errors.extend(dynsyms.iter().filter(|s| wrong.contains(*s) && !own.contains(*s)).map(|s| format!("{so} exports {s}, which glibc exports from {other} only")));
    }
    // The names both libraries export (`copysign`, `frexp`, `__finite`, ...: 24) are libc.a's: glibc's
    // libc.a defines every one of them, its libm.a none (LIBC-A-PLACEMENT-2).
    errors.extend(libm.iter().filter(|s| libc.contains(*s) && !libc_a.contains(*s)).map(|s| format!("libc.a does not define {s}, which glibc's libc.a does (libc.so.6 and libm.so.6)")));
    if errors.is_empty() { Ok(()) } else { Err(format!("archive placement differs from glibc's:\n{}", errors.join("\n"))) }
}

/// The names a shared object defines in its dynamic symbol table, without `@VERSION` suffixes.
fn dynamic_names(path: &Path) -> Result<BTreeSet<String>, String> {
    let out = Command::new("nm").args(["-D", "--defined-only", "-P"]).arg(path).output().map_err(|e| format!("nm: {e}"))?;
    if !out.status.success() {
        return Err(format!("nm -D {} failed", path.display()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split_whitespace().next()).map(|s| s.split('@').next().unwrap_or(s).to_string()).collect())
}

/// The members of `libc_nonshared.a` (D-27.28; the list is spec/behaviour/dynlink.md, "The
/// link-time archive"): the source `csys/nonshared/<member>.c` and the names it defines, each
/// hidden, so that it is linked into the calling module and stays local there.
pub const NONSHARED_MEMBERS: &[(&str, &[&str])] = &[
    ("atexit", &["atexit"]),
    ("at_quick_exit", &["at_quick_exit"]),
    ("pthread_atfork", &["__pthread_atfork", "pthread_atfork"]),
    ("stack_chk_fail_local", &["__stack_chk_fail_local"]),
];

/// The installed `libc.so` (D-27.28): what `-lc` reads at link time. Bare file names, found on
/// the library search path where the products are installed, never an absolute host path.
pub const LIBC_SO_SCRIPT: &str = "/* GNU ld script: libniji's C library for the link editor. libc.so.6 is the\n   library; libc_nonshared.a holds the functions linked into the calling\n   module; the loader provides the symbols the ABI places in it. */\nOUTPUT_FORMAT(elf64-x86-64)\nGROUP ( libc.so.6 libc_nonshared.a AS_NEEDED ( ld-linux-x86-64.so.2 ) )\n";

/// The build setting that adds the opt-in notice to the registration members (D-27.29, ruling
/// #4861; csys/nonshared/notice.h): `1` turns it on; anything else, or unset, leaves it off.
pub const NONSHARED_NOTICE_ENV: &str = "NIJI_NONSHARED_NOTICE";

/// The members that register exit or fork handlers: the ones the notice marks.
pub const NONSHARED_NOTICE_MEMBERS: &[&str] = &["atexit", "at_quick_exit", "pthread_atfork"];

/// Errors of one `libc_nonshared.a` member's notice sections, from its `readelf -SW` text: with
/// `notice` on, a registration member carries `.note.niji.nonshared` and
/// `.gnu.warning.<member>`; otherwise (and for every other member) neither section is there, so a
/// default link prints no warning (ruling #4861).
pub fn nonshared_notice_errors(readelf: &str, member: &str, notice: bool) -> Vec<String> {
    let has = |name: &str| readelf.lines().any(|l| l.split_whitespace().any(|w| w == name));
    let want = notice && NONSHARED_NOTICE_MEMBERS.contains(&member);
    [".note.niji.nonshared".to_string(), format!(".gnu.warning.{member}")]
        .into_iter()
        .filter(|s| has(s) != want)
        .map(|s| format!("section {s} {} (notice {})", if want { "is missing" } else { "is present" }, if notice { "on" } else { "off" }))
        .collect()
}

/// Errors of one `libc_nonshared.a` member, from its `readelf -sW` text: it must define exactly
/// `want` (global or weak), each with hidden visibility.
pub fn nonshared_member_errors(readelf: &str, want: &[&str]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for line in readelf.lines() {
        // Num: Value Size Type Bind Vis Ndx Name
        let [num, _, _, _, bind, vis, ndx, name] = line.split_whitespace().collect::<Vec<_>>()[..] else { continue };
        if !num.ends_with(':') || !matches!(bind, "GLOBAL" | "WEAK") || ndx == "UND" {
            continue;
        }
        if vis != "HIDDEN" {
            errors.push(format!("{name} has visibility {vis}, not HIDDEN"));
        }
        seen.insert(name.to_string());
    }
    let want: BTreeSet<String> = want.iter().map(|s| (*s).to_string()).collect();
    if seen != want {
        errors.push(format!("defines {seen:?}, expected {want:?}"));
    }
    errors
}

/// `libc_nonshared.a` from `csys/nonshared/` (each member checked) and the `libc.so` script,
/// both in `release`.
fn build_nonshared(root: &Path, cc: &str, release: &Path) -> Result<(), String> {
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let work = root.join("target/product/nonshared");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let work = work.canonicalize().map_err(|e| format!("{}: {e}", work.display()))?;
    // The opt-in notice (D-27.29, ruling #4861): off unless the distribution asks for it.
    let notice = std::env::var(NONSHARED_NOTICE_ENV).is_ok_and(|v| v == "1");
    let mut objects = Vec::new();
    for (member, names) in NONSHARED_MEMBERS {
        let obj = work.join(format!("{member}.o"));
        // Compiled from its own directory by relative name: no build path in the object (PRODUCT-PATH-REMAP).
        run(Command::new(cc)
            .current_dir(root.join("csys/nonshared"))
            .args(["-c", "-std=c17", "-O2", "-fPIC", "-fno-stack-protector", "-ffreestanding", "-Wall", "-Werror"])
            .args(notice.then_some("-DNIJI_NONSHARED_NOTICE"))
            .arg(format!("{member}.c"))
            .arg("-o")
            .arg(&obj))?;
        let out = Command::new("readelf").arg("-sW").arg(&obj).output().map_err(|e| format!("readelf: {e}"))?;
        let errors = nonshared_member_errors(&String::from_utf8_lossy(&out.stdout), names);
        if !out.status.success() || !errors.is_empty() {
            return Err(format!("libc_nonshared.a member {member}.o: {}", errors.join("; ")));
        }
        let out = Command::new("readelf").arg("-SW").arg(&obj).output().map_err(|e| format!("readelf: {e}"))?;
        let errors = nonshared_notice_errors(&String::from_utf8_lossy(&out.stdout), member, notice);
        if !out.status.success() || !errors.is_empty() {
            return Err(format!("libc_nonshared.a member {member}.o: {}", errors.join("; ")));
        }
        objects.push(obj);
    }
    let archive = release.join("libc_nonshared.a");
    let staged = tmp_name(&archive);
    let _ = fs::remove_file(&staged);
    run(Command::new(&ar).arg("rcsD").arg(&staged).args(&objects))?;
    check_archive_elf(&staged)?;
    publish(&staged, &archive)?;
    let script = release.join("libc.so");
    let staged = tmp_name(&script);
    fs::write(&staged, LIBC_SO_SCRIPT).map_err(|e| format!("{}: {e}", staged.display()))?;
    publish(&staged, &script)?;
    println!("so: target/niji/libc_nonshared.a ({} members, all hidden; notice {}) and the libc.so script", objects.len(), if notice { "on" } else { "off" });
    build_owner_dir(release)
}

/// The opt-in's link-stub directory `release/niji-owner/` (D-27.29): next to the interface
/// `libc-owner.so` (linked with libc.so.6, [`OWNER_EXPORTS`] there as `name@@NIJI_OWNER_1`),
/// the `libc.so` script naming it and not libc_nonshared.a.
fn build_owner_dir(release: &Path) -> Result<(), String> {
    let dir = release.join("niji-owner");
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let script = dir.join("libc.so");
    let staged = tmp_name(&script);
    fs::write(&staged, OWNER_SO_SCRIPT).map_err(|e| format!("{}: {e}", staged.display()))?;
    publish(&staged, &script)?;
    println!("so: target/niji/niji-owner/ (libc-owner.so, the link-time interface at {OWNER_NODE}, and its libc.so script)");
    Ok(())
}

/// libresolv.so.2's own code (LIBRESOLV-OWN-CODE): `crates/libresolv-so` as a static library, then
/// one relocatable object of it with unused sections dropped (roots: the libresolv.so.2 exports
/// not in `placeholders::STILL_FORWARDED`), only those names global. Checked: every root defined
/// and nothing else global; every undefined symbol one `libc_so` exports (the C library's state is
/// reached only through its interface); and no writable data except the exported objects (no
/// second heap, stdio, environment or tuning state in a library loaded beside libc.so.6).
/// Returns the object and the names it defines.
pub(crate) fn libresolv_object(root: &Path, ar: &str, profile: Profile, libc_so: &Path) -> Result<(std::path::PathBuf, BTreeSet<String>), String> {
    let product = root.join("target/product");
    run_timed("cargo-libresolv", &mut LIBRESOLV_BUILD.command(root, &product, profile, None))?;
    check_tag_covers(root, &LIBRESOLV_BUILD, &product, profile)?;
    // A copy (cargo owns its archive) without the toolchain's C objects the library does not call: the link
    // below takes every member.
    let raw = product.join("libresolv-raw.a");
    fs::copy(LIBRESOLV_BUILD.raw_archive(&product, profile), &raw).map_err(|e| format!("copy {}: {e}", raw.display()))?;
    leave_out_builtins_c(ar, root, &raw, "libresolv")?;
    let table = fs::read_to_string(root.join("spec/abi/versions.tsv")).map_err(|e| format!("versions.tsv: {e}"))?;
    let plan = crate::placeholders::plan(&table, "libresolv.so.2")?;
    let names = crate::placeholders::own_wanted(&plan);
    // A compat-only export is defined as `niji_own_<name>`, local to the library: the generated
    // `niji_ph_<name>` exports it under `<name>@<version>` (`placeholders::c_source_own`).
    let compat = crate::placeholders::own_compat(&plan, &names);
    let own_name = |s: &str| if compat.contains(s) { format!("{}{s}", crate::placeholders::OWN_PREFIX) } else { s.to_string() };
    let keep = product.join("libresolv.keep");
    fs::write(&keep, names.iter().map(|s| format!("{}\n", own_name(s))).collect::<String>()).map_err(|e| e.to_string())?;
    let all = product.join("libresolv-all.o");
    let mut ld = Command::new("ld");
    ld.args(["-r", "--gc-sections"]);
    for s in &names {
        ld.arg("-u").arg(s);
    }
    run(ld.arg("--whole-archive").arg(&raw).arg("--no-whole-archive").arg("-o").arg(&all))?;
    let obj = product.join("libresolv-own.o");
    let renamed = product.join("libresolv-renamed.o");
    let mut rename = Command::new("objcopy");
    for s in &compat {
        rename.arg(format!("--redefine-sym={s}={}", own_name(s)));
    }
    run(rename.arg(&all).arg(&renamed))?;
    run(Command::new("objcopy").arg("--strip-unneeded").arg(KEEP_DEBUG_SECTIONS).arg(format!("--keep-global-symbols={}", keep.display())).arg(&renamed).arg(&obj))?;

    let out = Command::new("nm").args(["-P"]).arg(&obj).output().map_err(|e| format!("nm: {e}"))?;
    let mut defined = BTreeSet::new();
    let mut undefined = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            [name, "U", ..] | [name, "w", ..] => {
                undefined.insert((*name).to_string());
            }
            [name, kind, ..] if kind.chars().all(|c| c.is_ascii_uppercase()) => {
                // A compat-only export's definition counts under its export name.
                let export = name.strip_prefix(crate::placeholders::OWN_PREFIX).filter(|n| compat.contains(*n)).unwrap_or(name);
                defined.insert(export.to_string());
            }
            _ => {}
        }
    }
    let dynsyms = crate::placeholders::readelf(&["--dyn-syms", "-W"], libc_so)?;
    let libc: BTreeSet<String> = dynsyms
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 8 && f.get(6) != Some(&"UND")).then(|| f.get(7).map(|n| n.split('@').next().unwrap_or(n).to_string())).flatten()
        })
        .collect();
    let mut errors = Vec::new();
    for s in names.difference(&defined) {
        errors.push(format!("libresolv.so.2's own code does not define {s}"));
    }
    for s in defined.difference(&names) {
        errors.push(format!("libresolv.so.2's own code defines {s}, which is not its export"));
    }
    for s in undefined.iter().filter(|s| !libc.contains(*s) && s.as_str() != "_GLOBAL_OFFSET_TABLE_") {
        errors.push(format!("libresolv.so.2's own code needs {s}, which libc.so.6 does not export"));
    }
    // Writable data: only the exported objects (each in its own section, `-fdata-sections`).
    let objects: Vec<&str> = plan.exports.iter().filter(|e| names.contains(&e.name)).map(|e| e.name.as_str()).filter(|n| defined.contains(*n) && n.chars().next().is_some()).collect();
    let sections = crate::placeholders::readelf(&["-SW"], &obj)?;
    for l in sections.lines().filter_map(|l| l.split_once(']').map(|(_, r)| r)) {
        let f: Vec<&str> = l.split_whitespace().collect();
        let (Some(name), Some(size), Some(flags)) = (f.first(), f.get(4), f.get(6)) else { continue };
        // No start-up or exit code of its own: a constructor would run the C library's start-up
        // pieces a second time in a library loaded beside libc.so.6.
        if [".init_array", ".fini_array", ".preinit_array", ".ctors", ".dtors", ".init", ".fini"].iter().any(|p| *name == *p || name.starts_with(&format!("{p}."))) {
            errors.push(format!("libresolv.so.2's own code holds {name}: start-up and exit code belong to libc.so.6"));
            continue;
        }
        let read_only_after_relocation = [".data.rel.ro", ".got"].iter().any(|p| name.starts_with(p));
        if !flags.contains('W') || !flags.contains('A') || read_only_after_relocation || u64::from_str_radix(size, 16).unwrap_or(1) == 0 {
            continue;
        }
        if !objects.iter().any(|o| name.ends_with(&format!(".{o}"))) {
            errors.push(format!("libresolv.so.2's own code holds writable data of its own in {name} (size 0x{size}): state belongs to libc.so.6, reached through its exports"));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok((obj, defined))
}

/// An empty `ar` archive at `dst`, written under a temporary name and renamed into place.
pub(crate) fn empty_archive(ar: &str, dst: &Path) -> Result<(), String> {
    let staged = tmp_name(dst);
    let _ = fs::remove_file(&staged);
    run(Command::new(ar).arg("rcs").arg(&staged))?;
    publish(&staged, dst)
}

/// Rust's `compiler_builtins` defines weak, hidden copies of some C math names (`ceil`, `fma`,
/// `copysign`, ...) for targets without a C math library. Linked next to libniji's exports of the
/// same names they would make those hidden, so in `archive` they are made local (`names`: one
/// per line). `work` is a scratch directory.
fn localize_builtins(ar: &str, archive: &Path, names: &Path, work: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let listing = Command::new(ar).arg("t").arg(archive).output().map_err(|e| format!("ar: {e}"))?;
    let builtins: Vec<String> = String::from_utf8_lossy(&listing.stdout).lines().filter(|m| m.contains("compiler_builtins")).map(str::to_string).collect();
    if builtins.is_empty() {
        return Ok(());
    }
    run(Command::new(ar).current_dir(work).arg("x").arg(archive).args(&builtins))?;
    for m in &builtins {
        run(Command::new("objcopy").arg(format!("--localize-symbols={}", names.display())).arg(work.join(m)))?;
    }
    run(Command::new(ar).current_dir(work).arg("r").arg(archive).args(&builtins))
}

/// The C objects in a `compiler_builtins` rlib (`listing`: its `ar t` lines), that is, the members that are
/// neither rustc's metadata (`lib.rmeta`, `lib.rmeta-link`) nor a codegen unit. A toolchain built with compiler-rt's C sources (Debian's
/// rustc) has them (`x86.c.o`, `divdc3.c.o`, ...); rustup's has none.
fn builtins_c_members(listing: &str) -> BTreeSet<String> {
    listing.lines().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with("lib.rmeta") && !m.ends_with(".rcgu.o")).map(str::to_string).collect()
}

/// [`builtins_c_members`] of the `compiler_builtins` rlib of the toolchain the products build with: `RUSTC`,
/// else the `rustc` that `root` resolves (rustup reads the same toolchain file cargo does).
fn toolchain_builtins_c_members(ar: &str, root: &Path) -> Result<BTreeSet<String>, String> {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = Command::new(&rustc).current_dir(root).args(["--print", "target-libdir"]).output().map_err(|e| format!("{rustc}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{rustc} --print target-libdir failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let mut rlibs: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("libcompiler_builtins-") && n.ends_with(".rlib")))
        .collect();
    rlibs.sort();
    if rlibs.is_empty() {
        return Err(format!("no libcompiler_builtins-*.rlib in {} (the toolchain's target library directory)", dir.display()));
    }
    let mut members = BTreeSet::new();
    for rlib in &rlibs {
        let listing = Command::new(ar).arg("t").arg(rlib).output().map_err(|e| format!("ar: {e}"))?;
        if !listing.status.success() {
            return Err(format!("ar t {} failed", rlib.display()));
        }
        members.extend(builtins_c_members(&String::from_utf8_lossy(&listing.stdout)));
    }
    Ok(members)
}

/// Each member's global definitions and undefined references, from `nm -P` over an archive (a member's
/// symbols follow its `archive[member]:` line). Defined: an upper-case kind other than `U` (weak and common
/// included); undefined: `U` (a weak reference, `w`/`v`, pulls in no member).
fn archive_member_symbols(text: &str) -> BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> {
    let mut out: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> = BTreeMap::new();
    let mut member: Option<String> = None;
    for l in text.lines() {
        if let Some(head) = l.strip_suffix(':').filter(|h| !h.contains(' ')) {
            let name = head.rsplit_once('[').and_then(|(_, m)| m.strip_suffix(']')).unwrap_or(head);
            out.entry(name.to_string()).or_default();
            member = Some(name.to_string());
            continue;
        }
        let (Some(m), mut f) = (member.as_ref(), l.split_whitespace()) else { continue };
        let (Some(name), Some(kind)) = (f.next(), f.next()) else { continue };
        let entry = out.entry(m.clone()).or_default();
        if kind == "U" {
            entry.1.insert(name.to_string());
        } else if kind.len() == 1 && kind.chars().all(|c| c.is_ascii_uppercase()) {
            entry.0.insert(name.to_string());
        }
    }
    out
}

/// The members of `candidates` that the other members of the archive (`symbols`, [`archive_member_symbols`])
/// need, directly or through one another: a candidate is needed when it defines a symbol that a member already
/// taken leaves undefined and no member taken defines (what a link would pull from the archive for them).
fn needed_members(symbols: &BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)>, candidates: &BTreeSet<String>) -> BTreeSet<String> {
    let mut defined = BTreeSet::new();
    let mut wanted = BTreeSet::new();
    for (_, (def, undef)) in symbols.iter().filter(|(m, _)| !candidates.contains(*m)) {
        defined.extend(def.iter().cloned());
        wanted.extend(undef.iter().cloned());
    }
    let mut kept = BTreeSet::new();
    loop {
        let open: BTreeSet<&String> = wanted.difference(&defined).collect();
        let add: Vec<&String> = symbols.iter().filter(|(m, (def, _))| candidates.contains(*m) && !kept.contains(*m) && def.iter().any(|s| open.contains(s))).map(|(m, _)| m).collect();
        if add.is_empty() {
            return kept;
        }
        for m in add {
            let (def, undef) = &symbols[m];
            defined.extend(def.iter().cloned());
            wanted.extend(undef.iter().cloned());
            kept.insert(m.clone());
        }
    }
}

/// Whether `name` is a start-up or exit code section (`.init_array`, `.init_array.90`, `.ctors`, ...).
fn startup_section(name: &str) -> bool {
    [".init_array", ".fini_array", ".preinit_array", ".ctors", ".dtors", ".init", ".fini"].iter().any(|p| name == *p || name.strip_prefix(p).is_some_and(|r| r.starts_with('.')))
}

/// The toolchain's `compiler_builtins` C objects (`c_members`) in `archive` that hold start-up or exit code are
/// taken out of it when no other member needs them (DSC-DEBIAN-RUSTC-BUILTINS). The library's archives are
/// linked whole (`--whole-archive`: libc.so.6, libm.so.6, libresolv.so.2) and libc.a ships its members, so a
/// toolchain built with compiler-rt's x86 CPU model (Debian's rustc: `x86.c.o`) would otherwise bring its
/// constructor (`__cpu_indicator_init`, in `.init_array`) and its state (`__cpu_model`, `__cpu_features2`)
/// into them. A needed one is an error naming the member and the section. The other C objects (rustup's
/// toolchain has some: functions without start-up code or state) stay as they are, and an archive with no
/// such member is not touched. Returns the members taken out, each with its first start-up section.
fn drop_unneeded_builtins_c(ar: &str, archive: &Path, c_members: &BTreeSet<String>) -> Result<Vec<(String, String)>, String> {
    let headers = crate::hottext::archive_headers(archive)?;
    let startup: BTreeMap<String, String> = headers
        .iter()
        .filter(|(m, _)| c_members.contains(m))
        .filter_map(|(m, h)| h.iter().find(|s| startup_section(&s.name)).map(|s| (m.clone(), s.name.clone())))
        .collect();
    if startup.is_empty() {
        return Ok(Vec::new());
    }
    if let Some(m) = startup.keys().find(|m| headers.iter().filter(|(x, _)| x == *m).count() > 1) {
        return Err(format!("{}: the toolchain's compiler_builtins C object {m} is in it more than once: which copy a link takes is not decided here", archive.display()));
    }
    let nm = Command::new("nm").arg("-P").arg(archive).output().map_err(|e| format!("nm: {e}"))?;
    if !nm.status.success() {
        return Err(format!("nm -P {} failed", archive.display()));
    }
    let candidates: BTreeSet<String> = startup.keys().cloned().collect();
    if let Some(m) = needed_members(&archive_member_symbols(&String::from_utf8_lossy(&nm.stdout)), &candidates).first() {
        return Err(format!(
            "{}: the library needs the toolchain's compiler_builtins C object {m}, which holds {}: its start-up or exit code would run inside the product",
            archive.display(),
            startup[m]
        ));
    }
    run(Command::new(ar).arg("d").arg(archive).args(&candidates))?;
    Ok(startup.into_iter().collect())
}

/// [`drop_unneeded_builtins_c`] with the toolchain's C objects, for the archive `what` names; prints what it took out.
fn leave_out_builtins_c(ar: &str, root: &Path, archive: &Path, what: &str) -> Result<(), String> {
    let c_members = toolchain_builtins_c_members(ar, root)?;
    if c_members.is_empty() {
        return Ok(());
    }
    for (m, section) in drop_unneeded_builtins_c(ar, archive, &c_members)? {
        println!("so: {what}: the toolchain's compiler_builtins C object {m} left out: it holds {section} and no member needs it");
    }
    Ok(())
}

/// The product crate's own object(s) in `libc.a` carry `DW.ref.rust_eh_personality` (the
/// personality slot `.eh_frame` names) as a LOCAL symbol inside the COMDAT group of that name:
/// the link keeps that group and drops the other members' copies, so their references (weak
/// hidden, the compilers' usual form) find no definition. A non-PIE link resolves them to 0
/// silently; a static PIE link refuses them (D-27.10). The symbol is made weak hidden, the form
/// every other member has, so all references bind to the one kept slot. `work` is a scratch
/// directory.
fn shared_personality_ref(ar: &str, archive: &Path, work: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let listing = Command::new(ar).arg("t").arg(archive).output().map_err(|e| format!("ar: {e}"))?;
    let own: Vec<String> = String::from_utf8_lossy(&listing.stdout).lines().filter(|m| m.starts_with("c-") && m.ends_with(".rcgu.o")).map(str::to_string).collect();
    if own.is_empty() {
        return Ok(());
    }
    run(Command::new(ar).current_dir(work).arg("x").arg(archive).args(&own))?;
    for m in &own {
        run(Command::new("objcopy").arg("--globalize-symbol=DW.ref.rust_eh_personality").arg(work.join(m)))?;
        run(Command::new("objcopy").arg("--weaken-symbol=DW.ref.rust_eh_personality").arg(work.join(m)))?;
    }
    run(Command::new(ar).current_dir(work).arg("r").arg(archive).args(&own))
}

/// Data objects `libm.so.6` exports (spec §10.3).
const LIBM_DATA: [&str; 2] = ["signgam", "__signgam"];

/// The `libm` products (spec §10, D-10.7).
///
/// 1. `crates/libm-so` as a static library (`target/product/release/libm.a`): the math exports
///    and everything they use, including private copies of the library code they call.
/// 2. One relocatable object of it, with unused sections dropped (roots: the exports). Only the
///    exports stay global; the symbols glibc exports from both libraries (`frexp`, ...) become
///    weak for `libm.so.6` and local in the copy archived as `target/niji/libm.a` (glibc's
///    `libm.a` does not define them; a static link takes `libc.a`'s, LIBC-A-PLACEMENT).
/// 3. Checks with `nm`: every export defined, nothing else global, every undefined symbol
///    defined by `libc.a`, and no heap (the math code does not allocate).
/// 4. `target/niji/libm.so.6`, linked from that object against `libc.so.6` with the version
///    script of `libm.so.6`'s default versions; its dynamic symbol table is checked against it.
fn run_libm(root: &Path, cc: &str, ar: &str, profile: Profile) -> Result<(), String> {
    let product = root.join("target/product");
    let release = root.join("target/niji");
    run_timed("cargo-libm", &mut LIBM_BUILD.command(root, &product, profile, None))?;
    check_tag_covers(root, &LIBM_BUILD, &product, profile)?;
    let raw =LIBM_BUILD.raw_archive(&product, profile);
    let (_, both, libm_only) = crate::math::owners(root)?;
    // The data objects of libm.so.6 (`signgam`, D-10.4) are not generated functions.
    let mut exports: BTreeSet<String> = libm_only.union(&both).filter(|s| !s.starts_with("niji_")).cloned().collect();
    exports.extend(LIBM_DATA.iter().map(|s| (*s).to_string()));

    // 2. One object, unused sections dropped, only the exports global. The own entries of the
    //    compat versions (`niji_compat_<name>`, compat.rs: the old `log`, `log2`) are roots and
    //    global too, for the shared object's stubs; the archive's copy makes them local (R15-2: a
    //    static link cannot bind an old version) and the version script keeps them out of libm.so.6's
    //    dynamic symbols.
    let compat = crate::compat::libm_entries(root)?;
    let own: BTreeSet<String> = compat.iter().filter(|e| e.target.starts_with("niji_compat_")).map(|e| e.target.clone()).collect();
    let keep = product.join("libm.keep");
    let weak = product.join("libm.weak");
    let local = product.join("libm.local");
    fs::write(&keep, exports.iter().chain(&own).map(|s| format!("{s}\n")).collect::<String>()).map_err(|e| e.to_string())?;
    let staged = product.join("libm-raw.a");
    fs::copy(&raw, &staged).map_err(|e| format!("copy libm.a: {e}"))?;
    leave_out_builtins_c(ar, root, &staged, "libm")?;
    localize_builtins(ar, &staged, &keep, &product.join("libm-work"))?;
    let all = product.join("libm-all.o");
    let mut ld = Command::new("ld");
    ld.args(["-r", "--gc-sections"]);
    for s in exports.iter().chain(&own) {
        ld.arg("-u").arg(s);
    }
    run(ld.arg("--whole-archive").arg(&staged).arg("--no-whole-archive").arg("-o").arg(&all))?;
    fs::write(&weak, both.iter().filter(|s| !s.starts_with("niji_")).map(|s| format!("{s}\n")).collect::<String>()).map_err(|e| e.to_string())?;
    let obj = product.join("libm.o");
    run(Command::new("objcopy").arg("--strip-unneeded").arg(KEEP_DEBUG_SECTIONS).arg(format!("--keep-global-symbols={}", keep.display())).arg(format!("--weaken-symbols={}", weak.display())).arg(&all).arg(&obj))?;
    // The archive's copy: the names glibc exports from both libraries are libc.a's alone in a
    // static link (glibc's libm.a does not define them, LIBC-A-PLACEMENT), so they are local here.
    let obj_a = product.join("libm-archive.o");
    fs::write(&local, both.iter().filter(|s| !s.starts_with("niji_")).chain(&own).map(|s| format!("{s}\n")).collect::<String>()).map_err(|e| e.to_string())?;
    run(Command::new("objcopy").arg(format!("--localize-symbols={}", local.display())).arg(&obj).arg(&obj_a))?;
    let archive = release.join("libm.a");
    let staged_archive = tmp_name(&archive);
    let _ = fs::remove_file(&staged_archive);
    run(Command::new(ar).arg("rcs").arg(&staged_archive).arg(&obj_a))?;
    check_archive_elf(&staged_archive)?;
    publish(&staged_archive, &archive)?;

    // 3. The symbol table.
    let out = Command::new("nm").args(["-P"]).arg(&obj_a).output().map_err(|e| format!("nm: {e}"))?;
    let mut defined = BTreeSet::new();
    let mut undefined = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        match f.as_slice() {
            [name, "U", ..] => {
                undefined.insert((*name).to_string());
            }
            // Global (upper case) and weak (`W`, `V`) definitions.
            [name, kind, ..] if kind.chars().all(|c| c.is_ascii_uppercase()) => {
                defined.insert((*name).to_string());
            }
            _ => {}
        }
    }
    let mut errors = Vec::new();
    let archived: BTreeSet<String> = exports.iter().filter(|s| !both.contains(*s)).cloned().collect();
    for s in archived.difference(&defined) {
        errors.push(format!("libm.a does not define {s}"));
    }
    for s in defined.difference(&archived) {
        errors.push(format!("libm.a exports {s}, which is not a math symbol"));
    }
    let libc = self::defined(&release.join("libc.a"))?;
    // libm.a and libm.so.6 export the same name set, except the names both glibc libraries export
    // (`both`: local in libm.a by LIBC-A-PLACEMENT-2), which libc.a must define instead.
    for s in exports.iter().filter(|s| !defined.contains(*s) && !LIBM_DATA.contains(&s.as_str())) {
        if !(both.contains(s) && libc.contains(s)) {
            errors.push(format!("libm.so.6 exports {s}, which neither libm.a nor (as a shared name) libc.a defines"));
        }
    }
    // Symbols the static link itself provides (from the start files and the linker).
    let linker = ["_GLOBAL_OFFSET_TABLE_"];
    for s in undefined.iter().filter(|s| !libc.contains(*s) && !linker.contains(&s.as_str())) {
        errors.push(format!("libm.a needs {s}, which libc.a does not define"));
    }
    // No heap: sections keep the names of the functions they hold.
    let sections = Command::new("readelf").args(["-SW"]).arg(&obj).output().map_err(|e| format!("readelf: {e}"))?;
    if String::from_utf8_lossy(&sections.stdout).lines().any(|l| l.contains("__rust_alloc") || l.contains("4heap")) {
        errors.push("libm.a contains the allocator: a math path allocates".into());
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    // 4. The shared object, with the compat versions (LG-4, `compat.rs`): their stubs are
    //    assembled here and linked into libm.so.6 only, never archived (R15-2); every stub's
    //    target must be a libm export, or an own entry the shared object's input defines.
    let compat_obj = product.join("compat_aliases_libm.o");
    run(Command::new(cc).arg("-c").arg(root.join(crate::compat::LIBM_FILE)).arg("-o").arg(&compat_obj))?;
    let so_input = self::defined(&obj)?;
    let missing: Vec<String> = compat
        .iter()
        .filter(|e| !(defined.contains(&e.target) || (own.contains(&e.target) && so_input.contains(&e.target))))
        .map(|e| format!("{}@{} -> {}", e.name, e.version, e.target))
        .collect();
    if !missing.is_empty() {
        return Err(format!("libm.a does not define the target of {} compat versions: {}", missing.len(), missing.join(", ")));
    }
    let mut have = exports.clone();
    have.extend(self::defined(&compat_obj)?);
    let (script, count) = lib_version_script(root, &have, "libm.so.6", false)?;
    let map = product.join("libm.map");
    fs::write(&map, script).map_err(|e| e.to_string())?;
    let so_final = release.join("libm.so.6");
    let so = tmp_name(&so_final);
    run(Command::new(cc)
        .args(["-shared", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro", "-Wl,--hash-style=gnu"]).arg(crate::cetnote::LINK_FLAG)
        .arg(format!("-Wl,--version-script={}", map.display()))
        .arg("-Wl,-soname,libm.so.6")
        .arg(&obj)
        .arg(&compat_obj)
        .arg(release.join("libc.so.6"))
        .arg("-lgcc")
        .arg("-o")
        .arg(&so))?;
    let out = Command::new("readelf").args(["--dyn-syms", "-W"]).arg(&so).output().map_err(|e| format!("readelf: {e}"))?;
    let mut exported = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if let (Some(sym), Some(ndx)) = (f.get(7), f.get(6))
            && *ndx != "UND" && sym.contains("@@") {
                exported.insert((*sym).to_string());
            }
    }
    if exported.len() != count {
        return Err(format!("libm.so.6 exports {} versioned symbols, the version script {count}", exported.len()));
    }
    let compat_count = check_compat_exports(root, &so, "libm.so.6", &compat)?;
    let versioned = check_version_sets(root, &so, "libm.so.6", &have, &BTreeSet::new())?;
    publish(&so, &so_final)?;
    // No libm hot path merges into a register it has not written (D-10.68); published first so a finding can be read.
    crate::partial_write::check_built(root, &so_final)?;
    println!("so: target/niji/libm.a ({} symbols, {} of them libc.a's and local there), libm.so.6 ({count} versioned symbols, {compat_count} compat versions as name@VERSION ({}); version set and default version of {versioned} names checked against spec/abi/versions.tsv; it cannot be loaded before phase 14)", exports.len(), both.iter().filter(|s| !s.starts_with("niji_")).count(), crate::compat::LIBM_FILE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LAYOUT-DYN-TRACE (no spec clause: the product build's layout check): a hot group that holds its plan passes
    /// (an alias at its member's address, a member absent by name, functions outside the group); a member out of
    /// plan order (members of one list key in either order), a function inside the group that is no member and a traced function outside every member (its
    /// version suffix dropped) are each refused, named; a traced name that is no function of the library is skipped.
    #[test]
    fn so_plan_errors_hold_the_group_to_its_plan() {
        let sym = |rows: &[(u64, &str)]| {
            let mut s = String::from("Symbol table '.dynsym' contains 1 entry:\n     1: 0000000000099000    10 FUNC    GLOBAL DEFAULT   12 a@@GLIBC_2.2.5\n\nSymbol table '.symtab' contains 9 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n");
            for (i, (at, n)) in rows.iter().enumerate() {
                s.push_str(&format!("{:6}: {at:016x}    16 FUNC    GLOBAL DEFAULT   12 {n}\n", i + 1));
            }
            s.push_str("    40: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND undefined_one\n");
            s
        };
        let plan = "# plan\n0\t.text.sorted.h00000.a\t32\ttrue\n0\t.text.sorted.h00001.b\t16\ttrue\n1\t.text.sorted.h00002.gone\t8\ttool\n1\t.text.c\t64\tcold\n";
        let good = sym(&[(0x1000, "a"), (0x1000, "a_alias"), (0x1010, "a_inner"), (0x1020, "b"), (0x1040, "c"), (0x5000, "far"), (0x0800, "low"), (0x1000, "a@GLIBC_2.2.5")]);
        assert_eq!(so_plan_errors(&good, plan, &["a_alias", "b@@GLIBC_2.34", "c", "not_a_function"]), Ok((3, 3)));
        assert!(so_plan_errors(&good, plan, &["a", "far"]).is_err_and(|e| e.contains("far at 0x5000, which a dynamic trace ran, lies outside")), "{:?}", so_plan_errors(&good, plan, &["far"]));
        assert!(so_plan_errors(&good, plan, &["low@@GLIBC_2.2.5"]).is_err_and(|e| e.contains("low at 0x800")));
        let swapped = sym(&[(0x1020, "a"), (0x1000, "b"), (0x1040, "c")]);
        assert!(so_plan_errors(&swapped, plan, &[]).is_err_and(|e| e.contains("b at 0x1000 is before a")), "{:?}", so_plan_errors(&swapped, plan, &[]));
        let foreign = sym(&[(0x1000, "a"), (0x1020, "b"), (0x1060, "c"), (0x1038, "stray")]);
        assert!(so_plan_errors(&foreign, plan, &[]).is_err_and(|e| e.contains("stray at 0x1038 lies inside")), "{:?}", so_plan_errors(&foreign, plan, &[]));
        assert!(so_plan_errors("no tables", plan, &[]).is_err());
        // One list key, two functions (names that differ only in a `.llvm.<hash>` suffix): either order holds the plan.
        let keyed = "0\t.text.sorted.h00000.a\t16\ttrue\n0\t.text.sorted.h00001.d.llvm.1\t16\ttrue\n0\t.text.sorted.h00001.d.llvm.2\t16\ttrue\n0\t.text.sorted.h00002.e\t16\ttrue\n";
        assert_eq!(so_plan_errors(&sym(&[(0x1000, "a"), (0x1010, "d.llvm.2"), (0x1020, "d.llvm.1"), (0x1030, "e")]), keyed, &[]), Ok((4, 0)));
        let late = sym(&[(0x1000, "a"), (0x1010, "e"), (0x1020, "d.llvm.1"), (0x1030, "d.llvm.2")]);
        assert!(so_plan_errors(&late, keyed, &[]).is_err_and(|e| e.contains("e at 0x1010 is before d.llvm.2 at 0x1030")), "{:?}", so_plan_errors(&late, keyed, &[]));
        assert!(so_plan_errors(&sym(&[(0x1000, "other")]), plan, &[]).is_err_and(|e| e.contains("no member")));
    }

    /// XTASK-STALE-PRODUCTS (no spec clause: the product build's tooling): a program an earlier build of another
    /// tree left in the products directory (`old-tool-not-a-product`) is gone once a build starts there, and the manifest lint passes
    /// on what the build then makes; the other commands' directories and their files stay.
    #[test]
    fn a_product_build_leaves_no_earlier_product_for_the_manifest_lint() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("tree root").to_path_buf();
        if Command::new("python3").arg("-c").arg("pass").output().is_err() {
            println!("SKIPPED: no python3 to run tools/deb/manifest.py lint");
            return;
        }
        // What this tree's build makes: the products `cargo xtask so` wrote (the lint wants every shipped one).
        let real = root.join("target/niji");
        if !real.join("libc.so.6").is_file() {
            println!("SKIPPED: {} has no products (run `cargo xtask so` first)", real.display());
            return;
        }
        let mut made: Vec<String> = fs::read_dir(&real)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.') && !OTHER_COMMANDS.contains(&n.as_str()))
            .collect();
        made.sort();
        let dir = std::env::temp_dir().join(format!("xtask-stale-products-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for d in ["include/sys", "charmaps"].iter().chain(OTHER_COMMANDS) {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        // What an earlier build left: a program no step of this tree makes, a product this tree makes, a link,
        // a header, a charmap, the profile marker.
        for (f, text) in [("old-tool-not-a-product", "stale"), ("libc.so.6", "old"), ("include/sys/old.h", ""), ("charmaps/OLD-CHARMAP", ""), (".profile", "release\n")] {
            fs::write(dir.join(f), text).unwrap();
        }
        std::os::unix::fs::symlink("libc.so.6", dir.join("libold.so")).unwrap();
        for d in OTHER_COMMANDS {
            fs::write(dir.join(d).join("kept"), d).unwrap();
        }
        let cleared = begin_products(&dir).unwrap();
        // The build makes its products again (linked from the real ones, as tests/deb_manifest.rs does).
        for n in &made {
            // Each step replaces what it writes (a product or a directory of them), as the real steps do.
            let p = dir.join(n);
            let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
            std::os::unix::fs::symlink(real.join(n), &p).unwrap();
        }
        let o = Command::new("python3").arg(root.join("tools/deb/manifest.py")).arg("lint").arg("--products").arg(&dir).output().unwrap();
        let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(o.status.success() && out.starts_with("manifest: OK"), "manifest lint on the products after the build started:\n{out}");
        assert_eq!(dropped_products(&dir, &cleared), ["libold.so", "old-tool-not-a-product"], "cleared: {cleared:?}");
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let mut want: Vec<String> = OTHER_COMMANDS.iter().map(|d| d.to_string()).chain(made).collect();
        want.sort();
        assert_eq!(left, want, "only this build's products and the other commands' directories");
        for d in OTHER_COMMANDS {
            assert_eq!(fs::read_to_string(dir.join(d).join("kept")).unwrap(), *d, "{d}/ is another command's and stays");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// LIBC-SELF-BIND (no spec clause: the build of libc.so.6, D-27.76): `readelf -rW` and `--dyn-syms -W` rows
    /// of a linked library. References to the malloc family, to the object's data and to names it does not
    /// define pass; a reference to any other function it defines (FUNC or IFUNC) is reported by name, and a
    /// table with no data reference left (data bound at link time too) is reported.
    #[test]
    fn libc_self_binding_keeps_only_the_malloc_family_and_data_symbolic() {
        let syms = "Symbol table '.dynsym' contains 6 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND _Unwind_Resume@GCC_3.0\n     2: 0000000000040000    10 FUNC    GLOBAL DEFAULT   12 malloc@@GLIBC_2.2.5\n     3: 0000000000200000     8 OBJECT  GLOBAL DEFAULT   24 stdout@@GLIBC_2.2.5\n     4: 0000000000041000    10 FUNC    GLOBAL DEFAULT   12 memcmp@@GLIBC_2.2.5\n     5: 0000000000042000    10 IFUNC   GLOBAL DEFAULT   12 strlen@@GLIBC_2.2.5\n";
        let head = "Relocation section '.rela.dyn' at offset 0x1000 contains 4 entries:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n000000000020f000  0000000000000008 R_X86_64_RELATIVE                         41000\n";
        let good = format!("{head}000000000020f008  0000000300000006 R_X86_64_GLOB_DAT      0000000000200000 stdout@@GLIBC_2.2.5 + 0\n000000000020f010  0000000200000006 R_X86_64_GLOB_DAT      0000000000040000 malloc@@GLIBC_2.2.5 + 0\n000000000020f018  0000000100000007 R_X86_64_JUMP_SLOT     0000000000000000 _Unwind_Resume@GCC_3.0 + 0\n");
        assert_eq!(self_binding_errors(&good, syms), Ok(3));
        let func = format!("{good}000000000020f020  0000000400000007 R_X86_64_JUMP_SLOT     0000000000041000 memcmp@@GLIBC_2.2.5 + 0\n");
        assert!(self_binding_errors(&func, syms).is_err_and(|e| e.contains("1 functions") && e.contains("memcmp")));
        let ifunc = format!("{good}000000000020f020  0000000500000006 R_X86_64_GLOB_DAT      0000000000042000 strlen@@GLIBC_2.2.5 + 0\n");
        assert!(self_binding_errors(&ifunc, syms).is_err_and(|e| e.contains("strlen")));
        let no_data = good.replace("stdout@@GLIBC_2.2.5 + 0", "_Unwind_Resume@GCC_3.0 + 0");
        assert!(self_binding_errors(&no_data, syms).is_err_and(|e| e.contains("COPY")));
        assert!(LIBC_PREEMPTIBLE.iter().all(|n| libc_dynamic_list().contains(&format!("  {n};\n"))));
    }

    /// VALGRIND-LDSO-SYMBOLS (no spec clause: the build of the interpreter; valgrind's must-be-redirected
    /// names): `readelf -sW` rows of a linked interpreter. The good table passes; a missing name, an
    /// export, a non-function, or an alias away from its target is each reported.
    #[test]
    fn ld_tool_names() {
        let dynsym = "Symbol table '.dynsym' contains 2 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000030000    10 FUNC    GLOBAL DEFAULT    1 __tls_get_addr@@GLIBC_2.3\n";
        let good = format!("{dynsym}\nSymbol table '.symtab' contains 3 entries:\n   447: 000000000004ff40   966 FUNC    LOCAL  DEFAULT    1 niji_machine_strlen\n   655: 000000000004ff40   966 FUNC    LOCAL  DEFAULT    1 strlen\n   264: 0000000000053e50    23 FUNC    LOCAL  DEFAULT    1 niji_machine_ld_strcmp\n   265: 0000000000053e50    23 FUNC    LOCAL  DEFAULT    1 strcmp\n");
        assert_eq!(tool_names_errors(&good), Ok(()));
        let no_strcmp = good.replace(" strcmp\n", " strcmq\n");
        assert!(tool_names_errors(&no_strcmp).unwrap_err().contains("no strcmp in .symtab"));
        let exported = good.replace("__tls_get_addr@@GLIBC_2.3", "strcmp");
        assert!(tool_names_errors(&exported).unwrap_err().contains("strcmp is in .dynsym"));
        let object = good.replace("23 FUNC    LOCAL  DEFAULT    1 strcmp", "23 OBJECT  LOCAL  DEFAULT    1 strcmp");
        assert!(tool_names_errors(&object).unwrap_err().contains("strcmp is OBJECT LOCAL"));
        let moved = good.replace("000000000004ff40   966 FUNC    LOCAL  DEFAULT    1 strlen", "000000000004ff50   966 FUNC    LOCAL  DEFAULT    1 strlen");
        assert!(tool_names_errors(&moved).unwrap_err().contains("strlen at 000000000004ff50, not at niji_machine_strlen's"));
        let zero_size = good.replace("966 FUNC    LOCAL  DEFAULT    1 strlen", "0 FUNC    LOCAL  DEFAULT    1 strlen");
        assert!(tool_names_errors(&zero_size).unwrap_err().contains("strlen has size 0"));
    }

    /// VALGRIND-LOADER-VIEW (no spec clause: the build of libc.so.6; the `.symtab` names tools match):
    /// `readelf --dyn-syms -W` rows. A function default with a compat version beside it gets its
    /// `name@@VERSION` alias at the default's value; a default alone, a data object and an undefined
    /// reference get none.
    #[test]
    fn versioned_defaults_of_compat_functions() {
        let dynsym = "Symbol table '.dynsym' contains 8 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     0: 0000000000000000     0 NOTYPE  LOCAL  DEFAULT  UND \n     1: 0000000000090000   300 FUNC    GLOBAL DEFAULT   13 pthread_create@@GLIBC_2.34\n     2: 0000000000090400     5 FUNC    GLOBAL DEFAULT   13 pthread_create@GLIBC_2.2.5\n     3: 0000000000090500   100 FUNC    GLOBAL DEFAULT   13 pthread_join@@GLIBC_2.34\n     4: 0000000000091000    40 OBJECT  GLOBAL DEFAULT   20 sys_thing@@GLIBC_2.4\n     5: 0000000000091100    40 OBJECT  GLOBAL DEFAULT   20 sys_thing@GLIBC_2.2.5\n     6: 0000000000092000    40 IFUNC   GLOBAL DEFAULT   13 memcpy@@GLIBC_2.14\n     7: 0000000000092100    40 FUNC    GLOBAL DEFAULT   13 memcpy@GLIBC_2.2.5\n     8: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND abort@GLIBC_2.2.5\n";
        let want = vec![
            ("memcpy@@GLIBC_2.14".to_string(), "memcpy".to_string(), 0x92000),
            ("pthread_create@@GLIBC_2.34".to_string(), "pthread_create".to_string(), 0x90000),
        ];
        assert_eq!(versioned_default_aliases(dynsym), want);
    }

    /// A little ELF64 image: one loaded segment over the first 0x100 bytes (the headers and a text
    /// pattern), then `.strtab`, `.symtab` of `syms` (name, st_info, section, value, size) and the
    /// section headers (null, `.symtab`, `.strtab`).
    fn tiny_elf(syms: &[(&str, u8, u16, u64, u64)]) -> Vec<u8> {
        let mut b = vec![0u8; 0x100];
        b[..6].copy_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1]);
        b[0x20..0x28].copy_from_slice(&0x40u64.to_le_bytes());
        b[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
        b[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());
        b[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        b[0x3c..0x3e].copy_from_slice(&3u16.to_le_bytes());
        b[0x40..0x44].copy_from_slice(&1u32.to_le_bytes());
        b[0x60..0x68].copy_from_slice(&0x100u64.to_le_bytes());
        for (i, x) in b.iter_mut().enumerate().skip(0x78) {
            *x = i as u8;
        }
        let mut strtab = vec![0u8];
        let mut symtab = vec![0u8; 24];
        for (name, info, shndx, value, size) in syms {
            let at = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            symtab.extend_from_slice(&at.to_le_bytes());
            symtab.extend_from_slice(&[*info, 0]);
            symtab.extend_from_slice(&shndx.to_le_bytes());
            symtab.extend_from_slice(&value.to_le_bytes());
            symtab.extend_from_slice(&size.to_le_bytes());
        }
        let str_off = b.len();
        b.extend_from_slice(&strtab);
        b.resize(b.len().next_multiple_of(8), 0);
        let sym_off = b.len();
        b.extend_from_slice(&symtab);
        let shoff = b.len();
        b[0x28..0x30].copy_from_slice(&(shoff as u64).to_le_bytes());
        let mut sh = vec![0u8; 3 * 64];
        sh[64 + 4..64 + 8].copy_from_slice(&2u32.to_le_bytes());
        sh[64 + 0x18..64 + 0x20].copy_from_slice(&(sym_off as u64).to_le_bytes());
        sh[64 + 0x20..64 + 0x28].copy_from_slice(&(symtab.len() as u64).to_le_bytes());
        sh[64 + 0x28..64 + 0x2c].copy_from_slice(&2u32.to_le_bytes());
        sh[128 + 4..128 + 8].copy_from_slice(&3u32.to_le_bytes());
        sh[128 + 0x18..128 + 0x20].copy_from_slice(&(str_off as u64).to_le_bytes());
        sh[128 + 0x20..128 + 0x28].copy_from_slice(&(strtab.len() as u64).to_le_bytes());
        b.extend_from_slice(&sh);
        b
    }

    /// VALGRIND-LOADER-VIEW (no spec clause: the build of libc.so.6): an alias objcopy added (absolute,
    /// size 0) becomes a copy of its function's global entry (binding, type, section, value, size), not
    /// of a local symbol of the same name and value; a missing alias or function is refused.
    #[test]
    fn versioned_default_alias_copies_its_function() {
        let syms = [
            ("pthread_create", 0x02, 7, 0x9000, 1),
            ("pthread_create", 0x12, 5, 0x9000, 300),
            ("pthread_create@GLIBC_2.2.5", 0x12, 5, 0x9400, 5),
            ("pthread_create@@GLIBC_2.34", 0x10, 0xfff1, 0, 0),
        ];
        let mut elf = tiny_elf(&syms);
        let alias = [("pthread_create@@GLIBC_2.34".to_string(), "pthread_create".to_string(), 0x9000)];
        assert_eq!(copy_alias_entries(&mut elf, &alias), Ok(()));
        let e = symtab_entries(&elf).unwrap();
        let (a, f) = (&e[4], &e[2]);
        assert_eq!((a.1.as_slice(), a.2, a.3), (&b"pthread_create@@GLIBC_2.34"[..], 0x9000, 300));
        assert_eq!(elf[a.0 + 4..a.0 + 24], elf[f.0 + 4..f.0 + 24]);
        let mut elf = tiny_elf(&syms[..3]);
        assert!(copy_alias_entries(&mut elf, &alias).unwrap_err().contains("not once in .symtab"));
        let mut elf = tiny_elf(&[syms[0], syms[3]]);
        assert!(copy_alias_entries(&mut elf, &alias).unwrap_err().contains("no non-local pthread_create at 0x9000"));
    }

    /// VALGRIND-LOADER-VIEW (no spec clause: the build of libc.so.6): renaming in `.symtab` and moving
    /// the section headers leave the loaded bytes as they were, also when the loaded segment starts at
    /// file offset 0 and so covers the ELF header's section header fields (as libc.so.6's first does);
    /// a changed byte inside the loaded segment, or a changed program header, is reported.
    #[test]
    fn loaded_bytes_compare_only_what_is_loaded() {
        let elf = tiny_elf(&[("f", 0x12, 5, 0x90, 4)]);
        let mut renamed = elf.clone();
        let n = renamed.len();
        renamed[0x100 + 1] = b'g';
        renamed[0x28] ^= 8;
        renamed[n - 1] = 1;
        assert_eq!(loaded_bytes_errors(&elf, &renamed), Ok(()));
        let mut text = elf.clone();
        text[0xf0] ^= 1;
        assert!(loaded_bytes_errors(&elf, &text).unwrap_err().contains("file offset 0x0"));
        let mut phdr = elf.clone();
        phdr[0x60] ^= 1;
        assert_eq!(loaded_bytes_errors(&elf, &phdr), Err("the program headers differ".into()));
    }

    /// VALGRIND-STRING-REDIRECT (no spec clause: the build of libc.so.6; GitHub #13, memcheck's string
    /// replacements): `readelf -sW` rows in the shape of a linked libc.so.6. The good table passes; an export
    /// of size 0, a kernel without its name, and a name valgrind moves off the kernel's start (a longer
    /// symbol sharing the start of a shorter one) are each reported.
    #[test]
    fn valgrind_string_names_resolve_to_the_bodies() {
        let good = "Symbol table '.dynsym' contains 3 entries:\n\
            \x20  10: 0000000000039980  2149 FUNC    GLOBAL DEFAULT    9 strcmp@@GLIBC_2.2.5\n\
            \x20  11: 0000000000050000    18 FUNC    GLOBAL DEFAULT    9 strlen@@GLIBC_2.2.5\n\
            \x20  12: 0000000000051080  1953 FUNC    GLOBAL DEFAULT    9 memchr@@GLIBC_2.2.5\n\
            Symbol table '.symtab' contains 9 entries:\n\
            \x20  20: 0000000000039980  2149 FUNC    LOCAL  DEFAULT    9 niji_machine_strcmp\n\
            \x20  21: 0000000000039980  2149 FUNC    GLOBAL DEFAULT    9 strcmp\n\
            \x20  22: 0000000000050000    18 FUNC    GLOBAL DEFAULT    9 strlen\n\
            \x20  23: 0000000000031dc0   966 FUNC    LOCAL  DEFAULT    9 niji_machine_strlen\n\
            \x20  24: 0000000000031dc0   966 FUNC    LOCAL  DEFAULT    9 __GI_strlen\n\
            \x20  25: 0000000000051080  1953 FUNC    GLOBAL DEFAULT    9 memchr\n\
            \x20  26: 0000000000051091  1936 FUNC    LOCAL  DEFAULT    9 niji_machine_memchr\n\
            \x20  27: 0000000000051091  1936 FUNC    LOCAL  DEFAULT    9 __GI_memchr\n\
            \x20  28: 0000000000060000   100 FUNC    LOCAL  DEFAULT    9 niji_machine_strnlen\n\
            \x20  29: 0000000000060000   100 FUNC    LOCAL  DEFAULT    9 __GI_strnlen\n\
            \x20  30: 0000000000061000   100 FUNC    LOCAL  DEFAULT    9 niji_machine_rawmemchr\n\
            \x20  31: 0000000000061000   100 FUNC    LOCAL  DEFAULT    9 __GI___rawmemchr\n";
        assert_eq!(valgrind_string_names_errors(good), Ok(()));
        let size0 = good.replace("2149 FUNC    GLOBAL DEFAULT    9 strcmp\n", "   0 FUNC    GLOBAL DEFAULT    9 strcmp\n");
        assert!(valgrind_string_names_errors(&size0).unwrap_err().contains("strcmp (exported at 39980)"));
        let unnamed = good.replace(" __GI_strlen\n", " __GI_strlem\n");
        assert!(valgrind_string_names_errors(&unnamed).unwrap_err().contains("niji_machine_strlen (at 31dc0) does not carry __GI_strlen"));
        let moved = good.replace("1936 FUNC    LOCAL  DEFAULT    9 __GI_memchr", "1940 FUNC    LOCAL  DEFAULT    9 __GI_memchr");
        assert!(valgrind_string_names_errors(&moved).unwrap_err().contains("niji_machine_memchr (at 51091) does not carry __GI_memchr"));
        // Valgrind's view: the entry symbol is cut at the kernel's start; the kernel's names stay together.
        let view = valgrind_symbols(vec![(0x80, 1953, vec!["memchr".into()]), (0x91, 1936, vec!["k".into()]), (0x91, 1936, vec!["a".into()])]);
        assert_eq!(view, vec![(0x80, 0x11, vec!["memchr".to_string()]), (0x91, 1936, vec!["k".to_string(), "a".to_string()])]);
    }

    /// LAYOUT-LDSO-WINDOW (no spec clause: the build of the interpreter): member names as rustc writes them
    /// (a fast-profile interpreter archive, 16 units). A crate in units 1.. is reported, two-digit unit
    /// numbers included; unit 0 of every crate, the allocator shim, the C objects and the prebuilt
    /// `compiler_builtins` object are not, nor (a constructed name, for the prefix rule) a unit object
    /// some other build wrote.
    #[test]
    fn interpreter_archive_units_beyond_the_first_are_reported() {
        let one = "csys_0.o\n45c91108d938afe8-ucmpti2.o\n\
            ld_so-a1b2c3d4e5f60718.c26v8dzsdn4j9tn3iv73ubmlb.rcgu.o\n\
            ld_so-a1b2c3d4e5f60718.core-1d288395a3394ed3.core.efd5e57aef94d71e-cgu.0.rcgu.o.rcgu.o\n\
            ld_so-a1b2c3d4e5f60718.ld_so.703c93925344c515-cgu.0.rcgu.o\n\
            ld_so-a1b2c3d4e5f60718.niji-435adf0fa956650f.niji.bc4ae866f3bb43a4-cgu.00.rcgu.o.rcgu.o\n\
            compiler_builtins-0a1b2c3d4e5f6071.compiler_builtins.9f8e7d6c5b4a3921-cgu.117.rcgu.o\n";
        assert!(split_unit_members(one).is_empty(), "{:?}", split_unit_members(one));
        let split = format!(
            "{one}ld_so-a1b2c3d4e5f60718.ld_so.703c93925344c515-cgu.1.rcgu.o\n\
             ld_so-a1b2c3d4e5f60718.niji-435adf0fa956650f.niji.bc4ae866f3bb43a4-cgu.15.rcgu.o.rcgu.o\n"
        );
        assert_eq!(
            split_unit_members(&split),
            ["ld_so-a1b2c3d4e5f60718.ld_so.703c93925344c515-cgu.1.rcgu.o", "ld_so-a1b2c3d4e5f60718.niji-435adf0fa956650f.niji.bc4ae866f3bb43a4-cgu.15.rcgu.o.rcgu.o"]
        );
    }

    /// UTIL-5 (no spec clause: the build of getconf's name table): each name takes the kind and number of its
    /// constant, in file order; a constant the library does not answer for, a repeated name or a bad `listed` cell
    /// stops the build.
    #[test]
    fn getconf_names_join_the_two_tables() {
        let sc = "kind\tname\tnumber\tvalue\terrno\tvaries\nsc\t_SC_ARG_MAX\t0\t1\t0\t0\ncs\t_CS_PATH\t0\t/bin\t0\t0\npc:/\t_PC_LINK_MAX\t0\t8\t0\t0\npc:/\t_PC_NAME_MAX\t3\t255\t0\t0\n";
        let gc = "name\tconstant\tlisted\tprint\nNAME_MAX\t_PC_NAME_MAX\tyes\tsigned\nARG_MAX\t_SC_ARG_MAX\tyes\tunsigned\nCS_PATH\t_CS_PATH\tno\tsigned\n";
        let t = getconf_names(sc, gc).unwrap();
        let rows: Vec<&str> = t.lines().filter(|l| l.starts_with("    {")).collect();
        assert_eq!(rows, ["    {\"NAME_MAX\", PC, 1, 0, 3},", "    {\"ARG_MAX\", SC, 1, 1, 0},", "    {\"CS_PATH\", CS, 0, 0, 0},"]);
        assert!(getconf_names(sc, "h\nX\t_SC_NOPE\tyes\tsigned\n").unwrap_err().contains("not in sysconf.tsv"));
        assert!(getconf_names(sc, "h\nX\t_SC_ARG_MAX\tyes\tsigned\nX\t_CS_PATH\tno\tsigned\n").unwrap_err().contains("repeated"));
        assert!(getconf_names(sc, "h\nX\t_SC_ARG_MAX\tmaybe\tsigned\n").unwrap_err().contains("not yes or no"));
    }

    #[test]
    fn the_group_end_is_found_with_its_alignment() {
        // LAYOUT-WINDOW-BINS-5 (no spec clause: build tooling): the start object's group-end section is
        // read from readelf's last column; another section's alignment or a missing one is not taken.
        let ok = "  [ 7] .data.rel.ro.local PROGBITS 0000000000000000 000040 000000 00  WA  0   0 65536\n  [ 8] .text.sorted.h9z.niji_group_end PROGBITS 0000000000000000 000040 000000 00  AX  0   0 65536\n";
        assert_eq!(group_end_align(ok), Some(crate::bins::BIN));
        let low = "  [ 8] .text.sorted.h9z.niji_group_end PROGBITS 0000000000000000 000040 000000 00  AX  0   0 1\n";
        assert_eq!(group_end_align(low), Some(1));
        assert_eq!(group_end_align("  [ 7] .data.rel.ro.local PROGBITS 0 40 0 00 WA 0 0 65536\n"), None);
    }

    /// readelf's text of a good start object (CRT-START-FILES): sections, notes, symbols, `_start`'s bytes.
    const START_SECS: &str = "  [Nr] Name Type Address Off Size ES Flg Lk Inf Al\n  [ 1] .note.gnu.property NOTE 0000000000000000 000040 000030 00   A  0   0  8\n  [ 3] .data PROGBITS 0000000000000000 000080 000004 00  WA  0   0  1\n  [ 6] .text.startup._start PROGBITS 0000000000000000 0000c0 000026 00  AX  0   0 64\n";
    const START_NOTES: &str = "  GNU                  0x00000020\tNT_GNU_PROPERTY_TYPE_0\t      Properties: x86 feature: IBT, SHSTK, x86 ISA needed: x86-64-baseline\n  GNU                  0x00000010\tNT_GNU_ABI_TAG (ABI version tag)\t    OS: Linux, ABI: 3.2.0\n";
    const START_SYMS: &str = "     3: 0000000000000000    38 FUNC    GLOBAL DEFAULT    6 _start\n     4: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT    3 __data_start\n     5: 0000000000000000     0 NOTYPE  WEAK   DEFAULT    3 data_start\n     6: 0000000000000000     4 OBJECT  GLOBAL DEFAULT    4 _IO_stdin_used\n     7: 0000000000000000     0 NOTYPE  GLOBAL HIDDEN     5 niji_eh_frame_start\n     8: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND main\n";
    const START_CODE: &str = "Hex dump of section '.text.startup._start':\n  0x00000000 f30f1efa 31ed4989 d15e4889 e24883e4 ....1.I..^H..H..\n";

    #[test]
    fn start_file_check_names_each_missing_or_extra_piece() {
        // CRT-START-FILES (GitHub #27; x86-64 psABI program properties, LSB ABI note tag; no spec clause: product
        // checks): the good object passes; each defect is named.
        assert_eq!(start_file_errors(START_SECS, START_NOTES, START_SYMS, START_CODE), Vec::<String>::new());
        let wide = format!("{START_SECS}  [ 7] .rodata1 PROGBITS 0000000000000000 010000 000000 00   A  0   0 65536\n");
        assert_eq!(start_file_errors(&wide, START_NOTES, START_SYMS, START_CODE), ["section .rodata1 aligned to 65536 (at most 64)"]);
        let no_prop = START_NOTES.replace("IBT, SHSTK, ", "");
        assert!(start_file_errors(START_SECS, &no_prop, START_SYMS, START_CODE)[0].contains("no .note.gnu.property"));
        let no_tag = START_NOTES.lines().next().unwrap();
        assert_eq!(start_file_errors(START_SECS, no_tag, START_SYMS, START_CODE), ["no .note.ABI-tag (Linux, 3.2.0)"]);
        assert_eq!(start_file_errors(START_SECS, START_NOTES, START_SYMS, &START_CODE.replace("f30f1efa ", "")), ["_start does not begin with endbr64"]);
        let strong = START_SYMS.replace("WEAK   DEFAULT    3 data_start", "GLOBAL DEFAULT    3 data_start");
        assert_eq!(start_file_errors(START_SECS, START_NOTES, &strong, START_CODE), ["no weak data_start in .data"]);
        let elsewhere = START_SYMS.replace("DEFAULT    3 __data_start", "DEFAULT    4 __data_start");
        assert_eq!(start_file_errors(START_SECS, START_NOTES, &elsewhere, START_CODE), ["no global __data_start in .data"]);
        let wide_io = START_SYMS.replace("    4 OBJECT", "    8 OBJECT");
        assert_eq!(start_file_errors(START_SECS, START_NOTES, &wide_io, START_CODE), ["no global 4-byte object _IO_stdin_used"]);
        let extra = START_SYMS.replace("GLOBAL HIDDEN     5 niji_eh_frame_start", "GLOBAL DEFAULT    5 niji_eh_frame_start");
        assert_eq!(start_file_errors(START_SECS, START_NOTES, &extra, START_CODE), ["exports niji_eh_frame_start"]);
    }

    #[test]
    fn start_files_and_static_anchors_assemble_as_checked() {
        // CRT-START-FILES (GitHub #27; no spec clause: product checks): the shipped sources, assembled as
        // `cargo xtask so` assembles them, pass the start-file check (crt1/Scrt1, rcrt1, gcrt1, grcrt1, crti and
        // crtn carry the property note), and each static anchor holds the group end and its start symbol, weak.
        if ["cc", "readelf"].iter().any(|t| Command::new(t).arg("--version").output().is_err()) {
            println!("skipped: no cc or readelf");
            return;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = Dir(std::env::temp_dir().join(format!("niji-start-files-{}", std::process::id())));
        fs::create_dir_all(&dir.0).unwrap();
        let asm = |src: &str, defs: &[&str], out: &str| {
            let o = dir.0.join(out);
            let st = Command::new("cc").arg("-c").args(defs).arg(root.join(src)).arg("-o").arg(&o).status().unwrap();
            assert!(st.success(), "cc -c {src} {defs:?}");
            o
        };
        let entry = "csys/src/machine/entry.S";
        for (src, defs, out) in [(entry, &[][..], "crt1.o"), (entry, &["-DNIJI_STATIC_PIE"][..], "rcrt1.o"), ("csys/start/gcrt1.S", &[][..], "gcrt1.o"), ("csys/start/gcrt1.S", &["-DNIJI_STATIC_PIE"][..], "grcrt1.o")] {
            assert_eq!(check_start_file(&asm(src, defs, out)), Ok(()), "{out}");
        }
        for name in ["crti", "crtn"] {
            let o = asm(&format!("csys/start/{name}.S"), &[], &format!("{name}.o"));
            let notes = String::from_utf8_lossy(&Command::new("readelf").arg("-nW").arg(&o).output().unwrap().stdout).into_owned();
            assert!(notes.contains("x86 feature: IBT, SHSTK") && notes.contains("x86-64-baseline"), "{name}.o: {notes}");
        }
        for (name, sym, pie) in STATIC_ANCHORS {
            let target = format!("-DNIJI_START_TARGET={OWN_PREFIX}{sym}");
            let routed = format!("-DNIJI_REALLOC_ROUTED={REALLOC_ROUTED_VALUE}");
            let defs: Vec<&str> = [Some("-DNIJI_STATIC_ANCHOR"), Some(target.as_str()), Some(routed.as_str()), pie.then_some("-DNIJI_STATIC_PIE")].into_iter().flatten().collect();
            let o = asm(entry, &defs, name);
            assert_eq!(check_group_end(&o), Ok(()), "{name}");
            let syms = String::from_utf8_lossy(&Command::new("readelf").arg("-sW").arg(&o).output().unwrap().stdout).into_owned();
            let defined: Vec<(&str, &str, &str)> = syms.lines().filter_map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
                [_, value, _, _, bind, _, ndx, n] if ndx != "UND" && matches!(bind, "GLOBAL" | "WEAK") => Some((n, bind, value)),
                _ => None,
            }).collect();
            let (marker, start): (Vec<_>, Vec<_>) = defined.into_iter().partition(|d| d.0 == REALLOC_OWN_NAME);
            assert_eq!(start.iter().map(|d| (d.0, d.1)).collect::<Vec<_>>(), [(sym, "WEAK")], "{name}: defines its start symbol, weak");
            // D-X.225: the routing marker's fallback, weak and all ones (routed), for a program defining realloc.
            let all_ones = format!("{:016x}", REALLOC_ROUTED_VALUE as u64);
            assert_eq!(marker, [(REALLOC_OWN_NAME, "WEAK", all_ones.as_str())], "{name}: the routing marker's fallback");
            assert_eq!(all_ones, "ffffffffffffffff", "REALLOC_ROUTED_VALUE is the routed state, all ones");
            assert!(syms.contains(&format!("UND {OWN_PREFIX}{sym}")), "{name}: jumps to {OWN_PREFIX}{sym}");
        }
    }

    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// No spec clause (product build tooling, LDSO-TRACE-PREFIX): the configuration paths the interpreter trace
    /// redirects are the paths the loader opens: for the prefix this crate was compiled with, each equals what
    /// `niji_ld::search::prefixed` builds; the system and coexist prefixes give `/etc/...` and `<prefix>/etc/...`.
    #[test]
    fn ldso_trace_redirects_the_paths_the_loader_opens() {
        let paths = ldso_config_paths(niji_ld::search::PREFIX);
        assert_eq!(paths.len(), niji_ld::search::CONFIG_FILES.len());
        for (p, f) in paths.iter().zip(niji_ld::search::CONFIG_FILES) {
            let mut b = niji_ld::search::PathBuf::default();
            assert!(niji_ld::search::prefixed(f, &mut b));
            assert_eq!(p.as_bytes(), b.as_bytes(), "the trace redirects another path than the loader opens");
        }
        assert_eq!(ldso_config_paths("/"), ["/etc/ld.so.preload", "/etc/ld.so.cache"]);
        assert_eq!(ldso_config_paths("/usr/lib/niji/"), ["/usr/lib/niji/etc/ld.so.preload", "/usr/lib/niji/etc/ld.so.cache"]);
    }

    /// No spec clause (product build tooling, LDSO-TRACE-PREFIX): the prefixed trace matches the products' own when
    /// both run the same functions in the same order, whatever ThinLTO's `.llvm.<n>` suffix on a promoted function
    /// (a hash of its module, which the compiled-in prefix changes). Another function, another order, a missing
    /// name, another crate disambiguator or a `.llvm.` without digits is a difference, reported as traced.
    #[test]
    fn ldso_trace_compares_functions_not_thinlto_suffixes() {
        let f = |name: &str| format!("_start\n_RNvMs1_NtCs6LFamp2kJN_7niji_ld7symbolsNtB5_6Object9{name}\nexit\n");
        let own = f("lookup_in.llvm.18142375468484170381");
        assert_eq!(trace_difference("true", "/usr/lib/niji", &own, &f("lookup_in.llvm.2663032009440432103")), None);
        let e = trace_difference("true", "/usr/lib/niji", &own, &f("lookup_at.llvm.2663032009440432103")).unwrap();
        assert!(e.contains("first difference at line 2") && e.contains("lookup_at.llvm.2663032009440432103"), "{e}");
        let swapped = "_start\nexit\n_RNvMs1_NtCs6LFamp2kJN_7niji_ld7symbolsNtB5_6Object9lookup_in.llvm.1\n";
        assert!(trace_difference("true", "/p", &own, swapped).is_some(), "another order");
        assert!(trace_difference("true", "/p", &own, "_start\n").is_some(), "missing names");
        assert!(trace_difference("true", "/p", &own, &own.replace("Cs6LFamp2kJN_", "Cs7LFamp2kJN_")).is_some(), "another crate");
        assert!(trace_difference("true", "/p", "f.llvm.x\n", "f.llvm.y\n").is_some(), "a `.llvm.` without digits is part of the name");
    }

    /// No spec clause (product build tooling, XTASK-SO-NOCHANGE-PROFILE): the product builds that share a cargo target
    /// directory build with the same flags and the same environment, so that none rebuilds another's dependencies
    /// when nothing changed; the interpreter's own flags give it a directory of its own; every build sets the tag;
    /// and each build's archive is read from its own directory.
    /// ICONV-CJK-STARTUP-2 (no spec clause: the product build's own check): the prefixed trace runs only over
    /// products of this tree. A C library holding the tree's tag passes; one holding another tree's tag, a tag
    /// the wanted one only begins (no terminating zero), or no tag at all is reported as not built from this tree.
    #[test]
    fn ldso_trace_takes_only_products_of_this_tree() {
        let lib = |t: &[u8]| [b"\x7fELF....".as_slice(), niji_ld::start::private::TAG_PREFIX, t, b"\0\0\0rest"].concat();
        assert!(carries_tag(&lib(b"src-0123456789abcdef"), "src-0123456789abcdef"));
        assert!(!carries_tag(&lib(b"src-fedcba9876543210"), "src-0123456789abcdef"), "another tree's tag");
        assert!(!carries_tag(&lib(b"src-0123456789abcdef0"), "src-0123456789abcdef"), "a longer tag");
        assert!(!carries_tag(b"\x7fELF no tag here", "src-0123456789abcdef"), "no tag");
        let dir = std::env::temp_dir().join(format!("niji-tag-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let so = dir.join("libc.so.6");
        fs::write(&so, lib(b"src-fedcba9876543210")).unwrap();
        let e = products_of_this_tree(&so, "src-0123456789abcdef").unwrap_err();
        assert!(e.contains("not built from this tree") && e.contains("cargo xtask so"), "{e}");
        fs::write(&so, lib(b"src-0123456789abcdef")).unwrap();
        assert_eq!(products_of_this_tree(&so, "src-0123456789abcdef"), Ok(()));
        // #7456: the native runner's interpreter (`build_native_ld`) refuses another tree's products before it
        // builds anything, with the same message.
        let tree = dir.join("tree");
        fs::create_dir_all(tree.join("target/niji")).unwrap();
        fs::write(tree.join("target/niji/.profile"), "fast").unwrap();
        fs::write(tree.join("target/niji/libc.so.6"), lib(b"src-fedcba9876543210")).unwrap();
        let e = build_native_ld(&tree, "/opt/niji", &dir.join("ld.so")).unwrap_err();
        assert!(e.contains("not built from this tree") && e.contains("cargo xtask so"), "{e}");
        assert!(!tree.join("target/product").exists(), "build_native_ld built before it checked the products' tag");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// BUILD-TAG-NARROW (no spec clause: the products' build tag, D-27.22, D-27.100): the object `so` links into the
    /// products defines `__niji_build_tag`, global, [`TAG_LEN`](niji_ld::start::private::TAG_LEN) bytes, alone in the
    /// section asked for, holding this build's tag as the loader compares it; [`check_products_tag`] passes a
    /// `libc.so.6` and an interpreter that both carry this build's tag and fails a pair where either carries another
    /// (a mixed build) or none.
    #[test]
    fn the_tag_object_holds_this_builds_tag_and_both_products_must_carry_it() {
        use niji_ld::arch::Arch as _;
        if ["cc", "readelf"].iter().any(|t| Command::new(t).arg("--version").output().is_err()) {
            println!("skipped: no cc or readelf");
            return;
        }
        let dir = Dir(std::env::temp_dir().join(format!("niji-tag-object-{}", std::process::id())));
        fs::create_dir_all(&dir.0).unwrap();
        let id = "src-0123456789abcdef";
        let o = tag_object("cc", &dir.0, "t", ".rodata1", id).unwrap();
        let readelf = |opt: &str| String::from_utf8_lossy(&Command::new("readelf").arg(opt).arg(&o).output().unwrap().stdout).into_owned();
        // `readelf -sW`: Num: Value Size Type Bind Vis Ndx Name.
        let syms = readelf("-sW");
        let sym: Vec<&str> = syms.lines().find(|l| l.ends_with(" __niji_build_tag")).expect("the object defines __niji_build_tag").split_whitespace().collect();
        assert_eq!((sym[1], sym[2], sym[3], sym[4]), ("0000000000000000", "64", "OBJECT", "GLOBAL"), "{syms}");
        // `readelf -SW`: [Nr] Name Type Address Off Size ...
        let secs = readelf("-SW");
        let sec = secs.lines().find_map(|l| {
            let (n, rest) = l.trim_start().strip_prefix('[')?.split_once(']')?;
            (n.trim() == sym[6]).then(|| rest.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
        });
        let sec = sec.unwrap_or_else(|| panic!("no section {}: {secs}", sym[6]));
        assert_eq!((sec[0].as_str(), sec[4].as_str()), (".rodata1", "000040"), "{secs}");
        assert!(carries_tag(&fs::read(&o).unwrap(), id), "the object does not hold the tag {id}");
        let product = |t: &[u8]| [b"\x7fELF....".as_slice(), &niji_ld::start::private::tag(std::str::from_utf8(t).unwrap()), b"rest"].concat();
        let both = |libc: &[u8], ld: &[u8]| {
            fs::write(dir.0.join("libc.so.6"), product(libc)).unwrap();
            fs::write(dir.0.join(niji_ld::arch::Native::INTERP), product(ld)).unwrap();
            check_products_tag(&dir.0, id)
        };
        assert_eq!(both(id.as_bytes(), id.as_bytes()), Ok(()));
        let other = b"src-fedcba9876543210";
        assert!(both(other, id.as_bytes()).is_err_and(|e| e.contains("libc.so.6") && e.contains("does not carry")), "libc.so.6 of another build");
        assert!(both(id.as_bytes(), other).is_err_and(|e| e.contains(niji_ld::arch::Native::INTERP) && e.contains("does not carry")), "an interpreter of another build");
        fs::remove_file(dir.0.join("libc.so.6")).unwrap();
        assert!(check_products_tag(&dir.0, id).is_err(), "no libc.so.6");
    }

    #[test]
    fn a_fixed_tag_replaces_the_source_hash_and_only_a_fixed_one() {
        // no spec clause (PLANTS-BUILD-2): a plants run's constant tag is the tag, whatever the sources; without one (or an
        // empty one) the tag is the hash of the sources, which changes with a source byte
        let root = std::env::temp_dir().join(format!("xtask-so-tag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("crates/libc-so/src")).unwrap();
        fs::write(root.join("Cargo.lock"), "lock").unwrap();
        fs::write(root.join("crates/libc-so/Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        fs::write(root.join("crates/libc-so/src/a.rs"), "one").unwrap();
        let hash = tag_or_hash(&root, None);
        assert!(hash.starts_with("src-") && hash.len() == "src-".len() + 16, "{hash}");
        assert_eq!(tag_or_hash(&root, Some("")), hash, "an empty variable is no tag");
        assert_eq!(tag_or_hash(&root, Some("plants-7")), "plants-7");
        fs::write(root.join("crates/libc-so/src/a.rs"), "two").unwrap();
        assert_ne!(tag_or_hash(&root, None), hash, "the hash follows the sources");
        assert_eq!(tag_or_hash(&root, Some("plants-7")), "plants-7", "the fixed tag does not");
        let _ = fs::remove_dir_all(&root);
    }

    /// A scratch workspace: the main manifest maps `dep` and `devonly` to `crates/`, the product crate `libc-so`
    /// depends on `dep` (workspace), `bdep` (path, build) and `tdep` (path, target table), `devonly` only as a
    /// dev-dependency; `tool` is no one's dependency.
    fn tag_tree(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("xtask-so-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["crates/libc-so/src", "crates/libc-so/tests", "crates/dep/src", "crates/dep/benches", "crates/dep/examples", "crates/bdep/src", "crates/tdep/src", "crates/devonly/src", "crates/tool/src", "csys/src", "include", "docs"] {
            fs::create_dir_all(root.join(d)).unwrap();
            fs::write(root.join(d).join("f.rs"), "0").unwrap();
        }
        fs::create_dir_all(root.join("spec/encoding")).unwrap();
        fs::write(root.join("spec/encoding/iconv-aliases.tsv"), "a\tb\n").unwrap();
        fs::write(root.join("spec/encoding/iconv-names.md"), "names").unwrap();
        fs::write(root.join("Cargo.toml"), "[workspace.dependencies]\ndep = { path = \"crates/dep\" }\ndevonly = { path = \"crates/devonly\" }\n").unwrap();
        fs::write(root.join("Cargo.lock"), "lock").unwrap();
        fs::write(root.join("crates/Cargo.lock"), "lock").unwrap();
        fs::write(
            root.join("crates/libc-so/Cargo.toml"),
            "[package]\nname = \"x\"\n[dependencies]\ndep = { workspace = true }\nreg = \"1\"\n[build-dependencies.bdep]\npath = \"../bdep\"\n[target.'cfg(unix)'.dependencies]\ntdep = { path = \"../tdep\", features = [\"a\"] }\n[dev-dependencies]\ndevonly = { workspace = true }\n",
        )
        .unwrap();
        fs::write(root.join("crates/dep/Cargo.toml"), "[package]\nname = \"dep\"\n[dev-dependencies]\ntool = { path = \"../tool\" }\n").unwrap();
        root
    }

    #[test]
    fn the_build_tag_follows_what_a_product_build_compiles_and_nothing_else() {
        // no spec clause (CI-INSTR-REBUILDS, D-27.78): an edit that no product build reads (a crate's tests, benches or
        // examples, a crate the products do not depend on or only as a dev-dependency, a file outside the product
        // directories) keeps the tag, so the release libraries are not rebuilt for it; an edit to any product input
        // (a dependency's source or manifest, a build or target dependency, csys, include, either lock, a data file a product source includes) changes it
        let root = tag_tree("tagset");
        let hash = source_hash_tag(&root);
        // the six product crates (the scratch tree has one manifest of them) and libc-so's dependencies
        let crates = ["bdep", "dep", "ld-so", "ldconfig-bin", "libc-so", "libm-so", "libresolv-so", "localedef-bin", "tdep"];
        assert_eq!(product_crates(&root), crates.map(String::from).into(), "the product crates");
        for f in ["crates/libc-so/tests/f.rs", "crates/dep/benches/f.rs", "crates/dep/examples/f.rs", "crates/devonly/src/f.rs", "crates/tool/src/f.rs", "docs/f.rs", "spec/encoding/iconv-names.md"] {
            fs::write(root.join(f), "edited").unwrap();
            assert_eq!(source_hash_tag(&root), hash, "{f} is no product input");
        }
        let mut seen = BTreeSet::from([hash]);
        for f in ["crates/dep/src/f.rs", "crates/bdep/src/f.rs", "crates/tdep/src/f.rs", "crates/libc-so/src/f.rs", "crates/dep/Cargo.toml", "csys/src/f.rs", "include/f.rs", "Cargo.lock", "crates/Cargo.lock", "spec/encoding/iconv-aliases.tsv"] {
            fs::write(root.join(f), format!("edited {f}")).unwrap();
            let t = source_hash_tag(&root);
            assert!(seen.insert(t), "{f} is a product input: the tag must change");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_product_build_that_reads_a_file_outside_the_tag_fails() {
        // no spec clause (CI-INSTR-REBUILDS, D-27.78): the check that holds the tag's file set to what the builds read:
        // a dep-info input outside the tag (a test file, a non-product crate) is named; inputs the tag covers, the
        // build's own output under target/ and files outside the workspace are not
        let root = tag_tree("tagcheck");
        let r = root.display();
        let ok = ["crates/dep/src/f.rs", "crates/libc-so/src/f.rs", "crates/dep/../dep/src/f.rs", "target/product/release/build/x/out/gen.rs", "csys", "spec/encoding/iconv-aliases.tsv"];
        let mut paths: Vec<std::path::PathBuf> = ok.iter().map(|f| root.join(f)).collect();
        paths.push("/opt/rust/lib/core/src/lib.rs".into());
        assert_eq!(missed_by_tag(&root, &paths), None, "{paths:?}");
        paths.push(root.join("crates/dep/tests/f.rs"));
        paths.push(root.join("crates/tool/src/f.rs"));
        paths.push(root.join("spec/encoding/iconv-names.md"));
        assert_eq!(missed_by_tag(&root, &paths).as_deref(), Some("crates/dep/tests/f.rs, crates/tool/src/f.rs, spec/encoding/iconv-names.md"));
        let text = format!("{r}/target/product/release/libc.a: {r}/crates/dep/src/f.rs {r}/crates/a\\ b.rs\n\n{r}/crates/dep/src/f.rs:\n");
        assert_eq!(depinfo_paths(&text), vec![root.join("crates/dep/src/f.rs"), root.join("crates/a b.rs")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ldconfig_and_localedef_share_one_boundary_build() {
        // no spec clause (PRODUCT-BUILD-BOUNDARY-ONCE): the two freestanding programs ask for the same niji-boundary
        // features, so cargo builds the crate once (one codegen unit) for both in their target directory
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let boundary = |b: &ProductBuild| fs::read_to_string(root.join(b.manifest)).unwrap().lines().find(|l| l.starts_with("niji-boundary = ")).map(str::to_string);
        assert_eq!(LDCONFIG_BUILD.subdir, LOCALEDEF_BUILD.subdir);
        assert!(boundary(&LOCALEDEF_BUILD).is_some());
        assert_eq!(boundary(&LDCONFIG_BUILD), boundary(&LOCALEDEF_BUILD), "ldconfig-bin and localedef-bin build niji-boundary with different features: one more build of it per product build");
    }

    #[test]
    fn boundarys_build_script_must_watch_what_it_compiles_and_no_more() {
        // no spec clause (PRODUCT-BUILD-BOUNDARY-ONCE): niji-boundary's build script watches csys/src and every
        // file its compiles read outside it (the compiler's dependency output), never all of csys/; the check
        // names a header left unwatched, a whole-csys/ watch and a missing csys/src watch; a run that left no
        // dependency output (an older script) is not checked
        let build = std::env::temp_dir().join(format!("niji-bwatch-{}", std::process::id()));
        let run = build.join("niji-boundary-0123abcd");
        fs::create_dir_all(run.join("out")).unwrap();
        fs::create_dir_all(build.join("niji-boundary-old/out")).unwrap();
        fs::write(build.join("niji-boundary-old/output"), "cargo:rerun-if-changed=/w/crates/boundary/../../csys\n").unwrap();
        let (src, hdr, sys) = ("/w/crates/boundary/../../csys/src/sys/a.c", "/w/crates/boundary/../../csys/include/niji_sys.h", "/usr/lib/gcc/x/13/include/std\\ def.h");
        fs::write(run.join("out/csys_0.d"), format!("/w/t/out/csys_0.o: {src} \\\n {hdr} \\\n {sys}\n")).unwrap();
        assert_eq!(depfile_paths(&fs::read_to_string(run.join("out/csys_0.d")).unwrap()), [src, hdr, "/usr/lib/gcc/x/13/include/std def.h"].map(PathBuf::from));
        let watch = |lines: &[&str]| fs::write(run.join("output"), lines.iter().map(|l| format!("cargo:rerun-if-changed={l}\n")).collect::<String>()).unwrap();
        let (dir, sys) = ("/w/crates/boundary/../../csys/src", "/usr/lib/gcc/x/13/include/std def.h");
        watch(&[dir, "jcc_pad.rs", hdr, sys]);
        assert_eq!(check_boundary_watch(&build), Ok(()));
        watch(&[dir, sys]);
        let e = check_boundary_watch(&build).unwrap_err();
        assert!(e.contains("does not watch 1 file(s)") && e.contains("/w/csys/include/niji_sys.h"), "{e}");
        watch(&[dir, hdr, sys, "/w/crates/boundary/../../csys"]);
        let e = check_boundary_watch(&build).unwrap_err();
        assert!(e.contains("watches all of /w/csys"), "{e}");
        watch(&[hdr, sys]);
        let e = check_boundary_watch(&build).unwrap_err();
        assert!(e.contains("does not watch csys/src"), "{e}");
        let _ = fs::remove_dir_all(&build);
    }

    #[test]
    fn a_phase_prints_one_gate_step_line() {
        // no spec clause (PLANTS-BUILD-2): `so/<phase>` in the gate's `step:` format, which a log reader parses
        let line = phase_line("headers-gen", std::time::Duration::from_millis(1500));
        assert_eq!(line, "step: so/headers-gen 1.5s");
        assert_eq!(crate::steptime::parse(&line), Some(("so/headers-gen", 1.5)));
    }

    #[test]
    fn realloc_own_value_matches_the_heap() {
        // D-X.225 (no spec clause; the build's link-time routing marker): the value the link gives
        // the marker is the one the heap's routing word is built around.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let heap = fs::read_to_string(root.join("crates/boundary/src/heap.rs")).unwrap();
        let line = heap.lines().find(|l| l.starts_with("const REALLOC_OWN_VALUE: usize = ")).expect("heap.rs REALLOC_OWN_VALUE");
        let v = line.trim_start_matches("const REALLOC_OWN_VALUE: usize = 0x").trim_end_matches(';');
        assert_eq!(u64::from_str_radix(v, 16).unwrap(), REALLOC_OWN_VALUE, "{line}");
    }

    #[test]
    fn product_builds_sharing_a_target_directory_build_alike() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let product = root.join("target/product");
        let mut by_dir: BTreeMap<String, (&str, Vec<String>)> = BTreeMap::new();
        // Every product build `run_so_as` runs.
        for b in [&LIBC_BUILD, &LIBM_BUILD, &LD_BUILD, &LDCONFIG_BUILD, &LOCALEDEF_BUILD] {
            for profile in [Profile::Fast, Profile::Release] {
                let cmd = b.command(root, &product, profile, None);
                let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
                let dir = args.iter().position(|a| a == "--target-dir").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| panic!("{}: no --target-dir", b.manifest));
                assert_eq!(Path::new(&dir), b.target_dir(&product), "{}: built in another directory than its own", b.manifest);
                assert!(b.raw_archive(&product, profile).starts_with(Path::new(&dir).join(profile.name())), "{}: archive read from another directory than the one cargo built it in", b.manifest);
                let mut env: Vec<String> = cmd.get_envs().map(|(k, v)| format!("{}={:?}", k.to_string_lossy(), v.map(|v| v.to_string_lossy().into_owned()))).collect();
                env.sort();
                // BUILD-TAG-NARROW: the tag is a link input; as a compile input it rebuilt every crate under the two
                // that read it whenever any product source changed.
                assert!(!env.iter().any(|e| e.starts_with("NIJI_BUILD_TAG=")), "{}: compiled with the build tag: {env:?}", b.manifest);
                match by_dir.get(&format!("{dir} {}", profile.name())) {
                    Some((other, env0)) => assert_eq!(env0, &env, "{} and {other} share the target directory {dir} but build with other flags or environment: each rebuilds the other's dependencies on every `xtask so`", b.manifest),
                    None => {
                        by_dir.insert(format!("{dir} {}", profile.name()), (b.manifest, env));
                    }
                }
            }
        }
        // The interpreter's flags differ from the libc build's, so it must be alone in its directory (checked above),
        // and the libc and libm builds share theirs (one copy of the library crates, not two).
        assert_ne!(LD_BUILD.target_dir(&product), LIBC_BUILD.target_dir(&product), "the interpreter shares the libc build's target directory");
        assert_eq!(LIBM_BUILD.target_dir(&product), LIBC_BUILD.target_dir(&product), "libm builds its own copy of the library crates");
    }

    /// D-27.10 (no spec clause: start-up internals): the static-PIE anchor's member passes with a
    /// PC-relative reference, and fails with a GOT-typed one, without the reference, or when no
    /// member defines the anchor.
    #[test]
    fn boot_anchor_reference_is_pc_relative() {
        let member = |reloc: &str| {
            format!(
                "\nFile: libc.a(csys_3.o)\n\nRelocation section '.rela.text.niji_link_image_header' at offset 0x1f0 contains 1 entry:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n0000000000000003  0000000600000002 {reloc}      0000000000000000 __ehdr_start - 4\n\nSymbol table '.symtab' contains 7 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     5: 0000000000000000     8 FUNC    GLOBAL DEFAULT    4 niji_link_image_header\n     6: 0000000000000000     0 NOTYPE  GLOBAL HIDDEN   UND __ehdr_start\n"
            )
        };
        let other = "\nFile: libc.a(csys_2.o)\n\nSymbol table '.symtab' contains 2 entries:\n     1: 0000000000000000     8 FUNC    GLOBAL DEFAULT    4 niji_link_ehdr\n";
        assert_eq!(boot_anchor_errors(&format!("{other}{}", member("R_X86_64_PC32"))), Ok(()));
        let got = boot_anchor_errors(&format!("{other}{}", member("R_X86_64_REX_GOTPCRELX")));
        assert!(got.as_ref().is_err_and(|e| e.contains("through the GOT") && e.contains("csys_3.o")), "{got:?}");
        let unrelated = member("R_X86_64_PC32").replace("__ehdr_start - 4", "niji_other - 4");
        assert!(boot_anchor_errors(&unrelated).is_err_and(|e| e.contains("does not reference")));
        assert!(boot_anchor_errors(other).is_err_and(|e| e.contains("no member defines")));
        let undefined_only = member("R_X86_64_PC32").replace("FUNC    GLOBAL DEFAULT    4", "NOTYPE  GLOBAL DEFAULT  UND");
        assert!(boot_anchor_errors(&undefined_only).is_err(), "a reference to the anchor is not its definition");
    }

    /// LAYOUT-DYN-PHASE (no spec clause: layout of the products): libc.so.6's start-up read-only group
    /// passes when it starts on its alignment and holds the build tag, and fails when it starts off it
    /// (the anchor not first), holds no tag, or is missing.
    #[test]
    fn libc_so_rodata1_group_is_anchored_and_holds_the_build_tag() {
        let sec = |at: &str| format!("  [16] .startup_ro       PROGBITS        {at} 3e0000 009520 00   A  0   0 65536\n");
        let tag = |at: &str| format!("{at} 0000000000000040 R __niji_build_tag@@NIJI_PRIVATE\n0000000000000000 A NIJI_PRIVATE\n");
        assert_eq!(rodata1_anchor_errors(&sec("00000000003e0000"), &tag("00000000003e0040"), 65536), Ok(()));
        let off = rodata1_anchor_errors(&sec("00000000003d7c00"), &tag("00000000003d7c40"), 65536);
        assert!(off.is_err_and(|e| e.contains("not on its")), "a group off its alignment");
        let outside = rodata1_anchor_errors(&sec("00000000003e0000"), &tag("00000000003d60b8"), 65536);
        assert!(outside.is_err_and(|e| e.contains("outside")), "the tag outside the group");
        let past_end = rodata1_anchor_errors(&sec("00000000003e0000"), &tag("00000000003e9500"), 65536);
        assert!(past_end.is_err_and(|e| e.contains("outside")), "the tag past the group's end");
        assert!(rodata1_anchor_errors("", &tag("00000000003e0040"), 65536).is_err_and(|e| e.contains("no .startup_ro")));
        assert!(rodata1_anchor_errors(&sec("00000000003e0000"), "", 65536).is_err_and(|e| e.contains("not defined")));
    }

    /// STATIC-ARCHIVE-NODEBUG (no spec clause: a size property of the static archive): `archive_debug_errors`
    /// names any `.debug_*` section of the archive's members, and `strip_archive_debug` leaves a real archive
    /// (a member built with `-g`) with none while keeping its symbols and `.text`.
    #[test]
    fn libc_a_members_carry_no_debug_sections() {
        let row = |n: &str| format!("  [ 7] {n:<17} PROGBITS        0000000000000000 000100 000010 00      0   0  1\n");
        assert_eq!(archive_debug_errors(&format!("{}{}", row(".text"), row(".symtab"))), Ok(()));
        assert!(archive_debug_errors(&row(".debug_line")).is_err());
        assert!(archive_debug_errors(&row(".debug_info")).is_err());
        let dir = std::env::temp_dir().join(format!("niji-nodebug-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (src, obj, ar) = (dir.join("m.c"), dir.join("m.o"), dir.join("libm.a"));
        fs::write(&src, "int niji_nodebug_f(int x) { return x * 3 + 1; }\n").unwrap();
        assert!(Command::new("cc").args(["-g", "-c"]).arg(&src).arg("-o").arg(&obj).status().unwrap().success());
        assert!(Command::new("ar").arg("rcs").arg(&ar).arg(&obj).status().unwrap().success());
        let secs = |p: &Path| String::from_utf8_lossy(&Command::new("readelf").arg("-SW").arg(p).output().unwrap().stdout).into_owned();
        assert!(archive_debug_errors(&secs(&ar)).is_err(), "the test object must carry debug sections");
        assert!(check_archive_nodebug(&ar).is_err());
        strip_archive_debug(&ar).unwrap();
        check_archive_nodebug(&ar).unwrap();
        let after = secs(&ar);
        assert_eq!(archive_debug_errors(&after), Ok(()));
        assert!(after.contains(".text"));
        let nm = Command::new("nm").arg(&ar).output().unwrap();
        assert!(String::from_utf8_lossy(&nm.stdout).contains("niji_nodebug_f"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// VALGRIND-DBG-RODATA (D-X.150, GitHub issue #13; no spec clause: what valgrind's debug-file reader needs
    /// of a shared object): one `.rodata`, beside a start-up group named outside the `.rodata` prefix, passes;
    /// the group named `.rodata1` ahead of `.rodata` (the section pair that aborted valgrind with libc6-dbg),
    /// or any other `.rodata*` name beside `.rodata`, fails.
    #[test]
    fn libc_so_has_one_read_only_data_section_for_valgrind() {
        let row = |n: u32, name: &str| format!("  [{n:2}] {name:<17} PROGBITS        0000000000310000 310000 0087be 00   A  0   0 65536\n");
        let ok = format!("{}{}{}", row(11, ".startup_ro"), row(12, ".rodata"), row(13, ".eh_frame_hdr"));
        assert_eq!(debug_reader_rodata_errors(&ok), Ok(()));
        assert_eq!(debug_reader_rodata_errors(&row(9, ".text")), Ok(()));
        let pair = format!("{}{}", row(11, ".rodata1"), row(12, ".rodata"));
        let e = debug_reader_rodata_errors(&pair);
        assert!(e.as_ref().is_err_and(|e| e.starts_with("read-only data sections .rodata1, .rodata:")), "{e:?}");
        assert!(debug_reader_rodata_errors(&format!("{}{}", row(12, ".rodata"), row(13, ".rodata.cst16"))).is_err());
        assert!(debug_reader_rodata_errors(&row(11, ".rodata1")).is_err());
    }

    /// LAYOUT-RO-STABLE (D-X.143; no spec clause: layout of the products): libc.so.6 passes with one read-only
    /// PT_LOAD after its text led by the group (`.startup_ro`, D-X.150), and fails with the split layout DYN-START-BISECT-1120 found
    /// (the group 64 KiB aligned after `.rodata`, a 62 KiB gap: a second read-only PT_LOAD) and with the
    /// group after `.rodata` in one segment (the layout a few KiB less text gave).
    #[test]
    fn libc_so_read_only_data_is_one_segment_led_by_the_startup_group() {
        let load = |at: u64, flags: &str| format!("  LOAD           0x{at:06x} 0x{at:016x} 0x{at:016x} 0x010000 0x010000 {flags} 0x10000\n");
        let text = format!("{}{}{}", load(0, "R  "), load(0x2c000, "R E"), load(0x30000, "R E"));
        let secs = |ro1: u64| format!("  [15] .rodata           PROGBITS        {:016x} 30e000 092764 00   A  0   0 64\n  [16] .startup_ro       PROGBITS        {ro1:016x} 3b0000 009520 00   A  0   0 65536\n", 0x30e000);
        let one = format!("{text}{}{}", load(0x3b0000, "R  "), load(0x3f6000, "RW "));
        assert_eq!(read_only_segment_errors(&one, &secs(0x3b0000)), Ok(()));
        let split = format!("{text}{}{}{}", load(0x30e000, "R  "), load(0x3b0000, "R  "), load(0x3f6000, "RW "));
        let e = read_only_segment_errors(&split, &secs(0x3b0000));
        assert!(e.as_ref().is_err_and(|e| e.starts_with("2 read-only PT_LOADs after the text (0x30e000, 0x3b0000)")), "{e:?}");
        let after = format!("{text}{}{}", load(0x30e000, "R  "), load(0x3f6000, "RW "));
        assert!(read_only_segment_errors(&after, &secs(0x3a0000)).is_err_and(|e| e.contains("no longer leads it")));
        assert!(read_only_segment_errors(&one, "").is_err_and(|e| e.contains("no .startup_ro")));
        assert!(read_only_segment_errors(&load(0, "R  "), &secs(0)).is_err_and(|e| e.contains("no executable")));
    }

    /// LIBC-DATA-STARTUP-PAGES (D-X.224; ELF gABI, `DT_RELR`): an even word relocates its own address, an odd
    /// word the bits it sets among the 63 words after the previous run.
    #[test]
    fn relr_targets_decodes_addresses_and_bitmaps() {
        assert_eq!(relr_targets([0x1000, 0b1011, 0x2000]), [0x1000, 0x1008, 0x1018, 0x2000]);
        assert_eq!(relr_targets([0x1000, 1 | (1 << 63), 1 | 2]), [0x1000, 0x1008 + 62 * 8, 0x1008 + 63 * 8]);
    }

    /// LIBC-DATA-STARTUP-PAGES (D-X.224; no spec clause: layout of the products): a RELR or RELA target inside
    /// `.data` is named; targets in `.data1` or RELRO pass; `.data1` off a page is refused.
    #[test]
    fn relocated_data_errors_names_relocations_into_data() {
        let secs = |data1: u64| {
            format!(
                "  [ 8] .rela.dyn RELA 0000000000000400 000400 000030 18 A 4 0 8\n  [ 9] .relr.dyn RELR 0000000000000430 000430 000010 08 A 0 0 8\n  [18] .data.rel.ro PROGBITS 0000000000005000 005000 001000 00 WA 0 0 4096\n  [21] .data PROGBITS 0000000000006000 006000 002000 00 WA 0 0 8\n  [22] .data1 PROGBITS {data1:016x} 008000 000100 00 WA 0 0 4096\n"
            )
        };
        let file = |rela: [u64; 2], relr: [u64; 2]| {
            let mut b = vec![0u8; 0x440];
            for (i, a) in rela.iter().enumerate() {
                b[0x400 + 24 * i..0x408 + 24 * i].copy_from_slice(&a.to_le_bytes());
            }
            for (i, w) in relr.iter().enumerate() {
                b[0x430 + 8 * i..0x438 + 8 * i].copy_from_slice(&w.to_le_bytes());
            }
            b
        };
        assert_eq!(relocated_data_errors(&secs(0x8000), &file([0x5000, 0x8008], [0x5008, 0b111])), Ok(()));
        let e = relocated_data_errors(&secs(0x8000), &file([0x5000, 0x6ff8], [0x8000, 1]));
        assert!(e.as_ref().is_err_and(|e| e.starts_with("1 dynamic relocations write into .data (0x6ff8)")), "{e:?}");
        let e = relocated_data_errors(&secs(0x8000), &file([0x5000, 0x8000], [0x5ff0, 0b101]));
        assert!(e.as_ref().is_err_and(|e| e.starts_with("1 dynamic relocations write into .data (0x6000)")), "{e:?}");
        assert!(relocated_data_errors(&secs(0x8040), &file([0; 2], [0; 2])).is_err_and(|e| e.contains("not on a page")));
    }

    /// LAYOUT-RO-STABLE (D-X.143; no spec clause: layout of the products): with [`RODATA1_FIRST`] a shared
    /// library shaped like libc.so.6 (the 64 KiB-aligned `.rodata1` anchor first, 20 KiB of `.rodata`) keeps
    /// one read-only PT_LOAD led by the group at text sizes 0x30 + k * 4 KiB, k = 0..16 (every 4 KiB phase of
    /// a 64 KiB window); linked without it, some of those sizes give two (the split this guards against).
    #[test]
    fn startup_group_first_keeps_one_read_only_segment_at_every_text_size() {
        let dir = std::env::temp_dir().join(format!("niji-ro-stable-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let frag = dir.join("ro-first.ld");
        fs::write(&frag, RODATA1_FIRST).expect("fragment");
        let readelf = |flag: &str, so: &Path| String::from_utf8_lossy(&Command::new("readelf").arg(flag).arg(so).output().expect("readelf").stdout).into_owned();
        let mut split_without = 0;
        for k in 0..16u64 {
            let src = dir.join(format!("lib{k}.s"));
            let text = 0x30 + k * 4096;
            fs::write(&src, format!("\t.section .rodata1,\"aR\",@progbits\n\t.balign 65536\n\t.byte 1\n\t.section .rodata,\"a\",@progbits\n\t.fill 20480,1,2\n\t.text\n\t.globl niji_test_f\nniji_test_f:\n\t.fill {text},1,0x90\n\tret\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("source");
            for with in [true, false] {
                let so = dir.join(format!("lib{k}-{with}.so"));
                let mut cc = Command::new("cc");
                cc.args(["-shared", "-nostdlib"]);
                if with {
                    cc.arg(format!("-Wl,-T,{}", frag.display()));
                }
                assert!(cc.arg(&src).arg("-o").arg(&so).status().expect("cc").success(), "text {text:#x}: link failed");
                let verdict = read_only_segment_errors(&readelf("-lW", &so), &readelf("-SW", &so));
                // VALGRIND-DBG-RODATA (D-X.150): the group's output section is not a second `.rodata*` section
                // (GNU ld's default script names it `.rodata1`, which aborts valgrind with libc6-dbg).
                let rodata = debug_reader_rodata_errors(&readelf("-SW", &so));
                assert_eq!(rodata.is_ok(), with, "text {text:#x}, fragment {with}: {rodata:?}");
                if with {
                    assert_eq!(verdict, Ok(()), "text {text:#x} with the fragment");
                } else if verdict.is_err_and(|e| e.starts_with("2 read-only PT_LOADs")) {
                    split_without += 1;
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
        assert!(split_without > 0, "no text size split the read-only data without the fragment: the test no longer sees the case it guards");
    }

    /// DYN-START-RING (no spec clause: layout of the products): one executable PT_LOAD passes, the split a
    /// whole-page gap between `.plt` and the 64 KiB-aligned `.text` gave (0x2e000 and 0x30000) fails, and so
    /// does a library with no executable segment.
    #[test]
    fn libc_so_text_is_one_executable_segment() {
        let load = |at: u64, flags: &str| format!("  LOAD           0x{at:06x} 0x{at:016x} 0x{at:016x} 0x001000 0x001000 {flags} 0x1000\n");
        let one = format!("{}{}{}", load(0, "R  "), load(0x30000, "R E"), load(0x330000, "R  "));
        assert_eq!(executable_segment_errors(&one), Ok(()));
        let split = format!("{}{}{}{}", load(0, "R  "), load(0x2e000, "R E"), load(0x30000, "R E"), load(0x330000, "R  "));
        let e = executable_segment_errors(&split);
        assert!(e.as_ref().is_err_and(|e| e.starts_with("2 executable PT_LOADs (0x000000000002e000, 0x0000000000030000)")), "{e:?}");
        assert!(executable_segment_errors(&load(0, "R  ")).is_err_and(|e| e.contains("no executable")));
    }

    /// DYN-START-RING (no spec clause: layout of the products): with [`PLT_AFTER_TEXT`] a shared library shaped
    /// like libc.so.6 (a PLT entry, 64 KiB-aligned `.text`) keeps one executable PT_LOAD at sizes 0x100 + k * 4 KiB,
    /// k = 0..16, of a read-only section ahead of the text (every 4 KiB phase of a 64 KiB window); linked
    /// without it, some of those sizes give two (the split this guards against).
    #[test]
    fn plt_after_text_keeps_one_executable_segment_at_every_header_size() {
        let dir = std::env::temp_dir().join(format!("niji-rx-stable-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let frag = dir.join("plt-after.ld");
        fs::write(&frag, PLT_AFTER_TEXT).expect("fragment");
        let readelf = |so: &Path| String::from_utf8_lossy(&Command::new("readelf").arg("-lW").arg(so).output().expect("readelf").stdout).into_owned();
        let mut split_without = 0;
        for k in 0..16u64 {
            let src = dir.join(format!("lib{k}.s"));
            let head = 0x100 + k * 4096;
            fs::write(&src, format!("\t.section .note.niji,\"a\",@note\n\t.fill {head},1,0\n\t.text\n\t.balign 65536\n\t.globl niji_test_f\nniji_test_f:\n\tcall niji_test_ext@PLT\n\tret\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("source");
            for with in [true, false] {
                let so = dir.join(format!("lib{k}-{with}.so"));
                let mut cc = Command::new("cc");
                cc.args(["-shared", "-nostdlib"]);
                if with {
                    cc.arg(format!("-Wl,-T,{}", frag.display()));
                }
                assert!(cc.arg(&src).arg("-o").arg(&so).status().expect("cc").success(), "head {head:#x}: link failed");
                let verdict = executable_segment_errors(&readelf(&so));
                if with {
                    assert_eq!(verdict, Ok(()), "head {head:#x} with the fragment");
                } else if verdict.is_err_and(|e| e.starts_with("2 executable PT_LOADs")) {
                    split_without += 1;
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
        assert!(split_without > 0, "no header size split the text without the fragment: the test no longer sees the case it guards");
    }

    /// D-27.10 (no spec clause: start-up internals): the static-PIE start object passes with
    /// PC-relative references to `main` and the relocating start, and fails with a GOT-typed
    /// one or when it calls `__libc_start_main` instead.
    #[test]
    fn static_pie_start_object_is_pc_relative() {
        let object = |main: &str, start: &str, target: &str| {
            format!(
                "\nRelocation section '.rela.text.startup._start' at offset 0x1c8 contains 2 entries:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n0000000000000013  0000000500000002 {main}      0000000000000000 main - 4\n0000000000000018  0000000600000004 {start}      0000000000000000 {target} - 4\n"
            )
        };
        assert_eq!(start_object_errors(&object("R_X86_64_PC32", "R_X86_64_PLT32", STATIC_PIE_START)), Ok(()));
        let got_main = start_object_errors(&object("R_X86_64_REX_GOTPCRELX", "R_X86_64_PLT32", STATIC_PIE_START));
        assert!(got_main.as_ref().is_err_and(|e| e.contains("through the GOT") && e.contains("main")), "{got_main:?}");
        assert!(start_object_errors(&object("R_X86_64_PC32", "R_X86_64_GOTPCRELX", STATIC_PIE_START)).is_err_and(|e| e.contains("through the GOT")));
        assert!(start_object_errors(&object("R_X86_64_PC32", "R_X86_64_PLT32", "__libc_start_main")).is_err_and(|e| e.contains("does not call")));
    }

    /// Planted mismatch: the binding check names a symbol whose binding differs from the table, in
    /// both directions, and passes the ones that agree.
    #[test]
    fn binding_check_catches_a_wrong_binding() {
        let scopes: BTreeMap<(String, String), String> = [(("fgetc", "GLIBC_2.2.5"), "WEAK"), (("fputc", "GLIBC_2.2.5"), "GLOBAL"), (("gets", "GLIBC_2.2.5"), "WEAK")]
            .into_iter()
            .map(|((n, v), s)| ((n.to_string(), v.to_string()), s.to_string()))
            .collect();
        let text = "Symbol table '.dynsym' contains 3 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n\
                    \x20   1: 0000000000001000    10 FUNC    GLOBAL DEFAULT   12 fgetc@@GLIBC_2.2.5\n\
                    \x20   2: 0000000000001010    10 FUNC    GLOBAL DEFAULT   12 fputc@@GLIBC_2.2.5\n\
                    \x20   3: 0000000000001020    10 FUNC    WEAK   DEFAULT   12 gets@@GLIBC_2.2.5\n\
                    \x20   4: 0000000000001030    10 FUNC    WEAK   DEFAULT   12 other@@GLIBC_2.2.5\n";
        let (errors, checked) = binding_errors(text, &scopes);
        assert_eq!(checked, 3);
        assert_eq!(errors, vec!["fgetc@GLIBC_2.2.5: GLOBAL in libc.so.6, glibc has WEAK".to_string()]);
        let wrong: BTreeMap<_, _> = [(("a".to_string(), "V".to_string()), "WEAK".to_string()), (("a".to_string(), "W".to_string()), "GLOBAL".to_string())].into();
        assert!(weak_names(&wrong).is_err());
    }

    /// Planted version-set mismatches (SO-CHECK-DEFAULT-VERSION): a lost default, a compat-only
    /// name that gained a default, a missing compat version, an extra version, a name the archive
    /// defines but the library does not export, and a name with no row; agreeing names and skipped
    /// (native) names pass.
    #[test]
    fn version_set_check_catches_lost_and_gained_defaults() {
        let t = |rows: &[(&str, &str, bool)]| {
            let mut m: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
            for (n, v, d) in rows {
                m.entry(n.to_string()).or_default().insert(v.to_string(), *d);
            }
            m
        };
        let table = t(&[
            ("fgetc", "GLIBC_2.2.5", true),
            ("cond", "GLIBC_2.3.2", true),
            ("cond", "GLIBC_2.2.5", false),
            ("stime", "GLIBC_2.2.5", false),
            ("two", "GLIBC_2.3.2", true),
            ("two", "GLIBC_2.2.5", false),
            ("extra", "GLIBC_2.2.5", true),
            ("gone", "GLIBC_2.2.5", true),
            ("dropped", "GLIBC_2.2.5", false),
            ("unbuilt", "GLIBC_2.2.5", true),
        ]);
        let text = "   Num:    Value          Size Type    Bind   Vis      Ndx Name\n\
                    \x20   1: 0000000000001000    10 FUNC    WEAK   DEFAULT   12 fgetc@@GLIBC_2.2.5\n\
                    \x20   2: 0000000000001010    10 FUNC    GLOBAL DEFAULT   12 cond@GLIBC_2.2.5\n\
                    \x20   3: 0000000000001020    10 FUNC    GLOBAL DEFAULT   12 stime@@GLIBC_2.2.5\n\
                    \x20   4: 0000000000001030    10 FUNC    GLOBAL DEFAULT   12 two@@GLIBC_2.3.2\n\
                    \x20   5: 0000000000001040    10 FUNC    GLOBAL DEFAULT   12 extra@@GLIBC_2.2.5\n\
                    \x20   6: 0000000000001040    10 FUNC    GLOBAL DEFAULT   12 extra@GLIBC_2.3\n\
                    \x20   7: 0000000000001050    10 FUNC    GLOBAL DEFAULT   12 norow@@GLIBC_2.2.5\n\
                    \x20   8: 0000000000001060    10 FUNC    GLOBAL DEFAULT   12 niji_x@@NIJI_NATIVE_1\n\
                    \x20   9: 0000000000000000     0 OBJECT  GLOBAL DEFAULT  ABS GLIBC_2.2.5\n\
                    \x20  10: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND memcpy@GLIBC_2.14 (2)\n";
        let exported = exported_versions(text);
        let have: BTreeSet<String> = ["fgetc", "cond", "cond@GLIBC_2.2.5", "stime@GLIBC_2.2.5", "two", "two@GLIBC_2.2.5", "extra", "gone", "niji_x"].into_iter().map(String::from).collect();
        let skip: BTreeSet<String> = ["niji_x".to_string()].into();
        // A known gap (compat-missing.tsv) is not an error; the same gap unlisted is.
        let known: BTreeSet<(String, String)> = [("cond".to_string(), "GLIBC_2.9".to_string())].into();
        let (errors, checked) = version_set_errors("libc.so.6", &exported, &table, &have, &skip, &known);
        assert_eq!(checked, 8, "{errors:?}");
        assert_eq!(
            errors,
            vec![
                "cond: default cond@@GLIBC_2.3.2 missing".to_string(),
                "dropped: compat dropped@GLIBC_2.2.5 missing".to_string(),
                "extra: extra version extra@GLIBC_2.3 (not in versions.tsv)".to_string(),
                "gone: default gone@@GLIBC_2.2.5 missing".to_string(),
                "norow: exported by libc.so.6 as norow@@GLIBC_2.2.5 but has no libc.so.6 row in versions.tsv".to_string(),
                "stime: gained a default: stime@@GLIBC_2.2.5 exported, versions.tsv has only stime@GLIBC_2.2.5".to_string(),
                "two: compat two@GLIBC_2.2.5 missing".to_string(),
            ]
        );
        // A lost default: the default version exported without `@@`.
        let lost = exported_versions("     1: 0000000000001000    10 FUNC    WEAK   DEFAULT   12 fgetc@GLIBC_2.2.5\n");
        let (errors, _) = version_set_errors("libc.so.6", &lost, &table, &BTreeSet::new(), &BTreeSet::new(), &BTreeSet::new());
        // Compat-only names are compared even when nothing defines them (dropped, stime).
        assert_eq!(
            errors,
            vec![
                "dropped: compat dropped@GLIBC_2.2.5 missing".to_string(),
                "fgetc: lost its default: fgetc@GLIBC_2.2.5 exported, versions.tsv has fgetc@@GLIBC_2.2.5".to_string(),
                "stime: compat stime@GLIBC_2.2.5 missing".to_string(),
            ]
        );
        // The compat-missing.tsv ratchet: a listed version still missing passes; one now exported,
        // a listed default and a name with no row each fail.
        let table = t(&[("cond", "GLIBC_2.2.5", false), ("two", "GLIBC_2.2.5", false), ("fgetc", "GLIBC_2.2.5", true)]);
        let exported = exported_versions("     1: 0000000000001000    10 FUNC    GLOBAL DEFAULT   12 cond@GLIBC_2.2.5\n");
        let pair = |s: &str, v: &str| (s.to_string(), v.to_string());
        let known: BTreeSet<(String, String)> = [pair("two", "GLIBC_2.2.5")].into();
        let (libc_list, libm_list) = (compat_missing_list("libc.so.6").unwrap(), compat_missing_list("libm.so.6").unwrap());
        assert_eq!((libc_list, libm_list), ("spec/abi/compat-missing.tsv", "spec/abi/compat-missing-libm.tsv"));
        assert_eq!(compat_missing_list("libpthread.so.0"), None);
        assert!(stale_compat_missing(libc_list, &exported, &table, &known).is_empty());
        let known: BTreeSet<(String, String)> = [pair("cond", "GLIBC_2.2.5"), pair("fgetc", "GLIBC_2.2.5"), pair("nope", "GLIBC_2.2.5")].into();
        // The message names the library's own list (libm here).
        assert_eq!(
            stale_compat_missing(libm_list, &exported, &table, &known),
            vec![
                "cond@GLIBC_2.2.5: exported, remove it from spec/abi/compat-missing-libm.tsv".to_string(),
                "fgetc@GLIBC_2.2.5: listed in spec/abi/compat-missing-libm.tsv but not a compat version in versions.tsv".to_string(),
                "nope@GLIBC_2.2.5: listed in spec/abi/compat-missing-libm.tsv but not a compat version in versions.tsv".to_string(),
            ]
        );
    }

    /// The reference table is consistent: no name has both bindings, and `fgetc` (the symbol that
    /// started the ruling) is weak.
    #[test]
    fn reference_scopes_are_consistent() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let scopes = libc_scopes(&root).unwrap();
        assert!(weak_names(&scopes).unwrap().contains("fgetc"));
    }

    /// The marker is what keeps fast products out of the benchmarks: it must read back exactly
    /// the profile written, and anything else (absent, garbled, a half-built set) is unknown.
    #[test]
    fn built_profile_reads_the_marker() {
        let root = Dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/xtask-profile-test"));
        let live = root.0.join("target/niji");
        fs::create_dir_all(&live).unwrap();
        assert_eq!(built_profile(&root.0), None);
        for (text, want) in [("fast\n", Some(Profile::Fast)), ("release\n", Some(Profile::Release)), ("", None), ("fat\n", None)] {
            fs::write(live.join(".profile"), text).unwrap();
            assert_eq!(built_profile(&root.0), want, "marker {text:?}");
        }
        assert_ne!(Profile::Fast.name(), Profile::Release.name());
    }

    /// An `ar` archive of `(name, body)` members, as `ar` lays it out (60-byte headers, bodies padded to even).
    fn ar_bytes(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = b"!<arch>\n".to_vec();
        for (name, body) in members {
            out.extend(format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 0, 100644, body.len()).bytes());
            out.extend_from_slice(body);
            if body.len() % 2 == 1 {
                out.push(b'\n');
            }
        }
        out
    }

    /// XTASK-SO-ATOMIC: the product check passes ELF members (the symbol table and long-name members are
    /// not objects), and names a zeroed member, a truncated archive and a non-archive.
    #[test]
    fn archive_check_catches_a_zeroed_member() {
        let elf: &[u8] = b"\x7fELF-object-a";
        let good = ar_bytes(&[("/", &[0, 0, 0, 0]), ("//", b"long/\n"), ("a.o/", elf), ("b.o/", b"\x7fELFxyz")]);
        assert_eq!(archive_elf_errors(&good), Ok(()));
        assert_eq!(archive_elf_errors(&ar_bytes(&[])), Ok(()));
        let zeroed = ar_bytes(&[("a.o/", elf), ("b.o/", &[0u8; 24]), ("c.o/", &[0u8; 8])]);
        let err = archive_elf_errors(&zeroed).unwrap_err();
        assert!(err.contains("2 of 3 members are not ELF") && err.contains("b.o/"), "{err}");
        let cut = &good[..good.len() - 3];
        assert!(archive_elf_errors(cut).unwrap_err().contains("truncated"));
        assert!(archive_elf_errors(&[0u8; 64]).unwrap_err().contains("not an ar archive"));
    }

    /// XTASK-SO-ATOMIC: a second product lock on a directory waits for the first and gets it
    /// once the first is dropped; a product is renamed into place whole.
    #[test]
    fn product_lock_excludes_and_publish_renames() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let dir = Dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../target/xtask-lock-test-{}", std::process::id())));
        let first = lock_product_dir(&dir.0).unwrap();
        let got = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&got);
        let path = dir.0.clone();
        let waiter = std::thread::spawn(move || {
            let _second = lock_product_dir(&path).unwrap();
            flag.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!got.load(Ordering::SeqCst), "second lock taken while the first is held");
        drop(first);
        waiter.join().unwrap();
        assert!(got.load(Ordering::SeqCst));

        let dst = dir.0.join("libx.a");
        let tmp = tmp_name(&dst);
        assert_eq!(tmp.file_name().unwrap(), ".libx.a.tmp");
        // An archive is marked before it is published (D-X.164): an empty one is left as it is.
        fs::write(&dst, "old").unwrap();
        fs::write(&tmp, "!<arch>\n").unwrap();
        publish(&tmp, &dst).unwrap();
        assert_eq!(fs::read_to_string(&dst).unwrap(), "!<arch>\n");
        assert!(!tmp.exists());
    }

    #[test]
    fn rust_std_definitions_are_found() {
        // `nm -g -C --defined-only` of an archive, as the unjoined fast libc.a printed it.
        let nm = "\nc-1.core-2.core.3-cgu.0.rcgu.o:\n\
                  0000000000000000 T <core::fmt::Formatter>::pad_integral\n\
                  0000000000000010 T core::str::count::do_count_chars\n\
                  0000000000000020 T <usize as core::fmt::Display>::fmt\n\
                  0000000000000030 W alloc::raw_vec::handle_error\n\
                  0000000000000040 T memcpy\n\
                  0000000000000050 T niji::bytes::copy\n\
                                   U core::panicking::panic\n";
        let found = exported_rust_std(nm);
        assert_eq!(found, ["<core::fmt::Formatter>::pad_integral", "core::str::count::do_count_chars", "<usize as core::fmt::Display>::fmt", "alloc::raw_vec::handle_error"]);
        assert!(exported_rust_std("x.o:\n0000000000000000 T memset\n0000000000000000 W niji_internal_memset\n").is_empty());
        let builtins = "compiler_builtins-1.compiler_builtins.2-cgu.000.rcgu.o:\n0000000000000000 T core::core_arch::x86::xsave::_xgetbv\n";
        assert!(exported_rust_std(builtins).is_empty());
        assert_eq!(exported_rust_std(&format!("{builtins}c-1.o:\n0000000000000000 T core::panicking::panic\n")), ["core::panicking::panic"]);
    }

    /// Design §1 / D-27.13 (no spec clause: loader start-up internals): over an `objdump -d`
    /// listing shaped like ld.so's, the pre-relocation check passes when nothing before the end of
    /// the relocation loop reads a relocated word (a later GOT call and taking a slot's address
    /// are fine), and fails for a read in a callee reached by a tail jump (unaligned inside the
    /// word), a read in the start before the relocator's call, an unfollowable call, and a start
    /// whose relocator call is gone (inlined).
    #[test]
    fn interp_prerelocation_reads_are_refused() {
        let clean = "\n\
            0000000000001000 <niji_machine_ld_entry>:\n    1000:\txor    %ebp,%ebp\n    1002:\tmov    %rsp,%rdi\n\
            \x20   1005:\tlea    -0x100c(%rip),%rsi        # 0 <__ehdr_start>\n    100c:\tcall   1100 <niji_ld_start>\n    1011:\thlt\n\n\
            0000000000001100 <niji_ld_start>:\n    1100:\tpush   %rbp\n    1101:\tlea    0x2f00(%rip),%rsi        # 4008 <ptr>\n\
            \x20   1108:\tcall   1200 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image>\n\
            \x20   110d:\tcall   *0x2eed(%rip)        # 4000 <_GLOBAL_OFFSET_TABLE_+0x18>\n    1113:\tret\n\n\
            0000000000001200 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image>:\n\
            \x20   1200:\tcmpb   $0x0,0x2ef9(%rip)        # 4100 <flag>\n\
            \x20   1207:\tje     1210 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image+0x10>\n\
            \x20   1209:\tnotrack jmp *%rax\n    120b:\taddr32 call 1300 <helper>\n    1210:\tret\n\n\
            0000000000001300 <helper>:\n    1300:\tjmp    1400 <tail>\n\n\
            0000000000001400 <tail>:\n    1400:\tret\n";
        let words: BTreeSet<u64> = [0x4000, 0x4008].into();
        assert_eq!(prerelocation_errors(clean, &words), Ok(()));
        let tail_read = clean.replace("1400:\tret", "1400:\tmov    0x2bfa(%rip),%rax        # 4004 <x>");
        assert!(prerelocation_errors(&tail_read, &words).is_err_and(|e| e.contains("tail 1400") && e.contains("reads a relocated word")));
        let start_read = clean.replace("1100:\tpush   %rbp", "1100:\tcall   *0x2efa(%rip)        # 4000 <_GLOBAL_OFFSET_TABLE_+0x18>");
        assert!(prerelocation_errors(&start_read, &words).is_err_and(|e| e.contains("niji_ld_start 1100")));
        let unfollowable = clean.replace("1300:\tjmp    1400 <tail>", "1300:\tcall   *%rax");
        assert!(prerelocation_errors(&unfollowable, &words).is_err_and(|e| e.contains("cannot follow")));
        let inlined = clean.replace("call   1200 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image>", "nop");
        assert!(prerelocation_errors(&inlined, &words).is_err_and(|e| e.contains("does not call relocate_image")));
    }

    #[test]
    fn alias_sections_keep_whole_names_at_their_index() {
        // D-X.14 (no spec clause: product build): the in-place aliases go into the section the
        // renamed definition's `Ndx` names, by whole name (readelf -SW cut names at 256 bytes,
        // #4375) and by header index (index 0, the null section, names nothing).
        let sec = |name: &str| crate::hottext::Shdr { name: name.to_string(), kind: 1, size: 8, align: 16 };
        let long = format!(".text.{}", "y".repeat(300));
        let got = index_names(vec![sec(""), sec(".text.a"), sec(&long), sec(".text.b")]);
        assert_eq!(got.len(), 3);
        assert_eq!(got.get("0"), None);
        assert_eq!(got["1"], ".text.a");
        assert_eq!(got["2"], long);
        assert_eq!(got["3"], ".text.b");
    }

    /// DSC-DEBIAN-RUSTC-BUILTINS (no spec clause: the product build's inputs): the C objects of a
    /// `compiler_builtins` rlib are its members other than rustc's metadata and codegen units, under both
    /// namings (Debian's rustc, compiler-rt's sources built by CMake; rustup's, built by the cc crate).
    #[test]
    fn builtins_c_objects_are_the_rlibs_members_rustc_did_not_write() {
        let listing = "lib.rmeta\nlib.rmeta-link\n\
            compiler_builtins-0a1b2c3d4e5f6071.compiler_builtins.9f8e7d6c5b4a3921-cgu.117.rcgu.o\n\
            x86.c.o\n45c91108d938afe8-divdc3.o\n";
        assert_eq!(builtins_c_members(listing).into_iter().collect::<Vec<_>>(), ["45c91108d938afe8-divdc3.o", "x86.c.o"]);
    }

    /// DSC-DEBIAN-RUSTC-BUILTINS (no spec clause): a candidate is needed through another needed candidate too
    /// (a link pulls in the chain), and one only a dropped candidate refers to is not; a symbol another member
    /// already defines pulls in nothing.
    #[test]
    fn needed_candidates_follow_the_chain_of_references() {
        let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<String>>();
        let mut symbols = BTreeMap::new();
        symbols.insert("rust.o".to_string(), (set(&["entry", "own"]), set(&["first", "own"])));
        symbols.insert("a.c.o".to_string(), (set(&["first"]), set(&["second"])));
        symbols.insert("b.c.o".to_string(), (set(&["second"]), set(&[])));
        symbols.insert("c.c.o".to_string(), (set(&["third", "own"]), set(&["fourth"])));
        symbols.insert("d.c.o".to_string(), (set(&["fourth"]), set(&[])));
        let needed = needed_members(&symbols, &set(&["a.c.o", "b.c.o", "c.c.o", "d.c.o"]));
        assert_eq!(needed.into_iter().collect::<Vec<_>>(), ["a.c.o", "b.c.o"]);
    }

    /// DSC-DEBIAN-RUSTC-BUILTINS (no spec clause: what the library's whole-archive links take): a toolchain C
    /// object with a constructor and state that no member calls (compiler-rt's x86 CPU model, `x86.c.o`) leaves
    /// the archive; the other C objects stay, needed or not; an archive without one is not touched; and one the
    /// library does call is an error naming the member and its start-up section.
    #[test]
    fn builtins_c_constructor_no_member_needs_leaves_the_archive() {
        let dir = Dir(std::env::temp_dir().join(format!("xtask-builtins-c-{}", std::process::id())));
        let _ = fs::remove_dir_all(&dir.0);
        fs::create_dir_all(&dir.0).unwrap();
        let sources = [
            ("rust.o", "int needed_fn(int); int entry(int x) { return needed_fn(x); }"),
            ("uses-model.o", "extern unsigned __cpu_model[4]; unsigned model(void) { return __cpu_model[0]; }"),
            ("div.c.o", "int needed_fn(int x) { return x / 3; }"),
            ("unused.c.o", "int unused_fn(int x) { return x + 1; }"),
            ("x86.c.o", "unsigned __cpu_model[4]; unsigned __cpu_features2[3];\n__attribute__((constructor(90))) void __cpu_indicator_init(void) { __cpu_model[0] = 1; }"),
        ];
        for (o, text) in sources {
            let c = dir.0.join(format!("{o}.c"));
            fs::write(&c, text).unwrap();
            assert!(Command::new("cc").args(["-c", "-O2"]).arg(&c).arg("-o").arg(dir.0.join(o)).status().unwrap().success(), "cc {o}");
        }
        let archive = |name: &str, members: &[&str]| {
            let a = dir.0.join(name);
            assert!(Command::new("ar").current_dir(&dir.0).arg("rcs").arg(&a).args(members).status().unwrap().success());
            a
        };
        let listing = |a: &Path| String::from_utf8(Command::new("ar").arg("t").arg(a).output().unwrap().stdout).unwrap();
        let c_members: BTreeSet<String> = ["div.c.o", "unused.c.o", "x86.c.o", "absent.c.o"].iter().map(|s| (*s).to_string()).collect();

        let a = archive("debian.a", &["rust.o", "div.c.o", "unused.c.o", "x86.c.o"]);
        let dropped = drop_unneeded_builtins_c("ar", &a, &c_members).unwrap();
        assert_eq!(dropped.len(), 1, "{dropped:?}");
        assert_eq!(dropped[0].0, "x86.c.o");
        assert!(dropped[0].1.starts_with(".init_array"), "{dropped:?}");
        assert_eq!(listing(&a), "rust.o\ndiv.c.o\nunused.c.o\n");

        let r = archive("rustup.a", &["rust.o", "div.c.o", "unused.c.o"]);
        let before = fs::read(&r).unwrap();
        assert!(drop_unneeded_builtins_c("ar", &r, &c_members).unwrap().is_empty());
        assert_eq!(fs::read(&r).unwrap(), before, "an archive without a C object holding start-up code is not rewritten");

        let n = archive("needs.a", &["rust.o", "uses-model.o", "div.c.o", "x86.c.o"]);
        let err = drop_unneeded_builtins_c("ar", &n, &c_members).unwrap_err();
        assert!(err.contains("x86.c.o") && err.contains(".init_array"), "{err}");
        assert!(listing(&n).contains("x86.c.o"), "a failed check leaves the archive as it was");
    }
}
