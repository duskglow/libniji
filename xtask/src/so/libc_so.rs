//! libc.so.6's post-link checks (both links), its relink from its own layout and the published library's plan check.

use super::*;

/// What libc.so.6's post-link checks need besides the object and the tree ([`check_libc_so`]).
pub(super) struct LibcSoChecks {
    pub(super) rodata1_align: u64,
    pub(super) compat: Vec<crate::compat::Entry>,
    pub(super) have: BTreeSet<String>,
    /// D-X.1002: the most pages the RELRO span may take ([`relro_bound`]); `None` where no bound holds.
    pub(super) relro_pages: Option<u64>,
    /// D-X.1002: whether the RELRO ratchets fail the build or are reported ([`RatchetMode::from_env`]).
    pub(super) ratchets: RatchetMode,
}

/// D-X.1002: the RELRO page bound a `profile`'s libc.so.6 is held to: [`LIBC_RELRO_PAGES`] for the shipped
/// profile (the fast one lays data out otherwise and is not shipped). It goes into [`LibcSoChecks`], which every
/// link of the library is checked with ([`check_libc_so`]), so the library that is published, whichever link
/// made it, is held to it.
pub(super) fn relro_bound(profile: Profile) -> Option<u64> {
    (profile == Profile::Release).then_some(LIBC_RELRO_PAGES)
}

/// D-X.1002: `map` ([`check_relocated_data`]) within the bound of `c` ([`LibcSoChecks::relro_pages`]), enforced
/// or reported as `c` says ([`LibcSoChecks::ratchets`]); under [`RatchetMode::Report`] a span over it is the
/// warning returned.
pub(super) fn relro_bound_errors(map: &RelroMap, c: &LibcSoChecks) -> Result<Option<String>, String> {
    c.relro_pages.map_or(Ok(None), |bound| relro_pages_errors(map, bound, c.ratchets))
}

/// Every check of a linked libc.so.6, and the `.symtab` names it gains ([`name_versioned_defaults`]): one sequence
/// for both links of the library ([`relayout_libc_so`]), so a check added for one holds the other. Returns the
/// number of native exports. The RELRO map ([`check_relocated_data`]) is held to `c`'s bound here.
pub(super) fn check_libc_so(root: &Path, so: &Path, c: &LibcSoChecks) -> Result<usize, String> {
    check_debug_reader_rodata(so)?;
    check_valgrind_string_names(so)?;
    check_rodata1_anchor(so, c.rodata1_align)?;
    check_read_only_segment(so)?;
    check_segment_gaps(so)?;
    check_executable_segment(so)?;
    let copies = super::copyreloc::check_copy_objects(so)?;
    check_rw_file_page_end(so)?;
    let (limit, section) = (super::copyreloc::COPY_ALIGN_LIMIT, super::copyreloc::COPY_SECTION);
    let what = "each program copy aligned to at most twice its own or";
    println!("so: {copies} linkable exported objects: {what} {limit}, the writable ones in {section} (D-X.1012)");
    let relro = check_relocated_data(so)?;
    // D-X.1002: the RELRO ratchet (docs/plans/RELRO-TABLES.md), on every link (the relink is the one published).
    let warning = relro_bound_errors(&relro, c).map_err(|e| format!("{}: {e}", so.display()))?;
    if let Some(bound) = c.relro_pages {
        println!("so: {} RELRO spans {} pages ({:#x} bytes; {} written, {} relocated words), bound {bound} (D-X.1002)", so.display(), relro.pages, relro.span, relro.written, relro.words);
    }
    if let Some(w) = warning {
        eprintln!("so: {w} ({})", so.display());
    }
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
/// `so.` phase sections (getopt's state, D-X.226, D-X.243). `tag` keeps each link's work directories apart.
pub(super) fn prepare_libc_so_input(archive: &Path, product: &Path, tag: &str, input: &Path, scopes: &BTreeMap<(String, String), String>) -> Result<(), String> {
    weaken_names_in_archive(archive, &product.join(format!("weaken-so{tag}")), input, &weak_names(scopes)?)?;
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    crate::coldbss::move_relocated_data(&ar, input, &product.join(format!("reloc-data-work{tag}")),
        &exported_names(scopes))?;
    // D-X.1012: the exported writable objects into their own small-aligned section (RW_FILE_TO_PAGE_END).
    let moved = super::copyreloc::move_copy_objects(&ar, input, &product.join(format!("copy-objects-work{tag}")),
        &exported_names(scopes))?;
    println!("so: {} copy-relocatable objects in {} (D-X.1012): {}", moved.len(), super::copyreloc::COPY_SECTION,
        moved.join(" "));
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
    lay_out_archive(root, &archive, &product, &so_list, Layout::Traced, crate::bins::Take::All)?;
    let input = product.join("libc-so-dyn-input.a");
    prepare_libc_so_input(&archive, &product, "-dyn", &input, &r.scopes)?;
    let placed = check_plan_definitions(&input, &dir.join(crate::bins::PLAN))?;
    println!("so: libc.so.6's plan: each of its {placed} functions is the definition the link takes");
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

/// One row of a window-bin plan ([`crate::bins::PLAN`]): the function it places, the list key of a member
/// (`.text.sorted.h<key>.<name>`; `None` for a filler's `.text.<name>`) and its bytes.
struct PlanRow<'a> {
    name: &'a str,
    key: Option<&'a str>,
    bytes: u64,
}

/// The rows of the window-bin plan `plan` (`<bin> TAB <section> TAB <bytes> ...`; `#` comments and blank lines
/// skipped), each parsed or an error naming it.
fn plan_rows(plan: &str) -> impl Iterator<Item = Result<PlanRow<'_>, String>> {
    plan.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| {
        let (sec, bytes) = match l.split('\t').collect::<Vec<_>>()[..] {
            [_, sec, bytes, ..] => (sec, bytes.parse::<u64>().map_err(|e| format!("plan row {l:?}: {e}"))?),
            _ => return Err(format!("plan row {l:?}: not <bin> <section> <bytes> ...")),
        };
        let sorted = sec.strip_prefix(".text.sorted.h").and_then(|r| r.split_once('.'));
        let name = sorted.map(|(_, n)| n).or_else(|| sec.strip_prefix(".text.")).ok_or_else(|| format!("plan row {l:?}: not a text section"))?;
        Ok(PlanRow { name, key: sorted.map(|(k, _)| k), bytes })
    })
}

/// A function definition in a link's input archive ([`archive_definitions`]): the member, the symbol's
/// binding (`STB_GLOBAL` = 1, `STB_WEAK` = 2, ...) and the name of the section holding it.
pub(crate) struct Def {
    pub(crate) member: String,
    pub(crate) bind: u8,
    pub(crate) section: String,
}

/// LAYOUT-DYN-TRACE: the plan places each function by renaming the section of one definition of it; the
/// whole-archive link takes the first strong (global) definition of a name, else its first weak one. This is
/// an error when that definition is in no grouped section (`.text.sorted.*`; an entry label may sit in another
/// function's): the link would keep a copy outside the group (a toolchain object with a strong copy of a weak
/// builtin, in plain `.text`). `defs`: each plan function's definitions in link order. Returns the plan
/// functions checked.
pub(crate) fn plan_definition_errors(plan: &str, defs: &BTreeMap<String, Vec<Def>>) -> Result<usize, String> {
    let mut checked = 0;
    for row in plan_rows(plan) {
        let name = row?.name;
        let Some(list) = defs.get(name) else { continue };
        let Some(taken) = list.iter().find(|d| d.bind == 1).or_else(|| list.first()) else { continue };
        checked += 1;
        if !taken.section.starts_with(".text.sorted.") {
            let kind = if taken.bind == 1 { "strong" } else { "first weak" };
            return Err(format!(
                "the plan places {name}, but the link takes the {kind} definition in {}, section {}, which the plan \
                 does not place: another definition of the name outranks the section the plan renamed",
                taken.member, taken.section
            ));
        }
    }
    Ok(checked)
}

/// The global and weak function definitions (`STT_FUNC`, `STT_GNU_IFUNC`) of each name in `names` in the archive
/// at `path`, in archive order, for [`plan_definition_errors`].
pub(crate) fn archive_definitions(
    path: &Path,
    names: &std::collections::BTreeSet<&str>,
) -> Result<BTreeMap<String, Vec<Def>>, String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out: BTreeMap<String, Vec<Def>> = BTreeMap::new();
    for (m, b) in crate::hottext::ar_members(&data).map_err(|e| format!("{}: {e}", path.display()))? {
        if !b.starts_with(b"\x7fELF") {
            continue;
        }
        let bad = || format!("{}({m}): not a well-formed ELF64 little-endian object", path.display());
        let headers = crate::hottext::elf_headers(b).ok_or_else(bad)?;
        for s in crate::hottext::elf_symbols(b).ok_or_else(bad)? {
            if matches!(s.bind, 1 | 2 | 10) && matches!(s.kind, 2 | 10) && names.contains(s.name.as_str()) {
                let section = headers.get(s.section).ok_or_else(bad)?.name.clone();
                out.entry(s.name).or_default().push(Def { member: m.clone(), bind: s.bind, section });
            }
        }
    }
    Ok(out)
}

/// [`plan_definition_errors`] of the plan at `plan` over the link input archive `input`.
fn check_plan_definitions(input: &Path, plan: &Path) -> Result<usize, String> {
    let text = fs::read_to_string(plan).map_err(|e| format!("{}: {e}", plan.display()))?;
    let names = plan_rows(&text).filter_map(Result::ok).map(|r| r.name).collect();
    plan_definition_errors(&text, &archive_definitions(input, &names)?)
        .map_err(|e| format!("{}: not linkable as {} lays it out (LAYOUT-DYN-TRACE): {e}", input.display(), plan.display()))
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
    for row in plan_rows(plan) {
        let PlanRow { name, key, bytes } = row?;
        let Some(&a) = addr.get(name) else { continue };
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
