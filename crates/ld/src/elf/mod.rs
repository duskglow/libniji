//! ELF64 reader (plan/ph14/design.md §2): the ELF header, program headers, dynamic section, notes,
//! GNU and SysV hash tables (structure only; symbol lookup is in [`crate::symbols`]), symbol version
//! tables (`versym`, `verdef`, `verneed`), and RELA and RELR iterators.
//!
//! The reader works on a byte slice (a file prefix, a whole file or a mapped image) and does no I/O.
//! Every offset, count and size from the object is checked with checked arithmetic against the slice
//! before use (threat-model rule 4): a malformed object gives an [`ElfError`], never a panic and never a
//! read outside the slice. Nothing here allocates. The error rules are decisions D-27.7 (part 1) and D-27.8
//! (part 2) in plan/07-decisions/s26-29.md.
//!
//! The ELF identity (class, byte order, machine) is checked only through [`Arch`], and relocation types
//! are seen only as [`crate::arch::RelocKind`] through [`Arch::classify`] (design §0a).


use crate::arch::{Arch, ELFCLASS64, ELFDATA2MSB};

mod dynamic;
mod hash;
mod reloc;
mod sym;
mod ver;

pub use dynamic::{DynEntry, Dynamic, Hashes, Versions};
pub use hash::{GnuChain, GnuEntry, GnuHash, SysvChain, SysvHash};
pub use reloc::{Rela, Relas, Relrs};
pub use sym::{
    SHN_UNDEF, STB_GLOBAL, STB_GNU_UNIQUE, STB_LOCAL, STB_WEAK, STT_COMMON, STT_FUNC,
    STT_GNU_IFUNC, STT_NOTYPE, STT_OBJECT, STT_TLS, STV_DEFAULT, STV_HIDDEN, STV_INTERNAL,
    STV_PROTECTED, Sym, Symtab, VersionIndex, Versym,
};
pub use ver::{
    DEF_HASHES, DefHashes, Verdaux, Verdauxes, Verdef, Verdefs, Vernaux, Vernauxes, Verneed,
    Verneeds,
};

/// Size of the ELF64 file header.
pub const EHDR_SIZE: usize = 64;
/// Size of one ELF64 program header.
pub const PHDR_SIZE: usize = 56;
/// Size of one ELF64 dynamic entry.
pub const DYN_SIZE: usize = 16;
/// `e_phnum` value that means "the count is in section header 0" (`PN_XNUM`); refused.
pub const PN_XNUM: u16 = 0xffff;
/// Size of one ELF64 RELA entry (`r_offset`, `r_info`, `r_addend`).
pub const RELA_SIZE: usize = 24;
/// Size of one ELF64 RELR entry.
pub const RELR_SIZE: usize = 8;
/// Size of one symbol table entry (`Elf64_Sym`).
pub const SYM_SIZE: usize = 24;
/// Size of an `Elf64_Verdef`.
pub const VERDEF_SIZE: usize = 20;
/// Size of an `Elf64_Verdaux`.
pub const VERDAUX_SIZE: usize = 8;
/// Size of an `Elf64_Verneed`.
pub const VERNEED_SIZE: usize = 16;
/// Size of an `Elf64_Vernaux`.
pub const VERNAUX_SIZE: usize = 16;
/// The only `vd_version` / `vn_version` value (`VER_DEF_CURRENT`, `VER_NEED_CURRENT`).
pub const VER_CURRENT: u16 = 1;
/// `versym` bit that marks a hidden (non-default) version.
pub const VERSYM_HIDDEN: u16 = 0x8000;

/// Object file types (`e_type`) the reader accepts.
pub mod et {
    /// Executable file.
    pub const EXEC: u16 = 2;
    /// Shared object (or position-independent executable).
    pub const DYN: u16 = 3;
}

/// `EI_OSABI` values the reader accepts.
pub mod osabi {
    /// `ELFOSABI_NONE` / System V.
    pub const SYSV: u8 = 0;
    /// `ELFOSABI_GNU` (objects using GNU extensions such as `STT_GNU_IFUNC`).
    pub const GNU: u8 = 3;
}

/// Program header types (`p_type`).
pub mod pt {
    /// Loadable segment.
    pub const LOAD: u32 = 1;
    /// Dynamic section.
    pub const DYNAMIC: u32 = 2;
    /// Program interpreter path.
    pub const INTERP: u32 = 3;
    /// Notes.
    pub const NOTE: u32 = 4;
    /// The program header table itself.
    pub const PHDR: u32 = 6;
    /// Thread-local storage template.
    pub const TLS: u32 = 7;
    /// `.eh_frame_hdr`.
    pub const GNU_EH_FRAME: u32 = 0x6474_e550;
    /// Stack executability.
    pub const GNU_STACK: u32 = 0x6474_e551;
    /// Read-only after relocation.
    pub const GNU_RELRO: u32 = 0x6474_e552;
    /// `.note.gnu.property`.
    pub const GNU_PROPERTY: u32 = 0x6474_e553;
}

/// Dynamic tags (`d_tag`) the reader itself interprets.
pub mod dt {
    /// End of the dynamic array.
    pub const NULL: u64 = 0;
    /// Name of a needed library (string table offset).
    pub const NEEDED: u64 = 1;
    /// Size in bytes of the PLT relocations (`DT_JMPREL`).
    pub const PLTRELSZ: u64 = 2;
    /// Address of the PLT/GOT (processor-specific use; x86-64: `.got.plt`).
    pub const PLTGOT: u64 = 3;
    /// Address of the SysV hash table.
    pub const HASH: u64 = 4;
    /// Address of the dynamic string table.
    pub const STRTAB: u64 = 5;
    /// Address of the dynamic symbol table.
    pub const SYMTAB: u64 = 6;
    /// Size in bytes of one symbol table entry.
    pub const SYMENT: u64 = 11;
    /// Address of the RELA relocations.
    pub const RELA: u64 = 7;
    /// Size in bytes of the RELA relocations.
    pub const RELASZ: u64 = 8;
    /// Size of one RELA entry.
    pub const RELAENT: u64 = 9;
    /// The number of `R_*_RELATIVE` entries the RELA table starts with (GNU extension of the gABI's
    /// OS-specific tag range).
    pub const RELACOUNT: u64 = 0x6fff_fff9;
    /// Size of the dynamic string table in bytes.
    pub const STRSZ: u64 = 10;
    /// The object's soname (string table offset).
    pub const SONAME: u64 = 14;
    /// Library search path (string table offset).
    pub const RPATH: u64 = 15;
    /// Type of the PLT relocations (`DT_RELA` or `DT_REL`).
    pub const PLTREL: u64 = 20;
    /// The object has relocations against non-writable segments (gABI `DT_TEXTREL`).
    pub const TEXTREL: u64 = 22;
    /// Flag word (gABI `DT_FLAGS`; [`DF_TEXTREL`] is the text-relocation bit).
    pub const FLAGS: u64 = 30;
    /// `DF_TEXTREL` in `DT_FLAGS` (gABI).
    pub const DF_TEXTREL: u64 = 4;
    /// `DF_STATIC_TLS` in `DT_FLAGS` (gABI): the object uses the static TLS model (initial-exec), so
    /// its block needs a place in every thread's static area.
    pub const DF_STATIC_TLS: u64 = 0x10;
    /// Address of the PLT relocations.
    pub const JMPREL: u64 = 23;
    /// Library search path (string table offset).
    pub const RUNPATH: u64 = 29;
    /// Size in bytes of the RELR relocations.
    pub const RELRSZ: u64 = 35;
    /// Address of the RELR relocations.
    pub const RELR: u64 = 36;
    /// Size of one RELR entry.
    pub const RELRENT: u64 = 37;
    /// Address of the initialisation function.
    pub const INIT: u64 = 12;
    /// Address of the termination function.
    pub const FINI: u64 = 13;
    /// Address of the array of initialisation functions.
    pub const INIT_ARRAY: u64 = 25;
    /// Address of the array of termination functions.
    pub const FINI_ARRAY: u64 = 26;
    /// Size in bytes of `DT_INIT_ARRAY`.
    pub const INIT_ARRAYSZ: u64 = 27;
    /// Size in bytes of `DT_FINI_ARRAY`.
    pub const FINI_ARRAYSZ: u64 = 28;
    /// Address of the array of pre-initialisation functions (the program's only).
    pub const PREINIT_ARRAY: u64 = 32;
    /// Size in bytes of `DT_PREINIT_ARRAY`.
    pub const PREINIT_ARRAYSZ: u64 = 33;
    /// Address of the GNU hash table.
    pub const GNU_HASH: u64 = 0x6fff_fef5;
    /// Colon-separated audit library list for dependencies (`DT_DEPAUDIT`).
    pub const DEPAUDIT: u64 = 0x6fff_fefb;
    /// Colon-separated audit library list (`DT_AUDIT`).
    pub const AUDIT: u64 = 0x6fff_fefc;
    /// Address of the symbol version table (`versym`).
    pub const VERSYM: u64 = 0x6fff_fff0;
    /// Address of the version definitions.
    pub const VERDEF: u64 = 0x6fff_fffc;
    /// Number of version definitions.
    pub const VERDEFNUM: u64 = 0x6fff_fffd;
    /// Address of the version requirements.
    pub const VERNEED: u64 = 0x6fff_fffe;
    /// Number of version requirement entries (files).
    pub const VERNEEDNUM: u64 = 0x6fff_ffff;
}

/// Note types of the `GNU` owner.
pub mod nt {
    /// `NT_GNU_ABI_TAG`: OS and minimum kernel version.
    pub const GNU_ABI_TAG: u32 = 1;
    /// ELF note type tag identifying a linker-generated binary hash.
    pub const GNU_BUILD_ID: u32 = 3;
    /// `NT_GNU_PROPERTY_TYPE_0`: an array of program properties.
    pub const GNU_PROPERTY_TYPE_0: u32 = 5;
}

/// Which file range an out-of-range or overlap error is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The program header table.
    ProgramHeaders,
    /// The file range of the program header with this index.
    Segment(u16),
}

/// Which table a part-2 error is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    /// Classic ELF bucket/chain symbol lookup table.
    SysvHash,
    /// Bloom-filtered compact ELF symbol lookup table.
    GnuHash,
    /// The symbol version table (`DT_VERSYM`).
    Versym,
    /// The version definitions (`DT_VERDEF`).
    Verdef,
    /// The version requirements (`DT_VERNEED`).
    Verneed,
    /// The RELA relocations (`DT_RELA`).
    Rela,
    /// The PLT relocations (`DT_JMPREL`).
    Jmprel,
    /// The RELR relocations (`DT_RELR`).
    Relr,
}

/// Why an object was refused. Every variant is a property of the bytes, so the same input always
/// gives the same error (decision D-27.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfError {
    /// The slice is shorter than the ELF header.
    TooShort,
    /// The first four bytes are not `\x7fELF`.
    BadMagic,
    /// `EI_CLASS` is not the architecture's class (or the architecture's class is not 64-bit).
    WrongClass(u8),
    /// `EI_DATA` is not the architecture's byte order.
    WrongData(u8),
    /// `EI_VERSION` is not 1 (`EV_CURRENT`).
    BadIdentVersion(u8),
    /// `EI_OSABI` is neither System V nor GNU.
    UnsupportedOsAbi(u8),
    /// `e_type` is neither `ET_EXEC` nor `ET_DYN`.
    UnsupportedType(u16),
    /// `e_machine` is not the architecture's machine.
    WrongMachine(u16),
    /// `e_version` is not 1.
    BadVersion(u32),
    /// `e_ehsize` is not the ELF64 header size.
    BadEhsize(u16),
    /// `e_phentsize` is not the ELF64 program header size (while `e_phnum` is not 0).
    BadPhentsize(u16),
    /// `e_phnum` is `PN_XNUM` (the count would come from the section headers, which the reader does not use).
    PhnumExtended,
    /// A file range lies (partly) outside the slice, or its end overflows.
    OutOfRange(Part),
    /// A file range overlaps the ELF header or the program header table.
    OverlapsHeaders(Part),
    /// `p_offset + p_filesz` or `p_vaddr + p_memsz` overflows.
    SegmentOverflow(u16),
    /// A `PT_LOAD` segment has `p_filesz > p_memsz`.
    FileszExceedsMemsz(u16),
    /// `p_align` is neither 0 nor a power of two.
    BadAlign(u16),
    /// A second program header of a type that may occur once (`PT_DYNAMIC`, `PT_INTERP`).
    DuplicateSegment(u32),
    /// The `PT_INTERP` bytes are empty, do not end in NUL, or hold a NUL before the end.
    BadInterp,
    /// The `PT_DYNAMIC` size is not a multiple of the entry size.
    DynamicSize,
    /// No `DT_NULL` entry within the `PT_DYNAMIC` range.
    DynamicUnterminated,
    /// A second `DT_STRTAB` or `DT_STRSZ` entry.
    DuplicateDynamic(u64),
    /// A string-valued entry (or `DT_STRSZ`) without `DT_STRTAB`.
    MissingStrtab,
    /// `DT_STRTAB` without `DT_STRSZ`.
    MissingStrsz,
    /// An address range is not wholly inside the file-backed part of one `PT_LOAD` segment.
    AddressNotMapped(u64),
    /// A string offset is at or past the end of the string table.
    StringOutOfRange(u64),
    /// No NUL between a string offset and the end of the string table.
    StringUnterminated(u64),
    /// A `PT_NOTE` segment's `p_align` is not 0, 1, 2, 4 or 8.
    BadNoteAlign(u16),
    /// A note header, name or descriptor runs past the end of its segment (offset of the note in the segment).
    NoteTruncated(usize),
    /// A note name of nonzero size that does not end in NUL (offset of the note in the segment).
    BadNoteName(usize),
    /// A program property runs past the end of its note descriptor (offset of the property in the descriptor).
    PropertyTruncated(usize),
    /// A dynamic tag that another present tag requires is absent (the missing tag).
    MissingDynamic(u64),
    /// A dynamic entry has a value the reader does not accept (`DT_RELAENT` not 24, `DT_RELRENT` not 8,
    /// `DT_PLTREL` not `DT_RELA`); the tag.
    BadDynamicValue(u64),
    /// A table's size is not a multiple of its entry size.
    TableSize(Table),
    /// A hash table header the reader refuses (GNU: no Bloom words, or a Bloom shift of 64 or more).
    BadHashHeader(Table),
    /// A hash bucket or chain names a symbol index outside the table (the index).
    HashIndex(Table, u32),
    /// A SysV hash chain visits more entries than the table holds (a loop).
    HashChainLoop(u32),
    /// A version entry or auxiliary entry runs past the end of its segment (offset in the table).
    VersionTruncated(Table, usize),
    /// A version entry's revision is not 1.
    BadVersionRevision(Table, u16),
    /// A version chain ends (next offset 0) before its count (`DT_VERDEFNUM`, `DT_VERNEEDNUM`, `vd_cnt`,
    /// `vn_cnt`) is reached, or steps overlap or exceed the mapped table; the offset of the entry.
    VersionCount(Table, usize),
    /// A `versym` entry names a version index that no definition or requirement has (symbol, index).
    VersionIndex(u32, u16),
    /// A symbol index at or past the symbol count.
    SymbolIndex(u32),
    /// A RELR bitmap entry with no address entry before it (entry index).
    RelrNoBase(usize),
    /// A RELR entry's addresses overflow the address space (entry index).
    RelrOverflow(usize),
}

/// Reads fixed-size integers from a slice in the object's byte order. `None` means out of range.
#[derive(Clone, Copy, Debug)]
struct Rd<'a> {
    b: &'a [u8],
    be: bool,
}

impl<'a> Rd<'a> {
    fn bytes<const N: usize>(&self, off: usize) -> Option<[u8; N]> {
        let end = off.checked_add(N)?;
        self.b.get(off..end)?.try_into().ok()
    }
    fn u16(&self, off: usize) -> Option<u16> {
        let a = self.bytes::<2>(off)?;
        Some(if self.be { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) })
    }
    fn u32(&self, off: usize) -> Option<u32> {
        let a = self.bytes::<4>(off)?;
        Some(if self.be { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) })
    }
    fn u64(&self, off: usize) -> Option<u64> {
        let a = self.bytes::<8>(off)?;
        Some(if self.be { u64::from_be_bytes(a) } else { u64::from_le_bytes(a) })
    }
}

/// `b[off..off+len]` with every step checked (`None`: outside the slice or overflow).
fn sub(b: &[u8], off: u64, len: u64) -> Option<&[u8]> {
    let off = usize::try_from(off).ok()?;
    let len = usize::try_from(len).ok()?;
    b.get(off..off.checked_add(len)?)
}

/// Whether `[a, a+alen)` and `[b, b+blen)` overlap (empty ranges overlap nothing; ends saturate).
fn overlaps(a: u64, alen: u64, b: u64, blen: u64) -> bool {
    alen != 0 && blen != 0 && a < b.saturating_add(blen) && b < a.saturating_add(alen)
}

/// The ELF64 file header, decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// `EI_CLASS`.
    pub class: u8,
    /// `EI_DATA`.
    pub data: u8,
    /// `EI_VERSION`.
    pub ident_version: u8,
    /// `EI_OSABI`.
    pub osabi: u8,
    /// `EI_ABIVERSION`.
    pub abi_version: u8,
    /// `e_type`.
    pub e_type: u16,
    /// `e_machine`.
    pub machine: u16,
    /// `e_version`.
    pub version: u32,
    /// `e_entry`.
    pub entry: u64,
    /// `e_phoff`.
    pub phoff: u64,
    /// `e_shoff` (reported, not used or checked).
    pub shoff: u64,
    /// `e_flags`.
    pub flags: u32,
    /// `e_ehsize`.
    pub ehsize: u16,
    /// `e_phentsize`.
    pub phentsize: u16,
    /// `e_phnum`.
    pub phnum: u16,
    /// `e_shentsize` (reported, not used or checked).
    pub shentsize: u16,
    /// `e_shnum` (reported, not used or checked).
    pub shnum: u16,
    /// `e_shstrndx` (reported, not used or checked).
    pub shstrndx: u16,
}

/// One ELF64 program header, decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgramHeader {
    /// Index in the program header table.
    pub index: u16,
    /// `p_type`.
    pub p_type: u32,
    /// `p_flags` (`PF_X` 1, `PF_W` 2, `PF_R` 4).
    pub flags: u32,
    /// `p_offset`.
    pub offset: u64,
    /// `p_vaddr`.
    pub vaddr: u64,
    /// `p_paddr`.
    pub paddr: u64,
    /// `p_filesz`.
    pub filesz: u64,
    /// `p_memsz`.
    pub memsz: u64,
    /// `p_align`.
    pub align: u64,
}

impl ProgramHeader {
    /// Header `index` from the 56 bytes of an `Elf64_Phdr` in byte order `be`: fixed offsets of an
    /// entry whose range was checked when the reader was made (hot in header walks).
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn decode(e: &[u8; PHDR_SIZE], be: bool, index: u16) -> ProgramHeader {
        // Read little-endian, then swap every field once for a big-endian table: one test of the
        // byte order per header, not a select per field.
        let w4 = u32::from_le_bytes;
        let w8 = u64::from_le_bytes;
        let ph = ProgramHeader {
            index,
            p_type: w4([e[0], e[1], e[2], e[3]]),
            flags: w4([e[4], e[5], e[6], e[7]]),
            offset: w8([e[8], e[9], e[10], e[11], e[12], e[13], e[14], e[15]]),
            vaddr: w8([e[16], e[17], e[18], e[19], e[20], e[21], e[22], e[23]]),
            paddr: w8([e[24], e[25], e[26], e[27], e[28], e[29], e[30], e[31]]),
            filesz: w8([e[32], e[33], e[34], e[35], e[36], e[37], e[38], e[39]]),
            memsz: w8([e[40], e[41], e[42], e[43], e[44], e[45], e[46], e[47]]),
            align: w8([e[48], e[49], e[50], e[51], e[52], e[53], e[54], e[55]]),
        };
        if be { ph.swapped() } else { ph }
    }

    /// Every field byte-swapped (`index` kept): a header read in the other byte order.
    #[cold]
    fn swapped(self) -> ProgramHeader {
        ProgramHeader {
            index: self.index,
            p_type: self.p_type.swap_bytes(),
            flags: self.flags.swap_bytes(),
            offset: self.offset.swap_bytes(),
            vaddr: self.vaddr.swap_bytes(),
            paddr: self.paddr.swap_bytes(),
            filesz: self.filesz.swap_bytes(),
            memsz: self.memsz.swap_bytes(),
            align: self.align.swap_bytes(),
        }
    }
}

/// A parsed object: the header and the program header table are checked; the contents of segments
/// are checked when they are read (the slice may be only a prefix of the file).
#[derive(Clone, Copy, Debug)]
pub struct Elf<'a> {
    /// The file (from [`Elf::parse`]), or the program header table (image mode).
    rd: Rd<'a>,
    header: Header,
    /// Image mode ([`Elf::from_image`]): the readable ranges by link-time address.
    spans: Option<&'a [Span<'a>]>,
}

/// `PF_W`, `PF_R` (ELF gABI).
const PF_W: u32 = 2;
const PF_R: u32 = 4;

/// The table addresses an [`ImageTables`] keeps: one per [`is_image_table`] tag and room for a few
/// repeated ones; beyond them the entries are walked.
const IMAGE_TABLE_SLOTS: usize = 16;

/// What [`Elf::image_span_kind`] reads of an object's dynamic entries ([`Elf::image_tables`]): whether
/// it is text-relocated, and the addresses of the tables the reader reads by address.
#[derive(Clone, Copy, Debug)]
pub struct ImageTables<'d> {
    dynamic: &'d [u8],
    be: bool,
    text: bool,
    /// The number of [`is_image_table`] entries; past [`IMAGE_TABLE_SLOTS`] only `dynamic` has them.
    n: usize,
    at: [u64; IMAGE_TABLE_SLOTS],
    /// The `PT_LOAD`s the relocator stores into, as (link-time address, size in memory), noted once
    /// for all of the object's segments so segment checks avoid re-walking every header;
    /// past [`IMAGE_CHANGE_SLOTS`] the headers are walked.
    changes: usize,
    change: [(u64, u64); IMAGE_CHANGE_SLOTS],
}

/// The changing `PT_LOAD`s an [`ImageTables`] keeps.
const IMAGE_CHANGE_SLOTS: usize = 6;

/// Whether the relocator stores into `PT_LOAD` `p` of an object (`text`: text-relocated): it stores
/// into PF_W segments, and into every segment of a text-relocated object.
fn image_changes(p: &ProgramHeader, text: bool) -> bool {
    p.p_type == pt::LOAD && (text || p.flags & PF_W != 0)
}

/// The (tag, value) entries of the dynamic bytes `dynamic` up to its `DT_NULL` or its end.
fn image_entries(dynamic: &[u8], be: bool) -> impl Iterator<Item = (u64, u64)> + '_ {
    dynamic
        .as_chunks::<DYN_SIZE>().0.iter()
        .map_while(move |e| Some((word(e.first_chunk::<8>()?, be), word(e.last_chunk::<8>()?, be))))
        .take_while(|&(tag, _)| tag != dt::NULL)
}

/// Whether `tag` is one whose value is the link-time address of a table the reader reads (a `match`
/// per entry, not a search of a list).
#[inline]
fn is_image_table(tag: u64) -> bool {
    matches!(tag, dt::STRTAB | dt::SYMTAB | dt::HASH | dt::GNU_HASH | dt::VERSYM | dt::VERDEF | dt::VERNEED | dt::RELA | dt::JMPREL | dt::RELR)
}

/// The dynamic tags whose entries a loaded object's dynamic array holds as run-time addresses
/// (load bias added) once the loader has relocated it (probe `tools/probe/dl/dynreloc`):
/// programs read these through `_DYNAMIC`, `dl_iterate_phdr` and `l_ld`
/// and use them as pointers. Every other entry (`DT_INIT`, the `*_ARRAY` tables, `DT_VERDEF`,
/// `DT_VERNEED`, `DT_TLSDESC_*`, the sizes and flags) keeps its link-time value.
pub const RUNTIME_ADDRESS_TAGS: [u64; 9] = [dt::PLTGOT, dt::HASH, dt::STRTAB, dt::SYMTAB, dt::RELA, dt::JMPREL, dt::RELR, dt::GNU_HASH, dt::VERSYM];

/// Whether a loaded object's dynamic array (link-time address `vaddr`, `size` bytes) holds the
/// [`RUNTIME_ADDRESS_TAGS`] entries as run-time addresses: when it lies wholly inside one of
/// `writable` (each writable `PT_LOAD` as link-time address and size in memory). The loader writes
/// nothing outside a writable segment, so an array anywhere else keeps its link-time values. The one
/// rule for the loader that writes the array and for every reader of the loaded array.
pub fn dynamic_published(vaddr: u64, size: u64, writable: impl IntoIterator<Item = (u64, u64)>) -> bool {
    let Some(end) = vaddr.checked_add(size) else { return false };
    writable.into_iter().any(|(v, m)| v <= vaddr && v.checked_add(m).is_some_and(|e| end <= e))
}

/// Add `delta` (wrapping) to the value of each [`RUNTIME_ADDRESS_TAGS`] entry of `bytes`, dynamic
/// entries in native byte order up to the first `DT_NULL` (a trailing partial entry is left alone).
/// With the load bias negated, this turns a copy of a published array back into link-time values.
pub fn shift_address_entries(bytes: &mut [u8], delta: u64) {
    for e in bytes.as_chunks_mut::<DYN_SIZE>().0.iter_mut() {
        let (tag, val) = e.split_at_mut(8);
        let word = |b: &[u8]| <[u8; 8]>::try_from(b).map_or(0, u64::from_ne_bytes);
        let tag = word(tag);
        if tag == dt::NULL {
            break;
        }
        if RUNTIME_ADDRESS_TAGS.contains(&tag) {
            let v = word(val).wrapping_add(delta);
            val.copy_from_slice(&v.to_ne_bytes());
        }
    }
}

/// Image mode: `bytes` are the contents of link-time addresses `vaddr .. vaddr + bytes.len()` of a
/// mapped object (a slice of its memory, or a copy taken before relocation; D-27.18).
#[derive(Clone, Copy, Debug)]
pub struct Span<'a> {
    /// Link-time address of the first byte.
    pub vaddr: u64,
    /// The bytes.
    pub bytes: &'a [u8],
}

/// How the image-mode reader sees one `PT_LOAD` ([`Elf::image_span_kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// Its file-backed bytes are sliced in place: they do not change while the object is loaded.
    Live,
    /// Its file-backed bytes are copied before the first relocation store.
    Copy,
    /// Not read (empty, or changing and holding no table).
    Unseen,
}

/// The span in `spans` holding all of `[vaddr, vaddr + len)`, as a slice of exactly that range.
fn span_bytes<'a>(spans: &[Span<'a>], vaddr: u64, len: u64) -> Option<&'a [u8]> {
    spans.iter().find_map(|s| sub(s.bytes, vaddr.checked_sub(s.vaddr)?, len))
}

impl<'a> Elf<'a> {
    /// Checks the ELF header against architecture `A` and every program header, without reading
    /// any segment's contents.
    ///
    /// # Errors
    ///
    /// The first rule the bytes break, in the order of decision D-27.7: identity, header fields, the
    /// program header table's range, then each program header in index order.
    pub fn parse<A: Arch>(bytes: &'a [u8]) -> Result<Self, ElfError> {
        let ident = bytes.get(..16).ok_or(ElfError::TooShort)?;
        if bytes.len() < EHDR_SIZE {
            return Err(ElfError::TooShort);
        }
        let (magic, class, data, ident_version, osabi, abi_version) = match ident {
            [m0, m1, m2, m3, c, d, v, o, a, ..] => ([*m0, *m1, *m2, *m3], *c, *d, *v, *o, *a),
            _ => return Err(ElfError::TooShort),
        };
        if magic != *b"\x7fELF" {
            return Err(ElfError::BadMagic);
        }
        if class != A::EI_CLASS || class != ELFCLASS64 {
            return Err(ElfError::WrongClass(class));
        }
        if data != A::EI_DATA {
            return Err(ElfError::WrongData(data));
        }
        if ident_version != 1 {
            return Err(ElfError::BadIdentVersion(ident_version));
        }
        if osabi != osabi::SYSV && osabi != osabi::GNU {
            return Err(ElfError::UnsupportedOsAbi(osabi));
        }
        let rd = Rd { b: bytes, be: data == ELFDATA2MSB };
        let h = read_header(&rd, [class, data, ident_version, osabi, abi_version]).ok_or(ElfError::TooShort)?;
        if h.e_type != et::EXEC && h.e_type != et::DYN {
            return Err(ElfError::UnsupportedType(h.e_type));
        }
        if h.machine != A::E_MACHINE {
            return Err(ElfError::WrongMachine(h.machine));
        }
        if h.version != 1 {
            return Err(ElfError::BadVersion(h.version));
        }
        if usize::from(h.ehsize) != EHDR_SIZE {
            return Err(ElfError::BadEhsize(h.ehsize));
        }
        if h.phnum == PN_XNUM {
            return Err(ElfError::PhnumExtended);
        }
        if h.phnum != 0 && usize::from(h.phentsize) != PHDR_SIZE {
            return Err(ElfError::BadPhentsize(h.phentsize));
        }
        let elf = Elf { rd, header: h, spans: None };
        let table = elf.table_len();
        if sub(bytes, h.phoff, table).is_none() {
            return Err(ElfError::OutOfRange(Part::ProgramHeaders));
        }
        if overlaps(h.phoff, table, 0, ehdr_len()) {
            return Err(ElfError::OverlapsHeaders(Part::ProgramHeaders));
        }
        elf.check_table()?;
        Ok(elf)
    }

    /// Parse an already-mapped ELF image from its `AT_PHDR` table and readable `spans` (D-27.18).
    /// Synthesizes an `ET_DYN` header and resolves addresses within file-backed `PT_LOAD` spans.
    /// Returns [`ElfError::OutOfRange`] on malformed `phdrs` or the first invalid program header.
    pub fn from_image<A: Arch>(phdrs: &'a [u8], spans: &'a [Span<'a>]) -> Result<Self, ElfError> {
        let elf = Self::image_unchecked::<A>(phdrs, spans)?;
        elf.check_table()?;
        Ok(elf)
    }

    /// The image-mode reader ([`Elf::from_image`] with no spans) of this file's own program header
    /// table: the same bytes [`Elf::parse`] checked, so they are not checked again. The file
    /// checks are a superset of the image ones (the image skips only the overlap with the headers).
    /// `None` for an image-mode reader.
    ///
    /// # Errors
    ///
    /// The [`Elf::from_image`] errors for a table of no entries or [`PN_XNUM`] entries and more.
    pub fn image_of_file<A: Arch>(&self) -> Option<Result<Self, ElfError>> {
        if self.spans.is_some() {
            return None;
        }
        let table = sub(self.rd.b, self.header.phoff, self.table_len()).unwrap_or(&[]);
        Some(Self::image_unchecked::<A>(table, &[]))
    }

    /// [`Elf::from_image`] without the table check (its callers check, or read bytes already checked).
    fn image_unchecked<A: Arch>(phdrs: &'a [u8], spans: &'a [Span<'a>]) -> Result<Self, ElfError> {
        let bad = ElfError::OutOfRange(Part::ProgramHeaders);
        if phdrs.is_empty() || phdrs.len().checked_rem(PHDR_SIZE) != Some(0) {
            return Err(bad);
        }
        let phnum = u16::try_from(phdrs.len().checked_div(PHDR_SIZE).ok_or(bad)?).ok().filter(|&n| n < PN_XNUM).ok_or(bad)?;
        let header = Header {
            class: A::EI_CLASS,
            data: A::EI_DATA,
            ident_version: 1,
            osabi: osabi::SYSV,
            abi_version: 0,
            e_type: et::DYN,
            machine: A::E_MACHINE,
            version: 1,
            entry: 0,
            phoff: 0,
            shoff: 0,
            flags: 0,
            ehsize: u16::try_from(EHDR_SIZE).unwrap_or(0),
            phentsize: u16::try_from(PHDR_SIZE).unwrap_or(0),
            phnum,
            shentsize: 0,
            shnum: 0,
            shstrndx: 0,
        };
        Ok(Elf { rd: Rd { b: phdrs, be: A::EI_DATA == ELFDATA2MSB }, header, spans: Some(spans) })
    }

    /// This image-mode reader ([`Elf::from_image`]) with the spans `spans` in place of its own. The
    /// table is the same bytes, and the image-mode checks do not read the spans, so it is not
    /// checked again (D-27.97: a start built its image readers twice, checking each table twice).
    /// `None` for a reader of a file.
    #[must_use]
    pub fn with_spans(self, spans: &'a [Span<'a>]) -> Option<Self> {
        self.spans.map(|_| Elf { spans: Some(spans), ..self })
    }

    /// Image mode: how the reader may see `PT_LOAD` `ph` of an object whose dynamic entries are
    /// `dynamic` (a copy of its `PT_DYNAMIC` bytes, up to its `DT_NULL` or the end). The rule
    /// (D-27.18): a segment whose bytes cannot change while the object is loaded and relocated is
    /// sliced in place; a segment that can change is never sliced in place (a shared slice alive
    /// across the relocator's stores would alias them), but copied before the first store when a
    /// table the reader reads by address starts in it, and not seen at all otherwise.
    #[must_use]
    pub fn image_span_kind(&self, ph: &ProgramHeader, dynamic: &[u8]) -> SpanKind {
        self.image_span_kind_with(ph, &self.image_tables(dynamic))
    }

    /// What [`Elf::image_span_kind`] reads of the dynamic entries `dynamic`, read once for all of an
    /// object's segments so segment classification does not re-walk the dynamic table.
    #[must_use]
    pub fn image_tables<'d>(&self, dynamic: &'d [u8]) -> ImageTables<'d> {
        let mut t = ImageTables { dynamic, be: self.rd.be, text: false, n: 0, at: [0; IMAGE_TABLE_SLOTS], changes: 0, change: [(0, 0); IMAGE_CHANGE_SLOTS] };
        for (tag, val) in image_entries(dynamic, self.rd.be) {
            t.text |= tag == dt::TEXTREL || (tag == dt::FLAGS && val & dt::DF_TEXTREL != 0);
            if is_image_table(tag) {
                if let Some(slot) = t.at.get_mut(t.n) {
                    *slot = val;
                }
                t.n = t.n.saturating_add(1);
            }
        }
        for p in self.program_headers().filter(|p| image_changes(p, t.text)) {
            if let Some(slot) = t.change.get_mut(t.changes) {
                *slot = (p.vaddr, p.memsz);
            }
            t.changes = t.changes.saturating_add(1);
        }
        t
    }

    /// [`Elf::image_span_kind`] from the entries' [`Elf::image_tables`].
    #[must_use]
    pub fn image_span_kind_with(&self, ph: &ProgramHeader, tables: &ImageTables<'_>) -> SpanKind {
        let text = tables.text;
        let file_end = ph.vaddr.saturating_add(ph.filesz);
        let holds = |val: u64| ph.vaddr <= val && val < file_end;
        let holds_table = match tables.at.get(..tables.n) {
            Some(at) => at.iter().any(|&v| holds(v)),
            // More table entries than the slots (repeated tags): every entry, as they come.
            None => image_entries(tables.dynamic, tables.be).any(|(tag, val)| is_image_table(tag) && holds(val)),
        };
        let aliased = match tables.change.get(..tables.changes) {
            Some(change) => change.iter().any(|&(v, m)| overlaps(v, m, ph.vaddr, ph.filesz)),
            // More changing segments than the slots: every header, as they come.
            None => self.program_headers().any(|p| image_changes(&p, text) && overlaps(p.vaddr, p.memsz, ph.vaddr, ph.filesz)),
        };
        if ph.p_type != pt::LOAD || ph.filesz == 0 || ph.flags & PF_R == 0 {
            SpanKind::Unseen
        } else if !aliased {
            SpanKind::Live
        } else if holds_table {
            SpanKind::Copy
        } else {
            SpanKind::Unseen
        }
    }

    /// Every program header checked, at most one `PT_DYNAMIC` and one `PT_INTERP`.
    fn check_table(&self) -> Result<(), ElfError> {
        let mut seen_dynamic = false;
        let mut seen_interp = false;
        for ph in self.program_headers() {
            self.check_phdr(&ph)?;
            let seen = match ph.p_type {
                pt::DYNAMIC => Some(&mut seen_dynamic),
                pt::INTERP => Some(&mut seen_interp),
                _ => None,
            };
            if let Some(seen) = seen {
                if *seen {
                    return Err(ElfError::DuplicateSegment(ph.p_type));
                }
                *seen = true;
            }
        }
        Ok(())
    }

    /// The decoded ELF header.
    #[must_use]
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Length in bytes of the program header table (`e_phnum` entries).
    fn table_len(&self) -> u64 {
        // PHDR_SIZE * u16::MAX fits in u64; saturating anyway so no arithmetic can wrap.
        u64::from(self.header.phnum).saturating_mul(phdr_len())
    }

    /// The program header table as `e_phnum` whole entries. In both modes `rd` holds it at `e_phoff`
    /// (image mode: `rd` is the table and `e_phoff` is 0), and making the reader checked that range,
    /// so a walk takes the slice once and reads fixed offsets of its entries.
    /// Empty only for a table of no entries.
    fn table(&self) -> impl Iterator<Item = &'a [u8; PHDR_SIZE]> + 'a {
        let t = sub(self.rd.b, self.header.phoff, self.table_len()).unwrap_or(&[]);
        t.as_chunks::<PHDR_SIZE>().0.iter()
    }

    fn read_phdr(&self, i: u16) -> Option<ProgramHeader> {
        self.table().nth(usize::from(i)).map(|e| ProgramHeader::decode(e, self.rd.be, i))
    }

    fn check_phdr(&self, ph: &ProgramHeader) -> Result<(), ElfError> {
        let i = ph.index;
        if ph.offset.checked_add(ph.filesz).is_none() || ph.vaddr.checked_add(ph.memsz).is_none() {
            return Err(ElfError::SegmentOverflow(i));
        }
        if ph.align > 1 && !ph.align.is_power_of_two() {
            return Err(ElfError::BadAlign(i));
        }
        if ph.p_type == pt::LOAD && ph.filesz > ph.memsz {
            return Err(ElfError::FileszExceedsMemsz(i));
        }
        if self.spans.is_none()
            && matches!(ph.p_type, pt::DYNAMIC | pt::INTERP | pt::NOTE)
            && (overlaps(ph.offset, ph.filesz, 0, ehdr_len())
                || overlaps(ph.offset, ph.filesz, self.header.phoff, self.table_len()))
        {
            return Err(ElfError::OverlapsHeaders(Part::Segment(i)));
        }
        Ok(())
    }

    /// The program header with index `i` (`None` past `e_phnum`).
    #[must_use]
    pub fn program_header(&self, i: u16) -> Option<ProgramHeader> {
        if i < self.header.phnum { self.read_phdr(i) } else { None }
    }

    /// The program headers in table order.
    pub fn program_headers(&self) -> impl Iterator<Item = ProgramHeader> + 'a {
        let be = self.rd.be;
        // `e_phnum` entries, fewer than `PN_XNUM`, so every index fits in a u16.
        self.table().zip(0u16..).map(move |(e, i)| ProgramHeader::decode(e, be, i))
    }

    /// The first program header of type `p_type`.
    #[must_use]
    pub fn find(&self, p_type: u32) -> Option<ProgramHeader> {
        self.program_headers().find(|p| p.p_type == p_type)
    }

    /// `PT_DYNAMIC` when, loaded, the object's dynamic array holds run-time addresses
    /// ([`dynamic_published`]); `None` without `PT_DYNAMIC` or when it keeps link-time values.
    #[must_use]
    pub fn published_dynamic(&self) -> Option<ProgramHeader> {
        let d = self.find(pt::DYNAMIC)?;
        let writable = self.program_headers().filter(|p| p.p_type == pt::LOAD && p.flags & PF_W != 0).map(|p| (p.vaddr, p.memsz));
        dynamic_published(d.vaddr, d.memsz, writable).then_some(d)
    }

    /// The file bytes of a segment (`p_offset .. p_offset + p_filesz`).
    ///
    /// # Errors
    ///
    /// [`ElfError::OutOfRange`] when the range is not wholly inside the slice.
    pub fn segment_bytes(&self, ph: &ProgramHeader) -> Result<&'a [u8], ElfError> {
        let found = match self.spans {
            Some(spans) => span_bytes(spans, ph.vaddr, ph.filesz),
            None => sub(self.rd.b, ph.offset, ph.filesz),
        };
        found.ok_or(ElfError::OutOfRange(Part::Segment(ph.index)))
    }

    /// The file bytes behind `len` bytes at virtual address `vaddr`: the range must lie wholly in the
    /// file-backed part (`p_filesz`) of one `PT_LOAD` segment.
    ///
    /// # Errors
    ///
    /// [`ElfError::AddressNotMapped`] when no segment holds the whole range, [`ElfError::OutOfRange`]
    /// when the segment holding it extends past the slice.
    pub fn bytes_at(&self, vaddr: u64, len: u64) -> Result<&'a [u8], ElfError> {
        let end = vaddr.checked_add(len).ok_or(ElfError::AddressNotMapped(vaddr))?;
        let ph = self
            .program_headers()
            .find(|p| p.p_type == pt::LOAD && p.vaddr <= vaddr && p.vaddr.checked_add(p.filesz).is_some_and(|e| end <= e))
            .ok_or(ElfError::AddressNotMapped(vaddr))?;
        if let Some(spans) = self.spans {
            return span_bytes(spans, vaddr, len).ok_or(ElfError::AddressNotMapped(vaddr));
        }
        let rel = vaddr.checked_sub(ph.vaddr).ok_or(ElfError::AddressNotMapped(vaddr))?;
        let seg = self.segment_bytes(&ph)?;
        sub(seg, rel, len).ok_or(ElfError::AddressNotMapped(vaddr))
    }

    /// The file bytes from virtual address `vaddr` to the end of the file-backed part of the `PT_LOAD`
    /// segment holding it (possibly empty), for tables whose length is found by walking them.
    ///
    /// # Errors
    ///
    /// As [`Elf::bytes_at`].
    pub fn bytes_from(&self, vaddr: u64) -> Result<&'a [u8], ElfError> {
        let ph = self
            .program_headers()
            .find(|p| p.p_type == pt::LOAD && p.vaddr <= vaddr && p.vaddr.checked_add(p.filesz).is_some_and(|e| vaddr <= e))
            .ok_or(ElfError::AddressNotMapped(vaddr))?;
        if let Some(spans) = self.spans {
            // The rest of the span holding `vaddr`, cut at the end of the segment's file-backed part.
            let left = ph.vaddr.saturating_add(ph.filesz).saturating_sub(vaddr);
            if left == 0 {
                return Ok(&[]);
            }
            let rest = spans.iter().find_map(|s| {
                let r = usize::try_from(vaddr.checked_sub(s.vaddr)?).ok()?;
                s.bytes.get(r..).filter(|b| !b.is_empty())
            });
            return rest.map(|r| r.get(..usize::try_from(left).unwrap_or(usize::MAX)).unwrap_or(r)).ok_or(ElfError::AddressNotMapped(vaddr));
        }
        let rel = vaddr.checked_sub(ph.vaddr).ok_or(ElfError::AddressNotMapped(vaddr))?;
        let seg = self.segment_bytes(&ph)?;
        usize::try_from(rel).ok().and_then(|r| seg.get(r..)).ok_or(ElfError::AddressNotMapped(vaddr))
    }

    /// The program interpreter path (without its NUL), if the object has `PT_INTERP`.
    ///
    /// # Errors
    ///
    /// [`ElfError::OutOfRange`] for bytes outside the slice, [`ElfError::BadInterp`] unless the bytes
    /// are a non-empty path followed by exactly one NUL at the end.
    pub fn interp(&self) -> Result<Option<&'a [u8]>, ElfError> {
        let Some(ph) = self.find(pt::INTERP) else { return Ok(None) };
        let b = self.segment_bytes(&ph)?;
        match b.split_last() {
            Some((0, path)) if !path.is_empty() && !path.contains(&0) => Ok(Some(path)),
            _ => Err(ElfError::BadInterp),
        }
    }

    /// The notes of a `PT_NOTE` segment (or any segment laid out as notes, such as `PT_GNU_PROPERTY`).
    ///
    /// # Errors
    ///
    /// [`ElfError::OutOfRange`] for bytes outside the slice, [`ElfError::BadNoteAlign`] for an
    /// alignment other than 0, 1, 2, 4 or 8. Each note's own errors come from the iterator.
    pub fn notes(&self, ph: &ProgramHeader) -> Result<Notes<'a>, ElfError> {
        let pad = match ph.align {
            0..=4 => 4,
            8 => 8,
            _ => return Err(ElfError::BadNoteAlign(ph.index)),
        };
        Ok(Notes { rd: Rd { b: self.segment_bytes(ph)?, be: self.rd.be }, pad, off: 0, done: false })
    }
}

fn read_header(rd: &Rd<'_>, ident: [u8; 5]) -> Option<Header> {
    let [class, data, ident_version, osabi, abi_version] = ident;
    Some(Header {
        class,
        data,
        ident_version,
        osabi,
        abi_version,
        e_type: rd.u16(16)?,
        machine: rd.u16(18)?,
        version: rd.u32(20)?,
        entry: rd.u64(24)?,
        phoff: rd.u64(32)?,
        shoff: rd.u64(40)?,
        flags: rd.u32(48)?,
        ehsize: rd.u16(52)?,
        phentsize: rd.u16(54)?,
        phnum: rd.u16(56)?,
        shentsize: rd.u16(58)?,
        shnum: rd.u16(60)?,
        shstrndx: rd.u16(62)?,
    })
}

fn ehdr_len() -> u64 {
    u64::try_from(EHDR_SIZE).unwrap_or(u64::MAX)
}

fn phdr_len() -> u64 {
    u64::try_from(PHDR_SIZE).unwrap_or(u64::MAX)
}


/// An 8-byte word in the byte order `be`.
#[inline]
fn word(w: &[u8; 8], be: bool) -> u64 {
    if be { u64::from_be_bytes(*w) } else { u64::from_le_bytes(*w) }
}

/// One note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note<'a> {
    /// `n_type`.
    pub n_type: u32,
    /// The owner name without its NUL (`GNU`).
    pub name: &'a [u8],
    /// The descriptor (`n_descsz` bytes, padding excluded).
    pub desc: &'a [u8],
    be: bool,
}

impl<'a> Note<'a> {
    /// The program properties of an `NT_GNU_PROPERTY_TYPE_0` note's descriptor (8-byte aligned
    /// entries of `pr_type`, `pr_datasz`, data). The iterator yields nothing for other notes.
    #[must_use]
    pub fn properties(&self) -> Properties<'a> {
        let ours = self.name == b"GNU" && self.n_type == nt::GNU_PROPERTY_TYPE_0;
        Properties { rd: Rd { b: if ours { self.desc } else { &[] }, be: self.be }, off: 0, done: false }
    }
}

/// Iterator over the notes of a segment; it yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Notes<'a> {
    rd: Rd<'a>,
    pad: usize,
    off: usize,
    done: bool,
}

/// `n` rounded up to a multiple of `pad` (a power of two), checked.
fn round_up(n: usize, pad: usize) -> Option<usize> {
    let mask = pad.checked_sub(1)?;
    Some(n.checked_add(mask)? & !mask)
}

impl<'a> Notes<'a> {
    fn step(&mut self) -> Result<Note<'a>, ElfError> {
        let at = self.off;
        let bad = ElfError::NoteTruncated(at);
        let namesz = usize::try_from(self.rd.u32(at).ok_or(bad)?).map_err(|_| bad)?;
        let descsz = usize::try_from(self.rd.u32(at.checked_add(4).ok_or(bad)?).ok_or(bad)?).map_err(|_| bad)?;
        let n_type = self.rd.u32(at.checked_add(8).ok_or(bad)?).ok_or(bad)?;
        let name_at = at.checked_add(12).ok_or(bad)?;
        let name_full = self.rd.b.get(name_at..name_at.checked_add(namesz).ok_or(bad)?).ok_or(bad)?;
        let desc_at = round_up(name_at.checked_add(namesz).ok_or(bad)?, self.pad).ok_or(bad)?;
        let desc = self.rd.b.get(desc_at..desc_at.checked_add(descsz).ok_or(bad)?).ok_or(bad)?;
        let name = match name_full.split_last() {
            None => name_full,
            Some((0, n)) => n,
            Some(_) => return Err(ElfError::BadNoteName(at)),
        };
        let next = round_up(desc_at.checked_add(descsz).ok_or(bad)?, self.pad).ok_or(bad)?;
        // The padding after the last descriptor may be cut by the segment's end.
        self.off = next.min(self.rd.b.len());
        Ok(Note { n_type, name, desc, be: self.rd.be })
    }
}

impl<'a> Iterator for Notes<'a> {
    type Item = Result<Note<'a>, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.off >= self.rd.b.len() {
            return None;
        }
        let r = self.step();
        self.done = r.is_err();
        Some(r)
    }
}

/// One program property of an `NT_GNU_PROPERTY_TYPE_0` note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Property<'a> {
    /// `pr_type`.
    pub pr_type: u32,
    /// `pr_datasz` bytes of data.
    pub data: &'a [u8],
}

/// Iterator over program properties; it yields one error and then stops.
#[derive(Clone, Debug)]
pub struct Properties<'a> {
    rd: Rd<'a>,
    off: usize,
    done: bool,
}

impl<'a> Properties<'a> {
    fn step(&mut self) -> Result<Property<'a>, ElfError> {
        let at = self.off;
        let bad = ElfError::PropertyTruncated(at);
        let pr_type = self.rd.u32(at).ok_or(bad)?;
        let size = usize::try_from(self.rd.u32(at.checked_add(4).ok_or(bad)?).ok_or(bad)?).map_err(|_| bad)?;
        let data_at = at.checked_add(8).ok_or(bad)?;
        let data = self.rd.b.get(data_at..data_at.checked_add(size).ok_or(bad)?).ok_or(bad)?;
        let next = round_up(data_at.checked_add(size).ok_or(bad)?, 8).ok_or(bad)?;
        self.off = next.min(self.rd.b.len());
        Ok(Property { pr_type, data })
    }
}

impl<'a> Iterator for Properties<'a> {
    type Item = Result<Property<'a>, ElfError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.off >= self.rd.b.len() {
            return None;
        }
        let r = self.step();
        self.done = r.is_err();
        Some(r)
    }
}
