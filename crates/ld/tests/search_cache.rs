//! Library search, the cache reader and `--list` (plan/ph14/design.md §4 and §19,
//! D-27.16): the search order with recorded candidate paths, the secure-mode rules of
//! spec/security/threat-model.md "The dynamic loader" that concern search (rules 1, 2, 3, 5, 9 and
//! 11), the cache reader over hand-built files (Appendix D.3) and a corrupt-cache corpus, and
//! the built `ld.so --list` against the reference loader's for objects that are not libniji's.
//!
//! Clause: s27_1_c_1_1 (path search order). Pure tests take `Native` as an x86_64 table and say so;
//! the product tests skip (with the reason) when `cc`, the product or the reference loader is absent.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

use std::path::{Path, PathBuf};
#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
#[path = "../../core/tests/support/contain.rs"]
mod contain;
use scratch::Scratch;
use std::process::Command;

use niji_ld::arch::{Arch, Native};
use niji_ld::cache::{compare, Cache};
use niji_ld::search::{self, Ctx, PlatformRef, Scope, PREFIX};

const V3: &[&[u8]] = &[b"x86-64-v3", b"x86-64-v2"];

/// A new-format cache: entries `(flags, key, value, hwcaps index)` in file order, hwcaps names.
fn cache_file(entries: &[(u32, &str, &str, Option<u32>)], names: &[&str]) -> Vec<u8> {
    let strings_at = 48 + 24 * entries.len();
    let mut strings = Vec::new();
    let put = |s: &str, strings: &mut Vec<u8>| {
        let at = strings_at + strings.len();
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
        u32::try_from(at).unwrap()
    };
    let mut ents = Vec::new();
    for (flags, key, value, hw) in entries {
        let (k, v) = (put(key, &mut strings), put(value, &mut strings));
        ents.extend_from_slice(&flags.to_le_bytes());
        ents.extend_from_slice(&k.to_le_bytes());
        ents.extend_from_slice(&v.to_le_bytes());
        ents.extend_from_slice(&0u32.to_le_bytes());
        ents.extend_from_slice(&hw.map_or(0, |i| (1u64 << 62) | u64::from(i)).to_le_bytes());
    }
    let name_offs: Vec<u32> = names.iter().map(|n| put(n, &mut strings)).collect();
    let mut f = b"glibc-ld.so.cache1.1".to_vec();
    f.extend_from_slice(&u32::try_from(entries.len()).unwrap().to_le_bytes());
    f.extend_from_slice(&u32::try_from(strings.len()).unwrap().to_le_bytes());
    f.extend_from_slice(&[2, 0, 0, 0]);
    let ext = (strings_at + strings.len()).next_multiple_of(4);
    f.extend_from_slice(&u32::try_from(if names.is_empty() { 0 } else { ext }).unwrap().to_le_bytes());
    f.extend_from_slice(&[0; 12]);
    f.extend_from_slice(&ents);
    f.extend_from_slice(&strings);
    if !names.is_empty() {
        f.resize(ext, 0);
        let array = ext + 8 + 16;
        for w in [0xeaa4_2174u32, 1, 1, 0, u32::try_from(array).unwrap(), u32::try_from(4 * names.len()).unwrap()] {
            f.extend_from_slice(&w.to_le_bytes());
        }
        for o in name_offs {
            f.extend_from_slice(&o.to_le_bytes());
        }
    }
    f
}

fn ctx<'a>(secure: bool, library_path: Option<&'a [u8]>, cache: Option<&'a Cache<'a>>) -> Ctx<'a> {
    Ctx { secure, library_path, origin_path: None, platform: "haswell".into(), hwcaps: &[], cache: cache.into(), libs_log: None }
}

/// Every candidate path the search tries for `name`, in order (nothing is found).
fn candidates(name: &str, chain: &[Scope<'_>], c: &Ctx<'_>) -> Vec<String> {
    let mut seen = Vec::new();
    let found = search::search::<Native>(name.as_bytes(), chain, c, &mut |p, _| {
        seen.push(String::from_utf8(p.as_bytes().to_vec()).unwrap());
        false
    });
    assert!(!found);
    seen
}

const FLAGS: u32 = <Native as Arch>::CACHE_FLAGS;

/// s27_1_c_1_1 (the cache step), Appendix D.3.1/D.3.3: entries of another architecture are skipped; the best
/// supported hwcaps entry before the first plain one wins; else the plain one. x86_64 table.
#[test]
fn cache_lookup_arch_flag_and_hwcaps() {
    let f = cache_file(
        &[
            (0x0803, "libv.so.1", "/x32/libv.so.1", None),
            (FLAGS, "libv.so.1", "/d/glibc-hwcaps/x86-64-v2/libv.so.1", Some(1)),
            (FLAGS, "libv.so.1", "/d/glibc-hwcaps/x86-64-v3/libv.so.1", Some(0)),
            (FLAGS, "libv.so.1", "/d/libv.so.1", None),
            (0x0003, "libonly32.so", "/32/libonly32.so", None),
        ],
        &["x86-64-v3", "x86-64-v2"],
    );
    let c = Cache::parse(&f).expect("well-formed cache");
    let get = |n: &str, hw: &[&[u8]]| c.lookup(n.as_bytes(), FLAGS, hw).map(|p| String::from_utf8(p.to_vec()).unwrap());
    assert_eq!(get("libv.so.1", V3).as_deref(), Some("/d/glibc-hwcaps/x86-64-v3/libv.so.1"));
    assert_eq!(get("libv.so.1", &[b"x86-64-v2"]).as_deref(), Some("/d/glibc-hwcaps/x86-64-v2/libv.so.1"));
    assert_eq!(get("libv.so.1", &[]).as_deref(), Some("/d/libv.so.1"), "no hwcaps supported: the plain entry, never the other arch's");
    assert_eq!(get("libonly32.so", V3), None, "an entry of another architecture is never taken");
}

/// s27_1_c_1_1 (the cache step), Appendix D.3.3: the numeric key comparison, and lookups in a sorted (descending) cache.
#[test]
fn cache_numeric_compare_and_sorted_search() {
    use std::cmp::Ordering::*;
    assert_eq!(compare(b"lib10.so", b"lib9.so"), Greater);
    assert_eq!(compare(b"libv.so.1.09", b"libv.so.1.9"), Equal);
    assert_eq!(compare(b"libv.so.1", b"libv.so.a"), Greater);
    assert_eq!(compare(b"libab.so", b"libab.so.1"), Less);
    let keys = ["lib10.so", "lib9.so", "libv.so.2", "libv.so.1.10", "libv.so.a", "libab.so.1", "libab.so", "libZed.so.1"];
    for w in keys.windows(2) {
        assert_eq!(compare(w[0].as_bytes(), w[1].as_bytes()), Greater, "{w:?}");
    }
    let entries: Vec<_> = keys.iter().map(|k| (FLAGS, *k, *k, None)).collect();
    let paths: Vec<String> = keys.iter().map(|k| format!("/l/{k}")).collect();
    let entries: Vec<_> = entries.iter().zip(&paths).map(|(e, p)| (e.0, e.1, p.as_str(), e.3)).collect();
    let f = cache_file(&entries, &[]);
    let c = Cache::parse(&f).unwrap();
    for k in keys {
        assert_eq!(c.lookup(k.as_bytes(), FLAGS, V3), Some(format!("/l/{k}").as_bytes()), "{k}");
    }
    assert_eq!(c.lookup(b"libnone.so", FLAGS, V3), None);
}

/// s27_1_c_1_1 (the cache step), Appendix D.3.3, D-X.287: numeric-tie keys under `compare`
/// (`libv.so.1.09` beside `libv.so.1.9`) sit adjacent in the sorted cache, but `Cache::lookup`
/// matches exact key bytes so a neighbor never shadows or terminates the scan (plain or hwcaps),
/// and an absent numeric tie (`libv.so.1.009`) returns `None`. x86_64 table.
#[test]
fn cache_lookup_exact_key() {
    let get = |c: &Cache<'_>, n: &str, flags: u32, hw: &[&[u8]]| {
        c.lookup(n.as_bytes(), flags, hw).map(|p| String::from_utf8(p.to_vec()).unwrap())
    };
    // Plain numeric tie: `libv.so.1.09` sits ahead of `libv.so.1.9` in D.3.3 order.
    let plain = cache_file(
        &[
            (FLAGS, "libv.so.2", "/opt/sort/libv.so.2", None),
            (FLAGS, "libv.so.1.09", "/opt/sort/libv.so.1.09", None),
            (FLAGS, "libv.so.1.9", "/opt/sort/libv.so.1.9", None),
            (FLAGS, "libv.so.1.8", "/opt/sort/libv.so.1.8", None),
        ],
        &[],
    );
    let c = Cache::parse(&plain).expect("well-formed plain tie cache");
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, &[]).as_deref(), Some("/opt/sort/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, V3).as_deref(), Some("/opt/sort/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.09", FLAGS, &[]).as_deref(), Some("/opt/sort/libv.so.1.09"));
    assert_eq!(get(&c, "libv.so.1.09", FLAGS, V3).as_deref(), Some("/opt/sort/libv.so.1.09"));
    assert_eq!(get(&c, "libv.so.1.009", FLAGS, &[]), None, "absent numeric tie returns None");
    assert_eq!(get(&c, "libv.so.1.009", FLAGS, V3), None, "absent numeric tie returns None with hwcaps");

    // Hwcaps + plain numeric tie across two directories: `libv.so.1.09`'s higher-rank hwcaps
    // and plain entries must neither win nor end the scan for `libv.so.1.9`.
    let by_dir = cache_file(
        &[
            (FLAGS, "libv.so.1.09", "/d0/glibc-hwcaps/x86-64-v3/libv.so.1.09", Some(0)),
            (FLAGS, "libv.so.1.09", "/d0/libv.so.1.09", None),
            (FLAGS, "libv.so.1.9", "/d1/glibc-hwcaps/x86-64-v2/libv.so.1.9", Some(1)),
            (FLAGS, "libv.so.1.9", "/d1/libv.so.1.9", None),
        ],
        &["x86-64-v3", "x86-64-v2"],
    );
    let c = Cache::parse(&by_dir).expect("well-formed multi-dir hwcaps tie cache");
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, V3).as_deref(), Some("/d1/glibc-hwcaps/x86-64-v2/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, &[]).as_deref(), Some("/d1/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.09", FLAGS, V3).as_deref(), Some("/d0/glibc-hwcaps/x86-64-v3/libv.so.1.09"));
    assert_eq!(get(&c, "libv.so.1.09", FLAGS, &[b"x86-64-v2"]).as_deref(), Some("/d0/libv.so.1.09"));
    assert_eq!(get(&c, "libv.so.1.009", FLAGS, V3), None);

    // Same directory (hwcaps of both keys ahead of plain of both keys, as the writer orders them).
    let interleaved = cache_file(
        &[
            (FLAGS, "libv.so.1.09", "/d0/glibc-hwcaps/x86-64-v3/libv.so.1.09", Some(0)),
            (FLAGS, "libv.so.1.9", "/d0/glibc-hwcaps/x86-64-v2/libv.so.1.9", Some(1)),
            (FLAGS, "libv.so.1.09", "/d0/libv.so.1.09", None),
            (FLAGS, "libv.so.1.9", "/d0/libv.so.1.9", None),
        ],
        &["x86-64-v3", "x86-64-v2"],
    );
    let c = Cache::parse(&interleaved).expect("well-formed interleaved hwcaps tie cache");
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, V3).as_deref(), Some("/d0/glibc-hwcaps/x86-64-v2/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, &[]).as_deref(), Some("/d0/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.09", FLAGS, V3).as_deref(), Some("/d0/glibc-hwcaps/x86-64-v3/libv.so.1.09"));
    assert_eq!(get(&c, "libv.so.1.09", FLAGS, &[b"x86-64-v2"]).as_deref(), Some("/d0/libv.so.1.09"));
    assert_eq!(get(&c, "libv.so.1.009", FLAGS, V3), None);

    // Other-architecture entry for the exact key beside a numeric-tie neighbor.
    let mixed_arch = cache_file(
        &[
            (FLAGS, "libv.so.1.09", "/d0/libv.so.1.09", None),
            (0x0803, "libv.so.1.9", "/x32/libv.so.1.9", None),
            (FLAGS, "libv.so.1.9", "/d0/libv.so.1.9", None),
        ],
        &[],
    );
    let c = Cache::parse(&mixed_arch).expect("well-formed mixed-arch tie cache");
    assert_eq!(get(&c, "libv.so.1.9", FLAGS, &[]).as_deref(), Some("/d0/libv.so.1.9"));
    assert_eq!(get(&c, "libv.so.1.9", 0x0803, &[]).as_deref(), Some("/x32/libv.so.1.9"));
}

/// s27_1_c_1_1 (the cache step), threat model rule 5: a truncated or corrupted cache is "no cache" or "not found", never a crash
/// or a read outside the file; old and compat files are not read.
#[test]
fn cache_corrupt_corpus_refused() {
    let f = cache_file(&[(FLAGS, "liba.so.1", "/x/liba.so.1", Some(0)), (FLAGS, "liba.so.1", "/y/liba.so.1", None)], &["x86-64-v2"]);
    // Appendix D.3.1: the string table follows the entries; every path returned lies inside it.
    let probe = |b: &[u8]| {
        if let Some(c) = Cache::parse(b) {
            let nlibs = usize::try_from(u32::from_le_bytes(b[20..24].try_into().unwrap())).unwrap();
            let table = 48 + 24 * nlibs..48 + 24 * nlibs + usize::try_from(u32::from_le_bytes(b[24..28].try_into().unwrap())).unwrap();
            for hw in [&[][..], V3] {
                if let Some(p) = c.lookup(b"liba.so.1", FLAGS, hw) {
                    let at = (p.as_ptr() as usize).wrapping_sub(b.as_ptr() as usize);
                    assert!(p.starts_with(b"/") && table.contains(&at) && at + p.len() < table.end, "a path from inside the string table: {at} not in {table:?}");
                }
            }
        }
    };
    // A value offset into the entry table at bytes that read as an absolute path (entry 1's
    // osversion word holds "/ev\0"): outside the string table, so the entry is inconsistent.
    let mut inside = f.clone();
    inside[48 + 24 + 12..48 + 24 + 16].copy_from_slice(b"/ev\0");
    inside[48 + 24 + 8..48 + 24 + 12].copy_from_slice(&u32::try_from(48 + 24 + 12).unwrap().to_le_bytes());
    probe(&inside);
    assert_eq!(Cache::parse(&inside).and_then(|c| c.lookup(b"liba.so.1", FLAGS, &[])), None, "a path from inside the entry table");
    for cut in 0..f.len() {
        probe(&f[..cut]);
        if cut < 48 + 48 {
            assert!(Cache::parse(&f[..cut]).is_none(), "cut at {cut}: the string table is incomplete");
        }
    }
    for at in (20..f.len() - 3).step_by(4) {
        // 48: the first entry's bytes, outside the string table.
        for wild in [0xffff_fff0u32, u32::try_from(f.len()).unwrap() - 1, 47, 48, 0x8000_0000] {
            let mut g = f.clone();
            g[at..at + 4].copy_from_slice(&wild.to_le_bytes());
            probe(&g);
        }
    }
    let mut old = b"ld.so-1.7.0\0".to_vec();
    old.extend_from_slice(&f);
    assert!(Cache::parse(&old).is_none(), "old and compat files are not read");
    assert!(Cache::parse(&[]).is_none());
}

/// s27_1_c_1_1: RPATH (requester, then its loader), LD_LIBRARY_PATH, RUNPATH, the cache, the
/// default directories; hwcaps subdirectories before each directory; RPATH ignored under RUNPATH.
#[test]
fn search_order() {
    let f = cache_file(&[(FLAGS, "libq.so.1", "/cached/libq.so.1", None)], &[]);
    let c = Cache::parse(&f).unwrap();
    let lib = Scope { rpath: Some(b"/r1"), runpath: None, origin: Some(b"/o/lib") };
    let prog = Scope { rpath: Some(b"/r0:$ORIGIN/$LIB"), runpath: None, origin: Some(b"/o") };
    let mut x = ctx(false, Some(b"/e1;/e2"), Some(&c));
    x.hwcaps = &[b"x86-64-v2"];
    let got = candidates("libq.so.1", &[lib, prog], &x);
    let lib_dir = format!("/o/{}", Native::LIB);
    let mut want: Vec<String> = Vec::new();
    for d in ["/r1", "/r0", lib_dir.as_str(), "/e1", "/e2"] {
        want.push(format!("{d}/glibc-hwcaps/x86-64-v2/libq.so.1"));
        want.push(format!("{d}/libq.so.1"));
    }
    want.push("/cached/libq.so.1".into());
    assert_eq!(&got[..want.len()], &want[..]);
    if PREFIX == "/" {
        let defaults: Vec<_> = got[want.len()..].iter().filter(|p| !p.contains("glibc-hwcaps")).cloned().collect();
        let sys: Vec<_> = Native::SYSTEM_DIRS.iter().map(|d| format!("{d}/libq.so.1")).collect();
        assert_eq!(defaults, sys);
    }
    let with_runpath = Scope { rpath: Some(b"/r1"), runpath: Some(b"/u1"), origin: None };
    let got = candidates("libq.so.1", &[with_runpath, prog], &ctx(false, None, None));
    assert_eq!(got.first().map(String::as_str), Some("/u1/libq.so.1"), "RUNPATH present: no RPATH at all");
    let rel = Scope { rpath: Some(b":rel"), runpath: None, origin: None };
    let got = candidates("libq.so.1", &[rel], &ctx(false, None, None));
    assert_eq!(&got[..2], ["./libq.so.1", "rel/libq.so.1"], "outside secure mode: empty = current directory");
}

/// s27_1_c_1_1, s27_1_c_7, threat model rule 9: empty search lists (`LD_LIBRARY_PATH=""`,
/// `DT_RPATH=""`, `DT_RUNPATH=""`) search no directory and never expand to the current directory
/// (including for pinned sonames), whereas non-empty lists containing empty elements (`":"`)
/// still search the current directory outside secure mode and remain ignored in secure mode.
#[test]
fn search_empty_lists_refuse_cwd_while_colon_searches_cwd() {
    let dirs_of = |chain: &[Scope<'_>], c: &Ctx<'_>| {
        let mut out = Vec::new();
        search::dirs::<Native>(chain, c, &mut |d| {
            out.push(String::from_utf8(d.to_vec()).unwrap());
            core::ops::ControlFlow::Continue(())
        });
        out
    };
    let empty_rpath = Scope { rpath: Some(b""), runpath: None, origin: None };
    let empty_runpath = Scope { rpath: None, runpath: Some(b""), origin: None };
    let plain = ctx(false, None, None);
    let empty_env = ctx(false, Some(b""), None);
    for (label, chain, c) in [
        ("LD_LIBRARY_PATH=\"\"", &[Scope::default()][..], &empty_env),
        ("DT_RPATH=\"\"", &[empty_rpath][..], &plain),
        ("DT_RUNPATH=\"\"", &[empty_runpath][..], &plain),
    ] {
        let got = candidates("libq.so.1", chain, c);
        assert!(
            !got.iter().any(|p| p == "./libq.so.1" || p.starts_with("./")),
            "{label} must not search CWD: {got:?}"
        );
        let got_dirs = dirs_of(chain, c);
        assert!(
            !got_dirs.iter().any(|d| d == "."),
            "{label} dirs must not list CWD: {got_dirs:?}"
        );
    }
    let mut own = search::PathBuf::default();
    assert!(search::own_lib(b"libc.so.6", &mut own));
    let own = String::from_utf8(own.as_bytes().to_vec()).unwrap();
    assert_eq!(candidates("libc.so.6", &[Scope::default()], &empty_env), std::slice::from_ref(&own));

    let colon_env = ctx(false, Some(b":"), None);
    let colon_sec = ctx(true, Some(b":"), None);
    assert_eq!(candidates("libq.so.1", &[Scope::default()], &colon_env).first().map(String::as_str), Some("./libq.so.1"));
    assert_eq!(dirs_of(&[Scope::default()], &colon_env).first().map(String::as_str), Some("."));
    assert_eq!(candidates("libc.so.6", &[Scope::default()], &colon_env).first().map(String::as_str), Some("./libc.so.6"));
    assert_eq!(candidates("libc.so.6", &[Scope::default()], &colon_sec), [own]);
    let colon_rpath = Scope { rpath: Some(b":"), runpath: None, origin: None };
    let colon_runpath = Scope { rpath: None, runpath: Some(b":"), origin: None };
    assert_eq!(candidates("libq.so.1", &[colon_rpath], &plain).first().map(String::as_str), Some("./libq.so.1"));
    assert_eq!(candidates("libq.so.1", &[colon_runpath], &plain).first().map(String::as_str), Some("./libq.so.1"));
    assert!(!candidates("libq.so.1", &[colon_runpath], &ctx(true, None, None)).iter().any(|p| p.starts_with("./")));

    let env_empty = niji_ld::start::ld_env([&b"LD_LIBRARY_PATH="[..], b"LD_LIBRARY_PATH=/later"]);
    assert_eq!(env_empty.library_path, None);
    let env_colon = niji_ld::start::ld_env([&b"LD_LIBRARY_PATH=:"[..]]);
    assert_eq!(env_colon.library_path, Some(&b":"[..]));
    let env_dir = niji_ld::start::ld_env([&b"LD_LIBRARY_PATH=/opt/lib"[..]]);
    assert_eq!(env_dir.library_path, Some(&b"/opt/lib"[..]));
}

/// s27_1_c_7 (`RTLD_DI_SERINFO` lists the search path; spec/behaviour/dynlink.md "dladdr and dlinfo"):
/// `search::dirs` gives exactly the directories `search` tries for a bare name, in its order, without
/// the cache and the hwcaps subdirectories, in plain and secure mode, with RPATH chains and RUNPATH.
#[test]
fn search_dirs_follow_the_search() {
    let lib = Scope { rpath: Some(b"/r1"), runpath: None, origin: Some(b"/o/lib") };
    let prog = Scope { rpath: Some(b"/r0:$ORIGIN/$LIB::rel"), runpath: None, origin: Some(b"/o") };
    let ru = Scope { rpath: Some(b"/ignored"), runpath: Some(b"/u1:$ORIGIN/x:$BAD/y"), origin: Some(b"/o/ru") };
    let prog_ru = Scope { rpath: None, runpath: Some(b"/pu"), origin: Some(b"/o") };
    for x in [ctx(false, Some(b"/e1;/e2:"), None), ctx(true, Some(b"/e1"), None)] {
        for chain in [&[lib, prog][..], &[ru, prog][..], &[lib, prog_ru][..], &[prog][..]] {
            let mut got = Vec::new();
            search::dirs::<Native>(chain, &x, &mut |d| {
                got.push(format!("{}/libq.so.1", String::from_utf8(d.to_vec()).unwrap()));
                core::ops::ControlFlow::Continue(())
            });
            let want: Vec<String> = candidates("libq.so.1", chain, &x).into_iter().map(|p| p.replace("/./", "/")).collect();
            let got: Vec<String> = got.into_iter().map(|p| p.replace("/./", "/")).collect();
            assert_eq!(got, want, "chain {chain:?} secure {}", x.secure);
        }
    }
    let mut first = Vec::new();
    search::dirs::<Native>(&[lib, prog], &ctx(false, None, None), &mut |d| {
        first.push(d.to_vec());
        core::ops::ControlFlow::Break(())
    });
    assert_eq!(first, [b"/r1".to_vec()], "breaking stops the walk");
}

/// s27_1_c_1_1, threat model rules 1-3 and 5 in a secure process: LD_LIBRARY_PATH ignored, `$ORIGIN` only in a
/// trusted directory, empty and relative elements skipped, `$LIB` fixed.
#[test]
fn search_secure_rules() {
    let untrusted = Scope { rpath: None, runpath: Some(b"$ORIGIN/sub::rel:${ORIGIN}:/abs/$LIB"), origin: Some(b"/tmp/evil") };
    let x = ctx(true, Some(b"/env1:/env2"), None);
    let got = candidates("libq.so.1", &[untrusted], &x);
    assert!(got.iter().all(|p| p.starts_with('/')), "secure: only absolute candidates: {got:?}");
    assert!(!got.iter().any(|p| p.contains("/env")), "secure: LD_LIBRARY_PATH is never read: {got:?}");
    assert!(!got.iter().any(|p| p.contains("/tmp/evil")), "secure: $ORIGIN in an untrusted directory is not used: {got:?}");
    assert_eq!(got.first().map(String::as_str), Some(format!("/abs/{}/libq.so.1", Native::LIB).as_str()));
    if PREFIX == "/" {
        // For prefix `/` the trusted directories are exactly the default ones.
        assert!(Native::SYSTEM_DIRS.iter().all(|d| search::trusted::<Native>(d.as_bytes())), "every default directory is trusted");
        for t in ["/lib64", "/usr/lib64", "/usr/local/lib", "/lib/x86_64-linux-gnu/sub"] {
            assert!(!search::trusted::<Native>(t.as_bytes()), "{t} is not a default directory, so not trusted");
        }
        let t = Native::SYSTEM_DIRS[0];
        let trusted = Scope { rpath: None, runpath: Some(b"$ORIGIN/sub"), origin: Some(t.as_bytes()) };
        let got = candidates("libq.so.1", &[trusted], &x);
        assert_eq!(got.first(), Some(&format!("{t}/sub/libq.so.1")), "a trusted $ORIGIN is used");
    }
    let open = candidates("libq.so.1", &[untrusted], &ctx(false, Some(b"/env1"), None));
    assert!(open.iter().any(|p| p.starts_with("/tmp/evil/sub/")) && open.iter().any(|p| p.starts_with("/env1/")));
}

/// s27_1_c_1_1, threat model rules 2 and 3: in secure mode (`AT_SECURE=1`), `search::expand` and
/// `search::search` reject relative slash-containing paths, `..` path-traversal components, and
/// non-leading or non-boundary `$ORIGIN` expansions, while keeping valid leading `$ORIGIN` in a
/// trusted directory and plain-mode behaviour intact.
#[test]
fn search_secure_rejects_traversal_and_non_leading_origin() {
    let trusted_dir = if PREFIX == "/" {
        Native::SYSTEM_DIRS[0].as_bytes().to_vec()
    } else {
        let mut own = search::PathBuf::default();
        assert!(search::own_lib(b"", &mut own));
        own.as_bytes().to_vec()
    };
    let sec = ctx(true, None, None);
    let plain = ctx(false, None, None);
    let mut out = search::PathBuf::default();
    for bad in [
        &b"sub/libfoo.so"[..],
        b"./libfoo.so",
        b"../libfoo.so",
        b"/usr/lib/../tmp",
        b"/usr/lib/..",
        b"/../tmp",
        b"$ORIGIN/..",
        b"$ORIGIN/../tmp",
        b"${ORIGIN}/../../tmp",
        b"/usr/lib/$ORIGIN",
        b"/tmp/${ORIGIN}/sub",
        b"a/$ORIGIN",
        b"$ORIGIN/$ORIGIN",
        b"${ORIGIN}evil",
        b"${ORIGIN}evil/sub",
    ] {
        assert!(
            !search::expand::<Native>(bad, Some(&trusted_dir), &sec, &mut out),
            "secure expand must reject {:?}",
            String::from_utf8_lossy(bad)
        );
    }
    for good in [&b"$ORIGIN"[..], b"${ORIGIN}", b"$ORIGIN/sub", b"${ORIGIN}/sub", b"/usr/lib/foo..bar"] {
        assert!(
            search::expand::<Native>(good, Some(&trusted_dir), &sec, &mut out),
            "secure expand must accept {:?}",
            String::from_utf8_lossy(good)
        );
    }
    // Slash-containing DT_NEEDED / dlopen name through search::search in secure mode.
    let scope = Scope { rpath: None, runpath: None, origin: Some(&trusted_dir) };
    assert!(candidates("sub/libfoo.so", &[scope], &sec).is_empty(), "secure search rejects relative slash path");
    assert!(candidates("/usr/lib/../tmp/libfoo.so", &[scope], &sec).is_empty(), "secure search rejects .. traversal");
    assert!(candidates("/usr/$ORIGIN/libfoo.so", &[scope], &sec).is_empty(), "secure search rejects non-leading $ORIGIN");
    // Outside secure mode, relative paths and `..` remain allowed.
    assert!(search::expand::<Native>(b"$ORIGIN/../a/inner", Some(b"/opt/b"), &plain, &mut out));
    assert!(search::expand::<Native>(b"sub/libfoo.so", Some(b"/opt/b"), &plain, &mut out));
}

/// s27_1_c_1_1, threat model rule 9: libniji's sonames resolve to `<prefix>/<libdir>` only (never
/// RPATH, RUNPATH or the cache); LD_LIBRARY_PATH may override outside secure mode only.
#[test]
fn search_pinned_sonames() {
    let f = cache_file(&[(FLAGS, "libc.so.6", "/host/libc.so.6", None)], &[]);
    let c = Cache::parse(&f).unwrap();
    let s = Scope { rpath: Some(b"/r"), runpath: None, origin: None };
    let mut own = search::PathBuf::default();
    assert!(search::own_lib(b"libc.so.6", &mut own));
    let own = String::from_utf8(own.as_bytes().to_vec()).unwrap();
    // The build-time layout: `<NIJI_PREFIX>/<NIJI_LIBDIR>/NAME`, one `/`
    // between the parts; the default build (`/`, `lib`) keeps `/lib/libc.so.6`.
    let want = format!("{}/{}/libc.so.6", PREFIX.trim_end_matches('/'), search::LIBDIR.trim_matches('/'));
    assert_eq!(own, want, "pinned path is <prefix>/<libdir>/name");
    if option_env!("NIJI_PREFIX").is_none() && option_env!("NIJI_LIBDIR").is_none() {
        assert_eq!(own, "/lib/libc.so.6", "the default build's pinned directory is /lib");
    }
    let mut dir = search::PathBuf::default();
    assert!(search::own_lib(b"", &mut dir) && search::trusted::<Native>(dir.as_bytes()), "<prefix>/<libdir> is trusted");
    if PREFIX != "/" {
        // Another prefix: the default directory is <prefix>/<libdir> alone.
        let dir = String::from_utf8(dir.as_bytes().to_vec()).unwrap();
        let got = candidates("libq.so.1", &[Scope::default()], &ctx(false, None, None));
        assert_eq!(got, [format!("{dir}/libq.so.1")], "the default directory of a prefixed build is <prefix>/<libdir>");
    }
    assert_eq!(candidates("libc.so.6", &[s], &ctx(true, Some(b"/env"), Some(&c))), std::slice::from_ref(&own));
    assert_eq!(candidates("libc.so.6", &[s], &ctx(false, Some(b"/env"), Some(&c))), ["/env/libc.so.6".to_string(), own]);
}

/// s27_1_c_1_1 (the cache step; lazy cache read on first use): the cell is read at most
/// once, keeps the bytes for the caller to release (none when there is no cache), and its empty state
/// takes no tag of its own: it is the bytes' address, a word every state writes, so the start-up loader's
/// release of an unread cache reads no unwritten stack memory (valgrind's memcheck reported a branch on a
/// nested `Option`'s unwritten payload at every program start). x86_64 table.
#[test]
fn lazy_cache_reads_once_and_its_empty_state_is_the_bytes_address() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static READS: AtomicUsize = AtomicUsize::new(0);
    static ABSENT_READS: AtomicUsize = AtomicUsize::new(0);
    fn read() -> Option<(&'static [u8], Cache<'static>)> {
        READS.fetch_add(1, Relaxed);
        let f: &'static [u8] = Box::leak(cache_file(&[(FLAGS, "libv.so.1", "/d/libv.so.1", None)], &[]).into_boxed_slice());
        Some((f, Cache::parse(f).expect("well-formed cache")))
    }
    fn absent() -> Option<(&'static [u8], Cache<'static>)> {
        ABSENT_READS.fetch_add(1, Relaxed);
        None
    }
    fn untagged<T>(_: &core::cell::OnceCell<T>) -> bool {
        size_of::<core::cell::OnceCell<T>>() == size_of::<T>()
    }
    let cell = search::LazyCache::new();
    assert!(untagged(&cell), "an empty lazy cache cell is a niche of its contents, not a tag beside unwritten contents");
    let lazy = search::CacheRef::Lazy(&cell, read);
    assert!(cell.get().is_none(), "nothing is read before a search asks");
    for _ in 0..2 {
        assert_eq!(lazy.get().and_then(|c| c.lookup(b"libv.so.1", FLAGS, &[])), Some(&b"/d/libv.so.1"[..]));
    }
    assert_eq!(READS.load(Relaxed), 1, "read once");
    assert!(cell.get().is_some_and(|(f, c)| !f.is_empty() && c.is_some()), "the bytes are kept for release");
    let none = search::LazyCache::new();
    let lazy = search::CacheRef::Lazy(&none, absent);
    assert!(lazy.get().is_none() && lazy.get().is_none());
    assert_eq!(ABSENT_READS.load(Relaxed), 1, "an absent cache is looked for once");
    assert_eq!(none.get().map(|(f, c)| (f.len(), c.is_some())), Some((0, false)), "no cache: no bytes to release");
}

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The `name => path` lines of a `--list` output, without addresses and without libniji's own
/// libraries (pinned sonames) or the loader.
fn deps(out: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(out)
        .lines()
        .filter_map(|l| l.trim().split_once(" => ").map(|(n, p)| (n.to_string(), p.split(" (0x").next().unwrap_or("").to_string())))
        .filter(|(n, _)| !search::pinned(n.as_bytes()) && !n.ends_with(Native::INTERP))
        .map(|(n, p)| format!("{n} => {p}"))
        .collect()
}

/// `ld.so --list` and `LD_TRACE_LOADED_OBJECTS` against the reference loader (black box) for a
/// program with `$ORIGIN` RUNPATH dependencies, a missing one, and a system library from the
/// cache. s27_1_c_1_1.
#[cfg(target_arch = "x86_64")] // ARCH(x86_64): runs the host's x86-64 reference loader on objects the host toolchain builds
#[test]
fn list_matches_reference() {
    let ld = target().join("niji").join(Native::INTERP);
    let reference = Path::new("/lib64").join(Native::INTERP);
    if !ld.exists() || !reference.exists() || !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: needs cc, {} (cargo xtask so) and {}", ld.display(), reference.display());
        return;
    }
    // Canonical, so the reference's kernel-started `$ORIGIN` and the given path agree.
    let d = Scratch::dir_in(&std::fs::canonicalize(target()).unwrap(), "dl-search");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("x.c"), "int x(void){return 1;}\n").unwrap();
    std::fs::write(d.join("main.c"), "int x(void); int main(void){return x();}\n").unwrap();
    let cc = |args: &[&str]| assert!(Command::new("cc").current_dir(&d).args(args).status().unwrap().success(), "cc {args:?}");
    cc(&["-shared", "-fPIC", "-Wl,-soname,libgone.so.1", "-o", "libgone.so.1", "x.c"]);
    cc(&["-shared", "-fPIC", "-Wl,-soname,libb.so.1", "-o", "sub/libb.so.1", "x.c"]);
    cc(&["-shared", "-fPIC", "-Wl,-soname,liba.so.1", "-o", "liba.so.1", "x.c", "-Wl,--no-as-needed", "-L", "sub", "-l:libb.so.1", "-L", ".", "-l:libgone.so.1", "-lgcc_s", "-Wl,--enable-new-dtags,-rpath,$ORIGIN/sub"]);
    cc(&["-o", "prog", "main.c", "-L", ".", "-l:liba.so.1", "-Wl,--enable-new-dtags,-rpath,$ORIGIN"]);
    std::fs::remove_file(d.join("libgone.so.1")).unwrap();
    let prog = d.join("prog");
    let niji_libs = target().join("niji");
    let want = Command::new(&prog).env("LD_TRACE_LOADED_OBJECTS", "1").output().unwrap();
    let want_list = Command::new(&reference).arg("--list").arg(&prog).output().unwrap();
    let got = Command::new(&ld).arg("--list").arg(&prog).env("LD_LIBRARY_PATH", &niji_libs).output().unwrap();
    let traced = Command::new(&ld).arg(&prog).env("LD_TRACE_LOADED_OBJECTS", "1").env("LD_LIBRARY_PATH", &niji_libs).output().unwrap();
    eprintln!("reference:\n{}\nniji:\n{}{}", String::from_utf8_lossy(&want.stdout), String::from_utf8_lossy(&got.stdout), String::from_utf8_lossy(&got.stderr));
    assert!(deps(&want.stdout).iter().any(|l| l.starts_with("libgcc_s.so.1 => /")), "the reference found the system library");
    assert!(deps(&want.stdout).iter().any(|l| l == "libgone.so.1 => not found"), "the reference traced the missing library");
    assert_eq!(deps(&traced.stdout), deps(&want.stdout), "list_matches_reference: LD_TRACE_LOADED_OBJECTS differs from the reference");
    assert_eq!((traced.status.code(), want.status.code()), (Some(0), Some(0)), "tracing with a missing dependency: status 0");
    // `--list` with a missing dependency: the loader's error on stderr, nothing on stdout, 127.
    let err = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).split_once(": ").map(|(_, m)| m.trim_end().to_owned());
    assert_eq!((got.status.code(), want_list.status.code()), (Some(127), Some(127)), "--list with a missing dependency: status 127");
    assert!(got.stdout.is_empty() && want_list.stdout.is_empty(), "--list with a missing dependency prints no list");
    assert_eq!(err(&got), err(&want_list), "--list: the missing-dependency message differs from the reference");
}

/// The interpreter's line in a list (spec/behaviour/dynlink.md "Trace lists"): listed only
/// when an object names the interpreter in DT_NEEDED (by soname or path), at its breadth-first place, the
/// vDSO's line after it when it comes first; libniji's libc and libm name it after their own needs, where
/// the reference's do; no DT_NEEDED at all is `statically linked`, status 0. Every entry point (kernel
/// start, `ld.so PROGRAM` and `--list`, and `--list` with the loader run through a link, which spells the
/// line `NAME => PATH`) against the reference loader, whole outputs compared with the
/// addresses, the loaders' paths and the C library's directory masked. s27_1_c_1_1, s31_3_g_1.
#[cfg(target_arch = "x86_64")] // ARCH(x86_64): runs the host's x86-64 reference loader on objects the host toolchain builds
#[test]
fn list_interpreter_line_matches_reference() {
    let ld = std::fs::canonicalize(target().join("niji").join(Native::INTERP)).unwrap_or_default();
    let reference = Path::new("/lib64").join(Native::INTERP);
    if !ld.is_file() || !reference.exists() || !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: needs cc, target/niji/{} (cargo xtask so) and {}", Native::INTERP, reference.display());
        return;
    }
    let libs = std::fs::canonicalize(target().join("niji")).unwrap();
    let d = Scratch::dir_in(&std::fs::canonicalize(target()).unwrap(), "dl-trace-interp");
    let src = [
        ("foo.c", "int foo(void) { return 1; }\n"),
        ("start.c", "void _start(void) { for (;;) {} }\n"),
        ("startfoo.c", "int foo(void); void _start(void) { foo(); for (;;) {} }\n"),
        ("hello.c", "#include <stdio.h>\nint main(void) { puts(\"hi\"); return 0; }\n"),
        ("barc.c", "#include <stdio.h>\nint bar(void) { return puts(\"x\"); }\n"),
    ];
    for (f, s) in src {
        std::fs::write(d.join(f), s).unwrap();
    }
    let cc = |args: &[&str]| assert!(Command::new("cc").current_dir(&d).args(args).status().unwrap().success(), "cc {args:?}");
    let n = ["-nostdlib", "-fno-stack-protector", "-O1", "-Wl,--build-id=none"];
    let so = |soname: &str, out: &str, rest: &[&str]| {
        let sn = format!("-Wl,-soname,{soname}");
        cc(&[&n[..], &["-shared", "-fPIC", sn.as_str(), "-o", out], rest].concat())
    };
    let rld = reference.to_str().unwrap();
    so("libfoo.so.1", "libfoo.so.1", &["foo.c"]);
    so("libbar.so.1", "libbar.so.1", &["foo.c"]);
    so("libfoo2.so.1", "libfoo2.so.1", &["foo.c", "-L.", "-Wl,--no-as-needed", "-l:libbar.so.1"]);
    so("libni.so.1", "libni.so.1", &["foo.c", "-Wl,--no-as-needed", rld]);
    cc(&["-shared", "-fPIC", "-Wl,-soname,libcl.so.1", "-o", "libcl.so.1", "barc.c"]);
    cc(&["-static-pie", "-o", "spie", "hello.c"]);
    // Each program twice: its PT_INTERP (and a DT_NEEDED by path) naming the reference's loader, then libniji's.
    let progs = ["foo", "interp", "interp_last", "ni", "full", "order", "m"];
    for (side, interp) in [("ref", rld), ("niji", ld.to_str().unwrap())] {
        so(interp, &format!("stub-{side}.so"), &["foo.c"]);
        let dl = format!("-Wl,--dynamic-linker={interp}");
        let p = |name: &str, args: &[&str]| {
            let out = format!("{side}-{name}");
            cc(&[&["-o", out.as_str(), dl.as_str(), "-L.", "-Wl,--no-as-needed"], args].concat())
        };
        let stub = format!("./stub-{side}.so");
        p("foo", &[&n[..], &["startfoo.c", "-l:libfoo.so.1"]].concat());
        p("interp", &[&n[..], &["start.c", rld, "-l:libfoo.so.1"]].concat());
        p("interp_last", &[&n[..], &["startfoo.c", "-l:libfoo.so.1", rld]].concat());
        p("ni", &[&n[..], &["startfoo.c", "-l:libni.so.1", "-l:libfoo.so.1"]].concat());
        p("full", &[&n[..], &["start.c", stub.as_str()]].concat());
        p("order", &["hello.c", "-l:libfoo2.so.1", "-lc", "-Wl,-rpath-link,."]);
        p("m", &["hello.c", "-lm", "-l:libfoo2.so.1", "-Wl,-rpath-link,."]);
    }
    let dir = d.to_str().unwrap();
    let norm = |o: &std::process::Output, lds: &[&str]| {
        let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
        for l in lds {
            s = s.replace(l, "@LD@");
        }
        s = s.replace("/lib/x86_64-linux-gnu/", "@LIB@/").replace(&format!("{}/", libs.display()), "@LIB@/").replace(dir, "D");
        let s: Vec<String> = s.lines().map(|l| l.split(" (0x").next().unwrap_or(l).to_string()).collect();
        format!("{s:?} status {:?}", o.status.code())
    };
    let ldp = ld.to_str().unwrap();
    let run = |side: &str, loader: &Path, operand: &str| {
        let (lp, lds) = if side == "ref" { (dir.to_string(), vec![rld]) } else { (format!("{dir}:{}", libs.display()), vec![ldp, rld]) };
        let mut outs = Vec::new();
        if !operand.ends_with(".so.1") && operand != "spie" {
            outs.push(Command::new(d.join(format!("{side}-{operand}"))).env("LD_TRACE_LOADED_OBJECTS", "1").env("LD_LIBRARY_PATH", &lp).output().unwrap());
        }
        let file = if operand.ends_with(".so.1") || operand == "spie" { d.join(operand) } else { d.join(format!("{side}-{operand}")) };
        outs.push(Command::new(loader).arg(&file).env("LD_TRACE_LOADED_OBJECTS", "1").env("LD_LIBRARY_PATH", &lp).output().unwrap());
        outs.push(Command::new(loader).arg("--list").arg(&file).env("LD_LIBRARY_PATH", &lp).output().unwrap());
        // The loader run by another path than the program's PT_INTERP names: the interpreter's
        // line spells `NAME => PATH`, PATH the loader as run (the same link name on both sides).
        let link = d.join("ldrun");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(loader, &link).unwrap();
        outs.push(Command::new(&link).arg("--list").arg(&file).env("LD_LIBRARY_PATH", &lp).output().unwrap());
        outs.iter().map(|o| norm(o, &lds)).collect::<Vec<_>>()
    };
    let mut bad = Vec::new();
    for operand in progs.iter().copied().chain(["libfoo.so.1", "libni.so.1", "libcl.so.1", "spie"]) {
        let (want, got) = (run("ref", &reference, operand), run("niji", &ld, operand));
        if want != got {
            bad.push(format!("{operand}:\n  reference {want:?}\n  niji      {got:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(bad.is_empty(), "list_interpreter_line_matches_reference: lists differ from the reference:\n{}", bad.join("\n"));
}

/// `ld.so PROGRAM` finds a name without `/` through the loader cache only (D-27.69, probe recorded
/// in spec/behaviour/dynlink.md): a path with `/` as given, a cache hit, and never a miss, a
/// relative cache path or the working directory. x86_64 table. s27_1_c_1_1 (the cache step).
#[test]
fn program_find_cache_only() {
    use niji_ld::program::{find, Found};
    let f = cache_file(&[(FLAGS, "libprogx.so.1", "/c/libprogx.so.1", None)], &[]);
    let c = Cache::parse(&f).expect("well-formed cache");
    let rel = cache_file(&[(FLAGS, "libprogy.so.1", "rel/libprogy.so.1", None)], &[]);
    let rel = Cache::parse(&rel).expect("parsed: the entry is checked at lookup");
    assert_eq!(find(b"./prog", Some(&c), FLAGS, &[]), Found::AsGiven);
    assert_eq!(find(b"lib/libprogx.so.1", Some(&c), FLAGS, &[]), Found::AsGiven, "a relative path with `/` is the caller's choice");
    assert_eq!(find(b"libprogx.so.1", Some(&c), FLAGS, &[]), Found::Cache(b"/c/libprogx.so.1"));
    assert_eq!(find(b"libprogx.so.1", Some(&c), 0x0803, &[]), Found::NotFound, "another architecture's entry is never taken");
    assert_eq!(find(b"libprogy.so.1", Some(&rel), FLAGS, &[]), Found::NotFound, "a relative cache path would open from the working directory");
    for name in [&b"prog"[..], b""] {
        assert_eq!(find(name, Some(&c), FLAGS, &[]), Found::NotFound, "{name:?}");
    }
    assert_eq!(find(b"libprogx.so.1", None, FLAGS, &[]), Found::NotFound, "no cache: not found, never the working directory");
}

/// The test program for [`ldso_program_without_slash`]: prints `ran:<TAG>` and one `arg:` line per argument.
#[cfg(target_arch = "x86_64")] // ARCH(x86_64): x86-64 system call numbers and assembly
const TAGGED: &str = r#"
static long sys3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
    return r;
}
static unsigned long len(const char *s) { unsigned long n = 0; while (s[n]) n++; return n; }
static void put(const char *p, const char *s) { sys3(1, 1, (long)p, len(p)); sys3(1, 1, (long)s, len(s)); sys3(1, 1, (long)"\n", 1); }
void start_c(long *sp) {
    char **argv = (char **)(sp + 1);
    put("ran:", TAG);
    for (long i = 0; i < sp[0]; i++) put("arg:", argv[i]);
    sys3(231, 0, 0, 0);
}
__asm__(".globl _start\n_start:\n\tmov %rsp, %rdi\n\tand $-16, %rsp\n\tcall start_c\n\thlt\n");
"#;

/// The built `ld.so` run as a command with a program name without `/` (D-27.69; every case of the
/// probe recorded in spec/behaviour/dynlink.md): a file of that name in the working directory, on
/// `LD_LIBRARY_PATH` (`.`, an empty element, absolute, relative) or on `PATH` is never run; the
/// reference's message and 127, also for `--list` and `LD_TRACE_LOADED_OBJECTS`; `./prog` and
/// `lib/prog` run as given. With a private loader cache (`unshare -r -m`, skipped with the reason
/// when unavailable) a listed name runs the cache's file with `argv[0]` as given, ahead of copies in
/// the working directory and on `LD_LIBRARY_PATH`. s27_1_c_1_1.
#[cfg(target_arch = "x86_64")] // ARCH(x86_64): the test program is x86-64
#[test]
fn ldso_program_without_slash() {
    let ld = target().join("niji").join(Native::INTERP);
    if !ld.exists() || !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        return eprintln!("SKIP: needs cc and {} (cargo xtask so)", ld.display());
    }
    let d = Scratch::dir_in(&target(), "ldso-program-name");
    for sub in ["lib", "bin", "cache"] {
        std::fs::create_dir_all(d.join(sub)).unwrap();
    }
    std::fs::write(d.join("prog.c"), TAGGED).unwrap();
    let cc = |out: &str, tag: &str| {
        let o = Command::new("cc")
            .args(["-nostdlib", "-fPIE", "-pie", "-O1", "-fno-stack-protector", "-fcf-protection=none"])
            .arg(format!("-DTAG=\"{tag}\""))
            .arg(d.join("prog.c"))
            .arg("-o")
            .arg(d.join(out))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    for (out, tag) in [("prog", "cwd"), ("lib/prog", "libdir"), ("bin/prog", "path"), ("lib/libprogx.so.1", "libdir"), ("cache/libprogx.so.1", "cache")] {
        cc(out, tag);
    }
    // The working directory's `libprogx.so.1` is not an object: running, listing or tracing it
    // instead of the cache's file gives a different result.
    std::fs::write(d.join("libprogx.so.1"), "not an object\n").unwrap();
    let run = |args: &[&str], env: &[(&str, String)]| {
        // No wrapper process: `LD_TRACE_LOADED_OBJECTS` would list the wrapper instead.
        let o = Command::new(&ld).args(args).envs(env.iter().map(|(k, v)| (k, v))).current_dir(&d).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let missing = |n: &str| (Some(127), String::new(), format!("{n}: error while loading shared libraries: {n}: cannot open shared object file\n"));
    let lib = d.join("lib").display().to_string();
    let bin = format!("{}:/usr/bin:/bin", d.join("bin").display());
    let envs: [(&str, &[(&str, String)]); 7] = [
        ("cwd", &[]),
        ("LD_LIBRARY_PATH=.", &[("LD_LIBRARY_PATH", ".".into())]),
        ("LD_LIBRARY_PATH=:", &[("LD_LIBRARY_PATH", ":".into())]),
        ("LD_LIBRARY_PATH=lib:", &[("LD_LIBRARY_PATH", "lib:".into())]),
        ("LD_LIBRARY_PATH absolute", &[("LD_LIBRARY_PATH", lib.clone())]),
        ("PATH", &[("PATH", bin)]),
        ("LD_TRACE_LOADED_OBJECTS", &[("LD_TRACE_LOADED_OBJECTS", "1".into())]),
    ];
    for (what, env) in envs {
        assert_eq!(run(&["prog", "a"], env), missing("prog"), "{what}");
    }
    assert_eq!(run(&["--list", "prog"], &[]), missing("prog"), "--list");
    assert_eq!(run(&["absentprog", "a"], &[]), missing("absentprog"), "absent");
    assert_eq!(run(&[""], &[]), (Some(127), String::new(), ": error while loading shared libraries: cannot open shared object file\n".into()), "empty name");
    assert_eq!(run(&["./prog", "a"], &[]), (Some(0), "ran:cwd\narg:./prog\narg:a\n".into(), String::new()), "./prog");
    assert_eq!(run(&["lib/prog", "a"], &[]), (Some(0), "ran:libdir\narg:lib/prog\narg:a\n".into(), String::new()), "lib/prog");
    // A private cache listing `libprogx.so.1` (the copy in `cache/`).
    let mut cache_path = search::PathBuf::default();
    assert!(search::prefixed(search::CACHE_FILE, &mut cache_path));
    let system_cache = String::from_utf8(cache_path.as_bytes().to_vec()).unwrap();
    if !Path::new(&system_cache).exists() || !Command::new("unshare").args(["-r", "-m", "true"]).status().is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_dir_all(&d);
        return eprintln!("SKIP (cache cases): needs {system_cache} and `unshare -r -m`");
    }
    let target_x = d.join("cache/libprogx.so.1").display().to_string();
    scratch::write_system_file(&d.join("ld.so.cache"), cache_file(&[(FLAGS, "libprogx.so.1", &target_x, None)], &[]));
    // `trace` exports `LD_TRACE_LOADED_OBJECTS=1` just before the loader starts (not to `unshare`
    // or `sh`, which would list themselves).
    let in_ns_with = |trace: bool, args: &[&str]| {
        // Contained (support/contain.rs).
        let o = contain::user("unshare")
            .args(["-r", "-m", "sh", "-c", "mount --bind \"$1\" \"$2\" && t=$3 && shift 3 && if [ \"$t\" = 1 ]; then export LD_TRACE_LOADED_OBJECTS=1; fi && exec \"$@\"", "sh"])
            .arg(d.join("ld.so.cache"))
            .arg(&system_cache)
            .arg(if trace { "1" } else { "0" })
            .arg(&ld)
            .args(args)
            .env("LD_LIBRARY_PATH", &lib)
            .current_dir(&d)
            .output()
            .unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let in_ns = |args: &[&str]| in_ns_with(false, args);
    assert_eq!(in_ns(&["libprogx.so.1", "a"]), (Some(0), "ran:cache\narg:libprogx.so.1\narg:a\n".into(), String::new()), "cache hit");
    assert_eq!(in_ns(&["--list", "libprogx.so.1"]), (Some(0), "\tstatically linked\n".into(), String::new()), "--list cache hit");
    assert_eq!(in_ns_with(true, &["libprogx.so.1"]), (Some(0), "\tstatically linked\n".into(), String::new()), "LD_TRACE_LOADED_OBJECTS cache hit");
    assert_eq!(in_ns(&["prog", "a"]), missing("prog"), "not in the cache");
    let _ = std::fs::remove_dir_all(&d);
}

// no spec clause (`$PLATFORM`, spec/behaviour/dynlink.md `== subst`; D-27.106, probed: Intel Haswell-EP (v3) and Skylake-SP (v4) `haswell`,
// AMD Zen 1 (v3) `x86_64`): `haswell` exactly for an Intel CPU of level v3 or above; the vendor is asked only for
// v3 or above (D-27.111), and a search asks for the token only when a path expands it.
#[test]
fn platform_is_haswell_only_for_intel_from_v3() {
    use niji_rt::cpu::Features;
    // Every feature bit set; the OS state decides the level: AVX-512 (v4), AVX (v3), none (v2).
    let cpu = |xcr0: u64| Features { leaf1_ecx: u32::MAX, leaf1_edx: u32::MAX, leaf7_ebx: u32::MAX, leaf7_ecx: u32::MAX, leaf7_edx: u32::MAX, ext1_ecx: u32::MAX, xcr0 };
    let (v4, v3, v2) = (0xe7, 0x7, 0x0);
    let intel: fn() -> bool = || true;
    let other: fn() -> bool = || false;
    let never: fn() -> bool = || panic!("the vendor was asked");
    assert_eq!(Native::hwcaps(&cpu(v3)).len(), 2, "the v3 fixture");
    assert_eq!(Native::platform(&cpu(v4), intel), "haswell");
    assert_eq!(Native::platform(&cpu(v3), intel), "haswell");
    assert_eq!(Native::platform(&cpu(v2), never), "x86_64");
    assert_eq!(Native::platform(&cpu(v4), other), "x86_64");
    assert_eq!(Native::platform(&cpu(v3), other), "x86_64");
    // Through a search context: a path without the token never decides it; one with it does.
    let (f3, mut out) = (cpu(v3), search::PathBuf::default());
    let lazy = |intel| Ctx { platform: PlatformRef::Of(&f3, intel), ..ctx(false, None, None) };
    assert!(search::expand::<Native>(b"/lib/$LIB", None, &lazy(never), &mut out));
    assert!(search::expand::<Native>(b"/lib/$PLATFORM", None, &lazy(intel), &mut out));
    assert_eq!(out.as_bytes(), b"/lib/haswell");
    assert!(search::expand::<Native>(b"/lib/${PLATFORM}", None, &lazy(other), &mut out));
    assert_eq!(out.as_bytes(), b"/lib/x86_64");
}

/// (no spec clause) The preload file the start opens is `<prefix>/etc/ld.so.preload`; the compile-time
/// path (`PRELOAD_PATH`) matches the run-time join `prefixed` makes, NUL included.
#[test]
fn preload_path_is_the_prefixed_join() {
    let mut p = search::PathBuf::default();
    assert!(search::prefixed(search::PRELOAD_FILE, &mut p));
    assert_eq!(Some(search::PRELOAD_PATH), p.c_str(), "{:?}", String::from_utf8_lossy(search::PRELOAD_PATH));
    assert_eq!(search::PRELOAD_PATH.iter().filter(|&&b| b == 0).count(), 1, "one NUL, at the end");
}

/// The loader's own files under the trust rules (D-X.254; threat model
/// loader rule 5): `/etc/ld.so.cache` and `/etc/ld.so.preload` are used only when they pass the
/// verdict (a regular file, an owner the process admits, not writable by group or others); a file
/// that fails it is treated as absent (the search starts from the default directories, nothing is
/// preloaded) and makes exactly one record to the system log naming the file and the reason. An
/// empty or missing file is absent and reported never. A cache that fails its parse is reported too.
///
/// The cases run in a user namespace with overlay mounts on `/etc` and `/usr/lib` (as
/// `exec_stack.rs`). Skips (with the reason) when `cc`, the products, the namespace or the log
/// redirection are not available.
#[cfg(target_arch = "x86_64")] // ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader
mod files_trust {
    use super::{contain, target};
    use niji_ld::arch::{Arch, Native};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    fn cc(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
        let c = d.join(format!("{out}.c"));
        std::fs::write(&c, src).unwrap();
        let o = d.join(out);
        let r = Command::new("cc").args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(&o).output().unwrap();
        assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
        o
    }

    /// The program: prints `hi` and returns `foo()` (its start-up dependency's function).
    const PROG: &str = "#include <stdio.h>\nint foo(void);\nint main(void) { puts(\"hi\"); return foo(); }\n";
    /// The dependency: found only through the cache (its directory is in no default list).
    const FOO: &str = "int foo(void) { return 0; }\n";
    /// A library holding a constructor that prints a word: what the preload file names.
    /// It writes by the system call (the setup's own utilities load it too) and only in `prog`.
    const PRE: &str = "static long w(const void *p, long l) { long r; __asm__ volatile(\"syscall\" : \"=a\"(r) : \"0\"(1L), \"D\"(1L), \"S\"(p), \"d\"(l) : \"rcx\", \"r11\", \"memory\"); return r; }\n__attribute__((constructor)) static void c(int argc, char **argv) { char *a = argc > 0 ? argv[0] : 0; long n = 0; while (a && a[n]) n++; if (n >= 4 && a[n-4] == 'p' && a[n-3] == 'r' && a[n-2] == 'o' && a[n-1] == 'g') w(\"preloaded\\n\", 10); }\n";

    struct Corpus {
        d: PathBuf,
        prog: PathBuf,
        ldconfig: PathBuf,
        /// The loader the program names (`PT_INTERP`), made absolute.
        ld: PathBuf,
    }

    fn corpus(name: &str) -> Option<Corpus> {
        if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
            eprintln!("SKIP: no system C compiler to build the corpus");
            return None;
        }
        let lib = target().join("niji");
        let ld = lib.join(Native::INTERP);
        let ldconfig = lib.join("ldconfig");
        if !ld.exists() || !lib.join("libc.so.6").exists() || !lib.join("niji-crt1.o").exists() || !ldconfig.exists() {
            eprintln!("SKIP: ld.so, libc.so.6, niji-crt1.o or ldconfig not built (run cargo xtask so)");
            return None;
        }
        let d = target().join(format!("ld-files-trust-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let d = std::fs::canonicalize(d).unwrap();
        // libc named by path (its DT_SONAME tag made inert), as the other loader corpora name it.
        let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
        let elf = niji_ld::elf::Elf::parse::<Native>(&so).unwrap();
        let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
        let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
        let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has a DT_SONAME");
        so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
        let libc = d.join("libc-dl.so");
        std::fs::write(&libc, &so).unwrap();
        let libc_s = libc.to_str().unwrap().to_owned();
        cc(&d, "libfoo.so", FOO, &["-nostdlib", "-fPIC", "-shared", "-Wl,-soname,libfoo.so.1", &libc_s]);
        cc(&d, "libpre.so", PRE, &["-nostdlib", "-fPIC", "-shared", &libc_s]);
        let flags = [
            "-nostdlib".to_owned(),
            "-fPIE".to_owned(),
            "-pie".to_owned(),
            "-Wl,--no-as-needed".to_owned(),
            format!("-Wl,--dynamic-linker={}", ld.display()),
            lib.join("niji-crt1.o").to_str().unwrap().to_owned(),
            format!("-L{}", d.display()),
            "-lfoo".to_owned(),
            libc_s,
            ld.to_str().unwrap().to_owned(),
            "-lgcc".to_owned(),
        ];
        let prog = cc(&d, "prog", PROG, &flags.iter().map(String::as_str).collect::<Vec<_>>());
        let ld = std::fs::canonicalize(&ld).unwrap();
        Some(Corpus { d, prog, ldconfig, ld })
    }

    /// The namespace base: overlays on `/etc` (the cache and the preload file) and a directory
    /// `$D/ns/obj` holding the dependency under its soname and the preload library; `/dev/log`
    /// bound to the test's datagram socket.
    const BASE: &str = r#"set -e
    mount -t tmpfs -o mode=0755 t "$D/ns"
    mkdir "$D/ns/ue" "$D/ns/we" "$D/ns/obj"
    mount -t overlay o -o "lowerdir=/etc,upperdir=$D/ns/ue,workdir=$D/ns/we" /etc
    cp "$D/libfoo.so" "$D/ns/obj/libfoo.so.1"
    cp "$D/libpre.so" "$D/ns/obj/libpre.so"
    chmod 0755 "$D/ns/obj"
    t=$(readlink -f /dev/log)
    d=$(dirname "$t")
    if [ "$d" != /dev ]; then mount -t tmpfs -o mode=0755 t "$d"; touch "$t"; fi
    mount --bind "$D/log.sock" "$t""#;

    fn ns(c: &Corpus, setup: &str, argv: &[&str]) -> Output {
        std::fs::create_dir_all(c.d.join("ns")).unwrap();
        let script = format!("umask 022\n({BASE}\n) || exit 98\n(set -e\n{setup}\n) || exit 99\nexec \"$@\"\n");
        let o = contain::user_ids("sh").args(["-c", &script, "sh"]).args(argv).env("D", &c.d).output().unwrap();
        assert_ne!(o.status.code(), Some(99), "setup failed: {setup}: {}", String::from_utf8_lossy(&o.stderr));
        o
    }

    /// A scratch directory, the log socket and the namespace check; `None` with the reason printed.
    fn setup(name: &str) -> Option<(Corpus, std::os::unix::net::UnixDatagram)> {
        let c = corpus(name)?;
        if !contain::user_ids("true").output().is_ok_and(|o| o.status.success()) {
            eprintln!("SKIP: no setpriv, or no user namespace with subordinate ids (unshare -r --map-auto)");
            return None;
        }
        let log = std::os::unix::net::UnixDatagram::bind(c.d.join("log.sock")).unwrap();
        log.set_nonblocking(true).unwrap();
        std::fs::set_permissions(c.d.join("log.sock"), std::os::unix::fs::PermissionsExt::from_mode(0o777)).unwrap();
        let r = ns(&c, "", &["true"]);
        if r.status.code() != Some(0) {
            eprintln!("SKIP: no overlay mount or /dev/log redirection in a user namespace: {:?}", r.status.code());
            return None;
        }
        Some((c, log))
    }

    fn drain(log: &std::os::unix::net::UnixDatagram) -> Vec<String> {
        let mut got = Vec::new();
        let mut b = [0u8; 2048];
        while let Ok(n) = log.recv(&mut b) {
            got.push(String::from_utf8_lossy(&b[..n]).into_owned());
        }
        got
    }

    /// The shell commands making `/etc/ld.so.cache` (by the built `ldconfig`, listing the directory
    /// holding the dependency) owned by root, mode 0644.
    fn cache_setup(c: &Corpus) -> String {
        format!("echo \"$D/ns/obj\" > $D/ns/files-trust.conf\n{} -X -f $D/ns/files-trust.conf -C /etc/ld.so.cache\nchown 0:0 /etc/ld.so.cache\nchmod 0644 /etc/ld.so.cache\n", c.ldconfig.display())
    }

    fn run_prog(c: &Corpus, setup: &str) -> (Option<i32>, String, String) {
        let o = ns(c, setup, &[c.prog.to_str().unwrap()]);
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    }

    /// no spec clause (threat model loader rule 5). The cache a program finds
    /// its dependency through: used when root-owned and not writable by others; ignored (the search
    /// then starts from the default directories, where the dependency is not) when it is mode 0666, a
    /// FIFO (never waited for), a directory, owned by another user, or fails its parse; each ignored
    /// file makes exactly one record naming `/etc/ld.so.cache` and the reason, and an empty or a
    /// missing cache makes none.
    #[test]
    fn cache_is_used_only_when_trusted() {
        let Some((c, log)) = setup("cache") else { return };
        let base = cache_setup(&c);
        let (code, out, err) = run_prog(&c, &base);
        assert_eq!((code, out.as_str()), (Some(0), "hi\n"), "control: {err}");
        assert!(drain(&log).is_empty(), "control: no record");
        for (change, reason) in [
            ("chmod 0666 /etc/ld.so.cache", Some("writable by group or others")),
            ("chmod 0664 /etc/ld.so.cache", Some("writable by group or others")),
            ("chown 1 /etc/ld.so.cache", Some("untrusted owner")),
            ("rm /etc/ld.so.cache; mkfifo /etc/ld.so.cache", Some("not a regular file")),
            ("rm /etc/ld.so.cache; mkdir /etc/ld.so.cache", Some("not a regular file")),
            ("printf 'not a cache, but long enough to pass the size check, no' > /etc/ld.so.cache", Some("malformed")),
            (": > /etc/ld.so.cache", None),
            ("rm /etc/ld.so.cache", None),
        ] {
            let (code, out, err) = run_prog(&c, &format!("{base}{change}\n"));
            assert_eq!((code, out.as_str()), (Some(127), ""), "{change}: the dependency is not found: {err}");
            assert!(err.contains("libfoo.so.1"), "{change}: {err}");
            let got = drain(&log);
            match reason {
                Some(r) => {
                    assert_eq!(got.len(), 1, "{change}: one record: {got:?}");
                    let want = format!("]: ignored /etc/ld.so.cache ({r})");
                    assert!(got[0].starts_with("<82>niji-trust[") && got[0].contains(&want), "{change}: {got:?}");
                }
                None => assert!(got.is_empty(), "{change}: no record: {got:?}"),
            }
        }
        let _ = std::fs::remove_dir_all(&c.d);
    }

    /// no spec clause (D-X.254 M1: a secure process admits the root-owned only).
    /// A program started set-group-ID (AT_SECURE) with a cache owned by the user it runs as: the cache
    /// is ignored, one record, the dependency not found.
    #[test]
    fn cache_secure_admits_root_only() {
        let Some((c, log)) = setup("secure") else { return };
        let base = cache_setup(&c);
        let prog = c.prog.to_str().unwrap();
        let sgid = format!("{base}chown 0:2 {prog}\nchmod 2755 {prog}\nchown 1 /etc/ld.so.cache\n");
        // Whether a set-group-ID program is secure here (not under no_new_privs or on a nosuid file system).
        let probe = cc(&c.d, "secure", "#include <stdio.h>\n#include <sys/auxv.h>\nint main(void) { printf(\"%lu\\n\", getauxval(AT_SECURE)); return 0; }\n", &[]);
        let probe_s = probe.to_str().unwrap();
        let who = ["setpriv", "--reuid", "1", "--regid", "3", "--clear-groups"];
        let p = ns(&c, &format!("{sgid}chown 0:2 {probe_s}\nchmod 2755 {probe_s}\n"), &[who.as_slice(), &[probe_s]].concat());
        if String::from_utf8_lossy(&p.stdout) != "1\n" {
            eprintln!("SKIP: a set-group-ID program is not secure here (no_new_privs or nosuid): {:?}", String::from_utf8_lossy(&p.stdout));
            let _ = std::fs::remove_dir_all(&c.d);
            return;
        }
        let o = ns(&c, &sgid, &[who.as_slice(), &[prog]].concat());
        assert_eq!(o.status.code(), Some(127), "the dependency is not found: {}", String::from_utf8_lossy(&o.stderr));
        let got = drain(&log);
        assert_eq!(got.len(), 1, "one record: {got:?} {}", String::from_utf8_lossy(&o.stderr));
        assert!(got[0].contains("]: ignored /etc/ld.so.cache (untrusted owner)"), "{got:?}");
        let _ = std::fs::remove_dir_all(&c.d);
    }

    /// no spec clause (D-X.254 M2: the loader's owner is admitted as a file owner; D-X.281: so is
    /// the overflow ID, only in a process that is not secure and only when no `uid_map` range
    /// covers it). Admission by the loader's owner: a cache owned by uid 7, which is neither root
    /// nor the user the program runs as, is used when the loader file the kernel ran (the program's
    /// `PT_INTERP`) is owned by 7, and refused (one record) when owned by anyone else. The same
    /// when the loader is run as a command (`/proc/self/exe`), where the program's `PT_INTERP`
    /// (still root's) is not the file asked. Admission by the overflow ID: a cache owned by a user
    /// the namespace does not map (shown as the overflow ID in a nested user namespace mapping only
    /// root) is used with no record; owned by the overflow ID in a namespace that maps it, it is
    /// refused.
    #[test]
    fn cache_loader_owner_and_overflow_owner() {
        let Some((c, log)) = setup("owners") else { return };
        let base = cache_setup(&c);
        let ld = c.ld.to_str().unwrap();
        let prog = c.prog.to_str().unwrap();
        let copy = c.d.join("ns/ld7");
        let copy_s = copy.to_str().unwrap();
        let owned_copy = |uid: u32| format!("cp {ld} $D/ns/ld7\nchown {uid} $D/ns/ld7\nchmod 0755 $D/ns/ld7\n");
        let refused = |what: &str, o: &Output, log: &std::os::unix::net::UnixDatagram| {
            assert_eq!(o.status.code(), Some(127), "{what}: the dependency is not found: {}", String::from_utf8_lossy(&o.stderr));
            let got = drain(log);
            assert_eq!(got.len(), 1, "{what}: one record: {got:?}");
            assert!(got[0].contains("]: ignored /etc/ld.so.cache (untrusted owner)"), "{what}: {got:?}");
        };
        let used = |what: &str, o: &Output, log: &std::os::unix::net::UnixDatagram| {
            assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).as_ref()), (Some(0), "hi\n"), "{what}: {}", String::from_utf8_lossy(&o.stderr));
            assert!(drain(log).is_empty(), "{what}: no record");
        };
        // The loader the kernel ran, owned by 7 (a copy bound over its path).
        let bound = |cache_owner: u32| format!("{base}{}mount --bind $D/ns/ld7 {ld}\nchown {cache_owner} /etc/ld.so.cache\n", owned_copy(7));
        used("PT_INTERP, cache 7, loader 7", &ns(&c, &bound(7), &[prog]), &log);
        refused("PT_INTERP, cache 8, loader 7", &ns(&c, &bound(8), &[prog]), &log);
        // Root's loader admits no one else.
        refused("PT_INTERP, cache 7, loader root", &ns(&c, &format!("{base}chown 7 /etc/ld.so.cache\n"), &[prog]), &log);
        // The loader run as a command: its own file, not the program's PT_INTERP.
        let cmd = |cache_owner: u32| format!("{base}{}chown {cache_owner} /etc/ld.so.cache\n", owned_copy(7));
        used("command, cache 7, loader 7", &ns(&c, &cmd(7), &[copy_s, prog]), &log);
        refused("command, cache 8, loader 7", &ns(&c, &cmd(8), &[copy_s, prog]), &log);
        refused("command, cache 7, loader root", &ns(&c, &format!("{base}chown 7 /etc/ld.so.cache\n"), &[ld, prog]), &log);

        // The overflow ID: needs the namespace to map the overflow ID (65534) and a nested one that
        // does not map the owner.
        let map = ns(&c, "true", &["cat", "/proc/self/uid_map"]);
        let maps_overflow = String::from_utf8_lossy(&map.stdout).lines().any(|l| {
            let f: Vec<u64> = l.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            matches!(f[..], [first, _, count] if first <= 65534 && 65534 < first + count)
        });
        let nested = ["unshare", "--user", "--map-root-user"];
        let shown = ns(&c, &format!("{base}chown 5 /etc/ld.so.cache\n"), &[nested.as_slice(), &["stat", "-c", "%u", "/etc/ld.so.cache"]].concat());
        if !maps_overflow || String::from_utf8_lossy(&shown.stdout) != "65534\n" {
            eprintln!("SKIP: no nested user namespace showing an unmapped owner as the overflow ID: {:?}", String::from_utf8_lossy(&shown.stdout));
            let _ = std::fs::remove_dir_all(&c.d);
            return;
        }
        let unmapped = ns(&c, &format!("{base}chown 5 /etc/ld.so.cache\n"), &[nested.as_slice(), &[prog]].concat());
        used("unmapped overflow owner", &unmapped, &log);
        refused("overflow ID mapped", &ns(&c, &format!("{base}chown 65534 /etc/ld.so.cache\n"), &[prog]), &log);
        let _ = std::fs::remove_dir_all(&c.d);
    }

    /// no spec clause (threat model loader rule 1). The preload file naming
    /// a library: preloaded when root-owned and not writable by others; nothing is preloaded, and one
    /// record names `/etc/ld.so.preload` and the reason, when it is mode 0666, owned by another user,
    /// a FIFO or a directory; empty or missing: nothing preloaded, no record.
    #[test]
    fn preload_file_is_used_only_when_trusted() {
        let Some((c, log)) = setup("preload") else { return };
        let base = format!("{}echo \"$D/ns/obj/libpre.so\" > /etc/ld.so.preload\nchown 0:0 /etc/ld.so.preload\nchmod 0644 /etc/ld.so.preload\n", cache_setup(&c));
        let (code, out, err) = run_prog(&c, &base);
        assert_eq!((code, out.as_str()), (Some(0), "preloaded\nhi\n"), "control: {err}");
        assert!(drain(&log).is_empty(), "control: no record");
        for (change, reason) in [
            ("chmod 0666 /etc/ld.so.preload", Some("writable by group or others")),
            ("chown 1 /etc/ld.so.preload", Some("untrusted owner")),
            ("rm /etc/ld.so.preload; mkfifo /etc/ld.so.preload", Some("not a regular file")),
            ("rm /etc/ld.so.preload; mkdir /etc/ld.so.preload", Some("not a regular file")),
            (": > /etc/ld.so.preload", None),
            ("rm /etc/ld.so.preload", None),
        ] {
            let (code, out, err) = run_prog(&c, &format!("{base}{change}\n"));
            assert_eq!((code, out.as_str()), (Some(0), "hi\n"), "{change}: nothing preloaded: {err}");
            let got = drain(&log);
            match reason {
                Some(r) => {
                    assert_eq!(got.len(), 1, "{change}: one record: {got:?}");
                    let want = format!("]: ignored /etc/ld.so.preload ({r})");
                    assert!(got[0].starts_with("<82>niji-trust[") && got[0].contains(&want), "{change}: {got:?}");
                }
                None => assert!(got.is_empty(), "{change}: no record: {got:?}"),
            }
        }
        let _ = std::fs::remove_dir_all(&c.d);
    }
}

thread_local! {
    static LOGGED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn record_line(parts: &[&[u8]]) {
    LOGGED.with(|l| l.borrow_mut().push(parts.iter().map(|p| String::from_utf8_lossy(p)).collect()));
}

/// The `LD_DEBUG=libs` lines one search writes (and whether it found the name at `hit`).
fn logged(name: &str, chain: &[Scope<'_>], c: &Ctx<'_>, hit: &str) -> Vec<String> {
    LOGGED.with(|l| l.borrow_mut().clear());
    search::search::<Native>(name.as_bytes(), chain, &Ctx { libs_log: Some(record_line), ..*c }, &mut |p, _| p.as_bytes() == hit.as_bytes());
    LOGGED.with(|l| l.take())
}

/// (s27_1_c_1_1 order; ld.so(8) `LD_DEBUG`; D-27.16 pinned sonames) `LD_DEBUG=libs`: each list is
/// named with its raw value before its candidates, every candidate is logged as it is tried, then
/// the result; a pinned soname says that DT_RPATH, DT_RUNPATH and the cache are not searched for it
/// and names the one path tried. Secure mode or another category: no log.
#[test]
fn libs_debug_names_lists_and_candidates() {
    let prog = Scope { rpath: None, runpath: Some(b"/rp:$ORIGIN/x"), origin: Some(b"/o") };
    let c = ctx(false, Some(b"/env"), None);
    let lines = logged("libq.so", &[prog], &c, "/o/x/libq.so");
    let want = ["find libq.so", "  search LD_LIBRARY_PATH=/env", "  trying /env/libq.so", "  search DT_RUNPATH=/rp:$ORIGIN/x", "  trying /rp/libq.so", "  trying /o/x/libq.so", "  libq.so: found"];
    assert_eq!(lines, want);
    let rprog = Scope { rpath: Some(b"/r"), runpath: None, origin: Some(b"/o") };
    let lines = logged("libq.so", &[rprog], &ctx(false, None, None), "");
    assert_eq!(lines[..3], ["find libq.so", "  search DT_RPATH=/r", "  trying /r/libq.so"]);
    assert_eq!(lines[3], "  search the cache");
    assert!(lines.contains(&"  search the default directories".to_owned()), "{lines:?}");
    assert_eq!(lines.last().unwrap(), "  libq.so: not found");
    let mut own = search::PathBuf::default();
    assert!(search::own_lib(b"libc.so.6", &mut own));
    let own = String::from_utf8(own.as_bytes().to_vec()).unwrap();
    let lines = logged("libc.so.6", &[prog], &ctx(false, None, None), "");
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[1].starts_with("  libc.so.6 is one of libniji's own libraries: only LD_LIBRARY_PATH") && lines[1].contains("DT_RPATH, DT_RUNPATH, the cache"), "{lines:?}");
    assert_eq!(lines[2], format!("  trying {own}"));
    assert_eq!(lines[3], "  libc.so.6: not found");
    assert!(search::libs_asked(false, Some(b"files,libs")) && search::libs_asked(false, Some(b"all")));
    assert!(!search::libs_asked(true, Some(b"libs")) && !search::libs_asked(false, Some(b"execstack")) && !search::libs_asked(false, None));
    LOGGED.with(|l| l.borrow_mut().clear());
    assert!(!search::search::<Native>(b"libq.so", &[prog], &c, &mut |_, _| false));
    assert!(LOGGED.with(|l| l.borrow().is_empty()));
}
