//! libc.a and the start files: weakened members, product groups, the archive build and its trace layout, crt1 and the static anchors.

use super::*;

/// A copy of `src` in `dst` whose definitions of `names` are weak (`libc.so.6` is linked from it, so its
/// export binding matches glibc's). `libc.a` is weakened wholesale by [`weaken_archive`] instead.
pub(super) fn weaken_names_in_archive(src: &Path, work: &Path, dst: &Path, names: &BTreeSet<String>) -> Result<(), String> {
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
pub(super) const INTERPOSABLE: &[&str] = &["malloc", "free", "calloc", "realloc", "reallocarray", "aligned_alloc", "malloc_usable_size", "memalign", "posix_memalign", "pvalloc", "valloc", "cfree"];

/// The prefix of the library's own name for a function it defines (D-X.14).
pub const OWN_PREFIX: &str = "__niji_libc_";

/// A defined symbol as `readelf -sW` shows it: name, type, bind, section index, value.
pub(super) type SymRow = (String, String, String, String, String);

/// `readelf -sW` of `obj`: every defined symbol.
pub(super) fn symbols_of(obj: &Path) -> Result<Vec<SymRow>, String> {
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
pub(super) fn index_names(headers: Vec<crate::hottext::Shdr>) -> BTreeMap<String, String> {
    headers.into_iter().enumerate().skip(1).map(|(i, h)| (i.to_string(), h.name)).collect()
}

/// Whether a symbol is the library's C-visible name for something (not a mangled Rust name or
/// a versioned one).
pub(super) fn plain(name: &str) -> bool {
    !(name.starts_with("_ZN") || name.starts_with("_R") || name.contains('@') || name.starts_with('.'))
}

/// The `core::`/`alloc::` names `nm -g -C --defined-only` output (`text`) defines: a static
/// `libc.a` must define none globally, or a Rust program's own `core` and `alloc` collide with
/// them ("multiple definition", COPY-FILL-3). Undefined names are ignored, and so are the
/// members of `compiler_builtins` (the toolchain's own objects, archived unchanged: the same
/// objects a Rust program links, so the library adds no definition of its own there).
pub(super) fn exported_rust_std(text: &str) -> Vec<String> {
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
pub(super) fn rust_symbols_stay_local(archive: &Path) -> Result<(), String> {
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
pub(super) fn weaken_archive(src: &Path, work: &Path, dst: &Path) -> Result<(usize, usize), String> {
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
pub(super) const ALWAYS_STAGED: &[&str] = &["include", "uapi"];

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
pub(super) type Identity = (u64, u64, i64, i64, u64);

/// Every file below `release` by its path and identity, but the other commands' directories and [`ALWAYS_STAGED`].
pub(super) fn identities(release: &Path) -> Result<std::collections::BTreeMap<String, Identity>, String> {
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
pub(super) fn left_from_baseline(release: &Path, before: &std::collections::BTreeMap<String, Identity>) -> Result<Vec<String>, String> {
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
pub(super) fn build_archive_locked(root: &Path, product: &Path, out: &Path, rustflags: Option<&str>, profile: Profile, layout: Layout) -> Result<(std::path::PathBuf, (usize, usize), crate::copies::Stats), String> {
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
pub(super) fn trace_layout(root: &Path, product: &Path, profile: Profile) -> Result<(), String> {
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
pub(super) fn tracked_files(root: &Path) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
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
pub(super) fn restore_tracked(root: &Path, before: &std::collections::BTreeMap<String, Vec<u8>>) -> Result<Vec<String>, String> {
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
pub(super) fn finish_archive(root: &Path, archive: &Path, product: &Path, out: &Path, layout: crate::hotlists::Layout) -> Result<(usize, usize), String> {
    let list = match layout {
        Layout::Ungrouped => std::path::PathBuf::new(),
        Layout::Traced => crate::hotlists::path("hot-text.list")?,
    };
    // libc.a is split into section-granular members (D-X.242): a static link takes only the sections it reaches.
    lay_out_archive(root, archive, product, &list, layout, crate::bins::Take::Reached)?;
    let staged = tmp_name(out);
    finish_staged(root, archive, product, out, &staged)
}

/// The layout steps of [`finish_archive`] on `archive`, in place: the hot-text grouping from `list`, the start-up
/// read-only data and the link-edge words. LAYOUT-DYN-TRACE: libc.so.6's own layout runs them on a copy of the
/// archive before grouping, with its own list ([`relayout_libc_so`]). `take` orders the window bins' members
/// ([`crate::bins::Take`]).
pub(super) fn lay_out_archive(root: &Path, archive: &Path, product: &Path, list: &Path, layout: Layout, take: crate::bins::Take) -> Result<(), String> {
    // The functions short programs run, grouped into `.text.hot.*` (PAGEFAULTS-2: fewer text faults).
    let (hot, _) = crate::hottext::group(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), archive, list, &product.join("hot-work"), layout, take)?;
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
    // STATIC-LINK-PULL L1 (D-X.242): last, so every step above edits one object; the checks below see the split.
    let anchors: Vec<&str> = STATIC_ANCHORS.iter().map(|a| a.0).collect();
    let split = crate::arsplit::split_archive(&staged, &anchors)?;
    println!(
        "so: libc.a's Rust object split into {} members, one per allocated section ({} cross-member names, {} FDEs moved, {} kept sections behind {})",
        split.members,
        split.proxies,
        split.fdes,
        split.kept,
        crate::arsplit::KEPT
    );
    rust_symbols_stay_local(&staged)?;
    check_archive_elf(&staged)?;
    boot_anchor_pc_relative(&staged)?;
    publish(&staged, out)?;
    Ok(weak)
}

/// `niji-crt1.o` in `dir`, assembled for the `libc.a` there; returns its `-D` cluster alignments.
pub(super) fn build_crt1(root: &Path, cc: &str, dir: &Path) -> Result<(), String> {
    let crt1 = tmp_name(&dir.join("niji-crt1.o"));
    run(Command::new(cc).arg("-c").arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&crt1))?;
    check_start_file(&crt1)?;
    publish(&crt1, &dir.join("niji-crt1.o"))
}

/// CRT-START-FILES (GitHub #27): the static-link anchors, libc.a's first two members (`entry.S`
/// assembled with `-DNIJI_STATIC_ANCHOR`): (member name, the start symbol it defines, static PIE). Each
/// holds the start-up data clusters' empty anchor sections and the text group's end, which the start
/// objects held before, so that only a static link (the one link that reads libc.a) gets them.
pub(super) const STATIC_ANCHORS: [(&str, &str, bool); 2] = [("niji_static_anchor.o", "__libc_start_main", false), ("niji_static_pie_anchor.o", STATIC_PIE_START, true)];

/// Whether `file` (a link map's input, `.../libc.a(<member>)`) is one of the [`STATIC_ANCHORS`].
pub fn static_anchor_member(file: &str) -> bool {
    STATIC_ANCHORS.iter().any(|a| file.ends_with(&format!("libc.a({})", a.0)))
}

/// STATIC-ARCHIVE-NODEBUG (docs/plans/STATIC-LINK-PULL-DESIGN.md 1.3): strips the `.debug_*` sections of the
/// archive's members. A static link copies them whole into each program though none is mapped. Symbols and
/// allocated sections stay. Run after the utilities, which link the release archive, and only when this build
/// wrote it; [`check_archive_nodebug`] checks the result.
pub(super) fn strip_archive_debug(archive: &Path) -> Result<(), String> {
    let tmp = tmp_name(archive);
    fs::copy(archive, &tmp).map_err(|e| format!("copy {}: {e}", archive.display()))?;
    run(Command::new("strip").arg("--strip-debug").arg("--enable-deterministic-archives").arg(&tmp))?;
    publish(&tmp, archive)
}

/// Assembles the [`STATIC_ANCHORS`] (each start-up data cluster's start alignment from its size over the
/// whole archive, D-X.64) and inserts them ahead of every other member of `archive`, in that order: a
/// static link takes the first member of the index that defines a symbol still undefined, and the start
/// object leaves exactly the anchor's start symbol undefined, so the anchor is libc.a's first input.
pub(super) fn insert_static_anchors(root: &Path, archive: &Path, work: &Path) -> Result<(), String> {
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
pub(super) const START_FILE_ALIGN: u64 = 64;
/// The global definitions a start object may export (a hidden one, such as `niji_eh_frame_start`,
/// exports nothing): `_start`, the data symbols, and gcrt1's `__gmon_start__`.
pub(super) const START_FILE_EXPORTS: [&str; 5] = ["_start", "__data_start", "data_start", "_IO_stdin_used", "__gmon_start__"];

/// CRT-START-FILES (GitHub #27): a start object holds what a program needs of it and nothing that
/// shapes the program beyond that (`readelf -SW -nW -sW` of `obj`, and `_start`'s first bytes).
pub(super) fn check_start_file(obj: &Path) -> Result<(), String> {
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
pub(super) fn check_group_end(obj: &Path) -> Result<(), String> {
    let out = Command::new("readelf").arg("-SW").arg(obj).output().map_err(|e| format!("readelf: {e}"))?;
    group_end_align(&String::from_utf8_lossy(&out.stdout))
        .filter(|&a| a == crate::bins::BIN)
        .map(|_| ())
        .ok_or_else(|| format!("{}: no {} section aligned to {:#x} (csys/src/machine/entry.S)", obj.display(), crate::bins::GROUP_END, crate::bins::BIN))
}

/// The alignment of the [`crate::bins::GROUP_END`] section in `readelf -SW` output (its last column).
pub(super) fn group_end_align(readelf: &str) -> Option<u64> {
    readelf
        .lines()
        .find(|l| l.split_whitespace().any(|f| f == crate::bins::GROUP_END))
        .and_then(|l| l.split_whitespace().last()?.parse().ok())
}
