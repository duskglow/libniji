//! Incremental builds for a plants copy in RAM (D-X.279, `docs/plants.md`).
//!
//! A plant edits one file and rebuilds its crate, the case incremental compilation is for. A host may turn it off
//! globally (`[build] incremental = false`, to spare a disk), and only `CARGO_INCREMENTAL` overrides that; it does so
//! for every profile of one cargo run, the release profile too. So the override is set per command, on the copy's
//! commands that build in the dev profile only ([`dev_only`]); the product builds never get it, and
//! `so::ProductBuild::command` removes it again under [`MARK_ENV`] for a command that builds the products itself.
//!
//! The data lives in the copy, in RAM, and is capped: every copy on one RAM file system holds one of [`SLOTS`] slots
//! (an exclusive `flock`) to build incrementally, each slot a share of [`CAP_BYTES`]. A copy without a slot, or whose
//! data grows past its share, builds without (`CARGO_INCREMENTAL=0`) and says so. The data goes when the copy ends.

use super::*;
use std::cell::{Cell, RefCell};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};

/// The incremental data of every plants copy on one RAM file system, at most: about 17 GiB of a 39 GiB `/dev/shm`
/// at a 7-day peak of 7 copies at once.
pub(crate) const CAP_BYTES: u64 = 17 << 30;
/// The copies that may build incrementally at once; each may hold `CAP_BYTES / SLOTS`.
pub(crate) const SLOTS: u64 = 7;
/// The cap never takes more of a smaller RAM file system than 17 of 39 GiB, in percent.
const CAP_PERCENT_OF_FS: u64 = 44;

/// Cargo's switch, which overrides a host's `build.incremental` for every profile of the run.
pub(crate) const ENV: &str = "CARGO_INCREMENTAL";
/// Set beside [`ENV`] on a plants command: the product builds it starts remove [`ENV`].
pub(crate) const MARK_ENV: &str = "NIJI_PLANTS_INCREMENTAL";

/// What a copy does with [`ENV`] on its dev-profile commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `CARGO_INCREMENTAL=1`: the copy holds a slot.
    On,
    /// `CARGO_INCREMENTAL=0`, and why: no slot free, or the data passed the copy's share.
    Off(String),
    /// Nothing set, and why: the caller set [`ENV`], or the copy is not in RAM.
    Untouched(String),
}

/// One copy's incremental builds: its mode, its slot, its peak, and the clean-up when it ends ([`Drop`]).
pub(crate) struct Incremental {
    copy: PathBuf,
    pre: String,
    share: u64,
    mode: RefCell<Mode>,
    slot: RefCell<Option<fs::File>>,
    peak: Cell<u64>,
    told: RefCell<Vec<String>>,
}

impl Incremental {
    /// The incremental builds of `copy` (a warm copy's leftovers removed first), from the caller's environment.
    pub(crate) fn start(copy: &Path, pre: &str) -> Incremental {
        Self::start_with(copy, pre, std::env::var_os(ENV), exec::on_ram(copy) == Some(true))
    }

    /// [`Incremental::start`] with the caller's [`ENV`] and whether `copy` is in RAM given.
    pub(crate) fn start_with(copy: &Path, pre: &str, caller: Option<std::ffi::OsString>, in_ram: bool) -> Incremental {
        let left = remove_data(copy);
        if left > 0 {
            println!("{pre} incremental: removed {} left in the copy by an earlier run", mib(left));
        }
        let (mode, slot, share) = if let Some(v) = caller {
            (Mode::Untouched(format!("{ENV}={} is set by the caller", v.to_string_lossy())), None, 0)
        } else if !in_ram {
            (Mode::Untouched("the copy is not in RAM".into()), None, 0)
        } else {
            match take_host_slot(copy) {
                Ok((Some(f), _)) => (Mode::On, Some(f), CAP_BYTES / SLOTS),
                Ok((None, n)) => (Mode::Off(format!("all {n} slots of the {} cap are held", gib(CAP_BYTES))), None, 0),
                Err(e) => (Mode::Off(format!("no slot: {e}")), None, 0),
            }
        };
        let inc = Self::with_mode(copy, pre, mode, slot, share);
        match inc.mode() {
            Mode::On => println!("{pre} incremental: on for the copy's dev-profile commands (cap {} over {SLOTS} slots, {} for this copy; removed when the copy ends)", gib(CAP_BYTES), mib(share)),
            Mode::Off(why) => println!("{pre} incremental: off, this copy builds without ({why})"),
            Mode::Untouched(why) => println!("{pre} incremental: left as the host builds ({why})"),
        }
        inc
    }

    /// A copy's state as given (the unit tests).
    pub(crate) fn with_mode(copy: &Path, pre: &str, mode: Mode, slot: Option<fs::File>, share: u64) -> Incremental {
        Incremental { copy: copy.to_path_buf(), pre: pre.to_string(), share, mode: RefCell::new(mode), slot: RefCell::new(slot), peak: Cell::new(0), told: RefCell::new(Vec::new()) }
    }

    pub(crate) fn mode(&self) -> Mode {
        self.mode.borrow().clone()
    }

    /// The environment for running `argv` in the copy: [`ENV`] and [`MARK_ENV`] for a dev-only `sh -c` command, else
    /// nothing (a product build, or a command that may build in another profile, which is said once).
    pub(crate) fn env_for(&self, argv: &[String]) -> Vec<(&'static str, &'static str)> {
        let [sh, c, cmd] = argv else { return Vec::new() };
        if sh != "sh" || c != "-c" {
            return Vec::new();
        }
        let value = match &*self.mode.borrow() {
            Mode::On => "1",
            Mode::Off(_) => "0",
            Mode::Untouched(_) => return Vec::new(),
        };
        if let Err(why) = dev_only(cmd) {
            if !self.told.borrow().contains(cmd) {
                println!("{} incremental: not set for `{cmd}`: {why}", self.pre);
                self.told.borrow_mut().push(cmd.clone());
            }
            return Vec::new();
        }
        vec![(ENV, value), (MARK_ENV, "1")]
    }

    /// After a command: the copy's data measured; past the copy's share it is removed, the slot given back, and the
    /// copy builds without from here.
    pub(crate) fn after(&self) {
        if *self.mode.borrow() != Mode::On {
            return;
        }
        let bytes = data_bytes(&self.copy);
        self.peak.set(self.peak.get().max(bytes));
        if bytes > self.share {
            let freed = remove_data(&self.copy);
            let why = format!("its incremental data reached {}, over its {} share of the {} cap; removed {}", mib(bytes), mib(self.share), gib(CAP_BYTES), mib(freed));
            println!("{} incremental: off from here, this copy builds without ({why})", self.pre);
            *self.mode.borrow_mut() = Mode::Off(why);
            self.slot.borrow_mut().take();
        }
    }
}

impl Drop for Incremental {
    /// The copy's incremental data goes when the copy ends, then its slot.
    fn drop(&mut self) {
        let at_end = remove_data(&self.copy);
        if at_end > 0 || self.peak.get() > 0 {
            println!("{} incremental: peak {} in this copy; removed {} at its end", self.pre, mib(self.peak.get()), mib(at_end));
        }
        self.slot.borrow_mut().take();
    }
}

/// `Ok(())` when every command in `cmd` is a cargo build in the dev (or test) profile, `cargo test|build|check|nextest|
/// clippy`, or `cargo xtask so` (whose product builds remove the override); else why not. Anything else (a script,
/// another xtask command, a release or named profile, a substitution) may start a build in another profile.
pub(crate) fn dev_only(cmd: &str) -> Result<(), String> {
    if builds_release(cmd) {
        return Err("it builds with the release profile".into());
    }
    if cmd.contains(['`', '$', '(', ')', '\n', '<', '>']) {
        return Err("it has a substitution or redirection".into());
    }
    for seg in cmd.split(['&', '|', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        let words: Vec<String> = seg.split_whitespace().map(|w| w.replace(['\'', '"'], "")).collect();
        let mut w = words.iter().map(String::as_str).skip_while(|w| !w.starts_with('-') && w.contains('=')).peekable();
        if w.next() != Some("cargo") {
            return Err(format!("`{seg}` is not a cargo command"));
        }
        while let Some(o) = w.next_if(|o| o.starts_with('+') || o.starts_with('-')) {
            if o == "--config" || o == "-Z" {
                w.next();
            }
        }
        let sub = w.next().unwrap_or_default();
        let rest: Vec<&str> = w.collect();
        let ok = match sub {
            "test" | "t" | "build" | "b" | "check" | "c" | "nextest" | "clippy" => !rest.iter().any(|r| r.starts_with("--profile") || r.starts_with("--cargo-profile")),
            "xtask" => rest.first() == Some(&"so"),
            _ => false,
        };
        if !ok {
            return Err(format!("`cargo {sub}` may build outside the dev profile"));
        }
    }
    Ok(())
}

/// How many copies may build incrementally on a RAM file system of `fs_bytes` (unknown: [`SLOTS`]).
pub(crate) fn slots_for(fs_bytes: Option<u64>) -> u64 {
    let share = CAP_BYTES / SLOTS;
    fs_bytes.map_or(SLOTS, |b| SLOTS.min(b / 100 * CAP_PERCENT_OF_FS / share))
}

/// The first free of `n` slots in `dir` (`slot-<i>.lock`, an exclusive `flock` held while the file is open), or none.
// xtask is host tooling built with the pinned stable toolchain; `File::try_lock` needs 1.89 (as in `take_warm`).
#[allow(clippy::incompatible_msrv)]
pub(crate) fn take_slot(dir: &Path, n: u64) -> Result<Option<fs::File>, String> {
    for i in 0..n {
        let path = dir.join(format!("slot-{i}.lock"));
        let f = fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        match f.try_lock() {
            Ok(()) => return Ok(Some(f)),
            Err(fs::TryLockError::WouldBlock) => {}
            Err(fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(None)
}

/// A slot of the RAM file system holding `copy`, and how many there are: the slots are in
/// `<top>/plants-incremental`, a directory of this user's only (else refused).
fn take_host_slot(copy: &Path) -> Result<(Option<fs::File>, u64), String> {
    let mount = exec::mount_of(copy).ok_or("no mount found")?;
    let uid = fs::metadata(copy).map_err(|e| format!("{}: {e}", copy.display()))?.uid();
    // The topmost directory of this user's below the mount point (such as `/dev/shm/claude`): one pool per user and
    // file system, where the mount point itself is not writable.
    let top = copy.ancestors().filter(|a| a.starts_with(&mount) && *a != mount).filter(|a| fs::symlink_metadata(a).is_ok_and(|m| m.is_dir() && m.uid() == uid)).last().ok_or("no directory of this user's on the file system")?;
    let dir = top.join("plants-incremental");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    }
    let m = fs::symlink_metadata(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if !m.is_dir() || m.uid() != uid || m.mode() & 0o022 != 0 {
        return Err(format!("{} is not a directory of this user's only", dir.display()));
    }
    let n = slots_for(fs_size(&mount));
    Ok((take_slot(&dir, n)?, n))
}

/// The size of the file system at `mount`, in bytes (`df`).
fn fs_size(mount: &Path) -> Option<u64> {
    let out = Command::new("df").args(["-B1", "--output=size"]).arg(mount).stdin(Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().nth(1)?.trim().parse().ok()
}

/// The incremental directories of `copy`'s build: `target/<profile>/incremental` and `target/<dir>/<profile>/
/// incremental` (a target triple, or a nested target directory), symlinks not followed.
pub(crate) fn data_dirs(copy: &Path) -> Vec<PathBuf> {
    let subdirs = |p: &Path| -> Vec<PathBuf> { fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect() };
    let mut out = Vec::new();
    for a in subdirs(&copy.join("target")) {
        for b in std::iter::once(a.clone()).chain(subdirs(&a)) {
            let inc = b.join("incremental");
            if fs::symlink_metadata(&inc).is_ok_and(|m| m.is_dir()) {
                out.push(inc);
            }
        }
    }
    out
}

/// The bytes [`data_dirs`] take (allocated blocks, what a RAM file system holds).
pub(crate) fn data_bytes(copy: &Path) -> u64 {
    fn walk(p: &Path) -> u64 {
        let Ok(m) = fs::symlink_metadata(p) else { return 0 };
        let own = m.blocks() * 512;
        if !m.is_dir() {
            return own;
        }
        own + fs::read_dir(p).into_iter().flatten().flatten().map(|e| walk(&e.path())).sum::<u64>()
    }
    data_dirs(copy).iter().map(|d| walk(d)).sum()
}

/// Remove [`data_dirs`]; the bytes they took.
pub(crate) fn remove_data(copy: &Path) -> u64 {
    let bytes = data_bytes(copy);
    for d in data_dirs(copy) {
        let _ = fs::remove_dir_all(&d);
    }
    bytes
}

fn mib(b: u64) -> String {
    format!("{} MiB", b >> 20)
}

fn gib(b: u64) -> String {
    format!("{:.1} GiB", b as f64 / f64::from(1u32 << 30))
}
