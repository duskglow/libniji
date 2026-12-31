//! Static TLS of the initially loaded objects (plan/ph14/design.md §7, D-27.20).
//!
//! Trace: s22_6_c_4 (language-level TLS: each thread its own instance), s27_3_c_0 (`__tls_get_addr`:
//! the address of a TLS variable from a module ID and an offset). The layout, the surplus and the
//! thread-block slots: no spec clause (Drepper, "ELF Handling For Thread-Local Storage" §3.4; x86-64
//! psABI §3.4.6 and §4.4.1).
//!
//! Two layers: (1) pure logic over the arch table (layout with the surplus and alignments, the TLS
//! relocation arithmetic, the dtv and `__tls_get_addr`'s lookup with its generation check); (2) the
//! built `ld.so` running a `-nostdlib` program and two libraries with TLS of different alignments
//! (4 to 64 bytes) through every model (LE, IE, GD, LD), checking `.tdata` contents, zero `.tbss`,
//! alignment, that the models agree on one variable's address, and the canary and pointer guard;
//! (3) the built `ld.so` loaded as a library by a program of the host C library, whose thread blocks
//! `__tls_get_addr` must not read (D-X.58).
// ARCH(x86_64): the corpus is built by the host toolchain; the arithmetic is the x86-64 psABI's.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

#[path = "../../core/tests/helpers/exec_stage.rs"]
mod exec_stage;

use std::path::{Path, PathBuf};
use std::process::Command;

use niji_ld::arch::{Arch, Native, RelocKind, TlsOperands};
use niji_ld::tls::{self, Module, Placed};

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

fn tools_ok() -> bool {
    let ok = ["cc", "readelf"].iter().all(|t| Command::new(t).arg("--version").output().is_ok_and(|o| o.status.success()));
    if !ok {
        eprintln!("SKIP: no system C compiler or readelf to build and inspect the corpus");
    }
    ok
}

fn product() -> Option<PathBuf> {
    let p = target().join("niji").join(Native::INTERP);
    if p.exists() {
        return Some(p);
    }
    eprintln!("SKIP: {} not built (run cargo xtask so)", p.display());
    None
}

// ------------------------------------------------------------------ (1) pure logic

/// no spec clause (Drepper §3.4.2): variant II offsets in load order, each block aligned, the
/// program's block ending at TP, the 64 KiB surplus below the last block, module IDs skipping
/// objects without TLS.
#[test]
fn tls_layout_variant_ii_offsets_alignment_and_surplus() {
    let m = |memsz, align, vaddr| Some(Module { vaddr, filesz: 0, memsz, align });
    let mods = [m(12, 4, 0x2000), m(100, 64, 0x3000), None, m(8, 16, 0x4008), m(1, 0, 0x5000)];
    let mut out = [None; 5];
    let a = tls::layout::<Native>(&mods, &mut out, Native::TCB_SIZE, tls::SURPLUS).unwrap();
    let p = |module, tp_offset| Some(Placed { module, tp_offset });
    // 12 -> 12; round_up(12 + 100, 64) = 128; r = 8: round_up(128 + 8 + 8, 16) - 8 = 136; 137.
    assert_eq!(out, [p(1, -12), p(2, -128), None, p(3, -136), p(4, -137)]);
    for (o, md) in out.iter().zip(&mods) {
        if let (Some(o), Some(md)) = (o, md) {
            let al = md.align.max(1) as i64;
            assert_eq!((o.tp_offset - (md.vaddr as i64 % al)).rem_euclid(al), 0, "module {} keeps its alignment and remainder", o.module);
        }
    }
    assert_eq!(a.align, 64);
    assert_eq!(a.modules, 4);
    assert!(a.tp >= 137 + tls::SURPLUS, "the surplus lies below the last block (tp {})", a.tp);
    assert_eq!(a.tp % 64, 0);
    assert_eq!(a.dtv, a.tp + Native::TCB_SIZE);
    assert_eq!(a.dtv_words, tls::DTV_HEADER + 4);
    assert_eq!(a.len, a.dtv + 8 * a.dtv_words);
    // No TLS anywhere: no module, still a thread block and a dtv.
    let none = tls::layout::<Native>(&[None, None], &mut [None; 2], Native::TCB_SIZE, 0).unwrap();
    assert_eq!((none.tp, none.modules, none.dtv_words), (0, 0, tls::DTV_HEADER));
    assert_eq!(tls::layout::<Native>(&[m(8, 24, 0)], &mut [None], Native::TCB_SIZE, 0), Err(tls::TlsError::Align(0)));
    let bad = [Some(Module { vaddr: 0, filesz: 9, memsz: 8, align: 8 })];
    assert_eq!(tls::layout::<Native>(&bad, &mut [None], Native::TCB_SIZE, 0), Err(tls::TlsError::Size(0)));
    assert_eq!(tls::layout::<Native>(&[m(u64::MAX, 8, 0)], &mut [None], Native::TCB_SIZE, 0), Err(tls::TlsError::Overflow));
    assert_eq!(tls::layout::<Native>(&mods, &mut [None; 2], Native::TCB_SIZE, 0), Err(tls::TlsError::Args));
}

/// no spec clause (Drepper §3.4.1): Variant I layout handles `p_vaddr % p_align > off` without
/// spurious underflow, preserves `(start % align) == (p_vaddr % align)` for every module, and
/// `dynamic_word`/`dynamic_layout` round-trip alignment and remainder cleanly.
#[test]
fn tls_layout_variant_i_remainder_above_offset() {
    struct VarI;
    impl Arch for VarI {
        const NAME: &'static str = "var1";
        const E_MACHINE: u16 = Native::E_MACHINE;
        const EI_CLASS: u8 = Native::EI_CLASS;
        const EI_DATA: u8 = Native::EI_DATA;
        const INTERP: &'static str = Native::INTERP;
        fn classify(r_type: u32) -> RelocKind { Native::classify(r_type) }
        fn features(aux: &niji_kernel::auxv::Auxv<'_>, m: &impl niji_kernel::machine::Machine) -> niji_rt::cpu::Features {
            Native::features(aux, m)
        }
        const BASE_PAGE: u64 = Native::BASE_PAGE;
        const USER_END: u64 = Native::USER_END;
        const LIB: &'static str = Native::LIB;
        const SYSTEM_DIRS: &'static [&'static str] = Native::SYSTEM_DIRS;
        const CACHE_FLAGS: u32 = Native::CACHE_FLAGS;
        fn hwcaps(f: &niji_rt::cpu::Features) -> &'static [&'static [u8]] { Native::hwcaps(f) }
        fn platform(f: &niji_rt::cpu::Features, intel: fn() -> bool) -> &'static str { Native::platform(f, intel) }
        const TLS_VARIANT: niji_ld::arch::TlsVariant = niji_ld::arch::TlsVariant::I;
        const TCB_SIZE: u64 = 16;
        const TCB_ALIGN: u64 = 16;
        const SELF_SLOT: Option<u64> = None;
        const DTV_SLOT: u64 = 0;
        const STACK_GUARD_SLOT: Option<u64> = None;
        const POINTER_GUARD_SLOT: Option<u64> = None;
        const DTP_BIAS: u64 = 0;
        const TP_BIAS: i64 = 0;
    }

    let m = |memsz, align, vaddr| Some(Module { vaddr, filesz: 0, memsz, align });
    // First module has r = 32 > off (16); second has r = 8 < off % 64 (40); third matches r == off % 16.
    let mods = [m(8, 64, 0x1020), m(12, 64, 0x2008), m(4, 16, 0x3004), m(5, 1, 0x4007)];
    let mut out = [None; 4];
    let a = tls::layout::<VarI>(&mods, &mut out, VarI::TCB_SIZE, 64).unwrap();
    let p = |module, tp_offset| Some(Placed { module, tp_offset });
    assert_eq!(out, [p(1, 32), p(2, 72), p(3, 84), p(4, 88)]);
    let mut prev_end = VarI::TCB_SIZE;
    for (o, md) in out.iter().zip(&mods) {
        let (o, md) = (o.unwrap(), md.unwrap());
        let start = u64::try_from(o.tp_offset).unwrap();
        let align = md.align.max(1);
        assert!(start >= prev_end, "module {} overlaps previous block", o.module);
        assert_eq!(start % align, md.vaddr % align, "module {} remainder mismatch", o.module);
        prev_end = start + md.memsz;
    }
    assert_eq!((a.tp, a.used, a.align, a.modules), (0, 93, 64, 4));
    assert_eq!(tls::layout::<VarI>(&[m(u64::MAX, 8, 0)], &mut [None], VarI::TCB_SIZE, 0), Err(tls::TlsError::Overflow));

    for (align, vaddr, want) in [
        (0u64, 0x123u64, (1u64, 0u64)),
        (1, 0x123, (1, 0)),
        (64, 0x1028, (64, 0x28)),
        (8192, 0x3040, (8192, 0x1040)),
        (1 << 55, (1 << 55) + 0x12345, (1 << 55, 0x12345)),
    ] {
        let w = tls::dynamic_word(align, vaddr).unwrap();
        assert_eq!(tls::dynamic_layout(w), Some(want));
        assert_eq!(tls::dynamic_align(w), Some(want.0));
    }
    assert_eq!(tls::dynamic_word(24, 0), None);
    assert_eq!(tls::dynamic_word(1 << 56, 0), None);
    assert_eq!(tls::dynamic_layout(u64::from_ne_bytes((-64i64).to_ne_bytes())), None);
    assert_eq!(tls::dynamic_layout(0), None);
}

/// no spec clause (plan/ph14/dl-16-dlopen.md §5): places in the static surplus for
/// `dlopen`ed modules. First fit nearest the thread pointer; each block keeps its alignment and
/// `p_vaddr` remainder; a gap an alignment left is used by a later block; blocks never overlap and
/// stay inside the surplus; an alignment above the thread pointer's (or not a power of two), a
/// block larger than its image's file part allows, and an exhausted table are refused; `rollback`
/// gives back the places made after its mark.
#[test]
fn tls_surplus_first_fit_alignment_gap_reuse_and_rollback() {
    let m = |memsz, align, vaddr| Module { vaddr, filesz: 0, memsz, align };
    let (lo, hi, tpa) = (100u64, 1100u64, 64u64);
    let mut s = tls::Surplus::<[tls::Place; 8]>::default();
    let put = |s: &mut tls::Surplus<[tls::Place; 8]>, md: Module| s.place::<Native>(lo, hi, tpa, &md);
    assert!(s.is_empty());
    assert_eq!(put(&mut s, m(10, 1, 0)), Some(-110), "at the surplus's start");
    // Remainder 8 modulo 64: TP - d == 8 (mod 64) for the nearest d >= 110 + 8, d = 120.
    assert_eq!(put(&mut s, m(8, 64, 0x1008)), Some(-120), "alignment and p_vaddr remainder");
    assert_eq!(put(&mut s, m(2, 2, 0)), Some(-112), "the gap [110, 112) the alignment left");
    assert_eq!(put(&mut s, m(8, 128, 0)), None, "an alignment above the thread pointer's");
    assert_eq!(put(&mut s, m(8, 24, 0)), None, "an alignment that is not a power of two");
    assert_eq!(put(&mut s, Module { vaddr: 0, filesz: 9, memsz: 8, align: 1 }), None, "p_filesz > p_memsz");
    let mark = s.len();
    assert_eq!(mark, 3);
    assert_eq!(put(&mut s, m(980, 1, 0)), Some(-1100), "up to the surplus's end");
    assert_eq!(put(&mut s, m(1, 1, 0)), None, "no byte left");
    s.rollback(mark);
    assert_eq!(s.len(), 3);
    assert_eq!(put(&mut s, m(500, 1, 0)), Some(-620), "a place taken back is used again");
    let mut two = tls::Surplus::<[tls::Place; 2]>::default();
    assert!(two.place::<Native>(lo, hi, tpa, &m(1, 1, 0)).is_some() && two.place::<Native>(lo, hi, tpa, &m(1, 1, 0)).is_some());
    assert!(two.is_full());
    assert_eq!(two.place::<Native>(lo, hi, tpa, &m(1, 1, 0)), None, "every place taken");
}

/// A store that grows: the first places are kept and later ones go past
/// its first length.
struct GrowStore(Vec<tls::Place>);
impl AsRef<[tls::Place]> for GrowStore {
    fn as_ref(&self) -> &[tls::Place] {
        &self.0
    }
}
impl AsMut<[tls::Place]> for GrowStore {
    fn as_mut(&mut self) -> &mut [tls::Place] {
        &mut self.0
    }
}

/// no spec clause (no fixed count of modules loaded later):
/// a surplus whose store is full takes no place until the store grows, then places past the first
/// length first fit as before, the earlier ones kept; module IDs past 512 are handed out only when
/// the caller's words hold their free bits, released IDs past 512 are taken again lowest first, and
/// an ID given back past 512 is reused.
#[test]
fn tls_surplus_and_module_ids_past_the_in_place_room() {
    let m = Module { vaddr: 0, filesz: 0, memsz: 1, align: 1 };
    let (lo, hi, tpa) = (0u64, 4096u64, 64u64);
    let mut s = tls::Surplus::with_store(GrowStore(vec![(0, 0); 3]));
    for k in 1..=3 {
        assert_eq!(s.place::<Native>(lo, hi, tpa, &m), Some(-k));
    }
    assert!(s.is_full());
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m), None, "a full store takes no place");
    s.store_mut().0.resize(6, (0, 0));
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m), Some(-4), "the grown store, after the kept places");
    assert!(s.free(-2) && s.len() == 3);
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m), Some(-2), "a freed place first fit");

    let mut ids = tls::ModuleIds::default();
    let mut more: Vec<u64> = Vec::new();
    assert_eq!(ids.take(511, &mut more), Some(512), "the last ID in place needs no word");
    assert_eq!(tls::ModuleIds::words_for(513), 1);
    assert_eq!(ids.take(511, &mut more), None, "ID 513's bit has no word yet");
    more.resize(tls::ModuleIds::words_for(ids.top(511) + 1), 0);
    assert_eq!(ids.take(511, &mut more), Some(513));
    assert_eq!(tls::ModuleIds::words_for(576), 1);
    for want in 514..=576 {
        assert_eq!(ids.take(511, &mut more), Some(want));
    }
    assert_eq!(ids.take(511, &mut more), None, "no word for 577's bit");
    let g = ids.release(570, 1, &mut more);
    let g = ids.release(520, g, &mut more);
    let _ = ids.release(3, g, &mut more);
    assert_eq!(ids.take(511, &mut more), Some(3), "the lowest released ID, in place");
    assert_eq!(ids.take(511, &mut more), Some(520), "then past the in-place bits");
    assert_eq!(ids.take(511, &mut more), Some(570));
    assert_eq!(ids.take(511, &mut more), None);
    ids.put_back(530, &mut more);
    assert_eq!(ids.take(511, &mut more), Some(530), "an ID past 512 given back below the top");
    ids.put_back(576, &mut more);
    assert_eq!(ids.take(511, &mut more), Some(576), "the top given back");
}

/// s27_1_c_4 (plan/ph14/design.md §7 "module IDs reused after dlclose with a generation bump"; probe
/// `== close` C-4/C-5): an unloaded module's surplus place is freed and placed again, the
/// other places keep their order (a rollback mark stays valid), and freeing a place that is not there
/// changes nothing; a released module ID is the next one taken (the lowest first), its release moves
/// the generation on, and an ID a failed `dlopen` gives back is taken again without a generation.
#[test]
fn tls_surplus_free_and_module_id_reuse_with_generation() {
    let m = |memsz, align| Module { vaddr: 0, filesz: 0, memsz, align };
    let (lo, hi, tpa) = (100u64, 1100u64, 64u64);
    let mut s = tls::Surplus::<[tls::Place; 8]>::default();
    let a = s.place::<Native>(lo, hi, tpa, &m(10, 1)).unwrap();
    let b = s.place::<Native>(lo, hi, tpa, &m(20, 1)).unwrap();
    assert_eq!((a, b), (-110, -130));
    assert!(!s.free(-111), "no place ends there");
    assert!(s.free(a), "the first place is freed");
    assert_eq!(s.len(), 1);
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m(10, 1)), Some(-110), "its bytes are placed again");
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m(5, 1)), Some(-135), "after the live place");
    assert!(s.free(b) && s.len() == 2);
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m(25, 1)), Some(-160), "the freed 20 bytes [110, 130) cannot hold 25: after the others");
    assert_eq!(s.place::<Native>(lo, hi, tpa, &m(20, 1)), Some(-130), "they hold 20");

    let mut ids = tls::ModuleIds::default();
    let none: &mut [u64] = &mut [];
    // The start's modules hold IDs 1 and 2.
    assert_eq!(ids.take(2, none), Some(3));
    assert_eq!(ids.take(2, none), Some(4));
    assert_eq!(ids.take(2, none), Some(5));
    let g = ids.release(4, 7, none);
    assert!(g > 7, "a release moves the generation on ({g})");
    let g2 = ids.release(3, g, none);
    assert!(g2 > g, "every release does ({g2})");
    assert_eq!(ids.take(2, none), Some(3), "the lowest released ID first");
    assert_eq!(ids.take(2, none), Some(4));
    assert_eq!(ids.take(2, none), Some(6), "then the next unused one");
    ids.put_back(6, none);
    assert_eq!(ids.take(2, none), Some(6), "an ID a failed open gave back");
    ids.put_back(4, none);
    assert_eq!(ids.take(2, none), Some(4));
}

/// no spec clause (x86-64 psABI §4.4.1): `TPOFF64` is S + A + the block's (negative) offset from TP,
/// `DTPOFF64` is S + A, `DTPMOD64` the module ID; `TLSDESC` has no single field: its descriptor
/// (Oliva, "Thread-Local Storage Descriptors for IA32 and AMD64/EM64T") is the function, then
/// the `TPOFF64` value as its argument.
#[test]
fn tls_relocation_arithmetic_from_the_table() {
    let o = TlsOperands { s: 0x10, a: 4, module: 3, tp_offset: -0x80 };
    let v = |k| Native::apply_tls(k, o).map(|f| (f.value, f.width));
    assert_eq!(v(RelocKind::TpOff), Ok(((-0x80i64 + 0x14) as u64, 8)));
    assert_eq!(v(RelocKind::DtpOff), Ok((0x14, 8)));
    assert_eq!(v(RelocKind::DtpMod), Ok((3, 8)));
    assert!(v(RelocKind::TlsDesc).is_err() && v(RelocKind::Abs64).is_err());
    assert_eq!(Native::tls_descriptor(0xabc0, o), Ok([0xabc0, (-0x80i64 + 0x14) as u64]));
    assert_eq!((Native::STACK_GUARD_SLOT, Native::POINTER_GUARD_SLOT, Native::DTV_SLOT), (Some(0x28), Some(0x30), 0x08));
}

/// s27_3_c_0: the dtv a thread starts with gives each static module's block; a vector built for an
/// older generation, module 0 and a module past the count take the slow path.
#[test]
fn tls_dtv_lookup_checks_generation_and_module() {
    let placed = [Some(Placed { module: 1, tp_offset: -16 }), None, Some(Placed { module: 2, tp_offset: -192 })];
    let mut dtv = [0u64; 4];
    let tp = 0x7000_1000u64;
    tls::fill_dtv(&mut dtv, 5, tp, &placed);
    assert_eq!(dtv, [5, 2, tp - 16, tp - 192]);
    let get = |generation, module, offset| tls::lookup::<Native>(|i| dtv[i as usize], generation, module, offset);
    assert_eq!(get(5, 1, 4), Some(tp - 12));
    assert_eq!(get(5, 2, 0x20), Some(tp - 192 + 0x20));
    assert_eq!(get(6, 1, 4), None, "a vector built for an older generation is not current");
    assert_eq!(get(5, 0, 0), None);
    assert_eq!(get(5, 3, 0), None);
}

// ------------------------------------------------------------------ (2) the model matrix

/// no spec clause (x86-64 psABI §3.4.6, the ELF gABI; libniji#30): the image check covers only the
/// `p_filesz` bytes the loader reads: an image inside a segment's file part is accepted, one past it,
/// before it, in its zero fill only, or whose end overflows is refused, and an empty image passes
/// wherever its `p_vaddr` points (0 in a non-PIE program, past every segment).
#[test]
fn tls_image_check_covers_only_the_bytes_read() {
    let m = |vaddr: u64, filesz: u64| Module { vaddr, filesz, memsz: filesz + 8, align: 8 };
    let loads = || [(0x40_0000u64, 0x1000u64), (0x40_3000, 0x100)].into_iter();
    assert!(tls::image_within(&m(0x40_3000, 0x100), loads()), "the whole file part");
    assert!(tls::image_within(&m(0x40_0010, 8), loads()), "inside the first segment");
    for (vaddr, filesz, what) in [(0x40_30f9, 8, "past the file part by one"), (0x3f_fff8, 8, "before the segment"), (0x40_3100, 8, "in the zero fill"), (0, 8, "at 0"), (u64::MAX - 3, 8, "end overflows")] {
        assert!(!tls::image_within(&m(vaddr, filesz), loads()), "{what}: accepted");
    }
    for vaddr in [0, 0x40_3100, 1 << 40, u64::MAX] {
        assert!(tls::image_within(&m(vaddr, 0), loads()), "an empty image at {vaddr:#x}: refused");
        assert!(tls::image_within(&m(vaddr, 0), std::iter::empty()), "an empty image without segments at {vaddr:#x}: refused");
    }
}

const LIBB: &str = "__thread long b_v = 0x1234;
__thread char b_z[100] __attribute__((aligned(16)));
long *b_gd(void) { return &b_v; }
char *b_zp(void) { return b_z; }
";
const LIBA: &str = "extern __thread long b_v;
__thread int a_d = 7;
__thread char a_al[3] __attribute__((aligned(64))) = {1, 2, 3};
static __thread int a_s = 9;
__attribute__((tls_model(\"initial-exec\"))) __thread int a_ie_v = 11;
int *a_gd(void) { return &a_d; }               /* GD on its own global: DTPMOD64 + DTPOFF64 */
int *a_ld(void) { return &a_s; }               /* LD: DTPMOD64 without a symbol */
int *a_ie(void) { return &a_ie_v; }            /* IE in a library: TPOFF64 */
char *a_alp(void) { return a_al; }
long *a_b(void) { return &b_v; }               /* GD on another library's variable */
";
/// The program: exits 0 when every check holds, else the number of the first that failed.
const PROG: &str = "extern __thread int a_d; extern __thread long b_v;
extern int *a_gd(void); extern int *a_ld(void); extern int *a_ie(void); extern char *a_alp(void);
extern long *a_b(void); extern long *b_gd(void); extern char *b_zp(void);
__thread int p_d = 5;                          /* LE, .tdata */
__thread long p_z[4] __attribute__((aligned(32)));  /* LE, .tbss */
static void bye(int c) { __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); __builtin_unreachable(); }
static unsigned long fs(unsigned long off) { unsigned long v; __asm__ volatile(\"movq %%fs:(%1), %0\" : \"=r\"(v) : \"r\"(off)); return v; }
static int check(void) {
  if (p_d != 5) return 1;
  for (int i = 0; i < 4; i++) if (p_z[i] != 0) return 2;
  if ((unsigned long)p_z % 32 != 0) return 3;
  if (a_d != 7 || b_v != 0x1234) return 4;     /* IE from the program: TPOFF64 */
  if (a_gd() != &a_d || *a_gd() != 7) return 5; /* GD and IE agree */
  if (*a_ld() != 9) return 6;
  if (*a_ie() != 11) return 7;
  char *al = a_alp();
  if ((unsigned long)al % 64 != 0 || al[0] != 1 || al[1] != 2 || al[2] != 3) return 8;
  if (a_b() != &b_v || b_gd() != &b_v) return 9;
  char *z = b_zp();
  if ((unsigned long)z % 16 != 0) return 10;
  for (int i = 0; i < 100; i++) if (z[i] != 0) return 11;
  p_d = 6; *a_gd() = 70; b_v = 71;
  if (p_d != 6 || a_d != 70 || *a_b() != 71) return 12;
  unsigned long tp = fs(0);
  if ((unsigned long)&p_d >= tp || (unsigned long)&a_d >= tp) return 13;  /* variant II: below TP */
  unsigned long canary = fs(0x28), guard = fs(0x30);
  if (canary == 0 || (canary & 0xff) != 0 || guard == 0 || guard == canary) return 14;
  if (fs(0x10) != tp) return 15;
  return 0;
}
void _start(void) { bye(check()); }
";

fn build(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let c = d.join(format!("{out}.c"));
    std::fs::write(&c, src).unwrap();
    let o = d.join(out);
    let r = Command::new("cc")
        .args(["-nostdlib", "-O1", "-fno-stack-protector", "-fcf-protection=none", "-Wl,-z,relro", "-Wl,-z,now", "-Wl,--hash-style=gnu"])
        .arg(&c)
        .args(flags)
        .arg("-o")
        .arg(&o)
        .output()
        .unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

fn relocs(f: &Path) -> String {
    String::from_utf8_lossy(&Command::new("readelf").arg("-rW").arg(f).output().unwrap().stdout).into_owned()
}

/// s22_6_c_4, s27_3_c_0: the LE/IE/GD/LD matrix over a program and two libraries (TLS aligned 4, 16,
/// 32 and 64), run as `ld.so PROGRAM` and started by the kernel through `PT_INTERP`.
#[test]
fn tls_model_matrix_over_initially_loaded_objects() {
    let (true, Some(ld)) = (tools_ok(), product()) else { return };
    let d = target().join(format!("ld-tls-matrix-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let lds = ld.to_str().unwrap();
    let b = build(&d, "libb.so", LIBB, &["-fPIC", "-shared", lds]);
    let bs = b.to_str().unwrap();
    let a = build(&d, "liba.so", LIBA, &["-fPIC", "-shared", bs, lds]);
    let ra = relocs(&a);
    for kind in ["R_X86_64_DTPMOD64", "R_X86_64_DTPOFF64", "R_X86_64_TPOFF64"] {
        assert!(ra.contains(kind), "liba has no {kind}: the matrix would not cover it\n{ra}");
    }
    let interp = format!("-Wl,--dynamic-linker={lds}");
    for (name, extra) in [("prog", None), ("prog-interp", Some(interp.as_str()))] {
        let mut f = vec!["-fPIE", "-pie", a.to_str().unwrap(), bs, lds];
        f.extend(extra);
        let p = build(&d, name, PROG, &f);
        assert!(relocs(&p).contains("R_X86_64_TPOFF64"), "{name}: no TPOFF64 (IE from the program)");
        for _ in 0..3 {
            let o = if extra.is_some() { Command::new(&p).output() } else { Command::new(&ld).arg(&p).output() }.unwrap();
            assert_eq!(o.status.code(), Some(0), "{name}: TLS check number {:?} failed; stderr: {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
        }
    }
    std::fs::remove_dir_all(&d).ok();
}

/// s27_3_c_0 (D-27.23): `__tls_get_addr` binds to the interpreter's own scope entry,
/// which `ld.so` takes from its mapped image: it never reads its own file. The interpreter here may
/// be executed but not read (mode 0111), so neither its `PT_INTERP` path nor `/proc/self/exe` can be
/// opened; the GD/LD libraries of the matrix still run, started by the kernel and as `ld.so PROGRAM`.
#[test]
fn tls_interpreter_scope_entry_without_reading_its_file() {
    use std::os::unix::fs::PermissionsExt;
    let (true, Some(ld)) = (tools_ok(), product()) else { return };
    let d = target().join(format!("ld-tls-noread-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let own = d.join(Native::INTERP);
    exec_stage::copy_for_exec(&ld, &own);
    std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o111)).unwrap();
    if std::fs::File::open(&own).is_ok() {
        eprintln!("SKIP: an execute-only file is still readable here (the tests run with file-permission override)");
        std::fs::remove_dir_all(&d).ok();
        return;
    }
    // Linked against the readable product (same soname); started through the execute-only copy.
    let lds = ld.to_str().unwrap();
    let b = build(&d, "libb.so", LIBB, &["-fPIC", "-shared", lds]);
    let bs = b.to_str().unwrap();
    let a = build(&d, "liba.so", LIBA, &["-fPIC", "-shared", bs, lds]);
    let interp = format!("-Wl,--dynamic-linker={}", own.display());
    let p = build(&d, "prog", PROG, &["-fPIE", "-pie", a.to_str().unwrap(), bs, lds, &interp]);
    for (how, o) in [("PT_INTERP", Command::new(&p).output()), ("ld.so PROGRAM", Command::new(&own).arg(&p).output())] {
        let o = o.unwrap();
        assert_eq!(o.status.code(), Some(0), "{how} with an unreadable interpreter: TLS check number {:?} failed; stderr: {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
    }
    std::fs::remove_dir_all(&d).ok();
}

// ------------------------------------------------------------------ (3) a process another loader started

/// A program of the host C library that loads the built `ld.so` as a library (argv[1]) and calls
/// its `__tls_get_addr` on a thread block it made itself, shaped like the loader's own: the self
/// pointer, a dtv for generation 0 with module 1 at `tp - 64`, and bit 0 set in the word at 0x9c.
/// It writes `returned` and exits 4 (the forged vector's address) or 5 if the call comes back.
const FOREIGN: &str = r#"#include <dlfcn.h>
#include <stdio.h>
#include <asm/prctl.h>
#include <sys/syscall.h>
static unsigned long blk[1024] __attribute__((aligned(64)));
static unsigned long dtv[4];
static unsigned long ti[2] = {1, 8};
static long sys(long n, long a, long b, long c) {
  long r;
  __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
  return r;
}
int main(int argc, char **argv) {
  void *h = argc > 1 ? dlopen(argv[1], RTLD_NOW | RTLD_LOCAL) : 0;
  if (!h) { printf("dlopen: %s\n", dlerror()); return 2; }
  unsigned long (*get)(unsigned long *) = (unsigned long (*)(unsigned long *))dlsym(h, "__tls_get_addr");
  if (!get) { printf("dlsym: %s\n", dlerror()); return 2; }
  fflush(stdout);
  unsigned long tp = (unsigned long)&blk[512];
  blk[512] = tp;
  blk[513] = (unsigned long)dtv;
  *(unsigned int *)((char *)tp + 0x9c) = 1;
  dtv[0] = 0; dtv[1] = 1; dtv[2] = tp - 64;
  if (sys(SYS_arch_prctl, ARCH_SET_FS, (long)tp, 0) != 0) return 3;
  unsigned long a = get(ti);
  sys(SYS_write, 1, (long)"returned\n", 9);
  sys(SYS_exit_group, a == tp - 56 ? 4 : 5, 0, 0);
  return 6;
}
"#;

/// s27_3_c_0 and D-X.58 (whose thread block: a process-level fact, never a word of the block):
/// `__tls_get_addr` of an `ld.so` that did not start the process refuses (status 127, its message)
/// before it reads any word of the calling thread's block, even when the block's flags word and dtv
/// look like its own.
#[test]
fn tls_get_addr_refuses_in_a_process_it_did_not_start() {
    let (true, Some(ld)) = (tools_ok(), product()) else { return };
    let d = target().join(format!("ld-tls-foreign-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let c = d.join("foreign.c");
    std::fs::write(&c, FOREIGN).unwrap();
    let p = d.join("foreign");
    let r = Command::new("cc").args(["-O1", "-fno-stack-protector"]).arg(&c).args(["-ldl", "-o"]).arg(&p).output().unwrap();
    assert!(r.status.success(), "foreign.c: {}", String::from_utf8_lossy(&r.stderr));
    let o = Command::new(&p).arg(&ld).output().unwrap();
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(!out.starts_with("dlopen") && !out.starts_with("dlsym"), "the host loader did not load {}: {out}", ld.display());
    assert!(!out.contains("returned"), "__tls_get_addr answered for a block it did not make (status {:?}): {out}{err}", o.status.code());
    assert_eq!(o.status.code(), Some(127), "status; stdout {out}; stderr {err}");
    assert!(err.contains("__tls_get_addr called in a process this loader did not start"), "stderr: {err}");
    std::fs::remove_dir_all(&d).ok();
}

/// A `-nostdlib` program under the built `ld.so` that clears its thread block's dtv word (`%fs:8`)
/// and asks for module 1; exits 4 if the call comes back.
const NO_DTV: &str = "extern void *__tls_get_addr(unsigned long *);
static unsigned long ti[2] = {1, 0};
static void bye(int c) { __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); __builtin_unreachable(); }
void _start(void) {
  __asm__ volatile(\"movq $0, %%fs:8\" ::: \"memory\");
  __tls_get_addr(ti);
  bye(4);
}
";

/// s27_3_c_0 (no spec clause for the failure: design §1 "Failure"): in a process the loader started,
/// a thread block without a dtv word is refused (status 127, its message), never read through.
#[test]
fn tls_get_addr_refuses_a_thread_without_a_vector() {
    let (true, Some(ld)) = (tools_ok(), product()) else { return };
    let d = target().join(format!("ld-tls-nodtv-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = build(&d, "nodtv", NO_DTV, &["-fPIE", "-pie", ld.to_str().unwrap()]);
    let o = Command::new(&ld).arg(&p).output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(127), "status; stderr {err}");
    assert!(err.contains("__tls_get_addr: this thread has no TLS vector"), "stderr: {err}");
    std::fs::remove_dir_all(&d).ok();
}

/// A library with one TLS variable, `INIT` (0: `.tbss` only, so `PT_TLS` has `p_filesz` 0; else
/// `.tdata`, an image of 8 bytes), reached by GD from its functions.
const EDGE_LIB: &str = "__thread long l_z = INIT;
long l_get(void) { return l_z; }
void l_set(long v) { l_z = v; }
";
/// The program: its own TLS variable (`INIT` as in [`EDGE_LIB`], LE) and, with `-DLIB=1`, the
/// library's read 0 and then hold what is written; exits 0, else the number of the first failed check.
const EDGE_PROG: &str = "__thread long p_z = INIT;
long l_get(void); void l_set(long);
static void bye(int c) { __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); __builtin_unreachable(); }
static int check(void) {
  if (p_z != 0) return 1;
  p_z = 5;
  if (p_z != 5) return 2;
  if (LIB) {
    if (l_get() != 0) return 3;
    l_set(9);
    if (l_get() != 9 || p_z != 5) return 4;
  }
  return 0;
}
void _start(void) { bye(check()); }
";

/// Rewrite `f`'s `PT_TLS` as Go's internal linker writes one (libniji#30): `p_offset` 0 and
/// `p_vaddr` (and `p_paddr`) `vaddr`, outside every `PT_LOAD`, sizes kept. Its `p_filesz`.
fn move_tls(f: &Path, vaddr: u64) -> u64 {
    let mut v = std::fs::read(f).unwrap();
    let word = |v: &[u8], o: usize| u64::from_le_bytes(v[o..o + 8].try_into().unwrap());
    let (phoff, phnum) = (word(&v, 32) as usize, usize::from(u16::from_le_bytes([v[56], v[57]])));
    let hs: Vec<usize> = (0..phnum).map(|i| phoff + 56 * i).collect();
    let is = |v: &[u8], h: usize, t: u32| v[h..h + 4] == t.to_le_bytes();
    let t = *hs.iter().find(|&&h| is(&v, h, 7)).expect("a PT_TLS header");
    for h in hs.iter().filter(|&&h| is(&v, h, 1)) {
        let (a, n) = (word(&v, h + 16), word(&v, h + 40));
        assert!(vaddr < a || vaddr >= a + n, "{}: {vaddr:#x} lies in the PT_LOAD at {a:#x}", f.display());
    }
    for (at, x) in [(8, 0), (16, vaddr), (24, vaddr)] {
        v[t + at..t + at + 8].copy_from_slice(&x.to_le_bytes());
    }
    let filesz = word(&v, t + 32);
    std::fs::remove_file(f).unwrap();
    exec_stage::write_for_exec(f, &v, 0o755);
    filesz
}

/// no spec clause (x86-64 psABI §3.4.6 and the ELF gABI: `PT_TLS`'s `p_filesz` bytes at `p_vaddr` are
/// the initialisation image, the rest of its `p_memsz` zero; libniji#30): a `PT_TLS` whose image is
/// empty starts wherever its `p_vaddr` points, its block `p_memsz` zero bytes, read as 0 and
/// writable, both in a program without dependencies (the start for the program alone) and in a
/// non-PIE program at `p_vaddr` 0 with a library at a `p_vaddr` past its segments (the start that
/// links objects, Go's shape); started by the kernel and as `ld.so PROGRAM`. A non-empty image
/// outside every segment is still refused with its message, status 127, in both starts.
#[test]
fn tls_empty_image_outside_segments_starts_and_image_refused() {
    let (true, Some(ld)) = (tools_ok(), product()) else { return };
    let d = target().join(format!("ld-tls-edge-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let lds = ld.to_str().unwrap();
    let interp = format!("-Wl,--dynamic-linker={lds}");
    let far = 1u64 << 40;
    let run = |p: &Path| [Command::new(p).output().unwrap(), Command::new(&ld).arg(p).output().unwrap()];
    for (init, want) in [("0", 0u64), ("7", 8)] {
        let lib = build(&d, &format!("libedge{init}.so"), EDGE_LIB, &["-fPIC", "-shared", &format!("-DINIT={init}"), lds]);
        assert_eq!(move_tls(&lib, far), want, "libedge{init}.so: p_filesz");
        let alone = build(&d, &format!("alone{init}"), EDGE_PROG, &["-fPIE", "-pie", &format!("-DINIT={init}"), "-DLIB=0", &interp]);
        assert_eq!(move_tls(&alone, far), want, "alone{init}: p_filesz");
        let rpath = format!("-Wl,-rpath,{}", d.display());
        let linked = build(&d, &format!("linked{init}"), EDGE_PROG, &["-no-pie", "-DINIT=0", "-DLIB=1", &interp, "-Wl,--no-as-needed", lib.to_str().unwrap(), lds, &rpath]);
        assert_eq!(move_tls(&linked, 0), 0, "linked{init}: p_filesz");
        for (name, p, refusal) in [
            ("alone", &alone, "ld.so: the program's TLS image lies outside its segments\n".to_owned()),
            ("linked", &linked, format!("libedge{init}.so: the TLS image lies outside the object's segments\n")),
        ] {
            for (how, o) in ["kernel-started", "ld.so PROGRAM"].iter().zip(run(p)) {
                let err = String::from_utf8_lossy(&o.stderr);
                if want == 0 {
                    assert_eq!((o.status.code(), err.as_ref()), (Some(0), ""), "{name}{init} {how}: an empty image outside the segments, check {:?} failed", o.status.code());
                } else {
                    assert_eq!(o.status.code(), Some(127), "{name}{init} {how}: an image outside the segments ran; stderr {err}");
                    assert!(err.ends_with(&refusal), "{name}{init} {how}: stderr {err}");
                }
            }
        }
    }
    std::fs::remove_dir_all(&d).ok();
}
