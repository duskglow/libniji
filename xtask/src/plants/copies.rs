//! The copies plants run in: their sources, warm copies and their sync, how many copies, and their baselines.

use super::*;

/// The source paths the copy must hold, sorted, and how they were found. In a git work tree (`.git` a directory or a
/// worktree's file): `git ls-files` of the tracked and the untracked-not-ignored files that exist (a tracked file
/// deleted in the work tree is not expected); a tracked file under `/target` is expected too (the copy then lacks it
/// and the run is refused). Otherwise (a synced role: no `.git`) every file and symlink below `src` outside `/target`
/// and `/fuzz/target`, symlinks not followed.
pub(super) fn source_paths(src: &Path) -> Result<(Vec<String>, &'static str), String> {
    if src.join(".git").exists() {
        let out = Command::new("git").arg("-C").arg(src).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).output().map_err(|e| format!("git ls-files: {e}"))?;
        if !out.status.success() {
            return Err(format!("git ls-files: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let mut paths: Vec<String> = String::from_utf8_lossy(&out.stdout).split('\0').filter(|p| !p.is_empty() && fs::symlink_metadata(src.join(p)).is_ok()).map(str::to_string).collect();
        paths.sort();
        paths.dedup();
        return Ok((paths, "git ls-files"));
    }
    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) -> Result<(), String> {
        for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            let name = e.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if path == "target" || path == "fuzz/target" {
                continue;
            }
            if e.file_type().map_err(|e| e.to_string())?.is_dir() {
                walk(&e.path(), &path, out)?;
            } else {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut paths = Vec::new();
    walk(src, "", &mut paths)?;
    paths.sort();
    Ok((paths, "every file of a tree without .git"))
}

/// The paths of `paths` that `copy` lacks (as a file, symlink or anything else; a dangling symlink counts as present).
pub(super) fn missing_in(copy: &Path, paths: &[String]) -> Vec<String> {
    paths.iter().filter(|p| fs::symlink_metadata(copy.join(p)).is_err()).cloned().collect()
}

/// The rsync arguments that leave a copy's build directories out of it: the source only.
pub(super) const COPY_EXCLUDES: [&str; 4] = ["--exclude", "/target", "--exclude", "/fuzz/target"];

/// The test caches a copy carries from the tree: test outputs whose absence in a copy is not a missing tool or
/// capability. A copy has its tree's tools, CPU features and privileges and builds its own products; what remains
/// is the locales the tests compile with `localedef` into `target/test-locales` and its `target/test-locales-<x>`
/// siblings.
pub(super) const CARRIED_PREFIX: &str = "test-locales";

/// Copy the tree's `target/test-locales*` directories ([`CARRIED_PREFIX`]) into `copy`'s
/// `target/`, equal to the tree's (`rsync -a --delete`), without the builders' lock files and private temporaries, so
/// the copy's tests find the locales the tree's tests made. A test still compiles any locale missing from them. The
/// directories carried.
pub fn carry_test_caches(src: &Path, copy: &Path) -> Result<Vec<String>, String> {
    let Ok(entries) = fs::read_dir(src.join("target")) else { return Ok(Vec::new()) };
    let mut names: Vec<String> = entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with(CARRIED_PREFIX)).collect();
    names.sort();
    if names.is_empty() {
        return Ok(names);
    }
    fs::create_dir_all(copy.join("target")).map_err(|e| format!("{}: {e}", copy.join("target").display()))?;
    for n in &names {
        let mut rsync = Command::new("rsync");
        rsync.args(["-a", "--delete", "--exclude", "*.lock", "--exclude", "*.tmp-*"]).arg(format!("{}/", src.join("target").join(n).display())).arg(copy.join("target").join(n));
        crate::run(&mut rsync).map_err(|e| format!("target/{n}: {e}"))?;
    }
    Ok(names)
}

/// PLANTS-WARM-COPY: the role's warm copies when `--warm` and `--cold` are not given: `plants-warm/<tree name>` in
/// `--dir`'s grandparent, beside the story directories (`/dev/shm/claude/<story>/plants-<n>` gives
/// `/dev/shm/claude/plants-warm/<role>`). `None` (every copy cold) when that grandparent is `/` or absent.
pub fn default_warm(dir: &Path, src: &Path) -> Option<PathBuf> {
    let grand = dir.parent()?.parent()?;
    grand.parent()?;
    Some(grand.join("plants-warm").join(src.file_name()?))
}

/// PLANTS-WARM-COPY: one warm copy, held by this run: its path and its lock (released when dropped, or when the process
/// ends however it ends).
pub(crate) struct Warm {
    pub(crate) path: PathBuf,
    pub(super) _lock: fs::File,
}

/// PLANTS-WARM-COPY: take warm copy `k` (from 0) of `root`, `<root>/copy-<k+1>`, by its exclusive `flock`
/// (`<root>/copy-<k+1>.lock`); `None` when another run holds it.
// xtask is host tooling built with the pinned stable toolchain; `File::try_lock` needs 1.89 (as in `so::lock_exclusive`).
#[allow(clippy::incompatible_msrv)]
pub(super) fn take_warm(root: &Path, k: usize) -> Result<Option<Warm>, String> {
    fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let lock = root.join(format!("copy-{}.lock", k + 1));
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    match file.try_lock() {
        Ok(()) => {
            // The lock file's mtime is the copy's last use, the order of eviction ([`fit_budget`]).
            file.set_modified(std::time::SystemTime::now()).map_err(|e| format!("{}: {e}", lock.display()))?;
            Ok(Some(Warm { path: root.join(format!("copy-{}", k + 1)), _lock: file }))
        }
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(format!("{}: {e}", lock.display())),
    }
}

/// The file in the warm copies' pool (the parent of every role's warm directory) where a host's
/// operator sets the pool's budget, a number of GiB.
pub const BUDGET_FILE: &str = "budget-gib";

/// Without [`BUDGET_FILE`], all warm copies on a file system may take this share of it together
/// (numerator, denominator): the rest is for the cold copies, builds and tests of the jobs running beside them.
pub const BUDGET_SHARE: (u64, u64) = (1, 3);

pub(super) fn gib(b: u64) -> String {
    format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64)
}

/// The warm copies' budget in `pool`, in bytes, and how it was found: [`BUDGET_FILE`] when it is a
/// regular file holding a number of GiB, else [`BUDGET_SHARE`] of the file system `pool` is on. A budget file that
/// is not one is ignored, and the reason is given.
pub(super) fn warm_budget(pool: &Path) -> Result<(u64, String), String> {
    use std::io::Read as _;
    let set = pool.join(BUDGET_FILE);
    let mut ignored = String::new();
    if let Ok(m) = fs::symlink_metadata(&set) {
        let mut text = String::new();
        let read = if m.is_file() { fs::File::open(&set).and_then(|f| f.take(64).read_to_string(&mut text)).map_err(|e| e.to_string()) } else { Err("not a regular file".into()) };
        match read.and_then(|_| text.trim().parse::<f64>().ok().filter(|g| g.is_finite() && (0.0..=1e6).contains(g)).ok_or_else(|| "not a number of GiB".to_string())) {
            Ok(g) => {
                let b = (g * (1u64 << 30) as f64) as u64;
                return Ok((b, format!("{} sets {}", set.display(), gib(b))));
            }
            Err(e) => ignored = format!("; {} ignored: {e}", set.display()),
        }
    }
    let out = Command::new("stat").args(["-f", "-c", "%b %S", "--"]).arg(pool).stdin(Stdio::null()).output().map_err(|e| format!("stat -f: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut f = text.split_whitespace().map(|n| n.parse::<u64>().ok());
    let size = match (out.status.success(), f.next().flatten(), f.next().flatten()) {
        (true, Some(blocks), Some(bsize)) => blocks.saturating_mul(bsize),
        _ => return Err(format!("stat -f {}: {}", pool.display(), String::from_utf8_lossy(&out.stderr).trim())),
    };
    let (num, den) = BUDGET_SHARE;
    Ok((size / den * num, format!("{num}/{den} of the {} file system{ignored}", gib(size))))
}

/// The space `path` takes on its file system (allocated blocks; symlinks not followed, a file
/// with several links once). What cannot be read counts nothing.
pub(super) fn disk_bytes(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    let mut seen = std::collections::HashSet::new();
    let (mut total, mut stack) = (0, vec![path.to_path_buf()]);
    while let Some(p) = stack.pop() {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if !m.is_dir() && m.nlink() > 1 && !seen.insert((m.dev(), m.ino())) {
            continue;
        }
        total += m.blocks() * 512;
        if m.is_dir() {
            stack.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        }
    }
    total
}

/// One warm copy of the pool: `<role>/copy-<n>`, a directory beside its lock file.
pub(super) struct PoolCopy {
    pub(super) path: PathBuf,
    pub(super) lock: PathBuf,
    pub(super) bytes: u64,
    /// The lock file's mtime: when a run last took the copy.
    pub(super) used: std::time::SystemTime,
}

/// Every warm copy in `pool`, least recently used first (equal times by path). Only a directory
/// (not a symlink) `<pool>/<role>/copy-<n>` with a `copy-<n>.lock` beside it is one.
pub(super) fn pool_copies(pool: &Path) -> Vec<PoolCopy> {
    let mut out = Vec::new();
    for role in fs::read_dir(pool).into_iter().flatten().flatten() {
        if !role.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for e in fs::read_dir(role.path()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let numbered = name.strip_prefix("copy-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            if !numbered || !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let lock = role.path().join(format!("{name}.lock"));
            let Ok(used) = fs::symlink_metadata(&lock).and_then(|m| if m.is_file() { m.modified() } else { Err(std::io::ErrorKind::InvalidInput.into()) }) else { continue };
            out.push(PoolCopy { bytes: disk_bytes(&e.path()), path: e.path(), lock, used });
        }
    }
    out.sort_by(|a, b| a.used.cmp(&b.used).then_with(|| a.path.cmp(&b.path)));
    out
}

/// What [`fit_budget`] did for one warm copy.
pub(super) struct Fitted {
    /// The copy may be used: the pool, with it at its expected size, is within the budget.
    pub(super) fits: bool,
    /// The copies removed, least recently used first, with their sizes (the copy itself last when it does not fit).
    pub(super) evicted: Vec<(PathBuf, u64)>,
    /// The budget, the pool's expected size and how the budget was found, for the run's line.
    pub(super) summary: String,
}

/// Make room in the warm copies' pool (`root`'s parent: every role's warm copies on the host) for
/// `own`, a copy this run holds. `own` is expected to take the larger of its size and the largest copy's (a copy grows
/// to that in a run). Over [`warm_budget`], the other copies that are free are locked, least recently used first,
/// each by its own lock taken without waiting (a copy another run holds is never removed), until what they free makes
/// room. Only then are they removed. When even all of them cannot make room, `own` does not fit and is removed (this
/// run holds it), so the cold copy the run uses instead does not sit beside an unused warm one; the free copies then go
/// only as far as the pool without `own` exceeds the budget.
#[allow(clippy::incompatible_msrv)]
pub(super) fn fit_budget(root: &Path, own: &Warm) -> Result<Fitted, String> {
    let pool = root.parent().unwrap_or(root);
    let (budget, how) = warm_budget(pool)?;
    let copies = pool_copies(pool);
    let own_bytes = copies.iter().find(|c| c.path == own.path).map_or(0, |c| c.bytes);
    let need = copies.iter().map(|c| c.bytes).max().unwrap_or(0);
    let rest = copies.iter().filter(|c| c.path != own.path).map(|c| c.bytes).sum::<u64>();
    // The locks are held until the copies chosen are removed, so no run takes one in between.
    let (mut free, mut freed) = (Vec::new(), 0);
    for c in copies.iter().filter(|c| c.path != own.path) {
        if need + rest - freed <= budget {
            break;
        }
        let file = fs::OpenOptions::new().write(true).open(&c.lock).map_err(|e| format!("{}: {e}", c.lock.display()))?;
        match file.try_lock() {
            Ok(()) => {
                freed += c.bytes;
                free.push((c, file));
            }
            Err(fs::TryLockError::WouldBlock) => {}
            Err(fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", c.lock.display())),
        }
    }
    let fits = need + rest - freed <= budget;
    let mut total = if fits { need + rest } else { rest };
    let mut evicted = Vec::new();
    for (c, _lock) in &free {
        if total <= budget {
            break;
        }
        remove_all(&c.path)?;
        total -= c.bytes;
        evicted.push((c.path.clone(), c.bytes));
    }
    if !fits && fs::symlink_metadata(&own.path).is_ok() {
        remove_all(&own.path)?;
        evicted.push((own.path.clone(), own_bytes));
    }
    Ok(Fitted { fits, evicted, summary: format!("budget {} ({how}), {} with this copy at {}", gib(budget), gib(need + rest - freed), gib(need)) })
}

/// PLANTS-WARM-COPY: cargo's own entries of a profile directory (`target/debug`, `target/product/release`, ...), the
/// ones a warm copy keeps. The uplifted binaries and libraries beside them go: cargo links them again for every unit
/// a build uses, fresh or rebuilt, so a command finds one only when its build ran in this run.
pub(super) const CARGO_PROFILE_ENTRIES: &[&str] = &[".fingerprint", "build", "deps", "examples", "incremental"];

/// PLANTS-WARM-COPY: prune the cargo target directory `dir` of a warm copy (`target`, `fuzz/target`) to cargo's build
/// cache, so the copy holds what a cold copy holds plus what cargo itself judges fresh. Kept: in a target directory
/// its `CACHEDIR.TAG`, its profile directories (holding `.fingerprint`) with [`CARGO_PROFILE_ENTRIES`] only, and its
/// nested target directories (holding `CACHEDIR.TAG` or a profile directory, as `target/product`), pruned the same
/// way. Everything else goes: the products (`target/niji`), test scratch (`target/tmp`), test caches and logs, and
/// what a test or a killed run left. The number of entries removed.
pub fn prune_to_cargo_cache(dir: &Path) -> Result<usize, String> {
    let is_profile = |d: &Path| d.join(".fingerprint").is_dir();
    let mut removed = 0;
    for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let (path, name) = (e.path(), e.file_name());
        let is_dir = e.file_type().map_err(|e| e.to_string())?.is_dir();
        if !is_dir && name == "CACHEDIR.TAG" {
            continue;
        }
        if is_dir && is_profile(&path) {
            for p in fs::read_dir(&path).map_err(|e| format!("{}: {e}", path.display()))? {
                let p = p.map_err(|e| e.to_string())?;
                let keep = p.file_type().map_err(|e| e.to_string())?.is_dir() && CARGO_PROFILE_ENTRIES.iter().any(|k| p.file_name() == *k);
                if !keep {
                    remove_all(&p.path())?;
                    removed += 1;
                }
            }
            continue;
        }
        if is_dir && holds_cargo(&path, 2) {
            removed += prune_to_cargo_cache(&path)?;
        } else {
            remove_all(&path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Whether the directory `d` is a cargo target directory: it holds `CACHEDIR.TAG` or a profile directory (holding
/// `.fingerprint`), or, `depth` levels down, a directory that does (`target/product` holding only `ld-pie/release`).
pub(super) fn holds_cargo(d: &Path, depth: usize) -> bool {
    d.join("CACHEDIR.TAG").is_file()
        || fs::read_dir(d).into_iter().flatten().flatten().any(|c| c.file_type().is_ok_and(|t| t.is_dir()) && (c.path().join(".fingerprint").is_dir() || (depth > 0 && holds_cargo(&c.path(), depth - 1))))
}

/// Remove `path` (a file, a symlink, or a directory with everything in it, symlinks not followed), first making
/// every directory below it writable and searchable when a test left one that is not.
pub(super) fn remove_all(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_dir() {
        return fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()));
    }
    if fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }
    fn open_up(d: &Path) {
        let _ = fs::set_permissions(d, fs::Permissions::from_mode(0o700));
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                open_up(&e.path());
            }
        }
    }
    open_up(path);
    fs::remove_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a warm sync did.
pub struct Synced {
    /// Files written (changed or new in the tree), each with a fresh mtime.
    pub written: usize,
    /// Paths removed from the copy because the tree has none.
    pub deleted: usize,
    /// Entries removed from the copy's target directories ([`prune_to_cargo_cache`]).
    pub pruned: usize,
}

/// PLANTS-WARM-COPY: bring the warm copy `copy` to the tree `src`. Its target directories are pruned to cargo's cache;
/// then rsync compares every file by content (`-c`) and keeps no times (no `-t`): a file that differs, such as a
/// plant's mutant a killed run left, is written again with a fresh mtime, newer than every build cargo made from the
/// old text, and a path the tree lacks is deleted. A second rsync pass that only compares (`-n`) must then find
/// nothing to change, else the copy is not used.
pub fn sync_warm(src: &Path, copy: &Path) -> Result<Synced, String> {
    // PLANTS-COPY-RESET-OUTPUTS: the pre-plant links a killed run left (they include a `CACHEDIR.TAG`, which would
    // make the prune below take them for a cargo target directory).
    let backup = copy.join(reset::BACKUP);
    if fs::symlink_metadata(&backup).is_ok() {
        remove_all(&backup)?;
    }
    let mut pruned = 0;
    for t in ["target", "fuzz/target"] {
        let t = copy.join(t);
        if fs::symlink_metadata(&t).is_ok_and(|m| m.is_dir()) {
            pruned += prune_to_cargo_cache(&t)?;
        }
    }
    let rsync = |check: bool| -> Result<String, String> {
        let mut cmd = Command::new("rsync");
        cmd.args(["-rlpDc", "--delete", "--itemize-changes"]).args(COPY_EXCLUDES);
        if check {
            cmd.arg("--dry-run");
        }
        let out = cmd.arg(format!("{}/", src.display())).arg(copy).stdin(Stdio::null()).output().map_err(|e| format!("rsync: {e}"))?;
        if !out.status.success() {
            return Err(format!("rsync{} failed ({}): {}", if check { " --dry-run" } else { "" }, out.status, String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let changes = rsync(false)?;
    let written = changes.lines().filter(|l| l.starts_with(">f")).count();
    let deleted = changes.lines().filter(|l| l.starts_with("*deleting")).count();
    let left = rsync(true)?;
    if !left.trim().is_empty() {
        let shown: Vec<&str> = left.lines().take(10).collect();
        return Err(format!("after the sync the copy still differs from the tree: {}", shown.join("; ")));
    }
    Ok(Synced { written, deleted, pruned })
}

/// PLANTS-COPIES: the peak RAM one plants copy needs, in bytes: its tree and target directories on the RAM file system plus
/// the build and the tests. Measured per copy on the current head (docs/plants.md, "Copies"); the larger host's figure,
/// rounded up.
pub const COPY_PEAK_BYTES: u64 = 14 << 30;

/// PLANTS-WARM-COPY: below this many CPUs a slot runs two copies only for a file of more than [`SPLIT_PLANTS`] plants:
/// the copies share the CPUs, so each copy's builds slow down and the split must win it back over enough plants.
pub const SPLIT_CPUS: usize = 8;

/// PLANTS-WARM-COPY: in a slot of fewer than [`SPLIT_CPUS`] CPUs, the plant count past which two copies pay. Cold, on
/// a 4-CPU slot, the split paid only past about 6 plants (one copy's baseline 10.2 min, two copies' 14.5 min each,
/// handoff/PIPELINE-TEST-TIME-1127-report.md); warm, on 4 CPUs, a 6-plant file took 1221 s in two copies against
/// 1433 s in one (handoff/PLANTS-WARM-COPY.md), so two copies from 6 plants on.
pub const SPLIT_PLANTS: usize = 5;

/// PLANTS-COPIES-WIDE: the most copies `--copies auto` runs. On a 12-CPU slot (warm copies, 13 plants that read no
/// products) three copies took 19% and 43% less wall time than two in two rounds, four took 14% and 25% more than
/// three (handoff/PLANTS-COPIES-WIDE.md), so auto stops at three. With a plant that reads the products, the copy that
/// builds them was the longest at two copies and three took 6% more on a quiet host, so auto then keeps two.
pub const AUTO_MAX_COPIES: usize = 3;

/// PLANTS-COPIES-WIDE: past two copies, auto gives each copy at least this many of the slot's CPUs ...
pub const CPUS_PER_COPY: usize = 4;

/// PLANTS-COPIES-WIDE: ... and at least this many of the file's plants (a copy's baseline must be shared by enough
/// plants to pay).
pub const PLANTS_PER_COPY: usize = 3;

/// PLANTS-COPIES: how many copies `--copies auto` (the default) runs, given the RAM this job may use (`None`: unknown),
/// the CPUs it may use and the plants in the file: two when that RAM holds two copies at [`COPY_PEAK_BYTES`] each, the
/// file has two plants or more, and (PLANTS-WARM-COPY) the slot has [`SPLIT_CPUS`] CPUs or the file more than
/// [`SPLIT_PLANTS`] plants; else one (a serial run). Where two qualify (PLANTS-COPIES-WIDE), the smallest of the
/// copies that RAM holds, the CPUs over [`CPUS_PER_COPY`], the plants over [`PLANTS_PER_COPY`] and [`AUTO_MAX_COPIES`],
/// when that is more than two and no plant reads the products (`reads_products`, asked only then).
pub fn auto_copies(limit: Option<u64>, cpus: usize, plants: usize, reads_products: impl FnOnce() -> bool) -> usize {
    match limit {
        Some(l) if l >= 2 * COPY_PEAK_BYTES && plants >= 2 && (cpus >= SPLIT_CPUS || plants > SPLIT_PLANTS) => {
            let ram = usize::try_from(l / COPY_PEAK_BYTES).unwrap_or(usize::MAX);
            let n = ram.min(cpus / CPUS_PER_COPY).min(plants / PLANTS_PER_COPY).clamp(2, AUTO_MAX_COPIES);
            if n > 2 && reads_products() { 2 } else { n }
        }
        _ => 1,
    }
}

/// The RAM this job may use, in bytes: the smallest of `NIJI_PLANTS_RAM_GB` (GiB; a role's RAM budget, given by whoever
/// starts the job), the `memory.max` of this process's cgroup and every cgroup above it, and `MemAvailable`. `None` when
/// none of them is known.
pub(super) fn ram_limit() -> Option<u64> {
    let mut maxes = Vec::new();
    if let Some(cg) = fs::read_to_string("/proc/self/cgroup").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("0::").map(str::to_string))) {
        let mut dir = PathBuf::from(format!("/sys/fs/cgroup{}", cg.trim()));
        loop {
            maxes.extend(fs::read_to_string(dir.join("memory.max")));
            if dir == Path::new("/sys/fs/cgroup") || !dir.pop() {
                break;
            }
        }
    }
    smallest_limit(std::env::var("NIJI_PLANTS_RAM_GB").ok().as_deref(), &maxes, &fs::read_to_string("/proc/meminfo").unwrap_or_default())
}

/// [`ram_limit`] from what it read: the `NIJI_PLANTS_RAM_GB` value (GiB), the cgroups' `memory.max` texts (`max` = no
/// limit) and `/proc/meminfo`. The smallest limit given, in bytes; an unreadable value gives none.
pub fn smallest_limit(env_gib: Option<&str>, memory_max: &[String], meminfo: &str) -> Option<u64> {
    let env = env_gib.and_then(|v| v.trim().parse::<f64>().ok()).filter(|g| g.is_finite() && *g >= 0.0).map(|g| (g * (1u64 << 30) as f64) as u64);
    let cgroups = memory_max.iter().filter_map(|v| v.trim().parse::<u64>().ok());
    let available = meminfo.lines().find_map(|l| l.strip_prefix("MemAvailable:").and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())).map(|kb| kb * 1024);
    env.into_iter().chain(cgroups).chain(available).min()
}

/// What one copy's worker ended with.
/// PLANTS-ONE-BASELINE: the state of one layout's shared baseline products.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Slot {
    /// The provider has not built them yet.
    Pending,
    /// Kept in `<dir>/baseline-products/<layout>`, built with this build tag.
    Ready(String),
    /// Not coming (the provider's build or snapshot failed, or it ended first): the waiters build their own.
    Gone(String),
}

/// PLANTS-ONE-BASELINE: one baseline product build per layout and run. Each layout's first copy that builds the
/// products (its provider) keeps its finished baseline set in `--dir`; every other copy that builds them waits for it
/// and restores it (each file checked by sha256) instead of building the same set at the same time. The copies are
/// content copies of one tree, built with one build tag (warm or cold), one environment and one layout, and the
/// products do not depend on the directory that builds them (D-X.159), so the set is the one the copy would build.
/// A copy whose tag differs from the provider's, or whose restore fails, builds its own, as without sharing.
pub(super) struct Baselines {
    pub(super) dir: PathBuf,
    /// Per layout: its provider (a copy index) and its slot; no entry when at most one copy builds that layout.
    pub(super) slots: std::sync::Mutex<Vec<(crate::hotlists::Layout, usize, Slot)>>,
    pub(super) ready: std::sync::Condvar,
}

impl Baselines {
    /// The providers of the run: for each layout two copies or more build (`builds[k]`: the layouts copy `k` builds),
    /// the first of them.
    pub(super) fn new(dir: PathBuf, builds: &[Vec<crate::hotlists::Layout>]) -> Baselines {
        let mut slots = Vec::new();
        for layout in [crate::hotlists::Layout::Ungrouped, crate::hotlists::Layout::Traced] {
            let mut by = builds.iter().enumerate().filter(|(_, b)| b.contains(&layout)).map(|(k, _)| k);
            if let (Some(first), Some(_)) = (by.next(), by.next()) {
                slots.push((layout, first, Slot::Pending));
            }
        }
        Baselines { dir, slots: std::sync::Mutex::new(slots), ready: std::sync::Condvar::new() }
    }

    /// The provider of `layout` when copy `k` is to wait for it (another copy provides that layout).
    pub(super) fn provider_for(&self, k: usize, layout: crate::hotlists::Layout) -> Option<usize> {
        self.slots.lock().ok()?.iter().find(|(l, p, _)| *l == layout && *p != k).map(|(_, p, _)| *p)
    }

    /// Whether copy `k` provides `layout` to others.
    pub(super) fn provides(&self, k: usize, layout: crate::hotlists::Layout) -> bool {
        self.slots.lock().is_ok_and(|s| s.iter().any(|(l, p, _)| *l == layout && *p == k))
    }

    /// The directory of `layout`'s kept set.
    pub(super) fn name(layout: crate::hotlists::Layout) -> &'static str {
        layout_name(layout)
    }

    pub(super) fn set(&self, layout: crate::hotlists::Layout, slot: Slot) {
        if let Ok(mut s) = self.slots.lock() {
            for e in s.iter_mut().filter(|e| e.0 == layout && e.2 == Slot::Pending) {
                e.2 = slot.clone();
            }
        }
        self.ready.notify_all();
    }

    /// Copy `k` has ended: what it was to provide and did not is not coming.
    pub(super) fn ended(&self, k: usize) {
        if let Ok(mut s) = self.slots.lock() {
            for e in s.iter_mut().filter(|e| e.1 == k && e.2 == Slot::Pending) {
                e.2 = Slot::Gone(format!("copy {} ended before its baseline products were built", k + 1));
            }
        }
        self.ready.notify_all();
    }

    /// Waits until `layout`'s slot is no longer pending; `None` when the run aborts first.
    pub(super) fn wait(&self, layout: crate::hotlists::Layout, abort: &std::sync::atomic::AtomicBool) -> Option<Slot> {
        let mut s = self.slots.lock().ok()?;
        loop {
            let slot = s.iter().find(|e| e.0 == layout).map(|e| e.2.clone()).unwrap_or(Slot::Gone("no copy provides them".into()));
            if slot != Slot::Pending {
                return Some(slot);
            }
            if abort.load(std::sync::atomic::Ordering::SeqCst) {
                return None;
            }
            s = self.ready.wait_timeout(s, std::time::Duration::from_millis(500)).ok()?.0;
        }
    }
}

pub(super) struct CopyRun {
    /// `Some(code)`: the copy stopped early (refused, baseline failed, or a step that leaves the copy unusable), with the
    /// exit status a serial run would have stopped with.
    pub(super) stop: Option<u8>,
    /// The copy stopped because another copy did (its own state says nothing).
    pub(super) aborted: bool,
    /// Per plant judged (its index in the file): the verdict, if one was reached, and its line in `results.txt`.
    pub(super) plants: Vec<(usize, Option<Verdict>, String)>,
    /// An error was recorded for a plant (the run goes on, but exits 1).
    pub(super) failed: bool,
}

/// PLANTS-WARM-COPY: warm copy `k` of `root` when it is free, fits the warm copies' budget ([`fit_budget`]) and syncs
/// with `src` ([`sync_warm`]), held (locked) until dropped; `None` (the reason printed after `pre`): a cold copy
/// instead. `cargo xtask plants` and `cargo xtask mutants` both make their copies through it.
pub(crate) fn take_synced_warm(src: &Path, root: &Path, k: usize, pre: &str) -> Option<Warm> {
    let taken = take_warm(root, k).and_then(|w| w.map(|w| fit_budget(root, &w).map(|f| (w, f))).transpose());
    let gone = |f: &Fitted| f.evicted.iter().map(|(p, b)| format!("{} ({})", p.display(), gib(*b))).collect::<Vec<_>>().join(", ");
    match taken {
        Ok(Some((w, f))) if !f.fits => println!("{pre} warm copy {} does not fit the warm copies' budget ({}; removed, least recently used first: {}): a cold copy instead", w.path.display(), f.summary, gone(&f)),
        Ok(Some((w, f))) => {
            if !f.evicted.is_empty() {
                println!("{pre} warm copies' budget {}; removed, least recently used first: {}", f.summary, gone(&f));
            }
            let start = Instant::now();
            match sync_warm(src, &w.path) {
                Ok(s) => {
                    println!("{pre} warm copy {} -> {} (synced by content in {:.1}s: {} files written with a fresh mtime, {} paths deleted; target directories pruned to cargo's cache, {} entries removed)", src.display(), w.path.display(), start.elapsed().as_secs_f64(), s.written, s.deleted, s.pruned);
                    return Some(w);
                }
                Err(e) => println!("{pre} warm copy {} not used ({e}); a cold copy instead", w.path.display()),
            }
        }
        Ok(None) => println!("{pre} warm copy {}/copy-{} is busy (another run holds its lock); a cold copy instead", root.display(), k + 1),
        Err(e) => println!("{pre} warm copy in {} not used ({e}); a cold copy instead", root.display()),
    }
    None
}

/// Why a copy could not be made ready ([`fill_and_check`]).
pub(crate) enum CopyFailed {
    /// The cold copy's rsync failed.
    Copy(String),
    /// The copy lacks a source path of the tree, or the paths cannot be listed: the run is refused.
    Refused(String),
}

/// Make `copy` ready for a run on `src`: a cold copy (`cold`) is filled by rsync of the source without the build
/// directories ([`COPY_EXCLUDES`]; a warm one was synced by [`take_synced_warm`]); then every source path of `src`
/// ([`source_paths`]) must be in it, so no test misses a file it needs. Progress lines start with `pre`.
pub(crate) fn fill_and_check(src: &Path, copy: &Path, cold: bool, pre: &str) -> Result<(), CopyFailed> {
    if cold {
        let mut rsync = Command::new("rsync");
        rsync.arg("-a").args(COPY_EXCLUDES).arg(format!("{}/", src.display())).arg(copy);
        crate::run(&mut rsync).map_err(CopyFailed::Copy)?;
        println!("{pre} copy {} -> {}", src.display(), copy.display());
    }
    let (paths, how) = source_paths(src).map_err(|e| CopyFailed::Refused(format!("cannot list the source paths of {}: {e}", src.display())))?;
    let missing = missing_in(copy, &paths);
    if !missing.is_empty() {
        let shown: Vec<&str> = missing.iter().take(20).map(String::as_str).collect();
        return Err(CopyFailed::Refused(format!("the copy lacks {} of {} source paths ({how}), so a test could miss a file it needs: {}{}", missing.len(), paths.len(), shown.join(", "), if missing.len() > 20 { ", ..." } else { "" })));
    }
    println!("{pre} copy check: all {} source paths ({how}) are in the copy", paths.len());
    Ok(())
}
