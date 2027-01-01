//! Eager relocation (plan/ph14/design.md §6, D-27.17).
//!
//! Trace: s27_1_c_1 (loading objects and their dependencies, relocation before the program runs),
//! s27_1_g_0 (IFUNC resolvers run at bind time, after their object is relocated), s27_1_f_0
//! (the version check). The executable-stack refusal: no spec clause (threat model loader
//! rule 10, docs/differences-from-glibc.md). x86_64 only: the corpus is built by the system C
//! compiler and the arithmetic table is the x86-64 psABI's.
//!
//! Three layers: (1) `Arch::apply` for every non-TLS kind; (2) the relocator over a model of memory
//! for a corpus of objects the system linker built (one per relocation type), checking each relocated
//! field, that every resolver runs after its object and the objects it depends on are relocated, and
//! that a text-relocated segment is never writable and executable; (3) the built `ld.so` running a
//! `-nostdlib` program with several shared objects, a program needing a version against an unversioned
//! stub (status 127 and a message), executable-stack objects, and a write into RELRO.
// ARCH(x86_64): the corpus is built by the host toolchain with x86-64 inline assembly and relocation types.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

#[path = "../../core/tests/helpers/exec_stage.rs"]
mod exec_stage;
#[path = "../../core/tests/support/contain.rs"]
mod contain;

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use niji_ld::arch::{ApplyError, Arch, Field, Native, Operands, RelocKind};
use niji_ld::elf::{dt, Elf, ElfError, Span, SpanKind};
use niji_ld::map::{PROT_EXEC, PROT_WRITE};
use niji_ld::reloc::{self, Image, Obj, Objects, RelocError, UniqueTable};
use niji_ld::symbols::{LookupError, Object, Request, ScopeOrder, Want};

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

fn cc_ok() -> bool {
    let ok = Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("SKIP: no system C compiler to build the corpus");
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

fn dir(name: &str) -> Scratch {
    Scratch::dir_in(&std::fs::canonicalize(target()).unwrap(), &format!("ld-reloc-{name}"))
}

/// Build `src` (C) into `out` in `d` with `flags`.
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

const LIBB: &str = "int b_data = 7; int b_fn(void) { return 5; }\n";
const LIBA: &str = "extern int b_data; extern int b_fn(void);
int a_local = 3;
int *a_ptr = &b_data;                       /* R_X86_64_64 against another object */
int *a_lp = &a_local + 2;                   /* 64 with an addend (binds the program's COPY) */
static int a_s = 4;
int *a_sp = &a_s;                           /* RELATIVE */
int a_call(void) { return b_fn(); }         /* JUMP_SLOT */
int a_get(void) { return b_data; }          /* GLOB_DAT */
static int impl(void) { return a_get() + 1; }
static void *pick(void) { return (void *)impl; }
int a_ifunc(void) __attribute__((ifunc(\"pick\")));
int (*a_ifunc_ptr)(void) = a_ifunc;         /* 64 bound to an IFUNC (deferred) */
static int l_ifunc(void) __attribute__((ifunc(\"pick\")));
int (*a_lifunc_ptr)(void) = l_ifunc;        /* IRELATIVE (a local IFUNC) */
";
const LIBT: &str = "int t_target = 11;
__asm__(\".text\\n.globl t_word\\n.type t_word,@object\\nt_word: .quad t_target\\n.size t_word, 8\\n\");
";
/// The program: exits 0 when every relocated value is right, else the number of the first wrong one.
const PROG: &str = "extern int b_data; extern int b_fn(void); extern int a_call(void); extern int a_get(void);
extern int a_ifunc(void); extern int a_local; extern int *a_ptr; extern int *a_lp; extern int (*a_ifunc_ptr)(void);
extern int (*a_lifunc_ptr)(void); extern int t_target; extern long t_word; extern int *a_sp;
static void bye(int c) { __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); __builtin_unreachable(); }
static int check(void) {
  if (b_data != 7) return 1;                 /* COPY */
  if (a_get() != 7) return 2;                /* the copy is the one definition */
  if (a_call() != 5 || b_fn() != 5) return 3;
  if (a_ptr != &b_data) return 4;
  if (a_lp != &a_local + 2) return 5;
  if (a_ifunc() != 8 || a_ifunc_ptr() != 8 || a_lifunc_ptr() != 8) return 6;
  if (t_word != (long)&t_target) return 7;   /* TEXTREL */
  if (*a_sp != 4) return 8;                  /* RELATIVE */
  return 0;
}
void _start(void) { bye(check()); }
";

/// The corpus: (libb, liba needing libb, libt text-relocated, the program), DT_NEEDED by path.
fn corpus(d: &Path, prog_flags: &[&str]) -> [PathBuf; 4] {
    let b = build(d, "libb.so", LIBB, &["-fPIC", "-shared"]);
    let bs = b.to_str().unwrap();
    let a = build(d, "liba.so", LIBA, &["-fPIC", "-shared", bs]);
    let t = build(d, "libt.so", LIBT, &["-fPIC", "-shared", "-Wl,-z,notext"]);
    let mut f = vec!["-fPIE", "-pie", a.to_str().unwrap(), bs, t.to_str().unwrap()];
    f.extend_from_slice(prog_flags);
    let p = build(d, "prog", PROG, &f);
    [b, a, t, p]
}

// ------------------------------------------------------------------ (1) the arithmetic

/// no spec clause: x86-64 psABI §4.4.1 calculations through the arch seam (design §0a).
#[test]
fn reloc_apply_x86_64_arithmetic() {
    let o = Operands { s: 0x7000_0000_1000, a: -8, b: 0x5555_0000_0000, p: 0x5555_0000_2000 };
    let w = |value| Ok(Some(Field { value, width: 8 }));
    assert_eq!(Native::apply(RelocKind::Relative, o), w(0x5554_ffff_fff8), "RELATIVE is B + A");
    assert_eq!(Native::apply(RelocKind::Irelative, o), w(0x5554_ffff_fff8), "IRELATIVE's resolver is B + A");
    assert_eq!(Native::apply(RelocKind::Abs64, o), w(0x7000_0000_0ff8), "64 is S + A");
    assert_eq!(Native::apply(RelocKind::GlobDat, o), w(0x7000_0000_1000), "GLOB_DAT is S");
    assert_eq!(Native::apply(RelocKind::JumpSlot, o), w(0x7000_0000_1000), "JUMP_SLOT is S");
    assert_eq!(Native::apply(RelocKind::None, o), Ok(None));
    let near = Operands { s: 0x40_1000, a: 4, b: 0, p: 0x40_0000 };
    let pc32 = RelocKind::TextRel { width: 4, pc_relative: true, signed: true };
    assert_eq!(Native::apply(pc32, near), Ok(Some(Field { value: 0x1004, width: 4 })), "PC32 is S + A - P");
    let back = Operands { s: 0x40_0000, a: 0, b: 0, p: 0x40_1000 };
    assert_eq!(Native::apply(pc32, back), Ok(Some(Field { value: (-0x1000i64) as u64, width: 4 })), "PC32 negative fits");
    assert_eq!(Native::apply(pc32, o), Err(ApplyError::Overflow), "PC32 out of range");
    let r32 = RelocKind::TextRel { width: 4, pc_relative: false, signed: false };
    let r32s = RelocKind::TextRel { width: 4, pc_relative: false, signed: true };
    let at = |s| Operands { s, a: 0, b: 0, p: 0 };
    assert_eq!(Native::apply(r32, at(0xffff_ffff)), Ok(Some(Field { value: 0xffff_ffff, width: 4 })));
    assert_eq!(Native::apply(r32, at(0x1_0000_0000)), Err(ApplyError::Overflow), "32 is unsigned");
    assert_eq!(Native::apply(r32s, at(0xffff_ffff)), Err(ApplyError::Overflow), "32S is signed");
    assert_eq!(Native::apply(r32s, at(0xffff_ffff_8000_0000)), Ok(Some(Field { value: 0xffff_ffff_8000_0000, width: 4 })));
    for k in [RelocKind::Copy, RelocKind::TpOff, RelocKind::DtpMod, RelocKind::DtpOff, RelocKind::TlsDesc, RelocKind::Unsupported(99)] {
        assert_eq!(Native::apply(k, o), Err(ApplyError::NoArithmetic), "{k:?}");
    }
}

// ------------------------------------------------------------------ (2) the model

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Ev {
    /// A store into object `.0`; `.1`: it is a resolver's result.
    Store(usize, bool),
    /// A COPY into object `.0` (pass 1 or post-IFUNC refresh).
    Copy(usize),
    /// A resolver of object `.0` called.
    Call(usize),
}

/// Model memory: each object's segments at its bias; an event log; protections per page.
struct Model {
    mem: BTreeMap<u64, Vec<u8>>,
    spans: Vec<(u64, u64)>,
    log: Vec<Ev>,
    prot: BTreeMap<u64, i32>,
    after_call: bool,
}

impl Model {
    fn obj(&self, at: u64) -> usize {
        self.spans.iter().position(|&(s, e)| s <= at && at < e).expect("address in an object")
    }
    fn bytes(&mut self, at: u64, len: usize) -> &mut [u8] {
        let (&s, v) = self.mem.range_mut(..=at).next_back().unwrap();
        let o = (at - s) as usize;
        &mut v[o..o + len]
    }
}

impl Image for Model {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        let o = self.obj(at);
        self.log.push(Ev::Store(o, std::mem::take(&mut self.after_call)));
        self.bytes(at, bytes.len()).copy_from_slice(bytes);
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        out.copy_from_slice(self.bytes(at, out.len()));
    }
    fn copy(&mut self, to: u64, from: u64, len: u64) {
        let src = self.bytes(from, len as usize).to_vec();
        let o = self.obj(to);
        self.log.push(Ev::Copy(o));
        self.bytes(to, src.len()).copy_from_slice(&src);
    }
    fn call(&mut self, resolver: u64) -> u64 {
        self.log.push(Ev::Call(self.obj(resolver)));
        self.after_call = true;
        0xabc0_0000_0000 + resolver
    }
    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        assert!(prot & PROT_WRITE == 0 || prot & PROT_EXEC == 0, "W+X protection asked at {at:#x}");
        (0..len / 4096).for_each(|i| {
            self.prot.insert(at + i * 4096, prot);
        });
        Ok(())
    }
}

/// Bias of object `i` in the model.
fn bias(i: usize) -> u64 {
    0x1000_0000 * (i as u64 + 1)
}

fn sym_value(file: &[u8], name: &[u8]) -> u64 {
    let elf = Elf::parse::<Native>(file).unwrap();
    let o = Object::new(elf.dynamic().unwrap().unwrap()).unwrap();
    o.lookup(&Request::new(name, Want::Oldest)).unwrap().unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(name))).st.value
}

fn word(m: &mut Model, at: u64) -> u64 {
    u64::from_le_bytes(m.bytes(at, 8).try_into().unwrap())
}

/// s27_1_c_1, s27_1_g_0: the corpus relocated in the model: each type's field holds its value, every
/// resolver runs after its object and its dependencies are relocated, TEXTREL is never W+X.
#[test]
fn reloc_model_corpus_one_object_per_type() {
    if !cc_ok() {
        return;
    }
    let d = dir("model");
    let paths = corpus(&d, &[]);
    // Load order: program, liba, libb, libt.
    let files: Vec<Vec<u8>> = [&paths[3], &paths[1], &paths[0], &paths[2]].iter().map(|p| std::fs::read(p).unwrap()).collect();
    let names: Vec<Vec<u8>> = [&paths[3], &paths[1], &paths[0], &paths[2]].iter().map(|p| p.to_str().unwrap().as_bytes().to_vec()).collect();
    let mut m = Model { mem: BTreeMap::new(), spans: vec![], log: vec![], prot: BTreeMap::new(), after_call: false };
    let mut objs = vec![];
    for (i, f) in files.iter().enumerate() {
        let elf = Elf::parse::<Native>(f).unwrap();
        let (mut lo, mut hi) = (u64::MAX, 0);
        for ph in elf.program_headers().filter(|p| p.p_type == 1) {
            let mut v = vec![0u8; ph.memsz as usize];
            v[..ph.filesz as usize].copy_from_slice(elf.segment_bytes(&ph).unwrap());
            m.mem.insert(bias(i) + ph.vaddr, v);
            (lo, hi) = (lo.min(bias(i) + ph.vaddr), hi.max(bias(i) + ph.vaddr + ph.memsz));
        }
        m.spans.push((lo, hi));
        objs.push(Obj::new(elf.dynamic().unwrap().unwrap(), bias(i), &names[i], None));
    }
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let global: Vec<usize> = (0..objs.len()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    reloc::check_versions(&objs).unwrap();
    let mut unique = UniqueTable::<8, 256>::default();
    reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut unique, &mut memo_room()).unwrap();

    let (pa, pb, pt) = (&files[1], &files[2], &files[3]);
    let a_ptr = bias(1) + sym_value(pa, b"a_ptr");
    let b_copy = bias(0) + sym_value(&files[0], b"b_data");
    assert_eq!(word(&mut m, a_ptr), b_copy, "64 against b_data binds the program's COPY (S + A)");
    let a_lp = bias(1) + sym_value(pa, b"a_lp");
    assert_eq!(word(&mut m, a_lp), bias(0) + sym_value(&files[0], b"a_local") + 8, "a_lp = &a_local + 2 (S + A, the COPY)");
    let a_sp = word(&mut m, bias(1) + sym_value(pa, b"a_sp"));
    assert_eq!(m.bytes(a_sp, 4), &4i32.to_le_bytes(), "RELATIVE: a_sp = B + A points at a_s");
    assert_eq!(&m.bytes(b_copy, 4)[..], &7i32.to_le_bytes(), "COPY copied b_data's bytes");
    let t_word = bias(3) + sym_value(pt, b"t_word");
    assert_eq!(word(&mut m, t_word), bias(0) + sym_value(&files[0], b"t_target"), "TEXTREL word = S + A (the COPY)");
    for (sym, what) in [(&b"a_lifunc_ptr"[..], "IRELATIVE"), (&b"a_ifunc_ptr"[..], "64 bound to an IFUNC")] {
        let ifp = word(&mut m, bias(1) + sym_value(pa, sym));
        assert!(ifp > 0xabc0_0000_0000 && (m.spans[1].0..m.spans[1].1).contains(&(ifp - 0xabc0_0000_0000)), "{what} holds its resolver's result: {ifp:#x}");
        assert_eq!(word(&mut m, bias(0) + sym_value(&files[0], sym)), ifp, "program COPY of {what} refreshed after pass 2");
    }
    // GLOB_DAT / JUMP_SLOT of every object hold S of the definition the scope finds first. Count
    // the relocations that need a resolver: each IRELATIVE, and each symbol reference bound to an IFUNC.
    let (mut needs_resolver, mut irelative) = (0, 0);
    for (i, o) in objs.iter().enumerate() {
        for r in o.dynm.rela::<Native>().unwrap().into_iter().flatten().chain(o.dynm.jmprel::<Native>().unwrap().into_iter().flatten()) {
            if matches!(r.kind, RelocKind::Irelative) {
                needs_resolver += 1;
                irelative += 1;
            }
            if matches!(r.kind, RelocKind::Abs64 | RelocKind::GlobDat | RelocKind::JumpSlot | RelocKind::TextRel { .. }) && r.sym != 0 {
                let name = o.dynm.string(u64::from(syms[i].symtab().get(r.sym).unwrap().name)).unwrap();
                let def = (0..objs.len()).find_map(|j| syms[j].lookup(&Request::new(name, Want::Oldest)).unwrap());
                needs_resolver += usize::from(def.is_some_and(|d| d.st.kind() == 10));
            }
            if matches!(r.kind, RelocKind::GlobDat | RelocKind::JumpSlot) {
                let st = syms[i].symtab().get(r.sym).unwrap();
                let name = o.dynm.string(u64::from(st.name)).unwrap();
                let def = (0..objs.len()).find_map(|j| syms[j].lookup(&Request::new(name, Want::Oldest)).unwrap().map(|d| (j, d))).unwrap();
                let v = word(&mut m, o.bias + r.offset);
                if def.1.st.kind() == 10 {
                    assert!(v > 0xabc0_0000_0000, "{} bound to an IFUNC holds the resolver's result", String::from_utf8_lossy(name));
                } else {
                    assert_eq!(v, bias(def.0) + def.1.st.value, "{} in object {i}", String::from_utf8_lossy(name));
                }
            }
        }
    }
    // Ordering (threat rule 6): no relocation store of the resolver's object or of any object
    // after it in load order happens after a resolver call, except resolver results.
    let calls: Vec<usize> = m.log.iter().enumerate().filter_map(|(k, e)| matches!(e, Ev::Call(_)).then_some(k)).collect();
    assert!(!calls.is_empty(), "the corpus calls resolvers");
    assert!(irelative > 0, "the corpus has an IRELATIVE (liba's local IFUNC)");
    // A resolver runs once per relocation that needs it, in the deferred pass only: a call in pass 1
    // as well would run it before its object's later entries are applied, and twice.
    assert_eq!(calls.len(), needs_resolver, "each IFUNC resolver runs once per relocation that needs it: {:?}", m.log);
    for &k in &calls {
        let Ev::Call(j) = m.log[k] else { unreachable!() };
        for e in &m.log[k..] {
            if let Ev::Store(o, false) = *e {
                panic!("IFUNC resolver of object {j} ran before pass 1 finished object {o}: {:?}", m.log);
            }
        }
    }
    // TEXTREL: libt's text pages were writable during pass 1 and are executable, not writable, after.
    let text = objs[3].elf().program_headers().find(|p| p.p_type == 1 && p.flags & 1 != 0).unwrap();
    let page = (bias(3) + text.vaddr) & !4095;
    assert_eq!(m.prot.get(&page), Some(&(1 | PROT_EXEC)), "libt's text restored to r-x");
    // RELRO ranges come after relocation and cover each object's PT_GNU_RELRO pages.
    reloc::protect_relro(&objs, &mut m, 4096).unwrap();
    let (at, _) = reloc::relro_range(&objs[1], 4096).expect("liba has RELRO");
    assert_eq!(m.prot.get(&at), Some(&1), "liba's RELRO read-only");
    let _ = pb;
}

/// `no spec clause` (probe `tools/probe/dl/dynreloc`): each loaded object's dynamic
/// array holds the address tags as run-time addresses after `publish_dynamic`, every other entry
/// as the file has it; a second call stores the same words (it reads the link-time view); a copy of
/// the published array shifted back by the bias is the file's array again.
#[test]
fn reloc_publish_dynamic_in_the_model() {
    use niji_ld::elf::{dynamic_published, shift_address_entries, RUNTIME_ADDRESS_TAGS};
    // The one rule: wholly inside one writable segment.
    assert!(dynamic_published(0x1100, 0x40, [(0x1000, 0x200)]));
    assert!(dynamic_published(0x1000, 0x200, [(0x500, 0x10), (0x1000, 0x200)]), "exactly the segment, the second one");
    assert!(!dynamic_published(0x1100, 0x40, [(0x1000, 0x120)]), "runs past the segment's end");
    assert!(!dynamic_published(0xff0, 0x40, [(0x1000, 0x200)]), "starts before it");
    assert!(!dynamic_published(0x1100, 0x40, []), "no writable segment");
    assert!(!dynamic_published(u64::MAX - 8, 0x40, [(0, u64::MAX)]), "an end past the address space");
    if !cc_ok() {
        return;
    }
    let d = dir("publish");
    let paths = corpus(&d, &[]);
    let files: Vec<Vec<u8>> = [&paths[3], &paths[1]].iter().map(|p| std::fs::read(p).unwrap()).collect();
    let mut m = Model { mem: BTreeMap::new(), spans: vec![], log: vec![], prot: BTreeMap::new(), after_call: false };
    let mut objs = vec![];
    for (i, f) in files.iter().enumerate() {
        let elf = Elf::parse::<Native>(f).unwrap();
        let (mut lo, mut hi) = (u64::MAX, 0);
        for ph in elf.program_headers().filter(|p| p.p_type == 1) {
            let mut v = vec![0u8; ph.memsz as usize];
            v[..ph.filesz as usize].copy_from_slice(elf.segment_bytes(&ph).unwrap());
            m.mem.insert(bias(i) + ph.vaddr, v);
            (lo, hi) = (lo.min(bias(i) + ph.vaddr), hi.max(bias(i) + ph.vaddr + ph.memsz));
        }
        m.spans.push((lo, hi));
        objs.push(Obj::new(elf.dynamic().unwrap().unwrap(), bias(i), b"o", None));
    }
    for o in &objs {
        let dynph = o.elf().published_dynamic().expect("the system linker puts the dynamic array in a writable segment");
        let file = o.elf().segment_bytes(&dynph).unwrap().to_vec();
        reloc::publish_dynamic(o, &mut m);
        let once = m.bytes(o.bias + dynph.vaddr, file.len()).to_vec();
        reloc::publish_dynamic(o, &mut m);
        assert_eq!(m.bytes(o.bias + dynph.vaddr, file.len()), &once[..], "a second call stores the same words");
        let (mut shifted, mut ended) = (0, false);
        for (f, r) in file.as_chunks::<16>().0.iter().zip(once.as_chunks::<16>().0.iter()) {
            let (tag, fv, rv) = (u64::from_le_bytes(f[..8].try_into().unwrap()), u64::from_le_bytes(f[8..].try_into().unwrap()), u64::from_le_bytes(r[8..].try_into().unwrap()));
            assert_eq!(&f[..8], &r[..8], "tags unchanged");
            let address = !ended && RUNTIME_ADDRESS_TAGS.contains(&tag);
            assert_eq!(rv, if address { fv + o.bias } else { fv }, "tag {tag:#x}");
            shifted += usize::from(address);
            ended |= tag == 0;
        }
        assert!(shifted >= 3, "STRTAB, SYMTAB and a hash table at least: {shifted}");
        let mut back = once.clone();
        shift_address_entries(&mut back, o.bias.wrapping_neg());
        assert_eq!(back, file, "the copy shifted back is the file's array");
    }
}

/// s27_1_f_0: a versioned reference to an object without version tables stops the load (D-27.11);
/// a missing version of a versioned object too; a TLS relocation is refused.
#[test]
fn reloc_version_check_and_refusals_in_the_model() {
    if !cc_ok() {
        return;
    }
    let d = dir("ver");
    std::fs::write(d.join("v.map"), "VER_1 { global: v_fn; local: *; };\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let v = build(&d, "libv.so", "int v_fn(void) { return 1; }\n", &["-fPIC", "-shared", &map]);
    let p = build(&d, "pv", "extern int v_fn(void); void _start(void) { v_fn(); for (;;); }\n", &["-fPIE", "-pie", v.to_str().unwrap()]);
    let stub = std::fs::read(build(&d, "stub.so", "int v_fn(void) { return 1; }\n", &["-fPIC", "-shared"])).unwrap();
    let pf = std::fs::read(&p).unwrap();
    let vf = std::fs::read(&v).unwrap();
    let vname = v.to_str().unwrap().as_bytes();
    let obj = |f: &'static [u8], name: &'static [u8]| {
        let elf = Elf::parse::<Native>(f).unwrap();
        Obj::new(elf.dynamic().unwrap().unwrap(), 0, name, None)
    };
    let leak = |b: Vec<u8>| -> &'static [u8] { Box::leak(b.into_boxed_slice()) };
    let (pf, vf, stub, vname) = (leak(pf), leak(vf), leak(stub), leak(vname.to_vec()));
    assert_eq!(reloc::check_versions(&[obj(pf, b"pv"), obj(vf, vname)]), Ok(()));
    assert_eq!(
        reloc::check_versions(&[obj(pf, b"pv"), obj(stub, vname)]),
        Err(reloc::VersionError::NoVersions { by: 0, file: vname, version: b"VER_1" }),
        "unversioned stub refused"
    );
    std::fs::write(d.join("w.map"), "VER_2 { global: v_fn; local: *; };\n").unwrap();
    let wmap = format!("-Wl,--version-script={}", d.join("w.map").display());
    let wf = leak(std::fs::read(build(&d, "libw.so", "int v_fn(void) { return 1; }\n", &["-fPIC", "-shared", &wmap])).unwrap());
    assert_eq!(
        reloc::check_versions(&[obj(pf, b"pv"), obj(wf, vname)]),
        Err(reloc::VersionError::Missing { by: 0, file: vname, version: b"VER_1" }),
        "missing version refused"
    );
    assert_eq!(RelocError::Tls(36).message(), b"TLS descriptor relocations are not available in this build\n");
}

/// s27_1_f_0: the version check answers for each needed version as a walk of the provider's definitions
/// from the start would (one walk per requirement entry, caching the first 64 definitions
/// kept). A program needs four of a library's 70 versions, two of them past the kept definitions; it is
/// checked against that library, the same versions defined in reverse order (so which needed versions
/// lie past the kept ones, and in which order the walk meets them, flips) and the library without one
/// of the needed versions.
#[test]
fn reloc_version_check_beyond_the_kept_definitions() {
    if !cc_ok() {
        return;
    }
    let d = dir("ver70");
    let node = |k: usize| format!("V_{k} {{ global: f_{k}; {}}};\n", if k == 0 { "local: *; " } else { "" });
    let src: String = (0..70).map(|k| format!("int f_{k}(void) {{ return {k}; }}\n")).collect();
    let lib = |name: &str, order: &mut dyn Iterator<Item = usize>| {
        let map = d.join(format!("{name}.map"));
        std::fs::write(&map, order.map(node).collect::<String>()).unwrap();
        build(&d, name, &src, &["-fPIC", "-shared", &format!("-Wl,--version-script={}", map.display())])
    };
    let up = lib("libup.so", &mut (0..70));
    let down = std::fs::read(lib("libdown.so", &mut (0..70).rev())).unwrap();
    let less = std::fs::read(lib("libless.so", &mut (0..70).filter(|&k| k != 66))).unwrap();
    let use_src = "extern int f_0(void), f_5(void), f_66(void), f_69(void);\nvoid _start(void) { f_0(); f_5(); f_66(); f_69(); for (;;); }\n";
    let p = std::fs::read(build(&d, "p70", use_src, &["-fPIE", "-pie", up.to_str().unwrap()])).unwrap();
    let leak = |b: Vec<u8>| -> &'static [u8] { Box::leak(b.into_boxed_slice()) };
    let (p, upf, down, less) = (leak(p), leak(std::fs::read(&up).unwrap()), leak(down), leak(less));
    let name = leak(up.to_str().unwrap().as_bytes().to_vec());
    let obj = |f: &'static [u8], name: &'static [u8]| {
        let elf = Elf::parse::<Native>(f).unwrap();
        Obj::new(elf.dynamic().unwrap().unwrap(), 0, name, None)
    };
    assert_eq!(reloc::check_versions(&[obj(p, b"p70"), obj(upf, name)]), Ok(()), "versions in order");
    assert_eq!(reloc::check_versions(&[obj(p, b"p70"), obj(down, name)]), Ok(()), "versions in reverse order");
    assert_eq!(
        reloc::check_versions(&[obj(p, b"p70"), obj(less, name)]),
        Err(reloc::VersionError::Missing { by: 0, file: name, version: b"V_66" }),
        "a needed version past the kept definitions is missing"
    );
    std::fs::remove_dir_all(&d).ok();
}

/// s27_1_f_0: the version check compares the stored hashes (`vd_hash`, `vna_hash`) before the names
/// and answers as the walk by name does whatever the hashes say: a definition whose
/// hash is wrong is still found by its name, a definition with the required hash but another name is
/// not the required version, and a malformed definition ahead of the required one is still refused.
#[test]
fn reloc_version_check_hashes_never_change_the_answer() {
    if !cc_ok() {
        return;
    }
    let d = dir("verhash");
    let node = |k: usize| format!("V_{k} {{ global: f_{k}; {}}};\n", if k == 0 { "local: *; " } else { "" });
    let src: String = (0..8).map(|k| format!("int f_{k}(void) {{ return {k}; }}\n")).collect();
    let lib = |name: &str, keep: &dyn Fn(usize) -> bool| {
        let map = d.join(format!("{name}.map"));
        std::fs::write(&map, (0..8).filter(|&k| keep(k)).map(node).collect::<String>()).unwrap();
        build(&d, name, &src, &["-fPIC", "-shared", &format!("-Wl,--version-script={}", map.display())])
    };
    let full = lib("libfull.so", &|_| true);
    let less = std::fs::read(lib("libless6.so", &|k| k != 6)).unwrap();
    let use_src = "extern int f_0(void), f_6(void);\nvoid _start(void) { f_0(); f_6(); for (;;); }\n";
    let p = std::fs::read(build(&d, "p8", use_src, &["-fPIE", "-pie", full.to_str().unwrap()])).unwrap();
    let full = std::fs::read(&full).unwrap();
    // Each definition's file offset (the first segment maps the file at its own address), index,
    // hash and name.
    let defs = |f: &[u8]| -> Vec<(usize, u16, u32, Vec<u8>)> {
        let elf = Elf::parse::<Native>(f).unwrap();
        let dynm = elf.dynamic().unwrap().unwrap();
        let base = usize::try_from(dynm.get(niji_ld::elf::dt::VERDEF).unwrap()).unwrap();
        let out: Vec<_> = dynm.verdef().unwrap().unwrap().map(|v| v.unwrap()).map(|v| (base + v.offset, v.ndx, v.hash, v.names().next().unwrap().unwrap().name.to_vec())).collect();
        for (at, _, hash, _) in &out {
            assert_eq!(f[at + 8..at + 12], hash.to_le_bytes(), "definition read at its file offset");
        }
        out
    };
    let at_of = |f: &[u8], name: &[u8]| defs(f).into_iter().find(|e| e.3 == name).unwrap();
    let hash_of = |name: &[u8]| at_of(&full, name).2;
    let leak = |b: Vec<u8>| -> &'static [u8] { Box::leak(b.into_boxed_slice()) };
    let pname = leak(d.join("libfull.so").to_str().unwrap().as_bytes().to_vec());
    let p = leak(p);
    let obj = |f: &'static [u8], name: &'static [u8]| {
        let elf = Elf::parse::<Native>(f).unwrap();
        Obj::new(elf.dynamic().unwrap().unwrap(), 0, name, None)
    };
    assert_eq!(reloc::check_versions(&[obj(p, b"p8"), obj(leak(full.clone()), pname)]), Ok(()), "as linked");
    // V_6's stored hash is wrong: found by its name.
    let mut wrong = full.clone();
    let (at, ..) = at_of(&full, b"V_6");
    wrong[at + 8..at + 12].copy_from_slice(&(hash_of(b"V_6") ^ 0x10).to_le_bytes());
    assert_eq!(reloc::check_versions(&[obj(p, b"p8"), obj(leak(wrong), pname)]), Ok(()), "a wrong vd_hash");
    // Without V_6, V_7 given V_6's hash: still missing.
    let mut collide = less.clone();
    let (at, ..) = at_of(&less, b"V_7");
    collide[at + 8..at + 12].copy_from_slice(&hash_of(b"V_6").to_le_bytes());
    assert_eq!(
        reloc::check_versions(&[obj(p, b"p8"), obj(leak(collide), pname)]),
        Err(reloc::VersionError::Missing { by: 0, file: pname, version: b"V_6" }),
        "another name with the required hash"
    );
    // V_3's revision is bad: V_0 lies ahead of it and is found, V_6 lies past it and is refused.
    let mut bad = full.clone();
    let (at, ..) = at_of(&full, b"V_3");
    bad[at..at + 2].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(
        reloc::check_versions(&[obj(p, b"p8"), obj(leak(bad), pname)]),
        Err(reloc::VersionError::Elf(0, niji_ld::elf::ElfError::BadVersionRevision(niji_ld::elf::Table::Verdef, 2))),
        "a malformed definition ahead of the required one"
    );
    // More named definitions than one hash list holds: a version past it is
    // still found, by its stored hash or, with a wrong one, by its name.
    let n = niji_ld::elf::DEF_HASHES + 6;
    let map = d.join("libmany.map");
    std::fs::write(&map, (0..n).map(node).collect::<String>()).unwrap();
    let many_src: String = (0..n).map(|k| format!("int f_{k}(void) {{ return {k}; }}\n")).collect();
    let many = build(&d, "libmany.so", &many_src, &["-fPIC", "-shared", &format!("-Wl,--version-script={}", map.display())]);
    let use_many = format!("extern int f_0(void), f_{l}(void);\nvoid _start(void) {{ f_0(); f_{l}(); for (;;); }}\n", l = n - 1);
    let pm = leak(std::fs::read(build(&d, "pmany", &use_many, &["-fPIE", "-pie", many.to_str().unwrap()])).unwrap());
    let mname = leak(many.to_str().unwrap().as_bytes().to_vec());
    let many = std::fs::read(&many).unwrap();
    assert_eq!(reloc::check_versions(&[obj(pm, b"pm"), obj(leak(many.clone()), mname)]), Ok(()), "a version past the hash list");
    let mut gone = many.clone();
    let (at, ..) = at_of(&many, format!("V_{}", n - 1).as_bytes());
    gone[at + 8..at + 12].copy_from_slice(&(at_of(&many, format!("V_{}", n - 1).as_bytes()).2 ^ 0x10).to_le_bytes());
    assert_eq!(reloc::check_versions(&[obj(pm, b"pm"), obj(leak(gone), mname)]), Ok(()), "a wrong vd_hash past the hash list");
    std::fs::remove_dir_all(&d).ok();
}

/// Covers no spec clause (spec/security/threat-model.md loader rule 4, design §6): a relocation writes only
/// inside a writable `PT_LOAD`'s memory (`p_memsz`, so the bss end counts). One `RELATIVE` entry of a
/// built object, moved: into the read-only text, past every segment, across the end of the writable
/// segment (refused), and onto its last word (applied).
#[test]
fn reloc_field_must_lie_in_a_writable_segment() {
    if !cc_ok() {
        return;
    }
    let d = dir("outside");
    let lib = std::fs::read(build(&d, "libo.so", "static int x[512]; int *p = &x[1];\n", &["-fPIC", "-shared"])).unwrap();
    let elf = Elf::parse::<Native>(&lib).unwrap();
    let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == 1).collect();
    let rw = *loads.iter().find(|p| p.flags & 2 != 0).expect("a writable PT_LOAD");
    let ro = *loads.iter().find(|p| p.flags & 2 == 0 && p.memsz >= 8).expect("a read-only PT_LOAD");
    let dynm = elf.dynamic().unwrap().unwrap();
    let rela = dynm.get(niji_ld::elf::dt::RELA).expect("DT_RELA");
    let relas: Vec<_> = dynm.rela::<Native>().unwrap().unwrap().collect();
    assert_eq!((relas.len(), relas[0].kind), (1, RelocKind::Relative), "one RELATIVE entry");
    // The entry is the table's `DT_RELACOUNT` prefix, so the pass's prefix loop applies it.
    assert_eq!(dynm.get(niji_ld::elf::dt::RELACOUNT), Some(1), "the linker counts the RELATIVE prefix");
    // The entry's file offset: the first PT_LOAD maps the file from offset 0 at address 0.
    let at = usize::try_from(loads[0].offset + rela - loads[0].vaddr).unwrap();
    let end = rw.vaddr + rw.memsz;
    let cases = [(ro.vaddr, false), (end + 0x10_0000, false), (end - 4, false), (end - 8, true), (relas[0].offset, true)];
    for (offset, ok) in cases {
        let mut f = lib.clone();
        f[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        let elf = Elf::parse::<Native>(&f).unwrap();
        let mut m = Model { mem: BTreeMap::new(), spans: vec![], log: vec![], prot: BTreeMap::new(), after_call: false };
        let (mut lo, mut hi) = (u64::MAX, 0);
        for ph in elf.program_headers().filter(|p| p.p_type == 1) {
            let mut v = vec![0u8; ph.memsz as usize];
            v[..ph.filesz as usize].copy_from_slice(elf.segment_bytes(&ph).unwrap());
            m.mem.insert(bias(0) + ph.vaddr, v);
            (lo, hi) = (lo.min(bias(0) + ph.vaddr), hi.max(bias(0) + ph.vaddr + ph.memsz));
        }
        m.spans.push((lo, hi));
        let objs = [Obj::new(elf.dynamic().unwrap().unwrap(), bias(0), b"libo.so", None)];
        let syms = [Object::new(objs[0].dynm).unwrap()];
        let set = Objects { objs: &objs, syms: &syms, global: &[0] };
        let mut unique = UniqueTable::<8, 256>::default();
        let r = reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut unique, &mut memo_room());
        if ok {
            assert_eq!(r, Ok(()), "field at {offset:#x} is inside the writable segment");
            assert_eq!(word(&mut m, bias(0) + offset), bias(0) + relas[0].addend as u64, "B + A stored at {offset:#x}");
        } else {
            assert_eq!(r.map_err(|e| e.error), Err(RelocError::Outside(offset)), "field at {offset:#x} refused");
        }
    }
}

/// Covers no spec clause (spec/security/threat-model.md loader rule 4, design §6): the `RELATIVE`
/// prefix loop accepts a word at once when it lies in the writable segment the previous entry lay
/// in, and that shortcut accepts nothing the general check refuses. Two
/// entries: the first stays in the writable segment (so the second meets the shortcut), the second
/// is moved into the read-only text, past every segment, across the end of the writable segment
/// (refused), and onto its last word (applied, both words B + A).
#[test]
fn reloc_relative_run_checks_each_entry_after_the_first() {
    if !cc_ok() {
        return;
    }
    let d = dir("outside2");
    let lib = std::fs::read(build(&d, "libo2.so", "static int x[512]; int *p = &x[1]; int *q = &x[2];\n", &["-fPIC", "-shared"])).unwrap();
    let elf = Elf::parse::<Native>(&lib).unwrap();
    let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == 1).collect();
    let rw = *loads.iter().find(|p| p.flags & 2 != 0).expect("a writable PT_LOAD");
    let ro = *loads.iter().find(|p| p.flags & 2 == 0 && p.memsz >= 8).expect("a read-only PT_LOAD");
    let dynm = elf.dynamic().unwrap().unwrap();
    let rela = dynm.get(niji_ld::elf::dt::RELA).expect("DT_RELA");
    let relas: Vec<_> = dynm.rela::<Native>().unwrap().unwrap().collect();
    assert_eq!(relas.iter().map(|r| r.kind).collect::<Vec<_>>(), [RelocKind::Relative; 2], "two RELATIVE entries");
    assert_eq!(dynm.get(niji_ld::elf::dt::RELACOUNT), Some(2), "the linker counts the RELATIVE prefix");
    // The second entry's file offset (24-byte entries; the first PT_LOAD maps the file from 0 at 0).
    let at = usize::try_from(loads[0].offset + rela - loads[0].vaddr).unwrap() + 24;
    let end = rw.vaddr + rw.memsz;
    let cases = [(ro.vaddr, false), (end + 0x10_0000, false), (end - 4, false), (end - 8, true), (relas[1].offset, true)];
    for (offset, ok) in cases {
        let mut f = lib.clone();
        f[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        let elf = Elf::parse::<Native>(&f).unwrap();
        let mut m = Model { mem: BTreeMap::new(), spans: vec![], log: vec![], prot: BTreeMap::new(), after_call: false };
        let (mut lo, mut hi) = (u64::MAX, 0);
        for ph in elf.program_headers().filter(|p| p.p_type == 1) {
            let mut v = vec![0u8; ph.memsz as usize];
            v[..ph.filesz as usize].copy_from_slice(elf.segment_bytes(&ph).unwrap());
            m.mem.insert(bias(0) + ph.vaddr, v);
            (lo, hi) = (lo.min(bias(0) + ph.vaddr), hi.max(bias(0) + ph.vaddr + ph.memsz));
        }
        m.spans.push((lo, hi));
        let objs = [Obj::new(elf.dynamic().unwrap().unwrap(), bias(0), b"libo2.so", None)];
        let syms = [Object::new(objs[0].dynm).unwrap()];
        let set = Objects { objs: &objs, syms: &syms, global: &[0] };
        let mut unique = UniqueTable::<8, 256>::default();
        let r = reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut unique, &mut memo_room());
        if ok {
            assert_eq!(r, Ok(()), "second field at {offset:#x} is inside the writable segment");
            assert_eq!(word(&mut m, bias(0) + relas[0].offset), bias(0) + relas[0].addend as u64, "B + A stored by the first entry");
            assert_eq!(word(&mut m, bias(0) + offset), bias(0) + relas[1].addend as u64, "B + A stored at {offset:#x}");
        } else {
            assert_eq!(r.map_err(|e| e.error), Err(RelocError::Outside(offset)), "second field at {offset:#x} refused");
        }
    }
}

/// Covers no spec clause (spec/security/threat-model.md loader rule 4, design §6): the RELR pass
/// applies an entry's words after one range check when its lowest and highest words lie in the
/// writable segment, and that shortcut accepts nothing the word-by-word check
/// refuses. The library's 40 pointers are one address entry and one bitmap; the address entry is
/// moved so the run ends on the writable segment's last word (all 40 applied), crosses its end
/// (the words inside applied in order, then the first one past it refused), starts past it or
/// across it, or lies in the read-only text.
#[test]
fn reloc_relr_entry_checks_its_whole_run() {
    if !cc_ok() {
        return;
    }
    let d = dir("relrrun");
    let src = "static long x[64];
long *p[40] = { &x[0], &x[1], &x[2], &x[3], &x[4], &x[5], &x[6], &x[7], &x[8], &x[9], &x[10], &x[11], &x[12], &x[13],
  &x[14], &x[15], &x[16], &x[17], &x[18], &x[19], &x[20], &x[21], &x[22], &x[23], &x[24], &x[25], &x[26], &x[27], &x[28],
  &x[29], &x[30], &x[31], &x[32], &x[33], &x[34], &x[35], &x[36], &x[37], &x[38], &x[39] };\n";
    let lib = std::fs::read(build(&d, "librr.so", src, &["-fPIC", "-shared", "-Wl,-z,pack-relative-relocs"])).unwrap();
    let elf = Elf::parse::<Native>(&lib).unwrap();
    let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == 1).collect();
    let rw = *loads.iter().find(|p| p.flags & 2 != 0).expect("a writable PT_LOAD");
    let ro = *loads.iter().find(|p| p.flags & 2 == 0 && p.memsz >= 8).expect("a read-only PT_LOAD");
    let dynm = elf.dynamic().unwrap().unwrap();
    let relr = dynm.get(niji_ld::elf::dt::RELR).expect("DT_RELR");
    let words: Vec<u64> = dynm.relr().unwrap().unwrap().map(Result::unwrap).collect();
    assert_eq!(words.len(), 40, "the 40 pointers are RELR words");
    assert!(words.windows(2).all(|w| w[1] == w[0] + 8), "in one run");
    assert_eq!(dynm.get(niji_ld::elf::dt::RELRSZ), Some(16), "one address entry and one bitmap");
    // The address entry's file offset (the first PT_LOAD maps the file from offset 0 at address 0).
    let at = usize::try_from(loads[0].offset + relr - loads[0].vaddr).unwrap();
    let end = rw.vaddr + rw.memsz;
    // (address entry, the first word refused; None: all applied).
    let cases = [
        (words[0], None),
        (end - 40 * 8, None),
        (end - 39 * 8, Some(end)),
        (end - 8, Some(end)),
        (end, Some(end)),
        (end - 4, Some(end - 4)),
        (ro.vaddr, Some(ro.vaddr)),
        (rw.vaddr - 16, Some(rw.vaddr - 16)),
    ];
    for (start, refused) in cases {
        let mut f = lib.clone();
        f[at..at + 8].copy_from_slice(&start.to_le_bytes());
        let elf = Elf::parse::<Native>(&f).unwrap();
        let mut m = Model { mem: BTreeMap::new(), spans: vec![], log: vec![], prot: BTreeMap::new(), after_call: false };
        let (mut lo, mut hi) = (u64::MAX, 0);
        for ph in elf.program_headers().filter(|p| p.p_type == 1) {
            // A writable segment's words read 0x10 apart from its start, so each applied word is told apart.
            let mut v = vec![0u8; ph.memsz as usize];
            v[..ph.filesz as usize].copy_from_slice(elf.segment_bytes(&ph).unwrap());
            if ph.flags & 2 != 0 {
                for (k, w) in v.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                    w.copy_from_slice(&(0x10 * k as u64).to_le_bytes());
                }
            }
            m.mem.insert(bias(0) + ph.vaddr, v);
            (lo, hi) = (lo.min(bias(0) + ph.vaddr), hi.max(bias(0) + ph.vaddr + ph.memsz));
        }
        m.spans.push((lo, hi));
        let objs = [Obj::new(elf.dynamic().unwrap().unwrap(), bias(0), b"librr.so", None)];
        let syms = [Object::new(objs[0].dynm).unwrap()];
        let set = Objects { objs: &objs, syms: &syms, global: &[0] };
        let mut unique = UniqueTable::<8, 256>::default();
        let r = reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut unique, &mut memo_room());
        assert_eq!(r.map_err(|e| e.error), refused.map_or(Ok(()), |a| Err(RelocError::Outside(a))), "run from {start:#x}");
        // Every word of the run before the refused one (all of them when none is) holds its value
        // plus the bias; the rest of the writable segment is as it was.
        let stop = refused.unwrap_or(u64::MAX);
        for w in (rw.vaddr..end).step_by(8) {
            let old = 0x10 * ((w - rw.vaddr) / 8);
            let applied = (start..start + 40 * 8).contains(&w) && w < stop;
            assert_eq!(word(&mut m, bias(0) + w), if applied { old + bias(0) } else { old }, "word {w:#x}, run from {start:#x}");
        }
    }
}

/// Covers no spec clause (design §6, `Relas::relative_prefix`'s contract): the prefix loop leaves
/// the table iterator just after the run it applied, so the entries after it are yielded once,
/// in order; a count past the run stops at the first other entry; when the callback fails, the
/// iterator stands on the entry it failed for (even though `self.off` is updated after the loop).
#[test]
fn reloc_relative_prefix_leaves_the_table_after_its_run() {
    if !cc_ok() {
        return;
    }
    let d = dir("prefixpos");
    let src = "static int x[512]; int *p = &x[1]; int *q = &x[2]; extern int e; int *r = &e;\n";
    let lib = std::fs::read(build(&d, "libpp.so", src, &["-fPIC", "-shared"])).unwrap();
    let elf = Elf::parse::<Native>(&lib).unwrap();
    let dynm = elf.dynamic().unwrap().unwrap();
    let all: Vec<_> = dynm.rela::<Native>().unwrap().unwrap().collect();
    assert_eq!(all.iter().map(|r| r.kind == RelocKind::Relative).collect::<Vec<_>>(), [true, true, false], "two RELATIVE entries, then the reference to e");
    for n in [2, 3, usize::MAX] {
        let mut rs = dynm.rela::<Native>().unwrap().unwrap();
        let mut seen = vec![];
        assert_eq!(rs.relative_prefix(n, |at, a| -> Result<(), ()> { seen.push((at, a)); Ok(()) }), Ok(()));
        assert_eq!(seen, [(all[0].offset, all[0].addend), (all[1].offset, all[1].addend)], "count {n}: the run, in order");
        let rest: Vec<_> = rs.map(|r| r.offset).collect();
        assert_eq!(rest, [all[2].offset], "count {n}: only the entry after the run follows");
    }
    let mut rs = dynm.rela::<Native>().unwrap().unwrap();
    let mut calls = 0;
    let failed = rs.relative_prefix(2, |at, _| {
        calls += 1;
        if calls == 2 { Err(at) } else { Ok(()) }
    });
    assert_eq!(failed, Err(all[1].offset), "the second entry's error");
    let rest: Vec<_> = rs.map(|r| r.offset).collect();
    assert_eq!(rest, [all[1].offset, all[2].offset], "the iterator stands on the entry that failed");
}

// ------------------------------------------------------------------ (3) the built ld.so

// ------------------------------------------------------------------ the quick path

/// `files` (load order) in a fresh model at their biases, and their relocator views.
fn model_of<'a>(files: &'a [Vec<u8>], names: &'a [Vec<u8>]) -> (Model, Vec<Obj<'a>>) {
    let mut m = Model { mem: BTreeMap::new(), spans: vec![], log: vec![], prot: BTreeMap::new(), after_call: false };
    let mut objs = vec![];
    for (i, f) in files.iter().enumerate() {
        let elf = Elf::parse::<Native>(f).unwrap();
        let (mut lo, mut hi) = (u64::MAX, 0);
        for ph in elf.program_headers().filter(|p| p.p_type == 1) {
            let mut v = vec![0u8; ph.memsz as usize];
            v[..ph.filesz as usize].copy_from_slice(elf.segment_bytes(&ph).unwrap());
            m.mem.insert(bias(i) + ph.vaddr, v);
            (lo, hi) = (lo.min(bias(i) + ph.vaddr), hi.max(bias(i) + ph.vaddr + ph.memsz));
        }
        m.spans.push((lo, hi));
        objs.push(Obj::new(elf.dynamic().unwrap().unwrap(), bias(i), &names[i], None));
    }
    (m, objs)
}

/// s27_1_c_1 (D-27.11 version binding; versions compared by index): a library
/// defines `vf` twice, `vf@V1` (hidden, older) and `vf@@V2` (default), adjacent in one hash chain. A
/// program linked when V1 was the default binds both its references to the V1 definition, and one
/// linked against the library as it is binds both to V2: whichever definition comes first in the
/// chain, each reference binds its own version, and the second reference (its definition then known
/// by index) binds as the first.
#[test]
fn reloc_quick_versions_bind_by_index_each_to_its_own() {
    if !cc_ok() {
        return;
    }
    let d = dir("quickver");
    std::fs::write(d.join("old.map"), "V1 { global: vf; local: *; };\n").unwrap();
    // Only the two implementations are local: `local: *` would also hide `vf@V1`.
    std::fs::write(d.join("v.map"), "V1 { local: vf_*; };\nV2 { } V1;\n").unwrap();
    let old_map = format!("-Wl,--version-script={}", d.join("old.map").display());
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let old = build(&d, "libv_old.so", "int vf(void) { return 1; }\n", &["-fPIC", "-shared", "-Wl,-soname,libv.so", &old_map]);
    let lib_src = "int vf_1(void) { return 1; }\nint vf_2(void) { return 2; }\n__asm__(\".symver vf_1, vf@V1\");\n__asm__(\".symver vf_2, vf@@V2\");\n";
    let lib = build(&d, "libv.so", lib_src, &["-fPIC", "-shared", "-Wl,-soname,libv.so", &map]);
    let src = "extern int vf(void);\nint (*p1)(void) = vf; int (*p2)(void) = vf;\nvoid _start(void) { for (;;) {} }\n";
    let prog_old = build(&d, "prog_old", src, &["-fPIE", "-pie", "-Wl,--export-dynamic", old.to_str().unwrap()]);
    let prog_new = build(&d, "prog_new", src, &["-fPIE", "-pie", "-Wl,--export-dynamic", lib.to_str().unwrap()]);
    let lib_bytes = std::fs::read(&lib).unwrap();
    let lib_elf = Elf::parse::<Native>(&lib_bytes).unwrap();
    let lib_view = Object::new(lib_elf.dynamic().unwrap().unwrap()).unwrap();
    let def = |v: &[u8]| bias(1) + lib_view.lookup(&Request::new(b"vf", Want::Version(v))).unwrap().unwrap().st.value;
    let (v1, v2) = (def(b"V1"), def(b"V2"));
    assert_ne!(v1, v2, "two definitions");
    for (prog, want, what) in [(&prog_old, v1, "vf@V1"), (&prog_new, v2, "vf@@V2")] {
        let files = vec![std::fs::read(prog).unwrap(), lib_bytes.clone()];
        let names = vec![prog.to_str().unwrap().as_bytes().to_vec(), b"libv.so".to_vec()];
        let (mut m, objs) = model_of(&files, &names);
        let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
        let global: Vec<usize> = (0..objs.len()).collect();
        let set = Objects { objs: &objs, syms: &syms, global: &global };
        reloc::check_versions(&objs).unwrap();
        reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut ScopeOrder, &mut memo_room()).unwrap();
        for var in ["p1", "p2"] {
            assert_eq!(word(&mut m, bias(0) + sym_value(&files[0], var.as_bytes())), want, "{} {var} binds {what}", prog.display());
        }
    }
}

/// s27_1_c_1 (D-27.11 version binding; version names of a relocation pass read as fixed records):
/// a library defines `a@V1`, `b@V2`, `c@V1` and `c@@V2`. A program needing
/// both versions binds `a`, `b` and `c` each to its own version's definition (the requirements'
/// indices map to their own names), and the library's own reference to `c` binds to `c@@V2` (its
/// definitions' indices map to their own names).
#[test]
fn reloc_quick_versions_needed_and_defined_map_each_index_to_its_name() {
    if !cc_ok() {
        return;
    }
    let d = dir("quickvernames");
    std::fs::write(d.join("v.map"), "V1 { global: a; local: c_*; };\nV2 { global: b; lc; } V1;\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let lib_src = "int a(void) { return 10; }\nint b(void) { return 20; }\n\
                   int c_1(void) { return 31; }\nint c_2(void) { return 32; }\n\
                   __asm__(\".symver c_1, c@V1\");\n__asm__(\".symver c_2, c@@V2\");\n\
                   extern int c(void);\nint (*lc)(void) = c;\n";
    let lib = build(&d, "libv.so", lib_src, &["-fPIC", "-shared", "-Wl,-soname,libv.so", &map]);
    let src = "extern int a(void), b(void), c(void);\nint (*pa)(void) = a, (*pb)(void) = b, (*pc)(void) = c;\nvoid _start(void) { for (;;) {} }\n";
    let prog = build(&d, "prog", src, &["-fPIE", "-pie", "-Wl,--export-dynamic", lib.to_str().unwrap()]);
    let lib_bytes = std::fs::read(&lib).unwrap();
    let lib_elf = Elf::parse::<Native>(&lib_bytes).unwrap();
    let lib_view = Object::new(lib_elf.dynamic().unwrap().unwrap()).unwrap();
    let def = |n: &[u8], v: &[u8]| bias(1) + lib_view.lookup(&Request::new(n, Want::Version(v))).unwrap().unwrap().st.value;
    let (a, b, c1, c2) = (def(b"a", b"V1"), def(b"b", b"V2"), def(b"c", b"V1"), def(b"c", b"V2"));
    assert_ne!(c1, c2, "two definitions of c");
    let files = vec![std::fs::read(&prog).unwrap(), lib_bytes.clone()];
    let names = vec![prog.to_str().unwrap().as_bytes().to_vec(), b"libv.so".to_vec()];
    let (mut m, objs) = model_of(&files, &names);
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let global: Vec<usize> = (0..objs.len()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    reloc::check_versions(&objs).unwrap();
    reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut ScopeOrder, &mut memo_room()).unwrap();
    for (k, var, want) in [(0, "pa", a), (0, "pb", b), (0, "pc", c2), (1, "lc", c2)] {
        assert_eq!(word(&mut m, bias(k) + sym_value(&files[k], var.as_bytes())), want, "{var}");
    }
}

/// s27_1_c_1 (D-27.11 version binding: a versioned reference binds the first definition in scope
/// order whose version has the reference's version name; version names read as fixed records):
/// a library defines `c@V1` and `c@@V2` and refers to
/// `c` (version V2, one of its own definitions); a program first in the scope also defines `c` under
/// a version named V2. The library's reference binds to the program's `c`: the library's definition
/// indices map to their own names, and the name decides a definition in another object.
#[test]
fn reloc_quick_own_version_binds_an_earlier_definition_by_name() {
    if !cc_ok() {
        return;
    }
    let d = dir("quickvername");
    std::fs::write(d.join("v.map"), "V1 { global: a; local: c_*; };\nV2 { global: lc; } V1;\n").unwrap();
    std::fs::write(d.join("p.map"), "V2 { global: c; local: *; };\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let pmap = format!("-Wl,--version-script={}", d.join("p.map").display());
    let lib_src = "int a(void) { return 10; }\nint c_1(void) { return 31; }\nint c_2(void) { return 32; }\n\
                   __asm__(\".symver c_1, c@V1\");\n__asm__(\".symver c_2, c@@V2\");\n\
                   extern int c(void);\nint (*lc)(void) = c;\n";
    let lib = build(&d, "libv.so", lib_src, &["-fPIC", "-shared", "-Wl,-soname,libv.so", &map]);
    let src = "extern int a(void);\nint (*pa)(void) = a;\nint c(void) { return 99; }\nvoid _start(void) { for (;;) {} }\n";
    let prog = build(&d, "prog", src, &["-fPIE", "-pie", "-Wl,--export-dynamic", &pmap, lib.to_str().unwrap()]);
    let files = vec![std::fs::read(&prog).unwrap(), std::fs::read(&lib).unwrap()];
    let names = vec![prog.to_str().unwrap().as_bytes().to_vec(), b"libv.so".to_vec()];
    let (mut m, objs) = model_of(&files, &names);
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let global: Vec<usize> = (0..objs.len()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    reloc::check_versions(&objs).unwrap();
    reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut ScopeOrder, &mut memo_room()).unwrap();
    let pc = bias(0) + sym_value(&files[0], b"c");
    assert_eq!(word(&mut m, bias(1) + sym_value(&files[1], b"lc")), pc, "lc binds the program's c@V2");
}

/// s27_1_c_1, s27_1_g_0 (spec/behaviour/dynlink.md "Symbol binding"): on the validated GNU-hash
/// quick path (`quick_candidate`), exported definitions with `versym` index 0 (`VER_NDX_LOCAL`) or
/// `0x8000` (`VERSYM_HIDDEN | 0`) bind like base definitions (`VER_NDX_GLOBAL`) for both
/// unversioned (`Quick::Oldest`) and versioned (`Quick::Version`) relocations.
#[test]
fn reloc_quick_versym_local_binds_as_base() {
    if !cc_ok() {
        return;
    }
    let d = dir("quickversymlocal");
    std::fs::write(d.join("v.map"), "V1 { global: vf; vg; };\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let lib_src = "int vf(void) { return 1; }\nint vg(void) { return 2; }\nint vb(void) { return 3; }\n";
    let lib = build(&d, "libv.so", lib_src, &["-fPIC", "-shared", "-Wl,-soname,libv.so", &map]);
    let prog_src = "extern int vf(void), vg(void), vb(void);\nint (*pf)(void) = vf; int (*pg)(void) = vg; int (*pb)(void) = vb;\nvoid _start(void) { for (;;) {} }\n";
    let prog = build(&d, "prog", prog_src, &["-fPIE", "-pie", "-Wl,--export-dynamic", lib.to_str().unwrap()]);
    let mut lib_bytes = std::fs::read(&lib).unwrap();
    let (vs_off, vf_sym, vb_sym) = {
        let elf = Elf::parse::<Native>(&lib_bytes).unwrap();
        let dynm = elf.dynamic().unwrap().unwrap();
        assert!(dynm.get(dt::GNU_HASH).is_some(), "libv.so has DT_GNU_HASH");
        let vs_va = dynm.get(dt::VERSYM).expect("DT_VERSYM");
        let ph = elf.program_headers().find(|p| p.p_type == 1 && p.vaddr <= vs_va && vs_va < p.vaddr + p.filesz).unwrap();
        let vs_off = (ph.offset + (vs_va - ph.vaddr)) as usize;
        let st = dynm.symtab().unwrap().unwrap();
        let find = |want: &[u8]| {
            (1..st.count().unwrap())
                .find(|&i| dynm.string(u64::from(st.get(i).unwrap().name)).unwrap() == want)
                .expect("symbol in libv.so")
        };
        (vs_off, find(b"vf"), find(b"vb"))
    };
    // Patch vf (versioned ref V1 -> Quick::Version) to versym 0x0000 and vb (unversioned ref ->
    // Quick::Oldest) to versym 0x8000; vg stays at V1 so DT_VERDEF satisfies check_versions.
    lib_bytes[vs_off + 2 * vf_sym as usize..vs_off + 2 * vf_sym as usize + 2].copy_from_slice(&0u16.to_le_bytes());
    lib_bytes[vs_off + 2 * vb_sym as usize..vs_off + 2 * vb_sym as usize + 2].copy_from_slice(&0x8000u16.to_le_bytes());

    let files = vec![std::fs::read(&prog).unwrap(), lib_bytes];
    let names = vec![prog.to_str().unwrap().as_bytes().to_vec(), b"libv.so".to_vec()];
    let (mut m, objs) = model_of(&files, &names);
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let global: Vec<usize> = (0..objs.len()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    reloc::check_versions(&objs).unwrap();
    reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut ScopeOrder, &mut memo_room()).unwrap();
    for (var, sym) in [("pf", b"vf".as_slice()), ("pg", b"vg".as_slice()), ("pb", b"vb".as_slice())] {
        let want = bias(1) + sym_value(&files[1], sym);
        assert_eq!(word(&mut m, bias(0) + sym_value(&files[0], var.as_bytes())), want, "{var}");
    }
}

/// Memo room lent by a vector, grown zeroed as the loader's mapping is.
#[derive(Default)]
struct VecRoom(Vec<reloc::MemoSlot>);

impl reloc::MemoRoom for VecRoom {
    fn slots(&mut self, n: usize) -> &mut [reloc::MemoSlot] {
        if n > self.0.len() {
            self.0 = vec![[0, 0]; n];
        }
        &mut self.0
    }
}

/// A symbol memo with room for any object (each call its own room).
fn memo_room() -> reloc::SymbolMemo<'static> {
    reloc::SymbolMemo::new(Box::leak(Box::new(VecRoom::default())))
}

/// The start's registry, counting the bindings the lookups report ([`UniqueRegistry::bound`]): one
/// per lookup that found a definition.
#[derive(Default)]
struct Counting(usize);

impl niji_ld::symbols::UniqueRegistry for Counting {
    fn find(&self, _name: &[u8], _version: &[u8]) -> Option<niji_ld::symbols::Found> {
        None
    }
    fn record(&mut self, _name: &[u8], _version: &[u8], _found: niji_ld::symbols::Found) -> Result<(), LookupError> {
        Ok(())
    }
    fn bound(&mut self, _by: usize, _found: &niji_ld::symbols::Found) {
        self.0 += 1;
    }
    fn scope_ordered(&self) -> bool {
        true
    }
}

/// s27_1_c_1, s27_1_g_0 (D-27.96 (D)): libraries naming the same symbols
/// hundreds of times (a function in two versions, an IFUNC, a TLS variable, data, an undefined weak)
/// relocate to the same bytes with the per-pass symbol memo as without it, with the same IFUNC
/// resolver calls in the same order (one per reference), looking each symbol up once per pass; two
/// libraries sharing one memo room each bind their own indices. A set whose pass 1 fails on an
/// undefined symbol after memoised IFUNC references runs no resolver.
#[test]
fn reloc_memo_duplicate_references_bind_as_each_lookup() {
    if !cc_ok() {
        return;
    }
    let d = dir("memo");
    std::fs::write(d.join("v.map"), "V1 { local: vf_*; };\nV2 { } V1;\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let def_src = "int vf_1(void) { return 1; }\nint vf_2(void) { return 2; }\n__asm__(\".symver vf_1, vf@V1\");\n__asm__(\".symver vf_2, vf@@V2\");\n\
static int real(void) { return 9; }\nstatic void *res(void) { return (void *)real; }\nint ifn(void) __attribute__((ifunc(\"res\")));\n\
int dd = 3, dd2 = 4;\n__thread int tv = 5;\nvoid *__tls_get_addr(void *p) { return p; }\n";
    let lib = build(&d, "libd.so", def_src, &["-fPIC", "-shared", "-Wl,-soname,libd.so", &map]);
    let ls = lib.to_str().unwrap();
    let refs = "extern int vf(void); extern int vf1(void); __asm__(\".symver vf1, vf@V1\");\nextern int ifn(void); extern int dd, dd2; extern int wk __attribute__((weak));\n\
extern __thread int tv;\nint gettv(void) { return tv; }\nint gettv2(void) { return tv + 1; }\n\
#define R5 (void *)vf, (void *)vf1, (void *)ifn, &dd, &wk\n#define R20 R5, R5, R5, R5\n#define R80 R20, R20, R20, R20\n";
    let u_src = format!("{refs}void *tab[] = {{ R80, R80 }};\n");
    let u2_src = format!("{refs}void *tab2[] = {{ &dd2, R80, &dd2 }};\n");
    let bad_src = "extern int ifn(void); extern int nope;\n#define R16 (void *)ifn, (void *)ifn, (void *)ifn, (void *)ifn\nvoid *t[] = { R16, R16, R16, R16, &nope };\n";
    let u = build(&d, "libu.so", &u_src, &["-fPIC", "-shared", ls]);
    let u2 = build(&d, "libu2.so", &u2_src, &["-fPIC", "-shared", ls]);
    let bad = build(&d, "libbad.so", bad_src, &["-fPIC", "-shared", "-Wl,-z,undefs", ls]);
    let load = |paths: &[&PathBuf]| -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        (paths.iter().map(|p| std::fs::read(p).unwrap()).collect(), paths.iter().map(|p| p.to_str().unwrap().as_bytes().to_vec()).collect())
    };
    let (files, names) = load(&[&u, &u2, &lib]);
    let run = |memo: bool| {
        let (mut m, mut objs) = model_of(&files, &names);
        objs[2].tls = Some(niji_ld::tls::Placed { module: 3, tp_offset: -64 });
        let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
        let global: Vec<usize> = (0..objs.len()).collect();
        let set = Objects { objs: &objs, syms: &syms, global: &global };
        reloc::check_versions(&objs).unwrap();
        let mut count = Counting::default();
        let mut none = reloc::NoRoom;
        let mut room = VecRoom::default();
        let mut sm = if memo { reloc::SymbolMemo::new(&mut room) } else { reloc::SymbolMemo::new(&mut none) };
        reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut count, &mut sm).unwrap();
        (m.mem, m.log, count.0)
    };
    let (mem_off, log_off, looked_off) = run(false);
    let (mem_on, log_on, looked_on) = run(true);
    let ifn_refs = 2 * 16 + 16;
    assert_eq!(log_on.iter().filter(|e| matches!(e, Ev::Call(_))).count(), ifn_refs, "one resolver call per IFUNC reference");
    assert_eq!(log_on, log_off, "the same stores and resolver calls in the same order");
    assert!(mem_on == mem_off, "the memo changed a relocated byte");
    // Without the memo every reference is looked up (pass 2 again); with it once per symbol and pass.
    assert!(looked_off >= 2 * (128 + 66), "every reference looked up without the memo: {looked_off}");
    assert!(looked_on <= 40, "each symbol looked up once per pass with the memo: {looked_on}");
    // The versions stayed apart: `vf` binds V2, `vf1` V1; the weak undefined is 0.
    let (mut m, _) = model_of(&files, &names);
    m.mem = mem_on;
    let lib_view = Object::new(Elf::parse::<Native>(&files[2]).unwrap().dynamic().unwrap().unwrap()).unwrap();
    let def = |v: &[u8]| bias(2) + lib_view.lookup(&Request::new(b"vf", Want::Version(v))).unwrap().unwrap().st.value;
    for (k, base, at) in [(0usize, bias(0), sym_value(&files[0], b"tab")), (1, bias(1), sym_value(&files[1], b"tab2") + 8)] {
        let mut w = |n: u64| word(&mut m, base + at + 8 * n);
        assert_eq!((w(0), w(1), w(4)), (def(b"V2"), def(b"V1"), 0), "object {k}: vf@@V2, vf@V1, weak undefined");
        assert_eq!(w(3), bias(2) + sym_value(&files[2], b"dd"), "object {k}: dd");
    }
    assert_eq!(word(&mut m, bias(1) + sym_value(&files[1], b"tab2")), bias(2) + sym_value(&files[2], b"dd2"), "libu2's own first index");
    // Pass 1 of a failing set (as `dlopen` runs it): no resolver runs.
    let (files, names) = load(&[&bad, &lib]);
    let (mut m, objs) = model_of(&files, &names);
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &[0, 1] };
    let mut sm = memo_room();
    let r = (0..2).rev().try_for_each(|i| reloc::relocate_first::<Native, _>(&set, i, &mut m, 4096, &mut Counting::default(), &mut sm).map(|_| ()));
    assert!(matches!(r, Err(RelocError::Undefined(b"nope"))), "{r:?}");
    assert!(!m.log.iter().any(|e| matches!(e, Ev::Call(_))), "a resolver ran in a failing set: {:?}", m.log);
}

/// [`Model`] of an image that binds lazily (lazy binding words 0x1111, 0x2222) and gives each TLS
/// descriptor of a block with no static place a record of its own: `.1` counts the records taken.
struct LazyImage(Model, u64);

impl Image for LazyImage {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        self.0.store(at, bytes);
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        self.0.load(at, out);
    }
    fn copy(&mut self, to: u64, from: u64, len: u64) {
        self.0.copy(to, from, len);
    }
    fn call(&mut self, resolver: u64) -> u64 {
        self.0.call(resolver)
    }
    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        self.0.protect(at, len, prot)
    }
    fn tlsdesc_dynamic(&mut self, _module: u64, _offset: u64) -> Option<[u64; 2]> {
        self.1 += 1;
        Some([0xd0d0, self.1])
    }
    fn lazy_words(&mut self, _i: usize) -> Option<[u64; 2]> {
        Some([0x1111, 0x2222])
    }
}

// ARCH(x86_64): the psABI's R_X86_64_TLSDESC.
const TLSDESC: u32 = 36;

/// A copy of `file` with its TLS descriptor entries first in its `DT_JMPREL` table, the others in
/// their order: the link editor writes them after the `JUMP_SLOT`s, so a walk would meet them last.
fn tlsdesc_first(file: &[u8]) -> Vec<u8> {
    let elf = Elf::parse::<Native>(file).unwrap();
    let dynm = elf.dynamic().unwrap().unwrap();
    let (at, size) = (dynm.get(dt::JMPREL).unwrap(), dynm.get(dt::PLTRELSZ).unwrap());
    let ph = elf.program_headers().find(|p| p.p_type == 1 && p.vaddr <= at && at + size <= p.vaddr + p.filesz).unwrap();
    let off = (at - ph.vaddr + ph.offset) as usize;
    let mut out = file.to_vec();
    let table = &mut out[off..off + size as usize];
    let kind = |e: &[u8]| u32::from_le_bytes(e[8..12].try_into().unwrap());
    let mut ents: Vec<Vec<u8>> = table.chunks(24).map(<[u8]>::to_vec).collect();
    ents.sort_by_key(|e| kind(e) != TLSDESC);
    assert_eq!(kind(&ents[0]), TLSDESC, "a TLS descriptor in DT_JMPREL");
    table.copy_from_slice(&ents.concat());
    out
}

/// s27_1_c_1_2 (`RTLD_LAZY`: functions bound at their first call): an object that binds lazily, with
/// a TLS descriptor of a block with no static place alongside both resolvable (IFUNC) and unresolved
/// `JUMP_SLOT`s and an eager data IFUNC relocation (`picked_ptr`), relocates in pass 1 and pass 2:
/// the descriptor keeps the one record pass 1 took, every writable non-RELRO `JUMP_SLOT` stays
/// deferred with its PLT entry's address plus the bias, GOT[1] and GOT[2] hold the image's words,
/// and the data IFUNC relocation still resolves in pass 2. Both lookup paths (GNU hash and SysV hash
/// only) and both `DT_JMPREL` orderings (as linked and descriptor first) are covered. A descriptor
/// naming an undefined TLS variable still fails the load.
#[test]
fn reloc_lazy_slot_after_a_tls_descriptor_keeps_its_record() {
    if !cc_ok() {
        return;
    }
    let d = dir("lazy-tlsdesc");
    let src = "__thread int tv = 5;\nextern int missing(int);\nint get(void) { return tv; }\nint call(int x) { return missing(x); }\n\
static int impl(int x) { return x + 1; }\nstatic void *pick(void) { return (void *)impl; }\n\
int picked(int) __attribute__((ifunc(\"pick\")));\nint (*picked_ptr)(int) = picked;\nint use_picked(int x) { return picked(x); }\n";
    let bad_src = "extern __thread int nope;\nextern int missing(int);\nint get(void) { return nope; }\nint call(int x) { return missing(x); }\n";
    for (name, src, hash) in [("libgnu.so", src, "gnu"), ("libsysv.so", src, "sysv"), ("libbad.so", bad_src, "gnu")] {
        let style = format!("-Wl,--hash-style={hash}");
        let lib = build(&d, name, src, &["-fPIC", "-shared", "-mtls-dialect=gnu2", "-Wl,-z,lazy", &style]);
        let linked = std::fs::read(&lib).unwrap();
        for (desc_first, file) in [(false, linked.clone()), (true, tlsdesc_first(&linked))] {
            let label = &format!("{name} ({})", if desc_first { "descriptor first" } else { "as linked" });
            let files = [file];
            let names = [name.as_bytes().to_vec()];
            let name = label;
            let (m, mut objs) = model_of(&files, &names);
            objs[0].tls = Some(niji_ld::tls::Placed { module: 1, tp_offset: niji_ld::tls::NO_STATIC });
            let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
            let set = Objects { objs: &objs, syms: &syms, global: &[0] };
            let mut img = LazyImage(m, 0);
            let first = reloc::relocate_first::<Native, _>(&set, 0, &mut img, 4096, &mut Counting::default(), &mut memo_room());
            if name.starts_with("libbad.so") {
                assert!(matches!(first, Err(RelocError::Undefined(b"nope"))), "{name}: {first:?}");
                continue;
            }
            assert!(matches!(first, Ok(true)), "{name}: pass 1 (data IFUNC deferred) {first:?}");
            let second = reloc::relocate_deferred::<Native, _>(&set, 0, &mut img, &mut Counting::default(), &mut memo_room());
            assert!(second.is_ok(), "{name}: pass 2 {second:?}");
            assert_eq!(img.1, 1, "{name}: TLS descriptor records taken");
            assert!(img.0.log.iter().any(|e| matches!(e, Ev::Call(_))), "{name}: data IFUNC resolver ran in pass 2");
            let (mut orig, _) = model_of(&files, &names);
            let mut seen = (0, 0);
            for r in objs[0].dynm.jmprel::<Native>().unwrap().unwrap() {
                let at = bias(0) + r.offset;
                let w = word(&mut img.0, at);
                if r.kind == RelocKind::TlsDesc {
                    assert_eq!(seen.1, if desc_first { 0 } else { 2 }, "{name}: lazy JUMP_SLOTs before the descriptor");
                    assert_eq!((w, word(&mut img.0, at + 8)), (0xd0d0, 1), "{name}: the descriptor's first record");
                    seen.0 += 1;
                } else {
                    assert_eq!(r.kind, RelocKind::JumpSlot, "{name}: unexpected DT_JMPREL entry {:?}", r.kind);
                    assert_eq!(w, word(&mut orig, at) + bias(0), "{name}: lazy JUMP_SLOT keeps biased PLT stub");
                    seen.1 += 1;
                }
            }
            assert_eq!(seen, (1, 2), "{name}: 1 descriptor, 2 lazy JUMP_SLOTs (resolvable IFUNC + unresolved)");
            let got = bias(0) + objs[0].dynm.get(dt::PLTGOT).unwrap() + 8;
            assert_eq!((word(&mut img.0, got), word(&mut img.0, got + 8)), (0x1111, 0x2222), "{name}: GOT[1], GOT[2]");
        }
    }
}

/// [`Model`] that also records [`Image::noted_copy`]'s notes.
struct Noting(Model, Vec<(usize, u64)>);

impl Image for Noting {
    fn store(&mut self, at: u64, bytes: &[u8]) {
        self.0.store(at, bytes);
    }
    fn load(&mut self, at: u64, out: &mut [u8]) {
        self.0.load(at, out);
    }
    fn copy(&mut self, to: u64, from: u64, len: u64) {
        self.0.copy(to, from, len);
    }
    fn call(&mut self, resolver: u64) -> u64 {
        self.0.call(resolver)
    }
    fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
        self.0.protect(at, len, prot)
    }
    fn noted_copy(&mut self, k: usize, to: u64) {
        self.1.push((k, to));
    }
}

/// no spec clause (D-5.13: the C library writes an old binary's COPY of a
/// legacy ctype object): the relocator notes a program's COPY of a `reloc::NOTED_COPIES` object only
/// when the reference names `GLIBC_2.2.5` and the copy is at least a pointer wide, at the copy's
/// address; a COPY of another version, a narrower one and one of another name are not noted.
#[test]
fn reloc_notes_the_programs_copy_of_the_legacy_ctype_objects() {
    if !cc_ok() {
        return;
    }
    let d = dir("notedcopy");
    std::fs::write(d.join("c.map"), "GLIBC_2.2.5 { global: __ctype_b; __ctype_toupper; __ctype32_b; plain; local: *; };\nOTHER_1 { global: __ctype_tolower; } GLIBC_2.2.5;\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("c.map").display());
    let lib_src = "void *__ctype_b = (void *)1; void *__ctype_tolower = (void *)2; int __ctype_toupper = 3; void *__ctype32_b = (void *)4; void *plain = (void *)5;\n";
    let lib = build(&d, "libc6.so", lib_src, &["-fPIC", "-shared", "-Wl,-soname,libc6.so", &map]);
    let src = "extern void *__ctype_b, *__ctype_tolower, *__ctype32_b, *plain; extern int __ctype_toupper;\n\
               void *volatile ps[5];\n\
               void _start(void) { ps[0] = &__ctype_b; ps[1] = &__ctype_tolower; ps[2] = &__ctype_toupper; ps[3] = &__ctype32_b; ps[4] = &plain; for (;;) {} }\n";
    let prog = build(&d, "prog", src, &["-fno-pie", "-no-pie", lib.to_str().unwrap()]);
    let files = vec![std::fs::read(&prog).unwrap(), std::fs::read(&lib).unwrap()];
    let names = vec![prog.to_str().unwrap().as_bytes().to_vec(), b"libc6.so".to_vec()];
    let copies = std::process::Command::new("readelf").args(["-rW"]).arg(&prog).output().map(|o| String::from_utf8_lossy(&o.stdout).matches("R_X86_64_COPY").count()).unwrap_or(5);
    assert_eq!(copies, 5, "the program copies all five objects");
    let (m, objs) = model_of(&files, &names);
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let global: Vec<usize> = (0..objs.len()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    reloc::check_versions(&objs).unwrap();
    let mut img = Noting(m, vec![]);
    reloc::relocate_all::<Native, _>(&set, &mut img, 4096, &mut ScopeOrder, &mut memo_room()).unwrap();
    let at = |name: &[u8]| bias(0) + sym_value(&files[0], name);
    let mut noted = img.1.clone();
    noted.sort_unstable();
    assert_eq!(noted, vec![(0, at(b"__ctype_b")), (3, at(b"__ctype32_b"))], "only the pointer-wide GLIBC_2.2.5 copies are noted, each at its copy");
    assert_eq!(word(&mut img.0, at(b"__ctype_b")), 1, "the COPY itself is applied as before");
}

/// no spec clause (loaded object data is untrusted): a definer
/// whose string table does not end in a NUL fails the map-time validation, so its lookups take the
/// exact walk, which reports the unterminated name: the reference is neither bound nor skipped.
#[test]
fn reloc_quick_unterminated_string_table_is_the_exact_walks_error() {
    if !cc_ok() {
        return;
    }
    let d = dir("quickstr");
    let lib = build(&d, "libz.so", "int zfn(void) { return 3; }\n", &["-fPIC", "-shared"]);
    let src = "extern int zfn(void); int (*p)(void) = zfn; void _start(void) { for (;;) {} }\n";
    let prog = build(&d, "prog", src, &["-fPIE", "-pie", lib.to_str().unwrap()]);
    let mut lib_bytes = std::fs::read(&lib).unwrap();
    let (off, dynoff) = {
        let elf = Elf::parse::<Native>(&lib_bytes).unwrap();
        let o = Object::new(elf.dynamic().unwrap().unwrap()).unwrap();
        (o.lookup(&Request::new(b"zfn", Want::Oldest)).unwrap().unwrap().st.name, elf.program_headers().find(|p| p.p_type == 2).unwrap().offset as usize)
    };
    // DT_STRSZ cut inside "zfn": the table ends in "zf", with no NUL.
    let mut k = dynoff;
    loop {
        let tag = u64::from_le_bytes(lib_bytes[k..k + 8].try_into().unwrap());
        assert_ne!(tag, 0, "no DT_STRSZ");
        if tag == 10 {
            lib_bytes[k + 8..k + 16].copy_from_slice(&(u64::from(off) + 2).to_le_bytes());
            break;
        }
        k += 16;
    }
    let files = vec![std::fs::read(&prog).unwrap(), lib_bytes];
    let names = vec![b"prog".to_vec(), lib.to_str().unwrap().as_bytes().to_vec()];
    let (mut m, objs) = model_of(&files, &names);
    let syms: Vec<Object> = objs.iter().map(|o| Object::new(o.dynm).unwrap()).collect();
    let global: Vec<usize> = (0..objs.len()).collect();
    let set = Objects { objs: &objs, syms: &syms, global: &global };
    let err = reloc::relocate_all::<Native, _>(&set, &mut m, 4096, &mut ScopeOrder, &mut memo_room()).unwrap_err();
    assert!(
        matches!(err.error, RelocError::Lookup(LookupError::Elf(ElfError::StringUnterminated(o))) if o == u64::from(off)),
        "the exact walk's error for the unterminated name, not a binding or an undefined symbol: {:?}",
        err.error
    );
}

fn run(cmd: &mut Command) -> (Option<i32>, Option<i32>, String) {
    use std::os::unix::process::ExitStatusExt;
    let o = cmd.output().unwrap();
    (o.status.code(), o.status.signal(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// s27_1_c_1, s27_1_g_0: a `-nostdlib` program with three shared objects (64, RELATIVE, GLOB_DAT,
/// JUMP_SLOT, COPY, IRELATIVE, IFUNC-bound references, TEXTREL) runs and sees every value right, both
/// as `ld.so PROGRAM` and started by the kernel through `PT_INTERP`.
#[test]
fn reloc_ldso_runs_multi_object_program() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("run");
    let [.., p] = corpus(&d, &[]);
    for _ in 0..4 {
        let (code, sig, err) = run(Command::new(&ld).arg(&p));
        assert_eq!((code, sig), (Some(0), None), "ld.so PROG: check number {code:?} failed; stderr: {err}");
    }
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let [.., p2] = corpus(&d, &[&interp]);
    let (code, sig, err) = run(&mut Command::new(&p2));
    assert_eq!((code, sig), (Some(0), None), "PT_INTERP: check number {code:?} failed; stderr: {err}");
}

/// no spec clause: a library reached by two paths (its own and a symlink) is one
/// object, loaded once: the program sees exactly one executable mapping of it.
#[test]
fn reloc_ldso_one_object_by_two_paths() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("ident");
    let b = build(&d, "libb.so", LIBB, &["-fPIC", "-shared"]);
    let alias = d.join("libalias.so");
    std::os::unix::fs::symlink(&b, &alias).unwrap();
    // Copies /proc/self/maps to standard output; exits 0 when libb.so's function answers.
    let src = "extern int b_fn(void);
static long sc(long n, long a, long b, long c) { long r; __asm__ volatile(\"syscall\" : \"=a\"(r) : \"a\"(n), \"D\"(a), \"S\"(b), \"d\"(c) : \"rcx\", \"r11\", \"memory\"); return r; }
static char buf[1 << 16];
void _start(void) {
  long fd = sc(2, (long)\"/proc/self/maps\", 0, 0), n = 0, r;
  while (fd >= 0 && (r = sc(0, fd, (long)buf + n, sizeof buf - n)) > 0) n += r;
  sc(1, 1, (long)buf, n);
  sc(60, b_fn() == 5 ? 0 : 99, 0, 0);
}
";
    // The executable mappings of the program run by ld.so (the loader maps without file names, so
    // count them all and compare with the same program naming libb.so once).
    let exec_maps = |p: &Path| {
        let o = Command::new(&ld).arg(p).output().unwrap();
        let maps = String::from_utf8_lossy(&o.stdout).into_owned();
        let n = maps.lines().filter(|l| l.split_whitespace().nth(1).is_some_and(|p| p.contains('x'))).count();
        (o.status.code(), n, maps)
    };
    let once = build(&d, "pone", src, &["-fPIE", "-pie", b.to_str().unwrap()]);
    let p = build(&d, "pid", src, &["-fPIE", "-pie", "-Wl,--no-as-needed", b.to_str().unwrap(), alias.to_str().unwrap()]);
    let file = std::fs::read(&p).unwrap();
    assert!(file.windows(12).any(|w| w == b"libalias.so\0"), "the program names the symlink too");
    let (c1, n1, _) = exec_maps(&once);
    let (c2, n2, maps) = exec_maps(&p);
    assert_eq!((c1, c2), (Some(0), Some(0)), "both programs run");
    assert_eq!(n2, n1, "libb.so must be mapped executable exactly once:\n{maps}");
}

/// s27_1_f_0: a program needing VER_1 run against an unversioned stub stops with status 127 and a
/// message naming the object and the version (D-27.11).
#[test]
fn reloc_ldso_version_needed_from_unversioned_stub() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("stub");
    std::fs::write(d.join("v.map"), "VER_1 { global: v_fn; local: *; };\n").unwrap();
    let map = format!("-Wl,--version-script={}", d.join("v.map").display());
    let v = build(&d, "libv.so", "int v_fn(void) { return 1; }\n", &["-fPIC", "-shared", &map]);
    let src = "extern int v_fn(void); void _start(void) { __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(v_fn() - 1)); }\n";
    let p = build(&d, "pv", src, &["-fPIE", "-pie", v.to_str().unwrap()]);
    let (code, sig, err) = run(Command::new(&ld).arg(&p));
    assert_eq!((code, sig), (Some(0), None), "versioned library: {err}");
    build(&d, "libv.so", "int v_fn(void) { return 1; }\n", &["-fPIC", "-shared"]);
    let (code, sig, err) = run(Command::new(&ld).arg(&p));
    assert_eq!((code, sig), (Some(127), None), "unversioned stub must stop the load: {err}");
    assert!(err.contains("libv.so") && err.contains("VER_1") && err.contains("not found"), "message names object and version: {err}");
}

/// no spec clause (threat model loader rule 10): an object or a program asking for an
/// executable stack is refused with status 127, and nothing runs.
#[test]
fn reloc_ldso_refuses_executable_stack() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("xstack");
    let ok = "void _start(void) { __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(0)); }\n";
    let x = build(&d, "libx.so", "int x_fn(void) { return 1; }\n", &["-fPIC", "-shared", "-Wl,-z,execstack"]);
    // The program references nothing in libx.so: keep the DT_NEEDED entry where the toolchain links
    // --as-needed by default.
    let p = build(&d, "px", ok, &["-fPIE", "-pie", "-Wl,--no-as-needed", x.to_str().unwrap()]);
    let (code, sig, err) = run(Command::new(&ld).arg(&p));
    assert_eq!((code, sig), (Some(127), None), "library with an executable stack: {err}");
    assert!(err.contains("libx.so") && err.contains("executable stack"), "{err}");
    let q = build(&d, "pq", ok, &["-fPIE", "-pie", "-Wl,-z,execstack"]);
    let (code, sig, err) = run(Command::new(&ld).arg(&q));
    assert_eq!((code, sig), (Some(127), None), "program with an executable stack: {err}");
    assert!(err.contains("executable stack"), "{err}");
}

/// s27_1_c_1, design §6 (RELRO last): after relocation a dependency's RELRO data is read-only: a
/// program writing through it dies with SIGSEGV, while the same program reading it exits 0.
#[test]
fn reloc_ldso_relro_read_only_after_relocation() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("relro");
    let r = build(&d, "libr.so", "int r_x = 1; int *const r_p = &r_x; int **r_pp(void) { return (int **)&r_p; }\n", &["-fPIC", "-shared"]);
    let src = |write: bool| {
        format!(
            "extern int **r_pp(void); extern int r_x;
void _start(void) {{ int **pp = r_pp(); int c = *pp == &r_x ? 0 : 3; if ({}) *pp = 0; __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); }}\n",
            u8::from(write)
        )
    };
    let read = build(&d, "pread", &src(false), &["-fPIE", "-pie", r.to_str().unwrap()]);
    let (code, sig, err) = run(Command::new(&ld).arg(&read));
    assert_eq!((code, sig), (Some(0), None), "reading RELRO data: {err}");
    let write = build(&d, "pwrite", &src(true), &["-fPIE", "-pie", r.to_str().unwrap()]);
    let (code, sig, _) = run(Command::new(&ld).arg(&write));
    assert_eq!((code, sig), (None, Some(11)), "writing RELRO data after relocation must fault");
}

/// s27_1_c_1, design §6 (RELRO last), D-27.25 (amends D-27.10): a dependency whose `PT_GNU_RELRO`
/// spans two writable `PT_LOAD`s (GNU ld keeps RELRO inside one segment, so `split_relro_load`
/// rewrites the linked object's program headers) is relocated in both segments and its RELRO pages
/// in each segment are read-only afterwards: reading both ends exits 0, writing either dies with
/// SIGSEGV. Catches RELRO protected through only one segment's range.
#[test]
fn reloc_ldso_relro_across_segments() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("relro-split");
    // 1100 relocated pointers in .data.rel.ro: RELRO covers at least two whole pages.
    let src = "int r_x = 1; int *const r_p[1100] = { [0 ... 1099] = &r_x };
int **r_first(void) { return (int **)&r_p[0]; } int **r_last(void) { return (int **)&r_p[1099]; }\n";
    let r = build(&d, "libr.so", src, &["-fPIC", "-shared"]);
    let (file, at) = split_relro_load(&std::fs::read(&r).unwrap());
    let p = sym_value(&file, b"r_p");
    assert!(p < at && p + 1099 * 8 >= at, "r_p[0] ({p:#x}) must lie in the first segment and r_p[1099] in the second (split at {at:#x})");
    exec_stage::write_for_exec(&r, &file, 0o755);
    let prog = |name: &str, write: &str| {
        let s = format!(
            "extern int **r_first(void); extern int **r_last(void); extern int r_x;
void _start(void) {{ int **f = r_first(), **l = r_last(); int c = *f == &r_x && *l == &r_x ? 0 : 3; {write}
__asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); }}\n"
        );
        build(&d, name, &s, &["-fPIE", "-pie", r.to_str().unwrap()])
    };
    let (code, sig, err) = run(Command::new(&ld).arg(prog("pread", "")));
    assert_eq!((code, sig), (Some(0), None), "reading RELRO in both segments: {err}");
    for (name, write) in [("pfirst", "*f = 0;"), ("plast", "*l = 0;")] {
        let (code, sig, _) = run(Command::new(&ld).arg(prog(name, write)));
        assert_eq!((code, sig), (None, Some(11)), "{name}: writing RELRO in that segment after relocation must fault");
    }
}

/// `f` with the writable `PT_LOAD` holding `PT_GNU_RELRO`'s last whole page split in two at that
/// page (`at`, returned): the same bytes at the same addresses, now two adjacent segments, so RELRO
/// spans a segment boundary. The table keeps its size: the `PT_NOTE` header (unused by the loader)
/// gives its slot, and the second half follows the first so the `PT_LOAD`s stay in address order.
fn split_relro_load(f: &[u8]) -> (Vec<u8>, u64) {
    const PAGE: u64 = 4096;
    let rd = |o: usize| u64::from_le_bytes(f[o..o + 8].try_into().unwrap());
    let (phoff, phnum) = (rd(32) as usize, usize::from(u16::from_le_bytes([f[56], f[57]])));
    let hs: Vec<&[u8]> = (0..phnum).map(|i| &f[phoff + i * 56..phoff + i * 56 + 56]).collect();
    let ty = |h: &[u8]| u32::from_le_bytes(h[..4].try_into().unwrap());
    let word = |h: &[u8], i: usize| u64::from_le_bytes(h[8 * i..8 * i + 8].try_into().unwrap());
    let relro = hs.iter().find(|h| ty(h) == 0x6474_e552).expect("PT_GNU_RELRO");
    let (r, m) = (word(relro, 2), word(relro, 5));
    let at = ((r + m) & !(PAGE - 1)) - PAGE;
    assert!(at > r & !(PAGE - 1), "RELRO must cover two whole pages");
    let load = hs.iter().position(|h| ty(h) == 1 && word(h, 2) < at && at < word(h, 2) + word(h, 4)).expect("the PT_LOAD holding RELRO");
    let note = hs.iter().position(|h| ty(h) == 4).expect("a PT_NOTE slot to reuse");
    let set = |h: &[u8], o: u64, v: u64, fsz: u64, msz: u64, align: u64| {
        let mut n = h[..8].to_vec();
        for w in [o, v, v, fsz, msz, align] {
            n.extend(w.to_le_bytes());
        }
        n
    };
    let l = hs[load];
    let cut = at - word(l, 2);
    let mut table = Vec::new();
    for (i, h) in hs.iter().enumerate() {
        if i == load {
            table.push(set(l, word(l, 1), word(l, 2), cut, cut, word(l, 6)));
            table.push(set(l, word(l, 1) + cut, at, word(l, 4) - cut, word(l, 5) - cut, PAGE));
        } else if i != note {
            table.push(h.to_vec());
        }
    }
    assert_eq!(table.len(), phnum);
    let mut v = f.to_vec();
    v[phoff..phoff + 56 * phnum].copy_from_slice(&table.concat());
    (v, at)
}

// ------------------------------------------------------------------ (4) the program's memory image

/// A program (TEXTREL with `-Wl,-z,notext`) with one dependency that copies nothing: exits 0 when the
/// text holding `_start` is mapped `r-x` (never writable) when its code first runs and its
/// text-relocated word is right; 10 when the text is writable or not executable, 20 when no mapping
/// holds it, 11 for a wrong word.
const TEXT_PROG: &str = "extern int b_fn(void); int p_target = 9;
__asm__(\".text\\n.globl p_word\\n.type p_word,@object\\np_word: .quad p_target\\n.size p_word, 8\\n\");
extern long p_word;
void _start(void);
static long sc(long n, long a, long b, long c) { long r; __asm__ volatile(\"syscall\" : \"=a\"(r) : \"a\"(n), \"D\"(a), \"S\"(b), \"d\"(c) : \"rcx\", \"r11\", \"memory\"); return r; }
static char buf[1 << 16];
static unsigned long hex(const char **p) { unsigned long v = 0; for (;;) { char c = **p; int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1; if (d < 0) return v; v = v * 16 + d; (*p)++; } }
void _start(void) {
  long fd = sc(2, (long)\"/proc/self/maps\", 0, 0), n = 0, r;
  while (fd >= 0 && (r = sc(0, fd, (long)buf + n, sizeof buf - 1 - n)) > 0) n += r;
  buf[n] = 0;
  unsigned long me = (unsigned long)&_start; int code = 20;
  for (const char *p = buf; *p;) {
    unsigned long lo = hex(&p); p++; unsigned long hi = hex(&p); p++;
    if (lo <= me && me < hi) code = (p[0] == 'r' && p[1] == '-' && p[2] == 'x') ? 0 : 10;
    while (*p && *p != '\\n') p++;
    if (*p) p++;
  }
  if (code == 0 && (p_word != (long)&p_target || b_fn() != 5)) code = 11;
  sc(60, code, 0, 0);
}
";

/// The file bytes laid out at their link-time addresses (what the kernel maps, before relocation).
fn memory_of(file: &[u8], elf: &Elf<'_>) -> Vec<u8> {
    let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == 1).collect();
    let mut mem = vec![0u8; loads.iter().map(|p| (p.vaddr + p.memsz) as usize).max().unwrap()];
    for p in &loads {
        mem[p.vaddr as usize..(p.vaddr + p.filesz) as usize].copy_from_slice(&file[p.offset as usize..(p.offset + p.filesz) as usize]);
    }
    mem
}

/// Everything the relocator reads through the reader, as text (equal for two readers of one object).
fn reader_view(elf: &Elf<'_>) -> String {
    let d = elf.dynamic().unwrap().unwrap();
    let needed: Vec<_> = d.needed().map(|n| n.map(<[u8]>::to_vec)).collect();
    let count = d.symbol_count().unwrap().unwrap_or(0);
    let tab = d.symtab().unwrap().unwrap();
    let syms: Vec<_> = (0..count).map(|i| tab.get(i)).collect();
    let rela = d.rela::<Native>().unwrap().map(Iterator::collect::<Vec<_>>);
    let jmprel = d.jmprel::<Native>().unwrap().map(Iterator::collect::<Vec<_>>);
    format!("{:?}\n{needed:?}\n{syms:?}\n{rela:?}\n{jmprel:?}", d.entries().collect::<Vec<_>>())
}

/// no spec clause (D-27.18): the image-mode reader slices in place only `PT_LOAD`s
/// whose bytes cannot change during loading (never a writable one, never any of a text-relocated
/// program), copies the others that hold tables, and reads exactly what the file reader reads, for a
/// program with a GOT and for a text-relocated one; so does a reader checked without spans and given
/// them afterwards (D-27.97).
#[test]
fn reloc_image_reader_slices_only_unchanging_segments() {
    if !cc_ok() {
        return;
    }
    let d = dir("image");
    let [b, .., p] = corpus(&d, &[]);
    let t = build(&d, "ptext", TEXT_PROG, &["-fPIE", "-pie", "-Wl,-z,notext", b.to_str().unwrap()]);
    for (prog, textrel) in [(p, false), (t, true)] {
        let file = std::fs::read(&prog).unwrap();
        let elf = Elf::parse::<Native>(&file).unwrap();
        let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
        let dynamic = elf.segment_bytes(&dynph).unwrap().to_vec();
        let mem = memory_of(&file, &elf);
        let loads: Vec<_> = elf.program_headers().filter(|p| p.p_type == 1 && p.filesz != 0).collect();
        let kinds: Vec<_> = loads.iter().map(|p| elf.image_span_kind(p, &dynamic)).collect();
        for (p, k) in loads.iter().zip(&kinds) {
            assert!(
                !(*k == SpanKind::Live && (textrel || p.flags & 2 != 0)),
                "{}: a segment the relocator may store into is never sliced in place (flags {:#x}): {kinds:?}",
                prog.display(),
                p.flags
            );
        }
        assert_eq!(kinds.contains(&SpanKind::Copy), textrel, "{}: only the text-relocated program needs whole-segment copies: {kinds:?}", prog.display());
        let range = |p: &niji_ld::elf::ProgramHeader| p.vaddr as usize..(p.vaddr + p.filesz) as usize;
        let copies: Vec<(u64, Vec<u8>)> = loads.iter().zip(&kinds).filter(|(_, k)| **k == SpanKind::Copy).map(|(p, _)| (p.vaddr, mem[range(p)].to_vec())).collect();
        let mut spans: Vec<Span<'_>> = copies.iter().map(|(v, b)| Span { vaddr: *v, bytes: b }).collect();
        spans.push(Span { vaddr: dynph.vaddr, bytes: &dynamic });
        spans.extend(loads.iter().zip(&kinds).filter(|(_, k)| **k == SpanKind::Live).map(|(p, _)| Span { vaddr: p.vaddr, bytes: &mem[range(p)] }));
        let h = elf.header();
        let phdrs = &file[h.phoff as usize..h.phoff as usize + usize::from(h.phnum) * 56];
        let image = Elf::from_image::<Native>(phdrs, &spans).unwrap();
        assert_eq!(reader_view(&image), reader_view(&elf), "{}: the image reader reads what the file reader reads", prog.display());
        // D-27.97: the loader checks a table once, as a reader without spans, then gives it the spans.
        let probe = Elf::from_image::<Native>(phdrs, &[]).unwrap();
        let later = probe.with_spans(&spans).expect("an image reader takes spans");
        assert_eq!(reader_view(&later), reader_view(&elf), "{}: the image reader given its spans later reads what the file reader reads", prog.display());
        assert!(elf.with_spans(&spans).is_none(), "{}: a file reader does not become an image reader", prog.display());
    }
}

/// s27_1_c_1 (D-27.18): a program started by the kernel through `PT_INTERP` loads its
/// dependencies with no `/proc` at all (a chroot holding only the loader, the objects and the program).
#[test]
fn reloc_ldso_kernel_started_without_proc() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    if !Command::new("unshare").args(["-r", "true"]).status().is_ok_and(|s| s.success()) {
        eprintln!("SKIP: unshare -r (an unprivileged user namespace for chroot) is not available here");
        return;
    }
    let d = dir("noproc");
    let ld = std::fs::canonicalize(ld).unwrap();
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let files = corpus(&d, &[&interp]);
    let root = d.join("root");
    let inside = |p: &Path| root.join(p.strip_prefix("/").unwrap());
    for f in files.iter().chain([&ld]) {
        std::fs::create_dir_all(inside(f).parent().unwrap()).unwrap();
        // Copied by cp(1) (helpers/exec_stage.rs): the loader and the program are exec'd below, and a
        // copy written in this process can still be open for writing in a sibling test's forked child
        // (avoiding ETXTBSY).
        exec_stage::copy_for_exec(f, &inside(f));
    }
    assert!(!root.join("proc").exists());
    // `unshare --root` changes the root itself: no chroot(8), which sits outside many PATHs.
    // Contained (support/contain.rs).
    let (code, sig, err) = run(contain::user("unshare").arg("-r").arg(format!("--root={}", root.display())).arg(&files[3]));
    assert_eq!((code, sig), (Some(0), None), "kernel-started program without /proc: check number {code:?} failed; stderr: {err}");
}

/// s27_1_c_1 (D-27.18): a position-independent program without `PT_PHDR` runs, started
/// by the kernel and as `ld.so PROGRAM`: its load bias comes from its ELF header and the `PT_LOAD` that
/// holds its program headers (never 0 for want of `PT_PHDR`). Two programs: one with dependencies
/// (relocated and protected by `link`) and one without (RELATIVE relocations and its RELRO pages
/// handled in `run`, which then protects the pages at that bias).
#[test]
fn reloc_ldso_program_without_pt_phdr() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("nophdr");
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let [.., p] = corpus(&d, &[&interp]);
    let alone = build(
        &d,
        "palone",
        "int x = 1; int *const p = &x;
void _start(void) { int *q = *(int *const volatile *)&p; int c = q == &x ? 0 : 3; __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); }\n",
        &["-fPIE", "-pie", &interp],
    );
    for (i, p) in [p, alone].iter().enumerate() {
        without_pt_phdr(&ld, &d, p, &format!("prog{i}-nophdr"));
    }
}

/// Run `p` with its `PT_PHDR` made `PT_NULL` (written to `d/name`), kernel-started and as `ld.so PROGRAM`.
fn without_pt_phdr(ld: &Path, d: &Path, p: &Path, name: &str) {
    let mut file = std::fs::read(p).unwrap();
    let elf = Elf::parse::<Native>(&file).unwrap();
    let (phoff, phnum) = (elf.header().phoff as usize, usize::from(elf.header().phnum));
    let at = (0..phnum).map(|i| phoff + i * 56).find(|&o| file[o..o + 4] == 6u32.to_le_bytes()).expect("the linker gave the program a PT_PHDR");
    file[at..at + 4].copy_from_slice(&0u32.to_le_bytes()); // PT_PHDR -> PT_NULL
    let q = d.join(name);
    exec_stage::write_for_exec(&q, &file, 0o755);
    assert!(Elf::parse::<Native>(&file).unwrap().find(niji_ld::elf::pt::PHDR).is_none());
    let (code, sig, err) = run(&mut Command::new(&q));
    assert_eq!((code, sig), (Some(0), None), "{name}: kernel-started program without PT_PHDR: check number {code:?} failed; stderr: {err}");
    let (code, sig, err) = run(Command::new(ld).arg(&q));
    assert_eq!((code, sig), (Some(0), None), "{name}: ld.so PROGRAM without PT_PHDR: check number {code:?} failed; stderr: {err}");
}

/// A copy of `lib/libc.so.6` at `d/name` whose `DT_SONAME` is retagged `DT_CHECKSUM` (so a program
/// linked against it names it by path: `ld.so` has no library search yet), changed by `edit`.
fn libc_by_path(lib: &Path, d: &Path, name: &str, edit: impl FnOnce(&mut Vec<u8>)) -> std::path::PathBuf {
    let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
    let elf = Elf::parse::<Native>(&so).unwrap();
    let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
    let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has a DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    edit(&mut so);
    let out = d.join(name);
    std::fs::write(&out, &so).unwrap();
    out
}

/// The program of [`reloc_libc_early_init_before_preinit`]: its `.preinit_array` function, the first
/// program code to run, records 1 when the C library has no environment yet (`getenv` of a variable
/// the test sets), 2 when the NULL-folding copy and fill with a zero length do not return; `main`
/// exits with what it recorded (0: initialised).
const EARLY_PROG: &str = "#include <stdlib.h>
#include <string.h>
static int seen = 3;
static void pre(int argc, char **argv, char **envp) {
  (void)argc; (void)argv; (void)envp;
  if (getenv(\"NIJI_EARLY_PROBE\") == 0) { seen = 1; return; }
  seen = 2;
  memcpy(0, 0, 0);
  memset(0, 0, 0);
  seen = 0;
}
__attribute__((section(\".preinit_array\"), used)) static void (*pre_entry)(int, char **, char **) = pre;
int main(void) { return seen; }
";

/// Link [`EARLY_PROG`] as a PIE against `libc` (by path) with `ld` as its interpreter.
fn early_prog(ld: &Path, d: &Path, libc: &Path, out: &str) -> std::path::PathBuf {
    let crt1 = target().join("niji").join("niji-crt1.o");
    let c = d.join("early.c");
    std::fs::write(&c, EARLY_PROG).unwrap();
    let o = d.join(out);
    let r = Command::new("cc").args(["-O1", "-fno-builtin", "-nostdlib", "-fPIE", "-pie"]).arg(format!("-Wl,--dynamic-linker={}", ld.display())).arg("-o").arg(&o).arg(&crt1).arg(&c).arg(libc).arg("-lgcc").output().unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// s27_1_c_8, D-27.22 (design §14): `ld.so` calls libc's `__niji_libc_early_init` before any
/// constructor, so the program's `.preinit_array` function finds the environment published and
/// `memcpy(NULL, NULL, 0)`/`memset(NULL, 0, 0)` return; kernel-started and as `ld.so PROGRAM`.
#[test]
fn reloc_libc_early_init_before_preinit() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let lib = target().join("niji");
    if !lib.join("niji-crt1.o").exists() || !lib.join("libc.so.6").exists() {
        eprintln!("SKIP: niji-crt1.o or libc.so.6 not built (run cargo xtask so)");
        return;
    }
    let d = dir("libcearly");
    let libc = libc_by_path(&lib, &d, "libc-early.so", |_| {});
    let p = early_prog(&ld, &d, &libc, "early");
    for (how, mut cmd) in [("kernel-started", Command::new(&p)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&p); c })] {
        let (code, sig, err) = run(cmd.env("NIJI_EARLY_PROBE", "1"));
        assert_eq!((code, sig), (Some(0), None), "{how}: early init before .preinit_array: check number {code:?} failed; stderr: {err}");
    }
}

/// A program that reads the objects `ld.so` exports (D-27.26) through copy relocations (a PIE's
/// extern data): exit status = the first failed check.
const LOADER_OBJECTS_PROG: &str = "#include <stddef.h>
extern void *__libc_stack_end;
extern ptrdiff_t __rseq_offset;
extern unsigned int __rseq_size, __rseq_flags;
static long sys4(long n, long a, long b, long c, long d) {
    long r;
    register long r10 __asm__(\"r10\") = d;
    __asm__ volatile(\"syscall\" : \"=a\"(r) : \"0\"(n), \"D\"(a), \"S\"(b), \"d\"(c), \"r\"(r10) : \"rcx\", \"r11\", \"memory\");
    return r;
}
int main(int argc, char **argv) {
    int local = 0;
    (void)argv;
    if (__libc_stack_end == 0 || (char *)&local >= (char *)__libc_stack_end) return 1;
    if (__rseq_flags != 0) return 2;
    if (argc > 1) return __rseq_size == 0 ? 0 : 3;
    if (__rseq_size != 32 || __rseq_offset == 0) return 4;
    char *tp;
    __asm__(\"mov %%fs:0, %0\" : \"=r\"(tp));
    /* The area at tp + __rseq_offset is the one registered: registering it again is EBUSY. */
    if (sys4(334, (long)(tp + __rseq_offset), 32, 0, 0x53053053) != -16) return 5;
    return 0;
}
";

/// s1_1_c_0, §22.9, D-27.26: `ld.so` exports `__libc_stack_end` and the rseq objects and
/// publishes them before relocation (the program's copies hold the values): the stack end above
/// `main`'s frame, `__rseq_size` 32 and `__rseq_offset` the offset of the initial thread's
/// registered area from the thread pointer, `__rseq_flags` 0; with `glibc.pthread.rseq=0`, size 0.
/// Kernel-started and as `ld.so PROGRAM`.
#[test]
fn reloc_loader_objects_published() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let lib = target().join("niji");
    if !lib.join("niji-crt1.o").exists() || !lib.join("libc.so.6").exists() {
        eprintln!("SKIP: niji-crt1.o or libc.so.6 not built (run cargo xtask so)");
        return;
    }
    let d = dir("ldobjects");
    let libc = libc_by_path(&lib, &d, "libc-objects.so", |_| {});
    let c = d.join("objects.c");
    std::fs::write(&c, LOADER_OBJECTS_PROG).unwrap();
    let p = d.join("objects");
    let crt1 = lib.join("niji-crt1.o");
    let r = Command::new("cc").args(["-O1", "-fno-builtin", "-nostdlib", "-fPIE", "-pie"]).arg(format!("-Wl,--dynamic-linker={}", ld.display())).arg("-o").arg(&p).arg(&crt1).arg(&c).arg(&libc).arg(&ld).arg("-lgcc").output().unwrap();
    assert!(r.status.success(), "objects: {}", String::from_utf8_lossy(&r.stderr));
    for off in [false, true] {
        for (how, mut cmd) in [("kernel-started", Command::new(&p)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&p); c })] {
            if off {
                cmd.arg("off").env("GLIBC_TUNABLES", "glibc.pthread.rseq=0");
            }
            let (code, sig, err) = run(&mut cmd);
            assert_eq!((code, sig), (Some(0), None), "{how}, rseq tunable off {off}: loader objects: check number {code:?} failed; stderr: {err}");
        }
    }
}

/// s27_1_c_8, D-27.22: a `libc.so.6` whose `NIJI_PRIVATE` build tag differs from the
/// loader's (another build) is refused at load with the diagnostic, before any of its code runs.
#[test]
fn reloc_libc_build_tag_mismatch_refused() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let lib = target().join("niji");
    if !lib.join("niji-crt1.o").exists() || !lib.join("libc.so.6").exists() {
        eprintln!("SKIP: niji-crt1.o or libc.so.6 not built (run cargo xtask so)");
        return;
    }
    let d = dir("libctag");
    let prefix = niji_ld::start::private::TAG_PREFIX;
    let libc = libc_by_path(&lib, &d, "libc-other.so", |so| {
        let at = so.windows(prefix.len()).position(|w| w == prefix).expect("libc.so.6 carries a build tag") + prefix.len();
        so[at] ^= 0x20;
    });
    let p = early_prog(&ld, &d, &libc, "other");
    for (how, mut cmd) in [("kernel-started", Command::new(&p)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&p); c })] {
        let (code, sig, err) = run(cmd.env("NIJI_EARLY_PROBE", "1"));
        assert_eq!((code, sig), (Some(127), None), "{how}: a libc from another build ran; stderr: {err}");
        assert!(err.contains("libc-other.so: NIJI_PRIVATE build tag differs"), "{how}: the build-tag diagnostic is missing: {err}");
    }
}

/// The program of [`reloc_libc_bias_without_pt_phdr`]: exits 0 when libc's view of the executable's
/// load bias is the real one (`AT_ENTRY` minus the header's `e_entry`, found without libc's help):
/// 1 when `dl_iterate_phdr`'s first object has another `dlpi_addr`; a `%n` in a read-only format
/// passed to `__printf_chk` aborts (the fortify check places the format by that bias, D-12.4) when
/// the bias is wrong.
const LIBC_BIAS_PROG: &str = "#define _GNU_SOURCE
#include <elf.h>
#include <link.h>
#include <stdint.h>
#include <sys/auxv.h>
extern const ElfW(Ehdr) __ehdr_start;
extern int __printf_chk(int, const char *, ...);
static const char ro[] = \"%n\";
static int first(struct dl_phdr_info *i, size_t n, void *d) { (void)n; *(uintptr_t *)d = i->dlpi_addr; return 1; }
int main(void) {
  uintptr_t want = getauxval(AT_ENTRY) - __ehdr_start.e_entry, got = 1;
  int w = -1;
  dl_iterate_phdr(first, &got);
  if (got != want) return 1;
  __printf_chk(1, ro, &w);
  return w == 0 ? 0 : 2;
}
";

/// s27_1_c_8, D-27.18, D-27.12: libc's own lookups of the executable
/// (`dl_iterate_phdr`, the `%n` check) see its real load bias when it has no `PT_PHDR`: a PIE and
/// an ET_EXEC linked against `libc.so.6`, started by the kernel through `PT_INTERP` and as
/// `ld.so PROGRAM`, and a static ET_EXEC (which the linker gives no `PT_PHDR`). `libc.so.6` is
/// named by path (a copy whose `DT_SONAME` is retagged `DT_CHECKSUM`).
#[test]
fn reloc_libc_bias_without_pt_phdr() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let lib = target().join("niji");
    let (crt1, libc_a) = (lib.join("niji-crt1.o"), lib.join("libc.a"));
    if !crt1.exists() || !libc_a.exists() {
        eprintln!("SKIP: {} or libc.a not built (run cargo xtask so)", crt1.display());
        return;
    }
    let d = dir("libcbias");
    let libc_so = libc_by_path(&lib, &d, "libc-by-path.so", |_| {});
    let c = d.join("bias.c");
    std::fs::write(&c, LIBC_BIAS_PROG).unwrap();
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let link = |out: &str, flags: &[&str], libc: &Path| {
        let o = d.join(out);
        let r = Command::new("cc").args(["-O1", "-fno-builtin", "-nostdlib", "-D_FORTIFY_SOURCE=0"]).args(flags).arg("-o").arg(&o).arg(&crt1).arg(&c).arg(libc).arg("-lgcc").output().unwrap();
        assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
        o
    };
    let pie = link("pie", &["-fPIE", "-pie", &interp], &libc_so);
    let exe = link("exe", &["-fno-pie", "-no-pie", &interp], &libc_so);
    for (i, p) in [pie, exe].iter().enumerate() {
        without_pt_phdr(&ld, &d, p, &format!("libc{i}-nophdr"));
    }
    let stat = link("static", &["-static", "-fno-pie", "-no-pie"], &libc_a);
    let file = std::fs::read(&stat).unwrap();
    assert!(Elf::parse::<Native>(&file).unwrap().find(niji_ld::elf::pt::PHDR).is_none(), "the static ET_EXEC has no PT_PHDR");
    let (code, sig, err) = run(&mut Command::new(&stat));
    assert_eq!((code, sig), (Some(0), None), "static ET_EXEC without PT_PHDR: check number {code:?} failed; stderr: {err}");
}

/// The C hello world of [`reloc_libc_start_hello_world`]. Its `.preinit_array` function (run by
/// `ld.so`, after libc's early init) records `p`, sets a variable, unsets `NIJI_START_GONE` (set
/// by the test) and renames the program; its constructor records `c` and sets another variable;
/// with `OLD_CRT1` its own `_start` passes `old_init` (records `i`, then runs the constructors, as
/// the pre-2.34 `__libc_csu_init` did) and `old_fini`. `main` prints through stdio (flushed at
/// exit); the destructor and `old_fini` write directly, so they come first in the output.
const HELLO_PROG: &str = "#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static char order[8];
static int args_ok = 1;
static void add(char c) { size_t n = strlen(order); if (n + 1 < sizeof order) order[n] = c; }
static void check(int argc, char **argv, char **envp) {
  if (argc != 2 || strcmp(argv[1], \"arg\") != 0 || argv[2] != 0 || envp != argv + 3) args_ok = 0;
}
static void pre(int argc, char **argv, char **envp) {
  check(argc, argv, envp); add('p');
  setenv(\"NIJI_START_PRE\", \"kept\", 1); unsetenv(\"NIJI_START_GONE\"); program_invocation_name = \"renamed\";
}
__attribute__((section(\".preinit_array\"), used)) static void (*pre_entry)(int, char **, char **) = pre;
static void ctor(int argc, char **argv, char **envp) { check(argc, argv, envp); add('c'); setenv(\"NIJI_START_CTOR\", \"kept\", 1); }
__attribute__((section(\".init_array\"), used)) static void (*ctor_entry)(int, char **, char **) = ctor;
__attribute__((destructor)) static void dtor(void) { static const char m[] = \"destructor\\n\"; write(1, m, sizeof m - 1); }
#ifdef OLD_CRT1
extern void (*__init_array_start[])(int, char **, char **) __attribute__((visibility(\"hidden\")));
extern void (*__init_array_end[])(int, char **, char **) __attribute__((visibility(\"hidden\")));
void old_init(int argc, char **argv, char **envp) {
  check(argc, argv, envp);
  add('i');
  for (void (**f)(int, char **, char **) = __init_array_start; f < __init_array_end; f++) (*f)(argc, argv, envp);
}
void old_fini(void) { static const char m[] = \"old fini\\n\"; write(1, m, sizeof m - 1); }
int main(int, char **);
__asm__(\".globl _start\\n_start:\\n xor %ebp, %ebp\\n mov %rdx, %r9\\n pop %rsi\\n mov %rsp, %rdx\\n and $-16, %rsp\\n push %rax\\n push %rsp\\n\"
        \" lea old_init(%rip), %rcx\\n lea old_fini(%rip), %r8\\n lea main(%rip), %rdi\\n call *__libc_start_main@GOTPCREL(%rip)\\n hlt\\n\");
#endif
int main(int argc, char **argv) {
  const char *e = getenv(\"NIJI_START_PRE\"), *g = getenv(\"NIJI_START_GONE\"), *c = getenv(\"NIJI_START_CTOR\");
  printf(\"hello, world: order %s, args %s, preinit setenv %s, preinit unsetenv %s, preinit name %s, ctor setenv %s, argc %d\\n\",
         order, args_ok ? \"ok\" : \"wrong\", e ? e : \"lost\", g ? \"undone\" : \"held\",
         program_invocation_name == argv[0] ? \"reset\" : \"kept\", c ? c : \"lost\", argc);
  return 0;
}
";

/// What [`HELLO_PROG`] must print with a 2.34+ start object (stated, not taken from the host: the
/// reference C library, glibc 2.39, prints exactly this for the program linked the usual way, by
/// black-box probe, kernel-started and as `ld.so PROGRAM`). A dynamic program's
/// `.preinit_array` changes to the environment and the program name are undone before the
/// constructors run; a constructor's `setenv` reaches `main`.
const HELLO_OUT: &str = "destructor\nhello, world: order pc, args ok, preinit setenv lost, preinit unsetenv undone, preinit name reset, ctor setenv kept, argc 2\n";

/// What [`HELLO_PROG`] must print with `OLD_CRT1` (same probe): `init` runs before `main` and the
/// constructors it runs, and the `fini` the start object passes is never called (`rtld_fini` runs
/// the program's termination).
const HELLO_OLD_OUT: &str = "destructor\nhello, world: order pic, args ok, preinit setenv lost, preinit unsetenv undone, preinit name reset, ctor setenv kept, argc 2\n";

/// s1_1_c_1, s1_1_c_2, s1_1_c_4, s1_1_c_5, s1_1_c_6, design §14, D-27.24: a C hello world linked
/// against `libc.so.6` (by path) runs under libniji's `ld.so`, started by the kernel and as
/// `ld.so PROGRAM`, with each start object: `niji-crt1.o` and the host's 2.34+ start files (`init`
/// and `fini` NULL: libc runs the program's `DT_INIT`/`DT_INIT_ARRAY` after `ld.so` ran the
/// `.preinit_array`, and `rtld_fini` runs the destructor at exit), and an old-style `_start`
/// passing `init`/`fini` (libc calls `init(argc, argv, envp)`; `fini` is not called). Start steps
/// 1-4 run once, in libc's early init; `__libc_start_main` publishes the initial environment and
/// program names again before the program's initialisation, so the `.preinit_array` function's
/// changes are undone and the constructor's `setenv` stays. `program_invocation_name` reaches the
/// PIE by a `COPY` relocation: libc's own references bind to the program's copy by the version the
/// program needs (a definition whose `versym` index names a requirement). The expected outputs are stated
/// ([`HELLO_OUT`], [`HELLO_OLD_OUT`]); the host's C library run is only a note when it differs.
#[test]
fn reloc_libc_start_hello_world() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let lib = target().join("niji");
    let crt1 = lib.join("niji-crt1.o");
    if !crt1.exists() || !lib.join("libc.so.6").exists() {
        eprintln!("SKIP: niji-crt1.o or libc.so.6 not built (run cargo xtask so)");
        return;
    }
    let d = dir("libcstart");
    let libc = libc_by_path(&lib, &d, "libc-start.so", |_| {});
    let c = d.join("hello.c");
    std::fs::write(&c, HELLO_PROG).unwrap();
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let cc = |out: &str, flags: &[&str], objs: &[&Path]| {
        let o = d.join(out);
        let r = Command::new("cc").args(["-O1", "-fno-builtin", "-fPIE", "-pie", "-D_FORTIFY_SOURCE=0"]).args(flags).arg("-o").arg(&o).arg(&c).args(objs).output().unwrap();
        assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
        o
    };
    // The host's C library, linked the usual way: a note only (the expected text is stated above,
    // so the test does not depend on the host's library).
    let host = Command::new(cc("oracle", &[], &[])).arg("arg").env("NIJI_START_GONE", "1").env_remove("NIJI_START_PRE").env_remove("NIJI_START_CTOR").output().unwrap();
    if String::from_utf8_lossy(&host.stdout) != HELLO_OUT {
        eprintln!("NOTE: the host's C library prints {:?}, not the stated reference output", String::from_utf8_lossy(&host.stdout));
    }
    let variants = [
        ("niji-crt1.o", cc("new", &["-nostdlib", &interp], &[&crt1, &libc, Path::new("-lgcc")]), HELLO_OUT),
        ("host start files", cc("host", &["-nodefaultlibs", &interp], &[&libc, Path::new("-lgcc")]), HELLO_OUT),
        ("old-style _start", cc("old", &["-nostdlib", "-DOLD_CRT1", &interp], &[&libc, Path::new("-lgcc")]), HELLO_OLD_OUT),
    ];
    for (start, p, want) in &variants {
        for (how, mut cmd) in [("kernel-started", Command::new(p)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(p); c })] {
            let o = cmd.arg("arg").env("NIJI_START_GONE", "1").env_remove("NIJI_START_PRE").env_remove("NIJI_START_CTOR").output().unwrap();
            let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            assert!(o.status.success() && err.is_empty(), "hello world, {start}, {how}: {:?}; stderr: {err}", o.status);
            assert_eq!(out, *want, "hello world, {start}, {how}: wrong output (start steps, constructors or destructors)");
        }
    }
}

/// s27_1_c_1, D-27.15, D-27.18: a program with dependencies and 300 `PT_LOAD`s (no count bound) runs
/// as `ld.so PROGRAM`. `link` reads it through the image reader, whose span list
/// holds one span per `PT_LOAD` (the `-nostdlib` 300-segment program of the map tests never links).
#[test]
fn reloc_ldso_program_with_many_loads() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("manyloads");
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let [.., p] = corpus(&d, &[&interp]);
    let file = with_loads(&std::fs::read(&p).unwrap(), 300);
    let q = d.join("many");
    exec_stage::write_for_exec(&q, &file, 0o755);
    // As `ld.so PROGRAM` only: the kernel refuses (ENOEXEC) a program header table larger than a page,
    // so a kernel-started program has at most 73 headers; `link` and the reader are the same code.
    let (code, sig, err) = run(Command::new(&ld).arg(&q));
    assert_eq!((code, sig), (Some(0), None), "ld.so PROGRAM with 300 PT_LOADs: check number {code:?} failed; stderr: {err}");
}

/// `f` with its program header table moved to a new page at the end of the file, mapped by a new
/// read-only `PT_LOAD` after the last segment, at the first `PT_LOAD`'s address-minus-offset (so the
/// kernel's `AT_PHDR` agrees with the moved `PT_PHDR`); the other added `PT_LOAD`s map that page again,
/// one page each, at ascending addresses, until there are `total`.
fn with_loads(f: &[u8], total: usize) -> Vec<u8> {
    const PAGE: u64 = 4096;
    let rd = |o: usize| u64::from_le_bytes(f[o..o + 8].try_into().unwrap());
    let (phoff, phnum) = (rd(32) as usize, usize::from(u16::from_le_bytes([f[56], f[57]])));
    let hs: Vec<&[u8]> = (0..phnum).map(|i| &f[phoff + i * 56..phoff + i * 56 + 56]).collect();
    let ty = |h: &[u8]| u32::from_le_bytes(h[..4].try_into().unwrap());
    let word = |h: &[u8], i: usize| u64::from_le_bytes(h[8 * i..8 * i + 8].try_into().unwrap());
    let loads: Vec<&[u8]> = hs.iter().copied().filter(|h| ty(h) == 1).collect();
    let delta = word(loads[0], 2) - word(loads[0], 1);
    let end = loads.iter().map(|h| word(h, 2) + word(h, 5)).max().unwrap();
    let base = end.max(f.len() as u64 + delta).div_ceil(PAGE) * PAGE + PAGE;
    let off = base - delta;
    let added = total - loads.len();
    let n = phnum + added;
    let (size, tlen) = (56 * n as u64, (56 * n as u64).div_ceil(PAGE) * PAGE);
    let ph = |t: u32, o: u64, v: u64, len: u64, align: u64| {
        let mut h = [t.to_le_bytes(), 4u32.to_le_bytes()].concat();
        for w in [o, v, v, len, len, align] {
            h.extend(w.to_le_bytes());
        }
        h
    };
    let mut table: Vec<Vec<u8>> = hs.iter().filter(|h| ty(h) == 6).map(|_| ph(6, off, base, size, 8)).collect();
    table.extend(hs.iter().filter(|h| ty(h) == 3).map(|h| h.to_vec()));
    table.extend(loads.iter().map(|h| h.to_vec()));
    table.push(ph(1, off, base, tlen, PAGE));
    table.extend((1..added).map(|i| ph(1, off, base + tlen + PAGE * (i as u64 - 1), PAGE, PAGE)));
    table.extend(hs.iter().filter(|h| ![1, 3, 6].contains(&ty(h))).map(|h| h.to_vec()));
    assert_eq!(table.len(), n);
    let mut v = f.to_vec();
    v.resize((off + tlen) as usize, 0);
    v[off as usize..(off + size) as usize].copy_from_slice(&table.concat());
    v[32..40].copy_from_slice(&off.to_le_bytes());
    v[56..58].copy_from_slice(&(n as u16).to_le_bytes());
    v
}

/// A program's data in three or more writable `PT_LOAD`s (as conformance
/// s01_static_pie_multi_writable.c): three small 16 KiB-aligned pointer sections back to back, each
/// beginning about 16 KiB past the one before, so GNU ld starts a new writable segment for at least
/// two of them. `{decl}` declares what `{init}` (each section's three pointers) and `{check}` (the
/// test of one section `s`, true when right) use. Exits 0 when every section is right, else the
/// section's number (1 `.niji_seg2`, 2 `.data1`, 3 `.niji_seg3`).
fn multi_writable_src(decl: &str, init: &str, check: &str) -> String {
    format!(
        "{decl}
static int m_a = 1, m_b = 2;
void *m_seg2[] __attribute__((section(\".niji_seg2\"), aligned(16384))) = {{ {init} }};
void *m_data1[] __attribute__((section(\".data1\"), aligned(16384))) = {{ {init} }};
void *m_seg3[] __attribute__((section(\".niji_seg3\"), aligned(16384))) = {{ {init} }};
static int ok(void **s) {{ return *(int *)s[0] == 1 && *(int *)s[1] == 2 && ({check}); }}
void _start(void) {{
  int c = !ok(m_seg2) ? 1 : !ok(m_data1) ? 2 : !ok(m_seg3) ? 3 : 0;
  __asm__ volatile(\"syscall\" :: \"a\"(231), \"D\"(c)); __builtin_unreachable();
}}\n"
    )
}

/// The number of writable `PT_LOAD`s in the linked file `p`.
fn writable_loads(p: &Path) -> usize {
    let f = std::fs::read(p).unwrap();
    let elf = Elf::parse::<Native>(&f).unwrap();
    elf.program_headers().filter(|h| h.p_type == 1 && h.flags & 2 != 0).count()
}

/// Runs `p` as `ld.so PROGRAM`, then `q` (the same program naming `ld` in `PT_INTERP`) started by
/// the kernel; both must exit 0 (`what` names the case in the messages). Each file must have at
/// least three writable `PT_LOAD`s, so a linker that stops splitting fails here, not vacuously.
fn run_multi_writable(ld: &Path, p: &Path, q: &Path, what: &str) {
    for f in [p, q] {
        assert!(writable_loads(f) >= 3, "{what}: {} must have three or more writable PT_LOADs", f.display());
    }
    let (code, sig, err) = run(Command::new(ld).arg(p));
    assert_eq!((code, sig), (Some(0), None), "{what}, ld.so PROGRAM: section {code:?} has a wrong pointer; stderr: {err}");
    let (code, sig, err) = run(&mut Command::new(q));
    assert_eq!((code, sig), (Some(0), None), "{what}, PT_INTERP: section {code:?} has a wrong pointer; stderr: {err}");
}

/// s27_1_c_1, D-27.25 (amends D-27.10): a `-nostdlib` PIE without dependencies whose RELATIVE
/// targets lie in three writable `PT_LOAD`s is relocated by ld.so's self-relocator (`boot::image`,
/// `relocate_self`) in every segment, as `ld.so PROGRAM` and through `PT_INTERP`. Catches a relocator
/// that writes only through one writable segment or refuses a target in a later one.
#[test]
fn reloc_ldso_program_multi_writable_no_deps() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("multiw-self");
    let src = multi_writable_src("", "&m_a, &m_b, 0", "s[2] == 0");
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let p = build(&d, "pself", &src, &["-fPIE", "-pie"]);
    let q = build(&d, "pself-interp", &src, &["-fPIE", "-pie", &interp]);
    run_multi_writable(&ld, &p, &q, "no dependencies");
}

/// no spec clause (D-27.25, D-27.10 refusals): the program of
/// `reloc_ldso_program_multi_writable_no_deps` with `PF_W` taken off its last writable `PT_LOAD`
/// (header patch: the segment is mapped read-only, its pointers are then in no writable segment)
/// is refused by ld.so with status 127 and a message, before any store: neither a fault on the
/// read-only page nor a run.
#[test]
fn reloc_ldso_program_target_outside_writable_refused() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("multiw-ro");
    let p = build(&d, "pself", &multi_writable_src("", "&m_a, &m_b, 0", "s[2] == 0"), &["-fPIE", "-pie"]);
    let mut f = std::fs::read(&p).unwrap();
    let (phoff, phnum) = (u64::from_le_bytes(f[32..40].try_into().unwrap()) as usize, usize::from(u16::from_le_bytes([f[56], f[57]])));
    let at = |i: usize| phoff + i * 56;
    let rd = |f: &[u8], o: usize| u32::from_le_bytes(f[o..o + 4].try_into().unwrap());
    let vaddr = |f: &[u8], i: usize| u64::from_le_bytes(f[at(i) + 16..at(i) + 24].try_into().unwrap());
    let last = (0..phnum).filter(|&i| rd(&f, at(i)) == 1 && rd(&f, at(i) + 4) & 2 != 0).max_by_key(|&i| vaddr(&f, i)).unwrap();
    let flags = rd(&f, at(last) + 4) & !2;
    f[at(last) + 4..at(last) + 8].copy_from_slice(&flags.to_le_bytes());
    let q = d.join("pro");
    exec_stage::write_for_exec(&q, &f, 0o755);
    let (code, sig, err) = run(Command::new(&ld).arg(&q));
    assert_eq!((code, sig), (Some(127), None), "a RELATIVE target in a read-only segment must be refused; stderr: {err}");
    assert!(err.contains("cannot relocate the program"), "the refusal names the cause: {err}");
}

/// s27_1_c_1, D-27.25: a PIE with a dependency (libb.so) whose targets in three writable `PT_LOAD`s
/// are RELATIVE and symbol relocations (`b_fn`, `b_data`) is relocated by ld.so's object path
/// (`link`) in every segment, as `ld.so PROGRAM` and through `PT_INTERP`.
#[test]
fn reloc_ldso_program_multi_writable_with_deps() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("multiw-link");
    let b = build(&d, "libb.so", LIBB, &["-fPIC", "-shared"]);
    let src = multi_writable_src(
        "extern int b_data; extern int b_fn(void);",
        "&m_a, &m_b, (void *)b_fn, &b_data",
        "((int (*)(void))s[2])() == 5 && s[3] == (void *)&b_data && b_data == 7",
    );
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let p = build(&d, "plink", &src, &["-fPIE", "-pie", b.to_str().unwrap()]);
    let q = build(&d, "plink-interp", &src, &["-fPIE", "-pie", b.to_str().unwrap(), &interp]);
    run_multi_writable(&ld, &p, &q, "with libb.so");
}

/// s27_1_c_1 (D-27.18): a text-relocated program with a dependency runs, started by the
/// kernel and as `ld.so PROGRAM`, and its text is `r-x` again before any of its code runs.
#[test]
fn reloc_ldso_textrel_program_text_rx_before_it_runs() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("textprog");
    let b = build(&d, "libb.so", LIBB, &["-fPIC", "-shared"]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let t = build(&d, "ptext", TEXT_PROG, &["-fPIE", "-pie", "-Wl,-z,notext", &interp, b.to_str().unwrap()]);
    let elf_bytes = std::fs::read(&t).unwrap();
    let elf = Elf::parse::<Native>(&elf_bytes).unwrap();
    assert!(elf.dynamic().unwrap().unwrap().get(niji_ld::elf::dt::TEXTREL).is_some() || elf.dynamic().unwrap().unwrap().get(niji_ld::elf::dt::FLAGS).is_some_and(|f| f & 4 != 0), "the program is text-relocated");
    for (how, mut cmd) in [("kernel-started", Command::new(&t)), ("ld.so PROGRAM", Command::new(&ld))] {
        if how != "kernel-started" {
            cmd.arg(&t);
        }
        let (code, sig, err) = run(&mut cmd);
        assert_eq!((code, sig), (Some(0), None), "text-relocated program ({how}): 10 = text not r-x when it runs, 11 = wrong word; stderr: {err}");
    }
}

/// s27_1_g_0, threat model rule 6: startup relocation completes pass 1 across every object
/// (including the main executable's RELATIVE and COPY relocations) before pass 2 invokes any
/// dependency's IFUNC resolver. A dependency's IFUNC resolver reads a RELATIVE-relocated pointer
/// exported by the main executable and a COPY-relocated global; both must hold their final values.
#[test]
fn reloc_ldso_startup_dep_ifunc_reads_main_relocated_got() {
    let (true, Some(ld)) = (cc_ok(), product()) else { return };
    let d = dir("startup-ifunc");
    let libb = build(&d, "libb.so", "int b_shared = 77;\n", &["-fPIC", "-shared"]);
    let libdep_src = r#"
extern int main_target;
extern int *volatile main_ptr;
extern int b_shared;
static int impl_ok(void) { return 42; }
static int impl_bad_ptr(void) { return 1; }
static int impl_bad_val(void) { return 2; }
static int impl_bad_copy(void) { return 3; }
static int (*pick(void))(void) {
    int *p = main_ptr;
    if (p != &main_target) return impl_bad_ptr;
    if (*p != 42) return impl_bad_val;
    if (b_shared != 77) return impl_bad_copy;
    return impl_ok;
}
static int dep_local_ifunc(void) __attribute__((ifunc("pick")));
int (*dep_ifunc_ptr)(void) = dep_local_ifunc;
int dep_ifunc(void) __attribute__((ifunc("pick")));
"#;
    let libdep = build(
        &d,
        "libdep.so",
        libdep_src,
        &["-fPIC", "-shared", "-Wl,--no-as-needed", "-Wl,--allow-shlib-undefined", libb.to_str().unwrap()],
    );
    let prog_src = r#"
extern int dep_ifunc(void);
extern int (*dep_ifunc_ptr)(void);
extern int b_shared;
int main_target = 42;
int *main_ptr = &main_target;
void _start(void) {
    int r1 = dep_ifunc_ptr();
    int r2 = dep_ifunc();
    int code = (r1 != 42) ? r1 : (r2 != 42) ? (10 + r2) : (b_shared != 77) ? 20 : 0;
    __asm__ volatile("syscall" :: "a"(231), "D"(code));
    __builtin_unreachable();
}
"#;
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let prog = build(
        &d,
        "p_ifunc",
        prog_src,
        &[
            "-fPIE",
            "-pie",
            "-Wl,--export-dynamic",
            "-Wl,--no-as-needed",
            &interp,
            libdep.to_str().unwrap(),
            libb.to_str().unwrap(),
        ],
    );
    for (how, mut cmd) in [("kernel-started", Command::new(&prog)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&prog); c })] {
        let (code, sig, err) = run(&mut cmd);
        assert_eq!(
            (code, sig),
            (Some(0), None),
            "startup dep IFUNC reading main relocated GOT/COPY ({how}): 1=unrelocated main_ptr, 2=bad *main_ptr, 3=unrelocated COPY; stderr: {err}"
        );
    }
}

/// s27_2_c_0: `reloc::set_text_writable` and `reloc::apply_patch` reopen `DF_TEXTREL` segments
/// without W+X, apply 8-byte and 4-byte (`R_X86_64_PC32`, `R_X86_64_32`, `R_X86_64_32S`)
/// redirected bindings, and reject 32-bit relocation overflow with `RelocError::Overflow`.
#[test]
fn reloc_apply_patch_textrel_and_32bit_overflow() {
    if !cc_ok() {
        return;
    }
    let s = dir("apply-patch");
    let d = s.to_path_buf();
    let t = build(&d, "libt_patch.so", LIBT, &["-fPIC", "-shared", "-Wl,-z,notext"]);
    let bytes = std::fs::read(&t).unwrap();
    let elf = Elf::parse::<Native>(&bytes).unwrap();
    let dynm = elf.dynamic().unwrap().unwrap();
    let bias: u64 = 0x5555_0000_0000;
    let obj = Obj::new(dynm, bias, b"libt_patch.so", None);
    assert!(reloc::has_textrel(&obj), "libt_patch.so must carry DT_TEXTREL/DF_TEXTREL");

    struct PatchImg {
        prots: Vec<(u64, u64, i32)>,
        stores: Vec<(u64, Vec<u8>)>,
    }
    impl Image for PatchImg {
        fn store(&mut self, at: u64, bytes: &[u8]) {
            self.stores.push((at, bytes.to_vec()));
        }
        fn load(&mut self, _at: u64, out: &mut [u8]) {
            out.fill(0);
        }
        fn copy(&mut self, _to: u64, _from: u64, _len: u64) {}
        fn call(&mut self, _resolver: u64) -> u64 {
            0
        }
        fn protect(&mut self, at: u64, len: u64, prot: i32) -> Result<(), ()> {
            assert_ne!(prot & (PROT_WRITE | PROT_EXEC), PROT_WRITE | PROT_EXEC, "never W+X during textrel patch");
            self.prots.push((at, len, prot));
            Ok(())
        }
    }

    let mut img = PatchImg { prots: Vec::new(), stores: Vec::new() };
    reloc::set_text_writable(&obj, &mut img, 4096, true).unwrap();
    assert!(!img.prots.is_empty(), "open must mprotect read-only segments");
    assert!(img.prots.iter().all(|&(_, _, p)| p & PROT_WRITE != 0 && p & PROT_EXEC == 0));

    let rela = obj
        .dynm
        .rela::<Native>()
        .unwrap()
        .unwrap()
        .find(|r| r.kind == RelocKind::Abs64)
        .expect("libt_patch.so has an Abs64 text relocation");

    // 8-byte Abs64 patch writes full 64-bit value.
    reloc::apply_patch::<Native, _>(&obj, &rela, 0x7fff_1234_5678, &mut img).unwrap();
    assert_eq!(img.stores.last().unwrap().1, 0x7fff_1234_5678u64.wrapping_add(rela.addend as u64).to_le_bytes());

    // 4-byte R_X86_64_PC32: in-range redirect succeeds; >2 GiB redirect returns RelocError::Overflow.
    let pc32 = niji_ld::elf::Rela {
        offset: rela.offset,
        sym: rela.sym,
        r_type: 2,
        kind: RelocKind::TextRel { width: 4, pc_relative: true, signed: true },
        addend: 0,
    };
    let p_addr = bias.wrapping_add(pc32.offset);
    reloc::apply_patch::<Native, _>(&obj, &pc32, p_addr.wrapping_add(0x40), &mut img).unwrap();
    assert_eq!(img.stores.last().unwrap().1, 0x40i32.to_le_bytes());
    assert_eq!(
        reloc::apply_patch::<Native, _>(&obj, &pc32, p_addr.wrapping_add(0x1_0000_0000), &mut img),
        Err(RelocError::Overflow(pc32.offset))
    );

    // 4-byte R_X86_64_32 (unsigned) and R_X86_64_32S (signed) detect overflow instead of truncating.
    let r32 = niji_ld::elf::Rela {
        offset: rela.offset,
        sym: rela.sym,
        r_type: 10,
        kind: RelocKind::TextRel { width: 4, pc_relative: false, signed: false },
        addend: 0,
    };
    reloc::apply_patch::<Native, _>(&obj, &r32, 0x8000_0010, &mut img).unwrap();
    assert_eq!(
        reloc::apply_patch::<Native, _>(&obj, &r32, 0x1_0000_0010, &mut img),
        Err(RelocError::Overflow(r32.offset))
    );
    let r32s = niji_ld::elf::Rela {
        offset: rela.offset,
        sym: rela.sym,
        r_type: 11,
        kind: RelocKind::TextRel { width: 4, pc_relative: false, signed: true },
        addend: 0,
    };
    assert_eq!(
        reloc::apply_patch::<Native, _>(&obj, &r32s, 0x8000_0010, &mut img),
        Err(RelocError::Overflow(r32s.offset))
    );

    let before_close = img.prots.len();
    reloc::set_text_writable(&obj, &mut img, 4096, false).unwrap();
    assert!(img.prots[before_close..].iter().all(|&(_, _, p)| p & PROT_WRITE == 0));
}
