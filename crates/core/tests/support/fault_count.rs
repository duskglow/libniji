//! Fault counts of the fault probes (`tests/oracle/fault_count.h`): [`parse`] reads a probe's report, [`pin`] keeps
//! the files a probe maps in the page cache while it runs. A count is exact only if every file page the program
//! touches is in the page cache: a page the kernel reclaimed (a gate's memory limit reclaims the page cache of its
//! build tree) is read back by a major fault, and fault-around then skips the pages around it that are not in the
//! cache, so one run reads more or fewer faults than the program takes. Pinned, the pages stay; a run that still
//! takes a major fault is refused, not counted.
#![allow(dead_code)]

use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

use niji_boundary::sys::CSys;
use niji_kernel::mem::Region;
use niji_kernel::uapi::{Rlimit, MAP_SHARED, PROT_READ, RLIMIT_MEMLOCK};
use niji_kernel::{Fd, Sys};

/// The count of a probe's report, `faults <n> major <m>` (`fault_count_report`). Err: no report, a failed count, or
/// a run with a major fault (its count depends on what the page cache held).
pub(crate) fn parse(stderr: &str) -> Result<u64, String> {
    let words: Vec<&str> = stderr.split_whitespace().collect();
    let ["faults", n, "major", m] = words.as_slice() else {
        return Err(format!("unexpected output {stderr:?}"));
    };
    let n: u64 = n.parse().map_err(|_| format!("the probe did not count: {stderr:?}"))?;
    match *m {
        "0" => Ok(n),
        m => Err(format!(
            "{m} major faults in a run that counted {n}: a page of the program's files was not in the page cache, so the count is not the program's own (was a file left unpinned? see a NOTE above)"
        )),
    }
}

/// Files mapped and locked in this process: the page cache keeps their pages (a locked page is never reclaimed)
/// until this is dropped.
pub(crate) struct Pinned(Vec<Region>);

impl Drop for Pinned {
    fn drop(&mut self) {
        for r in self.0.drain(..) {
            let _ = CSys.munmap(r);
        }
    }
}

/// Pins every regular file in `files`, and every regular file directly in each directory of `dirs`. A file that
/// cannot be pinned (RLIMIT_MEMLOCK too small) is named in a NOTE; a run that then takes a major fault fails [`parse`].
pub(crate) fn pin(files: &[&Path], dirs: &[&Path]) -> Pinned {
    raise_memlock();
    let mut all: Vec<PathBuf> = files.iter().map(|f| f.to_path_buf()).collect();
    for d in dirs {
        let mut listed: Vec<PathBuf> = std::fs::read_dir(d).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
        listed.sort();
        all.extend(listed.into_iter().filter(|p| p.is_file()));
    }
    let mut held = Vec::with_capacity(all.len());
    for f in &all {
        match pin_one(f) {
            Ok(Some(r)) => held.push(r),
            Ok(None) => {}
            Err(why) => eprintln!("NOTE: {} is not pinned in the page cache: {why}", f.display()),
        }
    }
    Pinned(held)
}

fn pin_one(f: &Path) -> Result<Option<Region>, String> {
    let file = std::fs::File::open(f).map_err(|e| format!("open: {e}"))?;
    let len = file.metadata().map_err(|e| format!("stat: {e}"))?.len();
    let len = usize::try_from(len).map_err(|_| format!("{len} bytes"))?;
    if len == 0 {
        return Ok(None);
    }
    let r = CSys.mmap(0, len, PROT_READ, MAP_SHARED, Some(Fd::new(file.as_raw_fd())), 0).map_err(|e| format!("mmap: {e:?}"))?;
    if let Err(e) = CSys.mlock(&r) {
        let _ = CSys.munmap(r);
        return Err(format!("mlock of {len} bytes: {e:?} (RLIMIT_MEMLOCK)"));
    }
    Ok(Some(r))
}

/// Raises this process's soft RLIMIT_MEMLOCK to its hard limit (no privilege needed).
fn raise_memlock() {
    if let Ok(l) = CSys.prlimit(0, RLIMIT_MEMLOCK, None) {
        if l.cur < l.max {
            let _ = CSys.prlimit(0, RLIMIT_MEMLOCK, Some(&Rlimit { cur: l.max, max: l.max }));
        }
    }
}
