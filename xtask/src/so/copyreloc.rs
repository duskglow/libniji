//! COPYRELOC-ALIGN-GUARD (D-X.1012): libc.so.6's exported writable objects, the ones programs copy-relocate
//! (`stdout`, `__environ`, `optarg`, ...), in one output section of small alignment.
//!
//! The static linker (GNU ld and gold, probed) gives a program's copy of a library object the alignment of the
//! object's address, capped at the `sh_addralign` of the library section holding it. In a page-aligned section,
//! an unrelated change of a few bytes can put an object on a page boundary, and then every program naming it
//! gets a `.bss` page more. Here the objects' input sections are renamed to [`COPY_SECTION`]`.<name>` (or
//! [`COPY_BSS_SECTION`]), collected in that output section (alignment at most [`COPY_ALIGN_MAX`]) by
//! `RW_FILE_TO_PAGE_END`, sorted by alignment, then name. Whatever lies before them, no copy is aligned more than that.
//! [`copy_object_errors`] checks the linked library.

use super::*;

/// The output section of the copy-relocatable objects with file bytes, and the prefix of their renamed input
/// sections; the zero-initialised ones go to [`COPY_BSS_SECTION`] (no file bytes, no page more in the file part)
/// unless they are start-up state ([`crate::coldbss::STATE_SECTION`]). The file part's last page is written by
/// libc's own relocations before a program's copy relocations read it; a zero page would be read first, then
/// written, two faults (D-X.1012).
pub const COPY_SECTION: &str = ".niji_copy";

/// [`COPY_SECTION`] of the zero-initialised (`SHT_NOBITS`) objects that are not start-up state.
pub const COPY_BSS_SECTION: &str = ".niji_copy_bss";

/// The largest alignment of a renamed input section, so of [`COPY_SECTION`]. A page-aligned input smaller
/// than a page is placed (a cluster lead such as `_nl_msg_cat_cntr`), not typed: it is lowered to this.
pub const COPY_ALIGN_MAX: u64 = 16;

/// The largest copy alignment [`copy_object_errors`] accepts beyond twice an object's natural alignment:
/// `.rodata`'s (the read-only exports stay there; a program's copy wastes under 64 bytes, never a page).
pub const COPY_ALIGN_LIMIT: u64 = 64;

const SHT_SYMTAB: u32 = 2;
const SHT_NOBITS: u64 = 8;
const SHF_WRITE: u64 = 1;
const SHF_ALLOC: u64 = 2;
const STT_OBJECT: u8 = 1;

fn get<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N], String> {
    b.get(at..at + N).and_then(|s| s.try_into().ok()).ok_or_else(|| format!("ELF: read past the end at {at:#x}"))
}
fn rd16(b: &[u8], at: usize) -> Result<u64, String> {
    get::<2>(b, at).map(|x| u64::from(u16::from_le_bytes(x)))
}
fn rd32(b: &[u8], at: usize) -> Result<u64, String> {
    get::<4>(b, at).map(|x| u64::from(u32::from_le_bytes(x)))
}
fn rd64(b: &[u8], at: usize) -> Result<u64, String> {
    get::<8>(b, at).map(u64::from_le_bytes)
}
fn us(v: u64) -> Result<usize, String> {
    usize::try_from(v).map_err(|_| format!("ELF: value {v:#x} too large"))
}
fn cstr(b: &[u8], at: usize) -> Result<&[u8], String> {
    let t = b.get(at..).ok_or("ELF: name past the end")?;
    Ok(&t[..t.iter().position(|&c| c == 0).ok_or("ELF: unterminated name")?])
}

/// Rename, in the ELF64 relocatable object `obj`, the section of each defined global object named in `exported`
/// whose section is writable to `COPY_SECTION.<name>` (`COPY_BSS_SECTION.<name>` for a zero-initialised one) (the
/// smallest name of the section's objects). The new names are appended to a copy of the section name table placed at
/// the end of the file. Returns the names given; an over-aligned section that is not a placed one is an error naming
/// the object.
pub fn rename_copy_objects(obj: &mut Vec<u8>, exported: &BTreeSet<String>) -> Result<Vec<String>, String> {
    if obj.get(..7) != Some(&[0x7f, b'E', b'L', b'F', 2, 1, 1][..]) || rd16(obj, 16)? != 1 {
        return Err("not an ELF64 little-endian relocatable object".into());
    }
    let shoff = us(rd64(obj, 0x28)?)?;
    let hdr = |i: usize| shoff + i * 64;
    let mut shnum = us(rd16(obj, 0x3c)?)?;
    if shnum == 0 {
        shnum = us(rd64(obj, hdr(0) + 32)?)?;
    }
    let mut shstrndx = us(rd16(obj, 0x3e)?)?;
    if shstrndx == 0xffff {
        shstrndx = us(rd32(obj, hdr(0) + 40)?)?;
    }
    let mut picked: BTreeMap<usize, String> = BTreeMap::new();
    for t in 0..shnum {
        if rd32(obj, hdr(t) + 4)? != u64::from(SHT_SYMTAB) {
            continue;
        }
        let (off, size, strtab) = (us(rd64(obj, hdr(t) + 24)?)?, us(rd64(obj, hdr(t) + 32)?)?, us(rd32(obj,
            hdr(t) + 40)?)?);
        let stroff = us(rd64(obj, hdr(strtab) + 24)?)?;
        for s in (off..off + size).step_by(24).skip(1) {
            let info = get::<1>(obj, s + 4)?[0];
            let shndx = us(rd16(obj, s + 6)?)?;
            if info & 0xf != STT_OBJECT || info >> 4 == 0 || shndx == 0 || shndx >= 0xff00 || shndx >= shnum {
                continue;
            }
            let name = String::from_utf8_lossy(cstr(obj, stroff + us(rd32(obj, s)?)?)?).into_owned();
            let flags = rd64(obj, hdr(shndx) + 8)?;
            if exported.contains(&name) && flags & (SHF_WRITE | SHF_ALLOC) == SHF_WRITE | SHF_ALLOC {
                let e = picked.entry(shndx).or_insert_with(|| name.clone());
                if name < *e {
                    *e = name;
                }
            }
        }
    }
    if picked.is_empty() {
        return Ok(Vec::new());
    }
    let (stroff, strsize) = (us(rd64(obj, hdr(shstrndx) + 24)?)?, us(rd64(obj, hdr(shstrndx) + 32)?)?);
    let mut table = obj.get(stroff..stroff + strsize).ok_or("ELF: section name table past the end")?.to_vec();
    for (&i, name) in &picked {
        let (align, prefix) = placement(obj, hdr(i), stroff, name)?;
        obj[hdr(i) + 48..hdr(i) + 56].copy_from_slice(&align.to_le_bytes());
        let at = u32::try_from(table.len()).map_err(|_| "ELF: section name table too large")?;
        table.extend_from_slice(format!("{prefix}.{name}\0").as_bytes());
        obj[hdr(i)..hdr(i) + 4].copy_from_slice(&at.to_le_bytes());
    }
    obj.resize(obj.len().next_multiple_of(8), 0);
    let at = obj.len() as u64;
    obj.extend_from_slice(&table);
    obj[hdr(shstrndx) + 24..hdr(shstrndx) + 32].copy_from_slice(&at.to_le_bytes());
    obj[hdr(shstrndx) + 32..hdr(shstrndx) + 40].copy_from_slice(&(table.len() as u64).to_le_bytes());
    Ok(picked.into_values().collect())
}

/// The alignment and output section prefix of the section whose header is at `sh` (names at `stroff`), holding
/// the exported object `name`.
fn placement(obj: &[u8], sh: usize, stroff: usize, name: &str) -> Result<(u64, &'static str), String> {
    let (align, size) = (rd64(obj, sh + 48)?, rd64(obj, sh + 32)?);
    let align = match align {
        a if a <= COPY_ALIGN_MAX => a,
        a if a >= 4096 && size < 4096 => COPY_ALIGN_MAX,
        a => {
            let why = "its program copies would be too (D-X.1012)";
            return Err(format!("{name}: section aligned to {a}, more than {COPY_ALIGN_MAX}: {why}"));
        }
    };
    let state = cstr(obj, stroff + us(rd32(obj, sh)?)?)? == crate::coldbss::STATE_SECTION.as_bytes();
    let prefix = if rd32(obj, sh + 4)? == SHT_NOBITS && !state { COPY_BSS_SECTION } else { COPY_SECTION };
    Ok((align, prefix))
}

/// [`rename_copy_objects`] over the members of `archive` that define an exported object, in place (`work` is
/// scratch). libc.so.6's own input only: libc.a keeps its layout (no copy relocations in static programs).
pub fn move_copy_objects(ar: &str, archive: &Path, work: &Path, exported: &BTreeSet<String>) -> Result<Vec<String>,
    String> {
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let listing = Command::new(ar).arg("t").arg(archive).output().map_err(|e| format!("ar: {e}"))?;
    let members: Vec<String> = String::from_utf8_lossy(&listing.stdout).lines().map(str::to_string).collect();
    run(Command::new(ar).current_dir(work).arg("x").arg(archive))?;
    let (mut changed, mut names) = (Vec::new(), Vec::new());
    for m in members.iter().collect::<BTreeSet<_>>() {
        let path = work.join(m);
        let mut obj = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let got = rename_copy_objects(&mut obj, exported).map_err(|e| format!("copy objects: {m}: {e}"))?;
        if got.is_empty() {
            continue;
        }
        if members.iter().filter(|n| *n == m).count() != 1 {
            return Err(format!("copy objects: archive member {m} is not unique in {}", archive.display()));
        }
        fs::write(&path, obj).map_err(|e| format!("{}: {e}", path.display()))?;
        changed.push(m.clone());
        names.extend(got);
    }
    if !changed.is_empty() {
        run(Command::new(ar).current_dir(work).arg("r").arg(archive).args(&changed))?;
    }
    let _ = fs::remove_dir_all(work);
    names.sort();
    Ok(names)
}

/// The natural alignment an object of `size` bytes can have: the largest power of two dividing it, at most 16.
pub fn natural_align(size: u64) -> u64 {
    if size == 0 { 1 } else { (1u64 << size.trailing_zeros()).min(16) }
}

/// The check of the linked libc.so.6 on `readelf -SW` and `readelf -W --dyn-syms` text: every object a program
/// can link against (a default version `@@`, not `NIJI_PRIVATE`) gets a copy aligned (its address's alignment,
/// capped at its section's) no more than twice its natural alignment or [`COPY_ALIGN_LIMIT`], so never to a page,
/// and every writable one lies in [`COPY_SECTION`] or [`COPY_BSS_SECTION`]. Each error names the object. Returns the
/// objects checked.
pub fn copy_object_errors(readelf_sw: &str, dynsyms: &str) -> Result<usize, String> {
    let mut secs: Vec<(String, String, u64, u64, u64)> = Vec::new();
    for l in readelf_sw.lines() {
        let Some((_, rest)) = l.trim_start().strip_prefix('[').and_then(|r| r.split_once(']')) else { continue };
        let g: Vec<&str> = rest.split_whitespace().collect();
        let hex = |i: usize| g.get(i).and_then(|s| u64::from_str_radix(s, 16).ok());
        let (Some(addr), Some(size), Some(align)) = (hex(2), hex(4), g.last().and_then(|s| s.parse::<u64>()
            .ok())) else { continue };
        let flags = if g.len() == 11 { g[6] } else { "" };
        secs.push((g[0].to_string(), flags.to_string(), addr, size, align));
    }
    let (mut errors, mut checked) = (Vec::new(), 0);
    for l in dynsyms.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        let [_, value, size, "OBJECT", _, _, ndx, name, ..] = f.as_slice() else { continue };
        if *ndx == "UND" || *ndx == "ABS" || !name.contains("@@") || name.ends_with("@@NIJI_PRIVATE") {
            continue;
        }
        let (Ok(addr), Ok(size)) = (u64::from_str_radix(value, 16), size.parse::<u64>()) else { continue };
        let Some((sec, flags, ..)) = secs.iter().find(|(_, _, a, s, _)| *a != 0 && (*a..a + s).contains(&addr)) else {
            errors.push(format!("{name} at {addr:#x}: in no section"));
            continue;
        };
        let sec_align = secs.iter().find(|s| s.0 == *sec).map_or(1, |s| s.4.max(1));
        let copy = (1u64 << addr.trailing_zeros().min(63)).min(sec_align);
        let limit = (2 * natural_align(size)).max(COPY_ALIGN_LIMIT);
        checked += 1;
        if copy > limit {
            let at = format!("{name} ({size} bytes) at {addr:#x} in {sec}");
            errors.push(format!("{at}: a program's copy is aligned to {copy}, limit {limit}"));
        } else if flags.contains('W') && sec != COPY_SECTION && sec != COPY_BSS_SECTION {
            errors.push(format!("{name} at {addr:#x}: writable, in {sec}, not {COPY_SECTION} or {COPY_BSS_SECTION}"));
        }
    }
    if errors.is_empty() {
        Ok(checked)
    } else {
        Err(format!("{} copy-relocatable objects misplaced (D-X.1012, xtask/src/so/copyreloc.rs): {}", errors.len(),
            errors.join("; ")))
    }
}

/// [`copy_object_errors`] on the linked `so`.
pub(super) fn check_copy_objects(so: &Path) -> Result<usize, String> {
    let out = |args: &[&str]| Command::new("readelf").args(args).arg(so).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).map_err(|e| format!("readelf: {e}"));
    copy_object_errors(&out(&["-SW"])?, &out(&["-W", "--dyn-syms"])?).map_err(|e| format!("{}: {e}", so.display()))
}
