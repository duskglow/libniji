//! libm.so.6 and libm.a.

use super::*;

/// Data objects `libm.so.6` exports (spec §10.3).
pub(super) const LIBM_DATA: [&str; 2] = ["signgam", "__signgam"];

/// The `libm` products (spec §10, D-10.7).
///
/// 1. `crates/libm-so` as a static library (`target/product/release/libm.a`): the math exports
///    and everything they use, including private copies of the library code they call.
/// 2. One relocatable object of it, with unused sections dropped (roots: the exports). Only the
///    exports stay global; the symbols glibc exports from both libraries (`frexp`, ...) become
///    weak for `libm.so.6` and local in the copy archived as `target/niji/libm.a` (glibc's
///    `libm.a` does not define them; a static link takes `libc.a`'s).
/// 3. Checks with `nm`: every export defined, nothing else global, every undefined symbol
///    defined by `libc.a`, and no heap (the math code does not allocate).
/// 4. `target/niji/libm.so.6`, linked from that object against `libc.so.6` with the version
///    script of `libm.so.6`'s default versions; its dynamic symbol table is checked against it.
pub(super) fn run_libm(root: &Path, cc: &str, ar: &str, profile: Profile) -> Result<(), String> {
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
    //    global too, for the shared object's stubs; the archive's copy makes them local (a static
    //    link cannot bind an old compat version) and the version script keeps them out of
    //    libm.so.6's dynamic symbols.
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
    // static link (glibc's libm.a does not define them), so they are local here.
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
    let out = command("nm").args(["-P"]).arg(&obj_a).output().map_err(|e| format!("nm: {e}"))?;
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
    // (`both`, kept local in libm.a), which libc.a must define instead.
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
    let sections = command("readelf").args(["-SW"]).arg(&obj).output().map_err(|e| format!("readelf: {e}"))?;
    if String::from_utf8_lossy(&sections.stdout).lines().any(|l| l.contains("__rust_alloc") || l.contains("4heap")) {
        errors.push("libm.a contains the allocator: a math path allocates".into());
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    // 4. The shared object, with the compat versions (`compat.rs`): their stubs are assembled
    //    here and linked into libm.so.6 only, never archived; every stub's target must be a libm
    //    export, or an own entry the shared object's input defines.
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
    let out = command("readelf").args(["--dyn-syms", "-W"]).arg(&so).output().map_err(|e| format!("readelf: {e}"))?;
    let dynsyms = String::from_utf8_lossy(&out.stdout);
    check_libm_dynsyms(&dynsyms, count)?;
    let compat_count = check_compat_exports(root, &so, "libm.so.6", &compat)?;
    let versioned = check_version_sets(root, &so, "libm.so.6", &have, &BTreeSet::new())?;
    publish(&so, &so_final)?;
    // No libm hot path merges into a register it has not written (D-10.68); published first so a finding can be read.
    crate::partial_write::check_built(root, &so_final)?;
    println!("so: target/niji/libm.a ({} symbols, {} of them libc.a's and local there), libm.so.6 ({count} versioned symbols, {compat_count} compat versions as name@VERSION ({}); version set and default version of {versioned} names checked against spec/abi/versions.tsv; it cannot be loaded before phase 14)", exports.len(), both.iter().filter(|s| !s.starts_with("niji_")).count(), crate::compat::LIBM_FILE);
    Ok(())
}

/// Verify `libm.so.6`'s versioned export count and `_LIB_VERSION@GLIBC_2.2.5` 4-byte OBJECT export.
fn check_libm_dynsyms(dynsyms: &str, expected_count: usize) -> Result<(), String> {
    let mut exported = BTreeSet::new();
    let mut has_lib_version = false;
    for line in dynsyms.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (Some(sym), Some(ndx)) = (f.get(7), f.get(6)) else { continue };
        if *ndx == "UND" {
            continue;
        }
        if sym.contains("@@") {
            exported.insert((*sym).to_string());
        }
        if *sym == "_LIB_VERSION@GLIBC_2.2.5" && f.get(2) == Some(&"4") && f.get(3) == Some(&"OBJECT") {
            has_lib_version = true;
        }
    }
    if exported.len() != expected_count {
        let got = exported.len();
        return Err(format!("libm.so.6 exports {got} versioned symbols, the version script {expected_count}"));
    }
    if !has_lib_version {
        return Err("libm.so.6 does not export _LIB_VERSION@GLIBC_2.2.5 as a 4-byte OBJECT".into());
    }
    Ok(())
}
