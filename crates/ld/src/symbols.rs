//! Symbol lookup (spec §27.1, plan/ph14/design.md §5): the GNU and SysV hash
//! functions, lookup in one object through either hash table, search scopes, version matching,
//! `STB_GNU_UNIQUE` and the weak rules. The rules are decision D-27.11 (plan/07-decisions/s26-29.md);
//! the version rules were settled by black-box probes of the reference loader
//! (spec/behaviour/dynlink.md, "Symbol binding").
//!
//! Pure logic over the [`crate::elf`] reader: no I/O, no allocation, no process. Every index from an
//! object goes through the reader's checked accessors, so a malformed table gives a [`LookupError`],
//! never a panic or a read outside the object. Nothing here is architecture-specific (design §0a).
//!
//! Version names are compared as bytes; no version node is special (`NIJI_PRIVATE` and any
//! other name are ordinary nodes).

use core::cell::{Cell, OnceCell};

use crate::elf::{
    Dynamic, ElfError, GnuHash, Hashes, Sym, Symtab, SysvHash, Versions, Versym, SHN_UNDEF, STB_GLOBAL, STB_GNU_UNIQUE, STB_WEAK,
    STT_COMMON, STT_FUNC, STT_GNU_IFUNC, STT_NOTYPE, STT_OBJECT, STT_TLS, STV_HIDDEN, STV_INTERNAL, VERSYM_HIDDEN,
};

/// `VER_NDX_LOCAL`: local version index; for an exported definition in `.dynsym`, behaves like
/// [`VER_NDX_GLOBAL`] (unversioned base definition; spec/behaviour/dynlink.md "Symbol binding").
pub const VER_NDX_LOCAL: u16 = 0;
/// `VER_NDX_GLOBAL`: the symbol has the object's base version (it is unversioned).
pub const VER_NDX_GLOBAL: u16 = 1;

/// The SysV ELF hash of `name` (gABI "Hash Table" section).
#[must_use]
pub fn sysv_hash(name: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &c in name {
        h = h.wrapping_shl(4).wrapping_add(u32::from(c));
        let g = h & 0xf000_0000;
        h ^= g.wrapping_shr(24);
        h &= !g;
    }
    h
}

/// The GNU hash of `name`: `h = h * 33 + c` from 5381, modulo 2^32.
#[must_use]
pub fn gnu_hash(name: &[u8]) -> u32 {
    name.iter().fold(5381u32, |h, &c| h.wrapping_mul(33).wrapping_add(u32::from(c)))
}

/// Why a lookup failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupError {
    /// A table of the object is malformed (the reader's error, with the index it was about).
    Elf(ElfError),
    /// The object has no `DT_SYMTAB`.
    NoSymtab,
    /// The object has no hash table of the style asked for (or none at all).
    NoHashTable,
    /// Symbol `sym` carries version index `index`, which no version definition (or, for a
    /// reference, no version requirement) of its object gives.
    UnknownVersion {
        /// The symbol index.
        sym: u32,
        /// The version index from `versym`.
        index: u16,
    },
    /// A scope names an object index that the object list does not have.
    NoObject(usize),
    /// A strong reference has no definition in its scope.
    Undefined,
    /// The unique-symbol registry could not record a definition (allocation failed).
    NoMemory,
}

/// The diagnostic for [`LookupError::NoMemory`] (after `<object>: `): it names what ran out, since
/// the tables themselves are sound.
pub const UNIQUE_NO_MEMORY: &[u8] = b"cannot allocate memory for the unique symbol table\n";

impl From<ElfError> for LookupError {
    fn from(e: ElfError) -> Self {
        LookupError::Elf(e)
    }
}

/// Which hash table a lookup walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashStyle {
    /// `DT_GNU_HASH` (Bloom filter, buckets, chains).
    Gnu,
    /// `DT_HASH`.
    Sysv,
}

/// Which definitions a request accepts (D-27.11; spec/behaviour/dynlink.md "Symbol binding").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want<'n> {
    /// A relocation's reference without a version (its `versym` index is 0 or 1, or its object has no
    /// `versym`): the definition with the lowest version index, hidden or not, so the base definition
    /// first, then the oldest version.
    Oldest,
    /// A lookup by name alone (`dlsym`): a base or default (not hidden) definition only.
    Default,
    /// A named version (a reference's `vna_other` resolved to its name, or `dlvsym`): the definition of
    /// exactly that version, hidden or not. A base (index 0 or 1) definition never matches a name, and
    /// nothing in an object without `versym` does.
    Version(&'n [u8]),
    /// A relocation's reference with a version (its `versym` index names one): the definition of exactly
    /// that version, hidden or not, or else a base (index 0 or 1) definition, so an unversioned definition
    /// earlier in the scope (the program's, a preloaded object's) interposes on a versioned reference
    /// (probe-settled; spec/behaviour/dynlink.md "Symbol binding"). In an object without `versym` every
    /// definition matches.
    Reference(&'n [u8]),
}

/// One symbol request: a name and the definitions it accepts. The hashes are computed once per request
/// (the SysV one only when an object without a GNU table is searched).
#[derive(Clone, Debug)]
pub struct Request<'n> {
    name: &'n [u8],
    want: Want<'n>,
    gnu: u32,
    sysv: OnceCell<u32>,
    /// The version names found so far by the pass this request belongs to ([`VersionMemo`]).
    memo: Option<&'n VersionMemo>,
    /// The name holds no NUL, so a candidate's name is compared in place ([`Dynamic::string_is`]).
    plain: bool,
    /// For a [`Want::Reference`] whose name is its own object's definition of a version index (no
    /// requirement gives the index): that object's string table address and the index. A definition
    /// in that same object with that index has exactly that version name, so it matches without
    /// finding and comparing the name again.
    origin: Option<(usize, u16)>,
}

impl<'n> Request<'n> {
    /// A request for `name` accepting `want`.
    #[must_use]
    pub fn new(name: &'n [u8], want: Want<'n>) -> Self {
        Request { name, want, gnu: gnu_hash(name), sysv: OnceCell::new(), memo: None, plain: !name.contains(&0), origin: None }
    }

    /// A request for `name`, a string of an object's string table (so without a NUL), whose GNU hash
    /// is `gnu` ([`Dynamic::hashed_string`]), accepting `want`, and the `origin` of its version name
    /// ([`Object::reference_want_origin`]).
    #[must_use]
    pub fn of_table(name: &'n [u8], gnu: u32, want: Want<'n>, origin: Option<(usize, u16)>) -> Self {
        Request { name, want, gnu, sysv: OnceCell::new(), memo: None, plain: true, origin }
    }

    /// This request, finding its definitions' version names through `memo` ([`VersionMemo`]).
    #[must_use]
    // TIER(symbols::lookup): attaches a per-pass VersionMemo to avoid repeated version-table walks.
    pub fn with_memo(mut self, memo: &'n VersionMemo) -> Self {
        self.memo = Some(memo);
        self
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &'n [u8] {
        self.name
    }
    /// What the request accepts.
    #[must_use]
    pub fn want(&self) -> Want<'n> {
        self.want
    }
    fn sysv(&self) -> u32 {
        *self.sysv.get_or_init(|| sysv_hash(self.name))
    }
}

/// Slots of a [`VersionMemo`] (a power of two).
const MEMO_SLOTS: usize = 64;

/// [`MemoSlot`] key bits: a reference's name (else a definition's).
const MEMO_REF: u32 = 1 << 16;
/// [`MemoSlot`] key bits: the name is one of the object's own definitions (else a requirement's).
const MEMO_OWN: u32 = 1 << 17;
/// [`MemoSlot`] key bits: the name's length, from this bit (13 bits; a longer name is not remembered).
const MEMO_LEN_SHIFT: u32 = 18;
/// [`MemoSlot`] key bits: the slot is in use.
const MEMO_USED: u32 = 1 << 31;
/// The [`MemoSlot`] key bits a probe compares: index, walk and use.
const MEMO_MATCH: u32 = 0xffff | MEMO_REF | MEMO_USED;

/// One remembered version name, 16 bytes: the object's string table (its address: the object's
/// identity for the pass), the key (the index; [`MEMO_REF`]: which walk found it; [`MEMO_OWN`]:
/// whose name it is; the length; [`MEMO_USED`]) and where the name starts in that string table.
#[derive(Clone, Copy, Debug, Default)]
struct MemoSlot {
    strtab: usize,
    key: u32,
    off: u32,
}

/// A [`MemoSlot`]'s key bits a probe compares, and its slot, for `index` of the object whose string
/// table is at `base`, as a reference's name or a definition's.
#[inline]
// TIER(symbols::VersionMemo): hashes (index, reference, strtab base) into a direct-mapped slot.
fn memo_key(index: u16, reference: bool, base: usize) -> (u32, usize) {
    let key = u32::from(index) | if reference { MEMO_REF } else { 0 } | MEMO_USED;
    let at = (usize::from(index) ^ usize::from(reference).wrapping_mul(MEMO_SLOTS / 2) ^ (base >> 4) ^ (base >> 10)) & (MEMO_SLOTS - 1);
    (key, at)
}

/// The version names one relocation pass has found, by object and version index, so the walks of
/// the version tables run once per name and not once per symbolic relocation. A direct-mapped cache
/// on the pass's stack: a slot holds an offset in the object's own string table (no lifetime), and a
/// miss falls back to walking the tables. Only found names are remembered. Sized to 64 slots (1 KiB)
/// so programs needing a few dozen C library versions (reference + definition keys) do not thrash.
#[derive(Debug)]
pub struct VersionMemo {
    slots: [Cell<MemoSlot>; MEMO_SLOTS],
}

impl Default for VersionMemo {
    fn default() -> Self {
        VersionMemo { slots: [const { Cell::new(MemoSlot { strtab: 0, key: 0, off: 0 }) }; MEMO_SLOTS] }
    }
}

/// A definition found in one object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Def {
    /// The symbol index in the defining object.
    pub sym: u32,
    /// The symbol.
    pub st: Sym,
    /// Its version index (1, the base, when the object has no `versym` or the entry holds 0).
    pub version: u16,
    /// Whether that version is hidden (not the default).
    pub hidden: bool,
}

/// The size of an `Elf64_Sym`.
const SYM: usize = 24;

/// What a relocation's reference accepts on the quick walk ([`Object::quick_lookup`]):
/// the definition with the lowest version index ([`Want::Oldest`]), or
/// ([`Want::Reference`]) the version `name`, which definition `id` ([`quick_id`]) is known to have
/// (0: none known yet, so a versioned definition's name is compared).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Quick<'n> {
    /// As [`Want::Oldest`].
    Oldest,
    /// As [`Want::Reference`] of `name`.
    Version {
        /// The definition known to have the version, or 0.
        id: u32,
        /// The version's name.
        name: &'n [u8],
    },
}

/// The quick walk's answer in one object.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Probe {
    /// No definition here: the walk goes on to the next object in scope.
    Miss,
    /// This definition.
    Hit(Def),
    /// Only the exact walk decides: a view that was not validated, an entry the validation does not
    /// cover (a name's offset, a version index) that is out of range, a version whose name is missing,
    /// a canonical PLT entry.
    Slow,
}

/// One candidate's verdict in [`Object::quick_lookup`].
enum Step {
    Next,
    Done(Def),
    Slow,
}

/// The quick walk's key of version index `index` defined in object `obj` (its entry in the object
/// list): `(obj + 1) << 16 | index`, never 0; `None` past the 65,534th object.
#[must_use]
#[inline]
// TIER(Object::quick_lookup): packs (object, version index) into a u32 for quick version compare.
pub(crate) fn quick_id(obj: usize, index: u16) -> Option<u32> {
    let o = u32::try_from(obj).ok().filter(|&o| o < 0xffff)?;
    Some(o.wrapping_add(1).wrapping_shl(16) | u32::from(index))
}

/// Whether `a` and `b` hold the same bytes: eight at a time and the last eight overlapping, or two
/// overlapping fours, so a symbol name is compared in a few loads rather than a call.
#[allow(clippy::inline_always)]
#[inline(always)]
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let w8 = |s: &[u8], at: usize| s.get(at..).and_then(<[u8]>::first_chunk::<8>).map(|w| u64::from_ne_bytes(*w));
    let w4 = |s: &[u8], at: usize| s.get(at..).and_then(<[u8]>::first_chunk::<4>).map(|w| u32::from_ne_bytes(*w));
    if n >= 8 {
        let last = n.wrapping_sub(8);
        let mut at = 0;
        while at < last {
            if w8(a, at) != w8(b, at) {
                return false;
            }
            at = at.wrapping_add(8);
        }
        return w8(a, last) == w8(b, last);
    }
    if n >= 4 {
        return w4(a, 0) == w4(b, 0) && w4(a, n.wrapping_sub(4)) == w4(b, n.wrapping_sub(4));
    }
    a == b
}

/// The hash table an [`Object`] walks. The table's mark (`GnuHash::mark`, `SysvHash::mark`) says
/// this is the program's view and the program has canonical PLT entries ([`Object::mark_program`]): it
/// sits in the table's tail padding, so neither this enum nor [`Object`] grows (a fourth variant
/// carrying a GNU table would: the enum's spare discriminant values only fit a SysV-sized payload).
#[derive(Clone, Copy, Debug)]
enum Hash<'a> {
    Gnu(GnuHash<'a>),
    Sysv(SysvHash<'a>),
}

/// The lookup view of one loaded object: its symbol table, one hash table and its version tables.
#[derive(Clone, Copy, Debug)]
pub struct Object<'a> {
    dynm: Dynamic<'a>,
    symtab: Symtab<'a>,
    hash: Hash<'a>,
    versym: Option<Versym<'a>>,
    /// The version tables when `versym` is present ([`Dynamic::versions`]).
    vers: Option<Versions<'a>>,
}

// The loader keeps its views in an inline table on the start-up stack and passes `Scope` by value
// on every lookup: keep both sizes pinned to avoid growing the start-up stack frame.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Object<'static>>() == 0x128 && core::mem::size_of::<Scope<'static>>() == 0x30);

/// Whether `s` is a definition another object may bind: defined, a global, weak or unique binding, a
/// data, code, TLS or IFUNC type, and not hidden or internal.
fn exported(s: &Sym) -> bool {
    s.shndx != SHN_UNDEF
        && matches!(s.bind(), STB_GLOBAL | STB_WEAK | STB_GNU_UNIQUE)
        && matches!(s.kind(), STT_NOTYPE | STT_OBJECT | STT_FUNC | STT_COMMON | STT_TLS | STT_GNU_IFUNC)
        && !matches!(s.visibility(), STV_HIDDEN | STV_INTERNAL)
}

/// Whether the program's symbol `s` is a canonical PLT entry: an undefined global or weak function
/// with a non-zero value, which is the address of the program's PLT entry for it. The gABI ("Symbol
/// Values") makes that entry the function's address for every reference to the address in the
/// process; only the calls through the entry's own slot (`JUMP_SLOT`) go to the definition.
#[must_use]
pub fn canonical_plt(s: &Sym) -> bool {
    s.shndx == SHN_UNDEF && s.value != 0 && s.kind() == STT_FUNC && matches!(s.bind(), STB_GLOBAL | STB_WEAK)
}

impl<'a> Object<'a> {
    /// The object's lookup view, walking the GNU hash table when there is one, else the SysV table.
    ///
    /// # Errors
    ///
    /// [`LookupError::NoSymtab`], [`LookupError::NoHashTable`], or the reader's errors for the symbol,
    /// hash and version tables.
    pub fn new(dynm: Dynamic<'a>) -> Result<Self, LookupError> {
        // One pass over the dynamic entries, and each hash table read once, for every table below.
        // The answers and the order of the errors match requesting each table individually.
        let h = dynm.hashes();
        let style = if h.gnu?.is_some() { HashStyle::Gnu } else { HashStyle::Sysv };
        Self::build(dynm, style, &h)
    }

    /// The object's lookup view, walking the hash table of style `style`.
    ///
    /// # Errors
    ///
    /// As [`Object::new`]; [`LookupError::NoHashTable`] when the object has no table of that style.
    pub fn with_style(dynm: Dynamic<'a>, style: HashStyle) -> Result<Self, LookupError> {
        Self::build(dynm, style, &dynm.hashes())
    }

    /// [`Object::with_style`] from the object's tags `t` and hash tables `h` (public for the trace's
    /// names: see [`Dynamic::tags`]).
    ///
    /// # Errors
    ///
    /// As [`Object::with_style`].
    pub fn build(dynm: Dynamic<'a>, style: HashStyle, h: &Hashes<'a>) -> Result<Self, LookupError> {
        // Counted once for both tables (counting reads every hash bucket).
        let count = h.symbol_count();
        let symtab = dynm.symtab_with(h, count)?.ok_or(LookupError::NoSymtab)?;
        let hash = match style {
            HashStyle::Gnu => Hash::Gnu(h.gnu?.ok_or(LookupError::NoHashTable)?),
            HashStyle::Sysv => Hash::Sysv(h.sysv?.ok_or(LookupError::NoHashTable)?),
        };
        // The version tables, walked whole for `versym`'s checks and kept so a lookup by index does
        // not re-read them; without `DT_VERSYM` the walks below find them
        // each time.
        let (versym, vers) = match dynm.versym_with_versions(count)? {
            Some((v, vers)) => (Some(v), vers),
            None => (None, None),
        };
        let mut o = Object { dynm, symtab, hash, versym, vers };
        o.validate(h);
        Ok(o)
    }

    /// Validates, once at map time, every table the quick walk ([`Object::quick_lookup`]) then reads
    /// without per-access checks (loaded object data is untrusted):
    /// little-endian words; a GNU table whose Bloom word count is a power of two and whose chains all
    /// end below a count no larger than the symbol count; every symbol below that count, and its
    /// `versym` entry, in the mapped bytes; a string table that ends in a NUL. The answer is kept in the
    /// GNU table's tail padding ([`GnuHash::set_quick`]); a view that fails keeps the exact walk
    /// ([`Object::lookup`]) for every request, as before. Entries the validation cannot cover without
    /// reading every symbol (a name's offset, a version index) stay checked per entry by the walk,
    /// which leaves them to the exact walk.
    #[cold]
    #[inline(never)]
    fn validate(&mut self, h: &Hashes<'a>) {
        let ok = self.quick_valid(h);
        if let Hash::Gnu(g) = &mut self.hash {
            g.set_quick(ok);
        }
    }

    /// The checks of [`Object::validate`].
    // TIER(Object::quick_lookup): validates little-endian GNU-hash and symtab invariants once at load.
    fn quick_valid(&self, h: &Hashes<'a>) -> bool {
        let Hash::Gnu(g) = &self.hash else { return false };
        let (syms, be) = self.symtab.raw();
        // A Bloom shift of 32 or more leaves the second bit at bit 0, which the quick walk's 32-bit
        // shift does not give: such a table keeps the exact walk.
        if be || g.big_endian() || self.dynm.big_endian() || !g.bloom_size().is_power_of_two() || g.bloom_shift() >= 32 {
            return false;
        }
        let Some(count) = self.symtab.count() else { return false };
        let Ok(n) = usize::try_from(count) else { return false };
        if n.checked_mul(SYM).is_none_or(|b| b > syms.len()) {
            return false;
        }
        if self.versym.is_some_and(|v| n.checked_mul(2).is_none_or(|b| b > v.raw().0.len())) {
            return false;
        }
        if self.dynm.strtab().and_then(<[u8]>::last) != Some(&0) {
            return false;
        }
        // The GNU table's own count is one past the end of the chain at its highest bucket; every
        // other chain ends before it or runs into that chain, and `GnuHash::symbol_count` checked the
        // buckets (none below `symoffset`) and that chain's words (mapped). Without a SysV table that
        // count is the symbol count already (raised only when every bucket is empty: no chain).
        let covered = if matches!(h.sysv, Ok(Some(_))) { g.symbol_count().ok() } else { Some(count) };
        covered.is_some_and(|c| c <= count)
    }

    /// Symbol `i`, a relocation's reference, over the validated tables:
    /// `None` (the exact path answers) when the view was not validated, or `i` is 0 or at or past the
    /// symbol count.
    #[inline]
    // TIER(Object::symbol): direct little-endian symtab decode on validated objects.
    pub(crate) fn quick_symbol(&self, i: u32) -> Option<Sym> {
        let Hash::Gnu(g) = &self.hash else { return None };
        if !g.quick() || i == 0 || i >= self.symtab.count()? {
            return None;
        }
        let e = self.symtab.raw().0.get(usize::try_from(i).ok()?.wrapping_mul(SYM)..)?.first_chunk::<SYM>()?;
        Some(Sym::decode(e, false))
    }

    /// The version index of symbol `i` of a validated view (below the symbol count,
    /// [`Object::quick_symbol`]): 1 without `versym`; `None` (the exact path reports it) for an index
    /// above the highest one the version tables give.
    #[inline]
    // TIER(Object::version_index): direct little-endian versym decode on validated objects.
    pub(crate) fn quick_version(&self, i: u32) -> Option<u16> {
        let Some(vs) = self.versym else { return Some(VER_NDX_GLOBAL) };
        let e = vs.raw().0.get(usize::try_from(i).ok()?.wrapping_mul(2)..)?.first_chunk::<2>()?;
        let index = u16::from_le_bytes(*e) & !VERSYM_HIDDEN;
        (index <= vs.max_index()).then_some(index)
    }

    /// [`Object::lookup`] of a relocation's reference over the tables [`Object::build`] validated:
    /// `name` (without its NUL), whose GNU hash is `hash`, accepting `want`,
    /// in this object, entry `me` of the object list. The exact walk's answer for the matching
    /// [`Want`] ([`Want::Oldest`], [`Want::Reference`]), or [`Probe::Slow`] where only the exact walk
    /// decides. The tables are read in place, little-endian: a read the validation vouches for is not
    /// checked again (its bounds check, which cannot fail after the validation, reads as "no
    /// candidate"); a name's offset and a version index are checked per candidate.
    #[inline]
    // TIER(Object::lookup): validated in-place GNU-hash lookup avoiding per-read endian/bounds checks.
    pub(crate) fn quick_lookup(&self, me: usize, name: &[u8], hash: u32, want: Quick<'_>) -> Probe {
        let Hash::Gnu(g) = &self.hash else { return Probe::Slow };
        if !g.quick() {
            return Probe::Slow;
        }
        let (tab, chain_at) = g.raw();
        let word = |at: usize| tab.get(at..).and_then(<[u8]>::first_chunk::<4>).map(|w| u32::from_le_bytes(*w));
        // The Bloom word (their count is a power of two) must hold both of the hash's bits.
        let wi = usize::try_from(hash.wrapping_shr(6)).unwrap_or(0) & g.bloom_size().wrapping_sub(1);
        let Some(bloom) = tab.get(wi.wrapping_mul(8)..).and_then(<[u8]>::first_chunk::<8>).map(|w| u64::from_le_bytes(*w)) else { return Probe::Miss };
        let bits = 1u64.wrapping_shl(hash & 63) | 1u64.wrapping_shl(hash.wrapping_shr(g.bloom_shift()) & 63);
        if bloom & bits != bits {
            return Probe::Miss;
        }
        let Some(bucket) = hash.checked_rem(g.nbuckets()).and_then(|b| usize::try_from(b).ok()) else { return Probe::Miss };
        let Some(mut sym) = word(g.bloom_size().wrapping_mul(8).wrapping_add(bucket.wrapping_mul(4))).filter(|&s| s != 0) else { return Probe::Miss };
        let first = usize::try_from(sym.wrapping_sub(g.symoffset())).unwrap_or(usize::MAX);
        let mut at = usize::try_from(chain_at).unwrap_or(usize::MAX).wrapping_add(first.wrapping_mul(4));
        let mut best = None;
        while let Some(w) = word(at) {
            if w | 1 == hash | 1 {
                match self.quick_candidate(me, sym, name, want, &mut best) {
                    Step::Next => {}
                    Step::Done(def) => return Probe::Hit(def),
                    Step::Slow => return Probe::Slow,
                }
            }
            if w & 1 != 0 {
                break;
            }
            sym = sym.wrapping_add(1);
            at = at.wrapping_add(4);
        }
        best.map_or(Probe::Miss, Probe::Hit)
    }

    /// Candidate `sym` of [`Object::quick_lookup`] (its chain word matched the hash), by the rules of
    /// [`Object::lookup`].
    #[inline]
    // TIER(Object::quick_lookup): validates one GNU-hash chain candidate against name and version.
    fn quick_candidate(&self, me: usize, sym: u32, name: &[u8], want: Quick<'_>, best: &mut Option<Def>) -> Step {
        let at = usize::try_from(sym).unwrap_or(usize::MAX);
        let Some(e) = self.symtab.raw().0.get(at.wrapping_mul(SYM)..).and_then(<[u8]>::first_chunk::<SYM>) else { return Step::Next };
        let st = Sym::decode(e, false);
        if !exported(&st) {
            return if self.canonical_entry(sym) { Step::Slow } else { Step::Next };
        }
        // The name in place: the string table ends in a NUL (validated), so a string that starts in
        // it ends in it; one that starts past it is the exact walk's error.
        let tab = self.dynm.strtab().unwrap_or(&[]);
        let Some(rest) = usize::try_from(st.name).ok().and_then(|o| tab.get(o..)).filter(|r| !r.is_empty()) else { return Step::Slow };
        match rest.get(..=name.len()) {
            Some(s) if s.last() == Some(&0) && s.get(..name.len()).is_some_and(|s| same_bytes(s, name)) => {}
            _ => return Step::Next,
        }
        let (version, hidden) = match self.versym {
            None => (VER_NDX_GLOBAL, false),
            Some(vs) => {
                let Some(r) = vs.raw().0.get(at.wrapping_mul(2)..).and_then(<[u8]>::first_chunk::<2>) else { return Step::Next };
                let raw = u16::from_le_bytes(*r);
                if raw & !VERSYM_HIDDEN > vs.max_index() {
                    return Step::Slow;
                }
                (raw & !VERSYM_HIDDEN, raw & VERSYM_HIDDEN != 0)
            }
        };
        let version = if version == VER_NDX_LOCAL { VER_NDX_GLOBAL } else { version };
        let def = Def { sym, st, version, hidden };
        match want {
            Quick::Oldest => {
                if best.is_none_or(|b| version < b.version) {
                    *best = Some(def);
                }
                Step::Next
            }
            Quick::Version { id, name: wanted } => {
                if self.versym.is_none() {
                    return Step::Done(def);
                }
                if version > VER_NDX_GLOBAL {
                    // The version by index: the definition the reference's version is known to be.
                    if quick_id(me, version) == Some(id) {
                        return Step::Done(def);
                    }
                    return self.quick_version_named(version, wanted, def);
                }
                if best.is_none() {
                    *best = Some(def);
                }
                Step::Next
            }
        }
    }

    /// A versioned candidate of [`Object::quick_candidate`] whose definition is not the one the
    /// reference's version is known to be: its version's name decides, as in the exact walk
    /// ([`Want::Reference`]); an index whose name the tables do not give is the exact walk's error.
    #[cold]
    #[inline(never)]
    // TIER(Object::quick_candidate): cold string-name version check when quick_id does not match.
    fn quick_version_named(&self, version: u16, wanted: &[u8], def: Def) -> Step {
        match self.def_version_name(version) {
            Ok(Some(n)) if n == wanted => Step::Done(def),
            Ok(Some(_)) => Step::Next,
            Ok(None) | Err(_) => Step::Slow,
        }
    }

    /// Whether the exact walk ([`lookup`]) finds the name of definition version `version` without an
    /// error, as it does for an `STB_GNU_UNIQUE` definition's registry key: the quick walk leaves a
    /// definition whose name is an error to it.
    #[cold]
    #[inline(never)]
    pub(crate) fn unique_version_ok(&self, version: u16) -> bool {
        self.def_version_name(version).is_ok()
    }

    /// Makes this view the program's: its canonical PLT entries ([`canonical_plt`]) define their
    /// functions for every lookup. Only the program has them (gABI "Symbol Values": the executable
    /// file's PLT); a shared object's undefined symbols stay references whatever their value. A
    /// `JUMP_SLOT` must not bind such an entry (the entry is itself the slot's caller): the relocator
    /// takes those through its own path when [`Object::has_canonical_plt`] says there are entries.
    ///
    /// The entries are found once here, among the symbols the hash table covers (a GNU table leaves
    /// out the symbols below `symoffset`, which a linker gives only to plain references); a program
    /// without one keeps the plain view. In place: only the table's mark byte is written (taking and
    /// returning the view by value copied all of it).
    #[inline(never)]
    pub fn mark_program(&mut self) {
        let first = match &self.hash {
            Hash::Gnu(g) => g.symoffset(),
            Hash::Sysv(_) => 1,
        };
        let count = self.symtab.count().unwrap_or(0);
        let canonical = (first..count).any(|i| self.symtab.get(i).is_ok_and(|s| canonical_plt(&s)));
        match &mut self.hash {
            Hash::Gnu(g) => g.set_mark(canonical),
            Hash::Sysv(s) => s.set_mark(canonical),
        }
    }

    /// Whether this is the program's view and the program has canonical PLT entries
    /// ([`Object::mark_program`]).
    #[must_use]
    pub fn has_canonical_plt(&self) -> bool {
        match self.hash {
            Hash::Gnu(g) => g.mark(),
            Hash::Sysv(s) => s.mark(),
        }
    }

    /// Whether symbol `i`, a hash candidate that is not an exported definition, is one of the
    /// program's canonical PLT entries ([`Object::mark_program`]). Cold and out of line: a lookup reaches
    /// it only for such a candidate, so the flag's read (a match on the hash table) stays off the
    /// walk. It takes the index and reads the symbol again, so the caller need not keep the symbol
    /// in memory to pass it by reference on every candidate.
    #[cold]
    #[inline(never)]
    fn canonical_entry(&self, i: u32) -> bool {
        self.has_canonical_plt() && self.symtab.get(i).is_ok_and(|s| canonical_plt(&s))
    }

    /// The version tables `Object::build` checked with `versym` (`None` without `versym`, or when a
    /// count does not fit 32 bits).
    pub(crate) fn versions(&self) -> Option<Versions<'a>> {
        self.vers
    }

    /// The dynamic section the view reads.
    #[must_use]
    pub fn dynamic(&self) -> Dynamic<'a> {
        self.dynm
    }

    /// The symbol table.
    #[must_use]
    pub fn symtab(&self) -> Symtab<'a> {
        self.symtab
    }

    /// The name of version index `index` in this object's definitions (`None` for 0 and 1, which name no
    /// version, and for an index no definition gives).
    ///
    /// # Errors
    ///
    /// The reader's errors for the version definitions.
    pub fn version_name(&self, index: u16) -> Result<Option<&'a [u8]>, LookupError> {
        if index <= VER_NDX_GLOBAL {
            return Ok(None);
        }
        if let Some(v) = self.vers {
            return Ok(v.def_name(&self.dynm, index)?);
        }
        let Some(defs) = self.dynm.verdef()? else { return Ok(None) };
        for d in defs {
            let d = d?;
            if d.ndx & !VERSYM_HIDDEN == index {
                return Ok(d.names().next().transpose()?.map(|a| a.name));
            }
        }
        Ok(None)
    }

    /// What this object's reference through symbol `sym` accepts: [`Want::Oldest`] without a version,
    /// else [`Want::Reference`] to the version its `versym` index names (a requirement's `vna_other`, or
    /// one of the object's own definitions).
    ///
    /// # Errors
    ///
    /// The reader's errors, or [`LookupError::UnknownVersion`] for an index neither table gives.
    pub fn reference_want(&self, sym: u32) -> Result<Want<'a>, LookupError> {
        self.reference_want_with(sym, None)
    }

    /// [`Object::reference_want`], finding the name through `memo` when there is one.
    ///
    /// # Errors
    ///
    /// As [`Object::reference_want`].
    pub fn reference_want_with(&self, sym: u32, memo: Option<&VersionMemo>) -> Result<Want<'a>, LookupError> {
        let Some(vs) = self.versym else { return Ok(Want::Oldest) };
        let index = vs.get(sym)?.index;
        if index <= VER_NDX_GLOBAL {
            return Ok(Want::Oldest);
        }
        self.memo_name(memo, index, true)?.map(Want::Reference).ok_or(LookupError::UnknownVersion { sym, index })
    }

    /// [`Object::reference_want_with`], and the request's origin ([`Request::of_table`]): this
    /// object's string table address and the version index, when the name is one of this object's
    /// own definitions (no requirement gives the index), else `None`.
    ///
    /// # Errors
    ///
    /// As [`Object::reference_want`].
    pub fn reference_want_origin(&self, sym: u32, memo: &VersionMemo) -> Result<(Want<'a>, Option<(usize, u16)>), LookupError> {
        let Some(vs) = self.versym else { return Ok((Want::Oldest, None)) };
        let index = vs.get(sym)?.index;
        if index <= VER_NDX_GLOBAL {
            return Ok((Want::Oldest, None));
        }
        // The reference side answers from this object's own definitions only when no requirement
        // gives the index; a definition of this object with this index then has exactly that name
        // (the definition side asks its own definitions first).
        let (name, own) = self.memo_name_from(Some(memo), index, true)?.ok_or(LookupError::UnknownVersion { sym, index })?;
        let origin = if own { self.dynm.strtab().map(|t| (t.as_ptr().addr(), index)) } else { None };
        Ok((Want::Reference(name), origin))
    }

    /// The version name a reference with index `index` names: a requirement's, else one of the
    /// object's own definitions (`true`: the name is the definition's).
    fn reference_name(&self, index: u16) -> Result<Option<(&'a [u8], bool)>, LookupError> {
        if let Some(name) = self.needed_version_name(index)? {
            return Ok(Some((name, false)));
        }
        Ok(self.version_name(index)?.map(|n| (n, true)))
    }

    /// [`Object::reference_name`] (`reference`) or [`Object::def_version_name`] of `index`, through
    /// `memo` ([`VersionMemo`]) when there is one.
    // TIER(Object::def_version_name): resolves a version name through VersionMemo when provided.
    fn memo_name(&self, memo: Option<&VersionMemo>, index: u16, reference: bool) -> Result<Option<&'a [u8]>, LookupError> {
        Ok(self.memo_name_from(memo, index, reference)?.map(|(n, _)| n))
    }

    /// [`Object::memo_name`], and whether the name is one of this object's own definitions (else a
    /// requirement's).
    #[inline]
    // TIER(Object::def_version_name_from): inline VersionMemo hit check fronting memo_fill.
    fn memo_name_from(&self, memo: Option<&VersionMemo>, index: u16, reference: bool) -> Result<Option<(&'a [u8], bool)>, LookupError> {
        // The hit, inline in each caller; a miss (once per name and pass) walks the tables in
        // `memo_fill`.
        if let (Some(memo), Some(tab)) = (memo, self.dynm.strtab()) {
            let base = tab.as_ptr().addr();
            let (key, at) = memo_key(index, reference, base);
            if let Some(s) = memo.slots.get(at).map(Cell::get)
                && s.key & MEMO_MATCH == key && s.strtab == base {
                    let off = usize::try_from(s.off).unwrap_or(usize::MAX);
                    let len = usize::try_from(s.key >> MEMO_LEN_SHIFT).unwrap_or(0) & 0x1fff;
                    if let Some(name) = off.checked_add(len).and_then(|end| tab.get(off..end)) {
                        return Ok(Some((name, s.key & MEMO_OWN != 0)));
                    }
                }
        }
        self.memo_fill(memo, index, reference)
    }

    /// [`Object::memo_name_from`] by the walks, remembering a found name in `memo` when there is one.
    #[cold]
    #[inline(never)]
    // TIER(Object::memo_name_from): cold version-table walk populating VersionMemo on miss.
    fn memo_fill(&self, memo: Option<&VersionMemo>, index: u16, reference: bool) -> Result<Option<(&'a [u8], bool)>, LookupError> {
        let found = if reference { self.reference_name(index)? } else { self.def_version_name_from(index)? };
        let (Some(memo), Some(tab), Some((n, own))) = (memo, self.dynm.strtab(), found) else { return Ok(found) };
        let base = tab.as_ptr().addr();
        let (key, at) = memo_key(index, reference, base);
        let off = n.as_ptr().addr().wrapping_sub(base);
        if let (Some(slot), true) = (memo.slots.get(at), off.checked_add(n.len()).is_some_and(|end| end <= tab.len()))
            && let (Ok(off), Ok(len @ 0..0x2000)) = (u32::try_from(off), u32::try_from(n.len())) {
                slot.set(MemoSlot { strtab: base, key: key | if own { MEMO_OWN } else { 0 } | len << MEMO_LEN_SHIFT, off });
            }
        Ok(found)
    }

    /// The name of version index `index` among this object's requirements (the `vna_other` of a
    /// `DT_VERNEED` entry), `None` when no requirement has it.
    fn needed_version_name(&self, index: u16) -> Result<Option<&'a [u8]>, LookupError> {
        if let Some(v) = self.vers {
            return Ok(v.need_name(&self.dynm, index)?);
        }
        if let Some(needs) = self.dynm.verneed()? {
            for n in needs {
                for a in n?.auxes() {
                    let a = a?;
                    if a.other & !VERSYM_HIDDEN == index {
                        return Ok(Some(a.name));
                    }
                }
            }
        }
        Ok(None)
    }

    /// The version name of a definition's `versym` index: one of the object's own definitions, else
    /// a requirement. A program's `COPY` relocation defines the copied symbol in the program with the
    /// index of the version it needs from the provider, and the provider's own references bind to
    /// that copy by that version (index space shared by `DT_VERDEF` and `DT_VERNEED`).
    fn def_version_name(&self, index: u16) -> Result<Option<&'a [u8]>, LookupError> {
        Ok(self.def_version_name_from(index)?.map(|(n, _)| n))
    }

    /// [`Object::def_version_name`], and whether the name is one of this object's own definitions
    /// (else a requirement's).
    fn def_version_name_from(&self, index: u16) -> Result<Option<(&'a [u8], bool)>, LookupError> {
        match self.version_name(index)? {
            Some(name) => Ok(Some((name, true))),
            None if index > VER_NDX_GLOBAL => Ok(self.needed_version_name(index)?.map(|n| (n, false))),
            None => Ok(None),
        }
    }

    /// The GNU table's Bloom test for `req` ([`GnuHash::bloom`]): `Some(false)` when it rejects the
    /// name, `Some(true)` when it passes; `None` for a SysV table or a Bloom word that cannot be read.
    #[inline(always)]
    fn bloom(&self, req: &Request<'_>) -> Option<bool> {
        match &self.hash {
            Hash::Gnu(g) => g.bloom(req.gnu),
            Hash::Sysv(_) => None,
        }
    }

    /// The candidates for `req` in the hash chain, as symbol indices (one error ends the walk); a GNU
    /// table's Bloom test has passed ([`Object::lookup_in`]).
    fn for_each_candidate(&self, req: &Request<'_>, mut f: impl FnMut(u32) -> Result<bool, LookupError>) -> Result<(), LookupError> {
        match self.hash {
            Hash::Gnu(g) => g.chain_candidates(req.gnu, f)?,
            Hash::Sysv(s) => {
                for i in s.chain(req.sysv()) {
                    if f(i?)? {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    /// The definition of `req` in this object, by the rules of [`Want`].
    ///
    /// # Errors
    ///
    /// The reader's errors for the hash chain, symbol, string and version tables, and
    /// [`LookupError::UnknownVersion`] for a definition whose version index no definition gives.
    pub fn lookup(&self, req: &Request<'_>) -> Result<Option<Def>, LookupError> {
        self.lookup_in(req, false)
    }

    /// [`Object::lookup`]; `chain_only`: the scope walk ran the Bloom test and it passed, so the walk
    /// starts at the hash chain ([`Object::bloom`]).
    fn lookup_in(&self, req: &Request<'_>, chain_only: bool) -> Result<Option<Def>, LookupError> {
        if !chain_only
            && let Hash::Gnu(g) = &self.hash
                && !g.bloom_checked(req.gnu)? {
                    return Ok(None);
                }
        let mut best: Option<Def> = None;
        self.for_each_candidate(req, |i| {
            let st = self.symtab.get(i)?;
            if !(exported(&st) || self.canonical_entry(i)) {
                return Ok(false);
            }
            let same = if req.plain { self.dynm.string_is(st.name, req.name)? } else { self.dynm.string(u64::from(st.name))? == req.name };
            if !same {
                return Ok(false);
            }
            let (version, hidden) = match self.versym {
                None => (VER_NDX_GLOBAL, false),
                Some(vs) => {
                    let v = vs.get(i)?;
                    (v.index, v.hidden)
                }
            };
            let version = if version == VER_NDX_LOCAL { VER_NDX_GLOBAL } else { version };
            let def = Def { sym: i, st, version, hidden };
            match req.want {
                Want::Oldest => {
                    if best.is_none_or(|b| version < b.version) {
                        best = Some(def);
                    }
                    Ok(false)
                }
                Want::Default => {
                    let ok = version == VER_NDX_GLOBAL || !hidden;
                    if ok {
                        best = Some(def);
                    }
                    Ok(ok)
                }
                Want::Version(name) => {
                    // An object without `versym` defines no version (each definition reads as
                    // base, index 1), so a named version never matches there (`dlvsym`:
                    // spec/behaviour/dynlink.md, "dlvsym missing version ... also for an object
                    // without versions"). Relocations use `Reference`, which stays permissive
                    // (D-27.11).
                    let ok = version > VER_NDX_GLOBAL
                        && self.def_version_name(version)?.ok_or(LookupError::UnknownVersion { sym: i, index: version })? == name;
                    if ok {
                        best = Some(def);
                    }
                    Ok(ok)
                }
                Want::Reference(name) => {
                    let mine = |&(tab, index): &(usize, u16)| index == version && self.dynm.strtab().is_some_and(|t| t.as_ptr().addr() == tab);
                    let exact = self.versym.is_none()
                        || (version > VER_NDX_GLOBAL && req.origin.as_ref().is_some_and(mine))
                        || (version > VER_NDX_GLOBAL
                            && self.memo_name(req.memo, version, false)?.ok_or(LookupError::UnknownVersion { sym: i, index: version })? == name);
                    if exact {
                        best = Some(def);
                    } else if version == VER_NDX_GLOBAL && best.is_none() {
                        // A base definition matches, but an exact one later in the chain wins.
                        best = Some(def);
                    }
                    Ok(exact)
                }
            }
        })?;
        Ok(best)
    }
}

/// An ordered list of objects to search (indices into the namespace's object list): `first`, then
/// `second`, leaving out `exclude` (design §5).
#[derive(Clone, Copy, Debug, Default)]
pub struct Scope<'s> {
    first: &'s [usize],
    second: &'s [usize],
    exclude: Option<usize>,
}

impl<'s> Scope<'s> {
    /// The global scope alone: the main program, its dependencies in load order and the `RTLD_GLOBAL`
    /// objects in order (`RTLD_DEFAULT`, and the relocations of objects in the global scope).
    #[must_use]
    pub fn global(global: &'s [usize]) -> Self {
        Scope { first: global, second: &[], exclude: None }
    }

    /// The scope of an object loaded by `dlopen`: the global scope, then its local scope (the object's
    /// dependency tree, `local`); with `RTLD_DEEPBIND` the local scope comes first.
    #[must_use]
    pub fn group(global: &'s [usize], local: &'s [usize], deepbind: bool) -> Self {
        if deepbind { Scope { first: local, second: global, exclude: None } } else { Scope { first: global, second: local, exclude: None } }
    }

    /// `RTLD_NEXT` from `caller`: the objects after it in the global scope, or, for an object only in a
    /// local scope, the objects after it there; `None` when `caller` is in neither.
    #[must_use]
    pub fn next(global: &'s [usize], local: &'s [usize], caller: usize) -> Option<Self> {
        let after = |l: &'s [usize]| l.iter().position(|&o| o == caller).and_then(|p| l.get(p.checked_add(1)?..));
        after(global).or_else(|| after(local)).map(|first| Scope { first, second: &[], exclude: None })
    }

    /// This scope without object `obj` (a COPY relocation's lookup leaves out the program itself).
    #[must_use]
    pub fn excluding(self, obj: usize) -> Self {
        Scope { exclude: Some(obj), ..self }
    }

    /// The object indices in search order.
    pub fn iter(&self) -> impl Iterator<Item = usize> + 's {
        let ex = self.exclude;
        self.first.iter().chain(self.second.iter()).copied().filter(move |&o| Some(o) != ex)
    }
}

/// A definition and the object (index into the object list) that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// The defining object.
    pub obj: usize,
    /// The definition.
    pub def: Def,
}

/// The namespace's table of `STB_GNU_UNIQUE` definitions, keyed by name and version name (empty for
/// an unversioned definition). The first definition looked up wins for the namespace; the owner of the
/// table also marks that object as not unloadable (design §5).
pub trait UniqueRegistry {
    /// The definition recorded for (`name`, `version`), if any.
    fn find(&self, name: &[u8], version: &[u8]) -> Option<Found>;
    /// Records `found` for (`name`, `version`).
    ///
    /// # Errors
    ///
    /// [`LookupError::NoMemory`] when the table cannot grow.
    fn record(&mut self, name: &[u8], version: &[u8], found: Found) -> Result<(), LookupError>;
    /// A relocation of object `by` was bound to `found` (any binding, unique or not): `dlopen` keeps
    /// the definer loaded while `by` is (probe `== close` C-3). Nothing by default.
    fn bound(&mut self, _by: usize, _found: &Found) {}
    /// Whether this registry answers every unique name by scope order alone ([`ScopeOrder`]): the first
    /// definition in the scope is then the answer, so the quick walk of a relocation needs no table.
    /// False by default: the exact walk consults the registry.
    fn scope_ordered(&self) -> bool {
        false
    }
}

/// The registry of a load whose every lookup searches one scope in one order (the start: each
/// relocation looks in the global scope, a `COPY` without the program). The first object in that
/// order that defines a unique name is its definition for every reference, so the order itself is
/// the table: nothing is recorded, and no count of unique names can exhaust it (an object with
/// hundreds of unique definitions, as C++ libraries have, loads like any other). `dlopen` later
/// finds the start's definition the same way, as the first in the start's global scope.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScopeOrder;

impl UniqueRegistry for ScopeOrder {
    fn find(&self, _: &[u8], _: &[u8]) -> Option<Found> {
        None
    }
    fn record(&mut self, _: &[u8], _: &[u8], _: Found) -> Result<(), LookupError> {
        Ok(())
    }
    fn scope_ordered(&self) -> bool {
        true
    }
}

/// The first definition of `req` in `scope` (object indices into `objects`). The first object in scope
/// order that defines the name wins, whether its definition is weak or strong. An `STB_GNU_UNIQUE`
/// definition is replaced by the one `unique` holds for its name and version, or recorded there.
///
/// # Errors
///
/// [`LookupError::NoObject`] for a scope index past `objects`, each object's [`Object::lookup`] errors,
/// and [`LookupError::NoMemory`] from the registry.
pub fn lookup(objects: &[Object<'_>], scope: Scope<'_>, req: &Request<'_>, unique: &mut dyn UniqueRegistry) -> Result<Option<Found>, LookupError> {
    for o in scope.iter() {
        let obj = objects.get(o).ok_or(LookupError::NoObject(o))?;
        // Test the Bloom word inline in the scope walk so a rejected GNU-hashed object costs no
        // lookup call; a SysV table or an unreadable Bloom word takes the full lookup.
        let chain_only = match obj.bloom(req) {
            Some(false) => continue,
            Some(true) => true,
            None => false,
        };
        let Some(def) = obj.lookup_in(req, chain_only)? else { continue };
        let found = Found { obj: o, def };
        if def.st.bind() == STB_GNU_UNIQUE {
            let version = obj.def_version_name(def.version)?.unwrap_or(&[]);
            if let Some(first) = unique.find(req.name, version) {
                return Ok(Some(first));
            }
            unique.record(req.name, version, found)?;
        }
        return Ok(Some(found));
    }
    Ok(None)
}

/// How a reference binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// To this definition.
    Defined(Found),
    /// A weak reference without a definition: its value is 0.
    WeakUndefined,
}

/// [`lookup`] for a reference: `weak` says the reference is `STB_WEAK`, which may stay undefined.
///
/// # Errors
///
/// [`LookupError::Undefined`] for a strong reference without a definition, and the [`lookup`] errors.
pub fn resolve(objects: &[Object<'_>], scope: Scope<'_>, req: &Request<'_>, weak: bool, unique: &mut dyn UniqueRegistry) -> Result<Binding, LookupError> {
    match lookup(objects, scope, req, unique)? {
        Some(f) => Ok(Binding::Defined(f)),
        None if weak => Ok(Binding::WeakUndefined),
        None => Err(LookupError::Undefined),
    }
}
