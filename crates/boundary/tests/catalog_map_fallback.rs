//! Compiled message catalogs load without depending on the file mapping: a mapping the kernel
//! refuses gives the same image as the copy path, and a file emptied after its `fstat` gives a
//! short copy or a mapping nothing has read, never a signal (D-7.5 catalog images).

#![allow(clippy::unwrap_used, missing_docs)]

use core::sync::atomic::Ordering::Relaxed;
use niji_boundary::catalog::{Catalogs, EMPTY_AFTER_FSTAT, FAIL_FILE_MAP, FILE_MAPS};
use niji_boundary::selftest::{self, ChildEnd};
use niji_boundary::sys::CSys;
use niji_legacy::intl::{Host, Load};
use std::sync::OnceLock;

/// A catalog's path and the image the copy path gives (its bytes and a NUL).
type Fixture = (Vec<u8>, Vec<u8>);

/// The refused-mapping fixtures, built in the parent before the fork (the child allocates nothing).
static REFUSED: OnceLock<Vec<Fixture>> = OnceLock::new();
/// The emptied files' paths (page-sized, then small), built before the fork.
static EMPTIED: OnceLock<[Vec<u8>; 2]> = OnceLock::new();

/// `body` written to a new file `name` in this test's directory: its path.
fn write(name: &str, body: &[u8]) -> Vec<u8> {
    let d = std::env::temp_dir().join(format!("niji-catalog-map-fallback-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(name), body).unwrap();
    d.join(name).into_os_string().into_encoded_bytes()
}

/// A page of `a`s, its last byte `last`.
fn page(last: u8) -> Vec<u8> {
    [vec![b'a'; 4095], vec![last]].concat()
}

/// Whether `load` gave an image of exactly `want`.
fn is_image(load: Load, want: &[u8]) -> bool {
    matches!(load, Load::Image(i) if Catalogs.bytes_at(i.addr, i.len) == want)
}

fn refused_map_child(_: &CSys) -> i32 {
    FAIL_FILE_MAP.store(true, Relaxed);
    let maps = FILE_MAPS.load(Relaxed);
    for (path, want) in REFUSED.get().unwrap() {
        if !is_image(Catalogs.load(path), want) {
            return 1;
        }
    }
    if FILE_MAPS.load(Relaxed) != maps { 2 } else { 0 }
}

/// Clauses: no spec clause (D-7.5 catalog images). A catalog whose mapping the kernel refuses
/// (`FAIL_FILE_MAP`: an invalid mapping type, EINVAL) is still loaded, through its copy: the file
/// and a NUL, for each termination route (small and page-sized, with and without a final NUL).
#[test]
fn catalog_refused_mapping_loads_the_copy() {
    REFUSED.get_or_init(|| {
        [("small.mo", b"catalog".to_vec()), ("small-nul.mo", b"catalog\0".to_vec()), ("page.mo", page(b'a')), ("page-nul.mo", page(0))]
            .into_iter()
            .map(|(name, body)| (write(name, &body), [body, vec![0]].concat()))
            .collect()
    });
    assert_eq!(selftest::in_child(refused_map_child).unwrap(), ChildEnd::Exited(0), "1: an image differs from the copy; 2: a file was mapped");
}

fn emptied_child(_: &CSys) -> i32 {
    let [page_sized, small] = EMPTIED.get().unwrap();
    EMPTY_AFTER_FSTAT.store(true, Relaxed);
    // Page-sized: the last byte is read with pread, finds the file empty, and the copy is short.
    match Catalogs.load(page_sized) {
        Load::Image(i) if i.file_len == 0 && Catalogs.bytes_at(i.addr, i.len) == b"\0" => {}
        Load::Missing(_) => {}
        _ => return 1,
    }
    // Not page-sized: mapped with nothing read; the load returns (its pages are not touched here).
    match Catalogs.load(small) {
        Load::Image(_) | Load::Missing(_) => 0,
        _ => 2,
    }
}

/// Clauses: no spec clause (D-7.5 catalog images). A catalog emptied by another opener between
/// the load's `fstat` and its use (`EMPTY_AFTER_FSTAT`) ends the load with an error or a short
/// copy, never a signal (SIGBUS from a mapped page past the new end).
#[test]
fn catalog_emptied_after_fstat_never_faults() {
    EMPTIED.get_or_init(|| [write("shrink-page.mo", &page(0)), write("shrink-small.mo", b"catalog\0")]);
    assert_eq!(selftest::in_child_quiet(emptied_child).unwrap(), ChildEnd::Exited(0), "1: page-sized load; 2: small load; a signal: a load read the emptied mapping");
}
