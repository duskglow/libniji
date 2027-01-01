// Specified from spec §29 (all 8 clauses specified).
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Clause tests for spec §29 (8 clauses).
//!
//! §29.1 covers XDR streams/primitives and clean-failing RPC runtime stubs (D-29.4, D-29.5);
//! §29.2 checks the `libnsl.so.1` placeholder (D-29.6); §29.3 checks STREAMS stubs; §29.4
//! checks removed-interface compat stubs (D-29.3) and malloc/freeres exports.

#![allow(clippy::unwrap_used, missing_docs)]
#![no_builtins] // calls to libc names (memset, memcmp) reach libniji's export, not LLVM's folding
// opaque-ok: these tests exercise the exported malloc/free family itself; the optimizer must not drop the calls, and the blocks are checked through the boundary's memcmp

use niji_abi::ctypes::c_void;
use niji_boundary::posix::s03_memory as m;
use niji_boundary::posix::s04_strings as st;
use core::ptr::{null, null_mut};

use niji::error::Errno;
use niji_boundary::errno;
use niji_boundary::posix::s04_strings as str_compat;
use niji_boundary::posix::s12_stdio as io;
use niji_boundary::posix::s14_search as search_compat;
use niji_boundary::posix::s29_legacy as l;
use niji_boundary::posix::s29_rpc_auth as rpc_auth;
use niji_boundary::posix::s29_rpc_clnt as rpc_clnt;
use niji_boundary::posix::s29_rpc_svc as rpc_svc;
use niji_boundary::posix::s29_xdr_streams as xs;

/// -1 with `errno` `e`.
fn fails(r: i32, e: Errno) -> bool {
    r == -1 && errno::get() == e.get()
}

fn blank_xdr(op: i32) -> l::Xdr {
    l::Xdr { x_op: op, x_ops: null(), x_public: null_mut(), x_private: null_mut(), x_base: null_mut(), x_handy: 0 }
}

/// §29.1 Contract: XDR encode/decode/free round-trip for primitives, opaque/bytes/strings, and
/// stdio streams, plus clean `EOPNOTSUPP` failure for stubbed composite filters (D-29.4, D-29.5).
#[test]
fn s29_1_c_1() {
    let mut buf = [0u8; 64];
    let mut enc = blank_xdr(0);
    l::niji_compat_xdrmem_create(&raw mut enc, buf.as_mut_ptr().cast(), 64, 0);
    let mut i_in: i32 = -42;
    let mut h_in: i64 = 0x0102_0304_0506_0708;
    let mut d_in: f64 = 3.5;
    let mut b_in: i32 = 1;
    let mut s_in = c"hello".as_ptr().cast_mut();
    assert_eq!(l::niji_compat_xdr_void(), 1);
    assert_eq!(l::niji_compat_xdr_int(&raw mut enc, &raw mut i_in), 1);
    assert_eq!(l::niji_compat_xdr_hyper(&raw mut enc, &raw mut h_in), 1);
    assert_eq!(l::niji_compat_xdr_double(&raw mut enc, &raw mut d_in), 1);
    assert_eq!(l::niji_compat_xdr_bool(&raw mut enc, &raw mut b_in), 1);
    assert_eq!(l::niji_compat_xdr_string(&raw mut enc, &raw mut s_in, 32), 1);

    let mut dec = blank_xdr(1);
    l::niji_compat_xdrmem_create(&raw mut dec, buf.as_mut_ptr().cast(), 64, 1);
    let (mut i_out, mut h_out, mut d_out, mut b_out) = (0i32, 0i64, 0.0f64, 0i32);
    let mut s_out: *mut i8 = null_mut();
    assert_eq!(l::niji_compat_xdr_int(&raw mut dec, &raw mut i_out), 1);
    assert_eq!(l::niji_compat_xdr_hyper(&raw mut dec, &raw mut h_out), 1);
    assert_eq!(l::niji_compat_xdr_double(&raw mut dec, &raw mut d_out), 1);
    assert_eq!(l::niji_compat_xdr_bool(&raw mut dec, &raw mut b_out), 1);
    assert_eq!(l::niji_compat_xdr_string(&raw mut dec, &raw mut s_out, 32), 1);
    assert_eq!((i_out, h_out, d_out.to_bits(), b_out), (i_in, h_in, d_in.to_bits(), 1));
    assert!(!s_out.is_null() && st::memcmp(s_out.cast_const().cast(), c"hello".as_ptr().cast(), 6) == 0);

    let mut free_x = blank_xdr(2);
    assert_eq!(l::niji_compat_xdr_string(&raw mut free_x, &raw mut s_out, 32), 1);
    assert!(s_out.is_null(), "XDR_FREE must free decoded string and clear pointer");
    l::niji_compat_xdr_free(None, null_mut());

    let fp = io::tmpfile();
    assert!(!fp.is_null());
    let mut sx = blank_xdr(0);
    xs::niji_compat_xdrstdio_create(&raw mut sx, fp, 0);
    let mut sv: i32 = 1234;
    assert_eq!(l::niji_compat_xdr_int(&raw mut sx, &raw mut sv), 1);
    io::rewind(fp);
    sx.x_op = 1;
    let mut sv_out: i32 = 0;
    assert_eq!(l::niji_compat_xdr_int(&raw mut sx, &raw mut sv_out), 1);
    assert_eq!(sv_out, 1234);
    assert_eq!(io::fclose(fp), 0);

    for rc in [
        l::niji_compat_xdr_array(null_mut(), null_mut(), null_mut(), 0, 0, None),
        l::niji_compat_xdr_union(null_mut(), null_mut(), null_mut(), null(), None),
        l::niji_compat_xdr_pointer(null_mut(), null_mut(), 0, None),
        l::niji_compat_xdr_reference(null_mut(), null_mut(), 0, None),
        l::niji_compat_xdr_vector(null_mut(), null_mut(), 0, 0, None),
    ] {
        assert_eq!((rc, errno::get()), (0, Errno::EOPNOTSUPP.get()));
    }
    errno::set_raw(0);
    assert_eq!((l::niji_compat_xdr_sizeof(None, null_mut()), errno::get()), (0, Errno::EOPNOTSUPP.get()));
}

/// §29.1 Contract: ONC RPC client, server, portmapper, and auth handles fail cleanly with
/// `EOPNOTSUPP` and `RPC_SYSTEMERROR` (D-29.4, D-29.5), while error printers and thread-local
/// descriptors remain operational.
#[test]
fn s29_1_c_2() {
    let eop = Errno::EOPNOTSUPP.get();
    let tv = rpc_clnt::Timeval { tv_sec: 1, tv_usec: 0 };
    rpc_clnt::clear_create_error();
    errno::set_raw(0);
    assert!(rpc_clnt::niji_compat_clnt_create(c"localhost".as_ptr(), 1, 1, c"udp".as_ptr()).is_null());
    assert_eq!((errno::get(), rpc_clnt::create_error()), (eop, (12, 0, 95)));
    assert!(rpc_clnt::niji_compat_clntudp_create(null_mut(), 1, 1, tv, null_mut()).is_null());
    assert!(rpc_clnt::niji_compat_clnttcp_create(null_mut(), 1, 1, null_mut(), 0, 0).is_null());
    assert!(rpc_clnt::niji_compat_clntunix_create(null_mut(), 1, 1, null_mut(), 0, 0).is_null());
    assert!(rpc_clnt::niji_compat_clntraw_create(1, 1).is_null());
    assert!(rpc_clnt::niji_compat_authnone_create().is_null());
    assert_eq!(rpc_clnt::niji_compat_pmap_set(1, 1, 17, 2049), 0);
    assert_eq!(rpc_clnt::niji_compat_pmap_unset(1, 1), 0);
    assert_eq!(rpc_clnt::niji_compat_pmap_getport(null_mut(), 1, 1, 17), 0);
    assert!(rpc_svc::niji_compat_svcudp_create(rpc_svc::RPC_ANYSOCK).is_null());
    assert!(rpc_svc::niji_compat_svctcp_create(rpc_svc::RPC_ANYSOCK, 0, 0).is_null());
    assert_eq!(rpc_svc::niji_compat_svc_register(null_mut(), 1, 1, None, 17), 0);
    rpc_svc::niji_compat_svc_run();
    assert_eq!(errno::get(), eop);
    assert!(rpc_auth::niji_compat_authunix_create_default().is_null());
    assert!(rpc_auth::niji_compat_authdes_create(c"n".as_ptr(), 60, null_mut(), null_mut()).is_null());
    assert_eq!(errno::get(), eop);
    assert!(rpc_clnt::niji_compat__rpc_dtablesize() > 0);
    assert!(!rpc_clnt::niji_compat___rpc_thread_createerr().is_null());
    assert!(!rpc_clnt::niji_compat_clnt_sperrno(12).is_null());
    assert!(!rpc_clnt::niji_compat_clnt_spcreateerror(c"rpc".as_ptr()).is_null());
    assert!(!rpc_svc::niji_compat___rpc_thread_svc_fdset().is_null());
    assert!(!rpc_svc::niji_compat___rpc_thread_svc_max_pollfd().is_null());
    assert!(!rpc_svc::niji_compat___rpc_thread_svc_pollfd().is_null());
}
/// §29.2 Contract: Client functions for Sun's Network Information Service (`yp_match`, `yp_first`, `yp_next`, `yp_all`, `yp_order`, `yp_master`, `yp_get_default_domain`, `yp_bind`, ...) and for NIS+.
/// D-29.6: `libnsl.so.1` is a placeholder whose every export fails at once as its row of
/// `crates/libc-so/placeholders/libnsl.tsv` says.
#[test]
fn s29_2_c_0() {
    nsl::check();
}

/// The `libnsl.so.1` placeholder (D-29.6), row by row against its failure table.
// Test-only helpers: a malformed table row or tool output is a test failure (panic), and the
// fields indexed are the ones the format guarantees.
#[allow(clippy::panic, clippy::indexing_slicing)]
mod nsl {
    use niji::error::Errno;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    /// The `errno` sentinel each call starts with: a stub that leaves `errno` alone keeps it.
    const SENTINEL: i32 = 4242;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The failure table: `(symbol, kind, value)`, the rows `cargo xtask so` builds the stubs from.
    fn table() -> Vec<(String, String, String)> {
        let text = std::fs::read_to_string(root().join("crates/libc-so/placeholders/libnsl.tsv")).unwrap();
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.starts_with("symbol\t") && !l.is_empty())
            .map(|l| match l.split('\t').collect::<Vec<_>>()[..] {
                [n, k, v] => (n.to_string(), k.to_string(), v.to_string()),
                _ => panic!("failure table line {l:?}"),
            })
            .collect()
    }

    fn out(cmd: &mut Command) -> Output {
        cmd.output().unwrap()
    }

    fn stdout(cmd: &mut Command) -> String {
        let o = out(cmd);
        assert!(o.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    /// What the driver prints for a row (see `driver`).
    fn expected(name: &str, kind: &str, value: &str) -> String {
        let s = SENTINEL;
        match kind {
            "int" => format!("{name} int {value} {s}"),
            "null" => format!("{name} null 1 {}", Errno::EOPNOTSUPP.get()),
            "result" => format!("{name} result {value} 1 {s}"),
            "void" => format!("{name} void {s}"),
            "free" => format!("{name} free {s}"),
            "text" => format!("{name} text {value} {s}"),
            "textbuf" => format!("{name} textbuf 1 {} 1 {s}", &value[..value.len().min(7)]),
            "perror" => format!("{name} perror {s}"),
            _ => panic!("unknown kind {kind} for {name}"),
        }
    }

    /// A C program over the product's generated bodies: one call per row, then the heap and
    /// the open descriptors.
    fn driver(rows: &[(String, String, String)], bodies: &Path) -> String {
        let mut c = format!("#include \"{}\"\n#include <fcntl.h>\n#include <malloc.h>\n", bodies.display());
        c.push_str("static void fds(const char *tag) {\n    printf(\"%s\", tag);\n    for (int fd = 0; fd < 1024; fd++)\n        if (fcntl(fd, F_GETFD) != -1)\n            printf(\" %d\", fd);\n    printf(\"\\n\");\n}\n");
        c.push_str("int main(void) {\n    char buf[8];\n    void *p;\n    fds(\"fds-before\");\n    /* stdio may give a stream its buffer at the first write: stderr's comes before the baseline. */\n    fputs(\"driver\\n\", stderr);\n");
        for (n, kind, _) in rows {
            let f = format!("niji_ph_{n}");
            // Twice: the second pass must leave the bytes in use as it found them (a lazy one-time
            // allocation of stdio in the first pass is not the stub's).
            c.push_str(&format!("    for (int pass = 0; pass < 2; pass++) {{\n    size_t h0 = mallinfo2().uordblks;\n    errno = {SENTINEL};\n"));
            c.push_str(&match kind.as_str() {
                "int" => format!("    {{ int r = {f}(); printf(\"{n} int %d %d\\n\", r, errno); }}\n"),
                "null" => format!("    p = {f}();\n    printf(\"{n} null %d %d\\n\", p == NULL, errno);\n"),
                "result" => format!("    p = {f}();\n    {{ int st = *(int *)p, e = errno, z = 1; for (size_t i = sizeof(int); i < 56; i++) z &= ((unsigned char *)p)[i] == 0; niji_ph_nis_freeresult(p); printf(\"{n} result %d %d %d\\n\", st, z, e); }}\n"),
                "void" => format!("    {f}();\n    printf(\"{n} void %d\\n\", errno);\n"),
                "free" => format!("    {f}(NULL);\n    {f}(calloc(1, 56));\n    printf(\"{n} free %d\\n\", errno);\n"),
                "text" => format!("    printf(\"{n} text %s %d\\n\", {f}(), errno);\n"),
                "textbuf" => format!("    memset(buf, 'x', sizeof buf);\n    {{ int same = {f}(41, \"label\", buf, sizeof buf) == buf; int none = {f}(41, \"label\", NULL, 8) == NULL; printf(\"{n} textbuf %d %s %d %d\\n\", same, buf, none, errno); }}\n"),
                "perror" => format!("    {f}(41, \"label\");\n    {f}(41, NULL);\n    printf(\"{n} perror %d\\n\", errno);\n"),
                _ => panic!("unknown kind {kind} for {n}"),
            });
            c.push_str(&format!("    size_t h1 = mallinfo2().uordblks;\n    if (pass == 1)\n        printf(\"heap {n} %zu %zu\\n\", h0, h1);\n    }}\n"));
        }
        c.push_str("    fds(\"fds-after\");\n    return 0;\n}\n");
        c
    }

    fn fd_set(text: &str, tag: &str) -> BTreeSet<i32> {
        let line = text.lines().find(|l| l.starts_with(tag)).unwrap_or_else(|| panic!("no {tag} line:\n{text}"));
        line.split_whitespace().skip(1).map(|f| f.parse().unwrap()).collect()
    }

    pub(super) fn check() {
        let root = root();
        let lib = root.join("target/niji");
        let so = lib.join("libnsl.so.1");
        let bodies = root.join("target/product/placeholders/libnsl.so.1.bodies.c");
        assert!(so.exists() && bodies.exists() && lib.join("libc.a").exists(), "the products are missing: run `cargo xtask so`");
        let rows = table();

        // 1. The table names exactly the libnsl.so.1 rows of versions.tsv (GLIBC_PRIVATE left out),
        //    each at one version, all `compat`.
        let vt = std::fs::read_to_string(root.join("spec/abi/versions.tsv")).unwrap();
        let mut want: BTreeMap<String, String> = BTreeMap::new();
        for l in vt.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            if f[0] == "libnsl.so.1" && f[2] != "GLIBC_PRIVATE" {
                assert_eq!(f[3], "compat", "only already-linked programs bind libnsl.so.1: {l}");
                assert!(want.insert(f[1].to_string(), f[2].to_string()).is_none(), "one version per name: {l}");
            }
        }
        let names: BTreeSet<&String> = rows.iter().map(|r| &r.0).collect();
        assert_eq!(names, want.keys().collect::<BTreeSet<_>>(), "the failure table against versions.tsv");

        // 2. The product defines each at its version as a compat (`@`) function, and nothing else.
        let dynsyms = stdout(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(&so));
        let got: BTreeSet<String> = dynsyms.lines().filter_map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
            [num, _, _, "FUNC", "GLOBAL", _, ndx, name, ..] if num.ends_with(':') && ndx != "UND" => Some(name.to_string()),
            _ => None,
        }).collect();
        assert_eq!(got, want.iter().map(|(n, v)| format!("{n}@{v}")).collect::<BTreeSet<_>>(), "libnsl.so.1's defined functions");
        let dynamic = stdout(Command::new("readelf").arg("-d").arg(&so));
        assert!(dynamic.contains("Library soname: [libnsl.so.1]") && dynamic.contains("Shared library: [libc.so.6]"), "{dynamic}");

        let dir = std::env::temp_dir().join(format!("niji-s29-2-nsl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let crt1 = lib.join("niji-crt1.o");
        let libc_so = lib.join("libc.so.6");

        // 3. A reference made the way an old program's is (at the version) links to every name;
        //    a plain reference does not (compat binding: no new program can link one).
        let mut old = String::new();
        let mut table_refs = Vec::new();
        for (i, (n, v)) in want.iter().enumerate() {
            old.push_str(&format!("extern void niji_ref_{i}(void);\n__asm__(\".symver niji_ref_{i}, {n}@{v}\");\n"));
            table_refs.push(format!("niji_ref_{i}"));
        }
        old.push_str(&format!("void (*const volatile niji_refs[])(void) = {{ {} }};\nint main(void) {{ return niji_refs[0] == 0; }}\n", table_refs.join(", ")));
        let (old_c, old_bin) = (dir.join("old.c"), dir.join("old"));
        std::fs::write(&old_c, old).unwrap();
        stdout(Command::new("cc").args(["-nostdlib", "-fno-builtin", "-o"]).arg(&old_bin).arg(&crt1).arg(&old_c).arg("-Wl,--no-as-needed").arg(&so).arg(&libc_so).arg("-lgcc"));
        let bound = stdout(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(&old_bin));
        for (n, v) in &want {
            assert!(bound.lines().any(|l| l.contains(" UND ") && l.contains(&format!(" {n}@{v} "))), "the old-style program does not bind {n}@{v}:\n{bound}");
        }
        let new_c = dir.join("new.c");
        std::fs::write(&new_c, "extern int yp_match(void);\nint main(void) { return yp_match(); }\n").unwrap();
        let o = out(Command::new("cc").args(["-nostdlib", "-fno-builtin", "-o"]).arg(dir.join("new")).arg(&crt1).arg(&new_c).arg(&so).arg(&libc_so).arg("-lgcc"));
        assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("yp_match"), "a new program linked compat-only yp_match: {o:?}");

        // 4. Every stub, through the product's generated bodies, in a single-threaded child: the
        //    row's result and errno, no descriptor opened, the heap as before.
        let (drv_c, drv) = (dir.join("drv.c"), dir.join("drv"));
        std::fs::write(&drv_c, driver(&rows, &bodies)).unwrap();
        stdout(Command::new("cc").args(["-static", "-nostdlib", "-fno-builtin", "-o"]).arg(&drv).arg(&crt1).arg(&drv_c).arg(format!("-L{}", lib.display())).arg(lib.join("libc.a")).arg("-lgcc"));
        let o = out(&mut Command::new(&drv));
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success(), "the driver: {o:?}");
        let lines: BTreeSet<&str> = text.lines().collect();
        for (n, kind, value) in &rows {
            let e = expected(n, kind, value);
            assert!(lines.contains(e.as_str()), "{n} ({kind} {value}): expected `{e}`, the driver printed:\n{}", text.lines().filter(|l| l.starts_with(&format!("{n} "))).collect::<Vec<_>>().join("\n"));
        }
        let perror: String = std::iter::once("driver\n".to_string()).chain(rows.iter().filter(|r| r.1 == "perror").map(|r| format!("label: {}\n{}\n", r.2, r.2).repeat(2))).collect();
        assert_eq!(String::from_utf8_lossy(&o.stderr), perror, "the perror stubs' text on stderr");
        for (n, _, _) in &rows {
            let heap: Vec<&str> = text.lines().find(|l| l.starts_with(&format!("heap {n} "))).unwrap_or_else(|| panic!("no heap line for {n}")).split_whitespace().collect();
            assert_eq!(heap[2], heap[3], "{n}: bytes in use before and after its second call (a result must be freed)");
        }
        assert_eq!(fd_set(&text, "fds-before"), fd_set(&text, "fds-after"), "descriptors open before and after the stubs");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
#[test]
fn s29_3_c_0() {
    // As the glibc 2.39 probe (spec/behaviour/compat.md): the STREAMS calls fail with ENOSYS
    // whatever the arguments; isastream is 0 for an open descriptor (errno untouched) and EBADF
    // for any other.
    let f = std::fs::File::open("/dev/null").unwrap();
    let fd = std::os::fd::AsRawFd::as_raw_fd(&f);
    errno::set_raw(12345);
    assert_eq!((l::niji_compat_isastream(fd), errno::get()), (0, 12345), "an open descriptor");
    assert!(fails(l::niji_compat_isastream(-1), Errno::EBADF));
    assert!(fails(l::niji_compat_isastream(1 << 30), Errno::EBADF), "no such descriptor");
    let (mut flags, mut band) = (0, 0);
    for bad in [fd, -1] {
        assert!(fails(l::niji_compat_fattach(bad, c"/nonexistent".as_ptr()), Errno::ENOSYS));
        assert!(fails(l::niji_compat_getmsg(bad, null_mut(), null_mut(), &raw mut flags), Errno::ENOSYS));
        assert!(fails(l::niji_compat_putmsg(bad, null(), null(), 0), Errno::ENOSYS));
        assert!(fails(l::niji_compat_getpmsg(bad, null_mut(), null_mut(), &raw mut band, &raw mut flags), Errno::ENOSYS));
        assert!(fails(l::niji_compat_putpmsg(bad, null(), null(), 0, 0), Errno::ENOSYS));
    }
    assert!(fails(l::niji_compat_fattach(fd, null()), Errno::ENOSYS));
    assert!(fails(l::niji_compat_fdetach(c"/nonexistent".as_ptr()), Errno::ENOSYS));
    assert!(fails(l::niji_compat_fdetach(null()), Errno::ENOSYS));
}
/// §29.4 Contract: Removed interfaces keep compat-only stubs failing with `ENOSYS` (or returning
/// no match for `<regexp.h>` `step`/`advance`, D-29.3).
#[test]
fn s29_4_c_0() {
    errno::set_raw(0);
    assert!(fails(l::niji_compat_bdflush(0, 0), Errno::ENOSYS));
    errno::set_raw(0);
    assert_eq!(
        (l::niji_compat_sstk(0), errno::get()),
        (core::ptr::without_provenance_mut(usize::MAX), Errno::ENOSYS.get()),
    );
    errno::set_raw(0);
    assert!(str_compat::niji_compat___strcpy_small().is_null() && errno::get() == Errno::ENOSYS.get());
    errno::set_raw(0);
    assert!(str_compat::niji_compat___stpcpy_small().is_null() && errno::get() == Errno::ENOSYS.get());
    errno::set_raw(0);
    assert!(str_compat::niji_compat___mempcpy_small().is_null() && errno::get() == Errno::ENOSYS.get());
    assert_eq!(search_compat::niji_compat_step(c"abc".as_ptr(), null(), None, None), 0);
    assert_eq!(search_compat::niji_compat_advance(c"abc".as_ptr(), null(), None, None), 0);
}
/// The tests that use streams and `__libc_freeres` run one at a time: a call on one test's thread
/// releases every stream's buffer, so another test's stream would lose its buffer (and the block
/// count of the thread that allocated it would never see the release) mid-check.
static FREERES: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// s29_4_c_1: `__libc_freeres()` releases libc's internal allocations so that leak checkers report
/// cleanly. A stream's library-allocated buffer is released once its output is written; a stream
/// with bytes read ahead keeps its buffer and loses none; a released stream allocates again on
/// its next use; a block the program holds is untouched; errno is left alone; a second call is
/// harmless.
#[test]
fn s29_4_c_1() {
    let _one = FREERES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let fp = io::tmpfile();
    assert!(!fp.is_null());
    assert!(io::fputs(c"abc".as_ptr(), fp) >= 0);
    assert_eq!(io::__fpending(fp), 3);
    assert!(io::__fbufsize(fp) > 0, "the first write allocates the buffer");
    m::__libc_freeres();
    assert_eq!(io::__fpending(fp), 0, "pending output is written before the buffer goes");
    assert_eq!(io::__fbufsize(fp), 0, "a writing stream's buffer is released");
    assert!(io::fputs(c"def".as_ptr(), fp) >= 0);
    assert!(io::__fbufsize(fp) > 0, "the next write allocates again");
    io::rewind(fp);
    assert_eq!(io::fgetc(fp), i32::from(b'a'));
    m::__libc_freeres();
    assert!(io::__fbufsize(fp) > 0, "a stream with bytes read ahead keeps its buffer");
    for want in *b"bcdef" {
        assert_eq!(io::fgetc(fp), i32::from(want), "no byte read ahead is lost");
    }
    assert_eq!(io::fgetc(fp), -1);
    m::__libc_freeres();
    assert_eq!(io::__fbufsize(fp), 0, "a stream with nothing read ahead gives its buffer back");
    assert_eq!(io::ungetc(i32::from(b'x'), fp), i32::from(b'x'));
    assert_eq!(io::fgetc(fp), i32::from(b'x'), "pushback works after the release");
    assert_eq!(io::fclose(fp), 0);
    let live = m::malloc(48);
    assert!(!live.is_null());
    st::memset(live, 0x33, 48);
    errno::set_raw(12345);
    m::__libc_freeres();
    m::__libc_freeres();
    assert_eq!(errno::get(), 12345, "__libc_freeres leaves errno alone");
    // a block the program holds across the call is untouched
    let want = [0x33u8; 48];
    assert_eq!(st::memcmp(live, want.as_ptr().cast::<c_void>(), 48), 0, "a live block survives __libc_freeres");
    let p = m::malloc(64);
    assert!(!p.is_null(), "the heap works after __libc_freeres");
    st::memset(p, 0x5a, 64);
    m::free(p);
    m::free(live);
    m::__libc_freeres();
    let q = m::__libc_malloc(8);
    assert!(!q.is_null());
    m::__libc_free(q);
}
/// s29_4_c_1 (counted): after the library has allocated for a `getpwuid` result and a stream's
/// buffer, `__libc_freeres` as the last call leaves none of the library's own blocks: this thread's
/// count of blocks the library took from the C `malloc` family (`selftest::caller_blocks`; the
/// program's own `malloc` calls and other threads never move it) is back where it started.
#[test]
fn s29_4_c_1_counted() {
    let _one = FREERES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = niji_boundary::selftest::caller_blocks();
    let fp = io::tmpfile();
    assert!(!fp.is_null());
    assert!(io::fputs(c"abc".as_ptr(), fp) >= 0);
    assert!(!niji_boundary::posix::s17_users::getpwuid(0).is_null(), "uid 0 has an entry");
    assert!(niji_boundary::selftest::caller_blocks() > before, "the library holds blocks of its own");
    m::__libc_freeres();
    assert_eq!(io::__fbufsize(fp), 0, "the stream's buffer is released");
    assert_eq!(io::fclose(fp), 0);
    assert_eq!(niji_boundary::selftest::caller_blocks(), before, "none of the library's blocks is left");
}
/// s29_4_c_2: `__libc_malloc` and friends are aliases of `malloc` (the same heap and contracts)
/// that cannot be interposed: each is its own export that calls the heap directly, never through
/// the `malloc` name (`crates/boundary/src/posix/s03_memory.rs`), so a program's own `malloc`
/// does not reach them. Blocks cross freely between the two families.
#[test]
fn s29_4_c_2() {
    // __libc_malloc's block is an ordinary heap block: free() takes it.
    let p = m::__libc_malloc(40);
    assert!(!p.is_null());
    assert!(m::malloc_usable_size(p) >= 40);
    st::memset(p, 0x11, 40);
    m::free(p);
    // malloc's block goes back through __libc_free.
    let p = m::malloc(24);
    assert!(!p.is_null());
    m::__libc_free(p);
    // __libc_calloc zeroes; __libc_realloc keeps the contents.
    let zero = [0u8; 100];
    let p = m::__libc_calloc(10, 10);
    assert!(!p.is_null());
    assert_eq!(st::memcmp(p, zero.as_ptr().cast::<c_void>(), 100), 0, "__libc_calloc zeroes the block");
    st::memset(p, 0x7e, 100);
    let r = m::__libc_realloc(p, 4000);
    assert!(!r.is_null());
    let mark = [0x7eu8; 100];
    assert_eq!(st::memcmp(r, mark.as_ptr().cast::<c_void>(), 100), 0, "__libc_realloc keeps the contents");
    m::free(r);
    // The aligned forms: __libc_memalign, __libc_valloc and __libc_pvalloc (whole pages).
    let a = m::__libc_memalign(256, 10);
    assert!(!a.is_null() && a.addr().is_multiple_of(256));
    m::__libc_free(a);
    let v = m::__libc_valloc(10);
    assert!(!v.is_null() && v.addr().is_multiple_of(4096));
    m::free(v);
    let pv = m::__libc_pvalloc(10);
    assert!(!pv.is_null() && pv.addr().is_multiple_of(4096) && m::malloc_usable_size(pv) >= 4096);
    m::free(pv);
}
#[test]
fn s29_4_c_3() {
    // sysctl and __sysctl fail with ENOSYS and leave the buffers alone (the glibc 2.39 probe).
    let mut name = [1, 1];
    let mut buf = [7u8; 16];
    let mut len = buf.len();
    for call in [l::niji_compat_sysctl, l::niji_compat___sysctl] {
        assert!(fails(call(name.as_mut_ptr(), 2, buf.as_mut_ptr().cast(), &raw mut len, null_mut(), 0), Errno::ENOSYS));
        assert!(fails(call(null_mut(), 0, null_mut(), null_mut(), null_mut(), 0), Errno::ENOSYS));
    }
    assert_eq!((len, buf), (16, [7u8; 16]));
}
