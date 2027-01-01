use super::*;

/// No spec clause (the product build's layout check): a hot group that holds its plan passes
/// (an alias at its member's address, a member absent by name, functions outside the group); a member out of
/// plan order (members of one list key in either order), a function inside the group that is no member and a
/// traced function outside every member (its version suffix dropped) are each refused, named; a traced name
/// that is no function of the library is skipped.
#[test]
fn so_plan_errors_hold_the_group_to_its_plan() {
    let sym = |rows: &[(u64, &str)]| {
        let mut s = String::from("Symbol table '.dynsym' contains 1 entry:\n     1: 0000000000099000    10 FUNC    GLOBAL DEFAULT   12 a@@GLIBC_2.2.5\n\nSymbol table '.symtab' contains 9 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n");
        for (i, (at, n)) in rows.iter().enumerate() {
            s.push_str(&format!("{:6}: {at:016x}    16 FUNC    GLOBAL DEFAULT   12 {n}\n", i + 1));
        }
        s.push_str("    40: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND undefined_one\n");
        s
    };
    let plan = "# plan\n0\t.text.sorted.h00000.a\t32\ttrue\n0\t.text.sorted.h00001.b\t16\ttrue\n1\t.text.sorted.h00002.gone\t8\ttool\n1\t.text.c\t64\tcold\n";
    let good = sym(&[(0x1000, "a"), (0x1000, "a_alias"), (0x1010, "a_inner"), (0x1020, "b"), (0x1040, "c"), (0x5000, "far"), (0x0800, "low"), (0x1000, "a@GLIBC_2.2.5")]);
    assert_eq!(so_plan_errors(&good, plan, &["a_alias", "b@@GLIBC_2.34", "c", "not_a_function"]), Ok((3, 3)));
    assert!(so_plan_errors(&good, plan, &["a", "far"]).is_err_and(|e| e.contains("far at 0x5000, which a dynamic trace ran, lies outside")), "{:?}", so_plan_errors(&good, plan, &["far"]));
    assert!(so_plan_errors(&good, plan, &["low@@GLIBC_2.2.5"]).is_err_and(|e| e.contains("low at 0x800")));
    let swapped = sym(&[(0x1020, "a"), (0x1000, "b"), (0x1040, "c")]);
    assert!(so_plan_errors(&swapped, plan, &[]).is_err_and(|e| e.contains("b at 0x1000 is before a")), "{:?}", so_plan_errors(&swapped, plan, &[]));
    let foreign = sym(&[(0x1000, "a"), (0x1020, "b"), (0x1060, "c"), (0x1038, "stray")]);
    assert!(so_plan_errors(&foreign, plan, &[]).is_err_and(|e| e.contains("stray at 0x1038 lies inside")), "{:?}", so_plan_errors(&foreign, plan, &[]));
    assert!(so_plan_errors("no tables", plan, &[]).is_err());
    // One list key, two functions (names that differ only in a `.llvm.<hash>` suffix): either order holds the plan.
    let keyed = "0\t.text.sorted.h00000.a\t16\ttrue\n0\t.text.sorted.h00001.d.llvm.1\t16\ttrue\n0\t.text.sorted.h00001.d.llvm.2\t16\ttrue\n0\t.text.sorted.h00002.e\t16\ttrue\n";
    assert_eq!(so_plan_errors(&sym(&[(0x1000, "a"), (0x1010, "d.llvm.2"), (0x1020, "d.llvm.1"), (0x1030, "e")]), keyed, &[]), Ok((4, 0)));
    let late = sym(&[(0x1000, "a"), (0x1010, "e"), (0x1020, "d.llvm.1"), (0x1030, "d.llvm.2")]);
    assert!(so_plan_errors(&late, keyed, &[]).is_err_and(|e| e.contains("e at 0x1010 is before d.llvm.2 at 0x1030")), "{:?}", so_plan_errors(&late, keyed, &[]));
    assert!(so_plan_errors(&sym(&[(0x1000, "other")]), plan, &[]).is_err_and(|e| e.contains("no member")));
}

/// No spec clause (the product build's layout check, before the link): a plan whose functions'
/// grouped sections hold the definitions a whole-archive link takes passes; a strong copy of one in plain `.text`
/// (a toolchain C object beside a Rust weak builtin) is refused, naming the member and section, wherever it sits
/// in archive order; with weak copies only, the first in archive order is the one taken.
#[test]
fn plan_definitions_are_the_ones_the_link_takes() {
    let dir = Dir(std::env::temp_dir().join(format!("xtask-plan-defs-{}", std::process::id())));
    let _ = fs::remove_dir_all(&dir.0);
    fs::create_dir_all(&dir.0).unwrap();
    let sources = [
        ("grouped.o", "__attribute__((weak, section(\".text.sorted.h900000001.f\"))) int f(int x) { return x + 1; }\n__attribute__((weak, section(\".text.sorted.h900000002.g\"))) int g(int x) { return x - 1; }"),
        ("strong.c.o", "int f(int x) { return x * 2; }"),
        ("other-weak.o", "__attribute__((weak, section(\".text.f\"))) int f(int x) { return x * 3; }"),
    ];
    for (o, text) in sources {
        let c = dir.0.join(format!("{o}.c"));
        fs::write(&c, text).unwrap();
        assert!(Command::new("cc").args(["-c", "-O2", "-fno-function-sections"]).arg(&c).arg("-o").arg(dir.0.join(o)).status().unwrap().success(), "cc {o}");
    }
    let plan = "# comment\n0\t.text.sorted.h00001.f\t16\t-\n0\t.text.sorted.h00002.g\t16\t-\n";
    let names: BTreeSet<&str> = ["f", "g"].into_iter().collect();
    let check = |name: &str, members: &[&str]| {
        let a = dir.0.join(name);
        assert!(Command::new("ar").current_dir(&dir.0).arg("rcs").arg(&a).args(members).status().unwrap().success());
        plan_definition_errors(plan, &archive_definitions(&a, &names).unwrap())
    };
    assert_eq!(check("good.a", &["grouped.o"]), Ok(2));
    for (name, members) in [("strong-after.a", ["grouped.o", "strong.c.o"]), ("strong-first.a", ["strong.c.o", "grouped.o"])] {
        let e = check(name, &members).unwrap_err();
        assert!(e.contains("places f,") && e.contains("strong definition in strong.c.o, section .text,"), "{e}");
    }
    assert_eq!(check("weak-after.a", &["grouped.o", "other-weak.o"]), Ok(2));
    let e = check("weak-first.a", &["other-weak.o", "grouped.o"]).unwrap_err();
    assert!(e.contains("first weak definition in other-weak.o, section .text.f,"), "{e}");
}

/// No spec clause (the product build's tooling): a program an earlier build of another tree left in the products
/// directory (`old-tool-not-a-product`) is gone once a build starts there, and the manifest lint passes on what
/// the build then makes; the other commands' directories and their files stay.
#[test]
fn a_product_build_leaves_no_earlier_product_for_the_manifest_lint() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("tree root").to_path_buf();
    if Command::new("python3").arg("-c").arg("pass").output().is_err() {
        println!("SKIPPED: no python3 to run tools/deb/manifest.py lint");
        return;
    }
    // What this tree's build makes: the products `cargo xtask so` wrote (the lint wants every shipped one).
    let real = root.join("target/niji");
    if !real.join("libc.so.6").is_file() {
        println!("SKIPPED: {} has no products (run `cargo xtask so` first)", real.display());
        return;
    }
    let mut made: Vec<String> = fs::read_dir(&real)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && !OTHER_COMMANDS.contains(&n.as_str()))
        .collect();
    made.sort();
    let dir = std::env::temp_dir().join(format!("xtask-stale-products-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for d in ["include/sys", "charmaps"].iter().chain(OTHER_COMMANDS) {
        fs::create_dir_all(dir.join(d)).unwrap();
    }
    // What an earlier build left: a program no step of this tree makes, a product this tree makes, a link,
    // a header, a charmap, the profile marker.
    for (f, text) in [("old-tool-not-a-product", "stale"), ("libc.so.6", "old"), ("include/sys/old.h", ""), ("charmaps/OLD-CHARMAP", ""), (".profile", "release\n")] {
        fs::write(dir.join(f), text).unwrap();
    }
    std::os::unix::fs::symlink("libc.so.6", dir.join("libold.so")).unwrap();
    for d in OTHER_COMMANDS {
        fs::write(dir.join(d).join("kept"), d).unwrap();
    }
    let cleared = begin_products(&dir).unwrap();
    // The build makes its products again (linked from the real ones, as tests/deb_manifest.rs does).
    for n in &made {
        // Each step replaces what it writes (a product or a directory of them), as the real steps do.
        let p = dir.join(n);
        let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
        std::os::unix::fs::symlink(real.join(n), &p).unwrap();
    }
    let o = Command::new("python3").arg(root.join("tools/deb/manifest.py")).arg("lint").arg("--products").arg(&dir).output().unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && out.starts_with("manifest: OK"), "manifest lint on the products after the build started:\n{out}");
    assert_eq!(dropped_products(&dir, &cleared), ["libold.so", "old-tool-not-a-product"], "cleared: {cleared:?}");
    let mut left: Vec<String> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    let mut want: Vec<String> = OTHER_COMMANDS.iter().map(|d| d.to_string()).chain(made).collect();
    want.sort();
    assert_eq!(left, want, "only this build's products and the other commands' directories");
    for d in OTHER_COMMANDS {
        assert_eq!(fs::read_to_string(dir.join(d).join("kept")).unwrap(), *d, "{d}/ is another command's and stays");
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// No spec clause (the build of libc.so.6, D-27.76): `readelf -rW` and `--dyn-syms -W` rows
/// of a linked library. References to the malloc family, to the object's data and to names it does not
/// define pass; a reference to any other function it defines (FUNC or IFUNC) is reported by name, and a
/// table with no data reference left (data bound at link time too) is reported.
#[test]
fn libc_self_binding_keeps_only_the_malloc_family_and_data_symbolic() {
    let syms = "Symbol table '.dynsym' contains 6 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND _Unwind_Resume@GCC_3.0\n     2: 0000000000040000    10 FUNC    GLOBAL DEFAULT   12 malloc@@GLIBC_2.2.5\n     3: 0000000000200000     8 OBJECT  GLOBAL DEFAULT   24 stdout@@GLIBC_2.2.5\n     4: 0000000000041000    10 FUNC    GLOBAL DEFAULT   12 memcmp@@GLIBC_2.2.5\n     5: 0000000000042000    10 IFUNC   GLOBAL DEFAULT   12 strlen@@GLIBC_2.2.5\n";
    let head = "Relocation section '.rela.dyn' at offset 0x1000 contains 4 entries:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n000000000020f000  0000000000000008 R_X86_64_RELATIVE                         41000\n";
    let good = format!("{head}000000000020f008  0000000300000006 R_X86_64_GLOB_DAT      0000000000200000 stdout@@GLIBC_2.2.5 + 0\n000000000020f010  0000000200000006 R_X86_64_GLOB_DAT      0000000000040000 malloc@@GLIBC_2.2.5 + 0\n000000000020f018  0000000100000007 R_X86_64_JUMP_SLOT     0000000000000000 _Unwind_Resume@GCC_3.0 + 0\n");
    assert_eq!(self_binding_errors(&good, syms), Ok(3));
    let func = format!("{good}000000000020f020  0000000400000007 R_X86_64_JUMP_SLOT     0000000000041000 memcmp@@GLIBC_2.2.5 + 0\n");
    assert!(self_binding_errors(&func, syms).is_err_and(|e| e.contains("1 functions") && e.contains("memcmp")));
    let ifunc = format!("{good}000000000020f020  0000000500000006 R_X86_64_GLOB_DAT      0000000000042000 strlen@@GLIBC_2.2.5 + 0\n");
    assert!(self_binding_errors(&ifunc, syms).is_err_and(|e| e.contains("strlen")));
    let no_data = good.replace("stdout@@GLIBC_2.2.5 + 0", "_Unwind_Resume@GCC_3.0 + 0");
    assert!(self_binding_errors(&no_data, syms).is_err_and(|e| e.contains("COPY")));
    assert!(LIBC_PREEMPTIBLE.iter().all(|n| libc_dynamic_list().contains(&format!("  {n};\n"))));
}

/// No spec clause (the build of the interpreter; valgrind's must-be-redirected
/// names): `readelf -sW` rows of a linked interpreter. The good table passes; a missing name, an
/// export, a non-function, or an alias away from its target is each reported.
#[test]
fn ld_tool_names() {
    let dynsym = "Symbol table '.dynsym' contains 2 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000030000    10 FUNC    GLOBAL DEFAULT    1 __tls_get_addr@@GLIBC_2.3\n";
    let good = format!("{dynsym}\nSymbol table '.symtab' contains 3 entries:\n   447: 000000000004ff40   966 FUNC    LOCAL  DEFAULT    1 niji_machine_strlen\n   655: 000000000004ff40   966 FUNC    LOCAL  DEFAULT    1 strlen\n   264: 0000000000053e50    23 FUNC    LOCAL  DEFAULT    1 niji_machine_ld_strcmp\n   265: 0000000000053e50    23 FUNC    LOCAL  DEFAULT    1 strcmp\n");
    assert_eq!(tool_names_errors(&good), Ok(()));
    let no_strcmp = good.replace(" strcmp\n", " strcmq\n");
    assert!(tool_names_errors(&no_strcmp).unwrap_err().contains("no strcmp in .symtab"));
    let exported = good.replace("__tls_get_addr@@GLIBC_2.3", "strcmp");
    assert!(tool_names_errors(&exported).unwrap_err().contains("strcmp is in .dynsym"));
    let object = good.replace("23 FUNC    LOCAL  DEFAULT    1 strcmp", "23 OBJECT  LOCAL  DEFAULT    1 strcmp");
    assert!(tool_names_errors(&object).unwrap_err().contains("strcmp is OBJECT LOCAL"));
    let moved = good.replace("000000000004ff40   966 FUNC    LOCAL  DEFAULT    1 strlen", "000000000004ff50   966 FUNC    LOCAL  DEFAULT    1 strlen");
    assert!(tool_names_errors(&moved).unwrap_err().contains("strlen at 000000000004ff50, not at niji_machine_strlen's"));
    let zero_size = good.replace("966 FUNC    LOCAL  DEFAULT    1 strlen", "0 FUNC    LOCAL  DEFAULT    1 strlen");
    assert!(tool_names_errors(&zero_size).unwrap_err().contains("strlen has size 0"));
}

/// No spec clause (the build of libc.so.6; the `.symtab` names tools match):
/// `readelf --dyn-syms -W` rows. A function default with a compat version beside it gets its
/// `name@@VERSION` alias at the default's value; a default alone, a data object and an undefined
/// reference get none.
#[test]
fn versioned_defaults_of_compat_functions() {
    let dynsym = "Symbol table '.dynsym' contains 8 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     0: 0000000000000000     0 NOTYPE  LOCAL  DEFAULT  UND \n     1: 0000000000090000   300 FUNC    GLOBAL DEFAULT   13 pthread_create@@GLIBC_2.34\n     2: 0000000000090400     5 FUNC    GLOBAL DEFAULT   13 pthread_create@GLIBC_2.2.5\n     3: 0000000000090500   100 FUNC    GLOBAL DEFAULT   13 pthread_join@@GLIBC_2.34\n     4: 0000000000091000    40 OBJECT  GLOBAL DEFAULT   20 sys_thing@@GLIBC_2.4\n     5: 0000000000091100    40 OBJECT  GLOBAL DEFAULT   20 sys_thing@GLIBC_2.2.5\n     6: 0000000000092000    40 IFUNC   GLOBAL DEFAULT   13 memcpy@@GLIBC_2.14\n     7: 0000000000092100    40 FUNC    GLOBAL DEFAULT   13 memcpy@GLIBC_2.2.5\n     8: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND abort@GLIBC_2.2.5\n";
    let want = vec![
        ("memcpy@@GLIBC_2.14".to_string(), "memcpy".to_string(), 0x92000),
        ("pthread_create@@GLIBC_2.34".to_string(), "pthread_create".to_string(), 0x90000),
    ];
    assert_eq!(versioned_default_aliases(dynsym), want);
}

/// A little ELF64 image: one loaded segment over the first 0x100 bytes (the headers and a text
/// pattern), then `.strtab`, `.symtab` of `syms` (name, st_info, section, value, size) and the
/// section headers (null, `.symtab`, `.strtab`).
fn tiny_elf(syms: &[(&str, u8, u16, u64, u64)]) -> Vec<u8> {
    let mut b = vec![0u8; 0x100];
    b[..6].copy_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1]);
    b[0x20..0x28].copy_from_slice(&0x40u64.to_le_bytes());
    b[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
    b[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());
    b[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
    b[0x3c..0x3e].copy_from_slice(&3u16.to_le_bytes());
    b[0x40..0x44].copy_from_slice(&1u32.to_le_bytes());
    b[0x60..0x68].copy_from_slice(&0x100u64.to_le_bytes());
    for (i, x) in b.iter_mut().enumerate().skip(0x78) {
        *x = i as u8;
    }
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 24];
    for (name, info, shndx, value, size) in syms {
        let at = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        symtab.extend_from_slice(&at.to_le_bytes());
        symtab.extend_from_slice(&[*info, 0]);
        symtab.extend_from_slice(&shndx.to_le_bytes());
        symtab.extend_from_slice(&value.to_le_bytes());
        symtab.extend_from_slice(&size.to_le_bytes());
    }
    let str_off = b.len();
    b.extend_from_slice(&strtab);
    b.resize(b.len().next_multiple_of(8), 0);
    let sym_off = b.len();
    b.extend_from_slice(&symtab);
    let shoff = b.len();
    b[0x28..0x30].copy_from_slice(&(shoff as u64).to_le_bytes());
    let mut sh = vec![0u8; 3 * 64];
    sh[64 + 4..64 + 8].copy_from_slice(&2u32.to_le_bytes());
    sh[64 + 0x18..64 + 0x20].copy_from_slice(&(sym_off as u64).to_le_bytes());
    sh[64 + 0x20..64 + 0x28].copy_from_slice(&(symtab.len() as u64).to_le_bytes());
    sh[64 + 0x28..64 + 0x2c].copy_from_slice(&2u32.to_le_bytes());
    sh[128 + 4..128 + 8].copy_from_slice(&3u32.to_le_bytes());
    sh[128 + 0x18..128 + 0x20].copy_from_slice(&(str_off as u64).to_le_bytes());
    sh[128 + 0x20..128 + 0x28].copy_from_slice(&(strtab.len() as u64).to_le_bytes());
    b.extend_from_slice(&sh);
    b
}

/// No spec clause (the build of libc.so.6): an alias objcopy added (absolute,
/// size 0) becomes a copy of its function's global entry (binding, type, section, value, size), not
/// of a local symbol of the same name and value; a missing alias or function is refused.
#[test]
fn versioned_default_alias_copies_its_function() {
    let syms = [
        ("pthread_create", 0x02, 7, 0x9000, 1),
        ("pthread_create", 0x12, 5, 0x9000, 300),
        ("pthread_create@GLIBC_2.2.5", 0x12, 5, 0x9400, 5),
        ("pthread_create@@GLIBC_2.34", 0x10, 0xfff1, 0, 0),
    ];
    let mut elf = tiny_elf(&syms);
    let alias = [("pthread_create@@GLIBC_2.34".to_string(), "pthread_create".to_string(), 0x9000)];
    assert_eq!(copy_alias_entries(&mut elf, &alias), Ok(()));
    let e = symtab_entries(&elf).unwrap();
    let (a, f) = (&e[4], &e[2]);
    assert_eq!((a.1.as_slice(), a.2, a.3), (&b"pthread_create@@GLIBC_2.34"[..], 0x9000, 300));
    assert_eq!(elf[a.0 + 4..a.0 + 24], elf[f.0 + 4..f.0 + 24]);
    let mut elf = tiny_elf(&syms[..3]);
    assert!(copy_alias_entries(&mut elf, &alias).unwrap_err().contains("not once in .symtab"));
    let mut elf = tiny_elf(&[syms[0], syms[3]]);
    assert!(copy_alias_entries(&mut elf, &alias).unwrap_err().contains("no non-local pthread_create at 0x9000"));
}

/// No spec clause (the build of libc.so.6): renaming in `.symtab` and moving
/// the section headers leave the loaded bytes as they were, also when the loaded segment starts at
/// file offset 0 and so covers the ELF header's section header fields (as libc.so.6's first does);
/// a changed byte inside the loaded segment, or a changed program header, is reported.
#[test]
fn loaded_bytes_compare_only_what_is_loaded() {
    let elf = tiny_elf(&[("f", 0x12, 5, 0x90, 4)]);
    let mut renamed = elf.clone();
    let n = renamed.len();
    renamed[0x100 + 1] = b'g';
    renamed[0x28] ^= 8;
    renamed[n - 1] = 1;
    assert_eq!(loaded_bytes_errors(&elf, &renamed), Ok(()));
    let mut text = elf.clone();
    text[0xf0] ^= 1;
    assert!(loaded_bytes_errors(&elf, &text).unwrap_err().contains("file offset 0x0"));
    let mut phdr = elf.clone();
    phdr[0x60] ^= 1;
    assert_eq!(loaded_bytes_errors(&elf, &phdr), Err("the program headers differ".into()));
}

/// No spec clause (the build of libc.so.6; GitHub #13, memcheck's string
/// replacements): `readelf -sW` rows in the shape of a linked libc.so.6. The good table passes; an export
/// of size 0, a kernel without its name, and a name valgrind moves off the kernel's start (a longer
/// symbol sharing the start of a shorter one) are each reported.
#[test]
fn valgrind_string_names_resolve_to_the_bodies() {
    let good = "Symbol table '.dynsym' contains 3 entries:\n\
            \x20  10: 0000000000039980  2149 FUNC    GLOBAL DEFAULT    9 strcmp@@GLIBC_2.2.5\n\
            \x20  11: 0000000000050000    18 FUNC    GLOBAL DEFAULT    9 strlen@@GLIBC_2.2.5\n\
            \x20  12: 0000000000051080  1953 FUNC    GLOBAL DEFAULT    9 memchr@@GLIBC_2.2.5\n\
            Symbol table '.symtab' contains 9 entries:\n\
            \x20  20: 0000000000039980  2149 FUNC    LOCAL  DEFAULT    9 niji_machine_strcmp\n\
            \x20  21: 0000000000039980  2149 FUNC    GLOBAL DEFAULT    9 strcmp\n\
            \x20  22: 0000000000050000    18 FUNC    GLOBAL DEFAULT    9 strlen\n\
            \x20  23: 0000000000031dc0   966 FUNC    LOCAL  DEFAULT    9 niji_machine_strlen\n\
            \x20  24: 0000000000031dc0   966 FUNC    LOCAL  DEFAULT    9 __GI_strlen\n\
            \x20  25: 0000000000051080  1953 FUNC    GLOBAL DEFAULT    9 memchr\n\
            \x20  26: 0000000000051091  1936 FUNC    LOCAL  DEFAULT    9 niji_machine_memchr\n\
            \x20  27: 0000000000051091  1936 FUNC    LOCAL  DEFAULT    9 __GI_memchr\n\
            \x20  28: 0000000000060000   100 FUNC    LOCAL  DEFAULT    9 niji_machine_strnlen\n\
            \x20  29: 0000000000060000   100 FUNC    LOCAL  DEFAULT    9 __GI_strnlen\n\
            \x20  30: 0000000000061000   100 FUNC    LOCAL  DEFAULT    9 niji_machine_rawmemchr\n\
            \x20  31: 0000000000061000   100 FUNC    LOCAL  DEFAULT    9 __GI___rawmemchr\n";
    assert_eq!(valgrind_string_names_errors(good), Ok(()));
    let size0 = good.replace("2149 FUNC    GLOBAL DEFAULT    9 strcmp\n", "   0 FUNC    GLOBAL DEFAULT    9 strcmp\n");
    assert!(valgrind_string_names_errors(&size0).unwrap_err().contains("strcmp (exported at 39980)"));
    let unnamed = good.replace(" __GI_strlen\n", " __GI_strlem\n");
    assert!(valgrind_string_names_errors(&unnamed).unwrap_err().contains("niji_machine_strlen (at 31dc0) does not carry __GI_strlen"));
    let moved = good.replace("1936 FUNC    LOCAL  DEFAULT    9 __GI_memchr", "1940 FUNC    LOCAL  DEFAULT    9 __GI_memchr");
    assert!(valgrind_string_names_errors(&moved).unwrap_err().contains("niji_machine_memchr (at 51091) does not carry __GI_memchr"));
    // Valgrind's view: the entry symbol is cut at the kernel's start; the kernel's names stay together.
    let view = valgrind_symbols(vec![(0x80, 1953, vec!["memchr".into()]), (0x91, 1936, vec!["k".into()]), (0x91, 1936, vec!["a".into()])]);
    assert_eq!(view, vec![(0x80, 0x11, vec!["memchr".to_string()]), (0x91, 1936, vec!["k".to_string(), "a".to_string()])]);
}

/// No spec clause (the build of the interpreter): member names as rustc writes them
/// (a fast-profile interpreter archive, 16 units). A crate in units 1.. is reported, two-digit unit
/// numbers included; unit 0 of every crate, the allocator shim, the C objects and the prebuilt
/// `compiler_builtins` object are not, nor (a constructed name, for the prefix rule) a unit object
/// some other build wrote.
#[test]
fn interpreter_archive_units_beyond_the_first_are_reported() {
    let one = "csys_0.o\n45c91108d938afe8-ucmpti2.o\n\
            ld_so-a1b2c3d4e5f60718.c26v8dzsdn4j9tn3iv73ubmlb.rcgu.o\n\
            ld_so-a1b2c3d4e5f60718.core-1d288395a3394ed3.core.efd5e57aef94d71e-cgu.0.rcgu.o.rcgu.o\n\
            ld_so-a1b2c3d4e5f60718.ld_so.703c93925344c515-cgu.0.rcgu.o\n\
            ld_so-a1b2c3d4e5f60718.niji-435adf0fa956650f.niji.bc4ae866f3bb43a4-cgu.00.rcgu.o.rcgu.o\n\
            compiler_builtins-0a1b2c3d4e5f6071.compiler_builtins.9f8e7d6c5b4a3921-cgu.117.rcgu.o\n";
    assert!(split_unit_members(one).is_empty(), "{:?}", split_unit_members(one));
    let split = format!(
        "{one}ld_so-a1b2c3d4e5f60718.ld_so.703c93925344c515-cgu.1.rcgu.o\n\
             ld_so-a1b2c3d4e5f60718.niji-435adf0fa956650f.niji.bc4ae866f3bb43a4-cgu.15.rcgu.o.rcgu.o\n"
    );
    assert_eq!(
        split_unit_members(&split),
        ["ld_so-a1b2c3d4e5f60718.ld_so.703c93925344c515-cgu.1.rcgu.o", "ld_so-a1b2c3d4e5f60718.niji-435adf0fa956650f.niji.bc4ae866f3bb43a4-cgu.15.rcgu.o.rcgu.o"]
    );
}

/// No spec clause (the build of getconf's name table): each name takes the kind and number of its
/// constant, in file order; a constant the library does not answer for, a repeated name or a bad `listed` cell
/// stops the build.
#[test]
fn getconf_names_join_the_two_tables() {
    let sc = "kind\tname\tnumber\tvalue\terrno\tvaries\nsc\t_SC_ARG_MAX\t0\t1\t0\t0\ncs\t_CS_PATH\t0\t/bin\t0\t0\npc:/\t_PC_LINK_MAX\t0\t8\t0\t0\npc:/\t_PC_NAME_MAX\t3\t255\t0\t0\n";
    let gc = "name\tconstant\tlisted\tprint\nNAME_MAX\t_PC_NAME_MAX\tyes\tsigned\nARG_MAX\t_SC_ARG_MAX\tyes\tunsigned\nCS_PATH\t_CS_PATH\tno\tsigned\n";
    let t = getconf_names(sc, gc).unwrap();
    let rows: Vec<&str> = t.lines().filter(|l| l.starts_with("    {")).collect();
    assert_eq!(rows, ["    {\"NAME_MAX\", PC, 1, 0, 3},", "    {\"ARG_MAX\", SC, 1, 1, 0},", "    {\"CS_PATH\", CS, 0, 0, 0},"]);
    assert!(getconf_names(sc, "h\nX\t_SC_NOPE\tyes\tsigned\n").unwrap_err().contains("not in sysconf.tsv"));
    assert!(getconf_names(sc, "h\nX\t_SC_ARG_MAX\tyes\tsigned\nX\t_CS_PATH\tno\tsigned\n").unwrap_err().contains("repeated"));
    assert!(getconf_names(sc, "h\nX\t_SC_ARG_MAX\tmaybe\tsigned\n").unwrap_err().contains("not yes or no"));
}

#[test]
fn the_group_end_is_found_with_its_alignment() {
    // No spec clause (build tooling): the start object's group-end section is
    // read from readelf's last column; another section's alignment or a missing one is not taken.
    let ok = "  [ 7] .data.rel.ro.local PROGBITS 0000000000000000 000040 000000 00  WA  0   0 65536\n  [ 8] .text.sorted.h9z.niji_group_end PROGBITS 0000000000000000 000040 000000 00  AX  0   0 65536\n";
    assert_eq!(group_end_align(ok), Some(crate::bins::BIN));
    let low = "  [ 8] .text.sorted.h9z.niji_group_end PROGBITS 0000000000000000 000040 000000 00  AX  0   0 1\n";
    assert_eq!(group_end_align(low), Some(1));
    assert_eq!(group_end_align("  [ 7] .data.rel.ro.local PROGBITS 0 40 0 00 WA 0 0 65536\n"), None);
}

/// readelf's text of a good start object: sections, notes, symbols, `_start`'s bytes.
const START_SECS: &str = "  [Nr] Name Type Address Off Size ES Flg Lk Inf Al\n  [ 1] .note.gnu.property NOTE 0000000000000000 000040 000030 00   A  0   0  8\n  [ 3] .data PROGBITS 0000000000000000 000080 000004 00  WA  0   0  1\n  [ 6] .text.startup._start PROGBITS 0000000000000000 0000c0 000026 00  AX  0   0 64\n";
const START_NOTES: &str = "  GNU                  0x00000020\tNT_GNU_PROPERTY_TYPE_0\t      Properties: x86 feature: IBT, SHSTK, x86 ISA needed: x86-64-baseline\n  GNU                  0x00000010\tNT_GNU_ABI_TAG (ABI version tag)\t    OS: Linux, ABI: 3.2.0\n";
const START_SYMS: &str = "     3: 0000000000000000    38 FUNC    GLOBAL DEFAULT    6 _start\n     4: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT    3 __data_start\n     5: 0000000000000000     0 NOTYPE  WEAK   DEFAULT    3 data_start\n     6: 0000000000000000     4 OBJECT  GLOBAL DEFAULT    4 _IO_stdin_used\n     7: 0000000000000000     0 NOTYPE  GLOBAL HIDDEN     5 niji_eh_frame_start\n     8: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND main\n";
const START_CODE: &str = "Hex dump of section '.text.startup._start':\n  0x00000000 f30f1efa 31ed4989 d15e4889 e24883e4 ....1.I..^H..H..\n";

#[test]
fn start_file_check_names_each_missing_or_extra_piece() {
    // No spec clause (product checks; GitHub #27; x86-64 psABI program properties, LSB ABI note tag):
    // the good object passes; each defect is named.
    assert_eq!(start_file_errors(START_SECS, START_NOTES, START_SYMS, START_CODE), Vec::<String>::new());
    let wide = format!("{START_SECS}  [ 7] .rodata1 PROGBITS 0000000000000000 010000 000000 00   A  0   0 65536\n");
    assert_eq!(start_file_errors(&wide, START_NOTES, START_SYMS, START_CODE), ["section .rodata1 aligned to 65536 (at most 64)"]);
    let no_prop = START_NOTES.replace("IBT, SHSTK, ", "");
    assert!(start_file_errors(START_SECS, &no_prop, START_SYMS, START_CODE)[0].contains("no .note.gnu.property"));
    let no_tag = START_NOTES.lines().next().unwrap();
    assert_eq!(start_file_errors(START_SECS, no_tag, START_SYMS, START_CODE), ["no .note.ABI-tag (Linux, 3.2.0)"]);
    assert_eq!(start_file_errors(START_SECS, START_NOTES, START_SYMS, &START_CODE.replace("f30f1efa ", "")), ["_start does not begin with endbr64"]);
    let strong = START_SYMS.replace("WEAK   DEFAULT    3 data_start", "GLOBAL DEFAULT    3 data_start");
    assert_eq!(start_file_errors(START_SECS, START_NOTES, &strong, START_CODE), ["no weak data_start in .data"]);
    let elsewhere = START_SYMS.replace("DEFAULT    3 __data_start", "DEFAULT    4 __data_start");
    assert_eq!(start_file_errors(START_SECS, START_NOTES, &elsewhere, START_CODE), ["no global __data_start in .data"]);
    let wide_io = START_SYMS.replace("    4 OBJECT", "    8 OBJECT");
    assert_eq!(start_file_errors(START_SECS, START_NOTES, &wide_io, START_CODE), ["no global 4-byte object _IO_stdin_used"]);
    let extra = START_SYMS.replace("GLOBAL HIDDEN     5 niji_eh_frame_start", "GLOBAL DEFAULT    5 niji_eh_frame_start");
    assert_eq!(start_file_errors(START_SECS, START_NOTES, &extra, START_CODE), ["exports niji_eh_frame_start"]);
}

#[test]
fn start_files_and_static_anchors_assemble_as_checked() {
    // No spec clause (product checks; GitHub #27): the shipped sources, assembled as
    // `cargo xtask so` assembles them, pass the start-file check (crt1/Scrt1, rcrt1, gcrt1, grcrt1, crti and
    // crtn carry the property note), and each static anchor holds the group end and its start symbol, weak.
    if ["cc", "readelf"].iter().any(|t| Command::new(t).arg("--version").output().is_err()) {
        println!("skipped: no cc or readelf");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = Dir(std::env::temp_dir().join(format!("niji-start-files-{}", std::process::id())));
    fs::create_dir_all(&dir.0).unwrap();
    let asm = |src: &str, defs: &[&str], out: &str| {
        let o = dir.0.join(out);
        let st = Command::new("cc").arg("-c").args(defs).arg(root.join(src)).arg("-o").arg(&o).status().unwrap();
        assert!(st.success(), "cc -c {src} {defs:?}");
        o
    };
    let entry = "csys/src/machine/entry.S";
    for (src, defs, out) in [(entry, &[][..], "crt1.o"), (entry, &["-DNIJI_STATIC_PIE"][..], "rcrt1.o"), ("csys/start/gcrt1.S", &[][..], "gcrt1.o"), ("csys/start/gcrt1.S", &["-DNIJI_STATIC_PIE"][..], "grcrt1.o")] {
        assert_eq!(check_start_file(&asm(src, defs, out)), Ok(()), "{out}");
    }
    for name in ["crti", "crtn"] {
        let o = asm(&format!("csys/start/{name}.S"), &[], &format!("{name}.o"));
        let notes = String::from_utf8_lossy(&Command::new("readelf").arg("-nW").arg(&o).output().unwrap().stdout).into_owned();
        assert!(notes.contains("x86 feature: IBT, SHSTK") && notes.contains("x86-64-baseline"), "{name}.o: {notes}");
    }
    for (name, sym, pie) in STATIC_ANCHORS {
        let target = format!("-DNIJI_START_TARGET={OWN_PREFIX}{sym}");
        let routed = format!("-DNIJI_REALLOC_ROUTED={REALLOC_ROUTED_VALUE}");
        let defs: Vec<&str> = [Some("-DNIJI_STATIC_ANCHOR"), Some(target.as_str()), Some(routed.as_str()), pie.then_some("-DNIJI_STATIC_PIE")].into_iter().flatten().collect();
        let o = asm(entry, &defs, name);
        assert_eq!(check_group_end(&o), Ok(()), "{name}");
        let syms = String::from_utf8_lossy(&Command::new("readelf").arg("-sW").arg(&o).output().unwrap().stdout).into_owned();
        let defined: Vec<(&str, &str, &str)> = syms.lines().filter_map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
            [_, value, _, _, bind, _, ndx, n] if ndx != "UND" && matches!(bind, "GLOBAL" | "WEAK") => Some((n, bind, value)),
            _ => None,
        }).collect();
        let (marker, start): (Vec<_>, Vec<_>) = defined.into_iter().partition(|d| d.0 == REALLOC_OWN_NAME);
        assert_eq!(start.iter().map(|d| (d.0, d.1)).collect::<Vec<_>>(), [(sym, "WEAK")], "{name}: defines its start symbol, weak");
        // D-X.225: the routing marker's fallback, weak and all ones (routed), for a program defining realloc.
        let all_ones = format!("{:016x}", REALLOC_ROUTED_VALUE as u64);
        assert_eq!(marker, [(REALLOC_OWN_NAME, "WEAK", all_ones.as_str())], "{name}: the routing marker's fallback");
        assert_eq!(all_ones, "ffffffffffffffff", "REALLOC_ROUTED_VALUE is the routed state, all ones");
        assert!(syms.contains(&format!("UND {OWN_PREFIX}{sym}")), "{name}: jumps to {OWN_PREFIX}{sym}");
    }
}

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// No spec clause (product build tooling): the configuration paths the interpreter trace
/// redirects are the paths the loader opens: for the prefix this crate was compiled with, each equals what
/// `niji_ld::search::prefixed` builds; the system and coexist prefixes give `/etc/...` and `<prefix>/etc/...`.
#[test]
fn ldso_trace_redirects_the_paths_the_loader_opens() {
    let paths = ldso_config_paths(niji_ld::search::PREFIX);
    assert_eq!(paths.len(), niji_ld::search::CONFIG_FILES.len());
    for (p, f) in paths.iter().zip(niji_ld::search::CONFIG_FILES) {
        let mut b = niji_ld::search::PathBuf::default();
        assert!(niji_ld::search::prefixed(f, &mut b));
        assert_eq!(p.as_bytes(), b.as_bytes(), "the trace redirects another path than the loader opens");
    }
    assert_eq!(ldso_config_paths("/"), ["/etc/ld.so.preload", "/etc/ld.so.cache"]);
    assert_eq!(ldso_config_paths("/usr/lib/niji/"), ["/usr/lib/niji/etc/ld.so.preload", "/usr/lib/niji/etc/ld.so.cache"]);
}

/// No spec clause (product build tooling): the prefixed trace matches the products' own when
/// both run the same functions in the same order, whatever ThinLTO's `.llvm.<n>` suffix on a promoted function
/// (a hash of its module, which the compiled-in prefix changes). Another function, another order, a missing
/// name, another crate disambiguator or a `.llvm.` without digits is a difference, reported as traced.
#[test]
fn ldso_trace_compares_functions_not_thinlto_suffixes() {
    let f = |name: &str| format!("_start\n_RNvMs1_NtCs6LFamp2kJN_7niji_ld7symbolsNtB5_6Object9{name}\nexit\n");
    let own = f("lookup_in.llvm.18142375468484170381");
    assert_eq!(trace_difference("true", "/usr/lib/niji", &own, &f("lookup_in.llvm.2663032009440432103")), None);
    let e = trace_difference("true", "/usr/lib/niji", &own, &f("lookup_at.llvm.2663032009440432103")).unwrap();
    assert!(e.contains("first difference at line 2") && e.contains("lookup_at.llvm.2663032009440432103"), "{e}");
    let swapped = "_start\nexit\n_RNvMs1_NtCs6LFamp2kJN_7niji_ld7symbolsNtB5_6Object9lookup_in.llvm.1\n";
    assert!(trace_difference("true", "/p", &own, swapped).is_some(), "another order");
    assert!(trace_difference("true", "/p", &own, "_start\n").is_some(), "missing names");
    assert!(trace_difference("true", "/p", &own, &own.replace("Cs6LFamp2kJN_", "Cs7LFamp2kJN_")).is_some(), "another crate");
    assert!(trace_difference("true", "/p", "f.llvm.x\n", "f.llvm.y\n").is_some(), "a `.llvm.` without digits is part of the name");
}

/// No spec clause (product build tooling): the product builds that share a cargo target
/// directory build with the same flags and the same environment, so that none rebuilds another's dependencies
/// when nothing changed; the interpreter's own flags give it a directory of its own; every build sets the tag;
/// and each build's archive is read from its own directory.
/// No spec clause (the product build's own check): the prefixed trace runs only over
/// products of this tree. A C library holding the tree's tag passes; one holding another tree's tag, a tag
/// the wanted one only begins (no terminating zero), or no tag at all is reported as not built from this tree.
#[test]
fn ldso_trace_takes_only_products_of_this_tree() {
    let lib = |t: &[u8]| [b"\x7fELF....".as_slice(), niji_ld::start::private::TAG_PREFIX, t, b"\0\0\0rest"].concat();
    assert!(carries_tag(&lib(b"src-0123456789abcdef"), "src-0123456789abcdef"));
    assert!(!carries_tag(&lib(b"src-fedcba9876543210"), "src-0123456789abcdef"), "another tree's tag");
    assert!(!carries_tag(&lib(b"src-0123456789abcdef0"), "src-0123456789abcdef"), "a longer tag");
    assert!(!carries_tag(b"\x7fELF no tag here", "src-0123456789abcdef"), "no tag");
    let dir = std::env::temp_dir().join(format!("niji-tag-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let so = dir.join("libc.so.6");
    fs::write(&so, lib(b"src-fedcba9876543210")).unwrap();
    let e = products_of_this_tree(&so, "src-0123456789abcdef").unwrap_err();
    assert!(e.contains("not built from this tree") && e.contains("cargo xtask so"), "{e}");
    fs::write(&so, lib(b"src-0123456789abcdef")).unwrap();
    assert_eq!(products_of_this_tree(&so, "src-0123456789abcdef"), Ok(()));
    // The native runner's interpreter (`build_native_ld`) refuses another tree's products before it
    // builds anything, with the same message.
    let tree = dir.join("tree");
    fs::create_dir_all(tree.join("target/niji")).unwrap();
    fs::write(tree.join("target/niji/.profile"), "fast").unwrap();
    fs::write(tree.join("target/niji/libc.so.6"), lib(b"src-fedcba9876543210")).unwrap();
    let e = build_native_ld(&tree, "/opt/niji", &dir.join("ld.so")).unwrap_err();
    assert!(e.contains("not built from this tree") && e.contains("cargo xtask so"), "{e}");
    assert!(!tree.join("target/product").exists(), "build_native_ld built before it checked the products' tag");
    fs::remove_dir_all(&dir).unwrap();
}

/// No spec clause (the products' build tag, D-27.22, D-27.100): the object `so` links into the
/// products defines `__niji_build_tag`, global, [`TAG_LEN`](niji_ld::start::private::TAG_LEN) bytes, alone in the
/// section asked for, holding this build's tag as the loader compares it; [`check_products_tag`] passes a
/// `libc.so.6` and an interpreter that both carry this build's tag and fails a pair where either carries another
/// (a mixed build) or none.
#[test]
fn the_tag_object_holds_this_builds_tag_and_both_products_must_carry_it() {
    use niji_ld::arch::Arch as _;
    if ["cc", "readelf"].iter().any(|t| Command::new(t).arg("--version").output().is_err()) {
        println!("skipped: no cc or readelf");
        return;
    }
    let dir = Dir(std::env::temp_dir().join(format!("niji-tag-object-{}", std::process::id())));
    fs::create_dir_all(&dir.0).unwrap();
    let id = "src-0123456789abcdef";
    let o = tag_object("cc", &dir.0, "t", ".rodata1", id).unwrap();
    let readelf = |opt: &str| String::from_utf8_lossy(&Command::new("readelf").arg(opt).arg(&o).output().unwrap().stdout).into_owned();
    // `readelf -sW`: Num: Value Size Type Bind Vis Ndx Name.
    let syms = readelf("-sW");
    let sym: Vec<&str> = syms.lines().find(|l| l.ends_with(" __niji_build_tag")).expect("the object defines __niji_build_tag").split_whitespace().collect();
    assert_eq!((sym[1], sym[2], sym[3], sym[4]), ("0000000000000000", "64", "OBJECT", "GLOBAL"), "{syms}");
    // `readelf -SW`: [Nr] Name Type Address Off Size ...
    let secs = readelf("-SW");
    let sec = secs.lines().find_map(|l| {
        let (n, rest) = l.trim_start().strip_prefix('[')?.split_once(']')?;
        (n.trim() == sym[6]).then(|| rest.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    });
    let sec = sec.unwrap_or_else(|| panic!("no section {}: {secs}", sym[6]));
    assert_eq!((sec[0].as_str(), sec[4].as_str()), (".rodata1", "000040"), "{secs}");
    assert!(carries_tag(&fs::read(&o).unwrap(), id), "the object does not hold the tag {id}");
    let product = |t: &[u8]| [b"\x7fELF....".as_slice(), &niji_ld::start::private::tag(std::str::from_utf8(t).unwrap()), b"rest"].concat();
    let both = |libc: &[u8], ld: &[u8]| {
        fs::write(dir.0.join("libc.so.6"), product(libc)).unwrap();
        fs::write(dir.0.join(niji_ld::arch::Native::INTERP), product(ld)).unwrap();
        check_products_tag(&dir.0, id)
    };
    assert_eq!(both(id.as_bytes(), id.as_bytes()), Ok(()));
    let other = b"src-fedcba9876543210";
    assert!(both(other, id.as_bytes()).is_err_and(|e| e.contains("libc.so.6") && e.contains("does not carry")), "libc.so.6 of another build");
    assert!(both(id.as_bytes(), other).is_err_and(|e| e.contains(niji_ld::arch::Native::INTERP) && e.contains("does not carry")), "an interpreter of another build");
    fs::remove_file(dir.0.join("libc.so.6")).unwrap();
    assert!(check_products_tag(&dir.0, id).is_err(), "no libc.so.6");
}

#[test]
fn a_fixed_tag_replaces_the_source_hash_and_only_a_fixed_one() {
    // no spec clause: a plants run's constant tag is the tag, whatever the sources; without one (or an
    // empty one) the tag is the hash of the sources, which changes with a source byte
    let root = std::env::temp_dir().join(format!("xtask-so-tag-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("crates/libc-so/src")).unwrap();
    fs::write(root.join("Cargo.lock"), "lock").unwrap();
    fs::write(root.join("crates/libc-so/Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    fs::write(root.join("crates/libc-so/src/a.rs"), "one").unwrap();
    let hash = tag_or_hash(&root, None);
    assert!(hash.starts_with("src-") && hash.len() == "src-".len() + 16, "{hash}");
    assert_eq!(tag_or_hash(&root, Some("")), hash, "an empty variable is no tag");
    assert_eq!(tag_or_hash(&root, Some("plants-7")), "plants-7");
    fs::write(root.join("crates/libc-so/src/a.rs"), "two").unwrap();
    assert_ne!(tag_or_hash(&root, None), hash, "the hash follows the sources");
    assert_eq!(tag_or_hash(&root, Some("plants-7")), "plants-7", "the fixed tag does not");
    let _ = fs::remove_dir_all(&root);
}

/// A scratch workspace: the main manifest maps `dep` and `devonly` to `crates/`, the product crate `libc-so`
/// depends on `dep` (workspace), `bdep` (path, build) and `tdep` (path, target table), `devonly` only as a
/// dev-dependency; `tool` is no one's dependency.
fn tag_tree(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("xtask-so-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for d in ["crates/libc-so/src", "crates/libc-so/tests", "crates/dep/src", "crates/dep/benches", "crates/dep/examples", "crates/bdep/src", "crates/tdep/src", "crates/devonly/src", "crates/tool/src", "csys/src", "include", "docs"] {
        fs::create_dir_all(root.join(d)).unwrap();
        fs::write(root.join(d).join("f.rs"), "0").unwrap();
    }
    fs::create_dir_all(root.join("spec/encoding")).unwrap();
    fs::write(root.join("spec/encoding/iconv-aliases.tsv"), "a\tb\n").unwrap();
    fs::write(root.join("spec/encoding/iconv-names.md"), "names").unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace.dependencies]\ndep = { path = \"crates/dep\" }\ndevonly = { path = \"crates/devonly\" }\n").unwrap();
    fs::write(root.join("Cargo.lock"), "lock").unwrap();
    fs::write(root.join("crates/Cargo.lock"), "lock").unwrap();
    fs::write(
        root.join("crates/libc-so/Cargo.toml"),
        "[package]\nname = \"x\"\n[dependencies]\ndep = { workspace = true }\nreg = \"1\"\n[build-dependencies.bdep]\npath = \"../bdep\"\n[target.'cfg(unix)'.dependencies]\ntdep = { path = \"../tdep\", features = [\"a\"] }\n[dev-dependencies]\ndevonly = { workspace = true }\n",
    )
    .unwrap();
    fs::write(root.join("crates/dep/Cargo.toml"), "[package]\nname = \"dep\"\n[dev-dependencies]\ntool = { path = \"../tool\" }\n").unwrap();
    root
}

#[test]
fn the_build_tag_follows_what_a_product_build_compiles_and_nothing_else() {
    // no spec clause (D-27.78): an edit that no product build reads (a crate's tests, benches or
    // examples, a crate the products do not depend on or only as a dev-dependency, a file outside the product
    // directories) keeps the tag, so the release libraries are not rebuilt for it; an edit to any product input
    // (a dependency's source or manifest, a build or target dependency, csys, include, either lock, a data file a product source includes) changes it
    let root = tag_tree("tagset");
    let hash = source_hash_tag(&root);
    // the six product crates (the scratch tree has one manifest of them) and libc-so's dependencies
    let crates = ["bdep", "dep", "ld-so", "ldconfig-bin", "libc-so", "libm-so", "libresolv-so", "localedef-bin", "tdep"];
    assert_eq!(product_crates(&root), crates.map(String::from).into(), "the product crates");
    for f in ["crates/libc-so/tests/f.rs", "crates/dep/benches/f.rs", "crates/dep/examples/f.rs", "crates/devonly/src/f.rs", "crates/tool/src/f.rs", "docs/f.rs", "spec/encoding/iconv-names.md"] {
        fs::write(root.join(f), "edited").unwrap();
        assert_eq!(source_hash_tag(&root), hash, "{f} is no product input");
    }
    let mut seen = BTreeSet::from([hash]);
    for f in ["crates/dep/src/f.rs", "crates/bdep/src/f.rs", "crates/tdep/src/f.rs", "crates/libc-so/src/f.rs", "crates/dep/Cargo.toml", "csys/src/f.rs", "include/f.rs", "Cargo.lock", "crates/Cargo.lock", "spec/encoding/iconv-aliases.tsv"] {
        fs::write(root.join(f), format!("edited {f}")).unwrap();
        let t = source_hash_tag(&root);
        assert!(seen.insert(t), "{f} is a product input: the tag must change");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_product_build_that_reads_a_file_outside_the_tag_fails() {
    // no spec clause (D-27.78): the check that holds the tag's file set to what the builds read:
    // a dep-info input outside the tag (a test file, a non-product crate) is named; inputs the tag covers, the
    // build's own output under target/ and files outside the workspace are not
    let root = tag_tree("tagcheck");
    let r = root.display();
    let ok = ["crates/dep/src/f.rs", "crates/libc-so/src/f.rs", "crates/dep/../dep/src/f.rs", "target/product/release/build/x/out/gen.rs", "csys", "spec/encoding/iconv-aliases.tsv"];
    let mut paths: Vec<std::path::PathBuf> = ok.iter().map(|f| root.join(f)).collect();
    paths.push("/opt/rust/lib/core/src/lib.rs".into());
    assert_eq!(missed_by_tag(&root, &paths), None, "{paths:?}");
    paths.push(root.join("crates/dep/tests/f.rs"));
    paths.push(root.join("crates/tool/src/f.rs"));
    paths.push(root.join("spec/encoding/iconv-names.md"));
    assert_eq!(missed_by_tag(&root, &paths).as_deref(), Some("crates/dep/tests/f.rs, crates/tool/src/f.rs, spec/encoding/iconv-names.md"));
    let text = format!("{r}/target/product/release/libc.a: {r}/crates/dep/src/f.rs {r}/crates/a\\ b.rs\n\n{r}/crates/dep/src/f.rs:\n");
    assert_eq!(depinfo_paths(&text), vec![root.join("crates/dep/src/f.rs"), root.join("crates/a b.rs")]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn ldconfig_and_localedef_share_one_boundary_build() {
    // no spec clause: the two freestanding programs ask for the same niji-boundary
    // features, so cargo builds the crate once (one codegen unit) for both in their target directory
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let boundary = |b: &ProductBuild| fs::read_to_string(root.join(b.manifest)).unwrap().lines().find(|l| l.starts_with("niji-boundary = ")).map(str::to_string);
    assert_eq!(LDCONFIG_BUILD.subdir, LOCALEDEF_BUILD.subdir);
    assert!(boundary(&LOCALEDEF_BUILD).is_some());
    assert_eq!(boundary(&LDCONFIG_BUILD), boundary(&LOCALEDEF_BUILD), "ldconfig-bin and localedef-bin build niji-boundary with different features: one more build of it per product build");
}

#[test]
fn boundarys_build_script_must_watch_what_it_compiles_and_no_more() {
    // no spec clause: niji-boundary's build script watches csys/src and every
    // file its compiles read outside it (the compiler's dependency output), never all of csys/; the check
    // names a header left unwatched, a whole-csys/ watch and a missing csys/src watch; a run that left no
    // dependency output (an older script) is not checked
    let build = std::env::temp_dir().join(format!("niji-bwatch-{}", std::process::id()));
    let run = build.join("niji-boundary-0123abcd");
    fs::create_dir_all(run.join("out")).unwrap();
    fs::create_dir_all(build.join("niji-boundary-old/out")).unwrap();
    fs::write(build.join("niji-boundary-old/output"), "cargo:rerun-if-changed=/w/crates/boundary/../../csys\n").unwrap();
    let (src, hdr, sys) = ("/w/crates/boundary/../../csys/src/sys/a.c", "/w/crates/boundary/../../csys/include/niji_sys.h", "/usr/lib/gcc/x/13/include/std\\ def.h");
    fs::write(run.join("out/csys_0.d"), format!("/w/t/out/csys_0.o: {src} \\\n {hdr} \\\n {sys}\n")).unwrap();
    assert_eq!(depfile_paths(&fs::read_to_string(run.join("out/csys_0.d")).unwrap()), [src, hdr, "/usr/lib/gcc/x/13/include/std def.h"].map(PathBuf::from));
    let watch = |lines: &[&str]| fs::write(run.join("output"), lines.iter().map(|l| format!("cargo:rerun-if-changed={l}\n")).collect::<String>()).unwrap();
    let (dir, sys) = ("/w/crates/boundary/../../csys/src", "/usr/lib/gcc/x/13/include/std def.h");
    watch(&[dir, "jcc_pad.rs", hdr, sys]);
    assert_eq!(check_boundary_watch(&build), Ok(()));
    watch(&[dir, sys]);
    let e = check_boundary_watch(&build).unwrap_err();
    assert!(e.contains("does not watch 1 file(s)") && e.contains("/w/csys/include/niji_sys.h"), "{e}");
    watch(&[dir, hdr, sys, "/w/crates/boundary/../../csys"]);
    let e = check_boundary_watch(&build).unwrap_err();
    assert!(e.contains("watches all of /w/csys"), "{e}");
    watch(&[hdr, sys]);
    let e = check_boundary_watch(&build).unwrap_err();
    assert!(e.contains("does not watch csys/src"), "{e}");
    let _ = fs::remove_dir_all(&build);
}

#[test]
fn a_phase_prints_one_gate_step_line() {
    // no spec clause: `so/<phase>` in the gate's `step:` format, which a log reader parses
    let line = phase_line("headers-gen", std::time::Duration::from_millis(1500));
    assert_eq!(line, "step: so/headers-gen 1.5s");
    assert_eq!(crate::steptime::parse(&line), Some(("so/headers-gen", 1.5)));
}

#[test]
fn realloc_own_value_matches_the_heap() {
    // D-X.225 (no spec clause; the build's link-time routing marker): the value the link gives
    // the marker is the one the heap's routing word is built around.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let heap = fs::read_to_string(root.join("crates/boundary/src/heap.rs")).unwrap();
    let line = heap.lines().find(|l| l.starts_with("const REALLOC_OWN_VALUE: usize = ")).expect("heap.rs REALLOC_OWN_VALUE");
    let v = line.trim_start_matches("const REALLOC_OWN_VALUE: usize = 0x").trim_end_matches(';');
    assert_eq!(u64::from_str_radix(v, 16).unwrap(), REALLOC_OWN_VALUE, "{line}");
}

#[test]
fn product_builds_sharing_a_target_directory_build_alike() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let product = root.join("target/product");
    let mut by_dir: BTreeMap<String, (&str, Vec<String>)> = BTreeMap::new();
    // Every product build `run_so_as` runs.
    for b in [&LIBC_BUILD, &LIBM_BUILD, &LD_BUILD, &LDCONFIG_BUILD, &LOCALEDEF_BUILD] {
        for profile in [Profile::Fast, Profile::Release] {
            let cmd = b.command(root, &product, profile, None);
            let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            let dir = args.iter().position(|a| a == "--target-dir").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| panic!("{}: no --target-dir", b.manifest));
            assert_eq!(Path::new(&dir), b.target_dir(&product), "{}: built in another directory than its own", b.manifest);
            assert!(b.raw_archive(&product, profile).starts_with(Path::new(&dir).join(profile.name())), "{}: archive read from another directory than the one cargo built it in", b.manifest);
            let mut env: Vec<String> = cmd.get_envs().map(|(k, v)| format!("{}={:?}", k.to_string_lossy(), v.map(|v| v.to_string_lossy().into_owned()))).collect();
            env.sort();
            // The tag is a link input, not a compile input, so product source edits do not force crate rebuilds.
            assert!(!env.iter().any(|e| e.starts_with("NIJI_BUILD_TAG=")), "{}: compiled with the build tag: {env:?}", b.manifest);
            match by_dir.get(&format!("{dir} {}", profile.name())) {
                Some((other, env0)) => assert_eq!(env0, &env, "{} and {other} share the target directory {dir} but build with other flags or environment: each rebuilds the other's dependencies on every `xtask so`", b.manifest),
                None => {
                    by_dir.insert(format!("{dir} {}", profile.name()), (b.manifest, env));
                }
            }
        }
    }
    // The interpreter's flags differ from the libc build's, so it must be alone in its directory (checked above),
    // and the libc and libm builds share theirs (one copy of the library crates, not two).
    assert_ne!(LD_BUILD.target_dir(&product), LIBC_BUILD.target_dir(&product), "the interpreter shares the libc build's target directory");
    assert_eq!(LIBM_BUILD.target_dir(&product), LIBC_BUILD.target_dir(&product), "libm builds its own copy of the library crates");
}

/// D-27.10 (no spec clause: start-up internals): the static-PIE anchor's member passes with a
/// PC-relative reference, and fails with a GOT-typed one, without the reference, or when no
/// member defines the anchor.
#[test]
fn boot_anchor_reference_is_pc_relative() {
    let member = |reloc: &str| {
        format!(
            "\nFile: libc.a(csys_3.o)\n\nRelocation section '.rela.text.niji_link_image_header' at offset 0x1f0 contains 1 entry:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n0000000000000003  0000000600000002 {reloc}      0000000000000000 __ehdr_start - 4\n\nSymbol table '.symtab' contains 7 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     5: 0000000000000000     8 FUNC    GLOBAL DEFAULT    4 niji_link_image_header\n     6: 0000000000000000     0 NOTYPE  GLOBAL HIDDEN   UND __ehdr_start\n"
        )
    };
    let other = "\nFile: libc.a(csys_2.o)\n\nSymbol table '.symtab' contains 2 entries:\n     1: 0000000000000000     8 FUNC    GLOBAL DEFAULT    4 niji_link_ehdr\n";
    assert_eq!(boot_anchor_errors(&format!("{other}{}", member("R_X86_64_PC32"))), Ok(()));
    let got = boot_anchor_errors(&format!("{other}{}", member("R_X86_64_REX_GOTPCRELX")));
    assert!(got.as_ref().is_err_and(|e| e.contains("through the GOT") && e.contains("csys_3.o")), "{got:?}");
    let unrelated = member("R_X86_64_PC32").replace("__ehdr_start - 4", "niji_other - 4");
    assert!(boot_anchor_errors(&unrelated).is_err_and(|e| e.contains("does not reference")));
    assert!(boot_anchor_errors(other).is_err_and(|e| e.contains("no member defines")));
    let undefined_only = member("R_X86_64_PC32").replace("FUNC    GLOBAL DEFAULT    4", "NOTYPE  GLOBAL DEFAULT  UND");
    assert!(boot_anchor_errors(&undefined_only).is_err(), "a reference to the anchor is not its definition");
}

/// No spec clause (layout of the products): libc.so.6's start-up read-only group
/// passes when it starts on its alignment and holds the build tag, and fails when it starts off it
/// (the anchor not first), holds no tag, or is missing.
#[test]
fn libc_so_rodata1_group_is_anchored_and_holds_the_build_tag() {
    let sec = |at: &str| format!("  [16] .startup_ro       PROGBITS        {at} 3e0000 009520 00   A  0   0 65536\n");
    let tag = |at: &str| format!("{at} 0000000000000040 R __niji_build_tag@@NIJI_PRIVATE\n0000000000000000 A NIJI_PRIVATE\n");
    assert_eq!(rodata1_anchor_errors(&sec("00000000003e0000"), &tag("00000000003e0040"), 65536), Ok(()));
    let off = rodata1_anchor_errors(&sec("00000000003d7c00"), &tag("00000000003d7c40"), 65536);
    assert!(off.is_err_and(|e| e.contains("not on its")), "a group off its alignment");
    let outside = rodata1_anchor_errors(&sec("00000000003e0000"), &tag("00000000003d60b8"), 65536);
    assert!(outside.is_err_and(|e| e.contains("outside")), "the tag outside the group");
    let past_end = rodata1_anchor_errors(&sec("00000000003e0000"), &tag("00000000003e9500"), 65536);
    assert!(past_end.is_err_and(|e| e.contains("outside")), "the tag past the group's end");
    assert!(rodata1_anchor_errors("", &tag("00000000003e0040"), 65536).is_err_and(|e| e.contains("no .startup_ro")));
    assert!(rodata1_anchor_errors(&sec("00000000003e0000"), "", 65536).is_err_and(|e| e.contains("not defined")));
}

/// No spec clause (a size property of the static archive): `archive_debug_errors`
/// names any `.debug_*` section of the archive's members, and `strip_archive_debug` leaves a real archive
/// (a member built with `-g`) with none while keeping its symbols and `.text`.
#[test]
fn libc_a_members_carry_no_debug_sections() {
    let row = |n: &str| format!("  [ 7] {n:<17} PROGBITS        0000000000000000 000100 000010 00      0   0  1\n");
    assert_eq!(archive_debug_errors(&format!("{}{}", row(".text"), row(".symtab"))), Ok(()));
    assert!(archive_debug_errors(&row(".debug_line")).is_err());
    assert!(archive_debug_errors(&row(".debug_info")).is_err());
    let dir = std::env::temp_dir().join(format!("niji-nodebug-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (src, obj, ar) = (dir.join("m.c"), dir.join("m.o"), dir.join("libm.a"));
    fs::write(&src, "int niji_nodebug_f(int x) { return x * 3 + 1; }\n").unwrap();
    assert!(Command::new("cc").args(["-g", "-c"]).arg(&src).arg("-o").arg(&obj).status().unwrap().success());
    assert!(Command::new("ar").arg("rcs").arg(&ar).arg(&obj).status().unwrap().success());
    let secs = |p: &Path| String::from_utf8_lossy(&Command::new("readelf").arg("-SW").arg(p).output().unwrap().stdout).into_owned();
    assert!(archive_debug_errors(&secs(&ar)).is_err(), "the test object must carry debug sections");
    assert!(check_archive_nodebug(&ar).is_err());
    strip_archive_debug(&ar).unwrap();
    check_archive_nodebug(&ar).unwrap();
    let after = secs(&ar);
    assert_eq!(archive_debug_errors(&after), Ok(()));
    assert!(after.contains(".text"));
    let nm = Command::new("nm").arg(&ar).output().unwrap();
    assert!(String::from_utf8_lossy(&nm.stdout).contains("niji_nodebug_f"));
    let _ = fs::remove_dir_all(&dir);
}

/// D-X.150 (GitHub issue #13; no spec clause: what valgrind's debug-file reader needs
/// of a shared object): one `.rodata`, beside a start-up group named outside the `.rodata` prefix, passes;
/// the group named `.rodata1` ahead of `.rodata` (the section pair that aborted valgrind with libc6-dbg),
/// or any other `.rodata*` name beside `.rodata`, fails.
#[test]
fn libc_so_has_one_read_only_data_section_for_valgrind() {
    let row = |n: u32, name: &str| format!("  [{n:2}] {name:<17} PROGBITS        0000000000310000 310000 0087be 00   A  0   0 65536\n");
    let ok = format!("{}{}{}", row(11, ".startup_ro"), row(12, ".rodata"), row(13, ".eh_frame_hdr"));
    assert_eq!(debug_reader_rodata_errors(&ok), Ok(()));
    assert_eq!(debug_reader_rodata_errors(&row(9, ".text")), Ok(()));
    let pair = format!("{}{}", row(11, ".rodata1"), row(12, ".rodata"));
    let e = debug_reader_rodata_errors(&pair);
    assert!(e.as_ref().is_err_and(|e| e.starts_with("read-only data sections .rodata1, .rodata:")), "{e:?}");
    assert!(debug_reader_rodata_errors(&format!("{}{}", row(12, ".rodata"), row(13, ".rodata.cst16"))).is_err());
    assert!(debug_reader_rodata_errors(&row(11, ".rodata1")).is_err());
}

/// D-X.143 (no spec clause: layout of the products): libc.so.6 passes with one read-only
/// PT_LOAD after its text led by the group (`.startup_ro`, D-X.150), and fails with a split layout
/// (the group 64 KiB aligned after `.rodata`, leaving a second read-only PT_LOAD) or with the
/// group placed after `.rodata` in one segment.
#[test]
fn libc_so_read_only_data_is_one_segment_led_by_the_startup_group() {
    let load = |at: u64, flags: &str| format!("  LOAD           0x{at:06x} 0x{at:016x} 0x{at:016x} 0x010000 0x010000 {flags} 0x10000\n");
    let text = format!("{}{}{}", load(0, "R  "), load(0x2c000, "R E"), load(0x30000, "R E"));
    let secs = |ro1: u64| format!("  [15] .rodata           PROGBITS        {:016x} 30e000 092764 00   A  0   0 64\n  [16] .startup_ro       PROGBITS        {ro1:016x} 3b0000 009520 00   A  0   0 65536\n", 0x30e000);
    let one = format!("{text}{}{}", load(0x3b0000, "R  "), load(0x3f6000, "RW "));
    assert_eq!(read_only_segment_errors(&one, &secs(0x3b0000)), Ok(()));
    let split = format!("{text}{}{}{}", load(0x30e000, "R  "), load(0x3b0000, "R  "), load(0x3f6000, "RW "));
    let e = read_only_segment_errors(&split, &secs(0x3b0000));
    assert!(e.as_ref().is_err_and(|e| e.starts_with("2 read-only PT_LOADs after the text (0x30e000, 0x3b0000)")), "{e:?}");
    let after = format!("{text}{}{}", load(0x30e000, "R  "), load(0x3f6000, "RW "));
    assert!(read_only_segment_errors(&after, &secs(0x3a0000)).is_err_and(|e| e.contains("not the first address on its alignment")));
    assert!(read_only_segment_errors(&one, "").is_err_and(|e| e.contains("no .startup_ro")));
    assert!(read_only_segment_errors(&load(0, "R  "), &secs(0)).is_err_and(|e| e.contains("no executable")));
}

/// D-X.224 (ELF gABI, `DT_RELR`): an even word relocates its own address, an odd
/// word the bits it sets among the 63 words after the previous run.
#[test]
fn relr_targets_decodes_addresses_and_bitmaps() {
    assert_eq!(relr_targets([0x1000, 0b1011, 0x2000]), [0x1000, 0x1008, 0x1018, 0x2000]);
    assert_eq!(relr_targets([0x1000, 1 | (1 << 63), 1 | 2]), [0x1000, 0x1008 + 62 * 8, 0x1008 + 63 * 8]);
}

/// D-X.224 (no spec clause: layout of the products): a RELR or RELA target inside
/// `.data` is named; targets in `.data1` or RELRO pass; `.data1` off a page is refused.
#[test]
fn relocated_data_errors_names_relocations_into_data() {
    let secs = |data1: u64| {
        format!(
            "  [ 8] .rela.dyn RELA 0000000000000400 000400 000030 18 A 4 0 8\n  [ 9] .relr.dyn RELR 0000000000000430 000430 000010 08 A 0 0 8\n  [18] .data.rel.ro PROGBITS 0000000000005000 005000 001000 00 WA 0 0 4096\n  [21] .data PROGBITS 0000000000006000 006000 002000 00 WA 0 0 8\n  [22] .data1 PROGBITS {data1:016x} 008000 000100 00 WA 0 0 4096\n"
        )
    };
    let file = |rela: [u64; 2], relr: [u64; 2]| {
        let mut b = vec![0u8; 0x440];
        for (i, a) in rela.iter().enumerate() {
            b[0x400 + 24 * i..0x408 + 24 * i].copy_from_slice(&a.to_le_bytes());
        }
        for (i, w) in relr.iter().enumerate() {
            b[0x430 + 8 * i..0x438 + 8 * i].copy_from_slice(&w.to_le_bytes());
        }
        b
    };
    let check = |text: String, b: Vec<u8>| {
        let secs = sections(&text);
        relocated_data_errors(&secs, &dynamic_targets(&secs, &b)?)
    };
    assert_eq!(check(secs(0x8000), file([0x5000, 0x8008], [0x5008, 0b111])), Ok(()));
    let e = check(secs(0x8000), file([0x5000, 0x6ff8], [0x8000, 1]));
    assert!(e.as_ref().is_err_and(|e| e.starts_with("1 dynamic relocations write into .data (0x6ff8)")), "{e:?}");
    let e = check(secs(0x8000), file([0x5000, 0x8000], [0x5ff0, 0b101]));
    assert!(e.as_ref().is_err_and(|e| e.starts_with("1 dynamic relocations write into .data (0x6000)")), "{e:?}");
    assert!(check(secs(0x8040), file([0; 2], [0; 2])).is_err_and(|e| e.contains("not on a page")));
    // RELRO: `.got` (0x80 bytes) after `.dynamic` crosses into a page of its own; with `.dynamic` last the
    // relocated sections take one page (no spec clause: libniji's layout).
    let relro = |got: u64, dynamic: u64| {
        format!(
            "  [ 8] .rela.dyn RELA 0000000000000400 000400 000030 18 A 4 0 8\n  [ 9] .relr.dyn RELR 0000000000000430 000430 000010 08 A 0 0 8\n  [18] .data.rel.ro PROGBITS 0000000000005000 005000 000f80 00 WA 0 0 4096\n  [19] .dynamic DYNAMIC {dynamic:016x} 005f80 000040 10 WA 0 0 8\n  [20] .got PROGBITS {got:016x} 005fc0 000080 08 WA 0 0 8\n  [21] .data PROGBITS 0000000000007000 007000 001000 00 WA 0 0 8\n  [22] .data1 PROGBITS 0000000000008000 008000 000100 00 WA 0 0 4096\n"
        )
    };
    let e = check(relro(0x5fc0, 0x5f80), file([0x5000, 0x6038], [0x5fc0, 1]));
    assert!(e.as_ref().is_err_and(|e| e.starts_with("relocations write 2 RELRO pages where 1 hold .data.rel.ro, .got")), "{e:?}");
    assert!(e.is_err_and(|e| e.contains("RELRO_DYNAMIC_LAST") && !e.contains("move_relocated_data")), "the RELRO error names its own fix");
    assert_eq!(check(relro(0x5f80, 0x6000), file([0x5000, 0x5ff8], [0x5f80, 1])), Ok(()));
    // `.lbss` on the page `.bss` ends on, unless `.bss` ends on a page.
    let bss = |end: u64, lbss: u64| format!("  [23] .bss NOBITS 0000000000009000 009000 {:06x} 00 WA 0 0 64\n  [24] .lbss NOBITS {lbss:016x} 009000 008000 00 WA 0 0 64\n", end - 0x9000);
    assert!(lbss_head_errors(&bss(0x9e98, 0xa000)).is_err_and(|e| e.starts_with(".lbss at 0xa000, past the page .bss ends on (0x9e98)")));
    assert_eq!(lbss_head_errors(&bss(0x9e98, 0x9ec0)), Ok(()));
    assert_eq!(lbss_head_errors(&bss(0xa000, 0xa000)), Ok(()));
}

/// D-X.143 (no spec clause: layout of the products): with [`RODATA1_FIRST`] a shared
/// library shaped like libc.so.6 (the 64 KiB-aligned `.rodata1` anchor first, 20 KiB of `.rodata`) keeps
/// one read-only PT_LOAD led by the group at text sizes 0x30 + k * 4 KiB, k = 0..16 (every 4 KiB phase of
/// a 64 KiB window); linked without it, some of those sizes give two (the split this guards against).
/// D-X.288: with the fragment and its lead object the segments leave no unmapped page at any of those sizes,
/// and neither does the interpreter's phase fragment ([`ldso_phase_script`], `.rodata` at the text's phase);
/// without them most sizes leave one.
#[test]
fn startup_group_first_keeps_one_read_only_segment_at_every_text_size() {
    let dir = std::env::temp_dir().join(format!("niji-ro-stable-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let frag = dir.join("ro-first.ld");
    fs::write(&frag, RODATA1_FIRST).expect("fragment");
    let phase = dir.join("ld-phase.ld");
    fs::write(&phase, ldso_phase_script()).expect("phase fragment");
    let lead = ro_lead_object("cc", &dir).expect("lead object");
    // The phase move without the lead (the rule before D-X.288).
    let bare = dir.join("ld-phase-bare.ld");
    fs::write(&bare, "SECTIONS\n{\n  . = ALIGN(. - (ADDR(.text) & 0xffff), 0x10000) + (ADDR(.text) & 0xffff);\n}\nINSERT BEFORE .rodata;\n").expect("bare fragment");
    let (mut gap_without, mut ldso_gap_without, mut lead_flagged) = (0, 0, 0);
    let readelf = |flag: &str, so: &Path| String::from_utf8_lossy(&Command::new("readelf").arg(flag).arg(so).output().expect("readelf").stdout).into_owned();
    let mut split_without = 0;
    for k in 0..16u64 {
        let src = dir.join(format!("lib{k}.s"));
        let text = 0x30 + k * 4096;
        fs::write(&src, format!("\t.section .rodata1,\"aR\",@progbits\n\t.balign 65536\n\t.byte 1\n\t.section .rodata,\"a\",@progbits\n\t.fill 20480,1,2\n\t.text\n\t.globl niji_test_f\nniji_test_f:\n\t.fill {text},1,0x90\n\tret\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("source");
        for with in [true, false] {
            let so = dir.join(format!("lib{k}-{with}.so"));
            let mut cc = Command::new("cc");
            cc.args(["-shared", "-nostdlib"]);
            if with {
                cc.arg(format!("-Wl,-T,{}", frag.display())).arg(&lead);
            }
            assert!(cc.arg(&src).arg("-o").arg(&so).status().expect("cc").success(), "text {text:#x}: link failed");
            let verdict = read_only_segment_errors(&readelf("-lW", &so), &readelf("-SW", &so));
            // D-X.150: the group's output section is not a second `.rodata*` section
            // (GNU ld's default script names it `.rodata1`, which aborts valgrind with libc6-dbg).
            let rodata = debug_reader_rodata_errors(&readelf("-SW", &so));
            assert_eq!(rodata.is_ok(), with, "text {text:#x}, fragment {with}: {rodata:?}");
            let gaps = segment_gap_errors(&readelf("-lW", &so));
            assert!(gaps.is_ok() || !with, "text {text:#x} with the fragment: {gaps:?}");
            gap_without += usize::from(!with && gaps.is_err());
            if with {
                assert_eq!(verdict, Ok(()), "text {text:#x} with the fragment");
                assert_eq!(ro_lead_errors(&readelf("-SW", &so)), Ok(()), "text {text:#x} with the fragment: the lead");
            } else if verdict.is_err_and(|e| e.starts_with("2 read-only PT_LOADs")) {
                split_without += 1;
            }
        }
        // The interpreter's shape: page-aligned text, `.rodata` placed at the text's 64 KiB phase.
        let src = dir.join(format!("ld{k}.s"));
        fs::write(&src, format!("\t.section .rodata,\"a\",@progbits\n\t.fill 20480,1,2\n\t.text\n\t.balign 4096\n\t.globl niji_test_f\nniji_test_f:\n\t.fill {text},1,0x90\n\tret\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("source");
        for with in [true, false] {
            let so = dir.join(format!("ld{k}-{with}.so"));
            let mut cc = Command::new("cc");
            cc.args(["-shared", "-nostdlib"]);
            if with {
                cc.arg(format!("-Wl,-T,{}", phase.display())).arg(&lead);
            } else {
                cc.arg(format!("-Wl,-T,{}", bare.display()));
            }
            assert!(cc.arg(&src).arg("-o").arg(&so).status().expect("cc").success(), "interpreter shape, text {text:#x}: link failed");
            let gaps = segment_gap_errors(&readelf("-lW", &so));
            if with {
                assert_eq!(gaps, Ok(()), "interpreter shape, text {text:#x}");
                assert_eq!(interp_ro_phase_errors(&readelf("-SW", &so)), Ok(()), "interpreter shape, text {text:#x}");
                assert_eq!(executable_segment_errors(&readelf("-lW", &so)), Ok(()), "interpreter shape, text {text:#x}: the lead is not executable");
                assert_eq!(ro_lead_errors(&readelf("-SW", &so)), Ok(()), "interpreter shape, text {text:#x}: the lead");
            } else {
                ldso_gap_without += usize::from(gaps.is_err());
            }
        }
        // Both fragments linked without the lead object: GNU ld gives the padding other flags.
        for (shape, script) in [("lib", &frag), ("ld", &phase)] {
            let so = dir.join(format!("{shape}{k}-nolead.so"));
            let ok = Command::new("cc").args(["-shared", "-nostdlib"]).arg(format!("-Wl,-T,{}", script.display())).arg(dir.join(format!("{shape}{k}.s"))).arg("-o").arg(&so).status().expect("cc").success();
            assert!(ok, "{shape} shape without the lead object, text {text:#x}: link failed");
            lead_flagged += usize::from(ro_lead_errors(&readelf("-SW", &so)).is_err());
        }
    }
    assert!(lead_flagged > 0, "no link without the lead object was flagged: the lead check no longer sees the case it guards");
    let _ = fs::remove_dir_all(&dir);
    assert!(split_without > 0, "no text size split the read-only data without the fragment: the test no longer sees the case it guards");
    assert!(gap_without > 0 && ldso_gap_without > 0, "no text size left a gap without the lead ({gap_without}, {ldso_gap_without}): the test no longer sees the case it guards");
}

/// D-X.288 (no spec clause: layout of the products): the interpreter's phase check on
/// `readelf -SW` rows passes `.rodata` at `.text`'s 64 KiB phase (after the zero lead) and names one a page off it.
#[test]
fn interp_ro_phase_errors_names_rodata_off_the_text_phase() {
    let rows = |ro: u64| {
        format!("  [ 1] .text             PROGBITS        0000000000001000 001000 07e497 00  AX  0   0 4096\n  [ 2] .niji_ro_lead     PROGBITS        0000000000080000 080000 001000 00   A  0   0  1\n  [ 3] .rodata           PROGBITS        {ro:016x} {ro:06x} 0044a1 00   A  0   0 16\n")
    };
    assert_eq!(interp_ro_phase_errors(&rows(0x81000)), Ok(()));
    let off = interp_ro_phase_errors(&rows(0x80000));
    assert!(off.as_ref().is_err_and(|e| e.contains("not the same 0x10000-byte phase")), "{off:?}");
    assert!(interp_ro_phase_errors("  [ 1] .text             PROGBITS        0000000000001000 001000 07e497 00  AX  0   0 4096\n").is_err_and(|e| e.contains("no .rodata")));
}

/// No spec clause (layout of the products): one executable PT_LOAD passes, the split a
/// whole-page gap between `.plt` and the 64 KiB-aligned `.text` gave (0x2e000 and 0x30000) fails, and so
/// does a library with no executable segment.
#[test]
fn libc_so_text_is_one_executable_segment() {
    let load = |at: u64, flags: &str| format!("  LOAD           0x{at:06x} 0x{at:016x} 0x{at:016x} 0x001000 0x001000 {flags} 0x1000\n");
    let one = format!("{}{}{}", load(0, "R  "), load(0x30000, "R E"), load(0x330000, "R  "));
    assert_eq!(executable_segment_errors(&one), Ok(()));
    let split = format!("{}{}{}{}", load(0, "R  "), load(0x2e000, "R E"), load(0x30000, "R E"), load(0x330000, "R  "));
    let e = executable_segment_errors(&split);
    assert!(e.as_ref().is_err_and(|e| e.starts_with("2 executable PT_LOADs (0x000000000002e000, 0x0000000000030000)")), "{e:?}");
    assert!(executable_segment_errors(&load(0, "R  ")).is_err_and(|e| e.contains("no executable")));
}

/// No spec clause (layout of the products): with [`PLT_AFTER_TEXT`] a shared library shaped
/// like libc.so.6 (a PLT entry, 64 KiB-aligned `.text`) keeps one executable PT_LOAD at sizes 0x100 + k * 4 KiB,
/// k = 0..16, of a read-only section ahead of the text (every 4 KiB phase of a 64 KiB window); linked
/// without it, some of those sizes give two (the split this guards against).
#[test]
fn plt_after_text_keeps_one_executable_segment_at_every_header_size() {
    let dir = std::env::temp_dir().join(format!("niji-rx-stable-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let frag = dir.join("plt-after.ld");
    fs::write(&frag, PLT_AFTER_TEXT).expect("fragment");
    let readelf = |so: &Path| String::from_utf8_lossy(&Command::new("readelf").arg("-lW").arg(so).output().expect("readelf").stdout).into_owned();
    let mut split_without = 0;
    for k in 0..16u64 {
        let src = dir.join(format!("lib{k}.s"));
        let head = 0x100 + k * 4096;
        fs::write(&src, format!("\t.section .note.niji,\"a\",@note\n\t.fill {head},1,0\n\t.text\n\t.balign 65536\n\t.globl niji_test_f\nniji_test_f:\n\tcall niji_test_ext@PLT\n\tret\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("source");
        for with in [true, false] {
            let so = dir.join(format!("lib{k}-{with}.so"));
            let mut cc = Command::new("cc");
            cc.args(["-shared", "-nostdlib"]);
            if with {
                cc.arg(format!("-Wl,-T,{}", frag.display()));
            }
            assert!(cc.arg(&src).arg("-o").arg(&so).status().expect("cc").success(), "head {head:#x}: link failed");
            let verdict = executable_segment_errors(&readelf(&so));
            if with {
                assert_eq!(verdict, Ok(()), "head {head:#x} with the fragment");
            } else if verdict.is_err_and(|e| e.starts_with("2 executable PT_LOADs")) {
                split_without += 1;
            }
        }
    }
    let _ = fs::remove_dir_all(&dir);
    assert!(split_without > 0, "no header size split the text without the fragment: the test no longer sees the case it guards");
}

/// D-X.288 (no spec clause: layout of the products): with [`HDR_TO_TEXT_ALIGN`] and
/// [`hdr_pad_object`] a shared library with 64 KiB-aligned `.text` leaves no unmapped gap between
/// the leading read-only header PT_LOAD and `.text` at any 4 KiB header phase (`k = 0..16`), and
/// `.niji_hdr_pad` stays read-only `PROGBITS A`.
#[test]
fn hdr_to_text_align_closes_gap_at_every_header_size() {
    let dir = std::env::temp_dir().join(format!("niji-hdr-pad-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let plt = dir.join("plt-after.ld");
    let hdr = dir.join("hdr-to-text.ld");
    fs::write(&plt, PLT_AFTER_TEXT).expect("plt fragment");
    fs::write(&hdr, HDR_TO_TEXT_ALIGN).expect("hdr fragment");
    let pad = hdr_pad_object("cc", &dir).expect("hdr pad object");
    let readelf = |flag: &str, so: &Path| String::from_utf8_lossy(&Command::new("readelf").arg(flag).arg(so).output().expect("readelf").stdout).into_owned();
    let link = |out: &Path, args: &[&str], extra: &[&Path]| {
        let mut c = Command::new("cc");
        c.args(["-shared", "-nostdlib"]).args(args).args(extra).arg("-o").arg(out);
        assert!(c.status().expect("cc").success(), "link {} failed", out.display());
    };
    let plt_arg = format!("-Wl,-T,{}", plt.display());
    let hdr_arg = format!("-Wl,-T,{}", hdr.display());
    let (mut gap_without, mut pad_flagged) = (0, 0);
    for k in 0..16u64 {
        let src = dir.join(format!("lib{k}.s"));
        let head = 0x100 + k * 4096;
        let asm = format!(
            "\t.section .note.niji,\"a\",@note\n\t.fill {head},1,0\n\t.text\n\t.balign 65536\n\
             \t.globl niji_test_f\nniji_test_f:\n\tcall niji_test_ext@PLT\n\tret\n\
             \t.section .note.GNU-stack,\"\",@progbits\n"
        );
        fs::write(&src, asm).expect("source");
        let so_with = dir.join(format!("lib{k}-with.so"));
        link(&so_with, &[&plt_arg, &hdr_arg], &[&pad, &src]);
        assert_eq!(segment_gap_errors(&readelf("-lW", &so_with)), Ok(()), "head {head:#x} with pad");
        assert_eq!(executable_segment_errors(&readelf("-lW", &so_with)), Ok(()), "head {head:#x}");
        assert_eq!(hdr_pad_errors(&readelf("-SW", &so_with)), Ok(()), "head {head:#x} with pad");
        let so_plain = dir.join(format!("lib{k}-plain.so"));
        link(&so_plain, &[&plt_arg], &[&src]);
        gap_without += usize::from(segment_gap_errors(&readelf("-lW", &so_plain)).is_err());
        let so_nopad = dir.join(format!("lib{k}-nopad.so"));
        link(&so_nopad, &[&plt_arg, &hdr_arg], &[&src]);
        pad_flagged += usize::from(hdr_pad_errors(&readelf("-SW", &so_nopad)).is_err());
    }
    let _ = fs::remove_dir_all(&dir);
    assert!(gap_without > 0, "no header size left a gap without HDR_TO_TEXT_ALIGN");
    assert!(pad_flagged > 0, "no link without hdr_pad_object was flagged by hdr_pad_errors");
}

/// D-X.252 (no spec clause: layout of the products): with [`RW_FILE_TO_PAGE_END`] a shared
/// library shaped like libc.so.6 (relro, a page-aligned `.data1`, a `.bss`) ends its writable file part on a page
/// at every `.data1` size, the page-filling one included (no padding added then), and pads less than a page;
/// linked without it, the sizes off a page leave a tail the loader would zero, which [`rw_file_tail_errors`] names.
/// The fragment's library has an 8-byte copy object (`.niji_copy.*`; libc.so.6 has dozens), the other one the same
/// file bytes in `.data1`; with no copy object the pad is lost and [`rw_file_tail_errors`] names the tail.
#[test]
fn rw_page_end_fragment_leaves_the_loader_no_tail_to_zero() {
    let dir = std::env::temp_dir().join(format!("niji-rw-end-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let frag = dir.join("rw-end.ld");
    fs::write(&frag, RW_FILE_TO_PAGE_END).expect("fragment");
    let readelf = |so: &Path| String::from_utf8_lossy(&Command::new("readelf").arg("-lW").arg(so).output().expect("readelf").stdout).into_owned();
    let rw = |ph: &str| -> (u64, u64) {
        let w: Vec<String> = ph.lines().find(|l| l.trim_start().starts_with("LOAD") && l.contains(" RW ")).expect("RW PT_LOAD").split_whitespace().map(str::to_string).collect();
        let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex");
        (hex(&w[2]), hex(&w[4]))
    };
    // The writable file part of a library with `data1` bytes of `.data1`, `copy` of a copy object.
    let link = |data1: u64, copy: u64, fragment: bool| -> String {
        let tag = format!("{data1}-{copy}-{fragment}");
        let (src, so) = (dir.join(format!("lib{tag}.s")), dir.join(format!("lib{tag}.so")));
        let copy = if copy == 0 { String::new() } else { format!("\t.section .niji_copy.niji_c,\"aw\"\n\t.fill {copy},1,2\n") };
        fs::write(&src, format!("\t.section .data.rel.ro,\"aw\"\n\t.quad niji_rw_obj\n\t.section .data1,\"aw\"\n\t.balign 4096\n\t.globl niji_rw_obj\nniji_rw_obj:\n\t.fill {data1},1,1\n{copy}\t.bss\n\t.zero 64\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("source");
        let mut cc = Command::new("cc");
        cc.args(["-shared", "-nostdlib", "-Wl,-z,relro", "-Wl,-z,now"]);
        if fragment {
            cc.arg(format!("-Wl,-T,{}", frag.display()));
        }
        assert!(cc.arg(&src).arg("-o").arg(&so).status().expect("cc").success(), "{tag}: link failed");
        readelf(&so)
    };
    for size in [9u64, 232, 288, 4095, 4096, 4097] {
        let mut filesz = [0u64; 2];
        for (i, with) in [true, false].into_iter().enumerate() {
            let ph = if with { link(size - 8, 8, true) } else { link(size, 0, false) };
            let (vaddr, fsz) = rw(&ph);
            filesz[i] = fsz;
            let aligned = (vaddr + fsz) % 4096 == 0;
            assert_eq!(rw_file_tail_errors(&ph).is_ok(), aligned, "size {size} with={with}: {ph}");
            assert!(!with || aligned, "size {size}: the fragment left a tail: {ph}");
            assert!(with || aligned == (size % 4096 == 0), "size {size} without the fragment: {ph}");
        }
        assert!(filesz[0] - filesz[1] < 4096, "size {size}: padded a page or more");
        assert!(size % 4096 != 0 || filesz[0] == filesz[1], "size {size}: padded a page-filling .data1");
    }
    let empty = link(1, 0, true);
    assert!(rw_file_tail_errors(&empty).is_err(), "no copy object, yet the file part ends on a page: {empty}");
    let _ = fs::remove_dir_all(&dir);
    assert!(rw_file_tail_errors("").is_err_and(|e| e == "no PT_LOAD"));
}

/// D-X.1012 (no spec clause: layout of the products): an exported 8-byte object placed
/// on a page in a page-aligned `.data1` (one of two `.data1` sections of its object) gives a program that
/// copy-relocates it a page-aligned `.bss`, and [`copyreloc::copy_object_errors`] names it alongside any
/// small-aligned writable export outside `.niji_copy`/`.niji_copy_bss` (leaving read-only exports in `.rodata`
/// alone). Renamed by [`copyreloc::rename_copy_objects`] (its section only, the alignment of a placed lead
/// lowered to 16) and laid out by [`RW_FILE_TO_PAGE_END`], it still sits on a page, but the program's copy is
/// aligned to 16 at most and the check passes. Of two zero-initialised exports, the start-up state one (`.data1`)
/// joins the file bytes (its page is written before a program's copy reads it) and the other the zero part.
#[test]
fn copy_objects_keep_program_copies_small_aligned() {
    let dir = std::env::temp_dir().join(format!("niji-copyreloc-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let file = |n: &str, text: &str| {
        let p = dir.join(n);
        fs::write(&p, text).expect("write");
        p
    };
    let src = file("obj.s", "\t.section .data1,\"aw\",@progbits\n\t.balign 4096\nniji_fill:\n\t.fill 4096,1,1\n\t.section .data1,\"aw\",@progbits,unique,1\n\t.balign 4096\n\t.globl niji_obj\n\t.type niji_obj,@object\n\t.size niji_obj,8\nniji_obj:\n\t.quad 1\n\t.section .bss.niji_state,\"aw\",@nobits\n\t.balign 8\n\t.globl niji_state\n\t.type niji_state,@object\n\t.size niji_state,8\nniji_state:\n\t.zero 8\n\t.bss\n\t.balign 8\n\t.globl niji_zero\n\t.type niji_zero,@object\n\t.size niji_zero,8\nniji_zero:\n\t.zero 8\n\t.section .rodata,\"a\",@progbits\n\t.balign 8\n\t.globl niji_ro\n\t.type niji_ro,@object\n\t.size niji_ro,8\nniji_ro:\n\t.quad 1\n\t.section .note.GNU-stack,\"\",@progbits\n");
    let (frag, vers) = (file("rw-end.ld", RW_FILE_TO_PAGE_END), file("v.map", "V1 { global: niji_obj; niji_state; niji_zero; niji_ro; local: *; };\n"));
    let main = file("main.c", "extern long niji_obj;\nint main(void) { return (int)niji_obj; }\n");
    let obj = dir.join("obj.o");
    assert!(Command::new("cc").arg("-c").arg(&src).arg("-o").arg(&obj).status().expect("cc").success());
    let state = format!(".bss.niji_state={}", crate::coldbss::STATE_SECTION);
    assert!(Command::new("objcopy").arg("--rename-section").arg(&state).arg(&obj).status().expect("objcopy").success());
    let out =|args: &[&str], f: &Path| String::from_utf8_lossy(&Command::new("readelf").args(args).arg(f).output().expect("readelf").stdout).into_owned();
    // The program's `.bss` alignment and the check's verdict for the library linked from `o`.
    let link = |o: &Path, tag: &str| -> (u64, Result<usize, String>) {
        let so = dir.join(format!("lib{tag}.so"));
        let ok = Command::new("cc").args(["-shared", "-nostdlib"]).arg(format!("-Wl,-T,{}", frag.display())).arg(format!("-Wl,--version-script={}", vers.display())).arg(o).arg("-o").arg(&so).status().expect("cc");
        assert!(ok.success(), "{tag}: library link failed");
        let exe = dir.join(format!("main-{tag}"));
        assert!(Command::new("cc").arg("-no-pie").arg(&main).arg(&so).arg("-o").arg(&exe).status().expect("cc").success(), "{tag}: program link failed");
        assert!(out(&["-rW"], &exe).contains("R_X86_64_COPY"), "{tag}: no copy relocation");
        let bss = out(&["-SW"], &exe).lines().find(|l| l.contains(" .bss ")).and_then(|l| l.split_whitespace().last()?.parse().ok()).expect(".bss");
        (bss, copyreloc::copy_object_errors(&out(&["-SW"], &so), &out(&["-W", "--dyn-syms"], &so)))
    };
    let (bss, verdict) = link(&obj, "plain");
    assert_eq!(bss, 4096, "the hazard this guards against is gone from the linker; revisit D-X.1012");
    assert!(
        verdict.as_ref().is_err_and(|e| e.contains("niji_obj")
            && e.contains("aligned to 4096")
            && e.contains("niji_state")
            && e.contains("writable, in .data1")
            && e.contains("niji_zero")
            && e.contains("writable, in .bss")
            && !e.contains("niji_ro")),
        "{verdict:?}"
    );
    let mut bytes = fs::read(&obj).expect("object");
    let mut names = copyreloc::rename_copy_objects(
        &mut bytes,
        &["niji_obj", "niji_state", "niji_zero", "niji_ro"].map(String::from).into(),
    )
    .expect("rename");
    names.sort();
    assert_eq!(names, ["niji_obj", "niji_state", "niji_zero"]);
    let moved = dir.join("moved.o");
    fs::write(&moved, bytes).expect("write");
    let secs = out(&["-SW"], &moved);
    assert!(secs.contains(".niji_copy.niji_obj") && secs.contains(" .data1 "), "only the object's section renamed: {secs}");
    assert!(secs.contains(".niji_copy.niji_state ") && secs.contains(".niji_copy_bss.niji_zero "), "start-up state with the file bytes, the rest zero: {secs}");
    let (bss, verdict) = link(&moved, "moved");
    let syms = out(&["-W", "--dyn-syms"], &dir.join("libmoved.so"));
    assert!(syms.lines().any(|l| l.contains("niji_obj") && l.split_whitespace().nth(1).is_some_and(|v| v.ends_with("000"))), "the object no longer on a page; the test no longer sees the case: {syms}");
    assert!(bss <= copyreloc::COPY_ALIGN_MAX, "program .bss aligned to {bss}");
    assert_eq!(verdict, Ok(4));
    let _ = fs::remove_dir_all(&dir);
}

/// D-27.10 (no spec clause: start-up internals): the static-PIE start object passes with
/// PC-relative references to `main` and the relocating start, and fails with a GOT-typed
/// one or when it calls `__libc_start_main` instead.
#[test]
fn static_pie_start_object_is_pc_relative() {
    let object = |main: &str, start: &str, target: &str| {
        format!(
            "\nRelocation section '.rela.text.startup._start' at offset 0x1c8 contains 2 entries:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n0000000000000013  0000000500000002 {main}      0000000000000000 main - 4\n0000000000000018  0000000600000004 {start}      0000000000000000 {target} - 4\n"
        )
    };
    assert_eq!(start_object_errors(&object("R_X86_64_PC32", "R_X86_64_PLT32", STATIC_PIE_START)), Ok(()));
    let got_main = start_object_errors(&object("R_X86_64_REX_GOTPCRELX", "R_X86_64_PLT32", STATIC_PIE_START));
    assert!(got_main.as_ref().is_err_and(|e| e.contains("through the GOT") && e.contains("main")), "{got_main:?}");
    assert!(start_object_errors(&object("R_X86_64_PC32", "R_X86_64_GOTPCRELX", STATIC_PIE_START)).is_err_and(|e| e.contains("through the GOT")));
    assert!(start_object_errors(&object("R_X86_64_PC32", "R_X86_64_PLT32", "__libc_start_main")).is_err_and(|e| e.contains("does not call")));
}

/// Planted mismatch: the binding check names a symbol whose binding differs from the table, in
/// both directions, and passes the ones that agree.
#[test]
fn binding_check_catches_a_wrong_binding() {
    let scopes: BTreeMap<(String, String), String> = [(("fgetc", "GLIBC_2.2.5"), "WEAK"), (("fputc", "GLIBC_2.2.5"), "GLOBAL"), (("gets", "GLIBC_2.2.5"), "WEAK")]
        .into_iter()
        .map(|((n, v), s)| ((n.to_string(), v.to_string()), s.to_string()))
        .collect();
    let text = "Symbol table '.dynsym' contains 3 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n\
                    \x20   1: 0000000000001000    10 FUNC    GLOBAL DEFAULT   12 fgetc@@GLIBC_2.2.5\n\
                    \x20   2: 0000000000001010    10 FUNC    GLOBAL DEFAULT   12 fputc@@GLIBC_2.2.5\n\
                    \x20   3: 0000000000001020    10 FUNC    WEAK   DEFAULT   12 gets@@GLIBC_2.2.5\n\
                    \x20   4: 0000000000001030    10 FUNC    WEAK   DEFAULT   12 other@@GLIBC_2.2.5\n";
    let (errors, checked) = binding_errors(text, &scopes);
    assert_eq!(checked, 3);
    assert_eq!(errors, vec!["fgetc@GLIBC_2.2.5: GLOBAL in libc.so.6, glibc has WEAK".to_string()]);
    let wrong: BTreeMap<_, _> = [(("a".to_string(), "V".to_string()), "WEAK".to_string()), (("a".to_string(), "W".to_string()), "GLOBAL".to_string())].into();
    assert!(weak_names(&wrong).is_err());
}

/// Planted version-set mismatches: a lost default, a compat-only
/// name that gained a default, a missing compat version, an extra version, a name the archive
/// defines but the library does not export, and a name with no row; agreeing names and skipped
/// (native) names pass.
#[test]
fn version_set_check_catches_lost_and_gained_defaults() {
    let t = |rows: &[(&str, &str, bool)]| {
        let mut m: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
        for (n, v, d) in rows {
            m.entry(n.to_string()).or_default().insert(v.to_string(), *d);
        }
        m
    };
    let table = t(&[
        ("fgetc", "GLIBC_2.2.5", true),
        ("cond", "GLIBC_2.3.2", true),
        ("cond", "GLIBC_2.2.5", false),
        ("stime", "GLIBC_2.2.5", false),
        ("two", "GLIBC_2.3.2", true),
        ("two", "GLIBC_2.2.5", false),
        ("extra", "GLIBC_2.2.5", true),
        ("gone", "GLIBC_2.2.5", true),
        ("dropped", "GLIBC_2.2.5", false),
        ("unbuilt", "GLIBC_2.2.5", true),
    ]);
    let text = "   Num:    Value          Size Type    Bind   Vis      Ndx Name\n\
                    \x20   1: 0000000000001000    10 FUNC    WEAK   DEFAULT   12 fgetc@@GLIBC_2.2.5\n\
                    \x20   2: 0000000000001010    10 FUNC    GLOBAL DEFAULT   12 cond@GLIBC_2.2.5\n\
                    \x20   3: 0000000000001020    10 FUNC    GLOBAL DEFAULT   12 stime@@GLIBC_2.2.5\n\
                    \x20   4: 0000000000001030    10 FUNC    GLOBAL DEFAULT   12 two@@GLIBC_2.3.2\n\
                    \x20   5: 0000000000001040    10 FUNC    GLOBAL DEFAULT   12 extra@@GLIBC_2.2.5\n\
                    \x20   6: 0000000000001040    10 FUNC    GLOBAL DEFAULT   12 extra@GLIBC_2.3\n\
                    \x20   7: 0000000000001050    10 FUNC    GLOBAL DEFAULT   12 norow@@GLIBC_2.2.5\n\
                    \x20   8: 0000000000001060    10 FUNC    GLOBAL DEFAULT   12 niji_x@@NIJI_NATIVE_1\n\
                    \x20   9: 0000000000000000     0 OBJECT  GLOBAL DEFAULT  ABS GLIBC_2.2.5\n\
                    \x20  10: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND memcpy@GLIBC_2.14 (2)\n";
    let exported = exported_versions(text);
    let have: BTreeSet<String> = ["fgetc", "cond", "cond@GLIBC_2.2.5", "stime@GLIBC_2.2.5", "two", "two@GLIBC_2.2.5", "extra", "gone", "niji_x"].into_iter().map(String::from).collect();
    let skip: BTreeSet<String> = ["niji_x".to_string()].into();
    // A known gap (compat-missing.tsv) is not an error; the same gap unlisted is.
    let known: BTreeSet<(String, String)> = [("cond".to_string(), "GLIBC_2.9".to_string())].into();
    let (errors, checked) = version_set_errors("libc.so.6", &exported, &table, &have, &skip, &known);
    assert_eq!(checked, 8, "{errors:?}");
    assert_eq!(
        errors,
        vec![
            "cond: default cond@@GLIBC_2.3.2 missing".to_string(),
            "dropped: compat dropped@GLIBC_2.2.5 missing".to_string(),
            "extra: extra version extra@GLIBC_2.3 (not in versions.tsv)".to_string(),
            "gone: default gone@@GLIBC_2.2.5 missing".to_string(),
            "norow: exported by libc.so.6 as norow@@GLIBC_2.2.5 but has no libc.so.6 row in versions.tsv".to_string(),
            "stime: gained a default: stime@@GLIBC_2.2.5 exported, versions.tsv has only stime@GLIBC_2.2.5".to_string(),
            "two: compat two@GLIBC_2.2.5 missing".to_string(),
        ]
    );
    // A lost default: the default version exported without `@@`.
    let lost = exported_versions("     1: 0000000000001000    10 FUNC    WEAK   DEFAULT   12 fgetc@GLIBC_2.2.5\n");
    let (errors, _) = version_set_errors("libc.so.6", &lost, &table, &BTreeSet::new(), &BTreeSet::new(), &BTreeSet::new());
    // Compat-only names are compared even when nothing defines them (dropped, stime).
    assert_eq!(
        errors,
        vec![
            "dropped: compat dropped@GLIBC_2.2.5 missing".to_string(),
            "fgetc: lost its default: fgetc@GLIBC_2.2.5 exported, versions.tsv has fgetc@@GLIBC_2.2.5".to_string(),
            "stime: compat stime@GLIBC_2.2.5 missing".to_string(),
        ]
    );
    // The compat-missing.tsv ratchet: a listed version still missing passes; one now exported,
    // a listed default and a name with no row each fail.
    let table = t(&[("cond", "GLIBC_2.2.5", false), ("two", "GLIBC_2.2.5", false), ("fgetc", "GLIBC_2.2.5", true)]);
    let exported = exported_versions("     1: 0000000000001000    10 FUNC    GLOBAL DEFAULT   12 cond@GLIBC_2.2.5\n");
    let pair = |s: &str, v: &str| (s.to_string(), v.to_string());
    let known: BTreeSet<(String, String)> = [pair("two", "GLIBC_2.2.5")].into();
    let (libc_list, libm_list) = (compat_missing_list("libc.so.6").unwrap(), compat_missing_list("libm.so.6").unwrap());
    assert_eq!((libc_list, libm_list), ("spec/abi/compat-missing.tsv", "spec/abi/compat-missing-libm.tsv"));
    assert_eq!(compat_missing_list("libpthread.so.0"), None);
    assert!(stale_compat_missing(libc_list, &exported, &table, &known).is_empty());
    let known: BTreeSet<(String, String)> = [pair("cond", "GLIBC_2.2.5"), pair("fgetc", "GLIBC_2.2.5"), pair("nope", "GLIBC_2.2.5")].into();
    // The message names the library's own list (libm here).
    assert_eq!(
        stale_compat_missing(libm_list, &exported, &table, &known),
        vec![
            "cond@GLIBC_2.2.5: exported, remove it from spec/abi/compat-missing-libm.tsv".to_string(),
            "fgetc@GLIBC_2.2.5: listed in spec/abi/compat-missing-libm.tsv but not a compat version in versions.tsv".to_string(),
            "nope@GLIBC_2.2.5: listed in spec/abi/compat-missing-libm.tsv but not a compat version in versions.tsv".to_string(),
        ]
    );
}

/// The reference table is consistent: no name has both bindings, and `fgetc` is weak.
#[test]
fn reference_scopes_are_consistent() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let scopes = libc_scopes(&root).unwrap();
    assert!(weak_names(&scopes).unwrap().contains("fgetc"));
}

/// The marker is what keeps fast products out of the benchmarks: it must read back exactly
/// the profile written, and anything else (absent, garbled, a half-built set) is unknown.
#[test]
fn built_profile_reads_the_marker() {
    let root = Dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/xtask-profile-test"));
    let live = root.0.join("target/niji");
    fs::create_dir_all(&live).unwrap();
    assert_eq!(built_profile(&root.0), None);
    for (text, want) in [("fast\n", Some(Profile::Fast)), ("release\n", Some(Profile::Release)), ("", None), ("fat\n", None)] {
        fs::write(live.join(".profile"), text).unwrap();
        assert_eq!(built_profile(&root.0), want, "marker {text:?}");
    }
    assert_ne!(Profile::Fast.name(), Profile::Release.name());
}

/// An `ar` archive of `(name, body)` members, as `ar` lays it out (60-byte headers, bodies padded to even).
fn ar_bytes(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = b"!<arch>\n".to_vec();
    for (name, body) in members {
        out.extend(format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 0, 100644, body.len()).bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

/// The product check passes ELF members (the symbol table and long-name members are
/// not objects), and names a zeroed member, a truncated archive and a non-archive.
#[test]
fn archive_check_catches_a_zeroed_member() {
    let elf: &[u8] = b"\x7fELF-object-a";
    let good = ar_bytes(&[("/", &[0, 0, 0, 0]), ("//", b"long/\n"), ("a.o/", elf), ("b.o/", b"\x7fELFxyz")]);
    assert_eq!(archive_elf_errors(&good), Ok(()));
    assert_eq!(archive_elf_errors(&ar_bytes(&[])), Ok(()));
    let zeroed = ar_bytes(&[("a.o/", elf), ("b.o/", &[0u8; 24]), ("c.o/", &[0u8; 8])]);
    let err = archive_elf_errors(&zeroed).unwrap_err();
    assert!(err.contains("2 of 3 members are not ELF") && err.contains("b.o/"), "{err}");
    let cut = &good[..good.len() - 3];
    assert!(archive_elf_errors(cut).unwrap_err().contains("truncated"));
    assert!(archive_elf_errors(&[0u8; 64]).unwrap_err().contains("not an ar archive"));
}

/// A second product lock on a directory waits for the first and gets it
/// once the first is dropped; a product is renamed into place whole.
#[test]
fn product_lock_excludes_and_publish_renames() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = Dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../target/xtask-lock-test-{}", std::process::id())));
    let first = lock_product_dir(&dir.0).unwrap();
    let got = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&got);
    let path = dir.0.clone();
    let waiter = std::thread::spawn(move || {
        let _second = lock_product_dir(&path).unwrap();
        flag.store(true, Ordering::SeqCst);
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!got.load(Ordering::SeqCst), "second lock taken while the first is held");
    drop(first);
    waiter.join().unwrap();
    assert!(got.load(Ordering::SeqCst));

    let dst = dir.0.join("libx.a");
    let tmp = tmp_name(&dst);
    assert_eq!(tmp.file_name().unwrap(), ".libx.a.tmp");
    // An archive is marked before it is published (D-X.164): an empty one is left as it is.
    fs::write(&dst, "old").unwrap();
    fs::write(&tmp, "!<arch>\n").unwrap();
    publish(&tmp, &dst).unwrap();
    assert_eq!(fs::read_to_string(&dst).unwrap(), "!<arch>\n");
    assert!(!tmp.exists());
}

#[test]
fn rust_std_definitions_are_found() {
    // `nm -g -C --defined-only` of an archive, as the unjoined fast libc.a printed it.
    let nm = "\nc-1.core-2.core.3-cgu.0.rcgu.o:\n\
                  0000000000000000 T <core::fmt::Formatter>::pad_integral\n\
                  0000000000000010 T core::str::count::do_count_chars\n\
                  0000000000000020 T <usize as core::fmt::Display>::fmt\n\
                  0000000000000030 W alloc::raw_vec::handle_error\n\
                  0000000000000040 T memcpy\n\
                  0000000000000050 T niji::bytes::copy\n\
                                   U core::panicking::panic\n";
    let found = exported_rust_std(nm);
    assert_eq!(found, ["<core::fmt::Formatter>::pad_integral", "core::str::count::do_count_chars", "<usize as core::fmt::Display>::fmt", "alloc::raw_vec::handle_error"]);
    assert!(exported_rust_std("x.o:\n0000000000000000 T memset\n0000000000000000 W niji_internal_memset\n").is_empty());
    let builtins = "compiler_builtins-1.compiler_builtins.2-cgu.000.rcgu.o:\n0000000000000000 T core::core_arch::x86::xsave::_xgetbv\n";
    assert!(exported_rust_std(builtins).is_empty());
    assert_eq!(exported_rust_std(&format!("{builtins}c-1.o:\n0000000000000000 T core::panicking::panic\n")), ["core::panicking::panic"]);
}

/// Design §1 / D-27.13 (no spec clause: loader start-up internals): over an `objdump -d`
/// listing shaped like ld.so's, the pre-relocation check passes when nothing before the end of
/// the relocation loop reads a relocated word (a later GOT call and taking a slot's address
/// are fine), and fails for a read in a callee reached by a tail jump (unaligned inside the
/// word), a read in the start before the relocator's call, an unfollowable call, and a start
/// whose relocator call is gone (inlined).
#[test]
fn interp_prerelocation_reads_are_refused() {
    let clean = "\n\
            0000000000001000 <niji_machine_ld_entry>:\n    1000:\txor    %ebp,%ebp\n    1002:\tmov    %rsp,%rdi\n\
            \x20   1005:\tlea    -0x100c(%rip),%rsi        # 0 <__ehdr_start>\n    100c:\tcall   1100 <niji_ld_start>\n    1011:\thlt\n\n\
            0000000000001100 <niji_ld_start>:\n    1100:\tpush   %rbp\n    1101:\tlea    0x2f00(%rip),%rsi        # 4008 <ptr>\n\
            \x20   1108:\tcall   1200 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image>\n\
            \x20   110d:\tcall   *0x2eed(%rip)        # 4000 <_GLOBAL_OFFSET_TABLE_+0x18>\n    1113:\tret\n\n\
            0000000000001200 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image>:\n\
            \x20   1200:\tcmpb   $0x0,0x2ef9(%rip)        # 4100 <flag>\n\
            \x20   1207:\tje     1210 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image+0x10>\n\
            \x20   1209:\tnotrack jmp *%rax\n    120b:\taddr32 call 1300 <helper>\n    1210:\tret\n\n\
            0000000000001300 <helper>:\n    1300:\tjmp    1400 <tail>\n\n\
            0000000000001400 <tail>:\n    1400:\tret\n";
    let words: BTreeSet<u64> = [0x4000, 0x4008].into();
    assert_eq!(prerelocation_errors(clean, &words), Ok(()));
    let tail_read = clean.replace("1400:\tret", "1400:\tmov    0x2bfa(%rip),%rax        # 4004 <x>");
    assert!(prerelocation_errors(&tail_read, &words).is_err_and(|e| e.contains("tail 1400") && e.contains("reads a relocated word")));
    let start_read = clean.replace("1100:\tpush   %rbp", "1100:\tcall   *0x2efa(%rip)        # 4000 <_GLOBAL_OFFSET_TABLE_+0x18>");
    assert!(prerelocation_errors(&start_read, &words).is_err_and(|e| e.contains("niji_ld_start 1100")));
    let unfollowable = clean.replace("1300:\tjmp    1400 <tail>", "1300:\tcall   *%rax");
    assert!(prerelocation_errors(&unfollowable, &words).is_err_and(|e| e.contains("cannot follow")));
    let inlined = clean.replace("call   1200 <_RNvNtCs1_13niji_boundary9bootstrap14relocate_image>", "nop");
    assert!(prerelocation_errors(&inlined, &words).is_err_and(|e| e.contains("does not call relocate_image")));
}

#[test]
fn alias_sections_keep_whole_names_at_their_index() {
    // D-X.14 (no spec clause: product build): the in-place aliases go into the section the
    // renamed definition's `Ndx` names, by whole name (`readelf -SW` truncates names at 256
    // bytes) and by header index (index 0, the null section, names nothing).
    let sec = |name: &str| crate::hottext::Shdr { name: name.to_string(), kind: 1, size: 8, align: 16 };
    let long = format!(".text.{}", "y".repeat(300));
    let got = index_names(vec![sec(""), sec(".text.a"), sec(&long), sec(".text.b")]);
    assert_eq!(got.len(), 3);
    assert_eq!(got.get("0"), None);
    assert_eq!(got["1"], ".text.a");
    assert_eq!(got["2"], long);
    assert_eq!(got["3"], ".text.b");
}

/// No spec clause (the product build's inputs): the C objects of a
/// `compiler_builtins` rlib are its members other than rustc's metadata and codegen units, under both
/// namings (Debian's rustc, compiler-rt's sources built by CMake; rustup's, built by the cc crate).
#[test]
fn builtins_c_objects_are_the_rlibs_members_rustc_did_not_write() {
    let listing = "lib.rmeta\nlib.rmeta-link\n\
            compiler_builtins-0a1b2c3d4e5f6071.compiler_builtins.9f8e7d6c5b4a3921-cgu.117.rcgu.o\n\
            x86.c.o\n45c91108d938afe8-divdc3.o\n";
    assert_eq!(builtins_c_members(listing).into_iter().collect::<Vec<_>>(), ["45c91108d938afe8-divdc3.o", "x86.c.o"]);
}

/// No spec clause: a candidate is needed through another needed candidate too
/// (a link pulls in the chain), and one only a dropped candidate refers to is not; a symbol another member
/// already defines pulls in nothing.
#[test]
fn needed_candidates_follow_the_chain_of_references() {
    let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<String>>();
    let mut symbols = BTreeMap::new();
    symbols.insert("rust.o".to_string(), (set(&["entry", "own"]), set(&["first", "own"])));
    symbols.insert("a.c.o".to_string(), (set(&["first"]), set(&["second"])));
    symbols.insert("b.c.o".to_string(), (set(&["second"]), set(&[])));
    symbols.insert("c.c.o".to_string(), (set(&["third", "own"]), set(&["fourth"])));
    symbols.insert("d.c.o".to_string(), (set(&["fourth"]), set(&[])));
    let needed = needed_members(&symbols, &set(&["a.c.o", "b.c.o", "c.c.o", "d.c.o"]));
    assert_eq!(needed.into_iter().collect::<Vec<_>>(), ["a.c.o", "b.c.o"]);
}

/// No spec clause (what the library's whole-archive links take): a toolchain C
/// object with a constructor and state that no member calls (compiler-rt's x86 CPU model, `x86.c.o`) leaves
/// the archive, and so does one whose every name another member defines (a strong copy of a weak builtin); the
/// other C objects stay, needed or not; an archive without one is not touched; and one the
/// library does call is an error naming the member and its start-up section.
#[test]
fn builtins_c_constructor_no_member_needs_leaves_the_archive() {
    let dir = Dir(std::env::temp_dir().join(format!("xtask-builtins-c-{}", std::process::id())));
    let _ = fs::remove_dir_all(&dir.0);
    fs::create_dir_all(&dir.0).unwrap();
    let sources = [
        (
            "rust.o",
            "int needed_fn(int); int entry(int x) { return needed_fn(x); }\n__attribute__((weak)) int dup_fn(int x) { return x; }\n__attribute__((weak)) int part_dup(int x) { return x; }",
        ),
        // The only member referring to x86.c.o's state: once it is out, nothing needs x86.c.o.
        ("dup.c.o", "extern unsigned __cpu_model[4]; int dup_fn(int x) { return x * 2 + (int)__cpu_model[1]; }"),
        // Duplicates part_dup only: part_own is defined nowhere else, so it stays.
        ("partial.c.o", "int part_dup(int x) { return x * 3; } int part_own(int x) { return x - 1; }"),
        ("uses-model.o", "extern unsigned __cpu_model[4]; unsigned model(void) { return __cpu_model[0]; }"),
        ("div.c.o", "int needed_fn(int x) { return x / 3; }"),
        ("unused.c.o", "int unused_fn(int x) { return x + 1; }"),
        ("x86.c.o", "unsigned __cpu_model[4]; unsigned __cpu_features2[3];\n__attribute__((constructor(90))) void __cpu_indicator_init(void) { __cpu_model[0] = 1; }"),
    ];
    for (o, text) in sources {
        let c = dir.0.join(format!("{o}.c"));
        fs::write(&c, text).unwrap();
        assert!(Command::new("cc").args(["-c", "-O2"]).arg(&c).arg("-o").arg(dir.0.join(o)).status().unwrap().success(), "cc {o}");
    }
    let archive = |name: &str, members: &[&str]| {
        let a = dir.0.join(name);
        assert!(Command::new("ar").current_dir(&dir.0).arg("rcs").arg(&a).args(members).status().unwrap().success());
        a
    };
    let listing = |a: &Path| String::from_utf8(Command::new("ar").arg("t").arg(a).output().unwrap().stdout).unwrap();
    let c_members: BTreeSet<String> =
        ["div.c.o", "unused.c.o", "x86.c.o", "dup.c.o", "partial.c.o", "absent.c.o"].iter().map(|s| (*s).to_string()).collect();

    let a = archive("debian.a", &["rust.o", "div.c.o", "dup.c.o", "partial.c.o", "unused.c.o", "x86.c.o"]);
    let dropped = drop_unneeded_builtins_c("ar", &a, &c_members).unwrap_or_else(|e| panic!("a dropped duplicate's references need nothing: {e}"));
    assert_eq!(listing(&a), "rust.o\ndiv.c.o\npartial.c.o\nunused.c.o\n", "a C object duplicating only some of its names stays");
    let nm = String::from_utf8(Command::new("nm").arg("-P").arg(&a).output().unwrap().stdout).unwrap();
    assert!(nm.lines().any(|l| l.starts_with("part_own T")), "the names only a partial duplicate defines stay defined:\n{nm}");
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert_eq!(dropped[0].0, "x86.c.o");
    assert!(dropped[0].1.as_deref().is_some_and(|s| s.starts_with(".init_array")), "{dropped:?}");
    assert_eq!(dropped[1], ("dup.c.o".to_string(), None), "a C object whose every name another member defines leaves");

    let r = archive("rustup.a", &["rust.o", "div.c.o", "unused.c.o"]);
    let before = fs::read(&r).unwrap();
    assert!(drop_unneeded_builtins_c("ar", &r, &c_members).unwrap().is_empty());
    assert_eq!(fs::read(&r).unwrap(), before, "an archive without a C object holding start-up code is not rewritten");

    let n = archive("needs.a", &["rust.o", "uses-model.o", "div.c.o", "x86.c.o"]);
    let err = drop_unneeded_builtins_c("ar", &n, &c_members).unwrap_err();
    assert!(err.contains("x86.c.o") && err.contains(".init_array"), "{err}");
    assert!(listing(&n).contains("x86.c.o"), "a failed check leaves the archive as it was");
}

// no spec clause: libniji's RELRO page bound (D-X.1002), on a crafted RELR table.
#[test]
fn relro_pages_count_the_span_to_the_end_of_dynamic() {
    let secs = |dynamic: u64| {
        format!(
            "  [ 9] .relr.dyn RELR 0000000000000430 000430 000018 08 A 0 0 8\n  [18] .data.rel.ro PROGBITS 0000000000005000 005000 002000 00 WA 0 0 4096\n  [19] .got PROGBITS 0000000000007000 007000 000040 08 WA 0 0 8\n  [20] .dynamic DYNAMIC {dynamic:016x} 007040 000100 10 WA 0 0 8\n  [21] .data PROGBITS 0000000000009000 009000 001000 00 WA 0 0 8\n"
        )
    };
    let mut b = vec![0u8; 0x448];
    // 0x5000, a bitmap naming the 1st and 63rd words after it (0x5008, 0x51f8), then 0x7000.
    for (i, w) in [0x5000u64, 1 | 1 << 1 | 1 << 63, 0x7000].iter().enumerate() {
        b[0x430 + 8 * i..0x438 + 8 * i].copy_from_slice(&w.to_le_bytes());
    }
    // The map from the same sections and targets the relocated-data check reads, against `bound`.
    let pages = |text: String, bound: u64| {
        let secs = sections(&text);
        let map = relro_map(&secs, &dynamic_targets(&secs, &b)?)?;
        relro_pages_errors(&map, bound, RatchetMode::Enforce).map(|w| (map, w))
    };
    let pages = |text: String, bound: u64| pages(text, bound).map(|(map, w)| {
        assert_eq!(w, None, "enforced: no warning");
        map
    });
    assert_eq!(pages(secs(0x7040), 3), Ok(RelroMap { span: 0x2140, pages: 3, written: 2, words: 4 }));
    let e = pages(secs(0x7040), 2);
    assert!(e.as_ref().is_err_and(|e| e.starts_with("RELRO spans 3 pages (0x2140 bytes, 2 written, 4 relocated words), over the bound 2") && e.contains("niji_kernel::strpool")), "{e:?}");
    // `.dynamic` crossing into a page of its own costs that page.
    assert!(pages(secs(0x7f80), 3).is_err_and(|e| e.starts_with("RELRO spans 4 pages")));
    assert_eq!(pages(secs(0x7f80), 4).map(|m| m.pages), Ok(4));
    // Reported (a package build, D-X.1002): the same finding is a warning and the build goes on.
    let secs7 = secs(0x7040);
    let s = sections(&secs7);
    let map = relro_map(&s, &dynamic_targets(&s, &b).unwrap()).unwrap();
    let w = relro_pages_errors(&map, 2, RatchetMode::Report);
    assert!(
        w.as_ref().is_ok_and(|w| w.as_deref().is_some_and(|w| w.starts_with(RATCHET_WARNING) && w.contains("RELRO spans 3 pages (0x2140 bytes, 2 written, 4 relocated words), over the bound 2"))),
        "{w:?}"
    );
    assert_eq!(relro_pages_errors(&map, 3, RatchetMode::Report), Ok(None), "within the bound: no warning");
}

// no spec clause: the RELRO ratchets are enforced unless NIJI_LAYOUT_RATCHETS=report, which the package build
// sets (D-X.1002).
#[test]
fn layout_ratchets_report_only_when_asked() {
    assert_eq!(RatchetMode::parse(None), Ok(RatchetMode::Enforce));
    assert_eq!(RatchetMode::parse(Some("")), Ok(RatchetMode::Enforce));
    assert_eq!(RatchetMode::parse(Some("enforce")), Ok(RatchetMode::Enforce));
    assert_eq!(RatchetMode::parse(Some("report")), Ok(RatchetMode::Report));
    for bad in ["Report", "skip", "Enforce", "report "] {
        assert!(RatchetMode::parse(Some(bad)).is_err_and(|e| e.contains("NIJI_LAYOUT_RATCHETS") && e.contains("want unset, empty, enforce or report")), "{bad}");
    }
    // Every package build reports them: tools/deb/build.sh, which both debian/rules and the snapshot's debs step
    // run, defaults the variable to report (keeping a caller's value) and exports it to `cargo xtask so`.
    let build = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/deb/build.sh")).unwrap();
    let lines: Vec<&str> = build.lines().map(str::trim).collect();
    let default = format!(": \"${{{LAYOUT_RATCHETS_ENV}=report}}\"");
    let (Some(set), Some(export), Some(so)) = (
        lines.iter().position(|l| *l == default),
        lines.iter().position(|l| *l == format!("export {LAYOUT_RATCHETS_ENV}")),
        lines.iter().position(|l| l.contains("cargo xtask so") && !l.starts_with('#')),
    ) else {
        panic!("tools/deb/build.sh does not default and export {LAYOUT_RATCHETS_ENV}=report: a distribution's rustc would fail the package build on a RELRO ratchet")
    };
    assert!(set < so && export < so, "tools/deb/build.sh sets {LAYOUT_RATCHETS_ENV} after it runs `cargo xtask so`");
}

// no spec clause: libniji's RELRO page bound holds for every link of the shipped libc.so.6 (D-X.1002):
// the bound travels in the checks both links run, not beside one of them.
#[test]
fn relro_bound_holds_for_the_shipped_profile_on_every_link() {
    assert_eq!(relro_bound(Profile::Release), Some(LIBC_RELRO_PAGES));
    assert_eq!(relro_bound(Profile::Fast), None);
    let checks = |profile, ratchets| LibcSoChecks {
        rodata1_align: 0,
        compat: Vec::new(),
        have: BTreeSet::new(),
        relro_pages: relro_bound(profile),
        ratchets,
    };
    let map = |pages| RelroMap { span: pages * 4096, pages, written: 1, words: 1 };
    for mode in [RatchetMode::Enforce, RatchetMode::Report] {
        assert_eq!(relro_bound_errors(&map(LIBC_RELRO_PAGES), &checks(Profile::Release, mode)), Ok(None), "{mode:?}");
        assert_eq!(relro_bound_errors(&map(LIBC_RELRO_PAGES + 1), &checks(Profile::Fast, mode)), Ok(None), "{mode:?}");
    }
    let e = relro_bound_errors(&map(LIBC_RELRO_PAGES + 1), &checks(Profile::Release, RatchetMode::Enforce));
    assert!(e.as_ref().is_err_and(|e| e.contains(&format!("over the bound {LIBC_RELRO_PAGES} (LIBC_RELRO_PAGES)"))), "{e:?}");
    // A package build (NIJI_LAYOUT_RATCHETS=report): the same finding, as a warning, and the build goes on.
    let w = relro_bound_errors(&map(LIBC_RELRO_PAGES + 1), &checks(Profile::Release, RatchetMode::Report));
    assert!(
        w.as_ref().is_ok_and(|w| w.as_deref().is_some_and(|w| w.starts_with(RATCHET_WARNING) && w.contains(&format!("over the bound {LIBC_RELRO_PAGES} (LIBC_RELRO_PAGES)")))),
        "{w:?}"
    );
}

// no spec clause: libniji's string-table bound and its ABI allowlist (D-X.1002).
#[test]
fn string_tables_count_relocations_into_rodata() {
    // One member: table `name` with `via_section` relocations naming `.rodata.str`, `via_symbol` naming a
    // symbol defined there, and one naming a function (not counted).
    let obj = |member: &str, name: &str, via_section: usize, via_symbol: usize| {
        let mut t = format!(
            "File: in.a({member})\n\nSection Headers:\n  [Nr] Name Type Address Off Size ES Flg Lk Inf Al\n  [ 1] .rodata.str PROGBITS 0000000000000000 000040 000100 00 A 0 0 1\n  [ 2] {name} PROGBITS 0000000000000000 000140 000100 00 WA 0 0 8\n  [ 3] .text.f PROGBITS 0000000000000000 000240 000010 00 AX 0 0 16\n\nRelocation section '.rela{name}' at offset 0x400 contains {} entries:\n    Offset             Info             Type               Symbol's Value  Symbol's Name + Addend\n",
            via_section + via_symbol + 1
        );
        for i in 0..via_section + via_symbol + 1 {
            let target = if i < via_section { ".rodata.str" } else if i < via_section + via_symbol { "anon.x.0" } else { "f" };
            t.push_str(&format!("{:016x}  0000000100000001 R_X86_64_64            0000000000000000 {target} + {i}\n", 8 * i));
        }
        t.push_str("\nSymbol table '.symtab' contains 3 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     1: 0000000000000000    13 OBJECT  LOCAL  DEFAULT    1 anon.x.0\n     2: 0000000000000000    16 FUNC    LOCAL  DEFAULT    3 f\n\n");
        t
    };
    let text = [obj("a.o", ".data.rel.ro..Lanon.1", 5, 3), obj("b.o", ".data.rel.ro..Lanon.2", 4, 3), obj("c.o", ".data.rel.ro.sys_errlist", 9, 0)].concat();
    assert_eq!(string_table_words(&text), Some(vec![("in.a(a.o)".to_string(), ".data.rel.ro..Lanon.1".to_string(), 8)]), "7 is no table; sys_errlist is ABI");
    // Fails closed: a count under the bound names the bound to lower to; no member counted is an error.
    let e = string_table_errors(&text, 9, RatchetMode::Enforce);
    assert!(e.as_ref().is_err_and(|e| e.starts_with("string tables in RELRO hold 8 relocated words, under the bound 9") && e.contains("LIBC_RELRO_STRING_WORDS in xtask/src/so/checks.rs to 8")), "{e:?}");
    for mode in [RatchetMode::Enforce, RatchetMode::Report] {
        assert!(string_table_errors("readelf: Error: 'libc.a': No such file\n", 0, mode).is_err_and(|e| e.contains("no archive member")), "{mode:?}");
    }
    // A table in d.o whose strings another member (e.o) defines as a global symbol counts; a local one there does not.
    let mut user = "File: in.a(d.o)\n\nSection Headers:\n  [Nr] Name Type Address Off Size ES Flg Lk Inf Al\n  [ 1] .data.rel.ro.t PROGBITS 0000000000000000 000040 000100 00 WA 0 0 8\n\nRelocation section '.rela.data.rel.ro.t' at offset 0x400 contains 8 entries:\n".to_string();
    for i in 0..8 {
        user.push_str(&format!("{:016x}  0000000100000001 R_X86_64_64            0000000000000000 shared.str + {i}\n", 8 * i));
    }
    user.push_str("\nSymbol table '.symtab' contains 2 entries:\n     1: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND shared.str\n\n");
    let owner = "File: in.a(e.o)\n\nSection Headers:\n  [Nr] Name Type Address Off Size ES Flg Lk Inf Al\n  [ 1] .rodata.str PROGBITS 0000000000000000 000040 000100 00 A 0 0 1\n\nSymbol table '.symtab' contains 2 entries:\n     1: 0000000000000000    13 OBJECT  GLOBAL DEFAULT    1 shared.str\n\n";
    assert_eq!(string_table_words(&[user.as_str(), owner].concat()), Some(vec![("in.a(d.o)".to_string(), ".data.rel.ro.t".to_string(), 8)]));
    assert_eq!(string_table_words(&[user.as_str(), &owner.replace("GLOBAL", "LOCAL")].concat()), Some(vec![]));
    for mode in [RatchetMode::Enforce, RatchetMode::Report] {
        assert_eq!(string_table_errors(&text, 8, mode), Ok((8, None)), "{mode:?}");
    }
    let e = string_table_errors(&text, 7, RatchetMode::Enforce);
    assert!(e.as_ref().is_err_and(|e| e.starts_with("string tables in RELRO hold 8 relocated words, over the bound 7") && e.contains("niji_kernel::strpool") && e.ends_with(".data.rel.ro..Lanon.1 (8)")), "{e:?}");
    // Reported (a package build, D-X.1002): over and under the bound, the count and a warning, and the build goes on.
    let w = string_table_errors(&text, 7, RatchetMode::Report);
    assert!(
        w.as_ref().is_ok_and(|(n, w)| *n == 8 && w.as_deref().is_some_and(|w| w.starts_with(RATCHET_WARNING) && w.contains("string tables in RELRO hold 8 relocated words, over the bound 7"))),
        "{w:?}"
    );
    let w = string_table_errors(&text, 9, RatchetMode::Report);
    assert!(
        w.as_ref().is_ok_and(|(n, w)| *n == 8 && w.as_deref().is_some_and(|w| w.starts_with(RATCHET_WARNING) && w.contains("string tables in RELRO hold 8 relocated words, under the bound 9"))),
        "{w:?}"
    );
    // Switch tables: any absolute one fails, whatever its count; a position-relative one (in `.rodata`) passes.
    assert_eq!(switch_table_errors(&text, 0, RatchetMode::Enforce), Ok(None));
    let relative = obj("f.o", ".rodata..Lswitch.table.f.rel", 9, 0);
    assert_eq!(switch_table_errors(&relative, 0, RatchetMode::Enforce), Ok(None));
    let absolute = [text.as_str(), &obj("g.o", ".data.rel.ro..Lswitch.table.g", 1, 0), &relative].concat();
    assert_eq!(switch_table_errors(&absolute, 1, RatchetMode::Enforce), Ok(None));
    let e = switch_table_errors(&absolute, 0, RatchetMode::Enforce);
    assert!(e.as_ref().is_err_and(|e| e.starts_with("1 switch tables in RELRO hold absolute addresses, over the bound 0") && e.contains("strpool::value_of") && e.ends_with("Tables: g")), "{e:?}");
    let e = switch_table_errors(&absolute, 2, RatchetMode::Enforce);
    assert!(e.as_ref().is_err_and(|e| e.contains("under the bound 2: lower LIBC_RELRO_SWITCH_TABLES") && e.ends_with("to 1 (the count may only fall)")), "{e:?}");
    // Reported: the switch-table count off the bound, either way, is a warning and the build goes on.
    for (bound, word) in [(0, "over"), (2, "under")] {
        let w = switch_table_errors(&absolute, bound, RatchetMode::Report);
        assert!(
            w.as_ref().is_ok_and(|w| w.as_deref().is_some_and(|w| w.starts_with(RATCHET_WARNING) && w.contains(&format!("1 switch tables in RELRO hold absolute addresses, {word} the bound {bound}")))),
            "{w:?}"
        );
    }
}

/// no spec clause (tooling): product build child processes pin `LC_ALL=C.UTF-8` and clear inherited locale overrides
/// (`LANG`, `LANGUAGE`, `LC_*`) so host locale variables cannot alter build outputs or cache keys.
#[test]
fn product_build_commands_pin_locale_to_c_utf8() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let cmd = LIBC_BUILD.command(root, &root.join("target/product"), Profile::Fast, None);
    let envs: BTreeMap<String, Option<String>> = cmd
        .get_envs()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned())))
        .collect();
    assert_eq!(envs.get("LC_ALL").and_then(Option::as_deref), Some("C.UTF-8"));
    for k in ["LANG", "LANGUAGE", "LC_COLLATE", "LC_CTYPE", "LC_MESSAGES"] {
        assert_eq!(envs.get(k), Some(&None), "{k} must be removed from product build commands");
    }
    let mut probe = Command::new("sh");
    probe
        .args(["-c", "printf '%s|%s|%s|%s' \"${LC_ALL:-}\" \"${LANG:-}\" \"${LC_COLLATE:-}\" \"${LANGUAGE:-}\""])
        .env("LANG", "de_DE.UTF-8")
        .env("LC_ALL", "de_DE.UTF-8")
        .env("LC_COLLATE", "de_DE.UTF-8")
        .env("LANGUAGE", "de");
    let out = pin_locale(&mut probe).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "C.UTF-8|||");
}
