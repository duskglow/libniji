//! Eager relocation of loaded objects (plan/ph14/design.md §6, D-27.17).
//!
//! Pure logic: the objects are seen through the ELF reader (their files) and their load bias; every
//! store, load, resolver call and protection change goes through the [`Image`] trait, which the
//! boundary implements on the process's memory and the tests on a model. The order:
//!
//! 1. [`check_versions`] for every object before anything is relocated (D-27.11): a
//!    versioned reference to an object without version tables stops the load.
//! 2. [`relocate_all`]: objects in reverse load order (dependencies before the objects that need
//!    them, the program last). Inside one object: RELR, then RELA, then `JMPREL`; `IRELATIVE` entries
//!    and references bound to `STT_GNU_IFUNC` definitions are deferred to a second pass over the same
//!    tables, so a resolver runs only once its object and every object after it in load order are
//!    relocated (threat rule 6). `COPY` (program only) copies from a provider relocated before.
//! 3. [`relro_ranges`]: the caller makes each object's RELRO pages read-only after all of the above.
//!
//! A text-relocated object (`DT_TEXTREL` or `DF_TEXTREL`) has its read-only segments made writable
//! and not executable for the first pass and restored before the second (never W+X); a
//! deferred store into such a segment is refused. Relocation code matches on [`RelocKind`] only.

use crate::arch::{ApplyError, Arch, Operands, RelocKind, TlsOperands, ELFDATA2LSB};
use crate::elf::{dt, pt, Dynamic, Elf, ElfError, ProgramHeader, Rela, STB_GNU_UNIQUE, STB_LOCAL, STB_WEAK, STT_GNU_IFUNC, STT_TLS, STV_DEFAULT, STV_PROTECTED, SHN_UNDEF, VERSYM_HIDDEN};
use crate::map::{PROT_EXEC, PROT_READ, PROT_WRITE};
use crate::symbols::{self, Binding, Found, LookupError, Object, Probe, Quick, Request, Scope, UniqueRegistry, VersionMemo, VER_NDX_GLOBAL};

/// `SHN_ABS` (gABI): an absolute symbol, whose value the load bias does not move.
const SHN_ABS: u16 = 0xfff1;
/// `VER_FLG_WEAK` (GNU symbol-versioning document): a version whose absence is not fatal.
const VER_FLG_WEAK: u16 = 2;
/// `PF_X`, `PF_W`, `PF_R` (ELF gABI).
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PF_R: u32 = 4;

/// One loaded object as the relocator sees it.
#[derive(Clone, Copy, Debug)]
pub struct Obj<'a> {
    /// Its dynamic section.
    pub dynm: Dynamic<'a>,
    /// Run-time address minus link-time address.
    pub bias: u64,
    /// The name it was loaded by (its `DT_NEEDED` string, or the program's path): messages, and the
    /// `vn_file` of a version need when the object has no `DT_SONAME`.
    pub name: &'a [u8],
    /// Where its static TLS block is ([`crate::tls::layout`]); `None` when it has no `PT_TLS`.
    pub tls: Option<crate::tls::Placed>,
    /// Its `DT_SONAME`, read once when the record is made ([`Obj::new`], D-27.113): every match of a
    /// name against the loaded objects compares it.
    pub soname: Option<&'a [u8]>,
}

impl<'a> Obj<'a> {
    /// The record of an object: its dynamic section `dynm` (which holds its reader), its load bias, the name
    /// it was loaded by and its static TLS place; its `DT_SONAME` is read here, once.
    #[must_use]
    pub fn new(dynm: Dynamic<'a>, bias: u64, name: &'a [u8], tls: Option<crate::tls::Placed>) -> Self {
        let soname = dynm.soname().and_then(|s| dynm.string(s).ok());
        Self { dynm, bias, name, tls, soname }
    }

    /// The object's ELF reader: the one its dynamic section was read from (kept once, in
    /// [`Obj::dynm`], avoiding a 96-byte duplicate in each record).
    #[inline]
    #[must_use]
    pub fn elf(&self) -> &Elf<'a> {
        &self.dynm.elf
    }
}

/// The objects of one load, in load order (index 0 is the program), with their lookup views and the
/// global scope (indices in lookup order).
#[derive(Clone, Copy, Debug)]
pub struct Objects<'s, 'a> {
    /// The objects.
    pub objs: &'s [Obj<'a>],
    /// `syms[i]` is the lookup view of `objs[i]`.
    pub syms: &'s [Object<'a>],
    /// The global scope.
    pub global: &'s [usize],
}

/// The process memory the relocator writes. Addresses are run-time addresses; the relocator has
/// checked each range against the object's segments before a call.
pub trait Image {
    /// Store `bytes` at `at` (inside a segment that is writable at that moment).
    fn store(&mut self, at: u64, bytes: &[u8]);
    /// Read `out.len()` bytes at `at` (inside a mapped segment).
    fn load(&mut self, at: u64, out: &mut [u8]);
    /// Copy `len` bytes from `from` (a provider's segment) to `to` (the program's writable segment).
    fn copy(&mut self, to: u64, from: u64, len: u64);
    /// Call the IFUNC resolver at `resolver` and return its result.
    fn call(&mut self, resolver: u64) -> u64;
    /// Change the protection of `len` bytes at `at` (page multiples) to `prot`.
    #[allow(clippy::result_unit_err)]
    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()>;
    /// The run-time address of the TLS descriptor function for a block in the static area (the
    /// loader's `niji_machine_ld_tlsdesc_static`); `None` (the default): this image has
    /// none, and a TLS descriptor relocation is refused ([`RelocError::Tls`]).
    fn tlsdesc_static(&mut self) -> Option<u64> {
        None
    }
    /// The two words of a TLS descriptor for offset `offset` (the `DtpOff` value) in the block of
    /// module `module`, which has no static place (each thread gets it on demand): the
    /// loader's dynamic descriptor function and its argument. `None` (the default): this image
    /// has none, and the relocation is refused ([`RelocError::Tls`]).
    fn tlsdesc_dynamic(&mut self, module: u64, offset: u64) -> Option<[u64; 2]> {
        let _ = (module, offset);
        None
    }
    /// Object `i`'s handle and the run-time address of the lazy binding entry when this image binds
    /// it lazily: the words its GOT[1] and GOT[2] get when eligible `DT_JMPREL` `JUMP_SLOT` entries
    /// are deferred until first call. `None` (the default): every `JUMP_SLOT` is bound eagerly.
    fn lazy_words(&mut self, i: usize) -> Option<[u64; 2]> {
        let _ = i;
        None
    }
    /// Report a warning that does not stop the load: `parts` make one line. Nothing by default.
    fn warn(&mut self, _parts: &[&[u8]]) {}
    /// The program's COPY of object `k` of [`NOTED_COPIES`] (at version [`NOTED_COPY_VERSION`]) is
    /// at `to`. Nothing by default.
    fn noted_copy(&mut self, _k: usize, _to: u64) {}
    /// Whether symbol bindings in this image invoke [`Image::symbind`] (`false` by default).
    #[inline]
    fn audit_symbind(&self) -> bool {
        false
    }
    /// Notify auditors of a symbol binding from `ref_obj` to `(def_obj, def_sym_idx, def_sym)`
    /// with symbol name `sym_name` and resolved address `val`. Returns the (possibly redirected)
    /// target address. Default: returns `val` unchanged.
    #[allow(clippy::too_many_arguments, reason = "passes symbol binding metadata matching rtld-audit la_symbind64")]
    fn symbind(
        &mut self,
        ref_obj: usize,
        def_obj: usize,
        def_sym_idx: u32,
        def_sym: &crate::elf::Sym,
        sym_name: &[u8],
        val: u64,
        rela: &crate::elf::Rela,
    ) -> u64 {
        let _ = (ref_obj, def_obj, def_sym_idx, def_sym, sym_name, rela);
        val
    }
    /// Add `bias` to the 8-byte word at `at + 8 * k` for each set bit `k` of `bits`, each word in
    /// little-endian byte order when `little`, else big-endian: one RELR bitmap, every word of
    /// which the relocator checked lies in a writable segment of the object. By default each word
    /// is read ([`Image::load`]) and written ([`Image::store`]) in turn; an image of the running
    /// process may add in place (hot loop at dynamic start).
    fn add_bits(&mut self, at: u64, bits: u64, bias: u64, little: bool) {
        add_bits_by_word(self, at, bits, bias, little);
    }
}

/// [`Image::add_bits`] through [`Image::load`] and [`Image::store`], one word at a time: the
/// default, and the way for an image whose own method does not handle `little`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub fn add_bits_by_word<I: Image + ?Sized>(img: &mut I, at: u64, bits: u64, bias: u64, little: bool) {
    let mut rest = bits;
    while rest != 0 {
        let p = at.wrapping_add(u64::from(rest.trailing_zeros()).wrapping_mul(8));
        rest &= rest.wrapping_sub(1);
        let mut w = [0u8; 8];
        img.load(p, &mut w);
        let v = if little { u64::from_le_bytes(w) } else { u64::from_be_bytes(w) }.wrapping_add(bias);
        img.store(p, &if little { v.to_le_bytes() } else { v.to_be_bytes() });
    }
}

/// Why an object could not be relocated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocError<'a> {
    /// A relocation type the architecture's table does not handle (the raw `r_type`).
    Unsupported(u32),
    /// A TLS descriptor relocation (the raw `r_type`) in an image without a descriptor function
    /// ([`Image::tlsdesc_static`]).
    Tls(u32),
    /// A TLS relocation whose defining object has no TLS block (the field's offset).
    TlsModule(u64),
    /// An initial-exec (`TpOff`) relocation against a block that has no static place (a
    /// `dlopen`ed object without `DF_STATIC_TLS`; the field's offset).
    NoStaticPlace(u64),
    /// A text-field relocation in an object without `DT_TEXTREL` (design §6).
    TextRel(u32),
    /// A strong reference without a definition (the symbol's name).
    Undefined(&'a [u8]),
    /// The program's canonical PLT entry for a function (the symbol's name) whose definition is
    /// protected in an object marked `GNU_PROPERTY_1_NEEDED_INDIRECT_EXTERN_ACCESS`: that object takes
    /// its own address as the function's, so the two addresses would differ.
    IndirectExternAccess(&'a [u8]),
    /// A field outside the object's writable segments, or a copy source outside its provider.
    Outside(u64),
    /// The value does not fit the field.
    Overflow(u64),
    /// A `COPY` relocation outside the program, or one whose definition is the program's own.
    Copy(u64),
    /// The symbol tables are malformed.
    Lookup(LookupError),
    /// The relocation tables are malformed.
    Elf(ElfError),
    /// A protection change for a text-relocated object failed.
    Protect,
}

/// A relocation failure and the object (index into the load) it happened in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure<'a> {
    /// The object.
    pub obj: usize,
    /// What went wrong.
    pub error: RelocError<'a>,
}

impl<'a> RelocError<'a> {
    /// The diagnostic text (after `ld.so: <object>: `), without the symbol name of
    /// [`RelocError::Undefined`] and [`RelocError::IndirectExternAccess`] (the caller prints it after
    /// this text).
    pub fn message(self) -> &'static [u8] {
        match self {
            RelocError::Unsupported(_) => b"unsupported relocation type\n",
            RelocError::Tls(_) => b"TLS descriptor relocations are not available in this build\n",
            RelocError::TlsModule(_) => b"a thread-local storage relocation refers to an object without a TLS segment\n",
            RelocError::NoStaticPlace(_) => b"cannot allocate memory in static TLS block\n",
            RelocError::TextRel(_) => b"relocation of a text field in an object not marked DT_TEXTREL\n",
            RelocError::Undefined(_) => b"undefined symbol: ",
            RelocError::IndirectExternAccess(_) => b"the program's PLT address of a protected function of an object that needs indirect extern access: ",
            RelocError::Outside(_) => b"relocation outside the object's writable segments\n",
            RelocError::Overflow(_) => b"relocated value does not fit its field\n",
            RelocError::Copy(_) => b"COPY relocation outside the program or without a provider\n",
            RelocError::Lookup(LookupError::NoMemory) => crate::symbols::UNIQUE_NO_MEMORY,
            RelocError::Lookup(_) => b"malformed symbol tables\n",
            RelocError::Elf(_) => b"malformed relocation tables\n",
            RelocError::Protect => b"cannot change the protection of a text-relocated segment\n",
        }
    }
}

/// The page range \[start, end) covering link-time range \[from, from + len), in run-time addresses.
fn pages(bias: u64, from: u64, len: u64, page: u64) -> (u64, u64) {
    let mask = !page.wrapping_sub(1);
    let start = bias.wrapping_add(from) & mask;
    let end = bias.wrapping_add(from).wrapping_add(len).wrapping_add(page.wrapping_sub(1)) & mask;
    (start, end)
}

/// The `mmap` protection of a segment's `p_flags`.
fn prot_of(flags: u32) -> i32 {
    let bit = |f: u32, p: i32| if flags & f != 0 { p } else { 0 };
    bit(PF_R, PROT_READ) | bit(PF_W, PROT_WRITE) | bit(PF_X, PROT_EXEC)
}

/// Whether \[at, at + len) (link-time) lies inside one `PT_LOAD`'s memory, writable (or any, when
/// `any`).
fn inside(elf: &Elf<'_>, at: u64, len: u64, any: bool) -> bool {
    let Some(end) = at.checked_add(len) else { return false };
    elf.program_headers().any(|p| {
        p.p_type == pt::LOAD && (any || p.flags & PF_W != 0) && p.vaddr <= at && p.vaddr.checked_add(p.memsz).is_some_and(|e| end <= e)
    })
}

/// The most `PT_LOAD` ranges [`Loads`] holds; an object with more checks ranges through the table.
const LOADS_MAX: usize = 8;

/// The `PT_LOAD` ranges of one object (link-time start, end, writable), read once per relocation
/// pass so that the check every entry makes ([`Loads::inside`]) does not decode the program
/// header table again on every relocation. A
/// segment whose end overflows is left out: [`inside`] never accepts a range in one.
struct Loads {
    seg: [(u64, u64, bool); LOADS_MAX],
    n: usize,
    /// More `PT_LOAD`s than fit: [`Loads::inside`] walks the table as [`inside`] does.
    spill: bool,
    /// The segment the last accepted range lay in: tried first, as a table's entries run through
    /// one segment in turn.
    hit: core::cell::Cell<usize>,
}

impl Loads {
    fn of(elf: &Elf<'_>) -> Self {
        let mut l = Loads { seg: [(0, 0, false); LOADS_MAX], n: 0, spill: false, hit: core::cell::Cell::new(0) };
        for p in elf.program_headers().filter(|p| p.p_type == pt::LOAD) {
            let Some(end) = p.vaddr.checked_add(p.memsz) else { continue };
            match l.seg.get_mut(l.n) {
                Some(s) => *s = (p.vaddr, end, p.flags & PF_W != 0),
                None => l.spill = true,
            }
            l.n = l.n.saturating_add(1);
        }
        l
    }

    /// The words of the segment the last accepted range lay in, `(first, last)` start addresses
    /// (link-time), when that segment is writable (or any, when `any`); an empty window (`first >
    /// last`) otherwise. A word at `at` with `first <= at <= last` lies in a `PT_LOAD` [`inside`]
    /// accepts; any other answers only "not there", and [`Loads::inside`] then decides. Returned by
    /// value, so a pass keeps it in registers across its stores rather than reloading from the
    /// table on every `RELATIVE` entry.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn window(&self, any: bool) -> (u64, u64) {
        match self.seg.get(..self.n).and_then(|s| s.get(self.hit.get())) {
            Some(&(lo, hi, w)) if any || w => hi.checked_sub(8).map_or((1, 0), |last| (lo, last)),
            _ => (1, 0),
        }
    }

    /// [`inside`] for the object these ranges were read from.
    fn inside(&self, elf: &Elf<'_>, at: u64, len: u64, any: bool) -> bool {
        if self.spill {
            return inside(elf, at, len, any);
        }
        let Some(end) = at.checked_add(len) else { return false };
        let fits = |&(lo, hi, w): &(u64, u64, bool)| (any || w) && lo <= at && end <= hi;
        let segs = self.seg.get(..self.n).unwrap_or(&[]);
        if segs.get(self.hit.get()).is_some_and(fits) {
            return true;
        }
        match segs.iter().position(fits) {
            Some(k) => {
                self.hit.set(k);
                true
            }
            None => false,
        }
    }
}

/// Whether the object asks for text relocations.
fn textrel(d: &Dynamic<'_>) -> bool {
    d.get(dt::TEXTREL).is_some() || d.get(dt::FLAGS).is_some_and(|f| f & dt::DF_TEXTREL != 0)
}

/// What a symbol reference binds to.
#[derive(Clone, Copy, Debug)]
struct Target {
    /// S: the run-time value (the resolver's address for an IFUNC).
    s: u64,
    /// The definition is an `STT_GNU_IFUNC`: S is its resolver.
    ifunc: bool,
    /// The defining object (`None` for an undefined weak reference or symbol 0).
    obj: Option<usize>,
    /// The definition's size.
    size: u64,
}

/// One slot of a [`SymbolMemo`]: `[S, tag]`, all zero when empty. `tag`: bits 0-31 the pass that
/// wrote it (never 0), bits 32-62 the defining object plus one (0: none), bit 63 set for an IFUNC.
pub type MemoSlot = [u64; 2];

/// A symbol reference is answered from the memo only in an object with at least this many symbol
/// relocations, or more of them than symbols (so some symbol is named twice). Below it the memo's few
/// instructions per reference are not paid where duplicates are rare (D-27.96: C objects measured
/// have no duplicates and at most 874 symbol relocations; libpython 16,018 over 2,280 symbols).
pub const MEMO_MIN: usize = 1024;

/// Where a [`SymbolMemo`] keeps its slots: the loader maps them (it has no heap), a test lends a
/// vector. Asked only for an object that uses the memo ([`MEMO_MIN`]).
pub trait MemoRoom {
    /// At least `n` slots, or fewer (none) when there is no room: the memo then answers only
    /// the indices it has. A slot this pass did not write may hold anything an earlier pass of the
    /// same memo wrote; new room is all zero.
    fn slots(&mut self, n: usize) -> &mut [MemoSlot];
}

/// No room: every reference is looked up.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoRoom;

impl MemoRoom for NoRoom {
    fn slots(&mut self, _n: usize) -> &mut [MemoSlot] {
        &mut []
    }
}

/// The answers of one relocation pass by symbol index (D-27.96 (D)): within one
/// object's pass the scope, the requesting object and each index's name and version are fixed, so a
/// second reference to an index binds as the first did; it reads the slot instead of hashing the
/// name and walking the scope. Kept for every symbol reference but `COPY` (which looks past the
/// program). A slot holds what the lookup returned, so the answer is the lookup's; an IFUNC's
/// resolver still runs once per reference. Its tag names the pass that wrote it: one room serves
/// every object of a load with no clearing in between.
pub struct SymbolMemo<'m> {
    room: &'m mut dyn MemoRoom,
    /// The tag of the latest pass (0: none yet).
    pass: u32,
}

impl<'m> SymbolMemo<'m> {
    /// A memo whose slots come from `room`.
    pub fn new(room: &'m mut dyn MemoRoom) -> Self {
        SymbolMemo { room, pass: 0 }
    }

    /// The slots of a new pass over an object with `symbols` dynamic symbols, one the threshold
    /// ([`SymbolMemo::begin`]) admitted.
    #[cold]
    #[inline(never)]
    fn open(&mut self, symbols: usize) -> Answers<'_> {
        let slots = self.room.slots(symbols);
        let n = slots.len().min(symbols);
        let slots = slots.get_mut(..n).unwrap_or_default();
        self.pass = match self.pass.checked_add(1) {
            Some(p) => p,
            None => {
                // Every tag has been used: a slot of an earlier pass could carry this one's.
                slots.fill([0, 0]);
                1
            }
        };
        Answers { slots, pass: self.pass }
    }

    /// The answers of a new pass over object `i` of `set`, counting its symbols and its symbol
    /// relocations in `tables` (RELA, whose first `prefix` entries are `RELATIVE`, and `JMPREL`):
    /// none (every reference looked up) below [`MEMO_MIN`] unless the references outnumber the
    /// symbols; that test is inline, so an object below it never calls [`SymbolMemo::open`].
    #[inline]
    fn begin<A: Arch>(&mut self, set: &Objects<'_, '_>, i: usize, tables: [Option<&crate::elf::Relas<'_, A>>; 2], prefix: usize) -> Answers<'_> {
        let symbols = set.syms.get(i).and_then(|v| v.symtab().count()).map_or(0, |n| usize::try_from(n).unwrap_or(0));
        let [rela, jmprel] = tables.map(|t| t.map_or(0, crate::elf::Relas::entry_count));
        let refs = rela.saturating_sub(prefix).saturating_add(jmprel);
        if symbols == 0 || (refs < MEMO_MIN && refs <= symbols) {
            return Answers { slots: &mut [], pass: 0 };
        }
        self.open(symbols)
    }
}

/// One pass's view of a [`SymbolMemo`] (no slots: off).
struct Answers<'s> {
    slots: &'s mut [MemoSlot],
    pass: u32,
}

impl Answers<'_> {
    /// The answer this pass stored for symbol `sym`. Its `size` is 0: only `COPY` reads it, and
    /// `COPY` is never stored.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn get(&self, sym: u32) -> Option<Target> {
        let &[s, tag] = self.slots.get(usize::try_from(sym).ok()?)?;
        if tag & 0xffff_ffff != u64::from(self.pass) {
            return None;
        }
        let obj = (tag >> 32) & 0x7fff_ffff;
        Some(Target { s, ifunc: tag >> 63 != 0, obj: obj.checked_sub(1).and_then(|o| usize::try_from(o).ok()), size: 0 })
    }

    /// Stores `t`, the answer for symbol `sym` (nothing when the pass has no slot for it).
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn put(&mut self, sym: u32, t: &Target) {
        // The slot first: a pass without slots (most objects) stops at one compare.
        let Some(slot) = usize::try_from(sym).ok().and_then(|k| self.slots.get_mut(k)) else { return };
        let obj = match t.obj {
            None => 0,
            Some(o) => match u64::try_from(o).ok().and_then(|o| o.checked_add(1)).filter(|&o| o <= 0x7fff_ffff) {
                Some(o) => o,
                None => return,
            },
        };
        *slot = [t.s, u64::from(self.pass) | obj << 32 | u64::from(t.ifunc) << 63];
    }

    /// [`target`] of a reference other than `COPY`, through the memo.
    #[allow(clippy::too_many_arguments)]
    fn target<'a>(&mut self, set: &Objects<'_, 'a>, i: usize, sym: u32, unique: &mut dyn UniqueRegistry, memo: &VersionMemo) -> Result<Target, RelocError<'a>> {
        if self.slots.is_empty() {
            return target(set, i, sym, false, unique, memo);
        }
        if let Some(t) = self.get(sym) {
            return Ok(t);
        }
        let t = target(set, i, sym, false, unique, memo)?;
        self.put(sym, &t);
        Ok(t)
    }

    /// [`quick_target`] through the memo.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    // TIER(reloc::target): memoized wrapper around quick_target during pass-1 relocation.
    fn quick<'a>(&mut self, set: &Objects<'_, 'a>, i: usize, sym: u32, unique: &mut dyn UniqueRegistry, wants: &mut Wants) -> Option<Result<Target, RelocError<'a>>> {
        // Memo off (an object below the threshold): the lookup alone, as without the memo.
        if self.slots.is_empty() {
            return quick_target(set, i, sym, unique, wants);
        }
        if let Some(t) = self.get(sym) {
            return Some(Ok(t));
        }
        let t = quick_target(set, i, sym, unique, wants);
        if let Some(Ok(t)) = &t {
            self.put(sym, t);
        }
        t
    }
}

/// The run-time value of definition `st` in object `o`.
fn value_of(set: &Objects<'_, '_>, o: usize, st: &crate::elf::Sym) -> u64 {
    // A TLS symbol's value is an offset in its module's block: the load bias does not move it.
    let bias = if st.shndx == SHN_ABS || st.kind() == STT_TLS { 0 } else { set.objs.get(o).map_or(0, |x| x.bias) };
    bias.wrapping_add(st.value)
}

/// `GNU_PROPERTY_1_NEEDED` (Linux extensions to the gABI, "Program Properties": a 32-bit property
/// whose bits are OR-ed across inputs) and its bit `GNU_PROPERTY_1_NEEDED_INDIRECT_EXTERN_ACCESS`: the
/// object reaches external symbols only indirectly, so its protected functions' addresses are its own.
const GNU_PROPERTY_1_NEEDED: u32 = 0xb000_8000;
const NEEDED_INDIRECT_EXTERN_ACCESS: u32 = 1;

/// Whether `elf` is marked `GNU_PROPERTY_1_NEEDED_INDIRECT_EXTERN_ACCESS` (no or malformed notes:
/// not marked).
pub fn needs_indirect_extern_access<A: Arch>(elf: &Elf<'_>) -> bool {
    let Some(ph) = elf.find(pt::GNU_PROPERTY) else { return false };
    let Ok(notes) = elf.notes(&ph) else { return false };
    let word = |d: &[u8]| {
        let b: [u8; 4] = d.get(..4)?.try_into().ok()?;
        Some(if A::EI_DATA == ELFDATA2LSB { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    };
    notes
        .map_while(Result::ok)
        .flat_map(|n| n.properties().map_while(Result::ok))
        .any(|p| p.pr_type == GNU_PROPERTY_1_NEEDED && word(p.data).is_some_and(|w| w & NEEDED_INDIRECT_EXTERN_ACCESS != 0))
}

/// The program's `JUMP_SLOT` `sym` of a canonical PLT entry bound to `t`, a protected definition in
/// another object: that object's own references to the function bind its own address, not the
/// entry. Refused when the object is marked as needing indirect extern access (it was built on the
/// promise that no program takes the function's address directly); otherwise a warning, and the
/// load goes on.
#[cold]
#[inline(never)]
fn protected_canonical<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, i: usize, sym: u32, t: Target, img: &mut I) -> Result<(), RelocError<'a>> {
    let me = set.syms.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let st = me.symtab().get(sym).map_err(RelocError::Elf)?;
    let name = me.dynamic().string(u64::from(st.name)).map_err(RelocError::Elf)?;
    let Some(def) = t.obj.and_then(|d| set.objs.get(d)) else { return Ok(()) };
    if needs_indirect_extern_access::<A>(def.elf()) {
        return Err(RelocError::IndirectExternAccess(name));
    }
    let prog = set.objs.get(i).map_or(&b""[..], |o| o.name);
    img.warn(&[prog, b": warning: the program's address of protected function `", name, b"' differs from its address in ", def.name, b"\n"]);
    Ok(())
}

/// The `JUMP_SLOT`s of object `i` after its plain pass `before` ([`pass1`], or the deferred loop
/// of [`relocate_deferred`] when `deferred`), when the program has canonical PLT entries
/// ([`Object::has_canonical_plt`]): the plain lookup binds a slot of such a function to the
/// program's entry, which is itself the slot's caller (gABI "Symbol Values"), so [`slot`] binds it
/// again. Only this one test is added to the plain path; the rest stays out of it. Whether any
/// entry was deferred.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "a cold helper given the relocation pass's state")]
fn canonical_slots<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>, i: usize, before: Result<bool, RelocError<'a>>, deferred: bool, text: bool,
    lazy_relro: LazyRelro, img: &mut I, unique: &mut dyn UniqueRegistry,
) -> Result<bool, RelocError<'a>> {
    let mut any = before?;
    let o = set.objs.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let obj_loads = Loads::of(o.elf());
    // Where a field can point after the plain pass to hold a canonical entry: the program's span
    // (lowest to highest `PT_LOAD` address, run time), read once here, not once per slot.
    let prog = set.objs.first().ok_or(RelocError::Lookup(LookupError::NoObject(0)))?;
    let loads = || prog.elf().program_headers().filter(|p| p.p_type == pt::LOAD);
    let lo = loads().map(|p| p.vaddr).min().unwrap_or(0);
    let hi = loads().filter_map(|p| p.vaddr.checked_add(p.memsz)).max().unwrap_or(0);
    let span = (prog.bias.wrapping_add(lo), hi.saturating_sub(lo));
    // The RELA table's `DT_RELACOUNT` prefix holds only `RELATIVE` entries: no `JUMP_SLOT` there.
    let prefix = usize::try_from(o.dynm.get(dt::RELACOUNT).unwrap_or(0)).unwrap_or(usize::MAX);
    for (k, (table, skip)) in [(o.dynm.rela::<A>(), prefix), (o.dynm.jmprel::<A>(), 0)].into_iter().enumerate() {
        // `Skip` reaches `Relas::nth`, which jumps over the prefix (a `flatten` would decode it).
        let Some(table) = table.map_err(RelocError::Elf)? else { continue };
        let skip_lazy = if k == 1 { lazy_relro } else { LazyRelro::Eager };
        for r in table.skip(skip) {
            if r.kind == RelocKind::JumpSlot {
                if let LazyRelro::Lazy(relro) = skip_lazy
                    && lazy_writable_with(o, &obj_loads, relro, r.offset, 8)
                {
                    continue;
                }
                any |= slot::<A, I>(set, i, o, &r, span, deferred, text, img, unique)?;
            }
        }
    }
    Ok(any)
}

/// The definition `JUMP_SLOT` symbol `sym` of object `i` binds when the plain lookup answered with
/// the program's canonical PLT entry (the only undefined symbol a lookup returns): the lookup again
/// without the program. `None` when the plain answer stands. With the target, whether it is the
/// protected definition, in another object, of the program's own canonical entry
/// ([`protected_canonical`]).
fn slot_target<'a>(
    set: &Objects<'_, 'a>,
    i: usize,
    sym: u32,
    unique: &mut dyn UniqueRegistry,
) -> Result<Option<(Target, bool, Option<SymAudit<'a>>)>, RelocError<'a>> {
    let me = set.syms.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let st = me.symtab().get(sym).map_err(RelocError::Elf)?;
    if sym == 0 || (st.shndx != SHN_UNDEF && (st.bind() == STB_LOCAL || st.visibility() != STV_DEFAULT)) {
        return Ok(None);
    }
    let name = me.dynamic().string(u64::from(st.name)).map_err(RelocError::Elf)?;
    let req = Request::new(name, me.reference_want(sym).map_err(RelocError::Lookup)?);
    let mut scope = Scope::global(set.global);
    let mut again = false;
    loop {
        match symbols::resolve(set.syms, scope, &req, st.bind() == STB_WEAK, unique) {
            Ok(Binding::Defined(Found { obj, def })) if !again && def.st.shndx == SHN_UNDEF => {
                scope = scope.excluding(obj);
                again = true;
            }
            _ if !again => return Ok(None),
            Ok(Binding::Defined(f @ Found { obj, def })) => {
                unique.bound(i, &f);
                let protected = obj != i && def.st.visibility() == STV_PROTECTED && me.has_canonical_plt() && symbols::canonical_plt(&st);
                let audit = Some(SymAudit { def_obj: obj, def_sym_idx: def.sym, def_sym: def.st, sym_name: name });
                let t = Target {
                    s: value_of(set, obj, &def.st),
                    ifunc: def.st.kind() == STT_GNU_IFUNC,
                    obj: Some(obj),
                    size: def.st.size,
                };
                return Ok(Some((t, protected, audit)));
            }
            Ok(Binding::WeakUndefined) => {
                return Ok(Some((Target { s: 0, ifunc: false, obj: None, size: 0 }, false, None)));
            }
            Err(LookupError::Undefined) => return Err(RelocError::Undefined(name)),
            Err(e) => return Err(RelocError::Lookup(e)),
        }
    }
}

/// `JUMP_SLOT` `r` of object `i` in pass `deferred` after the plain pass: only a field that points
/// into the program can hold a canonical entry, so any other is left as written; else bound by
/// [`slot_target`] and written (or the IFUNC entry deferred) as [`one`] does for its symbol entries.
#[allow(clippy::too_many_arguments)]
fn slot<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, i: usize, o: &Obj<'a>, r: &Rela, span: (u64, u64), deferred: bool, text: bool, img: &mut I, unique: &mut dyn UniqueRegistry) -> Result<bool, RelocError<'a>> {
    let p = o.bias.wrapping_add(r.offset);
    let mut w = [0u8; 8];
    img.load(p, &mut w);
    let v = if A::EI_DATA == ELFDATA2LSB { u64::from_le_bytes(w) } else { u64::from_be_bytes(w) };
    if v.wrapping_sub(span.0) >= span.1 {
        return Ok(false);
    }
    let Some((t, protected, sym_audit)) = slot_target(set, i, r.sym, unique)? else { return Ok(false) };
    if protected && !deferred {
        protected_canonical::<A, I>(set, i, r.sym, t, img)?;
    }
    let put = |img: &mut I, s: u64, any: bool| -> Result<(), RelocError<'a>> {
        let f = match A::apply(r.kind, Operands { s, a: r.addend, b: o.bias, p }) {
            Ok(f) => f,
            Err(ApplyError::Overflow) => return Err(RelocError::Overflow(r.offset)),
            Err(ApplyError::NoArithmetic) => return Err(RelocError::Unsupported(r.r_type)),
        };
        let Some(f) = f else { return Ok(()) };
        let w = usize::from(f.width);
        if !inside(o.elf(), r.offset, u64::from(f.width), any) {
            return Err(RelocError::Outside(r.offset));
        }
        let (le, be) = (f.value.to_le_bytes(), f.value.to_be_bytes());
        let bytes = if A::EI_DATA == ELFDATA2LSB { le.get(..w) } else { be.get(8usize.saturating_sub(w)..) };
        img.store(p, bytes.ok_or(RelocError::Overflow(r.offset))?);
        Ok(())
    };
    let audit = img.audit_symbind();
    match (t.ifunc, deferred) {
        (false, false) => {
            let s = match sym_audit.filter(|_| audit) {
                Some(a) => img.symbind(i, a.def_obj, a.def_sym_idx, &a.def_sym, a.sym_name, t.s, r),
                None => t.s,
            };
            put(img, s, text).map(|()| false)
        }
        (false, true) => Ok(false),
        (true, false) => inside(o.elf(), r.offset, 8, false).then_some(true).ok_or(RelocError::Outside(r.offset)),
        (true, true) => {
            let s = img.call(t.s);
            let s = match sym_audit.filter(|_| audit) {
                Some(a) => img.symbind(i, a.def_obj, a.def_sym_idx, &a.def_sym, a.sym_name, s, r),
                None => s,
            };
            put(img, s, false).map(|()| true)
        }
    }
}

/// Metadata of a resolved symbol definition passed to [`Image::symbind`] when auditing is active.
#[derive(Clone, Copy, Debug)]
struct SymAudit<'a> {
    def_obj: usize,
    def_sym_idx: u32,
    def_sym: crate::elf::Sym,
    sym_name: &'a [u8],
}

/// [`target`] returning definition metadata for `la_symbind64`. Cold: only invoked while auditing.
#[cold]
#[inline(never)]
fn target_audited<'a>(
    set: &Objects<'_, 'a>,
    i: usize,
    sym: u32,
    copy: bool,
    unique: &mut dyn UniqueRegistry,
    memo: &VersionMemo,
) -> Result<(Target, Option<SymAudit<'a>>), RelocError<'a>> {
    if sym == 0 {
        return Ok((Target { s: 0, ifunc: false, obj: None, size: 0 }, None));
    }
    let me = set.syms.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let st = me.symtab().get(sym).map_err(RelocError::Elf)?;
    let dynm = set.objs.get(i).map(|o| o.dynm).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    if !copy && st.shndx != SHN_UNDEF && (st.bind() == STB_LOCAL || st.visibility() != STV_DEFAULT) {
        let name = dynm.string(u64::from(st.name)).map_err(RelocError::Elf)?;
        let t = Target { s: value_of(set, i, &st), ifunc: st.kind() == STT_GNU_IFUNC, obj: Some(i), size: st.size };
        return Ok((t, Some(SymAudit { def_obj: i, def_sym_idx: sym, def_sym: st, sym_name: name })));
    }
    let (name, gnu) = dynm.hashed_string(st.name).map_err(RelocError::Elf)?;
    let (want, origin) = me.reference_want_origin(sym, memo).map_err(RelocError::Lookup)?;
    let mut scope = Scope::global(set.global);
    if copy {
        scope = scope.excluding(0);
    }
    match symbols::resolve(set.syms, scope, &Request::of_table(name, gnu, want, origin).with_memo(memo), st.bind() == STB_WEAK, unique) {
        Ok(Binding::Defined(f @ Found { obj, def })) => {
            unique.bound(i, &f);
            let t = Target {
                s: value_of(set, obj, &def.st),
                ifunc: def.st.kind() == STT_GNU_IFUNC,
                obj: Some(obj),
                size: def.st.size,
            };
            Ok((t, Some(SymAudit { def_obj: obj, def_sym_idx: def.sym, def_sym: def.st, sym_name: name })))
        }
        Ok(Binding::WeakUndefined) => Ok((Target { s: 0, ifunc: false, obj: None, size: 0 }, None)),
        Err(LookupError::Undefined) => Err(RelocError::Undefined(name)),
        Err(e) => Err(RelocError::Lookup(e)),
    }
}

/// [`one`] with `la_symbind64` interception for symbol-binding relocations. Cold: only invoked
/// while an audit module is active.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "cold audited counterpart of one() taking relocation pass state")]
fn one_audited<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>,
    i: usize,
    loads: &Loads,
    r: &Rela,
    deferred: bool,
    text: bool,
    img: &mut I,
    unique: &mut dyn UniqueRegistry,
    memo: &VersionMemo,
    answers: &mut Answers<'_>,
) -> Result<bool, RelocError<'a>> {
    let o = set.objs.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    match r.kind {
        RelocKind::Abs64 | RelocKind::GlobDat | RelocKind::JumpSlot | RelocKind::TextRel { .. } => {
            if matches!(r.kind, RelocKind::TextRel { .. }) && !text {
                return Err(RelocError::TextRel(r.r_type));
            }
            let (t, sym_audit) = target_audited(set, i, r.sym, false, unique, memo)?;
            match (t.ifunc, deferred) {
                (false, false) => {
                    let s = match sym_audit {
                        Some(a) => img.symbind(i, a.def_obj, a.def_sym_idx, &a.def_sym, a.sym_name, t.s, r),
                        None => t.s,
                    };
                    put::<A, I>(img, loads, o, r, field::<A>(r.kind, s, o.bias, r)?, text).map(|()| false)
                }
                (false, true) => Ok(false),
                (true, false) => loads.inside(o.elf(), r.offset, 8, false).then_some(true).ok_or(RelocError::Outside(r.offset)),
                (true, true) => {
                    let s = img.call(t.s);
                    let s = match sym_audit {
                        Some(a) => img.symbind(i, a.def_obj, a.def_sym_idx, &a.def_sym, a.sym_name, s, r),
                        None => s,
                    };
                    put::<A, I>(img, loads, o, r, field::<A>(r.kind, s, o.bias, r)?, false).map(|()| true)
                }
            }
        }
        _ => one::<A, I>(set, i, loads, r, deferred, text, img, unique, memo, answers),
    }
}

/// Audited variant of [`pass1_entries`] that invokes `la_symbind64` on every symbol binding.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "cold audited counterpart of pass1_entries")]
fn pass1_entries_audited<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>, i: usize, o: &Obj<'a>, loads: &Loads, text: bool, img: &mut I,
    unique: &mut dyn UniqueRegistry, tables: [Result<Option<crate::elf::Relas<'a, A>>, crate::elf::ElfError>; 2],
    prefix: usize,
) -> Result<bool, RelocError<'a>> {
    let mut deferred = false;
    let vmemo = VersionMemo::default();
    let mut answers = Answers { slots: &mut [], pass: 0 };
    for (k, table) in tables.into_iter().enumerate() {
        let Some(mut rs) = table.map_err(RelocError::Elf)? else { continue };
        if k == 0 && prefix != 0 {
            let mut window = loads.window(text);
            rs.relative_prefix(prefix, |at, a| relative::<A, I>(img, loads, o, &mut window, at, a, text))?;
        }
        for r in rs {
            if r.kind == RelocKind::Relative {
                put::<A, I>(img, loads, o, &r, field::<A>(r.kind, 0, o.bias, &r)?, text)?;
                continue;
            }
            deferred |= one_audited::<A, I>(set, i, loads, &r, false, text, img, unique, &vmemo, &mut answers)?;
        }
    }
    Ok(deferred)
}

/// Resolve symbol `sym` of object `i`. A defined local, or a defined symbol whose visibility is not
/// default, binds in its own object; every other reference is looked up in the global scope (without
/// the program for a `COPY`).
fn target<'a>(set: &Objects<'_, 'a>, i: usize, sym: u32, copy: bool, unique: &mut dyn UniqueRegistry, memo: &VersionMemo) -> Result<Target, RelocError<'a>> {
    if sym == 0 {
        return Ok(Target { s: 0, ifunc: false, obj: None, size: 0 });
    }
    let me = set.syms.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let st = me.symtab().get(sym).map_err(RelocError::Elf)?;
    if !copy && st.shndx != SHN_UNDEF && (st.bind() == STB_LOCAL || st.visibility() != STV_DEFAULT) {
        return Ok(Target { s: value_of(set, i, &st), ifunc: st.kind() == STT_GNU_IFUNC, obj: Some(i), size: st.size });
    }
    let dynm = set.objs.get(i).map(|o| o.dynm).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    // The name's end and its hash in one pass.
    let (name, gnu) = dynm.hashed_string(st.name).map_err(RelocError::Elf)?;
    let (want, origin) = me.reference_want_origin(sym, memo).map_err(RelocError::Lookup)?;
    let mut scope = Scope::global(set.global);
    if copy {
        scope = scope.excluding(0);
    }
    match symbols::resolve(set.syms, scope, &Request::of_table(name, gnu, want, origin).with_memo(memo), st.bind() == STB_WEAK, unique) {
        Ok(Binding::Defined(f @ Found { obj, def })) => {
            unique.bound(i, &f);
            Ok(Target { s: value_of(set, obj, &def.st), ifunc: def.st.kind() == STT_GNU_IFUNC, obj: Some(obj), size: def.st.size })
        }
        Ok(Binding::WeakUndefined) => Ok(Target { s: 0, ifunc: false, obj: None, size: 0 }),
        Err(LookupError::Undefined) => Err(RelocError::Undefined(name)),
        Err(e) => Err(RelocError::Lookup(e)),
    }
}

/// The `versym` indices a [`Wants`] table covers; a reference with a higher one takes the exact path.
const WANTS: usize = 64;

/// The versions object `i`'s references name, for the quick path of its relocation pass.
/// For index `k`, `ent[k]` holds the definition known to have the version
/// ([`symbols::quick_id`]; 0 until one is found) and the name's place in the object's string table
/// (`offset << 8 | length`; 0: unknown, the exact path answers). Filled at the pass's first versioned
/// reference by one walk of the object's requirements and then of its own definitions where no
/// requirement has the index (a reference's version is a requirement's first, as
/// [`Object::reference_want`] finds it). An own definition's entry knows its definition at once; a
/// requirement's learns it from the first definition whose version name matched (names are compared
/// until then), so a version check is then one integer compare. 512 bytes on the pass's stack.
struct Wants {
    filled: bool,
    ent: [(u32, u32); WANTS],
}

impl Wants {
    fn new() -> Self {
        Wants { filled: false, ent: [(0, 0); WANTS] }
    }
}

/// Fills [`Wants`] `w` of lookup view `me` (entry `i` of the list) from the tables the exact path's
/// [`Object::reference_want_origin`] reads. A malformed version table leaves every entry unknown (the
/// exact path then reports it).
#[cold]
#[inline(never)]
fn fill_wants(me: &Object<'_>, i: usize, w: &mut Wants) {
    w.filled = true;
    let d = me.dynamic();
    let Some(tab) = d.strtab() else { return };
    let base = tab.as_ptr().addr();
    let place = |name: &[u8]| -> u32 {
        let off = name.as_ptr().addr().wrapping_sub(base);
        let inside = off.checked_add(name.len()).is_some_and(|end| end <= tab.len());
        match (u32::try_from(off), u8::try_from(name.len())) {
            (Ok(off @ 0..0x0100_0000), Ok(len @ 1..)) if inside => off.wrapping_shl(8) | u32::from(len),
            _ => 0,
        }
    };
    // The first table entry with an index decides it, as the exact walks find it. A definition's
    // entry knows its definition (`quick_id`); a requirement's learns it at the first match.
    let decide = |t: &mut ([(u32, u32); WANTS], u64), k: u16, def: bool, name: Option<&[u8]>| {
        let bit = 1u64.checked_shl(u32::from(k)).unwrap_or(0);
        if bit != 0 && t.1 & bit == 0 {
            t.1 |= bit;
            if let Some(slot) = t.0.get_mut(usize::from(k)) {
                *slot = match name {
                    Some(n) => (if def { symbols::quick_id(i, k).unwrap_or(0) } else { 0 }, place(n)),
                    None => (0, 0),
                };
            }
        }
    };
    // Read the names as fixed records when that walk meets no error;
    // otherwise the iterators below decide, from a clean table.
    if let Some(v) = me.versions() {
        let mut t = ([(0u32, 0u32); WANTS], 0u64);
        if v.each_name(&d, |k, def, name| decide(&mut t, k, def, name)).is_some() {
            w.ent = t.0;
            return;
        }
    }
    let mut t = ([(0u32, 0u32); WANTS], 0u64);
    match d.verneed() {
        Ok(Some(needs)) => {
            for vn in needs {
                let Ok(vn) = vn else { return };
                for a in vn.auxes() {
                    let Ok(a) = a else { return };
                    decide(&mut t, a.other & !VERSYM_HIDDEN, false, Some(a.name));
                }
            }
        }
        Ok(None) => {}
        Err(_) => return,
    }
    match d.verdef() {
        Ok(Some(defs)) => {
            for d in defs {
                let Ok(d) = d else { return };
                match d.names().next() {
                    Some(Ok(a)) => decide(&mut t, d.ndx & !VERSYM_HIDDEN, true, Some(a.name)),
                    Some(Err(_)) => return,
                    None => decide(&mut t, d.ndx & !VERSYM_HIDDEN, true, None),
                }
            }
        }
        Ok(None) => {}
        Err(_) => return,
    }
    w.ent = t.0;
}

/// [`target`] of a `GLOB_DAT`, `JUMP_SLOT` or `64` reference over the tables `Object::build`
/// validated: the same target, or `None` when the exact path must decide
/// (symbol 0, an entry the validation does not cover, a version the [`Wants`] table does not know, an
/// object in scope that is not validated, a unique definition under a registry that records one, a
/// canonical PLT entry). One pass over the global scope: per object a Bloom test, per candidate
/// integer compares; a version is checked by index once its definition is known.
#[inline]
// TIER(reloc::target): single-pass validated GNU-hash symbol lookup fronting exact target().
fn quick_target<'a>(set: &Objects<'_, 'a>, i: usize, sym: u32, unique: &mut dyn UniqueRegistry, wants: &mut Wants) -> Option<Result<Target, RelocError<'a>>> {
    let me = set.syms.get(i)?;
    let st = me.quick_symbol(sym)?;
    if st.shndx != SHN_UNDEF && (st.bind() == STB_LOCAL || st.visibility() != STV_DEFAULT) {
        return Some(Ok(Target { s: value_of(set, i, &st), ifunc: st.kind() == STT_GNU_IFUNC, obj: Some(i), size: st.size }));
    }
    // The name as `target` reads it, the version as `Object::reference_want_origin` does.
    let (name, gnu) = set.objs.get(i)?.dynm.hashed_string(st.name).ok()?;
    let index = me.quick_version(sym)?;
    let want = if index <= VER_NDX_GLOBAL {
        Quick::Oldest
    } else {
        if !wants.filled {
            fill_wants(me, i, wants);
        }
        let &(id, at) = wants.ent.get(usize::from(index))?;
        let off = usize::try_from(at.wrapping_shr(8)).ok()?;
        let len = usize::try_from(at & 0xff).ok().filter(|&n| n != 0)?;
        Quick::Version { id, name: me.dynamic().strtab()?.get(off..off.checked_add(len)?)? }
    };
    let mut found = None;
    for &o in set.global {
        match set.syms.get(o)?.quick_lookup(o, name, gnu, want) {
            Probe::Miss => {}
            Probe::Hit(def) => {
                found = Some(Found { obj: o, def });
                break;
            }
            Probe::Slow => return None,
        }
    }
    let Some(f) = found else {
        return Some(if st.bind() == STB_WEAK { Ok(Target { s: 0, ifunc: false, obj: None, size: 0 }) } else { Err(RelocError::Undefined(name)) });
    };
    // A unique definition: by scope order alone under `ScopeOrder`, once the exact walk would find
    // its version's name (the registry's key) without an error; else the exact walk and its registry.
    if f.def.st.bind() == STB_GNU_UNIQUE && !(unique.scope_ordered() && set.syms.get(f.obj)?.unique_version_ok(f.def.version)) {
        return None;
    }
    if matches!(want, Quick::Version { id: 0, .. }) && f.def.version > VER_NDX_GLOBAL {
        // Found by its version's name: the next reference to this version compares the index.
        if let (Some(e), Some(id)) = (wants.ent.get_mut(usize::from(index)), symbols::quick_id(f.obj, f.def.version)) {
            e.0 = id;
        }
    }
    unique.bound(i, &f);
    Some(Ok(Target { s: value_of(set, f.obj, &f.def.st), ifunc: f.def.st.kind() == STT_GNU_IFUNC, obj: Some(f.obj), size: f.def.st.size }))
}

/// Whether `kind` is a symbol reference the quick path ([`quick_target`]) binds.
#[allow(clippy::inline_always)]
#[inline(always)]
// TIER(reloc::quick_target): selects relocation kinds eligible for quick_target binding.
fn quick_kind(kind: RelocKind) -> bool {
    matches!(kind, RelocKind::GlobDat | RelocKind::JumpSlot | RelocKind::Abs64)
}

/// The field `r` (of an object loaded at `bias`) gives for symbol value `s`, as type `kind`.
// Inlined into each pass: one call per relocation otherwise.
#[allow(clippy::inline_always)]
#[inline(always)]
fn field<'a, A: Arch>(kind: RelocKind, s: u64, bias: u64, r: &Rela) -> Result<Option<crate::arch::Field>, RelocError<'a>> {
    match A::apply(kind, Operands { s, a: r.addend, b: bias, p: bias.wrapping_add(r.offset) }) {
        Ok(f) => Ok(f),
        Err(ApplyError::Overflow) => Err(RelocError::Overflow(r.offset)),
        Err(ApplyError::NoArithmetic) => Err(RelocError::Unsupported(r.r_type)),
    }
}

/// Stores field `f` at `r`'s place in object `o`, which must lie in one of its writable segments
/// (any segment when `any`). A whole word is stored as one fixed-size write.
#[allow(clippy::inline_always)]
#[inline(always)]
fn put<'a, A: Arch, I: Image>(img: &mut I, loads: &Loads, o: &Obj<'a>, r: &Rela, f: Option<crate::arch::Field>, any: bool) -> Result<(), RelocError<'a>> {
    let Some(f) = f else { return Ok(()) };
    if !loads.inside(o.elf(), r.offset, u64::from(f.width), any) {
        return Err(RelocError::Outside(r.offset));
    }
    let p = o.bias.wrapping_add(r.offset);
    let (le, be) = (f.value.to_le_bytes(), f.value.to_be_bytes());
    let word = if A::EI_DATA == ELFDATA2LSB { le } else { be };
    let w = usize::from(f.width);
    if w == 8 {
        img.store(p, &word);
        return Ok(());
    }
    let bytes = if A::EI_DATA == ELFDATA2LSB { le.get(..w) } else { be.get(8usize.saturating_sub(w)..) };
    img.store(p, bytes.ok_or(RelocError::Overflow(r.offset))?);
    Ok(())
}

/// The objects whose COPY in the program the loader notes for the C library ([`Image::noted_copy`]):
/// the six legacy ctype pointers `setlocale` moves with the global `LC_CTYPE` (D-5.13). An old
/// binary's COPY of one is the object every reference binds to, so it is the one to write; the
/// note spares the C library six lookups on its first such `setlocale`. The order is
/// `xtask/src/compat_objects.rs`' `CTYPE_STORE_ORDER`.
pub const NOTED_COPIES: [&[u8]; 6] = [b"__ctype_b", b"__ctype_tolower", b"__ctype_toupper", b"__ctype32_b", b"__ctype32_tolower", b"__ctype32_toupper"];
/// The version a reference names for its COPY to be noted: the objects' only one.
pub const NOTED_COPY_VERSION: &[u8] = b"GLIBC_2.2.5";

/// The index in [`NOTED_COPIES`] of a COPY relocation's symbol `sym` (name at `name` in `o`'s string
/// table, reference of lookup view `me`) when its reference names [`NOTED_COPY_VERSION`]; `None` for
/// any other COPY (a malformed name or version table included: the relocation itself was resolved).
/// A program's other COPY relocations (`stdout`, `optarg`, ...) are refused at the shared prefix,
/// without finding the name's end.
fn noted_copy(o: &Obj<'_>, me: &Object<'_>, name: u32, sym: u32, memo: &VersionMemo) -> Option<usize> {
    let rest = o.dynm.strtab()?.get(usize::try_from(name).ok()?..)?;
    if !rest.starts_with(b"__ctype") {
        return None;
    }
    let k = NOTED_COPIES.iter().position(|n| rest.get(..n.len()) == Some(*n) && rest.get(n.len()) == Some(&0))?;
    matches!(me.reference_want_origin(sym, memo), Ok((symbols::Want::Reference(v), _)) if v == NOTED_COPY_VERSION).then_some(k)
}

/// Whether object `o` may be bound lazily: none of `DF_BIND_NOW` in `DT_FLAGS`, `DF_1_NOW` in
/// `DT_FLAGS_1`, and `DT_BIND_NOW` asks for every reference at load. `DT_FLAGS` is checked first
/// because `Dynamic` caches it in an O(1) slot, rejecting `-z now` objects without scanning
/// `PT_DYNAMIC`.
#[must_use]
pub fn binds_lazily(o: &Obj<'_>) -> bool {
    use crate::dlopen::{DF_1_NOW, DF_BIND_NOW, DT_BIND_NOW, DT_FLAGS_1};
    o.dynm.get(dt::FLAGS).is_none_or(|f| f & DF_BIND_NOW == 0)
        && o.dynm.get(DT_FLAGS_1).is_none_or(|f| f & DF_1_NOW == 0)
        && o.dynm.get(DT_BIND_NOW).is_none()
}

/// Link-time `[vaddr, vaddr + memsz)` of `o`'s `PT_GNU_RELRO` segment, if present.
fn relro_bounds(o: &Obj<'_>) -> Option<(u64, u64)> {
    o.elf().find(pt::GNU_RELRO).map(|r| (r.vaddr, r.vaddr.saturating_add(r.memsz)))
}

/// Whether the `len` bytes at link-time address `at` of `o` lie in one of its writable segments,
/// are 8-aligned at run time, and lie outside `relro` (`PT_GNU_RELRO`): a word the lazy binding
/// entry may still write after the RELRO pages are protected.
fn lazy_writable_with(o: &Obj<'_>, loads: &Loads, relro: Option<(u64, u64)>, at: u64, len: u64) -> bool {
    let end = at.checked_add(len);
    let in_relro = relro.is_some_and(|(lo, hi)| end.is_some_and(|e| e > lo && at < hi));
    o.bias.is_multiple_of(8) && at.is_multiple_of(8) && !in_relro && loads.inside(o.elf(), at, len, false)
}

/// [`lazy_writable_with`] reading `o`'s `PT_GNU_RELRO` segment.
fn lazy_writable(o: &Obj<'_>, loads: &Loads, at: u64, len: u64) -> bool {
    lazy_writable_with(o, loads, relro_bounds(o), at, len)
}

/// Whether `DT_JMPREL` `JUMP_SLOT`s were deferred lazily, carrying the object's `PT_GNU_RELRO`
/// bounds when lazy.
#[derive(Clone, Copy)]
enum LazyRelro {
    Eager,
    Lazy(Option<(u64, u64)>),
}

/// Lazy `DT_JMPREL` setup for one object: `GOT[1]` link-time address, `[handle, entry]`, and
/// `PT_GNU_RELRO` bounds.
#[derive(Clone, Copy)]
struct LazyJmprel {
    got: u64,
    words: [u64; 2],
    relro: Option<(u64, u64)>,
}

/// Lazy `DT_JMPREL` setup for object `o` (index `i`) when the object allows lazy binding, the
/// image provides lazy words, and `GOT[1..2]` lies in a writable segment.
fn lazy_jmprel_config<I: Image>(o: &Obj<'_>, i: usize, loads: &Loads, img: &mut I) -> Option<LazyJmprel> {
    if !binds_lazily(o) {
        return None;
    }
    let words = img.lazy_words(i)?;
    let got = o.dynm.get(dt::PLTGOT)?.checked_add(8)?;
    if !loads.inside(o.elf(), got, 16, false) {
        return None;
    }
    Some(LazyJmprel { got, words, relro: relro_bounds(o) })
}

/// The run-time address of `JUMP_SLOT` entry `index` of `o`'s `DT_JMPREL` table and its symbol
/// index, for the lazy binding entry: `None` unless the entry exists, is a `JUMP_SLOT` and its word
/// is one the entry may write ([`lazy_writable`]). The index comes from the object's own PLT.
#[must_use]
pub fn lazy_slot<A: Arch>(o: &Obj<'_>, index: u64) -> Option<(u64, u32)> {
    let r = o.dynm.jmprel::<A>().ok()??.nth(usize::try_from(index).ok()?)?;
    let loads = Loads::of(o.elf());
    let ok = r.kind == RelocKind::JumpSlot && lazy_writable(o, &loads, r.offset, 8);
    ok.then(|| (o.bias.wrapping_add(r.offset), r.sym))
}

/// One relocation of object `i` in pass `deferred` (false: everything but the deferred entries;
/// true: only them). Returns whether the entry is deferred (pass 1) or was applied (pass 2).
#[allow(clippy::too_many_arguments)]
fn one<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, i: usize, loads: &Loads, r: &Rela, deferred: bool, text: bool, img: &mut I, unique: &mut dyn UniqueRegistry, memo: &VersionMemo, answers: &mut Answers<'_>) -> Result<bool, RelocError<'a>> {
    let o = set.objs.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let p = o.bias.wrapping_add(r.offset);
    let field = |kind, s| field::<A>(kind, s, o.bias, r);
    // Text fields may be written in pass 1 only (the segment is writable then).
    let put = |img: &mut I, f: Option<crate::arch::Field>, any: bool| put::<A, I>(img, loads, o, r, f, any);
    match r.kind {
        RelocKind::None => Ok(false),
        RelocKind::Relative if !deferred => put(img, field(r.kind, 0)?, text).map(|()| false),
        RelocKind::Relative => Ok(false),
        // Pass 1 checks the field a deferred entry will write, so pass 2 meets no new error.
        RelocKind::Irelative if !deferred => loads.inside(o.elf(), r.offset, 8, false).then_some(true).ok_or(RelocError::Outside(r.offset)),
        RelocKind::Irelative => {
            let resolver = field(r.kind, 0)?.map_or(0, |f| f.value);
            let v = img.call(resolver);
            put(img, Some(crate::arch::Field { value: v, width: 8 }), false).map(|()| true)
        }
        RelocKind::Abs64 | RelocKind::GlobDat | RelocKind::JumpSlot | RelocKind::TextRel { .. } => {
            if matches!(r.kind, RelocKind::TextRel { .. }) && !text {
                return Err(RelocError::TextRel(r.r_type));
            }
            let t = answers.target(set, i, r.sym, unique, memo)?;
            match (t.ifunc, deferred) {
                (false, false) => put(img, field(r.kind, t.s)?, text).map(|()| false),
                (false, true) => Ok(false),
                (true, false) => loads.inside(o.elf(), r.offset, 8, false).then_some(true).ok_or(RelocError::Outside(r.offset)),
                (true, true) => {
                    let s = img.call(t.s);
                    put(img, field(r.kind, s)?, false).map(|()| true)
                }
            }
        }
        RelocKind::Copy if deferred => Ok(false),
        RelocKind::Copy => {
            let me = set.syms.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
            let st = me.symtab().get(r.sym).map_err(RelocError::Elf)?;
            let size = st.size;
            let t = target(set, i, r.sym, true, unique, memo)?;
            let src = t.obj.filter(|&d| i == 0 && d != 0).and_then(|d| set.objs.get(d)).ok_or(RelocError::Copy(r.offset))?;
            // The program's size; a smaller definition copies only what it has.
            let len = size.min(t.size);
            if !inside(src.elf(), t.s.wrapping_sub(src.bias), len, true) || !loads.inside(o.elf(), r.offset, size, false) {
                return Err(RelocError::Outside(r.offset));
            }
            img.copy(p, t.s, len);
            // A noted object is a pointer: a COPY narrower than one is never written through.
            if size >= 8
                && let Some(k) = noted_copy(o, me, st.name, r.sym, memo) {
                    img.noted_copy(k, p);
                }
            Ok(false)
        }
        RelocKind::DtpMod | RelocKind::DtpOff | RelocKind::TpOff | RelocKind::TlsDesc if deferred => Ok(false),
        RelocKind::DtpMod | RelocKind::DtpOff | RelocKind::TpOff | RelocKind::TlsDesc => {
            // No symbol: the object's own module (local-dynamic and initial-exec on a local symbol).
            let (s, def) = if r.sym == 0 {
                (0, Some(i))
            } else {
                let t = answers.target(set, i, r.sym, unique, memo)?;
                (t.s, t.obj)
            };
            let placed = def.and_then(|d| set.objs.get(d)).and_then(|d| d.tls).ok_or(RelocError::TlsModule(r.offset))?;
            let ops = TlsOperands { s, a: r.addend, module: placed.module, tp_offset: placed.tp_offset };
            let dynamic = placed.tp_offset == crate::tls::NO_STATIC;
            if dynamic && r.kind == RelocKind::TpOff {
                // An initial-exec access to a block that has no static place.
                return Err(RelocError::NoStaticPlace(r.offset));
            }
            if r.kind != RelocKind::TlsDesc {
                let f = A::apply_tls(r.kind, ops).map_err(|_| RelocError::Unsupported(r.r_type))?;
                return put(img, Some(f), text).map(|()| false);
            }
            // Static TLS descriptor: every initially loaded module's block is in the static area, so
            // its function is the image's static one and its argument the TP offset.
            // Dynamic TLS descriptor (no static place): the dynamic function, its argument naming
            // the module and the offset.
            let words = if dynamic {
                let offset = A::apply_tls(RelocKind::DtpOff, ops).map_err(|_| RelocError::Unsupported(r.r_type))?.value;
                img.tlsdesc_dynamic(placed.module, offset).ok_or(RelocError::Tls(r.r_type))?
            } else {
                let resolver = img.tlsdesc_static().ok_or(RelocError::Tls(r.r_type))?;
                A::tls_descriptor(resolver, ops).map_err(|_| RelocError::Unsupported(r.r_type))?
            };
            if !loads.inside(o.elf(), r.offset, 16, text) {
                return Err(RelocError::Outside(r.offset));
            }
            let mut bytes = [0u8; 16];
            for (b, w) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(words) {
                b.copy_from_slice(&if A::EI_DATA == ELFDATA2LSB { w.to_le_bytes() } else { w.to_be_bytes() });
            }
            img.store(p, &bytes);
            Ok(false)
        }
        RelocKind::Unsupported(n) => Err(RelocError::Unsupported(n)),
    }
}

/// Make the non-writable `PT_LOAD`s of a text-relocated object writable and not executable (`open`)
/// or give them back their own protection.
fn text_segments<I: Image>(o: &Obj<'_>, img: &mut I, page: u64, open: bool) -> Result<(), ()> {
    for ph in o.elf().program_headers().filter(|p: &ProgramHeader| p.p_type == pt::LOAD && p.memsz != 0 && p.flags & PF_W == 0) {
        let (start, end) = pages(o.bias, ph.vaddr, ph.memsz, page);
        let prot = if open { PROT_READ | PROT_WRITE } else { prot_of(ph.flags) };
        img.protect(start, end.wrapping_sub(start), prot)?;
    }
    Ok(())
}

/// Whether `o` asks for text relocations (`DT_TEXTREL` or `DF_TEXTREL`).
#[must_use]
pub fn has_textrel(o: &Obj<'_>) -> bool {
    textrel(&o.dynm)
}

/// Toggle non-writable `PT_LOAD` segments of a text-relocated object between `PROT_READ | PROT_WRITE`
/// (`open == true`) and their ELF protections (`open == false`).
///
/// # Errors
///
/// [`RelocError::Protect`] if `Image::protect` fails.
pub fn set_text_writable<'a, I: Image>(o: &Obj<'a>, img: &mut I, page: u64, open: bool) -> Result<(), RelocError<'a>> {
    text_segments(o, img, page, open).map_err(|()| RelocError::Protect)
}

/// Recompute and store one relocated field of object `o` for symbol address `s`, applying the same
/// overflow and segment bounds checks as [`relocate_first`].
///
/// # Errors
///
/// [`RelocError::Overflow`], [`RelocError::Outside`], or [`RelocError::Unsupported`].
pub fn apply_patch<'a, A: Arch, I: Image>(o: &Obj<'a>, r: &Rela, s: u64, img: &mut I) -> Result<(), RelocError<'a>> {
    let text = textrel(&o.dynm);
    let f = field::<A>(r.kind, s, o.bias, r)?;
    let loads = Loads::of(o.elf());
    put::<A, I>(img, &loads, o, r, f, text)
}

/// Relocate object `i` of the load `set` (design §6 order inside one object). `page` is the page size.
///
/// # Errors
///
/// The first [`RelocError`] met.
pub fn relocate<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, i: usize, img: &mut I, page: u64, unique: &mut dyn UniqueRegistry, memo: &mut SymbolMemo<'_>) -> Result<(), RelocError<'a>> {
    if relocate_first::<A, I>(set, i, img, page, unique, memo)? {
        relocate_deferred::<A, I>(set, i, img, unique, memo)?;
    }
    Ok(())
}

/// Pass 1 of object `i` (two-pass relocation, plan/ph14/dl-16-dlopen.md §2): every symbol
/// reference resolved, every field outside the IFUNC entries written, and each IFUNC entry's field
/// checked; no foreign code runs. Whether any entry was deferred to [`relocate_deferred`].
///
/// # Errors
///
/// The first [`RelocError`] met.
pub fn relocate_first<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, i: usize, img: &mut I, page: u64, unique: &mut dyn UniqueRegistry, memo: &mut SymbolMemo<'_>) -> Result<bool, RelocError<'a>> {
    let o = *set.objs.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let text = textrel(&o.dynm);
    if text {
        text_segments(&o, img, page, true).map_err(|()| RelocError::Protect)?;
    }
    let (first, lazy_relro) = pass1::<A, I>(set, i, &o, text, img, unique, memo);
    let first = if set.syms.first().is_some_and(Object::has_canonical_plt) {
        canonical_slots::<A, I>(set, i, first, false, text, lazy_relro, img, unique)
    } else {
        first
    };
    if text {
        // Restored before any resolver can run, also on failure.
        text_segments(&o, img, page, false).map_err(|()| RelocError::Protect)?;
    }
    first
}

/// Pass 2 of object `i`: the IFUNC entries [`relocate_first`] deferred, each calling its resolver.
/// After a successful pass 1 of the same set it meets no new error (pass 1 resolved the same
/// symbols and checked the same fields).
///
/// # Errors
///
/// The first [`RelocError`] met.
pub fn relocate_deferred<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, i: usize, img: &mut I, unique: &mut dyn UniqueRegistry, memo: &mut SymbolMemo<'_>) -> Result<(), RelocError<'a>> {
    let o = *set.objs.get(i).ok_or(RelocError::Lookup(LookupError::NoObject(i)))?;
    let text = textrel(&o.dynm);
    let loads = Loads::of(o.elf());
    let vmemo = VersionMemo::default();
    let mut wants = Wants::new();
    let tables = [o.dynm.rela::<A>(), o.dynm.jmprel::<A>()];
    let has_jmprel = matches!(&tables[1], Ok(Some(_)));
    let lazy_relro = if has_jmprel {
        lazy_jmprel_config(&o, i, &loads, img).map_or(LazyRelro::Eager, |cfg| LazyRelro::Lazy(cfg.relro))
    } else {
        LazyRelro::Eager
    };
    // A pass of its own: pass 1's answers are not kept (`dlopen` runs every pass 1 of its set first).
    let prefix = usize::try_from(o.dynm.get(dt::RELACOUNT).unwrap_or(0)).unwrap_or(usize::MAX);
    let mut answers = memo.begin::<A>(
        set,
        i,
        [
            tables[0].as_ref().ok().and_then(Option::as_ref),
            if matches!(lazy_relro, LazyRelro::Lazy(_)) { None } else { tables[1].as_ref().ok().and_then(Option::as_ref) },
        ],
        prefix,
    );
    for (k, table) in tables.into_iter().enumerate() {
        let Some(mut rs) = table.map_err(RelocError::Elf)? else { continue };
        let skip_lazy = if k == 1 { lazy_relro } else { LazyRelro::Eager };
        pass2_walk::<A, I>(&mut rs, set, i, &o, &loads, text, skip_lazy, img, unique, &vmemo, &mut wants, &mut answers)?;
    }
    if set.syms.first().is_some_and(Object::has_canonical_plt) {
        canonical_slots::<A, I>(set, i, Ok(false), true, text, lazy_relro, img, unique)?;
    }
    Ok(())
}

/// [`relocate_deferred`]'s walk of the entries left in `rs`, skipping deferred lazy `JUMP_SLOT`s.
#[allow(clippy::too_many_arguments, clippy::inline_always)]
#[inline(always)]
fn pass2_walk<'a, A: Arch, I: Image>(
    rs: &mut crate::elf::Relas<'a, A>, set: &Objects<'_, 'a>, i: usize, o: &Obj<'a>, loads: &Loads, text: bool,
    skip_lazy: LazyRelro, img: &mut I, unique: &mut dyn UniqueRegistry, vmemo: &VersionMemo,
    wants: &mut Wants, answers: &mut Answers<'_>,
) -> Result<(), RelocError<'a>> {
    let audit = img.audit_symbind();
    for r in rs.by_ref() {
        if r.kind == RelocKind::JumpSlot
            && let LazyRelro::Lazy(relro) = skip_lazy
            && lazy_writable_with(o, loads, relro, r.offset, 8)
        {
            continue;
        }
        if audit {
            one_audited::<A, I>(set, i, loads, &r, true, text, img, unique, vmemo, answers)?;
            continue;
        }
        // As `one` in this pass: only a reference bound to an IFUNC definition is written.
        if quick_kind(r.kind)
            && let Some(t) = answers.quick(set, i, r.sym, unique, wants) {
                let t = t?;
                if t.ifunc {
                    let s = img.call(t.s);
                    put::<A, I>(img, loads, o, &r, field::<A>(r.kind, s, o.bias, &r)?, false)?;
                }
                continue;
            }
        one::<A, I>(set, i, loads, &r, true, text, img, unique, vmemo, answers)?;
    }
    Ok(())
}

/// One `RELATIVE` entry of the RELA table's `DT_RELACOUNT` prefix ([`Relas::relative_prefix`]):
/// B + A (the psABI's calculation, as the RELR words above), stored at `at` in object `o`, which must
/// lie in a writable segment (any segment when `any`). `window` is the caller's copy of
/// [`Loads::window`]: a word inside it is accepted at once; on a miss the general check decides and
/// `window` follows the segment it found.
#[allow(clippy::inline_always)]
#[inline(always)]
fn relative<'a, A: Arch, I: Image>(img: &mut I, loads: &Loads, o: &Obj<'a>, window: &mut (u64, u64), at: u64, addend: i64, any: bool) -> Result<(), RelocError<'a>> {
    if !(window.0 <= at && at <= window.1) {
        if !loads.inside(o.elf(), at, 8, any) {
            return Err(RelocError::Outside(at));
        }
        *window = loads.window(any);
    }
    let v = o.bias.wrapping_add(u64::from_ne_bytes(addend.to_ne_bytes()));
    img.store(o.bias.wrapping_add(at), &if A::EI_DATA == ELFDATA2LSB { v.to_le_bytes() } else { v.to_be_bytes() });
    Ok(())
}

/// The word at run-time address `p` of object `o` plus the object's bias (a RELR address: the addend
/// is in place).
#[allow(clippy::inline_always)]
#[inline(always)]
fn add_bias<A: Arch, I: Image>(img: &mut I, o: &Obj<'_>, p: u64) {
    let mut w = [0u8; 8];
    img.load(p, &mut w);
    let v = if A::EI_DATA == ELFDATA2LSB { u64::from_le_bytes(w) } else { u64::from_be_bytes(w) }.wrapping_add(o.bias);
    img.store(p, &if A::EI_DATA == ELFDATA2LSB { v.to_le_bytes() } else { v.to_be_bytes() });
}

/// One RELR entry ([`Relrs::runs`](crate::elf::Relrs::runs)): bit `k` of `bits` names the word at
/// `base + 8 * k` (link-time; none overflows), each of which must lie in a writable segment of `o`
/// (any segment when `any`). `window` is the caller's copy of [`Loads::window`]: when the entry's
/// lowest and highest words lie inside it, so does every word between (one segment is one range),
/// and the entry is applied with no further check; otherwise [`relr_checked`] decides word by word.
#[allow(clippy::inline_always)]
#[inline(always)]
fn relr_entry<'a, A: Arch, I: Image>(img: &mut I, loads: &Loads, o: &Obj<'a>, window: &mut (u64, u64), base: u64, bits: u64, any: bool) -> Result<(), RelocError<'a>> {
    let first = base.wrapping_add(u64::from(bits.trailing_zeros()).wrapping_mul(8));
    let last = base.wrapping_add(u64::from(63u32.wrapping_sub(bits.leading_zeros())).wrapping_mul(8));
    if !(window.0 <= first && last <= window.1) {
        return relr_checked::<A, I>(img, loads, o, window, base, bits, any);
    }
    img.add_bits(o.bias.wrapping_add(base), bits, o.bias, A::EI_DATA == ELFDATA2LSB);
    Ok(())
}

/// [`relr_entry`] for an entry not wholly inside the window: each word checked in turn, the window
/// following the segment the check found, the first word outside every segment refused.
#[cold]
#[inline(never)]
fn relr_checked<'a, A: Arch, I: Image>(img: &mut I, loads: &Loads, o: &Obj<'a>, window: &mut (u64, u64), base: u64, bits: u64, any: bool) -> Result<(), RelocError<'a>> {
    let mut rest = bits;
    while rest != 0 {
        let at = base.wrapping_add(u64::from(rest.trailing_zeros()).wrapping_mul(8));
        rest &= rest.wrapping_sub(1);
        if !(window.0 <= at && at <= window.1) {
            if !loads.inside(o.elf(), at, 8, any) {
                return Err(RelocError::Outside(at));
            }
            *window = loads.window(any);
        }
        add_bias::<A, I>(img, o, o.bias.wrapping_add(at));
    }
    Ok(())
}

/// Pass 1 of object `o` (index `i`): RELR, RELA, `JMPREL`. Returns `(deferred, lazy_relro)`,
/// where `lazy_relro` is `Some(relro_bounds)` when eligible `DT_JMPREL` `JUMP_SLOT` entries were
/// deferred lazily. Kept out of [`relocate_first`], which then stays small.
#[inline(never)]
fn pass1<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>, i: usize, o: &Obj<'a>, text: bool, img: &mut I,
    unique: &mut dyn UniqueRegistry, memo: &mut SymbolMemo<'_>,
) -> (Result<bool, RelocError<'a>>, LazyRelro) {
    let loads = Loads::of(o.elf());
    if let Some(relrs) = match o.dynm.relr() {
        Ok(r) => r,
        Err(e) => return (Err(RelocError::Elf(e)), LazyRelro::Eager),
    } {
        let mut window = loads.window(text);
        if let Err(e) = relrs.runs(|base, bits| relr_entry::<A, I>(img, &loads, o, &mut window, base, bits, text), RelocError::Elf) {
            return (Err(e), LazyRelro::Eager);
        }
    }
    // The RELA table's `DT_RELACOUNT` prefix: `RELATIVE` entries, most of a shared object's.
    let prefix = usize::try_from(o.dynm.get(dt::RELACOUNT).unwrap_or(0)).unwrap_or(usize::MAX);
    let rela = o.dynm.rela::<A>();
    let jmprel = o.dynm.jmprel::<A>();
    let has_jmprel = matches!(&jmprel, Ok(Some(_)));
    let lazy = if has_jmprel { lazy_jmprel_config(o, i, &loads, img) } else { None };
    let lazy_relro = lazy.map_or(LazyRelro::Eager, |cfg| LazyRelro::Lazy(cfg.relro));
    let (eager_tables, lazy_rs) = match (lazy, jmprel) {
        (Some(cfg), Ok(Some(rs))) => ([rela, Ok(None)], Some((cfg, rs))),
        (_, jmprel) => ([rela, jmprel], None),
    };
    let mut answers = memo.begin::<A>(
        set,
        i,
        [eager_tables[0].as_ref().ok().and_then(Option::as_ref), eager_tables[1].as_ref().ok().and_then(Option::as_ref)],
        prefix,
    );
    let mut deferred = match if img.audit_symbind() {
        pass1_entries_audited::<A, I>(set, i, o, &loads, text, img, unique, eager_tables, prefix)
    } else if answers.slots.is_empty() {
        pass1_entries::<A, I, false>(set, i, o, &loads, text, img, unique, eager_tables, prefix, &mut answers)
    } else {
        pass1_entries::<A, I, true>(set, i, o, &loads, text, img, unique, eager_tables, prefix, &mut answers)
    } {
        Ok(d) => d,
        Err(e) => return (Err(e), lazy_relro),
    };
    if let Some((cfg, rs)) = lazy_rs {
        match pass1_jmprel_lazy::<A, I>(set, i, o, &loads, text, img, unique, rs, cfg, &mut answers) {
            Ok(d) => deferred |= d,
            Err(e) => return (Err(e), lazy_relro),
        }
    }
    (Ok(deferred), lazy_relro)
}

/// Pass 1 over `DT_JMPREL` when object `o` binds lazily: every writable, non-RELRO `JUMP_SLOT`
/// keeps its PLT stub (adjusted by `o.bias` when non-zero) and `GOT[1..2]` receives `cfg.words`
/// (`[handle, lazy_bind]`); non-lazy entries (`TlsDesc`, `Irelative`, or RELRO-covered slots) are
/// processed eagerly.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, reason = "cold helper taking pass-1 lazy JMPREL state directly")]
fn pass1_jmprel_lazy<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>, i: usize, o: &Obj<'a>, loads: &Loads, text: bool, img: &mut I,
    unique: &mut dyn UniqueRegistry, rs: crate::elf::Relas<'a, A>, cfg: LazyJmprel,
    answers: &mut Answers<'_>,
) -> Result<bool, RelocError<'a>> {
    let mut deferred = false;
    let mut any_lazy = false;
    let vmemo = VersionMemo::default();
    let mut wants = Wants::new();
    let order = |v: u64| if A::EI_DATA == ELFDATA2LSB { v.to_le_bytes() } else { v.to_be_bytes() };
    for r in rs {
        if r.kind == RelocKind::JumpSlot && lazy_writable_with(o, loads, cfg.relro, r.offset, 8) {
            if o.bias != 0 {
                let p = o.bias.wrapping_add(r.offset);
                let mut w = [0u8; 8];
                img.load(p, &mut w);
                let v = if A::EI_DATA == ELFDATA2LSB { u64::from_le_bytes(w) } else { u64::from_be_bytes(w) };
                img.store(p, &order(v.wrapping_add(o.bias)));
            }
            any_lazy = true;
            continue;
        }
        if r.kind == RelocKind::Relative {
            put::<A, I>(img, loads, o, &r, field::<A>(r.kind, 0, o.bias, &r)?, text)?;
            continue;
        }
        if img.audit_symbind() {
            deferred |= one_audited::<A, I>(set, i, loads, &r, false, text, img, unique, &vmemo, answers)?;
            continue;
        }
        if quick_kind(r.kind)
            && let Some(t) = answers.quick(set, i, r.sym, unique, &mut wants)
        {
            let t = t?;
            if t.ifunc {
                if !loads.inside(o.elf(), r.offset, 8, false) {
                    return Err(RelocError::Outside(r.offset));
                }
                deferred = true;
            } else {
                put::<A, I>(img, loads, o, &r, field::<A>(r.kind, t.s, o.bias, &r)?, text)?;
            }
            continue;
        }
        deferred |= one::<A, I>(set, i, loads, &r, false, text, img, unique, &vmemo, answers)?;
    }
    if any_lazy {
        let mut both = [0u8; 16];
        for (b, w) in both.as_chunks_mut::<8>().0.iter_mut().zip(cfg.words) {
            b.copy_from_slice(&order(w));
        }
        img.store(o.bias.wrapping_add(cfg.got), &both);
    }
    Ok(deferred)
}

/// [`pass1`]'s walk of the eager RELA and JMPREL `tables`, through the memo's `answers` when `MEMO`.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::inline_always)]
#[inline(always)]
fn pass1_entries<'a, A: Arch, I: Image, const MEMO: bool>(
    set: &Objects<'_, 'a>, i: usize, o: &Obj<'a>, loads: &Loads, text: bool, img: &mut I,
    unique: &mut dyn UniqueRegistry, tables: [Result<Option<crate::elf::Relas<'a, A>>, crate::elf::ElfError>; 2],
    prefix: usize, answers: &mut Answers<'_>,
) -> Result<bool, RelocError<'a>> {
    let mut deferred = false;
    let vmemo = VersionMemo::default();
    let mut wants = Wants::new();
    for (k, table) in tables.into_iter().enumerate() {
        // A plain loop over the entries: flattening the `Option` called out of line per entry.
        let Some(mut rs) = table.map_err(RelocError::Elf)? else { continue };
        if k == 0 && prefix != 0 {
            let mut window = loads.window(text);
            rs.relative_prefix(prefix, |at, a| relative::<A, I>(img, loads, o, &mut window, at, a, text))?;
        }
        for r in rs {
            // B + A, most of a shared object's entries: written here as `one` would, without its
            // object lookup and dispatch.
            if r.kind == RelocKind::Relative {
                put::<A, I>(img, loads, o, &r, field::<A>(r.kind, 0, o.bias, &r)?, text)?;
                continue;
            }
            // A symbol reference over the validated tables, as `one` would
            // write it: the field now, or for an IFUNC definition the field checked and deferred.
            if quick_kind(r.kind) {
                let quick = if MEMO { answers.quick(set, i, r.sym, unique, &mut wants) } else { quick_target(set, i, r.sym, unique, &mut wants) };
                if let Some(t) = quick {
                    let t = t?;
                    if t.ifunc {
                        if !loads.inside(o.elf(), r.offset, 8, false) {
                            return Err(RelocError::Outside(r.offset));
                        }
                        deferred = true;
                    } else {
                        put::<A, I>(img, loads, o, &r, field::<A>(r.kind, t.s, o.bias, &r)?, text)?;
                    }
                    continue;
                }
            }
            deferred |= one::<A, I>(set, i, loads, &r, false, text, img, unique, &vmemo, answers)?;
        }
    }
    Ok(deferred)
}

/// Relocate every object of `set`, in reverse load order (the program last): pass 1 runs
/// across every object before pass 2 calls any deferred IFUNC resolver, so a dependency's resolver
/// sees relocated GOT/PLT/`COPY` entries in earlier objects including the program.
///
/// # Errors
///
/// The first failure, with the object it happened in.
pub fn relocate_all<'a, A: Arch, I: Image>(set: &Objects<'_, 'a>, img: &mut I, page: u64, unique: &mut dyn UniqueRegistry, memo: &mut SymbolMemo<'_>) -> Result<(), Failure<'a>> {
    let mut deferred_mask = 0u64;
    let mut deferred_hi = false;
    for i in (0..set.objs.len()).rev() {
        if relocate_first::<A, I>(set, i, img, page, unique, memo).map_err(|error| Failure { obj: i, error })? {
            if let Some(bit) = u32::try_from(i).ok().and_then(|s| 1u64.checked_shl(s)) {
                deferred_mask |= bit;
            } else {
                deferred_hi = true;
            }
        }
    }
    if deferred_mask != 0 || deferred_hi {
        relocate_all_deferred::<A, I>(set, img, deferred_mask, deferred_hi, unique, memo)?;
    }
    Ok(())
}

/// Re-copy bytes of the program's (`objs[0]`) `COPY` relocations that overlap deferred IFUNC
/// relocations written during pass 2 of their provider (`provider_deferred(d)`). Pass 1 copies
/// non-IFUNC provider data before dependency IFUNC resolvers run; this updates any `COPY` whose
/// provider slot was populated by a dependency's IFUNC resolver.
///
/// # Errors
///
/// The first [`RelocError`] met while inspecting the relocation tables.
#[cold]
#[inline(never)]
pub fn refresh_ifunc_copies<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>,
    provider_deferred: impl Fn(usize) -> bool,
    img: &mut I,
    unique: &mut dyn UniqueRegistry,
) -> Result<(), RelocError<'a>> {
    let Some(o) = set.objs.first() else { return Ok(()) };
    let Some(me) = set.syms.first() else { return Ok(()) };
    let vmemo = VersionMemo::default();
    let prefix = usize::try_from(o.dynm.get(dt::RELACOUNT).unwrap_or(0)).unwrap_or(usize::MAX);
    for (table, skip) in [(o.dynm.rela::<A>(), prefix), (o.dynm.jmprel::<A>(), 0)] {
        let Some(table) = table.map_err(RelocError::Elf)? else { continue };
        for r in table.skip(skip) {
            if r.kind != RelocKind::Copy {
                continue;
            }
            let st = me.symtab().get(r.sym).map_err(RelocError::Elf)?;
            let t = target(set, 0, r.sym, true, unique, &vmemo)?;
            let Some(d) = t.obj.filter(|&d| d != 0 && provider_deferred(d)) else { continue };
            let Some(src) = set.objs.get(d) else { continue };
            let len = st.size.min(t.size);
            if len == 0 {
                continue;
            }
            let src_off = t.s.wrapping_sub(src.bias);
            let Some(src_end) = src_off.checked_add(len) else { continue };
            let dst_base = o.bias.wrapping_add(r.offset);
            let src_vmemo = VersionMemo::default();
            let src_prefix = usize::try_from(src.dynm.get(dt::RELACOUNT).unwrap_or(0)).unwrap_or(usize::MAX);
            for (src_table, src_skip) in [(src.dynm.rela::<A>(), src_prefix), (src.dynm.jmprel::<A>(), 0)] {
                let Some(src_table) = src_table.map_err(RelocError::Elf)? else { continue };
                for sr in src_table.skip(src_skip) {
                    let width: u64 = match sr.kind {
                        RelocKind::Irelative | RelocKind::Abs64 | RelocKind::GlobDat | RelocKind::JumpSlot => 8,
                        RelocKind::TextRel { width, .. } => u64::from(width),
                        _ => continue,
                    };
                    let ov_lo = src_off.max(sr.offset);
                    let ov_hi = src_end.min(sr.offset.saturating_add(width));
                    if ov_lo >= ov_hi {
                        continue;
                    }
                    if sr.kind != RelocKind::Irelative {
                        let st_t = target(set, d, sr.sym, false, unique, &src_vmemo)?;
                        if !st_t.ifunc {
                            continue;
                        }
                    }
                    let delta = ov_lo.wrapping_sub(src_off);
                    img.copy(dst_base.wrapping_add(delta), src.bias.wrapping_add(ov_lo), ov_hi.wrapping_sub(ov_lo));
                }
            }
        }
    }
    Ok(())
}

/// Pass 2 of [`relocate_all`] for objects that deferred IFUNC relocations, in reverse load order:
/// dependencies first, then refresh any program `COPY` overlapping a dependency's IFUNC write,
/// then the program itself.
#[cold]
#[inline(never)]
fn relocate_all_deferred<'a, A: Arch, I: Image>(
    set: &Objects<'_, 'a>, img: &mut I, deferred_mask: u64, deferred_hi: bool,
    unique: &mut dyn UniqueRegistry, memo: &mut SymbolMemo<'_>,
) -> Result<(), Failure<'a>> {
    let needed = |i: usize| match u32::try_from(i).ok().and_then(|s| 1u64.checked_shl(s)) {
        Some(bit) => deferred_mask & bit != 0,
        None => deferred_hi,
    };
    let mut dep_deferred = false;
    for i in (1..set.objs.len()).rev() {
        if needed(i) {
            dep_deferred = true;
            relocate_deferred::<A, I>(set, i, img, unique, memo).map_err(|error| Failure { obj: i, error })?;
        }
    }
    if dep_deferred {
        refresh_ifunc_copies::<A, I>(set, needed, img, unique).map_err(|error| Failure { obj: 0, error })?;
    }
    if !set.objs.is_empty() && needed(0) {
        relocate_deferred::<A, I>(set, 0, img, unique, memo).map_err(|error| Failure { obj: 0, error })?;
    }
    Ok(())
}

/// The RELRO pages of object `o` at run time (start, length), whole pages inside `PT_GNU_RELRO`.
pub fn relro_range(o: &Obj<'_>, page: u64) -> Option<(u64, u64)> {
    let r = o.elf().find(pt::GNU_RELRO)?;
    let mask = !page.wrapping_sub(1);
    let start = o.bias.wrapping_add(r.vaddr) & mask;
    let end = o.bias.wrapping_add(r.vaddr).wrapping_add(r.memsz) & mask;
    (end > start).then(|| (start, end.wrapping_sub(start)))
}

/// Write `o`'s loaded dynamic array's [`crate::elf::RUNTIME_ADDRESS_TAGS`] entries as run-time
/// addresses: each such entry of the reader's view `o.dynm` (link-time values, read from the file or
/// from a copy taken before this) plus the load bias, so a second call stores the same words. Nothing
/// when the array is not in a writable segment ([`Elf::published_dynamic`]). After the object is
/// relocated, before its RELRO pages are protected.
pub fn publish_dynamic<I: Image>(o: &Obj<'_>, img: &mut I) {
    let Some(d) = o.elf().published_dynamic() else { return };
    let mut at = o.bias.wrapping_add(d.vaddr).wrapping_add(8);
    for e in o.dynm.entries() {
        if crate::elf::RUNTIME_ADDRESS_TAGS.contains(&e.tag) {
            img.store(at, &e.val.wrapping_add(o.bias).to_ne_bytes());
        }
        at = at.wrapping_add(16);
    }
}

/// The run-time address of the value word of `o`'s first dynamic entry tagged `tag` (`DT_DEBUG`
/// of the program), when its loaded dynamic array is in a writable segment
/// ([`Elf::published_dynamic`], as [`publish_dynamic`] writes it); `None` otherwise.
#[must_use]
pub fn dynamic_word(o: &Obj<'_>, tag: u64) -> Option<u64> {
    let d = o.elf().published_dynamic()?;
    let k = o.dynm.entries().position(|e| e.tag == tag)?;
    let off = u64::try_from(k).ok()?.checked_mul(16)?.checked_add(8)?;
    Some(o.bias.wrapping_add(d.vaddr).wrapping_add(off))
}

/// Make every object's RELRO pages read-only (after [`relocate_all`]).
///
/// # Errors
///
/// The index of the object whose protection change failed.
///
/// Segment by segment (D-27.25): [`relro_range`] meets each `PT_LOAD`'s pages in one piece
/// (`niji_rt::start::relro_piece`), so a `PT_GNU_RELRO` that spans two writable segments never
/// changes the reservation pages between them; one segment gives the one range as before.
pub fn protect_relro<I: Image>(objs: &[Obj<'_>], img: &mut I, page: u64) -> Result<(), usize> {
    let word = |v: u64| usize::try_from(v).unwrap_or(usize::MAX);
    for (i, o) in objs.iter().enumerate() {
        let Some((at, len)) = relro_range(o, page) else { continue };
        let (from, to) = (word(at), word(at.wrapping_add(len)));
        for s in o.elf().program_headers().filter(|s| s.p_type == pt::LOAD) {
            let piece = niji_rt::start::relro_piece(from, to, word(o.bias.wrapping_add(s.vaddr)), word(s.memsz), word(page));
            if let Some((a, n)) = piece {
                let (a, n) = (u64::try_from(a).map_err(|_| i)?, u64::try_from(n).map_err(|_| i)?);
                img.protect(a, n, PROT_READ).map_err(|()| i)?;
            }
        }
    }
    Ok(())
}

/// A failed load-time version check (D-27.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionError<'a> {
    /// Object `by` needs `version` of `file`, and the loaded object for `file` has no version
    /// definitions at all.
    NoVersions {
        /// The needing object.
        by: usize,
        /// The needed file (`vn_file`).
        file: &'a [u8],
        /// The version name.
        version: &'a [u8],
    },
    /// Object `by` needs `version` of `file`, which the loaded object does not define.
    Missing {
        /// The needing object.
        by: usize,
        /// The needed file (`vn_file`).
        file: &'a [u8],
        /// The version name.
        version: &'a [u8],
    },
    /// The version tables of object `.0` are malformed.
    Elf(usize, ElfError),
}

/// The object of the load that `file` (a `vn_file`) names: its `DT_SONAME`, or the name it was
/// loaded by.
fn provider(objs: &[Obj<'_>], file: &[u8], live: &impl Fn(usize) -> bool) -> Option<usize> {
    objs.iter().enumerate().position(|(j, o)| live(j) && (o.soname == Some(file) || o.name == file))
}

/// Check every `DT_VERNEED` entry of every object against the named object's `DT_VERDEF` (D-27.11):
/// a needed version (not `VER_FLG_WEAK`) of an object without version definitions, or one it does not
/// define, stops the load. A `vn_file` that names no loaded object is not checked here (the load of
/// that dependency has failed already).
///
/// # Errors
///
/// The first [`VersionError`], objects in load order.
pub fn check_versions<'a>(objs: &[Obj<'a>]) -> Result<(), VersionError<'a>> {
    check_versions_live(objs, |_| true)
}

/// [`check_versions`] over the objects `live` accepts (an unloaded object's slot is never read):
/// as checkers and as providers.
///
/// # Errors
///
/// As [`check_versions`].
pub fn check_versions_live<'a>(objs: &[Obj<'a>], live: impl Fn(usize) -> bool) -> Result<(), VersionError<'a>> {
    check_versions_of(objs, 0..objs.len(), live)
}

/// [`check_versions_live`] with the requirements of the objects `new` only (a `dlopen`'s new set,
/// D-27.113): the providers are any object `live` accepts. An object loaded
/// earlier was checked against its providers when it was loaded; it is not checked again.
///
/// # Errors
///
/// As [`check_versions`], objects of `new` in load order.
pub fn check_versions_of<'a>(objs: &[Obj<'a>], new: core::ops::Range<usize>, live: impl Fn(usize) -> bool) -> Result<(), VersionError<'a>> {
    for (by, o) in objs.iter().enumerate() {
        if !new.contains(&by) || !live(by) {
            continue;
        }
        let Some(needs) = o.dynm.verneed().map_err(|e| VersionError::Elf(by, e))? else { continue };
        for vn in needs {
            let vn = vn.map_err(|e| VersionError::Elf(by, e))?;
            let Some(p) = provider(objs, vn.file, &live).and_then(|j| objs.get(j)) else { continue };
            let defs = p.dynm.verdef().map_err(|e| VersionError::Elf(by, e))?;
            // Walk the provider's definitions once for the whole entry rather than once per
            // required version: cache seen names in `names` so the answer matches a walk from the
            // start (a name already seen; else the end the walk meets; the walk's first error ends
            // the check).
            let mut walk = defs.clone();
            let mut names: [Option<&'a [u8]>; DEF_NAMES] = [None; DEF_NAMES];
            let (mut seen, mut overflow, mut ended) = (0usize, false, false);
            // The provider's definition hashes, populated on the first version lookup.
            let mut hashes = None;
            for aux in vn.auxes() {
                let aux = aux.map_err(|e| VersionError::Elf(by, e))?;
                if aux.flags & VER_FLG_WEAK != 0 {
                    continue;
                }
                let (Some(defs), Some(rest)) = (defs.clone(), walk.as_mut()) else {
                    return Err(VersionError::NoVersions { by, file: vn.file, version: aux.name });
                };
                if names.get(..seen).is_some_and(|s| s.contains(&Some(aux.name))) {
                    continue;
                }
                // Check the stored hashes first: a definition found that way is the
                // answer the walk below gives; otherwise (none has the hash, or a malformed entry
                // comes first) the walk answers, errors included.
                if defs.has_hashed_in(hashes.get_or_insert_with(|| defs.hashes()), aux.hash, aux.name) {
                    continue;
                }
                if overflow {
                    if !version_defined(defs, aux.name).map_err(|e| VersionError::Elf(by, e))? {
                        return Err(VersionError::Missing { by, file: vn.file, version: aux.name });
                    }
                    continue;
                }
                let mut found = false;
                while !ended {
                    match rest.next() {
                        None => ended = true,
                        Some(Err(e)) => return Err(VersionError::Elf(by, e)),
                        Some(Ok(d)) => {
                            let n = d.names().next().and_then(Result::ok).map(|n| n.name);
                            match names.get_mut(seen) {
                                Some(slot) => {
                                    *slot = n;
                                    seen = seen.wrapping_add(1);
                                }
                                None => overflow = true,
                            }
                            if n == Some(aux.name) {
                                found = true;
                                break;
                            }
                        }
                    }
                }
                if !found {
                    return Err(VersionError::Missing { by, file: vn.file, version: aux.name });
                }
            }
        }
    }
    Ok(())
}

/// The definitions [`check_versions_live`] keeps per requirement entry; beyond them a version is
/// looked for by a walk from the start ([`version_defined`]).
const DEF_NAMES: usize = 64;

/// Whether one of `defs` has `name` as its first name, walking from the start (the walk's first
/// error ends it).
#[cold]
#[inline(never)]
fn version_defined(defs: crate::elf::Verdefs<'_>, name: &[u8]) -> Result<bool, ElfError> {
    for d in defs {
        if d?.names().next().and_then(Result::ok).is_some_and(|n| n.name == name) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The `PT_GNU_PROPERTY` properties of `elf` this architecture knows (parsed, then ignored by
/// the loader): the count of known property entries. Malformed notes end the walk (they are ignored
/// like the properties themselves).
pub fn known_properties<A: Arch>(elf: &Elf<'_>) -> usize {
    let Some(ph) = elf.find(pt::GNU_PROPERTY) else { return 0 };
    let Ok(notes) = elf.notes(&ph) else { return 0 };
    notes.map_while(Result::ok).flat_map(|n| n.properties().map_while(Result::ok)).filter(|p| A::PROPERTIES.iter().any(|&(t, _)| t == p.pr_type)).count()
}

/// A fixed-size [`UniqueRegistry`] for a load without an allocator: up to `N` (name, version) keys
/// stored in a `B`-byte arena. A full table answers [`LookupError::NoMemory`].
#[derive(Debug)]
pub struct UniqueTable<const N: usize, const B: usize> {
    keys: [(usize, usize, usize); N],
    found: [Option<Found>; N],
    n: usize,
    arena: [u8; B],
    used: usize,
}

impl<const N: usize, const B: usize> Default for UniqueTable<N, B> {
    fn default() -> Self {
        UniqueTable { keys: [(0, 0, 0); N], found: [None; N], n: 0, arena: [0; B], used: 0 }
    }
}

impl<const N: usize, const B: usize> UniqueTable<N, B> {
    /// Entries recorded so far: a mark that [`UniqueTable::truncate`] rolls back to.
    #[must_use]
    pub fn len(&self) -> usize {
        self.n
    }

    /// Whether nothing is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Forget the entries recorded after mark `n` (a failed `dlopen` leaves no trace, plan §3).
    pub fn truncate(&mut self, n: usize) {
        if n < self.n {
            self.used = self.keys.get(n).map_or(0, |k| k.0);
            self.n = n;
        }
    }

    /// The defining objects of the entries recorded after mark `from` (each is pinned: design §5).
    pub fn owners(&self, from: usize) -> impl Iterator<Item = usize> + '_ {
        self.found.get(from..self.n).unwrap_or(&[]).iter().filter_map(|f| f.map(|f| f.obj))
    }
}

impl<const N: usize, const B: usize> UniqueRegistry for UniqueTable<N, B> {
    fn find(&self, name: &[u8], version: &[u8]) -> Option<Found> {
        let key = |&(at, nl, vl): &(usize, usize, usize)| {
            let n = self.arena.get(at..at.checked_add(nl)?)?;
            let v = self.arena.get(at.checked_add(nl)?..at.checked_add(nl)?.checked_add(vl)?)?;
            Some((n, v))
        };
        self.keys.iter().zip(&self.found).take(self.n).find(|(k, _)| key(k) == Some((name, version))).and_then(|(_, f)| *f)
    }

    fn record(&mut self, name: &[u8], version: &[u8], found: Found) -> Result<(), LookupError> {
        let at = self.used;
        let end = at.checked_add(name.len()).and_then(|e| e.checked_add(version.len())).ok_or(LookupError::NoMemory)?;
        let mid = at.checked_add(name.len()).ok_or(LookupError::NoMemory)?;
        let slot = self.keys.get_mut(self.n).ok_or(LookupError::NoMemory)?;
        self.arena.get_mut(at..mid).ok_or(LookupError::NoMemory)?.copy_from_slice(name);
        self.arena.get_mut(mid..end).ok_or(LookupError::NoMemory)?.copy_from_slice(version);
        *slot = (at, name.len(), version.len());
        if let Some(s) = self.found.get_mut(self.n) {
            *s = Some(found);
        }
        self.n = self.n.wrapping_add(1);
        self.used = end;
        Ok(())
    }
}

/// An array a [`GrowTable`] keeps its entries or bytes in: it only grows at the end (and only
/// fallibly) or is cut back. The loader backs it with its own mappings; tests with a `Vec`.
pub trait Stack<T: Copy> {
    /// The items pushed so far.
    fn items(&self) -> &[T];
    /// Appends `more`; `false` (and nothing appended) when there is no memory for them.
    fn try_extend(&mut self, more: &[T]) -> bool;
    /// Keeps the first `n` items.
    fn truncate(&mut self, n: usize);
}

impl<T: Copy> Stack<T> for alloc::vec::Vec<T> {
    fn items(&self) -> &[T] {
        self
    }
    fn try_extend(&mut self, more: &[T]) -> bool {
        crate::ldconfig::extend(self, more).is_ok()
    }
    fn truncate(&mut self, n: usize) {
        alloc::vec::Vec::truncate(self, n);
    }
}

/// Minimum bucket count for a non-empty [`GrowTable`] open-addressed index (power of two).
const UNIQUE_MIN_BUCKETS: usize = 16;

/// Mixed 32-bit hash of a `(name, version)` unique-symbol key for power-of-two tables.
#[must_use]
pub fn unique_key_hash(name: &[u8], version: &[u8]) -> u32 {
    let mut h = symbols::gnu_hash(name);
    if !version.is_empty() {
        h ^= symbols::gnu_hash(version).rotate_left(13);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

/// Insert `slot_val` (1-based entry index) into a power-of-two linear-probing bucket slice.
fn insert_unique_bucket(buckets: &mut [u32], hash: u32, slot_val: u32) {
    let cap = buckets.len();
    if cap == 0 {
        return;
    }
    let mask = cap.wrapping_sub(1);
    let mut pos = usize::try_from(hash).unwrap_or(0) & mask;
    for _ in 0..cap {
        let Some(cell) = buckets.get_mut(pos) else { break };
        if *cell == 0 {
            *cell = slot_val;
            return;
        }
        pos = pos.wrapping_add(1) & mask;
    }
}

/// One [`GrowTable`] entry: the key's place in the byte stack and the definition bound for it.
#[derive(Clone, Copy, Debug)]
pub struct UniqueEntry {
    hash: u32,
    at: usize,
    name_len: usize,
    version_len: usize,
    found: Found,
}

/// A [`UniqueRegistry`] with no limit but memory: (name, version) keys in a byte stack `B`, entries in
/// `E`, indexed by an open-addressed power-of-two hash table. A key's bytes are pushed before its
/// entry, so an entry always names bytes that exist; a stack or index that cannot grow answers
/// [`LookupError::NoMemory`] and the table is left as it was.
#[derive(Debug, Default)]
pub struct GrowTable<E, B> {
    entries: E,
    bytes: B,
    /// Open-addressed hash index: `0` is empty, `k` names entry `k - 1`.
    buckets: alloc::vec::Vec<u32>,
}

impl<E: Stack<UniqueEntry>, B: Stack<u8>> GrowTable<E, B> {
    /// A table over empty stacks `entries` and `bytes`.
    #[must_use]
    pub const fn new(entries: E, bytes: B) -> Self {
        GrowTable { entries, bytes, buckets: alloc::vec::Vec::new() }
    }

    /// Entries recorded so far: a mark that [`GrowTable::truncate`] rolls back to.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.items().len()
    }

    /// Whether nothing is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.items().is_empty()
    }

    /// Ensure the bucket table holds at least `next_len` entries at load factor <= 0.5.
    fn ensure_buckets(&mut self, next_len: usize) -> Result<(), LookupError> {
        let min_need = next_len.checked_mul(2).ok_or(LookupError::NoMemory)?;
        if self.buckets.len() >= min_need {
            return Ok(());
        }
        let new_cap = min_need.max(UNIQUE_MIN_BUCKETS).checked_next_power_of_two().ok_or(LookupError::NoMemory)?;
        let mut fresh = alloc::vec::Vec::new();
        fresh.try_reserve_exact(new_cap).map_err(|_| LookupError::NoMemory)?;
        #[allow(clippy::disallowed_methods)] // exact capacity reserved above, so resize cannot allocate
        fresh.resize(new_cap, 0u32);
        for (i, e) in self.entries.items().iter().enumerate() {
            let slot_val = u32::try_from(i.wrapping_add(1)).map_err(|_| LookupError::NoMemory)?;
            insert_unique_bucket(&mut fresh, e.hash, slot_val);
        }
        self.buckets = fresh;
        Ok(())
    }

    /// Rebuild the bucket table in place from the surviving entries in ascending index order.
    fn rebuild_buckets(&mut self) {
        if self.buckets.is_empty() {
            return;
        }
        self.buckets.fill(0);
        for (i, e) in self.entries.items().iter().enumerate() {
            if let Ok(slot_val) = u32::try_from(i.wrapping_add(1)) {
                insert_unique_bucket(&mut self.buckets, e.hash, slot_val);
            }
        }
    }

    /// Forget the entries recorded after mark `n` (a failed `dlopen` leaves no trace).
    pub fn truncate(&mut self, n: usize) {
        if let Some(e) = self.entries.items().get(n) {
            let at = e.at;
            self.entries.truncate(n);
            self.bytes.truncate(at);
            self.rebuild_buckets();
        }
    }

    /// The first entry for (`name`, `version`) whose definition `keep` accepts: one link-map
    /// namespace's entries when the table holds several.
    pub fn find_where(&self, name: &[u8], version: &[u8], keep: impl Fn(&Found) -> bool) -> Option<Found> {
        let cap = self.buckets.len();
        if cap == 0 {
            return None;
        }
        let hash = unique_key_hash(name, version);
        let entries = self.entries.items();
        let bytes = self.bytes.items();
        let mask = cap.wrapping_sub(1);
        let mut pos = usize::try_from(hash).unwrap_or(0) & mask;
        for _ in 0..cap {
            let slot = self.buckets.get(pos).copied().unwrap_or(0);
            if slot == 0 {
                return None;
            }
            let idx = usize::try_from(slot.wrapping_sub(1)).unwrap_or(usize::MAX);
            if let Some(e) = entries.get(idx)
                && e.hash == hash
                && e.name_len == name.len()
                && e.version_len == version.len()
                && keep(&e.found)
                && let Some(mid) = e.at.checked_add(e.name_len)
                && let Some(end) = mid.checked_add(e.version_len)
                && bytes.get(e.at..mid) == Some(name)
                && bytes.get(mid..end) == Some(version)
            {
                return Some(e.found);
            }
            pos = pos.wrapping_add(1) & mask;
        }
        None
    }

    /// The defining objects of the entries recorded after mark `from`.
    pub fn owners(&self, from: usize) -> impl Iterator<Item = usize> + '_ {
        self.entries.items().get(from..).unwrap_or(&[]).iter().map(|e| e.found.obj)
    }
}

impl<E: Stack<UniqueEntry>, B: Stack<u8>> UniqueRegistry for GrowTable<E, B> {
    fn find(&self, name: &[u8], version: &[u8]) -> Option<Found> {
        self.find_where(name, version, |_| true)
    }

    fn record(&mut self, name: &[u8], version: &[u8], found: Found) -> Result<(), LookupError> {
        let idx = self.entries.items().len();
        let next_len = idx.checked_add(1).ok_or(LookupError::NoMemory)?;
        let slot_val = u32::try_from(next_len).map_err(|_| LookupError::NoMemory)?;
        self.ensure_buckets(next_len)?;
        let at = self.bytes.items().len();
        if !self.bytes.try_extend(name) || !self.bytes.try_extend(version) {
            self.bytes.truncate(at);
            return Err(LookupError::NoMemory);
        }
        let hash = unique_key_hash(name, version);
        let e = UniqueEntry { hash, at, name_len: name.len(), version_len: version.len(), found };
        if !self.entries.try_extend(&[e]) {
            self.bytes.truncate(at);
            return Err(LookupError::NoMemory);
        }
        insert_unique_bucket(&mut self.buckets, hash, slot_val);
        Ok(())
    }
}
