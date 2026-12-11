//! ld.so: its link, layout and start-up checks, exports, tool-name aliases and pre-relocation code.

use super::*;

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
pub(super) const LD_RUSTFLAGS: &str = "-Crelocation-model=pie\x1f-Ccodegen-units=1";

/// SYS-DBG-PACKAGE-2: line tables for libniji's own crates in the shipped (`release`) products, which
/// libc6-dbg carries and a debugger reads. The product workspace (crates/Cargo.toml) has its own
/// profiles, so the root Cargo.toml's `debug` never reached these builds. A flag, not the profile's
/// `debug` key: cargo hashes profile settings into `-C metadata`, which changes every Rust symbol
/// hash and with it the bytes of the loaded image; the flag changes the debug sections only
/// (measured: every allocated section of every product and archive member identical, the build-id
/// note aside). The `fast` tool profile stays without DWARF.
pub(super) const RELEASE_DEBUG_RUSTFLAGS: &str = "-Cdebuginfo=line-tables-only";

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
pub(super) const KEEP_DEBUG_SECTIONS: &str = "--keep-section=.debug_*";

/// What libc.so.6's post-link checks need besides the object and the tree ([`check_libc_so`]).
pub(super) struct LibcSoChecks {
    pub(super) rodata1_align: u64,
    pub(super) compat: Vec<crate::compat::Entry>,
    pub(super) have: BTreeSet<String>,
}

/// Every check of a linked libc.so.6, and the `.symtab` names it gains ([`name_versioned_defaults`]): one sequence
/// for both links of the library ([`relayout_libc_so`]), so a check added for one holds the other. Returns the
/// number of native exports.
pub(super) fn check_libc_so(root: &Path, so: &Path, c: &LibcSoChecks) -> Result<usize, String> {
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
pub(super) struct LibcRelink {
    pub(super) cc: String,
    pub(super) args: Vec<std::ffi::OsString>,
    pub(super) input: std::path::PathBuf,
    pub(super) out: std::path::PathBuf,
    pub(super) scopes: BTreeMap<(String, String), String>,
    pub(super) checks: LibcSoChecks,
}

/// The exported names of `scopes` ([`libc_scopes`]).
pub(super) fn exported_names(scopes: &BTreeMap<(String, String), String>) -> BTreeSet<String> {
    scopes.keys().map(|(s, _)| s.clone()).collect()
}

/// libc.so.6's link input `input` from a laid-out `archive`, one sequence for both links ([`relayout_libc_so`]):
/// glibc's WEAK exports weak ([`weaken_names_in_archive`]), then every `.data` object a dynamic relocation writes or
/// the library exports moved to the written start-up cluster `.data1` (D-X.224; libc.a keeps its layout), with the
/// `so-only` entries of startup-state.list (getopt's state, D-X.226). `tag` keeps each link's work directories apart.
pub(super) fn prepare_libc_so_input(root: &Path, archive: &Path, product: &Path, tag: &str, input: &Path, scopes: &BTreeMap<(String, String), String>) -> Result<(), String> {
    weaken_names_in_archive(archive, &product.join(format!("weaken-so{tag}")), input, &weak_names(scopes)?)?;
    crate::coldbss::move_relocated_data(&std::env::var("AR").unwrap_or_else(|_| "ar".into()), input, &product.join(format!("reloc-data-work{tag}")), &exported_names(scopes), root)?;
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
pub(super) fn relayout_libc_so(root: &Path, profile: Profile, r: &LibcRelink) -> Result<(), String> {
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
    prepare_libc_so_input(root, &archive, &product, "-dyn", &input, &r.scopes)?;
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

pub(super) fn run_ld(root: &Path, cc: &str, profile: Profile, layout: Layout) -> Result<(), String> {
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
pub(super) struct LdLink {
    pub(super) entry: std::path::PathBuf,
    pub(super) archive: std::path::PathBuf,
    pub(super) map: std::path::PathBuf,
    pub(super) span: std::path::PathBuf,
    pub(super) phase: std::path::PathBuf,
    pub(super) names: std::path::PathBuf,
    /// The build tag the interpreter compares the C library's with ([`tag_object`]).
    pub(super) tag: std::path::PathBuf,
}

impl LdLink {
    pub(super) fn prepare(root: &Path, cc: &str, dir: &Path, raw: &Path, tag: &str) -> Result<LdLink, String> {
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
    pub(super) fn link(&self, cc: &str, entry: &Path, archive: &Path, out: &Path) -> Result<(), String> {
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
pub(super) const LDSO_COLD_BSS: u64 = 4096;

/// DL-23-2: the interpreter's cold tables placed first in `.lbss`, on the page `.bss`'s last words
/// share, which every start writes: `ld::dlopen::NODES`, the first 16 entries of the thread-local
/// module table (written at the start for each object with a `PT_TLS` segment; the C library has
/// none) and then the link-map nodes (176 bytes each), whose first entries the start fills for the
/// debugger rendezvous (program, each start-time object, `ld.so`). After them, at their own pages:
/// the rest of the module table (`ld::THREAD_MODS`) and `ld::readers::TABLE`. Measured on the
/// Skylake-SP host (fast profile, ASLR off, exact fault counts): with `THREAD_MODS` first, the nodes
/// took a page of their own (+1 fault per dynamic start); with the whole of `THREAD_MODS` after the
/// nodes, a start with a `PT_TLS` object took one (+1); with the head inside `NODES`, neither.
pub(super) const LDSO_LBSS_FIRST: &[&str] = &["2ld6dlopen5NODES"];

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
pub(super) fn check_interp_span(path: &Path) -> Result<u64, String> {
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

pub(super) fn check_interp_ro_phase(path: &Path) -> Result<(), String> {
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
pub(super) fn check_ld_units(archive: &Path) -> Result<(), String> {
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
pub(super) fn ldso_layout(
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
pub(super) fn trace_difference(m: &str, prefix: &str, want: &str, got: &str) -> Option<String> {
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
pub(super) fn products_of_this_tree(libc: &Path, tag: &str) -> Result<(), String> {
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
pub(super) fn carries_tag(bytes: &[u8], tag: &str) -> bool {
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
pub(super) fn check_products_tag(release: &Path, tag: &str) -> Result<(), String> {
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
pub(super) fn ldso_prefix() -> String {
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
pub(super) fn ldso_trace(root: &Path, cc: &str, release: &Path, tdir: &Path, lists: &Path, prefix: &str) -> Result<(), String> {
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

/// The symbols the interpreter exports (DL-12, D-27.20), each at the version `spec/abi/versions.tsv`
/// gives it for the interpreter's soname (a `GLIBC_PRIVATE` row at `NIJI_PRIVATE`, R14-12); every
/// other symbol stays local.
/// `__libc_stack_end` and the rseq objects live here, not in `libc.so.6` (R14-12, D-27.26).
/// `_r_debug` and `_dl_debug_state`: the debugger rendezvous (DL-23).
/// `_dl_get_tls_static_info`: the static TLS size and alignment, which sanitizer runtimes look up by
/// name (LDSO-TLS-STATIC-INFO).
pub(super) const LD_EXPORTS: &[&str] = &["__tls_get_addr", "__libc_stack_end", "__rseq_offset", "__rseq_size", "__rseq_flags", "_r_debug", "_dl_debug_state", "_dl_get_tls_static_info"];

/// The interpreter's version script: one node per version of [`LD_EXPORTS`], everything else local.
pub(super) fn ld_version_script(root: &Path, soname: &str) -> Result<String, String> {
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
pub(super) const LD_TOOL_ALIASES: &[(&str, &str)] = &[("strcmp", "niji_machine_ld_strcmp"), ("strlen", "niji_machine_strlen")];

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

pub(super) fn check_interp_tool_names(path: &Path) -> Result<(), String> {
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
pub(super) type SymtabEntry = (usize, Vec<u8>, u64, u64);

/// The `.symtab` of the ELF64 little-endian image `elf`: every symbol's [`SymtabEntry`].
pub(super) fn symtab_entries(elf: &[u8]) -> Result<Vec<SymtabEntry>, String> {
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
pub(super) fn name_versioned_defaults(so: &Path) -> Result<usize, String> {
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
pub(super) fn symbols_with_sizes(readelf: &str) -> Vec<(String, String, String, String, String)> {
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
pub(super) const VALGRIND_LIBC_NAMES: &[&str] = &[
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
pub(super) const VALGRIND_KERNEL_NAMES: &[(&str, &str)] = &[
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
pub(super) fn check_valgrind_string_names(so: &Path) -> Result<(), String> {
    let out = Command::new("readelf").args(["-sW"]).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf -sW {} failed", so.display()));
    }
    valgrind_string_names_errors(&String::from_utf8_lossy(&out.stdout))
        .map_err(|e| format!("{}: the names memcheck replaces (VALGRIND-STRING-REDIRECT): {e}", so.display()))
}

/// The entry primitive of `ld.so` (`machine/entry.S` with `-DNIJI_LD`).
pub(super) const LD_ENTRY: &str = "niji_machine_ld_entry";
/// The Rust start it calls; only its part up to the call of [`LD_RELOCATOR`] runs unrelocated.
pub(super) const LD_START: &str = "niji_ld_start";
/// The relocation loop's function (`bootstrap::relocate_image`, a mangled Rust name).
pub(super) const LD_RELOCATOR: &str = "relocate_image";

/// Design §1 over the linked `ld.so` (D-27.13): no instruction that runs before the relocation loop
/// has finished reads a word a dynamic relocation writes (a GOT slot, a pointer in `.data.rel.ro`):
/// it would still hold its link-time address. Static, over `objdump -d`: the code reached by direct
/// calls and jumps from [`LD_ENTRY`], with [`LD_START`] cut after its call of [`LD_RELOCATOR`].
pub(super) fn check_interp_prerelocation(path: &Path) -> Result<(), String> {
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
pub(super) struct Func<'a> {
    pub(super) name: &'a str,
    pub(super) start: u64,
    pub(super) insns: Vec<(u64, &'a str)>,
}

/// The functions of an `objdump -d --no-show-raw-insn` listing, in address order.
pub(super) fn listing(dis: &str) -> Vec<Func<'_>> {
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
