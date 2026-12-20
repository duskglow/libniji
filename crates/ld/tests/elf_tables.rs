//! The ELF reader, part 2 (`niji_ld::elf`, IP-24 part 2, DL-ELF-READ-2) over a synthetic image and its
//! malformed variants: the hash tables, the symbol version tables and the RELA/RELR iterators. Every rule
//! of decision D-27.8 returns its typed error, never a panic or an out-of-range read. The image is built
//! here byte by byte, so these tests are pure logic and run on any host.
//!
//! Trace: no spec clause; spec/security/threat-model.md rule 4 ("parsing never trusts lengths, offsets or
//! counts"), which has no clause ID. The relocation-kind test takes an `Arch` parameter (design §0a item 7).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

use niji_ld::arch::{Arch, RelocKind, X86_64};
use niji_ld::elf::{dt, pt, Dynamic, Elf, ElfError, GnuEntry, Table, VersionIndex};

// Layout (file offset == vaddr; one PT_LOAD covers the whole file).
const DYN_AT: usize = 176;
const DYNS: [(u64, u64); 19] = [
    (dt::STRTAB, STR_AT as u64),
    (dt::STRSZ, STR.len() as u64),
    (dt::HASH, SYSV_AT as u64),
    (dt::GNU_HASH, GNU_AT as u64),
    (dt::VERSYM, VERSYM_AT as u64),
    (dt::VERDEF, VERDEF_AT as u64),
    (dt::VERDEFNUM, 3),
    (dt::VERNEED, VERNEED_AT as u64),
    (dt::VERNEEDNUM, 1),
    (dt::RELA, RELA_AT as u64),
    (dt::RELASZ, 72),
    (dt::RELAENT, 24),
    (dt::JMPREL, JMPREL_AT as u64),
    (dt::PLTRELSZ, 24),
    (dt::PLTREL, dt::RELA),
    (dt::RELR, RELR_AT as u64),
    (dt::RELRSZ, 24),
    (dt::RELRENT, 8),
    (dt::NULL, 0),
];
const STR_AT: usize = 480;
const STR: &[u8] = b"\0lib.so\0V1\0V2\0libc.so.6\0G1\0"; // lib.so 1, V1 8, V2 11, libc.so.6 14, G1 24
const SYSV_AT: usize = 512; // nbucket 2, nchain 4: bucket 0 -> 3 -> 1, bucket 1 -> 2
const GNU_AT: usize = 544; // nbuckets 1, symoffset 2, one Bloom word, shift 6; chain words at 572
const GNU_CHAIN_AT: usize = 572;
const VERSYM_AT: usize = 584; // [0, 4, 2, 0x8003]
const VERDEF_AT: usize = 592; // lib.so (1, base), V1 (2), V2 (3, parent V1); entries at +0, +28, +56
const VERNEED_AT: usize = 688; // libc.so.6: G1 (4)
const RELA_AT: usize = 720;
const JMPREL_AT: usize = 792;
const RELR_AT: usize = 816; // 0x2000, bitmap 0b1011, bitmap 0b11
const TOTAL: usize = 840;

/// A test architecture whose table differs from x86_64's: only type 1 is known, as `Relative`.
struct OtherTable;
impl Arch for OtherTable {
    const NAME: &'static str = "test-other-table";
    const TLS_VARIANT: niji_ld::arch::TlsVariant = niji_ld::arch::TlsVariant::I;
    const TCB_SIZE: u64 = 16;
    const TCB_ALIGN: u64 = 16;
    const SELF_SLOT: Option<u64> = None;
    const DTV_SLOT: u64 = 0;
    const STACK_GUARD_SLOT: Option<u64> = None;
    const POINTER_GUARD_SLOT: Option<u64> = None;
    const DTP_BIAS: u64 = 0;
    const TP_BIAS: i64 = 0;
    const E_MACHINE: u16 = 62;
    const EI_CLASS: u8 = 2;
    const EI_DATA: u8 = 1;
    const INTERP: &'static str = "ld-test-other-table.so";
    const BASE_PAGE: u64 = 0x1_0000;
    const USER_END: u64 = 1 << 48;
    const LIB: &'static str = "lib";
    const SYSTEM_DIRS: &'static [&'static str] = &[];
    const CACHE_FLAGS: u32 = 0;
    fn hwcaps(_: &niji_rt::cpu::Features) -> &'static [&'static [u8]] {
        &[]
    }
    fn platform(_: &niji_rt::cpu::Features, _: fn() -> bool) -> &'static str {
        "other"
    }
    fn features(_: &niji_kernel::auxv::Auxv<'_>, _: &impl niji_kernel::machine::Machine) -> niji_rt::cpu::Features {
        niji_rt::cpu::Features::default()
    }
    fn classify(r_type: u32) -> RelocKind {
        if r_type == 1 { RelocKind::Relative } else { RelocKind::Unsupported(r_type) }
    }
}

struct Img(Vec<u8>);

impl Img {
    fn p16(&mut self, at: usize, v: u16) {
        self.0[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn p32(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn p64(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn words32(&mut self, at: usize, w: &[u32]) {
        for (i, v) in w.iter().enumerate() {
            self.p32(at + 4 * i, *v);
        }
    }
    /// Sets the value of dynamic entry `tag`.
    fn set(&mut self, tag: u64, val: u64) {
        let i = DYNS.iter().position(|d| d.0 == tag).unwrap();
        self.p64(DYN_AT + 16 * i + 8, val);
    }
    /// Turns dynamic entry `tag` into one the reader ignores (`DT_LOOS`).
    fn drop_tag(&mut self, tag: u64) {
        let i = DYNS.iter().position(|d| d.0 == tag).unwrap();
        self.p64(DYN_AT + 16 * i, 0x6000_000d);
    }
    /// Turns dynamic entry `victim` into a second `tag` entry with value `val`.
    fn retag(&mut self, victim: u64, tag: u64, val: u64) {
        let i = DYNS.iter().position(|d| d.0 == victim).unwrap();
        self.p64(DYN_AT + 16 * i, tag);
        self.p64(DYN_AT + 16 * i + 8, val);
    }
}

fn image() -> Img {
    let mut m = Img(vec![0; TOTAL]);
    m.0[..4].copy_from_slice(b"\x7fELF");
    m.0[4..7].copy_from_slice(&[2, 1, 1]);
    m.p16(16, 3);
    m.p16(18, X86_64::E_MACHINE);
    m.p32(20, 1);
    m.p64(32, 64);
    m.p16(52, 64);
    m.p16(54, 56);
    m.p16(56, 2);
    for (i, (t, off, len, align)) in [(pt::LOAD, 0, TOTAL, 0x1000u64), (pt::DYNAMIC, DYN_AT, DYNS.len() * 16, 8)].into_iter().enumerate() {
        let at = 64 + 56 * i;
        m.p32(at, t);
        m.p32(at + 4, 6);
        for (f, v) in [(8, off), (16, off), (24, off), (32, len), (40, len)] {
            m.p64(at + f, v as u64);
        }
        m.p64(at + 48, align);
    }
    for (i, (t, v)) in DYNS.into_iter().enumerate() {
        m.p64(DYN_AT + 16 * i, t);
        m.p64(DYN_AT + 16 * i + 8, v);
    }
    m.0[STR_AT..STR_AT + STR.len()].copy_from_slice(STR);
    m.words32(SYSV_AT, &[2, 4, 3, 2, 0, 0, 0, 1]);
    m.words32(GNU_AT, &[1, 2, 1, 6]);
    m.p64(GNU_AT + 16, u64::MAX);
    m.words32(GNU_AT + 24, &[2, 0x10, 0x21]);
    for (i, v) in [0u16, 4, 2, 0x8003].into_iter().enumerate() {
        m.p16(VERSYM_AT + 2 * i, v);
    }
    // Verdef: version, flags, ndx, cnt (u16), hash, aux, next (u32); Verdaux: name, next.
    for (k, (flags, ndx, cnt, next)) in [(1u16, 1u16, 1u16, 28u32), (0, 2, 1, 28), (0, 3, 2, 0)].into_iter().enumerate() {
        let at = VERDEF_AT + 28 * k;
        for (o, v) in [(0, 1), (2, flags), (4, ndx), (6, cnt)] {
            m.p16(at + o, v);
        }
        m.words32(at + 8, &[0x1234, 20, next]);
    }
    m.words32(VERDEF_AT + 20, &[1, 0]);
    m.words32(VERDEF_AT + 48, &[8, 0]);
    m.words32(VERDEF_AT + 76, &[11, 8, 8, 0]);
    // Verneed: version, cnt (u16), file, aux, next; Vernaux: hash, flags, other (u16), name, next.
    m.p16(VERNEED_AT, 1);
    m.p16(VERNEED_AT + 2, 1);
    m.words32(VERNEED_AT + 4, &[14, 16, 0, 0x5678]);
    m.p16(VERNEED_AT + 20, 2);
    m.p16(VERNEED_AT + 22, 4);
    m.words32(VERNEED_AT + 24, &[24, 0]);
    for (i, (off, info, add)) in [(0x1000u64, 8u64, 0x10i64), (0x1008, (2 << 32) | 1, 0), (0x1010, 0xdead, -5), (0x1018, (1 << 32) | 7, 0)].into_iter().enumerate() {
        m.p64(RELA_AT + 24 * i, off);
        m.p64(RELA_AT + 24 * i + 8, info);
        m.p64(RELA_AT + 24 * i + 16, add as u64);
    }
    for (i, v) in [0x2000u64, 0b1011, 0b11].into_iter().enumerate() {
        m.p64(RELR_AT + 8 * i, v);
    }
    m
}

/// One required version: flags, index, name.
type Need = (u16, u16, Vec<u8>);

/// Everything a full walk read.
#[derive(Debug, PartialEq)]
struct Summary {
    sysv: (u32, Vec<u32>, Vec<u32>),
    gnu: (u32, Vec<GnuEntry>),
    versym: Vec<VersionIndex>,
    verdef: Vec<(usize, u16, u16, Vec<Vec<u8>>)>,
    verneed: Vec<(Vec<u8>, Vec<Need>)>,
    rela: Vec<(u64, u32, RelocKind, i64)>,
    jmprel: Vec<(u64, u32, RelocKind, i64)>,
    relr: Vec<u64>,
}

fn relas(it: Option<impl Iterator<Item = niji_ld::elf::Rela>>) -> Vec<(u64, u32, RelocKind, i64)> {
    it.into_iter().flatten().map(|r| (r.offset, r.sym, r.kind, r.addend)).collect()
}

fn walk_dyn<A: Arch>(d: &Dynamic<'_>) -> Result<Summary, ElfError> {
    let need = ElfError::MissingDynamic;
    let h = d.sysv_hash()?.ok_or(need(dt::HASH))?;
    let sysv = (h.nchain(), h.chain(0).collect::<Result<_, _>>()?, h.chain(1).collect::<Result<_, _>>()?);
    let g = d.gnu_hash()?.ok_or(need(dt::GNU_HASH))?;
    let gnu = (g.symbol_count()?, g.chain(0).collect::<Result<_, _>>()?);
    let vs = d.versym()?.ok_or(need(dt::VERSYM))?;
    let versym = (0..vs.count().unwrap_or(0)).map(|i| vs.get(i)).collect::<Result<_, _>>()?;
    let mut verdef = Vec::new();
    for v in d.verdef()?.ok_or(need(dt::VERDEF))? {
        let v = v?;
        let names = v.names().map(|a| a.map(|a| a.name.to_vec())).collect::<Result<_, _>>()?;
        verdef.push((v.offset, v.flags, v.ndx, names));
    }
    let mut verneed = Vec::new();
    for n in d.verneed()?.ok_or(need(dt::VERNEED))? {
        let n = n?;
        let aux = n.auxes().map(|a| a.map(|a| (a.flags, a.other, a.name.to_vec()))).collect::<Result<_, _>>()?;
        verneed.push((n.file.to_vec(), aux));
    }
    let rela = relas(d.rela::<A>()?);
    let jmprel = relas(d.jmprel::<A>()?);
    let relr = d.relr()?.into_iter().flatten().collect::<Result<_, _>>()?;
    Ok(Summary { sysv, gnu, versym, verdef, verneed, rela, jmprel, relr })
}

fn walk(b: &[u8]) -> Result<Summary, ElfError> {
    let elf = Elf::parse::<X86_64>(b)?;
    walk_dyn::<X86_64>(&elf.dynamic()?.ok_or(ElfError::MissingDynamic(dt::NULL))?)
}

fn err(m: &Img) -> ElfError {
    walk(&m.0).expect_err("malformed image accepted")
}

fn with(f: impl FnOnce(&mut Img)) -> ElfError {
    let mut m = image();
    f(&mut m);
    err(&m)
}

#[test]
fn tables_read_back() {
    // no spec clause: the reader decodes every part-2 table of a well-formed image (D-27.8).
    let s = walk(&image().0).unwrap();
    assert_eq!(s.sysv, (4, vec![3, 1], vec![2]));
    assert_eq!(s.gnu, (4, vec![GnuEntry { sym: 2, hash: 0x10 }, GnuEntry { sym: 3, hash: 0x21 }]));
    let vi = |index, hidden| VersionIndex { index, hidden };
    assert_eq!(s.versym, vec![vi(0, false), vi(4, false), vi(2, false), vi(3, true)]);
    assert_eq!(
        s.verdef,
        vec![(0, 1, 1, vec![b"lib.so".to_vec()]), (28, 0, 2, vec![b"V1".to_vec()]), (56, 0, 3, vec![b"V2".to_vec(), b"V1".to_vec()])]
    );
    assert_eq!(s.verneed, vec![(b"libc.so.6".to_vec(), vec![(2, 4, b"G1".to_vec())])]);
    assert_eq!(s.rela, vec![(0x1000, 0, RelocKind::Relative, 0x10), (0x1008, 2, RelocKind::Abs64, 0), (0x1010, 0, RelocKind::Unsupported(0xdead), -5)]);
    assert_eq!(s.jmprel, vec![(0x1018, 1, RelocKind::JumpSlot, 0)]);
    assert_eq!(s.relr, vec![0x2000, 0x2008, 0x2018, 0x2200]);
}

#[test]
fn rela_kinds_come_from_the_arch() {
    // no spec clause: design §0a seam; the iterator classifies through the Arch it is given, and a type
    // that Arch does not know is Unsupported(n), never skipped.
    let m = image();
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let d = elf.dynamic().unwrap().unwrap();
    let kinds: Vec<RelocKind> = d.rela::<OtherTable>().unwrap().unwrap().map(|r| r.kind).collect();
    assert_eq!(kinds, vec![RelocKind::Unsupported(8), RelocKind::Relative, RelocKind::Unsupported(0xdead)]);
    assert_eq!(d.rela::<X86_64>().unwrap().unwrap().entry_count(), 3);
}

#[test]
fn truncated_at_every_length() {
    // no spec clause: threat-model rule 4; every prefix of the file is refused without a panic.
    let m = image();
    for len in 0..TOTAL {
        assert!(walk(&m.0[..len]).is_err(), "prefix of {len} bytes accepted");
    }
}

#[test]
fn any_byte_changed_never_panics() {
    // no spec clause: threat-model rule 4; each table byte set to 0xff or 0x80 gives a result, never a panic.
    let m = image();
    for at in DYN_AT..TOTAL {
        for v in [0xff, 0x80, 0x01] {
            let mut b = m.0.clone();
            b[at] = v;
            let _ = walk(&b);
        }
    }
}

#[test]
fn sysv_hash_truncated() {
    // no spec clause: D-27.8, the buckets and chains must be mapped.
    assert_eq!(with(|m| m.p32(SYSV_AT + 4, 0x10_0000)), ElfError::AddressNotMapped(SYSV_AT as u64));
    assert_eq!(with(|m| m.set(dt::HASH, TOTAL as u64 - 4)), ElfError::AddressNotMapped(TOTAL as u64 - 4));
}

#[test]
fn sysv_chain_out_of_range() {
    // no spec clause: D-27.8, a bucket or chain entry at or past nchain.
    assert_eq!(with(|m| m.p32(SYSV_AT + 28, 9)), ElfError::HashIndex(Table::SysvHash, 9));
    assert_eq!(with(|m| m.p32(SYSV_AT + 8, 4)), ElfError::HashIndex(Table::SysvHash, 4));
}

#[test]
fn sysv_chain_loop() {
    // no spec clause: D-27.8, a chain that visits more than nchain entries.
    assert_eq!(with(|m| m.p32(SYSV_AT + 28, 3)), ElfError::HashChainLoop(3));
}

#[test]
fn gnu_hash_bad_header() {
    // no spec clause: D-27.8, at least one Bloom word and a shift below 64.
    assert_eq!(with(|m| m.p32(GNU_AT + 8, 0)), ElfError::BadHashHeader(Table::GnuHash));
    assert_eq!(with(|m| m.p32(GNU_AT + 12, 64)), ElfError::BadHashHeader(Table::GnuHash));
    assert_eq!(with(|m| m.p32(GNU_AT, 0x4000_0000)), ElfError::AddressNotMapped(GNU_AT as u64));
}

#[test]
fn gnu_chain_out_of_range() {
    // no spec clause: D-27.8, a bucket below symoffset, a chain past the mapped bytes.
    assert_eq!(with(|m| m.p32(GNU_AT + 24, 1)), ElfError::HashIndex(Table::GnuHash, 1));
    assert_eq!(with(|m| m.p32(GNU_AT + 24, 0x7fff_0000)), ElfError::HashIndex(Table::GnuHash, 0x7fff_0000));
    // No end bit: the chain runs on through the following tables to the segment end.
    let words = (TOTAL - GNU_CHAIN_AT) / 4;
    let mut m = image();
    for i in 0..words {
        m.p32(GNU_CHAIN_AT + 4 * i, 0x10);
    }
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let g = elf.dynamic().unwrap().unwrap().gnu_hash().unwrap().unwrap();
    assert_eq!(g.symbol_count(), Err(ElfError::HashIndex(Table::GnuHash, 2 + words as u32)));
    // Two buckets: one below symoffset is refused even when another bucket holds the highest chain.
    let low = with(|m| {
        m.words32(GNU_AT, &[2, 2, 1, 6]);
        m.words32(GNU_AT + 24, &[2, 1, 0x10, 0x21]);
    });
    assert_eq!(low, ElfError::HashIndex(Table::GnuHash, 1));
}

#[test]
fn gnu_symbol_count_in_any_bucket_order() {
    // no spec clause: D-27.8, the count is one past the end of the highest bucket's chain whatever the
    // buckets' order (LD-START-TABLE-WALKS starts from the last non-empty bucket and must fall back
    // when it is not the highest); a bucket below symoffset anywhere is refused.
    // Four buckets, symoffset 2, symbols 2..=7 in three chains ending at 3, 5 and 7.
    let chain = [0x10, 0x11, 0x20, 0x21, 0x30, 0x31];
    let hash = |m: &mut Img, buckets: [u32; 4]| {
        m.set(dt::GNU_HASH, RELA_AT as u64);
        m.words32(RELA_AT, &[4, 2, 1, 6]);
        m.p64(RELA_AT + 16, u64::MAX);
        m.words32(RELA_AT + 24, &buckets);
        m.words32(RELA_AT + 40, &chain);
    };
    let cases: [([u32; 4], Result<u32, ElfError>); 12] = [
        ([2, 0, 4, 6], Ok(8)),
        ([6, 0, 2, 4], Ok(8)), // the highest first: its start is the last bucket's chain end
        ([2, 6, 4, 0], Ok(8)),
        ([7, 0, 2, 4], Ok(8)), // a bucket inside the highest chain, past the last bucket's
        ([2, 3, 4, 5], Ok(6)), // every bucket inside the last bucket's chain
        ([3, 0, 0, 2], Ok(4)),
        ([0, 6, 0, 0], Ok(8)),
        ([0, 0, 0, 2], Ok(4)),
        ([0, 0, 0, 0], Ok(2)), // all empty: symoffset
        ([1, 0, 2, 4], Err(ElfError::HashIndex(Table::GnuHash, 1))),
        ([6, 0, 0, 1], Err(ElfError::HashIndex(Table::GnuHash, 1))),
        ([0, 1, 0, 6], Err(ElfError::HashIndex(Table::GnuHash, 1))),
    ];
    for (buckets, want) in cases {
        let mut m = image();
        hash(&mut m, buckets);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let g = elf.dynamic().unwrap().unwrap().gnu_hash().unwrap().unwrap();
        assert_eq!(g.symbol_count(), want, "buckets {buckets:?}");
    }
}

#[test]
fn addresses_resolve_through_the_segment_holding_them() {
    // no spec clause: D-27.8, a table is read from the PT_LOAD whose file-backed range holds its
    // address, not from an earlier PT_LOAD that starts below it.
    let mut m = image();
    let ph1 = 64 + 56;
    m.p32(ph1, pt::LOAD);
    for (f, v) in [(8, 0u64), (16, 0x10000), (24, 0x10000), (32, TOTAL as u64), (40, TOTAL as u64), (48, 0x1000)] {
        m.p64(ph1 + f, v);
    }
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let at = 0x10000 + VERSYM_AT as u64;
    assert_eq!(elf.bytes_from(at), Ok(&m.0[VERSYM_AT..]));
    assert_eq!(elf.bytes_at(at, 8), Ok(&m.0[VERSYM_AT..VERSYM_AT + 8]));
    assert_eq!(elf.bytes_from(0x10000 + TOTAL as u64), Ok(&[][..]));
    assert_eq!(elf.bytes_from(0x10001 + TOTAL as u64), Err(ElfError::AddressNotMapped(0x10001 + TOTAL as u64)));
}

#[test]
fn versym_index_out_of_range() {
    // no spec clause: D-27.8, a versym index no definition or requirement gives.
    assert_eq!(with(|m| m.p16(VERSYM_AT + 2, 5)), ElfError::VersionIndex(1, 5));
    assert_eq!(with(|m| m.p16(VERSYM_AT + 2, 0x8005)), ElfError::VersionIndex(1, 0x8005));
    let m = image();
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let vs = elf.dynamic().unwrap().unwrap().versym().unwrap().unwrap();
    assert_eq!((vs.max_index(), vs.get(4).is_ok(), vs.get(128)), (4, true, Err(ElfError::SymbolIndex(128))));
}

#[test]
fn versym_bounded_by_the_mapping() {
    // no spec clause: D-27.8, versym entries are read within the mapped bytes; the count is a hint.
    let mut m = image();
    m.drop_tag(dt::HASH);
    m.drop_tag(dt::GNU_HASH);
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let vs = elf.dynamic().unwrap().unwrap().versym().unwrap().unwrap();
    assert_eq!((vs.count(), vs.get(3)), (None, Ok(VersionIndex { index: 3, hidden: true })));
    assert_eq!(with(|m| m.set(dt::VERSYM, TOTAL as u64 - 6)), ElfError::SymbolIndex(3));
    assert_eq!(with(|m| m.set(dt::VERSYM, TOTAL as u64 + 2)), ElfError::AddressNotMapped(TOTAL as u64 + 2));
}

/// One malformed image: the change made to the fixture, and the error both walks give.
type Case = (fn(&mut Img), ElfError);

/// The error [`Dynamic::versym`] alone gives for the image `f` makes.
fn versym_err(f: fn(&mut Img)) -> ElfError {
    let mut m = image();
    f(&mut m);
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    elf.dynamic().unwrap().unwrap().versym().unwrap_err()
}

#[test]
fn verdef_malformed() {
    // no spec clause: D-27.8, revision, count, truncation of definitions and their names.
    let cases: [Case; 8] = [
        (|m| m.p16(VERDEF_AT + 28, 2), ElfError::BadVersionRevision(Table::Verdef, 2)),
        (|m| m.set(dt::VERDEFNUM, 4), ElfError::VersionCount(Table::Verdef, 56)),
        (|m| m.p16(VERDEF_AT + 56 + 6, 3), ElfError::VersionCount(Table::Verdef, 56)),
        (|m| m.p32(VERDEF_AT + 28 + 16, 1000), ElfError::VersionTruncated(Table::Verdef, 1028)),
        (|m| m.p32(VERDEF_AT + 12, 1000), ElfError::VersionTruncated(Table::Verdef, 1000)),
        (|m| m.p32(VERDEF_AT + 80, u32::MAX), ElfError::VersionTruncated(Table::Verdef, 76 + u32::MAX as usize)),
        (|m| m.p32(VERDEF_AT + 20, 99), ElfError::StringOutOfRange(99)),
        (|m| m.set(dt::VERDEF, TOTAL as u64 + 8), ElfError::AddressNotMapped(TOTAL as u64 + 8)),
    ];
    for (f, want) in cases {
        assert_eq!(with(f), want);
        // `versym` alone makes the same checks (LD-OBJECT-ONCE: its own walk, not the iterators).
        assert_eq!(versym_err(f), want);
    }
}

#[test]
fn verneed_malformed() {
    // no spec clause: D-27.8, revision, count, truncation of requirements and their versions.
    let cases: [Case; 7] = [
        (|m| m.p16(VERNEED_AT, 0), ElfError::BadVersionRevision(Table::Verneed, 0)),
        (|m| m.set(dt::VERNEEDNUM, 2), ElfError::VersionCount(Table::Verneed, 0)),
        (|m| m.p16(VERNEED_AT + 2, 2), ElfError::VersionCount(Table::Verneed, 0)),
        (|m| m.p32(VERNEED_AT + 8, 200), ElfError::VersionTruncated(Table::Verneed, 200)),
        (|m| m.p32(VERNEED_AT + 4, 99), ElfError::StringOutOfRange(99)),
        (|m| m.p32(VERNEED_AT + 24, 99), ElfError::StringOutOfRange(99)),
        (|m| m.set(dt::VERNEED, TOTAL as u64 - 8), ElfError::VersionTruncated(Table::Verneed, 0)),
    ];
    for (f, want) in cases {
        assert_eq!(with(f), want);
        // `versym` alone makes the same checks (LD-OBJECT-ONCE: its own walk, not the iterators).
        assert_eq!(versym_err(f), want);
    }
}

#[test]
fn verdef_verneed_dos_rejected_fast() {
    // no spec clause: threat-model rule 4; overlapping links, excessive aux counts, shared aux
    // chains exceeding table bytes, and missing next == 0 guards in Versions fail in O(bytes) time.
    let span = spectest::elapsed::Span::start();

    // 1. Overlapping vd_next = 1, vd_aux = 0, vd_cnt = 65535, vda_next = 1 on a 128 KiB image.
    {
        let mut m = image();
        let big = 128 * 1024;
        m.0.resize(big, 0);
        // Extend PT_LOAD filesz and memsz to cover the resized image.
        m.p64(64 + 32, big as u64);
        m.p64(64 + 40, big as u64);
        let at = 4096;
        m.set(dt::VERDEF, at as u64);
        m.set(dt::VERDEFNUM, 65536);
        m.p16(at, 1);
        m.p16(at + 4, 2);
        m.p16(at + 6, u16::MAX);
        m.p32(at + 12, 0);
        m.p32(at + 16, 1);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verdef, 0));
        assert_eq!(d.verdef().unwrap().unwrap().next().unwrap().unwrap_err(), ElfError::VersionCount(Table::Verdef, 0));
        let defs = d.verdef().unwrap().unwrap();
        assert!(!defs.has_hashed(0x1234, b"V1"));
        let _ = defs.hashes();
    }

    // 2. Overlapping vd_next = 1 with vd_cnt = 1 (catches step < VERDEF_SIZE even within budget).
    {
        let mut m = image();
        m.set(dt::VERDEFNUM, 2);
        m.p32(VERDEF_AT + 16, 1);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verdef, 0));
        assert_eq!(d.verdef().unwrap().unwrap().next().unwrap().unwrap_err(), ElfError::VersionCount(Table::Verdef, 0));
    }

    // 3. Overlapping vda_next = 1 (catches step < VERDAUX_SIZE).
    {
        let mut m = image();
        m.p32(VERDEF_AT + 76 + 4, 1);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verdef, 56));
        let defs: Vec<_> = d.verdef().unwrap().unwrap().collect::<Result<_, _>>().unwrap();
        let err = defs[2].names().collect::<Result<Vec<_>, _>>().unwrap_err();
        assert_eq!(err, ElfError::VersionCount(Table::Verdef, 56));
    }

    // 4. Shared forward aux chain: non-overlapping vd_next = 20 and vda_next = 8 exceeding table size.
    {
        let mut m = image();
        let sz = 4096usize;
        m.0.resize(sz, 0);
        m.p64(64 + 32, sz as u64);
        m.p64(64 + 40, sz as u64);
        let base = 1024usize;
        let ndef = 50usize;
        let aux_base = base + ndef * 20;
        let naux = 100usize;
        m.set(dt::VERDEF, base as u64);
        m.set(dt::VERDEFNUM, ndef as u64);
        for i in 0..ndef {
            let at = base + i * 20;
            m.p16(at, 1);
            m.p16(at + 4, 2);
            m.p16(at + 6, naux as u16);
            m.p32(at + 8, if i + 1 == ndef { 0x1234 } else { 0 });
            m.p32(at + 12, (aux_base - at) as u32);
            m.p32(at + 16, if i + 1 < ndef { 20 } else { 0 });
        }
        for j in 0..naux {
            let at = aux_base + j * 8;
            m.p32(at, 8);
            m.p32(at + 4, if j + 1 < naux { 8 } else { 0 });
        }
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert!(matches!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verdef, _)));
        let err = d.verdef().unwrap().unwrap().collect::<Result<Vec<_>, _>>().unwrap_err();
        assert!(matches!(err, ElfError::VersionCount(Table::Verdef, _)));
        let defs = d.verdef().unwrap().unwrap();
        assert!(!defs.has_hashed(0x1234, b"V1"));
        assert!(!defs.has_hashed_in(&defs.hashes(), 0x1234, b"V1"));
    }
    // Single matching verdef whose vd_cnt exceeds the remaining table bytes with valid forward steps.
    {
        let mut m = image();
        m.p16(VERDEF_AT + 6, 200);
        m.p32(VERDEF_AT + 24, 8);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.verdef().unwrap().unwrap().next().unwrap().unwrap_err(), ElfError::VersionCount(Table::Verdef, 0));
        let defs = d.verdef().unwrap().unwrap();
        assert!(!defs.has_hashed(0x1234, b"lib.so"));
        assert!(!defs.has_hashed_in(&defs.hashes(), 0x1234, b"lib.so"));
    }

    // 5. Adversarial DT_VERNEED: overlapping vn_next = 1, vn_cnt = 65535, vna_next = 1, and shared auxes.
    {
        let mut m = image();
        m.set(dt::VERNEEDNUM, 65536);
        m.p16(VERNEED_AT + 2, u16::MAX);
        m.p32(VERNEED_AT + 8, 0);
        m.p32(VERNEED_AT + 12, 1);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verneed, 0));
        assert_eq!(d.verneed().unwrap().unwrap().next().unwrap().unwrap_err(), ElfError::VersionCount(Table::Verneed, 0));
    }
    {
        let mut m = image();
        m.set(dt::VERNEEDNUM, 2);
        m.p32(VERNEED_AT + 12, 1);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verneed, 0));
        assert_eq!(d.verneed().unwrap().unwrap().next().unwrap().unwrap_err(), ElfError::VersionCount(Table::Verneed, 0));
    }
    {
        let mut m = image();
        m.p16(VERNEED_AT + 2, 2);
        m.p32(VERNEED_AT + 28, 1);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        assert_eq!(d.versym().unwrap_err(), ElfError::VersionCount(Table::Verneed, 0));
        let needs: Vec<_> = d.verneed().unwrap().unwrap().collect::<Result<_, _>>().unwrap();
        let err = needs[0].auxes().collect::<Result<Vec<_>, _>>().unwrap_err();
        assert_eq!(err, ElfError::VersionCount(Table::Verneed, 0));
    }

    // 6. Versions::def_name and Versions::need_name guard next == 0 and overlapping links.
    {
        let mut m = image();
        m.set(dt::VERDEFNUM, 10);
        m.p32(VERDEF_AT + 16, 0);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        let v = d.versions().unwrap().unwrap();
        assert_eq!(v.def_name(&d, 99), Err(ElfError::VersionCount(Table::Verdef, 0)));
    }
    {
        let mut m = image();
        m.set(dt::VERDEFNUM, 1_000_000);
        m.p32(VERDEF_AT + 16, 0);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        let v = d.versions().unwrap().unwrap();
        assert_eq!(v.def_name(&d, 99), Err(ElfError::VersionCount(Table::Verdef, 0)));
    }
    {
        let mut m = image();
        m.set(dt::VERNEEDNUM, 10);
        m.p32(VERNEED_AT + 12, 0);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        let v = d.versions().unwrap().unwrap();
        assert_eq!(v.need_name(&d, 99), Err(ElfError::VersionCount(Table::Verneed, 0)));
    }
    {
        let mut m = image();
        m.p16(VERNEED_AT + 2, 2);
        m.p32(VERNEED_AT + 28, 0);
        let elf = Elf::parse::<X86_64>(&m.0).unwrap();
        let d = elf.dynamic().unwrap().unwrap();
        let v = d.versions().unwrap().unwrap();
        assert_eq!(v.need_name(&d, 99), Err(ElfError::VersionCount(Table::Verneed, 0)));
    }

    span.end().assert_within("adversarial DT_VERDEF/DT_VERNEED DoS guard", std::time::Duration::from_secs(2));
}

#[test]
fn version_tags_both_or_neither() {
    // no spec clause: D-27.8, an address tag without its count and the reverse.
    assert_eq!(with(|m| m.drop_tag(dt::VERDEFNUM)), ElfError::MissingDynamic(dt::VERDEFNUM));
    assert_eq!(with(|m| m.drop_tag(dt::VERNEED)), ElfError::MissingDynamic(dt::VERNEED));
}

/// no spec clause (D-27.18): in image mode a segment the relocator may store into is copied when a
/// table the reader reads by address starts in it, and not seen otherwise, wherever that table lies
/// (LD-OBJECT-ONCE: the table addresses are read once per object, not once per segment).
#[test]
fn image_span_kind_finds_each_table() {
    use niji_ld::elf::{ProgramHeader, SpanKind};
    let m = image();
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let dynph = elf.find(pt::DYNAMIC).unwrap();
    let mut dynamic = elf.segment_bytes(&dynph).unwrap().to_vec();
    // DT_RELAENT retagged DT_TEXTREL: every segment may change, so a table decides Copy or Unseen.
    let at = dynamic.as_chunks::<16>().0.iter().position(|e| e[..8] == dt::RELAENT.to_le_bytes()).unwrap() * 16;
    dynamic[at..at + 8].copy_from_slice(&dt::TEXTREL.to_le_bytes());
    let load = elf.program_headers().find(|p| p.p_type == pt::LOAD).unwrap();
    for at in [STR_AT, SYSV_AT, GNU_AT, VERSYM_AT, VERDEF_AT, VERNEED_AT, RELA_AT, JMPREL_AT, RELR_AT] {
        let holds = ProgramHeader { vaddr: at as u64, filesz: 4, ..load };
        assert_eq!(elf.image_span_kind(&holds, &dynamic), SpanKind::Copy, "the segment holding the table at {at}");
        let past = ProgramHeader { vaddr: at as u64 + 1, filesz: 1, ..load };
        assert_eq!(elf.image_span_kind(&past, &dynamic), SpanKind::Unseen, "a segment just past the table at {at}");
    }
}

#[test]
fn relocation_tags_checked() {
    // no spec clause: D-27.8, pairs, entry sizes, DT_PLTREL, sizes that are not whole entries, duplicates.
    assert_eq!(with(|m| m.drop_tag(dt::RELASZ)), ElfError::MissingDynamic(dt::RELASZ));
    assert_eq!(with(|m| m.drop_tag(dt::RELAENT)), ElfError::MissingDynamic(dt::RELAENT));
    assert_eq!(with(|m| m.set(dt::RELAENT, 16)), ElfError::BadDynamicValue(dt::RELAENT));
    assert_eq!(with(|m| m.set(dt::RELASZ, 70)), ElfError::TableSize(Table::Rela));
    assert_eq!(with(|m| m.set(dt::RELA, TOTAL as u64 - 48)), ElfError::AddressNotMapped(TOTAL as u64 - 48));
    assert_eq!(with(|m| m.drop_tag(dt::JMPREL)), ElfError::MissingDynamic(dt::JMPREL));
    assert_eq!(with(|m| m.drop_tag(dt::PLTREL)), ElfError::MissingDynamic(dt::PLTREL));
    assert_eq!(with(|m| m.set(dt::PLTREL, 17)), ElfError::BadDynamicValue(dt::PLTREL));
    assert_eq!(with(|m| m.set(dt::PLTRELSZ, 30)), ElfError::TableSize(Table::Jmprel));
    assert_eq!(with(|m| m.drop_tag(dt::RELRSZ)), ElfError::MissingDynamic(dt::RELRSZ));
    assert_eq!(with(|m| m.drop_tag(dt::RELRENT)), ElfError::MissingDynamic(dt::RELRENT));
    assert_eq!(with(|m| m.set(dt::RELRENT, 4)), ElfError::BadDynamicValue(dt::RELRENT));
    assert_eq!(with(|m| m.set(dt::RELRSZ, 20)), ElfError::TableSize(Table::Relr));
    assert_eq!(with(|m| m.retag(dt::RELRENT, dt::HASH, SYSV_AT as u64)), ElfError::DuplicateDynamic(dt::HASH));
    assert_eq!(with(|m| m.retag(dt::RELRENT, dt::RELASZ, 72)), ElfError::DuplicateDynamic(dt::RELASZ));
    // The version tags are read in one pass over the entries (LD-OBJECT-ONCE); a duplicate is still
    // refused, the same value twice included.
    assert_eq!(with(|m| m.retag(dt::RELRENT, dt::VERSYM, VERSYM_AT as u64)), ElfError::DuplicateDynamic(dt::VERSYM));
    assert_eq!(with(|m| m.retag(dt::RELRENT, dt::VERNEEDNUM, 1)), ElfError::DuplicateDynamic(dt::VERNEEDNUM));
    // DT_GNU_HASH, the one noted tag outside both of the pass's tables (LD-ELF-VIEW-ONCE-2).
    assert_eq!(with(|m| m.retag(dt::RELRENT, dt::GNU_HASH, GNU_AT as u64)), ElfError::DuplicateDynamic(dt::GNU_HASH));
}

#[test]
fn relr_malformed() {
    // no spec clause: D-27.8, a bitmap before any address, addresses past the address space, a table
    // running past the mapped bytes.
    assert_eq!(with(|m| m.p64(RELR_AT, 0b1011)), ElfError::RelrNoBase(0));
    assert_eq!(with(|m| m.p64(RELR_AT, u64::MAX - 7)), ElfError::RelrOverflow(1));
    assert_eq!(with(|m| m.p64(RELR_AT, u64::MAX - 0x1ff)), ElfError::RelrOverflow(2));
    assert_eq!(with(|m| m.p64(RELR_AT, u64::MAX - 0xff)), ElfError::RelrOverflow(2));
    let high_bit = |m: &mut Img| {
        m.p64(RELR_AT, u64::MAX - 0xff);
        m.p64(RELR_AT + 8, 1 << 63 | 1);
    };
    assert_eq!(with(high_bit), ElfError::RelrOverflow(1));
    assert_eq!(with(|m| m.set(dt::RELRSZ, 32)), ElfError::AddressNotMapped(RELR_AT as u64));
}

/// The addresses of a RELR walk, then its error, if any.
type RelrWalk = Vec<Result<u64, ElfError>>;

/// The RELR table of `m` as the iterator gives it and as `Relrs::runs` gives it (each call's bits
/// expanded to addresses), each ending in its error, if any.
fn relr_both(m: &Img) -> (RelrWalk, RelrWalk) {
    let elf = Elf::parse::<X86_64>(&m.0).unwrap();
    let d = elf.dynamic().unwrap().unwrap();
    let iter: Vec<_> = d.relr().unwrap().unwrap().collect();
    let mut runs = Vec::new();
    let r = d.relr().unwrap().unwrap().runs(
        |base, bits| {
            assert_ne!(bits, 0, "a call names at least one word");
            runs.extend((0..64).filter(|k| bits >> k & 1 != 0).map(|k| Ok(base.checked_add(8 * k).expect("every address a call names fits"))));
            Ok::<(), ElfError>(())
        },
        |e| e,
    );
    runs.extend(r.err().map(Err));
    (iter, runs)
}

#[test]
fn relr_runs_match_the_iterator() {
    // no spec clause: D-27.8 and LD-RELR-LOOP: the entry-at-a-time walk the loader relocates with names
    // the iterator's addresses, in its order, and stops with its error after the same addresses (a
    // bitmap's words that fit before one past the address space are still named).
    let cases: [&[u64]; 9] = [
        &[0x2000, 0b1011, 0b11],
        &[0x2000, 1, 1 | 1 << 63],
        &[0b1011, 0x2000, 0b11],
        &[u64::MAX - 7, 0b11, 0b11],
        &[u64::MAX - 0x1ff, 0b111, 0b11],
        &[u64::MAX - 0xff, 1 << 63 | 1 << 30 | 1, 0b11],
        &[u64::MAX - 0x2ff, 0b1, 1 << 63 | 1 << 62 | 1],
        &[0x2000, 0x3000, 0x2008],
        &[0x2000, 0, 0b1],
    ];
    for c in cases {
        let mut m = image();
        for (i, v) in c.iter().enumerate() {
            m.p64(RELR_AT + 8 * i, *v);
        }
        let (iter, runs) = relr_both(&m);
        assert!(!iter.is_empty(), "{c:x?}");
        assert_eq!(runs, iter, "table {c:x?}");
    }
}
