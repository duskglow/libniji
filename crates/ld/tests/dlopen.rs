//! `dlopen` and `dlerror` under libniji's `ld.so` and `libc.so.6` (phase 14 DL-16a, plan/ph14/dl-16-dlopen.md
//! §1, §3, §4; spec/behaviour/dynlink.md "dlerror texts" and tools/probe/dl/gaps). One C program built
//! against the products checks every behaviour itself and exits with the number of the first check
//! that failed (its text on standard error). Needs `cargo xtask so` and a C compiler (else SKIP).
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use niji_ld::arch::{Arch, Native};
use niji_ld::elf::{dt, pt, Elf};

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The scratch directory, its `ld.so` and `libc.so.6` (named by path: no `DT_SONAME`, as the
/// start-time loader needs), or `None` with the reason printed.
fn setup(name: &str) -> Option<(PathBuf, PathBuf, PathBuf, PathBuf)> {
    if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no system C compiler to build the corpus");
        return None;
    }
    let lib = target().join("niji");
    let ld = lib.join(Native::INTERP);
    if !ld.exists() || !lib.join("libc.so.6").exists() || !lib.join("niji-crt1.o").exists() {
        eprintln!("SKIP: ld.so, libc.so.6 or niji-crt1.o not built (run cargo xtask so)");
        return None;
    }
    let d = target().join(format!("ld-dlopen-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let d = std::fs::canonicalize(d).unwrap();
    let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
    let elf = Elf::parse::<Native>(&so).unwrap();
    let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
    let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has a DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let libc = d.join("libc-dl.so");
    std::fs::write(&libc, &so).unwrap();
    Some((d, ld, libc, lib.join("niji-crt1.o")))
}

/// Build `out` from `src` with `flags` in `d`.
fn cc(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let c = d.join(format!("{out}.c"));
    std::fs::write(&c, src).unwrap();
    let o = d.join(out);
    let r = Command::new("cc").args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(&o).output().unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// The helper objects: a plain one whose constructor counts in the program, one needing a missing
/// object, one with an undefined data reference.
const LIB_OK: &str = "extern int dl_ctor_count;
__attribute__((constructor)) static void c(void) { dl_ctor_count++; }
int dl_ok_fn(void) { return 42; }
";
/// Six variables in sections of their own (placed apart by the test, one PT_LOAD each).
const LIB_MANY: &str = r#"#define V(n) __attribute__((section(".a" #n))) int a##n = n;
V(1) V(2) V(3) V(4) V(5) V(6)
int many_loads(void) { return a1 + a2 + a3 + a4 + a5 + a6; }
"#;
/// A pointer in `.data` (a relative relocation writes that segment) and, by the test's linker script
/// ([`COPY_SCRIPT`]), the string table placed after `.data`: a table the loader reads lying in the
/// writable segment, which the start copies before the relocator runs (a Copy span).
const LIB_COPY: &str = "static int copy_val = 7;\nint *copy_ptr = &copy_val;\nint copy_fn(void) { return *copy_ptr; }\n";
const COPY_SCRIPT: &str = "SECTIONS { .dynstr : { *(.dynstr) } } INSERT AFTER .data;\n";
const LIB_GONE: &str = "extern int gone_fn(void); int needs_gone(void) { return gone_fn(); }\n";
const LIB_UNDEF: &str = "extern int undefined_symbol_xyz; int uses_undef(void) { return undefined_symbol_xyz; }\n";
/// An IFUNC whose resolver writes one byte to fd 99 by a raw `write` (no relocation of its own),
/// and an internal call that makes binding it run the resolver.
const LIB_IFUNC: &str = "static const char mark = 'R';
static int impl(void) { return 7; }
static int (*res(void))(void) {
    long r;
    __asm__ volatile(\"syscall\" : \"=a\"(r) : \"a\"(1L), \"D\"(99L), \"S\"(&mark), \"d\"(1L) : \"rcx\", \"r11\", \"memory\");
    return impl;
}
int ifn(void) __attribute__((ifunc(\"res\")));
int use_ifn(void) { return ifn(); }
";

/// The program: argv[1] is the scratch directory.
const PROG: &str = r#"#include <dlfcn.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
extern int many_loads(void);
extern int copy_fn(void);
int dl_ctor_count;
static char path[4096], want[8192], maps[1 << 16];
static int fail(int n, const char *what, const char *got) {
    fprintf(stderr, "check %d: %s: got [%s]\n", n, what, got ? got : "(null)");
    return n;
}
#define TEXT(n, call, expect) do { void *h_ = (call); const char *e_ = dlerror(); \
    if (h_ || !e_ || strcmp(e_, (expect)) != 0) return fail((n), (expect), e_); \
    if (dlerror() != NULL) return fail((n) + 100, "second dlerror NULL", "text"); } while (0)
static const char *at(const char *dir, const char *name) { snprintf(path, sizeof path, "%s/%s", dir, name); return path; }
static int mapped(const char *needle) {
    int fd = open("/proc/self/maps", O_RDONLY); ssize_t n, t = 0;
    while (fd >= 0 && (n = read(fd, maps + t, sizeof maps - 1 - t)) > 0) t += n;
    if (fd >= 0) close(fd);
    maps[t] = 0;
    return strstr(maps, needle) != NULL;
}
int main(int argc, char **argv) {
    const char *dir = argv[1];
    if (argc < 2) return 99;
    /* s27_1_c_1: the program's handle; no text. */
    void *self = dlopen(NULL, RTLD_NOW);
    if (!self || dlerror() || dlopen("", RTLD_LAZY) != self) return fail(1, "dlopen(NULL) handle", dlerror());
    /* A new object: constructor once, same handle again, l_name its path, NOLOAD hit. */
    void *h = dlopen(at(dir, "libok.so"), RTLD_NOW);
    if (!h) return fail(2, "dlopen libok.so", dlerror());
    if (dl_ctor_count != 1) return fail(3, "constructor ran once", "count");
    if (dlopen(at(dir, "libok.so"), RTLD_LAZY) != h || dl_ctor_count != 1) return fail(4, "re-open: same handle, no constructor", dlerror());
    if (dlopen(at(dir, "libok.so"), RTLD_NOW | RTLD_NOLOAD) != h) return fail(5, "NOLOAD hit", dlerror());
    if (strcmp(((const char *const *)h)[1], path) != 0) return fail(6, "l_name is the path", ((const char *const *)h)[1]);
    if (dlopen(at(dir, "libsym.so"), RTLD_NOW) != h) return fail(7, "symlink: same object", dlerror());
    /* s27_1_c_5: the texts (spec/behaviour/dynlink.md, tools/probe/dl/gaps). */
    snprintf(want, sizeof want, "%s: cannot open shared object file: No such file or directory", at(dir, "missing.so"));
    TEXT(10, dlopen(path, RTLD_NOW), want);
    /* No spec clause (D-27.119; tools/probe/dl/nametoolong rows 1, 2, 8): a too-long name says
     * so, by path (a component past NAME_MAX, a path past PATH_MAX) and as a bare name past
     * NAME_MAX through the search, missing search directories included (check 15); a bare name
     * within NAME_MAX whose search meets a too-long and a missing candidate keeps the miss
     * (check 16: the run path's last directory is too long, rows 16 and 17). */
    static char lp[8192];
    snprintf(lp, sizeof lp, "%s/%0300d.so", dir, 0);
    snprintf(want, sizeof want, "%s: cannot open shared object file: File name too long", lp);
    TEXT(13, dlopen(lp, RTLD_NOW), want);
    int n = snprintf(lp, sizeof lp, "%s/", dir);
    for (int i = 0; i < 2100; i++) n += snprintf(lp + n, sizeof lp - n, "b/");
    snprintf(lp + n, sizeof lp - n, "x.so");
    snprintf(want, sizeof want, "%s: cannot open shared object file: File name too long", lp);
    TEXT(14, dlopen(lp, RTLD_NOW), want);
    snprintf(lp, sizeof lp, "%0300d.so", 0);
    snprintf(want, sizeof want, "%s: cannot open shared object file: File name too long", lp);
    TEXT(15, dlopen(lp, RTLD_NOW), want);
    snprintf(lp, sizeof lp, "%0250d.so", 0);
    snprintf(want, sizeof want, "%s: cannot open shared object file: No such file or directory", lp);
    TEXT(16, dlopen(lp, RTLD_NOW), want);
    snprintf(want, sizeof want, "%s: invalid mode for dlopen(): Invalid argument", at(dir, "libok.so"));
    TEXT(11, dlopen(path, 0), want);
    for (int bit = 0; bit < 32; bit++) {
        int m = (int)(1u << bit);
        if (m & (RTLD_LAZY | RTLD_NOW | RTLD_NOLOAD | RTLD_DEEPBIND | RTLD_GLOBAL | RTLD_NODELETE)) continue;
        TEXT(12, dlopen(at(dir, "libok.so"), RTLD_NOW | m), "invalid mode parameter");
    }
    snprintf(want, sizeof want, "%s: file too short", at(dir, "short.txt"));
    TEXT(13, dlopen(path, RTLD_NOW), want);
    snprintf(want, sizeof want, "%s: invalid ELF header", at(dir, "long.txt"));
    TEXT(14, dlopen(path, RTLD_NOW), want);
    snprintf(want, sizeof want, "%s: cannot read file data: Is a directory", at(dir, "subdir"));
    TEXT(15, dlopen(path, RTLD_NOW), want);
    snprintf(want, sizeof want, "%s: cannot dynamically load position-independent executable", argv[0]);
    TEXT(16, dlopen(argv[0], RTLD_NOW), want);
    snprintf(want, sizeof want, "%s: object file has no dynamic section", at(dir, "nodyn.so"));
    TEXT(17, dlopen(path, RTLD_NOW), want);
    /* A missing dependency: its DT_NEEDED name, and nothing of the attempt stays mapped. */
    TEXT(18, dlopen(at(dir, "libneedsgone.so"), RTLD_NOW), "libGone.so: cannot open shared object file: No such file or directory");
    if (mapped("libneedsgone.so")) return fail(19, "failed object unmapped", "still in /proc/self/maps");
    snprintf(want, sizeof want, "%s: undefined symbol: undefined_symbol_xyz", at(dir, "libundef.so"));
    TEXT(20, dlopen(path, RTLD_NOW), want);
    if (mapped("libundef.so")) return fail(21, "failed object unmapped", "still in /proc/self/maps");
    /* RTLD_NOLOAD of a valid file not loaded, and a success, clear a pending text (tools/probe/dl/gaps, #5127). */
    dlopen(at(dir, "missing.so"), RTLD_NOW);
    if (dlopen(at(dir, "libundef.so"), RTLD_NOW | RTLD_NOLOAD) != NULL || dlerror() != NULL) return fail(22, "NOLOAD miss: NULL, no text", "text");
    /* Under RTLD_NOLOAD a miss with a cause keeps its text (tools/probe/dl/noload N1, N6, N7). */
    snprintf(want, sizeof want, "%s: cannot open shared object file: No such file or directory", at(dir, "missing.so"));
    TEXT(220, dlopen(at(dir, "missing.so"), RTLD_NOW | RTLD_NOLOAD), want);
    snprintf(want, sizeof want, "%s: cannot read file data: Is a directory", at(dir, "subdir"));
    TEXT(221, dlopen(at(dir, "subdir"), RTLD_NOW | RTLD_NOLOAD), want);
    snprintf(want, sizeof want, "%s: invalid ELF header", at(dir, "long.txt"));
    TEXT(222, dlopen(at(dir, "long.txt"), RTLD_NOW | RTLD_NOLOAD), want);
    /* Under RTLD_NOLOAD a fault in the ELF header or the program header table keeps its text; a file
     * refused for anything else is not loaded: NULL, and a pending text cleared (probe K1-K21). */
    static const struct { const char *name, *text; } kinds[] = {
        { "short.txt", "file too short" }, { "class32.so", "wrong ELF class: ELFCLASS32" },
        { "class3.so", "wrong ELF class: ELFCLASS32" }, { "data.so", "ELF file data encoding not little-endian" },
        { "osabi.so", "ELF file OS ABI invalid" }, { "identver.so", "ELF file version ident does not match current one" },
        { "version.so", "ELF file version does not match current one" },
        { "phentsize.so", "ELF file's phentsize not the expected size" },
        { "type.so", "only ET_DYN and ET_EXEC can be loaded" },
        { "machine.so", "cannot open shared object file: No such file or directory" },
        { "phoff.so", "cannot read file data" }, { "ehsize.so", NULL }, { "noptload.so", NULL },
        { "misalign.so", NULL }, { "nodyn.so", NULL }, { "exec.so", NULL }, { "xstack.so", NULL },
    };
    for (int i = 0; i < (int)(sizeof kinds / sizeof kinds[0]); i++) {
        snprintf(want, sizeof want, "%s: %s", at(dir, kinds[i].name), kinds[i].text ? kinds[i].text : "");
        if (kinds[i].text) { TEXT(223 + i, dlopen(path, RTLD_NOW | RTLD_NOLOAD), want); continue; }
        dlopen(at(dir, "missing.so"), RTLD_NOW);
        if (dlopen(at(dir, kinds[i].name), RTLD_NOW | RTLD_NOLOAD) || dlerror()) return fail(223 + i, "NOLOAD, refused past the header: NULL, no text", kinds[i].name);
    }
    dlopen(at(dir, "missing.so"), RTLD_NOW);
    if (dlopen(argv[0], RTLD_NOW | RTLD_NOLOAD) || dlerror()) return fail(240, "NOLOAD of a PIE: NULL, no text", argv[0]);
    /* Under RTLD_NOLOAD a too-long name keeps its text (tools/probe/dl/nametoolong row 6, D-27.119). */
    snprintf(lp, sizeof lp, "%s/%0300d.so", dir, 0);
    snprintf(want, sizeof want, "%s: cannot open shared object file: File name too long", lp);
    TEXT(241, dlopen(lp, RTLD_NOW | RTLD_NOLOAD), want);
    dlopen(at(dir, "missing.so"), RTLD_NOW);
    if (dlopen(at(dir, "libok.so"), RTLD_NOW) != h || dlerror() != NULL) return fail(23, "success clears the text", "text");
    if (!mapped("libok.so")) return fail(24, "loaded object mapped", "absent");
    /* A set that fails runs no IFUNC resolver, whichever order its objects come in (#5125, probe
       P-10); the resolver marks fd 99. Then the IFUNC object alone loads and its resolver runs. */
    int pfd[2]; char b = 0;
    if (pipe(pfd) != 0 || dup2(pfd[1], 99) != 99 || fcntl(pfd[0], F_SETFL, O_NONBLOCK) != 0) return fail(25, "pipe", "failed");
    const char *roots[2] = { "libroot_ui.so", "libroot_iu.so" };
    for (int i = 0; i < 2; i++) {
        void *r = dlopen(at(dir, roots[i]), RTLD_NOW);
        const char *e = dlerror();
        if (r || !e || !strstr(e, "undefined symbol: undefined_symbol_xyz")) return fail(26 + i, "failing set: undefined symbol", e);
    }
    if (read(pfd[0], &b, 1) != -1) return fail(28, "no resolver ran in a failing set", "marked");
    if (!dlopen(at(dir, "libifn.so"), RTLD_NOW) || read(pfd[0], &b, 1) != 1 || b != 'R') return fail(29, "the resolver runs on success", dlerror());
    /* An object of ten PT_LOADs whose dynamic array lies in the last, a dependency of this program: the
       start reads its mapped image, keeping the first eight PT_LOADs from one walk of the headers and
       walking again for the rest (LD-ELF-VIEW-ONCE-2); then opened again by path. */
    if (many_loads() != 21) return fail(30, "ten PT_LOADs: the dependency's data", "sum");
    void *many = dlopen(at(dir, "libmany.so"), RTLD_NOW);
    int (*many_fn)(void) = many ? (int (*)(void))dlsym(many, "many_loads") : 0;
    if (!many_fn || many_fn() != 21) return fail(31, "ten PT_LOADs: opened by path", dlerror());
    /* A dependency whose string table lies in its writable segment: the start copies that segment
       before relocating it, binds through the copy, and dlsym reads the image again. */
    if (copy_fn() != 7) return fail(32, "table in the writable segment: the dependency's data", "value");
    void *copy = dlopen(at(dir, "libcopy.so"), RTLD_NOW);
    int (*copy_f)(void) = copy ? (int (*)(void))dlsym(copy, "copy_fn") : 0;
    if (!copy_f || copy_f() != 7) return fail(33, "table in the writable segment: opened by path", dlerror());
    return 0;
}
"#;

/// s27_1_c_1, s27_1_c_5 (plan/ph14/dl-16-dlopen.md §1, §3, §4; dynlink.md "dlerror texts", the gaps
/// probe; rulings #5125, #5126, #5127): `dlopen(NULL)`, a new object with its constructor run once, the same
/// handle for a second open, an `RTLD_NOLOAD` hit and a symlink, `l_name`; every refusal text with
/// one `dlerror` each, the sweep over every unused mode bit; a failed open (missing dependency,
/// undefined symbol) leaves nothing mapped and runs no IFUNC resolver in either dependency order (s27_1_f_0,
/// probe P-10); `RTLD_NOLOAD` of a valid file not loaded and a success clear a pending text; under
/// `RTLD_NOLOAD` a missing file, a directory and each ELF or program header table fault keep their
/// text, every later refusal gives none (D-27.120); start-time dependencies with more than eight PT_LOADs and with a loader-read table in the writable segment (LD-ELF-VIEW-ONCE).
#[test]
fn s27_1_c_1_dlopen_loads_and_refuses_with_texts() {
    let Some((d, ld, libc, crt1)) = setup("texts") else { return };
    let dir = d.to_str().unwrap();
    cc(&d, "libok.so", LIB_OK, &["-nostdlib", "-fPIC", "-shared"]);
    std::os::unix::fs::symlink(d.join("libok.so"), d.join("libsym.so")).unwrap();
    cc(&d, "libGone.so", "int gone_fn(void) { return 1; }\n", &["-nostdlib", "-fPIC", "-shared"]);
    cc(&d, "libneedsgone.so", LIB_GONE, &["-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed", &format!("-L{dir}"), "-l:libGone.so"]);
    std::fs::remove_file(d.join("libGone.so")).unwrap();
    cc(&d, "libundef.so", LIB_UNDEF, &["-nostdlib", "-fPIC", "-shared"]);
    cc(&d, "libifn.so", LIB_IFUNC, &["-nostdlib", "-fPIC", "-shared"]);
    // Ten PT_LOADs: six one-variable sections placed apart, and the dynamic array after them.
    let starts: Vec<String> = (1..=6).map(|i| format!("-Wl,--section-start=.a{i}={:#x}", i * 0x20_0000)).collect();
    let mut flags: Vec<&str> = vec!["-nostdlib", "-fPIC", "-shared", "-Wl,--section-start=.dynamic=0x1400000"];
    flags.extend(starts.iter().map(String::as_str));
    let many = cc(&d, "libmany.so", LIB_MANY, &flags);
    let loads = Elf::parse::<Native>(&std::fs::read(&many).unwrap()).unwrap().program_headers().filter(|p| p.p_type == pt::LOAD).count();
    assert!(loads > 8, "libmany.so has {loads} PT_LOADs, not more than eight: the linker placed the sections otherwise");
    std::fs::write(d.join("copy.ld"), COPY_SCRIPT).unwrap();
    let script = format!("-Wl,-T,{}", d.join("copy.ld").display());
    let copy = std::fs::read(cc(&d, "libcopy.so", LIB_COPY, &["-nostdlib", "-fPIC", "-shared", &script])).unwrap();
    let copy = Elf::parse::<Native>(&copy).unwrap();
    let strtab = copy.dynamic().unwrap().unwrap().get(dt::STRTAB).unwrap();
    let in_writable = copy.program_headers().any(|p| p.p_type == pt::LOAD && p.flags & 2 != 0 && p.vaddr <= strtab && strtab < p.vaddr + p.filesz);
    assert!(in_writable, "libcopy.so's string table is not in a writable PT_LOAD: the linker placed the sections otherwise");
    let rpath = format!("-Wl,-rpath,{dir}");
    for (root, first, second) in [("libroot_ui.so", "libundef.so", "libifn.so"), ("libroot_iu.so", "libifn.so", "libundef.so")] {
        let (a, b) = (format!("-l:{first}"), format!("-l:{second}"));
        cc(&d, root, "int root_fn(void) { return 0; }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed", &format!("-L{dir}"), &rpath, &a, &b]);
    }
    // Copies of the valid object with one header field changed (tools/probe/dl/noload K2-K19).
    let ok = std::fs::read(d.join("libok.so")).unwrap();
    let elf = Elf::parse::<Native>(&ok).unwrap();
    let (phoff, phnum) = (elf.header().phoff as usize, elf.header().phnum as usize);
    let ph = |b: &[u8], t: u32| (0..phnum).map(|i| phoff + i * 56).filter(move |&o| b[o..o + 4] == t.to_le_bytes()).collect::<Vec<_>>();
    let variant = |name: &str, edit: &dyn Fn(&mut Vec<u8>)| {
        let mut b = ok.clone();
        edit(&mut b);
        std::fs::write(d.join(name), b).unwrap();
    };
    variant("class32.so", &|b| b[4] = 1);
    variant("class3.so", &|b| b[4] = 3);
    variant("data.so", &|b| b[5] = 2);
    variant("osabi.so", &|b| b[7] = 99);
    variant("identver.so", &|b| b[6] = 0);
    variant("version.so", &|b| b[20..24].copy_from_slice(&0u32.to_le_bytes()));
    variant("phentsize.so", &|b| b[54..56].copy_from_slice(&32u16.to_le_bytes()));
    variant("type.so", &|b| b[16..18].copy_from_slice(&1u16.to_le_bytes()));
    variant("exec.so", &|b| b[16..18].copy_from_slice(&2u16.to_le_bytes()));
    variant("machine.so", &|b| b[18..20].copy_from_slice(&183u16.to_le_bytes()));
    variant("phoff.so", &|b| b[32..40].copy_from_slice(&(1u64 << 30).to_le_bytes()));
    variant("ehsize.so", &|b| b[52..54].copy_from_slice(&0u16.to_le_bytes()));
    // No PT_DYNAMIC, no PT_LOAD: those headers retyped to PT_NULL; a PT_LOAD whose address is off by one.
    variant("nodyn.so", &|b| ph(b, pt::DYNAMIC).iter().for_each(|&o| b[o..o + 4].fill(0)));
    variant("noptload.so", &|b| ph(b, pt::LOAD).iter().for_each(|&o| b[o..o + 4].fill(0)));
    variant("misalign.so", &|b| {
        let o = *ph(b, pt::LOAD).iter().find(|&&o| b[o + 8..o + 16] != [0; 8]).expect("a PT_LOAD at a file offset other than 0");
        b[o + 16] = b[o + 16].wrapping_add(1);
    });
    cc(&d, "xstack.so", LIB_OK, &["-nostdlib", "-fPIC", "-shared", "-Wl,-z,execstack"]);
    std::fs::write(d.join("short.txt"), "not an object\n").unwrap();
    std::fs::write(d.join("long.txt"), "x".repeat(4096)).unwrap();
    std::fs::create_dir_all(d.join("subdir")).unwrap();
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    // The program's search: `dir`, a directory that does not exist, then one with a component past
    // NAME_MAX. A bare name past NAME_MAX meets a missing directory on every host (check 15); one
    // within it missing from `dir` meets a too-long candidate after a missing one (check 16; row 17).
    let prog_rpath = format!("-Wl,-rpath,{dir}:{dir}/nodir:{dir}/{}", "a".repeat(303));
    let p = cc(&d, "prog", PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc", &format!("-L{dir}"), "-l:libmany.so", "-l:libcopy.so", &prog_rpath]);
    for (how, mut cmd) in [("kernel-started", Command::new(&p)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&p); c })] {
        use std::os::unix::process::ExitStatusExt;
        let o = cmd.arg(&d).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "{how}: dlopen check {:?} failed; stderr: {err}", o.status.code());
    }
    std::fs::remove_dir_all(&d).ok();
}

/// A statically linked program's `dlopen`: NULL, the text once, then NULL (ruling #5005, D-27.33).
const STATIC_PROG: &str = r#"#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    char want[4200];
    snprintf(want, sizeof want, "%s: shared objects cannot be loaded into a statically linked program", argv[1]);
    void *h = dlopen(argv[1], RTLD_NOW);
    const char *e = dlerror();
    if (h || !e || strcmp(e, want) != 0) { fprintf(stderr, "static dlopen: got [%s]\n", e ? e : "(null)"); return 1; }
    if (dlerror() != NULL) { fprintf(stderr, "static dlopen: second dlerror not NULL\n"); return 2; }
    return 0;
}
"#;

/// s27_1_f_0 (ruling #5005, D-27.33): in a program linked with `libc.a`, `dlopen` of an existing
/// object fails with NULL and its text, `dlerror` gives it once, and nothing crashes.
#[test]
fn s27_1_f_0_static_program_dlopen_fails_with_text() {
    let Some((d, _ld, _libc, crt1)) = setup("static") else { return };
    let liba = target().join("niji/libc.a");
    let lib = cc(&d, "libok.so", LIB_OK, &["-nostdlib", "-fPIC", "-shared"]);
    let p = cc(&d, "sprog", STATIC_PROG, &["-static", "-nostdlib", crt1.to_str().unwrap(), liba.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    let o = Command::new(&p).arg(&lib).output().unwrap();
    assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "static dlopen; stderr: {}", String::from_utf8_lossy(&o.stderr));
    std::fs::remove_dir_all(&d).ok();
}

/// A library with one TLS variable, `INIT` (0: `.tbss` only, `PT_TLS` `p_filesz` 0; else an 8-byte image).
const LIB_TLS_EDGE: &str = "__thread long l_z = INIT;
long l_get(void) { return l_z; }
void l_set(long v) { l_z = v; }
";
/// argv[1]: a library whose `PT_TLS` image is empty, `p_vaddr` outside its segments: opened, its
/// variable reads 0 and holds what is written. argv[2]: the same with an 8-byte image there: refused.
const TLS_EDGE_PROG: &str = r#"#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { fprintf(stderr, "empty image: %s\n", dlerror()); return 1; }
    long (*get)(void) = (long (*)(void))dlsym(h, "l_get");
    void (*set)(long) = (void (*)(long))dlsym(h, "l_set");
    if (!get || !set) { fprintf(stderr, "dlsym: %s\n", dlerror()); return 2; }
    if (get() != 0) return 3;
    set(9);
    if (get() != 9) return 4;
    char want[4200];
    snprintf(want, sizeof want, "%s: malformed ELF object", argv[2]);
    void *bad = dlopen(argv[2], RTLD_NOW);
    const char *e = dlerror();
    if (bad || !e || strcmp(e, want) != 0) { fprintf(stderr, "image outside: [%s]\n", e ? e : "(null)"); return 5; }
    return 0;
}
"#;

/// no spec clause (x86-64 psABI §3.4.6, the ELF gABI: `PT_TLS`'s `p_filesz` bytes at `p_vaddr` are the
/// initialisation image; libniji#30), s27_1_c_1 (an object `dlopen` cannot load fails with its
/// text): a `PT_TLS` with an empty image whose `p_vaddr` lies outside every segment, as Go's linker
/// writes one, is opened with a zero block; an 8-byte image there is refused as malformed.
#[test]
fn s27_1_c_1_dlopen_tls_empty_image_outside_segments() {
    let Some((d, ld, libc, crt1)) = setup("tls-edge") else { return };
    let mut libs = Vec::new();
    for (init, want) in [("0", 0u64), ("7", 8)] {
        let lib = cc(&d, &format!("libedge{init}.so"), LIB_TLS_EDGE, &["-nostdlib", "-fPIC", "-shared", &format!("-DINIT={init}"), ld.to_str().unwrap()]);
        let mut v = std::fs::read(&lib).unwrap();
        let elf = Elf::parse::<Native>(&v).unwrap();
        let (phoff, phnum) = (elf.header().phoff as usize, elf.header().phnum as usize);
        let far = 1u64 << 40;
        assert!(elf.program_headers().filter(|p| p.p_type == niji_ld::elf::pt::LOAD).all(|p| far >= p.vaddr + p.memsz), "a segment reaches {far:#x}");
        assert_eq!(elf.find(niji_ld::elf::pt::TLS).map(|p| p.filesz), Some(want), "libedge{init}.so: p_filesz");
        let t = (0..phnum).map(|i| phoff + i * 56).find(|&o| v[o..o + 4] == 7u32.to_le_bytes()).unwrap();
        for (at, x) in [(8, 0), (16, far), (24, far)] {
            v[t + at..t + at + 8].copy_from_slice(&x.to_le_bytes());
        }
        std::fs::write(&lib, v).unwrap();
        libs.push(lib);
    }
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let p = cc(&d, "tlsedge", TLS_EDGE_PROG, &["-nostdlib", "-fPIE", "-pie", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    let o = Command::new(&p).args(&libs).output().unwrap();
    assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "dlopen TLS check {:?} failed; stderr: {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
    std::fs::remove_dir_all(&d).ok();
}

/// The library every namespace gets a copy of (DL-22): a counter, lookups, a `dlopen` and a call back
/// into the program from inside the namespace, and the C library's addresses as the namespace sees them.
const LIB_COUNT: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
static int counter;
int bump(void) { return ++counter; }
void *lib_sym(const char *s) { return dlsym(RTLD_DEFAULT, s); }
void *lib_open(const char *p) { return dlopen(p, RTLD_NOW); }
void *lib_open_mode(const char *p, int m) { return dlopen(p, m); }
void *lib_malloc(void) { return (void *)&malloc; }
int *lib_errno(void) { return &errno; }
__attribute__((noinline)) int walk(int (*cb)(void)) { int r = cb(); __asm__ volatile("" ::: "memory"); return r + 1; }
"#;

/// The namespace program: argv[1] the scratch directory; argv[2] "shared" when the C library is one
/// per process (libniji, ruling #9393), "own" when each namespace has its own (the reference).
const NS_PROG: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <unwind.h>
#include <link.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
extern ElfW(Dyn) _DYNAMIC[];
int main_only_sym = 5;
static char lib[4096], path[4096], want[8192];
static void *ns1_base;
static int frames_in_ns1;
static int fail(int n, const char *what, const char *got) {
    fprintf(stderr, "check %d: %s: got [%s]\n", n, what, got ? got : "(null)");
    return n;
}
#define TEXT(n, call, expect) do { void *h_ = (call); const char *e_ = dlerror(); \
    if (h_ || !e_ || strcmp(e_, (expect)) != 0) return fail((n), (expect), e_); } while (0)
static Lmid_t lmid(void *h) { Lmid_t l = -9; return h && dlinfo(h, RTLD_DI_LMID, &l) == 0 ? l : -9; }
static int (*bump_of(void *h))(void) { return (int (*)(void))dlsym(h, "bump"); }
static const char *at(const char *dir, const char *name) { snprintf(path, sizeof path, "%s/%s", dir, name); return path; }
/* One frame of the unwinder's walk (libgcc's, as C++ exceptions use it): counts the frames, and
   those whose code is namespace 1's copy. */
static _Unwind_Reason_Code frame(struct _Unwind_Context *c, void *arg) {
    Dl_info di;
    ++*(int *)arg;
    if (dladdr((void *)_Unwind_GetIP(c), &di) && di.dli_fbase == ns1_base) frames_in_ns1++;
    return *(int *)arg < 64 ? _URC_NO_REASON : _URC_END_OF_STACK;
}
int unwind_cb(void) {
    int n = 0;
    _Unwind_Backtrace(frame, &n);
    return n;
}
/* gdb stops here with every namespace loaded. */
__attribute__((noinline)) void ns_stop_here(void) { __asm__ volatile("" ::: "memory"); }
static int listed(struct link_map *m, const char *name, void *base) {
    for (; m; m = m->l_next)
        if (strstr(m->l_name, name) && (!base || (void *)m->l_addr == base)) return 1;
    return 0;
}
int main(int argc, char **argv) {
    if (argc < 3) return 99;
    const char *dir = argv[1];
    int shared = strcmp(argv[2], "shared") == 0;
    snprintf(lib, sizeof lib, "%s/libcount.so", dir);
    /* s27_1_c_2 (probe N-1): two new namespaces and the base one, three copies and counters. */
    void *h1 = dlmopen(LM_ID_NEWLM, lib, RTLD_NOW);
    if (!h1) return fail(1, "dlmopen LM_ID_NEWLM", dlerror());
    void *h2 = dlmopen(LM_ID_NEWLM, lib, RTLD_NOW);
    if (!h2 || h2 == h1) return fail(2, "a second namespace, a second object", dlerror());
    void *h0 = dlopen(lib, RTLD_NOW);
    if (!h0 || h0 == h1 || h0 == h2) return fail(3, "dlopen: the base namespace's own copy", dlerror());
    int (*b1)(void) = bump_of(h1), (*b2)(void) = bump_of(h2), (*b0)(void) = bump_of(h0);
    if (!b1 || !b2 || !b0 || b1 == b2 || b1 == b0 || b2 == b0) return fail(4, "three copies of bump", dlerror());
    b1(); b0(); b0();
    if (b1() != 2 || b2() != 1 || b0() != 3) return fail(5, "counters 2, 1, 3", "shared counter");
    /* s27_1_c_7: RTLD_DI_LMID and RTLD_DI_LINKMAP. */
    if (lmid(h1) != 1 || lmid(h2) != 2 || lmid(h0) != 0) return fail(6, "RTLD_DI_LMID 1, 2, 0", "other ids");
    struct link_map *lm = 0;
    if (dlinfo(h1, RTLD_DI_LINKMAP, &lm) != 0 || (void *)lm != h1) return fail(7, "RTLD_DI_LINKMAP is the handle", dlerror());
    if (dlmopen(1, lib, RTLD_NOW) != h1 || dlmopen(2, lib, RTLD_LAZY) != h2) return fail(8, "dlmopen(lmid, same file): that namespace's handle", dlerror());
    if (dlmopen(LM_ID_BASE, lib, RTLD_NOW) != h0 || dlopen(lib, RTLD_NOW | RTLD_NOLOAD) != h0) return fail(9, "dlmopen(LM_ID_BASE) is dlopen", dlerror());
    if (dlmopen(1, lib, RTLD_NOW | RTLD_NOLOAD) != h1) return fail(10, "RTLD_NOLOAD in namespace 1 finds its copy", dlerror());
    /* A bare name matches a loaded object's DT_SONAME in the namespace asked for only (probed: each
       namespace finds its own copy, namespace 1's loaded first); each find is a reference. */
    void *s2 = dlmopen(2, "libcount.so", RTLD_NOW | RTLD_NOLOAD), *s1 = dlmopen(1, "libcount.so", RTLD_NOW | RTLD_NOLOAD);
    void *s0 = dlopen("libcount.so", RTLD_NOW | RTLD_NOLOAD);
    if (s2 != h2 || s1 != h1 || s0 != h0) return fail(16, "a bare soname finds each namespace's own copy", dlerror());
    dlclose(s2); dlclose(s1); dlclose(s0);
    dlclose(h1); dlclose(h1); dlclose(h2); dlclose(h0); dlclose(h0);
    /* Probe N-2: lookups do not cross namespaces. */
    void *only = dlmopen(1, at(dir, "libonly.so"), RTLD_NOW);
    if (!only || lmid(only) != 1) return fail(11, "a second object in namespace 1", dlerror());
    const char *e;
    if (dlsym(RTLD_DEFAULT, "only_fn") || !(e = dlerror()) || !strstr(e, ": undefined symbol: only_fn")) return fail(12, "RTLD_DEFAULT from the program misses namespace 1", e);
    snprintf(want, sizeof want, "%s: undefined symbol: main_only_sym", lib);
    if (dlsym(h1, "main_only_sym") || !(e = dlerror()) || strcmp(e, want) != 0) return fail(13, want, e);
    void *(*ls)(const char *) = (void *(*)(const char *))dlsym(h1, "lib_sym");
    if (!ls || ls("main_only_sym") || ls("bump") != (void *)b1 || !ls("malloc")) return fail(14, "RTLD_DEFAULT in namespace 1: its root and the C library, not the program", "");
    if (dlsym(only, "bump")) return fail(15, "a handle's lookup stays in its dependencies", "found");
    /* Probe N-7: a later object binds to namespace 1's root (opened RTLD_LOCAL), never across. */
    snprintf(want, sizeof want, "%s: undefined symbol: bump", at(dir, "libuse.so"));
    TEXT(16, dlopen(path, RTLD_NOW), want);
    void *u = dlmopen(1, path, RTLD_NOW);
    int (*ub)(void) = u ? (int (*)(void))dlsym(u, "use_bump") : 0;
    if (!ub) return fail(17, "dlmopen(1, u) binds u to namespace 1's root", dlerror());
    int k = b1();
    if (ub() != k + 1) return fail(18, "u's bump is namespace 1's copy", "another copy");
    dlerror();
    /* Probe N-6, N-7: refusals and their texts. */
    snprintf(want, sizeof want, "%s: invalid target namespace in dlmopen(): Invalid argument", lib);
    TEXT(20, dlmopen(99, lib, RTLD_NOW), want);
    TEXT(21, dlmopen(-5, lib, RTLD_NOW), want);
    TEXT(22, dlmopen(LM_ID_NEWLM, lib, RTLD_NOW | RTLD_GLOBAL), "invalid mode: Invalid argument");
    TEXT(23, dlmopen(LM_ID_NEWLM, NULL, RTLD_NOW), "invalid namespace: Invalid argument");
    snprintf(want, sizeof want, "%s: invalid mode for dlopen(): Invalid argument", lib);
    TEXT(24, dlmopen(LM_ID_NEWLM, lib, 0), want);
    if (dlmopen(LM_ID_NEWLM, lib, RTLD_NOW | RTLD_NOLOAD) || dlerror()) return fail(25, "LM_ID_NEWLM | RTLD_NOLOAD: NULL, no text", "");
    TEXT(26, dlmopen(1, lib, RTLD_NOW | RTLD_GLOBAL), "invalid mode: Invalid argument");
    TEXT(27, dlmopen(1, at(dir, "libother.so"), RTLD_NOW | RTLD_GLOBAL), "invalid mode: Invalid argument");
    /* Probe N-12: the vDSO's name is answered in namespace 0 only; another searches for a file. */
    if (dlmopen(1, "linux-vdso.so.1", RTLD_NOW | RTLD_NOLOAD)) return fail(28, "RTLD_NOLOAD of the vDSO's name in namespace 1: NULL", "a handle");
    dlerror();
    TEXT(29, dlmopen(1, "linux-vdso.so.1", RTLD_NOW), "linux-vdso.so.1: cannot open shared object file: No such file or directory");
    /* Probe N-11: dlopen from code in namespace 1 loads into namespace 1. */
    void *(*lo)(const char *) = (void *(*)(const char *))dlsym(h1, "lib_open");
    void *x = lo ? lo(at(dir, "libother.so")) : 0;
    if (!x || lmid(x) != 1) return fail(30, "dlopen from namespace 1 loads into it", dlerror());
    if (dlopen(path, RTLD_NOW | RTLD_NOLOAD)) return fail(31, "the base namespace does not see it", "found");
    dlerror();
    if (shared) {
        /* libniji (design 11a item 2): RTLD_GLOBAL into a namespace other than 0 is refused by
           dlopen from code in it as by dlmopen, and nothing is loaded. */
        void *(*lom)(const char *, int) = (void *(*)(const char *, int))dlsym(h1, "lib_open_mode");
        if (!lom) return fail(33, "lib_open_mode", dlerror());
        TEXT(33, lom(at(dir, "libonly2.so"), RTLD_NOW | RTLD_GLOBAL), "invalid mode: Invalid argument");
        TEXT(34, lom(at(dir, "libother.so"), RTLD_NOW | RTLD_GLOBAL | RTLD_NOLOAD), "invalid mode: Invalid argument");
        if (dlmopen(1, at(dir, "libonly2.so"), RTLD_NOW | RTLD_NOLOAD) || dlsym(lom(at(dir, "libother.so"), RTLD_NOW | RTLD_NOLOAD), "other_fn") == 0)
            return fail(35, "the refused loads changed nothing", dlerror());
        dlerror();
    }
    /* Ruling #9393: one C library per process (libniji); the reference gives each namespace its own. */
    void *(*lm_)(void) = (void *(*)(void))dlsym(h1, "lib_malloc");
    int *(*le)(void) = (int *(*)(void))dlsym(h1, "lib_errno");
    if (!lm_ || !le || ((lm_() == (void *)&malloc && le() == &errno) != shared)) return fail(32, shared ? "one C library: same malloc and errno" : "own C library", "");
    /* Probe N-3: by address, from the program, and unwinding through namespace 1. */
    Dl_info di, d0;
    if (!dladdr((void *)b1, &di) || strcmp(di.dli_fname, lib) != 0 || !di.dli_sname || strcmp(di.dli_sname, "bump") != 0) return fail(40, "dladdr in namespace 1", di.dli_fname);
    ns1_base = di.dli_fbase;
    if (!dladdr((void *)b0, &d0) || d0.dli_fbase == ns1_base) return fail(41, "two copies, two bases", "");
    struct dl_find_object fo;
    if (_dl_find_object((void *)b1, &fo) != 0 || fo.dlfo_link_map != h1 || !fo.dlfo_eh_frame) return fail(42, "_dl_find_object in namespace 1", "");
    int (*walk)(int (*)(void)) = (int (*)(int (*)(void)))dlsym(h1, "walk");
    int frames = walk ? walk(unwind_cb) - 1 : 0;
    /* unwind_cb, walk (namespace 1), main, and the start's frames below it. */
    if (frames < 4 || frames_in_ns1 != 1) {
        snprintf(want, sizeof want, "%d frames, %d in namespace 1", frames, frames_in_ns1);
        return fail(43, "unwinding through namespace 1", want);
    }
    /* Probe N-9: _r_debug (DT_DEBUG) leads by r_next to namespace 1 then 2; ld.so in each list. */
    struct r_debug_extended *r = 0;
    for (ElfW(Dyn) *d = _DYNAMIC; d->d_tag != DT_NULL; d++)
        if (d->d_tag == DT_DEBUG) r = (struct r_debug_extended *)d->d_un.d_ptr;
    if (!r || r->base.r_version != 2 || !r->r_next || !r->r_next->r_next) return fail(50, "r_version 2 and two r_next", "");
    struct r_debug_extended *r1 = r->r_next, *r2 = r1->r_next;
    if (r1->base.r_brk != r->base.r_brk || r1->base.r_ldbase != r->base.r_ldbase || r1->base.r_state != RT_CONSISTENT) return fail(51, "namespace 1: same r_brk and r_ldbase, consistent", "");
    if (r1->base.r_map != h1 || !listed(r1->base.r_map, "libonly.so", 0) || !listed(r1->base.r_map, "ld-linux", 0)) return fail(52, "namespace 1's list: its root, its objects, ld.so", "");
    if (listed(r->base.r_map, "libonly.so", 0) || !listed(r->base.r_map, "libcount.so", d0.dli_fbase)) return fail(53, "namespace 0's list: its own copy only", "");
    if (r2->base.r_map != h2 || listed(r2->base.r_map, "libonly.so", 0)) return fail(54, "namespace 2's list", "");
    if (shared) {
        /* One C library (ruling #9393): each namespace's list ends with its link map, then ld.so's. */
        Dl_info dc;
        struct link_map *t = r1->base.r_map;
        while (t && t->l_next) t = t->l_next;
        if (!dladdr((void *)&malloc, &dc) || !t || !strstr(t->l_name, "ld-linux") || !t->l_prev || (void *)t->l_prev->l_addr != dc.dli_fbase)
            return fail(55, "namespace 1's list ends with the C library, then ld.so", t ? t->l_name : "");
    }
    ns_stop_here();
    /* Probe N-5: the lowest free id is reused. */
    if (dlclose(h2) != 0) return fail(60, "dlclose namespace 2's last object", dlerror());
    if (r2->base.r_map) return fail(61, "an emptied namespace's r_map is NULL", "");
    void *h3 = dlmopen(LM_ID_NEWLM, lib, RTLD_NOW);
    if (!h3 || lmid(h3) != 2 || !bump_of(h3) || bump_of(h3)() != 1) return fail(62, "LM_ID_NEWLM reuses id 2 with a fresh copy", dlerror());
    if (r1->r_next != r2 || r2->base.r_map != h3) return fail(63, "the reused namespace keeps its r_debug", "");
    return 0;
}
"#;

/// s27_1_c_2, s27_1_c_7 (DL-22, plan/ph14/design.md §11a, probe tools/probe/dl/namespaces N-1..N-12,
/// ruling #9393): two `LM_ID_NEWLM` copies and a `dlopen` of one library keep three counters and
/// report namespaces 1, 2 and 0; `dlmopen` into an existing namespace or `LM_ID_BASE` returns that
/// namespace's handle, and a bare `DT_SONAME` (`RTLD_NOLOAD`) each namespace's own copy; lookups never cross namespaces (both directions, `RTLD_DEFAULT` inside one,
/// a later object's relocations binding to the namespace's root);
/// the refusal texts (`RTLD_GLOBAL` from `dlopen` inside a namespace too); the vDSO's name answered in
/// namespace 0 only; `dlopen` from inside a namespace loads into it; one C library serves every
/// namespace; `dladdr`, `_dl_find_object` and libgcc's unwinder work through a namespace's object;
/// `_r_debug`'s `r_next` lists each namespace; an emptied namespace's id is reused, lowest first.
/// With gdb installed, `info sharedlibrary` lists every namespace's copy through `r_next`.
#[test]
fn s27_1_c_2_dlmopen_namespaces() {
    let Some((d, ld, libc, crt1)) = setup("namespaces") else { return };
    let dir = d.to_str().unwrap();
    let shared = ["-fPIC", "-shared", "-nostdlib"];
    cc(&d, "libcount.so", LIB_COUNT, &[&shared[..], &["-fasynchronous-unwind-tables", "-Wl,-soname,libcount.so", libc.to_str().unwrap()]].concat());
    cc(&d, "libonly.so", "int only_fn(void) { return 1; }\n", &shared);
    cc(&d, "libother.so", "int other_fn(void) { return 2; }\n", &shared);
    cc(&d, "libonly2.so", "int only2_fn(void) { return 3; }\n", &shared);
    cc(&d, "libuse.so", "extern int bump(void);\nint use_bump(void) { return bump(); }\n", &shared);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    // libgcc's unwinder linked in (libgcc_eh): it finds frames through `_dl_find_object`.
    let p = cc(&d, "nsprog", NS_PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc_eh", "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    let o = Command::new(&p).args([dir, "shared"]).output().unwrap();
    assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "namespace check {:?} failed; stderr: {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
    if !Command::new("gdb").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no gdb for the r_next listing");
    } else {
        let o = Command::new("gdb")
            .args(["-nx", "-batch", "-ex", "set debuginfod enabled off", "-ex", "break ns_stop_here", "-ex", "run", "-ex", "info sharedlibrary", "-ex", "kill", "--args"])
            .arg(&p)
            .args([dir, "shared"])
            .output()
            .unwrap();
        let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if out.contains("ptrace: Operation not permitted") || out.contains("Couldn't get registers") {
            eprintln!("SKIP: ptrace is not permitted here");
        } else {
            assert!(out.contains("Breakpoint 1, "), "gdb did not stop:\n{out}");
            // Namespaces 0, 1 and 2 each have their copy (gdb walks r_next).
            let copies = out.lines().filter(|l| l.contains(&format!("{dir}/libcount.so"))).count();
            assert!(copies >= 3 && out.lines().any(|l| l.contains(&format!("{dir}/libonly.so"))), "gdb lists {copies} copies of libcount.so:\n{out}");
        }
    }
    std::fs::remove_dir_all(&d).ok();
}

/// Lazy binding's object: `answer` needs nothing; the other functions call through `JUMP_SLOT`s that
/// no object defines when it is opened (`not_defined_anywhere`, `vec_args`, `ymm_args`, `zmm_args`,
/// `raced`) or ever (`really_missing`). `picked`, its own IFUNC called through its PLT, is bound at
/// load, after its resolver runs, among those unresolved slots.
const LIB_LAZY: &str = r#"#include <immintrin.h>
extern int not_defined_anywhere(int);
extern int really_missing(int);
extern double vec_args(double, double, double, double, double, double, double, double, long, long, long, long, long, long, long);
extern int raced(int);
__attribute__((target("avx"))) extern double ymm_args(__m256d, __m256d);
__attribute__((target("avx512f"))) extern double zmm_args(__m512d, __m512d);
int answer(void) { return 42; }
int use_it(int x) { return not_defined_anywhere(x); }
int use_missing(int x) { return really_missing(x); }
double use_vec(void) { return vec_args(1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384); }
__attribute__((target("avx"))) double use_ymm(void) { return ymm_args(_mm256_set_pd(1, 2, 4, 8), _mm256_set_pd(16, 32, 64, 128)); }
__attribute__((target("avx512f"))) double use_zmm(void) {
    return zmm_args(_mm512_set_pd(1, 2, 4, 8, 16, 32, 64, 128), _mm512_set_pd(256, 512, 1024, 2048, 4096, 8192, 16384, 32768));
}
int use_raced(int x) { return raced(x); }
static int picked_impl(int x) { return x + 40; }
static void *picked_resolve(void) { return (void *)picked_impl; }
int picked(int) __attribute__((ifunc("picked_resolve")));
int use_picked(int x) { return picked(x); }
"#;
/// The definitions, opened later `RTLD_GLOBAL`. `vec_args`, `ymm_args` and `zmm_args` are IFUNCs whose
/// resolvers clear every vector register (`vzeroall` with AVX, else `pxor`; `zmm_args`'s also every
/// `zmm` argument register whole) inside the lazy binding entry.
const LIB_LAZY_DEFS: &str = r#"#include <immintrin.h>
int not_defined_anywhere(int x) { return x + 1000; }
int raced(int x) { return x * 3; }
static void clobber(void) {
    unsigned a, b, c, d;
    __asm__ volatile("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(1), "c"(0));
    if ((c >> 27 & 1) && (c >> 28 & 1)) __asm__ volatile("vzeroall" ::: "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7", "xmm8", "xmm9", "xmm10", "xmm11", "xmm12", "xmm13", "xmm14", "xmm15");
    else __asm__ volatile("pxor %%xmm0,%%xmm0; pxor %%xmm1,%%xmm1; pxor %%xmm2,%%xmm2; pxor %%xmm3,%%xmm3; pxor %%xmm4,%%xmm4; pxor %%xmm5,%%xmm5; pxor %%xmm6,%%xmm6; pxor %%xmm7,%%xmm7" ::: "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7");
}
static double vec_impl(double a, double b, double c, double d, double e, double f, double g, double h, long i, long j, long k, long l, long m, long n, long o) {
    return a + b + c + d + e + f + g + h + (double)(i + j + k + l + m + n + o);
}
static void *vec_resolve(void) { clobber(); return (void *)vec_impl; }
double vec_args(double, double, double, double, double, double, double, double, long, long, long, long, long, long, long) __attribute__((ifunc("vec_resolve")));
__attribute__((target("avx"))) static double ymm_impl(__m256d x, __m256d y) {
    double o[4];
    _mm256_storeu_pd(o, _mm256_add_pd(x, y));
    return o[0] + o[1] + o[2] + o[3];
}
static void *ymm_resolve(void) { clobber(); return (void *)ymm_impl; }
__attribute__((target("avx"))) double ymm_args(__m256d, __m256d) __attribute__((ifunc("ymm_resolve")));
__attribute__((target("avx512f"))) static double zmm_impl(__m512d x, __m512d y) {
    double o[8];
    _mm512_storeu_pd(o, _mm512_add_pd(x, y));
    return o[0] + o[1] + o[2] + o[3] + o[4] + o[5] + o[6] + o[7];
}
static void *zmm_resolve(void) {
    clobber();
    __asm__ volatile("vpxord %%zmm0,%%zmm0,%%zmm0; vpxord %%zmm1,%%zmm1,%%zmm1; vpxord %%zmm2,%%zmm2,%%zmm2; vpxord %%zmm3,%%zmm3,%%zmm3; vpxord %%zmm4,%%zmm4,%%zmm4; vpxord %%zmm5,%%zmm5,%%zmm5; vpxord %%zmm6,%%zmm6,%%zmm6; vpxord %%zmm7,%%zmm7,%%zmm7" ::: "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7");
    return (void *)zmm_impl;
}
__attribute__((target("avx512f"))) double zmm_args(__m512d, __m512d) __attribute__((ifunc("zmm_resolve")));
"#;
/// argv[1]: the directory, argv[2]: the case; exits with the number of the first failed check.
const LAZY_PROG: &str = r#"#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
static char path[4096];
static const char *at(const char *dir, const char *f) { snprintf(path, sizeof path, "%s/%s", dir, f); return path; }
static int fail(int n, const char *what) { const char *e = dlerror(); fprintf(stderr, "%s: %s\n", what, e ? e : "(no text)"); return n; }
static int (*raced_fn)(int);
static volatile int go;
static void *racer(void *arg) { while (!go) {} return (void *)(long)raced_fn((int)(long)arg); }
static int avx(void) { unsigned a, b, c, d; __asm__ volatile("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(1), "c"(0)); return (c >> 27 & 1) && (c >> 28 & 1); }
/* AVX512F, with the OS saving opmask, ZMM_Hi256 and Hi16_ZMM (XCR0 bits 5-7) besides SSE and AVX. */
static int avx512(void) {
    unsigned a, b, c, d, hi;
    if (!avx()) return 0;
    __asm__ volatile("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(7), "c"(0));
    if (!(b >> 16 & 1)) return 0;
    __asm__ volatile("xgetbv" : "=a"(a), "=d"(hi) : "c"(0));
    return (a & 0xe6) == 0xe6;
}
/* What atexit registers through (atexit itself is in the static part this link leaves out). */
extern int __cxa_atexit(void (*)(void *), void *, void *);
static void at_exit(void *arg) { (void)arg; fputs("exit handler ran\n", stderr); }
int main(int argc, char **argv) {
    if (argc < 3) return 99;
    const char *dir = argv[1], *c = argv[2];
    char want[4300];
    if (!strcmp(c, "now")) {
        snprintf(want, sizeof want, "%s: undefined symbol: ", at(dir, "liblazy.so"));
        if (dlopen(path, RTLD_NOW | RTLD_GLOBAL)) return 1;
        const char *e = dlerror();
        if (!e || strncmp(e, want, strlen(want))) { fprintf(stderr, "RTLD_NOW: %s\n", e ? e : "(none)"); return 2; }
        static const char *const nows[] = {"libnow.so", "libnow-flags1.so", "libnow-flags.so", "libnow-bindnow.so"};
        for (int k = 0; k < 4; k++) {
            snprintf(want, sizeof want, "%s: undefined symbol: ", at(dir, nows[k]));
            if (dlopen(path, RTLD_LAZY | RTLD_GLOBAL)) { fprintf(stderr, "%s: loaded lazily\n", nows[k]); return 3; }
            e = dlerror();
            if (!e || strncmp(e, want, strlen(want))) { fprintf(stderr, "%s: %s\n", nows[k], e ? e : "(none)"); return 4; }
        }
        if (!dlopen(at(dir, "libnow-none.so"), RTLD_LAZY)) { fprintf(stderr, "libnow-none.so: %s\n", dlerror()); return 5; }
        return 0;
    }
    if (!strcmp(c, "bindnow")) return dlopen(at(dir, "liblazy.so"), RTLD_LAZY) ? 1 : 0;
    const char *lazy = strcmp(c, "ibt") ? "liblazy.so" : "libibt.so";
    void *h = dlopen(at(dir, lazy), RTLD_LAZY | RTLD_GLOBAL);
    if (!h) return fail(10, "lazy dlopen");
    int (*answer)(void) = (int (*)(void))dlsym(h, "answer");
    if (!answer || answer() != 42) return fail(11, "answer");
    int (*use_picked)(int) = (int (*)(int))dlsym(h, "use_picked");
    if (!use_picked || use_picked(2) != 42) return fail(24, "use_picked");
    if (!strcmp(c, "missing")) {
        int (*use_missing)(int) = (int (*)(int))dlsym(h, "use_missing");
        /* The end is immediate: no exit handler runs and buffered output stays unwritten (probed). */
        if (__cxa_atexit(at_exit, 0, 0)) return 21;
        printf("buffered output\n");
        use_missing(1);
        return 12;
    }
    /* Opening it again with RTLD_NOW succeeds while `really_missing` is still unresolved (probed). */
    if (!dlopen(at(dir, lazy), RTLD_NOW)) return fail(22, "RTLD_NOW again");
    void *d = dlopen(at(dir, "liblazydefs.so"), RTLD_LAZY | RTLD_GLOBAL);
    if (!d) return fail(13, "definitions");
    int (*use_it)(int) = (int (*)(int))dlsym(h, "use_it");
    if (use_it(5) != 1005 || use_it(6) != 1006) return fail(14, "use_it");
    if (!strcmp(c, "ibt")) return 0;
    double (*use_vec)(void) = (double (*)(void))dlsym(h, "use_vec");
    if (use_vec() != 32767.0) { fprintf(stderr, "use_vec %f\n", use_vec()); return 15; }
    if (avx()) {
        double (*use_ymm)(void) = (double (*)(void))dlsym(h, "use_ymm");
        double v = use_ymm();
        if (v != 255.0) { fprintf(stderr, "use_ymm %f\n", v); return 16; }
    } else {
        fprintf(stderr, "SKIP ymm arguments: no AVX\n");
    }
    if (avx512()) {
        double (*use_zmm)(void) = (double (*)(void))dlsym(h, "use_zmm");
        double v = use_zmm();
        if (v != 65535.0) { fprintf(stderr, "use_zmm %f\n", v); return 23; }
    } else {
        fprintf(stderr, "SKIP zmm arguments: no AVX512F or the OS does not save its state\n");
    }
    raced_fn = (int (*)(int))dlsym(h, "use_raced");
    pthread_t t[8];
    for (long i = 0; i < 8; i++) if (pthread_create(&t[i], 0, racer, (void *)i)) return 17;
    go = 1;
    for (long i = 0; i < 8; i++) { void *r; pthread_join(t[i], &r); if ((long)r != 3 * i) return 18; }
    if (dlclose(d)) return fail(19, "dlclose");
    if (use_it(7) != 1007) return 20;
    return 0;
}
"#;

/// A copy at `dst` of the `-z now` object `src` that keeps one of its "bind now" markers: `flags1`
/// (`DF_1_NOW` in `DT_FLAGS_1` only), `flags` (`DF_BIND_NOW` in `DT_FLAGS` only), `bindnow`
/// (`DT_FLAGS` rewritten as a `DT_BIND_NOW` entry, `DF_1_NOW` cleared) or `none` (both flags cleared).
/// The link editor sets both flags for `-z now`, so each marker alone needs an object written this way.
fn now_marker_only(src: &Path, dst: &Path, keep: &str) {
    use niji_ld::dlopen::{DF_1_NOW, DF_BIND_NOW, DT_BIND_NOW, DT_FLAGS_1};
    let mut so = std::fs::read(src).unwrap();
    let dynph = Elf::parse::<Native>(&so).unwrap().find(pt::DYNAMIC).unwrap();
    let (off, len) = (usize::try_from(dynph.offset).unwrap(), usize::try_from(dynph.filesz).unwrap());
    let mut seen = (false, false);
    for o in (off..off + len).step_by(16) {
        let word = |s: &[u8], at: usize| u64::from_le_bytes(s[at..at + 8].try_into().unwrap());
        let (tag, val) = (word(&so, o), word(&so, o + 8));
        let (tag, val) = match tag {
            dt::FLAGS => {
                assert_ne!(val & DF_BIND_NOW, 0, "{}: -z now sets DF_BIND_NOW", src.display());
                seen.0 = true;
                match keep {
                    "flags" => (tag, val),
                    "bindnow" => (DT_BIND_NOW, 0),
                    _ => (tag, val & !DF_BIND_NOW),
                }
            }
            DT_FLAGS_1 => {
                assert_ne!(val & DF_1_NOW, 0, "{}: -z now sets DF_1_NOW", src.display());
                seen.1 = true;
                (tag, if keep == "flags1" { val } else { val & !DF_1_NOW })
            }
            _ => continue,
        };
        so[o..o + 8].copy_from_slice(&tag.to_le_bytes());
        so[o + 8..o + 16].copy_from_slice(&val.to_le_bytes());
    }
    assert_eq!(seen, (true, true), "{}: DT_FLAGS and DT_FLAGS_1", src.display());
    std::fs::write(dst, &so).unwrap();
}

/// s27_1_c_1_2 (`RTLD_LAZY`: functions bound at their first call; libniji#36): an object opened
/// `RTLD_LAZY` whose `JUMP_SLOT`s name functions no object defines yet loads, with its slot bound to
/// its own IFUNC bound at load among them; a later `RTLD_GLOBAL`
/// object's definitions are reached at the first call with every integer, `xmm`, `ymm` and `zmm`
/// argument intact across an IFUNC resolver that clears the vector registers; eight threads racing a
/// first call all reach the definition; `dlclose` of the definer keeps it while the caller stays; a
/// `-z ibtplt` object (second PLT) binds the same way; opening it again with `RTLD_NOW` succeeds
/// while a slot is unresolved. A call that still finds no definition ends the process with the
/// reference's text and 127, running no exit handler and writing no buffered output (each probed).
/// `RTLD_NOW` on a first open, an object with any one of
/// `DF_1_NOW`, `DF_BIND_NOW` or `DT_BIND_NOW` (each fails at load on the reference too; probed) and
/// `LD_BIND_NOW=1` still fail at load.
#[test]
fn s27_1_c_1_2_rtld_lazy_binds_missing_functions_when_first_called() {
    let Some((d, ld, libc, crt1)) = setup("lazy") else { return };
    let so = |out: &str, src: &str, extra: &[&str]| {
        let mut f = vec!["-nostdlib", "-fPIC", "-shared", "-O1"];
        f.extend_from_slice(extra);
        cc(&d, out, src, &f)
    };
    so("liblazy.so", LIB_LAZY, &["-Wl,-z,lazy"]);
    // `-z norelro`: `-z now` alone puts `.got.plt` inside `PT_GNU_RELRO`, which also keeps a slot from
    // waiting for its first call; without it the markers alone decide (the `none` copy loads lazily).
    let now = so("libnow.so", LIB_LAZY, &["-Wl,-z,now", "-Wl,-z,norelro"]);
    for keep in ["flags1", "flags", "bindnow", "none"] {
        now_marker_only(&now, &d.join(format!("libnow-{keep}.so")), keep);
    }
    so("libibt.so", LIB_LAZY, &["-Wl,-z,lazy", "-fcf-protection=full", "-Wl,-z,ibtplt"]);
    so("liblazydefs.so", LIB_LAZY_DEFS, &[]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let p = cc(&d, "lazyprog", LAZY_PROG, &["-nostdlib", "-fPIE", "-pie", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    let run = |case: &str, env: Option<(&str, &str)>| {
        let mut cmd = Command::new(&p);
        cmd.arg(&d).arg(case).env_remove("LD_BIND_NOW");
        if let Some((k, v)) = env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    };
    for (case, env) in [("main", None), ("ibt", None), ("now", None), ("bindnow", Some(("LD_BIND_NOW", "1")))] {
        let o = run(case, env);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "case {case}; stderr: {err}");
        err.lines().filter(|l| l.starts_with("SKIP")).for_each(|l| eprintln!("case {case}: {l}"));
    }
    let o = run("missing", None);
    let want = format!("{}: symbol lookup error: {}/liblazy.so: undefined symbol: really_missing\n", p.display(), d.display());
    let got = (o.status.code(), String::from_utf8_lossy(&o.stderr).into_owned(), String::from_utf8_lossy(&o.stdout).into_owned());
    assert_eq!(got, (Some(127), want, String::new()), "a call that finds no definition (status, stderr, stdout)");
    std::fs::remove_dir_all(&d).ok();
}

/// s27_1_c_1, s27_1_c_5: `dlopen` (and `ld.so PROGRAM`) on a FIFO with no writer or a non-regular
/// device fails immediately without blocking under loader locks, returns a descriptive `dlerror`
/// text, and leaves `dlopen` working afterwards. Guarded by both `alarm(10)` and `timeout 15`.
#[test]
fn s27_1_c_1_dlopen_fifo_fails_without_blocking() {
    let Some((d, ld, libc, crt1)) = setup("fifo") else { return };
    let fifo = d.join("named.fifo");
    let _ = std::fs::remove_file(&fifo);
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success(), "mkfifo failed");
    cc(&d, "libok.so", LIB_OK, &["-nostdlib", "-fPIC", "-shared"]);
    let prog_src = r#"#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
int dl_ctor_count;
int main(int argc, char **argv) {
    if (argc < 3) return 99;
    alarm(10);
    const char *fifo = argv[1];
    const char *ok_so = argv[2];
    void *h = dlopen(fifo, RTLD_NOW);
    const char *e = dlerror();
    if (h != NULL || !e || !strstr(e, "not a regular file")) {
        fprintf(stderr, "fifo RTLD_NOW: h=%p e=%s\n", h, e ? e : "(null)");
        return 1;
    }
    if (dlerror() != NULL) return 2;
    h = dlopen(fifo, RTLD_NOW | RTLD_NOLOAD);
    e = dlerror();
    if (h != NULL || !e || !strstr(e, "not a regular file")) {
        fprintf(stderr, "fifo NOLOAD: h=%p e=%s\n", h, e ? e : "(null)");
        return 3;
    }
    h = dlopen("/dev/null", RTLD_NOW);
    e = dlerror();
    if (h != NULL || !e || !strstr(e, "not a regular file")) {
        fprintf(stderr, "/dev/null: h=%p e=%s\n", h, e ? e : "(null)");
        return 4;
    }
    h = dlopen(ok_so, RTLD_NOW);
    if (!h || dl_ctor_count != 1) {
        fprintf(stderr, "subsequent dlopen failed: %s\n", dlerror());
        return 5;
    }
    return 0;
}
"#;
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let p = cc(
        &d,
        "fifoprog",
        prog_src,
        &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"],
    );
    let o = Command::new("timeout").arg("15").arg(&p).arg(&fifo).arg(d.join("libok.so")).output().unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "dlopen FIFO watchdog test failed (124=timeout/hang): stderr={}",
        String::from_utf8_lossy(&o.stderr)
    );
    // `ld.so <fifo>` also fails immediately with status 127 without blocking.
    let o = Command::new("timeout").arg("15").arg(&ld).arg(&fifo).output().unwrap();
    assert_eq!(
        o.status.code(),
        Some(127),
        "ld.so <fifo> failed (124=timeout/hang): stderr={}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("not a regular file"),
        "ld.so <fifo> stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    std::fs::remove_dir_all(&d).ok();
}


/// s27_1_c_1_2: lazily binding PLT slots across 24 distinct `RTLD_GLOBAL` definers (crossing
/// multiple geometric arena doublings in `add_bind`) keeps every definer alive across `dlclose`
/// until the caller itself is unloaded.
#[test]
fn s27_1_c_1_2_rtld_lazy_many_definers_keeps_all_alive() {
    let Some((d, ld, libc, crt1)) = setup("lazymany") else { return };
    let n_defs = 24usize;
    let mut caller_src = String::new();
    for k in 0..n_defs {
        caller_src.push_str(&format!("extern int ldef_{k}(void);\n"));
    }
    caller_src.push_str("int call_all(void) {\n    int s = 0;\n");
    for k in 0..n_defs {
        caller_src.push_str(&format!("    s += ldef_{k}();\n"));
    }
    caller_src.push_str("    return s;\n}\n");
    cc(&d, "liblazycaller.so", &caller_src, &["-nostdlib", "-fPIC", "-shared", "-O1", "-Wl,-z,lazy"]);
    for k in 0..n_defs {
        cc(&d, &format!("libldef{k}.so"), &format!("int ldef_{k}(void) {{ return {}; }}\n", k + 1), &["-nostdlib", "-fPIC", "-shared", "-O1"]);
    }
    let prog_src = format!(
        r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
int main(int argc, char **argv) {{
    if (argc < 2) return 99;
    char path[4096];
    snprintf(path, sizeof path, "%s/liblazycaller.so", argv[1]);
    void *c = dlopen(path, RTLD_LAZY | RTLD_LOCAL);
    if (!c) {{ fprintf(stderr, "caller: %s\n", dlerror()); return 1; }}
    void *defs[{n_defs}];
    for (int k = 0; k < {n_defs}; k++) {{
        snprintf(path, sizeof path, "%s/libldef%d.so", argv[1], k);
        defs[k] = dlopen(path, RTLD_NOW | RTLD_GLOBAL);
        if (!defs[k]) {{ fprintf(stderr, "def %d: %s\n", k, dlerror()); return 2; }}
    }}
    int (*call_all)(void) = (int (*)(void))dlsym(c, "call_all");
    if (!call_all) return 3;
    int want = {n_defs} * ({n_defs} + 1) / 2;
    if (call_all() != want) return 4;
    for (int k = 0; k < {n_defs}; k++) {{
        if (dlclose(defs[k]) != 0) return 5;
    }}
    /* Every definer must remain mapped while the caller is still open. */
    if (call_all() != want) return 6;
    if (dlclose(c) != 0) return 7;
    return 0;
}}
"#
    );
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let p = cc(&d, "lazymanyprog", &prog_src, &["-nostdlib", "-fPIE", "-pie", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    let o = Command::new(&p).arg(&d).env_remove("LD_BIND_NOW").output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "lazy many definers check {:?} failed; stderr: {err}", o.status.code());
    std::fs::remove_dir_all(&d).ok();
}
