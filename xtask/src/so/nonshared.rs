//! libc_nonshared.a, libresolv and the toolchain builtins: placement checks and the small archives.

use super::*;

/// The names `spec/abi/versions.tsv` gives `libm.so.6` only that glibc 2.39's `libc.a` defines all
/// the same (black-box `nm -g --defined-only` of the host's archive, LIBC-A-PLACEMENT, 2026-10-23).
pub(super) const LIBC_A_LIBM_NAMES: [&str; 28] = [
    "__finitef128", "__isinff128", "__signbitf128", "copysignf128", "copysignf32", "copysignf32x", "copysignf64", "copysignf64x", "frexpf128", "frexpf32", "frexpf32x", "frexpf64", "frexpf64x", "ldexpf128",
    "ldexpf32", "ldexpf32x", "ldexpf64", "ldexpf64x", "modff128", "modff32", "modff32x", "modff64", "modff64x", "scalbnf128", "scalbnf32", "scalbnf32x", "scalbnf64", "scalbnf64x",
];

/// The archive placement of public names (LIBC-A-PLACEMENT): a name in the wrong static archive
/// changes what a configure test finds (`fmod` in `libc.a` made gawk's configure drop `-lm`).
/// From `spec/abi/versions.tsv`: `libc.a` defines no name glibc exports from `libm.so.6` only
/// (except [`LIBC_A_LIBM_NAMES`]) and refers to none it does not define (a static program
/// without `-lm` must link); `libm.a` defines no name glibc exports from `libc.so.6`; `libc.a`
/// defines every name glibc exports from both (LIBC-A-PLACEMENT-2).
pub(super) fn check_placement(root: &Path, release: &Path) -> Result<(), String> {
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
pub(super) fn dynamic_names(path: &Path) -> Result<BTreeSet<String>, String> {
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
pub(super) fn build_nonshared(root: &Path, cc: &str, release: &Path) -> Result<(), String> {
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
pub(super) fn build_owner_dir(release: &Path) -> Result<(), String> {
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
pub(super) fn localize_builtins(ar: &str, archive: &Path, names: &Path, work: &Path) -> Result<(), String> {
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
pub(super) fn builtins_c_members(listing: &str) -> BTreeSet<String> {
    listing.lines().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with("lib.rmeta") && !m.ends_with(".rcgu.o")).map(str::to_string).collect()
}

/// [`builtins_c_members`] of the `compiler_builtins` rlib of the toolchain the products build with: `RUSTC`,
/// else the `rustc` that `root` resolves (rustup reads the same toolchain file cargo does).
pub(super) fn toolchain_builtins_c_members(ar: &str, root: &Path) -> Result<BTreeSet<String>, String> {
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
pub(super) fn archive_member_symbols(text: &str) -> BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> {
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
pub(super) fn needed_members(symbols: &BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)>, candidates: &BTreeSet<String>) -> BTreeSet<String> {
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
pub(super) fn startup_section(name: &str) -> bool {
    [".init_array", ".fini_array", ".preinit_array", ".ctors", ".dtors", ".init", ".fini"].iter().any(|p| name == *p || name.strip_prefix(p).is_some_and(|r| r.starts_with('.')))
}

/// The toolchain's `compiler_builtins` C objects (`c_members`) in `archive` that hold start-up or exit code are
/// taken out of it when no other member needs them (DSC-DEBIAN-RUSTC-BUILTINS). The library's archives are
/// linked whole (`--whole-archive`: libc.so.6, libm.so.6, libresolv.so.2) and libc.a ships its members, so a
/// toolchain built with compiler-rt's x86 CPU model (Debian's rustc: `x86.c.o`) would otherwise bring its
/// constructor (`__cpu_indicator_init`, in `.init_array`) and its state (`__cpu_model`, `__cpu_features2`)
/// into them. A needed one is an error naming the member and the section. A C object every one of whose
/// definitions another member, not one of these C objects, also defines (Debian's rustc: `umodti3.c.o` beside
/// the Rust `__umodti3`) is taken out too: in a whole-archive link its strong copy would win over the Rust weak
/// one in `.text.<name>`, the section the text layout places. The other C objects (rustup's toolchain has
/// some: functions without start-up code or state, defined nowhere else) stay as they are, and an archive with
/// no such member is not touched. Returns the members taken out, each with its first start-up section, or
/// `None` for a duplicate.
pub(super) fn drop_unneeded_builtins_c(ar: &str, archive: &Path, c_members: &BTreeSet<String>) -> Result<Vec<(String, Option<String>)>, String> {
    let headers = crate::hottext::archive_headers(archive)?;
    if !headers.iter().any(|(m, _)| c_members.contains(m)) {
        return Ok(Vec::new());
    }
    let startup: BTreeMap<String, String> = headers
        .iter()
        .filter(|(m, _)| c_members.contains(m))
        .filter_map(|(m, h)| h.iter().find(|s| startup_section(&s.name)).map(|s| (m.clone(), s.name.clone())))
        .collect();
    let nm = Command::new("nm").arg("-P").arg(archive).output().map_err(|e| format!("nm: {e}"))?;
    if !nm.status.success() {
        return Err(format!("nm -P {} failed", archive.display()));
    }
    let mut symbols = archive_member_symbols(&String::from_utf8_lossy(&nm.stdout));
    let elsewhere: BTreeSet<&String> =
        symbols.iter().filter(|(m, _)| !c_members.contains(*m)).flat_map(|(_, (def, _))| def).collect();
    let duplicate = |m: &String, def: &BTreeSet<String>| {
        c_members.contains(m) && !startup.contains_key(m) && !def.is_empty() && def.iter().all(|s| elsewhere.contains(s))
    };
    let duplicates: BTreeSet<String> = symbols.iter().filter(|(m, (def, _))| duplicate(m, def)).map(|(m, _)| m.clone()).collect();
    let candidates: BTreeSet<String> = startup.keys().chain(&duplicates).cloned().collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    if let Some(m) = candidates.iter().find(|m| headers.iter().filter(|(x, _)| x == *m).count() > 1) {
        return Err(format!("{}: the toolchain's compiler_builtins C object {m} is in it more than once: which copy a link takes is not decided here", archive.display()));
    }
    // A duplicate's own references need nothing once it is out.
    symbols.retain(|m, _| !duplicates.contains(m));
    if let Some(m) = needed_members(&symbols, &startup.keys().cloned().collect()).first() {
        return Err(format!(
            "{}: the library needs the toolchain's compiler_builtins C object {m}, which holds {}: its start-up or exit code would run inside the product",
            archive.display(),
            startup[m]
        ));
    }
    run(Command::new(ar).arg("d").arg(archive).args(&candidates))?;
    Ok(startup.into_iter().map(|(m, s)| (m, Some(s))).chain(duplicates.into_iter().map(|m| (m, None))).collect())
}

/// [`drop_unneeded_builtins_c`] with the toolchain's C objects, for the archive `what` names; prints what it took out.
pub(super) fn leave_out_builtins_c(ar: &str, root: &Path, archive: &Path, what: &str) -> Result<(), String> {
    let c_members = toolchain_builtins_c_members(ar, root)?;
    if c_members.is_empty() {
        return Ok(());
    }
    let mut duplicates = Vec::new();
    for (m, section) in drop_unneeded_builtins_c(ar, archive, &c_members)? {
        match section {
            Some(section) => println!("so: {what}: the toolchain's compiler_builtins C object {m} left out: it holds {section} and no member needs it"),
            None => duplicates.push(m),
        }
    }
    if let Some(first) = duplicates.first() {
        println!("so: {what}: {} of the toolchain's compiler_builtins C objects left out ({first}, ...): another member defines every name they define", duplicates.len());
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
pub(super) fn shared_personality_ref(ar: &str, archive: &Path, work: &Path) -> Result<(), String> {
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
