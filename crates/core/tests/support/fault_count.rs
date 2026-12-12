//! Fault counts of the fault probes (`tests/oracle/fault_count.h`). A count is exact only if every file page the
//! program touches is in the page cache: a page the kernel reclaimed (a gate's memory limit reclaims the page cache
//! of its build tree) is read back by a major fault, and fault-around then skips the pages around it that are not
//! in the cache, so one run reads more or fewer faults than the program takes. [`series`] therefore pins, for the
//! whole series, the file ranges the program maps (as its warm-up run reported them), and drops a run with a
//! major fault.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use niji_boundary::sys::CSys;
use niji_kernel::mem::Region;
use niji_kernel::uapi::{Rlimit, MAP_SHARED, PROT_READ, RLIMIT_MEMLOCK};
use niji_kernel::{Fd, Sys};

/// Files a dynamic loader maps and unmaps before the program's report, so no run's maps list them; pinned whole
/// when they exist.
pub(crate) const TRANSIENT: &[&str] = &["/etc/ld.so.cache"];

/// One file-backed mapping of a run, as `/proc/self/maps` names it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Mapped {
    pub path: PathBuf,
    /// The file system's device number (`st_dev`).
    pub dev: u64,
    pub ino: u64,
    pub offset: u64,
    pub len: u64,
}

/// A probe's report (`fault_count_report`): `faults <n> major <m>`, then the run's `/proc/self/maps`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Report {
    pub count: u64,
    pub major: u64,
    pub maps: Vec<Mapped>,
}

/// Reads a probe's report from its stderr. Err: no report or a failed count.
pub(crate) fn parse(stderr: &str) -> Result<Report, String> {
    let mut lines = stderr.lines();
    let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
    let ["faults", n, "major", m] = head.as_slice() else {
        return Err(format!("unexpected output {stderr:?}"));
    };
    let (Ok(count), Ok(major)) = (n.parse::<u64>(), m.parse::<u64>()) else {
        return Err(format!("the probe did not count: {:?}", head.join(" ")));
    };
    let mut maps = Vec::new();
    for l in lines {
        // start-end perms offset dev inode path
        let f: Vec<&str> = l.splitn(6, ' ').collect();
        let [range, _, offset, dev, ino, path] = f.as_slice() else { return Err(format!("unexpected maps line {l:?}")) };
        let path = path.trim_start();
        let ino: u64 = ino.parse().map_err(|_| format!("unexpected maps line {l:?}"))?;
        if ino == 0 || !path.starts_with('/') {
            continue;
        }
        let hex = |s: &str| u64::from_str_radix(s, 16).map_err(|_| format!("unexpected maps line {l:?}"));
        let hex32 = |s: &str| u32::from_str_radix(s, 16).map_err(|_| format!("unexpected maps line {l:?}"));
        let (start, end) = range.split_once('-').ok_or_else(|| format!("unexpected maps line {l:?}"))?;
        let (start, end) = (hex(start)?, hex(end)?);
        let (major, minor) = dev.split_once(':').ok_or_else(|| format!("unexpected maps line {l:?}"))?;
        let dev = niji::fs::makedev(hex32(major)?, hex32(minor)?);
        maps.push(Mapped { path: PathBuf::from(path), dev, ino, offset: hex(offset)?, len: end.saturating_sub(start) });
    }
    Ok(Report { count, major, maps })
}

/// The count of one counted run, None if it took a major fault: not a sample, since its count then depends on the
/// page cache, or on a fault the kernel retried, not only on the program.
pub(crate) fn counted(r: &Report) -> Option<u64> {
    (r.major == 0).then_some(r.count)
}

/// Runs `run` (the stderr of one run of a probe; its argument says whether it is the warm-up, which must set
/// NIJI_MAPS=1 so the probe lists its mappings) once as a warm-up, pins the file ranges the warm-up mapped, then
/// counts up to `2 * runs` runs until `runs` have no major fault; `before` is called before each counted run. A
/// run with a major fault is dropped (named on stderr with its major count) whatever it counted; Err when fewer
/// than `runs` clean runs remain, so a persistent major fault still fails. A mapped path that does not name the
/// mapped file (a bind mount in a namespace of the run's own) is looked up by device and inode in `roots`.
/// Returns the warm-up's count and the counted runs'.
pub(crate) fn series(runs: usize, roots: &[&Path], mut before: impl FnMut(&Pinned), mut run: impl FnMut(bool) -> String) -> Result<(u64, Vec<u64>), String> {
    let warm = parse(&run(true))?;
    if warm.maps.is_empty() {
        return Err("the warm-up run listed no mappings (NIJI_MAPS=1 not passed?)".into());
    }
    let pinned = pin(&warm.maps, roots)?;
    let mut seen = Vec::with_capacity(runs);
    let mut dropped = Vec::new();
    while seen.len() < runs {
        if dropped.len() > runs {
            return Err(format!("{} of {} runs took major faults with the files their warm-up mapped pinned (count, major faults: {dropped:?}); clean runs {seen:?}", dropped.len(), dropped.len() + seen.len()));
        }
        before(&pinned);
        let r = parse(&run(false))?;
        match counted(&r) {
            Some(n) => seen.push(n),
            None => {
                eprintln!("NOTE: dropped a run with {} major faults (it counted {})", r.major, r.count);
                dropped.push((r.count, r.major));
            }
        }
    }
    Ok((warm.count, seen))
}

/// File ranges mapped and locked in this process: the page cache keeps their pages (a locked page is never
/// reclaimed) until this is dropped.
pub(crate) struct Pinned {
    regions: Vec<Region>,
    /// (device, inode) of each file in `files`.
    inodes: BTreeSet<(u64, u64)>,
    /// The files with a range mapped and locked, each once.
    pub files: Vec<PathBuf>,
}

impl Drop for Pinned {
    fn drop(&mut self) {
        for r in self.regions.drain(..) {
            let _ = CSys.munmap(r);
        }
    }
}

/// Pins each mapping's range of its file, and the [`TRANSIENT`] files whole. Err: a mapped file not found. A range
/// that cannot be locked (RLIMIT_MEMLOCK too small) gets a NOTE; a run that then takes a major fault is dropped.
pub(crate) fn pin(maps: &[Mapped], roots: &[&Path]) -> Result<Pinned, String> {
    raise_memlock();
    let mut p = Pinned { regions: Vec::new(), inodes: BTreeSet::new(), files: Vec::new() };
    let wanted: BTreeSet<&Mapped> = maps.iter().collect();
    let mut ranges: Vec<(PathBuf, u64, Option<u64>)> = Vec::with_capacity(wanted.len().saturating_add(TRANSIENT.len()));
    // A file the run removed (`(deleted)`) is one it made for itself: no other run maps it.
    for m in wanted.into_iter().filter(|m| !m.path.to_string_lossy().ends_with(" (deleted)")) {
        let f = resolve(m, roots).ok_or_else(|| format!("{} (inode {}) is mapped but not found to pin", m.path.display(), m.ino))?;
        ranges.push((f, m.offset, Some(m.len)));
    }
    ranges.extend(TRANSIENT.iter().map(PathBuf::from).filter(|t| t.is_file()).map(|t| (t, 0, None)));
    for (f, offset, len) in ranges {
        if let Err(why) = pin_range(&mut p, &f, offset, len) {
            eprintln!("NOTE: {} is not pinned in the page cache: {why}", f.display());
        }
    }
    Ok(p)
}

/// The file `m` maps: its own path if that names its file (device and inode), else that file under `roots`.
fn resolve(m: &Mapped, roots: &[&Path]) -> Option<PathBuf> {
    if std::fs::metadata(&m.path).is_ok_and(|s| (s.dev(), s.ino()) == (m.dev, m.ino)) {
        return Some(m.path.clone());
    }
    let mut todo: Vec<PathBuf> = roots.iter().map(|r| r.to_path_buf()).collect();
    while let Some(d) = todo.pop() {
        // FS-ORDER: looks for one file; every path that matches names the same file.
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (path, Ok(s)) = (e.path(), e.metadata()) else { continue };
            if s.is_dir() {
                todo.push(path);
            } else if s.is_file() && (s.dev(), s.ino()) == (m.dev, m.ino) {
                return Some(path);
            }
        }
    }
    None
}

/// Maps and locks `len` bytes (None: to the end) of `f` from `offset` (page aligned), clamped to the file's size;
/// lists `f` in `p.files` once a range of it is locked.
fn pin_range(p: &mut Pinned, f: &Path, offset: u64, len: Option<u64>) -> Result<(), String> {
    let meta = std::fs::metadata(f).map_err(|e| format!("stat: {e}"))?;
    let file = std::fs::File::open(f).map_err(|e| format!("open: {e}"))?;
    let len = meta.len().saturating_sub(offset).min(len.unwrap_or(u64::MAX));
    let len = usize::try_from(len).map_err(|_| format!("{len} bytes"))?;
    if len == 0 {
        return Ok(());
    }
    let off = i64::try_from(offset).map_err(|_| format!("offset {offset}"))?;
    let r = CSys.mmap(0, len, PROT_READ, MAP_SHARED, Some(Fd::new(file.as_raw_fd())), off).map_err(|e| format!("mmap: {e:?}"))?;
    if let Err(e) = CSys.mlock(&r) {
        let _ = CSys.munmap(r);
        return Err(format!("mlock of {len} bytes: {e:?} (RLIMIT_MEMLOCK)"));
    }
    p.regions.push(r);
    if p.inodes.insert((meta.dev(), meta.ino())) {
        p.files.push(f.to_path_buf());
    }
    Ok(())
}

/// Raises this process's soft RLIMIT_MEMLOCK to its hard limit (no privilege needed).
fn raise_memlock() {
    if let Ok(l) = CSys.prlimit(0, RLIMIT_MEMLOCK, None)
        && l.cur < l.max
    {
        let _ = CSys.prlimit(0, RLIMIT_MEMLOCK, Some(&Rlimit { cur: l.max, max: l.max }));
    }
}
