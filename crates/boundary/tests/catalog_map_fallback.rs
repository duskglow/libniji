//! Compiled message catalogs load without depending on the file mapping: a mapping the kernel
//! refuses gives the same image as the copy path, and a page-sized catalog emptied after its
//! `fstat` is read into a short copy, so `catopen` fails cleanly (D-7.5 catalog images).

#![allow(clippy::unwrap_used, missing_docs)]

use core::ffi::c_char;
use core::sync::atomic::Ordering::Relaxed;
use niji_boundary::catalog::{Catalogs, EMPTY_AFTER_FSTAT, FAIL_FILE_MAP, FILE_MAPS};
use niji_boundary::errno;
use niji_boundary::posix::s07_locale as s;
use niji_boundary::selftest::{self, ChildEnd};
use niji_boundary::sys::CSys;
use niji_legacy::intl::{Host, Load};
use std::path::PathBuf;
use std::sync::OnceLock;

/// A catalog's path and the image the copy path gives (its bytes and a NUL).
type Fixture = (Vec<u8>, Vec<u8>);

/// The refused-mapping fixtures, built in the parent before the fork (the child allocates nothing).
static REFUSED: OnceLock<Vec<Fixture>> = OnceLock::new();
/// The page-sized catalog's path, NUL-terminated, and its message 1 of set 1; built before the fork.
static EMPTIED: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();

/// A new directory for test `tag` of this process.
fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("niji-catalog-map-fallback-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `body` written to the file `name` in `d`: its path.
fn write(d: &std::path::Path, name: &str, body: &[u8]) -> Vec<u8> {
    std::fs::write(d.join(name), body).unwrap();
    d.join(name).into_os_string().into_encoded_bytes()
}

/// A page of `a`s, its last byte `last`.
fn page(last: u8) -> Vec<u8> {
    [vec![b'a'; 4095], vec![last]].concat()
}

/// An X/Open catalog of one plane holding message 1 of set 1, `text`, padded to `size` bytes in all.
fn cat_image(text: &[u8], size: usize) -> Vec<u8> {
    let mut out: Vec<u8> = [0x9604_08de_u32, 1, 1, 2, 1, 0, 0, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
    out.extend_from_slice(text);
    out.resize(size, 0);
    out
}

/// Whether `load` gave an image of exactly `want`.
fn is_image(load: Load, want: &[u8]) -> bool {
    matches!(load, Load::Image(i) if Catalogs::with(|c| c.bytes_at(i.addr, i.len) == want))
}

fn refused_map_child(_: &CSys) -> i32 {
    FAIL_FILE_MAP.store(true, Relaxed);
    let all = REFUSED.get().unwrap().iter().all(|(path, want)| is_image(Catalogs::with(|c| c.load(path)), want));
    if all { 0 } else { 1 }
}

/// Clauses: no spec clause (D-7.5 catalog images). A catalog whose mapping the kernel refuses
/// (`FAIL_FILE_MAP`: an invalid mapping type, EINVAL) is still loaded, through its copy: the file
/// and a NUL, for each termination route (small and page-sized, with and without a final NUL).
#[test]
fn catalog_refused_mapping_loads_the_copy() {
    let d = dir("refused");
    REFUSED.get_or_init(|| {
        [("small.mo", b"catalog".to_vec()), ("small-nul.mo", b"catalog\0".to_vec()), ("page.mo", page(b'a')), ("page-nul.mo", page(0))]
            .into_iter()
            .map(|(name, body)| (write(&d, name, &body), [body, vec![0]].concat()))
            .collect()
    });
    let end = selftest::in_child(refused_map_child).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(end, ChildEnd::Exited(0), "1: an image differs from the copy");
}

fn emptied_child(_: &CSys) -> i32 {
    let (path, text) = EMPTIED.get().unwrap();
    let name = path.as_ptr().cast::<c_char>();
    // Untouched, the fixture is a catalog that maps and gives its message.
    let maps = FILE_MAPS.load(Relaxed);
    let cd = s::catopen(name, 0);
    if cd.addr() == usize::MAX || FILE_MAPS.load(Relaxed) == maps {
        return 1;
    }
    let got = s::catgets(cd, 1, 1, core::ptr::null()).expose_provenance();
    if Catalogs::with(|c| c.bytes_at(got, text.len()) != text.as_slice()) || s::catclose(cd) != 0 {
        return 2;
    }
    // Emptied after the fstat: the pread of the last byte finds no byte, so the file is read into
    // a copy (short: empty) instead of mapped, and the copy is not a catalog.
    EMPTY_AFTER_FSTAT.store(true, Relaxed);
    let maps = FILE_MAPS.load(Relaxed);
    errno::set_raw(0);
    let cd = s::catopen(name, 0);
    if cd.addr() != usize::MAX || errno::get() != 22 {
        return 3;
    }
    if FILE_MAPS.load(Relaxed) != maps { 4 } else { 0 }
}

/// Clauses: no spec clause (D-7.5 catalog images). A page-sized catalog emptied by another opener
/// between the load's `fstat` and its use (`EMPTY_AFTER_FSTAT`) is read into a short copy, so
/// `catopen` returns `(nl_catd)-1` with `EINVAL` and no signal. Not covered, by design: a catalog
/// whose size is not a page multiple is mapped without any read, so if it is emptied in place,
/// the parse that follows (`catopen`, `gettext`) faults (SIGBUS), as any mapped file does.
#[test]
fn catalog_emptied_after_fstat_gives_a_short_copy() {
    let d = dir("emptied");
    let text = vec![b'm'; 4096 - 36 - 1];
    EMPTIED.get_or_init(|| ([write(&d, "page.cat", &cat_image(&text, 4096)), vec![0]].concat(), text));
    let end = selftest::in_child_quiet(emptied_child).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(
        end,
        ChildEnd::Exited(0),
        "1: the untouched catalog did not open mapped; 2: its message differs; 3: the emptied one did not fail with EINVAL; 4: it was mapped; a signal: the emptied file was read through a mapping"
    );
}
