//! Compiled message catalogs up to `COPY_LIMIT` load into read-only anonymous copies (so in-place
//! truncation of both page-aligned and non-page-aligned `.cat` and `.mo` files fails cleanly
//! without `SIGBUS`), and larger catalogs fall back to the copy path when file-backed mapping is
//! refused (D-7.5 catalog images).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

use core::ffi::c_char;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering::Relaxed;
use niji::charmap::Charmap;
use niji::iconv::Codec;
use niji::locale::Locale;
use niji_boundary::catalog::{COPY_LIMIT, Catalogs, EMPTY_AFTER_FSTAT, FAIL_FILE_MAP, FILE_MAPS};
use niji_boundary::errno;
use niji_boundary::posix::s07_locale as s;
use niji_boundary::selftest::{self, ChildEnd};
use niji_boundary::sys::CSys;
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{O_CLOEXEC, O_TRUNC, O_WRONLY};
use niji_legacy::intl::{self, Host, Identity, Image, Load, Setting};
use std::path::PathBuf;
use std::sync::OnceLock;

/// A catalog's path and the expected image bytes (its contents plus a trailing NUL).
type Fixture = (Vec<u8>, Vec<u8>);

/// The refused-mapping fixtures, built in the parent before the fork (the child allocates nothing).
static REFUSED: OnceLock<Vec<Fixture>> = OnceLock::new();
/// A single oversized catalog (`> COPY_LIMIT`) used to verify file-mapping works when allowed.
static HUGE_MAP: OnceLock<Vec<u8>> = OnceLock::new();

/// The `.cat` truncation fixtures (non-page-multiple and page-multiple), built before the fork.
struct CatFixtures {
    small_path: Vec<u8>,
    small_live: Vec<u8>,
    small_text: Vec<u8>,
    page_path: Vec<u8>,
    page_live: Vec<u8>,
    page_text: Vec<u8>,
}

static EMPTIED: OnceLock<CatFixtures> = OnceLock::new();

/// A new directory for test `tag` of this process.
fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("niji-catalog-map-fallback-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `body` written to the file `name` in `d`: its path.
fn write(d: &std::path::Path, name: &str, body: &[u8]) -> Vec<u8> {
    std::fs::write(d.join(name), body).unwrap();
    d.join(name).into_os_string().into_encoded_bytes()
}

/// `n` bytes of `a`s ending with `last`.
fn fill(n: usize, last: u8) -> Vec<u8> {
    let mut out = vec![b'a'; n];
    if let Some(b) = out.last_mut() {
        *b = last;
    }
    out
}

/// An X/Open catalog of one plane holding message 1 of set 1, `text`, padded to `size` bytes in all.
fn cat_image(text: &[u8], size: usize) -> Vec<u8> {
    let mut out: Vec<u8> = [0x9604_08de_u32, 1, 1, 2, 1, 0, 0, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
    out.extend_from_slice(text);
    out.resize(size, 0);
    out
}

/// A little-endian revision-0 GNU `.mo` catalog of `pairs`, padded with NULs to `size` bytes.
fn mo_image(pairs: &[(&[u8], &[u8])], size: usize) -> Vec<u8> {
    let n = pairs.len();
    let orig_off = 28usize;
    let trans_off = 28 + 8 * n;
    let base = 28 + 16 * n;
    let mut strings = Vec::new();
    let mut descs = Vec::new();
    for (k, _) in pairs {
        descs.push((k.len(), base + strings.len()));
        strings.extend_from_slice(k);
        strings.push(0);
    }
    for (_, v) in pairs {
        descs.push((v.len(), base + strings.len()));
        strings.extend_from_slice(v);
        strings.push(0);
    }
    let mut out = Vec::with_capacity(size.max(base + strings.len()));
    for w in [0x9504_12de_u32, 0, n as u32, orig_off as u32, trans_off as u32, 0, base as u32] {
        out.extend_from_slice(&w.to_le_bytes());
    }
    for (len, off) in descs {
        out.extend_from_slice(&(len as u32).to_le_bytes());
        out.extend_from_slice(&(off as u32).to_le_bytes());
    }
    out.extend_from_slice(&strings);
    assert!(out.len() <= size, "mo_image size {size} smaller than payload {}", out.len());
    out.resize(size, 0);
    out
}

/// Whether `load` gave an image of exactly `want`, unloading the image afterwards.
fn is_image(load: Load, want: &[u8]) -> bool {
    match load {
        Load::Image(i) => Catalogs::with(|c| {
            let ok = c.bytes_at(i.addr, i.len) == want;
            c.unload(&i);
            ok
        }),
        _ => false,
    }
}

fn refused_map_child(_: &CSys) -> i32 {
    // Catalogs above COPY_LIMIT map when allowed; catalogs up to COPY_LIMIT never file-map.
    let before = FILE_MAPS.load(Relaxed);
    let huge = HUGE_MAP.get().unwrap();
    let Load::Image(img) = Catalogs::with(|c| c.load(huge)) else {
        return 2;
    };
    let mapped_huge = FILE_MAPS.load(Relaxed) == before + 1;
    Catalogs::with(|c| c.unload(&img));
    if !mapped_huge {
        return 3;
    }

    // With file mapping refused, every size class (small, page-aligned, and > COPY_LIMIT) loads
    // cleanly through the anonymous copy path with zero file mappings.
    FAIL_FILE_MAP.store(true, Relaxed);
    let before = FILE_MAPS.load(Relaxed);
    let all = REFUSED.get().unwrap().iter().all(|(path, want)| is_image(Catalogs::with(|c| c.load(path)), want));
    if !all {
        return 1;
    }
    if FILE_MAPS.load(Relaxed) != before { 4 } else { 0 }
}

/// Clauses: no spec clause (D-7.5 catalog images). Catalogs up to `COPY_LIMIT` load directly via
/// anonymous copy, and oversized catalogs (`> COPY_LIMIT`) fall back to the copy path when file
/// mapping is refused (`FAIL_FILE_MAP`), yielding the file bytes plus a trailing NUL.
#[test]
fn catalog_refused_mapping_loads_the_copy() {
    let d = dir("refused");
    let huge_nul = fill(COPY_LIMIT + 4096, 0);
    HUGE_MAP.get_or_init(|| write(&d, "huge-allowed.mo", &huge_nul));
    REFUSED.get_or_init(|| {
        [
            ("small.mo", b"catalog".to_vec()),
            ("small-nul.mo", b"catalog\0".to_vec()),
            ("page.mo", fill(4096, b'a')),
            ("page-nul.mo", fill(4096, 0)),
            ("huge.mo", fill(COPY_LIMIT + 7, b'z')),
            ("huge-page.mo", fill(COPY_LIMIT + 4096, b'a')),
            ("huge-page-nul.mo", huge_nul),
        ]
        .into_iter()
        .map(|(name, body)| (write(&d, name, &body), [body, vec![0]].concat()))
        .collect()
    });
    let end = selftest::in_child(refused_map_child).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(
        end,
        ChildEnd::Exited(0),
        "1: refused image differs from copy; 2: oversized catalog failed to load; 3: oversized catalog did not file-map; 4: file-mapped while FAIL_FILE_MAP set"
    );
}

fn check_cat_case(path: &[u8], live_path: &[u8], text: &[u8]) -> i32 {
    let name = path.as_ptr().cast::<c_char>();
    // Untouched: opens via anonymous copy (no file-backed mapping) and returns its message.
    EMPTY_AFTER_FSTAT.store(false, Relaxed);
    let maps = FILE_MAPS.load(Relaxed);
    let cd = s::catopen(name, 0);
    if cd.addr() == usize::MAX || FILE_MAPS.load(Relaxed) != maps {
        return 1;
    }
    let got = s::catgets(cd, 1, 1, core::ptr::null()).expose_provenance();
    if Catalogs::with(|c| c.bytes_at(got, text.len()) != text) || s::catclose(cd) != 0 {
        return 2;
    }

    // Truncated in place *after* catopen returned: catgets still reads the anonymous copy without SIGBUS.
    let live_name = live_path.as_ptr().cast::<c_char>();
    let cd = s::catopen(live_name, 0);
    if cd.addr() == usize::MAX || FILE_MAPS.load(Relaxed) != maps {
        return 3;
    }
    let Ok(kpath) = KStr::from_nul_terminated(live_path) else { return 4 };
    if let Ok(w) = CSys.openat(Fd::CWD, kpath, O_WRONLY | O_TRUNC | O_CLOEXEC, 0) {
        let _ = CSys.close(w);
    } else {
        return 4;
    }
    let got = s::catgets(cd, 1, 1, core::ptr::null()).expose_provenance();
    if Catalogs::with(|c| c.bytes_at(got, text.len()) != text) || s::catclose(cd) != 0 {
        return 5;
    }

    // Emptied between fstat and reading: copy_of reads a short copy (empty) instead of mapping,
    // so catopen returns (nl_catd)-1 with EINVAL and no SIGBUS.
    EMPTY_AFTER_FSTAT.store(true, Relaxed);
    let maps = FILE_MAPS.load(Relaxed);
    errno::set_raw(0);
    let cd = s::catopen(name, 0);
    if cd.addr() != usize::MAX || errno::get() != 22 {
        return 6;
    }
    if FILE_MAPS.load(Relaxed) != maps { 7 } else { 0 }
}

fn emptied_child(_: &CSys) -> i32 {
    let f = EMPTIED.get().unwrap();
    let r = check_cat_case(&f.small_path, &f.small_live, &f.small_text);
    if r != 0 {
        return r;
    }
    let r = check_cat_case(&f.page_path, &f.page_live, &f.page_text);
    if r != 0 { 10 + r } else { 0 }
}

/// Clauses: no spec clause (D-7.5 catalog images). Both non-page-multiple and page-multiple `.cat`
/// catalogs load into read-only anonymous copies, so truncating the backing file after `catopen`
/// or between `fstat` and reading (`EMPTY_AFTER_FSTAT`) never raises `SIGBUS` and fails `catopen`
/// cleanly with `EINVAL`.
#[test]
fn catalog_emptied_after_fstat_gives_a_short_copy() {
    let d = dir("emptied");
    let small_text = b"small-msg".to_vec();
    let page_text = vec![b'm'; 4096 - 36 - 1];
    let small_bytes = cat_image(&small_text, 100);
    let page_bytes = cat_image(&page_text, 4096);
    EMPTIED.get_or_init(|| CatFixtures {
        small_path: [write(&d, "small.cat", &small_bytes), vec![0]].concat(),
        small_live: [write(&d, "small-live.cat", &small_bytes), vec![0]].concat(),
        small_text,
        page_path: [write(&d, "page.cat", &page_bytes), vec![0]].concat(),
        page_live: [write(&d, "page-live.cat", &page_bytes), vec![0]].concat(),
        page_text,
    });
    let end = selftest::in_child_quiet(emptied_child).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(
        end,
        ChildEnd::Exited(0),
        "1/11: untouched catalog failed or file-mapped; 2/12: untouched message mismatch; 3/13: live open failed; 4/14: truncate failed; 5/15: post-open truncated catgets mismatch; 6/16: emptied catalog did not fail with EINVAL; 7/17: emptied catalog was file-mapped; signal: SIGBUS"
    );
}

static XX_LOCALE: Locale = Locale::c_utf8(b"xx");

struct XxHost<'a, 'id>(&'a Catalogs<'id>);

impl Host for XxHost<'_, '_> {
    fn bytes_at(&self, addr: usize, len: usize) -> &[u8] {
        self.0.bytes_at(addr, len)
    }
    fn words_at(&self, addr: usize, n: usize) -> &[AtomicUsize] {
        self.0.words_at(addr, n)
    }
    fn load(&self, path: &[u8]) -> Load {
        self.0.load(path)
    }
    fn load_text(&self, path: &[u8]) -> Load {
        self.0.load_text(path)
    }
    fn unload(&self, image: &Image) {
        self.0.unload(image)
    }
    fn identity(&self, path: &[u8]) -> Option<Identity> {
        self.0.identity(path)
    }
    fn language(&self) -> Option<&[u8]> {
        None
    }
    fn locale(&self) -> &'static Locale {
        &XX_LOCALE
    }
    fn codec(&self, name: &[u8]) -> Option<Codec> {
        self.0.codec(name)
    }
    fn charmap_at(&self, addr: usize) -> &'static Charmap {
        self.0.charmap_at(addr)
    }
}

/// Clauses: s7_7_c_0 (D-7.5 catalog images). Both non-page-multiple and page-multiple `.mo`
/// catalogs load into read-only anonymous copies, so truncating the backing file after load or
/// between `fstat` and reading (`EMPTY_AFTER_FSTAT`) never raises `SIGBUS`: post-load lookups
/// continue to translate, and truncated loads cleanly return untranslated (`None`).
#[test]
fn gettext_emptied_after_fstat_fails_cleanly_without_sigbus() {
    const CHILD_ENV: &str = "NIJI_CATALOG_GETTEXT_TRUNC_CHILD";
    if std::env::var_os(CHILD_ENV).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "gettext_emptied_after_fstat_fails_cleanly_without_sigbus", "--include-ignored", "--test-threads=1", "--nocapture"])
            .env(CHILD_ENV, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains("running 1 test"),
            "gettext truncation child failed: {:?}\nstdout: {stdout}\nstderr: {stderr}",
            out.status,
        );
        return;
    }

    let d = dir("gettext");
    let mo_dir = d.join("xx/LC_MESSAGES");
    std::fs::create_dir_all(&mo_dir).unwrap();
    let pairs: [(&[u8], &[u8]); 2] = [(b"", b"Content-Type: text/plain; charset=UTF-8\n"), (b"hello", b"hallo")];
    let small_mo = mo_image(&pairs, 137);
    let page_mo = mo_image(&pairs, 4096);
    std::fs::write(mo_dir.join("small_ok.mo"), &small_mo).unwrap();
    std::fs::write(mo_dir.join("page_ok.mo"), &page_mo).unwrap();
    std::fs::write(mo_dir.join("small_trunc.mo"), &small_mo).unwrap();
    std::fs::write(mo_dir.join("page_trunc.mo"), &page_mo).unwrap();

    let dir_bytes = d.as_os_str().as_encoded_bytes();
    const LC_MESSAGES: i32 = 5;

    Catalogs::with(|c| {
        let host = XxHost(c);
        for dom in [&b"small_ok"[..], b"page_ok", b"small_trunc", b"page_trunc"] {
            assert!(intl::bind(&CSys, &host, Setting::Directory, Some(dom), Some(dir_bytes)).is_some());
        }

        // Untouched loads (this also loads any system alias file before EMPTY_AFTER_FSTAT is armed).
        let maps = FILE_MAPS.load(Relaxed);
        for dom in [&b"small_ok"[..], b"page_ok"] {
            let addr = intl::translate(&CSys, &host, Some(dom), b"hello", None, LC_MESSAGES).expect("untouched .mo translates");
            assert_eq!(host.bytes_at(addr, 5), b"hallo");
        }
        assert_eq!(FILE_MAPS.load(Relaxed), maps, "small and page .mo catalogs must not file-map");

        // Truncating already-loaded .mo files on disk must not affect live lookups or raise SIGBUS.
        std::fs::write(mo_dir.join("small_ok.mo"), b"").unwrap();
        std::fs::write(mo_dir.join("page_ok.mo"), b"").unwrap();
        for dom in [&b"small_ok"[..], b"page_ok"] {
            let addr = intl::translate(&CSys, &host, Some(dom), b"hello", None, LC_MESSAGES).expect("loaded .mo survives truncation");
            assert_eq!(host.bytes_at(addr, 5), b"hallo");
        }

        // Truncating between fstat and reading must fail parsing cleanly (untranslated) with no SIGBUS.
        EMPTY_AFTER_FSTAT.store(true, Relaxed);
        let maps = FILE_MAPS.load(Relaxed);
        for dom in [&b"small_trunc"[..], b"page_trunc"] {
            assert_eq!(intl::translate(&CSys, &host, Some(dom), b"hello", None, LC_MESSAGES), None, "truncated .mo must not translate");
        }
        EMPTY_AFTER_FSTAT.store(false, Relaxed);
        assert_eq!(FILE_MAPS.load(Relaxed), maps, "truncated .mo catalogs must not file-map");
    });

    let _ = std::fs::remove_dir_all(&d);
}
