//! The section-granular `libc.a` (D-X.242): the product crate's one
//! LTO object is written back as one archive member per allocated section, so an ordinary static link takes
//! only the sections its references reach (what `--gc-sections` keeps) and the code stays byte for byte the same.
//!
//! - A unit (one member) is one allocated section, a COMDAT group with its sections, a section with
//!   `SHF_LINK_ORDER` together with the section it names, or a start-up cluster ([`CLUSTERS`]: relro, `.data1`, `.rodata1`). Members
//!   follow the object's own section order. GNU ld places the members it pulls in the order it resolves their
//!   symbols, not in archive order, so sections whose relative order the layout needs share a member; the rest is
//!   placed by section name (`.text.sorted.*`, `.rodata1`, `.data1`) as before.
//! - A relocation against a local or section symbol of another unit is rewritten against a hidden global defined
//!   there: `__niji_split.<name>` for a symbol whose name is unique in the object (or a section starting with one),
//!   which `hottext::key` reads as `<name>`, else `__niji_split.<section>.<offset>` (`.i` appended for an IFUNC);
//!   the dot keeps both apart from every C or Rust name. Globals stay by name.
//! - Each `.eh_frame` FDE moves to its function's member with a copy of its CIE.
//! - Sections a link must keep without a reference (`SHF_GNU_RETAIN`, `SHF_EXCLUDE` link edges, D-22.16) form one
//!   member defining `__niji_split.kept`, which every member defining a start-up root (a symbol the static anchors
//!   leave undefined) references.
//! - Every member gets `.note.GNU-stack` and the object's `.note.gnu.property`. Debug sections, `.comment` and the
//!   address-significance table are not carried (the shipped archive has no debug sections either).
//!
//! [`split_object`] re-reads what it wrote and compares it with the object ([`verify`]): the same section bytes,
//! the same defined globals, every `SHF_LINK_ORDER` link, every relocation reaching the same place, every FDE with
//! its CIE.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_RELA: u32 = 4;
const SHT_NOBITS: u32 = 8;
const SHT_REL: u32 = 9;
const SHT_GROUP: u32 = 17;
const SHT_SYMTAB_SHNDX: u32 = 18;
const SHT_LLVM_ADDRSIG: u32 = 0x6fff_4c03;
const SHF_ALLOC: u64 = 0x2;
const SHF_INFO_LINK: u64 = 0x40;
const SHF_LINK_ORDER: u64 = 0x80;
const SHF_MERGE: u64 = 0x10;
const SHF_GROUP: u64 = 0x200;
const SHF_TLS: u64 = 0x400;
const SHF_GNU_RETAIN: u64 = 0x20_0000;
const SHF_EXCLUDE: u64 = 0x8000_0000;
const SHN_UNDEF: u32 = 0;
const SHN_LORESERVE: u32 = 0xff00;
const SHN_ABS: u32 = 0xfff1;
const SHN_COMMON: u32 = 0xfff2;
const SHN_XINDEX: u32 = 0xffff;
const STB_LOCAL: u8 = 0;
const STB_GLOBAL: u8 = 1;
const STT_NOTYPE: u8 = 0;
const STT_OBJECT: u8 = 1;
const STT_FUNC: u8 = 2;
const STT_SECTION: u8 = 3;
const STT_FILE: u8 = 4;
const STT_TLS: u8 = 6;
const STT_GNU_IFUNC: u8 = 10;
const STV_HIDDEN: u8 = 2;

/// The symbol every member defining a start-up root references, defined by the member of the kept sections.
pub const KEPT: &str = "__niji_split.kept";
/// The section-name prefixes whose sections stay one member each, in the object's order (the link editor places the
/// members it pulls in the order it resolves them, not archive order): the start-up relro cluster, whose page-aligned
/// head must lead it, and the start-up data clusters `.data1` and `.rodata1`, whose padding and page budget
/// (WINDOW-BIN-BYTES) follow their order.
const CLUSTERS: [&str; 3] = [crate::startup_ro::RELRO_SECTION, ".data1", ".rodata1"];

/// The index in [`CLUSTERS`] of the cluster a section of this name belongs to.
fn cluster_of(name: &str) -> Option<usize> {
    CLUSTERS.iter().position(|c| name.starts_with(c))
}
/// The prefix of the hidden globals that carry a reference across members.
pub const PROXY_PREFIX: &str = "__niji_split.";

#[derive(Clone, Debug)]
struct Shdr {
    name: String,
    ty: u32,
    flags: u64,
    off: usize,
    size: u64,
    link: u32,
    info: u32,
    align: u64,
    entsize: u64,
}

#[derive(Clone, Debug)]
struct Sym {
    name: String,
    info: u8,
    other: u8,
    shndx: u32,
    value: u64,
    size: u64,
}

impl Sym {
    fn bind(&self) -> u8 {
        self.info >> 4
    }
    fn ty(&self) -> u8 {
        self.info & 0xf
    }
    /// Defined in a section of the object (not undefined, absolute or common).
    fn in_section(&self) -> bool {
        self.shndx != SHN_UNDEF && self.shndx < SHN_LORESERVE
    }
}

#[derive(Clone, Copy, Debug)]
struct Rela {
    off: u64,
    sym: u32,
    ty: u32,
    addend: i64,
}

/// A parsed x86-64 ELF64 relocatable object.
struct Obj<'a> {
    data: &'a [u8],
    sh: Vec<Shdr>,
    syms: Vec<Sym>,
    /// Target section index -> its relocations.
    relas: BTreeMap<usize, Vec<Rela>>,
    /// The names exactly one symbol of the object carries.
    once: HashSet<String>,
    /// Section index -> the symbol (index) of such a name at its start: a data or function symbol, never an IFUNC
    /// (a section-relative reference to an IFUNC's place means its resolver, the symbol the resolved function).
    head: HashMap<usize, usize>,
}

fn rd<const N: usize>(d: &[u8], at: usize) -> Result<[u8; N], String> {
    at.checked_add(N).and_then(|end| d.get(at..end)).and_then(|s| <[u8; N]>::try_from(s).ok()).ok_or_else(|| format!("a read of {N} bytes at {at} lies outside the object"))
}
fn u16_at(d: &[u8], at: usize) -> Result<u16, String> {
    rd(d, at).map(u16::from_le_bytes)
}
fn u32_at(d: &[u8], at: usize) -> Result<u32, String> {
    rd(d, at).map(u32::from_le_bytes)
}
fn u64_at(d: &[u8], at: usize) -> Result<u64, String> {
    rd(d, at).map(u64::from_le_bytes)
}
fn us(v: u64) -> Result<usize, String> {
    usize::try_from(v).map_err(|_| format!("{v} does not fit an offset"))
}
fn cstr(d: &[u8], at: usize) -> Result<String, String> {
    let s = d.get(at..).ok_or_else(|| format!("string at {at} outside its table"))?;
    let end = s.iter().position(|&b| b == 0).ok_or_else(|| format!("string at {at} not terminated"))?;
    Ok(String::from_utf8_lossy(&s[..end]).into_owned())
}

impl<'a> Obj<'a> {
    fn parse(data: &'a [u8]) -> Result<Self, String> {
        if !data.starts_with(b"\x7fELF\x02\x01") || u16_at(data, 16)? != 1 || u16_at(data, 18)? != 62 {
            return Err("not an x86-64 ELF64 little-endian relocatable object".into());
        }
        let shoff = us(u64_at(data, 0x28)?)?;
        if u16_at(data, 0x3a)? != 64 {
            return Err("section header entries are not 64 bytes".into());
        }
        let hdr = |i: usize| -> Result<usize, String> { i.checked_mul(64).and_then(|o| o.checked_add(shoff)).ok_or_else(|| "section header offset overflows".to_string()) };
        let mut shnum = usize::from(u16_at(data, 0x3c)?);
        let mut shstrndx = u32::from(u16_at(data, 0x3e)?);
        if shnum == 0 && shoff != 0 {
            shnum = us(u64_at(data, hdr(0)? + 32)?)?;
        }
        if shstrndx == SHN_XINDEX {
            shstrndx = u32_at(data, hdr(0)? + 40)?;
        }
        let mut raw = Vec::with_capacity(shnum);
        for i in 0..shnum {
            let at = hdr(i)?;
            let sh = Shdr {
                name: u32_at(data, at)?.to_string(),
                ty: u32_at(data, at + 4)?,
                flags: u64_at(data, at + 8)?,
                off: us(u64_at(data, at + 24)?)?,
                size: u64_at(data, at + 32)?,
                link: u32_at(data, at + 40)?,
                info: u32_at(data, at + 44)?,
                align: u64_at(data, at + 48)?,
                entsize: u64_at(data, at + 56)?,
            };
            if sh.ty != SHT_NOBITS && sh.off.checked_add(us(sh.size)?).is_none_or(|end| end > data.len()) {
                return Err(format!("section {i} lies outside the object"));
            }
            raw.push(sh);
        }
        let strtab_of = |raw: &[Shdr], i: usize| -> Result<&'a [u8], String> {
            let s = raw.get(i).ok_or_else(|| format!("string table {i} does not exist"))?;
            s.off.checked_add(us(s.size)?).and_then(|end| data.get(s.off..end)).ok_or_else(|| format!("string table {i} lies outside the object"))
        };
        let shstr = strtab_of(&raw, us(u64::from(shstrndx))?)?;
        for s in &mut raw {
            s.name = cstr(shstr, s.name.parse::<usize>().unwrap_or(usize::MAX))?;
        }
        let mut obj = Obj { data, sh: raw, syms: Vec::new(), relas: BTreeMap::new(), once: HashSet::new(), head: HashMap::new() };
        let symtabs: Vec<usize> = (0..obj.sh.len()).filter(|&i| obj.sh[i].ty == SHT_SYMTAB).collect();
        let [symtab] = symtabs[..] else { return Err(format!("{} symbol tables (one expected)", symtabs.len())) };
        let strtab = strtab_of(&obj.sh, us(u64::from(obj.sh[symtab].link))?)?;
        let xindex = (0..obj.sh.len()).find(|&i| obj.sh[i].ty == SHT_SYMTAB_SHNDX && us(u64::from(obj.sh[i].link)) == Ok(symtab)).map(|i| obj.bytes(i));
        let st = obj.bytes(symtab);
        for (k, e) in st.as_chunks::<24>().0.iter().enumerate() {
            let mut shndx = u32::from(u16_at(e, 6)?);
            if shndx == SHN_XINDEX {
                shndx = u32_at(xindex.ok_or("an extended section index without SHT_SYMTAB_SHNDX")?, k * 4)?;
            }
            obj.syms.push(Sym { name: cstr(strtab, us(u64::from(u32_at(e, 0)?))?)?, info: e[4], other: e[5], shndx, value: u64_at(e, 8)?, size: u64_at(e, 16)? });
        }
        for i in 0..obj.sh.len() {
            match obj.sh[i].ty {
                SHT_REL => return Err(format!("{}: SHT_REL relocations (x86-64 objects use SHT_RELA)", obj.sh[i].name)),
                SHT_RELA => {
                    let target = us(u64::from(obj.sh[i].info))?;
                    let mut v = Vec::new();
                    for e in obj.bytes(i).as_chunks::<24>().0 {
                        let info = u64_at(e, 8)?;
                        let r = Rela { off: u64_at(e, 0)?, sym: u32::try_from(info >> 32).map_err(|e| e.to_string())?, ty: u32::try_from(info & 0xffff_ffff).map_err(|e| e.to_string())?, addend: i64::from_le_bytes(rd(e, 16)?) };
                        if us(u64::from(r.sym))? >= obj.syms.len() {
                            return Err(format!("{}: relocation symbol {} out of range", obj.sh[i].name, r.sym));
                        }
                        v.push(r);
                    }
                    obj.relas.entry(target).or_default().extend(v);
                }
                _ => {}
            }
        }
        let mut count: HashMap<&str, usize> = HashMap::new();
        for s in &obj.syms {
            *count.entry(s.name.as_str()).or_default() += 1;
        }
        // A name that could read as a section-index proxy, or as KEPT, is left out.
        let usable = |n: &str| count.get(n) == Some(&1) && !n.starts_with(|c: char| c.is_ascii_digit()) && format!("{PROXY_PREFIX}{n}") != KEPT;
        obj.once = obj.syms.iter().map(|s| s.name.as_str()).filter(|n| !n.is_empty() && usable(n)).map(str::to_string).collect();
        for (k, s) in obj.syms.iter().enumerate() {
            if s.in_section() && s.value == 0 && matches!(s.ty(), STT_NOTYPE | STT_OBJECT | STT_FUNC) && obj.once.contains(&s.name) {
                obj.head.entry(Obj::idx(s.shndx)).or_insert(k);
            }
        }
        Ok(obj)
    }

    /// The contents of section `i` (empty for `SHT_NOBITS`).
    fn bytes(&self, i: usize) -> &'a [u8] {
        let s = &self.sh[i];
        if s.ty == SHT_NOBITS {
            return &[];
        }
        &self.data[s.off..s.off + usize::try_from(s.size).unwrap_or(0)]
    }

    fn sym(&self, i: u32) -> &Sym {
        &self.syms[usize::try_from(i).unwrap_or(0)]
    }

    fn idx(i: u32) -> usize {
        usize::try_from(i).unwrap_or(usize::MAX)
    }
}

/// What happens to each section of the object.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Content,
    Kept,
    EhFrame,
    Property,
    Skip,
}

fn c_ident(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()) && !name.as_bytes()[0].is_ascii_digit()
}

fn role(s: &Shdr) -> Result<Role, String> {
    let n = s.name.as_str();
    Ok(match s.ty {
        0 | SHT_RELA | SHT_SYMTAB | SHT_STRTAB | SHT_SYMTAB_SHNDX | SHT_LLVM_ADDRSIG => Role::Skip,
        _ if n == ".eh_frame" => Role::EhFrame,
        // Recreated in every member; the embedded bitcode is excluded from every link.
        _ if n == ".note.GNU-stack" || n == ".llvmbc" || n == ".llvmcmd" => Role::Skip,
        _ if n == ".note.gnu.property" => Role::Property,
        SHT_GROUP => Role::Content,
        _ if s.flags & (SHF_GNU_RETAIN | SHF_EXCLUDE) != 0 || c_ident(n) => Role::Kept,
        _ if [".init_array", ".fini_array", ".preinit_array", ".ctors", ".dtors"].iter().any(|p| n == *p || n.strip_prefix(p).is_some_and(|r| r.starts_with('.'))) => Role::Kept,
        _ if s.flags & SHF_ALLOC != 0 => Role::Content,
        _ if n.starts_with(".debug_") || n == ".comment" => Role::Skip,
        _ => return Err(format!("{n}: a section the splitter does not know (not allocated, not debug)")),
    })
}

/// The units of an object: each a list of section indices (a group's section first), in the object's order.
struct Plan {
    units: Vec<Vec<usize>>,
    unit_of: Vec<Option<usize>>,
    /// The unit of the kept sections, if any.
    kept: Option<usize>,
    /// The units defining a start-up root: each references [`KEPT`] when there are kept sections.
    roots: BTreeSet<usize>,
    /// The unit of the absolute globals: the kept unit, else the first root's, else the first.
    home: usize,
    eh: Option<usize>,
    property: Option<usize>,
}

/// Assigns every COMDAT group and its non-relocation members to one unit; a group holding a
/// start-up cluster section joins that cluster's member so GNU ld cannot pull it ahead of `RELRO_HEAD`.
fn place_groups(
    o: &Obj,
    roles: &[Role],
    unit_of: &mut [Option<usize>],
    units: &mut Vec<Vec<usize>>,
    cluster: &mut [Option<usize>; CLUSTERS.len()],
) -> Result<(), String> {
    let n = o.sh.len();
    for g in (0..n).filter(|&i| o.sh[i].ty == SHT_GROUP) {
        let d = o.bytes(g);
        let mut unit = vec![g];
        for w in d.as_chunks::<4>().0.iter().skip(1) {
            let m = Obj::idx(u32_at(w, 0)?);
            if m >= n || unit_of[m].is_some() {
                return Err(format!("group {} lists section {m} twice or out of range", o.sh[g].name));
            }
            if roles[m] == Role::Kept || (roles[m] == Role::Skip && o.sh[m].ty != SHT_RELA) {
                return Err(format!("{}: a kept or unallocated section inside a group", o.sh[m].name));
            }
            if o.sh[m].ty != SHT_RELA {
                unit.push(m);
            }
        }
        let u = match unit.iter().skip(1).filter_map(|&m| cluster_of(&o.sh[m].name)).min() {
            Some(c) => *cluster[c].get_or_insert_with(|| {
                units.push(Vec::new());
                units.len() - 1
            }),
            None => {
                units.push(Vec::new());
                units.len() - 1
            }
        };
        for &m in &unit {
            unit_of[m] = Some(u);
        }
        units[u].extend(unit);
    }
    Ok(())
}

/// Verifies every start-up relro section stays in one member with `RELRO_HEAD` first among its
/// allocated sections.
fn check_relro_cluster(o: &Obj, units: &[Vec<usize>], unit_of: &[Option<usize>]) -> Result<(), String> {
    let relro = |i: usize| o.sh[i].name.starts_with(crate::startup_ro::RELRO_SECTION);
    let relro_units: BTreeSet<usize> = (0..o.sh.len()).filter(|&i| relro(i)).filter_map(|i| unit_of[i]).collect();
    if relro_units.len() > 1 {
        let bad: Vec<String> = (0..o.sh.len())
            .filter(|&i| relro(i))
            .map(|i| format!("[{i}] {} (flags={:#x}, unit={:?})", o.sh[i].name, o.sh[i].flags, unit_of[i]))
            .collect();
        return Err(format!("start-up relro cluster split across {} units: {}", relro_units.len(), bad.join(", ")));
    }
    if let Some(&u) = relro_units.first() {
        let alloc: Vec<usize> = units[u].iter().copied().filter(|&i| o.sh[i].flags & SHF_ALLOC != 0).collect();
        if alloc.iter().any(|&i| o.sh[i].name == crate::startup_ro::RELRO_HEAD)
            && alloc.first().is_none_or(|&i| o.sh[i].name != crate::startup_ro::RELRO_HEAD)
        {
            return Err("start-up relro cluster head does not lead its member's allocated sections".into());
        }
    }
    Ok(())
}

fn plan(o: &Obj, roots: &BTreeSet<String>) -> Result<Plan, String> {
    let n = o.sh.len();
    let mut roles = Vec::with_capacity(n);
    for s in &o.sh {
        roles.push(role(s)?);
    }
    let mut unit_of: Vec<Option<usize>> = vec![None; n];
    let mut units: Vec<Vec<usize>> = Vec::new();
    let mut cluster: [Option<usize>; CLUSTERS.len()] = [None; CLUSTERS.len()];
    place_groups(o, &roles, &mut unit_of, &mut units, &mut cluster)?;
    let mut kept = Vec::new();
    for i in 0..n {
        match roles[i] {
            Role::Content if unit_of[i].is_none() && o.sh[i].flags & SHF_LINK_ORDER == 0 && cluster_of(&o.sh[i].name).is_some() => {
                let c = cluster_of(&o.sh[i].name).unwrap_or(0);
                let u = *cluster[c].get_or_insert(units.len());
                if u == units.len() {
                    units.push(Vec::new());
                }
                unit_of[i] = Some(u);
                units[u].push(i);
            }
            Role::Content if unit_of[i].is_none() && o.sh[i].flags & SHF_LINK_ORDER == 0 => {
                unit_of[i] = Some(units.len());
                units.push(vec![i]);
            }
            Role::Kept => kept.push(i),
            _ => {}
        }
    }
    let linked: Vec<usize> = (0..n).filter(|&i| roles[i] == Role::Content && unit_of[i].is_none()).collect();
    for i in linked {
        let u = unit_of.get(Obj::idx(o.sh[i].link)).copied().flatten().ok_or_else(|| format!("{}: SHF_LINK_ORDER to a section of no unit", o.sh[i].name))?;
        unit_of[i] = Some(u);
        units[u].push(i);
    }
    let mut kept_unit = None;
    if !kept.is_empty() {
        for &i in &kept {
            unit_of[i] = Some(units.len());
        }
        kept_unit = Some(units.len());
        units.push(kept);
    }
    // The object's order: by each unit's first section; group headers lead their unit, and the
    // page-aligned start-up relro head leads its cluster's allocated sections.
    for u in &mut units {
        u.sort_by_key(|&i| (o.sh[i].ty != SHT_GROUP, o.sh[i].name != crate::startup_ro::RELRO_HEAD, i));
    }
    let mut order: Vec<usize> = (0..units.len()).collect();
    order.sort_by_key(|&u| units[u].iter().copied().min());
    let mut renum = vec![0; units.len()];
    for (new, &old) in order.iter().enumerate() {
        renum[old] = new;
    }
    let units: Vec<Vec<usize>> = order.iter().map(|&u| units[u].clone()).collect();
    let unit_of: Vec<Option<usize>> = unit_of.into_iter().map(|u| u.map(|u| renum[u])).collect();
    let kept = kept_unit.map(|u| renum[u]);
    let mut root_units = BTreeSet::new();
    for s in o.syms.iter().filter(|s| s.bind() != STB_LOCAL && s.in_section() && roots.contains(&s.name)) {
        root_units.insert(unit_of[Obj::idx(s.shndx)].ok_or_else(|| format!("{}: a start-up root in a section of no unit", s.name))?);
    }
    if kept.is_some() && root_units.is_empty() {
        return Err(format!("the object has kept sections but defines none of the start-up roots {roots:?}"));
    }
    if kept.is_some_and(|k| root_units.contains(&k)) {
        return Err("a start-up root is defined in a kept section".into());
    }
    check_relro_cluster(o, &units, &unit_of)?;
    let home = kept.or_else(|| root_units.first().copied()).unwrap_or(0);
    let eh = (0..n).find(|&i| roles[i] == Role::EhFrame);
    let property = (0..n).find(|&i| roles[i] == Role::Property);
    Ok(Plan { units, unit_of, kept, roots: root_units, home, eh, property })
}

/// One `.eh_frame` record: its offset and total length (length field included).
#[derive(Clone, Copy, Debug)]
struct Rec {
    off: usize,
    len: usize,
    /// For an FDE, the offset of its CIE.
    cie: Option<usize>,
}

fn eh_records(d: &[u8]) -> Result<Vec<Rec>, String> {
    let (mut pos, mut out) = (0usize, Vec::new());
    while pos < d.len() {
        let len = u32_at(d, pos)?;
        if len == 0 {
            pos += 4;
            continue;
        }
        if len == u32::MAX {
            return Err(".eh_frame: a 64-bit record length".into());
        }
        let total = us(u64::from(len))? + 4;
        if pos + total > d.len() || total < 8 {
            return Err(format!(".eh_frame: record at {pos} overruns the section"));
        }
        let id = us(u64::from(u32_at(d, pos + 4)?))?;
        let cie = if id == 0 { None } else { Some((pos + 4).checked_sub(id).ok_or_else(|| format!(".eh_frame: FDE at {pos} points before the section"))?) };
        out.push(Rec { off: pos, len: total, cie });
        pos += total;
    }
    Ok(out)
}

/// A relocation's target independent of symbol tables: a place in a section of the object, or a name left undefined.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Target {
    At(usize, u64),
    Name(String),
}

/// A built member: its bytes and, per content section in order, the object's section index.
pub struct Member {
    pub name: String,
    pub body: Vec<u8>,
    sections: Vec<usize>,
}

/// Counts for the build log.
#[derive(Default, Debug)]
pub struct Stats {
    pub members: usize,
    pub proxies: usize,
    pub fdes: usize,
    pub kept: usize,
}

struct OutSec {
    name: String,
    ty: u32,
    flags: u64,
    link: u32,
    info: u32,
    align: u64,
    entsize: u64,
    data: Vec<u8>,
    nobits: u64,
}

fn proxy_name(sec: usize, value: u64, ifunc: bool) -> String {
    format!("{PROXY_PREFIX}{sec}.{value:x}{}", if ifunc { ".i" } else { "" })
}

/// Whether `r` against `s` names a place in a mergeable section by its section symbol: the link editor maps the
/// place `addend` through the merge, so the proxy must sit at that place (with addend 0), not at the section's start.
fn merge_place(o: &Obj, s: &Sym) -> bool {
    s.ty() == STT_SECTION && s.in_section() && o.sh[Obj::idx(s.shndx)].flags & SHF_MERGE != 0
}

/// The proxy a relocation `r` against the local symbol `s` of another unit goes through: (name, value, addend,
/// the symbol whose type and size it takes). A symbol whose name is the object's only one of that name, or a section
/// symbol whose section starts with one ([`Obj::head`]), gives `<PROXY_PREFIX><name>`: the layout keys and the
/// traces read it as that name (`hottext::key` drops the prefix), so the alias adds no name a program's map,
/// trace or fault report could show instead. Other places are named by section index and offset.
fn proxy_for<'o>(o: &'o Obj, s: &'o Sym, r: &Rela) -> Result<(String, u64, i64, Option<&'o Sym>), String> {
    let t = Obj::idx(s.shndx);
    if merge_place(o, s) {
        let at = u64::try_from(r.addend).ok().filter(|&a| a <= o.sh[t].size).ok_or_else(|| format!("a reference to {} + {} outside the section", o.sh[t].name, r.addend))?;
        return Ok((format!("{PROXY_PREFIX}{t}.{at:x}.m"), at, 0, None));
    }
    if s.ty() != STT_SECTION && o.once.contains(&s.name) {
        return Ok((format!("{PROXY_PREFIX}{}", s.name), s.value, r.addend, Some(s)));
    }
    if s.ty() == STT_SECTION {
        if let Some(&h) = o.head.get(&t) {
            return Ok((format!("{PROXY_PREFIX}{}", o.syms[h].name), 0, r.addend, Some(&o.syms[h])));
        }
        return Ok((proxy_name(t, 0, false), 0, r.addend, None));
    }
    Ok((proxy_name(t, s.value, s.ty() == STT_GNU_IFUNC), s.value, r.addend, Some(s)))
}

struct Builder<'o, 'a> {
    o: &'o Obj<'a>,
    p: &'o Plan,
    /// FDE record offsets per unit, in the object's order.
    fdes: Vec<Vec<usize>>,
    recs: BTreeMap<usize, Rec>,
    /// Proxy name -> (section, value, type, size).
    proxies: BTreeMap<String, (usize, u64, u8, u64)>,
}

impl<'o, 'a> Builder<'o, 'a> {
    fn new(o: &'o Obj<'a>, p: &'o Plan) -> Result<Self, String> {
        let mut b = Builder { o, p, fdes: vec![Vec::new(); p.units.len()], recs: BTreeMap::new(), proxies: BTreeMap::new() };
        if let Some(eh) = p.eh {
            let relas = o.relas.get(&eh).map_or(&[][..], Vec::as_slice);
            for r in eh_records(o.bytes(eh))? {
                b.recs.insert(r.off, r);
                if r.cie.is_none() {
                    continue;
                }
                let at = u64::try_from(r.off + 8).map_err(|e| e.to_string())?;
                let pc = relas.iter().find(|x| x.off == at).ok_or_else(|| format!(".eh_frame: FDE at {} has no relocation on its start address", r.off))?;
                let s = o.sym(pc.sym);
                let u = if s.in_section() { p.unit_of[Obj::idx(s.shndx)] } else { None };
                let u = u.ok_or_else(|| format!(".eh_frame: FDE at {} covers {} outside every unit", r.off, s.name))?;
                b.fdes[u].push(r.off);
            }
        }
        // The proxies: every local or section symbol a unit's relocations reach in another unit.
        for (u, secs) in p.units.iter().enumerate() {
            let fde_relas = b.unit_eh_relas(u);
            let all = secs.iter().flat_map(|s| o.relas.get(s).into_iter().flatten()).chain(fde_relas.iter());
            for r in all {
                let s = o.sym(r.sym);
                if s.bind() != STB_LOCAL || !s.in_section() {
                    continue;
                }
                let t = Obj::idx(s.shndx);
                let tu = p.unit_of[t].ok_or_else(|| format!("a relocation reaches {} in {}, a section of no unit", s.name, o.sh[t].name))?;
                if tu == u {
                    continue;
                }
                let (name, value, _, named) = proxy_for(o, s, r)?;
                let ty = if o.sh[t].flags & SHF_TLS != 0 {
                    STT_TLS
                } else {
                    match named.map(Sym::ty) {
                        Some(k @ (STT_FUNC | STT_OBJECT | STT_GNU_IFUNC)) => k,
                        _ => STT_NOTYPE,
                    }
                };
                let size = named.map_or(0, |n| n.size);
                b.proxies.entry(name).or_insert((t, value, ty, size));
            }
        }
        if let Some(s) = o.syms.iter().find(|s| s.name.starts_with(PROXY_PREFIX) || s.name == KEPT) {
            return Err(format!("the object already has a symbol {}: the split's names would clash", s.name));
        }
        Ok(b)
    }

    /// The `.eh_frame` relocations of unit `u`'s FDEs and their CIEs.
    fn unit_eh_relas(&self, u: usize) -> Vec<Rela> {
        let (Some(eh), Some(fdes)) = (self.p.eh, self.fdes.get(u)) else { return Vec::new() };
        let relas = self.o.relas.get(&eh).map_or(&[][..], Vec::as_slice);
        let mut out = Vec::new();
        for f in fdes {
            let r = self.recs[f];
            for rec in [Some(r), r.cie.and_then(|c| self.recs.get(&c).copied())].into_iter().flatten() {
                out.extend(relas.iter().filter(|x| usize::try_from(x.off).is_ok_and(|o| o >= rec.off && o < rec.off + rec.len)));
            }
        }
        out
    }

    fn member(&self, u: usize) -> Result<Member, String> {
        let (o, p) = (self.o, self.p);
        let secs = &p.units[u];
        let mut out: Vec<OutSec> = vec![OutSec { name: String::new(), ty: 0, flags: 0, link: 0, info: 0, align: 0, entsize: 0, data: Vec::new(), nobits: 0 }];
        let mut new_idx: HashMap<usize, u32> = HashMap::new();
        for &s in secs {
            let h = &o.sh[s];
            new_idx.insert(s, u32::try_from(out.len()).map_err(|e| e.to_string())?);
            out.push(OutSec { name: h.name.clone(), ty: h.ty, flags: h.flags, link: 0, info: 0, align: h.align, entsize: h.entsize, data: o.bytes(s).to_vec(), nobits: if h.ty == SHT_NOBITS { h.size } else { 0 } });
        }
        // An `SHF_LINK_ORDER` section names its section by index: [`plan`] keeps both in one unit.
        for &s in secs.iter().filter(|&&s| o.sh[s].flags & SHF_LINK_ORDER != 0) {
            let to = *new_idx.get(&Obj::idx(o.sh[s].link)).ok_or_else(|| format!("{}: SHF_LINK_ORDER to a section outside its member", o.sh[s].name))?;
            out[new_idx[&s] as usize].link = to;
        }
        // `.eh_frame`: each CIE the unit's FDEs use (once), then the FDEs; relocations move with their record.
        let mut eh_relas: Vec<Rela> = Vec::new();
        let mut eh_out = None;
        if let (Some(eh), false) = (p.eh, self.fdes[u].is_empty()) {
            let src = o.bytes(eh);
            let relas = o.relas.get(&eh).map_or(&[][..], Vec::as_slice);
            let mut data = Vec::new();
            let mut cie_at: HashMap<usize, usize> = HashMap::new();
            let copy = |rec: Rec, data: &mut Vec<u8>, eh_relas: &mut Vec<Rela>| -> usize {
                let at = data.len();
                data.extend_from_slice(&src[rec.off..rec.off + rec.len]);
                for x in relas.iter().filter(|x| usize::try_from(x.off).is_ok_and(|o| o >= rec.off && o < rec.off + rec.len)) {
                    let off = x.off - rec.off as u64 + at as u64;
                    eh_relas.push(Rela { off, ..*x });
                }
                at
            };
            for f in &self.fdes[u] {
                let r = self.recs[f];
                let c = r.cie.ok_or("an FDE without a CIE")?;
                let crec = *self.recs.get(&c).ok_or_else(|| format!(".eh_frame: FDE at {f} names no CIE at {c}"))?;
                let new_c = match cie_at.get(&c) {
                    Some(&a) => a,
                    None => {
                        let a = copy(crec, &mut data, &mut eh_relas);
                        cie_at.insert(c, a);
                        a
                    }
                };
                let at = copy(r, &mut data, &mut eh_relas);
                let ptr = u32::try_from(at + 4 - new_c).map_err(|e| e.to_string())?;
                data[at + 4..at + 8].copy_from_slice(&ptr.to_le_bytes());
            }
            let h = &o.sh[eh];
            eh_out = Some(out.len());
            new_idx.insert(eh, u32::try_from(out.len()).map_err(|e| e.to_string())?);
            out.push(OutSec { name: h.name.clone(), ty: h.ty, flags: h.flags, link: 0, info: 0, align: h.align, entsize: h.entsize, data, nobits: 0 });
        }
        out.push(OutSec { name: ".note.GNU-stack".into(), ty: 1, flags: 0, link: 0, info: 0, align: 1, entsize: 0, data: Vec::new(), nobits: 0 });
        if let Some(pr) = p.property {
            let h = &o.sh[pr];
            out.push(OutSec { name: h.name.clone(), ty: h.ty, flags: h.flags, link: 0, info: 0, align: h.align, entsize: h.entsize, data: o.bytes(pr).to_vec(), nobits: 0 });
        }

        // Symbols: locals (section symbols, then the object's locals here), then globals (defined, then undefined).
        let mut locals: Vec<(String, u8, u8, u32, u64, u64)> = vec![(String::new(), 0, 0, 0, 0, 0)];
        let mut sec_sym: HashMap<usize, u32> = HashMap::new();
        let mut sym_idx: HashMap<u32, u32> = HashMap::new();
        let mut placed: Vec<usize> = secs.clone();
        placed.extend(p.eh.filter(|_| eh_out.is_some()));
        for &s in &placed {
            sec_sym.insert(s, u32::try_from(locals.len()).map_err(|e| e.to_string())?);
            locals.push((String::new(), STT_SECTION, 0, new_idx[&s], 0, 0));
        }
        let mut relocs: Vec<(usize, Vec<Rela>)> = secs.iter().filter_map(|s| o.relas.get(s).map(|r| (*s, r.clone()))).collect();
        if let Some(eh) = p.eh.filter(|_| eh_out.is_some()) {
            relocs.push((eh, eh_relas));
        }
        let here = |s: &Sym| s.in_section() && secs.contains(&Obj::idx(s.shndx));
        for (k, s) in o.syms.iter().enumerate().skip(1) {
            let local_here = s.bind() == STB_LOCAL && s.ty() != STT_SECTION && s.ty() != STT_FILE && here(s);
            if local_here {
                sym_idx.insert(u32::try_from(k).map_err(|e| e.to_string())?, u32::try_from(locals.len()).map_err(|e| e.to_string())?);
                locals.push((s.name.clone(), s.info, s.other, new_idx[&Obj::idx(s.shndx)], s.value, s.size));
            }
        }
        // Local absolute symbols a relocation here names.
        for (_, rs) in &relocs {
            for r in rs {
                let s = o.sym(r.sym);
                if s.bind() == STB_LOCAL && s.shndx == SHN_ABS && !sym_idx.contains_key(&r.sym) {
                    sym_idx.insert(r.sym, u32::try_from(locals.len()).map_err(|e| e.to_string())?);
                    locals.push((s.name.clone(), s.info, s.other, SHN_ABS, s.value, s.size));
                }
            }
        }
        let first_global = locals.len();
        let mut globals: Vec<(String, u8, u8, u32, u64, u64)> = Vec::new();
        let mut by_name: HashMap<String, u32> = HashMap::new();
        let add_global = |g: (String, u8, u8, u32, u64, u64), globals: &mut Vec<_>, by_name: &mut HashMap<String, u32>| -> Result<u32, String> {
            if let Some(&i) = by_name.get(&g.0) {
                return Ok(i);
            }
            let i = u32::try_from(first_global + globals.len()).map_err(|e| e.to_string())?;
            by_name.insert(g.0.clone(), i);
            globals.push(g);
            Ok(i)
        };
        for (k, s) in o.syms.iter().enumerate().skip(1) {
            if s.bind() == STB_LOCAL {
                continue;
            }
            if s.shndx == SHN_COMMON {
                return Err(format!("{}: a common symbol", s.name));
            }
            let def = if here(s) {
                Some(new_idx[&Obj::idx(s.shndx)])
            } else if s.shndx == SHN_ABS && u == p.home {
                Some(SHN_ABS)
            } else {
                None
            };
            if let Some(sh) = def {
                let i = add_global((s.name.clone(), s.info, s.other, sh, s.value, s.size), &mut globals, &mut by_name)?;
                sym_idx.insert(u32::try_from(k).map_err(|e| e.to_string())?, i);
            }
        }
        for (name, &(t, value, ty, size)) in &self.proxies {
            if secs.contains(&t) {
                add_global((name.clone(), (STB_GLOBAL << 4) | ty, STV_HIDDEN, new_idx[&t], value, size), &mut globals, &mut by_name)?;
            }
        }
        if Some(u) == p.kept {
            // On an allocated kept section when there is one (a link-edge section is excluded from the output).
            let on = secs.iter().find(|&&s| o.sh[s].flags & SHF_ALLOC != 0).unwrap_or(&secs[0]);
            add_global((KEPT.into(), STB_GLOBAL << 4, STV_HIDDEN, new_idx[on], 0, 0), &mut globals, &mut by_name)?;
        }
        if p.kept.is_some() && p.roots.contains(&u) {
            add_global((KEPT.into(), STB_GLOBAL << 4, STV_HIDDEN, SHN_UNDEF, 0, 0), &mut globals, &mut by_name)?;
        }
        // The relocations, against this member's symbols.
        let mut rela_secs: Vec<(usize, Vec<u8>)> = Vec::new();
        for (s, rs) in &relocs {
            let mut bytes = Vec::with_capacity(rs.len() * 24);
            for r in rs {
                let t = o.sym(r.sym);
                let mut addend = r.addend;
                let new_sym = if r.sym == 0 {
                    0
                } else if t.ty() == STT_SECTION && here(t) {
                    sec_sym[&Obj::idx(t.shndx)]
                } else if let Some(&i) = sym_idx.get(&r.sym) {
                    i
                } else if t.bind() == STB_LOCAL && t.in_section() {
                    let (name, _, a, _) = proxy_for(o, t, r)?;
                    addend = a;
                    let ty = if o.sh[Obj::idx(t.shndx)].flags & SHF_TLS != 0 { STT_TLS } else { STT_NOTYPE };
                    add_global((name, (STB_GLOBAL << 4) | ty, STV_HIDDEN, SHN_UNDEF, 0, 0), &mut globals, &mut by_name)?
                } else if t.bind() != STB_LOCAL {
                    // Defined in another member: a strong reference pulls it; undefined in the object: as it was.
                    let bind = if t.shndx == SHN_UNDEF { t.bind() } else { STB_GLOBAL };
                    let ty = if t.ty() == STT_TLS { STT_TLS } else { STT_NOTYPE };
                    add_global((t.name.clone(), (bind << 4) | ty, t.other & 3, SHN_UNDEF, 0, 0), &mut globals, &mut by_name)?
                } else {
                    return Err(format!("a relocation names {} (section index {:#x}), which no member can define", t.name, t.shndx));
                };
                bytes.extend_from_slice(&r.off.to_le_bytes());
                bytes.extend_from_slice(&((u64::from(new_sym) << 32) | u64::from(r.ty)).to_le_bytes());
                bytes.extend_from_slice(&addend.to_le_bytes());
            }
            rela_secs.push((*s, bytes));
        }
        let symtab_idx = u32::try_from(out.len() + rela_secs.len()).map_err(|e| e.to_string())?;
        for (s, bytes) in rela_secs {
            let target = &o.sh[s];
            let flags = SHF_INFO_LINK | (target.flags & SHF_GROUP);
            out.push(OutSec { name: format!(".rela{}", target.name), ty: SHT_RELA, flags, link: symtab_idx, info: new_idx[&s], align: 8, entsize: 24, data: bytes, nobits: 0 });
        }
        // A group lists its sections (and their relocations) in this member's numbering.
        for &g in secs.iter().filter(|&&g| o.sh[g].ty == SHT_GROUP) {
            let gi = usize::try_from(new_idx[&g]).map_err(|e| e.to_string())?;
            let d = o.bytes(g);
            let mut data = d.get(..4).ok_or("an empty group")?.to_vec();
            for w in d.as_chunks::<4>().0.iter().skip(1) {
                let m = Obj::idx(u32_at(w, 0)?);
                let ni = if o.sh[m].ty == SHT_RELA {
                    let tgt = Obj::idx(o.sh[m].info);
                    let pos = out.iter().position(|x| x.ty == SHT_RELA && x.info == new_idx[&tgt]).ok_or("a group's relocation section was not written")?;
                    u32::try_from(pos).map_err(|e| e.to_string())?
                } else {
                    new_idx[&m]
                };
                data.extend_from_slice(&ni.to_le_bytes());
            }
            let sig = o.sh[g].info;
            let ns = match sym_idx.get(&sig) {
                Some(&i) => i,
                None => return Err(format!("group {}: its signature symbol is not in the member", o.sh[g].name)),
            };
            out[gi].data = data;
            out[gi].link = symtab_idx;
            out[gi].info = ns;
        }
        // The symbol and string tables.
        let mut strtab = vec![0u8];
        let mut strs: HashMap<String, u32> = HashMap::new();
        let mut symtab = Vec::new();
        for (name, info, other, shndx, value, size) in locals.iter().chain(globals.iter()) {
            let n = if name.is_empty() {
                0
            } else if let Some(&n) = strs.get(name) {
                n
            } else {
                let n = u32::try_from(strtab.len()).map_err(|e| e.to_string())?;
                strtab.extend_from_slice(name.as_bytes());
                strtab.push(0);
                strs.insert(name.clone(), n);
                n
            };
            symtab.extend_from_slice(&n.to_le_bytes());
            symtab.push(*info);
            symtab.push(*other);
            symtab.extend_from_slice(&u16::try_from(*shndx).map_err(|e| e.to_string())?.to_le_bytes());
            symtab.extend_from_slice(&value.to_le_bytes());
            symtab.extend_from_slice(&size.to_le_bytes());
        }
        let strtab_idx = symtab_idx + 1;
        out.push(OutSec { name: ".symtab".into(), ty: SHT_SYMTAB, flags: 0, link: strtab_idx, info: u32::try_from(first_global).map_err(|e| e.to_string())?, align: 8, entsize: 24, data: symtab, nobits: 0 });
        out.push(OutSec { name: ".strtab".into(), ty: SHT_STRTAB, flags: 0, link: 0, info: 0, align: 1, entsize: 0, data: strtab, nobits: 0 });
        out.push(OutSec { name: ".shstrtab".into(), ty: SHT_STRTAB, flags: 0, link: 0, info: 0, align: 1, entsize: 0, data: Vec::new(), nobits: 0 });
        let body = write_elf(o.data, out)?;
        Ok(Member { name: format!("c-s{}.o", secs[0]), body, sections: secs.clone() })
    }
}

fn write_elf(orig: &[u8], mut out: Vec<OutSec>) -> Result<Vec<u8>, String> {
    let mut shstr = vec![0u8];
    let mut names = Vec::with_capacity(out.len());
    for s in &out {
        if s.name.is_empty() {
            names.push(0u32);
            continue;
        }
        names.push(u32::try_from(shstr.len()).map_err(|e| e.to_string())?);
        shstr.extend_from_slice(s.name.as_bytes());
        shstr.push(0);
    }
    let last = out.len() - 1;
    out[last].data = shstr;
    if out.len() >= usize::try_from(SHN_LORESERVE).unwrap_or(0) {
        return Err("a member with too many sections".into());
    }
    let mut f = orig[..64].to_vec();
    let mut offs = Vec::with_capacity(out.len());
    for s in &out {
        let a = usize::try_from(s.align.max(1)).map_err(|e| e.to_string())?;
        while !f.len().is_multiple_of(a) {
            f.push(0);
        }
        offs.push(f.len());
        f.extend_from_slice(&s.data);
    }
    while !f.len().is_multiple_of(8) {
        f.push(0);
    }
    let shoff = u64::try_from(f.len()).map_err(|e| e.to_string())?;
    for (i, s) in out.iter().enumerate() {
        let size = if s.ty == SHT_NOBITS { s.nobits } else { u64::try_from(s.data.len()).map_err(|e| e.to_string())? };
        f.extend_from_slice(&names[i].to_le_bytes());
        f.extend_from_slice(&s.ty.to_le_bytes());
        f.extend_from_slice(&s.flags.to_le_bytes());
        f.extend_from_slice(&0u64.to_le_bytes());
        f.extend_from_slice(&u64::try_from(if i == 0 { 0 } else { offs[i] }).map_err(|e| e.to_string())?.to_le_bytes());
        f.extend_from_slice(&size.to_le_bytes());
        f.extend_from_slice(&s.link.to_le_bytes());
        f.extend_from_slice(&s.info.to_le_bytes());
        f.extend_from_slice(&s.align.to_le_bytes());
        f.extend_from_slice(&s.entsize.to_le_bytes());
    }
    // e_shoff, no program headers, e_shentsize, e_shnum, e_shstrndx.
    f[0x28..0x30].copy_from_slice(&shoff.to_le_bytes());
    f[0x20..0x28].copy_from_slice(&0u64.to_le_bytes());
    f[0x18..0x20].copy_from_slice(&0u64.to_le_bytes());
    f[0x36..0x38].copy_from_slice(&0u16.to_le_bytes());
    f[0x38..0x3a].copy_from_slice(&0u16.to_le_bytes());
    f[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
    f[0x3c..0x3e].copy_from_slice(&u16::try_from(out.len()).map_err(|e| e.to_string())?.to_le_bytes());
    f[0x3e..0x40].copy_from_slice(&u16::try_from(last).map_err(|e| e.to_string())?.to_le_bytes());
    Ok(f)
}

/// Splits the relocatable object `data` into members ([`Member`]); `roots` are the symbols the static anchors
/// leave undefined. The result is checked against the object ([`verify`]) before it is returned.
pub fn split_object(data: &[u8], roots: &BTreeSet<String>) -> Result<(Vec<Member>, Stats), String> {
    let o = Obj::parse(data)?;
    let p = plan(&o, roots)?;
    let b = Builder::new(&o, &p)?;
    let mut members = Vec::with_capacity(p.units.len());
    for u in 0..p.units.len() {
        members.push(b.member(u).map_err(|e| format!("member {u}: {e}"))?);
    }
    let stats = Stats { members: members.len(), proxies: b.proxies.len(), fdes: b.fdes.iter().map(Vec::len).sum(), kept: p.kept.map_or(0, |k| p.units[k].len()) };
    verify(&o, &members)?;
    Ok((members, stats))
}

/// The canonical form of one relocation: (offset, type, target, addend).
type Canon = (u64, u32, Target, i64);
/// A reference in canonical form: the place it reaches and the addend left to apply.
type Ref = (Target, i64);
/// One FDE in canonical form: its start's target, its bytes but the CIE pointer, its relocations, its CIE's bytes and
/// relocations (offsets from each record's start).
type FdeCanon = (Target, Vec<u8>, Vec<Canon>, Vec<u8>, Vec<Canon>);

fn fde_canon(d: &[u8], recs: &BTreeMap<usize, Rec>, f: Rec, relas: &[Rela], target: &dyn Fn(&Rela) -> Result<Ref, String>) -> Result<FdeCanon, String> {
    let c = recs.get(&f.cie.ok_or("not an FDE")?).copied().ok_or("an FDE without its CIE")?;
    let canon = |r: Rec| -> Result<(Vec<u8>, Vec<Canon>), String> {
        let mut bytes = d[r.off..r.off + r.len].to_vec();
        if r.cie.is_some() {
            bytes[4..8].fill(0);
        }
        let mut rs = Vec::new();
        for x in relas.iter().filter(|x| usize::try_from(x.off).is_ok_and(|o| o >= r.off && o < r.off + r.len)) {
            let (t, a) = target(x)?;
            rs.push((x.off - r.off as u64, x.ty, t, a));
        }
        rs.sort();
        Ok((bytes, rs))
    };
    let (fb, fr) = canon(f)?;
    let (cb, cr) = canon(c)?;
    let pc = fr.iter().find(|x| x.0 == 8).map(|x| x.2.clone()).ok_or("an FDE without a start relocation")?;
    Ok((pc, fb, fr, cb, cr))
}

/// Re-reads `members` and checks them against the object `o`: each member's sections hold the object's bytes (an
/// `SHF_LINK_ORDER` one linking to the object's section), the defined globals are the object's (plus the split's own names), every undefined strong name is defined by a member
/// or was undefined in the object, every relocation reaches the same place, and every FDE is there with its CIE.
fn verify(o: &Obj, members: &[Member]) -> Result<(), String> {
    let parsed: Vec<Obj> = members.iter().map(|m| Obj::parse(&m.body).map_err(|e| format!("{}: {e}", m.name))).collect::<Result<_, _>>()?;
    // Per member: its content section index -> the object's section index.
    let mut origin: Vec<HashMap<usize, usize>> = Vec::with_capacity(members.len());
    let mut defs: HashMap<String, (usize, usize, u64)> = HashMap::new();
    for (mi, (m, q)) in members.iter().zip(&parsed).enumerate() {
        let content: Vec<usize> = (1..q.sh.len()).filter(|&i| !matches!(role(&q.sh[i]), Ok(Role::Skip | Role::EhFrame | Role::Property))).collect();
        if content.len() != m.sections.len() {
            return Err(format!("{}: {} sections written, {} planned", m.name, content.len(), m.sections.len()));
        }
        let mut map = HashMap::new();
        for (&qi, &oi) in content.iter().zip(&m.sections) {
            let (a, b) = (&q.sh[qi], &o.sh[oi]);
            let same_group = a.ty == SHT_GROUP && b.ty == SHT_GROUP && a.size == b.size;
            if a.name != b.name || a.ty != b.ty || a.flags != b.flags || a.size != b.size || a.align != b.align || (!same_group && q.bytes(qi) != o.bytes(oi)) {
                return Err(format!("{}: section {} differs from the object's", m.name, b.name));
            }
            map.insert(qi, oi);
        }
        for (&qi, &oi) in content.iter().zip(&m.sections) {
            if o.sh[oi].flags & SHF_LINK_ORDER != 0 && map.get(&Obj::idx(q.sh[qi].link)) != Some(&Obj::idx(o.sh[oi].link)) {
                return Err(format!("{}: section {} links to another section than the object's", m.name, o.sh[oi].name));
            }
        }
        if !q.sh.iter().any(|s| s.name == ".note.GNU-stack") {
            return Err(format!("{}: no .note.GNU-stack", m.name));
        }
        for s in q.syms.iter().filter(|s| s.bind() != STB_LOCAL && s.shndx != SHN_UNDEF) {
            let place = if s.shndx == SHN_ABS { usize::MAX } else { *map.get(&Obj::idx(s.shndx)).ok_or_else(|| format!("{}: {} defined outside its sections", m.name, s.name))? };
            if defs.insert(s.name.clone(), (mi, place, s.value)).is_some() {
                return Err(format!("{} is defined by two members", s.name));
            }
        }
        origin.push(map);
    }
    let want: BTreeSet<&str> = o.syms.iter().filter(|s| s.bind() != STB_LOCAL && s.shndx != SHN_UNDEF).map(|s| s.name.as_str()).collect();
    let have: BTreeSet<&str> = defs.keys().map(String::as_str).filter(|n| !n.starts_with(PROXY_PREFIX) && *n != KEPT).collect();
    if want != have {
        let lost: Vec<&&str> = want.difference(&have).take(3).collect();
        let extra: Vec<&&str> = have.difference(&want).take(3).collect();
        return Err(format!("the members define other globals than the object: missing {lost:?}, extra {extra:?}"));
    }
    let undefined_in_object: BTreeSet<&str> = o.syms.iter().filter(|s| s.bind() != STB_LOCAL && s.shndx == SHN_UNDEF).map(|s| s.name.as_str()).collect();
    // References in the object's terms: (place, addend), a place in a mergeable section by its offset ([`merge_place`]).
    let o_target = |r: &Rela| -> Result<Ref, String> {
        let s = o.sym(r.sym);
        Ok(if r.sym == 0 || s.shndx == SHN_UNDEF {
            (Target::Name(s.name.clone()), r.addend)
        } else if merge_place(o, s) {
            (Target::At(Obj::idx(s.shndx), r.addend as u64), 0)
        } else if s.in_section() {
            (Target::At(Obj::idx(s.shndx), if s.ty() == STT_SECTION { 0 } else { s.value }), r.addend)
        } else {
            (Target::At(usize::MAX, s.value), r.addend)
        })
    };
    let mut want_relocs: Vec<(usize, Canon)> = Vec::new();
    for m in members {
        for &s in &m.sections {
            for r in o.relas.get(&s).into_iter().flatten() {
                let (t, a) = o_target(r)?;
                want_relocs.push((s, (r.off, r.ty, t, a)));
            }
        }
    }
    let mut want_fdes = Vec::new();
    if let Some(eh) = o.sh.iter().position(|s| s.name == ".eh_frame") {
        let recs: BTreeMap<usize, Rec> = eh_records(o.bytes(eh))?.into_iter().map(|r| (r.off, r)).collect();
        let relas = o.relas.get(&eh).map_or(&[][..], Vec::as_slice);
        for r in recs.values().filter(|r| r.cie.is_some()) {
            want_fdes.push(fde_canon(o.bytes(eh), &recs, *r, relas, &o_target)?);
        }
    }
    let mut have_relocs = Vec::new();
    let mut have_fdes = Vec::new();
    for (mi, (m, q)) in members.iter().zip(&parsed).enumerate() {
        // The same canonical (place, addend) in the member's terms; a proxy is a defined global at the place itself.
        let target = |r: &Rela| -> Result<Ref, String> {
            let s = q.sym(r.sym);
            if r.sym == 0 {
                return Ok((Target::Name(String::new()), r.addend));
            }
            if s.in_section() {
                let place = *origin[mi].get(&Obj::idx(s.shndx)).ok_or_else(|| format!("{}: a relocation names {} outside the member's content", m.name, s.name))?;
                if merge_place(q, s) {
                    return Ok((Target::At(place, r.addend as u64), 0));
                }
                return Ok((Target::At(place, if s.ty() == STT_SECTION { 0 } else { s.value }), r.addend));
            }
            if s.shndx == SHN_ABS {
                return Ok((Target::At(usize::MAX, s.value), r.addend));
            }
            Ok((
                match defs.get(&s.name) {
                    Some(&(_, place, value)) => Target::At(place, value),
                    None => Target::Name(s.name.clone()),
                },
                r.addend,
            ))
        };
        for s in q.syms.iter().filter(|s| s.shndx == SHN_UNDEF && s.bind() == STB_GLOBAL && !s.name.is_empty()) {
            if !defs.contains_key(&s.name) && !undefined_in_object.contains(s.name.as_str()) {
                return Err(format!("{}: {} is undefined and no member defines it", m.name, s.name));
            }
        }
        for (&qs, rs) in &q.relas {
            if q.sh[qs].name == ".eh_frame" {
                let recs: BTreeMap<usize, Rec> = eh_records(q.bytes(qs))?.into_iter().map(|r| (r.off, r)).collect();
                for r in recs.values().filter(|r| r.cie.is_some()) {
                    have_fdes.push(fde_canon(q.bytes(qs), &recs, *r, rs, &target)?);
                }
                continue;
            }
            let os = *origin[mi].get(&qs).ok_or_else(|| format!("{}: relocations of a section not in the plan", m.name))?;
            for r in rs {
                let (t, a) = target(r)?;
                have_relocs.push((os, (r.off, r.ty, t, a)));
            }
        }
    }
    want_relocs.sort();
    have_relocs.sort();
    if want_relocs != have_relocs {
        let first = want_relocs.iter().zip(&have_relocs).find(|(a, b)| a != b).map(|(a, _)| a.clone()).or_else(|| want_relocs.get(have_relocs.len()).cloned());
        return Err(format!("the members' relocations differ from the object's ({} against {}; first: {first:?})", have_relocs.len(), want_relocs.len()));
    }
    want_fdes.sort();
    have_fdes.sort();
    if want_fdes != have_fdes {
        return Err(format!("the members' .eh_frame FDEs differ from the object's ({} against {})", have_fdes.len(), want_fdes.len()));
    }
    Ok(())
}

fn ar_header(name: &str, size: usize) -> Result<Vec<u8>, String> {
    let field = format!("{name}/");
    if field.len() > 16 {
        return Err(format!("{name}: a member name too long for the header"));
    }
    let h = format!("{field:<16}{:<12}{:<6}{:<6}{:<8}{size:<10}`\n", 0, 0, 0, 644);
    Ok(h.into_bytes())
}

/// Splits the product crate's object in the archive at `path` (the one `c-*.rcgu.o` member) in place; the members
/// named in `anchors` give the start-up roots. The symbol index is rebuilt (`ar s`).
pub fn split_archive(path: &Path, anchors: &[&str]) -> Result<Stats, String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let members = crate::cetnote::members(&data).map_err(|e| format!("{}: {e}", path.display()))?;
    let own: Vec<usize> = (0..members.len()).filter(|&i| members[i].name.starts_with("c-") && members[i].name.ends_with(".rcgu.o")).collect();
    let [own] = own[..] else { return Err(format!("{}: {} product objects (c-*.rcgu.o), one expected", path.display(), own.len())) };
    let mut roots = BTreeSet::new();
    for m in members.iter().filter(|m| anchors.contains(&m.name.as_str())) {
        let a = Obj::parse(&m.body).map_err(|e| format!("{}: {e}", m.name))?;
        roots.extend(a.syms.iter().filter(|s| s.shndx == SHN_UNDEF && s.bind() == STB_GLOBAL && !s.name.is_empty()).map(|s| s.name.clone()));
    }
    let (split, stats) = split_object(&members[own].body, &roots).map_err(|e| format!("{}({}): {e}", path.display(), members[own].name))?;
    let mut out = b"!<arch>\n".to_vec();
    let put = |header: &[u8], body: &[u8], out: &mut Vec<u8>| {
        out.extend_from_slice(header);
        out.extend_from_slice(body);
        if body.len() % 2 == 1 {
            out.push(b'\n');
        }
    };
    for (i, m) in members.iter().enumerate() {
        if m.header.starts_with(b"/ ") || m.header.starts_with(b"/SYM64/ ") {
            continue;
        }
        if i == own {
            for s in &split {
                put(&ar_header(&s.name, s.body.len())?, &s.body, &mut out);
            }
            continue;
        }
        let mut h = m.header.clone();
        h[48..58].copy_from_slice(format!("{:<10}", m.body.len()).as_bytes());
        put(&h, &m.body, &mut out);
    }
    fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))?;
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let st = crate::so::command(&ar).arg("s").arg(path).status().map_err(|e| format!("{ar}: {e}"))?;
    if !st.success() {
        return Err(format!("{ar} s {}: {st}", path.display()));
    }
    Ok(stats)
}

#[cfg(test)]
mod tests;
