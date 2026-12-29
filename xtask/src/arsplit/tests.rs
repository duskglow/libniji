//! The split on an assembled object (no spec clause: build tooling, D-X.242).

use super::*;
use std::path::PathBuf;
use std::process::Command;

/// An object with what the product's object has: function sections calling a local function in another section,
/// read-only data reached from another section, a local TLS variable reached from a kept function, a COMDAT personality slot, a CIE with a
/// personality and one without, a retained section (a link edge's shape), a function nothing reaches, the two
/// sections of a start-up relro cluster, an `SHF_LINK_ORDER` section naming `fb`'s, and merged strings reached by
/// section symbol + addend from another section (`msg`) and from their own COMDAT group (`gm`). The strings hold a
/// duplicate, so the link editor moves the string `msg` names ("xyz" from offset 8 to 4).
const SOURCE: &str = r#"
    .section .text.fa,"ax",@progbits
    .globl fa
    .type fa,@function
fa:
    .cfi_startproc
    .cfi_personality 0x9b,DW.ref.pers
    call fb
    ret
    .cfi_endproc
    .size fa, .-fa

    .section .text.fb,"ax",@progbits
    .type fb,@function
fb:
    .cfi_startproc
    leaq tdat(%rip), %rax
    movq DW.ref.pers(%rip), %rax
    ret
    .cfi_endproc
    .size fb, .-fb

    .section .rodata.meta.fb,"ao",@progbits,fb
    .quad 5

    .section .rodata.str1.1,"aMS",@progbits,1
    .asciz "abc"
    .asciz "abc"
    .asciz "xyz"

    .section .data.rel.ro.msg,"aw",@progbits
    .p2align 3
    .globl msg
msg:
    .reloc ., R_X86_64_64, .rodata.str1.1+8
    .quad 0

    .section .rodata.gstr,"aMSG",@progbits,1,gm,comdat
    .asciz "pq"
    .asciz "rs"

    .section .data.rel.ro.gm,"awG",@progbits,gm,comdat
    .p2align 3
    .weak gm
gm:
    .reloc ., R_X86_64_64, .rodata.gstr+3
    .quad 0

    .section .text.fc,"ax",@progbits
    .globl fc
    .type fc,@function
fc:
    .cfi_startproc
    ret
    .cfi_endproc
    .size fc, .-fc

    .section .text.fk,"ax",@progbits
    .type fk,@function
fk:
    .cfi_startproc
    movq %fs:tv@tpoff, %rax
    ret
    .cfi_endproc
    .size fk, .-fk

    .section .text.pers,"ax",@progbits
    .globl pers
    .type pers,@function
pers:
    ret

    .section .rodata.tdat,"a",@progbits
tdat:
    .quad 7

    .section .tbss.tv,"awT",@nobits
    .p2align 3
tv:
    .zero 8

    .section .data.rel.ro.edge,"awR",@progbits
edge:
    .quad fk

    .section .data.DW.ref.pers,"awG",@progbits,DW.ref.pers,comdat
    .p2align 3
    .hidden DW.ref.pers
    .weak DW.ref.pers
    .type DW.ref.pers,@object
    .size DW.ref.pers, 8
DW.ref.pers:
    .quad pers

    .section .data.rel.ro.local.niji_startup_head,"aw",@progbits
hd:
    .quad 1

    .section .data.rel.ro.local.niji_startup.a,"aw",@progbits
ca:
    .quad 2

    .section .data1,"aw",@progbits,unique,1
d1a:
    .quad 3

    .section .data1,"aw",@progbits,unique,2
d1b:
    .quad 4

    .section .note.GNU-stack,"",@progbits
"#;

/// The start object: `_start` calls `fa`, then exits 0 if `msg` points at "xyz", else 1.
const START: &str = "    .text\n    .globl _start\n_start:\n    call fa\n    movq msg(%rip), %rsi\n    xorl %edi, %edi\n    cmpl $0x007a7978, (%rsi)\n    setne %dil\n    movl $60, %eax\n    syscall\n    .section .note.GNU-stack,\"\",@progbits\n";

fn work(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-arsplit-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Assembles `src` into `dir/name`; `None` (and why, printed) when the host has no assembler driver.
fn assemble(dir: &Path, name: &str, src: &str) -> Option<PathBuf> {
    let s = dir.join(format!("{name}.s"));
    fs::write(&s, src).unwrap();
    let o = dir.join(name);
    match Command::new("cc").arg("-c").arg(&s).arg("-o").arg(&o).status() {
        Ok(st) if st.success() => Some(o),
        Ok(st) => panic!("cc -c {}: {st}", s.display()),
        Err(e) => {
            println!("SKIP: no cc on this host ({e}): the split is not exercised");
            None
        }
    }
}

fn roots() -> BTreeSet<String> {
    ["fa".to_string()].into_iter().collect()
}

#[test]
fn every_relocation_and_fde_survives_the_split() {
    let dir = work("verify");
    let Some(obj) = assemble(&dir, "c-x.rcgu.o", SOURCE) else { return };
    let data = fs::read(&obj).unwrap();
    let (members, stats) = split_object(&data, &roots()).unwrap();
    // fa, fb (with its link-order section), fc, fk, pers, tdat, tv, the strings, msg, the two groups, the kept edge,
    // the relro and .data1 clusters and the assembler's empty .text, .data and .bss.
    assert_eq!(stats.members, 17, "{stats:?}");
    assert_eq!(stats.fdes, 4, "{stats:?}");
    assert_eq!(stats.kept, 1, "{stats:?}");
    // fb (from fa), tdat and fk (local targets in other sections); tv is reached by its section symbol or itself.
    assert!(stats.proxies >= 3, "{stats:?}");
    for m in &members {
        let q = Obj::parse(&m.body).unwrap();
        assert!(q.sh.iter().any(|s| s.name == ".note.GNU-stack"), "{}", m.name);
    }
    // The cluster is one member, its head first.
    let o = Obj::parse(&data).unwrap();
    let cl = members.iter().find(|m| o.sh[m.sections[0]].name.starts_with(CLUSTERS[0])).unwrap();
    let names: Vec<&str> = cl.sections.iter().map(|&i| o.sh[i].name.as_str()).collect();
    assert_eq!(names, [".data.rel.ro.local.niji_startup_head", ".data.rel.ro.local.niji_startup.a"]);
    let d1 = members.iter().find(|m| o.sh[m.sections[0]].name == ".data1").unwrap();
    assert_eq!(d1.sections.len(), 2, "the .data1 cluster is one member");
    // A reached local is aliased under its own name, which the layout keys read as that name.
    let fb = members.iter().find(|m| o.sh[m.sections[0]].name == ".text.fb").unwrap();
    let q = Obj::parse(&fb.body).unwrap();
    assert!(q.syms.iter().any(|s| s.name == "__niji_split.fb" && s.bind() == STB_GLOBAL && s.in_section()), "{:?}", q.syms);
    assert_eq!(crate::hottext::key("__niji_split.fb"), "fb");
    // The link-order section shares fb's member and names fb's section there.
    let meta = q.sh.iter().find(|s| s.name == ".rodata.meta.fb").unwrap();
    assert_eq!(q.sh[Obj::idx(meta.link)].name, ".text.fb", "sh_link of .rodata.meta.fb");
    // msg reaches the merged string through an alias at the string's own offset, with addend 0.
    let strs = members.iter().find(|m| o.sh[m.sections[0]].name == ".rodata.str1.1").unwrap();
    let qs = Obj::parse(&strs.body).unwrap();
    assert!(qs.syms.iter().any(|s| s.name.starts_with("__niji_split.") && s.in_section() && s.value == 8), "{:?}", qs.syms);
    // The members follow the object's section order.
    let firsts: Vec<usize> = members.iter().map(|m| m.sections[0]).collect();
    assert!(firsts.windows(2).all(|w| w[0] < w[1]), "{firsts:?}");
}

#[test]
fn a_changed_member_is_refused_by_the_check() {
    let dir = work("tamper");
    let Some(obj) = assemble(&dir, "c-x.rcgu.o", SOURCE) else { return };
    let data = fs::read(&obj).unwrap();
    let o = Obj::parse(&data).unwrap();
    let (mut members, _) = split_object(&data, &roots()).unwrap();
    // Drop one member: its globals, relocations and FDE are gone.
    let fb = members.iter().position(|m| o.sh[m.sections[0]].name == ".text.fb").unwrap();
    members.remove(fb);
    let e = verify(&o, &members).unwrap_err();
    assert!(e.contains("differ") || e.contains("no member defines"), "{e}");
    // A link-order section that lost its link (sh_link 0) is refused.
    let (mut members, _) = split_object(&data, &roots()).unwrap();
    let fb = members.iter_mut().find(|m| o.sh[m.sections[0]].name == ".text.fb").unwrap();
    let q = Obj::parse(&fb.body).unwrap();
    let meta = q.sh.iter().position(|s| s.name == ".rodata.meta.fb").unwrap();
    let shoff = usize::try_from(u64::from_le_bytes(fb.body[0x28..0x30].try_into().unwrap())).unwrap();
    let at = shoff + meta * 64 + 40;
    fb.body[at..at + 4].fill(0);
    let e = verify(&o, &members).unwrap_err();
    assert!(e.contains("links to another section"), "{e}");
}

#[test]
fn a_static_link_takes_only_the_reached_sections() {
    let dir = work("link");
    let Some(_obj) = assemble(&dir, "c-x.rcgu.o", SOURCE) else { return };
    let Some(start) = assemble(&dir, "anchor.o", START) else { return };
    let lib = dir.join("lib.a");
    assert!(Command::new("ar").current_dir(&dir).args(["rcD", "lib.a", "anchor.o", "c-x.rcgu.o"]).status().unwrap().success());
    let stats = split_archive(&lib, &["anchor.o"]).unwrap();
    assert_eq!(stats.members, 17);
    let listing = String::from_utf8(Command::new("ar").arg("t").arg(&lib).output().unwrap().stdout).unwrap();
    assert!(!listing.contains(".rcgu.o"), "{listing}");
    let prog = dir.join("prog");
    let ld = Command::new("ld").args(["-static", "-e", "_start", "-u", "_start", "-o"]).arg(&prog).arg(&start).arg(&lib).output().unwrap();
    assert!(ld.status.success(), "{}", String::from_utf8_lossy(&ld.stderr));
    let nm = String::from_utf8(Command::new("nm").arg(&prog).output().unwrap().stdout).unwrap();
    let names: BTreeSet<&str> = nm.lines().filter_map(|l| l.split_whitespace().nth(2)).collect();
    for want in ["fa", "fb", "fk", "pers", "tdat", "DW.ref.pers"] {
        assert!(names.contains(want), "{want} missing from the link:\n{nm}");
    }
    assert!(!names.contains("fc"), "fc is reached by nothing but was linked:\n{nm}");
    // fk (kept) reaches the TLS variable tv, which has no name in the output.
    let segs = String::from_utf8(Command::new("readelf").arg("-lW").arg(&prog).output().unwrap().stdout).unwrap();
    assert!(segs.contains(" TLS "), "{segs}");
    // The FDEs of the linked functions came along (fa, fb, fk), and fc's did not.
    let frames = String::from_utf8(Command::new("readelf").arg("--debug-dump=frames").arg(&prog).output().unwrap().stdout).unwrap();
    assert_eq!(frames.matches(" FDE ").count(), 3, "{frames}");
    // The link merged the duplicate "abc", moving "xyz": msg must still point at it.
    let run = Command::new(&prog).status().unwrap();
    assert!(run.success(), "msg does not point at \"xyz\" in the linked program: {run}");
}

#[test]
fn grouped_startup_relro_joins_the_cluster_behind_the_head() {
    // no spec clause (layout of the products, D-X.242): a COMDAT SHT_GROUP carrying a start-up relro
    // section stays in the single relro cluster member behind RELRO_HEAD rather than splitting out.
    let src = r#"
    .section .text.fa,"ax",@progbits
    .globl fa
    .type fa,@function
fa:
    ret
    .size fa, .-fa

    .section .data.rel.ro.local.niji_startup,"awG",@progbits,grel,comdat
    .p2align 3
    .weak grel
grel:
    .quad 1

    .section .data.rel.ro.local.niji_startup_head,"aw",@progbits
    .balign 4096
hd:
    .quad 2

    .section .data.rel.ro.local.niji_startup,"aw",@progbits,unique,1
ca:
    .quad 3

    .section .note.GNU-stack,"",@progbits
"#;
    let dir = work("relro-group");
    let Some(obj) = assemble(&dir, "c-g.rcgu.o", src) else { return };
    let data = fs::read(&obj).unwrap();
    let o = Obj::parse(&data).unwrap();
    let (members, _) = split_object(&data, &roots()).unwrap();
    let relro_members: Vec<_> = members
        .iter()
        .filter(|m| m.sections.iter().any(|&i| o.sh[i].name.starts_with(crate::startup_ro::RELRO_SECTION)))
        .collect();
    assert_eq!(relro_members.len(), 1, "all start-up relro sections must stay in one member");
    let alloc: Vec<&str> = relro_members[0]
        .sections
        .iter()
        .copied()
        .filter(|&i| o.sh[i].flags & SHF_ALLOC != 0)
        .map(|i| o.sh[i].name.as_str())
        .collect();
    assert_eq!(
        alloc,
        [
            crate::startup_ro::RELRO_HEAD,
            crate::startup_ro::RELRO_SECTION,
            crate::startup_ro::RELRO_SECTION,
        ]
    );
}
