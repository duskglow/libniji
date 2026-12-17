//! Compiled message catalogs load without depending on the file mapping: a mapping the kernel
//! refuses gives the same image as the copy path, and a file emptied after its `fstat` gives a
//! short copy or a mapping nothing has read, never a signal (D-7.5 catalog images).

#![allow(clippy::unwrap_used, missing_docs)]

use core::sync::atomic::Ordering::Relaxed;
use niji_boundary::catalog::{Catalogs, EMPTY_AFTER_FSTAT, FAIL_FILE_MAP, FILE_MAPS};
use niji_boundary::selftest::{self, ChildEnd};
use niji_boundary::sys::CSys;
use niji_legacy::intl::{Host, Load};
use std::path::PathBuf;
use std::sync::OnceLock;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// The fixture directory (made once, in the parent, before any child forks).
fn dir() -> &'static PathBuf {
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("niji-catalog-map-fallback-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

fn path(name: &str) -> Vec<u8> {
    dir().join(name).into_os_string().into_encoded_bytes()
}

/// The bytes a load gives (the image's `len` bytes), or how it failed.
fn bytes(load: Load) -> Result<Vec<u8>, Load> {
    match load {
        Load::Image(i) => Ok(Catalogs.bytes_at(i.addr, i.len).to_vec()),
        other => Err(other),
    }
}

/// The catalogs of both termination routes: page-sized (its last byte read) and not.
fn fixtures() -> [(&'static str, Vec<u8>); 4] {
    let mut page_nul = vec![b'a'; 4096];
    page_nul[4095] = 0;
    let fixtures = [("small.mo", b"catalog".to_vec()), ("small-nul.mo", b"catalog\0".to_vec()), ("page.mo", vec![b'a'; 4096]), ("page-nul.mo", page_nul)];
    for (name, body) in &fixtures {
        std::fs::write(dir().join(name), body).unwrap();
    }
    fixtures
}

fn refused_map_child(_: &CSys) -> i32 {
    let fixtures = fixtures_read();
    FAIL_FILE_MAP.store(true, Relaxed);
    let maps = FILE_MAPS.load(Relaxed);
    for (name, body) in &fixtures {
        let mut want = body.clone();
        want.push(0);
        if bytes(Catalogs.load(&path(name))).as_deref() != Ok(&want[..]) {
            return 1;
        }
    }
    if FILE_MAPS.load(Relaxed) != maps {
        return 2;
    }
    0
}

fn fixtures_read() -> Vec<(&'static str, Vec<u8>)> {
    ["small.mo", "small-nul.mo", "page.mo", "page-nul.mo"].into_iter().map(|n| (n, std::fs::read(dir().join(n)).unwrap())).collect()
}

/// Clauses: no spec clause (D-7.5 catalog images). A catalog whose mapping the kernel refuses
/// (`FAIL_FILE_MAP`: an invalid mapping type, EINVAL) is still loaded, through its copy: the file
/// and a NUL, for each termination route.
#[test]
fn catalog_refused_mapping_loads_the_copy() {
    fixtures();
    assert_eq!(selftest::in_child(refused_map_child).unwrap(), ChildEnd::Exited(0), "1: an image differs from the copy; 2: a file was mapped");
}

fn emptied_child(_: &CSys) -> i32 {
    EMPTY_AFTER_FSTAT.store(true, Relaxed);
    // Page-sized: the last byte is read with pread, finds the file empty, and the copy is short.
    match Catalogs.load(&path("shrink-page.mo")) {
        Load::Image(i) if i.file_len == 0 && Catalogs.bytes_at(i.addr, i.len) == b"\0" => {}
        Load::Missing(_) => {}
        _ => return 1,
    }
    // Not page-sized: mapped with nothing read; the load returns (its pages are not touched here).
    match Catalogs.load(&path("shrink-small.mo")) {
        Load::Image(_) | Load::Missing(_) => 0,
        _ => 2,
    }
}

/// Clauses: no spec clause (D-7.5 catalog images). A catalog emptied by another opener between
/// the load's `fstat` and its use (`EMPTY_AFTER_FSTAT`) ends the load with an error or a short
/// copy, never a signal (SIGBUS from a mapped page past the new end).
#[test]
fn catalog_emptied_after_fstat_never_faults() {
    let mut page = vec![b'a'; 4096];
    page[4095] = 0;
    std::fs::write(dir().join("shrink-page.mo"), &page).unwrap();
    std::fs::write(dir().join("shrink-small.mo"), b"catalog\0").unwrap();
    assert_eq!(selftest::in_child_quiet(emptied_child).unwrap(), ChildEnd::Exited(0), "1: page-sized load; 2: small load; a signal: a load read the emptied mapping");
}
