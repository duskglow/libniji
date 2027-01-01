// Specified from spec §29 (all 305 entries specified).
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Translation-layer tests for the exported symbols of spec §29 (305 entries).
//! Test names keep the exported C name verbatim (`sym_<name>`) for traceability.
#![allow(non_snake_case)]
#![allow(missing_docs)]
#![allow(clippy::unwrap_used)] // the §29.1 stream tests unwrap their own fixtures

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
mod products;

use core::ffi::{c_char, c_int};
use core::ptr::{null, null_mut};
use niji_boundary::errno;
use niji_boundary::posix::s13_filesystem as fs;
use niji_boundary::posix::s14_search as s14;
use niji_boundary::posix::s29_legacy::{self as l, Xdr};
use niji_boundary::posix::s29_rpc_auth as ra;
use niji_boundary::posix::s29_rpc_clnt::{self as rc, Timeval};
use niji_boundary::posix::s29_rpc_svc as rs;
use niji_boundary::selftest::opaque;

const ENOSYS: i32 = 38;
const EOPNOTSUPP: i32 = 95;
const TV0: Timeval = Timeval { tv_sec: 1, tv_usec: 0 };

fn blank_xdr(op: c_int) -> Xdr {
    Xdr { x_op: op, x_ops: null(), x_public: null_mut(), x_private: null_mut(), x_base: null_mut(), x_handy: 0 }
}

fn xdr_rt<T: Copy + Default + PartialEq + core::fmt::Debug>(f: extern "C" fn(*mut Xdr, *mut T) -> c_int, mut val: T) {
    let mut buf = [0u8; 16];
    let mut enc = blank_xdr(0);
    l::niji_compat_xdrmem_create(&raw mut enc, buf.as_mut_ptr().cast(), 16, 0);
    assert_eq!(f(&raw mut enc, &raw mut val), 1);
    let mut dec = blank_xdr(1);
    l::niji_compat_xdrmem_create(&raw mut dec, buf.as_mut_ptr().cast(), 16, 1);
    let mut out = T::default();
    assert_eq!(f(&raw mut dec, &raw mut out), 1);
    assert_eq!(out, val);
    let mut fr = blank_xdr(2);
    assert_eq!(f(&raw mut fr, &raw mut out), 1);
}

fn xdr_opaque_check() {
    let mut buf = [0xAAu8; 16];
    let mut src = *b"hello";
    let mut enc = blank_xdr(0);
    l::niji_compat_xdrmem_create(&raw mut enc, buf.as_mut_ptr().cast(), 16, 0);
    assert_eq!(l::niji_compat_xdr_opaque(&raw mut enc, src.as_mut_ptr().cast(), 5), 1);
    let mut dst = [0u8; 5];
    let mut dec = blank_xdr(1);
    l::niji_compat_xdrmem_create(&raw mut dec, buf.as_mut_ptr().cast(), 16, 1);
    assert_eq!(l::niji_compat_xdr_opaque(&raw mut dec, dst.as_mut_ptr().cast(), 5), 1);
    assert_eq!(dst, *b"hello");
}

fn xdr_bytes_check() {
    let mut buf = [0u8; 32];
    let mut src = *b"abcd";
    let mut sp = src.as_mut_ptr().cast::<c_char>();
    let mut sz = 4u32;
    let mut enc = blank_xdr(0);
    l::niji_compat_xdrmem_create(&raw mut enc, buf.as_mut_ptr().cast(), 32, 0);
    assert_eq!(l::niji_compat_xdr_bytes(&raw mut enc, &raw mut sp, &raw mut sz, 16), 1);
    let mut dec = blank_xdr(1);
    l::niji_compat_xdrmem_create(&raw mut dec, buf.as_mut_ptr().cast(), 32, 1);
    let mut out_p: *mut c_char = null_mut();
    let mut out_n = 0u32;
    assert_eq!(l::niji_compat_xdr_bytes(&raw mut dec, &raw mut out_p, &raw mut out_n, 16), 1);
    assert_eq!(out_n, 4);
    let mut got = [0u8; 4];
    opaque::memcpy(got.as_mut_ptr().cast(), out_p.cast_const().cast(), 4);
    assert_eq!(got, *b"abcd");
    let mut fr = blank_xdr(2);
    assert_eq!(l::niji_compat_xdr_bytes(&raw mut fr, &raw mut out_p, &raw mut out_n, 16), 1);
    assert!(out_p.is_null());
}

fn xdr_string_check(wrap: bool) {
    let mut buf = [0u8; 32];
    let mut sp = c"niji".as_ptr().cast_mut();
    let mut enc = blank_xdr(0);
    l::niji_compat_xdrmem_create(&raw mut enc, buf.as_mut_ptr().cast(), 32, 0);
    let rc1 = if wrap {
        l::niji_compat_xdr_wrapstring(&raw mut enc, &raw mut sp)
    } else {
        l::niji_compat_xdr_string(&raw mut enc, &raw mut sp, 16)
    };
    assert_eq!(rc1, 1);
    let mut dec = blank_xdr(1);
    l::niji_compat_xdrmem_create(&raw mut dec, buf.as_mut_ptr().cast(), 32, 1);
    let mut out_p: *mut c_char = null_mut();
    let rc2 = if wrap {
        l::niji_compat_xdr_wrapstring(&raw mut dec, &raw mut out_p)
    } else {
        l::niji_compat_xdr_string(&raw mut dec, &raw mut out_p, 16)
    };
    assert_eq!(rc2, 1);
    let mut got = [0u8; 5];
    opaque::memcpy(got.as_mut_ptr().cast(), out_p.cast_const().cast(), 5);
    assert_eq!(got, *b"niji\0");
    let mut fr = blank_xdr(2);
    let rc3 = if wrap {
        l::niji_compat_xdr_wrapstring(&raw mut fr, &raw mut out_p)
    } else {
        l::niji_compat_xdr_string(&raw mut fr, &raw mut out_p, 16)
    };
    assert_eq!(rc3, 1);
    assert!(out_p.is_null());
}

fn xdr_stub(f: impl FnOnce() -> c_int) {
    errno::set_raw(0);
    assert_eq!((f(), errno::get()), (0, EOPNOTSUPP));
}

fn auth_stub(f: impl FnOnce() -> i64, want: i64) {
    errno::set_raw(0);
    assert_eq!((f(), errno::get()), (want, EOPNOTSUPP));
}

fn clnt_stub(f: impl FnOnce() -> i64, want: i64, sets_err: bool) {
    rc::clear_create_error();
    errno::set_raw(0);
    assert_eq!((f(), errno::get()), (want, EOPNOTSUPP));
    if sets_err {
        assert_eq!(rc::create_error(), (12, 0, 95));
    }
}

fn streams_enosys(f: impl FnOnce() -> c_int) {
    errno::set_raw(0);
    assert_eq!((f(), errno::get()), (-1, ENOSYS));
}

fn libc_obj(name: &str) {
    products::lib_compat("libc.so.6", name, "GLIBC_2.2.5");
}

fn nsl_sym(name: &str) {
    products::lib_compat("libnsl.so.1", name, "GLIBC_2.2.5");
}

fn ph_sym(lib: &str, name: &str) {
    products::lib_compat(lib, name, "GLIBC_2.2.5");
}

fn rtld_placeholder_check() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(root.join("target/niji/ld-linux-x86-64.so.2").exists(), "ld-linux-x86-64.so.2 missing");
    let plan = std::fs::read_to_string(root.join("spec/abi/compat-plan.tsv")).unwrap();
    assert!(plan.contains("ld-linux-x86-64.so.2\t__rtld_version_placeholder\tGLIBC_2.34\tstub"));
}

#[test]
fn sym_advance() { assert_eq!(s14::niji_compat_advance(c"a".as_ptr(), null(), None, None), 0); }
#[test]
fn sym_authdes_create() {
    auth_stub(|| i64::from(!ra::niji_compat_authdes_create(null(), 0, null_mut(), null_mut()).is_null()), 0);
}
#[test]
fn sym_authdes_getucred() {
    auth_stub(
        || i64::from(ra::niji_compat_authdes_getucred(null(), null_mut(), null_mut(), null_mut(), null_mut())),
        0,
    );
}
#[test]
fn sym_authdes_pk_create() {
    auth_stub(
        || i64::from(!ra::niji_compat_authdes_pk_create(null(), null_mut(), 0, null_mut(), null_mut()).is_null()),
        0,
    );
}
#[test]
fn sym__authenticate() { clnt_stub(|| i64::from(rs::niji_compat__authenticate(null_mut(), null())), 7, false); }
#[test]
fn sym_authnone_create() { clnt_stub(|| i64::from(!rc::niji_compat_authnone_create().is_null()), 0, true); }
#[test]
fn sym_authunix_create() {
    auth_stub(|| i64::from(!ra::niji_compat_authunix_create(null_mut(), 0, 0, 0, null_mut()).is_null()), 0);
}
#[test]
fn sym_authunix_create_default() { auth_stub(|| i64::from(!ra::niji_compat_authunix_create_default().is_null()), 0); }
/// Spec: s15_8_c_2. The failures any caller reaches, as probed on the reference: a `sin` of
/// another family is `EAFNOSUPPORT` before any bind; a bad descriptor is the bind's `EBADF`.
#[test]
fn sym_bindresvport() {
    use niji_boundary::posix::s29_rpc_clnt::bindresvport;
    for family in [10u16, 0] {
        let mut sin = [0u8; 16];
        sin[..2].copy_from_slice(&family.to_ne_bytes());
        errno::set_raw(0);
        let rc = bindresvport(999, sin.as_mut_ptr().cast());
        assert_eq!((rc, errno::get()), (-1, 97), "family {family}: EAFNOSUPPORT");
        assert_eq!(&sin[2..4], &[0, 0], "family {family}: sin untouched");
    }
    errno::set_raw(0);
    assert_eq!((bindresvport(999, core::ptr::null_mut()), errno::get()), (-1, 9), "bad descriptor: EBADF");
}
#[test]
fn sym_callrpc() {
    clnt_stub(|| i64::from(rc::niji_compat_callrpc(null(), 1, 1, 1, None, null(), None, null_mut())), 12, true);
}
#[test]
fn sym_cbc_crypt() { auth_stub(|| i64::from(ra::niji_compat_cbc_crypt(null_mut(), null_mut(), 0, 0, null_mut())), 2); }
#[test]
fn sym_chflags() {
    errno::set_raw(0);
    assert_eq!((fs::chflags(c"/tmp".as_ptr(), 0), errno::get()), (-1, ENOSYS), "always ENOSYS (§13.15)");
    assert_eq!((fs::chflags(core::ptr::null(), 1), errno::get()), (-1, ENOSYS), "whatever the arguments");
}
#[test]
fn sym_clnt_broadcast() {
    clnt_stub(
        || i64::from(rc::niji_compat_clnt_broadcast(1, 1, 1, None, null_mut(), None, null_mut(), None)),
        12,
        true,
    );
}
#[test]
fn sym_clnt_create() { clnt_stub(|| i64::from(!rc::niji_compat_clnt_create(null(), 1, 1, null()).is_null()), 0, true); }
#[test]
fn sym_clnt_pcreateerror() {
    rc::niji_compat_clnt_pcreateerror(c"p".as_ptr());
    assert!(!rc::niji_compat_clnt_spcreateerror(c"p".as_ptr()).is_null());
}
#[test]
fn sym_clnt_perrno() { rc::niji_compat_clnt_perrno(0); assert!(!rc::niji_compat_clnt_sperrno(0).is_null()); }
#[test]
fn sym_clnt_perror() {
    rc::niji_compat_clnt_perror(null_mut(), c"p".as_ptr());
    assert!(!rc::niji_compat_clnt_sperror(null_mut(), c"p".as_ptr()).is_null());
}
#[test]
fn sym_clnt_spcreateerror() { assert!(!rc::niji_compat_clnt_spcreateerror(c"p".as_ptr()).is_null()); }
#[test]
fn sym_clnt_sperrno() { assert!(!rc::niji_compat_clnt_sperrno(0).is_null()); }
#[test]
fn sym_clnt_sperror() { assert!(!rc::niji_compat_clnt_sperror(null_mut(), c"p".as_ptr()).is_null()); }
#[test]
fn sym_clntraw_create() { clnt_stub(|| i64::from(!rc::niji_compat_clntraw_create(1, 1).is_null()), 0, true); }
#[test]
fn sym_clnttcp_create() {
    clnt_stub(|| i64::from(!rc::niji_compat_clnttcp_create(null_mut(), 1, 1, null_mut(), 0, 0).is_null()), 0, true);
}
#[test]
fn sym_clntudp_bufcreate() {
    clnt_stub(
        || i64::from(!rc::niji_compat_clntudp_bufcreate(null_mut(), 1, 1, TV0, null_mut(), 0, 0).is_null()),
        0,
        true,
    );
}
#[test]
fn sym_clntudp_create() {
    clnt_stub(|| i64::from(!rc::niji_compat_clntudp_create(null_mut(), 1, 1, TV0, null_mut()).is_null()), 0, true);
}
#[test]
fn sym_clntunix_create() {
    clnt_stub(|| i64::from(!rc::niji_compat_clntunix_create(null_mut(), 1, 1, null_mut(), 0, 0).is_null()), 0, true);
}
#[test]
fn sym_des_setparity() { auth_stub(|| { ra::niji_compat_des_setparity(null_mut()); 0 }, 0); }
#[test]
fn sym_ecb_crypt() { auth_stub(|| i64::from(ra::niji_compat_ecb_crypt(null_mut(), null_mut(), 0, 0)), 2); }
#[test]
fn sym_fattach() { streams_enosys(|| l::niji_compat_fattach(-1, c"/none".as_ptr())); }
#[test]
fn sym_fchflags() {
    errno::set_raw(0);
    assert_eq!((fs::fchflags(0, 0), errno::get()), (-1, ENOSYS), "always ENOSYS (§13.15)");
}
#[test]
fn sym_fdetach() { streams_enosys(|| l::niji_compat_fdetach(c"/none".as_ptr())); }
#[test]
fn sym___free_fdresult() { nsl_sym("__free_fdresult"); }
#[test]
fn sym_get_myaddress() { clnt_stub(|| { rc::niji_compat_get_myaddress(null_mut()); 0 }, 0, true); }
#[test]
fn sym_getmsg() { streams_enosys(|| l::niji_compat_getmsg(-1, null_mut(), null_mut(), null_mut())); }
#[test]
fn sym_getnetname() { auth_stub(|| i64::from(ra::niji_compat_getnetname(null_mut())), 0); }
#[test]
fn sym_getpmsg() { streams_enosys(|| l::niji_compat_getpmsg(-1, null_mut(), null_mut(), null_mut(), null_mut())); }
#[test]
fn sym_getpublickey() { auth_stub(|| i64::from(ra::niji_compat_getpublickey(null(), null_mut())), 0); }
#[test]
fn sym_getrpcport() { clnt_stub(|| i64::from(rc::niji_compat_getrpcport(null(), 1, 1, 17)), 0, true); }
#[test]
fn sym_getsecretkey() { auth_stub(|| i64::from(ra::niji_compat_getsecretkey(null(), null_mut(), null())), 0); }
#[test]
fn sym_host2netname() { auth_stub(|| i64::from(ra::niji_compat_host2netname(null_mut(), null(), null())), 0); }
#[test]
fn sym_isastream() { errno::set_raw(0); assert_eq!((l::niji_compat_isastream(-1), errno::get()), (-1, 9)); }
#[test]
fn sym_key_decryptsession() { auth_stub(|| i64::from(ra::niji_compat_key_decryptsession(null(), null_mut())), -1); }
#[test]
fn sym_key_decryptsession_pk() {
    auth_stub(|| i64::from(ra::niji_compat_key_decryptsession_pk(null(), null_mut(), null_mut())), -1);
}
#[test]
fn sym___key_decryptsession_pk_LOCAL() { libc_obj("__key_decryptsession_pk_LOCAL"); }
#[test]
fn sym_key_encryptsession() { auth_stub(|| i64::from(ra::niji_compat_key_encryptsession(null(), null_mut())), -1); }
#[test]
fn sym_key_encryptsession_pk() {
    auth_stub(|| i64::from(ra::niji_compat_key_encryptsession_pk(null(), null_mut(), null_mut())), -1);
}
#[test]
fn sym___key_encryptsession_pk_LOCAL() { libc_obj("__key_encryptsession_pk_LOCAL"); }
#[test]
fn sym_key_gendes() { auth_stub(|| i64::from(ra::niji_compat_key_gendes(null_mut())), -1); }
#[test]
fn sym___key_gendes_LOCAL() { libc_obj("__key_gendes_LOCAL"); }
#[test]
fn sym_key_get_conv() { auth_stub(|| i64::from(ra::niji_compat_key_get_conv(null(), null_mut())), -1); }
#[test]
fn sym_key_secretkey_is_set() { auth_stub(|| i64::from(ra::niji_compat_key_secretkey_is_set()), 0); }
#[test]
fn sym_key_setnet() { auth_stub(|| i64::from(ra::niji_compat_key_setnet(null_mut())), -1); }
#[test]
fn sym_key_setsecret() { auth_stub(|| i64::from(ra::niji_compat_key_setsecret(null())), -1); }
#[test]
fn sym___libanl_version_placeholder() { ph_sym("libanl.so.1", "__libanl_version_placeholder"); }
/// No spec clause (the spec lists the name only). The families and sizes probed on the reference
/// (glibc 2.39 x86-64, all 65536 values): exactly these ten are known, every other is `0`.
#[test]
fn sym___libc_sa_len() {
    use niji_boundary::posix::s15_sockets::__libc_sa_len;
    let want = [(1u16, 110), (2, 16), (3, 16), (4, 16), (5, 16), (10, 28), (11, 28), (17, 20), (18, 32), (19, 16)];
    let got: Vec<(u16, i32)> = (0..=u16::MAX).map(|af| (af, __libc_sa_len(af))).filter(|&(_, n)| n != 0).collect();
    assert_eq!(got, want);
}
#[test]
fn sym___libdl_version_placeholder() { ph_sym("libdl.so.2", "__libdl_version_placeholder"); }
#[test]
fn sym___libpthread_version_placeholder() { ph_sym("libpthread.so.0", "__libpthread_version_placeholder"); }
#[test]
fn sym___librt_version_placeholder() { ph_sym("librt.so.1", "__librt_version_placeholder"); }
#[test]
fn sym___libutil_version_placeholder() { ph_sym("libutil.so.1", "__libutil_version_placeholder"); }
#[test]
fn sym_loc1() { libc_obj("loc1"); }
#[test]
fn sym_loc2() { libc_obj("loc2"); }
#[test]
fn sym_locs() { libc_obj("locs"); }
#[test]
fn sym_netname2host() { auth_stub(|| i64::from(ra::niji_compat_netname2host(null(), null_mut(), 0)), 0); }
#[test]
fn sym_netname2user() {
    auth_stub(|| i64::from(ra::niji_compat_netname2user(null(), null_mut(), null_mut(), null_mut(), null_mut())), 0);
}
#[test]
fn sym_nis_add() { nsl_sym("nis_add"); }
#[test]
fn sym_nis_add_entry() { nsl_sym("nis_add_entry"); }
#[test]
fn sym_nis_addmember() { nsl_sym("nis_addmember"); }
#[test]
fn sym_nis_checkpoint() { nsl_sym("nis_checkpoint"); }
#[test]
fn sym_nis_clone_directory() { nsl_sym("nis_clone_directory"); }
#[test]
fn sym_nis_clone_object() { nsl_sym("nis_clone_object"); }
#[test]
fn sym_nis_clone_result() { nsl_sym("nis_clone_result"); }
#[test]
fn sym_nis_creategroup() { nsl_sym("nis_creategroup"); }
#[test]
fn sym___nis_default_access() { nsl_sym("__nis_default_access"); }
#[test]
fn sym___nis_default_group() { nsl_sym("__nis_default_group"); }
#[test]
fn sym___nis_default_owner() { nsl_sym("__nis_default_owner"); }
#[test]
fn sym___nis_default_ttl() { nsl_sym("__nis_default_ttl"); }
#[test]
fn sym_nis_destroy_object() { nsl_sym("nis_destroy_object"); }
#[test]
fn sym_nis_destroygroup() { nsl_sym("nis_destroygroup"); }
#[test]
fn sym_nis_dir_cmp() { nsl_sym("nis_dir_cmp"); }
#[test]
fn sym_nis_domain_of() { nsl_sym("nis_domain_of"); }
#[test]
fn sym_nis_domain_of_r() { nsl_sym("nis_domain_of_r"); }
#[test]
fn sym___nis_finddirectory() { nsl_sym("__nis_finddirectory"); }
#[test]
fn sym_nis_first_entry() { nsl_sym("nis_first_entry"); }
#[test]
fn sym_nis_free_directory() { nsl_sym("nis_free_directory"); }
#[test]
fn sym_nis_free_object() { nsl_sym("nis_free_object"); }
#[test]
fn sym_nis_free_request() { nsl_sym("nis_free_request"); }
#[test]
fn sym_nis_freenames() { nsl_sym("nis_freenames"); }
#[test]
fn sym_nis_freeresult() { nsl_sym("nis_freeresult"); }
#[test]
fn sym_nis_freeservlist() { nsl_sym("nis_freeservlist"); }
#[test]
fn sym_nis_freetags() { nsl_sym("nis_freetags"); }
#[test]
fn sym_nis_getnames() { nsl_sym("nis_getnames"); }
#[test]
fn sym_nis_getservlist() { nsl_sym("nis_getservlist"); }
#[test]
fn sym___nis_hash() { nsl_sym("__nis_hash"); }
#[test]
fn sym_nis_ismember() { nsl_sym("nis_ismember"); }
#[test]
fn sym_nis_leaf_of() { nsl_sym("nis_leaf_of"); }
#[test]
fn sym_nis_leaf_of_r() { nsl_sym("nis_leaf_of_r"); }
#[test]
fn sym_nis_lerror() { nsl_sym("nis_lerror"); }
#[test]
fn sym_nis_list() { nsl_sym("nis_list"); }
#[test]
fn sym_nis_local_directory() { nsl_sym("nis_local_directory"); }
#[test]
fn sym_nis_local_group() { nsl_sym("nis_local_group"); }
#[test]
fn sym_nis_local_host() { nsl_sym("nis_local_host"); }
#[test]
fn sym_nis_local_principal() { nsl_sym("nis_local_principal"); }
#[test]
fn sym_nis_lookup() { nsl_sym("nis_lookup"); }
#[test]
fn sym_nis_mkdir() { nsl_sym("nis_mkdir"); }
#[test]
fn sym_nis_modify() { nsl_sym("nis_modify"); }
#[test]
fn sym_nis_modify_entry() { nsl_sym("nis_modify_entry"); }
#[test]
fn sym_nis_name_of() { nsl_sym("nis_name_of"); }
#[test]
fn sym_nis_name_of_r() { nsl_sym("nis_name_of_r"); }
#[test]
fn sym_nis_next_entry() { nsl_sym("nis_next_entry"); }
#[test]
fn sym_nis_perror() { nsl_sym("nis_perror"); }
#[test]
fn sym_nis_ping() { nsl_sym("nis_ping"); }
#[test]
fn sym_nis_print_directory() { nsl_sym("nis_print_directory"); }
#[test]
fn sym_nis_print_entry() { nsl_sym("nis_print_entry"); }
#[test]
fn sym_nis_print_group() { nsl_sym("nis_print_group"); }
#[test]
fn sym_nis_print_group_entry() { nsl_sym("nis_print_group_entry"); }
#[test]
fn sym_nis_print_link() { nsl_sym("nis_print_link"); }
#[test]
fn sym_nis_print_object() { nsl_sym("nis_print_object"); }
#[test]
fn sym_nis_print_result() { nsl_sym("nis_print_result"); }
#[test]
fn sym_nis_print_rights() { nsl_sym("nis_print_rights"); }
#[test]
fn sym_nis_print_table() { nsl_sym("nis_print_table"); }
#[test]
fn sym_nis_read_obj() { nsl_sym("nis_read_obj"); }
#[test]
fn sym_nis_remove() { nsl_sym("nis_remove"); }
#[test]
fn sym_nis_remove_entry() { nsl_sym("nis_remove_entry"); }
#[test]
fn sym_nis_removemember() { nsl_sym("nis_removemember"); }
#[test]
fn sym_nis_rmdir() { nsl_sym("nis_rmdir"); }
#[test]
fn sym_nis_servstate() { nsl_sym("nis_servstate"); }
#[test]
fn sym_nis_sperrno() { nsl_sym("nis_sperrno"); }
#[test]
fn sym_nis_sperror() { nsl_sym("nis_sperror"); }
#[test]
fn sym_nis_sperror_r() { nsl_sym("nis_sperror_r"); }
#[test]
fn sym_nis_stats() { nsl_sym("nis_stats"); }
#[test]
fn sym_nis_verifygroup() { nsl_sym("nis_verifygroup"); }
#[test]
fn sym_nis_write_obj() { nsl_sym("nis_write_obj"); }
#[test]
fn sym___nisbind_connect() { nsl_sym("__nisbind_connect"); }
#[test]
fn sym___nisbind_create() { nsl_sym("__nisbind_create"); }
#[test]
fn sym___nisbind_destroy() { nsl_sym("__nisbind_destroy"); }
#[test]
fn sym___nisbind_next() { nsl_sym("__nisbind_next"); }
#[test]
fn sym__null_auth() { libc_obj("_null_auth"); }
#[test]
fn sym_passwd2des() { auth_stub(|| { ra::niji_compat_passwd2des(null_mut(), null_mut()); 0 }, 0); }
#[test]
fn sym_pmap_getmaps() { clnt_stub(|| i64::from(!rc::niji_compat_pmap_getmaps(null_mut()).is_null()), 0, true); }
#[test]
fn sym_pmap_getport() { clnt_stub(|| i64::from(rc::niji_compat_pmap_getport(null_mut(), 1, 1, 17)), 0, true); }
#[test]
fn sym_pmap_rmtcall() {
    clnt_stub(
        || {
            let r = rc::niji_compat_pmap_rmtcall(
                null_mut(), 1, 1, 1, None, null_mut(), None, null_mut(), TV0, null_mut(),
            );
            i64::from(r)
        },
        12,
        true,
    );
}
#[test]
fn sym_pmap_set() { clnt_stub(|| i64::from(rc::niji_compat_pmap_set(1, 1, 17, 2049)), 0, true); }
#[test]
fn sym_pmap_unset() { clnt_stub(|| i64::from(rc::niji_compat_pmap_unset(1, 1)), 0, true); }
#[test]
fn sym_putmsg() { streams_enosys(|| l::niji_compat_putmsg(-1, null(), null(), 0)); }
#[test]
fn sym_putpmsg() { streams_enosys(|| l::niji_compat_putpmsg(-1, null(), null(), 0, 0)); }
#[test]
fn sym_readColdStartFile() { nsl_sym("readColdStartFile"); }
#[test]
fn sym_registerrpc() { clnt_stub(|| i64::from(rs::niji_compat_registerrpc(1, 1, 1, None, None, None)), -1, false); }
#[test]
fn sym_rpc_createerr() { libc_obj("rpc_createerr"); }
#[test]
fn sym__rpc_dtablesize() { assert!(rc::niji_compat__rpc_dtablesize() > 0); }
#[test]
fn sym___rpc_thread_createerr() { assert!(!rc::niji_compat___rpc_thread_createerr().is_null()); }
#[test]
fn sym___rpc_thread_svc_fdset() { assert!(!rs::niji_compat___rpc_thread_svc_fdset().is_null()); }
#[test]
fn sym___rpc_thread_svc_max_pollfd() { assert!(!rs::niji_compat___rpc_thread_svc_max_pollfd().is_null()); }
#[test]
fn sym___rpc_thread_svc_pollfd() { assert!(!rs::niji_compat___rpc_thread_svc_pollfd().is_null()); }
#[test]
fn sym_rtime() { clnt_stub(|| i64::from(rc::niji_compat_rtime(null_mut(), null_mut(), null_mut())), -1, true); }
#[test]
fn sym___rtld_version_placeholder() { rtld_placeholder_check(); }
#[test]
fn sym__seterr_reply() {
    let mut e = rs::RpcErrC::default();
    errno::set_raw(0);
    rs::niji_compat__seterr_reply(null(), &raw mut e);
    assert_eq!((e.re_status, e.a, errno::get()), (12, 95, EOPNOTSUPP));
}
#[test]
fn sym_step() { assert_eq!(s14::niji_compat_step(c"a".as_ptr(), null(), None, None), 0); }
#[test]
fn sym_svc_exit() { clnt_stub(|| { rs::niji_compat_svc_exit(); 0 }, 0, false); }
#[test]
fn sym_svc_fdset() { libc_obj("svc_fdset"); }
#[test]
fn sym_svc_getreq() { clnt_stub(|| { rs::niji_compat_svc_getreq(0); 0 }, 0, false); }
#[test]
fn sym_svc_getreq_common() { clnt_stub(|| { rs::niji_compat_svc_getreq_common(0); 0 }, 0, false); }
#[test]
fn sym_svc_getreq_poll() { clnt_stub(|| { rs::niji_compat_svc_getreq_poll(null_mut(), 0); 0 }, 0, false); }
#[test]
fn sym_svc_getreqset() { clnt_stub(|| { rs::niji_compat_svc_getreqset(null()); 0 }, 0, false); }
#[test]
fn sym_svc_max_pollfd() { libc_obj("svc_max_pollfd"); }
#[test]
fn sym_svc_pollfd() { libc_obj("svc_pollfd"); }
#[test]
fn sym_svc_register() { clnt_stub(|| i64::from(rs::niji_compat_svc_register(null_mut(), 1, 1, None, 17)), 0, false); }
#[test]
fn sym_svc_run() { clnt_stub(|| { rs::niji_compat_svc_run(); 0 }, 0, false); }
#[test]
fn sym_svc_sendreply() {
    clnt_stub(|| i64::from(rs::niji_compat_svc_sendreply(null_mut(), None, null_mut())), 0, false);
}
#[test]
fn sym_svc_unregister() { clnt_stub(|| { rs::niji_compat_svc_unregister(1, 1); 0 }, 0, false); }
#[test]
fn sym_svcauthdes_stats() { libc_obj("svcauthdes_stats"); }
#[test]
fn sym_svcerr_auth() { clnt_stub(|| { rs::niji_compat_svcerr_auth(null_mut(), 1); 0 }, 0, false); }
#[test]
fn sym_svcerr_decode() { clnt_stub(|| { rs::niji_compat_svcerr_decode(null_mut()); 0 }, 0, false); }
#[test]
fn sym_svcerr_noproc() { clnt_stub(|| { rs::niji_compat_svcerr_noproc(null_mut()); 0 }, 0, false); }
#[test]
fn sym_svcerr_noprog() { clnt_stub(|| { rs::niji_compat_svcerr_noprog(null_mut()); 0 }, 0, false); }
#[test]
fn sym_svcerr_progvers() { clnt_stub(|| { rs::niji_compat_svcerr_progvers(null_mut(), 1, 2); 0 }, 0, false); }
#[test]
fn sym_svcerr_systemerr() { clnt_stub(|| { rs::niji_compat_svcerr_systemerr(null_mut()); 0 }, 0, false); }
#[test]
fn sym_svcerr_weakauth() { clnt_stub(|| { rs::niji_compat_svcerr_weakauth(null_mut()); 0 }, 0, false); }
#[test]
fn sym_svcfd_create() { clnt_stub(|| i64::from(!rs::niji_compat_svcfd_create(0, 0, 0).is_null()), 0, true); }
#[test]
fn sym_svcraw_create() { clnt_stub(|| i64::from(!rs::niji_compat_svcraw_create().is_null()), 0, true); }
#[test]
fn sym_svctcp_create() { clnt_stub(|| i64::from(!rs::niji_compat_svctcp_create(-1, 0, 0).is_null()), 0, true); }
#[test]
fn sym_svcudp_bufcreate() { clnt_stub(|| i64::from(!rs::niji_compat_svcudp_bufcreate(-1, 0, 0).is_null()), 0, true); }
#[test]
fn sym_svcudp_create() { clnt_stub(|| i64::from(!rs::niji_compat_svcudp_create(-1).is_null()), 0, true); }
#[test]
fn sym_svcudp_enablecache() { clnt_stub(|| i64::from(rs::niji_compat_svcudp_enablecache(null_mut(), 16)), 0, false); }
#[test]
fn sym_svcunix_create() {
    clnt_stub(|| i64::from(!rs::niji_compat_svcunix_create(-1, 0, 0, null_mut()).is_null()), 0, true);
}
#[test]
fn sym_svcunixfd_create() { clnt_stub(|| i64::from(!rs::niji_compat_svcunixfd_create(0, 0, 0).is_null()), 0, true); }
#[test]
fn sym_user2netname() { auth_stub(|| i64::from(ra::niji_compat_user2netname(null_mut(), 0, null())), 0); }
#[test]
fn sym_writeColdStartFile() { nsl_sym("writeColdStartFile"); }
#[test]
fn sym_xdecrypt() { auth_stub(|| i64::from(ra::niji_compat_xdecrypt(null_mut(), null_mut())), 0); }
#[test]
fn sym_xdr_accepted_reply() { xdr_stub(|| l::niji_compat_xdr_accepted_reply(null_mut(), null_mut())); }
#[test]
fn sym_xdr_array() { xdr_stub(|| l::niji_compat_xdr_array(null_mut(), null_mut(), null_mut(), 0, 0, None)); }
#[test]
fn sym_xdr_authdes_cred() { xdr_stub(|| l::niji_compat_xdr_authdes_cred(null_mut(), null_mut())); }
#[test]
fn sym_xdr_authdes_verf() { xdr_stub(|| l::niji_compat_xdr_authdes_verf(null_mut(), null_mut())); }
#[test]
fn sym_xdr_authunix_parms() { xdr_stub(|| l::niji_compat_xdr_authunix_parms(null_mut(), null_mut())); }
#[test]
fn sym_xdr_bool() { xdr_rt(l::niji_compat_xdr_bool, 1i32); }
#[test]
fn sym_xdr_bytes() { xdr_bytes_check(); }
#[test]
fn sym_xdr_callhdr() { xdr_stub(|| l::niji_compat_xdr_callhdr(null_mut(), null_mut())); }
#[test]
fn sym_xdr_callmsg() { xdr_stub(|| l::niji_compat_xdr_callmsg(null_mut(), null_mut())); }
#[test]
fn sym_xdr_cback_data() { nsl_sym("xdr_cback_data"); }
#[test]
fn sym_xdr_char() { xdr_rt(l::niji_compat_xdr_char, 65i8); }
#[test]
fn sym_xdr_cryptkeyarg() { xdr_stub(|| l::niji_compat_xdr_cryptkeyarg(null_mut(), null_mut())); }
#[test]
fn sym_xdr_cryptkeyarg2() { xdr_stub(|| l::niji_compat_xdr_cryptkeyarg2(null_mut(), null_mut())); }
#[test]
fn sym_xdr_cryptkeyres() { xdr_stub(|| l::niji_compat_xdr_cryptkeyres(null_mut(), null_mut())); }
#[test]
fn sym_xdr_des_block() { xdr_stub(|| l::niji_compat_xdr_des_block(null_mut(), null_mut())); }
#[test]
fn sym_xdr_domainname() { nsl_sym("xdr_domainname"); }
#[test]
fn sym_xdr_double() { xdr_rt(l::niji_compat_xdr_double, 2.5f64); }
#[test]
fn sym_xdr_enum() { xdr_rt(l::niji_compat_xdr_enum, 7i32); }
#[test]
fn sym_xdr_float() { xdr_rt(l::niji_compat_xdr_float, 1.5f32); }
#[test]
fn sym_xdr_free() { l::niji_compat_xdr_free(None, null_mut()); libc_obj("xdr_free"); }
#[test]
fn sym_xdr_getcredres() { xdr_stub(|| l::niji_compat_xdr_getcredres(null_mut(), null_mut())); }
#[test]
fn sym_xdr_hyper() { xdr_rt(l::niji_compat_xdr_hyper, -123_456_789i64); }
#[test]
fn sym_xdr_int() { xdr_rt(l::niji_compat_xdr_int, -42i32); }
#[test]
fn sym_xdr_int16_t() { xdr_rt(l::niji_compat_xdr_int16_t, -1234i16); }
#[test]
fn sym_xdr_int32_t() { xdr_rt(l::niji_compat_xdr_int32_t, 0x1234_5678i32); }
#[test]
fn sym_xdr_int64_t() { xdr_rt(l::niji_compat_xdr_int64_t, 0x0102_0304_0506_0708i64); }
#[test]
fn sym_xdr_int8_t() { xdr_rt(l::niji_compat_xdr_int8_t, -5i8); }
#[test]
fn sym_xdr_key_netstarg() { xdr_stub(|| l::niji_compat_xdr_key_netstarg(null_mut(), null_mut())); }
#[test]
fn sym_xdr_key_netstres() { xdr_stub(|| l::niji_compat_xdr_key_netstres(null_mut(), null_mut())); }
#[test]
fn sym_xdr_keybuf() { xdr_stub(|| l::niji_compat_xdr_keybuf(null_mut(), null_mut())); }
#[test]
fn sym_xdr_keydat() { nsl_sym("xdr_keydat"); }
#[test]
fn sym_xdr_keystatus() { xdr_stub(|| l::niji_compat_xdr_keystatus(null_mut(), null_mut())); }
#[test]
fn sym_xdr_long() { xdr_rt(l::niji_compat_xdr_long, -99i64); }
#[test]
fn sym_xdr_longlong_t() { xdr_rt(l::niji_compat_xdr_longlong_t, -999_999i64); }
#[test]
fn sym_xdr_mapname() { nsl_sym("xdr_mapname"); }
#[test]
fn sym_xdr_netnamestr() { xdr_stub(|| l::niji_compat_xdr_netnamestr(null_mut(), null_mut())); }
#[test]
fn sym_xdr_netobj() { xdr_stub(|| l::niji_compat_xdr_netobj(null_mut(), null_mut())); }
#[test]
fn sym_xdr_obj_p() { nsl_sym("xdr_obj_p"); }
#[test]
fn sym_xdr_opaque() { xdr_opaque_check(); }
#[test]
fn sym_xdr_opaque_auth() { xdr_stub(|| l::niji_compat_xdr_opaque_auth(null_mut(), null_mut())); }
#[test]
fn sym_xdr_peername() { nsl_sym("xdr_peername"); }
#[test]
fn sym_xdr_pmap() { xdr_stub(|| l::niji_compat_xdr_pmap(null_mut(), null_mut())); }
#[test]
fn sym_xdr_pmaplist() { xdr_stub(|| l::niji_compat_xdr_pmaplist(null_mut(), null_mut())); }
#[test]
fn sym_xdr_pointer() { xdr_stub(|| l::niji_compat_xdr_pointer(null_mut(), null_mut(), 0, None)); }
#[test]
fn sym_xdr_quad_t() { xdr_rt(l::niji_compat_xdr_quad_t, 42_000_000i64); }
#[test]
fn sym_xdr_reference() { xdr_stub(|| l::niji_compat_xdr_reference(null_mut(), null_mut(), 0, None)); }
#[test]
fn sym_xdr_rejected_reply() { xdr_stub(|| l::niji_compat_xdr_rejected_reply(null_mut(), null_mut())); }
#[test]
fn sym_xdr_replymsg() { xdr_stub(|| l::niji_compat_xdr_replymsg(null_mut(), null_mut())); }
#[test]
fn sym_xdr_rmtcall_args() { xdr_stub(|| l::niji_compat_xdr_rmtcall_args(null_mut(), null_mut())); }
#[test]
fn sym_xdr_rmtcallres() { xdr_stub(|| l::niji_compat_xdr_rmtcallres(null_mut(), null_mut())); }
#[test]
fn sym_xdr_short() { xdr_rt(l::niji_compat_xdr_short, -321i16); }
#[test]
fn sym_xdr_sizeof() {
    errno::set_raw(0); assert_eq!((l::niji_compat_xdr_sizeof(None, null_mut()), errno::get()), (0, EOPNOTSUPP));
}
#[test]
fn sym_xdr_string() { xdr_string_check(false); }
#[test]
fn sym_xdr_u_char() { xdr_rt(l::niji_compat_xdr_u_char, 0xABu8); }
#[test]
fn sym_xdr_u_hyper() { xdr_rt(l::niji_compat_xdr_u_hyper, 0xFEDC_BA98_7654_3210u64); }
#[test]
fn sym_xdr_u_int() { xdr_rt(l::niji_compat_xdr_u_int, 0xDEAD_BEEFu32); }
#[test]
fn sym_xdr_u_long() { xdr_rt(l::niji_compat_xdr_u_long, 0x1234_5678u64); }
#[test]
fn sym_xdr_u_longlong_t() { xdr_rt(l::niji_compat_xdr_u_longlong_t, 0x1122_3344_5566_7788u64); }
#[test]
fn sym_xdr_u_quad_t() { xdr_rt(l::niji_compat_xdr_u_quad_t, 0x8877_6655_4433_2211u64); }
#[test]
fn sym_xdr_u_short() { xdr_rt(l::niji_compat_xdr_u_short, 0xBEEFu16); }
#[test]
fn sym_xdr_uint16_t() { xdr_rt(l::niji_compat_xdr_uint16_t, 0xCAFEu16); }
#[test]
fn sym_xdr_uint32_t() { xdr_rt(l::niji_compat_xdr_uint32_t, 0xCAFE_BABEu32); }
#[test]
fn sym_xdr_uint64_t() { xdr_rt(l::niji_compat_xdr_uint64_t, 0x0123_4567_89AB_CDEFu64); }
#[test]
fn sym_xdr_uint8_t() { xdr_rt(l::niji_compat_xdr_uint8_t, 0x5Au8); }
#[test]
fn sym_xdr_union() { xdr_stub(|| l::niji_compat_xdr_union(null_mut(), null_mut(), null_mut(), null(), None)); }
#[test]
fn sym_xdr_unixcred() { xdr_stub(|| l::niji_compat_xdr_unixcred(null_mut(), null_mut())); }
#[test]
fn sym_xdr_valdat() { nsl_sym("xdr_valdat"); }
#[test]
fn sym_xdr_vector() { xdr_stub(|| l::niji_compat_xdr_vector(null_mut(), null_mut(), 0, 0, None)); }
#[test]
fn sym_xdr_void() { assert_eq!(l::niji_compat_xdr_void(), 1); }
#[test]
fn sym_xdr_wrapstring() { xdr_string_check(true); }
#[test]
fn sym_xdr_yp_buf() { nsl_sym("xdr_yp_buf"); }
#[test]
fn sym_xdr_ypall() { nsl_sym("xdr_ypall"); }
#[test]
fn sym_xdr_ypbind_binding() { nsl_sym("xdr_ypbind_binding"); }
#[test]
fn sym_xdr_ypbind_resp() { nsl_sym("xdr_ypbind_resp"); }
#[test]
fn sym_xdr_ypbind_resptype() { nsl_sym("xdr_ypbind_resptype"); }
#[test]
fn sym_xdr_ypbind_setdom() { nsl_sym("xdr_ypbind_setdom"); }
#[test]
fn sym_xdr_ypdelete_args() { nsl_sym("xdr_ypdelete_args"); }
#[test]
fn sym_xdr_ypmap_parms() { nsl_sym("xdr_ypmap_parms"); }
#[test]
fn sym_xdr_ypmaplist() { nsl_sym("xdr_ypmaplist"); }
#[test]
fn sym_xdr_yppush_status() { nsl_sym("xdr_yppush_status"); }
#[test]
fn sym_xdr_yppushresp_xfr() { nsl_sym("xdr_yppushresp_xfr"); }
#[test]
fn sym_xdr_ypreq_key() { nsl_sym("xdr_ypreq_key"); }
#[test]
fn sym_xdr_ypreq_nokey() { nsl_sym("xdr_ypreq_nokey"); }
#[test]
fn sym_xdr_ypreq_xfr() { nsl_sym("xdr_ypreq_xfr"); }
#[test]
fn sym_xdr_ypresp_all() { nsl_sym("xdr_ypresp_all"); }
#[test]
fn sym_xdr_ypresp_key_val() { nsl_sym("xdr_ypresp_key_val"); }
#[test]
fn sym_xdr_ypresp_maplist() { nsl_sym("xdr_ypresp_maplist"); }
#[test]
fn sym_xdr_ypresp_master() { nsl_sym("xdr_ypresp_master"); }
#[test]
fn sym_xdr_ypresp_order() { nsl_sym("xdr_ypresp_order"); }
#[test]
fn sym_xdr_ypresp_val() { nsl_sym("xdr_ypresp_val"); }
#[test]
fn sym_xdr_ypresp_xfr() { nsl_sym("xdr_ypresp_xfr"); }
#[test]
fn sym_xdr_ypstat() { nsl_sym("xdr_ypstat"); }
#[test]
fn sym_xdr_ypupdate_args() { nsl_sym("xdr_ypupdate_args"); }
#[test]
fn sym_xdr_ypxfrstat() { nsl_sym("xdr_ypxfrstat"); }
#[test]
fn sym_xdrmem_create() { xdr_rt(l::niji_compat_xdr_int, 77i32); }
// §29.1 record and stdio streams, against spec/behaviour/xdr_streams.glibc.txt.
// The callbacks are C functions over the test thread's own pipe (a thread-local, so no pointer
// is read here); bytes cross through the memcpy export.
#[allow(clippy::unwrap_used, clippy::as_conversions, clippy::arithmetic_side_effects, unreachable_pub)]
mod xdr_streams {
    use core::cell::RefCell;
    use core::ffi::{c_char, c_int, c_uint};
    use niji_boundary::selftest::opaque;
    use niji_boundary::posix::s12_stdio as io;
    use niji_boundary::posix::s29_legacy::{Xdr, XdrOps};
    use niji_boundary::posix::s29_xdr_streams as xs;

    struct State {
        data: Vec<u8>,
        off: usize,
        chunk: usize,
        writes: Vec<Vec<u8>>,
        fail_writes: bool,
    }

    thread_local! {
        static PIPE: RefCell<State> = const { RefCell::new(State { data: Vec::new(), off: 0, chunk: 0, writes: Vec::new(), fail_writes: false }) };
    }

    /// The test thread's pipe (one at a time per test thread).
    pub struct Pipe;

    impl Pipe {
        pub fn writes(&self) -> Vec<Vec<u8>> {
            PIPE.with_borrow(|s| s.writes.clone())
        }
        pub fn fail_writes(&mut self) {
            PIPE.with_borrow_mut(|s| s.fail_writes = true);
        }
    }

    extern "C" fn rd(_h: *mut c_char, b: *mut c_char, n: c_int) -> c_int {
        PIPE.with_borrow_mut(|p| {
            let k = (p.data.len() - p.off).min(n as usize).min(p.chunk);
            if k == 0 {
                return -1;
            }
            opaque::memcpy(b.cast(), p.data.get(p.off..).unwrap_or_default().as_ptr().cast(), k);
            p.off += k;
            k as c_int
        })
    }

    extern "C" fn wr(_h: *mut c_char, b: *mut c_char, n: c_int) -> c_int {
        let mut v = vec![0u8; n as usize];
        opaque::memcpy(v.as_mut_ptr().cast(), b.cast_const().cast(), v.len());
        PIPE.with_borrow_mut(|p| {
            p.writes.push(v);
            if p.fail_writes { -1 } else { n }
        })
    }

    pub fn pipe(data: &str, chunk: usize) -> Pipe {
        PIPE.with_borrow_mut(|s| *s = State { data: hex(data), off: 0, chunk, writes: Vec::new(), fail_writes: false });
        Pipe
    }

    pub fn hex(s: &str) -> Vec<u8> {
        let s: Vec<u8> = s.bytes().filter(|b| *b != b' ').collect();
        s.chunks(2).map(|p| u8::from_str_radix(core::str::from_utf8(p).unwrap(), 16).unwrap()).collect()
    }

    pub fn unhex(b: &[u8]) -> String {
        b.iter().map(|c| format!("{c:02x}")).collect()
    }

    pub fn blank(op: c_int) -> Xdr {
        Xdr { x_op: op, x_ops: core::ptr::null(), x_public: core::ptr::null_mut(), x_private: core::ptr::null_mut(), x_base: core::ptr::null_mut(), x_handy: 0 }
    }

    pub fn rec(op: c_int, send: c_uint, _p: &mut Pipe) -> Xdr {
        let mut x = blank(op);
        xs::niji_compat_xdrrec_create(&mut x, send, 0, core::ptr::null_mut(), Some(rd), Some(wr));
        assert!(!x.x_ops.is_null(), "created");
        x
    }

    /// The stream's table, named by identity (x_ops is never read through here).
    pub fn ops(x: &Xdr) -> &'static XdrOps {
        [&xs::REC_OPS, &xs::STDIO_OPS].into_iter().find(|t| core::ptr::eq(*t, x.x_ops)).unwrap()
    }

    pub fn put(x: &mut Xdr, v: i32) -> c_int {
        (ops(x).x_putint32.unwrap())(x, &v)
    }

    /// "ok/value" as the probe prints it (the value stays 0x5a on failure).
    pub fn get(x: &mut Xdr) -> String {
        let mut v = 0x5a;
        let ok = (ops(x).x_getint32.unwrap())(x, &mut v);
        format!("{ok}/{v:x}")
    }

    pub fn destroy(x: &mut Xdr) {
        (ops(x).x_destroy.unwrap())(x)
    }

    pub fn tmp(name: &str, bytes: &[u8]) -> std::ffi::CString {
        let path = std::env::temp_dir().join(format!("niji-xdr-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        std::ffi::CString::new(path.to_str().unwrap()).unwrap()
    }

    pub use io::{fclose, fopen};
}

#[test]
fn sym_xdrrec_create() {
    use xdr_streams::*;
    // rec enc send=0 n=2 now=1: one write of the whole record.
    let mut p = pipe("", 64);
    let mut x = rec(0, 0, &mut p);
    assert_eq!((put(&mut x, 1), put(&mut x, 2)), (1, 1));
    assert_eq!(niji_boundary::posix::s29_xdr_streams::niji_compat_xdrrec_endofrecord(&mut x, 1), 1);
    assert_eq!(p.writes().iter().map(|w| unhex(w)).collect::<Vec<_>>(), ["800000080000000100000002"]);
    // rec enc inline8=ptr inline100000=NULL setpostn0=0
    let inline = ops(&x).x_inline.unwrap();
    assert!(!inline(&mut x, 8).is_null() && inline(&mut x, 100_000).is_null());
    assert_eq!((ops(&x).x_setpostn.unwrap())(&mut x, 0), 0);
    destroy(&mut x);
    // rec dec no-skip first=0/5a: a read before skiprecord fails.
    let mut p = pipe("80000004 00000001", 64);
    let mut x = rec(1, 0, &mut p);
    assert_eq!(get(&mut x), "0/5a");
    destroy(&mut x);
}

#[test]
fn sym_xdrrec_endofrecord() {
    use niji_boundary::posix::s29_xdr_streams::niji_compat_xdrrec_endofrecord as eor;
    use xdr_streams::*;
    // send=0 n=2 now=0: nothing written yet.
    let mut p = pipe("", 64);
    let mut x = rec(0, 0, &mut p);
    assert_eq!((put(&mut x, 1), put(&mut x, 2), eor(&mut x, 0)), (1, 1, 1));
    assert!(p.writes().is_empty());
    destroy(&mut x);
    // send=12 n=5 now=1: w24=8000001400000001...05
    let mut p = pipe("", 64);
    let mut x = rec(0, 12, &mut p);
    for v in 1..=5 {
        assert_eq!(put(&mut x, v), 1);
    }
    assert_eq!(eor(&mut x, 1), 1);
    assert_eq!(unhex(&p.writes().concat()), "800000140000000100000002000000030000000400000005");
    destroy(&mut x);
    // writefail: w8=8000000400000007 ok=1 eor=0
    let mut p = pipe("", 64);
    p.fail_writes();
    let mut x = rec(0, 0, &mut p);
    assert_eq!((put(&mut x, 7), eor(&mut x, 1)), (1, 0));
    assert_eq!(unhex(&p.writes().concat()), "8000000400000007");
    destroy(&mut x);
}

#[test]
fn sym_xdrrec_skiprecord() {
    use niji_boundary::posix::s29_xdr_streams::{niji_compat_xdrrec_eof as eof, niji_compat_xdrrec_skiprecord as skip};
    use xdr_streams::*;
    // rec dec one / one-chunk3 / two-frags: skip0=1 1/1 1/2, then skip=1 eof=1, next=0/5a5a.
    for (data, chunk) in [("80000008 00000001 00000002", 64), ("80000008 00000001 00000002", 3), ("00000004 00000001 80000004 00000002", 64)] {
        let mut p = pipe(data, chunk);
        let mut x = rec(1, 0, &mut p);
        assert_eq!(skip(&mut x), 1, "{data} chunk {chunk}");
        assert_eq!((get(&mut x), get(&mut x)), ("1/1".into(), "1/2".into()), "{data} chunk {chunk}");
        assert_eq!(get(&mut x), "0/5a", "past the record's end");
        assert_eq!((skip(&mut x), eof(&mut x)), (1, 1), "skip=1 eof=1 (the probe's argument order)");
        assert_eq!(get(&mut x), "0/5a", "next: no further record");
        destroy(&mut x);
    }
    // short-data: the record says 8 bytes, 4 come: 1/1, then the read fails.
    let mut p = pipe("80000008 00000001", 64);
    let mut x = rec(1, 0, &mut p);
    assert_eq!((skip(&mut x), get(&mut x), get(&mut x)), (1, "1/1".into(), "0/5a".into()));
    destroy(&mut x);
}

#[test]
fn sym_xdrrec_eof() {
    use niji_boundary::posix::s29_xdr_streams::{niji_compat_xdrrec_eof as eof, niji_compat_xdrrec_skiprecord as skip};
    use xdr_streams::*;
    // skip-unread: eof consumes the rest of the record; nothing buffered after it.
    let mut p = pipe("80000008 00000001 00000002", 64);
    let mut x = rec(1, 0, &mut p);
    assert_eq!((skip(&mut x), eof(&mut x)), (1, 1));
    destroy(&mut x);
    // two records buffered: after the first, eof is 0 (the second is in the buffer).
    let mut p = pipe("80000004 00000001 80000004 00000002", 64);
    let mut x = rec(1, 0, &mut p);
    assert_eq!((skip(&mut x), get(&mut x), eof(&mut x)), (1, "1/1".into(), 0));
    assert_eq!((skip(&mut x), get(&mut x), eof(&mut x)), (1, "1/2".into(), 1));
    destroy(&mut x);
}

#[test]
fn sym_xdrstdio_create() {
    use niji_boundary::posix::s29_xdr_streams::niji_compat_xdrstdio_create as create;
    use xdr_streams::*;
    // stdio enc ok=1 pos=4,24 inline=NULL setpostn0=1 pos=0 file(24)=...
    let path = tmp("enc", b"");
    let fp = fopen(path.as_ptr(), c"w+".as_ptr());
    assert!(!fp.is_null());
    let mut x = blank(0);
    create(&mut x, fp, 0);
    assert_eq!(put(&mut x, 9), 1);
    let getpostn = ops(&x).x_getpostn.unwrap();
    assert_eq!(getpostn(&x), 4);
    let o = ops(&x);
    assert_eq!((o.x_putbytes.unwrap())(&mut x, hex("0102030405060708").as_ptr().cast(), 8), 1);
    assert_eq!(put(&mut x, 5), 1);
    assert_eq!((o.x_putbytes.unwrap())(&mut x, hex("68656c6c6f000000").as_ptr().cast(), 8), 1);
    assert_eq!(getpostn(&x), 24);
    assert!((o.x_inline.unwrap())(&mut x, 4).is_null());
    assert_eq!(((o.x_setpostn.unwrap())(&mut x, 0), getpostn(&x)), (1, 0));
    destroy(&mut x);
    assert_eq!(fclose(fp), 0);
    let bytes = std::fs::read(path.to_str().unwrap()).unwrap();
    assert_eq!(unhex(&bytes), "0000000901020304050607080000000568656c6c6f000000");
    // stdio dec: 1:9, 8 bytes, then past the end 0 (value kept) at pos 24; a zero-length read succeeds.
    let fp = fopen(path.as_ptr(), c"r".as_ptr());
    let mut x = blank(1);
    create(&mut x, fp, 1);
    assert_eq!(get(&mut x), "1/9");
    let mut b = [0u8; 8];
    assert_eq!((ops(&x).x_getbytes.unwrap())(&mut x, b.as_mut_ptr().cast(), 8), 1);
    assert_eq!(unhex(&b), "0102030405060708");
    assert_eq!((get(&mut x), get(&mut x)), ("1/5".into(), "1/68656c6c".into()));
    assert_eq!((ops(&x).x_getbytes.unwrap())(&mut x, b.as_mut_ptr().cast(), 0), 1);
    assert_eq!((get(&mut x), get(&mut x), (ops(&x).x_getpostn.unwrap())(&x)), ("1/6f000000".into(), "0/5a".into(), 24));
    destroy(&mut x);
    assert_eq!(fclose(fp), 0);
    // stdio dec short: 6 bytes: 1:1, then 0 at pos 6.
    let path = tmp("short", &hex("00000001 0000"));
    let fp = fopen(path.as_ptr(), c"r".as_ptr());
    let mut x = blank(1);
    create(&mut x, fp, 1);
    assert_eq!((get(&mut x), get(&mut x), (ops(&x).x_getpostn.unwrap())(&x)), ("1/1".into(), "0/5a".into(), 6));
    destroy(&mut x);
    assert_eq!(fclose(fp), 0);
    let _ = std::fs::remove_file(path.to_str().unwrap());
}

/// no spec clause: re-entrant XDR calls (and destroy) inside `readit`/`writeit` callbacks must not
/// alias `RecState` or corrupt/UAF the stream.
#[test]
fn xdrrec_reentrant_callbacks_do_not_alias_or_corrupt() {
    use core::cell::Cell;
    use core::ffi::{c_char, c_int};
    use niji_boundary::posix::s29_legacy::Xdr;
    use niji_boundary::posix::s29_xdr_streams as xs;
    use niji_boundary::selftest::opaque;
    use xdr_streams::*;

    thread_local! {
        static TARGET_X: Cell<*mut Xdr> = const { Cell::new(core::ptr::null_mut()) };
        static HITS: Cell<u32> = const { Cell::new(0) };
        static DO_DESTROY: Cell<bool> = const { Cell::new(false) };
        static RD_DATA: core::cell::RefCell<(Vec<u8>, usize)> = const { core::cell::RefCell::new((Vec::new(), 0)) };
        static WR_DATA: core::cell::RefCell<Vec<Vec<u8>>> = const { core::cell::RefCell::new(Vec::new()) };
    }

    extern "C" fn reentrant_wr(_h: *mut c_char, b: *mut c_char, n: c_int) -> c_int {
        let len = usize::try_from(n).unwrap_or(0);
        let mut v = vec![0u8; len];
        if len > 0 {
            opaque::memcpy(v.as_mut_ptr().cast(), b.cast_const().cast(), len);
        }
        WR_DATA.with_borrow_mut(|w| w.push(v));
        let x = TARGET_X.get();
        if !x.is_null() {
            HITS.set(HITS.get().saturating_add(1));
            if DO_DESTROY.get() {
                (xs::REC_OPS.x_destroy.unwrap())(x);
            } else {
                let probe = 99i32;
                assert_eq!((xs::REC_OPS.x_putint32.unwrap())(x, &probe), 0, "re-entrant putint32 must fail");
                assert_eq!((xs::REC_OPS.x_getpostn.unwrap())(x), u32::MAX, "re-entrant getpostn must report unknown");
                assert!((xs::REC_OPS.x_inline.unwrap())(x, 4).is_null(), "re-entrant inline must return NULL");
                assert_eq!(xs::niji_compat_xdrrec_endofrecord(x, 1), 0, "re-entrant endofrecord must fail");
            }
        }
        n
    }

    extern "C" fn reentrant_rd(_h: *mut c_char, b: *mut c_char, n: c_int) -> c_int {
        let x = TARGET_X.get();
        if !x.is_null() {
            HITS.set(HITS.get().saturating_add(1));
            let mut probe = 0x5ai32;
            assert_eq!((xs::REC_OPS.x_getint32.unwrap())(x, &mut probe), 0, "re-entrant getint32 must fail");
            assert_eq!(probe, 0x5a);
            assert_eq!(xs::niji_compat_xdrrec_skiprecord(x), 0, "re-entrant skiprecord must fail");
            assert_eq!(xs::niji_compat_xdrrec_eof(x), 1, "re-entrant eof must report true");
        }
        RD_DATA.with_borrow_mut(|(data, off)| {
            let cap = usize::try_from(n).unwrap_or(0);
            let k = data.len().saturating_sub(*off).min(cap);
            if k == 0 {
                return -1;
            }
            opaque::memcpy(b.cast(), data.get(*off..).unwrap_or_default().as_ptr().cast(), k);
            *off = off.saturating_add(k);
            c_int::try_from(k).unwrap_or(-1)
        })
    }

    WR_DATA.with_borrow_mut(Vec::clear);
    HITS.set(0);
    DO_DESTROY.set(false);
    let mut x = blank(0);
    let xp: *mut Xdr = &raw mut x;
    xs::niji_compat_xdrrec_create(xp, 0, 0, core::ptr::null_mut(), Some(reentrant_rd), Some(reentrant_wr));
    TARGET_X.set(xp);
    let v42 = 42i32;
    assert_eq!((xs::REC_OPS.x_putint32.unwrap())(xp, &v42), 1);
    assert_eq!(xs::niji_compat_xdrrec_endofrecord(xp, 1), 1);
    assert_eq!(HITS.get(), 1);
    assert_eq!(WR_DATA.with_borrow(|w| w.iter().map(|b| unhex(b)).collect::<Vec<_>>()), ["800000040000002a"]);
    let v7 = 7i32;
    assert_eq!((xs::REC_OPS.x_putint32.unwrap())(xp, &v7), 1);
    assert_eq!(xs::niji_compat_xdrrec_endofrecord(xp, 1), 1);
    assert_eq!(HITS.get(), 2);
    TARGET_X.set(core::ptr::null_mut());
    (xs::REC_OPS.x_destroy.unwrap())(xp);

    RD_DATA.with_borrow_mut(|s| *s = (hex("80000008 0000000b 00000016"), 0));
    HITS.set(0);
    let mut x = blank(1);
    let xp: *mut Xdr = &raw mut x;
    xs::niji_compat_xdrrec_create(xp, 0, 0, core::ptr::null_mut(), Some(reentrant_rd), Some(reentrant_wr));
    TARGET_X.set(xp);
    assert_eq!(xs::niji_compat_xdrrec_skiprecord(xp), 1);
    let mut a = 0i32;
    let mut b = 0i32;
    assert_eq!((xs::REC_OPS.x_getint32.unwrap())(xp, &mut a), 1);
    assert_eq!((xs::REC_OPS.x_getint32.unwrap())(xp, &mut b), 1);
    assert_eq!((a, b), (0xb, 0x16));
    assert_eq!(HITS.get(), 1);
    TARGET_X.set(core::ptr::null_mut());
    (xs::REC_OPS.x_destroy.unwrap())(xp);

    WR_DATA.with_borrow_mut(Vec::clear);
    HITS.set(0);
    DO_DESTROY.set(true);
    let mut x = blank(0);
    let xp: *mut Xdr = &raw mut x;
    xs::niji_compat_xdrrec_create(xp, 0, 0, core::ptr::null_mut(), Some(reentrant_rd), Some(reentrant_wr));
    TARGET_X.set(xp);
    let v99 = 99i32;
    assert_eq!((xs::REC_OPS.x_putint32.unwrap())(xp, &v99), 1);
    assert_eq!(xs::niji_compat_xdrrec_endofrecord(xp, 1), 1);
    assert_eq!(HITS.get(), 1);
    TARGET_X.set(core::ptr::null_mut());
    DO_DESTROY.set(false);
    assert!(x.x_private.is_null(), "re-entrant destroy must detach x_private");
    let v1 = 1i32;
    assert_eq!((xs::REC_OPS.x_putint32.unwrap())(&raw mut x, &v1), 0, "subsequent calls on destroyed stream must fail");
}

/// no spec clause: `xdrrec` and `xdrstdio` ops reject NULL/unaligned pointers and allow zero-length NULL byte ops.
#[test]
fn xdr_streams_null_and_unaligned_pointers() {
    use core::ffi::{c_char, c_long};
    use niji_boundary::posix::s29_legacy::Xdr;
    use niji_boundary::posix::s29_xdr_streams as xs;
    use xdr_streams::*;

    let mut raw_xdr = [0u64; 16];
    let bad_xdr = raw_xdr.as_mut_ptr().cast::<u8>().wrapping_add(1).cast::<Xdr>();
    let mut raw_val = [0u64; 2];
    let bad_long = raw_val.as_mut_ptr().cast::<u8>().wrapping_add(1).cast::<c_long>();
    let bad_i32 = raw_val.as_mut_ptr().cast::<u8>().wrapping_add(1).cast::<i32>();
    let mut lv: c_long = 1;
    let mut iv: i32 = 2;

    xs::niji_compat_xdrrec_create(core::ptr::null_mut(), 0, 0, core::ptr::null_mut(), None, None);
    xs::niji_compat_xdrrec_create(bad_xdr, 0, 0, core::ptr::null_mut(), None, None);
    xs::niji_compat_xdrstdio_create(core::ptr::null_mut(), core::ptr::null_mut(), 0);
    xs::niji_compat_xdrstdio_create(bad_xdr, core::ptr::null_mut(), 0);

    let mut null_priv = blank(0);
    let mut bad_priv = blank(0);
    bad_priv.x_private = raw_val.as_mut_ptr().cast::<u8>().wrapping_add(1).cast::<c_char>();
    for x in [core::ptr::null_mut(), bad_xdr, &raw mut null_priv, &raw mut bad_priv] {
        assert_eq!((xs::REC_OPS.x_getlong.unwrap())(x, &mut lv), 0);
        assert_eq!((xs::REC_OPS.x_putlong.unwrap())(x, &lv), 0);
        assert_eq!((xs::REC_OPS.x_getint32.unwrap())(x, &mut iv), 0);
        assert_eq!((xs::REC_OPS.x_putint32.unwrap())(x, &iv), 0);
        assert_eq!((xs::REC_OPS.x_getbytes.unwrap())(x, core::ptr::null_mut(), 0), 0);
        assert_eq!((xs::REC_OPS.x_putbytes.unwrap())(x, core::ptr::null(), 0), 0);
        assert_eq!((xs::REC_OPS.x_getpostn.unwrap())(x), u32::MAX);
        assert!((xs::REC_OPS.x_inline.unwrap())(x, 4).is_null());
        assert_eq!(xs::niji_compat_xdrrec_endofrecord(x, 1), 0);
        assert_eq!(xs::niji_compat_xdrrec_skiprecord(x), 0);
        assert_eq!(xs::niji_compat_xdrrec_eof(x), 1);
        (xs::REC_OPS.x_destroy.unwrap())(x);
    }

    let mut p = pipe("80000008 00000001 00000002", 64);
    let mut x = rec(1, 0, &mut p);
    assert_eq!(xs::niji_compat_xdrrec_skiprecord(&mut x), 1);
    assert_eq!((xs::REC_OPS.x_getlong.unwrap())(&mut x, core::ptr::null_mut()), 0);
    assert_eq!((xs::REC_OPS.x_getlong.unwrap())(&mut x, bad_long), 0);
    assert_eq!((xs::REC_OPS.x_putlong.unwrap())(&mut x, core::ptr::null()), 0);
    assert_eq!((xs::REC_OPS.x_putlong.unwrap())(&mut x, bad_long.cast_const()), 0);
    assert_eq!((xs::REC_OPS.x_getint32.unwrap())(&mut x, core::ptr::null_mut()), 0);
    assert_eq!((xs::REC_OPS.x_getint32.unwrap())(&mut x, bad_i32), 0);
    assert_eq!((xs::REC_OPS.x_putint32.unwrap())(&mut x, core::ptr::null()), 0);
    assert_eq!((xs::REC_OPS.x_putint32.unwrap())(&mut x, bad_i32.cast_const()), 0);
    assert_eq!((xs::REC_OPS.x_getbytes.unwrap())(&mut x, core::ptr::null_mut(), 0), 1);
    assert_eq!((xs::REC_OPS.x_putbytes.unwrap())(&mut x, core::ptr::null(), 0), 1);
    assert_eq!((xs::REC_OPS.x_getbytes.unwrap())(&mut x, core::ptr::null_mut(), 4), 0);
    assert_eq!((xs::REC_OPS.x_putbytes.unwrap())(&mut x, core::ptr::null(), 4), 0);
    assert_eq!(get(&mut x), "1/1");
    destroy(&mut x);

    for x in [core::ptr::null_mut(), bad_xdr, &raw mut null_priv] {
        assert_eq!((xs::STDIO_OPS.x_getlong.unwrap())(x, &mut lv), 0);
        assert_eq!((xs::STDIO_OPS.x_putlong.unwrap())(x, &lv), 0);
        assert_eq!((xs::STDIO_OPS.x_getint32.unwrap())(x, &mut iv), 0);
        assert_eq!((xs::STDIO_OPS.x_putint32.unwrap())(x, &iv), 0);
        assert_eq!((xs::STDIO_OPS.x_getbytes.unwrap())(x, core::ptr::null_mut(), 0), 0);
        assert_eq!((xs::STDIO_OPS.x_putbytes.unwrap())(x, core::ptr::null(), 0), 0);
        assert_eq!((xs::STDIO_OPS.x_getpostn.unwrap())(x), u32::MAX);
        assert_eq!((xs::STDIO_OPS.x_setpostn.unwrap())(x, 0), 0);
        (xs::STDIO_OPS.x_destroy.unwrap())(x);
    }

    let path = tmp("nullcheck", &hex("00000005"));
    let fp = fopen(path.as_ptr(), c"r".as_ptr());
    assert!(!fp.is_null());
    let mut sx = blank(1);
    xs::niji_compat_xdrstdio_create(&mut sx, fp, 1);
    assert_eq!((xs::STDIO_OPS.x_getlong.unwrap())(&mut sx, core::ptr::null_mut()), 0);
    assert_eq!((xs::STDIO_OPS.x_getlong.unwrap())(&mut sx, bad_long), 0);
    assert_eq!((xs::STDIO_OPS.x_getint32.unwrap())(&mut sx, core::ptr::null_mut()), 0);
    assert_eq!((xs::STDIO_OPS.x_getint32.unwrap())(&mut sx, bad_i32), 0);
    assert_eq!((xs::STDIO_OPS.x_getbytes.unwrap())(&mut sx, core::ptr::null_mut(), 0), 1);
    assert_eq!((xs::STDIO_OPS.x_getbytes.unwrap())(&mut sx, core::ptr::null_mut(), 4), 0);
    assert_eq!(get(&mut sx), "1/5");
    destroy(&mut sx);
    assert_eq!(fclose(fp), 0);
    let _ = std::fs::remove_file(path.to_str().unwrap());
}
#[test]
fn sym_xencrypt() { auth_stub(|| i64::from(ra::niji_compat_xencrypt(null_mut(), null_mut())), 0); }
#[test]
fn sym_xprt_register() { clnt_stub(|| { rs::niji_compat_xprt_register(null_mut()); 0 }, 0, false); }
#[test]
fn sym_xprt_unregister() { clnt_stub(|| { rs::niji_compat_xprt_unregister(null_mut()); 0 }, 0, false); }
#[test]
fn sym_yp_all() { nsl_sym("yp_all"); }
#[test]
fn sym_yp_bind() { nsl_sym("yp_bind"); }
#[test]
fn sym___yp_check() { nsl_sym("__yp_check"); }
#[test]
fn sym_yp_first() { nsl_sym("yp_first"); }
#[test]
fn sym_yp_get_default_domain() { nsl_sym("yp_get_default_domain"); }
#[test]
fn sym_yp_maplist() { nsl_sym("yp_maplist"); }
#[test]
fn sym_yp_master() { nsl_sym("yp_master"); }
#[test]
fn sym_yp_match() { nsl_sym("yp_match"); }
#[test]
fn sym_yp_next() { nsl_sym("yp_next"); }
#[test]
fn sym_yp_order() { nsl_sym("yp_order"); }
#[test]
fn sym_yp_unbind() { nsl_sym("yp_unbind"); }
#[test]
fn sym_yp_update() { nsl_sym("yp_update"); }
#[test]
fn sym_ypbinderr_string() { nsl_sym("ypbinderr_string"); }
#[test]
fn sym_yperr_string() { nsl_sym("yperr_string"); }
#[test]
fn sym_ypprot_err() { nsl_sym("ypprot_err"); }
