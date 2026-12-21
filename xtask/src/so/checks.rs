//! Checks of the built objects and images: archive members, anchors, link edges, the unwinder, segments and read-only data.

use super::*;

/// Every member of the `ar` archive `path` must be an ELF object (`\x7fELF`). The symbol-table
/// and long-name members are skipped. A zeroed member means the archive was written to while it
/// was being rebuilt (two product builds at once); it is reported here, not as a later
/// `readelf: wrong magic bytes`.
pub(super) fn check_archive_elf(path: &Path) -> Result<(), String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    archive_elf_errors(&data).map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) fn archive_elf_errors(data: &[u8]) -> Result<(), String> {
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
pub(super) const BOOT_ANCHOR: &str = "niji_link_image_header";
pub(super) const BOOT_ANCHOR_TARGET: &str = "__ehdr_start";

/// D-27.10: the archive member defining [`BOOT_ANCHOR`] (`csys/src/adapter/image_anchor.c`, alone
/// in its file) references [`BOOT_ANCHOR_TARGET`] and has no GOT-typed relocation. A static PIE
/// runs that function before its GOT is relocated: a GOT-indirect read there returns the
/// link-time address (a weak declaration of the symbol makes the compiler emit one).
pub(super) fn boot_anchor_pc_relative(archive: &Path) -> Result<(), String> {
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
pub(super) fn start_object_pc_relative(object: &Path) -> Result<(), String> {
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
pub(super) const START_FILES: [&str; 4] = ["crti", "crtn", "Mcrt1", "unwinder"];

/// The relocating start that `niji-rcrt1.o`'s `_start` calls (D-27.10).
pub(super) const STATIC_PIE_START: &str = "niji_start_main_static_pie";

/// Symbols defined (globally) in an archive or object, by `nm`.
pub(super) fn defined(path: &Path) -> Result<BTreeSet<String>, String> {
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
pub(super) fn check_compat_exports(root: &Path, so: &Path, lib: &str, compat: &[crate::compat::Entry]) -> Result<usize, String> {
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

/// The name every link-edge static carries (D-22.16): a `#[used]` Rust static whose only job is
/// an undefined symbol in its object, so that a static link taking the object also takes the
/// archive member defining that symbol (`NIJI_LINK_EDGE_PTHREAD_ONCE`: the keys pull
/// machine/once.S). Its 8-byte word is never read.
pub(super) const LINK_EDGE: &str = "NIJI_LINK_EDGE_";

/// Marks each link-edge static's section (`.data.rel.ro.<mangled name>`) `SHF_EXCLUDE` in
/// `archive`: the linker then puts neither the word nor its relocation in any program or in
/// `libc.so.6` (`#[used]` makes the section `SHF_GNU_RETAIN`, so `--gc-sections` alone keeps it,
/// and in `libc.so.6` it would cost a `R_X86_64_RELATIVE` relocation at every start), while the
/// object's undefined symbol still pulls the member. Returns the number of such sections; an
/// archive with none, or one the flag did not reach, is an error.
pub(super) fn exclude_link_edges(archive: &Path) -> Result<usize, String> {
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
pub(super) fn check_no_link_edge(so: &Path) -> Result<(), String> {
    let out = Command::new("nm").arg(so).output().map_err(|e| format!("nm: {e}"))?;
    match String::from_utf8_lossy(&out.stdout).lines().find(|l| l.contains(LINK_EDGE)) {
        Some(l) => Err(format!("{} carries a link-edge word: {l}", so.display())),
        None => Ok(()),
    }
}

/// The unwinder entries libc.a refers to weakly (machine/unwinder.S, D-22.21).
pub(super) const STATIC_UNWINDER: [&str; 2] = ["_Unwind_ForcedUnwind", "_Unwind_GetCFA"];

/// The source of the unwinder entries (D-22.21) and the libc.a member made from it.
pub(super) const UNWINDER_SRC: &str = "csys/src/machine/unwinder.S";
pub(super) const UNWINDER_MEMBER: &str = "niji-unwinder.o";
/// The entry the library's thread exit calls (machine/unwinder.S).
pub(super) const UNWINDER_ENTRY: &str = "niji_machine_unwind_force";

/// D-22.21: adds to the published `archive` the member [`UNWINDER_MEMBER`], machine/unwinder.S
/// assembled with -DNIJI_STATIC_ARCHIVE (weak references to [`STATIC_UNWINDER`]); the C layer
/// leaves the file out of the library product, so the archive's thread exit refers to its
/// entries undefined. Before, no member may define [`UNWINDER_ENTRY`] (under any prefix) and
/// some member must refer to it; after, the new member must be the archive's only reference to
/// [`STATIC_UNWINDER`], a weak one each; anything else is an error.
pub(super) fn static_unwinder_member(root: &Path, archive: &Path, work: &Path) -> Result<(), String> {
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
pub(super) const REALLOC_SRC: &str = "csys/src/machine/realloc.S";
pub(super) const REALLOC_MEMBER: &str = "niji-realloc.o";
/// The absolute symbol [`REALLOC_MEMBER`] defines and libc.so.6's link defines too: the routing word's
/// initial value as its address (crates/boundary/src/caller_alloc.rs `REALLOC_OWN_ADDR`).
pub const REALLOC_OWN_NAME: &str = "__niji_realloc_own";
/// Its value, the closed state: heap.rs `REALLOC_OWN_VALUE` (`RESERVE_OPEN + 1`), which
/// `realloc_own_value_matches_the_heap` keeps equal to this.
pub const REALLOC_OWN_VALUE: u64 = 0xfff9;
/// The weak value the static anchors (csys/src/machine/entry.S, `NIJI_STATIC_ANCHOR`) give
/// [`REALLOC_OWN_NAME`]: all ones, the routed state. It stands when the program defines `realloc`,
/// so that the link takes no [`REALLOC_MEMBER`].
pub(super) const REALLOC_ROUTED_VALUE: i64 = -1;

/// D-X.225: makes a static program's link decide its allocation route. In the published `archive`,
/// the member defining `realloc` (weak, the Rust crate's) has the definition renamed to the library's
/// own name `__niji_libc_realloc` (still weak) and so loses `realloc` itself. The rename also moves
/// that member's own references: the only one allowed is an address load (`R_X86_64_REX_GOTPCRELX`,
/// `heap::entry_points`, MALLOC_TRACE's caller search, which wants the body a frame runs in, not the
/// thunk, a `jmp` that leaves no frame); a call (any other relocation type) is an error, as it would
/// no longer reach a replacement. Every reference to [`REALLOC_OWN_NAME`] is made weak; [`REALLOC_MEMBER`] (`realloc: jmp __niji_libc_realloc`, weak, and
/// the marker at [`REALLOC_OWN_VALUE`]) is appended. A static link takes it only when the program
/// leaves `realloc` undefined. Anything else found before or after is an error.
pub(super) fn static_realloc_member(root: &Path, archive: &Path, work: &Path) -> Result<(), String> {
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
/// user instructions, the loader's extra mapping). Placed first, the group leads the read-only data, after the
/// zero lead that starts the segment, and `.rodata` follows it without a gap.
/// VALGRIND-DBG-RODATA (D-X.150): the group's output section is [`LIBC_SO_STARTUP_RO`], not `.rodata1`.
/// D-X.288: the read-only segment starts on the text's next page with [`RO_LEAD`] up to the group's
/// alignment, so no reserved page between them is left unmapped.
pub(super) const RODATA1_FIRST: &str = "SECTIONS\n{\n  .niji_ro_lead ALIGN(CONSTANT (MAXPAGESIZE)) : { KEEP(*(.niji_ro_lead)) . = ALIGN(ALIGNOF(.startup_ro)); }\n  .startup_ro : { *(.rodata1) }\n}\nINSERT BEFORE .rodata;\n";

/// D-X.288: the output section that leads the read-only PT_LOAD of libc.so.6 and the interpreter.
/// It starts on the page after the text and holds zero file bytes up to where the read-only data's alignment or
/// phase puts its first section, so the segments meet with no unmapped page between them (a loader's reservation
/// left `PROT_NONE`, or free address space where the kernel maps the interpreter). GNU ld gives an output section
/// with no input no read-only flags, and so the link takes the empty input section of [`ro_lead_object`]. Never
/// executable: it starts on a page of its own after the text, which ends the executable segment.
pub(super) const RO_LEAD: &str = ".niji_ro_lead";

/// The output-section line of [`RO_LEAD`] for a linker-script fragment, the padding ending at `end` (an expression).
pub(super) fn ro_lead_section(end: &str) -> String {
    format!("  {RO_LEAD} ALIGN(CONSTANT (MAXPAGESIZE)) : {{ KEEP(*({RO_LEAD})) . = {end}; }}\n")
}

/// The object holding the empty read-only input section [`RO_LEAD`] takes (made in `dir`).
pub(super) fn ro_lead_object(cc: &str, dir: &Path) -> Result<PathBuf, String> {
    let (s, o) = (dir.join("ro-lead.s"), dir.join("ro-lead.o"));
    fs::write(&s, format!("\t.section {RO_LEAD},\"a\",@progbits\n\t.section .note.GNU-stack,\"\",@progbits\n")).map_err(|e| format!("{}: {e}", s.display()))?;
    run(Command::new(cc).arg("-c").arg(&s).arg("-o").arg(&o))?;
    Ok(o)
}

/// `LOAD off vaddr paddr filesz memsz flags align` rows of `readelf -lW` text: (vaddr, memsz, flags), the flags
/// as one word (`RE`).
fn load_rows(phdrs: &str) -> Vec<(u64, u64, String)> {
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
    phdrs
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.first() == Some(&"LOAD") && w.len() >= 8).then_some(())?;
            Some((hex(w[2])?, hex(w[5])?, w[6..w.len() - 1].concat()))
        })
        .collect()
}

/// D-X.288: `so`'s PT_LOADs leave no page unmapped between them ([`segment_gap_errors`]), and the zero lead that
/// closes the gap is read-only file data ([`ro_lead_errors`]).
pub(super) fn check_segment_gaps(so: &Path) -> Result<(), String> {
    let ph = Command::new("readelf").arg("-lW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    segment_gap_errors(&String::from_utf8_lossy(&ph.stdout))
        .and_then(|()| ro_lead_errors(&String::from_utf8_lossy(&secs.stdout)))
        .map_err(|e| format!("{}: {e} (RO_LEAD in xtask/src/so/checks.rs)", so.display()))
}

/// The check of [`RO_LEAD`] on `readelf -SW` text: the section is there, `PROGBITS`, flags exactly `A`. Linked
/// without its read-only input ([`ro_lead_object`]) GNU ld gives the padding other flags (writable `NOBITS`, or the
/// text's), which still closes the gap but maps the padding writable or executable.
pub fn ro_lead_errors(sections: &str) -> Result<(), String> {
    let row = sections
        .lines()
        .find_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            (g.first() == Some(&RO_LEAD)).then_some(g)
        })
        .ok_or_else(|| format!("no {RO_LEAD} section"))?;
    match (row.get(1), row.get(6)) {
        (Some(&"PROGBITS"), Some(&"A")) => Ok(()),
        (ty, flags) => Err(format!("{RO_LEAD} is {} with flags {}, not PROGBITS A: its padding is not read-only file data (lead object not linked?)", ty.unwrap_or(&"?"), flags.unwrap_or(&"?"))),
    }
}

/// The check of [`check_segment_gaps`] on `readelf -lW` text: each PT_LOAD starts on the page the one before it
/// ends on, or the next. A gap would be one more mapping per load (a loader's `PROT_NONE` remainder) or free
/// address space inside the image where the kernel maps it, and its size would follow the text's.
pub fn segment_gap_errors(phdrs: &str) -> Result<(), String> {
    let loads = load_rows(phdrs);
    if loads.is_empty() {
        return Err("no PT_LOAD".into());
    }
    for w in loads.windows(2) {
        let (end, next) = ((w[0].0 + w[0].1).next_multiple_of(0x1000), w[1].0 & !0xfff);
        if end != next {
            return Err(format!("{:#x} bytes between the PT_LOAD ending at page {end:#x} and the one at {:#x} are not mapped by either: the image has a gap", next.wrapping_sub(end), w[1].0));
        }
    }
    Ok(())
}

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
pub(super) fn check_debug_reader_rodata(so: &Path) -> Result<(), String> {
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    debug_reader_rodata_errors(&String::from_utf8_lossy(&secs.stdout)).map_err(|e| format!("{}: {e} (LIBC_SO_STARTUP_RO in xtask so)", so.display()))
}

/// After-build check: no member of the shipped `libc.a` has a `.debug_*` section.
pub(super) fn check_archive_nodebug(archive: &Path) -> Result<(), String> {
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
pub(super) const PLT_AFTER_TEXT: &str = "SECTIONS\n{\n  .plt : { *(.plt) *(.iplt) }\n  .plt.got : { *(.plt.got) }\n  .plt.sec : { *(.plt.sec) }\n}\nINSERT AFTER .text;\n";

/// LDSO-NO-TAIL-ZERO (D-X.252): the linker-script fragment both libc.so.6 links add: `.data1` (the written start-up
/// cluster, the last section with file bytes in the writable segment) padded with zero file bytes to its page end,
/// so the writable PT_LOAD's file part ends on a page and `.bss` starts the next one. A loader zeroes the bytes
/// from the file part's end to that page's end at every load, a memset whose length (0 to 4095 bytes, so its
/// cost) followed the layout; with no such bytes it zeroes nothing. 4 KiB: the x86-64 page.
/// D-X.1012: the copy-relocatable objects follow `.data1` in their own output sections, by alignment then name
/// ([`super::copyreloc`]): those with file bytes end the file part on the page (the `ALIGN` leaves the section's
/// alignment theirs), the zero-initialised ones start the zero part, before `.bss`. With no copy object holding
/// file bytes ld gives `.niji_copy` none, so the pad is lost: libc.so.6 always has some, and
/// [`super::copyreloc::check_copy_objects`] runs before [`check_rw_file_page_end`] to name a move that did not happen.
pub(super) const RW_FILE_TO_PAGE_END: &str = "SECTIONS\n{\n  .data1 : { *(.data1) }\n  .niji_copy : { *(SORT_BY_ALIGNMENT(SORT_BY_NAME(.niji_copy.*))) . = ALIGN(0x1000); }\n  .niji_copy_bss : { *(SORT_BY_ALIGNMENT(SORT_BY_NAME(.niji_copy_bss.*))) }\n}\nINSERT AFTER .data;\n";

/// The linker-script fragment that ends libc.so.6's RELRO with `.dynamic`, which the loader reads but never
/// writes: the relocated sections (`.data.rel.ro`, `.got`) come first and take the fewest pages, so a tail of
/// `.got` cannot write a RELRO page of its own at every start ([`relocated_data_errors`]).
pub(super) const RELRO_DYNAMIC_LAST: &str = "SECTIONS\n{\n  .dynamic : { *(.dynamic) }\n}\nINSERT AFTER .got;\n";

/// `.lbss` of `so` starts on the page `.bss` ends on ([`lbss_head_errors`]).
pub(super) fn check_lbss_head(so: &Path) -> Result<(), String> {
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    lbss_head_errors(&String::from_utf8_lossy(&secs.stdout)).map_err(|e| format!("{}: {e} (xtask/src/coldbss.rs move_page_cold)", so.display()))
}

/// The check of [`check_lbss_head`] on `readelf -SW` text: when `.bss` ends inside a page, `.lbss` starts on
/// that page, so the head of its first table shares the page `.bss`'s last words already write.
pub fn lbss_head_errors(sections: &str) -> Result<(), String> {
    let find = |n: &str| {
        sections.lines().find_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            (g.first() == Some(&n)).then_some(())?;
            Some((u64::from_str_radix(g.get(2)?, 16).ok()?, u64::from_str_radix(g.get(4)?, 16).ok()?))
        })
    };
    let (Some((bss, size)), Some((lbss, _))) = (find(".bss"), find(".lbss")) else { return Ok(()) };
    let end = bss + size;
    if end % 4096 != 0 && lbss > (end | 0xfff) {
        return Err(format!(".lbss at {lbss:#x}, past the page .bss ends on ({end:#x}): a page-aligned table left in .lbss"));
    }
    Ok(())
}

/// LDSO-NO-TAIL-ZERO: no PT_LOAD of `so` leaves the loader bytes to zero on its last file page ([`RW_FILE_TO_PAGE_END`]).
pub(super) fn check_rw_file_page_end(so: &Path) -> Result<(), String> {
    let ph = Command::new("readelf").arg("-lW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    rw_file_tail_errors(&String::from_utf8_lossy(&ph.stdout)).map_err(|e| format!("{}: {e} (RW_FILE_TO_PAGE_END in xtask so)", so.display()))
}

/// The check of [`check_rw_file_page_end`] on `readelf -lW` text: every PT_LOAD with zero fill (`p_memsz >
/// p_filesz`) and file bytes ends its file part on a 4 KiB page.
pub fn rw_file_tail_errors(phdrs: &str) -> Result<(), String> {
    let hex = |w: &str| u64::from_str_radix(w.trim_start_matches("0x"), 16).ok();
    let mut loads = 0;
    for l in phdrs.lines() {
        // `LOAD off vaddr paddr filesz memsz flags align`
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.first() != Some(&"LOAD") || w.len() < 8 {
            continue;
        }
        loads += 1;
        let (Some(vaddr), Some(filesz), Some(memsz)) = (hex(w[2]), hex(w[4]), hex(w[5])) else {
            return Err(format!("unreadable program header line `{}`", l.trim()));
        };
        let end = vaddr.wrapping_add(filesz);
        let tail = end.wrapping_neg() & 0xfff;
        if memsz > filesz && filesz > 0 && tail != 0 {
            return Err(format!("the PT_LOAD at {vaddr:#x} ends its file bytes at {end:#x}, {tail} bytes before their page's end: the loader zeroes them at every start"));
        }
    }
    if loads == 0 { Err("no PT_LOAD".into()) } else { Ok(()) }
}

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
pub(super) fn libc_dynamic_list() -> String {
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
pub(super) fn check_self_binding(so: &Path) -> Result<usize, String> {
    let text = |args: &[&str]| -> Result<String, String> {
        let o = Command::new("readelf").args(args).arg(so).output().map_err(|e| format!("readelf: {e}"))?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    self_binding_errors(&text(&["-rW"])?, &text(&["--dyn-syms", "-W"])?).map_err(|e| format!("{}: {e} (LIBC_PREEMPTIBLE in xtask so)", so.display()))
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
pub(super) fn check_executable_segment(so: &Path) -> Result<(), String> {
    let ph = Command::new("readelf").arg("-lW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    executable_segment_errors(&String::from_utf8_lossy(&ph.stdout)).map_err(|e| format!("{}: {e} (PLT_AFTER_TEXT in xtask so)", so.display()))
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

/// A section header of `readelf -SW`: name, type, address, file offset and size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub kind: String,
    pub addr: u64,
    pub off: usize,
    pub size: usize,
}

impl Section {
    /// Whether `a` lies in the section's address range (an unallocated section holds none).
    pub fn holds(&self, a: u64) -> bool {
        self.addr != 0 && (self.addr..self.addr + self.size as u64).contains(&a)
    }
}

/// The section headers of `readelf -SW` text (`[Nr] Name Type Address Off Size ...`).
pub fn sections(readelf_sw: &str) -> Vec<Section> {
    readelf_sw
        .lines()
        .filter_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            let hex = |i: usize| u64::from_str_radix(g.get(i)?, 16).ok();
            Some(Section { name: g.first()?.to_string(), kind: g.get(1)?.to_string(), addr: hex(2)?, off: usize::try_from(hex(3)?).ok()?, size: usize::try_from(hex(4)?).ok()? })
        })
        .collect()
}

/// The addresses the dynamic relocations of an object write: the targets of its `RELR` and `RELA` sections
/// in `secs`, read from the object's `bytes`.
pub fn dynamic_targets(secs: &[Section], bytes: &[u8]) -> Result<Vec<u64>, String> {
    let word = |w: &[u8], at: usize| w.get(at..at + 8)?.try_into().ok().map(u64::from_le_bytes);
    let mut targets = Vec::new();
    for s in secs {
        let words = || bytes.get(s.off..s.off.saturating_add(s.size)).ok_or_else(|| format!("{}: outside the file", s.name));
        match s.kind.as_str() {
            "RELR" => targets.extend({ let w = words()?; relr_targets((0..w.len() / 8).filter_map(|i| word(w, 8 * i))) }),
            "RELA" => { let w = words()?; targets.extend((0..w.len() / 24).filter_map(|i| word(w, 24 * i))) },
            _ => {}
        }
    }
    Ok(targets)
}

/// LIBC-DATA-STARTUP-PAGES (D-X.224): no dynamic relocation of `so` writes into `.data`, `.data1` (the
/// written start-up cluster, which holds the relocated writable objects) starts a page, and the relocations
/// into RELRO write no more pages than its relocated sections need together. Each error names its fix site.
/// Returns `so`'s RELRO map ([`relro_map`]) from the same read, for the bound of D-X.1002.
pub(super) fn check_relocated_data(so: &Path) -> Result<RelroMap, String> {
    let out = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("{}: readelf -SW failed: {}", so.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    let bytes = fs::read(so).map_err(|e| format!("{}: {e}", so.display()))?;
    let secs = sections(&String::from_utf8_lossy(&out.stdout));
    let checked = dynamic_targets(&secs, &bytes).and_then(|t| relocated_data_errors(&secs, &t).and_then(|()| relro_map(&secs, &t)));
    checked.map_err(|e| format!("{}: {e}", so.display()))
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

/// The check of [`check_relocated_data`] on an object's sections and dynamic relocation `targets`
/// ([`dynamic_targets`]): none inside `.data`, `.data1` page-aligned, and the RELRO pages written no more
/// than the sections with targets need when they lie together.
pub fn relocated_data_errors(secs: &[Section], targets: &[u64]) -> Result<(), String> {
    let find = |n: &str| secs.iter().find(|s| s.name == n);
    let data1 = find(".data1").ok_or("no .data1 section (the written start-up cluster)")?.addr;
    if data1 % 4096 != 0 {
        return Err(format!(".data1 at {data1:#x}, not on a page: its anchor (entry.S with NIJI_LIBC_SO) is missing (fix: entry.S)"));
    }
    let Some(data) = find(".data") else { return Ok(()) };
    let inside: Vec<String> = targets.iter().filter(|a| data.holds(**a)).map(|a| format!("{a:#x}")).collect();
    if !inside.is_empty() {
        return Err(format!("{} dynamic relocations write into .data ({}): each such page is written at every start (fix: xtask/src/coldbss.rs move_relocated_data)", inside.len(), inside.join(", ")));
    }
    // RELRO (the sections below `.data`) written on the fewest pages: those holding a target, against what
    // the sections with targets take when they lie together ([`RELRO_DYNAMIC_LAST`]).
    let below: Vec<&Section> = secs.iter().filter(|s| s.addr != 0 && s.addr < data.addr && targets.iter().any(|a| s.holds(*a))).collect();
    let Some(lo) = below.iter().map(|s| s.addr).min() else { return Ok(()) };
    let bytes: u64 = below.iter().map(|s| s.size as u64).sum();
    let least = ((lo & 0xfff) + bytes).div_ceil(4096);
    let pages: BTreeSet<u64> = targets.iter().filter(|a| below.iter().any(|s| s.holds(**a))).map(|a| a & !0xfff).collect();
    if pages.len() as u64 > least {
        let names: Vec<&str> = below.iter().map(|s| s.name.as_str()).collect();
        return Err(format!("relocations write {} RELRO pages where {} hold {} ({bytes:#x} bytes): a section without targets lies between them (fix: the RELRO_DYNAMIC_LAST link order, xtask/src/so/checks.rs and xtask/src/so.rs)", pages.len(), least, names.join(", ")));
    }
    Ok(())
}

/// D-X.1002: the most pages libc.so.6's RELRO span (from its first relocated page to the
/// end of `.dynamic`) may take. Each is faulted at every dynamic start (written by the relocation pass, or read
/// for `.dynamic`). A ratchet: a story that shrinks RELRO lowers it (docs/plans/RELRO-TABLES.md).
pub const LIBC_RELRO_PAGES: u64 = 4;

/// D-X.1002: the relocated words into `.rodata` that libc.so.6's link input holds in string tables
/// ([`string_table_words`]) outside [`STRING_TABLE_ABI`]; the count must equal it. The tables still counted
/// are those docs/plans/RELRO-TABLES.md converts in later stories; each lowers it. A ratchet.
pub const LIBC_RELRO_STRING_WORDS: usize = 206;

/// A `.data.rel.ro` input section with at least this many relocations into `.rodata` is a string table.
pub const STRING_TABLE_MIN: usize = 8;

/// The string tables that must stay pointers (docs/plans/RELRO-TABLES.md section 2): exported objects of type
/// `const char *const []` that programs index directly (input sections `.data.rel.ro.<symbol>`).
pub const STRING_TABLE_ABI: [&str; 3] = ["sys_errlist", "sys_siglist", "sys_sigabbrev"];

/// libc.so.6's RELRO as the loader writes it: the span's bytes and pages, the pages written and the words.
#[derive(Debug, PartialEq, Eq)]
pub struct RelroMap {
    pub span: u64,
    pub pages: u64,
    pub written: usize,
    pub words: usize,
}

/// The RELRO span of an object's sections and dynamic relocation `targets`: from the first page a target
/// below the end of `.dynamic` lies on, to the end of `.dynamic`.
pub fn relro_map(secs: &[Section], targets: &[u64]) -> Result<RelroMap, String> {
    let dynamic = secs.iter().find(|s| s.name == ".dynamic").ok_or("no .dynamic section")?;
    let dyn_end = dynamic.addr + dynamic.size as u64;
    let relro: BTreeSet<u64> = targets.iter().copied().filter(|a| *a < dyn_end && secs.iter().any(|s| s.addr <= dynamic.addr && s.holds(*a))).collect();
    let lo = relro.first().map_or(dynamic.addr, |a| a & !0xfff);
    let written = relro.iter().map(|a| a & !0xfff).collect::<BTreeSet<u64>>().len();
    Ok(RelroMap { span: dyn_end - lo, pages: dyn_end.div_ceil(4096) - lo / 4096, written, words: relro.len() })
}

/// D-X.1002: the variable that selects how `cargo xtask so` applies the RELRO ratchets ([`RatchetMode`]).
/// tools/deb/build.sh defaults it to `report`.
pub const LAYOUT_RATCHETS_ENV: &str = "NIJI_LAYOUT_RATCHETS";

/// The prefix of a RELRO ratchet's finding in a build that reports it ([`RatchetMode::Report`]), for a build
/// log reader to find.
pub const RATCHET_WARNING: &str = "WARNING: layout ratchet not enforced (NIJI_LAYOUT_RATCHETS=report, D-X.1002):";

/// D-X.1002: how the RELRO ratchets ([`relro_pages_errors`], [`string_table_errors`], [`switch_table_errors`]) treat a
/// finding. They are development ratchets, exact for the pinned toolchain (docs/toolchain.md): story gates and CI
/// enforce them.
/// A distribution's package build, with its own supported rustc, lays out anonymous tables differently, so it
/// reports them and builds on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RatchetMode {
    /// The finding is the build's error (the variable unset, empty or `enforce`).
    Enforce,
    /// The finding is a warning line ([`RATCHET_WARNING`]) and the build goes on (`report`).
    Report,
}

impl RatchetMode {
    /// The mode for the value of [`LAYOUT_RATCHETS_ENV`]: unset, empty or `enforce` enforces, `report` reports, any other
    /// value is an error (a misspelt value must not silently enforce or report).
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("") => Ok(Self::Enforce),
            Some("enforce") => Ok(Self::Enforce),
            Some("report") => Ok(Self::Report),
            Some(v) => Err(format!("{LAYOUT_RATCHETS_ENV}={v}: want unset, empty, enforce or report (D-X.1002)")),
        }
    }

    /// The mode this process's environment selects ([`Self::parse`]).
    pub fn from_env() -> Result<Self, String> {
        match std::env::var(LAYOUT_RATCHETS_ENV) {
            Ok(v) => Self::parse(Some(&v)),
            Err(std::env::VarError::NotPresent) => Self::parse(None),
            Err(std::env::VarError::NotUnicode(v)) => Self::parse(Some(&v.to_string_lossy())),
        }
    }

    /// A ratchet's `finding`: the error when enforced, the warning line to print when reported.
    fn finding(self, finding: String) -> Result<String, String> {
        match self {
            Self::Enforce => Err(finding),
            Self::Report => Ok(format!("{RATCHET_WARNING} {finding}")),
        }
    }
}

/// D-X.1002: the string-table and switch-table ratchets on libc.so.6's link input `input`, enforced or reported as `mode`
/// ([`RatchetMode::from_env`]; reported in a package build: tools/deb/build.sh). Prints the word count, then any warnings.
/// The page ratchet is [`check_libc_so`]'s, on every link.
pub(super) fn check_string_ratchet(input: &Path, mode: RatchetMode) -> Result<(), String> {
    let (words, warnings) = check_string_tables(input, mode)?;
    println!("so: string tables in RELRO hold {words} relocated words, bound {LIBC_RELRO_STRING_WORDS} (D-X.1002)");
    for w in warnings {
        eprintln!("so: {w}");
    }
    Ok(())
}

/// D-X.1002: libc.so.6's RELRO span ([`check_relocated_data`]'s map) takes at most `bound` pages
/// ([`LIBC_RELRO_PAGES`]). Under `mode` [`RatchetMode::Report`], a span over it is the warning returned.
pub fn relro_pages_errors(map: &RelroMap, bound: u64, mode: RatchetMode) -> Result<Option<String>, String> {
    let pages = map.pages;
    if pages > bound {
        return mode
            .finding(format!(
                "RELRO spans {pages} pages ({:#x} bytes, {} written, {} relocated words), over the bound {bound} (LIBC_RELRO_PAGES): every page is faulted at each dynamic start. A new table of `&str` or `&[u8]`? Pool its strings (niji_kernel::strpool, D-X.1001)",
                map.span, map.written, map.words
            ))
            .map(Some);
    }
    Ok(None)
}

/// D-X.1002: the string tables of libc.so.6's link input `archive` ([`string_table_words`]) hold exactly
/// [`LIBC_RELRO_STRING_WORDS`] relocated words, and its absolute switch tables number [`LIBC_RELRO_SWITCH_TABLES`]
/// ([`switch_table_errors`]). Returns the words and, under `mode` [`RatchetMode::Report`], a warning per count off
/// its bound.
pub(super) fn check_string_tables(archive: &Path, mode: RatchetMode) -> Result<(usize, Vec<String>), String> {
    let out = Command::new("readelf").arg("-SsrW").arg(archive).output().map_err(|e| format!("readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("{}: readelf -SsrW failed: {}", archive.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let at = |e: String| format!("{}: {e}", archive.display());
    let switch = switch_table_errors(&text, LIBC_RELRO_SWITCH_TABLES, mode).map_err(at)?;
    let (words, string) = string_table_errors(&text, LIBC_RELRO_STRING_WORDS, mode).map_err(at)?;
    Ok((words, switch.into_iter().chain(string).collect()))
}

/// The prefix of the relocation section of a compiler switch table that holds absolute addresses (in RELRO). Its
/// position-relative form lies in `.rodata` and is not matched.
const SWITCH_TABLE_RELA: &str = ".rela.data.rel.ro..Lswitch.table.";

/// D-X.1002: the switch tables (built by the compiler from a `match` or an inlined lookup) in libc.so.6's link
/// input that hold absolute addresses; the count must equal it. A ratchet down to none: the ones left are named in
/// handoff/RELRO-SWITCH-TABLES.md.
pub const LIBC_RELRO_SWITCH_TABLES: usize = 5;

/// D-X.1002: the switch tables holding absolute addresses in `readelf -SsrW` text number exactly `bound`. LLVM makes
/// such a table position-relative unless an entry is null or the table is read more than once, as a `find` over keyed
/// rows that hands back the row does. Under `mode` [`RatchetMode::Report`], a count off the bound is the warning returned.
pub fn switch_table_errors(text: &str, bound: usize, mode: RatchetMode) -> Result<Option<String>, String> {
    let tables: BTreeSet<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("Relocation section '")?.split_once('\'')?.0.strip_prefix(SWITCH_TABLE_RELA))
        .collect();
    let n = tables.len();
    if n < bound {
        return mode
            .finding(format!("{n} switch tables in RELRO hold absolute addresses, under the bound {bound}: lower LIBC_RELRO_SWITCH_TABLES in xtask/src/so/checks.rs to {n} (the count may only fall)"))
            .map(Some);
    }
    if n == bound {
        return Ok(None);
    }
    let list: Vec<&str> = tables.iter().take(8).copied().collect();
    mode.finding(format!(
        "{n} switch tables in RELRO hold absolute addresses, over the bound {bound} (LIBC_RELRO_SWITCH_TABLES), relocated at every start: a lookup over keyed rows? Copy the value out (niji_kernel::strpool::value_of); strings: a pool (D-X.1001). Tables: {}",
        list.join(", ")
    ))
    .map(Some)
}

/// The symbols defined in one member of `readelf -SsrW` text, by name: their section's name. With `global`,
/// only `GLOBAL` and `WEAK` ones (the names another member can reach).
fn defined_symbols<'a>(block: &'a str, secs: &BTreeMap<usize, &'a str>, global: bool) -> BTreeMap<&'a str, &'a str> {
    let mut syms = BTreeMap::new();
    // `Num: Value Size Type Bind Vis Ndx Name`.
    for l in block.lines() {
        let g: Vec<&str> = l.split_whitespace().collect();
        if let (Some(n), Some(bind), Some(ndx), Some(name)) = (g.first(), g.get(4), g.get(6), g.get(7))
            && n.ends_with(':')
            && n.trim_end_matches(':').parse::<usize>().is_ok()
            && (!global || *bind == "GLOBAL" || *bind == "WEAK")
            && let Some(sec) = ndx.parse::<usize>().ok().and_then(|i| secs.get(&i))
        {
            syms.entry(*name).or_insert(*sec);
        }
    }
    syms
}

/// Per `.data.rel.ro` input section of `readelf -SsrW` text (an archive's or an object's) with at least
/// [`STRING_TABLE_MIN`] relocations into a `.rodata` section, and not one of [`STRING_TABLE_ABI`]: its member,
/// its name and that count. A relocation names a section, a symbol of its member, or a global symbol another
/// member defines. `None` when the text holds no member.
pub fn string_table_words(text: &str) -> Option<Vec<(String, String, usize)>> {
    let blocks: Vec<&str> = text.split("\nFile: ").map(|b| b.strip_prefix("File: ").unwrap_or(b)).filter(|b| b.contains("Section Headers:")).collect();
    if blocks.is_empty() {
        return None;
    }
    // `[Nr] Name ...`
    let members: Vec<(&str, BTreeMap<usize, &str>)> = blocks
        .iter()
        .map(|block| {
            let secs = block
                .lines()
                .filter_map(|l| {
                    let (n, rest) = l.trim_start().strip_prefix('[')?.split_once(']')?;
                    Some((n.trim().parse().ok()?, rest.split_whitespace().next()?))
                })
                .collect();
            (*block, secs)
        })
        .collect();
    let mut global: BTreeMap<&str, &str> = BTreeMap::new();
    for (block, secs) in &members {
        for (name, sec) in defined_symbols(block, secs, true) {
            global.entry(name).or_insert(sec);
        }
    }
    let mut out = Vec::new();
    for (block, secs) in &members {
        let member = block.lines().next().unwrap_or("").to_string();
        let syms = defined_symbols(block, secs, false);
        let mut cur: Option<(String, usize)> = None;
        for l in block.lines().chain(std::iter::once("")) {
            if let Some(rest) = l.strip_prefix("Relocation section '") {
                cur = rest.split_once('\'').and_then(|(s, _)| s.strip_prefix(".rela")).filter(|s| s.starts_with(".data.rel.ro")).map(|s| (s.to_string(), 0));
            } else if l.trim().is_empty() || l.starts_with("Relocation section") {
                if let Some((name, n)) = cur.take() {
                    let abi = STRING_TABLE_ABI.iter().any(|a| name == format!(".data.rel.ro.{a}"));
                    if n >= STRING_TABLE_MIN && !abi {
                        out.push((member.clone(), name, n));
                    }
                }
            } else if let Some((_, n)) = cur.as_mut() {
                let target = l.split_whitespace().nth(4).unwrap_or("");
                let sec = if target.starts_with('.') { target } else { syms.get(target).or_else(|| global.get(target)).copied().unwrap_or("") };
                if sec.starts_with(".rodata") {
                    *n += 1;
                }
            }
        }
    }
    Some(out)
}

/// The check of [`check_string_tables`] on `readelf -SsrW` text, against `bound`; the words counted, and the
/// warning for a count off the bound under `mode` [`RatchetMode::Report`]. Fails closed: on a count under the
/// bound (lower it, so the slack admits no new table), and in either mode on text with no member (nothing counted).
pub fn string_table_errors(text: &str, bound: usize, mode: RatchetMode) -> Result<(usize, Option<String>), String> {
    let mut tables = string_table_words(text).ok_or("readelf printed no archive member: the string tables were not counted")?;
    let words: usize = tables.iter().map(|t| t.2).sum();
    if words > bound {
        tables.sort_by_key(|t| std::cmp::Reverse(t.2));
        let list: Vec<String> = tables.iter().take(12).map(|t| format!("{} ({})", t.1, t.2)).collect();
        return mode
            .finding(format!(
                "string tables in RELRO hold {words} relocated words, over the bound {bound} (LIBC_RELRO_STRING_WORDS): a new table of `&str` or `&[u8]`? Each row costs every process a relocation. Pool its strings (niji_kernel::strpool, D-X.1001). Largest: {}",
                list.join(", ")
            ))
            .map(|w| (words, Some(w)));
    }
    if words < bound {
        return mode
            .finding(format!("string tables in RELRO hold {words} relocated words, under the bound {bound}: lower LIBC_RELRO_STRING_WORDS in xtask/src/so/checks.rs to {words} (the count may only fall)"))
            .map(|w| (words, Some(w)));
    }
    Ok((words, None))
}

/// LAYOUT-RO-STABLE (D-X.143): `so`'s read-only data after its text is one PT_LOAD, whose zero lead ([`RO_LEAD`]) is followed by the start-up group.
pub(super) fn check_read_only_segment(so: &Path) -> Result<(), String> {
    let ph = Command::new("readelf").arg("-lW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    let secs = Command::new("readelf").arg("-SW").arg(so).output().map_err(|e| format!("readelf: {e}"))?;
    read_only_segment_errors(&String::from_utf8_lossy(&ph.stdout), &String::from_utf8_lossy(&secs.stdout)).map_err(|e| format!("{}: {e} (RODATA1_FIRST in xtask so)", so.display()))
}

/// The check of [`check_read_only_segment`] on `readelf -lW` and `readelf -SW` text: exactly one read-only
/// (`R`) PT_LOAD after the last executable one, the start-up group's section at its first address on the group's
/// alignment (before it only the zero lead, [`RO_LEAD`]).
pub fn read_only_segment_errors(phdrs: &str, sections: &str) -> Result<(), String> {
    let loads = load_rows(phdrs);
    let text = loads.iter().rposition(|(_, _, f)| f.contains('E')).ok_or("no executable PT_LOAD")?;
    let ro: Vec<u64> = loads[text + 1..].iter().filter(|(_, _, f)| f == "R").map(|(a, _, _)| *a).collect();
    let list = ro.iter().map(|a| format!("{a:#x}")).collect::<Vec<_>>().join(", ");
    if ro.len() != 1 {
        return Err(format!("{} read-only PT_LOADs after the text ({list}), not one: the read-only layout depends on the text's size again", ro.len()));
    }
    let sec = LIBC_SO_STARTUP_RO;
    let (at, align) = sections
        .lines()
        .find_map(|l| {
            let g: Vec<&str> = l.trim_start().strip_prefix('[')?.split_once(']')?.1.split_whitespace().collect();
            (g.first() == Some(&sec)).then_some(())?;
            Some((u64::from_str_radix(g.get(2)?, 16).ok()?, g.last()?.parse::<u64>().ok()?.max(1)))
        })
        .ok_or_else(|| format!("no {sec} section"))?;
    if at != ro[0].next_multiple_of(align) {
        return Err(format!("the read-only PT_LOAD starts at {list}; {sec} is at {at:#x}, not the first address on its alignment after the segment start: something other than the zero lead precedes it"));
    }
    Ok(())
}

/// D-22.21: libc.so.6 neither imports nor refers to [`STATIC_UNWINDER`] (it finds the unwinder
/// with `dlsym` at a thread's exit, D-22.19): no symbol and no start-up lookup.
pub(super) fn check_no_static_unwinder(so: &Path) -> Result<(), String> {
    let out = Command::new("nm").arg("-D").arg(so).output().map_err(|e| format!("nm: {e}"))?;
    match String::from_utf8_lossy(&out.stdout).lines().find(|l| l.split_whitespace().last().is_some_and(|s| STATIC_UNWINDER.contains(&s) || s == REALLOC_OWN_NAME)) {
        Some(l) => Err(format!("{} refers to the unwinder or exports the routing marker: {l} (D-22.21, D-X.225)", so.display())),
        None => Ok(()),
    }
}

/// LAYOUT-DYN-PHASE (D-X.133): libc.so.6's start-up read-only group starts on its alignment `align` (the
/// anchor came first in the link) and holds every object the interpreter reads
/// ([`crate::startup_ro::LOADER_READ`]).
pub(super) fn check_rodata1_anchor(so: &Path, align: u64) -> Result<(), String> {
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
