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

/// STARTUP-FAULTS-RESTORE: the small statics every static process writes (or reads, then writes)
/// before `main` and in its first `setlocale`, by key suffix (crate hashes dropped,
/// [`crate::hottext::key`]). Their `.data.<symbol>` / `.bss.<symbol>` sections are renamed
/// [`STATE_SECTION`]: GNU ld's default script places `*(.data1)` right after `.data`, next to the
/// start of `.bss`, so they share one or two pages instead of one page each among the rest of
/// `.data` and `.bss` (printf: `SYSINFO_EHDR` and `AVX2_ERMS_FROM` dirtied a `.data` page each,
/// `global_locale::{GLOBAL, LOCK}` a `.bss` page of their own, read first: two faults).
/// `niji_machine_scan_level` (scan.S) is placed there by its own `.section` directive.
/// Measured (one build host, kit printf, `setarch -R`): these six and scan_level 62 -> 61; adding
/// `cpu::{COPY_MIN, FILL_MIN, ERMS_LARGE_FROM}`, fold.S's `cmp_sse` words and
/// `global_locale::MAPS` gained nothing more (61: the freed pages got other first writers), so
/// they stay where they were.
/// STARTUP-FAULTS-RESTORE-3: `nscache::NSCACHE` (608 bytes, written by `nscache::start` in every
/// process) joined: after a merge with next reordered `.data` it sat on a `.data` page of its own,
/// startup only 17 -> 18 (Haswell-EP build host, perf page-fault map of both builds).
/// LAYOUT-DATA-CLUSTERS (D-X.64): `timer::EPOLL`, which the fork child reads (`fork::child_reset`):
/// on a page the parent's start-up never touched, it cost the child a fault of its own. Every other
/// writable start-up key of `startup-data.keys` (then committed) joined too (now [`STATE_LIST_FILE`]), and the
/// static anchor aligns the cluster to the smallest power of two not below its size
/// (`startup_ro::cluster_aligns`), so it takes the fewest pages wherever `.data` ends.
/// LAYOUT-DATA-CLUSTERS-2 (D-X.64): `heap::HEAP` (5376 bytes, above the 4 KiB keyed limit of the time), whose head and
/// tail every process writes (its first allocation): in `.lbss` it took two pages whose place rustc's
/// emission order decided (beside `RESERVE_MEM`, never written at start-up); here it costs 5376 file bytes.
/// The rename runs before [`move_cold_bss`], so a keyed object of 1 KiB to 4 KiB (`process::EXIT_HANDLERS`,
/// 1048 bytes) joins too instead of `.lbss`.
/// LAYOUT-DATA-CLUSTERS-3 (D-X.67): `time::zone::NEXT_ID` (4 bytes) and `__tzname` (a `section` entry),
/// written by the first zone load (localtime_r, tzset): next's `.data` ended with `__tzname`, which shared
/// the cluster's first page; with the cluster aligned it sat alone on a `.data` page (first localtime_r
/// 20 -> 21 faults, fast, perf page-fault map). Here they cost no page of their own.
/// LAYOUT-DATA-CLUSTERS-6: the cluster's members are DECLARED in one hand-kept list, never taken from a
/// trace. The trace-derived keys (`startup-data.keys`) could not converge: an object already moved into
/// `.data1` dropped out of the next trace, so keys flipped between regenerations, and one profile's pass
/// dropped the other's keys. The list names each static once for every profile (LLVM's split parts and
/// ThinLTO suffixes match their static), and a trace only checks it (hot_text_products).
pub const STATE_LIST_FILE: &str = "crates/libc-so/startup-state.list";
/// See [`STATE_LIST_FILE`].
pub const STATE_SECTION: &str = ".data1";
/// A declared section larger than this is refused: zero-initialised members of the cluster become file
/// bytes, and a large table would spread the cluster over pages start-up does not write.
pub const STATE_DECLARED_MAX: u64 = 8192;

/// One entry of [`STATE_LIST_FILE`].
#[derive(Clone, Debug, PartialEq)]
enum Declared {
    /// A Rust static by path, as the tail of its v0 symbol (`C13niji_boundary4heap4HEAP`).
    Path(String),
    /// An object in `.data.<name>` or `.bss.<name>`.
    Symbol(String),
    /// A whole section name.
    Section(String),
}

/// The line of [`STATE_LIST_FILE`] after which every entry is first-call state ([`FIRST_CALL_SECTION`]).
pub const FIRST_CALL_LINE: &str = "cluster first-call";

/// The line of [`STATE_LIST_FILE`] that opens the fork cluster (D-X.235): state every `fork` reads and the locks
/// a `fork` with threads takes and releases. Placed as the start tier is (in `.data1`, after it), on the pages
/// such a `fork` writes anyway; it ends at [`START_LINE`] (the start tier resumes) or [`FIRST_CALL_LINE`].
pub const FORK_LINE: &str = "cluster fork";

/// The line of [`STATE_LIST_FILE`] that closes the fork cluster: start-tier entries follow.
pub const START_LINE: &str = "cluster start";

/// The marker of a [`STATE_LIST_FILE`] entry placed in libc.so.6 only ([`move_relocated_data`]); libc.a
/// keeps it where the compiler put it ([`move_startup_state`] skips it).
pub const SO_ONLY: &str = "so-only";

/// One parsed entry: (entry, the line as written, may be absent: `fast-only`, first-call state: after
/// [`FIRST_CALL_LINE`], libc.so.6 only: [`SO_ONLY`]).
type Entry = (Declared, String, bool, bool, bool);

/// The entries of a `startup-state.list` text ([`Entry`]).
fn declared(text: &str) -> Result<Vec<Entry>, String> {
    let (mut out, mut first, mut fork, mut closed) = (Vec::new(), false, false, false);
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let reason = raw.split_once('#').map_or("", |(_, r)| r.trim());
        if line.is_empty() {
            continue;
        }
        if line == FIRST_CALL_LINE {
            if first {
                return Err(format!("{STATE_LIST_FILE}:{}: a second `{FIRST_CALL_LINE}`", n + 1));
            }
            first = true;
            continue;
        }
        if line == FORK_LINE {
            if fork || closed || first {
                return Err(format!("{STATE_LIST_FILE}:{}: `{FORK_LINE}` again or after `{FIRST_CALL_LINE}`", n + 1));
            }
            fork = true;
            continue;
        }
        if line == START_LINE {
            if !fork {
                return Err(format!("{STATE_LIST_FILE}:{}: `{START_LINE}` without an open `{FORK_LINE}`", n + 1));
            }
            (fork, closed) = (false, true);
            continue;
        }
        let mut f: Vec<&str> = line.split_whitespace().collect();
        let so_only = f.last() == Some(&SO_ONLY);
        if so_only {
            f.pop();
        }
        let optional = f.last() == Some(&"fast-only");
        if optional {
            f.pop();
        }
        let ident = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && !s.starts_with(|c: char| c.is_ascii_digit() || c == '_');
        let d = match f.as_slice() {
            ["symbol", name] => Declared::Symbol((*name).to_string()),
            ["section", name] => Declared::Section((*name).to_string()),
            [path] if path.contains("::") && path.split("::").all(ident) => {
                Declared::Path(std::iter::once("C".to_string()).chain(path.split("::").map(|s| format!("{}{s}", s.len()))).collect())
            }
            _ => return Err(format!("{STATE_LIST_FILE}:{}: not an entry: {line}", n + 1)),
        };
        // The reason column (D-X.231): a start-tier entry names why the start path writes it, a fork-cluster
        // entry why every fork reads or a threaded fork writes it, so nothing else joins the start-up data bin
        // unexplained.
        if !first && reason.is_empty() {
            let why = if fork { "why every fork touches it" } else { "why the start path writes it" };
            return Err(format!("{STATE_LIST_FILE}:{}: {line} names no reason (end the entry with `# <{why}>`)", n + 1));
        }
        out.push((d, f.join(" "), optional, first, so_only));
    }
    Ok(out)
}

/// `name` without an LLVM split number (`.0`) or ThinLTO suffix (`.llvm.<n>`).
fn split_stem(name: &str) -> &str {
    let name = name.rsplit_once(".llvm.").filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(name, |(s, _)| s);
    match name.rsplit_once('.') {
        Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => s,
        _ => name,
    }
}

/// The declared start-up state sections per archive member ([`STATE_LIST_FILE`]), from the members'
/// section headers (whole names). Every entry not marked `fast-only` must name at least one section: a
/// renamed or removed static is an error, not a silent return to a page of its own.
/// Each section comes with the position of its entry in the list.
fn state_sections(members: &[(String, Vec<Shdr>)], list: &[Entry]) -> Result<BTreeMap<String, Vec<(String, usize)>>, String> {
    let mut out: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    let (mut seen, mut big) = (vec![0usize; list.len()], Vec::new());
    for (member, s) in members.iter().flat_map(|(m, h)| h.iter().map(move |s| (m, s))) {
        let name = s.name.as_str();
        // `.data.rel.<symbol>`: a written static whose initial value the link gives (heap::RESERVE_LAST, D-X.225).
        let raw = name.strip_prefix(".data.rel.").or_else(|| name.strip_prefix(".data.")).or_else(|| name.strip_prefix(".bss."));
        // LLVM may split a static and number the part (`.data.<symbol>.0`); under ThinLTO a split part is
        // `<symbol>.0.llvm.<n>`: both suffixes go (timer::EPOLL).
        let k = raw.map(|sym| match sym.rsplit_once('.') {
            Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !s.ends_with(".llvm") => crate::hottext::key(s),
            _ => crate::hottext::key(sym),
        });
        let hit = list.iter().position(|(d, _, _, _, _)| match d {
            Declared::Section(n) => n == name,
            Declared::Symbol(n) => raw == Some(n.as_str()),
            Declared::Path(p) => k.as_deref().is_some_and(|k| split_stem(k).ends_with(p.as_str())),
        });
        let Some(i) = hit else { continue };
        seen[i] += 1;
        if s.size > STATE_DECLARED_MAX {
            big.push(format!("{name} ({} bytes)", s.size));
        }
        out.entry(member.clone()).or_default().push((name.to_string(), i));
    }
    let missing: Vec<&str> = list.iter().zip(&seen).filter(|((_, _, optional, _, _), n)| !optional && **n == 0).map(|((_, l, _, _, _), _)| l.as_str()).collect();
    if !missing.is_empty() {
        return Err(format!("start-up state: no .data/.bss section for {} (renamed or removed? update {STATE_LIST_FILE})", missing.join(", ")));
    }
    if !big.is_empty() {
        return Err(format!("start-up state: declared sections over {STATE_DECLARED_MAX} bytes: {} (declare only small state in {STATE_LIST_FILE})", big.join(", ")));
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

/// The entries of [`STATE_LIST_FILE`] under `root`, split: (every library's, i.e. [`move_startup_state`]'s;
/// libc.so.6 only, [`SO_ONLY`]: [`move_relocated_data`]'s).
fn state_list(root: &Path) -> Result<(Vec<Entry>, Vec<Entry>), String> {
    Ok(split_so_only(declared(&fs::read_to_string(root.join(STATE_LIST_FILE)).map_err(|e| format!("{STATE_LIST_FILE}: {e}"))?)?))
}

/// See [`state_list`].
fn split_so_only(list: Vec<Entry>) -> (Vec<Entry>, Vec<Entry>) {
    list.into_iter().partition(|e| !e.4)
}

/// The renames of [`move_relocated_data`]: per member, its relocated `.data.<symbol>` sections and the
/// sections the `so_only` entries name (each entry must name one), all to [`STATE_SECTION`].
fn relocated_data_plan(members: Vec<(String, Vec<Shdr>)>, exported: &BTreeSet<String>, so_only: &[Entry]) -> Result<BTreeMap<String, Vec<(String, String)>>, String> {
    let declared = state_sections(&members, so_only).map_err(|e| format!("{SO_ONLY} {e}"))?;
    Ok(members
        .into_iter()
        .map(|(m, h)| {
            let mut names = relocated_data(&h, exported);
            names.extend(declared.get(&m).into_iter().flatten().map(|(s, _)| s.clone()).filter(|s| s != STATE_SECTION));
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
/// start. GETOPT-STATE-SO-PAGE (D-X.226): so do the sections of the [`SO_ONLY`] entries of [`STATE_LIST_FILE`]
/// under `root`. Returns the number renamed (each checked afterwards).
pub fn move_relocated_data(ar: &str, archive: &Path, work: &Path, exported: &BTreeSet<String>, root: &Path) -> Result<usize, String> {
    let renames = relocated_data_plan(archive_headers(archive)?, exported, &state_list(root)?.1)?;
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

/// Rename the declared start-up state sections of `archive` ([`STATE_LIST_FILE`] under `root`) to
/// [`STATE_SECTION`] in place; `work` is scratch. Returns the number renamed.
pub fn move_startup_state(ar: &str, archive: &Path, root: &Path, work: &Path) -> Result<usize, String> {
    // The libc.so.6-only entries are [`move_relocated_data`]'s.
    let list = state_list(root)?.0;
    let members = archive_headers(archive)?;
    let plan = state_plan(&members, &list)?;
    if let Some((m, first)) = &plan.lead {
        // The cluster's first section starts a page, before the renames make the names ambiguous.
        let _ = fs::remove_dir_all(work);
        fs::create_dir_all(work).map_err(|e| e.to_string())?;
        run(Command::new(ar).current_dir(work).arg("x").arg(archive).arg(m))?;
        run(Command::new("objcopy").arg(format!("--set-section-alignment={first}={FIRST_CALL_ALIGN}")).arg(work.join(m)))?;
        run(Command::new(ar).current_dir(work).arg("r").arg(archive).arg(m))?;
        let _ = fs::remove_dir_all(work);
    }
    let n = rename(ar, archive, work, "start-up state", &plan.renames, Some(&plan.order))?;
    if let Some((m, _)) = &plan.lead {
        let after = archive_headers(archive)?;
        cluster_starts_page(after.iter().filter(|(n, _)| n == m).flat_map(|(_, h)| h)).map_err(|e| format!("start-up state: {m}: {e}"))?;
    }
    Ok(n)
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

/// LAYOUT-STARTUP-STATE-LOCALE-3 (ruling #4942): the zero-filled first-call state (entries after
/// [`FIRST_CALL_LINE`]: what the first setlocale, setenv, localtime_r, mktime and catalog lookups touch,
/// never a process that makes none of those calls) goes here, after `.bss` in GNU ld's default script, not
/// into [`STATE_SECTION`]: there it lay between the every-process tier and the C members' start-up words
/// (`__libc_stack_end`, `environ`, linked after the Rust object), and the `true` probe touched one page
/// more (intl::RESOLVED alone is 4 KiB). In `.lbss` it stays in the one writable segment a static PIE
/// needs (`.ldata` would start a second). Initialised first-call objects cannot be zero-filled and stay in
/// [`STATE_SECTION`], after the every-process tier (list order).
pub const FIRST_CALL_SECTION: &str = ".lbss";
/// The first-call cluster starts a page, so its page split depends only on the list and the objects'
/// sizes (anonymous zero-filled pages have no fault-around window to fit).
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
fn state_plan(members: &[(String, Vec<Shdr>)], list: &[Entry]) -> Result<StatePlan, String> {
    let state = state_sections(members, list)?;
    let order = state_order(&state);
    // member -> its zero-filled first-call sections (list entries after FIRST_CALL_LINE) and their bytes.
    let mut zero: BTreeMap<String, (Vec<String>, u64)> = BTreeMap::new();
    for (m, secs) in &state {
        for (s, i) in secs {
            let nobits = members.iter().filter(|(n, _)| n == m).flat_map(|(_, h)| h).find(|h| &h.name == s && h.kind == SHT_NOBITS);
            if let Some(h) = nobits.filter(|_| list[*i].3) {
                let e = zero.entry(m.clone()).or_default();
                e.0.push(s.clone());
                e.1 += h.size;
            }
        }
    }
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

/// LAYOUT-STARTUP-STATE-LOCALE (ruling #4923): the order of each member's start-up state in
/// [`STATE_SECTION`]: list order, then section name (the split parts of one static). The whole
/// library is one LTO object, whose compiler emitted the same objects in an order that changed with
/// any code change anywhere; the `.data1` pages then held other objects and the start-up probes'
/// counts moved with unrelated changes (tool 54 -> 55 at 9 of the pads measured). In list order the
/// cluster's layout depends only on the list and the objects' sizes.
fn state_order(state: &BTreeMap<String, Vec<(String, usize)>>) -> BTreeMap<String, Vec<String>> {
    state
        .iter()
        .map(|(m, secs)| {
            let mut v: Vec<&(String, usize)> = secs.iter().collect();
            v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            (m.clone(), v.into_iter().map(|(s, _)| s.clone()).collect())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_startup_state_is_found_whatever_its_symbol_suffixes() {
        // LAYOUT-DATA-CLUSTERS-6 (D-X.64; no spec clause, layout of the products): a declared Rust static is
        // picked whatever its crate hash, split number or ThinLTO suffix, a `symbol` and a `section` entry by
        // name; an undeclared static (also one whose path only ends like a declared one) stays; a missing
        // entry is an error unless it is `fast-only`; a declared section over STATE_DECLARED_MAX is refused.
        let list = declared("# c\nniji_boundary::heap::HEAP # w\nniji_boundary::timer::EPOLL # why\nsymbol __rseq_size # w\nsection .bss.environ # w\nniji_boundary::dispatch::FMA  fast-only # w\n").unwrap();
        assert_eq!(list.len(), 5);
        assert_eq!(list[0].0, Declared::Path("C13niji_boundary4heap4HEAP".into()));
        let mut members = vec![
            ("a.o".to_string(), vec![sec(".data._RNvNtCsQ9_13niji_boundary5timer5EPOLL.1", 1, 8), sec(".bss._RNvNtCsAbC12_13niji_boundary4heap4HEAP", SHT_NOBITS, 5376), sec(".data._RNvNtCsQ9_13niji_boundary5timer5EPOLL.0.llvm.42", 1, 8)]),
            ("b.o".to_string(), vec![sec(".bss.__rseq_size", SHT_NOBITS, 4), sec(".bss.environ", SHT_NOBITS, 8), sec(".data._RNvNtCsQ9_13niji_boundary4heap5OTHER", 1, 8), sec(".bss._RNvNtCsQ9_13niji_boundary5xheap4HEAP", SHT_NOBITS, 8)]),
        ];
        let got = state_sections(&members, &list).unwrap();
        assert_eq!((got["a.o"].len(), got["b.o"].len()), (3, 2));
        assert!(!got["b.o"].iter().any(|(n, _)| n.contains("OTHER") || n.contains("xheap")));
        // LAYOUT-STARTUP-STATE-LOCALE (#4923): list order, then name, whatever the headers' order.
        let order = state_order(&got);
        assert_eq!(order["a.o"], [".bss._RNvNtCsAbC12_13niji_boundary4heap4HEAP", ".data._RNvNtCsQ9_13niji_boundary5timer5EPOLL.0.llvm.42", ".data._RNvNtCsQ9_13niji_boundary5timer5EPOLL.1"]);
        assert_eq!(order["b.o"], [".bss.__rseq_size", ".bss.environ"]);
        // LAYOUT-STARTUP-STATE-LOCALE-3 (ruling #4942): entries after the cluster line are first-call state.
        // The zero-filled ones of the member with the most such bytes go to the page-aligned `.lbss` cluster,
        // in list order, ahead of that member's cold tables; an initialised one, and another member's, stay
        // in `.data1` after the every-process tier.
        let fc_list = declared("niji_boundary::heap::HEAP # w\ncluster first-call\nniji_legacy::intl::RESOLVED\nsymbol stdout\nsymbol __daylight\nniji_legacy::intl::LOCK\n").unwrap();
        assert_eq!(fc_list.iter().map(|e| e.3).collect::<Vec<_>>(), [false, true, true, true, true]);
        assert!(declared("cluster first-call\ncluster first-call\n").unwrap_err().contains("a second"));
        let fc_members = vec![
            ("r.o".to_string(), vec![sec(".bss.big", SHT_NOBITS, 2048), sec(".bss._RNvNtCs1_11niji_legacy4intl4LOCK", SHT_NOBITS, 4), sec(".data.stdout", 1, 8), sec(".bss._RNvNtCs1_11niji_legacy4intl8RESOLVED", SHT_NOBITS, 4096), sec(".bss._RNvNtCs1_13niji_boundary4heap4HEAP", SHT_NOBITS, 5376)]),
            ("c.o".to_string(), vec![sec(".bss.__daylight", SHT_NOBITS, 4)]),
        ];
        let plan = state_plan(&fc_members, &fc_list).unwrap();
        let to = |m: &str, s: &str, want: &str| plan.renames[m].iter().any(|(f, t)| f.ends_with(s) && t == want);
        assert!(to("r.o", "4HEAP", ".data1") && to("r.o", "RESOLVED", ".lbss") && to("r.o", "4LOCK", ".lbss") && to("r.o", "stdout", ".data1") && to("c.o", "__daylight", ".data1"), "{:?}", plan.renames);
        assert_eq!(plan.order["r.o"], [".bss._RNvNtCs1_13niji_boundary4heap4HEAP", ".data.stdout", ".bss._RNvNtCs1_11niji_legacy4intl8RESOLVED", ".bss._RNvNtCs1_11niji_legacy4intl4LOCK", ".bss.big"]);
        assert_eq!(plan.lead, Some(("r.o".to_string(), ".bss._RNvNtCs1_11niji_legacy4intl8RESOLVED".to_string())));
        // LAYOUT-STARTUP-STATE-LOCALE-4: the build checks that the cluster's first section starts a page; a
        // later one may be page aligned by its own type (intl::RESOLVED) and is no error.
        let aligned = |name: &str, align: u64| Shdr { align, ..sec(name, SHT_NOBITS, 8) };
        assert!(cluster_starts_page(&[aligned(".data1", 8), aligned(".lbss", 4096), aligned(".lbss", 8), aligned(".lbss", 4096)]).is_ok());
        assert!(cluster_starts_page(&[aligned(".lbss", 8), aligned(".lbss", 4096)]).unwrap_err().contains("first .lbss section aligned to 8"));
        assert!(cluster_starts_page(&[aligned(".lbss.cold", 4096)]).unwrap_err().contains("no .lbss"));
        assert!(state_sections(&members[1..], &list).unwrap_err().contains("for niji_boundary::heap::HEAP, niji_boundary::timer::EPOLL ("));
        members[0].1[0].size = STATE_DECLARED_MAX + 1;
        assert!(state_sections(&members, &list).unwrap_err().contains("over 8192 bytes"));
        assert!(declared("niji_boundary::_x::Y # w\n").is_err() && declared("foo bar # w\n").is_err());
        // D-X.231: a start-tier entry without a reason is refused; a first-call entry needs none.
        assert!(declared("niji_boundary::heap::HEAP\n").unwrap_err().contains("names no reason"));
        assert!(declared("niji_boundary::heap::HEAP #  \n").unwrap_err().contains("names no reason"));
        assert!(declared("cluster first-call\nniji_legacy::intl::LOCK\n").is_ok());
        // D-X.235: the fork cluster is placed as the start tier, needs a reason, comes once and before first-call.
        let fk = declared("niji_boundary::heap::HEAP # w\ncluster fork\nniji_boundary::fork::USED # f\ncluster first-call\nniji_legacy::intl::LOCK\n").unwrap();
        assert_eq!(fk.iter().map(|e| (e.1.as_str(), e.3)).collect::<Vec<_>>(), [("niji_boundary::heap::HEAP", false), ("niji_boundary::fork::USED", false), ("niji_legacy::intl::LOCK", true)]);
        assert!(declared("cluster fork\nniji_boundary::fork::USED\n").unwrap_err().contains("why every fork touches it"));
        assert!(declared("cluster fork\ncluster fork\n").unwrap_err().contains("again or after"));
        assert!(declared("cluster first-call\ncluster fork\n").unwrap_err().contains("again or after"));
        // `cluster start` closes it: the start tier resumes (reason required), and the cluster cannot open again.
        let mid = declared("cluster fork\nniji_boundary::fork::USED # f\ncluster start\nniji_boundary::stdio::FREE # s\n").unwrap();
        assert_eq!(mid.iter().map(|e| e.3).collect::<Vec<_>>(), [false, false]);
        assert!(declared("cluster fork\ncluster start\nniji_boundary::stdio::FREE\n").unwrap_err().contains("why the start path writes it"));
        assert!(declared("cluster start\n").unwrap_err().contains("without an open"));
        assert!(declared("cluster fork\ncluster start\ncluster fork\n").unwrap_err().contains("again or after"));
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

    /// GETOPT-STATE-SO-PAGE (D-X.226; no spec clause: layout of the products): a `so-only` entry is parsed as
    /// such (with `fast-only` too), [`move_relocated_data`]'s plan renames its sections with the relocated ones (once
    /// when both pick it), and a `so-only` entry that names no section is an error.
    #[test]
    fn so_only_entries_join_the_library_pass_only() {
        let list = declared("niji_boundary::heap::HEAP # w\nniji_boundary::options::NEXT  so-only # w\nsymbol stdin so-only # w\nniji_boundary::x::GONE  fast-only so-only # w\n").unwrap();
        assert_eq!(list.iter().map(|e| (e.2, e.4)).collect::<Vec<_>>(), [(false, false), (false, true), (false, true), (true, true)]);
        assert_eq!(list[1].1, "niji_boundary::options::NEXT");
        let (plain, so) = split_so_only(list);
        let members = || vec![
            ("a.o".to_string(), vec![sec(".data._RNvNtCsQ9_13niji_boundary7options4NEXT", SHT_PROGBITS, 8), sec(".data._RNvNtCsQ9_13niji_boundary7options5FIRST", SHT_PROGBITS, 8), sec(".bss._RNvNtCsAbC12_13niji_boundary4heap4HEAP", SHT_NOBITS, 5376)]),
            ("b.o".to_string(), vec![sec(".data.stdin", SHT_PROGBITS, 8), sec(".rela.data.stdin", SHT_RELA, 24), sec(".data.plain", SHT_PROGBITS, 8)]),
        ];
        let plan = relocated_data_plan(members(), &BTreeSet::new(), &so).unwrap();
        let to = |n: &str| (n.to_string(), STATE_SECTION.to_string());
        assert_eq!(plan["a.o"], [to(".data._RNvNtCsQ9_13niji_boundary7options4NEXT")]);
        assert_eq!(plan["b.o"], [to(".data.stdin")]);
        assert_eq!(plan.len(), 2);
        // The libc.a pass's list leaves them out: HEAP only.
        assert_eq!(state_sections(&members(), &plain).unwrap().values().flatten().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), [".bss._RNvNtCsAbC12_13niji_boundary4heap4HEAP"]);
        let missing = declared("niji_boundary::options::GONE so-only # w\n").unwrap();
        assert!(relocated_data_plan(members(), &BTreeSet::new(), &missing).unwrap_err().contains("niji_boundary::options::GONE"));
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
