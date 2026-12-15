//! Cold zero-initialised data out of the startup pages (PAGEFAULTS-4, D-X.22). A static
//! program's `.bss` holds the library's small state words (heap, locale, stdio, thread start-up)
//! between large zero-initialised tables (thread keys, resolver queues, locale interning, heap
//! reserve) that most processes never or barely touch; every first write to a 4 KiB page is a
//! page fault, so the small words that start-up writes landed on ~20 different pages. The
//! sections of the large tables (`.bss.<symbol>`, at least [`MIN`] bytes) are renamed
//! `.lbss.<symbol>` in the archive: GNU ld's (and gold's) default x86-64 script places
//! `.lbss` after `.bss` in the same writable segment (an orphan section in other linkers lands
//! with the other writable zero-filled sections), so the small words pack into a few pages.
//! Only placement changes: names, symbols, sizes, alignment and the zero initial contents stay,
//! and each table keeps its own section, so `--gc-sections` still drops unused ones.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::hottext::{archive_headers, Shdr, SHT_NOBITS};
use crate::run;

/// Sections from this size on are cold tables (measured on coreutils `printf` in en_US.UTF-8:
/// 4096 saved 5 of 119 faults per process, 1024 saved 9, 256 saved 7: below 1 KiB the moved
/// sections are the small state words themselves).
pub const MIN: u64 = 1024;

/// The `.bss.*` sections of at least `min` bytes ([`MIN`] for libc) per archive member, from the members' own
/// section headers ([`crate::hottext::archive_headers`]: whole names; `readelf -SW` cuts them
/// at 256 bytes, and a cut name renames nothing).
fn cold_sections(members: &[(String, Vec<Shdr>)], min: u64) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (m, headers) in members {
        for s in headers {
            if s.kind == SHT_NOBITS && s.name.starts_with(".bss.") && s.size >= min {
                out.entry(m.clone()).or_default().push(s.name.clone());
            }
        }
    }
    out
}

/// Rename the sections `renames` names (member -> (from, to)) in `archive`, in place, through
/// `work` (scratch), and check every rename took effect. Returns the number renamed. With `order`
/// (member -> section names), each listed member's sections are first put in that order
/// ([`order_sections`]), so the linker, which takes the input sections of one output pattern in
/// section-table order, places them in that order whatever order the compiler emitted them in.
fn rename(ar: &str, archive: &Path, work: &Path, what: &str, renames: &BTreeMap<String, Vec<(String, String)>>, order: Option<&BTreeMap<String, Vec<String>>>) -> Result<usize, String> {
    if renames.is_empty() {
        return Ok(0);
    }
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    // Members are extracted and replaced by name: a duplicated name would be ambiguous.
    let names = Command::new(ar).arg("t").arg(archive).output().map_err(|e| format!("ar: {e}"))?;
    let names = String::from_utf8_lossy(&names.stdout).into_owned();
    for m in renames.keys() {
        if names.lines().filter(|l| l == m).count() != 1 {
            return Err(format!("{what}: archive member {m} is not unique in {}", archive.display()));
        }
    }
    let members: Vec<&String> = renames.keys().collect();
    run(Command::new(ar).current_dir(work).arg("x").arg(archive).args(&members))?;
    for (m, list) in renames {
        if let Some(names) = order.and_then(|o| o.get(m)) {
            let path = work.join(m);
            let mut obj = fs::read(&path).map_err(|e| format!("{what}: {m}: {e}"))?;
            order_sections(&mut obj, names).map_err(|e| format!("{what}: {m}: {e}"))?;
            fs::write(&path, obj).map_err(|e| format!("{what}: {m}: {e}"))?;
        }
        let mut cmd = Command::new("objcopy");
        for (from, to) in list {
            cmd.arg("--rename-section").arg(format!("{from}={to}"));
        }
        run(cmd.arg(work.join(m)))?;
    }
    run(Command::new(ar).current_dir(work).arg("r").arg(archive).args(&members))?;
    let _ = fs::remove_dir_all(work);
    crate::hottext::check_renames(&archive_headers(archive)?, renames).map_err(|e| format!("{}: {what}: {e}", archive.display()))
}

/// Rename the cold `.bss.*` sections (at least `min` bytes) of `archive` to `.lbss.*` in place; `work` is scratch.
/// Returns the number of sections renamed (each checked in the archive afterwards).
pub fn move_cold_bss(ar: &str, archive: &Path, work: &Path, min: u64) -> Result<usize, String> {
    move_cold_bss_first(ar, archive, work, min, &[])
}

/// [`move_cold_bss`], with the cold sections whose symbol (split number and ThinLTO suffix
/// dropped) ends with an entry of `first` placed first in their member's `.lbss`, in `first`'s
/// order, the others after them in their own order: the head of a table the start writes then
/// lies on the page `.bss`'s last words already share. Each entry must name exactly one cold
/// section of the archive: a renamed or removed table is an error, not a silent new page.
pub fn move_cold_bss_first(ar: &str, archive: &Path, work: &Path, min: u64, first: &[&str]) -> Result<usize, String> {
    let cold = cold_sections(&archive_headers(archive)?, min);
    let order = first_order(&cold, first)?;
    let renames = cold.into_iter().map(|(m, list)| (m, list.into_iter().map(|s| (s.clone(), format!(".lbss{}", &s[".bss".len()..]))).collect())).collect();
    rename(ar, archive, work, "coldbss", &renames, (!order.is_empty()).then_some(&order))
}

/// The output section of the page-aligned cold tables in the shared objects' links ([`move_page_cold`]).
pub const PAGE_COLD_SECTION: &str = ".lbss_page";

/// The linker-script fragment that places [`PAGE_COLD_SECTION`] right after `.lbss` (the default script's
/// `.lbss.*` pattern does not take `.lbss_page.*`).
pub fn page_cold_script() -> String {
    format!("SECTIONS\n{{\n  {PAGE_COLD_SECTION} : {{ *({PAGE_COLD_SECTION}.*) }}\n}}\nINSERT AFTER .lbss;\n")
}

/// Rename the page-aligned (`align >= 4096`) `.lbss.*` sections of `archive` to `.lbss_page.*` in place (`work`
/// is scratch), for a shared object's link only. An output section starts on its largest member's alignment, so
/// one page-aligned table put `.lbss` on a page of its own and the start-written head of its first table off
/// the page `.bss`'s last words share. Returns the number renamed (each checked afterwards).
pub fn move_page_cold(ar: &str, archive: &Path, work: &Path) -> Result<usize, String> {
    let renames: BTreeMap<String, Vec<(String, String)>> = archive_headers(archive)?
        .into_iter()
        .map(|(m, h)| {
            let list = h.iter().filter(|s| s.kind == SHT_NOBITS && s.align >= 4096).filter_map(|s| s.name.strip_prefix(".lbss.").map(|r| (s.name.clone(), format!("{PAGE_COLD_SECTION}.{r}")))).collect::<Vec<_>>();
            (m, list)
        })
        .filter(|(_, l)| !l.is_empty())
        .collect();
    rename(ar, archive, work, "page-aligned cold tables", &renames, None)
}

/// The section order [`move_cold_bss_first`] gives each member holding an entry of `first`.
fn first_order(cold: &BTreeMap<String, Vec<String>>, first: &[&str]) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut order = BTreeMap::new();
    for want in first {
        let hits: Vec<(&String, &String)> = cold.iter().flat_map(|(m, list)| list.iter().map(move |s| (m, s))).filter(|(_, s)| split_stem(&s[".bss.".len()..]).ends_with(want)).collect();
        let [(m, s)] = hits[..] else {
            return Err(format!("coldbss: {} cold sections end with {want} (one expected)", hits.len()));
        };
        let list: &mut Vec<String> = order.entry(m.clone()).or_insert_with(Vec::new);
        list.push(s.clone());
    }
    for (m, list) in &mut order {
        let rest: Vec<String> = cold.get(m).into_iter().flatten().filter(|s| !list.contains(s)).cloned().collect();
        list.extend(rest);
    }
    Ok(order)
}

const SHT_SYMTAB: u32 = 2;
const SHT_PROGBITS: u32 = 1;
const SHT_RELA: u32 = 4;
const SHT_REL: u32 = 9;
const SHT_GROUP: u32 = 17;
const SHT_SYMTAB_SHNDX: u32 = 18;
const SHF_INFO_LINK: u64 = 0x40;
const SHF_LINK_ORDER: u64 = 0x80;
const SHN_LORESERVE: u32 = 0xff00;
const SHN_XINDEX: u32 = 0xffff;

fn rd<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N], String> {
    b.get(at..at.wrapping_add(N)).and_then(|s| s.try_into().ok()).ok_or_else(|| format!("ELF: read past the end at {at:#x}"))
}
fn u16_at(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from(u16::from_le_bytes(rd(b, at)?)))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(rd(b, at)?))
}
fn u64_at(b: &[u8], at: usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(rd(b, at)?))
}
fn put_u16(b: &mut [u8], at: usize, v: u32) -> Result<(), String> {
    let v = u16::try_from(v).map_err(|_| format!("ELF: {v:#x} does not fit 16 bits"))?;
    b.get_mut(at..at.wrapping_add(2)).ok_or("ELF: write past the end")?.copy_from_slice(&v.to_le_bytes());
    Ok(())
}
fn put_u32(b: &mut [u8], at: usize, v: u32) -> Result<(), String> {
    b.get_mut(at..at.wrapping_add(4)).ok_or("ELF: write past the end")?.copy_from_slice(&v.to_le_bytes());
    Ok(())
}
fn usz(v: u64) -> Result<usize, String> {
    usize::try_from(v).map_err(|_| format!("ELF: {v:#x} out of range"))
}

/// LAYOUT-STARTUP-STATE-LOCALE (ruling #4923): put the sections named `want` (each name exactly once
/// in the object) in `want`'s order, in place, in the ELF64 little-endian relocatable object `obj`.
/// They and their relocation sections (each right after its target) swap places among the
/// section-table slots they already hold, so every other section keeps
/// its index; the data stays where it is (each header carries its offset). What refers to a moved
/// section by index follows it: symbols (`st_shndx`, or their `SHT_SYMTAB_SHNDX` entry), the target
/// of relocation sections (`sh_info`), group members and `SHF_LINK_ORDER` links. Any other
/// `sh_link` naming a moved section is refused. Returns the number of sections whose slot changed.
pub(crate) fn order_sections(obj: &mut [u8], want: &[String]) -> Result<usize, String> {
    if obj.get(..7) != Some(&[0x7f, b'E', b'L', b'F', 2, 1, 1][..]) || u16_at(obj, 16)? != 1 {
        return Err("not an ELF64 little-endian relocatable object".into());
    }
    let (shoff, entsize) = (usz(u64_at(obj, 0x28)?)?, u16_at(obj, 0x3a)?);
    if entsize != 64 {
        return Err(format!("section header size {entsize}, want 64"));
    }
    let hdr = |i: usize| shoff + i * 64;
    let mut shnum = usz(u64::from(u16_at(obj, 0x3c)?))?;
    if shnum == 0 {
        shnum = usz(u64_at(obj, hdr(0) + 32)?)?;
    }
    let mut shstrndx = usz(u64::from(u16_at(obj, 0x3e)?))?;
    if shstrndx == SHN_XINDEX as usize {
        shstrndx = usz(u64::from(u32_at(obj, hdr(0) + 40)?))?;
    }
    if shstrndx >= shnum {
        return Err(format!("section name table {shstrndx} of {shnum}"));
    }
    let strtab = usz(u64_at(obj, hdr(shstrndx) + 24)?)?;
    let mut names = Vec::with_capacity(shnum);
    for i in 0..shnum {
        let at = strtab + usz(u64::from(u32_at(obj, hdr(i))?))?;
        let tail = obj.get(at..).ok_or("ELF: section name past the end")?;
        names.push(&tail[..tail.iter().position(|&c| c == 0).ok_or("ELF: unterminated section name")?]);
    }
    // A wanted section's relocation sections move with it, right after it. BFD (objcopy, ld) makes a
    // relocation section's target when it reads the relocation section, so a target left in a later
    // slot than its relocations is taken in the relocations' place, the emission order (the `ld -r`
    // join and the C member kept `stdout` and `__tzname` there).
    let mut relocs: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..shnum {
        let kind = u32_at(obj, hdr(i) + 4)?;
        if kind == SHT_REL || kind == SHT_RELA {
            relocs.entry(usz(u64::from(u32_at(obj, hdr(i) + 44)?))?).or_default().push(i);
        }
    }
    let mut from = Vec::with_capacity(want.len());
    for w in want {
        let hits: Vec<usize> = (0..shnum).filter(|&i| names[i] == w.as_bytes()).collect();
        match hits[..] {
            [i] => {
                from.push(i);
                from.extend(relocs.get(&i).into_iter().flatten());
            }
            _ => return Err(format!("{} sections named {w}, want exactly one", hits.len())),
        }
    }
    let mut slots = from.clone();
    slots.sort_unstable();
    if slots.windows(2).any(|p| p[0] == p[1]) {
        return Err("a section is named twice in the order".into());
    }
    // map[old index] = new index; identity outside the moved set.
    let mut map: Vec<u32> = (0..shnum).map(|i| u32::try_from(i).map_err(|_| "ELF: too many sections".to_string())).collect::<Result<_, _>>()?;
    for (k, &old) in from.iter().enumerate() {
        map[old] = u32::try_from(slots[k]).map_err(|_| "ELF: too many sections")?;
    }
    let moved = from.iter().zip(&slots).filter(|(a, b)| a != b).count();
    if moved == 0 {
        return Ok(0);
    }
    let remap = |i: u32| map.get(i as usize).copied().unwrap_or(i);
    let is_moved = |i: u32| (i as usize) < shnum && map[i as usize] as usize != i as usize;
    // Every header's references, then the symbol and group contents, then the headers themselves.
    let mut xindex: BTreeMap<usize, usize> = BTreeMap::new();
    for i in 0..shnum {
        let (kind, flags, link) = (u32_at(obj, hdr(i) + 4)?, u64_at(obj, hdr(i) + 8)?, u32_at(obj, hdr(i) + 40)?);
        if kind == SHT_SYMTAB_SHNDX {
            xindex.insert(link as usize, i);
        }
        if is_moved(link) {
            if flags & SHF_LINK_ORDER == 0 {
                return Err(format!("section {i} (type {kind:#x}) links to a reordered section"));
            }
            put_u32(obj, hdr(i) + 40, remap(link))?;
        }
        if kind == SHT_REL || kind == SHT_RELA || flags & SHF_INFO_LINK != 0 {
            let info = u32_at(obj, hdr(i) + 44)?;
            put_u32(obj, hdr(i) + 44, remap(info))?;
        }
        if kind == SHT_GROUP {
            let (off, size) = (usz(u64_at(obj, hdr(i) + 24)?)?, usz(u64_at(obj, hdr(i) + 32)?)?);
            for at in (off + 4..off + size).step_by(4) {
                let v = u32_at(obj, at)?;
                put_u32(obj, at, remap(v))?;
            }
        }
    }
    for i in 0..shnum {
        if u32_at(obj, hdr(i) + 4)? != SHT_SYMTAB {
            continue;
        }
        let (off, size) = (usz(u64_at(obj, hdr(i) + 24)?)?, usz(u64_at(obj, hdr(i) + 32)?)?);
        let ext = match xindex.get(&i) {
            Some(&x) => Some(usz(u64_at(obj, hdr(x) + 24)?)?),
            None => None,
        };
        for n in 0..size / 24 {
            let at = off + n * 24 + 6;
            let raw = u16_at(obj, at)?;
            let (old, via_ext) = match (raw, ext) {
                (SHN_XINDEX, Some(e)) => (u32_at(obj, e + n * 4)?, true),
                (SHN_XINDEX, None) => return Err(format!("symbol {n}: SHN_XINDEX without a SHT_SYMTAB_SHNDX section")),
                (r, _) if r == 0 || r >= SHN_LORESERVE => continue,
                (r, _) => (r, false),
            };
            if !is_moved(old) {
                continue;
            }
            let new = remap(old);
            match ext {
                Some(e) if new >= SHN_LORESERVE || via_ext => {
                    put_u16(obj, at, SHN_XINDEX)?;
                    put_u32(obj, e + n * 4, new)?;
                }
                _ if new < SHN_LORESERVE => put_u16(obj, at, new)?,
                _ => return Err(format!("symbol {n}: section {new} needs SHN_XINDEX and there is no SHT_SYMTAB_SHNDX section")),
            }
        }
    }
    let old_headers: Vec<[u8; 64]> = from.iter().map(|&i| rd(obj, hdr(i))).collect::<Result<_, _>>()?;
    for (k, h) in old_headers.iter().enumerate() {
        obj.get_mut(hdr(slots[k])..hdr(slots[k]) + 64).ok_or("ELF: header past the end")?.copy_from_slice(h);
    }
    Ok(moved)
}

/// The written start-up state (D-X.64, D-X.243): what every process's start writes, and what every fork
/// child reads, moved into one cluster, [`STATE_SECTION`], which GNU ld's default script places right after
/// `.data`, next to the start of `.bss`, so it takes a few pages instead of one page per object. Each
/// object declares its phase where it is defined (`niji_kernel::phase!`, crates/kernel/src/phase.rs; C and
/// assembler: the same section names), and its section's name carries it: `.data.` or `.bss.`, then
/// [`PHASE_MARK`], then the tag ([`Tier`]) and the object's path. No list is read: placement follows the
/// code, so a renamed or removed static takes its placement with it. The products test
/// `init_startup_data_accesses_are_in_the_data1_cluster` traces the probes and names any start-up touch
/// outside the cluster.
pub const PHASE_MARK: &str = "niji.phase.";
/// See [`PHASE_MARK`].
pub const STATE_SECTION: &str = ".data1";
/// A declared section larger than this is refused: zero-initialised members of the cluster become file
/// bytes, and a large table would spread the cluster over pages start-up does not write.
pub const STATE_DECLARED_MAX: u64 = 8192;

/// The tier of a phase section, in link order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    /// `start.<rank><group>`: every process's start and every fork child ([`STATE_SECTION`]).
    Start,
    /// `use.<rank><call>`: the first call of one operation ([`FIRST_CALL_SECTION`] when zero-filled).
    FirstUse,
    /// `so.<call>`: placed in libc.so.6 only ([`move_relocated_data`]); libc.a keeps it where the compiler
    /// put it, so the static layout contracts do not move.
    SoOnly,
}

/// A phase section's tier and order key (its name after the tier), `None` for any other section, an error
/// for a phase name with an unknown tier or a `start`/`use` tag without its rank (`<tier>.<digit><group>.`).
fn phase_of(name: &str) -> Result<Option<(Tier, &str)>, String> {
    let Some(rest) = name.strip_prefix(".data.").or_else(|| name.strip_prefix(".bss.")).and_then(|r| r.strip_prefix(PHASE_MARK)) else {
        return Ok(None);
    };
    let bad = || format!("{name}: not a phase section (crates/kernel/src/phase.rs: `.data.{PHASE_MARK}<start.<rank><group>|use.<rank><call>|so.<call>>.<path>`)");
    let (tier, key) = rest.split_once('.').ok_or_else(bad)?;
    let tier = match tier {
        "start" => Tier::Start,
        "use" => Tier::FirstUse,
        "so" => Tier::SoOnly,
        _ => return Err(bad()),
    };
    let (head, path) = key.split_once('.').ok_or_else(bad)?;
    let ranked = |h: &str| h.len() > 1 && h.as_bytes()[0].is_ascii_digit() && h[1..].bytes().all(|b| b.is_ascii_lowercase());
    if path.is_empty() || (tier != Tier::SoOnly && !ranked(head)) || (tier == Tier::SoOnly && head.is_empty()) {
        return Err(bad());
    }
    Ok(Some((tier, key)))
}

/// One declared section: (name, tier, order key, aligned to a page or more).
type Declared = (String, Tier, String, bool);

/// The phase sections of `tiers` per archive member, from the members' section headers (whole names).
fn state_sections(members: &[(String, Vec<Shdr>)], tiers: &[Tier]) -> Result<BTreeMap<String, Vec<Declared>>, String> {
    let (mut out, mut big): (BTreeMap<String, Vec<Declared>>, Vec<String>) = (BTreeMap::new(), Vec::new());
    for (member, s) in members.iter().flat_map(|(m, h)| h.iter().map(move |s| (m, s))) {
        let Some((tier, key)) = phase_of(&s.name).map_err(|e| format!("start-up state: {member}: {e}"))? else { continue };
        if !tiers.contains(&tier) {
            continue;
        }
        if s.size > STATE_DECLARED_MAX {
            big.push(format!("{} ({} bytes)", s.name, s.size));
        }
        out.entry(member.clone()).or_default().push((s.name.clone(), tier, key.to_string(), s.align >= FIRST_CALL_ALIGN));
    }
    if !big.is_empty() {
        return Err(format!("start-up state: declared sections over {STATE_DECLARED_MAX} bytes: {} (place only small state by phase)", big.join(", ")));
    }
    Ok(out)
}

/// LIBC-DATA-STARTUP-PAGES (D-X.224): the `.data.<symbol>` sections of one object's `headers` that carry
/// relocations (a `.rela<name>` or `.rel<name>` section of that type) or whose `<symbol>` is in `exported`
/// (the library's exported names), not `.data.rel.ro*` (RELRO). In a shared library the loader's relocation
/// pass writes every relocated object at each start, whether or not the program uses it, and reads every
/// exported object a program copy-relocates (`optind`, ...); the library's own start reads `__fpu_control`.
pub(crate) fn relocated_data(headers: &[Shdr], exported: &BTreeSet<String>) -> Vec<String> {
    let has_rel = |n: &str| headers.iter().any(|r| (r.kind == SHT_RELA && r.name == format!(".rela{n}")) || (r.kind == SHT_REL && r.name == format!(".rel{n}")));
    headers.iter().filter(|s| s.kind == SHT_PROGBITS && s.name.starts_with(".data.") && !s.name.starts_with(".data.rel.ro") && (has_rel(&s.name) || exported.contains(&s.name[".data.".len()..]))).map(|s| s.name.clone()).collect()
}

/// The renames of [`move_relocated_data`]: per member, its relocated `.data.<symbol>` sections and its
/// [`Tier::SoOnly`] phase sections, all to [`STATE_SECTION`].
fn relocated_data_plan(members: Vec<(String, Vec<Shdr>)>, exported: &BTreeSet<String>) -> Result<BTreeMap<String, Vec<(String, String)>>, String> {
    let declared = state_sections(&members, &[Tier::SoOnly])?;
    Ok(members
        .into_iter()
        .map(|(m, h)| {
            let mut names = relocated_data(&h, exported);
            names.extend(declared.get(&m).into_iter().flatten().map(|(s, ..)| s.clone()));
            names.sort();
            names.dedup();
            (m, names.into_iter().map(|s| (s, STATE_SECTION.to_string())).collect::<Vec<_>>())
        })
        .filter(|(_, l)| !l.is_empty())
        .collect())
}

/// LIBC-DATA-STARTUP-PAGES (D-X.224): rename every relocated `.data.<symbol>` section ([`relocated_data`]) of
/// `archive` to [`STATE_SECTION`], in place (`work` is scratch). Only for libc.so.6's own input copy: there
/// they join the written start-up cluster instead of each writing a `.data` page of its own at every
/// start. GETOPT-STATE-SO-PAGE (D-X.226): so do the [`Tier::SoOnly`] phase sections. Returns the number
/// renamed (each checked afterwards).
pub fn move_relocated_data(ar: &str, archive: &Path, work: &Path, exported: &BTreeSet<String>) -> Result<usize, String> {
    let renames = relocated_data_plan(archive_headers(archive)?, exported)?;
    rename(ar, archive, work, "relocated data", &renames, None)
}

/// [`move_relocated_data`] for one relocatable object `obj` outside the archive (libc.so.6's compat object).
pub fn move_relocated_data_object(obj: &Path, exported: &BTreeSet<String>) -> Result<usize, String> {
    let read = |p: &Path| fs::read(p).map_err(|e| format!("{}: {e}", p.display())).and_then(|b| crate::hottext::elf_headers(&b).ok_or_else(|| format!("{}: not a well-formed ELF64 object", p.display())));
    let names = relocated_data(&read(obj)?, exported);
    if names.is_empty() {
        return Ok(0);
    }
    let mut cmd = Command::new("objcopy");
    for n in &names {
        cmd.arg("--rename-section").arg(format!("{n}={STATE_SECTION}"));
    }
    run(cmd.arg(obj))?;
    let m = obj.display().to_string();
    let renames = BTreeMap::from([(m.clone(), names.into_iter().map(|n| (n, STATE_SECTION.to_string())).collect())]);
    crate::hottext::check_renames(&[(m, read(obj)?)], &renames).map_err(|e| format!("relocated data: {e}"))
}

/// Rename the phase sections of `archive` ([`Tier::Start`], [`Tier::FirstUse`]) to [`STATE_SECTION`] or
/// [`FIRST_CALL_SECTION`] in place, in phase order; `work` is scratch. Returns the plan's report: one line
/// per moved section, `<member>\t<section>\t<new name>`, in link order.
pub fn move_startup_state(ar: &str, archive: &Path, work: &Path) -> Result<String, String> {
    let members = archive_headers(archive)?;
    let plan = state_plan(&members)?;
    if let Some((m, first)) = &plan.lead {
        // The cluster's first section starts a page, before the renames make the names ambiguous.
        let _ = fs::remove_dir_all(work);
        fs::create_dir_all(work).map_err(|e| e.to_string())?;
        run(Command::new(ar).current_dir(work).arg("x").arg(archive).arg(m))?;
        run(Command::new("objcopy").arg(format!("--set-section-alignment={first}={FIRST_CALL_ALIGN}")).arg(work.join(m)))?;
        run(Command::new(ar).current_dir(work).arg("r").arg(archive).arg(m))?;
        let _ = fs::remove_dir_all(work);
    }
    rename(ar, archive, work, "start-up state", &plan.renames, Some(&plan.order))?;
    if let Some((m, _)) = &plan.lead {
        let after = archive_headers(archive)?;
        cluster_starts_page(after.iter().filter(|(n, _)| n == m).flat_map(|(_, h)| h)).map_err(|e| format!("start-up state: {m}: {e}"))?;
    }
    Ok(state_report(&plan))
}

/// The report of [`move_startup_state`]: per member, in link order, each section and its new name.
fn state_report(plan: &StatePlan) -> String {
    let mut out = String::new();
    for (m, order) in &plan.order {
        for s in order {
            if let Some((_, to)) = plan.renames.get(m).into_iter().flatten().find(|(f, _)| f == s) {
                out.push_str(&format!("{m}\t{s}\t{to}\n"));
            }
        }
    }
    out
}

/// Whether the first [`FIRST_CALL_SECTION`] section of a member's headers (index order: the order
/// the link places them in) carries [`FIRST_CALL_ALIGN`]. Only the first one is checked: a later
/// object may be page aligned by its own type (intl::RESOLVED, `align(4096)`, GETTEXT-SLOTS-PAGE),
/// which the cluster keeps.
fn cluster_starts_page<'a>(headers: impl IntoIterator<Item = &'a Shdr>) -> Result<(), String> {
    match headers.into_iter().find(|s| s.name == FIRST_CALL_SECTION) {
        Some(s) if s.align >= FIRST_CALL_ALIGN => Ok(()),
        Some(s) => Err(format!("first {FIRST_CALL_SECTION} section aligned to {}, want {FIRST_CALL_ALIGN} (objcopy --set-section-alignment)", s.align)),
        None => Err(format!("no {FIRST_CALL_SECTION} section after the renames")),
    }
}

/// LAYOUT-STARTUP-STATE-LOCALE-3 (ruling #4942): the zero-filled first-call state ([`Tier::FirstUse`]:
/// what the first setlocale, setenv, localtime_r, mktime and catalog lookups touch, never a process that
/// makes none of those calls) goes here, after `.bss` in GNU ld's default script, not into
/// [`STATE_SECTION`], where it would lie between the every-process tier and the C members' start-up words.
/// In `.lbss` it stays in the one writable segment a static PIE needs (`.ldata` would start a second).
/// Initialised first-call objects cannot be zero-filled and stay in [`STATE_SECTION`], after the
/// every-process tier.
pub const FIRST_CALL_SECTION: &str = ".lbss";
/// The first-call cluster starts a page, so its page split depends only on the declared objects and
/// their sizes (anonymous zero-filled pages have no fault-around window to fit).
pub const FIRST_CALL_ALIGN: u64 = 4096;

/// What [`move_startup_state`] does to the archive.
#[derive(Debug, Default)]
struct StatePlan {
    /// member -> (section, new name).
    renames: BTreeMap<String, Vec<(String, String)>>,
    /// member -> section-table order: the every-process tier, the first-call cluster, the member's
    /// cold tables (also `.lbss` once renamed: after the cluster, never inside it).
    order: BTreeMap<String, Vec<String>>,
    /// The member holding the first-call cluster and the cluster's first section.
    lead: Option<(String, String)>,
}

/// The renames and order of the declared start-up state. The first-call cluster is one member's: the one
/// with the most first-call zero-filled bytes (the library's Rust object). Another member's first-call
/// state stays in [`STATE_SECTION`]: a second piece in `.lbss` would land among the cold tables, on a page
/// of its own wherever they put it.
fn state_plan(members: &[(String, Vec<Shdr>)]) -> Result<StatePlan, String> {
    let state = state_sections(members, &[Tier::Start, Tier::FirstUse])?;
    // member -> its zero-filled first-call sections and their bytes.
    let mut zero: BTreeMap<String, (Vec<String>, u64)> = BTreeMap::new();
    for (m, secs) in &state {
        for (s, tier, ..) in secs {
            let nobits = members.iter().filter(|(n, _)| n == m).flat_map(|(_, h)| h).find(|h| &h.name == s && h.kind == SHT_NOBITS);
            if let Some(h) = nobits.filter(|_| *tier == Tier::FirstUse) {
                let e = zero.entry(m.clone()).or_default();
                e.0.push(s.clone());
                e.1 += h.size;
            }
        }
    }
    let order = state_order(&state);
    let lead = zero.iter().max_by_key(|(m, (_, b))| (*b, std::cmp::Reverse((*m).clone()))).map(|(m, _)| m.clone());
    let cold = cold_sections(members, MIN);
    let mut plan = StatePlan::default();
    for (m, secs) in order {
        let cluster: &[String] = match (&lead, zero.get(&m)) {
            (Some(l), Some((z, _))) if *l == m => z,
            _ => &[],
        };
        let (first, base): (Vec<String>, Vec<String>) = secs.into_iter().partition(|s| cluster.contains(s));
        let renames = base.iter().map(|s| (s.clone(), STATE_SECTION.to_string())).chain(first.iter().map(|s| (s.clone(), FIRST_CALL_SECTION.to_string()))).collect();
        plan.renames.insert(m.clone(), renames);
        let mut o: Vec<String> = base.into_iter().chain(first.iter().cloned()).collect();
        if let Some(f) = first.first() {
            let tables: Vec<String> = cold.get(&m).into_iter().flatten().filter(|c| !o.contains(c)).cloned().collect();
            o.extend(tables);
            plan.lead = Some((m.clone(), f.clone()));
        }
        plan.order.insert(m, o);
    }
    Ok(plan)
}

/// LAYOUT-STARTUP-STATE-LOCALE (ruling #4923): the order of each member's start-up state: by tier, then
/// the phase tag (its group or call rank, D-X.243), a page-aligned section last in its tag (it starts a page
/// of its own; before the tag's small objects it would push them onto the next page), then the path its name
/// carries and the section name (one name may hold an object's split parts),
/// never the order the compiler emitted (that changed with any code change anywhere, and the `.data1`
/// pages then held other objects). So the cluster's layout depends only on the declarations and the
/// objects' sizes.
fn state_order(state: &BTreeMap<String, Vec<Declared>>) -> BTreeMap<String, Vec<String>> {
    state
        .iter()
        .map(|(m, secs)| {
            let mut v: Vec<&Declared> = secs.iter().collect();
            fn tag(d: &Declared) -> &str {
                d.2.split_once('.').map_or("", |(t, _)| t)
            }
            v.sort_by(|a, b| (a.1, tag(a), a.3, &a.2, &a.0).cmp(&(b.1, tag(b), b.3, &b.2, &b.0)));
            (m.clone(), v.into_iter().map(|(s, ..)| s.clone()).collect())
        })
        .collect()
}

/// `name` without an LLVM split number (`.0`) or ThinLTO suffix (`.llvm.<n>`).
fn split_stem(name: &str) -> &str {
    let name = name.rsplit_once(".llvm.").filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(name, |(s, _)| s);
    match name.rsplit_once('.') {
        Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => s,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_sections_are_collected_by_name_in_phase_order() {
        // D-X.243 (no spec clause: layout of the products): a section is start-up state by its phase name
        // (crates/kernel/src/phase.rs), whatever member and kind; any other section, also one whose symbol only
        // looks like start-up state, stays; a phase name with an unknown tier or an unranked `start` or `use` tag is
        // refused, as is a declared section over STATE_DECLARED_MAX.
        assert_eq!(phase_of(".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP").unwrap(), Some((Tier::Start, "3heap.niji_boundary::heap::HEAP")));
        assert_eq!(phase_of(".data.niji.phase.use.4localtime.__tzname").unwrap(), Some((Tier::FirstUse, "4localtime.__tzname")));
        assert_eq!(phase_of(".data.niji.phase.so.getopt.niji_boundary::options::NEXT").unwrap(), Some((Tier::SoOnly, "getopt.niji_boundary::options::NEXT")));
        assert_eq!(phase_of(".data._RNvNtCsQ9_13niji_boundary4heap4HEAP").unwrap(), None);
        assert_eq!(phase_of(".lbss.niji.phase.start.x").unwrap(), None);
        for bad in [".bss.niji.phase.later.x", ".bss.niji.phase.use.localtime.x", ".bss.niji.phase.use.4Localtime.x", ".bss.niji.phase.use.4localtime", ".bss.niji.phase.start.", ".bss.niji.phase.start.niji_boundary::heap::HEAP", ".data.niji.phase.so.x"] {
            assert!(phase_of(bad).unwrap_err().contains("not a phase section"), "{bad}");
        }
        let mut members = vec![
            ("a.o".to_string(), vec![sec(".data.niji.phase.start.5fork.niji_boundary::timer::EPOLL", 1, 8), sec(".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP", SHT_NOBITS, 5376), sec(".data.niji.phase.start.5fork.niji_boundary::timer::EPOLL", 1, 4), sec(".data.niji.phase.start.1cpu.niji_boundary::cpu::STATE", 1, 8), sec(".data.niji.phase.start.2aux.niji_boundary::process::ARGC", 1, 8)]),
            ("b.o".to_string(), vec![sec(".bss.niji.phase.start.2aux.environ", SHT_NOBITS, 8), sec(".bss.niji.phase.start.2aux.__libc_stack_end", SHT_NOBITS, 8), sec(".data._RNvNtCsQ9_13niji_boundary4heap5OTHER", 1, 8), sec(".data.niji.phase.so.getopt.x", 1, 8)]),
        ];
        let got = state_sections(&members, &[Tier::Start, Tier::FirstUse]).unwrap();
        assert_eq!((got["a.o"].len(), got["b.o"].len()), (5, 2));
        assert!(!got["b.o"].iter().any(|(n, ..)| n.contains("OTHER") || n.contains("getopt")));
        // LAYOUT-STARTUP-STATE-LOCALE (#4923): tier, then the name's tag and path, whatever the headers' order.
        let order = state_order(&got);
        // By group rank, then path, not by section name: `.data.` cpu before `.bss.` heap; the `2aux` group
        // (process::ARGC) before `3heap` though its path sorts after.
        assert_eq!(order["a.o"], [".data.niji.phase.start.1cpu.niji_boundary::cpu::STATE", ".data.niji.phase.start.2aux.niji_boundary::process::ARGC", ".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP", ".data.niji.phase.start.5fork.niji_boundary::timer::EPOLL", ".data.niji.phase.start.5fork.niji_boundary::timer::EPOLL"]);
        assert_eq!(order["b.o"], [".bss.niji.phase.start.2aux.__libc_stack_end", ".bss.niji.phase.start.2aux.environ"]);
        // LAYOUT-STARTUP-STATE-LOCALE-3 (ruling #4942): first-use state follows every start-up object, by rank;
        // D-X.243: a page-aligned section (RESOLVED) after its tag's small objects, whatever its path.
        // The zero-filled ones of the member with the most such bytes go to the page-aligned `.lbss` cluster,
        // ahead of that member's cold tables; an initialised one, and another member's, stay in `.data1` after
        // the every-process tier.
        let fc_members = vec![
            ("r.o".to_string(), vec![sec(".bss.big", SHT_NOBITS, 2048), sec(".bss.niji.phase.use.6gettext.niji_legacy::intl::LOCK", SHT_NOBITS, 4), sec(".data.niji.phase.use.3printf.stdout", 1, 8), Shdr { align: 4096, ..sec(".bss.niji.phase.use.6gettext.niji_legacy::intl::RESOLVED", SHT_NOBITS, 4096) }, sec(".bss.niji.phase.use.6gettext.niji_legacy::intl::STRINGS", SHT_NOBITS, 8), sec(".bss.niji.phase.use.1setlocale.niji_legacy::global_locale::MAPS", SHT_NOBITS, 8), sec(".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP", SHT_NOBITS, 5376)]),
            ("c.o".to_string(), vec![sec(".bss.niji.phase.use.4localtime.__daylight", SHT_NOBITS, 4)]),
        ];
        let plan = state_plan(&fc_members).unwrap();
        let to = |m: &str, s: &str, want: &str| plan.renames[m].iter().any(|(f, t)| f.ends_with(s) && t == want);
        assert!(to("r.o", "::HEAP", ".data1") && to("r.o", "RESOLVED", ".lbss") && to("r.o", "::LOCK", ".lbss") && to("r.o", "stdout", ".data1") && to("c.o", "__daylight", ".data1"), "{:?}", plan.renames);
        assert_eq!(plan.order["r.o"], [".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP", ".data.niji.phase.use.3printf.stdout", ".bss.niji.phase.use.1setlocale.niji_legacy::global_locale::MAPS", ".bss.niji.phase.use.6gettext.niji_legacy::intl::LOCK", ".bss.niji.phase.use.6gettext.niji_legacy::intl::STRINGS", ".bss.niji.phase.use.6gettext.niji_legacy::intl::RESOLVED", ".bss.big"]);
        assert_eq!(plan.lead, Some(("r.o".to_string(), ".bss.niji.phase.use.1setlocale.niji_legacy::global_locale::MAPS".to_string())));
        assert_eq!(state_report(&plan).lines().next(), Some("c.o\t.bss.niji.phase.use.4localtime.__daylight\t.data1"));
        // LAYOUT-STARTUP-STATE-LOCALE-4: the build checks that the cluster's first section starts a page; a
        // later one may be page aligned by its own type (intl::RESOLVED) and is no error.
        let aligned = |name: &str, align: u64| Shdr { align, ..sec(name, SHT_NOBITS, 8) };
        assert!(cluster_starts_page(&[aligned(".data1", 8), aligned(".lbss", 4096), aligned(".lbss", 8), aligned(".lbss", 4096)]).is_ok());
        assert!(cluster_starts_page(&[aligned(".lbss", 8), aligned(".lbss", 4096)]).unwrap_err().contains("first .lbss section aligned to 8"));
        assert!(cluster_starts_page(&[aligned(".lbss.cold", 4096)]).unwrap_err().contains("no .lbss"));
        members[0].1[0].size = STATE_DECLARED_MAX + 1;
        assert!(state_sections(&members, &[Tier::Start]).unwrap_err().contains("over 8192 bytes"));
        members[1].1.push(sec(".bss.niji.phase.soon.x", SHT_NOBITS, 8));
        assert!(state_plan(&members[1..]).unwrap_err().contains("b.o: .bss.niji.phase.soon.x: not a phase section"));
    }

    #[test]
    fn reordered_sections_keep_their_symbols_and_relocations() {
        // LAYOUT-STARTUP-STATE-LOCALE (#4923; no spec clause, layout of the products): the sections named
        // are linked in the order given, and every symbol and relocation still reaches its own data: the
        // program checks the values through pointers (relocations in moved sections and against moved
        // sections, a local and a global symbol) and the addresses follow the order. As in the build, the
        // sections are then renamed to one name (objcopy) and joined (`ld -r`) before the link: both read the
        // object through BFD, which takes a section where its relocations are. The pointers sit at both ends
        // of the emitted order and the order is reversed, so a relocated section always lands after its
        // relocation section's slot unless that moves with it.
        let dir = std::env::temp_dir().join(format!("niji-order-sections-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (src, obj, joined, exe) = (dir.join("o.c"), dir.join("o.o"), dir.join("j.o"), dir.join("o"));
        let c = "extern int a; static int s; int *pa = &a; int a = 1; int b = 2; static int s = 4; int c = 3; int *ps = &s;\n\
                 int main(void) { return *pa == 1 && b == 2 && c == 3 && *ps == 4 && s == 4 && pa == &a ? 0 : 1; }\n";
        fs::write(&src, c).unwrap();
        assert!(Command::new("cc").args(["-c", "-O0", "-fdata-sections", "-fno-pie", "-o"]).arg(&obj).arg(&src).status().unwrap().success());
        let headers = Command::new("readelf").arg("-SW").arg(&obj).output().unwrap();
        let mut want: Vec<String> = String::from_utf8_lossy(&headers.stdout).lines().filter_map(|l| l.split_once("] ").and_then(|(_, r)| r.split_whitespace().next())).filter(|n| n.starts_with(".data.")).map(str::to_string).collect();
        assert_eq!(want.len(), 6, "emitted .data sections: {want:?}");
        want.reverse();
        let mut bytes = fs::read(&obj).unwrap();
        assert!(order_sections(&mut bytes, &want).unwrap() > 0);
        assert_eq!(order_sections(&mut bytes.clone(), &want).unwrap(), 0, "a second pass moves nothing");
        assert!(order_sections(&mut bytes.clone(), &[".data.nope".to_string()]).unwrap_err().contains("0 sections named .data.nope"));
        fs::write(&obj, &bytes).unwrap();
        let mut objcopy = Command::new("objcopy");
        for w in &want {
            objcopy.arg("--rename-section").arg(format!("{w}=.data1"));
        }
        assert!(objcopy.arg(&obj).status().unwrap().success());
        assert!(Command::new("ld").arg("-r").arg("-o").arg(&joined).arg(&obj).status().unwrap().success());
        assert!(Command::new("cc").args(["-no-pie", "-o"]).arg(&exe).arg(&joined).status().unwrap().success());
        assert_eq!(Command::new(&exe).status().unwrap().code(), Some(0), "a reordered symbol or relocation lost its data");
        let nm = Command::new("nm").arg("-n").arg(&exe).output().unwrap();
        let names: Vec<String> = want.iter().map(|w| w[".data.".len()..].to_string()).collect();
        let ours: Vec<String> = String::from_utf8_lossy(&nm.stdout).lines().filter_map(|l| l.split_whitespace().nth(2)).filter(|n| names.iter().any(|w| w == n)).map(str::to_string).collect();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(ours, names, "linked order");
    }

    /// GETOPT-STATE-SO-PAGE (D-X.226, D-X.243; no spec clause: layout of the products): a `so.` phase section
    /// joins [`move_relocated_data`]'s plan with the relocated ones (once when both pick it), and the libc.a
    /// pass leaves it where the compiler put it.
    #[test]
    fn so_only_phase_sections_join_the_library_pass_only() {
        let members = || vec![
            ("a.o".to_string(), vec![sec(".data.niji.phase.so.getopt.niji_boundary::options::NEXT", SHT_PROGBITS, 8), sec(".bss.niji.phase.so.getopt.niji_boundary::options::FIRST", SHT_NOBITS, 8), sec(".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP", SHT_NOBITS, 5376)]),
            ("b.o".to_string(), vec![sec(".data.niji.phase.so.getopt.stdin", SHT_PROGBITS, 8), sec(".rela.data.niji.phase.so.getopt.stdin", SHT_RELA, 24), sec(".data.plain", SHT_PROGBITS, 8)]),
        ];
        let plan = relocated_data_plan(members(), &BTreeSet::new()).unwrap();
        let to = |n: &str| (n.to_string(), STATE_SECTION.to_string());
        assert_eq!(plan["a.o"], [to(".bss.niji.phase.so.getopt.niji_boundary::options::FIRST"), to(".data.niji.phase.so.getopt.niji_boundary::options::NEXT")]);
        assert_eq!(plan["b.o"], [to(".data.niji.phase.so.getopt.stdin")]);
        assert_eq!(plan.len(), 2);
        // The libc.a pass leaves them out: HEAP only.
        assert_eq!(state_plan(&members()).unwrap().renames.values().flatten().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), [".bss.niji.phase.start.3heap.niji_boundary::heap::HEAP"]);
    }

    fn sec(name: &str, kind: u32, size: u64) -> Shdr {
        Shdr { name: name.to_string(), kind, size, align: 8 }
    }

    /// LIBC-DATA-STARTUP-PAGES (D-X.224; no spec clause: layout of the products): a `.data.<symbol>` section
    /// with its own relocation section is picked (RELA or REL); one without, a RELRO `.data.rel.ro.*` one, a
    /// zero-filled one and a relocation section of another type are not.
    #[test]
    fn relocated_data_picks_data_sections_with_relocations() {
        let h = [
            sec(".data.h_errlist", SHT_PROGBITS, 40),
            sec(".rela.data.h_errlist", SHT_RELA, 120),
            sec(".data.plain", SHT_PROGBITS, 8),
            sec(".data.rel.ro.table", SHT_PROGBITS, 64),
            sec(".rela.data.rel.ro.table", SHT_RELA, 24),
            sec(".data.stdin", SHT_PROGBITS, 8),
            sec(".rel.data.stdin", SHT_REL, 16),
            sec(".data.wrongtype", SHT_PROGBITS, 8),
            sec(".rela.data.wrongtype", SHT_PROGBITS, 24),
            sec(".bss.zero", SHT_NOBITS, 8),
            sec(".rela.bss.zero", SHT_RELA, 24),
        ];
        let none = BTreeSet::new();
        assert_eq!(relocated_data(&h, &none), [".data.h_errlist", ".data.stdin"]);
        // An exported object (a copy relocation's source) is picked without relocations; RELRO never is.
        let exported = BTreeSet::from(["plain".to_string(), "rel.ro.table".to_string()]);
        assert_eq!(relocated_data(&h, &exported), [".data.h_errlist", ".data.plain", ".data.stdin"]);
    }

    #[test]
    fn picks_large_bss_sections_per_member() {
        // PAGEFAULTS-4 (no spec clause; layout of the products): zero-filled `.bss.*` of at least
        // MIN bytes, by whole name, whatever its length (readelf -SW cut names at 256 bytes).
        let long = format!(".bss.{}", "x".repeat(300));
        let members = vec![
            ("a.o".to_string(), vec![sec(".text.f", 1, 0x400), sec(".bss.big", SHT_NOBITS, 0x400), sec(".bss.small", SHT_NOBITS, 0x3ff), sec(".tbss.t", SHT_NOBITS, 0x1000), sec(".data.d", 1, 0x2000)]),
            ("b.o".to_string(), vec![sec(".bss.huge", SHT_NOBITS, 0x10000), sec(&long, SHT_NOBITS, 0x800), sec(".bss.notnobits", 1, 0x800)]),
        ];
        let got = cold_sections(&members, MIN);
        assert_eq!(got.len(), 2);
        assert_eq!(got["a.o"], vec![".bss.big".to_string()]);
        assert_eq!(got["b.o"], vec![".bss.huge".to_string(), long]);
    }

    #[test]
    fn first_tables_lead_their_member_and_must_exist_once() {
        // DL-23-2 (no spec clause; layout of the products): a named cold table goes first in its
        // member, whatever its split number or ThinLTO suffix; the rest keep their order; a member
        // without one is not reordered; a missing or ambiguous name is an error.
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<String>>();
        let mut cold = BTreeMap::new();
        cold.insert("ld.o".to_string(), s(&[".bss.2ld11THREAD_MODS", ".bss.2ld6dlopen5NODES.0", ".bss.2ld7readers5TABLE.llvm.123"]));
        cold.insert("other.o".to_string(), s(&[".bss.big"]));
        let got = first_order(&cold, &["2ld6dlopen5NODES"]).unwrap();
        assert_eq!(got.len(), 1, "only the member holding the table is reordered");
        assert_eq!(got["ld.o"], s(&[".bss.2ld6dlopen5NODES.0", ".bss.2ld11THREAD_MODS", ".bss.2ld7readers5TABLE.llvm.123"]));
        assert!(first_order(&cold, &[]).unwrap().is_empty());
        assert!(first_order(&cold, &["5NOPE"]).unwrap_err().contains("0 cold sections"));
        cold.insert("dup.o".to_string(), s(&[".bss.x2ld6dlopen5NODES"]));
        assert!(first_order(&cold, &["2ld6dlopen5NODES"]).unwrap_err().contains("2 cold sections"));
    }
}
